//! #57 진행 상태 전이와 개념 숙련도 분리.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use unfolding_domain::learning::mastery::*;

const DAY: Duration = Duration::from_secs(86_400);

#[test]
fn a_module_moves_through_every_stage_in_order() {
    let mut progress = LessonProgress::default();
    assert_eq!(progress.stage(), Stage::NotStarted);
    progress.start("v1");
    assert_eq!(progress.stage(), Stage::Learning);
    progress.practice("v1").unwrap();
    assert_eq!(progress.stage(), Stage::Practiced);
    progress.verify("v1").unwrap();
    assert_eq!(progress.stage(), Stage::Verified);
    assert_eq!(progress.last_verified(), Some("v1"));
    assert!(!progress.needs_reverification());
}

#[test]
fn stages_cannot_be_skipped() {
    let mut progress = LessonProgress::default();
    assert_eq!(
        progress.practice("v1"),
        Err(TransitionError::VersionMismatch)
    );
    progress.start("v1");
    assert_eq!(
        progress.verify("v1"),
        Err(TransitionError::TooEarly {
            stage: Stage::Learning
        })
    );
    assert_eq!(progress.stage(), Stage::Learning);
}

#[test]
fn repeated_events_are_idempotent() {
    let mut progress = LessonProgress::default();
    progress.start("v1");
    progress.practice("v1").unwrap();
    progress.start("v1");
    assert_eq!(progress.stage(), Stage::Practiced);
    progress.verify("v1").unwrap();
    progress.practice("v1").unwrap();
    progress.verify("v1").unwrap();
    assert_eq!(progress.stage(), Stage::Verified);
}

#[test]
fn a_new_version_keeps_past_verification_and_asks_for_another() {
    let mut progress = LessonProgress::default();
    progress.start("v1");
    progress.practice("v1").unwrap();
    progress.verify("v1").unwrap();

    progress.start("v2");
    assert_eq!(progress.stage(), Stage::Learning);
    assert_eq!(progress.last_verified(), Some("v1"));
    assert!(progress.needs_reverification());

    // 예전 버전의 결과는 현재 버전으로 올리지 않는다.
    assert_eq!(
        progress.practice("v1"),
        Err(TransitionError::VersionMismatch)
    );
    assert_eq!(progress.verify("v1"), Err(TransitionError::VersionMismatch));

    progress.practice("v2").unwrap();
    progress.verify("v2").unwrap();
    assert_eq!(progress.last_verified(), Some("v2"));
    assert!(!progress.needs_reverification());
}

#[test]
fn returning_to_a_verified_version_shows_it_verified() {
    let mut progress = LessonProgress::default();
    progress.start("v1");
    progress.practice("v1").unwrap();
    progress.verify("v1").unwrap();
    progress.start("v2");
    progress.start("v1");
    assert_eq!(progress.stage(), Stage::Verified);
    assert!(!progress.needs_reverification());
}

fn at(days: u64) -> SystemTime {
    UNIX_EPOCH + DAY * days as u32
}

fn seen(attempt: &str, item: &str, correct: bool, days: u64) -> Observation {
    Observation {
        attempt: attempt.into(),
        item: item.into(),
        lesson_version: "v1".into(),
        correct,
        at: at(days),
    }
}

#[test]
fn mastery_is_computed_from_assessments_only() {
    let mut mastery = ConceptMastery::default();
    assert_eq!(mastery.level(DAY), Level::NoEvidence);
    mastery.record(seen("a1", "q1", false, 0));
    assert_eq!(mastery.level(DAY), Level::Struggling);
    mastery.record(seen("a2", "q1", true, 0));
    assert_eq!(mastery.level(DAY), Level::Demonstrated);
}

