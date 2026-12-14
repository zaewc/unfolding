//! #301 결과 확인 override. 사용자의 판정은 후보의 프로젝트 안정 ID에 붙는 annotation이라
//! 이름이나 snapshot이 바뀌어도 새 snapshot에 다시 적용된다. 코드 사실(분석 이름·근거 수준)은
//! 바꾸지 않는다. 기록은 추가만 하고 순서대로 접어 최신 판정을 계산한다.
//!
//! 규칙은 웹의 `entities/analysis-review/model/review.ts`(#299)와 같다. 서버가 쓰기 전에
//! [`validate`]로 같은 검사를 하고, 읽을 때 [`apply`]로 화면 항목과 orphaned를 만든다.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

/// 이름 수정의 최대 글자 수. 사용자 입력이라 길이를 제한한다.
pub const MAX_NAME_CHARS: usize = 120;
/// "잘못됨" 메모의 최대 글자 수.
pub const MAX_NOTE_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateKind {
    Feature,
    Technology,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLevel {
    Direct,
    Partial,
    Insufficient,
}

/// 게시된 snapshot의 기능·기술 후보.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// 프로젝트 안 안정 ID. snapshot이 바뀌어도 같은 대상이면 같다.
    pub id: String,
    pub kind: CandidateKind,
    pub name: String,
    pub evidence: EvidenceLevel,
    pub references: u32,
}

/// 사용자 판정. `Rename`은 따로 쌓이고 나머지는 서로를 대체한다(최신 우선).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Decision {
    Rename {
        name: String,
    },
    Accept,
    Merge {
        #[serde(rename = "intoId")]
        into: String,
    },
    Hide,
    Wrong {
        note: String,
    },
    Restore,
}

/// JSON 필드 이름은 웹 모델(`targetId`·`seenName`·`intoId`)과 같다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Override {
    #[serde(rename = "targetId")]
    pub target: String,
    /// 판정할 때 본 분석 이름. 재분석에서 이름이 바뀌면 다시 확인을 요청한다.
    pub seen_name: String,
    pub decision: Decision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Track {
    Name,
    State,
}

