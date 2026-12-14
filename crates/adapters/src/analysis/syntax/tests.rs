use std::path::{Path, PathBuf};

use serde_json::Value;
use unfolding_domain::analysis::extraction::graph::{
    CONTRACT_VERSION, build_graph, build_graph_with_go_module, go_module_path,
};
use unfolding_domain::analysis::extraction::routes::{EvidenceStatus, RuleSet, detect_routes};

use super::*;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/analysis/graph"
);

/// 디렉터리 아래 파일을 `/` 구분 상대 경로와 내용으로 모은다.
fn read_project(root: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("fixture dir") {
            let path: PathBuf = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .expect("prefix")
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((rel, std::fs::read_to_string(&path).expect("utf-8 fixture")));
            }
        }
    }
    out.sort();
    out
}

/// 배열 원소 순서는 계약이 아니므로 정렬해 비교한다.
fn sorted(v: &Value) -> Vec<String> {
    let mut items: Vec<String> = v
        .as_array()
        .expect("array")
        .iter()
        .map(Value::to_string)
        .collect();
    items.sort();
    items
}

#[test]
fn fixture_graphs_match_expected() {
    let expected: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{FIXTURES}/expected.json")).expect("expected.json"),
    )
    .expect("json");
    assert_eq!(expected["contract_version"], CONTRACT_VERSION);
    let projects = expected["projects"].as_object().expect("projects");
    assert_eq!(projects.len(), 3);
    for (name, want) in projects {
        let files = read_project(&Path::new(FIXTURES).join(name));
        let extracted: Vec<_> = files
            .iter()
            .filter_map(|(path, content)| extract_file(path, content))
            .collect();
        let inventory: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        let graph = serde_json::to_value(build_graph(&extracted, &inventory)).expect("serialize");
        for key in ["edges", "external", "symbols"] {
            assert_eq!(sorted(&graph[key]), sorted(&want[key]), "{name} {key}");
        }
        if let Some(reverse) = want.get("reverse_index") {
            let want_keys: Vec<&String> =
                reverse.as_object().expect("reverse_index").keys().collect();
            let got_keys: Vec<&String> = graph["reverse_index"]
                .as_object()
                .expect("reverse_index")
                .keys()
                .collect();
            assert_eq!(got_keys, want_keys, "{name} reverse_index keys");
            for (to, froms) in reverse.as_object().expect("reverse_index") {
                assert_eq!(
                    sorted(&graph["reverse_index"][to]),
                    sorted(froms),
                    "{name} {to}"
                );
            }
        }
        assert_eq!(
            graph["unsupported"],
            Value::Array(Vec::new()),
            "{name} unsupported"
        );
    }
}

fn imports(f: &FileExtraction) -> Vec<(u32, ImportSpec)> {
    f.imports.iter().map(|i| (i.line, i.spec.clone())).collect()
}

fn js_spec(specifier: &str, form: JsForm, symbols: &[&str]) -> ImportSpec {
    ImportSpec::Js {
        specifier: specifier.to_owned(),
        form,
        symbols: symbols.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn reasons(f: &FileExtraction) -> Vec<(Option<u32>, UnsupportedReason)> {
    f.issues.iter().map(|i| (i.line, i.reason)).collect()
}

#[test]
fn javascript_forms_and_non_literal_specifiers() {
    let src = r#"import def, * as ns from "./a";
import "./side";
export * from "./b";
export { x as y, z } from "./c";
const fs = require("fs");
const dyn = require(name);
async function f() { return import(`./tpl/${n}`); }
// import("./in-comment");
const s = "require('./in-string')";
export default class Widget {}
"#;
    let f = extract_file("src/a.js", src).expect("js");
    assert_eq!(
        imports(&f),
        vec![
            (1, js_spec("./a", JsForm::Static, &["default", "*"])),
            (2, js_spec("./side", JsForm::Static, &[])),
            (3, js_spec("./b", JsForm::Reexport, &["*"])),
            (4, js_spec("./c", JsForm::Reexport, &["x", "z"])),
            (5, js_spec("fs", JsForm::Static, &[])),
        ]
    );
    assert_eq!(
        reasons(&f),
        vec![
            (Some(6), UnsupportedReason::NonLiteralSpecifier),
            (Some(7), UnsupportedReason::NonLiteralSpecifier),
        ]
    );
    let symbols: Vec<_> = f
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.exported))
        .collect();
    assert_eq!(
        symbols,
        vec![
            ("fs", false),
            ("dyn", false),
            ("f", false),
            ("s", false),
            ("Widget", true)
        ]
    );
}

