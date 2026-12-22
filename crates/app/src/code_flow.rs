//! `GET /projects/{project_id}/features/{feature_id}/flow` (#272, contracts/code-flow.md v1).
//!
//! The owner check of `GET /projects/{project_id}` runs first (`projects::owned_derived_project`,
//! 5-minute user access window), then the feature candidate is read under `guard_project` with
//! the generation it pinned; a change in between is answered from the Project's new state (as
//! the learning paths read). `feature_id` is the candidate's stable id `feature:<uuid>`; anything
//! else, an unknown or non-feature id, an `insufficient` feature or no published analysis is a
//! uniform 404.
//! The flow is the candidate's `detail.flow` (#502). Names, step text and paths are untrusted
//! repository-derived text: sent only to the owner, never logged. Every response has `no-store`.
use std::sync::Arc;

use axum::{
    Extension,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use unfolding_adapters::analysis_review::{FeatureFlow, feature_flow};
use unfolding_domain::analysis::review::EvidenceLevel;
use unfolding_domain::installation_token::InstallationTokenProvider;
use uuid::Uuid;

use crate::analysis_review::{changed, no_store_header};
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::projects::{ProjectState, no_store, owned_derived_project};

const CONTRACT_VERSION: &str = "code-flow/1";
const SCOPE: &str = "기능 매퍼 입력 한도 안의 파일";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Params {
    snapshot: Option<String>,
}

#[derive(Deserialize)]
struct Detail {
    /// Rows stored before #554 lack this and `cites_declaration`: read as 0 and false.
    #[serde(default)]
    dropped: u64,
    #[serde(default)]
    flow: Vec<Option<Step>>,
}

#[derive(Deserialize)]
struct Step {
    step: String,
    evidence: Vec<Ref>,
}

#[derive(Deserialize)]
struct Ref {
    path: String,
    blob_sha: String,
    lines: (u32, u32),
    #[serde(default)]
    cites_declaration: bool,
}

pub(crate) async fn read<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    Path((project, feature)): Path<(String, String)>,
    params: Result<Query<Params>, QueryRejection>,
) -> Response {
    no_store_header(respond(&state, &id, &headers, &project, &feature, params).await)
}

async fn respond<P: InstallationTokenProvider + Send + Sync + 'static>(
    state: &ProjectState<P>,
    id: &RequestId,
    headers: &HeaderMap,
    project: &str,
    feature: &str,
    params: Result<Query<Params>, QueryRejection>,
) -> Response {
    let fail = |kind| ApiError::new(kind, id.clone()).into_response();
    let mut project = match owned_derived_project(state, id, headers, project).await {
        Ok(project) => project,
        Err(error) => return *error,
    };
    let Ok(Query(Params { snapshot })) = params else {
        return fail(ErrorKind::InvalidRequest);
    };
    let Ok(snapshot) = snapshot.as_deref().map(Uuid::parse_str).transpose() else {
        return fail(ErrorKind::InvalidRequest);
    };
    // Malformed ids answer like unknown ones, after the owner check (contract: one 404).
    let well_formed = feature
        .strip_prefix("feature:")
        .is_some_and(|rest| Uuid::parse_str(rest).is_ok());
    if !well_formed {
        return fail(ErrorKind::NotFound);
    }
    let mut retried = false;
    let found = loop {
        let (owner, pid, generation) = (project.owner_id, project.id, project.generation);
        match feature_flow(&state.pool, owner, pid, generation, feature, snapshot).await {
            Ok(Some(found)) => break found,
            Ok(None) => {}
            Err(_) => return fail(ErrorKind::Internal),
        }
        match changed(state, &project, retried).await {
            Ok(current) => (project, retried) = (current, true),
            Err(kind) => return fail(kind),
        }
    };
    let Some(flow) = found.filter(|f| f.evidence != EvidenceLevel::Insufficient) else {
        return fail(ErrorKind::NotFound);
    };
    match view(&project.id, &project.selected_branch, feature, flow) {
        Some(body) => no_store(body),
        None => fail(ErrorKind::Internal),
    }
}

/// The contract body; `None` if the stored `detail` is not the #502 shape.
fn view(project: &Uuid, branch: &str, feature: &str, flow: FeatureFlow) -> Option<Value> {
    let detail: Detail = serde_json::from_value(flow.detail).ok()?;
    let sha = flow.target_sha;
    let gaps = detail.flow.iter().filter(|s| s.is_none()).count();
    let steps: Vec<Value> = detail
        .flow
        .into_iter()
        .enumerate()
        .map(|(order, step)| {
            // ponytail: no stored step ids yet; `<feature_id>/<order>` is stable within a snapshot.
            let step_id = format!("{feature}/{order}");
            let Some(step) = step else {
                return json!({ "step_id": step_id, "order": order, "kind": "gap" });
            };
            let confirmed =
                !step.evidence.is_empty() && step.evidence.iter().all(|r| r.cites_declaration);
            let refs: Vec<Value> = step
                .evidence
                .into_iter()
                .map(|r| {
                    json!({
                        "commit_sha": sha, "path": r.path, "blob_sha": r.blob_sha,
                        "start_line": r.lines.0, "end_line": r.lines.1,
                        // Current policy (#272): symbol and excerpt are not stored.
                        "symbol": null, "cites_declaration": r.cites_declaration, "excerpt": null,
                    })
                })
                .collect();
            json!({
                "step_id": step_id, "order": order, "kind": "step",
                "title": step.step,
                "evidence": if confirmed { "confirmed" } else { "inferred" }, "refs": refs,
                "target_id": step_id,
                "role": null, "does": null, "inputs": [], "outputs": [], "edge_in": null,
                "branches": [], "module": null, "async_before": null, "loop": null,
                "stop_after": null,
            })
        })
        .collect();
    let level = match flow.evidence {
        EvidenceLevel::Direct => "direct",
        _ => "partial",
    };
    Some(json!({
        "contract_version": CONTRACT_VERSION,
        "project_id": project.to_string(),
        "feature_id": feature,
        "snapshot": {
            "snapshot_id": flow.snapshot_id.to_string(), "target_sha": sha, "branch": branch,
            "state": if flow.current { "current" } else { "stale" },
        },
        "feature": { "name": flow.name, "level": level },
        "coverage": {
            "state": if gaps == 0 && detail.dropped == 0 { "complete" } else { "partial" },
            "omitted_steps": gaps,
            "dropped_refs": detail.dropped,
            "scope": SCOPE,
        },
        "steps": steps,
    }))
}
