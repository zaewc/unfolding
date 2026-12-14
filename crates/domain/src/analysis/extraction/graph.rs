//! #37 모듈 의존 그래프와 역방향 인덱스 (graph-v1).
//!
//! 순수 함수만 둔다. 구문 분석(tree-sitter)은 adapters가 맡고, 여기서는 파일별 추출 결과의
//! import를 저장소 안 파일로 해석해 간선·외부 패키지·역방향 인덱스를 만든다.
//! 계약과 기대값은 `tests/fixtures/analysis/graph/`에 있다.
//!
//! 그래프는 정적 import 관계이며 런타임 실행 경로를 증명하지 않는다.
//! 해석하지 못한 import는 간선에 넣지 않고 `unsupported`로 남긴다. 조용히 버리지 않는다.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub const CONTRACT_VERSION: &str = "graph-v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    TypeScript,
    JavaScript,
    Python,
    Rust,
    Go,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    /// 일반 import (TS/JS `import`, `require`).
    Static,
    /// 다시 내보내기 (TS/JS `export ... from`, Rust `pub use`).
    Reexport,
    /// 동적 `import()`. 실행 시점에만 불러온다.
    Dynamic,
    /// 모듈 자체 import (Python `import a.b`·서브모듈, Rust `mod`·모듈 경로 `use`).
    Module,
    /// 모듈 안 이름을 지정한 import (Python `from m import x`, Rust `use m::x`).
    Symbol,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JsForm {
    Static,
    Reexport,
    Dynamic,
}

