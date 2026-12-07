//! `POST /projects` (#286).
//!
//! Session cookie and `Origin` equal to the web origin required. Body
//! `{integration_id, repository_id, branch}` (unknown fields rejected, at most 4 KiB).
//! The selection is re-verified server-side against current GitHub access (#284 listing
//! plus the branch), never trusted from the client. 201 for a new Project, 200 for the
//! identical existing active one (same owner, repository, branch and Integration), both
//! `{project_id, repository_id, branch, connection_state, generation}` with
//! `Cache-Control: no-store`. ApiError: 403 wrong Origin or the user's own Integration is
//! not usable (re-authorize), 401 no session, 400 bad body, 404 unknown, foreign, denied,
//! unselectable repository or branch, or a Project owned by another Integration
//! (indistinguishable), 503 provider failure (`Retry-After` only for a rate limit),
//! 500 store failure. Nothing is fetched from the repository and no analysis starts.
use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State, rejection::BytesRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::github_repositories::{Error, Lister, valid_branch};
use unfolding_adapters::projects::{ConnectionState, Ensured, NewProject, Project, ensure_project};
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
}

pub fn routes<P>(state: ProjectState<P>) -> Router
where
    P: InstallationTokenProvider + Send + Sync + 'static,
{
    Router::new()
        .route("/projects", post(create::<P>))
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

async fn create<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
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
        Err(Error::RateLimited) => {
            let mut response = fail(ErrorKind::ProviderUnavailable).into_response();
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            return Ok(with_cookies(response, vec![]));
        }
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
        Ensured::Existing(project) => (StatusCode::OK, project),
    };
    let mut response = (status, Json(ProjectView::from(project))).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(with_cookies(response, vec![]))
}
