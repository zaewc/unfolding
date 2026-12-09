//! #62 변경 영향 범위 (impact-set-v1).
//!
//! 순수 함수만 둔다. 계약과 사례는 `tests/fixtures/analysis/impact/`에 있다.
//! 파일(모듈) 단위로 역의존을 끝까지 따라간다. 심볼 단위로 좁히지 않는다: #37 graph의 심볼에는
//! 선언 줄만 있어 파일 안의 어느 심볼이 바뀌었는지 알 수 없다. 영향 없음을 증명할 수 없으면 넣는다.
//! stale 표시와 재생성 정책은 #63이 맡는다.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::analysis::extraction::graph::ModuleGraph;

pub const CONTRACT_VERSION: &str = "impact-set-v1";

/// 영향 계산에 필요한 graph 부분. `edges`는 `from`이 `to`를 import한다는 뜻이다.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Graph {
    pub modules: Vec<String>,
    pub edges: Vec<GraphEdge>,
    /// 해석하지 못한 import가 있는 모듈. 이 모듈은 영향 없음을 증명할 수 없다.
    pub unsupported: Vec<Unresolved>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Unresolved {
    pub from: String,
    pub reason: String,
}

impl Graph {
    /// #37 graph에서 만든다. `modules`는 graph를 만들 때 쓴 inventory 경로다.
    /// graph의 `unsupported`는 이유와 상관없이 모두 "해석 못함"으로 본다(보수적).
    pub fn from_module_graph(graph: &ModuleGraph, modules: &[&str]) -> Self {
        Self {
            modules: modules.iter().map(|m| (*m).to_owned()).collect(),
            edges: graph
                .edges
                .iter()
                .map(|e| GraphEdge {
                    from: e.from.clone(),
                    to: e.to.clone(),
                })
                .collect(),
            unsupported: graph
                .unsupported
                .iter()
                .map(|u| Unresolved {
                    from: u.file.clone(),
                    reason: serde_json::to_value(u.reason)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default(),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceKind {
    Feature,
    Technology,
    Lesson,
}

/// 기능·기술·레슨 하나가 가리키는 모듈들.
#[derive(Debug, Clone, Deserialize)]
pub struct Reference {
    pub kind: ReferenceKind,
    pub id: String,
    pub modules: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Change {
    pub path: String,
    pub change: ChangeKind,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Config {
    /// 파일 이름에 맞으면 프로젝트 전체에 영향을 주는 변경이다. `*`만 와일드카드다.
    pub project_wide_patterns: Vec<String>,
}

/// 한 모듈이 여러 사유에 해당하면 앞의 것을 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Changed,
    ImportsChanged,
    ImportTargetDeleted,
    TransitiveImport,
    PossiblyImpactedUnresolved,
    ProjectWide,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Impacted {
    pub path: String,
    pub reason: Reason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ImpactSet {
    pub project_wide: bool,
    /// 변경 → 직접 importer → 전이 importer 순서이고, 같은 단계 안에서는 경로순이다.
    /// 해석 못한 모듈은 맨 뒤다.
    pub impacted_modules: Vec<Impacted>,
    /// 삭제된 파일. 영향 집합 자체에는 넣지 않는다.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deleted: Vec<String>,
    pub features: Vec<String>,
    pub technologies: Vec<String>,
    pub lessons: Vec<String>,
    /// 해석 못한 import가 있어 결과가 불완전하다. 프로젝트 전체 변경이면 모두 넣었으므로 `false`다.
    pub partial: bool,
}

pub fn impact(
    config: &Config,
    graph: &Graph,
    references: &[Reference],
    changed: &[Change],
) -> ImpactSet {
    let deleted: BTreeSet<&str> = changed
        .iter()
        .filter(|c| c.change == ChangeKind::Deleted)
        .map(|c| c.path.as_str())
        .collect();
    let project_wide = changed.iter().any(|c| {
        let name = c.path.rsplit('/').next().unwrap_or(&c.path);
        config.project_wide_patterns.iter().any(|p| glob(p, name))
    });
    let mut impacted = Vec::new();
    if project_wide {
        let all: BTreeSet<&str> = graph
            .modules
            .iter()
            .map(String::as_str)
            .filter(|m| !deleted.contains(m))
            .collect();
        impacted.extend(all.into_iter().map(|m| (m, Reason::ProjectWide)));
    } else {
        closure(graph, changed, &deleted, &mut impacted);
    }
    let definite: HashSet<&str> = impacted
        .iter()
        .filter(|(_, r)| *r != Reason::PossiblyImpactedUnresolved)
        .map(|(m, _)| *m)
        .collect();
    let ids = |kind: ReferenceKind| -> Vec<String> {
        references
            .iter()
            .filter(|r| r.kind == kind && r.modules.iter().any(|m| definite.contains(m.as_str())))
            .map(|r| r.id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    ImpactSet {
        project_wide,
        impacted_modules: impacted
            .iter()
            .map(|(path, reason)| Impacted {
                path: (*path).to_owned(),
                reason: *reason,
            })
            .collect(),
        deleted: deleted.iter().map(|d| (*d).to_owned()).collect(),
        features: ids(ReferenceKind::Feature),
        technologies: ids(ReferenceKind::Technology),
        lessons: ids(ReferenceKind::Lesson),
        partial: !project_wide && !graph.unsupported.is_empty(),
    }
}

/// 변경 모듈에서 역의존을 단계별로 따라간다. 사이클은 한 번만 방문한다.
fn closure<'g>(
    graph: &'g Graph,
    changed: &'g [Change],
    deleted: &BTreeSet<&'g str>,
    out: &mut Vec<(&'g str, Reason)>,
) {
    let mut importers: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for e in &graph.edges {
        importers
            .entry(e.to.as_str())
            .or_default()
            .insert(e.from.as_str());
    }
    let importers_of = |m: &str| importers.get(m).into_iter().flatten().copied();
    // 삭제된 파일은 영향 집합에 넣지 않으므로 처음부터 방문한 것으로 둔다.
    let mut seen: HashSet<&str> = deleted.iter().copied().collect();
    let changed_modules: BTreeSet<&str> = changed
        .iter()
        .filter(|c| c.change != ChangeKind::Deleted)
        .map(|c| c.path.as_str())
        .collect();
    for m in &changed_modules {
        if seen.insert(*m) {
            out.push((*m, Reason::Changed));
        }
    }
    // 다음 단계는 직접 importer다. 삭제 파일의 importer도 같은 단계다.
    let mut level: BTreeMap<&str, Reason> = BTreeMap::new();
    let sources = changed_modules
        .iter()
        .map(|m| (*m, Reason::ImportsChanged))
        .chain(deleted.iter().map(|d| (*d, Reason::ImportTargetDeleted)));
    for (m, reason) in sources {
        for i in importers_of(m).filter(|i| !seen.contains(i)) {
            let r = level.entry(i).or_insert(reason);
            *r = (*r).min(reason);
        }
    }
    while !level.is_empty() {
        for (m, reason) in &level {
            if seen.insert(*m) {
                out.push((*m, *reason));
            }
        }
        level = level
            .keys()
            .flat_map(|m| importers_of(m))
            .filter(|i| !seen.contains(i))
            .map(|i| (i, Reason::TransitiveImport))
            .collect();
    }
    let unresolved: BTreeSet<&str> = graph
        .unsupported
        .iter()
        .map(|u| u.from.as_str())
        .filter(|m| !seen.contains(m))
        .collect();
    out.extend(
        unresolved
            .into_iter()
            .map(|m| (m, Reason::PossiblyImpactedUnresolved)),
    );
}

/// `*`만 와일드카드인 단순 glob.
fn glob(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        let Some(i) = rest.find(part) else {
            return false;
        };
        rest = &rest[i + part.len()..];
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::analysis::extraction::graph::{Edge, EdgeKind, Unsupported, UnsupportedReason};

    const CASES: &str = include_str!("../../../../../tests/fixtures/analysis/impact/cases.json");

    #[derive(Deserialize)]
    struct Fixture {
        contract_version: String,
        config: Config,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        id: String,
        input: Input,
        expected: Value,
    }

    #[derive(Deserialize)]
    struct Input {
        graph: Graph,
        references: Vec<Reference>,
        changed: Vec<Change>,
    }

    #[test]
    fn fixture_cases_match_expected() {
        let fixture: Fixture = serde_json::from_str(CASES).expect("cases.json");
        assert_eq!(fixture.contract_version, CONTRACT_VERSION);
        assert!(!fixture.cases.is_empty());
        for case in &fixture.cases {
            let got = impact(
                &fixture.config,
                &case.input.graph,
                &case.input.references,
                &case.input.changed,
            );
            let got = serde_json::to_value(got).expect("serialize");
            assert_eq!(got, case.expected, "case {}", case.id);
        }
    }

    fn change(path: &str, change: ChangeKind) -> Change {
        Change {
            path: path.to_owned(),
            change,
        }
    }

    #[test]
    fn deleted_importers_propagate_and_the_stronger_reason_wins() {
        let graph = Graph {
            modules: ["a.ts", "b.ts", "c.ts", "old.ts"]
                .map(String::from)
                .to_vec(),
            edges: [("a.ts", "old.ts"), ("a.ts", "c.ts"), ("b.ts", "a.ts")]
                .map(|(from, to)| GraphEdge {
                    from: from.to_owned(),
                    to: to.to_owned(),
                })
                .to_vec(),
            unsupported: Vec::new(),
        };
        let out = impact(
            &Config::default(),
            &graph,
            &[],
            &[
                change("old.ts", ChangeKind::Deleted),
                change("c.ts", ChangeKind::Modified),
            ],
        );
        let got: Vec<_> = out
            .impacted_modules
            .iter()
            .map(|i| (i.path.as_str(), i.reason))
            .collect();
        // a.ts는 바뀐 c.ts와 삭제된 old.ts를 모두 import한다. 앞선 사유를 쓴다.
        assert_eq!(
            got,
            [
                ("c.ts", Reason::Changed),
                ("a.ts", Reason::ImportsChanged),
                ("b.ts", Reason::TransitiveImport),
            ]
        );
        assert_eq!(out.deleted, ["old.ts"]);
    }

    #[test]
    fn nested_manifest_is_project_wide_and_unresolved_does_not_make_it_partial() {
        let config = Config {
            project_wide_patterns: vec!["package.json".into(), "tsconfig*.json".into()],
        };
        let graph = Graph {
            modules: vec!["b.ts".into(), "a.ts".into()],
            edges: Vec::new(),
            unsupported: vec![Unresolved {
                from: "a.ts".into(),
                reason: "dynamic_import_unresolved".into(),
            }],
        };
        for path in ["apps/web/package.json", "tsconfig.base.json"] {
            let out = impact(&config, &graph, &[], &[change(path, ChangeKind::Modified)]);
            assert!(out.project_wide, "{path}");
            assert!(!out.partial);
            assert_eq!(out.impacted_modules.len(), 2);
        }
    }

    #[test]
    fn possibly_impacted_modules_do_not_reach_references() {
        let graph = Graph {
            modules: vec!["x.ts".into(), "dyn.ts".into()],
            edges: Vec::new(),
            unsupported: vec![Unresolved {
                from: "dyn.ts".into(),
                reason: "dynamic_import_unresolved".into(),
            }],
        };
        let refs = [Reference {
            kind: ReferenceKind::Lesson,
            id: "lesson-dyn".into(),
            modules: vec!["dyn.ts".into()],
        }];
        let out = impact(
            &Config::default(),
            &graph,
            &refs,
            &[change("x.ts", ChangeKind::Modified)],
        );
        assert!(out.partial);
        assert!(out.lessons.is_empty());
    }

    #[test]
    fn module_graph_converts_edges_and_unsupported() {
        let module_graph = ModuleGraph {
            edges: vec![Edge {
                from: "src/a.ts".into(),
                line: 1,
                to: "src/b.ts".into(),
                kind: EdgeKind::Static,
                symbols: Vec::new(),
            }],
            unsupported: vec![Unsupported {
                file: "src/c.ts".into(),
                line: Some(3),
                reason: UnsupportedReason::NonLiteralSpecifier,
                detail: None,
            }],
            ..ModuleGraph::default()
        };
        let graph = Graph::from_module_graph(&module_graph, &["src/a.ts", "src/b.ts", "src/c.ts"]);
        let out = impact(
            &Config::default(),
            &graph,
            &[],
            &[change("src/b.ts", ChangeKind::Modified)],
        );
        let got: Vec<_> = out
            .impacted_modules
            .iter()
            .map(|i| (i.path.as_str(), i.reason))
            .collect();
        assert_eq!(
            got,
            [
                ("src/b.ts", Reason::Changed),
                ("src/a.ts", Reason::ImportsChanged),
                ("src/c.ts", Reason::PossiblyImpactedUnresolved),
            ]
        );
        assert_eq!(graph.unsupported[0].reason, "non_literal_specifier");
    }

    #[test]
    fn glob_matches_star_only() {
        assert!(glob("package.json", "package.json"));
        assert!(!glob("package.json", "package.json5"));
        assert!(glob("tsconfig*.json", "tsconfig.json"));
        assert!(glob("tsconfig*.json", "tsconfig.app.json"));
        assert!(!glob("tsconfig*.json", "tsconfig.ts"));
        assert!(glob("*.lock", "Cargo.lock"));
        assert!(!glob("a*a", "a"));
    }
}
