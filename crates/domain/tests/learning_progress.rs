use std::collections::{BTreeMap, BTreeSet};

use unfolding_domain::learning::catalog::{Catalog, seed};
use unfolding_domain::learning::mastery::LessonProgress;
use unfolding_domain::learning::path::*;
use unfolding_domain::learning::progress::*;

fn catalog() -> Catalog {
    seed().expect("seed catalog")
}

fn need(concept: &str, evidence: &str) -> ConceptNeed {
    ConceptNeed {
        concept: concept.to_owned(),
        evidence: vec![evidence.to_owned()],
    }
}

fn evidence(reference: &str) -> Vec<String> {
    vec![reference.to_owned()]
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|i| (*i).to_owned()).collect()
}

fn login(c: &Catalog) -> FeaturePath {
    let needs = [
        need("react.components", "src/components/Login.js:19-20"),
        need("http.request-response", "src/agent.js:32-33"),
        need("js.async", "src/agent.js:32-33"),
    ];
    feature_path(c, "login", &needs).expect("login path")
}

fn react(c: &Catalog) -> TechnologyPath {
    technology_path(c, "react", &evidence("package.json:5")).expect("react path")
}

#[test]
fn technology_path_owns_its_concepts_and_fills_other_prerequisites() {
    let path = react(&catalog());
    let order: Vec<&str> = path.modules.iter().map(|m| m.concept.as_str()).collect();
    assert_eq!(
        order,
        [
            "js.modules",
            "react.components",
            "js.async",
            "react.state",
            "react.effects"
        ]
    );
    for module in &path.modules {
        let expected = if module.concept.starts_with("react.") {
            ModuleRole::Owned
        } else {
            ModuleRole::Prerequisite
        };
        assert_eq!(module.role, expected, "{}", module.concept);
    }
    assert_eq!(path.evidence, ["package.json:5"]);
}

#[test]
fn technology_path_needs_catalog_concepts_and_evidence() {
    let c = catalog();
    assert_eq!(
        technology_path(&c, "vue", &evidence("package.json:5")),
        Err(PathError::UnknownTechnology("vue".to_owned()))
    );
    assert_eq!(
        technology_path(&c, "react", &[]),
        Err(PathError::MissingTechnologyEvidence("react".to_owned()))
    );
    assert_eq!(
        technology_path(&c, "react", &evidence(" bad")),
        Err(PathError::InvalidEvidence {
            concept: "react".to_owned()
        })
    );
}

/// #50 완료 조건: 한쪽 경로에서 완료한 개념이 다른 쪽에 반영된다.
#[test]
fn completion_in_one_path_shows_in_the_other() {
    let c = catalog();
    let feature = login(&c);
    let technology = react(&c);

    // Learned through the login feature path.
    let completed = set(&["js.modules", "react.components"]);

    let in_feature = path_progress(&feature.modules, &completed);
    assert_eq!(in_feature.completed, 2);
    assert_eq!(in_feature.total, 4);
    assert_eq!(in_feature.next.as_deref(), Some("http.request-response"));

    let in_technology = path_progress(&technology.modules, &completed);
    assert_eq!(in_technology.completed, 2);
    assert_eq!(in_technology.total, 5);
    assert_eq!(in_technology.next.as_deref(), Some("js.async"));

    let all: BTreeSet<String> = technology
        .modules
        .iter()
        .map(|m| m.concept.clone())
        .collect();
    let finished = path_progress(&technology.modules, &all);
    assert_eq!(finished.completed, 5);
    assert_eq!(finished.next, None);
}

#[test]
fn next_module_waits_for_its_prerequisites() {
    let technology = react(&catalog());
    // react.state is done, but react.effects still needs js.async.
    let completed = set(&["js.modules", "react.components", "react.state"]);
    let progress = path_progress(&technology.modules, &completed);
    assert_eq!(progress.next.as_deref(), Some("js.async"));
}

#[test]
fn modules_link_to_every_path_that_contains_them() {
    let c = catalog();
    let comments = feature_path(
        &c,
        "comments",
        &[need(
            "react.components",
            "src/components/Article/CommentInput.js:22-28",
        )],
    )
    .expect("comments path");
    let features = [login(&c), comments];
    let javascript =
        technology_path(&c, "javascript", &evidence("package.json:2")).expect("javascript path");
    let technologies = [react(&c), javascript];

    let components = module_links("react.components", &features, &technologies);
    assert_eq!(components.features, ["comments", "login"]);
    assert_eq!(components.technologies, ["react"]);

    let modules = module_links("js.modules", &features, &technologies);
    assert_eq!(modules.features, ["comments", "login"]);
    assert_eq!(modules.technologies, ["javascript", "react"]);

    let unused = module_links("rust.ownership", &features, &technologies);
    assert!(unused.features.is_empty() && unused.technologies.is_empty());
}

#[test]
fn verified_lessons_complete_the_concept_on_both_paths() {
    let c = catalog();
    let feature = login(&c);
    let technology = react(&c);

    let mut progress: BTreeMap<String, LessonProgress> = BTreeMap::new();
    for concept in ["js.modules", "react.components"] {
        let lesson = progress.entry(concept.to_owned()).or_default();
        lesson.start("v1");
        lesson.practice("v1").expect("practice");
        lesson.verify("v1").expect("verify");
    }
    // Practiced but not verified is not completed.
    let async_lesson = progress.entry("js.async".to_owned()).or_default();
    async_lesson.start("v1");
    async_lesson.practice("v1").expect("practice");

    let completed = completed_concepts(&progress);
    assert_eq!(completed, set(&["js.modules", "react.components"]));
    assert_eq!(path_progress(&feature.modules, &completed).completed, 2);
    assert_eq!(path_progress(&technology.modules, &completed).completed, 2);

    // A new lesson version asks for reverification but keeps the concept completed.
    let components = progress.get_mut("react.components").expect("components");
    components.start("v2");
    assert!(components.needs_reverification());
    assert_eq!(completed_concepts(&progress), completed);
}
