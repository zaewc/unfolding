//! #48 개념 카탈로그와 선수 관계 그래프 (concept-catalog-v1).
//!
//! 순수 함수만 둔다. 개념은 안정 `concept_id`와 `catalog_version`으로 식별하고
//! 이름 문자열이나 AI 유사도로 병합하지 않는다(docs/architecture/developer-knowledge-graph.md).
//! 선수 관계는 순환을 거부한다(docs/architecture/domain-model.md 불변 조건 4).
//! 다른 기술의 개념도 선수로 참조할 수 있어 같은 개념은 한 노드로 공유된다.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

const MAX_ID_LEN: usize = 64;
const MAX_TITLE_LEN: usize = 120;

/// 카탈로그 항목의 출처. AI 제안은 검토 전까지 카탈로그에 들어가지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Curated,
    /// 사람이 검토해 수용한 AI 제안.
    AiAccepted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concept {
    pub id: String,
    /// 정규화된 기술 키(예: `react`). 개념의 소유 기술이며 다른 기술 경로에서도 공유된다.
    pub technology: String,
    pub title: String,
    #[serde(default)]
    pub prerequisites: Vec<String>,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    InvalidId(String),
    InvalidTechnology {
        concept: String,
    },
    InvalidTitle {
        concept: String,
    },
    DuplicateId(String),
    /// 같은 기술 안에서 제목이 겹친다. 자동 병합하지 않고 큐레이션 입력 오류로 돌려준다.
    DuplicateTitle {
        technology: String,
        title: String,
    },
    UnknownPrerequisite {
        concept: String,
        prerequisite: String,
    },
    SelfPrerequisite(String),
    /// 순환 경로. 첫 원소와 마지막 원소가 같다.
    Cycle(Vec<String>),
    /// 내장 seed JSON을 읽지 못했다.
    InvalidSeed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    version: u32,
    concepts: BTreeMap<String, Concept>,
}

fn key_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.'
}

fn valid_key(value: &str) -> bool {
    value.len() <= MAX_ID_LEN
        && value.bytes().all(key_byte)
        && value.starts_with(|c: char| c.is_ascii_lowercase())
}

