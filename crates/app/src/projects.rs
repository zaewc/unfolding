//! `POST /projects` (#286) and `GET /projects/{project_id}` (#287).
//!
//! Session cookie and `Origin` equal to the web origin required. Body
//! `{integration_id, repository_id, branch}` (unknown fields rejected, at most 4 KiB).
//! The selection is re-verified server-side against current GitHub access (#284 listing
//! plus the branch), never trusted from the client. 201 for a new Project, 200 for the
//! identical existing one (same owner, repository, branch and Integration): active as is,
//! or reactivated from suspended or disconnected with a new generation (#378), both
//! `{project_id, repository_id, branch, connection_state, generation}` with
//! `Cache-Control: no-store`. ApiError: 403 wrong Origin or the user's own Integration is
//! not usable (re-authorize), 401 no session, 400 bad body, 404 unknown, foreign, denied,
//! unselectable repository or branch, a Project owned by another Integration, a deleting
//! one, or a reactivation refused by a racing denial (indistinguishable), 503 provider
//! failure (`Retry-After` only for a rate limit), 500 store failure. Nothing is fetched
//! from the repository and no analysis starts; a reactivated Project needs re-analysis.
//!
//! `GET /projects/{project_id}`: session cookie, owner only, same 200 body through
//! `projects::guard_project`. 400 bad ID, 401 no session, 404 unknown, another user's or
//! deleted, 403 the owner's Project is revoked (suspended, disconnected or denied),
//! 503 `deletion_pending` while cleanup runs, 500 store failure. Never any content.
//! For a granted Project the owner's access is rechecked live (repository still selectable
//! in the installation, user access snapshot fresh): 403 when no longer proven, 503
//! `provider_unavailable` (`Retry-After` only for a rate limit) while GitHub cannot answer.
//! `GET /projects/{project_id}/learning-paths` and `POST /projects/{project_id}/progress`
//! (#434) pass the same checks first.
//!
//! `GET /projects` (#59): session cookie, the caller's own Projects except `deleted`, newest
//! first, at most `LIST_LIMIT`: `{projects: [...], truncated}` with `Cache-Control: no-store`.
//! Each entry is `{project_id, access}`; only `access: "available"` adds `repository_id`,
//! `branch` and `generation`. `blocked` and `deletion_pending` carry no metadata, like the
//! 403/503 of the single read. Stored state only, no GitHub call: opening a Project still
//! runs the single read's live recheck. 401 no session, 500 store failure.
use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State, rejection::BytesRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::github_repositories::{
    ACCESS_FRESH_SECS, DERIVED_ACCESS_FRESH_SECS, Error, Lister, valid_branch,
};
use unfolding_adapters::projects::{
    Access, ConnectionState, Ensured, Listed, NewProject, Project, access_project,
    ensure_project, list_projects,
};
use unfolding_adapters::sessions;
use unfolding_domain::installation_token::InstallationTokenProvider;
use uuid::Uuid;

use crate::auth::{require_web_origin, signed_in_user, with_cookies};
use crate::error::{ApiError, ErrorKind, RequestId};

pub struct ProjectState<P> {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    pub web_origin: String,
    pub lister: Lister<P>,
    /// `POST /projects` per user (#509): each one asks GitHub to verify the selection.
    pub limit: Arc<crate::rate_limit::Limiter<Uuid>>,
}

