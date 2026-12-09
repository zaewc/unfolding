//! #37 tree-sitter 구문 추출 (graph-v1 입력).
//!
//! 파일 하나를 파싱해 import·최상위 심볼을 [`FileExtraction`]으로 돌려준다. 해석과 그래프는
//! domain의 `graph::build_graph`가 맡는다. 분석 대상 코드는 데이터로만 다룬다: 실행하지 않고,
//! 크기·시간 한도를 넘으면 파싱을 멈추고, 구문 오류가 있으면 읽을 수 있는 부분만 추출한다.
//! 트리 순회는 재귀 없이 커서로 해서 깊게 중첩된 입력에도 스택이 넘치지 않는다.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use tree_sitter::{Node, ParseOptions, ParseState, Parser};
use unfolding_domain::analysis::extraction::graph::{
    FileExtraction, Import, ImportSpec, Issue, JsForm, Language, Symbol, SymbolKind,
    UnsupportedReason,
};
use unfolding_domain::analysis::extraction::routes::RouteFacts;

mod facts;

/// 파일 하나의 파싱 한도.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_bytes: usize,
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 1024 * 1024,
            timeout: Duration::from_secs(2),
        }
    }
}

/// 확장자로 언어를 고른다. 지원하지 않는 파일은 `None`.
pub fn language_for(path: &str) -> Option<Language> {
    let ext = path.rsplit_once('.')?.1;
    match ext {
        "ts" | "tsx" | "mts" | "cts" => Some(Language::TypeScript),
        "js" | "jsx" | "mjs" | "cjs" => Some(Language::JavaScript),
        "py" => Some(Language::Python),
        "rs" => Some(Language::Rust),
        "go" => Some(Language::Go),
        _ => None,
    }
}

fn grammar(path: &str, language: Language) -> tree_sitter::Language {
    match language {
        Language::TypeScript if path.ends_with(".tsx") => {
            tree_sitter_typescript::LANGUAGE_TSX.into()
        }
        Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        Language::Python => tree_sitter_python::LANGUAGE.into(),
        Language::Rust => tree_sitter_rust::LANGUAGE.into(),
        Language::Go => tree_sitter_go::LANGUAGE.into(),
    }
}

/// 기본 한도로 추출한다. 지원하지 않는 언어면 `None`.
pub fn extract_file(path: &str, content: &str) -> Option<FileExtraction> {
    extract_file_with(path, content, Limits::default())
}

pub fn extract_file_with(path: &str, content: &str, limits: Limits) -> Option<FileExtraction> {
    extract_all(path, content, limits).map(|(file, _)| file)
}