/// 구문 분석기가 본 import 한 건. 해석 전 형태다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportSpec {
    /// TS/JS 모듈 지정자. `symbols`는 가져온 원래 이름(`default`, `*` 포함).
    Js {
        specifier: String,
        form: JsForm,
        symbols: Vec<String>,
    },
    /// Python `import a.b`.
    PyImport { module: String },
    /// Python `from <level 개의 .><module> import names`.
    PyFrom {
        level: u32,
        module: Option<String>,
        names: Vec<String>,
    },
    /// Rust 본문 없는 `mod name;`.
    RustMod { name: String },
    /// Rust `use` 트리를 펼친 경로 하나 (`["crate", "util", "helper"]`). `pub use`면 `public`.
    RustUse { path: Vec<String>, public: bool },
    /// Rust `extern crate name;`.
    RustExternCrate { name: String },
    /// Go `import "path"`. 별칭·`_`·`.`은 그래프에 영향이 없어 버린다.
    GoImport { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// 1부터 센 줄.
    pub line: u32,
    pub spec: ImportSpec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SymbolKind {
    Function,
    Class,
    Variable,
    Interface,
    Type,
    Enum,
    Struct,
    Trait,
    Const,
    Static,
    Macro,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub line: u32,
    pub exported: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsupportedReason {
    /// 상대 경로 import 대상 파일이 저장소에 없다.
    UnresolvedRelative,
    /// tsconfig paths·package imports 같은 별칭. 아직 해석하지 않는다.
    PathAlias,
    /// 저장소 안 패키지로 보이지만 하위 모듈 파일을 찾지 못했다.
    UnresolvedModule,
    /// Rust `mod` 선언에 맞는 파일이 없다.
    ModuleFileMissing,
    /// Rust 파일이 어떤 crate 루트의 `mod` 트리에도 연결되지 않아 `crate::` 경로를 풀 수 없다.
    ModuleNotInTree,
    /// 문자열 상수가 아닌 동적 지정자.
    NonLiteralSpecifier,
    /// 구문 오류가 있어 일부만 추출했다.
    SyntaxError,
    /// 시간·크기 한도로 파싱을 중단했다.
    ParseAborted,
}

/// 파서가 기록한 파일 단위 문제.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub line: Option<u32>,
    pub reason: UnsupportedReason,
    pub detail: Option<String>,
}

/// 파일 하나의 추출 결과. `path`는 `/` 구분 저장소 상대 경로.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileExtraction {
    pub path: String,
    pub language: Language,
    pub imports: Vec<Import>,
    pub symbols: Vec<Symbol>,
    pub issues: Vec<Issue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Edge {
    pub from: String,
    pub line: u32,
    pub to: String,
    pub kind: EdgeKind,
    pub symbols: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct External {
    pub from: String,
    pub line: u32,
    pub module: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphSymbol {
    pub file: String,
    pub name: String,
    pub kind: SymbolKind,
    pub line: u32,
    pub exported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unsupported {
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub reason: UnsupportedReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ModuleGraph {
    pub edges: Vec<Edge>,
    pub external: Vec<External>,
    pub symbols: Vec<GraphSymbol>,
    /// 대상 파일 → 그 파일을 import하는 파일 목록(정렬, 중복 없음).
    pub reverse_index: BTreeMap<String, Vec<String>>,
    pub unsupported: Vec<Unsupported>,
}

/// 해석 결과 한 건.
enum Resolved {
    Local(String, EdgeKind, Vec<String>),
    External(String),
    Skip(UnsupportedReason),
}

/// 파일별 추출 결과로 그래프를 만든다. `inventory`는 #35를 통과한 전체 파일 경로다
/// (CSS·JSON처럼 파싱하지 않은 파일도 import 대상이 될 수 있다).
pub fn build_graph(files: &[FileExtraction], inventory: &[&str]) -> ModuleGraph {
    build_graph_with_go_module(files, inventory, None)
}

/// `go_module`이 있으면(루트 `go.mod`의 module 경로, [`go_module_path`]) Go import를 그 경로로
/// 내부·외부로 가른다. 없으면 [`resolve_go`]의 휴리스틱을 쓴다.
pub fn build_graph_with_go_module(
    files: &[FileExtraction],
    inventory: &[&str],
    go_module: Option<&str>,
) -> ModuleGraph {
    let mut index = PathIndex::new(files, inventory);
    index.go_module = go_module.filter(|m| !m.is_empty()).map(str::to_owned);
    let rust = RustTree::new(files, &index);
    let mut out = ModuleGraph::default();
    let mut edges: BTreeMap<(String, u32, String, EdgeKind), Vec<String>> = BTreeMap::new();
    let mut external: BTreeSet<(String, u32, String)> = BTreeSet::new();

    for f in files {
        for issue in &f.issues {
            out.unsupported.push(Unsupported {
                file: f.path.clone(),
                line: issue.line,
                reason: issue.reason,
                detail: issue.detail.clone(),
            });
        }
        for s in &f.symbols {
            out.symbols.push(GraphSymbol {
                file: f.path.clone(),
                name: s.name.clone(),
                kind: s.kind,
                line: s.line,
                exported: s.exported,
            });
        }
        for import in &f.imports {
            for resolved in resolve(f, &import.spec, &index, &rust) {
                match resolved {
                    // 자기 자신을 가리키는 경로는 의존 관계가 아니다.
                    Resolved::Local(to, _, _) if to == f.path => {}
                    Resolved::Local(to, kind, symbols) => {
                        let merged = edges
                            .entry((f.path.clone(), import.line, to, kind))
                            .or_default();
                        for s in symbols {
                            if !merged.contains(&s) {
                                merged.push(s);
                            }
                        }
                    }
                    Resolved::External(module) => {
                        external.insert((f.path.clone(), import.line, module));
                    }
                    Resolved::Skip(reason) => out.unsupported.push(Unsupported {
                        file: f.path.clone(),
                        line: Some(import.line),
                        reason,
                        detail: Some(describe(&import.spec)),
                    }),
                }
            }
        }
    }

    let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for ((from, line, to, kind), symbols) in edges {
        reverse.entry(to.clone()).or_default().insert(from.clone());
        out.edges.push(Edge {
            from,
            line,
            to,
            kind,
            symbols,
        });
    }
    out.reverse_index = reverse
        .into_iter()
        .map(|(to, froms)| (to, froms.into_iter().collect()))
        .collect();
    out.external = external
        .into_iter()
        .map(|(from, line, module)| External { from, line, module })
        .collect();
    out.symbols
        .sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    out
}

fn resolve(
    f: &FileExtraction,
    spec: &ImportSpec,
    idx: &PathIndex,
    rust: &RustTree,
) -> Vec<Resolved> {
    match spec {
        ImportSpec::Js {
            specifier,
            form,
            symbols,
        } => {
            let kind = match form {
                JsForm::Static => EdgeKind::Static,
                JsForm::Reexport => EdgeKind::Reexport,
                JsForm::Dynamic => EdgeKind::Dynamic,
            };
            vec![resolve_js(&f.path, specifier, kind, symbols, idx)]
        }
        ImportSpec::PyImport { module } => vec![resolve_py_import(&f.path, module, idx)],
        ImportSpec::PyFrom {
            level,
            module,
            names,
        } => resolve_py_from(&f.path, *level, module.as_deref(), names, idx),
        ImportSpec::RustMod { name } => vec![match rust_mod_file(&f.path, name, idx) {
            Some(to) => Resolved::Local(to, EdgeKind::Module, Vec::new()),
            None => Resolved::Skip(UnsupportedReason::ModuleFileMissing),
        }],
        ImportSpec::RustUse { path, public } => vec![rust.resolve_use(&f.path, path, *public)],
        ImportSpec::RustExternCrate { name } => vec![Resolved::External(name.clone())],
        ImportSpec::GoImport { path } => resolve_go(path, idx),
    }
}

/// `go.mod`의 `module` 줄에서 module 경로를 읽는다. 따옴표·주석을 걷어낸다.
pub fn go_module_path(go_mod: &str) -> Option<String> {
    go_mod.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("module")?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let path = rest.split("//").next()?.trim();
        let path = path.trim_matches(|c| c == '"' || c == '`');
        (!path.is_empty()).then(|| path.to_owned())
    })
}

/// Go 패키지는 디렉터리다. module 경로를 알면 그 접두사를 가진 import만 내부(저장소 안 디렉터리의
/// 테스트 아닌 `.go` 파일마다 간선)이고 나머지는 외부다. 내부인데 디렉터리가 없으면 건너뛴다.
// shortcut: 루트 go.mod 하나만 본다. 하위 module(go.work, 중첩 go.mod)과 replace는 외부로 둔다.
// module 경로를 모르면 첫 구간에 `.`이 있는 경로가 저장소 디렉터리로 끝나는지로 추정한다.
fn resolve_go(path: &str, idx: &PathIndex) -> Vec<Resolved> {
    let external = || vec![Resolved::External(path.to_owned())];
    let target = match idx.go_module.as_deref() {
        Some(module) => {
            let rel = if path == module {
                ""
            } else if let Some(rel) = path
                .strip_prefix(module)
                .and_then(|rest| rest.strip_prefix('/'))
            {
                rel
            } else {
                return external();
            };
            if !rel.is_empty() && !idx.dirs.contains(rel) {
                return vec![Resolved::Skip(UnsupportedReason::ModuleFileMissing)];
            }
            rel.to_owned()
        }
        None => {
            if !path
                .split('/')
                .next()
                .is_some_and(|first| first.contains('.'))
            {
                return external();
            }
            let Some(target) = idx
                .dirs
                .iter()
                .filter(|d| {
                    path.strip_suffix(d.as_str())
                        .is_some_and(|rest| rest.ends_with('/'))
                })
                .max_by_key(|d| d.len())
            else {
                return external();
            };
            target.clone()
        }
    };
    let mut files: Vec<_> = idx
        .files
        .iter()
        .filter(|f| dir(f) == target && f.ends_with(".go") && !f.ends_with("_test.go"))
        .collect();
    files.sort();
    if files.is_empty() {
        return if idx.go_module.is_some() {
            vec![Resolved::Skip(UnsupportedReason::ModuleFileMissing)]
        } else {
            external()
        };
    }
    files
        .into_iter()
        .map(|f| Resolved::Local((*f).to_owned(), EdgeKind::Static, Vec::new()))
        .collect()
}

fn describe(spec: &ImportSpec) -> String {
    match spec {
        ImportSpec::Js { specifier, .. } => specifier.clone(),
        ImportSpec::PyImport { module } => module.clone(),
        ImportSpec::PyFrom { level, module, .. } => {
            format!(
                "{}{}",
                ".".repeat(*level as usize),
                module.as_deref().unwrap_or("")
            )
        }
        ImportSpec::RustMod { name } => format!("mod {name}"),
        ImportSpec::RustUse { path, .. } => path.join("::"),
        ImportSpec::RustExternCrate { name } => name.clone(),
        ImportSpec::GoImport { path } => path.clone(),
    }
}

/// 파일·디렉터리 존재 확인.
struct PathIndex<'a> {
    files: HashSet<&'a str>,
    dirs: HashSet<String>,
    go_module: Option<String>,
}

impl<'a> PathIndex<'a> {
    fn new(files: &'a [FileExtraction], inventory: &[&'a str]) -> Self {
        let files: HashSet<&str> = inventory
            .iter()
            .copied()
            .chain(files.iter().map(|f| f.path.as_str()))
            .collect();
        let mut dirs = HashSet::new();
        for p in &files {
            let mut d = *p;
            while let Some((parent, _)) = d.rsplit_once('/') {
                if !dirs.insert(parent.to_owned()) {
                    break;
                }
                d = parent;
            }
        }
        Self {
            files,
            dirs,
            go_module: None,
        }
    }

    fn file(&self, p: &str) -> Option<String> {
        self.files.contains(p).then(|| p.to_owned())
    }
}

fn dir(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

fn join(base: &str, rel: &str) -> String {
    if base.is_empty() {
        rel.to_owned()
    } else if rel.is_empty() {
        base.to_owned()
    } else {
        format!("{base}/{rel}")
    }
}

/// `.`·`..`을 정리한다. 저장소 루트 밖으로 나가면 `None`.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

// ---- TS/JS ----

const JS_EXTS: [&str; 9] = [
    ".ts", ".tsx", ".d.ts", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs",
];

fn resolve_js(
    from: &str,
    spec: &str,
    kind: EdgeKind,
    symbols: &[String],
    idx: &PathIndex,
) -> Resolved {
    let relative = spec == "." || spec == ".." || spec.starts_with("./") || spec.starts_with("../");
    if !relative {
        if spec.starts_with('/') {
            return Resolved::Skip(UnsupportedReason::UnresolvedRelative);
        }
        if spec.starts_with("@/") || spec.starts_with("~/") || spec.starts_with('#') {
            return Resolved::Skip(UnsupportedReason::PathAlias);
        }
        return Resolved::External(js_package(spec));
    }
    let Some(base) = normalize(&join(dir(from), spec)) else {
        return Resolved::Skip(UnsupportedReason::UnresolvedRelative);
    };
    // ESM TypeScript는 `./x.js`로 `x.ts`(또는 선언 파일)를 가리킨다.
    let esm: [(&str, &[&str]); 4] = [
        (".js", &[".ts", ".tsx", ".d.ts"]),
        (".jsx", &[".tsx", ".d.ts"]),
        (".mjs", &[".mts", ".d.mts"]),
        (".cjs", &[".cts", ".d.cts"]),
    ];
    let substituted: Vec<String> = esm
        .iter()
        .filter_map(|(js, ts)| base.strip_suffix(js).map(|stem| (stem, *ts)))
        .flat_map(|(stem, ts)| ts.iter().map(move |e| format!("{stem}{e}")))
        .collect();
    let from_ts = [".ts", ".tsx", ".mts", ".cts"]
        .iter()
        .any(|e| from.ends_with(e));
    let mut candidates = Vec::new();
    // TypeScript 파일에서는 치환한 TS 후보가 같은 이름의 JS 파일보다 먼저다.
    if from_ts {
        candidates.extend(substituted.iter().cloned());
    }
    candidates.push(base.clone());
    candidates.extend(JS_EXTS.iter().map(|e| format!("{base}{e}")));
    candidates.extend(
        JS_EXTS
            .iter()
            .map(|e| format!("{}{e}", join(&base, "index"))),
    );
    if !from_ts {
        candidates.extend(substituted);
    }
    match candidates.iter().find_map(|c| idx.file(c)) {
        Some(to) => Resolved::Local(to, kind, symbols.to_vec()),
        None => Resolved::Skip(UnsupportedReason::UnresolvedRelative),
    }
}

/// `@scope/pkg/sub` → `@scope/pkg`, `pkg/sub` → `pkg`.
fn js_package(spec: &str) -> String {
    let mut parts = spec.splitn(3, '/');
    let first = parts.next().unwrap_or(spec);
    match (first.starts_with('@'), parts.next()) {
        (true, Some(second)) => format!("{first}/{second}"),
        _ => first.to_owned(),
    }
}

// ---- Python ----

fn is_init(path: &str) -> bool {
    path == "__init__.py" || path.ends_with("/__init__.py")
}

/// `base` 디렉터리 아래 점 경로 모듈 파일. Python 탐색 순서를 따른다:
/// 중간 이름은 패키지여야 하고(같은 이름 `.py` 모듈이 있으면 그 아래로 내려갈 수 없다),
/// 마지막 이름은 일반 패키지(`__init__.py`)를 `.py`보다 먼저 본다.
fn py_module_file(base: &str, dotted: &[&str], idx: &PathIndex) -> Option<String> {
    let (last, parents) = dotted.split_last()?;
    let mut d = base.to_owned();
    for seg in parents {
        d = join(&d, seg);
        let regular = idx.files.contains(format!("{d}/__init__.py").as_str());
        let module = idx.files.contains(format!("{d}.py").as_str());
        if !regular && (module || !idx.dirs.contains(&d)) {
            return None;
        }
    }
    let p = join(&d, last);
    idx.file(&format!("{p}/__init__.py"))
        .or_else(|| idx.file(&format!("{p}.py")))
}

/// 최상위 이름이 이 루트에서 패키지·모듈로 존재하는지 (네임스페이스 패키지 포함).
fn py_root_has(root: &str, top: &str, idx: &PathIndex) -> bool {
    let p = join(root, top);
    idx.files.contains(format!("{p}.py").as_str()) || idx.dirs.contains(&p)
}

/// 절대 import 탐색 루트: 저장소 루트, `src/`, import하는 파일의 디렉터리.
fn py_roots(from: &str) -> Vec<&str> {
    let mut roots = vec!["", "src"];
    if !roots.contains(&dir(from)) {
        roots.push(dir(from));
    }
    roots
}

/// 최상위 이름을 가진 루트들. 네임스페이스 패키지는 여러 루트에 나뉠 수 있으므로
/// 모듈을 찾은 첫 루트를 쓴다. `Err(true)`는 로컬 패키지지만 모듈이 없음, `Err(false)`는 외부.
fn py_find_root<'r>(from: &'r str, dotted: &[&str], idx: &PathIndex) -> Result<&'r str, bool> {
    let roots: Vec<&str> = py_roots(from)
        .into_iter()
        .filter(|r| py_root_has(r, dotted[0], idx))
        .collect();
    roots
        .iter()
        .copied()
        .find(|r| py_module_file(r, dotted, idx).is_some())
        .ok_or(!roots.is_empty())
}