#[test]
fn typescript_declarations_and_tsx() {
    let src = "export interface Props { a: string }\nexport type Id = string;\nenum Mode { A }\nexport abstract class Base {}\nlet [a, b] = pair;\n";
    let f = extract_file("src/types.ts", src).expect("ts");
    let symbols: Vec<_> = f
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.kind, s.exported))
        .collect();
    assert_eq!(
        symbols,
        vec![
            ("Props", SymbolKind::Interface, true),
            ("Id", SymbolKind::Type, true),
            ("Mode", SymbolKind::Enum, false),
            ("Base", SymbolKind::Class, true),
        ]
    );
    let tsx = extract_file(
        "src/App.tsx",
        "import { Card } from \"./Card\";\nexport const App = () => <Card />;\n",
    )
    .expect("tsx");
    assert!(tsx.issues.is_empty(), "{:?}", tsx.issues);
    assert_eq!(
        imports(&tsx),
        vec![(1, js_spec("./Card", JsForm::Static, &["Card"]))]
    );
}

#[test]
fn python_nested_aliased_and_wildcard_imports() {
    let src = "import os.path as p, json\nfrom ..core.base import Thing as T, other\nfrom .x import *\ntry:\n    import ujson\nexcept ImportError:\n    pass\n\n@decorator\ndef handler():\n    from . import late\n\nclass _Private:\n    pass\n\nVALUE = 1\n";
    let f = extract_file("pkg/sub/mod.py", src).expect("py");
    assert_eq!(
        imports(&f),
        vec![
            (
                1,
                ImportSpec::PyImport {
                    module: "os.path".into()
                }
            ),
            (
                1,
                ImportSpec::PyImport {
                    module: "json".into()
                }
            ),
            (
                2,
                ImportSpec::PyFrom {
                    level: 2,
                    module: Some("core.base".into()),
                    names: vec!["Thing".into(), "other".into()],
                }
            ),
            (
                3,
                ImportSpec::PyFrom {
                    level: 1,
                    module: Some("x".into()),
                    names: vec!["*".into()]
                }
            ),
            (
                5,
                ImportSpec::PyImport {
                    module: "ujson".into()
                }
            ),
            (
                11,
                ImportSpec::PyFrom {
                    level: 1,
                    module: None,
                    names: vec!["late".into()]
                }
            ),
        ]
    );
    let symbols: Vec<_> = f
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.kind, s.line, s.exported))
        .collect();
    assert_eq!(
        symbols,
        vec![
            ("handler", SymbolKind::Function, 10, true),
            ("_Private", SymbolKind::Class, 13, false),
            ("VALUE", SymbolKind::Variable, 16, true),
        ]
    );
}

#[test]
fn rust_use_trees_and_items() {
    let src = "use crate::a::{self, b::C as D, e::*};\npub use super::f;\nextern crate alloc;\nmod g;\n#[path = \"x.rs\"]\nmod h;\nmod inline { use crate::nope; }\npub(crate) fn hidden() {}\npub struct S;\nmacro_rules! m { () => {} }\n";
    let f = extract_file("src/lib.rs", src).expect("rs");
    let path = |p: &str| p.split("::").map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        imports(&f),
        vec![
            (
                1,
                ImportSpec::RustUse {
                    path: path("crate::a::self"),
                    public: false
                }
            ),
            (
                1,
                ImportSpec::RustUse {
                    path: path("crate::a::b::C"),
                    public: false
                }
            ),
            (
                1,
                ImportSpec::RustUse {
                    path: path("crate::a::e::*"),
                    public: false
                }
            ),
            (
                2,
                ImportSpec::RustUse {
                    path: path("super::f"),
                    public: true
                }
            ),
            (
                3,
                ImportSpec::RustExternCrate {
                    name: "alloc".into()
                }
            ),
            (4, ImportSpec::RustMod { name: "g".into() }),
        ]
    );
    assert_eq!(
        reasons(&f),
        vec![(Some(6), UnsupportedReason::UnresolvedModule)]
    );
    let symbols: Vec<_> = f
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.kind, s.exported))
        .collect();
    assert_eq!(
        symbols,
        vec![
            ("hidden", SymbolKind::Function, false),
            ("S", SymbolKind::Struct, true),
            ("m", SymbolKind::Macro, false),
        ]
    );
}

#[test]
fn syntax_errors_keep_partial_extraction() {
    let f = extract_file(
        "src/broken.ts",
        "import { a } from \"./a\";\nfunction (( {\nexport const ok = 1;\n",
    )
    .expect("ts");
    assert_eq!(f.issues[0].reason, UnsupportedReason::SyntaxError);
    assert!(f.issues[0].line.is_some());
    assert_eq!(imports(&f)[0], (1, js_spec("./a", JsForm::Static, &["a"])));
}

#[test]
fn limits_stop_parsing_without_results() {
    assert_eq!(extract_file("README.md", "# hi"), None);
    let big = "x = 1\n".repeat(200_000);
    let limits = Limits {
        max_bytes: 1024,
        timeout: Duration::from_secs(2),
    };
    let f = extract_file_with("big.py", &big, limits).expect("py");
    assert_eq!(f.issues[0].detail.as_deref(), Some("size_limit"));
    let f = extract_file_with(
        "big.py",
        &big,
        Limits {
            max_bytes: usize::MAX,
            timeout: Duration::ZERO,
        },
    )
    .expect("py");
    assert_eq!(reasons(&f), vec![(None, UnsupportedReason::ParseAborted)]);
    assert_eq!(f.issues[0].detail.as_deref(), Some("timeout"));
    assert!(f.symbols.is_empty() && f.imports.is_empty());
}