/// #37 추출 결과와 #38 Route 규칙에 쓰는 호출·바인딩 사실을 한 번의 파싱으로 만든다.
pub fn extract_all(
    path: &str,
    content: &str,
    limits: Limits,
) -> Option<(FileExtraction, RouteFacts)> {
    let language = language_for(path)?;
    let mut out = FileExtraction {
        path: path.to_owned(),
        language,
        imports: Vec::new(),
        symbols: Vec::new(),
        issues: Vec::new(),
    };
    if content.len() > limits.max_bytes {
        out.issue(None, UnsupportedReason::ParseAborted, "size_limit");
        return Some((out, RouteFacts::default()));
    }
    let mut parser = Parser::new();
    if parser.set_language(&grammar(path, language)).is_err() {
        out.issue(
            None,
            UnsupportedReason::ParseAborted,
            "grammar_incompatible",
        );
        return Some((out, RouteFacts::default()));
    }
    let started = Instant::now();
    let mut progress = |_: &ParseState| {
        if started.elapsed() > limits.timeout {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let bytes = content.as_bytes();
    let tree = parser.parse_with_options(
        &mut |offset, _| bytes.get(offset..).unwrap_or_default(),
        None,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    );
    let Some(tree) = tree else {
        out.issue(None, UnsupportedReason::ParseAborted, "timeout");
        return Some((out, RouteFacts::default()));
    };
    let root = tree.root_node();
    if root.has_error() {
        let mut first = None;
        walk(root, |n| {
            if first.is_none() && (n.is_error() || n.is_missing()) {
                first = Some(line(n));
            }
            first.is_none()
        });
        out.issues.push(Issue {
            line: first,
            reason: UnsupportedReason::SyntaxError,
            detail: None,
        });
    }
    let src = Source(content);
    match language {
        Language::TypeScript | Language::JavaScript => js(root, src, &mut out),
        Language::Python => python(root, src, &mut out),
        Language::Rust => rust(root, src, &mut out),
        Language::Go => go(root, src, &mut out),
    }
    let facts = facts::collect(root, src, language);
    Some((out, facts))
}

trait Record {
    fn issue(&mut self, line: Option<u32>, reason: UnsupportedReason, detail: &str);
    fn import(&mut self, n: Node, spec: ImportSpec);
    fn symbol(&mut self, n: Node, name: &str, kind: SymbolKind, exported: bool);
}

impl Record for FileExtraction {
    fn issue(&mut self, line: Option<u32>, reason: UnsupportedReason, detail: &str) {
        self.issues.push(Issue {
            line,
            reason,
            detail: Some(detail.to_owned()),
        });
    }

    fn import(&mut self, n: Node, spec: ImportSpec) {
        self.imports.push(Import {
            line: line(n),
            spec,
        });
    }

    fn symbol(&mut self, n: Node, name: &str, kind: SymbolKind, exported: bool) {
        if !name.is_empty() {
            self.symbols.push(Symbol {
                name: name.to_owned(),
                kind,
                line: line(n),
                exported,
            });
        }
    }
}

#[derive(Clone, Copy)]
struct Source<'a>(&'a str);

impl<'a> Source<'a> {
    fn text(self, n: Node) -> &'a str {
        self.0.get(n.byte_range()).unwrap_or_default()
    }

    fn field(self, n: Node, name: &str) -> &'a str {
        n.child_by_field_name(name).map_or("", |c| self.text(c))
    }
}

fn line(n: Node) -> u32 {
    u32::try_from(n.start_position().row)
        .unwrap_or(u32::MAX - 1)
        .saturating_add(1)
}

/// 전위 순회. `f`가 `false`를 돌려주면 그 노드의 자식으로 내려가지 않는다.
fn walk<'t>(root: Node<'t>, mut f: impl FnMut(Node<'t>) -> bool) {
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if f(node) && cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

fn named_children<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = n.walk();
    n.named_children(&mut cursor).collect()
}

fn has_child(n: Node, kind: &str) -> bool {
    let mut cursor = n.walk();
    n.children(&mut cursor).any(|c| c.kind() == kind)
}

// ---- TS/JS ----

/// 문자열 상수 값: 따옴표 문자열과 치환 없는 템플릿(`` `./x` ``). 치환·이스케이프가 섞인
/// 템플릿처럼 값을 그대로 옮길 수 없으면 `None`.
fn js_string<'a>(n: Node, src: Source<'a>) -> Option<&'a str> {
    if !matches!(n.kind(), "string" | "template_string") {
        return None;
    }
    let parts = named_children(n);
    match parts.as_slice() {
        [] => Some(""),
        [one] if one.kind() == "string_fragment" => Some(src.text(*one)),
        _ => None,
    }
}

/// `import_specifier`·`export_specifier`의 원래 이름.
fn js_spec_name(n: Node, src: Source) -> String {
    n.child_by_field_name("name")
        .map(|name| {
            js_string(name, src)
                .unwrap_or_else(|| src.text(name))
                .to_owned()
        })
        .unwrap_or_default()
}