fn resolve_py_import(from: &str, module: &str, idx: &PathIndex) -> Resolved {
    let dotted: Vec<&str> = module.split('.').collect();
    match py_find_root(from, &dotted, idx) {
        Ok(root) => match py_module_file(root, &dotted, idx) {
            Some(to) => Resolved::Local(to, EdgeKind::Module, Vec::new()),
            None => Resolved::Skip(UnsupportedReason::UnresolvedModule),
        },
        Err(true) => Resolved::Skip(UnsupportedReason::UnresolvedModule),
        Err(false) => Resolved::External(dotted[0].to_owned()),
    }
}

fn resolve_py_from(
    from: &str,
    level: u32,
    module: Option<&str>,
    names: &[String],
    idx: &PathIndex,
) -> Vec<Resolved> {
    let dotted: Vec<&str> = module.map(|m| m.split('.').collect()).unwrap_or_default();
    if level == 0 && dotted.is_empty() {
        return vec![Resolved::Skip(UnsupportedReason::UnresolvedModule)];
    }
    // 모듈이 들어 있는 패키지 디렉터리.
    let pkg_dir = if level == 0 {
        match py_find_root(from, &dotted, idx) {
            Ok(root) => root.to_owned(),
            Err(true) => return vec![Resolved::Skip(UnsupportedReason::UnresolvedModule)],
            Err(false) => return vec![Resolved::External(dotted[0].to_owned())],
        }
    } else {
        let mut d = Some(dir(from).to_owned());
        for _ in 1..level {
            d = d.and_then(|d| (!d.is_empty()).then(|| dir(&d).to_owned()));
        }
        // 저장소 루트는 패키지가 아니다. 최상위 패키지를 넘는 상대 import는 해석하지 않는다.
        match d.filter(|d| !d.is_empty()) {
            Some(d) => d,
            None => return vec![Resolved::Skip(UnsupportedReason::UnresolvedRelative)],
        }
    };
    let miss = if level == 0 {
        UnsupportedReason::UnresolvedModule
    } else {
        UnsupportedReason::UnresolvedRelative
    };
    // `from . import x`의 대상은 패키지 자체(`__init__.py`)다.
    let target = if dotted.is_empty() {
        idx.file(&join(&pkg_dir, "__init__.py"))
    } else {
        py_module_file(&pkg_dir, &dotted, idx)
    };
    // 이름이 서브모듈이면 모듈 간선, 아니면 대상 모듈의 심볼이다.
    let sub_base = match &target {
        Some(t) if !is_init(t) => None,
        _ => Some(join(&pkg_dir, &dotted.join("/"))),
    };
    let mut out = Vec::new();
    let mut symbols = Vec::new();
    for name in names {
        let sub = sub_base
            .as_deref()
            .filter(|_| name != "*")
            .and_then(|b| py_module_file(b, &[name.as_str()], idx));
        match sub {
            Some(to) => out.push(Resolved::Local(to, EdgeKind::Module, vec![name.clone()])),
            None => symbols.push(name.clone()),
        }
    }
    if !symbols.is_empty() {
        out.push(match target {
            Some(to) => Resolved::Local(to, EdgeKind::Symbol, symbols),
            None => Resolved::Skip(miss),
        });
    }
    out
}