#[test]
fn deep_nesting_does_not_overflow() {
    let depth = 20_000;
    let rust = format!("use a::{}x{};\n", "{".repeat(depth), "}".repeat(depth));
    let f = extract_file("src/lib.rs", &rust).expect("rs");
    assert!(f.imports.len() <= 1);
    assert!(
        f.issues
            .iter()
            .any(|i| i.detail.as_deref() == Some("use_tree_limit"))
    );
    let js = format!("const v = {}1{};\n", "(".repeat(depth), ")".repeat(depth));
    let f = extract_file("a.js", &js).expect("js");
    assert_eq!(f.symbols.len(), 1);
}

const ROUTE_FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/route-detection"
);

/// 기대값 객체에서 비교할 필드만 남긴다.
fn project(v: &Value, keys: &[&str]) -> Vec<String> {
    let mut items: Vec<String> = v
        .as_array()
        .expect("array")
        .iter()
        .map(|item| {
            let picked: serde_json::Map<String, Value> = keys
                .iter()
                .map(|k| ((*k).to_owned(), item[*k].clone()))
                .collect();
            Value::Object(picked).to_string()
        })
        .collect();
    items.sort();
    items
}

#[test]
fn route_fixtures_match_expected() {
    let rules = RuleSet::builtin().expect("route rules");
    for framework in ["nextjs", "express", "fastapi", "axum"] {
        let root = Path::new(ROUTE_FIXTURES).join(framework);
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("expected.json")).expect("expected.json"),
        )
        .expect("json");
        let files: Vec<_> = read_project(&root)
            .iter()
            .filter_map(|(path, content)| extract_all(path, content, Limits::default()))
            .collect();
        let detection = detect_routes(&rules, &files, &[]);
        let got = serde_json::to_value(&detection).expect("serialize");
        let route_keys = ["file", "line", "method", "path"];
        assert_eq!(
            project(&got["routes"], &route_keys),
            project(&want["routes"], &route_keys),
            "{framework} routes"
        );
        assert_eq!(
            project(&got["ignored"], &["file", "reason"]),
            project(&want["ignored"], &["file", "reason"]),
            "{framework} ignored"
        );
        let unsupported_keys = ["file", "line", "method", "path", "reason"];
        assert_eq!(
            project(&got["unsupported"], &unsupported_keys),
            project(&want["unsupported"], &unsupported_keys),
            "{framework} unsupported"
        );
        let rule_ids: Vec<&str> = want["rule_ids"]
            .as_array()
            .expect("rule_ids")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            detection
                .routes
                .iter()
                .all(|r| rule_ids.contains(&r.rule_id.as_str())),
            "{framework} rule ids"
        );
        assert_eq!(detection.frameworks.len(), 1, "{framework} evidence");
        assert_eq!(detection.frameworks[0].status, EvidenceStatus::Registered);
    }
}

#[test]
fn route_facts_capture_calls_decorators_and_bindings() {
    let (_, facts) = extract_all(
        "src/main.rs",
        "fn app() -> Router { Router::new().route(\"/x\", get(a).post(b)).route(\"/y\", routing::put(c)) }\n",
        Limits::default(),
    )
    .expect("rs");
    let routes: Vec<_> = facts
        .calls
        .iter()
        .filter(|c| c.method == "route")
        .map(|c| (c.first_string.clone(), c.handler_calls.clone()))
        .collect();
    assert_eq!(
        routes,
        vec![
            (Some("/y".to_owned()), vec!["put".to_owned()]),
            (
                Some("/x".to_owned()),
                vec!["get".to_owned(), "post".to_owned()]
            ),
        ]
    );
    let (_, facts) = extract_all(
        "main.py",
        "import fastapi\napp = fastapi.FastAPI(title=\"t\")\n@app.post(f\"/{x}\")\ndef f(): ...\n",
        Limits::default(),
    )
    .expect("py");
    assert_eq!(facts.bindings[0].constructor, "fastapi.FastAPI");
    assert_eq!(
        facts.bindings[0].kwargs,
        vec![("title".to_owned(), Some("t".to_owned()))]
    );
    let decorated: Vec<_> = facts.calls.iter().filter(|c| c.decorator).collect();
    assert_eq!(decorated.len(), 1);
    assert_eq!(decorated[0].first_string, None);
}

#[test]
fn local_export_clauses_mark_symbols_exported() {
    let src = "const handler = () => {};\nfunction helper() {}\nimport { other } from \"./o\";\nexport { handler as GET, helper, other };\nconst main = 1;\nexport default main;\n";
    let f = extract_file("app/api/route.ts", src).expect("ts");
    let symbols: Vec<_> = f
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.line, s.exported))
        .collect();
    assert_eq!(
        symbols,
        vec![
            ("handler", 1, false),
            ("helper", 2, true),
            ("main", 5, false),
            ("GET", 1, true),
            ("default", 5, true),
        ]
    );
}

