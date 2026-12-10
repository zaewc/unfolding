//! #57 레슨 진행 상태와 개념 숙련도를 분리한다.
//!
//! `LessonProgress`(user+module)는 Not Started→Learning→Practiced→Verified 전이만 다룬다.
//! Verified는 특정 레슨 버전의 평가 통과이며, 새 버전으로 옮겨도 과거 검증은 지우지 않고
//! 재검증 필요를 따로 표시한다(domain-model.md 불변 조건 5). 코드 열람은 전이가 아니다.
//!
//! `ConceptMastery`(user+concept)는 평가 관찰에서 이해도 근거를 계산한다. 진행 상태를
//! 바꾸지 않고, 같은 문항 반복이나 간격 없는 정답은 유지(retention) 근거로 세지 않는다.
//! 숙련도는 개념의 것이라 레슨 버전을 넘어 누적한다. 버전별 판정은 Verified만 한다.

use std::time::{Duration, SystemTime};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    NotStarted,
    Learning,
    Practiced,
    Verified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionError {
    /// 다른 레슨 버전에 대한 연습·평가. 예전 버전 결과를 현재 버전으로 올리지 않는다.
    VersionMismatch,
    /// 이 전이 전에 거쳐야 할 단계가 있다.
    TooEarly { stage: Stage },
}

/// 사용자 한 명의 모듈 하나에 대한 진행 상태. 기능·기술 경로가 공유한다.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct LessonProgress {
    stage: Stage,
    /// 지금 학습 중인 레슨 버전.
    version: Option<String>,
    /// 마지막으로 평가를 통과한 레슨 버전. 새 버전으로 옮겨도 남는다.
    last_verified: Option<String>,
}

impl LessonProgress {
    /// 저장된 상태를 되살린다(#434). 전이로 만들 수 없는 조합(시작 전인데 버전이 있음,
    /// 시작했는데 버전이 없음, 시작 전 검증 기록, 현재 버전을 검증하지 않은 Verified)은 `None`이다.
    pub fn restore(
        stage: Stage,
        version: Option<String>,
        last_verified: Option<String>,
    ) -> Option<Self> {
        let valid = (stage == Stage::NotStarted) == version.is_none()
            && (version.is_some() || last_verified.is_none())
            && (stage != Stage::Verified || last_verified == version);
        valid.then_some(Self {
            stage,
            version,
            last_verified,
        })
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn last_verified(&self) -> Option<&str> {
        self.last_verified.as_deref()
    }

    /// 예전 버전에서 검증했고 현재 버전은 아직 검증하지 않았다.
    pub fn needs_reverification(&self) -> bool {
        self.last_verified.is_some() && self.last_verified != self.version
    }

    /// 레슨 버전을 연다. 같은 버전을 다시 열면 그대로다. 다른 버전으로 옮기면 그 버전의
    /// 학습을 시작한다. 마지막으로 검증한 버전으로 돌아올 때만 Verified로 본다. 그보다
    /// 앞서 검증한 버전은 기억하지 않으므로 다시 Learning이다.
    pub fn start(&mut self, version: &str) {
        if self.version.as_deref() == Some(version) {
            return;
        }
        self.version = Some(version.into());
        self.stage = if self.last_verified.as_deref() == Some(version) {
            Stage::Verified
        } else {
            Stage::Learning
        };
    }

    fn check_version(&self, version: &str) -> Result<(), TransitionError> {
        match self.version.as_deref() {
            Some(current) if current == version => Ok(()),
            _ => Err(TransitionError::VersionMismatch),
        }
    }

    /// 현재 버전의 연습을 마쳤다. 이미 그 뒤 단계면 그대로다.
    pub fn practice(&mut self, version: &str) -> Result<(), TransitionError> {
        self.check_version(version)?;
        if self.stage == Stage::Learning {
            self.stage = Stage::Practiced;
        }
        Ok(())
    }

    /// 현재 버전의 평가를 통과했다. 연습을 마친 뒤에만 Verified가 된다.
    pub fn verify(&mut self, version: &str) -> Result<(), TransitionError> {
        self.check_version(version)?;
        match self.stage {
            Stage::Practiced | Stage::Verified => {
                self.stage = Stage::Verified;
                self.last_verified = Some(version.into());
                Ok(())
            }
            stage => Err(TransitionError::TooEarly { stage }),
        }
    }
}

/// 평가 문항 하나의 채점 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// 제출의 중복 키. 같은 시도·문항은 한 번만 센다.
    pub attempt: String,
    pub item: String,
    pub lesson_version: String,
    pub correct: bool,
    pub at: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// 평가 근거가 없다. 방문·열람은 근거가 아니다.
    NoEvidence,
    /// 가장 최근 관찰이 오답이다.
    Struggling,
    /// 정답 근거가 있다.
    Demonstrated,
    /// 앞선 정답과 다른 문항을 간격을 두고 다시 맞혔다.
    Retained,
}

/// 사용자 한 명의 개념 하나에 대한 이해도 근거. 진행 상태와 따로 저장한다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConceptMastery {
    observations: Vec<Observation>,
}

impl ConceptMastery {
    /// 관찰을 더한다. 같은 시도·문항이 이미 있으면 무시하고 `false`를 돌려준다.
    pub fn record(&mut self, observation: Observation) -> bool {
        let duplicate = self
            .observations
            .iter()
            .any(|o| o.attempt == observation.attempt && o.item == observation.item);
        if !duplicate {
            self.observations.push(observation);
        }
        !duplicate
    }

    pub fn observations(&self) -> &[Observation] {
        &self.observations
    }

    /// `min_gap`은 유지 근거로 볼 최소 간격이다. 기본값은 두지 않는다.
    pub fn level(&self, min_gap: Duration) -> Level {
        let Some(latest) = self.observations.iter().max_by_key(|o| o.at) else {
            return Level::NoEvidence;
        };
        if !latest.correct {
            return Level::Struggling;
        }
        let correct: Vec<&Observation> = self.observations.iter().filter(|o| o.correct).collect();
        let retained = correct
            .iter()
            .any(|l| correct.iter().any(|e| spaced(e, l, min_gap)));
        if retained {
            Level::Retained
        } else {
            Level::Demonstrated
        }
    }
}

/// 다른 문항을 0보다 크고 `min_gap` 이상인 간격 뒤에 맞혔다.
pub(super) fn spaced(earlier: &Observation, later: &Observation, min_gap: Duration) -> bool {
    let gap = later.at.duration_since(earlier.at);
    earlier.item != later.item && gap.is_ok_and(|gap| !gap.is_zero() && gap >= min_gap)
}
