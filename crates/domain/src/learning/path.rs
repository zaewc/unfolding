//! #49 기능 경로: 기능 근거로 고른 개념을 선수 먼저 순서의 경로로 만든다.
//!
//! 순수 함수만 둔다. 개념 선택(AI 또는 큐레이션)은 호출자가 하고, 여기서는
//! 근거 없는 개념·카탈로그에 없는 개념을 거부하고 선수 개념을 채워 결정적으로 정렬한다.
//! 모듈은 개념 ID로 식별해 기술 경로(#50)와 같은 모듈·진척도를 공유한다
//! (docs/architecture/domain-model.md 불변 조건 4).

use std::collections::BTreeMap;

use serde::Serialize;

use super::catalog::Catalog;

const MAX_FEATURE_ID_LEN: usize = 128;
const MAX_EVIDENCE_LEN: usize = 512;
const MAX_EVIDENCE_PER_CONCEPT: usize = 32;

/// 기능이 필요로 하는 개념 하나와 그 근거(CodeReference 식별자 또는 `경로:줄` 참조).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConceptNeed {
    pub concept: String,
    pub evidence: Vec<String>,
}

/// 경로에 모듈이 들어간 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleRole {
    /// 기능 코드 근거가 직접 가리키는 개념.
    Evidenced,
    /// 근거 개념을 배우기 전에 필요해 채운 선수 개념. 근거가 없다.
    Prerequisite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PathModule {
    /// 프로젝트 안 모듈의 안정 키. 기능·기술 경로가 같은 값을 공유한다.
    pub concept: String,
    pub role: ModuleRole,
    /// 정렬·중복 제거한 근거. 선수 모듈은 비어 있다.
    pub evidence: Vec<String>,
    /// 카탈로그의 직접 선수 개념. 모두 이 경로에서 앞에 온다.
    pub prerequisites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeaturePath {
    pub feature_id: String,
    pub catalog_version: u32,
    pub modules: Vec<PathModule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    InvalidFeatureId,
    /// 근거로 고른 개념이 하나도 없다. 빈 경로를 만들지 않는다.
    NoConcepts,
    UnknownConcept(String),
    /// 근거 없이 고른 개념. 기능 경로는 코드 근거가 있는 개념에서만 시작한다.
    MissingEvidence(String),
    InvalidEvidence {
        concept: String,
    },
}

fn valid_feature_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_FEATURE_ID_LEN && id.bytes().all(|b| b.is_ascii_graphic())
}

fn valid_evidence(reference: &str) -> bool {
    !reference.is_empty()
        && reference.len() <= MAX_EVIDENCE_LEN
        && !reference.chars().any(char::is_control)
        && reference.trim() == reference
}

/// 기능 하나의 학습 경로를 만든다.
///
/// 같은 개념이 여러 번 오면 근거를 합친다. 결과 순서는 입력 순서와 무관하게 결정적이다.
pub fn feature_path(
    catalog: &Catalog,
    feature_id: &str,
    needs: &[ConceptNeed],
) -> Result<FeaturePath, PathError> {
    if !valid_feature_id(feature_id) {
        return Err(PathError::InvalidFeatureId);
    }
    if needs.is_empty() {
        return Err(PathError::NoConcepts);
    }

    let mut evidenced: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for need in needs {
        if catalog.get(&need.concept).is_none() {
            return Err(PathError::UnknownConcept(need.concept.clone()));
        }
        if need.evidence.is_empty() {
            return Err(PathError::MissingEvidence(need.concept.clone()));
        }
        if !need.evidence.iter().all(|r| valid_evidence(r)) {
            return Err(PathError::InvalidEvidence {
                concept: need.concept.clone(),
            });
        }
        let merged = evidenced.entry(need.concept.as_str()).or_default();
        merged.extend(need.evidence.iter().cloned());
        merged.sort();
        merged.dedup();
        if merged.len() > MAX_EVIDENCE_PER_CONCEPT {
            return Err(PathError::InvalidEvidence {
                concept: need.concept.clone(),
            });
        }
    }

    let targets: Vec<&str> = evidenced.keys().copied().collect();
    let order = catalog.learning_order(&targets);
    let modules = order
        .order
        .into_iter()
        .map(|concept| {
            let mut prerequisites = catalog
                .get(&concept)
                .map(|c| c.prerequisites.clone())
                .unwrap_or_default();
            prerequisites.sort();
            match evidenced.get(concept.as_str()) {
                Some(evidence) => PathModule {
                    evidence: evidence.clone(),
                    role: ModuleRole::Evidenced,
                    prerequisites,
                    concept,
                },
                None => PathModule {
                    evidence: Vec::new(),
                    role: ModuleRole::Prerequisite,
                    prerequisites,
                    concept,
                },
            }
        })
        .collect();

    Ok(FeaturePath {
        feature_id: feature_id.to_owned(),
        catalog_version: catalog.version(),
        modules,
    })
}
