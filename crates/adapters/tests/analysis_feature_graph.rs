//! #43 + #37: 실제 tree-sitter 추출 결과의 심볼 줄로 `Direct` 판정이 맞는지 고정한다.

use unfolding_adapters::analysis::syntax::extract_file;
use unfolding_domain::analysis::extraction::graph::build_graph;
use unfolding_domain::analysis::interpretation::feature::{Candidate, Excerpt, verify};
use unfolding_domain::analysis::review::EvidenceLevel;

fn level(path: &str, content: &str, reference: &str) -> Option<EvidenceLevel> {
    let extraction = extract_file(path, content).expect("supported language");
    let graph = build_graph(&[extraction], &[path]);
    let excerpts = [Excerpt {
        path,
        blob_sha: "blob",
        first_line: 1,
        content,
    }];
    let candidate = Candidate {
        name: "feature".into(),
        evidence: vec![reference.into()],
        flow: vec![],
    };
    let verified = verify(vec![candidate], &excerpts, &graph);
    verified.features.first().map(|feature| feature.level)
}

#[test]
fn python_declaration_line_is_the_def_line_not_the_decorator() {
    let source = "import os\n\n@route\ndef login():\n    pass\n";
    assert_eq!(
        level("app.py", source, "app.py:4#login"),
        Some(EvidenceLevel::Direct)
    );
    // 데코레이터 줄만 가리키면 선언 줄이 범위에 없다.
    assert_eq!(
        level("app.py", source, "app.py:3#route"),
        Some(EvidenceLevel::Partial)
    );
    assert_eq!(
        level("app.py", source, "app.py:3-4#login"),
        Some(EvidenceLevel::Direct)
    );
}

#[test]
fn typescript_and_rust_declarations_are_direct() {
    assert_eq!(
        level(
            "src/app.ts",
            "import x from \"y\";\nexport function main() {}\n",
            "src/app.ts:2#main"
        ),
        Some(EvidenceLevel::Direct)
    );
    assert_eq!(
        level(
            "src/main.rs",
            "mod util;\n\nfn main() {}\n",
            "src/main.rs:3#main"
        ),
        Some(EvidenceLevel::Direct)
    );
}

#[test]
fn members_are_not_in_the_symbol_table() {
    let source = "class Account:\n    def login(self):\n        pass\n";
    assert_eq!(
        level("a.py", source, "a.py:1#Account"),
        Some(EvidenceLevel::Direct)
    );
    // 메서드는 최상위 심볼이 아니라서 존재는 확인되지만 선언으로는 인정하지 않는다.
    assert_eq!(
        level("a.py", source, "a.py:2#login"),
        Some(EvidenceLevel::Partial)
    );
}
