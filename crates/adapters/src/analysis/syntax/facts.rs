//! #38 Route 규칙 입력: 호출·데코레이터·생성자 바인딩 사실.
//!
//! 규칙 판단은 domain `routes`가 한다. 여기서는 구문 트리에서 사실만 모은다.
//! 바인딩에는 그 이름이 보이는 스코프(바이트 범위)를 붙여, 다른 함수의 같은 이름 지역 변수와
//! 섞이지 않게 한다. 함수 매개변수는 생성자를 알 수 없는 바인딩으로 남긴다.
//! TS/JS 호출 대상 표기는 파일의 import 이름을 원본으로 바꿔 적는다
//! (`import createApp from "express"`의 `createApp` → `express`,
//! `import { Router as R } from "express"`의 `R` → `express.Router`).

use tree_sitter::Node;
use unfolding_domain::analysis::extraction::graph::Language;
use unfolding_domain::analysis::extraction::routes::{Binding, CallFact, RouteFacts};

use super::{Source, js_string, line, named_children, walk};

/// 호출 체인을 따라가는 최대 길이.
const MAX_CHAIN: usize = 64;

pub(super) fn collect(root: Node, src: Source, language: Language) -> RouteFacts {
    let mut facts = RouteFacts::default();
    let js = matches!(language, Language::TypeScript | Language::JavaScript);
    let aliases = if js {
        js_import_aliases(root, src)
    } else {
        Vec::new()
    };
    walk(root, |n| {
        if n.is_error() {
            return false;
        }
        match n.kind() {
            "call_expression" if js => facts.calls.extend(js_call(n, src, &aliases)),
            "variable_declarator" if js => {
                facts.bindings.extend(js_bindings(n, src, &aliases));
            }
            "formal_parameters" | "arrow_function" if js => {
                facts.bindings.extend(js_params(n, src));
            }
            "decorator" if language == Language::Python => {
                facts.calls.extend(py_decorator(n, src));
            }
            "call" if language == Language::Python => facts.calls.extend(py_call(n, src)),
            "assignment" if language == Language::Python => {
                facts.bindings.extend(py_binding(n, src));
            }
            "parameters" if language == Language::Python => {
                facts.bindings.extend(py_params(n, src));
            }
            "call_expression" if language == Language::Rust => {
                facts.calls.extend(rust_call(n, src));
            }
            "let_declaration" if language == Language::Rust => {
                facts.bindings.extend(rust_binding(n, src));
            }
            "parameters" | "closure_parameters" if language == Language::Rust => {
                facts.bindings.extend(rust_params(n, src));
            }
            _ => {}
        }
        true
    });
    facts
}

/// 주석을 뺀 인자 노드.
fn args(list: Option<Node>) -> Vec<Node> {
    list.map(|a| {
        named_children(a)
            .into_iter()
            .filter(|c| !c.kind().contains("comment"))
            .collect()
    })
    .unwrap_or_default()
}

fn count(v: &[Node]) -> u32 {
    u32::try_from(v.len()).unwrap_or(u32::MAX)
}

/// `n`에서 위로 올라가 처음 만나는 스코프 노드의 바이트 범위.
fn scope_of(n: Node, kinds: &[&str]) -> (usize, usize) {
    let mut cur = n.parent();
    while let Some(p) = cur {
        if kinds.contains(&p.kind()) {
            return (p.start_byte(), p.end_byte());
        }
        cur = p.parent();
    }
    (0, usize::MAX)
}

fn binding(
    name: &str,
    constructor: &str,
    kwargs: Vec<(String, Option<String>)>,
    scope: (usize, usize),
) -> Binding {
    Binding {
        name: name.to_owned(),
        constructor: constructor.to_owned(),
        kwargs,
        scope_start: scope.0,
        scope_end: scope.1,
    }
}

/// 마지막 위치 인자가 식별자면 그 이름.
fn last_ident(a: &[Node], src: Source) -> Option<String> {
    a.iter()
        .rev()
        .find(|x| x.kind() != "keyword_argument")
        .filter(|x| x.kind() == "identifier")
        .map(|x| src.text(*x).to_owned())
}

/// 수신 객체가 호출이면 체인 맨 앞 호출 대상 (`Router::new().route(..)` → `Router::new`).
/// `call`·`member` 이름은 언어별 노드 종류, `object`는 멤버 노드의 수신 필드 이름이다.
fn chain_root(
    mut node: Node,
    src: Source,
    call: &str,
    members: &[&str],
    object: &str,
) -> Option<String> {
    for _ in 0..MAX_CHAIN {
        if node.kind() != call {
            return None;
        }
        let function = node.child_by_field_name("function")?;
        if members.contains(&function.kind()) {
            let inner = function.child_by_field_name(object)?;
            if inner.kind() == call {
                node = inner;
                continue;
            }
        }
        return Some(src.text(function).to_owned());
    }
    None
}