// ---- Rust ----

/// crate 루트 파일인지 (`src/main.rs`, `src/lib.rs`, `src/bin/*`, `tests|examples|benches/*.rs`, `build.rs`).
fn is_crate_root(path: &str) -> bool {
    let segs: Vec<&str> = path.split('/').collect();
    let n = segs.len();
    let last = segs[n - 1];
    let parent = if n >= 2 { segs[n - 2] } else { "" };
    let grand = if n >= 3 { segs[n - 3] } else { "" };
    (parent == "src" && (last == "main.rs" || last == "lib.rs"))
        || (parent == "bin" && grand == "src" && last.ends_with(".rs"))
        || (grand == "bin" && n >= 4 && segs[n - 4] == "src" && last == "main.rs")
        || (matches!(parent, "tests" | "examples" | "benches") && last.ends_with(".rs"))
        || (matches!(grand, "tests" | "examples" | "benches") && last == "main.rs")
        // build script는 패키지 루트에 있다. `src/` 아래 `build.rs`는 일반 모듈이다.
        || (last == "build.rs" && !segs.contains(&"src"))
}

/// 이 파일 안 `mod x;`가 찾는 디렉터리.
fn rust_mod_dir(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    if is_crate_root(path) || name == "mod.rs" {
        dir(path).to_owned()
    } else {
        join(dir(path), name.trim_end_matches(".rs"))
    }
}