fn js(root: Node, src: Source, out: &mut FileExtraction) {
    let mut local_exports = Vec::new();
    for stmt in named_children(root) {
        match stmt.kind() {
            "import_statement" => js_import(stmt, src, out),
            "export_statement" => {
                js_export(stmt, src, out);
                if stmt.child_by_field_name("source").is_none() {
                    local_exports.extend(js_local_exports(stmt, src));
                }
            }
            _ => js_declaration(stmt, src, out, false),
        }
    }
    // `export { handler as GET }`, `export default handler`: 선언과 나눈 export를 심볼에 반영한다.
    // 공개 이름이 다르면 같은 선언(종류·줄)을 공개 이름으로 하나 더 둔다. 다른 모듈에서 가져온
    // 이름은 이 파일의 선언이 아니므로 건너뛴다(import 간선으로 이미 남는다).
    let mut index: HashMap<String, usize> = HashMap::new();
    for (i, s) in out.symbols.iter().enumerate() {
        index.entry(s.name.clone()).or_insert(i);
    }
    let mut exported: HashSet<String> = out
        .symbols
        .iter()
        .filter(|s| s.exported)
        .map(|s| s.name.clone())
        .collect();
    for (name, public) in local_exports {
        let Some(&i) = index.get(&name) else {
            continue;
        };
        if public == name {
            out.symbols[i].exported = true;
            exported.insert(name);
        } else if exported.insert(public.clone()) {
            let mut alias = out.symbols[i].clone();
            alias.name = public;
            alias.exported = true;
            out.symbols.push(alias);
        }
    }
    // 동적 `import()`와 `require()`는 어디에나 올 수 있다. 오류 노드 안은 건너뛴다.
    walk(root, |n| {
        if n.is_error() {
            return false;
        }
        if n.kind() == "call_expression" {
            js_call(n, src, out);
        }
        true
    });
}

fn js_import(stmt: Node, src: Source, out: &mut FileExtraction) {
    let source = stmt.child_by_field_name("source").or_else(|| {
        named_children(stmt)
            .into_iter()
            .find(|c| c.kind() == "import_require_clause")
            .and_then(|c| c.child_by_field_name("source"))
    });
    let Some(specifier) = source.and_then(|s| js_string(s, src)) else {
        return;
    };
    let mut symbols = Vec::new();
    for part in named_children(stmt) {
        match part.kind() {
            "import_clause" => {
                for c in named_children(part) {
                    match c.kind() {
                        "identifier" => symbols.push("default".to_owned()),
                        "namespace_import" => symbols.push("*".to_owned()),
                        "named_imports" => symbols.extend(
                            named_children(c)
                                .into_iter()
                                .filter(|s| s.kind() == "import_specifier")
                                .map(|s| js_spec_name(s, src)),
                        ),
                        _ => {}
                    }
                }
            }
            "import_require_clause" => symbols.push("default".to_owned()),
            _ => {}
        }
    }
    out.import(
        stmt,
        ImportSpec::Js {
            specifier: specifier.to_owned(),
            form: JsForm::Static,
            symbols,
        },
    );
}

fn js_export(stmt: Node, src: Source, out: &mut FileExtraction) {
    if let Some(source) = stmt.child_by_field_name("source") {
        let Some(specifier) = js_string(source, src) else {
            return;
        };
        let mut symbols = Vec::new();
        if has_child(stmt, "*") {
            symbols.push("*".to_owned());
        }
        for c in named_children(stmt) {
            if c.kind() == "export_clause" {
                symbols.extend(
                    named_children(c)
                        .into_iter()
                        .filter(|s| s.kind() == "export_specifier")
                        .map(|s| js_spec_name(s, src)),
                );
            }
        }
        out.import(
            stmt,
            ImportSpec::Js {
                specifier: specifier.to_owned(),
                form: JsForm::Reexport,
                symbols,
            },
        );
    } else if let Some(decl) = stmt.child_by_field_name("declaration") {
        js_declaration(decl, src, out, true);
    }
}

