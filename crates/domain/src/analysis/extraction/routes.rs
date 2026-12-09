//! #38 프레임워크별 진입점·Route 탐지 (route-rules-v3).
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
    /// 라우터를 다른 라우터 아래 붙이는 호출. 같은 파일 안에서만 따라간다.
    #[serde(default)]
    pub mount: Option<MountRule>,
    #[serde(flatten)]
    pub detect: Detect,
}

/// `parent.<method>(prefix, child)` 또는 `parent.<method>(child, <prefix_kwarg>=prefix)`.
/// 붙는 라우터는 마지막 위치 인자의 변수다. 인자가 하나뿐이면 prefix 없이 붙인다.
#[derive(Debug, Clone, Deserialize)]
pub struct MountRule {
    pub method: String,
    #[serde(default)]
    pub prefix_kwarg: Option<String>,
    /// 라우터 생성자의 자기 prefix 키워드 인자 (`APIRouter(prefix=...)`).
    #[serde(default)]
    pub receiver_kwarg: Option<String>,
    /// prefix와 경로를 그대로 잇는다 (FastAPI: `/items` + `/` → `/items/`). 아니면 경로 `/`는
    /// prefix 자체가 된다 (Express·Axum).
    #[serde(default)]
    pub literal_join: bool,
    /// prefix가 문자열 상수가 아니거나 붙인 쪽을 확정할 수 없을 때 `unsupported` 사유.
    pub reason: String,
}

/// 마운트를 따라가는 최대 깊이. 순환 마운트도 여기서 멈춘다.
const MAX_MOUNT_DEPTH: usize = 8;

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
        /// 메서드 라우터 함수(`get`, `post` ...)가 와야 하는 모듈 경로 (`["axum", "routing"]`).
        routing_module: Vec<String>,
        /// 메서드 라우터 함수의 출처를 import로 확인하지 못했을 때 `unsupported` 사유.
        routing_reason: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct CallRule {
    pub methods: Vec<String>,
    pub min_args: u32,
    pub min_args_reason: String,
    pub requires: Vec<Requirement>,
}

/// 순서대로 확인하고, 처음 실패한 조건의 사유를 쓴다.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Requirement {
    /// 파일이 이 모듈을 import해야 한다.
    Import { import: String, reason: String },
    /// 호출 수신 객체가 이 생성자 호출로 만들어져야 한다. 다른 생성자로 확정되면 `reason`으로
    /// `ignored`, 매개변수·다른 모듈 값·모호한 바인딩처럼 확정할 수 없으면
    /// `unresolved_reason`으로 `unsupported`가 된다.
    Receiver {
        receiver: Vec<String>,
        reason: String,
        #[serde(default = "default_unresolved")]
        unresolved_reason: String,
    },
}

fn default_unresolved() -> String {
    "receiver_binding_unresolved".to_owned()
}

/// adapters가 구문 트리에서 모은 호출 한 건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFact {
    pub line: u32,
    /// 호출 위치(바이트). 바인딩 스코프를 고를 때 쓴다.
    pub offset: usize,
    /// 멤버 호출의 수신 식별자 (`app.get` → `app`). 식이면 `None`.
    pub receiver: Option<String>,
    /// 수신 객체가 호출 체인이면 체인 맨 앞 호출 대상 (`Router::new().route(..)` → `Router::new`).
    pub chain_root: Option<String>,
    pub method: String,
    pub args: u32,
    /// 첫 번째 인자가 문자열 상수면 그 값.
    pub first_string: Option<String>,
    /// 두 번째 인자의 메서드 라우터 호출 이름 (`get(a).post(b)` → `get`, `post`).
    pub handler_calls: Vec<String>,
    /// 메서드 라우터 체인 맨 안쪽 호출 대상 표기 (`get`, `routing::get`, `axum::routing::get`).
    pub handler_path: Option<String>,
    pub decorator: bool,
    /// 마지막 위치 인자가 식별자면 그 이름 (`app.use("/api", router)` → `router`).
    pub last_ident: Option<String>,
    /// 키워드 인자 이름과 문자열 상수 값 (`prefix="/v1"`). 상수가 아니면 값은 `None`.
    pub kwargs: Vec<(String, Option<String>)>,
    /// 수신 객체가 호출 체인이고 그 체인이 `let name = ...`의 값이면 `name`.
    pub owner: Option<String>,
}

