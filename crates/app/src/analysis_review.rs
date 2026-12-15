//! `GET /projects/{project_id}/analysis-review` (#301, contracts/analysis-review.md,
//! [제안]) and `POST /projects/{project_id}/analysis-review/overrides` (the write).
//!
//! The POST needs a session cookie and `Origin` equal to the web origin, takes one
//! override `{targetId, seenName, decision}` (unknown fields rejected, at most 4 KiB),
//! validates it server side against the current published candidates (`review::validate`)
//! under a per-project lock, and answers 200 with the same view as the GET. 400 for a
//! bad body or a rejected override; other statuses as the GET.
//!
//! The owner check of `GET /projects/{project_id}` runs first (`projects::owned_derived_project`, 5-minute user access window, #498),
//! then the read runs under `guard_project` with the generation it pinned; a
//! change in between is answered from the Project's new state (as the learning paths
//! read). Candidate names and override text are user-visible data: they are never logged
//! and are sent back only to the owner. Every response has `no-store`.
use std::sync::Arc;

use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use unfolding_adapters::analysis_review::{ReviewData, Written, append, read};
use unfolding_adapters::projects::{Access, access_project};
use unfolding_domain::analysis::review::{
    Candidate, CandidateKind, EvidenceLevel, Override, apply,
};
use unfolding_domain::installation_token::InstallationTokenProvider;

use crate::auth::require_web_origin;
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::projects::{ProjectState, no_store, owned_derived_project};

const CONTRACT_VERSION: u32 = 1;

#[derive(Serialize)]
struct ReviewView {
    contract_version: u32,
    project_id: String,
    generation: i64,
    snapshot_id: Option<String>,
    target_sha: Option<String>,
    candidates: Vec<CandidateView>,
    overrides: Vec<Override>,
    orphaned: Vec<Override>,
}

#[derive(Serialize)]
struct CandidateView {
    id: String,
    kind: CandidateKind,
    name: String,
    evidence: EvidenceLevel,
    references: u32,
}

impl From<Candidate> for CandidateView {
    fn from(c: Candidate) -> Self {
        Self {
            id: c.id,
            kind: c.kind,
            name: c.name,
            evidence: c.evidence,
            references: c.references,
        }
    }
}

pub(crate) fn no_store_header(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(crate) async fn get<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Response {
    no_store_header(respond_get(&state, &id, &headers, &project).await)
}

/// The Project changed after the owner check: answer as the table says for its new
/// state, or `Ok(project)` to try once more if it is still granted under a new generation.
pub(crate) async fn changed(
    state: &ProjectState<impl InstallationTokenProvider + Send + Sync + 'static>,
    project: &unfolding_adapters::projects::Project,
    retried: bool,
) -> Result<unfolding_adapters::projects::Project, ErrorKind> {
    match access_project(&state.pool, project.owner_id, project.id).await {
        Ok(Access::Granted(current)) if !retried => Ok(current),
        Ok(Access::DeletionPending) => Err(ErrorKind::DeletionPending),
        Ok(Access::NotFound) => Err(ErrorKind::NotFound),
        Ok(_) => Err(ErrorKind::Forbidden),
        Err(_) => Err(ErrorKind::Internal),
    }
}

async fn respond_get<P: InstallationTokenProvider + Send + Sync + 'static>(
    state: &ProjectState<P>,
    id: &RequestId,
    headers: &HeaderMap,
    project: &str,
) -> Response {
    let mut project = match owned_derived_project(state, id, headers, project).await {
        Ok(project) => project,
        Err(error) => return *error,
    };
    let mut retried = false;
    let (data, generation) = loop {
        let (owner, pid, generation) = (project.owner_id, project.id, project.generation);
        match read(&state.pool, owner, pid, generation).await {
            Ok(Some(data)) => break (data, generation),
            Ok(None) => {}
            Err(_) => return ApiError::new(ErrorKind::Internal, id.clone()).into_response(),
        }
        match changed(state, &project, retried).await {
            Ok(current) => (project, retried) = (current, true),
            Err(kind) => return ApiError::new(kind, id.clone()).into_response(),
        }
    };
    no_store(view(project.id, generation, data))
}

/// Longest `seen_name` the table accepts (`review_overrides.seen_name`).
const MAX_SEEN_NAME_CHARS: usize = 512;

fn view(project_id: uuid::Uuid, generation: i64, data: ReviewData) -> ReviewView {
    let ReviewData {
        snapshot,
        candidates,
        overrides,
    } = data;
    let orphaned = apply(&candidates, &overrides).orphaned;
    ReviewView {
        contract_version: CONTRACT_VERSION,
        project_id: project_id.to_string(),
        generation,
        snapshot_id: snapshot.as_ref().map(|(id, _)| id.to_string()),
        target_sha: snapshot.map(|(_, sha)| sha),
        candidates: candidates.into_iter().map(Into::into).collect(),
        overrides,
        orphaned,
    }
}

pub(crate) async fn post<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    no_store_header(respond_post(&state, &id, &headers, &project, body).await)
}

async fn respond_post<P: InstallationTokenProvider + Send + Sync + 'static>(
    state: &ProjectState<P>,
    id: &RequestId,
    headers: &HeaderMap,
    project: &str,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let fail = |kind| ApiError::new(kind, id.clone()).into_response();
    if let Err(error) = require_web_origin(headers, &state.web_origin, id) {
        return error.into_response();
    }
    let mut project = match owned_derived_project(state, id, headers, project).await {
        Ok(project) => project,
        Err(error) => return *error,
    };
    let Some(value) = body
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Override>(&bytes).ok())
        .filter(|o| o.seen_name.chars().count() <= MAX_SEEN_NAME_CHARS)
    else {
        return fail(ErrorKind::InvalidRequest);
    };
    let mut retried = false;
    loop {
        let (owner, pid, generation) = (project.owner_id, project.id, project.generation);
        match append(&state.pool, owner, pid, generation, &value).await {
            Ok(Written::Saved(data)) => return no_store(view(pid, generation, data)),
            Ok(Written::Rejected(_)) => return fail(ErrorKind::InvalidRequest),
            Ok(Written::Fenced) => {}
            Err(_) => return fail(ErrorKind::Internal),
        }
        match changed(state, &project, retried).await {
            Ok(current) => (project, retried) = (current, true),
            Err(kind) => return fail(kind),
        }
    }
}
