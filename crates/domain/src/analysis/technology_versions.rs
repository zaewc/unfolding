//! #402 실사용 기술에 Manifest의 버전·범위를 붙인다. #44가 검증한 기술(`Claim`)의 근거 import를
//! #401 manifest 결과의 의존성과 이름으로 이어 `declared`·`resolved`·`scope`를 남긴다.
//!
//! 순수 함수다. AI를 부르지 않고 #44 결과를 고치지 않으며, 기술 판정·근거 수준도 바꾸지 않는다.
//! 연결하지 못한 기술은 결과에 넣지 않는다(소비자는 "버전 없음"으로 읽는다). manifest에만 있는
//! 의존성은 기술이 되지 않는다.

use serde::Serialize;

use super::extraction::graph::{External, ModuleGraph};
use super::extraction::manifest::{Dependency, Ecosystem, Manifest, Scope};
use super::interpretation::technology::Claim;
use super::review::EvidenceLevel;

/// `analysis_snapshot_results.stage`.
pub const STAGE: &str = "technology_versions";
/// 결과 형식이나 연결 규칙을 바꾸면 올린다. v2: 항목 키를 후보 안정 ID(`candidate_id`)로 바꿨다.
pub const SCHEMA_VERSION: &str = "technology-versions-v2";

/// 어느 근거 파일의 어느 import로 이어졌는지.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Via {
    pub path: String,
    pub module: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManifestLink {
    pub manifest_path: String,
    pub package: String,
    pub declared: Option<String>,
    pub resolved: Option<String>,
    pub scope: Scope,
    pub via: Via,
}

/// 기술 하나와 이어진 manifest 의존성. `manifest_links`는 비어 있지 않다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TechnologyVersions {
    /// 기술 후보의 안정 ID(`candidate_build::build` 결과). 이름이 같은 기술이 둘이어도 섞이지 않는 키다.
    pub candidate_id: String,
    /// #44 `Claim.name`.
    pub technology: String,
    /// manifest별로 모두 남긴다(모노레포에서 합치지 않는다).
    pub manifest_links: Vec<ManifestLink>,
}

/// 근거 import가 있는 기술(`Direct`·`Partial`)만 manifest 의존성과 이어, 입력 순서대로 돌려준다.
/// 입력은 게시할 기술 후보의 `(안정 ID, Claim)`이다. `build`가 뺀 기술은 넘기지 않는다.
/// 연결 대상 생태계는 npm·Cargo·Go다. Python은 import 이름과 배포 이름이 달라 잇지 않는다.
pub fn link<'c>(
    technologies: impl IntoIterator<Item = (&'c str, &'c Claim)>,
    manifests: &[Manifest],
    dependencies: &[Dependency],
    graph: &ModuleGraph,
) -> Vec<TechnologyVersions> {
    technologies
        .into_iter()
        .filter_map(|(id, claim)| {
            let links = links_of(claim, manifests, dependencies, graph);
            (!links.is_empty()).then(|| TechnologyVersions {
                candidate_id: id.to_owned(),
                technology: claim.name.clone(),
                manifest_links: links,
            })
        })
        .collect()
}

fn links_of(
    claim: &Claim,
    manifests: &[Manifest],
    dependencies: &[Dependency],
    graph: &ModuleGraph,
) -> Vec<ManifestLink> {
    if claim.level == EvidenceLevel::Insufficient {
        return Vec::new();
    }
    let imports = matched_imports(claim, graph);
    let mut links: Vec<ManifestLink> = Vec::new();
    for import in imports {
        let Some(ecosystem) = ecosystem_of(&import.from) else {
            continue;
        };
        let Some(manifest) = governing_manifest(&import.from, ecosystem, manifests) else {
            continue;
        };
        for dep in best_matches(&import.module, ecosystem, &manifest.path, dependencies) {
            let duplicate = links.iter().any(|l| {
                l.manifest_path == dep.manifest_path
                    && l.package == dep.name
                    && l.scope == dep.scope
                    && l.declared == dep.declared
                    && l.resolved == dep.resolved
            });
            if !duplicate {
                links.push(ManifestLink {
                    manifest_path: dep.manifest_path.clone(),
                    package: dep.name.clone(),
                    declared: dep.declared.clone(),
                    resolved: dep.resolved.clone(),
                    scope: dep.scope,
                    via: Via {
                        path: import.from.clone(),
                        module: import.module.clone(),
                    },
                });
            }
        }
    }
    links.sort_by(|a, b| {
        (
            &a.manifest_path,
            &a.package,
            a.scope as u8,
            &a.declared,
            &a.resolved,
        )
            .cmp(&(
                &b.manifest_path,
                &b.package,
                b.scope as u8,
                &b.declared,
                &b.resolved,
            ))
    });
    links
}