// ---- TS/JS ----

const JS_SCOPES: [&str; 2] = ["statement_block", "program"];
const JS_FUNCTIONS: [&str; 6] = [
    "function_declaration",
    "function_expression",
    "generator_function_declaration",
    "generator_function",
    "arrow_function",
    "method_definition",
];

/// 최상위 import가 만든 지역 이름과 원본 표기. 기본·네임스페이스 import는 모듈 지정자,
/// 이름 import는 `모듈.원래이름`이다.
fn js_import_aliases(root: Node, src: Source) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for stmt in named_children(root) {
        if stmt.kind() != "import_statement" {
            continue;
        }
        let Some(module) = stmt
            .child_by_field_name("source")
            .and_then(|s| js_string(s, src))
        else {
            continue;
        };
        for clause in named_children(stmt)
            .into_iter()
            .filter(|c| c.kind() == "import_clause")
        {
            for c in named_children(clause) {
                match c.kind() {
                    "identifier" => out.push((src.text(c).to_owned(), module.to_owned())),
                    "namespace_import" => out.extend(
                        named_children(c)
                            .into_iter()
                            .filter(|i| i.kind() == "identifier")
                            .map(|i| (src.text(i).to_owned(), module.to_owned())),
                    ),
                    "named_imports" => {
                        for spec in named_children(c)
                            .into_iter()
                            .filter(|s| s.kind() == "import_specifier")
                        {
                            let Some(name) = spec.child_by_field_name("name") else {
                                continue;
                            };
                            let local = spec.child_by_field_name("alias").unwrap_or(name);
                            let original = js_string(name, src).unwrap_or_else(|| src.text(name));
                            out.push((src.text(local).to_owned(), format!("{module}.{original}")));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

/// 호출 대상 표기의 첫 구간이 import 이름이면 원본 표기로 바꾼다.
fn js_resolve(callee: &str, aliases: &[(String, String)]) -> String {
    let (head, rest) = callee.split_once('.').unwrap_or((callee, ""));
    match aliases.iter().find(|(local, _)| local == head) {
        Some((_, original)) if rest.is_empty() => original.clone(),
        Some((_, original)) => format!("{original}.{rest}"),
        None => callee.to_owned(),
    }
}

fn js_call(call: Node, src: Source, aliases: &[(String, String)]) -> Option<CallFact> {
    let function = call.child_by_field_name("function")?;
    let (receiver, chain, at) = match function.kind() {
        "member_expression" => {
            let object = function.child_by_field_name("object")?;
            let receiver = (object.kind() == "identifier").then(|| src.text(object).to_owned());
            let chain = chain_root(
                object,
                src,
                "call_expression",
                &["member_expression"],
                "object",
            )
            .map(|c| js_resolve(&c, aliases));
            (receiver, chain, function.child_by_field_name("property")?)
        }
        "identifier" => (None, None, function),
        _ => return None,
    };
    let a = args(call.child_by_field_name("arguments"));
    Some(CallFact {
        line: line(at),
        offset: call.start_byte(),
        receiver,
        chain_root: chain,
        method: src.text(at).to_owned(),
        args: count(&a),
        first_string: a
            .first()
            .and_then(|x| js_string(*x, src))
            .map(str::to_owned),
        handler_calls: Vec::new(),
        handler_path: None,
        decorator: false,
        last_ident: last_ident(&a, src),
        kwargs: Vec::new(),
        owner: None,
    })
}

/// `var`가 보이는 스코프: 가장 가까운 함수, 없으면 프로그램 전체.
const JS_VAR_SCOPES: [&str; 7] = [
    "function_declaration",
    "function_expression",
    "generator_function_declaration",
    "generator_function",
    "arrow_function",
    "method_definition",
    "program",
];

/// `const app = express()`, `const r = express.Router()`, `const m = new Map()`.
/// 그 밖의 값으로 만든 바인딩과 구조 분해(`const {app} = x`)의 이름도 바깥 이름을 가리므로
/// 생성자 없이 남긴다. `var`는 함수 스코프, `let`·`const`는 블록 스코프다.
fn js_bindings(decl: Node, src: Source, aliases: &[(String, String)]) -> Vec<Binding> {
    let Some(name) = decl.child_by_field_name("name") else {
        return Vec::new();
    };
    let is_var = decl
        .parent()
        .is_some_and(|p| p.kind() == "variable_declaration");
    let kinds: &[&str] = if is_var { &JS_VAR_SCOPES } else { &JS_SCOPES };
    let scope = scope_of(decl, kinds);
    if name.kind() != "identifier" {
        let mut names = Vec::new();
        js_pattern_names(name, &mut names);
        return names
            .into_iter()
            .map(|n| binding(src.text(n), "", Vec::new(), scope))
            .collect();
    }
    let callee = decl
        .child_by_field_name("value")
        .and_then(|value| match value.kind() {
            "call_expression" => value.child_by_field_name("function"),
            "new_expression" => value.child_by_field_name("constructor"),
            _ => None,
        });
    let constructor = callee
        .filter(|c| matches!(c.kind(), "identifier" | "member_expression"))
        .map_or_else(String::new, |c| js_resolve(src.text(c), aliases));
    vec![binding(src.text(name), &constructor, Vec::new(), scope)]
}

/// 매개변수·구조 분해 패턴이 새로 만드는 이름. 기본값(`{a = b}`의 `b`)과 속성 키는 넣지 않는다.
fn js_pattern_names<'t>(p: Node<'t>, out: &mut Vec<Node<'t>>) {
    match p.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => out.push(p),
        "required_parameter" | "optional_parameter" => {
            if let Some(inner) = p.child_by_field_name("pattern") {
                js_pattern_names(inner, out);
            }
        }
        "assignment_pattern" | "object_assignment_pattern" => {
            if let Some(left) = p.child_by_field_name("left") {
                js_pattern_names(left, out);
            }
        }
        "pair_pattern" => {
            if let Some(value) = p.child_by_field_name("value") {
                js_pattern_names(value, out);
            }
        }
        "object_pattern" | "array_pattern" | "rest_pattern" => {
            for c in named_children(p) {
                js_pattern_names(c, out);
            }
        }
        _ => {}
    }
}

/// 함수 매개변수. 스코프는 함수 노드 전체다.
fn js_params(n: Node, src: Source) -> Vec<Binding> {
    let (function, names) = if n.kind() == "arrow_function" {
        // `x => ...`의 매개변수 하나. 괄호가 있으면 `formal_parameters`에서 처리한다.
        match n.child_by_field_name("parameter") {
            Some(p) if p.kind() == "identifier" => (n, vec![p]),
            _ => return Vec::new(),
        }
    } else {
        let Some(function) = n.parent().filter(|p| JS_FUNCTIONS.contains(&p.kind())) else {
            return Vec::new();
        };
        // 구조 분해 매개변수(`function f({app})`)의 이름도 바깥 이름을 가린다.
        let mut names = Vec::new();
        for p in named_children(n) {
            js_pattern_names(p, &mut names);
        }
        (function, names)
    };
    names
        .into_iter()
        .map(|p| {
            binding(
                src.text(p),
                "",
                Vec::new(),
                (function.start_byte(), function.end_byte()),
            )
        })
        .collect()
}

// ---- Python ----

const PY_SCOPES: [&str; 4] = [
    "function_definition",
    "class_definition",
    "lambda",
    "module",
];

/// 보간 없는 문자열 상수 값.
fn py_string<'a>(n: Node, src: Source<'a>) -> Option<&'a str> {
    if n.kind() != "string" {
        return None;
    }
    let parts = named_children(n);
    if parts.iter().any(|p| p.kind() == "interpolation") {
        return None;
    }
    let content: Vec<&Node> = parts
        .iter()
        .filter(|p| p.kind() == "string_content")
        .collect();
    match content.as_slice() {
        [] => Some(""),
        [one] => Some(src.text(**one)),
        _ => None,
    }
}

/// `@app.get("/path")`.
fn py_decorator(decorator: Node, src: Source) -> Option<CallFact> {
    let call = named_children(decorator)
        .into_iter()
        .find(|c| c.kind() == "call")?;
    py_call_fact(call, decorator, src)
}

/// `app.include_router(router, prefix="/v1")`. 데코레이터 호출은 `py_decorator`가 모은다.
fn py_call(call: Node, src: Source) -> Option<CallFact> {
    if call.parent().is_some_and(|p| p.kind() == "decorator") {
        return None;
    }
    py_call_fact(call, call, src)
}

/// `(name, 문자열 상수 값)` 키워드 인자.
fn py_kwargs(a: &[Node], src: Source) -> Vec<(String, Option<String>)> {
    a.iter()
        .filter(|x| x.kind() == "keyword_argument")
        .map(|x| {
            let value = x
                .child_by_field_name("value")
                .and_then(|v| py_string(v, src))
                .map(str::to_owned);
            (src.field(*x, "name").to_owned(), value)
        })
        .collect()
}

/// `at`은 줄·위치를 잡는 노드(데코레이터면 데코레이터 전체)다.
fn py_call_fact(call: Node, at: Node, src: Source) -> Option<CallFact> {
    let decorator = at.kind() == "decorator";
    let function = call.child_by_field_name("function")?;
    if function.kind() != "attribute" {
        return None;
    }
    let object = function.child_by_field_name("object")?;
    let attribute = function.child_by_field_name("attribute")?;
    let a = args(call.child_by_field_name("arguments"));
    Some(CallFact {
        line: line(at),
        offset: at.start_byte(),
        receiver: (object.kind() == "identifier").then(|| src.text(object).to_owned()),
        chain_root: chain_root(object, src, "call", &["attribute"], "object"),
        method: src.text(attribute).to_owned(),
        args: count(&a),
        first_string: a
            .first()
            .and_then(|x| py_string(*x, src))
            .map(str::to_owned),
        handler_calls: Vec::new(),
        handler_path: None,
        decorator,
        last_ident: last_ident(&a, src),
        kwargs: py_kwargs(&a, src),
        owner: None,
    })
}

/// `app = FastAPI()`, `router = APIRouter(prefix="/v1")`. 호출이 아닌 값도 이름을 가린다.
fn py_binding(assignment: Node, src: Source) -> Option<Binding> {
    let left = assignment.child_by_field_name("left")?;
    if left.kind() != "identifier" {
        return None;
    }
    let call = assignment
        .child_by_field_name("right")
        .filter(|r| r.kind() == "call");
    let constructor = call
        .and_then(|c| c.child_by_field_name("function"))
        .map_or("", |f| src.text(f));
    let kwargs = py_kwargs(
        &args(call.and_then(|c| c.child_by_field_name("arguments"))),
        src,
    );
    Some(binding(
        src.text(left),
        constructor,
        kwargs,
        scope_of(assignment, &PY_SCOPES),
    ))
}

/// 함수 매개변수. 스코프는 함수 정의 전체다.
fn py_params(n: Node, src: Source) -> Vec<Binding> {
    let Some(function) = n
        .parent()
        .filter(|p| matches!(p.kind(), "function_definition" | "lambda"))
    else {
        return Vec::new();
    };
    named_children(n)
        .into_iter()
        .filter_map(|p| match p.kind() {
            "identifier" => Some(p),
            "default_parameter" | "typed_default_parameter" => p.child_by_field_name("name"),
            "typed_parameter" => named_children(p)
                .into_iter()
                .find(|c| c.kind() == "identifier"),
            _ => None,
        })
        .map(|p| {
            binding(
                src.text(p),
                "",
                Vec::new(),
                (function.start_byte(), function.end_byte()),
            )
        })
        .collect()
}

// ---- Rust ----

fn rust_string<'a>(n: Node, src: Source<'a>) -> Option<&'a str> {
    if !matches!(n.kind(), "string_literal" | "raw_string_literal") {
        return None;
    }
    match named_children(n).as_slice() {
        [] => Some(""),
        [one] if one.kind() == "string_content" => Some(src.text(*one)),
        _ => None,
    }
}

