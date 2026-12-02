use unfolding_domain::learning::catalog::*;

fn concept(id: &str, technology: &str, title: &str, prerequisites: &[&str]) -> Concept {
    Concept {
        id: id.to_owned(),
        technology: technology.to_owned(),
        title: title.to_owned(),
        prerequisites: prerequisites.iter().map(|p| (*p).to_owned()).collect(),
        source: Source::Curated,
    }
}

fn base() -> Vec<Concept> {
    vec![
        concept("js.modules", "javascript", "Modules", &[]),
        concept("react.components", "react", "Components", &["js.modules"]),
        concept("react.state", "react", "State", &["react.components"]),
        concept("next.routing", "nextjs", "Routing", &["react.components"]),
    ]
}

#[test]
fn seed_catalog_is_valid() {
    let catalog = seed().expect("seed catalog must validate");
    assert_eq!(catalog.version(), 1);
    assert!(catalog.concepts().all(|c| c.source == Source::Curated));
}

#[test]
fn cycles_are_rejected_with_their_path() {
    let mut concepts = base();
    concepts[0].prerequisites.push("react.state".to_owned());
    let Err(CatalogError::Cycle(path)) = Catalog::build(1, concepts) else {
        panic!("cycle must be rejected");
    };
    assert_eq!(path.first(), path.last());
    assert!(path.len() >= 4, "{path:?}");
    for id in ["js.modules", "react.components", "react.state"] {
        assert!(path.iter().any(|p| p == id), "{path:?}");
    }
}

#[test]
fn self_and_unknown_prerequisites_are_rejected() {
    let mut concepts = base();
    concepts[1]
        .prerequisites
        .push("react.components".to_owned());
    assert_eq!(
        Catalog::build(1, concepts),
        Err(CatalogError::SelfPrerequisite(
            "react.components".to_owned()
        ))
    );

    let mut concepts = base();
    concepts[1].prerequisites.push("js.missing".to_owned());
    assert_eq!(
        Catalog::build(1, concepts),
        Err(CatalogError::UnknownPrerequisite {
            concept: "react.components".to_owned(),
            prerequisite: "js.missing".to_owned(),
        })
    );
}

#[test]
fn identity_is_the_id_never_the_name() {
    let mut concepts = base();
    concepts.push(concept("js.modules", "javascript", "Other", &[]));
    assert_eq!(
        Catalog::build(1, concepts),
        Err(CatalogError::DuplicateId("js.modules".to_owned()))
    );

    // Same title in one technology is a curation error, not an automatic merge.
    let mut concepts = base();
    concepts.push(concept("react.state2", "react", " state ", &[]));
    assert!(matches!(
        Catalog::build(1, concepts),
        Err(CatalogError::DuplicateTitle { .. })
    ));

    // The same title in another technology is a different concept.
    let mut concepts = base();
    concepts.push(concept("vue.state", "vue", "State", &[]));
    assert!(Catalog::build(1, concepts).is_ok());
}

#[test]
fn invalid_ids_and_titles_are_rejected() {
    for id in ["", "React.State", "1abc", "a b"] {
        let concepts = vec![concept(id, "react", "Title", &[])];
        assert_eq!(
            Catalog::build(1, concepts),
            Err(CatalogError::InvalidId(id.to_owned()))
        );
    }
    let concepts = vec![concept("react.x", "react", "   ", &[])];
    assert!(matches!(
        Catalog::build(1, concepts),
        Err(CatalogError::InvalidTitle { .. })
    ));
}

#[test]
fn shared_prerequisites_are_learned_once_in_order() {
    let catalog = Catalog::build(1, base()).expect("valid");
    let order = catalog.learning_order(&["react.state", "next.routing", "unknown"]);
    assert_eq!(
        order.order,
        [
            "js.modules",
            "react.components",
            "react.state",
            "next.routing"
        ]
    );
    assert_eq!(order.missing, ["unknown"]);
}

#[test]
fn ai_proposals_are_checked_and_only_accepted_into_a_new_version() {
    let catalog = Catalog::build(3, base()).expect("valid");

    let good = vec![concept("react.fx", "react", "Effects", &["react.state"])];
    assert_eq!(catalog.check_proposal(&good), Ok(()));
    assert!(catalog.get("react.fx").is_none(), "check does not mutate");

    let next = catalog.accept_proposal(&good).expect("accepted");
    assert_eq!(next.version(), 4);
    assert_eq!(
        next.get("react.fx").map(|c| c.source),
        Some(Source::AiAccepted)
    );
    assert_eq!(catalog.version(), 3);

    // A proposal cannot overwrite an existing concept or close a cycle.
    let overwrite = vec![concept("react.state", "react", "State v2", &[])];
    assert_eq!(
        catalog.check_proposal(&overwrite),
        Err(CatalogError::DuplicateId("react.state".to_owned()))
    );
    let cycle_ids = vec![
        concept("a.one", "a", "One", &["a.two"]),
        concept("a.two", "a", "Two", &["a.one"]),
    ];
    assert!(matches!(
        catalog.check_proposal(&cycle_ids),
        Err(CatalogError::Cycle(_))
    ));
}
