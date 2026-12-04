//! #60 XP 보상 원장, 주간 목표와 Streak.
//!
//! 원장은 사용자 한 명의 것이고 유일 키는 (개념 키, 보상 종류)다. 프로젝트·경로·시도·레슨
//! 버전은 키에 넣지 않으므로 이들을 새로 만들어도 보상 자격이 초기화되지 않는다
//! (domain-model.md 불변 조건 6의 module을 개념 키로 해석). 복습 XP는 서버 승인 복습 회차(#58)가 생기기 전에는 주지 않는다.
//!
//! 지급 기록은 지우지 않는다. Streak은 기록에서 계산하는 값이라 끊겨도 XP와 최고 기록이 남는다.
//!
//! `week`는 연속한 주마다 1씩 커지는 번호다. 주의 경계(시간대·시작 요일)는 서버가 정한다.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use serde::Serialize;

use super::mastery::{LessonProgress, Observation, Stage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RewardKind {
    FirstCorrect,
    Verified,
}

/// 보상 종류별 XP. 기본값은 두지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XpTable {
    pub first_correct: u32,
    pub verified: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Grant {
    xp: u32,
    week: u32,
}

/// 목표를 채운 주의 연속 횟수.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Streak {
    /// 이번 주까지 이어진 횟수. 진행 중인 이번 주가 아직 목표 미달이어도 끊긴 것으로 보지 않는다.
    pub current: u32,
    pub best: u32,
}

/// 사용자 한 명의 보상 원장.
///
/// `Observation`과 `LessonProgress`에는 개념 ID가 없어 원장이 대조할 수 없다. 넘기는 채점 결과·
/// 진행 상태가 `concept`의 것인지는 호출자가 보장해야 한다. 어긋나면 다른 개념에 XP가 지급된다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RewardLedger {
    grants: BTreeMap<(String, RewardKind), Grant>,
}

impl RewardLedger {
    /// 채점 결과를 반영하고 이번에 지급한 XP를 돌려준다. 오답이나 이미 지급한 개념은 0이다.
    pub fn reward_answer(
        &mut self,
        concept: &str,
        observation: &Observation,
        week: u32,
        table: XpTable,
    ) -> u32 {
        if !observation.correct {
            return 0;
        }
        self.grant(concept, RewardKind::FirstCorrect, week, table.first_correct)
    }

    /// 진행 상태가 Verified일 때만 지급한다. 새 레슨 버전을 다시 검증해도 0이다.
    pub fn reward_verified(
        &mut self,
        concept: &str,
        progress: &LessonProgress,
        week: u32,
        table: XpTable,
    ) -> u32 {
        if progress.stage() != Stage::Verified {
            return 0;
        }
        self.grant(concept, RewardKind::Verified, week, table.verified)
    }

    fn grant(&mut self, concept: &str, kind: RewardKind, week: u32, xp: u32) -> u32 {
        let key = (concept.to_owned(), kind);
        if self.grants.contains_key(&key) {
            return 0;
        }
        self.grants.insert(key, Grant { xp, week });
        xp
    }

    pub fn total_xp(&self) -> u64 {
        self.grants.values().map(|g| u64::from(g.xp)).sum()
    }

    /// 그 주에 처음 Verified한 개념 수. 주간 목표의 단위다.
    pub fn verified_in(&self, week: u32) -> usize {
        self.verified_by_week().get(&week).copied().unwrap_or(0)
    }

    pub fn streak(&self, weekly_goal: NonZeroUsize, current_week: u32) -> Streak {
        let (mut run, mut best, mut last) = (0, 0, None::<u32>);
        for (week, count) in self.verified_by_week() {
            if week > current_week || count < weekly_goal.get() {
                continue;
            }
            run = match last {
                Some(previous) if previous + 1 == week => run + 1,
                _ => 1,
            };
            best = best.max(run);
            last = Some(week);
        }
        let alive = last.is_some_and(|week| current_week - week <= 1);
        Streak {
            current: if alive { run } else { 0 },
            best,
        }
    }

    fn verified_by_week(&self) -> BTreeMap<u32, usize> {
        let mut weeks = BTreeMap::new();
        for ((_, kind), grant) in &self.grants {
            if *kind == RewardKind::Verified {
                *weeks.entry(grant.week).or_insert(0) += 1;
            }
        }
        weeks
    }
}
