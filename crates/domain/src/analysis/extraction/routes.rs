//! #38 프레임워크별 진입점·Route 탐지 (route-rules-v2).
//!
//! 순수 함수만 둔다. 규칙은 데이터(`route_rules.json`)라서 규칙을 추가할 때 코드를 바꾸지 않는다.
//! 입력은 #37 추출 결과(import·심볼)와 adapters가 모은 호출·바인딩 사실이다.
//! 계약과 기대값은 `tests/fixtures/route-detection/`에 있다.
//!
//! manifest 선언만으로는 Route를 만들지 않는다. Route는 파일 안의 import와 실제 등록 코드가
//! 함께 있을 때만 나온다. 프레임워크별로 선언·import·등록 근거를 따로 보고한다.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::graph::{FileExtraction, ImportSpec, Language, SymbolKind};

/// 내장 규칙 데이터.
pub const RULES_JSON: &str = include_str!("route_rules.json");

#[derive(Debug, Clone, Deserialize)]
pub struct RuleSet {
    pub contract_version: String,
    /// 공식 문서를 확인한 날짜.
    pub checked: String,
    pub rules: Vec<Rule>,
}

impl RuleSet {
    pub fn builtin() -> Result<Self, serde_json::Error> {
        serde_json::from_str(RULES_JSON)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    pub id: String,
    pub framework: String,
    /// manifest 의존성 이름이자 import 모듈 이름.
    pub packages: Vec<String>,
    pub languages: Vec<Language>,
    pub version_range: String,
    pub sources: Vec<String>,
    #[serde(flatten)]
    pub detect: Detect,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Detect {
    /// 파일 위치와 export 이름으로 정하는 Route (Next.js App Router).
    FileExport {
        app_dirs: Vec<String>,
        file_stem: String,
        exports: Vec<String>,
        /// 같은 디렉터리 규칙을 따르지만 Route가 아닌 파일 이름과 사유.
        other_stems: BTreeMap<String, String>,
        outside_reason: String,
        no_export_reason: String,
    },
    /// `recv.<method>(path, ...)` 호출 (Express).
    MethodCall(CallRule),
    /// `@recv.<method>(path)` 데코레이터 (FastAPI).
    Decorator(CallRule),
    /// `.route(path, verb(handler))` 호출 (Axum).
    RouteCall {
        method: String,
        verbs: Vec<String>,
        /// Route처럼 보이는 호출. 요구 조건을 못 채우면 `ignored`로 남긴다.
        candidate_methods: Vec<String>,
        requires: Vec<Requirement>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct CallRule {
    pub methods: Vec<String>,
    pub min_args: u32,
    pub min_args_reason: String,
    pub requires: Vec<Requirement>,
    #[serde(default)]
    pub unsupported_when: Vec<UnsupportedWhen>,
}

/// 순서대로 확인하고, 처음 실패한 조건의 사유를 쓴다.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Requirement {
    /// 파일이 이 모듈을 import해야 한다.
    Import { import: String, reason: String },
    /// 호출 수신 변수가 이 생성자 호출로 만들어져야 한다.
    Receiver {
        receiver: Vec<String>,
        reason: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct UnsupportedWhen {
    /// 수신 변수를 만든 호출에 이 키워드 인자가 있으면 경로를 확정할 수 없다.
    pub receiver_kwarg: String,
    pub reason: String,
}

/// adapters가 구문 트리에서 모은 호출 한 건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFact {
    pub line: u32,
    /// 멤버 호출의 수신 식별자 (`app.get` → `app`). 식이면 `None`.
    pub receiver: Option<String>,
    pub method: String,
    pub args: u32,
    /// 첫 번째 인자가 문자열 상수면 그 값.
    pub first_string: Option<String>,
    /// 두 번째 인자의 메서드 라우터 호출 이름 (`get(a).post(b)` → `get`, `post`).
    pub handler_calls: Vec<String>,
    pub decorator: bool,
}

/// `name = Constructor(...)` 바인딩.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    /// 호출 대상 표기 (`express`, `express.Router`, `FastAPI`).
    pub constructor: String,
    pub kwargs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouteFacts {
    pub calls: Vec<CallFact>,
    pub bindings: Vec<Binding>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Route {
    pub file: String,
    pub line: u32,
    pub method: String,
    pub path: String,
    pub rule_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Ignored {
    pub file: String,
    pub reason: String,
    pub rule_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct RouteUnsupported {
    pub file: String,
    pub line: u32,
    pub method: String,
    pub path: String,
    pub reason: String,
    pub rule_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    /// import와 Route 등록 코드가 모두 있다.
    Registered,
    /// import는 있지만 규칙에 맞는 등록을 찾지 못했다.
    ImportedOnly,
    /// manifest에 선언만 있다.
    ManifestOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FrameworkEvidence {
    pub framework: String,
    pub rule_id: String,
    pub declared: bool,
    pub imported: bool,
    pub routes: usize,
    pub status: EvidenceStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RouteDetection {
    pub routes: Vec<Route>,
    /// Route처럼 보이지만 규칙 조건을 못 채운 파일. 프레임워크 근거가 있는 프로젝트에서만 남긴다.
    pub ignored: Vec<Ignored>,
    pub unsupported: Vec<RouteUnsupported>,
    pub frameworks: Vec<FrameworkEvidence>,
}

/// 파일별 추출 결과에 규칙을 적용한다. `declared`는 #36 manifest의 직접 의존성 이름이다.
pub fn detect_routes(
    rules: &RuleSet,
    files: &[(FileExtraction, RouteFacts)],
    declared: &[&str],
) -> RouteDetection {
    let mut out = Out::default();
    for rule in &rules.rules {
        let is_declared = rule.packages.iter().any(|p| declared.contains(&p.as_str()));
        let is_imported = files
            .iter()
            .any(|(f, _)| rule.packages.iter().any(|p| imports(f, p)));
        let before = out.routes.len();
        // 근거가 없는 프로젝트에서는 비슷한 호출(`map.get("k")`)을 보고하지 않는다.
        if is_declared || is_imported {
            for (file, facts) in files
                .iter()
                .filter(|(f, _)| rule.languages.contains(&f.language))
            {
                apply(rule, file, facts, &mut out);
            }
        }
        let routes = out.routes.len() - before;
        let status = if routes > 0 {
            Some(EvidenceStatus::Registered)
        } else if is_imported {
            Some(EvidenceStatus::ImportedOnly)
        } else if is_declared {
            Some(EvidenceStatus::ManifestOnly)
        } else {
            None
        };
        if let Some(status) = status {
            out.frameworks.push(FrameworkEvidence {
                framework: rule.framework.clone(),
                rule_id: rule.id.clone(),
                declared: is_declared,
                imported: is_imported,
                routes,
                status,
            });
        }
    }
    let mut routes = out.routes;
    routes.sort();
    let mut unsupported = out.unsupported;
    unsupported.sort();
    RouteDetection {
        routes,
        ignored: out.ignored.into_iter().collect(),
        unsupported,
        frameworks: out.frameworks,
    }
}

#[derive(Default)]
struct Out {
    routes: Vec<Route>,
    ignored: BTreeSet<Ignored>,
    unsupported: Vec<RouteUnsupported>,
    frameworks: Vec<FrameworkEvidence>,
}

impl Out {
    fn ignore(&mut self, rule: &Rule, file: &FileExtraction, reason: &str) {
        self.ignored.insert(Ignored {
            file: file.path.clone(),
            reason: reason.to_owned(),
            rule_id: rule.id.clone(),
        });
    }
}

/// 파일이 모듈(또는 그 하위 경로)을 import하는지.
fn imports(file: &FileExtraction, module: &str) -> bool {
    let within = |name: &str, sep: char| {
        name == module
            || name
                .strip_prefix(module)
                .is_some_and(|rest| rest.starts_with(sep))
    };
    file.imports.iter().any(|i| match &i.spec {
        ImportSpec::Js { specifier, .. } => within(specifier, '/'),
        ImportSpec::PyImport { module } => within(module, '.'),
        ImportSpec::PyFrom {
            level: 0,
            module: Some(m),
            ..
        } => within(m, '.'),
        ImportSpec::PyFrom { .. } | ImportSpec::RustMod { .. } => false,
        ImportSpec::RustUse { path, .. } => path
            .iter()
            .find(|s| !s.is_empty())
            .is_some_and(|s| s == module),
        ImportSpec::RustExternCrate { name } => name == module,
    })
}

fn binding<'a>(facts: &'a RouteFacts, name: &str) -> Option<&'a Binding> {
    facts.bindings.iter().rev().find(|b| b.name == name)
}

/// 처음 실패한 요구 조건의 사유.
fn failed<'r>(
    requires: &'r [Requirement],
    file: &FileExtraction,
    facts: &RouteFacts,
    call: &CallFact,
) -> Option<&'r str> {
    requires.iter().find_map(|req| match req {
        Requirement::Import { import, reason } => {
            (!imports(file, import)).then_some(reason.as_str())
        }
        Requirement::Receiver { receiver, reason } => {
            let ok = call
                .receiver
                .as_deref()
                .and_then(|r| binding(facts, r))
                .is_some_and(|b| {
                    // `fastapi.FastAPI()`처럼 모듈 경로를 붙인 호출도 같은 생성자로 본다.
                    let last = b.constructor.rsplit('.').next().unwrap_or_default();
                    receiver.iter().any(|r| *r == b.constructor || r == last)
                });
            (!ok).then_some(reason.as_str())
        }
    })
}

fn apply(rule: &Rule, file: &FileExtraction, facts: &RouteFacts, out: &mut Out) {
    match &rule.detect {
        Detect::FileExport {
            app_dirs,
            file_stem,
            exports,
            other_stems,
            outside_reason,
            no_export_reason,
        } => {
            let name = file.path.rsplit('/').next().unwrap_or(&file.path);
            let stem = name.split('.').next().unwrap_or(name);
            let route_dir = app_route_dir(&file.path, app_dirs);
            if stem == file_stem.as_str() {
                let Some(route_path) = route_dir else {
                    out.ignore(rule, file, outside_reason);
                    return;
                };
                let before = out.routes.len();
                for s in &file.symbols {
                    let callable = matches!(s.kind, SymbolKind::Function | SymbolKind::Variable);
                    if s.exported && callable && exports.contains(&s.name) {
                        out.routes.push(Route {
                            file: file.path.clone(),
                            line: s.line,
                            method: s.name.clone(),
                            path: route_path.clone(),
                            rule_id: rule.id.clone(),
                        });
                    }
                }
                if out.routes.len() == before {
                    out.ignore(rule, file, no_export_reason);
                }
            } else if let (Some(reason), Some(_)) = (other_stems.get(stem), route_dir) {
                out.ignore(rule, file, reason);
            }
        }
        Detect::MethodCall(call_rule) => apply_calls(rule, call_rule, false, file, facts, out),
        Detect::Decorator(call_rule) => apply_calls(rule, call_rule, true, file, facts, out),
        Detect::RouteCall {
            method,
            verbs,
            candidate_methods,
            requires,
        } => {
            for call in facts.calls.iter().filter(|c| !c.decorator) {
                let is_route = &call.method == method;
                if !is_route && !candidate_methods.contains(&call.method) {
                    continue;
                }
                let Some(path) = &call.first_string else {
                    continue;
                };
                if let Some(reason) = failed(requires, file, facts, call) {
                    out.ignore(rule, file, reason);
                    continue;
                }
                if !is_route {
                    continue;
                }
                let methods: Vec<&String> = call
                    .handler_calls
                    .iter()
                    .filter(|h| verbs.contains(*h))
                    .collect();
                if methods.is_empty() {
                    out.unsupported.push(RouteUnsupported {
                        file: file.path.clone(),
                        line: call.line,
                        method: String::new(),
                        path: path.clone(),
                        reason: "method_router_not_resolved".to_owned(),
                        rule_id: rule.id.clone(),
                    });
                }
                for m in methods {
                    out.routes.push(Route {
                        file: file.path.clone(),
                        line: call.line,
                        method: m.to_uppercase(),
                        path: path.clone(),
                        rule_id: rule.id.clone(),
                    });
                }
            }
        }
    }
}

fn apply_calls(
    rule: &Rule,
    call_rule: &CallRule,
    decorator: bool,
    file: &FileExtraction,
    facts: &RouteFacts,
    out: &mut Out,
) {
    for call in facts.calls.iter().filter(|c| c.decorator == decorator) {
        if !call_rule.methods.contains(&call.method) {
            continue;
        }
        let Some(path) = &call.first_string else {
            continue;
        };
        if let Some(reason) = failed(&call_rule.requires, file, facts, call) {
            out.ignore(rule, file, reason);
            continue;
        }
        if call.args < call_rule.min_args {
            out.ignore(rule, file, &call_rule.min_args_reason);
            continue;
        }
        let kwargs = call
            .receiver
            .as_deref()
            .and_then(|r| binding(facts, r))
            .map(|b| b.kwargs.as_slice())
            .unwrap_or_default();
        let method = call.method.to_uppercase();
        match call_rule
            .unsupported_when
            .iter()
            .find(|u| kwargs.contains(&u.receiver_kwarg))
        {
            Some(u) => out.unsupported.push(RouteUnsupported {
                file: file.path.clone(),
                line: call.line,
                method,
                path: path.clone(),
                reason: u.reason.clone(),
                rule_id: rule.id.clone(),
            }),
            None => out.routes.push(Route {
                file: file.path.clone(),
                line: call.line,
                method,
                path: path.clone(),
                rule_id: rule.id.clone(),
            }),
        }
    }
}

/// `app/` 아래 파일이면 그 디렉터리의 URL 경로. 라우트 그룹 `(name)`은 경로에서 뺀다.
fn app_route_dir(path: &str, app_dirs: &[String]) -> Option<String> {
    let rest = app_dirs.iter().find_map(|d| {
        path.strip_prefix(&format!("{d}/")).or_else(|| {
            path.find(&format!("/{d}/"))
                .map(|i| &path[i + d.len() + 2..])
        })
    })?;
    let segments: Vec<&str> = rest
        .rsplit_once('/')
        .map_or("", |(dir, _)| dir)
        .split('/')
        .filter(|s| !s.is_empty() && !(s.starts_with('(') && s.ends_with(')')))
        .collect();
    Some(format!("/{}", segments.join("/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::extraction::graph::{Import, Symbol};

    fn file(
        path: &str,
        language: Language,
        imports: &[ImportSpec],
        symbols: &[(&str, u32)],
    ) -> FileExtraction {
        FileExtraction {
            path: path.to_owned(),
            language,
            imports: imports
                .iter()
                .map(|spec| Import {
                    line: 1,
                    spec: spec.clone(),
                })
                .collect(),
            symbols: symbols
                .iter()
                .map(|(name, line)| Symbol {
                    name: (*name).to_owned(),
                    kind: SymbolKind::Function,
                    line: *line,
                    exported: true,
                })
                .collect(),
            issues: Vec::new(),
        }
    }

    fn js_import(spec: &str) -> ImportSpec {
        ImportSpec::Js {
            specifier: spec.to_owned(),
            form: super::super::graph::JsForm::Static,
            symbols: Vec::new(),
        }
    }

    #[test]
    fn builtin_rules_parse_and_have_sources() {
        let rules = RuleSet::builtin().expect("route_rules.json");
        assert_eq!(rules.contract_version, "route-rules-v2");
        let ids: Vec<&str> = rules.rules.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "nextjs-app-route",
                "express-method-call",
                "fastapi-decorator",
                "axum-route-call"
            ]
        );
        assert!(
            rules
                .rules
                .iter()
                .all(|r| !r.sources.is_empty() && !r.version_range.is_empty())
        );
    }

    #[test]
    fn manifest_declaration_alone_is_not_a_route() {
        let rules = RuleSet::builtin().expect("rules");
        let files = [(
            file("src/index.js", Language::JavaScript, &[], &[]),
            RouteFacts::default(),
        )];
        let got = detect_routes(&rules, &files, &["express"]);
        assert!(got.routes.is_empty());
        assert_eq!(got.frameworks.len(), 1);
        assert_eq!(got.frameworks[0].status, EvidenceStatus::ManifestOnly);

        let files = [(
            file(
                "src/index.js",
                Language::JavaScript,
                &[js_import("express")],
                &[],
            ),
            RouteFacts::default(),
        )];
        let got = detect_routes(&rules, &files, &[]);
        assert_eq!(got.frameworks[0].status, EvidenceStatus::ImportedOnly);
        assert!(!got.frameworks[0].declared);
    }

    #[test]
    fn similar_calls_are_not_reported_without_framework_evidence() {
        let rules = RuleSet::builtin().expect("rules");
        let facts = RouteFacts {
            calls: vec![CallFact {
                line: 3,
                receiver: Some("cache".into()),
                method: "get".into(),
                args: 1,
                first_string: Some("k".into()),
                handler_calls: Vec::new(),
                decorator: false,
            }],
            bindings: Vec::new(),
        };
        let files = [(file("cache.js", Language::JavaScript, &[], &[]), facts)];
        assert_eq!(
            detect_routes(&rules, &files, &[]),
            RouteDetection::default()
        );
    }

    #[test]
    fn express_single_argument_get_is_a_settings_getter() {
        let rules = RuleSet::builtin().expect("rules");
        let facts = RouteFacts {
            calls: vec![CallFact {
                line: 4,
                receiver: Some("app".into()),
                method: "get".into(),
                args: 1,
                first_string: Some("title".into()),
                handler_calls: Vec::new(),
                decorator: false,
            }],
            bindings: vec![Binding {
                name: "app".into(),
                constructor: "express".into(),
                kwargs: Vec::new(),
            }],
        };
        let files = [(
            file(
                "server.js",
                Language::JavaScript,
                &[js_import("express")],
                &[],
            ),
            facts,
        )];
        let got = detect_routes(&rules, &files, &[]);
        assert!(got.routes.is_empty());
        assert_eq!(got.ignored[0].reason, "settings_getter");
    }

    #[test]
    fn next_route_groups_are_dropped_from_the_path() {
        assert_eq!(
            app_route_dir(
                "apps/web/src/app/(shop)/cart/route.ts",
                &["app".into(), "src/app".into()]
            ),
            Some("/cart".into())
        );
        assert_eq!(
            app_route_dir("app/route.ts", &["app".into()]),
            Some("/".into())
        );
        assert_eq!(app_route_dir("components/route.ts", &["app".into()]), None);
    }
}
