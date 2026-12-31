//! `GET /projects/{project_id}/overview` (#54, contracts/project-overview.md v1).
//!
//! Same owner check as the learning-paths read (`owned_derived_project`, 5-minute user
//! access window), then candidates and paths are read in one guarded transaction pinned
//! to the generation of that check; a change in between is answered from the Project's
//! new state. Nodes are the published candidates plus the modules of the published paths;
//! edges are `learns` (path subject to its modules) and `prerequisite`. Both are marked
//! `verified: false`, because no stored result confirms the relation itself. No `uses`
//! edge and no `stale` coverage are produced until their sources exist (the contract says
//! missing analysis is never guessed). `display_name` is the stored GitHub `owner/name`
//! (#651): the access check already reads the repository from GitHub, so the stored name is
//! refreshed from that reply first, and stays `null` when there is none. Names are
//! repository-derived text: never logged, sent only to the owner, `no-store` everywhere.
use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{
    Extension,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use unfolding_adapters::github_repositories::DERIVED_ACCESS_FRESH_SECS;
use unfolding_adapters::project_names;
use unfolding_adapters::project_overview::{OverviewData, read};
use unfolding_domain::analysis::review::{CandidateKind, EvidenceLevel};
use unfolding_domain::installation_token::InstallationTokenProvider;
use unfolding_domain::learning::path::PathModule;

use crate::analysis_review::changed;
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::projects::{ProjectState, no_store, owned_project_within};

const CONTRACT_VERSION: u32 = 1;

#[derive(Serialize)]
struct OverviewView {
    contract_version: u32,
    project_id: String,
    generation: i64,
    display_name: Option<String>,
    snapshot_id: Option<String>,
    target_sha: Option<String>,
    coverage: Option<&'static str>,
    nodes: Vec<NodeView>,
    edges: Vec<EdgeView>,
}

#[derive(Serialize, Debug, PartialEq)]
struct NodeView {
    id: String,
    kind: &'static str,
    name: String,
    summary: String,
    evidence: EvidenceLevel,
    references: u32,
}

#[derive(Serialize, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EdgeView {
    from: String,
    to: String,
    relation: &'static str,
    verified: bool,
}

pub(crate) async fn get<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<ProjectState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Response {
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
    let checked = owned_project_within(state, id, headers, project, DERIVED_ACCESS_FRESH_SECS);
    let (mut project, name) = match checked.await {
        Ok(checked) => checked,
        Err(error) => return *error,
    };
    let fail = |kind| ApiError::new(kind, id.clone()).into_response();
    if let Some(name) = name {
        let (owner, pid, generation) = (project.owner_id, project.id, project.generation);
        // A refused write means the Project just changed; the read below answers that.
        if project_names::store(&state.pool, owner, pid, generation, &name)
            .await
            .is_err()
        {
            return fail(ErrorKind::Internal);
        }
    }
    let mut retried = false;
    let data = loop {
        let (owner, pid, generation) = (project.owner_id, project.id, project.generation);
        match read(&state.pool, owner, pid, generation).await {
            Ok(Some(data)) => break data,
            Ok(None) => {}
            Err(_) => return fail(ErrorKind::Internal),
        }
        match changed(state, &project, retried).await {
            Ok(current) => (project, retried) = (current, true),
            Err(kind) => return fail(kind),
        }
    };
    match view(project.id, project.generation, data) {
        Some(view) => no_store(view),
        // Colliding node ids: the published result is structurally damaged, not empty.
        None => fail(ErrorKind::Internal),
    }
}