impl Override {
    fn track(&self) -> (&str, Track) {
        let track = match self.decision {
            Decision::Rename { .. } => Track::Name,
            _ => Track::State,
        };
        (&self.target, track)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Candidate,
    Accepted,
    Hidden,
    Wrong,
}

/// 재분석 뒤 사용자가 다시 볼 이유. 문구는 화면이 만든다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Recheck {
    /// 판정 뒤 분석 이름이 바뀌었다. 내 수정은 유지한다.
    Renamed {
        seen: String,
        now: String,
    },
    /// 이 항목으로 병합한 후보의 이름이 바뀌었다.
    MergedRenamed {
        seen: String,
        now: String,
    },
    /// 재분석 뒤 병합 대상을 찾지 못했다.
    MergeTargetLost,
    MergeCycle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewItem {
    pub id: String,
    pub kind: CandidateKind,
    pub display_name: String,
    pub analysis_name: String,
    pub evidence: EvidenceLevel,
    pub references: u32,
    pub status: Status,
    pub renamed: bool,
    /// 병합된 후보. 병합할 때 본 이름이다.
    pub merged_from: Vec<String>,
    pub notes: Vec<String>,
    pub recheck: Vec<Recheck>,
    /// 사용자가 수용했고 코드 근거가 있는 항목만 학습 경로 입력이 된다.
    pub usable_for_path: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewResult {
    pub items: Vec<ReviewItem>,
    /// 이 snapshot에 맞지 않는 override. 지우지 않고 돌려준다.
    pub orphaned: Vec<Override>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrideError {
    EmptyText,
    TextTooLong,
    UnknownTarget,
    MergeSelf,
    MergeKind,
    MergeCycle,
    MergeIntoExcluded,
}

struct Decisions<'a> {
    latest: HashMap<(&'a str, Track), &'a Override>,
    /// 병합된 후보 → 병합 대상.
    merges: BTreeMap<&'a str, &'a str>,
    /// 같은 병합을 최신 판정이 처음 기록된 순서로. 웹의 `Map` 순서와 같다.
    merge_order: Vec<(&'a str, &'a str)>,
    orphaned: Vec<&'a Override>,
    /// 병합 대상을 잃고 아직 새 판정이 없는 후보.
    unresolved: BTreeSet<&'a str>,
}

fn decisions<'a>(
    by_id: &HashMap<&str, &Candidate>,
    overrides: impl IntoIterator<Item = &'a Override>,
) -> Decisions<'a> {
    let mut latest = HashMap::new();
    // 웹의 `Map`처럼 키가 처음 들어간 순서를 지키고, 지웠다 다시 넣으면 뒤로 보낸다.
    let mut order = Vec::new();
    let mut orphaned = Vec::new();
    let mut unresolved = BTreeSet::new();
    for o in overrides {
        let target = by_id.get(o.target.as_str());
        let into = match &o.decision {
            Decision::Merge { into } => by_id.get(into.as_str()),
            _ => target,
        };
        // 대상이 없거나 재분석으로 병합 종류가 달라진 판정은 사용자를 기다린다.
        let fits = matches!((target, into), (Some(t), Some(i)) if t.kind == i.kind);
        if !fits {
            orphaned.push(o);
            // orphaned 병합도 앞선 판정을 대체했으므로 되살리지 않는다.
            if target.is_some() {
                latest.remove(&o.track());
                order.retain(|key| *key != o.track());
                unresolved.insert(o.target.as_str());
            }
            continue;
        }
        if latest.insert(o.track(), o).is_none() {
            order.push(o.track());
        }
        // 병합을 정리하는 것은 새 상태 판정이다. 이름 수정은 아니다.
        if !matches!(o.decision, Decision::Rename { .. }) {
            unresolved.remove(o.target.as_str());
        }
    }
    let merge_order: Vec<(&str, &str)> = order
        .iter()
        .map(|key| latest[key])
        .filter_map(|o| match &o.decision {
            Decision::Merge { into } => Some((o.target.as_str(), into.as_str())),
            _ => None,
        })
        .collect();
    Decisions {
        latest,
        merges: merge_order.iter().copied().collect(),
        merge_order,
        orphaned,
        unresolved,
    }
}

/// 병합을 따라 남는 후보를 찾는다. 순환이면 `None`이다.
fn resolve<'a>(id: &'a str, merges: &BTreeMap<&'a str, &'a str>) -> Option<&'a str> {
    let mut seen = BTreeSet::new();
    let mut current = id;
    while let Some(&next) = merges.get(current) {
        if !seen.insert(current) {
            return None;
        }
        current = next;
    }
    Some(current)
}

fn index(candidates: &[Candidate]) -> HashMap<&str, &Candidate> {
    candidates.iter().map(|c| (c.id.as_str(), c)).collect()
}