/// 출처 없는 export 절과 `export default <식별자>`의 (로컬 이름, 공개 이름).
fn js_local_exports(stmt: Node, src: Source) -> Vec<(String, String)> {
    if let Some(value) = stmt.child_by_field_name("value") {
        return if value.kind() == "identifier" {
            vec![(src.text(value).to_owned(), "default".to_owned())]
        } else {
            Vec::new()
        };
    }
    named_children(stmt)
        .into_iter()
        .filter(|c| c.kind() == "export_clause")
        .flat_map(named_children)
        .filter(|s| s.kind() == "export_specifier")
        .map(|s| {
            let name = js_spec_name(s, src);
            let public = s
                .child_by_field_name("alias")
                .map(|a| js_string(a, src).unwrap_or_else(|| src.text(a)).to_owned())
                .unwrap_or_else(|| name.clone());
            (name, public)
        })
        .collect()
}

fn js_declaration(n: Node, src: Source, out: &mut FileExtraction, exported: bool) {
    let kind = match n.kind() {
        "function_declaration" | "generator_function_declaration" | "function_signature" => {
            SymbolKind::Function
        }
        "class_declaration" | "abstract_class_declaration" => SymbolKind::Class,
        "interface_declaration" => SymbolKind::Interface,
        "type_alias_declaration" => SymbolKind::Type,
        "enum_declaration" => SymbolKind::Enum,
        "lexical_declaration" | "variable_declaration" => {
            for d in named_children(n) {
                let name = d.child_by_field_name("name");
                if d.kind() == "variable_declarator"
                    && name.is_some_and(|x| x.kind() == "identifier")
                {
                    out.symbol(n, src.field(d, "name"), SymbolKind::Variable, exported);
                }
            }
            return;
        }
        _ => return,
    };
    out.symbol(n, src.field(n, "name"), kind, exported);
}

fn js_call(call: Node, src: Source, out: &mut FileExtraction) {
    let Some(function) = call.child_by_field_name("function") else {
        return;
    };
    let form = match function.kind() {
        "import" => JsForm::Dynamic,
        "identifier" if src.text(function) == "require" => JsForm::Static,
        _ => return,
    };
    let first = call
        .child_by_field_name("arguments")
        .and_then(|a| named_children(a).into_iter().next());
    match first.and_then(|a| js_string(a, src)) {
        Some(specifier) => out.import(
            call,
            ImportSpec::Js {
                specifier: specifier.to_owned(),
                form,
                symbols: Vec::new(),
            },
        ),
        None => out.issue(
            Some(line(call)),
            UnsupportedReason::NonLiteralSpecifier,
            src.text(function),
        ),
    }
}

// ---- Python ----

fn python(root: Node, src: Source, out: &mut FileExtraction) {
    for stmt in named_children(root) {
        let def = if stmt.kind() == "decorated_definition" {
            stmt.child_by_field_name("definition")
        } else {
            Some(stmt)
        };
        let Some(def) = def else { continue };
        let kind = match def.kind() {
            "function_definition" => SymbolKind::Function,
            "class_definition" => SymbolKind::Class,
            "expression_statement" => {
                for a in named_children(def) {
                    let left = a.child_by_field_name("left");
                    if a.kind() == "assignment" && left.is_some_and(|l| l.kind() == "identifier") {
                        let name = src.field(a, "left");
                        out.symbol(stmt, name, SymbolKind::Variable, !name.starts_with('_'));
                    }
                }
                continue;
            }
            _ => continue,
        };
        let name = src.field(def, "name");
        out.symbol(def, name, kind, !name.starts_with('_'));
    }
    // 함수·try 블록 안 import도 정적 import다.
    walk(root, |n| {
        match n.kind() {
            "ERROR" => return false,
            "import_statement" => {
                for name in n.children_by_field_name("name", &mut n.walk()) {
                    out.import(
                        n,
                        ImportSpec::PyImport {
                            module: py_name(name, src).to_owned(),
                        },
                    );
                }
                return false;
            }
            "import_from_statement" => {
                py_from(n, src, out);
                return false;
            }
            _ => {}
        }
        true
    });
}

/// `dotted_name` 또는 `aliased_import`의 원래 이름.
fn py_name<'a>(n: Node, src: Source<'a>) -> &'a str {
    if n.kind() == "aliased_import" {
        src.field(n, "name")
    } else {
        src.text(n)
    }
}

