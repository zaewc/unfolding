//! #58 복습 스케줄.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use unfolding_domain::learning::mastery::*;
use unfolding_domain::learning::review::*;

const DAY: Duration = Duration::from_secs(86_400);

// 시험용 값이다. 제품 정책이 아니다.
const POLICY: ReviewPolicy = ReviewPolicy {
    min_gap: Duration::from_secs(2 * 86_400),
    struggling: Duration::from_secs(86_400),
    demonstrated: Duration::from_secs(3 * 86_400),
    retained: Duration::from_secs(10 * 86_400),
};

fn day(n: u32) -> SystemTime {
    UNIX_EPOCH + DAY * n
}

/// (문항, 정답 여부, 날짜)
fn mastery(answers: &[(&str, bool, u32)]) -> ConceptMastery {
    let mut mastery = ConceptMastery::default();
    for (i, &(item, correct, at)) in answers.iter().enumerate() {
        mastery.record(Observation {
            attempt: i.to_string(),
            item: item.into(),
            lesson_version: "v1".into(),
            correct,
            at: day(at),
        });
    }
    mastery
}

fn schedule(answers: &[(&str, bool, u32)]) -> Option<Review> {
    next_review(&LessonProgress::default(), "v1", &mastery(answers), &POLICY)
}

fn at(reason: ReviewReason, n: u32) -> Option<Review> {
    Some(Review {
        reason,
        due_at: Some(day(n)),
    })
}

#[test]
fn no_evidence_means_no_review() {
    assert_eq!(schedule(&[]), None);
}

#[test]
fn the_interval_follows_mastery() {
    use ReviewReason::*;
    assert_eq!(schedule(&[("a", false, 5)]), at(Struggling, 6));
    assert_eq!(schedule(&[("a", true, 5)]), at(Elapsed, 8));
    assert_eq!(schedule(&[("a", true, 0), ("b", true, 5)]), at(Elapsed, 15));
}

#[test]
fn repeats_and_cramming_do_not_postpone_a_review() {
    let repeated = [("a", true, 0), ("a", true, 2), ("a", true, 4)];
    assert_eq!(schedule(&repeated), at(ReviewReason::Elapsed, 3));
    let crammed = [("a", true, 0), ("b", true, 1)];
    assert_eq!(schedule(&crammed), at(ReviewReason::Elapsed, 3));
    // 새 문항을 매일 풀어도 기준 시각은 min_gap마다만 옮겨진다.
    let daily = [("a", true, 0), ("b", true, 2), ("c", true, 3)];
    assert_eq!(schedule(&daily), at(ReviewReason::Elapsed, 12));
}

#[test]
fn repeating_the_retained_item_does_not_postpone_a_review() {
    // b를 다시 맞혀도 예전의 a와 새로 짝짓지 않는다.
    let answers = [
        ("a", true, 0),
        ("b", true, 5),
        ("b", true, 6),
        ("b", true, 14),
    ];
    assert_eq!(schedule(&answers), at(ReviewReason::Elapsed, 15));
    // 기준과 다른 문항을 간격 뒤에 맞히면 옮겨진다.
    let reviewed = [("a", true, 0), ("b", true, 5), ("a", true, 14)];
    assert_eq!(schedule(&reviewed), at(ReviewReason::Elapsed, 24));
}

#[test]
fn retention_counts_even_when_the_latest_item_repeats_the_first() {
    // b(1일)→a(10일)가 유지 근거다. 마지막 a가 첫 a와 같은 문항이어도 놓치지 않는다.
    let answers = [("a", true, 0), ("b", true, 1), ("a", true, 10)];
    assert_eq!(schedule(&answers), at(ReviewReason::Elapsed, 20));
}

#[test]
fn a_wrong_answer_resets_retention() {
    let answers = [
        ("a", true, 0),
        ("b", true, 5),
        ("c", false, 6),
        ("a", true, 7),
    ];
    assert_eq!(schedule(&answers), at(ReviewReason::Elapsed, 10));
}

#[test]
fn a_wrong_answer_wins_a_timestamp_tie_in_any_order() {
    for answers in [
        [("a", false, 1), ("b", true, 1)],
        [("b", true, 1), ("a", false, 1)],
    ] {
        assert_eq!(schedule(&answers), at(ReviewReason::Struggling, 2));
    }
}

#[test]
fn a_review_interval_is_never_shorter_than_the_retention_gap() {
    let policy = ReviewPolicy {
        demonstrated: DAY,
        ..POLICY
    };
    let review = next_review(
        &LessonProgress::default(),
        "v1",
        &mastery(&[("a", true, 0)]),
        &policy,
    );
    assert_eq!(review, at(ReviewReason::Elapsed, 2));
}

#[test]
fn a_new_version_is_due_now_and_keeps_past_verification() {
    let mut progress = LessonProgress::default();
    progress.start("v1");
    progress.practice("v1").unwrap();
    progress.verify("v1").unwrap();
    let before = progress.clone();
    let evidence = mastery(&[("a", true, 0)]);

    let same = next_review(&progress, "v1", &evidence, &POLICY);
    assert_eq!(same, at(ReviewReason::Elapsed, 3));
    // 새 버전을 아직 열지 않았어도 대상이다.
    let changed = next_review(&progress, "v2", &evidence, &POLICY);
    assert_eq!(
        changed,
        Some(Review {
            reason: ReviewReason::ContentChanged,
            due_at: None
        })
    );
    assert_eq!(progress, before);
}

#[test]
fn only_due_reviews_are_offered_in_priority_order() {
    use ReviewReason::*;
    let review = |reason, due_at: Option<u32>| Review {
        reason,
        due_at: due_at.map(day),
    };
    let reviews = BTreeMap::from([
        ("future".to_string(), review(Struggling, Some(11))),
        ("recent".to_string(), review(Elapsed, Some(10))),
        ("overdue".to_string(), review(Elapsed, Some(1))),
        ("wrong".to_string(), review(Struggling, Some(9))),
        ("changed".to_string(), review(ContentChanged, None)),
    ]);
    let order: Vec<&str> = due_reviews(&reviews, day(10))
        .into_iter()
        .map(|(concept, _)| concept)
        .collect();
    assert_eq!(order, ["changed", "wrong", "overdue", "recent"]);
}