/// 비교용 이름: 영숫자만 소문자로. #44 `technology::key`와 같은 규칙이다(그 함수는 비공개이고
/// #44 코드는 고치지 않으므로 같은 규칙을 둔다. 바꾸면 #44와 함께 바꾼다).
fn key(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// 근거 파일의 외부 import 중 기술 이름과 맞은 것. #44가 `Direct`로 본 근거(줄 범위 안)를 먼저 쓰고,
/// 없으면 근거 파일 전체에서 고른다(`Partial`). 이름이 비ASCII를 포함하거나 비면 맞는 것이 없다.
fn matched_imports<'g>(claim: &Claim, graph: &'g ModuleGraph) -> Vec<&'g External> {
    if !claim.name.is_ascii() {
        return Vec::new();
    }
    let name = key(&claim.name);
    if name.is_empty() {
        return Vec::new();
    }
    let pick = |in_range: bool| -> Vec<&'g External> {
        let mut found: Vec<&External> = graph
            .external
            .iter()
            .filter(|import| {
                claim.evidence.iter().any(|reference| {
                    import.from == reference.path
                        && (!in_range
                            || (reference.lines.0..=reference.lines.1).contains(&import.line))
                }) && key(&import.module).contains(&name)
            })
            .collect();
        found.sort_by(|a, b| (&a.from, a.line, &a.module).cmp(&(&b.from, b.line, &b.module)));
        found
    };
    let direct = pick(true);
    if direct.is_empty() {
        pick(false)
    } else {
        direct
    }
}

fn ecosystem_of(path: &str) -> Option<Ecosystem> {
    let ext = path.rsplit_once('.')?.1;
    match ext {
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => Some(Ecosystem::Npm),
        "rs" => Some(Ecosystem::Cargo),
        "go" => Some(Ecosystem::Go),
        _ => None,
    }
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn depth(path: &str) -> usize {
    path.matches('/').count()
}

/// 파일을 관할하는 manifest: 같은 생태계에서 파일의 가장 가까운 상위 디렉터리에 있는 것.
/// 상위에 없으면 가장 얕은 manifest를 쓰되, 얕은 것이 여럿이면 고르지 않는다.
fn governing_manifest<'m>(
    file: &str,
    ecosystem: Ecosystem,
    manifests: &'m [Manifest],
) -> Option<&'m Manifest> {
    let own = || manifests.iter().filter(|m| m.ecosystem == ecosystem);
    let covers = |m: &Manifest| {
        let dir = dir_of(&m.path);
        dir.is_empty() || file.starts_with(&format!("{dir}/"))
    };
    let nearest = own().filter(|m| covers(m)).max_by_key(|m| depth(&m.path));
    if nearest.is_some() {
        return nearest;
    }
    let shallowest = own().map(|m| depth(&m.path)).min()?;
    let mut tied = own().filter(|m| depth(&m.path) == shallowest);
    let first = tied.next()?;
    tied.next().is_none().then_some(first)
}

/// `module`이 `name`과 같거나 `name/`으로 시작하는지. 구간마다 `key`로 비교하므로
/// `react-dom`과 `react_dom`은 같다. 비ASCII 구간이나 빈 구간이 있으면 맞지 않는다.
fn names_match(module: &str, name: &str) -> bool {
    if !module.is_ascii() || !name.is_ascii() {
        return false;
    }
    let want: Vec<String> = name.split('/').map(key).collect();
    let have: Vec<String> = module.split('/').map(key).collect();
    !want.iter().any(String::is_empty)
        && have.len() >= want.len()
        && have.iter().zip(&want).all(|(h, w)| h == w)
}

