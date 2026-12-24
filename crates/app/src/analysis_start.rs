//! `POST /projects/{project_id}/analysis` (#608): the owner starts the analysis of the
//! Project's branch as it is now.
//!
//! Same Origin, session, owner and live access checks as the other Project writes, and the
//! per-user GitHub limit (#509). The server reads the branch head and pins it; the request
//! has no body and a client cannot choose the commit. 202 `{target_sha, ai, started}`:
//! `ai` is false when the code may not be sent to the provider (no consent or the switch is
//! off) and the analysis then runs without AI; `started` is false when that analysis is
//! already queued, running or done. Only GitHub is called here, for the access check and the
//! branch head: no source is fetched and no code goes to an AI provider. No repository name,
//! branch or commit is logged.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use unfolding_adapters::github_repositories::Error;
use unfolding_adapters::projects::{Access, access_project, guard_project};
use unfolding_adapters::{jobs, project_code_consent};
use unfolding_domain::installation_token::InstallationTokenProvider;

use crate::analysis_initial::{new_job, new_job_without_ai};
use crate::auth::{require_web_origin, signed_in_user, with_cookies};
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::projects::{ProjectState, owned_project, rate_limited};

#[derive(Serialize)]
struct Started {
    target_sha: String,
    ai: bool,
    started: bool,
}

pub(crate) async fn post<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    let internal = |_| fail(ErrorKind::Internal);
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    state
        .limit
        .check(user)
        .map_err(|wait| ApiError::rate_limited(wait, id.clone()))?;
    let project = match owned_project(&state, &id, &headers, &project).await {
        Ok(project) => project,
        Err(response) => return Ok(*response),
    };
    let sha = match state
        .lister
        .branch_head(
            user,
            project.integration_id,
            project.repository_id,
            &project.selected_branch,
        )
        .await
    {
        Ok(sha) => sha,
        Err(Error::RateLimited) => return Ok(rate_limited(fail(ErrorKind::ProviderUnavailable))),
        Err(error) => {
            return Err(fail(match error {
                // The branch is gone.
                Error::NotFound => ErrorKind::NotFound,
                Error::Forbidden => ErrorKind::Forbidden,
                Error::Store => ErrorKind::Internal,
                Error::RateLimited | Error::ProviderUnavailable => ErrorKind::ProviderUnavailable,
            }));
        }
    };
    // Only the choice is made here. The job asks for its own permit before every AI stage.
    let ai = project_code_consent::permit(&state.pool, &state.gate, project.id, user)
        .await
        .map_err(|_| fail(ErrorKind::Internal))?
        .is_some();
    let job =
        if ai { new_job } else { new_job_without_ai }(user, project.id, project.generation, &sha);
    // One transaction holds the Project while the job is added, so a block committed during
    // the GitHub calls refuses the job. A block that waits for this transaction may miss the
    // new row when it cancels jobs; the job's own fence then refuses the old generation.
    let mut tx = state.pool.begin().await.map_err(internal)?;
    if guard_project(&mut tx, user, project.id, project.generation)
        .await
        .map_err(internal)?
        .is_none()
    {
        drop(tx);
        let kind = match access_project(&state.pool, user, project.id)
            .await
            .map_err(internal)?
        {
            Access::DeletionPending => ErrorKind::DeletionPending,
            Access::NotFound => ErrorKind::NotFound,
            Access::Revoked | Access::Granted(_) => ErrorKind::Forbidden,
        };
        return Err(fail(kind));
    }
    let started = jobs::enqueue(&mut *tx, &job)
        .await
        .map_err(internal)?
        .is_some();
    tx.commit().await.map_err(internal)?;
    let mut response = (
        StatusCode::ACCEPTED,
        Json(Started {
            target_sha: sha,
            ai,
            started,
        }),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(with_cookies(response, vec![]))
}
