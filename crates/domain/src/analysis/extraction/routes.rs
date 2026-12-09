//! #38 프레임워크별 진입점·Route 탐지 (route-rules-v3).
//!
//! 순수 함수만 둔다. 규칙은 데이터(`route_rules.json`)라서 규칙을 추가할 때 코드를 바꾸지 않는다.
//! 입력은 #37 추출 결과(import·심볼)와 adapters가 모은 호출·바인딩 사실이다.
//! 계약과 기대값은 `tests/fixtures/route-detection/`에 있다.
//!
//! manifest 선언만으로는 Route를 만들지 않는다. Route는 파일 안의 import와 실제 등록 코드가
//! 함께 있을 때만 나온다. 프레임워크별로 선언·import·등록 근거를 따로 보고한다.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::graph::{Edge, EdgeKind, FileExtraction, ImportSpec, Language, SymbolKind, build_graph};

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
    /// 라우터를 다른 라우터 아래 붙이는 호출. 다른 파일의 라우터는 #37 import로 따라간다.
    #[serde(default)]
    pub mount: Option<MountRule>,
    #[serde(flatten)]
    pub detect: Detect,
}

/// `parent.<method>(prefix, child)` 또는 `parent.<method>(child, <prefix_kwarg>=prefix)`.
/// 붙는 라우터는 마지막 위치 인자의 변수, import한 이름, `require("./m")`, 모듈 속성
/// (`users.router`)이다. 인자가 하나뿐이면 prefix 없이 붙인다.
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
        /// 앱 루트 후보가 여럿이고 `packages`를 선언한 manifest로 고를 수 없을 때 `unsupported` 사유.
        ambiguous_root_reason: String,
        /// 이 접두사로 시작하는 디렉터리 세그먼트 아래의 route 파일은 Route로 보지 않고 사유와 함께
        /// `ignored`로 남긴다 (Next.js 병렬 라우트 `@slot`, 가로채기 `(.)`·`(..)`·`(...)`).
        #[serde(default)]
        segment_reasons: Vec<SegmentReason>,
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
pub struct SegmentReason {
    pub prefix: String,
    pub reason: String,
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
    /// 마지막 위치 인자가 `require(..)` 호출이면 그 모듈 참조.
    pub last_module: Option<ModuleRef>,
    /// 마지막 위치 인자가 `식별자.속성`이면 두 이름 (`users.router`).
    pub last_member: Option<(String, String)>,
    /// 마지막 위치 인자가 경로 함수 호출이면 그 경로 (`routes()` → `["routes"]`,
    /// `api::routes()` → `["api", "routes"]`). Rust만 채운다.
    pub last_call: Option<Vec<String>>,
}

/// 다른 모듈 값을 가리키는 참조. `line`은 #37 import 목록의 줄이라 그래프 간선과 맞춘다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRef {
    pub line: u32,
    /// import가 가져온 원래 이름 (`default`, `router`, Python 서브모듈 `users`).
    /// 모듈 전체(`require`)면 `None`이고 대상의 `module.exports`를 가리킨다.
    pub imported: Option<String>,
    /// 지정자가 문자열 상수가 아니면(`require(name)`) `false`. 따라갈 수 없다.
    pub literal: bool,
    /// Rust `use self::name`처럼 경로가 현재 파일의 항목을 가리키면 `true`. 그래프는 자기 자신
    /// 간선을 버리므로 현재 파일의 export로 찾는다.
    pub current_file: bool,
}

/// 모듈이 내보내는 이름 한 건. `module.exports = r`은 `module.exports`, `export default r`은
/// `default`, Python은 최상위 대입 이름이다. 값이 식별자가 아니면 `local`은 `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFact {
    pub name: String,
    pub local: Option<String>,
    /// 내보내는 문장 위치(바이트). `local` 바인딩을 고를 때 쓴다.
    pub offset: usize,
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
    /// 최상위 import·`require`가 만든 지역 이름과 모듈 참조.
    pub imports: Vec<(String, ModuleRef)>,
    pub exports: Vec<ExportFact>,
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