fn view(project_id: uuid::Uuid, generation: i64, data: OverviewData) -> Option<OverviewView> {
    let OverviewData {
        display_name,
        snapshot,
        candidates,
        features,
        technologies,
    } = data;
    let mut nodes: Vec<NodeView> = candidates
        .into_iter()
        .map(|c| NodeView {
            id: c.id,
            kind: match c.kind {
                CandidateKind::Feature => "feature",
                CandidateKind::Technology => "technology",
            },
            name: c.name,
            summary: String::new(),
            evidence: c.evidence,
            references: c.references,
        })
        .collect();
    let mut edges = Vec::new();
    let mut modules: BTreeMap<String, ()> = BTreeMap::new();
    let mut add = |subject: &str, path: &[PathModule]| {
        for module in path {
            modules.insert(module.concept.clone(), ());
            edges.push(EdgeView {
                from: subject.to_owned(),
                to: module.concept.clone(),
                relation: "learns",
                verified: false,
            });
            for before in &module.prerequisites {
                edges.push(EdgeView {
                    from: before.clone(),
                    to: module.concept.clone(),
                    relation: "prerequisite",
                    verified: false,
                });
            }
        }
    };
    for p in &features {
        add(&p.feature_id, &p.modules);
    }
    for p in &technologies {
        add(&p.technology, &p.modules);
    }
    // A catalog module without code evidence is insufficient with no references.
    nodes.extend(modules.into_keys().map(|concept| NodeView {
        name: concept.clone(),
        id: concept,
        kind: "module",
        summary: String::new(),
        evidence: EvidenceLevel::Insufficient,
        references: 0,
    }));
    // Ids are unique across kinds in one publication.
    let mut seen = std::collections::BTreeSet::new();
    if !nodes.iter().all(|n| seen.insert(n.id.as_str())) {
        return None;
    }
    edges.sort();
    edges.dedup();
    let published = snapshot.is_some();
    Some(OverviewView {
        contract_version: CONTRACT_VERSION,
        project_id: project_id.to_string(),
        generation,
        display_name,
        snapshot_id: snapshot.as_ref().map(|(id, _)| id.to_string()),
        target_sha: snapshot.map(|(_, sha)| sha),
        coverage: published.then_some("partial"),
        nodes,
        edges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use unfolding_domain::analysis::review::Candidate;
    use unfolding_domain::learning::path::{FeaturePath, ModuleRole};

    fn module(concept: &str, prerequisites: &[&str]) -> PathModule {
        PathModule {
            concept: concept.into(),
            role: ModuleRole::Evidenced,
            evidence: vec![],
            prerequisites: prerequisites.iter().map(|s| (*s).into()).collect(),
        }
    }

    fn data(features: Vec<FeaturePath>, ids: &[&str]) -> OverviewData {
        OverviewData {
            display_name: None,
            snapshot: Some((uuid::Uuid::max(), "a".repeat(40))),
            candidates: ids
                .iter()
                .map(|id| Candidate {
                    id: (*id).into(),
                    kind: CandidateKind::Feature,
                    name: (*id).into(),
                    evidence: EvidenceLevel::Direct,
                    references: 2,
                })
                .collect(),
            features,
            technologies: vec![],
        }
    }

    #[test]
    fn an_unpublished_project_has_no_nodes_and_no_coverage() {
        let empty = OverviewData {
            display_name: None,
            snapshot: None,
            candidates: vec![],
            features: vec![],
            technologies: vec![],
        };
        let v = view(uuid::Uuid::nil(), 1, empty).unwrap();
        assert!(v.nodes.is_empty() && v.edges.is_empty());
        assert_eq!((v.coverage, v.snapshot_id), (None, None));
    }

    #[test]
    fn paths_become_module_nodes_and_unverified_edges() {
        let path = FeaturePath {
            feature_id: "f1".into(),
            catalog_version: 1,
            modules: vec![module("http", &[]), module("auth", &["http"])],
        };
        let v = view(uuid::Uuid::nil(), 3, data(vec![path], &["f1"])).unwrap();
        let ids: Vec<_> = v.nodes.iter().map(|n| (n.id.as_str(), n.kind)).collect();
        assert_eq!(
            ids,
            [("f1", "feature"), ("auth", "module"), ("http", "module")]
        );
        let module_node = v.nodes.iter().find(|n| n.id == "http").unwrap();
        assert_eq!(
            (module_node.evidence, module_node.references),
            (EvidenceLevel::Insufficient, 0)
        );
        let edges: Vec<_> = v
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str(), e.relation))
            .collect();
        assert_eq!(
            edges,
            [
                ("f1", "auth", "learns"),
                ("f1", "http", "learns"),
                ("http", "auth", "prerequisite")
            ]
        );
        assert!(v.edges.iter().all(|e| !e.verified));
        assert_eq!((v.coverage, v.generation), (Some("partial"), 3));
    }

    #[test]
    fn colliding_node_ids_are_a_damaged_result() {
        let path = FeaturePath {
            feature_id: "f1".into(),
            catalog_version: 1,
            modules: vec![module("f1", &[])],
        };
        assert!(view(uuid::Uuid::nil(), 1, data(vec![path], &["f1"])).is_none());
    }
}