#[test]
fn rust_path_attribute_is_found_among_stacked_attributes() {
    let src = "#[path = \"actual.rs\"]\n#[cfg(feature = \"x\")]\n/// docs\nmod wrong;\n#[cfg_attr(test, path = \"t.rs\")]\nmod other;\n#[cfg(test)]\nmod tests;\n";
    let f = extract_file("src/lib.rs", src).expect("rs");
    assert_eq!(
        imports(&f),
        vec![(
            8,
            ImportSpec::RustMod {
                name: "tests".into()
            }
        )]
    );
    assert_eq!(
        reasons(&f),
        vec![
            (Some(4), UnsupportedReason::UnresolvedModule),
            (Some(6), UnsupportedReason::UnresolvedModule),
        ]
    );
}

/// PR #354 리뷰 재현 사례: 스코프가 다른 같은 이름 바인딩, 매개변수 수신 객체,
/// Router가 아닌 객체의 `.route`, `axum::routing`에서 오지 않은 `get`.
#[test]
fn route_receivers_resolve_by_scope_and_router_evidence() {
    let rules = RuleSet::builtin().expect("rules");
    let js = "const express = require(\"express\");\nconst app = express();\napp.get(\"/real\", handler);\nfunction helper() {\n  const app = new Map();\n  app.get(\"k\", 1);\n}\nfunction register(app) {\n  app.post(\"/param\", handler);\n}\n";
    let rs = "use axum::Router;\nfn fake(fake: Fake) {\n    fake.route(\"/fake\", get(1));\n}\nfn real() -> Router {\n    let app = Router::new();\n    app.route(\"/ok\", axum::routing::get(h))\n}\nfn other() -> Router {\n    Router::new().route(\"/local\", get(h))\n}\n";
    let files: Vec<_> = [("server.js", js), ("src/main.rs", rs)]
        .iter()
        .filter_map(|(path, content)| extract_all(path, content, Limits::default()))
        .collect();
    let d = detect_routes(&rules, &files, &[]);
    let routes: Vec<_> = d
        .routes
        .iter()
        .map(|r| (r.file.as_str(), r.method.as_str(), r.path.as_str()))
        .collect();
    assert_eq!(
        routes,
        vec![("server.js", "GET", "/real"), ("src/main.rs", "GET", "/ok")]
    );
    let unsupported: Vec<_> = d
        .unsupported
        .iter()
        .map(|u| (u.line, u.path.as_str(), u.reason.as_str()))
        .collect();
    assert_eq!(
        unsupported,
        vec![
            (9, "/param", "receiver_binding_unresolved"),
            (3, "/fake", "router_receiver_not_resolved"),
            (10, "/local", "method_router_not_resolved"),
        ]
    );
    assert!(
        d.ignored
            .iter()
            .any(|i| i.file == "server.js" && i.reason == "receiver_not_express_instance")
    );
}