fn normalized_title(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

impl Catalog {
    /// 카탈로그를 검증해 만든다. 오류가 하나라도 있으면 카탈로그를 만들지 않는다.
    pub fn build(version: u32, concepts: Vec<Concept>) -> Result<Self, CatalogError> {
        let mut by_id = BTreeMap::new();
        let mut titles = BTreeSet::new();
        for concept in concepts {
            if !valid_key(&concept.id) {
                return Err(CatalogError::InvalidId(concept.id));
            }
            if !valid_key(&concept.technology) {
                return Err(CatalogError::InvalidTechnology {
                    concept: concept.id,
                });
            }
            let title = concept.title.trim();
            if title.is_empty() || title.chars().count() > MAX_TITLE_LEN {
                return Err(CatalogError::InvalidTitle {
                    concept: concept.id,
                });
            }
            if by_id.contains_key(&concept.id) {
                return Err(CatalogError::DuplicateId(concept.id));
            }
            if !titles.insert((concept.technology.clone(), normalized_title(title))) {
                return Err(CatalogError::DuplicateTitle {
                    technology: concept.technology,
                    title: title.to_owned(),
                });
            }
            by_id.insert(concept.id.clone(), concept);
        }
        for concept in by_id.values() {
            for prerequisite in &concept.prerequisites {
                if prerequisite == &concept.id {
                    return Err(CatalogError::SelfPrerequisite(concept.id.clone()));
                }
                if !by_id.contains_key(prerequisite) {
                    return Err(CatalogError::UnknownPrerequisite {
                        concept: concept.id.clone(),
                        prerequisite: prerequisite.clone(),
                    });
                }
            }
        }
        if let Some(cycle) = find_cycle(&by_id) {
            return Err(CatalogError::Cycle(cycle));
        }
        Ok(Self {
            version,
            concepts: by_id,
        })
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn get(&self, id: &str) -> Option<&Concept> {
        self.concepts.get(id)
    }

    pub fn concepts(&self) -> impl Iterator<Item = &Concept> {
        self.concepts.values()
    }

    /// `targets`를 배우기 전에 필요한 개념을 선수 먼저 순서로 돌려준다(대상 포함).
    ///
    /// 여러 대상이 같은 선수를 공유해도 한 번만 넣는다. 순서는 결정적이다.
    /// 카탈로그에 없는 대상은 결과에서 빼고 `missing`으로 돌려준다.
    pub fn learning_order(&self, targets: &[&str]) -> LearningOrder {
        let mut order = Vec::new();
        let mut seen = BTreeSet::new();
        let mut missing = Vec::new();
        for target in targets {
            if self.concepts.contains_key(*target) {
                self.visit(target, &mut seen, &mut order);
            } else if !missing.iter().any(|m| m == target) {
                missing.push((*target).to_owned());
            }
        }
        LearningOrder { order, missing }
    }

    fn visit(&self, id: &str, seen: &mut BTreeSet<String>, order: &mut Vec<String>) {
        if !seen.insert(id.to_owned()) {
            return;
        }
        if let Some(concept) = self.concepts.get(id) {
            let mut prerequisites = concept.prerequisites.clone();
            prerequisites.sort();
            for prerequisite in &prerequisites {
                self.visit(prerequisite, seen, order);
            }
        }
        order.push(id.to_owned());
    }

    /// AI 보조 확장: 제안을 검토 후보로 검증한다. 카탈로그는 바꾸지 않는다.
    ///
    /// 제안은 새 개념만 추가할 수 있다. 기존 개념의 덮어쓰기나 이름 기반 병합은 거부한다.
    pub fn check_proposal(&self, proposal: &[Concept]) -> Result<(), CatalogError> {
        self.extended(proposal).map(|_| ())
    }

    /// 검토자가 수용한 제안을 더해 다음 버전 카탈로그를 만든다.
    pub fn accept_proposal(&self, proposal: &[Concept]) -> Result<Self, CatalogError> {
        self.extended(proposal)
    }

    fn extended(&self, proposal: &[Concept]) -> Result<Self, CatalogError> {
        let mut concepts: Vec<Concept> = self.concepts.values().cloned().collect();
        for concept in proposal {
            concepts.push(Concept {
                source: Source::AiAccepted,
                ..concept.clone()
            });
        }
        Self::build(self.version.saturating_add(1), concepts)
    }
}

/// 초기 큐레이션 카탈로그. 내용은 [제안]이며 검토로 바뀔 수 있다.
pub fn seed() -> Result<Catalog, CatalogError> {
    #[derive(Deserialize)]
    struct Seed {
        version: u32,
        concepts: Vec<Concept>,
    }
    let Ok(seed) = serde_json::from_str::<Seed>(SEED_JSON) else {
        return Err(CatalogError::InvalidSeed);
    };
    Catalog::build(seed.version, seed.concepts)
}

const SEED_JSON: &str = include_str!("seed/concepts-v1.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearningOrder {
    pub order: Vec<String>,
    pub missing: Vec<String>,
}

/// 결정적 DFS로 순환을 찾는다. 찾으면 순환 경로를 돌려준다.
fn find_cycle(concepts: &BTreeMap<String, Concept>) -> Option<Vec<String>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mark {
        Visiting,
        Done,
    }
    fn walk<'a>(
        id: &'a str,
        concepts: &'a BTreeMap<String, Concept>,
        marks: &mut BTreeMap<&'a str, Mark>,
        stack: &mut Vec<&'a str>,
    ) -> Option<Vec<String>> {
        match marks.get(id) {
            Some(Mark::Done) => return None,
            Some(Mark::Visiting) => {
                let start = stack.iter().position(|s| *s == id).unwrap_or(0);
                let mut cycle: Vec<String> =
                    stack[start..].iter().map(|s| (*s).to_owned()).collect();
                cycle.push(id.to_owned());
                return Some(cycle);
            }
            None => {}
        }
        marks.insert(id, Mark::Visiting);
        stack.push(id);
        if let Some(concept) = concepts.get(id) {
            let mut prerequisites: Vec<&str> =
                concept.prerequisites.iter().map(String::as_str).collect();
            prerequisites.sort_unstable();
            for prerequisite in prerequisites {
                if let Some(cycle) = walk(prerequisite, concepts, marks, stack) {
                    return Some(cycle);
                }
            }
        }
        stack.pop();
        marks.insert(id, Mark::Done);
        None
    }

    let mut marks = BTreeMap::new();
    for id in concepts.keys() {
        let mut stack = Vec::new();
        if let Some(cycle) = walk(id, concepts, &mut marks, &mut stack) {
            return Some(cycle);
        }
    }
    None
}
