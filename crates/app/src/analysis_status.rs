//! `GET /projects/{project_id}/analysis` (#69): the state of the newest initial analysis, so
//! the owner learns that it waits for an AI limit and when it resumes.
//!
//! Same session, owner and live access checks as `GET /projects/{project_id}`. The body holds
//! no result of the analysis, so the 15-minute user access window of Project state applies
//! (#498): a wait outlasts the 5 minutes that derived data allows. 200 `{run}` with `no-store`; `run` is null when the
//! Project was not analyzed since it was created or reconnected. Job error codes are mapped to
//! the public reasons below and never returned as they are.

use std::sync::Arc;

use axum::{
    Extension,
    extract::{Path, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use unfolding_adapters::jobs::{self, Latest};
use unfolding_domain::installation_token::InstallationTokenProvider;

use crate::analysis_initial::JOB_KIND;
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::projects::{ProjectState, no_store, owned_project};

#[derive(Serialize)]
struct StatusView {
    run: Option<RunView>,
}

#[derive(Debug, Serialize, PartialEq)]
struct RunView {
    target_sha: String,
    /// Whether this analysis may use AI (chosen when it was started).
    ai: bool,
    state: &'static str,
    /// Why a queued analysis has not started.
    #[serde(skip_serializing_if = "Option::is_none")]
    wait: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resumes_at: Option<String>,
    /// Why a failed analysis ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<&'static str>,
}

/// A delayed job waits for the reason it last reported; a due one waits for a worker.
fn wait(code: Option<&str>, delayed: bool) -> &'static str {
    match code {
        _ if !delayed => "queue",
        Some("ai_budget_wait") => "budget",
        Some("ai_quota_exhausted") => "daily_limit",
        Some("ai_user_cap_reached") => "user_limit",
        _ => "retry",
    }
}

fn failure(code: Option<&str>) -> &'static str {
    match code.unwrap_or_default() {
        // Also a wait that passed the worker's maximum.
        "ai_budget_wait" | "ai_quota_exhausted" | "ai_user_cap_reached" | "ai_budget_too_small" => {
            "limit"
        }
        "source_archive_too_large"
        | "source_extracted_too_large"
        | "source_file_too_large"
        | "source_too_many_entries"
        | "source_path_too_deep"
        | "manifest_result_too_large"
        | "route_result_too_large"
        | "technology_versions_too_large"
        | "ai_content_invalid" => "scope_exceeded",
        "source_access_denied" | "project_fenced" => "permission_lost",
        "source_commit_not_found" => "commit_not_found",
        "source_provider_unavailable" | "source_rate_limited" => "source_unavailable",
        "source_unsafe_path" | "source_name_collision" | "source_corrupt_archive" => {
            "source_unsupported"
        }
        "code_transfer_consent_required" => "consent_required",
        "ai_output_invalid" => "verification_failed",
        "ai_call_failed" | "ai_rate_limited" | "ai_lane_busy" => "provider_unavailable",
        _ => "internal",
    }
}

fn view(job: Latest) -> Option<RunView> {
    let code = job.last_error.as_deref();
    let state = match job.state.as_str() {
        "running" if job.cancel_requested => "cancel_requested",
        "queued" => "queued",
        "running" => "running",
        "succeeded" => "succeeded",
        "cancelled" => "cancelled",
        _ => "failed",
    };
    Some(RunView {
        target_sha: job.payload["sha"].as_str()?.to_owned(),
        ai: job.payload["without_ai"] != true,
        state,
        wait: (state == "queued").then(|| wait(code, job.resumes_at.is_some())),
        failure: (state == "failed").then(|| failure(code)),
        resumes_at: job.resumes_at,
    })
}

pub(crate) async fn get<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Response {
    let project = match owned_project(&state, &id, &headers, &project).await {
        Ok(project) => project,
        Err(response) => return *response,
    };
    match jobs::latest(
        &state.pool,
        JOB_KIND,
        project.owner_id,
        project.id,
        project.generation,
    )
    .await
    {
        Ok(None) => no_store(StatusView { run: None }),
        // A job without a commit is a broken row, not a missing analysis.
        Ok(Some(job)) => match view(job) {
            Some(run) => no_store(StatusView { run: Some(run) }),
            None => ApiError::new(ErrorKind::Internal, id).into_response(),
        },
        Err(_) => ApiError::new(ErrorKind::Internal, id).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_codes_become_public_reasons() {
        for (code, expected) in [
            ("ai_budget_wait", "budget"),
            ("ai_quota_exhausted", "daily_limit"),
            ("ai_user_cap_reached", "user_limit"),
            ("ai_rate_limited", "retry"),
        ] {
            assert_eq!(wait(Some(code), true), expected);
            // The code of an earlier attempt does not explain a job that is due.
            assert_eq!(wait(Some(code), false), "queue");
        }
        for (code, expected) in [
            ("ai_budget_wait", "limit"),
            ("ai_quota_exhausted", "limit"),
            ("ai_user_cap_reached", "limit"),
            ("ai_budget_too_small", "limit"),
            ("source_archive_too_large", "scope_exceeded"),
            ("route_result_too_large", "scope_exceeded"),
            ("technology_versions_too_large", "scope_exceeded"),
            ("source_access_denied", "permission_lost"),
            ("source_commit_not_found", "commit_not_found"),
            ("source_provider_unavailable", "source_unavailable"),
            ("source_rate_limited", "source_unavailable"),
            ("source_unsafe_path", "source_unsupported"),
            ("code_transfer_consent_required", "consent_required"),
            ("ai_output_invalid", "verification_failed"),
            ("ai_call_failed", "provider_unavailable"),
            ("ai_lane_busy", "provider_unavailable"),
            ("publish_unavailable", "internal"),
            ("lease_expired", "internal"),
        ] {
            assert_eq!(failure(Some(code)), expected, "{code}");
        }
        assert_eq!(failure(Some("ai_user_required")), "internal");
        assert_eq!(failure(None), "internal");
    }
}