/// `.route("/path", get(a).post(b))`, `m.get("k")`.
fn rust_call(call: Node, src: Source) -> Option<CallFact> {
    let function = call.child_by_field_name("function")?;
    let (receiver, chain, at) = match function.kind() {
        "field_expression" => {
            let value = function.child_by_field_name("value")?;
            let receiver = (value.kind() == "identifier").then(|| src.text(value).to_owned());
            let chain = chain_root(
                value,
                src,
                "call_expression",
                &["field_expression"],
                "value",
            );
            (receiver, chain, function.child_by_field_name("field")?)
        }
        "identifier" => (None, None, function),
        "scoped_identifier" => (None, None, function.child_by_field_name("name")?),
        _ => return None,
    };
    let a = args(call.child_by_field_name("arguments"));
    let (handler_calls, handler_path) =
        a.get(1).map(|h| method_router(*h, src)).unwrap_or_default();
    Some(CallFact {
        line: line(at),
        offset: call.start_byte(),
        receiver,
        chain_root: chain,
        method: src.text(at).to_owned(),
        args: count(&a),
        first_string: a
            .first()
            .and_then(|x| rust_string(*x, src))
            .map(str::to_owned),
        handler_calls,
        handler_path,
        decorator: false,
        last_ident: last_ident(&a, src),
        kwargs: Vec::new(),
        owner: rust_chain_owner(call, src),
    })
}

