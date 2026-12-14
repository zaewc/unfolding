//! `POST /projects/{project_id}/progress` (#434, contracts/lesson-progress.md, [제안]).
//!
//! Session cookie and `Origin` equal to the web origin required. Body
//! `{concept, lesson_version, event}` (unknown fields rejected, at most 4 KiB), `event` is
//! `start` or `practice`. Verification is not a client event: it is recorded by the
//! assessment grading path (`learning_paths::record` with `LessonProgress::verify`), so a
//! client cannot mark a concept complete. The owner check of `GET /projects/{project_id}`
//! runs first. 200 `{concept, stage, version, last_verified, needs_reverification}`;
//! every response has `Cache-Control: no-store`. 400 for a bad body, a concept outside
//! the current published paths or a transition the domain refuses; other statuses as the
//! project read. Nothing about the concept or the version is logged.
use std::sync::Arc;

use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::learning_paths::{Recorded, record};
use unfolding_adapters::projects::{Access, access_project};
use unfolding_domain::installation_token::InstallationTokenProvider;
use unfolding_domain::learning::mastery::{LessonProgress, Stage};

use crate::auth::require_web_origin;
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::projects::{ProjectState, no_store, owned_derived_project};

const MAX_KEY_LEN: usize = 128;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgressBody {
    concept: String,
    lesson_version: String,
    event: Event,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Event {
    Start,
    Practice,
}

#[derive(Serialize)]
struct ProgressView {
    concept: String,
    stage: Stage,
    version: Option<String>,
    last_verified: Option<String>,
    needs_reverification: bool,
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY_LEN && key.bytes().all(|b| b.is_ascii_graphic())
}

pub(crate) async fn post<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    // Every answer, errors included, is per user: never cached.
    let mut response = respond(&state, &id, &headers, &project, body).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn respond<P: InstallationTokenProvider + Send + Sync + 'static>(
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
    let project = match owned_derived_project(state, id, headers, project).await {
        Ok(project) => project,
        Err(error) => return *error,
    };
    let Some(body) = body
        .ok()
        .and_then(|bytes| serde_json::from_slice::<ProgressBody>(&bytes).ok())
        .filter(|b| valid_key(&b.concept) && valid_key(&b.lesson_version))
    else {
        return fail(ErrorKind::InvalidRequest);
    };
    let (version, event) = (body.lesson_version.as_str(), body.event);
    // Copy: captures only `&str` and `Event`, so a retry can apply it again.
    let change = |p: &mut LessonProgress| match event {
        Event::Start => {
            p.start(version);
            Ok(())
        }
        Event::Practice => p.practice(version),
    };
    let (mut project, mut retried) = (project, false);
    let progress = loop {
        let pinned = (project.owner_id, project.id, project.generation);
        let concept = body.concept.as_str();
        match record(&state.pool, pinned.0, pinned.1, pinned.2, concept, change).await {
            Ok(Recorded::Saved(progress)) => break progress,
            Ok(Recorded::Rejected(_) | Recorded::UnknownConcept) => {
                return fail(ErrorKind::InvalidRequest);
            }
            Ok(Recorded::Fenced) => {}
            Err(_) => return fail(ErrorKind::Internal),
        }
        // The Project changed after the owner check: answer from its new state, or record
        // once more if it is still granted under a new generation (as the paths read).
        let kind = match access_project(&state.pool, project.owner_id, project.id).await {
            Ok(Access::Granted(current)) if !retried => {
                (project, retried) = (current, true);
                continue;
            }
            Ok(Access::DeletionPending) => ErrorKind::DeletionPending,
            Ok(Access::NotFound) => ErrorKind::NotFound,
            Ok(_) => ErrorKind::Forbidden,
            Err(_) => ErrorKind::Internal,
        };
        return fail(kind);
    };
    no_store(ProgressView {
        concept: body.concept,
        stage: progress.stage(),
        version: progress.version().map(str::to_owned),
        last_verified: progress.last_verified().map(str::to_owned),
        needs_reverification: progress.needs_reverification(),
    })
}