/// `name = Constructor(...)` 바인딩, 또는 생성자를 알 수 없는 함수 매개변수.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    /// 호출 대상 표기 (`express`, `express.Router`, `FastAPI`, `Router::new`). 매개변수는 빈 문자열.
    pub constructor: String,
    /// 생성자 호출의 키워드 인자 이름과 문자열 상수 값.
    pub kwargs: Vec<(String, Option<String>)>,
    /// 이 이름이 보이는 스코프(바이트 범위).
    pub scope_start: usize,
    pub scope_end: usize,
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
    fn unresolved(
        &mut self,
        rule: &Rule,
        file: &FileExtraction,
        call: &CallFact,
        method: &str,
        path: &str,
        reason: &str,
    ) {
        self.unsupported.push(RouteUnsupported {
            file: file.path.clone(),
            line: call.line,
            method: method.to_owned(),
            path: path.to_owned(),
            reason: reason.to_owned(),
            rule_id: rule.id.clone(),
        });
    }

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

/// 메서드 라우터 함수가 `module`(`axum::routing`)에서 왔는지 이 파일의 `use`로 확인한다.
/// `get`은 `use axum::routing::get`(또는 `::*`), `routing::get`은 `use axum::routing`,
/// `axum::routing::get`은 그대로 맞춘다.
fn routing_function(file: &FileExtraction, handler_path: &str, module: &[String]) -> bool {
    let path = strip_generics(handler_path);
    let segs: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
    let Some((first, rest)) = segs.split_first() else {
        return false;
    };
    let full: Vec<String> = if module.first().is_some_and(|m| m == first) {
        segs.iter().map(|s| (*s).to_owned()).collect()
    } else {
        // Rust resolves an explicit `use` before any glob, whatever the declaration order,
        // so a glob only counts when no explicit import names the same item.
        let find = |glob: bool| {
            file.imports.iter().find_map(|i| {
                let ImportSpec::RustUse { path, .. } = &i.spec else {
                    return None;
                };
                let mut p: Vec<String> = path.iter().filter(|s| !s.is_empty()).cloned().collect();
                if p.last().is_some_and(|l| l == "self") {
                    p.pop();
                }
                match p.last().map(String::as_str) {
                    Some(last) if !glob && last == *first => Some(p),
                    Some("*") if glob && rest.is_empty() => {
                        p.pop();
                        (p.as_slice() == module).then(|| {
                            p.push((*first).to_owned());
                            p
                        })
                    }
                    _ => None,
                }
            })
        };
        let used = find(false).or_else(|| find(true));
        let Some(used) = used else {
            return false;
        };
        used.into_iter()
            .chain(rest.iter().map(|s| (*s).to_owned()))
            .collect()
    };
    full.len() == module.len() + 1 && &full[..module.len()] == module
}

/// 호출 위치에서 보이는 바인딩. 가장 안쪽 스코프의 것을 고르고, 그 스코프에 서로 다른
/// 바인딩이 있으면 모호하다. 매개변수(생성자 빈 문자열)는 생성자를 알 수 없다.
enum Bound<'a> {
    Known(&'a Binding),
    Unknown,
}

fn bound<'a>(facts: &'a RouteFacts, name: &str, offset: usize) -> Bound<'a> {
    let visible: Vec<&Binding> = facts
        .bindings
        .iter()
        .filter(|b| b.name == name && b.scope_start <= offset && offset < b.scope_end)
        .collect();
    let Some(inner) = visible
        .iter()
        .copied()
        .min_by_key(|b| b.scope_end - b.scope_start)
    else {
        return Bound::Unknown;
    };
    let consistent = visible
        .iter()
        .filter(|b| (b.scope_start, b.scope_end) == (inner.scope_start, inner.scope_end))
        .all(|b| b.constructor == inner.constructor && b.kwargs == inner.kwargs);
    if consistent && !inner.constructor.is_empty() {
        Bound::Known(inner)
    } else {
        Bound::Unknown
    }
}

/// 수신 객체를 만든 생성자 표기. 변수면 스코프에 맞는 바인딩, 호출 체인이면 체인 맨 앞 호출.
fn receiver_constructor<'a>(facts: &'a RouteFacts, call: &'a CallFact) -> Option<&'a Binding> {
    match call.receiver.as_deref() {
        Some(name) => match bound(facts, name, call.offset) {
            Bound::Known(b) => Some(b),
            Bound::Unknown => None,
        },
        None => None,
    }
}