/// 호출 체인이 `let name = ...`의 값이면 `name`. 체인 안의 호출은 모두 같은 위치에서 시작한다.
fn rust_chain_owner(call: Node, src: Source) -> Option<String> {
    let mut cur = call;
    for _ in 0..MAX_CHAIN * 2 {
        let parent = cur.parent()?;
        match parent.kind() {
            "field_expression" | "call_expression" if parent.start_byte() == call.start_byte() => {
                cur = parent;
            }
            "let_declaration" => {
                let pattern = parent.child_by_field_name("pattern")?;
                return (pattern.kind() == "identifier").then(|| src.text(pattern).to_owned());
            }
            _ => return None,
        }
    }
    None
}

/// `let app = Router::new();`. 호출이 아닌 값도 이름을 가린다.
/// 함수·클로저 매개변수. 생성자를 알 수 없는 바인딩으로, 스코프는 함수·클로저 노드 전체다.
/// 바깥 `let app = Router::new()`을 같은 이름 매개변수가 가리게 한다.
fn rust_params(n: Node, src: Source) -> Vec<Binding> {
    let Some(owner) = n
        .parent()
        .filter(|p| matches!(p.kind(), "function_item" | "closure_expression"))
    else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for p in named_children(n) {
        // `parameter`는 `pattern` 필드에 이름이 있고, 클로저는 패턴이 바로 오기도 한다.
        let pattern = if p.kind() == "parameter" {
            p.child_by_field_name("pattern")
        } else {
            Some(p)
        };
        if let Some(pattern) = pattern {
            rust_pattern_names(pattern, &mut names);
        }
    }
    names
        .into_iter()
        .map(|p| {
            binding(
                src.text(p),
                "",
                Vec::new(),
                (owner.start_byte(), owner.end_byte()),
            )
        })
        .collect()
}

