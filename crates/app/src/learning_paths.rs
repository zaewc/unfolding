//! `GET /projects/{project_id}/learning-paths` (#434, contracts/learning-paths.md v1).
//!
//! The owner check of `GET /projects/{project_id}` runs first (`projects::owned_derived_project`, 5-minute user access window, #498),
//! then paths and progress are read under `guard_project` with the generation it pinned;
//! a change in between is answered from the Project's new state (403, 404 or 503).
//! 200 body: the current published snapshot's paths (feature first, then by subject),
//! module links, and the session user's concept progress. Every response, errors
//! included, has `Cache-Control: no-store`. No evidence, file path, lesson or code text
//! is sent or logged.
use std::sync::Arc;

use axum::{
    Extension,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use unfolding_adapters::learning_paths;
use unfolding_adapters::projects::{Access, access_project};
use unfolding_domain::installation_token::InstallationTokenProvider;
use unfolding_domain::learning::path::{ModuleRole, PathModule};
use unfolding_domain::learning::progress::{ModuleLinks, completed_concepts, module_links};

use crate::error::{ApiError, ErrorKind, RequestId};
use crate::projects::{ProjectState, no_store, owned_derived_project};

const CONTRACT_VERSION: u32 = 1;

#[derive(Serialize)]
struct PathsView {
    contract_version: u32,
    project_id: String,
    generation: i64,
    snapshot_id: Option<String>,
    target_sha: Option<String>,
    paths: Vec<PathView>,
    progress: ProgressView,
}

#[derive(Serialize)]
struct PathView {
    kind: &'static str,
    subject: String,
    catalog_version: u32,
    modules: Vec<ModuleView>,
}

#[derive(Serialize)]
struct ModuleView {
    concept: String,
    role: ModuleRole,
    prerequisites: Vec<String>,
    links: LinksView,
}

#[derive(Serialize)]
struct LinksView {
    features: Vec<String>,
    technologies: Vec<String>,
}

#[derive(Serialize)]
struct ProgressView {
    completed_concepts: Vec<String>,
    needs_reverification: Vec<String>,
}

pub(crate) async fn read<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Response {
    // Every answer, errors included, is per user: never cached.
    let mut response = respond(&state, &id, &headers, &project).await;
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
) -> Response {
    let mut project = match owned_derived_project(state, id, headers, project).await {
        Ok(project) => project,
        Err(error) => return *error,
    };
    let fail = |kind| ApiError::new(kind, id.clone()).into_response();
    let mut retried = false;
    let mut learning = loop {
        let pinned = (project.owner_id, project.id, project.generation);
        match learning_paths::read(&state.pool, pinned.0, pinned.1, pinned.2).await {
            Ok(Some(learning)) => break learning,
            Ok(None) => {}
            Err(_) => return fail(ErrorKind::Internal),
        }
        // The Project changed after the owner check: answer as the table says for its new
        // state. Still granted under a new generation (e.g. reactivated in between, which
        // re-verifies access itself): read once more with it.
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
    // Byte order, independent of the database collation.
    learning
        .features
        .sort_by(|a, b| a.feature_id.cmp(&b.feature_id));
    learning
        .technologies
        .sort_by(|a, b| a.technology.cmp(&b.technology));

    let modules = |modules: Vec<PathModule>| -> Vec<ModuleView> {
        modules
            .into_iter()
            .map(|m| {
                let ModuleLinks {
                    features,
                    technologies,
                    ..
                } = module_links(&m.concept, &learning.features, &learning.technologies);
                ModuleView {
                    concept: m.concept,
                    role: m.role,
                    prerequisites: m.prerequisites,
                    links: LinksView {
                        features,
                        technologies,
                    },
                }
            })
            .collect()
    };
    let features = learning.features.iter().cloned().map(|p| PathView {
        kind: "feature",
        subject: p.feature_id,
        catalog_version: p.catalog_version,
        modules: modules(p.modules),
    });
    let technologies = learning.technologies.iter().cloned().map(|p| PathView {
        kind: "technology",
        subject: p.technology,
        catalog_version: p.catalog_version,
        modules: modules(p.modules),
    });
    let paths = features.chain(technologies).collect();
    let progress = ProgressView {
        completed_concepts: completed_concepts(&learning.progress).into_iter().collect(),
        needs_reverification: learning
            .progress
            .iter()
            .filter(|(_, p)| p.needs_reverification())
            .map(|(concept, _)| concept.clone())
            .collect(),
    };
    let (snapshot_id, target_sha) = learning
        .snapshot
        .clone()
        .map(|(id, sha)| (id.to_string(), sha))
        .unzip();
    no_store(PathsView {
        contract_version: CONTRACT_VERSION,
        project_id: project.id.to_string(),
        generation: project.generation,
        snapshot_id,
        target_sha,
        paths,
        progress,
    })
}