fn rust_mod_file(from: &str, name: &str, idx: &PathIndex) -> Option<String> {
    let base = rust_mod_dir(from);
    idx.file(&format!("{}.rs", join(&base, name)))
        .or_else(|| idx.file(&format!("{}/mod.rs", join(&base, name))))
}

/// crate 루트에서 `mod` 선언을 따라 만든 모듈 트리.
struct RustTree {
    /// 파일 → (crate 루트, 모듈 경로).
    module_of: HashMap<String, (String, Vec<String>)>,
    /// (crate 루트, 모듈 경로) → 파일.
    file_of: HashMap<(String, Vec<String>), String>,
}

impl RustTree {
    fn new(files: &[FileExtraction], idx: &PathIndex) -> Self {
        let mods: HashMap<&str, Vec<&str>> = files
            .iter()
            .filter(|f| f.language == Language::Rust)
            .map(|f| {
                let names = f
                    .imports
                    .iter()
                    .filter_map(|i| match &i.spec {
                        ImportSpec::RustMod { name } => Some(name.as_str()),
                        _ => None,
                    })
                    .collect();
                (f.path.as_str(), names)
            })
            .collect();
        let mut tree = Self {
            module_of: HashMap::new(),
            file_of: HashMap::new(),
        };
        let mut roots: Vec<&str> = mods.keys().copied().filter(|p| is_crate_root(p)).collect();
        roots.sort_unstable();
        for root in roots {
            let mut stack = vec![(root.to_owned(), Vec::<String>::new())];
            while let Some((file, path)) = stack.pop() {
                if tree.module_of.contains_key(&file) {
                    continue;
                }
                for name in mods.get(file.as_str()).into_iter().flatten() {
                    if let Some(child) = rust_mod_file(&file, name, idx) {
                        let mut p = path.clone();
                        p.push((*name).to_owned());
                        stack.push((child, p));
                    }
                }
                tree.file_of
                    .insert((root.to_owned(), path.clone()), file.clone());
                tree.module_of.insert(file, (root.to_owned(), path));
            }
        }
        tree
    }

