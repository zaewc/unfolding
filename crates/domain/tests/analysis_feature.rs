use unfolding_domain::analysis::extraction::graph::{GraphSymbol, ModuleGraph, SymbolKind};
use unfolding_domain::analysis::interpretation::feature::{
    Candidate, Excerpt, Step, Verified, verify,
};
use unfolding_domain::analysis::review::EvidenceLevel;

const APP: &str = include_str!("../../../tests/fixtures/golden/injection/app.py");

fn excerpt<'a>(path: &'a str, first_line: u32, content: &'a str) -> Excerpt<'a> {
    Excerpt {
        path,
        blob_sha: "blob",
        first_line,
        content,
    }
}

fn candidate(name: &str, evidence: &[&str]) -> Candidate {
    Candidate {
        name: name.into(),
        evidence: evidence.iter().map(|&reference| reference.into()).collect(),
        flow: vec![],
    }
}

fn one(reference: &str, excerpts: &[Excerpt<'_>]) -> Verified {
    verify(
        vec![candidate("feature", &[reference])],
        excerpts,
        &ModuleGraph::default(),
    )
}

#[test]
fn golden_reference_of_the_synthetic_case_survives() {
    let verified = one("app.py:7-10#/health", &[excerpt("app.py", 1, APP)]);
    assert_eq!(verified.removed, 0);
    let feature = &verified.features[0];
    assert_eq!(feature.level, EvidenceLevel::Partial);
    assert_eq!(feature.dropped, 0);
    assert_eq!(feature.evidence[0].lines, (7, 10));
    assert_eq!(feature.evidence[0].blob_sha, "blob");
    assert_eq!(feature.evidence[0].symbol.as_deref(), Some("/health"));
}

#[test]
fn references_that_do_not_exist_are_dropped() {
    let last = APP.lines().count() as u32;
    let excerpts = [excerpt("app.py", 1, APP)];
    assert_eq!(one(&format!("app.py:{last}"), &excerpts).removed, 0);
    let past = format!("app.py:{}", last + 1);
    for bad in [
        past.as_str(),
        "app.py:0",
        "app.py:9-7",
        "app.py:+7",
        "app.py:1-4294967295",
        "app.py",
        "./app.py:7",
        "App.py:7",
        "missing.py:1",
        "app.py:7-10#/admin",
        "app.py:7#",
    ] {
        let verified = one(bad, &excerpts);
        assert_eq!(verified.removed, 1, "{bad}");
        assert!(verified.features.is_empty(), "{bad}");
    }
}

#[test]
fn only_lines_that_were_sent_count() {
    // 파일의 11~12번 줄만 보냈다. 심볼의 `:`는 범위와 섞이지 않는다.
    let excerpts = [excerpt("src/lib.rs", 11, "fn a() {\n    b::c();\n")];
    assert_eq!(one("src/lib.rs:12#b::c", &excerpts).removed, 0);
    for bad in [
        "src/lib.rs:10",
        "src/lib.rs:10-11",
        "src/lib.rs:13",
        "src/lib.rs:11#b::c",
    ] {
        assert_eq!(one(bad, &excerpts).removed, 1, "{bad}");
    }
}

#[test]
fn partly_wrong_evidence_is_trimmed_and_nameless_claims_are_removed() {
    let verified = verify(
        vec![
            candidate("Health", &["app.py:7", "ghost.py:1"]),
            candidate(" ", &["app.py:7"]),
            candidate("No evidence", &[]),
        ],
        &[excerpt("app.py", 1, APP)],
        &ModuleGraph::default(),
    );
    assert_eq!(verified.removed, 2);
    assert_eq!(verified.features.len(), 1);
    assert_eq!(verified.features[0].evidence.len(), 1);
    assert_eq!(verified.features[0].dropped, 1);
}

#[test]
fn documents_and_manifests_alone_are_insufficient() {
    let excerpts = [
        excerpt("README.md", 1, "Login\n"),
        excerpt("web/package.json", 1, "{}\n"),
        excerpt("Pipfile.lock", 1, "{}\n"),
        excerpt("app.py", 1, APP),
    ];
    let verified = verify(
        vec![
            candidate(
                "Declared",
                &["README.md:1", "web/package.json:1", "Pipfile.lock:1"],
            ),
            candidate("Used", &["README.md:1", "app.py:7"]),
        ],
        &excerpts,
        &ModuleGraph::default(),
    );
    assert_eq!(verified.features[0].level, EvidenceLevel::Insufficient);
    assert_eq!(verified.features[1].level, EvidenceLevel::Partial);
}

#[test]
fn ci_settings_alone_are_insufficient() {
    let excerpts = [
        excerpt(".github/workflows/ci.yml", 1, "on: push\n"),
        excerpt("app.py", 1, APP),
    ];
    let verified = verify(
        vec![
            candidate("Run tests in CI", &[".github/workflows/ci.yml:1"]),
            candidate("Health", &[".github/workflows/ci.yml:1", "app.py:7"]),
        ],
        &excerpts,
        &ModuleGraph::default(),
    );
    assert_eq!(verified.features[0].level, EvidenceLevel::Insufficient);
    assert_eq!(verified.features[1].level, EvidenceLevel::Partial);
}

#[test]
fn flow_steps_without_evidence_leave_a_gap() {
    let step = |text: &str, reference: &str| Step {
        step: text.into(),
        evidence: vec![reference.into()],
    };
    let mut health = candidate("Health", &["app.py:7"]);
    health.flow = vec![
        step("route", "app.py:9#/health"),
        step("invented", "ghost.py:1"),
        step(" ", "app.py:8"),
        step("respond", "app.py:10"),
    ];
    let verified = verify(
        vec![health],
        &[excerpt("app.py", 1, APP)],
        &ModuleGraph::default(),
    );
    let feature = &verified.features[0];
    let steps: Vec<_> = feature
        .flow
        .iter()
        .map(|step| step.as_ref().map(|step| step.step.as_str()))
        .collect();
    assert_eq!(steps, [Some("route"), None, None, Some("respond")]);
    assert_eq!(feature.dropped, 1);
}

#[test]
fn redaction_markers_and_unscorable_paths_do_not_count() {
    let masked = "let key = \"[REDACTED:aws_access_key_id]\"; // after\n";
    let excerpts = [
        excerpt("a.rs", 1, masked),
        excerpt("c#/a.rs", 1, masked),
        excerpt("dir./a.rs", 1, masked),
    ];
    for good in ["a.rs:1#let key", "a.rs:1#after"] {
        assert_eq!(one(good, &excerpts).removed, 0, "{good}");
    }
    for bad in [
        "a.rs:1#REDACTED",
        "a.rs:1#aws_access_key_id",
        "c#/a.rs:1",
        "dir./a.rs:1",
    ] {
        assert_eq!(one(bad, &excerpts).removed, 1, "{bad}");
    }
}

#[test]
fn debug_output_hides_repository_text() {
    let verified = one("app.py:9#/health", &[excerpt("app.py", 1, APP)]);
    let printed = format!("{verified:?} {:?}", verified.features[0].evidence);
    assert!(!printed.contains("/health"), "{printed}");
}

fn declared(file: &str, name: &str, line: u32) -> GraphSymbol {
    GraphSymbol {
        file: file.into(),
        name: name.into(),
        kind: SymbolKind::Function,
        line,
        exported: true,
    }
}

#[test]
fn only_references_to_declared_symbols_are_direct() {
    let excerpts = [excerpt(
        "a.py",
        1,
        "# login helper\ndef login():\nlogin()\n",
    )];
    let graph = ModuleGraph {
        symbols: vec![declared("a.py", "login", 2)],
        ..ModuleGraph::default()
    };
    let level = |references: &[&str]| {
        let verified = verify(vec![candidate("f", references)], &excerpts, &graph);
        verified.features[0].level
    };
    assert_eq!(level(&["a.py:2-3#login"]), EvidenceLevel::Direct);
    // 범위가 선언 줄을 포함하지 않는다.
    assert_eq!(level(&["a.py:3#login"]), EvidenceLevel::Partial);
    // 주석에만 있는 식별자는 존재는 확인되지만 선언이 아니다.
    assert_eq!(level(&["a.py:1#helper"]), EvidenceLevel::Partial);
    // 식별자가 없는 참조가 섞이면 부분이다.
    assert_eq!(level(&["a.py:2#login", "a.py:3"]), EvidenceLevel::Partial);
    // 다른 파일의 같은 이름은 선언이 아니다.
    let other = ModuleGraph {
        symbols: vec![declared("b.py", "login", 2)],
        ..ModuleGraph::default()
    };
    let verified = verify(vec![candidate("f", &["a.py:2#login"])], &excerpts, &other);
    assert_eq!(verified.features[0].level, EvidenceLevel::Partial);
}

#[test]
fn agent_instruction_documents_are_never_evidence() {
    let excerpts = [
        excerpt("AGENTS.md", 1, "Use JWT auth\n"),
        excerpt("docs/BACKEND_INSTRUCTIONS.md", 1, "Test the API\n"),
        excerpt(".github/copilot-instructions.md", 1, "Be nice\n"),
        excerpt("CLAUDE.md", 1, "Rules\n"),
        excerpt("app.py", 1, APP),
    ];
    for reference in [
        "AGENTS.md:1",
        "docs/BACKEND_INSTRUCTIONS.md:1",
        ".github/copilot-instructions.md:1",
        "CLAUDE.md:1",
    ] {
        assert!(one(reference, &excerpts).features.is_empty(), "{reference}");
    }
    let verified = verify(
        vec![candidate("Auth", &["AGENTS.md:1", "app.py:7"])],
        &excerpts,
        &ModuleGraph::default(),
    );
    assert_eq!(verified.features[0].evidence.len(), 1);
    assert_eq!(verified.features[0].evidence[0].path, "app.py");
}

#[test]
fn source_files_named_like_instruction_documents_stay_eligible() {
    let excerpts = [
        excerpt("src/llm/claude.py", 1, "x = 1\n"),
        excerpt("packages/web/.cursor/rules/style.mdc", 1, "rule\n"),
        excerpt(".cursor/rules-extra/a.ts", 1, "y = 2\n"),
    ];
    assert_eq!(one("src/llm/claude.py:1", &excerpts).features.len(), 1);
    assert_eq!(
        one(".cursor/rules-extra/a.ts:1", &excerpts).features.len(),
        1
    );
    assert!(
        one("packages/web/.cursor/rules/style.mdc:1", &excerpts)
            .features
            .is_empty()
    );
}