fn py_from(n: Node, src: Source, out: &mut FileExtraction) {
    let Some(module) = n.child_by_field_name("module_name") else {
        return;
    };
    let (level, name) = if module.kind() == "relative_import" {
        let parts = named_children(module);
        let level = parts
            .iter()
            .find(|p| p.kind() == "import_prefix")
            .map_or(0, |p| src.text(*p).chars().filter(|c| *c == '.').count());
        let name = parts
            .iter()
            .find(|p| p.kind() == "dotted_name")
            .map(|p| src.text(*p).to_owned());
        (u32::try_from(level).unwrap_or(u32::MAX), name)
    } else {
        (0, Some(src.text(module).to_owned()))
    };
    let mut names: Vec<String> = n
        .children_by_field_name("name", &mut n.walk())
        .map(|c| py_name(c, src).to_owned())
        .collect();
    if has_child(n, "wildcard_import") {
        names.push("*".to_owned());
    }
    out.import(
        n,
        ImportSpec::PyFrom {
            level,
            module: name,
            names,
        },
    );
}

// ---- Go ----

/// `import "p"`, `import ( a "p"; _ "q" )`의 경로. 심볼은 아직 뽑지 않는다.
fn go(root: Node, src: Source, out: &mut FileExtraction) {
    walk(root, |n| match n.kind() {
        "ERROR" => false,
        "import_spec" => {
            if let Some(path) = n.child_by_field_name("path") {
                let path = src.text(path).trim_matches(|c| c == '"' || c == '`');
                out.import(
                    n,
                    ImportSpec::GoImport {
                        path: path.to_owned(),
                    },
                );
            }
            false
        }
        _ => true,
    });
}

// ---- Rust ----

fn rust(root: Node, src: Source, out: &mut FileExtraction) {
    // 최상위 항목만 본다. 인라인 `mod x { ... }` 안은 모듈 경로가 달라 후속으로 남긴다.
    let items = named_children(root);
    for (i, item) in items.iter().copied().enumerate() {
        let public = named_children(item)
            .into_iter()
            .find(|c| c.kind() == "visibility_modifier")
            .map(|v| src.text(v));
        match item.kind() {
            "mod_item" if item.child_by_field_name("body").is_none() => {
                // mod에 붙은 속성 전체(사이의 주석 포함)에서 `#[path]`를 찾는다.
                let path_attr = items[..i]
                    .iter()
                    .rev()
                    .take_while(|p| {
                        matches!(
                            p.kind(),
                            "attribute_item" | "line_comment" | "block_comment"
                        )
                    })
                    .any(|p| p.kind() == "attribute_item" && is_path_attr(src.text(*p)));
                if path_attr {
                    out.issue(
                        Some(line(item)),
                        UnsupportedReason::UnresolvedModule,
                        "#[path] attribute",
                    );
                } else {
                    out.import(
                        item,
                        ImportSpec::RustMod {
                            name: src.field(item, "name").to_owned(),
                        },
                    );
                }
            }
            "use_declaration" => {
                if let Some(arg) = item.child_by_field_name("argument") {
                    let mut tree = UseTree::default();
                    rust_use_paths(arg, src, Vec::new(), 0, &mut tree);
                    if tree.truncated {
                        out.issue(
                            Some(line(item)),
                            UnsupportedReason::ParseAborted,
                            "use_tree_limit",
                        );
                    }
                    for path in tree.paths {
                        out.import(
                            item,
                            ImportSpec::RustUse {
                                path,
                                public: public.is_some(),
                            },
                        );
                    }
                }
            }
            "extern_crate_declaration" => {
                let name = src.field(item, "name");
                if name != "self" {
                    out.import(
                        item,
                        ImportSpec::RustExternCrate {
                            name: name.to_owned(),
                        },
                    );
                }
            }
            kind => {
                let kind = match kind {
                    "function_item" | "function_signature_item" => SymbolKind::Function,
                    "struct_item" | "union_item" => SymbolKind::Struct,
                    "enum_item" => SymbolKind::Enum,
                    "trait_item" => SymbolKind::Trait,
                    "type_item" => SymbolKind::Type,
                    "const_item" => SymbolKind::Const,
                    "static_item" => SymbolKind::Static,
                    "macro_definition" => SymbolKind::Macro,
                    _ => continue,
                };
                out.symbol(item, src.field(item, "name"), kind, public == Some("pub"));
            }
        }
    }
}

