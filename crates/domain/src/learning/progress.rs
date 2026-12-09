//! #50 경로 간 진척 공유와 이동.
//!
//! 진척은 경로가 아니라 개념(모듈) 키에 붙는다. 그래서 기능 경로에서 완료한 개념은
//! 같은 개념을 가진 기술 경로에도 그대로 완료로 보인다(domain-model.md 불변 조건 4).
//! 서로 다른 프로젝트의 진척은 섞지 않는다. 호출자가 프로젝트 하나의 완료 집합만 넘긴다.
//! 완료 집합은 #57 `LessonProgress`에서 [`completed_concepts`]로 만든다.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::mastery::LessonProgress;
use super::path::{FeaturePath, PathModule, TechnologyPath};

/// 경로 하나의 진척 요약.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PathProgress {
    pub completed: usize,
    pub total: usize,
    /// 아직 완료하지 않았고 선수 개념을 모두 완료한 첫 모듈. 모두 완료하면 None.
    pub next: Option<String>,
}

/// 개념 키별 진행 상태에서 완료한 개념을 고른다. 완료는 한 번이라도 어떤 레슨 버전을
/// 검증한 것이다. 새 버전으로 옮겨 다시 Learning이 되어도 완료를 지우지 않고, 재검증 필요는
/// `LessonProgress::needs_reverification`이 따로 알린다(domain-model.md 불변 조건 5).
pub fn completed_concepts(progress: &BTreeMap<String, LessonProgress>) -> BTreeSet<String> {
    progress
        .iter()
        .filter(|(_, p)| p.last_verified().is_some())
        .map(|(concept, _)| concept.clone())
        .collect()
}

pub fn path_progress(modules: &[PathModule], completed: &BTreeSet<String>) -> PathProgress {
    let done = modules
        .iter()
        .filter(|m| completed.contains(&m.concept))
        .count();
    let next = modules
        .iter()
        .find(|m| {
            !completed.contains(&m.concept) && m.prerequisites.iter().all(|p| completed.contains(p))
        })
        .map(|m| m.concept.clone());
    PathProgress {
        completed: done,
        total: modules.len(),
        next,
    }
}

/// 한 모듈에서 이동할 수 있는 다른 경로들.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModuleLinks {
    pub concept: String,
    /// 이 개념을 포함한 기능 경로의 기능 ID(정렬).
    pub features: Vec<String>,
    /// 이 개념을 포함한 기술 경로의 기술 키(정렬).
    pub technologies: Vec<String>,
}

pub fn module_links(
    concept: &str,
    features: &[FeaturePath],
    technologies: &[TechnologyPath],
) -> ModuleLinks {
    let mut feature_ids: Vec<String> = features
        .iter()
        .filter(|p| contains(&p.modules, concept))
        .map(|p| p.feature_id.clone())
        .collect();
    feature_ids.sort();
    feature_ids.dedup();
    let mut technology_keys: Vec<String> = technologies
        .iter()
        .filter(|p| contains(&p.modules, concept))
        .map(|p| p.technology.clone())
        .collect();
    technology_keys.sort();
    technology_keys.dedup();
    ModuleLinks {
        concept: concept.to_owned(),
        features: feature_ids,
        technologies: technology_keys,
    }
}

fn contains(modules: &[PathModule], concept: &str) -> bool {
    modules.iter().any(|m| m.concept == concept)
}
