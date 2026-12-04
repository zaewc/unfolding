//! #301 결과 확인 override 규칙. 웹(#299)의 review.test.ts와 같은 경우를 서버 규칙으로 확인한다.

use unfolding_domain::analysis::review::*;

fn candidate(id: &str, kind: CandidateKind, name: &str, evidence: EvidenceLevel) -> Candidate {
    Candidate {
        id: id.into(),
        kind,
        name: name.into(),
        evidence,
        references: 3,
    }
}

fn snapshot() -> Vec<Candidate> {
    use CandidateKind::*;
    use EvidenceLevel::*;
    vec![
        candidate("f-login", Feature, "로그인", Direct),
        candidate("f-signin", Feature, "Sign in", Partial),
        candidate("f-guess", Feature, "추측 기능", Insufficient),
        candidate("t-react", Technology, "React", Direct),
    ]
}

fn decide(target: &str, seen_name: &str, decision: Decision) -> Override {
    Override {
        target: target.into(),
        seen_name: seen_name.into(),
        decision,
    }
}

fn renamed_to(name: &str) -> Decision {
    Decision::Rename { name: name.into() }
}

fn merge(into: &str) -> Decision {
    Decision::Merge { into: into.into() }
}

fn wrong(note: &str) -> Decision {
    Decision::Wrong { note: note.into() }
}

fn renamed(seen: &str, now: &str) -> Recheck {
    Recheck::Renamed {
        seen: seen.into(),
        now: now.into(),
    }
}

fn item<'a>(result: &'a ReviewResult, id: &str) -> &'a ReviewItem {
    result.items.iter().find(|item| item.id == id).unwrap()
}

#[test]
fn overrides_follow_the_stable_id_into_a_new_snapshot() {
    let overrides = vec![
        decide("f-login", "로그인", Decision::Accept),
        decide("f-login", "로그인", renamed_to("로그인 흐름")),
    ];
    // 재분석에서 이름과 순서가 바뀌었다.
    let mut next = snapshot();
    next.reverse();
    next[3].name = "사용자 로그인".into();
    let result = apply(&next, &overrides);
    let login = item(&result, "f-login");
    assert_eq!(login.status, Status::Accepted);
    assert_eq!(login.display_name, "로그인 흐름");
    assert_eq!(login.analysis_name, "사용자 로그인");
    assert!(login.renamed);
    assert_eq!(login.recheck, [renamed("로그인", "사용자 로그인")]);
    assert!(result.orphaned.is_empty());
}

#[test]
fn overrides_for_vanished_candidates_are_kept_as_orphaned() {
    let overrides = vec![
        decide("f-gone", "삭제된 기능", Decision::Accept),
        decide("f-signin", "Sign in", merge("f-gone")),
    ];
    let result = apply(&snapshot(), &overrides);
    assert_eq!(result.orphaned, overrides);
    let signin = item(&result, "f-signin");
    assert_eq!(signin.status, Status::Candidate);
    assert_eq!(signin.recheck, [Recheck::MergeTargetLost]);
}

#[test]
fn an_orphaned_merge_does_not_revive_the_earlier_decision() {
    let mut overrides = vec![
        decide("f-signin", "Sign in", Decision::Hide),
        decide("f-signin", "Sign in", merge("f-gone")),
    ];
    let result = apply(&snapshot(), &overrides);
    assert_eq!(item(&result, "f-signin").status, Status::Candidate);

    overrides.push(decide("f-signin", "Sign in", Decision::Restore));
    let result = apply(&snapshot(), &overrides);
    assert!(item(&result, "f-signin").recheck.is_empty());
}

#[test]
fn merges_fold_into_the_survivor() {
    let overrides = vec![
        decide("f-signin", "Sign in", merge("f-login")),
        decide("f-login", "로그인", Decision::Accept),
    ];
    let result = apply(&snapshot(), &overrides);
    assert!(result.items.iter().all(|item| item.id != "f-signin"));
    let login = item(&result, "f-login");
    assert_eq!(login.merged_from, ["Sign in"]);
    assert!(login.usable_for_path);
}

#[test]
fn only_accepted_items_with_code_evidence_feed_learning_paths() {
    let overrides = vec![
        decide("f-guess", "추측 기능", Decision::Accept),
        decide("t-react", "React", Decision::Accept),
        decide("f-login", "로그인", wrong("테스트 코드")),
    ];
    let result = apply(&snapshot(), &overrides);
    let usable: Vec<&str> = result
        .items
        .iter()
        .filter(|item| item.usable_for_path)
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(usable, ["t-react"]);
    assert_eq!(item(&result, "f-login").notes, ["테스트 코드"]);
}

#[test]
fn writes_are_validated_like_the_web_model() {
    use OverrideError::*;
    let candidates = snapshot();
    let check = |existing: &[Override], target: &str, decision: Decision| {
        validate(&candidates, existing, &decide(target, "", decision))
    };
    let hidden = [decide("f-login", "", Decision::Hide)];
    let pair = [decide("f-signin", "", merge("f-login"))];
    let long_note = "가".repeat(MAX_NOTE_CHARS + 1);

    assert_eq!(check(&[], "f-none", Decision::Accept), Err(UnknownTarget));
    assert_eq!(check(&[], "f-login", renamed_to(" ")), Err(EmptyText));
    assert_eq!(check(&[], "f-login", wrong(&long_note)), Err(TextTooLong));
    assert_eq!(check(&[], "f-login", merge("f-none")), Err(UnknownTarget));
    assert_eq!(check(&[], "f-login", merge("f-login")), Err(MergeSelf));
    assert_eq!(check(&[], "f-login", merge("t-react")), Err(MergeKind));
    assert_eq!(check(&pair, "f-login", merge("f-signin")), Err(MergeCycle));
    assert_eq!(
        check(&hidden, "f-signin", merge("f-login")),
        Err(MergeIntoExcluded)
    );
    assert_eq!(check(&[], "f-signin", merge("f-login")), Ok(()));
}

#[test]
fn merged_sources_keep_the_order_they_were_merged_in() {
    let mut candidates = snapshot();
    candidates.push(candidate(
        "f-auth",
        CandidateKind::Feature,
        "Auth",
        EvidenceLevel::Direct,
    ));
    let overrides = vec![
        decide("f-signin", "Sign in", merge("f-login")),
        decide("f-auth", "Auth", merge("f-login")),
    ];
    let result = apply(&candidates, &overrides);
    assert_eq!(item(&result, "f-login").merged_from, ["Sign in", "Auth"]);
}

#[test]
fn overrides_use_the_web_field_names() {
    let value = decide("f-signin", "Sign in", merge("f-login"));
    let json = serde_json::to_value(&value).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "targetId": "f-signin",
            "seenName": "Sign in",
            "decision": { "kind": "merge", "intoId": "f-login" },
        })
    );
    assert_eq!(serde_json::from_value::<Override>(json).unwrap(), value);
}