pub fn routes<P>(state: ProjectState<P>) -> Router
where
    P: InstallationTokenProvider + Send + Sync + 'static,
{
    Router::new()
        .route("/projects", post(create::<P>).get(list::<P>))
        .route("/projects/{project_id}", get(read::<P>))
        .route(
            "/projects/{project_id}/learning-paths",
            get(crate::learning_paths::read::<P>),
        )
        .route(
            "/projects/{project_id}/features/{feature_id}/flow",
            get(crate::code_flow::read::<P>),
        )
        .route(
            "/projects/{project_id}/progress",
            post(crate::lesson_progress::post::<P>),
        )
        .route(
            "/projects/{project_id}/analysis-review",
            get(crate::analysis_review::get::<P>),
        )
        .route(
            "/projects/{project_id}/analysis-review/overrides",
            post(crate::analysis_review::post::<P>),
        )
        .layer(DefaultBodyLimit::max(4096))
        .with_state(Arc::new(state))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBody {
    integration_id: String,
    repository_id: i64,
    branch: String,
}

#[derive(Serialize)]
struct ProjectView {
    project_id: String,
    repository_id: i64,
    branch: String,
    connection_state: &'static str,
    generation: i64,
}

impl From<Project> for ProjectView {
    fn from(project: Project) -> Self {
        Self {
            project_id: project.id.to_string(),
            repository_id: project.repository_id,
            branch: project.selected_branch,
            connection_state: match project.connection_state {
                ConnectionState::Active => "active",
                ConnectionState::Suspended => "suspended",
                ConnectionState::Disconnected => "disconnected",
                ConnectionState::Deleting => "deleting",
                ConnectionState::Deleted => "deleted",
            },
            generation: project.generation,
        }
    }
}

/// Most Projects one `GET /projects` returns.
pub const LIST_LIMIT: i64 = 100;

#[derive(Serialize)]
struct ListedView {
    project_id: String,
    access: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    repository_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation: Option<i64>,
}

impl From<(Project, Listed)> for ListedView {
    fn from((project, listed): (Project, Listed)) -> Self {
        let id = project.id.to_string();
        match listed {
            Listed::Available => Self {
                project_id: id,
                access: "available",
                repository_id: Some(project.repository_id),
                branch: Some(project.selected_branch),
                generation: Some(project.generation),
            },
            Listed::Blocked | Listed::DeletionPending => Self {
                project_id: id,
                access: if listed == Listed::Blocked {
                    "blocked"
                } else {
                    "deletion_pending"
                },
                repository_id: None,
                branch: None,
                generation: None,
            },
        }
    }
}

#[derive(Serialize)]
struct ListView {
    projects: Vec<ListedView>,
    truncated: bool,
}

async fn list<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    let user = match signed_in_user(&state.pool, state.policy, &headers, &id).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };
    let Ok(mut rows) = list_projects(&state.pool, user, ACCESS_FRESH_SECS, LIST_LIMIT + 1).await
    else {
        return ApiError::new(ErrorKind::Internal, id).into_response();
    };
    let truncated = rows.len() > LIST_LIMIT as usize;
    rows.truncate(LIST_LIMIT as usize);
    no_store(ListView {
        projects: rows.into_iter().map(ListedView::from).collect(),
        truncated,
    })
}

fn rate_limited(error: ApiError) -> Response {
    let mut response = error.into_response();
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    with_cookies(response, vec![])
}

async fn create<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    state
        .limit
        .check(user)
        .map_err(|wait| ApiError::rate_limited(wait, id.clone()))?;
    let body: CreateBody = body
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|b: &CreateBody| b.repository_id > 0 && valid_branch(&b.branch))
        .ok_or_else(|| fail(ErrorKind::InvalidRequest))?;
    let integration =
        Uuid::parse_str(&body.integration_id).map_err(|_| fail(ErrorKind::InvalidRequest))?;
    match state
        .lister
        .verify_selection(user, integration, body.repository_id, &body.branch)
        .await
    {
        Ok(()) => {}
        Err(Error::RateLimited) => return Ok(rate_limited(fail(ErrorKind::ProviderUnavailable))),
        Err(error) => {
            return Err(fail(match error {
                Error::NotFound => ErrorKind::NotFound,
                Error::Forbidden => ErrorKind::Forbidden,
                Error::Store => ErrorKind::Internal,
                _ => ErrorKind::ProviderUnavailable,
            }));
        }
    }
    let ensured = ensure_project(
        &state.pool,
        &NewProject {
            owner_id: user,
            integration_id: integration,
            repository_id: body.repository_id,
            selected_branch: body.branch,
        },
    )
    .await
    .map_err(|_| fail(ErrorKind::Internal))?
    .ok_or_else(|| fail(ErrorKind::NotFound))?;
    let (status, project) = match ensured {
        Ensured::Created(project) => (StatusCode::CREATED, project),
        Ensured::Existing(project) | Ensured::Reactivated(project) => (StatusCode::OK, project),
    };
    let mut response = (status, Json(ProjectView::from(project))).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(with_cookies(response, vec![]))
}