/// 그 manifest의 의존성 중 `module`과 맞는 것. 맞는 것이 여럿이면 이름 구간이 가장 긴 것만 쓴다
/// (`@a/b`와 `@a/b/c` 중 `@a/b/c/x`는 뒤의 것).
fn best_matches<'d>(
    module: &str,
    ecosystem: Ecosystem,
    manifest_path: &str,
    dependencies: &'d [Dependency],
) -> Vec<&'d Dependency> {
    let matched: Vec<&Dependency> = dependencies
        .iter()
        .filter(|d| {
            d.ecosystem == ecosystem
                && d.manifest_path == manifest_path
                && names_match(module, &d.name)
        })
        .collect();
    let longest = matched.iter().map(|d| d.name.split('/').count()).max();
    matched
        .into_iter()
        .filter(|d| Some(d.name.split('/').count()) == longest)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::extraction::manifest::DependencySource;
    use crate::analysis::interpretation::feature::Reference;

    fn reference(path: &str, lines: (u32, u32)) -> Reference {
        Reference {
            path: path.to_owned(),
            blob_sha: "0".repeat(40),
            lines,
            symbol: None,
            cites_declaration: false,
        }
    }

    fn claim(name: &str, level: EvidenceLevel, evidence: Vec<Reference>) -> Claim {
        Claim {
            name: name.to_owned(),
            text: "uses it".to_owned(),
            level,
            evidence,
            dropped: 0,
        }
    }

    fn manifest(path: &str, ecosystem: Ecosystem) -> Manifest {
        Manifest {
            path: path.to_owned(),
            ecosystem,
            lockfile: None,
        }
    }

    fn dep(
        ecosystem: Ecosystem,
        manifest_path: &str,
        name: &str,
        declared: &str,
        resolved: Option<&str>,
        scope: Scope,
    ) -> Dependency {
        Dependency {
            ecosystem,
            manifest_path: manifest_path.to_owned(),
            name: name.to_owned(),
            declared: Some(declared.to_owned()),
            resolved: resolved.map(str::to_owned),
            scope,
            source: DependencySource::Registry,
        }
    }

    fn external(from: &str, line: u32, module: &str) -> External {
        External {
            from: from.to_owned(),
            line,
            module: module.to_owned(),
        }
    }

    fn graph(external: Vec<External>) -> ModuleGraph {
        ModuleGraph {
            external,
            ..ModuleGraph::default()
        }
    }

    /// 이름이 겹치지 않는 테스트에서는 이름을 후보 ID로 쓴다.
    fn ids(claims: &[Claim]) -> impl Iterator<Item = (&str, &Claim)> {
        claims.iter().map(|claim| (claim.name.as_str(), claim))
    }

    #[test]
    fn a_technology_with_import_evidence_gets_the_version_and_the_proof() {
        let claims = [claim(
            "Express",
            EvidenceLevel::Direct,
            vec![reference("src/app.ts", (1, 3))],
        )];
        let out = link(
            ids(&claims),
            &[manifest("package.json", Ecosystem::Npm)],
            &[dep(
                Ecosystem::Npm,
                "package.json",
                "express",
                "^4.19.0",
                Some("4.19.2"),
                Scope::Runtime,
            )],
            &graph(vec![external("src/app.ts", 2, "express")]),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].technology, "Express");
        let link = &out[0].manifest_links[0];
        assert_eq!(
            (
                link.declared.as_deref(),
                link.resolved.as_deref(),
                link.scope
            ),
            (Some("^4.19.0"), Some("4.19.2"), Scope::Runtime)
        );
        assert_eq!(
            link.via,
            Via {
                path: "src/app.ts".into(),
                module: "express".into()
            }
        );
    }

    #[test]
    fn a_dependency_only_in_the_manifest_is_never_a_technology() {
        // lodash는 manifest에만 있고 #44가 기술로 내지 않았다.
        let out = link(
            ids(&[]),
            &[manifest("package.json", Ecosystem::Npm)],
            &[dep(
                Ecosystem::Npm,
                "package.json",
                "lodash",
                "^4",
                None,
                Scope::Runtime,
            )],
            &graph(vec![external("src/app.ts", 1, "lodash")]),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn insufficient_technologies_and_unmatched_imports_stay_without_a_version() {
        let claims = [
            claim(
                "Express",
                EvidenceLevel::Insufficient,
                vec![reference("src/app.ts", (1, 1))],
            ),
            // import 이름이 기술 이름과 맞지 않는다.
            claim(
                "Redis",
                EvidenceLevel::Direct,
                vec![reference("src/db.ts", (1, 1))],
            ),
            // import 없이 쓰는 기술(`implicit_use`)은 이을 import가 없다.
            claim(
                "TypeScript",
                EvidenceLevel::Partial,
                vec![reference("src/app.ts", (1, 1))],
            ),
        ];
        let out = link(
            ids(&claims),
            &[manifest("package.json", Ecosystem::Npm)],
            &[
                dep(
                    Ecosystem::Npm,
                    "package.json",
                    "express",
                    "^4",
                    None,
                    Scope::Runtime,
                ),
                dep(
                    Ecosystem::Npm,
                    "package.json",
                    "typescript",
                    "^5",
                    None,
                    Scope::Dev,
                ),
            ],
            &graph(vec![
                external("src/app.ts", 1, "express"),
                external("src/db.ts", 1, "pg"),
            ]),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn a_monorepo_keeps_one_link_per_manifest() {
        let claims = [claim(
            "React",
            EvidenceLevel::Direct,
            vec![
                reference("apps/web/src/a.tsx", (1, 1)),
                reference("apps/admin/src/b.tsx", (1, 1)),
            ],
        )];
        let out = link(
            ids(&claims),
            &[
                manifest("package.json", Ecosystem::Npm),
                manifest("apps/web/package.json", Ecosystem::Npm),
                manifest("apps/admin/package.json", Ecosystem::Npm),
            ],
            &[
                dep(
                    Ecosystem::Npm,
                    "package.json",
                    "react",
                    "^17",
                    None,
                    Scope::Dev,
                ),
                dep(
                    Ecosystem::Npm,
                    "apps/web/package.json",
                    "react",
                    "^18.2.0",
                    Some("18.2.0"),
                    Scope::Runtime,
                ),
                dep(
                    Ecosystem::Npm,
                    "apps/admin/package.json",
                    "react",
                    "^19.0.0",
                    Some("19.0.0"),
                    Scope::Runtime,
                ),
            ],
            &graph(vec![
                external("apps/web/src/a.tsx", 1, "react"),
                external("apps/admin/src/b.tsx", 1, "react"),
            ]),
        );
        let links = &out[0].manifest_links;
        // 가까운 manifest만 쓰므로 루트의 react(^17)는 붙지 않는다.
        assert_eq!(
            links
                .iter()
                .map(|l| (l.manifest_path.as_str(), l.declared.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("apps/admin/package.json", Some("^19.0.0")),
                ("apps/web/package.json", Some("^18.2.0"))
            ]
        );
    }

    #[test]
    fn two_technologies_with_the_same_name_keep_their_own_candidate_and_links() {
        let claims = [
            claim(
                "React",
                EvidenceLevel::Direct,
                vec![reference("apps/web/src/a.tsx", (1, 1))],
            ),
            claim(
                "React",
                EvidenceLevel::Direct,
                vec![reference("apps/admin/src/b.tsx", (1, 1))],
            ),
        ];
        let pairs = [
            ("technology:web", &claims[0]),
            ("technology:admin", &claims[1]),
        ];
        let out = link(
            pairs,
            &[
                manifest("apps/web/package.json", Ecosystem::Npm),
                manifest("apps/admin/package.json", Ecosystem::Npm),
            ],
            &[
                dep(
                    Ecosystem::Npm,
                    "apps/web/package.json",
                    "react",
                    "^18",
                    None,
                    Scope::Runtime,
                ),
                dep(
                    Ecosystem::Npm,
                    "apps/admin/package.json",
                    "react",
                    "^19",
                    None,
                    Scope::Runtime,
                ),
            ],
            &graph(vec![
                external("apps/web/src/a.tsx", 1, "react"),
                external("apps/admin/src/b.tsx", 1, "react"),
            ]),
        );
        let keyed: Vec<_> = out
            .iter()
            .map(|t| {
                let paths: Vec<_> = t
                    .manifest_links
                    .iter()
                    .map(|l| l.manifest_path.as_str())
                    .collect();
                (t.candidate_id.as_str(), t.technology.as_str(), paths)
            })
            .collect();
        assert_eq!(
            keyed,
            [
                ("technology:web", "React", vec!["apps/web/package.json"]),
                ("technology:admin", "React", vec!["apps/admin/package.json"]),
            ]
        );
    }

    #[test]
    fn a_file_outside_every_manifest_uses_the_unique_shallowest_one() {
        let claims = [claim(
            "Serde",
            EvidenceLevel::Direct,
            vec![reference("tools/gen.rs", (1, 1))],
        )];
        let deps = [dep(
            Ecosystem::Cargo,
            "Cargo.toml",
            "serde",
            "1",
            Some("1.0.200"),
            Scope::Runtime,
        )];
        let g = graph(vec![external("tools/gen.rs", 1, "serde")]);
        // `crates/a`는 tools/gen.rs의 상위가 아니고, 루트 Cargo.toml은 상위(빈 디렉터리)다.
        let out = link(
            ids(&claims),
            &[manifest("Cargo.toml", Ecosystem::Cargo)],
            &deps,
            &g,
        );
        assert_eq!(out[0].manifest_links[0].manifest_path, "Cargo.toml");
        // 상위 manifest가 없고 가장 얕은 것이 둘이면 잇지 않는다.
        let two = [
            manifest("crates/a/Cargo.toml", Ecosystem::Cargo),
            manifest("crates/b/Cargo.toml", Ecosystem::Cargo),
        ];
        assert!(link(ids(&claims), &two, &deps, &g).is_empty());
        // 얕은 것이 하나면 그것을 쓴다.
        let deps = [dep(
            Ecosystem::Cargo,
            "crates/a/Cargo.toml",
            "serde",
            "1",
            None,
            Scope::Runtime,
        )];
        let one = [
            manifest("crates/a/Cargo.toml", Ecosystem::Cargo),
            manifest("crates/b/nested/Cargo.toml", Ecosystem::Cargo),
        ];
        assert_eq!(
            link(ids(&claims), &one, &deps, &g)[0].manifest_links[0].manifest_path,
            "crates/a/Cargo.toml"
        );
    }

    #[test]
    fn names_compare_by_key_and_by_prefix_segments() {
        assert!(names_match("react_dom", "react-dom"));
        assert!(names_match("@nestjs/core", "@nestjs/core"));
        assert!(names_match(
            "github.com/gin-gonic/gin/render",
            "github.com/gin-gonic/gin"
        ));
        assert!(!names_match(
            "github.com/gin-gonic/gin",
            "github.com/gin-gonic/gin/render"
        ));
        assert!(!names_match("express-session", "express"));
        // 비ASCII는 비교하지 않는다. key가 비거나 다른 이름과 겹치지 않게 한다.
        assert!(!names_match("라이브러리", "라이브러리"));
        assert!(!names_match("react", "reactç"));
        assert!(!names_match("react", ""));
    }

    #[test]
    fn go_links_by_the_module_path_prefix_and_picks_the_longest_name() {
        let claims = [claim(
            "Gin",
            EvidenceLevel::Direct,
            vec![reference("cmd/main.go", (3, 3))],
        )];
        let out = link(
            ids(&claims),
            &[manifest("go.mod", Ecosystem::Go)],
            &[
                dep(
                    Ecosystem::Go,
                    "go.mod",
                    "github.com/gin-gonic/gin",
                    "v1.9.1",
                    Some("v1.9.1"),
                    Scope::Runtime,
                ),
                dep(
                    Ecosystem::Go,
                    "go.mod",
                    "github.com/gin-gonic",
                    "v0.0.1",
                    None,
                    Scope::Runtime,
                ),
            ],
            &graph(vec![external(
                "cmd/main.go",
                3,
                "github.com/gin-gonic/gin/render",
            )]),
        );
        let links = &out[0].manifest_links;
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].package, "github.com/gin-gonic/gin");
    }

    #[test]
    fn python_and_non_ascii_technologies_are_left_without_a_version() {
        let claims = [
            claim(
                "Requests",
                EvidenceLevel::Direct,
                vec![reference("app/main.py", (1, 1))],
            ),
            claim(
                "라이브러리",
                EvidenceLevel::Direct,
                vec![reference("src/a.ts", (1, 1))],
            ),
        ];
        let out = link(
            ids(&claims),
            &[
                manifest("requirements.txt", Ecosystem::Python),
                manifest("package.json", Ecosystem::Npm),
            ],
            &[
                dep(
                    Ecosystem::Python,
                    "requirements.txt",
                    "requests",
                    "==2.31.0",
                    Some("2.31.0"),
                    Scope::Runtime,
                ),
                dep(
                    Ecosystem::Npm,
                    "package.json",
                    "라이브러리",
                    "1",
                    None,
                    Scope::Runtime,
                ),
            ],
            &graph(vec![
                external("app/main.py", 1, "requests"),
                external("src/a.ts", 1, "라이브러리"),
            ]),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn a_direct_claim_uses_only_imports_inside_its_cited_lines() {
        let claims = [claim(
            "Next",
            EvidenceLevel::Direct,
            vec![reference("src/p.ts", (1, 2))],
        )];
        let out = link(
            ids(&claims),
            &[manifest("package.json", Ecosystem::Npm)],
            &[
                dep(
                    Ecosystem::Npm,
                    "package.json",
                    "next",
                    "^14",
                    None,
                    Scope::Runtime,
                ),
                dep(
                    Ecosystem::Npm,
                    "package.json",
                    "nextra",
                    "^3",
                    None,
                    Scope::Runtime,
                ),
            ],
            &graph(vec![
                external("src/p.ts", 2, "next"),
                external("src/p.ts", 40, "nextra"),
            ]),
        );
        assert_eq!(out[0].manifest_links.len(), 1);
        assert_eq!(out[0].manifest_links[0].package, "next");
    }

    #[test]
    fn the_same_dependency_in_two_scopes_keeps_both_and_the_result_is_stable() {
        let claims = [claim(
            "Zod",
            EvidenceLevel::Partial,
            vec![reference("src/s.ts", (1, 9))],
        )];
        let deps = [
            dep(
                Ecosystem::Npm,
                "package.json",
                "zod",
                "^3",
                None,
                Scope::Dev,
            ),
            dep(
                Ecosystem::Npm,
                "package.json",
                "zod",
                "^3",
                None,
                Scope::Runtime,
            ),
        ];
        let g = graph(vec![
            external("src/s.ts", 5, "zod"),
            external("src/s.ts", 7, "zod"),
        ]);
        let out = link(
            ids(&claims),
            &[manifest("package.json", Ecosystem::Npm)],
            &deps,
            &g,
        );
        let scopes: Vec<_> = out[0].manifest_links.iter().map(|l| l.scope).collect();
        assert_eq!(scopes, [Scope::Runtime, Scope::Dev]);
        // 같은 입력은 같은 출력이고 via는 첫 import다.
        assert_eq!(out[0].manifest_links[0].via.module, "zod");
        assert_eq!(
            out,
            link(
                ids(&claims),
                &[manifest("package.json", Ecosystem::Npm)],
                &deps,
                &g
            )
        );
    }

    #[test]
    fn the_same_package_and_scope_with_different_versions_keeps_every_version() {
        // Cargo는 같은 manifest·패키지·scope에 버전이 다른 의존성을 낼 수 있다.
        let claims = [claim(
            "Serde",
            EvidenceLevel::Direct,
            vec![reference("src/lib.rs", (1, 1))],
        )];
        let deps = [
            dep(
                Ecosystem::Cargo,
                "Cargo.toml",
                "serde",
                "1",
                Some("1.0.200"),
                Scope::Runtime,
            ),
            dep(
                Ecosystem::Cargo,
                "Cargo.toml",
                "serde",
                "2",
                Some("2.0.0"),
                Scope::Runtime,
            ),
        ];
        let g = graph(vec![external("src/lib.rs", 1, "serde")]);
        let manifests = [manifest("Cargo.toml", Ecosystem::Cargo)];
        let out = link(ids(&claims), &manifests, &deps, &g);
        let versions: Vec<_> = out[0]
            .manifest_links
            .iter()
            .map(|l| (l.declared.as_deref(), l.resolved.as_deref()))
            .collect();
        assert_eq!(
            versions,
            [(Some("1"), Some("1.0.200")), (Some("2"), Some("2.0.0"))]
        );
        // 입력 순서가 바뀌어도 같은 결과다.
        let reversed = [deps[1].clone(), deps[0].clone()];
        assert_eq!(out, link(ids(&claims), &manifests, &reversed, &g));
    }
}