/// 호출이 등록되는 라우터 바인딩. 수신 변수, 없으면 체인을 값으로 받은 `let` 변수.
/// 변수는 있지만 바인딩을 확정할 수 없으면 `Err`.
fn router_binding<'a>(facts: &'a RouteFacts, call: &CallFact) -> Result<Option<&'a Binding>, ()> {
    match call.receiver.as_deref().or(call.owner.as_deref()) {
        Some(name) => match bound(facts, name, call.offset) {
            Bound::Known(b) => Ok(Some(b)),
            Bound::Unknown => Err(()),
        },
        None => Ok(None),
    }
}

/// prefix와 경로를 잇는다. `literal`이 아니면 경로 `/`는 prefix 자체가 된다.
fn join_path(prefix: &str, path: &str, literal: bool) -> String {
    if literal {
        return format!("{prefix}{path}");
    }
    let prefix = prefix.trim_end_matches('/');
    match path {
        _ if prefix.is_empty() => path.to_owned(),
        "" | "/" => prefix.to_owned(),
        _ => format!("{prefix}{path}"),
    }
}

/// 라우터 `target`에 붙는 전체 prefix 후보. 같은 파일의 마운트 호출만 따라간다.
/// 이 파일에서 붙이는 곳이 없으면 자기 prefix만 쓴다. `None`이면 prefix를 확정할 수 없다.
fn mount_prefixes(
    mount: &MountRule,
    facts: &RouteFacts,
    target: Option<&Binding>,
    depth: usize,
) -> Option<Vec<String>> {
    let Some(target) = target else {
        return Some(vec![String::new()]);
    };
    if depth > MAX_MOUNT_DEPTH {
        return None;
    }
    let own = match mount
        .receiver_kwarg
        .as_ref()
        .and_then(|k| target.kwargs.iter().find(|(name, _)| name == k))
    {
        Some((_, value)) => value.clone()?,
        None => String::new(),
    };
    let mut out = Vec::new();
    let mut mounted = false;
    for call in facts
        .calls
        .iter()
        .filter(|c| !c.decorator && c.method == mount.method)
    {
        let Some(child) = &call.last_ident else {
            continue;
        };
        if !matches!(bound(facts, child, call.offset), Bound::Known(b) if std::ptr::eq(b, target)) {
            continue;
        }
        mounted = true;
        let prefix = match &mount.prefix_kwarg {
            Some(k) => match call.kwargs.iter().find(|(name, _)| name == k) {
                Some((_, value)) => value.clone()?,
                None => String::new(),
            },
            None if call.args >= 2 => call.first_string.clone()?,
            None => String::new(),
        };
        let parent = router_binding(facts, call).ok()?;
        for p in mount_prefixes(mount, facts, parent, depth + 1)? {
            let literal = mount.literal_join;
            out.push(join_path(&join_path(&p, &prefix, literal), &own, literal));
        }
    }
    if !mounted {
        out.push(own);
    }
    Some(out)
}

/// 마운트 prefix를 붙인 경로들. `Err`는 `unsupported` 사유다.
fn mounted_paths<'r>(
    rule: &'r Rule,
    facts: &RouteFacts,
    call: &CallFact,
    path: &str,
) -> Result<Vec<String>, &'r str> {
    let Some(mount) = &rule.mount else {
        return Ok(vec![path.to_owned()]);
    };
    let unresolved = mount.reason.as_str();
    let target = router_binding(facts, call).map_err(|()| unresolved)?;
    let prefixes = mount_prefixes(mount, facts, target, 0).ok_or(unresolved)?;
    let mut paths: Vec<String> = prefixes
        .iter()
        .map(|p| join_path(p, path, mount.literal_join))
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// `Router::<S>::new` → `Router::new`.
fn strip_generics(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.replace("::::", "::")
}

/// 모듈 경로를 붙인 호출(`fastapi.FastAPI`, `axum::Router::new`)도 같은 생성자로 본다.
/// 경로를 붙였을 때는 첫 구간이 규칙이 요구하는 import 모듈(`roots`)일 때만 인정한다.
/// `other::Router::new`나 `other.FastAPI`는 이름만 같은 다른 모듈의 생성자다.
fn constructor_matches(actual: &str, wanted: &[String], roots: &[&str]) -> bool {
    let actual = strip_generics(actual);
    wanted.iter().any(|w| {
        actual == *w
            || [format!(".{w}"), format!("::{w}")]
                .iter()
                .filter_map(|suffix| actual.strip_suffix(suffix.as_str()))
                .any(|prefix| {
                    prefix
                        .split(['.', ':'])
                        .find(|s| !s.is_empty())
                        .is_some_and(|root| roots.contains(&root))
                })
    })
}