/// 패턴이 만드는 이름. 타입·경로(`Some(x)`의 `Some`)는 넣지 않는다.
fn rust_pattern_names<'t>(p: Node<'t>, out: &mut Vec<Node<'t>>) {
    match p.kind() {
        "identifier" => out.push(p),
        "mut_pattern" | "ref_pattern" | "reference_pattern" | "tuple_pattern" | "slice_pattern" => {
            for c in named_children(p) {
                rust_pattern_names(c, out);
            }
        }
        "tuple_struct_pattern" => {
            // 첫 자식은 타입 경로다.
            for c in named_children(p).into_iter().skip(1) {
                rust_pattern_names(c, out);
            }
        }
        _ => {}
    }
}

fn rust_binding(decl: Node, src: Source) -> Option<Binding> {
    let pattern = decl.child_by_field_name("pattern")?;
    if pattern.kind() != "identifier" {
        return None;
    }
    let constructor = decl
        .child_by_field_name("value")
        .and_then(|v| chain_root(v, src, "call_expression", &["field_expression"], "value"))
        .unwrap_or_default();
    Some(binding(
        src.text(pattern),
        &constructor,
        Vec::new(),
        scope_of(decl, &["block", "source_file"]),
    ))
}

/// `get(a).post(b)` → (`["get", "post"]`, 맨 안쪽 호출 대상 `get`).
/// 바깥 호출부터 안쪽으로 따라간 뒤 뒤집는다.
fn method_router(n: Node, src: Source) -> (Vec<String>, Option<String>) {
    let mut names = Vec::new();
    let mut innermost = None;
    let mut cur = Some(n);
    while let Some(node) = cur.filter(|_| names.len() < MAX_CHAIN) {
        cur = None;
        if node.kind() != "call_expression" {
            break;
        }
        let Some(function) = node.child_by_field_name("function") else {
            break;
        };
        match function.kind() {
            "identifier" => {
                names.push(src.text(function).to_owned());
                innermost = Some(src.text(function).to_owned());
            }
            "scoped_identifier" => {
                names.push(src.field(function, "name").to_owned());
                innermost = Some(src.text(function).to_owned());
            }
            "field_expression" => {
                names.push(src.field(function, "field").to_owned());
                cur = function.child_by_field_name("value");
            }
            _ => {}
        }
    }
    names.reverse();
    (names, innermost)
}
