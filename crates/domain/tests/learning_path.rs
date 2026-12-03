use std::collections::BTreeSet;

use serde_json::Value;
use unfolding_domain::learning::catalog::{Catalog, seed};
use unfolding_domain::learning::path::*;

fn need(concept: &str, evidence: &[&str]) -> ConceptNeed {
    ConceptNeed {
        concept: concept.to_owned(),
        evidence: evidence.iter().map(|e| (*e).to_owned()).collect(),
    }
}

fn catalog() -> Catalog {
    seed().expect("seed catalog")
}

fn concepts(path: &FeaturePath) -> Vec<&str> {
    path.modules.iter().map(|m| m.concept.as_str()).collect()
}

/// 모든 모듈의 선수 개념이 경로 안에서 앞에 온다.
fn assert_prerequisites_first(path: &FeaturePath) {
    let mut seen = BTreeSet::new();
    for module in &path.modules {
        for prerequisite in &module.prerequisites {
            assert!(
                seen.contains(prerequisite.as_str()),
                "{} before {prerequisite}",
                module.concept
            );
        }
        assert!(
            seen.insert(module.concept.as_str()),
            "duplicate {}",
            module.concept
        );
    }
}

#[test]
fn fills_prerequisites_before_evidenced_concepts() {
    let path = feature_path(
        &catalog(),
        "session",
        &[need("react.effects", &["src/App.js:42-48"])],
    )
    .expect("path");
    assert_eq!(
        concepts(&path),
        [
            "js.async",
            "js.modules",
            "react.components",
            "react.state",
            "react.effects"
        ]
    );
    assert_eq!(path.catalog_version, 1);
    let last = path.modules.last().expect("module");
    assert_eq!(last.role, ModuleRole::Evidenced);
    assert_eq!(last.evidence, ["src/App.js:42-48"]);
    assert!(
        path.modules[..4]
            .iter()
            .all(|m| m.role == ModuleRole::Prerequisite && m.evidence.is_empty())
    );
    assert_prerequisites_first(&path);
}

#[test]
fn merges_repeated_concepts_and_is_order_independent() {
    let a = [
        need("http.status-codes", &["b.rs:2", "a.rs:1"]),
        need("js.async", &["c.js:3"]),
        need("http.status-codes", &["a.rs:1"]),
    ];
    let b = [
        need("js.async", &["c.js:3"]),
        need("http.status-codes", &["a.rs:1", "b.rs:2"]),
    ];
    let first = feature_path(&catalog(), "f", &a).expect("path");
    assert_eq!(first, feature_path(&catalog(), "f", &b).expect("path"));
    let codes = first
        .modules
        .iter()
        .find(|m| m.concept == "http.status-codes")
        .expect("module");
    assert_eq!(codes.evidence, ["a.rs:1", "b.rs:2"]);
    // A concept that is both evidenced and a prerequisite keeps its evidence.
    let with_prereq = feature_path(
        &catalog(),
        "f",
        &[
            need("http.status-codes", &["x:1"]),
            need("http.request-response", &["y:2"]),
        ],
    )
    .expect("path");
    assert_eq!(
        concepts(&with_prereq),
        ["http.request-response", "http.status-codes"]
    );
    assert!(
        with_prereq
            .modules
            .iter()
            .all(|m| m.role == ModuleRole::Evidenced)
    );
}

#[test]
fn rejects_paths_without_evidence_or_catalog_concepts() {
    let c = catalog();
    assert_eq!(feature_path(&c, "f", &[]), Err(PathError::NoConcepts));
    let long_id = "x".repeat(129);
    for id in ["", "has space", long_id.as_str()] {
        assert_eq!(
            feature_path(&c, id, &[need("js.async", &["a:1"])]),
            Err(PathError::InvalidFeatureId)
        );
    }
    assert_eq!(
        feature_path(&c, "f", &[need("vue.refs", &["a:1"])]),
        Err(PathError::UnknownConcept("vue.refs".to_owned()))
    );
    assert_eq!(
        feature_path(&c, "f", &[need("js.async", &[])]),
        Err(PathError::MissingEvidence("js.async".to_owned()))
    );
    let long = "x".repeat(513);
    for bad in ["", " a:1", "a\n1", long.as_str()] {
        assert_eq!(
            feature_path(&c, "f", &[need("js.async", &[bad])]),
            Err(PathError::InvalidEvidence {
                concept: "js.async".to_owned()
            }),
            "{bad:?}"
        );
    }
    let many: Vec<String> = (0..33).map(|i| format!("a.js:{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(
        feature_path(&c, "f", &[need("js.async", &many)]),
        Err(PathError::InvalidEvidence {
            concept: "js.async".to_owned()
        })
    );
}

fn read_json(path: &str) -> Value {
    let full = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{full}: {e}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|v| v.as_str().expect("string").to_owned())
        .collect()
}

/// #49 완료 조건: 골든셋 프로젝트(react-redux-realworld)의 기능에서 경로를 만든다.
#[test]
fn builds_paths_for_golden_set_features() {
    let mapping = read_json("tests/fixtures/feature-paths-react-redux.json");
    let golden_file = mapping["golden"].as_str().expect("golden name");
    let golden = read_json(&format!("../../tests/fixtures/golden/{golden_file}"));
    let c = catalog();

    let features = mapping["features"].as_array().expect("features");
    assert!(!features.is_empty());
    for feature in features {
        let id = feature["id"].as_str().expect("id");
        let expected = golden["features"]
            .as_array()
            .expect("golden features")
            .iter()
            .find(|f| f["id"] == id)
            .unwrap_or_else(|| panic!("{id} is not a golden feature"));
        let allowed: BTreeSet<String> = strings(&expected["evidence"]).into_iter().collect();

        let needs: Vec<ConceptNeed> = feature["needs"]
            .as_array()
            .expect("needs")
            .iter()
            .map(|n| ConceptNeed {
                concept: n["concept"].as_str().expect("concept").to_owned(),
                evidence: strings(&n["evidence"]),
            })
            .collect();
        for n in &needs {
            for e in &n.evidence {
                assert!(allowed.contains(e), "{id}: {e} is not golden evidence");
            }
        }

        let path = feature_path(&c, id, &needs).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert_eq!(path.feature_id, id);
        assert_prerequisites_first(&path);
        for n in &needs {
            let module = path
                .modules
                .iter()
                .find(|m| m.concept == n.concept)
                .unwrap_or_else(|| panic!("{id}: {} missing", n.concept));
            assert_eq!(module.role, ModuleRole::Evidenced, "{id}: {}", n.concept);
        }
    }
}