/// #408 같은 파일 마운트: 중첩 prefix, 두 곳에 붙인 라우터, 순환 마운트.
#[test]
fn same_file_mounts_join_prefixes() {
    let rules = RuleSet::builtin().expect("rules");
    let js = "const express = require(\"express\");
const app = express();
const api = express.Router();
const users = express.Router();
users.get(\"/\", h);
api.use(\"/users\", users);
app.use(\"/api\", api);
app.use(\"/v2/users\", users);
const a = express.Router();
const b = express.Router();
a.use(\"/b\", b);
b.use(\"/a\", a);
b.get(\"/loop\", h);
";
    let files: Vec<_> = extract_all("server.js", js, Limits::default())
        .into_iter()
        .collect();
    let d = detect_routes(&rules, &files, &[]);
    let routes: Vec<_> = d.routes.iter().map(|r| (r.line, r.path.as_str())).collect();
    assert_eq!(routes, vec![(5, "/api/users"), (5, "/v2/users")]);
    let unsupported: Vec<_> = d
        .unsupported
        .iter()
        .map(|u| (u.line, u.path.as_str(), u.reason.as_str()))
        .collect();
    assert_eq!(
        unsupported,
        vec![(13, "/loop", "mount_prefix_not_resolved")]
    );
}

type Found = (Vec<String>, Vec<String>);

/// 여러 파일 프로젝트의 Route(`file:line path`)와 unsupported(`file:line path reason`).
fn detect_project(sources: &[(&str, &str)]) -> Found {
    let rules = RuleSet::builtin().expect("rules");
    let files: Vec<_> = sources
        .iter()
        .filter_map(|(path, src)| extract_all(path, src, Limits::default()))
        .collect();
    let d = detect_routes(&rules, &files, &[]);
    let routes = d.routes.iter();
    let unsupported = d.unsupported.iter();
    (
        routes
            .map(|r| format!("{}:{} {}", r.file, r.line, r.path))
            .collect(),
        unsupported
            .map(|u| format!("{}:{} {} {}", u.file, u.line, u.path, u.reason))
            .collect(),
    )
}

/// #429 다른 파일 마운트: `require` 변수·인라인 `require`·ESM 기본 import를 #37 그래프로 따라가
/// prefix를 잇는다. `exports.x` 속성, 순환, 동적 `require`, 해석 못 한 import는 `unsupported`다.
#[test]
fn cross_file_mounts_follow_the_import_graph() {
    let router = |name: &str, path: &str, tail: &str| {
        format!(
            "const express = require(\"express\");\nconst {name} = express.Router();\n{name}.get(\"{path}\", h);\n{tail}\n"
        )
    };
    let users = router("r", "/:id", "module.exports = r;");
    let items = router("router", "/", "module.exports = router;");
    let legacy = router("router", "/old", "exports.router = router;");
    let free = router("router", "/free", "module.exports = router;");
    let a = "const express = require(\"express\");\nconst r = express.Router();\nr.use(\"/b\", require(\"./b\"));\nr.get(\"/a\", h);\nmodule.exports = r;\n";
    let b = a
        .replace("\"/b\", require(\"./b\")", "\"/a\", require(\"./a\")")
        .replace("\"/a\", h", "\"/b\", h");
    let orders = "import { Router } from \"express\";\nconst router = Router();\nrouter.get(\"/:id\", h);\nexport default router;\n";
    let app = "import express from \"express\";\nimport orders from \"./orders.mjs\";\nconst app = express();\napp.use(\"/orders\", orders);\n";
    let server = "const express = require(\"express\");
const users = require(\"./users\");
const legacy = require(\"./legacy\");
const app = express();
const api = express.Router();
api.use(\"/users\", users);
app.use(\"/api\", api);
app.use(\"/items\", require(\"./items\"));
app.use(\"/legacy\", legacy.router);
";
    let (routes, unsupported) = detect_project(&[
        ("server.js", server),
        ("users.js", users.as_str()),
        ("items.js", items.as_str()),
        ("legacy.js", legacy.as_str()),
        ("free.js", free.as_str()),
        ("a.js", a),
        ("b.js", b.as_str()),
        ("orders.mjs", orders),
        ("app.mjs", app),
    ]);
    assert_eq!(
        routes,
        vec![
            "free.js:3 /free",
            "items.js:3 /items",
            "orders.mjs:3 /orders/:id",
            "users.js:3 /api/users/:id",
        ]
    );
    assert_eq!(
        unsupported,
        vec![
            "a.js:4 /a mount_prefix_not_resolved",
            "b.js:4 /b mount_prefix_not_resolved",
            "legacy.js:3 /old mount_prefix_not_resolved",
        ]
    );

    // 동적 `require`는 어느 라우터든 붙였을 수 있다. 내보내지 않은 `app`은 그대로다.
    let server = "const express = require(\"express\");\nconst app = express();\napp.get(\"/health\", h);\napp.use(\"/plugin\", require(name));\n";
    let found = detect_project(&[("server.js", server), ("users.js", users.as_str())]);
    assert_eq!(found.0, vec!["server.js:3 /health"]);
    assert_eq!(found.1, vec!["users.js:3 /:id mount_prefix_not_resolved"]);

    // FastAPI: 해석하지 못한 상대 import를 붙이면 최상위 라우터의 prefix를 확정할 수 없다.
    let main = "from fastapi import FastAPI\nfrom .gone import router\napp = FastAPI()\napp.include_router(router, prefix=\"/x\")\n";
    let users = "from fastapi import APIRouter\nrouter = APIRouter(prefix=\"/users\")\n@router.get(\"/\")\ndef f():\n    return 1\n";
    let found = detect_project(&[("main.py", main), ("users.py", users)]);
    assert!(found.0.is_empty());
    assert_eq!(found.1, vec!["users.py:3 / router_prefix_not_resolved"]);
}

/// #429 Axum: 다른 모듈 함수가 꼬리 식(또는 돌려주는 `let`)으로 만든 Router를 `nest`하면
/// `mod`·`use`를 #37 그래프로 따라가 prefix를 잇는다. 따라갈 수 없는 인자는 `unsupported`다.
#[test]
fn axum_nest_follows_functions_across_modules() {
    let module = |body: &str| format!("use axum::{{routing::get, Router}};\n{body}");
    let api = module(
        "pub fn routes() -> Router {\n    Router::new().route(\"/items\", get(h))\n}\npub fn free() -> Router {\n    Router::new().route(\"/free\", get(h))\n}\n",
    );
    let users = module(
        "pub fn routes() -> Router {\n    let r = Router::new().route(\"/{id}\", get(h));\n    r\n}\n",
    );
    let main = "use axum::{routing::get, Router};
mod api;
mod users;
use crate::users::routes as user_routes;
pub fn app() -> Router {
    Router::new()
        .nest(\"/api\", api::routes())
        .nest(\"/users\", user_routes())
        .route(\"/health\", get(h))
}
";
    let project = |main: &str| {
        detect_project(&[
            ("src/main.rs", main),
            ("src/api.rs", api.as_str()),
            ("src/users.rs", users.as_str()),
        ])
    };
    let (routes, unsupported) = project(main);
    assert_eq!(
        routes,
        vec![
            "src/api.rs:3 /api/items",
            "src/api.rs:6 /free",
            "src/main.rs:9 /health",
            "src/users.rs:3 /users/{id}",
        ]
    );
    assert!(unsupported.is_empty(), "{unsupported:?}");

    // 메서드 호출·전체 경로는 어느 Router든 돌려줄 수 있다. 내보내지 않은 `let` Router는 그대로다.
    let main = "use axum::{routing::get, Router};\nmod api;\nfn app(s: S) {\n    let local = Router::new().route(\"/local\", get(h));\n    serve(Router::new().nest(\"/x\", s.build()).nest(\"/y\", crate::api::routes()).merge(local));\n}\n";
    let (routes, unsupported) = project(main);
    assert_eq!(routes, vec!["src/main.rs:4 /local"]);
    assert_eq!(
        unsupported,
        vec![
            "src/api.rs:3 /items mount_prefix_not_resolved",
            "src/api.rs:6 /free mount_prefix_not_resolved",
            "src/users.rs:3 /{id} mount_prefix_not_resolved",
        ]
    );
}

/// #429 Axum 다른 모듈 `api.rs`: `routes()`·`free()`가 Router를 돌려준다.
const AXUM_API: &str = "use axum::{routing::get, Router};
pub fn routes() -> Router {
    Router::new().route(\"/items\", get(h))
}
pub fn free() -> Router {
    Router::new().route(\"/free\", get(h))
}
";

/// #429 Axum: `Router::new()`를 바로 돌려주는 함수는 새 Router다. 다른 함수 결과를 그대로
/// 돌려주는 함수(`inner()`)는 여전히 따라갈 수 없다.
#[test]
fn axum_nest_resolves_function_returning_router_new() {
    let main = |tail: &str| {
        format!(
            "use axum::{{routing::get, Router}};\nmod api;\nfn empty() -> Router {{\n    {tail}\n}}\npub fn app() -> Router {{\n    Router::new()\n        .nest(\"/empty\", empty())\n        .nest(\"/api\", api::routes())\n}}\n"
        )
    };
    let project = |main: &str| detect_project(&[("src/main.rs", main), ("src/api.rs", AXUM_API)]);
    let (routes, unsupported) = project(&main("Router::new()"));
    assert_eq!(
        routes,
        vec!["src/api.rs:3 /api/items", "src/api.rs:6 /free"]
    );
    assert!(unsupported.is_empty(), "{unsupported:?}");

    let (routes, unsupported) = project(&main("inner()"));
    assert!(routes.is_empty(), "{routes:?}");
    assert_eq!(
        unsupported,
        vec![
            "src/api.rs:3 /items mount_prefix_not_resolved",
            "src/api.rs:6 /free mount_prefix_not_resolved",
        ]
    );
}

/// #429 Axum: `let api = ..` 값 바인딩은 `api::routes()`의 모듈 경로를 가리지 않는다.
#[test]
fn axum_nest_value_binding_does_not_shadow_module_path() {
    let main = "use axum::{routing::get, Router};
mod api;
pub fn app() -> Router {
    let api = 1;
    Router::new().nest(\"/api\", api::routes())
}
";
    let (routes, unsupported) = detect_project(&[("src/main.rs", main), ("src/api.rs", AXUM_API)]);
    assert_eq!(
        routes,
        vec!["src/api.rs:3 /api/items", "src/api.rs:6 /free"]
    );
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

/// #429 Axum: 블록 안 `fn routes()`는 그 블록에서 최상위 `routes()`를 가린다. 가려진 호출은
/// 최상위 Router에 prefix를 붙이지 않고 `unsupported`이며, 가리지 않으면 그대로 풀린다.
#[test]
fn axum_nest_nested_fn_shadows_top_level_fn() {
    let outer = "use axum::{routing::get, Router};
fn routes() -> Router {
    Router::new().route(\"/outer\", get(h))
}
";
    let shadowed = format!(
        "{outer}pub fn app() -> Router {{\n    fn routes() -> Router {{\n        Router::new().route(\"/inner\", get(h))\n    }}\n    Router::new().nest(\"/api\", routes())\n}}\n"
    );
    let (routes, unsupported) = detect_project(&[("src/main.rs", shadowed.as_str())]);
    assert!(!routes.iter().any(|r| r.contains("/api/")), "{routes:?}");
    assert!(
        unsupported.contains(&"src/main.rs:3 /outer mount_prefix_not_resolved".to_owned()),
        "{unsupported:?}"
    );

    let plain = format!(
        "{outer}pub fn app() -> Router {{\n    Router::new().nest(\"/api\", routes())\n}}\n"
    );
    let (routes, unsupported) = detect_project(&[("src/main.rs", plain.as_str())]);
    assert_eq!(routes, vec!["src/main.rs:3 /api/outer"]);
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

/// #429 Axum: `use self::routes as local_routes;`는 현재 파일 함수다.
#[test]
fn axum_nest_resolves_self_use_alias() {
    let main = "use axum::{routing::get, Router};
use self::routes as local_routes;
fn routes() -> Router {
    Router::new().route(\"/items\", get(h))
}
pub fn app() -> Router {
    Router::new().nest(\"/api\", local_routes())
}
";
    let (routes, unsupported) = detect_project(&[("src/main.rs", main)]);
    assert_eq!(routes, vec!["src/main.rs:4 /api/items"]);
    assert!(unsupported.is_empty(), "{unsupported:?}");
}

/// #407: 기본 import 별칭·이름 import·별칭 이름 import로 만든 Express 수신 객체를 인정하고,
/// 다른 모듈에서 가져온 같은 이름은 Express 수신 객체가 아니다.
#[test]
fn express_constructors_resolve_through_import_aliases() {
    let rules = RuleSet::builtin().expect("rules");
    let aliased = "import createApp, { Router, Router as R } from \"express\";\nimport * as ex from \"express\";\nconst app = createApp();\nconst a = Router();\nconst b = R();\nconst c = ex.Router();\napp.get(\"/app\", h);\na.post(\"/a\", h);\nb.put(\"/b\", h);\nc.delete(\"/c\", h);\n";
    let other = "import express from \"express\";\nimport { Router } from \"other\";\nconst r = Router();\nr.get(\"/fake\", h);\n";
    let files: Vec<_> = [("aliased.ts", aliased), ("other.ts", other)]
        .iter()
        .filter_map(|(path, content)| extract_all(path, content, Limits::default()))
        .collect();
    let d = detect_routes(&rules, &files, &[]);
    let routes: Vec<_> = d
        .routes
        .iter()
        .map(|r| (r.file.as_str(), r.method.as_str(), r.path.as_str()))
        .collect();
    assert_eq!(
        routes,
        vec![
            ("aliased.ts", "GET", "/app"),
            ("aliased.ts", "POST", "/a"),
            ("aliased.ts", "PUT", "/b"),
            ("aliased.ts", "DELETE", "/c"),
        ]
    );
    assert!(d.unsupported.is_empty(), "{:?}", d.unsupported);
    let ignored: Vec<_> = d
        .ignored
        .iter()
        .map(|i| (i.file.as_str(), i.reason.as_str()))
        .collect();
    assert_eq!(ignored, vec![("other.ts", "receiver_not_express_instance")]);
}

/// PR #403 리뷰 재현 사례: 구조 분해 매개변수와 Rust 클로저 매개변수는 바깥 바인딩을 가리고,
/// 블록 안 `var`는 함수 전체에서 보인다.
#[test]
fn parameters_shadow_and_var_is_function_scoped() {
    let rules = RuleSet::builtin().expect("rules");
    let js = "const express = require(\"express\");\nconst app = express();\nfunction helper({app}) {\n  app.get(\"/fake\", h);\n}\nfunction register() {\n  if (true) {\n    var server = express();\n  }\n  server.get(\"/real\", h);\n}\n";
    let rs = "use axum::Router;\nfn build() -> Router {\n    let app = Router::new();\n    let f = |app: Fake| app.route(\"/fake\", axum::routing::get(h));\n    app.route(\"/ok\", axum::routing::get(h))\n}\n";
    let files: Vec<_> = [("server.js", js), ("src/main.rs", rs)]
        .iter()
        .filter_map(|(path, content)| extract_all(path, content, Limits::default()))
        .collect();
    let d = detect_routes(&rules, &files, &[]);
    let routes: Vec<_> = d
        .routes
        .iter()
        .map(|r| (r.file.as_str(), r.method.as_str(), r.path.as_str()))
        .collect();
    assert_eq!(
        routes,
        vec![("server.js", "GET", "/real"), ("src/main.rs", "GET", "/ok")]
    );
    let unsupported: Vec<_> = d
        .unsupported
        .iter()
        .map(|u| (u.file.as_str(), u.line, u.reason.as_str()))
        .collect();
    assert_eq!(
        unsupported,
        vec![
            ("server.js", 4, "receiver_binding_unresolved"),
            ("src/main.rs", 4, "router_receiver_not_resolved"),
        ]
    );
}

#[test]
fn destructured_declarations_shadow_outer_bindings() {
    let (_, facts) = extract_all(
        "a.js",
        "const app = express();\nfunction f() {\n  const { app, other: [x = y] } = load();\n}\n",
        Limits::default(),
    )
    .expect("js");
    let mut names: Vec<_> = facts
        .bindings
        .iter()
        .map(|b| (b.name.as_str(), b.constructor.as_str()))
        .collect();
    names.sort_unstable();
    assert_eq!(names, vec![("app", ""), ("app", "express"), ("x", "")]);
}

#[test]
fn constant_templates_resolve_and_wide_use_lists_are_bounded() {
    let f = extract_file("a.js", "const m = import(`./lazy`);\n").expect("js");
    assert_eq!(
        imports(&f),
        vec![(1, js_spec("./lazy", JsForm::Dynamic, &[]))]
    );

    let names: Vec<String> = (0..2000).map(|i| format!("n{i}")).collect();
    let rs = format!("use a::{{{}}};\n", names.join(", "));
    let f = extract_file("src/lib.rs", &rs).expect("rs");
    assert_eq!(f.imports.len(), 1024);
    assert_eq!(
        reasons(&f),
        vec![(Some(1), UnsupportedReason::ParseAborted)]
    );
    assert_eq!(f.issues[0].detail.as_deref(), Some("use_tree_limit"));
}

#[test]
fn go_single_grouped_aliased_and_blank_imports() {
    let src = "package main\n\nimport \"fmt\"\nimport (\n\t\"net/http\"\n\tg \"github.com/gin-gonic/gin\"\n\t_ \"gorm.io/driver/sqlite\"\n\t. \"example.com/app/users\"\n\traw `example.com/app/raw`\n)\n\nfunc main() {}\n";
    let f = extract_file("hello.go", src).expect("go");
    let go = |path: &str| ImportSpec::GoImport { path: path.into() };
    assert_eq!(
        imports(&f),
        vec![
            (3, go("fmt")),
            (5, go("net/http")),
            (6, go("github.com/gin-gonic/gin")),
            (7, go("gorm.io/driver/sqlite")),
            (8, go("example.com/app/users")),
            (9, go("example.com/app/raw")),
        ]
    );
}

#[test]
fn go_imports_split_into_local_edges_and_external_modules() {
    let sources = [
        (
            "hello.go",
            "package main\nimport (\n\t\"github.com/gin-gonic/gin\"\n\t\"example.com/app/users\"\n\t\"net/http\"\n)\n",
        ),
        (
            "users/routers.go",
            "package users\nimport \"github.com/gin-gonic/gin\"\n",
        ),
        ("users/models.go", "package users\n"),
        ("users/unit_test.go", "package users\n"),
    ];
    let files: Vec<_> = sources
        .iter()
        .map(|(path, src)| extract_file(path, src).expect("go"))
        .collect();
    let paths: Vec<_> = sources.iter().map(|(path, _)| *path).collect();
    let graph = build_graph(&files, &paths);
    // 내부 패키지는 테스트 아닌 파일마다 간선이 된다.
    let edges: Vec<_> = graph
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
    assert_eq!(
        edges,
        [
            ("hello.go", "users/models.go"),
            ("hello.go", "users/routers.go")
        ]
    );
    // 외부 import는 module 경로를 그대로 남긴다. 표준 라이브러리도 외부다.
    let external: Vec<_> = graph
        .external
        .iter()
        .map(|e| (e.from.as_str(), e.module.as_str()))
        .collect();
    assert_eq!(
        external,
        [
            ("hello.go", "github.com/gin-gonic/gin"),
            ("hello.go", "net/http"),
            ("users/routers.go", "github.com/gin-gonic/gin"),
        ]
    );
}

#[test]
fn go_mod_module_path_splits_internal_from_external() {
    assert_eq!(
        go_module_path("// c\nmodule realworld // x\n\ngo 1.21\n").as_deref(),
        Some("realworld")
    );
    assert_eq!(
        go_module_path("module \"example.com/app\"\n").as_deref(),
        Some("example.com/app")
    );
    assert_eq!(go_module_path("modulex a\n"), None);

    // 점 없는 module 이름(realworld)도 내부다. module 이름과 같은 구간의 외부 경로는 외부다.
    let sources = [
        (
            "hello.go",
            "package main\nimport (\n\t\"realworld\"\n\t_ \"realworld/users\"\n\tg \"github.com/gin-gonic/gin\"\n\t. \"github.com/other/realworld/users\"\n\t\"realworld/gone\"\n)\n",
        ),
        ("root.go", "package realworld\n"),
        ("users/models.go", "package users\n"),
    ];
    let files: Vec<_> = sources
        .iter()
        .map(|(path, src)| extract_file(path, src).expect("go"))
        .collect();
    let paths: Vec<_> = sources.iter().map(|(path, _)| *path).collect();
    let graph = build_graph_with_go_module(&files, &paths, Some("realworld"));
    let edges: Vec<_> = graph
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
    assert_eq!(
        edges,
        [("hello.go", "root.go"), ("hello.go", "users/models.go")]
    );
    let external: Vec<_> = graph.external.iter().map(|e| e.module.as_str()).collect();
    assert_eq!(
        external,
        [
            "github.com/gin-gonic/gin",
            "github.com/other/realworld/users"
        ]
    );
    assert_eq!(graph.unsupported.len(), 1);
    assert_eq!(
        graph.unsupported[0].reason,
        UnsupportedReason::ModuleFileMissing
    );
}
