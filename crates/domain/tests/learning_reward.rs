//! #60 XP 농사 방지 규칙과 주간 목표·Streak.

use std::num::NonZeroUsize;
use std::time::UNIX_EPOCH;

use unfolding_domain::learning::mastery::{LessonProgress, Observation};
use unfolding_domain::learning::reward::*;

const XP: XpTable = XpTable {
    first_correct: 10,
    verified: 50,
};

fn answer(attempt: &str, correct: bool) -> Observation {
    Observation {
        attempt: attempt.into(),
        item: "q1".into(),
        lesson_version: "v1".into(),
        correct,
        at: UNIX_EPOCH,
    }
}

fn verified(version: &str) -> LessonProgress {
    let mut progress = LessonProgress::default();
    progress.start(version);
    progress.practice(version).unwrap();
    progress.verify(version).unwrap();
    progress
}

fn goal(count: usize) -> NonZeroUsize {
    NonZeroUsize::new(count).unwrap()
}

#[test]
fn repeated_correct_answers_pay_once_per_concept() {
    let mut ledger = RewardLedger::default();
    assert_eq!(
        ledger.reward_answer("react.state", &answer("a1", true), 1, XP),
        10
    );
    // 같은 제출의 재전송, 새 시도, 다른 주 모두 0이다.
    for (attempt, week) in [("a1", 1), ("a2", 1), ("a3", 9)] {
        assert_eq!(
            ledger.reward_answer("react.state", &answer(attempt, true), week, XP),
            0
        );
    }
    assert_eq!(ledger.total_xp(), 10);
}

#[test]
fn a_wrong_answer_pays_nothing_and_keeps_eligibility() {
    let mut ledger = RewardLedger::default();
    assert_eq!(
        ledger.reward_answer("react.state", &answer("a1", false), 1, XP),
        0
    );
    assert_eq!(
        ledger.reward_answer("react.state", &answer("a2", true), 1, XP),
        10
    );
}

#[test]
fn opening_or_practicing_a_lesson_pays_nothing() {
    let mut ledger = RewardLedger::default();
    let mut progress = LessonProgress::default();
    assert_eq!(ledger.reward_verified("react.state", &progress, 1, XP), 0);
    progress.start("v1");
    assert_eq!(ledger.reward_verified("react.state", &progress, 1, XP), 0);
    progress.practice("v1").unwrap();
    assert_eq!(ledger.reward_verified("react.state", &progress, 1, XP), 0);
    assert_eq!(ledger.total_xp(), 0);
}

#[test]
fn verifying_again_or_a_regenerated_lesson_pays_nothing() {
    let mut ledger = RewardLedger::default();
    assert_eq!(
        ledger.reward_verified("react.state", &verified("v1"), 1, XP),
        50
    );
    for version in ["v1", "v2"] {
        assert_eq!(
            ledger.reward_verified("react.state", &verified(version), 2, XP),
            0
        );
    }
    assert_eq!(ledger.total_xp(), 50);
    assert_eq!(ledger.verified_in(2), 0);
}

#[test]
fn the_weekly_goal_counts_newly_verified_concepts_only() {
    let mut ledger = RewardLedger::default();
    ledger.reward_answer("js.async", &answer("a1", true), 1, XP);
    ledger.reward_verified("react.state", &verified("v1"), 1, XP);
    assert_eq!(ledger.verified_in(1), 1);
    assert_eq!(
        ledger.streak(goal(2), 1),
        Streak {
            current: 0,
            best: 0
        }
    );
    ledger.reward_verified("js.async", &verified("v1"), 1, XP);
    assert_eq!(
        ledger.streak(goal(2), 1),
        Streak {
            current: 1,
            best: 1
        }
    );
}

#[test]
fn a_broken_streak_keeps_xp_and_the_best_run() {
    let mut ledger = RewardLedger::default();
    for (concept, week) in [("a", 1), ("b", 2), ("c", 3), ("d", 6)] {
        ledger.reward_verified(concept, &verified("v1"), week, XP);
    }
    let streak = |week| ledger.streak(goal(1), week);
    // 진행 중인 4주차는 아직 끊긴 것이 아니다.
    assert_eq!(
        streak(4),
        Streak {
            current: 3,
            best: 3
        }
    );
    assert_eq!(
        streak(5),
        Streak {
            current: 0,
            best: 3
        }
    );
    assert_eq!(
        streak(6),
        Streak {
            current: 1,
            best: 3
        }
    );
    assert_eq!(ledger.total_xp(), 200);
}