/// 요구 조건 검사 결과.
enum Outcome<'r> {
    /// 규칙 대상이 아니라고 확정: `ignored`.
    Ignore(&'r str),
    /// 근거를 이을 수 없어 확정하지 못함: `unsupported`.
    Unresolved(&'r str),
}

/// 처음 실패한 요구 조건.
fn failed<'r>(
    requires: &'r [Requirement],
    file: &FileExtraction,
    facts: &RouteFacts,
    call: &CallFact,
) -> Option<Outcome<'r>> {
    let roots: Vec<&str> = requires
        .iter()
        .filter_map(|req| match req {
            Requirement::Import { import, .. } => Some(import.as_str()),
            Requirement::Receiver { .. } => None,
        })
        .collect();
    requires.iter().find_map(|req| match req {
        Requirement::Import { import, reason } => {
            (!imports(file, import)).then_some(Outcome::Ignore(reason.as_str()))
        }
        Requirement::Receiver {
            receiver,
            reason,
            unresolved_reason,
        } => {
            let constructor = match (&call.receiver, &call.chain_root) {
                (Some(_), _) => receiver_constructor(facts, call).map(|b| b.constructor.as_str()),
                (None, Some(root)) => Some(root.as_str()),
                (None, None) => None,
            };
            match constructor {
                Some(c) if constructor_matches(c, receiver, &roots) => None,
                Some(_) => Some(Outcome::Ignore(reason.as_str())),
                None => Some(Outcome::Unresolved(unresolved_reason.as_str())),
            }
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
            // Only the final extension is dropped: `route.test.ts` is not `route`.
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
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
            routing_module,
            routing_reason,
        } => {
            for call in facts.calls.iter().filter(|c| !c.decorator) {
                let is_route = &call.method == method;
                if !is_route && !candidate_methods.contains(&call.method) {
                    continue;
                }
                let Some(path) = &call.first_string else {
                    continue;
                };
                // Route처럼 보이는 일반 호출(`map.get("k")`)은 import 조건만 본다.
                let checked: Vec<Requirement> = if is_route {
                    requires.clone()
                } else {
                    requires
                        .iter()
                        .filter(|r| matches!(r, Requirement::Import { .. }))
                        .cloned()
                        .collect()
                };
                match failed(&checked, file, facts, call) {
                    Some(Outcome::Ignore(reason)) => {
                        out.ignore(rule, file, reason);
                        continue;
                    }
                    Some(Outcome::Unresolved(reason)) => {
                        out.unresolved(rule, file, call, "", path, reason);
                        continue;
                    }
                    None => {}
                }
                if !is_route {
                    continue;
                }
                let methods: Vec<&String> = call
                    .handler_calls
                    .iter()
                    .filter(|h| verbs.contains(*h))
                    .collect();
                let from_routing = call
                    .handler_path
                    .as_deref()
                    .is_some_and(|p| routing_function(file, p, routing_module));
                if methods.is_empty() || !from_routing {
                    out.unresolved(rule, file, call, "", path, routing_reason);
                    continue;
                }
                let paths = match mounted_paths(rule, facts, call, path) {
                    Ok(paths) => paths,
                    Err(reason) => {
                        out.unresolved(rule, file, call, "", path, reason);
                        continue;
                    }
                };
                for m in methods {
                    for p in &paths {
                        out.routes.push(Route {
                            file: file.path.clone(),
                            line: call.line,
                            method: m.to_uppercase(),
                            path: p.clone(),
                            rule_id: rule.id.clone(),
                        });
                    }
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
        let method = call.method.to_uppercase();
        match failed(&call_rule.requires, file, facts, call) {
            Some(Outcome::Ignore(reason)) => {
                out.ignore(rule, file, reason);
                continue;
            }
            Some(Outcome::Unresolved(reason)) => {
                out.unresolved(rule, file, call, &method, path, reason);
                continue;
            }
            None => {}
        }
        if call.args < call_rule.min_args {
            out.ignore(rule, file, &call_rule.min_args_reason);
            continue;
        }
        match mounted_paths(rule, facts, call, path) {
            Ok(paths) => out.routes.extend(paths.into_iter().map(|p| Route {
                file: file.path.clone(),
                line: call.line,
                method: method.clone(),
                path: p,
                rule_id: rule.id.clone(),
            })),
            Err(reason) => out.unresolved(rule, file, call, &method, path, reason),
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
        assert_eq!(rules.contract_version, "route-rules-v3");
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
                offset: 10,
                chain_root: None,
                handler_path: None,
                receiver: Some("cache".into()),
                method: "get".into(),
                args: 1,
                first_string: Some("k".into()),
                handler_calls: Vec::new(),
                decorator: false,
                last_ident: None,
                kwargs: Vec::new(),
                owner: None,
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
                offset: 10,
                chain_root: None,
                handler_path: None,
                receiver: Some("app".into()),
                method: "get".into(),
                args: 1,
                first_string: Some("title".into()),
                handler_calls: Vec::new(),
                decorator: false,
                last_ident: None,
                kwargs: Vec::new(),
                owner: None,
            }],
            bindings: vec![Binding {
                name: "app".into(),
                constructor: "express".into(),
                kwargs: Vec::new(),
                scope_start: 0,
                scope_end: 100,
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

    #[test]
    fn mount_prefixes_join_per_framework_rule() {
        assert_eq!(join_path("/items", "/", true), "/items/");
        assert_eq!(join_path("/api/", "/", false), "/api");
        assert_eq!(join_path("/api", "/users", false), "/api/users");
        assert_eq!(join_path("", "/x", false), "/x");
    }

    #[test]
    fn innermost_scope_binding_wins_and_parameters_are_unknown() {
        let b = |name: &str, ctor: &str, scope_start: usize, scope_end: usize| Binding {
            name: name.into(),
            constructor: ctor.into(),
            kwargs: Vec::new(),
            scope_start,
            scope_end,
        };
        let facts = RouteFacts {
            calls: Vec::new(),
            bindings: vec![
                b("app", "express", 0, 100),
                b("app", "Map", 50, 80),
                b("app", "", 20, 40),
            ],
        };
        assert!(matches!(bound(&facts, "app", 10), Bound::Known(x) if x.constructor == "express"));
        assert!(matches!(bound(&facts, "app", 60), Bound::Known(x) if x.constructor == "Map"));
        assert!(matches!(bound(&facts, "app", 30), Bound::Unknown));
        assert!(constructor_matches(
            "axum::Router::<AppState>::new",
            &["Router::new".into()],
            &["axum"]
        ));
        assert!(!constructor_matches(
            "MyRouter::new",
            &["Router::new".into()],
            &["axum"]
        ));
    }

    #[test]
    fn a_qualified_constructor_needs_the_framework_namespace() {
        let router = ["Router::new".to_owned()];
        let fastapi = ["FastAPI".to_owned()];
        assert!(constructor_matches("Router::new", &router, &["axum"]));
        assert!(constructor_matches("axum::Router::new", &router, &["axum"]));
        assert!(!constructor_matches(
            "other::Router::new",
            &router,
            &["axum"]
        ));
        assert!(constructor_matches(
            "fastapi.FastAPI",
            &fastapi,
            &["fastapi"]
        ));
        assert!(!constructor_matches(
            "other.FastAPI",
            &fastapi,
            &["fastapi"]
        ));
    }

    #[test]
    fn an_explicit_use_beats_a_glob_whatever_the_order() {
        let routing = ["axum".to_owned(), "routing".to_owned()];
        let glob = ImportSpec::RustUse {
            path: ["axum", "routing", "*"].map(String::from).to_vec(),
            public: false,
        };
        let custom = ImportSpec::RustUse {
            path: ["crate", "custom", "get"].map(String::from).to_vec(),
            public: false,
        };
        let only_glob = file("src/a.rs", Language::Rust, std::slice::from_ref(&glob), &[]);
        assert!(routing_function(&only_glob, "get", &routing));
        for imports in [[glob.clone(), custom.clone()], [custom, glob]] {
            let f = file("src/a.rs", Language::Rust, &imports, &[]);
            assert!(!routing_function(&f, "get", &routing));
        }
    }

    #[test]
    fn only_the_final_extension_is_dropped_from_a_route_filename() {
        let rules = RuleSet::builtin().expect("rules");
        let route = |path: &str| {
            let files = [(
                file(path, Language::TypeScript, &[], &[("GET", 1)]),
                RouteFacts::default(),
            )];
            detect_routes(&rules, &files, &["next"]).routes
        };
        assert!(route("app/api/route.test.ts").is_empty());
        let routes = route("app/api/route.ts");
        assert_eq!(routes.len(), 1);
        assert_eq!(
            (routes[0].method.as_str(), routes[0].path.as_str()),
            ("GET", "/api")
        );
    }
}