    fn resolve_use(&self, from: &str, path: &[String], public: bool) -> Resolved {
        let segs: Vec<&str> = path
            .iter()
            .map(String::as_str)
            .skip_while(|s| s.is_empty())
            .collect();
        let Some(&first) = segs.first() else {
            return Resolved::Skip(UnsupportedReason::UnresolvedModule);
        };
        let here = self.module_of.get(from);
        let local_first = matches!(first, "crate" | "self" | "super");
        let Some((root, current)) = here else {
            return if local_first {
                Resolved::Skip(UnsupportedReason::ModuleNotInTree)
            } else {
                Resolved::External(first.to_owned())
            };
        };
        let mut abs: Vec<String> = Vec::new();
        let mut rest = segs.as_slice();
        match first {
            "crate" => rest = &rest[1..],
            "self" => {
                abs.clone_from(current);
                rest = &rest[1..];
            }
            "super" => {
                abs.clone_from(current);
                while rest.first() == Some(&"super") {
                    if abs.pop().is_none() {
                        return Resolved::Skip(UnsupportedReason::UnresolvedModule);
                    }
                    rest = &rest[1..];
                }
            }
            name => {
                // 2018 이후 경로: 현재 모듈의 하위 모듈 이름이면 로컬이다.
                let mut child = current.clone();
                child.push(name.to_owned());
                if !self.file_of.contains_key(&(root.clone(), child)) {
                    return Resolved::External(name.to_owned());
                }
                abs.clone_from(current);
            }
        }
        abs.extend(rest.iter().map(|s| (*s).to_owned()));
        // 가장 긴 모듈 경로 접두사가 대상 파일이다.
        // 다른 crate 루트가 이 루트 파일을 이미 `mod`로 가져가면 루트 항목이 없을 수 있다.
        let Some((file, k)) = (0..=abs.len()).rev().find_map(|k| {
            self.file_of
                .get(&(root.clone(), abs[..k].to_vec()))
                .map(|f| (f.clone(), k))
        }) else {
            return Resolved::Skip(UnsupportedReason::ModuleNotInTree);
        };
        let remaining: Vec<&String> = abs[k..].iter().filter(|s| *s != "self").collect();
        let kind = match (public, remaining.is_empty()) {
            (true, _) => EdgeKind::Reexport,
            (false, true) => EdgeKind::Module,
            (false, false) => EdgeKind::Symbol,
        };
        let symbols = remaining
            .first()
            .map(|s| vec![(*s).clone()])
            .unwrap_or_default();
        Resolved::Local(file, kind, symbols)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, language: Language, imports: Vec<(u32, ImportSpec)>) -> FileExtraction {
        FileExtraction {
            path: path.to_owned(),
            language,
            imports: imports
                .into_iter()
                .map(|(line, spec)| Import { line, spec })
                .collect(),
            symbols: Vec::new(),
            issues: Vec::new(),
        }
    }