/// 파일별 추출 결과에 규칙을 적용한다. `declared`는 #36 manifest의 직접 의존성이다
/// (`(manifest 경로, 의존성 이름)`). manifest 위치는 하위 디렉터리 앱의 루트 판별 근거다.
pub fn detect_routes(
    rules: &RuleSet,
    files: &[(FileExtraction, RouteFacts)],
    declared: &[(&str, &str)],
) -> RouteDetection {
    let mut out = Out::default();
    let project = Project::new(rules, files);
    for rule in &rules.rules {
        // 규칙 패키지를 선언한 manifest가 있는 디렉터리 (저장소 루트는 "").
        let roots: Vec<&str> = declared
            .iter()
            .filter(|(_, name)| rule.packages.iter().any(|p| p.as_str() == *name))
            .map(|(manifest, _)| manifest.rsplit_once('/').map_or("", |(dir, _)| dir))
            .collect();
        let is_declared = !roots.is_empty();
        let is_imported = files
            .iter()
            .any(|(f, _)| rule.packages.iter().any(|p| imports(f, p)));
        let before = out.routes.len();
        // 근거가 없는 프로젝트에서는 비슷한 호출(`map.get("k")`)을 보고하지 않는다.
        if is_declared || is_imported {
            for (at, (file, _)) in files.iter().enumerate() {
                if rule.languages.contains(&file.language) {
                    apply(rule, &project, at, &roots, &mut out);
                }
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
        ImportSpec::GoImport { path } => within(path, '/'),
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

/// 다른 파일까지 보는 마운트 해석 입력: 파일별 사실, #37 모듈 그래프 간선(파일·줄별),
/// 규칙들의 마운트 메서드 호출.
struct Project<'a> {
    files: &'a [(FileExtraction, RouteFacts)],
    edges: Vec<Edge>,
    by_line: HashMap<(usize, u32), Vec<usize>>,
    external: HashSet<(usize, u32)>,
    index: HashMap<&'a str, usize>,
    mounts: Vec<(usize, &'a CallFact)>,
}

impl<'a> Project<'a> {
    /// 그래프는 파싱한 파일만으로 만든다. 그 밖의 파일은 라우터가 아니다.
    fn new(rules: &RuleSet, files: &'a [(FileExtraction, RouteFacts)]) -> Self {
        let extractions: Vec<FileExtraction> = files.iter().map(|(f, _)| f.clone()).collect();
        let graph = build_graph(&extractions, &[]);
        let index: HashMap<&str, usize> = files
            .iter()
            .enumerate()
            .map(|(i, (f, _))| (f.path.as_str(), i))
            .collect();
        let mut by_line: HashMap<(usize, u32), Vec<usize>> = HashMap::new();
        for (i, e) in graph.edges.iter().enumerate() {
            if let Some(&from) = index.get(e.from.as_str()) {
                by_line.entry((from, e.line)).or_default().push(i);
            }
        }
        let external = graph
            .external
            .iter()
            .filter_map(|x| index.get(x.from.as_str()).map(|&from| (from, x.line)))
            .collect();
        let methods: Vec<&str> = rules
            .rules
            .iter()
            .filter_map(|r| r.mount.as_ref().map(|m| m.method.as_str()))
            .collect();
        let mounts = files
            .iter()
            .enumerate()
            .flat_map(|(i, (_, facts))| facts.calls.iter().map(move |c| (i, c)))
            .filter(|(_, c)| !c.decorator && methods.contains(&c.method.as_str()))
            .collect();
        Self {
            files,
            edges: graph.edges,
            by_line,
            external,
            index,
            mounts,
        }
    }
}

/// 마운트 인자가 가리키는 다른 모듈 값.
enum Target {
    /// 파일(`files` 위치)이 이 이름으로 내보낸 값.
    Export(usize, String),
    /// 저장소 밖 패키지이거나 파싱하지 않은 파일. 라우트를 가진 라우터가 아니다.
    Outside,
    /// 따라갈 수 없다. 파일을 알면 그 위치.
    Unknown(Option<usize>),
}

/// 마운트 호출의 마지막 위치 인자가 가리키는 다른 모듈 값과 그 속성 이름.
/// 같은 이름의 지역 바인딩(최상위 `require` 결과 제외)이 보이면 이 파일의 값이다.
fn child_ref<'a>(
    facts: &'a RouteFacts,
    call: &'a CallFact,
) -> Option<(&'a ModuleRef, Option<&'a str>)> {
    if let Some(r) = &call.last_module {
        return Some((r, None));
    }
    let (name, member) = match (&call.last_ident, &call.last_member) {
        (Some(name), _) => (name, None),
        (None, Some((object, member))) => (object, Some(member.as_str())),
        (None, None) => return None,
    };
    let local = facts.bindings.iter().any(|b| {
        &b.name == name
            && b.scope_start <= call.offset
            && call.offset < b.scope_end
            && b.constructor != "require"
    });
    if local {
        return None;
    }
    let refs: Vec<&ModuleRef> = facts
        .imports
        .iter()
        .filter(|(local, _)| local == name)
        .map(|(_, r)| r)
        .collect();
    match refs.as_slice() {
        [] => None,
        [r] => Some((*r, member)),
        // 같은 이름을 여러 import가 만들면 어느 쪽이 남는지 실행 순서에 달렸다.
        _ => Some((&AMBIGUOUS, None)),
    }
}

/// 따라갈 수 없는 참조 (같은 지역 이름을 여러 import가 만든다).
static AMBIGUOUS: ModuleRef = ModuleRef {
    line: 0,
    imported: None,
    literal: false,
    current_file: false,
};

/// 참조를 #37 그래프 간선으로 따라가 대상 파일과 내보낸 이름을 찾는다.
fn resolve_ref(project: &Project, from: usize, r: &ModuleRef, member: Option<&str>) -> Target {
    if !r.literal {
        return Target::Unknown(None);
    }
    let rust = project.files[from].0.language == Language::Rust;
    // Rust `mod api;`·`use crate::api;`은 이름 없는 모듈 간선이라 대상 모듈 이름으로 고른다.
    let names_module = |e: &Edge, i: &str| {
        rust && e.kind == EdgeKind::Module && e.symbols.is_empty() && rust_module_name(&e.to) == i
    };
    let edges: Vec<&Edge> = project
        .by_line
        .get(&(from, r.line))
        .into_iter()
        .flatten()
        .map(|&i| &project.edges[i])
        .filter(|e| {
            r.imported
                .as_ref()
                .is_none_or(|i| e.symbols.contains(i) || names_module(e, i))
        })
        .collect();
    let edge = match edges.as_slice() {
        [edge] => *edge,
        [] if project.external.contains(&(from, r.line)) => return Target::Outside,
        _ => return Target::Unknown(None),
    };
    let Some(&to) = project.index.get(edge.to.as_str()) else {
        return Target::Outside;
    };
    // 모듈 전체(`require`)는 `module.exports`, 서브모듈 import는 그 모듈의 속성이다.
    let name = match (edge.kind, r.imported.as_deref(), member) {
        (EdgeKind::Module, Some(_), Some(m)) => m,
        (EdgeKind::Module, _, _) | (_, _, Some(_)) => return Target::Unknown(Some(to)),
        (_, None, None) => "module.exports",
        (_, Some(i), None) => i,
    };
    let locals: BTreeSet<&Option<String>> = project.files[to]
        .1
        .exports
        .iter()
        .filter(|x| x.name == name)
        .map(|x| &x.local)
        .collect();
    if locals.len() == 1 {
        Target::Export(to, name.to_owned())
    } else if rust {
        // Rust 함수는 다른 모듈의 Router를 돌려줄 수 있어 대상 파일로 좁히지 않는다.
        Target::Unknown(None)
    } else {
        Target::Unknown(Some(to))
    }
}

/// Rust 모듈 파일의 모듈 이름 (`src/api.rs`·`src/api/mod.rs` → `api`).
fn rust_module_name(path: &str) -> &str {
    let mut parts = path.rsplit('/');
    match parts.next().unwrap_or(path) {
        "mod.rs" => parts.next().unwrap_or(""),
        file => file.strip_suffix(".rs").unwrap_or(file),
    }
}

/// Rust 마운트의 마지막 인자 `routes()`·`api::routes()`가 부르는 함수가 돌려주는 Router.
/// import 이름은 #37 그래프로, import가 없으면 같은 파일 최상위 함수로 찾는다.
/// 지역 변수·glob import·`crate::` 전체 경로처럼 확정할 수 없으면 `Unknown(None)`이다.
fn resolve_call(project: &Project, from: usize, call: &CallFact, path: &[String]) -> Target {
    let facts = &project.files[from].1;
    let (head, member) = match path {
        [name] => (name, None),
        [module, name] => (module, Some(name.as_str())),
        _ => return Target::Unknown(None),
    };
    let refs: Vec<&ModuleRef> = facts
        .imports
        .iter()
        .filter(|(local, _)| local == head)
        .map(|(_, r)| r)
        .collect();
    // 같은 이름 지역 변수(클로저 등)·블록 안 함수가 보이면 최상위 함수가 아니다. 값 이름은
    // `api::routes()`의 모듈 경로를 가리지 않는다.
    let shadowed = member.is_none()
        && facts
            .bindings
            .iter()
            .any(|b| &b.name == head && b.scope_start <= call.offset && call.offset < b.scope_end);
    match (refs.as_slice(), member) {
        // `use self::routes as local;`은 현재 파일 함수다. 그래프는 자기 자신 간선을 버린다.
        ([r], None) if !shadowed && r.current_file => match r.imported.as_deref() {
            Some(name) => local_fn(facts, from, name),
            None => Target::Unknown(None),
        },
        ([r], _) if !shadowed => match resolve_ref(project, from, r, member) {
            Target::Unknown(_) => Target::Unknown(None),
            target => target,
        },
        ([], None) if !shadowed => local_fn(facts, from, head),
        _ => Target::Unknown(None),
    }
}

/// 파일 `from`의 최상위 함수 `name`이 돌려주는 Router. 같은 이름 export가 하나여야 한다.
fn local_fn(facts: &RouteFacts, from: usize, name: &str) -> Target {
    let locals: BTreeSet<&Option<String>> = facts
        .exports
        .iter()
        .filter(|x| x.name == name)
        .map(|x| &x.local)
        .collect();
    if locals.len() == 1 {
        Target::Export(from, name.to_owned())
    } else {
        Target::Unknown(None)
    }
}

/// `target`을 내보내는 이름들.
fn export_names<'a>(facts: &'a RouteFacts, target: &Binding) -> Vec<&'a str> {
    facts
        .exports
        .iter()
        .filter(|x| {
            x.local.as_deref().is_some_and(
                |l| matches!(bound(facts, l, x.offset), Bound::Known(b) if std::ptr::eq(b, target)),
            )
        })
        .map(|x| x.name.as_str())
        .collect()
}

/// 마운트 호출이 붙이는 prefix. 문자열 상수가 아니면 `None`.
fn call_prefix(mount: &MountRule, call: &CallFact) -> Option<String> {
    Some(match &mount.prefix_kwarg {
        Some(k) => match call.kwargs.iter().find(|(name, _)| name == k) {
            Some((_, value)) => value.clone()?,
            None => String::new(),
        },
        None if call.args >= 2 => call.first_string.clone()?,
        None => String::new(),
    })
}

/// 라우터 `target`(파일 `at`)에 붙는 전체 prefix 후보. 같은 파일의 마운트와, #37 import로
/// 이 라우터를 가져와 붙이는 다른 파일의 마운트를 따라간다. 붙이는 곳이 없으면 자기 prefix만
/// 쓴다. `None`이면 prefix를 확정할 수 없다: prefix가 상수가 아니거나, 순환·깊이 초과이거나,
/// 따라갈 수 없는 모듈 참조를 붙이는 마운트가 이 라우터를 붙였을 수 있다.
fn mount_prefixes(
    rule: &Rule,
    mount: &MountRule,
    project: &Project,
    at: usize,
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
    let exported = export_names(&project.files[at].1, target);
    let mut out = Vec::new();
    let mut mounted = false;
    for &(from, call) in &project.mounts {
        let (file, facts) = &project.files[from];
        if call.method != mount.method || !rule.languages.contains(&file.language) {
            continue;
        }
        let same_file = from == at
            && call.last_ident.as_ref().is_some_and(|child| {
                matches!(bound(facts, child, call.offset), Bound::Known(b) if std::ptr::eq(b, target))
            });
        if !same_file {
            let child = match &call.last_call {
                Some(path) => resolve_call(project, from, call, path),
                None => match child_ref(facts, call) {
                    Some((r, member)) => resolve_ref(project, from, r, member),
                    None => continue,
                },
            };
            match child {
                Target::Export(to, name) if to == at && exported.contains(&name.as_str()) => {}
                Target::Unknown(None) if !exported.is_empty() => return None,
                Target::Unknown(Some(to)) if to == at => return None,
                _ => continue,
            }
        }
        mounted = true;
        let prefix = call_prefix(mount, call)?;
        let parent = router_binding(facts, call).ok()?;
        for p in mount_prefixes(rule, mount, project, from, parent, depth + 1)? {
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
    project: &Project,
    at: usize,
    call: &CallFact,
    path: &str,
) -> Result<Vec<String>, &'r str> {
    let Some(mount) = &rule.mount else {
        return Ok(vec![path.to_owned()]);
    };
    let unresolved = mount.reason.as_str();
    let target = router_binding(&project.files[at].1, call).map_err(|()| unresolved)?;
    let prefixes = mount_prefixes(rule, mount, project, at, target, 0).ok_or(unresolved)?;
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

fn apply(rule: &Rule, project: &Project, at: usize, roots: &[&str], out: &mut Out) {
    let (file, facts) = &project.files[at];
    match &rule.detect {
        Detect::FileExport {
            app_dirs,
            file_stem,
            exports,
            other_stems,
            outside_reason,
            no_export_reason,
            ambiguous_root_reason,
            segment_reasons,
        } => {
            let name = file.path.rsplit('/').next().unwrap_or(&file.path);
            // Only the final extension is dropped: `route.test.ts` is not `route`.
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            let route_dir = app_route_dir(&file.path, app_dirs, roots);
            if stem == file_stem.as_str() {
                let Some((route_path, resolved)) = route_dir else {
                    out.ignore(rule, file, outside_reason);
                    return;
                };
                let excluded = route_path.split('/').find_map(|seg| {
                    segment_reasons
                        .iter()
                        .find(|r| seg.starts_with(r.prefix.as_str()))
                });
                if let Some(r) = excluded {
                    out.ignore(rule, file, &r.reason);
                    return;
                }
                let before = (out.routes.len(), out.unsupported.len());
                for s in &file.symbols {
                    let callable = matches!(s.kind, SymbolKind::Function | SymbolKind::Variable);
                    if !(s.exported && callable && exports.contains(&s.name)) {
                        continue;
                    }
                    if resolved {
                        out.routes.push(Route {
                            file: file.path.clone(),
                            line: s.line,
                            method: s.name.clone(),
                            path: route_path.clone(),
                            rule_id: rule.id.clone(),
                        });
                    } else {
                        out.unsupported.push(RouteUnsupported {
                            file: file.path.clone(),
                            line: s.line,
                            method: s.name.clone(),
                            path: route_path.clone(),
                            reason: ambiguous_root_reason.clone(),
                            rule_id: rule.id.clone(),
                        });
                    }
                }
                if (out.routes.len(), out.unsupported.len()) == before {
                    out.ignore(rule, file, no_export_reason);
                }
            } else if let (Some(reason), Some(_)) = (other_stems.get(stem), route_dir) {
                out.ignore(rule, file, reason);
            }
        }
        Detect::MethodCall(call_rule) => apply_calls(rule, call_rule, false, project, at, out),
        Detect::Decorator(call_rule) => apply_calls(rule, call_rule, true, project, at, out),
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
                let paths = match mounted_paths(rule, project, at, call, path) {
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
    project: &Project,
    at: usize,
    out: &mut Out,
) {
    let (file, facts) = &project.files[at];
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
        match mounted_paths(rule, project, at, call, path) {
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

/// 앱 디렉터리 아래 파일이면 그 디렉터리의 URL 경로와, 앱 루트를 확정했는지 여부.
/// 라우트 그룹 `(name)`은 경로에서 뺀다.
///
/// 경로 안의 모든 앱 디렉터리 후보(`packages/` + `app/`, `packages/app/` + `src/app/` ...)를 본다.
/// 패키지를 선언한 manifest 디렉터리(`roots`)와 맞는 후보가 있으면 가장 깊은 것을 쓰고, 없으면
/// 후보들의 URL 경로가 모두 같을 때만 확정한다. 확정하지 못하면 가장 깊은 후보의 경로와 `false`.
fn app_route_dir(path: &str, app_dirs: &[String], roots: &[&str]) -> Option<(String, bool)> {
    let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mut candidates: Vec<(&str, String)> = Vec::new();
    for d in app_dirs {
        for (i, _) in path.match_indices(&format!("{d}/")) {
            if i > 0 && !path[..i].ends_with('/') {
                continue;
            }
            let root = path[..i].trim_end_matches('/');
            let segments: Vec<&str> = dir
                .get(i + d.len() + 1..)
                .unwrap_or("")
                .split('/')
                .filter(|s| !s.is_empty() && !(s.starts_with('(') && s.ends_with(')')))
                .collect();
            candidates.push((root, format!("/{}", segments.join("/"))));
        }
    }
    candidates.sort_by_key(|(root, _)| std::cmp::Reverse(root.len()));
    if let Some((_, route)) = candidates.iter().find(|(root, _)| roots.contains(root)) {
        return Some((route.clone(), true));
    }
    let (_, deepest) = candidates.first()?;
    let resolved = candidates.iter().all(|(_, route)| route == deepest);
    Some((deepest.clone(), resolved))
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
        let got = detect_routes(&rules, &files, &[("package.json", "express")]);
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
                last_module: None,
                last_member: None,
                last_call: None,
            }],
            bindings: Vec::new(),
            ..Default::default()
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
                last_module: None,
                last_member: None,
                last_call: None,
            }],
            bindings: vec![Binding {
                name: "app".into(),
                constructor: "express".into(),
                kwargs: Vec::new(),
                scope_start: 0,
                scope_end: 100,
            }],
            ..Default::default()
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
        let dirs: [String; 2] = ["app".into(), "src/app".into()];
        assert_eq!(
            app_route_dir("apps/web/src/app/(shop)/cart/route.ts", &dirs, &[]),
            Some(("/cart".into(), true))
        );
        assert_eq!(
            app_route_dir("app/route.ts", &dirs, &[]),
            Some(("/".into(), true))
        );
        assert_eq!(app_route_dir("components/route.ts", &dirs, &[]), None);
    }

    #[test]
    fn a_nested_app_root_comes_from_the_manifest_that_declares_next() {
        let dirs: [String; 2] = ["app".into(), "src/app".into()];
        let path = "packages/app/src/app/api/route.ts";
        assert_eq!(
            app_route_dir(path, &dirs, &["packages/app"]),
            Some(("/api".into(), true))
        );
        // `packages/` + `app/`와 `packages/app/` + `src/app/` 중 고를 근거가 없다.
        for roots in [&[][..], &[""][..]] {
            assert_eq!(
                app_route_dir(path, &dirs, roots),
                Some(("/api".into(), false))
            );
        }
        // 앱 디렉터리 안의 `app` 세그먼트도 루트 manifest가 있어야 확정한다.
        assert_eq!(
            app_route_dir("app/dashboard/app/route.ts", &dirs, &[]),
            Some(("/".into(), false))
        );
        assert_eq!(
            app_route_dir("app/dashboard/app/route.ts", &dirs, &[""]),
            Some(("/dashboard/app".into(), true))
        );

        let rules = RuleSet::builtin().expect("rules");
        let files = [(
            file(path, Language::TypeScript, &[], &[("GET", 1)]),
            RouteFacts::default(),
        )];
        let got = detect_routes(&rules, &files, &[("packages/app/package.json", "next")]);
        assert_eq!(got.routes.len(), 1);
        assert_eq!(got.routes[0].path, "/api");
        let got = detect_routes(&rules, &files, &[("package.json", "next")]);
        assert!(got.routes.is_empty());
        assert_eq!(
            (
                got.unsupported[0].path.as_str(),
                got.unsupported[0].reason.as_str()
            ),
            ("/api", "app_root_unresolved")
        );
    }

    #[test]
    fn next_parallel_and_intercepting_segments_are_not_routes() {
        let rules = RuleSet::builtin().expect("rules");
        let detect = |path: &str| {
            let files = [(
                file(path, Language::TypeScript, &[], &[("GET", 1)]),
                RouteFacts::default(),
            )];
            detect_routes(&rules, &files, &[("package.json", "next")])
        };
        let cases = [
            (
                "app/dashboard/@analytics/route.ts",
                "parallel_slot_not_route",
            ),
            ("app/@modal/(.)login/route.ts", "parallel_slot_not_route"),
            (
                "app/feed/(.)photo/route.ts",
                "intercepting_segment_not_route",
            ),
            (
                "app/feed/(..)photo/[id]/route.ts",
                "intercepting_segment_not_route",
            ),
            (
                "app/a/b/(..)(..)photo/route.ts",
                "intercepting_segment_not_route",
            ),
            (
                "src/app/(shop)/(...)photo/route.ts",
                "intercepting_segment_not_route",
            ),
        ];
        for (path, reason) in cases {
            let got = detect(path);
            assert!(got.routes.is_empty(), "{path}");
            assert_eq!(got.ignored.len(), 1, "{path}");
            assert_eq!(got.ignored[0].reason, reason, "{path}");
        }
        // A route group is still dropped and is not mistaken for interception.
        let got = detect("app/(api)/photo/route.ts");
        assert_eq!(got.routes.len(), 1);
        assert_eq!(got.routes[0].path, "/photo");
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
            ..Default::default()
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
            detect_routes(&rules, &files, &[("package.json", "next")]).routes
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