/// snapshot 후보에 override를 순서대로 적용한다.
pub fn apply(candidates: &[Candidate], overrides: &[Override]) -> ReviewResult {
    let by_id = index(candidates);
    let d = decisions(&by_id, overrides);

    let mut folded: HashMap<&str, (Vec<String>, Vec<Recheck>)> = HashMap::new();
    for &(id, into) in &d.merge_order {
        let root = resolve(id, &d.merges);
        let merge = d.latest.get(&(id, Track::State));
        let source = by_id.get(id);
        let (Some(root), Some(merge), Some(source)) = (root, merge, source) else {
            continue;
        };
        if !by_id.contains_key(into) {
            continue;
        }
        let entry = folded.entry(root).or_default();
        entry.0.push(merge.seen_name.clone());
        if merge.seen_name != source.name {
            entry.1.push(Recheck::MergedRenamed {
                seen: merge.seen_name.clone(),
                now: source.name.clone(),
            });
        }
    }

    let mut items = Vec::new();
    for candidate in candidates {
        let id = candidate.id.as_str();
        let root = if d.merges.contains_key(id) {
            resolve(id, &d.merges)
        } else {
            Some(id)
        };
        if root.is_some_and(|root| root != id) {
            continue;
        }
        let rename = d.latest.get(&(id, Track::Name)).copied();
        let state = d.latest.get(&(id, Track::State)).copied();
        let mut recheck = Vec::new();
        for o in [rename, state].into_iter().flatten() {
            if o.seen_name != candidate.name {
                recheck.push(Recheck::Renamed {
                    seen: o.seen_name.clone(),
                    now: candidate.name.clone(),
                });
            }
        }
        let (merged_from, merged_recheck) = folded.remove(id).unwrap_or_default();
        recheck.extend(merged_recheck);
        if d.unresolved.contains(id) {
            recheck.push(Recheck::MergeTargetLost);
        }
        if root.is_none() {
            recheck.push(Recheck::MergeCycle);
        }
        let mut seen = BTreeSet::new();
        recheck.retain(|r| seen.insert(r.clone()));

        let (status, notes) = match state.map(|o| &o.decision) {
            Some(Decision::Accept) => (Status::Accepted, vec![]),
            Some(Decision::Hide) => (Status::Hidden, vec![]),
            Some(Decision::Wrong { note }) => (Status::Wrong, vec![note.clone()]),
            _ => (Status::Candidate, vec![]),
        };
        let renamed_to = rename.and_then(|o| match &o.decision {
            Decision::Rename { name } => Some(name),
            _ => None,
        });
        items.push(ReviewItem {
            id: candidate.id.clone(),
            kind: candidate.kind,
            display_name: renamed_to.unwrap_or(&candidate.name).clone(),
            analysis_name: candidate.name.clone(),
            evidence: candidate.evidence,
            references: candidate.references,
            status,
            renamed: renamed_to.is_some_and(|name| *name != candidate.name),
            merged_from,
            notes,
            recheck,
            usable_for_path: status == Status::Accepted
                && candidate.evidence != EvidenceLevel::Insufficient
                && root.is_some(),
        });
    }
    let orphaned = d.orphaned.into_iter().cloned().collect();
    ReviewResult { items, orphaned }
}

fn check_text(text: &str, max: usize) -> Result<(), OverrideError> {
    let length = text.trim().chars().count();
    match length {
        0 => Err(OverrideError::EmptyText),
        n if n > max => Err(OverrideError::TextTooLong),
        _ => Ok(()),
    }
}

/// 쓰기 전에 `next`를 검사한다. `existing`은 이 프로젝트의 기존 override(기록 순서)다.
pub fn validate(
    candidates: &[Candidate],
    existing: &[Override],
    next: &Override,
) -> Result<(), OverrideError> {
    let by_id = index(candidates);
    let target = by_id
        .get(next.target.as_str())
        .ok_or(OverrideError::UnknownTarget)?;
    let into = match &next.decision {
        Decision::Rename { name } => return check_text(name, MAX_NAME_CHARS),
        Decision::Wrong { note } => return check_text(note, MAX_NOTE_CHARS),
        Decision::Merge { into } => into,
        _ => return Ok(()),
    };
    let into = by_id
        .get(into.as_str())
        .ok_or(OverrideError::UnknownTarget)?;
    if into.id == target.id {
        return Err(OverrideError::MergeSelf);
    }
    if into.kind != target.kind {
        return Err(OverrideError::MergeKind);
    }
    let d = decisions(&by_id, existing.iter().chain([next]));
    let Some(survivor) = resolve(&next.target, &d.merges) else {
        return Err(OverrideError::MergeCycle);
    };
    let state = d.latest.get(&(survivor, Track::State)).copied();
    match state.map(|o| &o.decision) {
        Some(Decision::Hide | Decision::Wrong { .. }) => Err(OverrideError::MergeIntoExcluded),
        _ => Ok(()),
    }
}