    fn js(spec: &str, form: JsForm, symbols: &[&str]) -> ImportSpec {
        ImportSpec::Js {
            specifier: spec.to_owned(),
            form,
            symbols: symbols.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn rust_use(path: &str, public: bool) -> ImportSpec {
        ImportSpec::RustUse {
            path: path.split("::").map(str::to_owned).collect(),
            public,
        }
    }

    type Row = (String, u32, String, EdgeKind, Vec<String>);

    fn edge(e: &Edge) -> Row {
        (
            e.from.clone(),
            e.line,
            e.to.clone(),
            e.kind,
            e.symbols.clone(),
        )
    }

    fn e(from: &str, line: u32, to: &str, kind: EdgeKind, symbols: &[&str]) -> Row {
        (
            from.to_owned(),
            line,
            to.to_owned(),
            kind,
            symbols.iter().map(|s| (*s).to_owned()).collect(),
        )
    }

    fn reasons(g: &ModuleGraph) -> Vec<(u32, UnsupportedReason)> {
        g.unsupported
            .iter()
            .map(|u| (u.line.unwrap_or(0), u.reason))
            .collect()
    }

    #[test]
    fn js_resolves_relative_index_and_esm_extension() {
        let files = [
            file(
                "src/app.ts",
                Language::TypeScript,
                vec![
                    (1, js("./lib", JsForm::Static, &["lib"])),
                    (2, js("./util.js", JsForm::Static, &["u"])),
                    (3, js("./styles.css", JsForm::Static, &[])),
                    (4, js("./lib/format", JsForm::Dynamic, &[])),
                ],
            ),
            file(
                "src/lib/index.ts",
                Language::TypeScript,
                vec![(1, js("./format", JsForm::Reexport, &["fmt"]))],
            ),
            file("src/lib/format.ts", Language::TypeScript, vec![]),
            file("src/util.ts", Language::TypeScript, vec![]),
        ];
        let g = build_graph(&files, &["src/styles.css"]);
        let got: Vec<_> = g.edges.iter().map(edge).collect();
        assert_eq!(
            got,
            vec![
                e(
                    "src/app.ts",
                    1,
                    "src/lib/index.ts",
                    EdgeKind::Static,
                    &["lib"]
                ),
                e("src/app.ts", 2, "src/util.ts", EdgeKind::Static, &["u"]),
                e("src/app.ts", 3, "src/styles.css", EdgeKind::Static, &[]),
                e("src/app.ts", 4, "src/lib/format.ts", EdgeKind::Dynamic, &[]),
                e(
                    "src/lib/index.ts",
                    1,
                    "src/lib/format.ts",
                    EdgeKind::Reexport,
                    &["fmt"]
                ),
            ]
        );
        assert_eq!(
            g.reverse_index["src/lib/format.ts"],
            vec!["src/app.ts".to_owned(), "src/lib/index.ts".to_owned()]
        );
        assert!(g.unsupported.is_empty());
    }

    #[test]
    fn js_records_unresolved_alias_and_external_without_edges() {
        let files = [file(
            "web/a.tsx",
            Language::TypeScript,
            vec![
                (1, js("./missing", JsForm::Static, &["x"])),
                (2, js("@/components/x", JsForm::Static, &["x"])),
                (3, js("@scope/pkg/sub", JsForm::Static, &["y"])),
                (4, js("react-dom/client", JsForm::Static, &["z"])),
                (5, js("../../outside", JsForm::Static, &[])),
            ],
        )];
        let g = build_graph(&files, &[]);
        assert!(g.edges.is_empty());
        let ext: Vec<_> = g
            .external
            .iter()
            .map(|x| (x.line, x.module.as_str()))
            .collect();
        assert_eq!(ext, vec![(3, "@scope/pkg"), (4, "react-dom")]);
        assert_eq!(
            reasons(&g),
            vec![
                (1, UnsupportedReason::UnresolvedRelative),
                (2, UnsupportedReason::PathAlias),
                (5, UnsupportedReason::UnresolvedRelative),
            ]
        );
        assert_eq!(g.unsupported[0].detail.as_deref(), Some("./missing"));
    }

    #[test]
    fn python_separates_submodules_symbols_and_externals() {
        let files = [
            file(
                "app.py",
                Language::Python,
                vec![
                    (
                        1,
                        ImportSpec::PyImport {
                            module: "pkg.core".into(),
                        },
                    ),
                    (
                        2,
                        ImportSpec::PyImport {
                            module: "os.path".into(),
                        },
                    ),
                    (
                        3,
                        ImportSpec::PyImport {
                            module: "pkg.nope".into(),
                        },
                    ),
                ],
            ),
            file(
                "pkg/core.py",
                Language::Python,
                vec![
                    (
                        1,
                        ImportSpec::PyFrom {
                            level: 1,
                            module: None,
                            names: vec!["util".into(), "VERSION".into()],
                        },
                    ),
                    (
                        2,
                        ImportSpec::PyFrom {
                            level: 1,
                            module: Some("util".into()),
                            names: vec!["helper".into()],
                        },
                    ),
                    (
                        3,
                        ImportSpec::PyFrom {
                            level: 0,
                            module: Some("pkg.util".into()),
                            names: vec!["*".into()],
                        },
                    ),
                    (
                        4,
                        ImportSpec::PyFrom {
                            level: 3,
                            module: None,
                            names: vec!["x".into()],
                        },
                    ),
                ],
            ),
            file("pkg/util.py", Language::Python, vec![]),
            file("pkg/__init__.py", Language::Python, vec![]),
        ];
        let g = build_graph(&files, &[]);
        let got: Vec<_> = g.edges.iter().map(edge).collect();
        assert_eq!(
            got,
            vec![
                e("app.py", 1, "pkg/core.py", EdgeKind::Module, &[]),
                e(
                    "pkg/core.py",
                    1,
                    "pkg/__init__.py",
                    EdgeKind::Symbol,
                    &["VERSION"]
                ),
                e("pkg/core.py", 1, "pkg/util.py", EdgeKind::Module, &["util"]),
                e(
                    "pkg/core.py",
                    2,
                    "pkg/util.py",
                    EdgeKind::Symbol,
                    &["helper"]
                ),
                e("pkg/core.py", 3, "pkg/util.py", EdgeKind::Symbol, &["*"]),
            ]
        );
        assert_eq!(g.external.len(), 1);
        assert_eq!(g.external[0].module, "os");
        assert_eq!(
            reasons(&g),
            vec![
                (3, UnsupportedReason::UnresolvedModule),
                (4, UnsupportedReason::UnresolvedRelative),
            ]
        );
    }

    #[test]
    fn rust_follows_mod_tree_for_crate_self_super_and_reexport() {
        let files = [
            file(
                "src/lib.rs",
                Language::Rust,
                vec![
                    (1, ImportSpec::RustMod { name: "net".into() }),
                    (
                        2,
                        ImportSpec::RustMod {
                            name: "gone".into(),
                        },
                    ),
                    (3, rust_use("net::Client", true)),
                    (4, rust_use("serde::Serialize", false)),
                    (
                        5,
                        ImportSpec::RustExternCrate {
                            name: "alloc".into(),
                        },
                    ),
                ],
            ),
            file(
                "src/net/mod.rs",
                Language::Rust,
                vec![
                    (
                        1,
                        ImportSpec::RustMod {
                            name: "http".into(),
                        },
                    ),
                    (2, rust_use("self::http", false)),
                ],
            ),
            file(
                "src/net/http.rs",
                Language::Rust,
                vec![
                    (1, rust_use("super::super::Thing", false)),
                    (2, rust_use("crate::net::http::Inner", false)),
                ],
            ),
            file(
                "src/orphan.rs",
                Language::Rust,
                vec![(1, rust_use("crate::x", false))],
            ),
        ];
        let g = build_graph(&files, &[]);
        let got: Vec<_> = g.edges.iter().map(edge).collect();
        assert_eq!(
            got,
            vec![
                e("src/lib.rs", 1, "src/net/mod.rs", EdgeKind::Module, &[]),
                e(
                    "src/lib.rs",
                    3,
                    "src/net/mod.rs",
                    EdgeKind::Reexport,
                    &["Client"]
                ),
                e(
                    "src/net/http.rs",
                    1,
                    "src/lib.rs",
                    EdgeKind::Symbol,
                    &["Thing"]
                ),
                e(
                    "src/net/mod.rs",
                    1,
                    "src/net/http.rs",
                    EdgeKind::Module,
                    &[]
                ),
                e(
                    "src/net/mod.rs",
                    2,
                    "src/net/http.rs",
                    EdgeKind::Module,
                    &[]
                ),
            ]
        );
        let ext: Vec<_> = g.external.iter().map(|x| x.module.as_str()).collect();
        assert_eq!(ext, vec!["serde", "alloc"]);
        assert_eq!(
            reasons(&g),
            vec![
                (2, UnsupportedReason::ModuleFileMissing),
                (1, UnsupportedReason::ModuleNotInTree),
            ]
        );
    }

    #[test]
    fn resolution_follows_language_lookup_order() {
        let files = [
            file(
                "web/app.ts",
                Language::TypeScript,
                vec![(1, js("./util.js", JsForm::Static, &[]))],
            ),
            file(
                "web/legacy.js",
                Language::JavaScript,
                vec![(1, js("./util.js", JsForm::Static, &[]))],
            ),
            file(
                "app.py",
                Language::Python,
                vec![
                    (
                        1,
                        ImportSpec::PyImport {
                            module: "pkg".into(),
                        },
                    ),
                    (
                        2,
                        ImportSpec::PyImport {
                            module: "pkg.sub.leaf".into(),
                        },
                    ),
                    (
                        3,
                        ImportSpec::PyImport {
                            module: "ns.worker".into(),
                        },
                    ),
                    (
                        4,
                        ImportSpec::PyFrom {
                            level: 1,
                            module: None,
                            names: vec!["x".into()],
                        },
                    ),
                ],
            ),
            file(
                "tests/smoke/main.rs",
                Language::Rust,
                vec![(
                    1,
                    ImportSpec::RustMod {
                        name: "support".into(),
                    },
                )],
            ),
        ];
        let inventory = [
            "web/util.ts",
            "web/util.js",
            "pkg.py",
            "pkg/__init__.py",
            "pkg/sub.py",
            "pkg/sub/leaf.py",
            "ns/other.py",
            "src/ns/worker.py",
            "x.py",
            "tests/smoke/support.rs",
        ];
        let g = build_graph(&files, &inventory);
        let got: Vec<_> = g.edges.iter().map(edge).collect();
        assert_eq!(
            got,
            vec![
                e("app.py", 1, "pkg/__init__.py", EdgeKind::Module, &[]),
                e("app.py", 3, "src/ns/worker.py", EdgeKind::Module, &[]),
                e(
                    "tests/smoke/main.rs",
                    1,
                    "tests/smoke/support.rs",
                    EdgeKind::Module,
                    &[]
                ),
                e("web/app.ts", 1, "web/util.ts", EdgeKind::Static, &[]),
                e("web/legacy.js", 1, "web/util.js", EdgeKind::Static, &[]),
            ]
        );
        assert_eq!(
            reasons(&g),
            vec![
                (2, UnsupportedReason::UnresolvedModule),
                (4, UnsupportedReason::UnresolvedRelative),
            ]
        );
    }

    #[test]
    fn parser_issues_and_symbols_are_carried_over() {
        let mut f = file("a.py", Language::Python, vec![]);
        f.symbols.push(Symbol {
            name: "run".into(),
            kind: SymbolKind::Function,
            line: 3,
            exported: true,
        });
        f.issues.push(Issue {
            line: Some(2),
            reason: UnsupportedReason::SyntaxError,
            detail: None,
        });
        let g = build_graph(&[f], &[]);
        assert_eq!(g.symbols[0].file, "a.py");
        assert_eq!(reasons(&g), vec![(2, UnsupportedReason::SyntaxError)]);
    }
}