/// `#[path = ".."]` 또는 `#[cfg_attr(.., path = "..")]`.
fn is_path_attr(text: &str) -> bool {
    let inner = text.trim_start_matches("#[").trim_start();
    let assigns_path = |s: &str| {
        s.match_indices("path")
            .any(|(i, _)| s[i + 4..].trim_start().starts_with('='))
    };
    (inner.starts_with("path") && assigns_path(inner))
        || (inner.starts_with("cfg_attr") && assigns_path(inner))
}

/// `use` 트리 전개 한도 (신뢰할 수 없는 입력): 목록 중첩 깊이, 선언 하나에서 펼치는 경로 수,
/// 경로 하나의 이름 수. 경로 수와 길이를 함께 묶어 전개 작업량이 입력 크기에 비례하게 한다.
const MAX_DEPTH: usize = 64;
const MAX_USE_PATHS: usize = 1024;
const MAX_PATH_SEGMENTS: usize = 64;

/// 펼친 `use` 경로. 한도에 걸려 버린 경로가 있으면 `truncated`.
#[derive(Default)]
struct UseTree {
    paths: Vec<Vec<String>>,
    truncated: bool,
}

impl UseTree {
    fn push(&mut self, path: Option<Vec<String>>) {
        match path {
            Some(p) if self.paths.len() < MAX_USE_PATHS => self.paths.push(p),
            _ => self.truncated = true,
        }
    }
}

/// 경로 노드(`crate::a::b`)를 `segs` 뒤에 붙인다. 반복으로 내려가고, 길이 한도를 넘으면 `None`.
fn rust_path(n: Node, src: Source, mut segs: Vec<String>) -> Option<Vec<String>> {
    let mut rev = Vec::new();
    let mut cur = Some(n);
    while let Some(node) = cur {
        if segs.len() + rev.len() >= MAX_PATH_SEGMENTS {
            return None;
        }
        if node.kind() == "scoped_identifier" {
            rev.push(src.field(node, "name").to_owned());
            cur = node.child_by_field_name("path");
        } else {
            rev.push(src.text(node).to_owned());
            cur = None;
        }
    }
    segs.extend(rev.into_iter().rev());
    Some(segs)
}

/// `use` 트리를 경로마다 펼친다. 별칭은 원래 이름을 쓴다.
fn rust_use_paths(n: Node, src: Source, prefix: Vec<String>, depth: usize, tree: &mut UseTree) {
    if depth > MAX_DEPTH || tree.paths.len() >= MAX_USE_PATHS {
        tree.truncated = true;
        return;
    }
    let with = |node: Option<Node>, p: Vec<String>| match node {
        Some(node) => rust_path(node, src, p),
        None => Some(p),
    };
    match n.kind() {
        "use_as_clause" => tree.push(with(n.child_by_field_name("path"), prefix)),
        "use_wildcard" => {
            let p = with(named_children(n).into_iter().next(), prefix).map(|mut p| {
                p.push("*".to_owned());
                p
            });
            tree.push(p);
        }
        "scoped_use_list" => match with(n.child_by_field_name("path"), prefix) {
            Some(p) => {
                if let Some(list) = n.child_by_field_name("list") {
                    rust_use_paths(list, src, p, depth + 1, tree);
                }
            }
            None => tree.truncated = true,
        },
        "use_list" => {
            for c in named_children(n) {
                if tree.paths.len() >= MAX_USE_PATHS {
                    tree.truncated = true;
                    break;
                }
                rust_use_paths(c, src, prefix.clone(), depth + 1, tree);
            }
        }
        "identifier" | "crate" | "self" | "super" | "scoped_identifier" => {
            tree.push(with(Some(n), prefix));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