/// Owner check shared by every Project read (#287): session, owner-only `guard_project`
/// and a live recheck of the owner's repository access. The error is the finished
/// response (400, 401, 403, 404, 500, 503 with `Retry-After` only for a rate limit).
pub(crate) async fn owned_project<P: InstallationTokenProvider + Send + Sync + 'static>(
    state: &ProjectState<P>,
    id: &RequestId,
    headers: &HeaderMap,
    project: &str,
) -> Result<Project, Box<Response>> {
    owned_project_within(state, id, headers, project, ACCESS_FRESH_SECS).await
}

/// `owned_project` for routes that return excerpts or derived data: the user access
/// snapshot must be at most `DERIVED_ACCESS_FRESH_SECS` old (#498 decision D).
pub(crate) async fn owned_derived_project<P: InstallationTokenProvider + Send + Sync + 'static>(
    state: &ProjectState<P>,
    id: &RequestId,
    headers: &HeaderMap,
    project: &str,
) -> Result<Project, Box<Response>> {
    owned_project_within(state, id, headers, project, DERIVED_ACCESS_FRESH_SECS).await
}

async fn owned_project_within<P: InstallationTokenProvider + Send + Sync + 'static>(
    state: &ProjectState<P>,
    id: &RequestId,
    headers: &HeaderMap,
    project: &str,
    max_age_secs: f64,
) -> Result<Project, Box<Response>> {
    let api = |kind| ApiError::new(kind, id.clone());
    let fail = |kind| Box::new(api(kind).into_response());
    let project = Uuid::parse_str(project).map_err(|_| fail(ErrorKind::InvalidRequest))?;
    let user = signed_in_user(&state.pool, state.policy, headers, id)
        .await
        .map_err(|error| Box::new(error.into_response()))?;
    let project = match access_project(&state.pool, user, project)
        .await
        .map_err(|_| fail(ErrorKind::Internal))?
    {
        Access::Granted(project) => project,
        Access::Revoked => return Err(fail(ErrorKind::Forbidden)),
        Access::DeletionPending => return Err(fail(ErrorKind::DeletionPending)),
        Access::NotFound => return Err(fail(ErrorKind::NotFound)),
    };
    // Independent of installation events: the owner's access must still hold right now.
    // Provider trouble holds the read (503) and never changes stored state.
    if let Err(error) = state
        .lister
        .verify_repository_within(
            user,
            project.integration_id,
            project.repository_id,
            max_age_secs,
        )
        .await
    {
        return Err(match error {
            Error::RateLimited => Box::new(rate_limited(api(ErrorKind::ProviderUnavailable))),
            Error::NotFound | Error::Forbidden => fail(ErrorKind::Forbidden),
            Error::Store => fail(ErrorKind::Internal),
            Error::ProviderUnavailable => fail(ErrorKind::ProviderUnavailable),
        });
    }
    Ok(project)
}

/// `Cache-Control: no-store` on a 200 JSON body.
pub(crate) fn no_store(body: impl Serialize) -> Response {
    let mut response = Json(body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    with_cookies(response, vec![])
}

async fn read<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Response {
    match owned_project(&state, &id, &headers, &project).await {
        Ok(project) => no_store(ProjectView::from(project)),
        Err(error) => *error,
    }
}
