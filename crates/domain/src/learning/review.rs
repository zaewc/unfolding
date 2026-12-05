//! #58 숙련도 기반 복습 스케줄.
//!
//! 저장하지 않는 계산이다. 복습은 후보일 뿐 진행 상태나 과거 검증을 바꾸지 않는다.
//! 간격은 아직 정해지지 않은 정책이라 기본값 없이 호출자가 넘긴다.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use serde::Serialize;

use super::mastery::{ConceptMastery, LessonProgress, Observation, spaced};

#[derive(Debug, Clone, Copy)]
pub struct ReviewPolicy {
    /// 유지 근거로 볼 최소 간격. 정답 뒤 복습 간격은 이보다 짧아지지 않는다.
    pub min_gap: Duration,
    /// 최근 오답 뒤.
    pub struggling: Duration,
    /// 마지막 오답 이후 정답 근거가 있다.
    pub demonstrated: Duration,
    /// 마지막 오답 이후 유지 근거가 있다.
    pub retained: Duration,
}

/// 선언 순서가 오늘의 학습 우선순위다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewReason {
    /// 검증한 뒤 레슨 버전이 바뀌었다.
    ContentChanged,
    /// 최근 오답.
    Struggling,
    /// 시간 경과.
    Elapsed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Review {
    pub reason: ReviewReason,
    /// None이면 시간과 무관하게 지금 대상이다(내용 변경).
    pub due_at: Option<SystemTime>,
}

/// 모듈 하나의 다음 복습. 평가 근거도 내용 변경도 없으면 None(복습이 아니라 새 학습).
///
/// `current_version`은 지금 게시된 레슨 버전이다. 사용자가 새 버전을 열기 전에도
/// 변경을 알 수 있도록 `progress`의 현재 버전 대신 이것과 비교한다.
pub fn next_review(
    progress: &LessonProgress,
    current_version: &str,
    mastery: &ConceptMastery,
    policy: &ReviewPolicy,
) -> Option<Review> {
    if progress
        .last_verified()
        .is_some_and(|v| v != current_version)
    {
        return Some(Review {
            reason: ReviewReason::ContentChanged,
            due_at: None,
        });
    }
    let mut ordered: Vec<&Observation> = mastery.observations().iter().collect();
    // 같은 시각이면 오답을 뒤에 두어, 기록 순서와 무관하게 오답으로 본다.
    ordered.sort_by_key(|o| (o.at, !o.correct, &o.item));
    let latest = *ordered.last()?;
    let (reason, from, interval) = if !latest.correct {
        (ReviewReason::Struggling, latest.at, policy.struggling)
    } else {
        // 마지막 오답 이후의 정답만 본다. 첫 유지 근거는 앞선 어느 정답과든 짝지을 수 있지만,
        // 그 뒤로는 기준 정답과 짝지어야 옮긴다. 그러지 않으면 같은 문항 반복이 예전의 다른
        // 문항과 다시 짝지어져 복습을 끝없이 미룬다.
        let start = ordered
            .iter()
            .rposition(|o| !o.correct)
            .map_or(0, |i| i + 1);
        let correct = &ordered[start..];
        let mut retained: Option<&Observation> = None;
        for (i, &next) in correct.iter().enumerate() {
            let counts = match retained {
                Some(anchor) => spaced(anchor, next, policy.min_gap),
                None => correct[..i].iter().any(|e| spaced(e, next, policy.min_gap)),
            };
            if counts {
                retained = Some(next);
            }
        }
        let (anchor, interval) = match retained {
            Some(o) => (o.at, policy.retained),
            None => (correct[0].at, policy.demonstrated),
        };
        (ReviewReason::Elapsed, anchor, interval.max(policy.min_gap))
    };
    Some(Review {
        reason,
        // 표현할 수 없이 먼 시각이면 예정이 없는 것으로 본다.
        due_at: Some(from.checked_add(interval)?),
    })
}

/// 오늘의 학습에 올릴 복습 후보. `now`까지 도래한 것만 우선순위, 오래 밀린 순,
/// 개념 키 순으로 돌려준다. 프로젝트 하나의 개념→복습만 넘긴다.
pub fn due_reviews(reviews: &BTreeMap<String, Review>, now: SystemTime) -> Vec<(&str, Review)> {
    let mut due: Vec<(&str, Review)> = reviews
        .iter()
        .filter(|(_, r)| r.due_at.is_none_or(|at| at <= now))
        .map(|(concept, r)| (concept.as_str(), *r))
        .collect();
    due.sort_by_key(|(concept, r)| (r.reason, r.due_at, *concept));
    due
}