#[test]
fn retention_needs_a_different_item_after_the_gap() {
    let mut mastery = ConceptMastery::default();
    mastery.record(seen("a1", "q1", true, 0));
    // 같은 문항 반복은 간격이 있어도 유지 근거가 아니다.
    mastery.record(seen("a2", "q1", true, 3));
    assert_eq!(mastery.level(DAY), Level::Demonstrated);
    // 다른 문항이라도 간격이 없으면 아니다.
    mastery.record(seen("a3", "q2", true, 0));
    assert_eq!(mastery.level(DAY * 4), Level::Demonstrated);
    mastery.record(seen("a4", "q3", true, 5));
    assert_eq!(mastery.level(DAY), Level::Retained);
    // 최근 오답은 유지보다 우선한다.
    mastery.record(seen("a5", "q4", false, 6));
    assert_eq!(mastery.level(DAY), Level::Struggling);
}

#[test]
fn mastery_spans_lesson_versions_of_the_same_concept() {
    let mut mastery = ConceptMastery::default();
    mastery.record(seen("a1", "q1", true, 0));
    let mut later = seen("a2", "q2", true, 2);
    later.lesson_version = "v2".into();
    mastery.record(later);
    assert_eq!(mastery.level(DAY), Level::Retained);
}

#[test]
fn only_the_last_verified_version_is_restored() {
    let mut progress = LessonProgress::default();
    for version in ["v1", "v2"] {
        progress.start(version);
        progress.practice(version).unwrap();
        progress.verify(version).unwrap();
    }
    progress.start("v1");
    assert_eq!(progress.stage(), Stage::Learning);
    assert!(progress.needs_reverification());
    progress.start("v2");
    assert_eq!(progress.stage(), Stage::Verified);
}

#[test]
fn simultaneous_answers_are_not_retention_even_without_a_gap() {
    let mut mastery = ConceptMastery::default();
    mastery.record(seen("a1", "q1", true, 0));
    mastery.record(seen("a2", "q2", true, 0));
    assert_eq!(mastery.level(Duration::ZERO), Level::Demonstrated);
    mastery.record(seen("a3", "q3", true, 1));
    assert_eq!(mastery.level(Duration::ZERO), Level::Retained);
}

#[test]
fn duplicate_submissions_count_once() {
    let mut mastery = ConceptMastery::default();
    assert!(mastery.record(seen("a1", "q1", true, 0)));
    assert!(!mastery.record(seen("a1", "q1", false, 1)));
    assert_eq!(mastery.observations().len(), 1);
    assert_eq!(mastery.level(DAY), Level::Demonstrated);
}

#[test]
fn mastery_and_progress_are_independent() {
    let mut progress = LessonProgress::default();
    progress.start("v1");
    progress.practice("v1").unwrap();
    progress.verify("v1").unwrap();
    let mut mastery = ConceptMastery::default();
    mastery.record(seen("a1", "q1", false, 0));
    assert_eq!(progress.stage(), Stage::Verified);
    assert_eq!(mastery.level(DAY), Level::Struggling);
}

#[test]
fn restore_accepts_only_reachable_states() {
    let mut progress = LessonProgress::default();
    progress.start("v1");
    progress.practice("v1").unwrap();
    progress.verify("v1").unwrap();
    progress.start("v2");
    let restored = LessonProgress::restore(Stage::Learning, Some("v2".into()), Some("v1".into()));
    assert_eq!(restored, Some(progress));
    assert_eq!(
        LessonProgress::restore(Stage::NotStarted, None, None),
        Some(LessonProgress::default())
    );

    let v = |s: &str| Some(s.to_owned());
    assert_eq!(
        LessonProgress::restore(Stage::NotStarted, v("v1"), None),
        None
    );
    assert_eq!(LessonProgress::restore(Stage::Learning, None, None), None);
    assert_eq!(
        LessonProgress::restore(Stage::NotStarted, None, v("v1")),
        None
    );
    assert_eq!(
        LessonProgress::restore(Stage::Verified, v("v2"), v("v1")),
        None
    );
    assert_eq!(LessonProgress::restore(Stage::Verified, None, None), None);
}
