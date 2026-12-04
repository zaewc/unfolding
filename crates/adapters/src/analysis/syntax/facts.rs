//! #38 Route 규칙 입력: 호출·데코레이터·생성자 바인딩 사실.
//!
//! 규칙 판단은 domain `routes`가 한다. 여기서는 구문 트리에서 사실만 모은다.

use tree_sitter::Node;
use unfolding_domain::analysis::extraction::graph::Language;
use unfolding_domain::analysis::extraction::routes::{Binding, CallFact, RouteFacts};

use super::{Source, js_string, line, named_children, walk};

/// 메서드 라우터 체인(`get(a).post(b)...`)을 따라가는 최대 길이.
const MAX_CHAIN: usize = 64;

pub(super) fn collect(root: Node, src: Source, language: Language) -> RouteFacts {
    let mut facts = RouteFacts::default();
    let js = matches!(language, Language::TypeScript | Language::JavaScript);
    walk(root, |n| {
        if n.is_error() {
            return false;
        }
        match n.kind() {
            "call_expression" if js => facts.calls.extend(js_call(n, src)),
            "variable_declarator" if js => facts.bindings.extend(js_binding(n, src)),
            "decorator" if language == Language::Python => {
                facts.calls.extend(py_decorator(n, src));
            }
            "assignment" if language == Language::Python => {
                facts.bindings.extend(py_binding(n, src));
            }
            "call_expression" if language == Language::Rust => {
                facts.calls.extend(rust_call(n, src));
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

// ---- TS/JS ----

fn js_call(call: Node, src: Source) -> Option<CallFact> {
    let function = call.child_by_field_name("function")?;
    let (receiver, at) = match function.kind() {
        "member_expression" => {
            let object = function.child_by_field_name("object")?;
            let receiver = (object.kind() == "identifier").then(|| src.text(object).to_owned());
            (receiver, function.child_by_field_name("property")?)
        }
        "identifier" => (None, function),
        _ => return None,
    };
    let a = args(call.child_by_field_name("arguments"));
    Some(CallFact {
        line: line(at),
        receiver,
        method: src.text(at).to_owned(),
        args: count(&a),
        first_string: a
            .first()
            .and_then(|x| js_string(*x, src))
            .map(str::to_owned),
        handler_calls: Vec::new(),
        decorator: false,
    })
}

/// `const app = express()`, `const r = express.Router()`, `const m = new Map()`.
fn js_binding(decl: Node, src: Source) -> Option<Binding> {
    let name = decl.child_by_field_name("name")?;
    let value = decl.child_by_field_name("value")?;
    let callee = match value.kind() {
        "call_expression" => value.child_by_field_name("function")?,
        "new_expression" => value.child_by_field_name("constructor")?,
        _ => return None,
    };
    if name.kind() != "identifier" || !matches!(callee.kind(), "identifier" | "member_expression") {
        return None;
    }
    Some(Binding {
        name: src.text(name).to_owned(),
        constructor: src.text(callee).to_owned(),
        kwargs: Vec::new(),
    })
}

// ---- Python ----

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
    let function = call.child_by_field_name("function")?;
    if function.kind() != "attribute" {
        return None;
    }
    let object = function.child_by_field_name("object")?;
    let attribute = function.child_by_field_name("attribute")?;
    let a = args(call.child_by_field_name("arguments"));
    Some(CallFact {
        line: line(decorator),
        receiver: (object.kind() == "identifier").then(|| src.text(object).to_owned()),
        method: src.text(attribute).to_owned(),
        args: count(&a),
        first_string: a
            .first()
            .and_then(|x| py_string(*x, src))
            .map(str::to_owned),
        handler_calls: Vec::new(),
        decorator: true,
    })
}

/// `app = FastAPI()`, `router = APIRouter(prefix="/v1")`.
fn py_binding(assignment: Node, src: Source) -> Option<Binding> {
    let left = assignment.child_by_field_name("left")?;
    let right = assignment.child_by_field_name("right")?;
    if left.kind() != "identifier" || right.kind() != "call" {
        return None;
    }
    let function = right.child_by_field_name("function")?;
    let kwargs = args(right.child_by_field_name("arguments"))
        .into_iter()
        .filter(|a| a.kind() == "keyword_argument")
        .map(|a| src.field(a, "name").to_owned())
        .collect();
    Some(Binding {
        name: src.text(left).to_owned(),
        constructor: src.text(function).to_owned(),
        kwargs,
    })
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
    let (receiver, at) = match function.kind() {
        "field_expression" => {
            let value = function.child_by_field_name("value")?;
            let receiver = (value.kind() == "identifier").then(|| src.text(value).to_owned());
            (receiver, function.child_by_field_name("field")?)
        }
        "identifier" => (None, function),
        "scoped_identifier" => (None, function.child_by_field_name("name")?),
        _ => return None,
    };
    let a = args(call.child_by_field_name("arguments"));
    Some(CallFact {
        line: line(at),
        receiver,
        method: src.text(at).to_owned(),
        args: count(&a),
        first_string: a
            .first()
            .and_then(|x| rust_string(*x, src))
            .map(str::to_owned),
        handler_calls: a.get(1).map(|h| method_router(*h, src)).unwrap_or_default(),
        decorator: false,
    })
}

/// `get(a).post(b)` → `["get", "post"]`. 바깥 호출부터 안쪽으로 따라간 뒤 뒤집는다.
fn method_router(n: Node, src: Source) -> Vec<String> {
    let mut names = Vec::new();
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
            "identifier" => names.push(src.text(function).to_owned()),
            "scoped_identifier" => names.push(src.field(function, "name").to_owned()),
            "field_expression" => {
                names.push(src.field(function, "field").to_owned());
                cur = function.child_by_field_name("value");
            }
            _ => {}
        }
    }
    names.reverse();
    names
}
