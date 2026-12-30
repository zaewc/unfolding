//! #500 PR A. #43이 검증한 기능(`Feature`)과 #44가 검증한 기술(`Claim`)을 게시 snapshot에 저장할
//! 후보로 바꾸고, 프로젝트 안에서 안정적인 ID를 붙인다.
//!
//! 순수 함수다. AI를 부르지 않고 저장소를 읽지 않는다. 새 ID 발급은 호출자가 넘기는 `mint`가 맡는다.
//! 형식과 ID 규칙은 wook10이 #113에서 답하고 zaewc가 승인했다(2026-12-09·10).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::interpretation::feature::{Feature, Reference};
use super::interpretation::technology::Claim;
use super::review::{Candidate, CandidateKind, EvidenceLevel};

/// `analysis_candidates.name` 길이 제한(글자 수). 넘으면 저장할 수 없다.
pub const MAX_NAME_CHARS: usize = 512;
/// `analysis_candidates.detail` 크기 제한(바이트). 넘으면 저장할 수 없다.
pub const MAX_DETAIL_BYTES: usize = 65_536;

/// 저장할 후보 하나. `analysis_candidates` 행과 같은 모양이다.
#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: String,
    pub kind: CandidateKind,
    pub name: String,
    pub evidence: EvidenceLevel,
    /// 남은 근거 수.
    pub references: u32,
    /// 근거 참조(`path`, `blob_sha`, 줄 범위)와, 기능은 흐름, 기술은 사용 방식 글.
    /// 코드 원문과 `symbol`은 담지 않는다.
    pub detail: Value,
    /// 이 후보가 된 입력의 index: 기능은 `features`, 기술은 `technologies` 안의 위치다. 이름이
    /// 같은 후보가 둘이어도 입력과 섞이지 않게 잇는 데 쓴다(#402). 저장하지 않는다.
    pub source: usize,
}

/// 이름과 `detail`은 모델이 저장소에서 만든 글이라 출력하지 않는다.
impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Draft")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("evidence", &self.evidence)
            .field("references", &self.references)
            .field("source", &self.source)
            .finish()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Built {
    /// 기능, 기술 순서이고 각각 입력 순서를 지킨다.
    pub drafts: Vec<Draft>,
    /// 이름이 너무 길거나 `detail`이 한도를 넘어 저장하지 않은 후보 수. 조용히 자르지 않는다.
    pub excluded: usize,
}

/// 후보를 만들고 ID를 붙인다. `previous`는 현재 게시 snapshot의 후보다(없으면 비어 있다).
///
/// ID 규칙: 같은 종류에서 정규화한 이름이 이전 후보와 **정확히 하나** 맞으면 그 ID를 다시 쓰고,
/// 아니면 `mint(kind)`로 새로 받는다. 정규화한 이름이 비었거나, 이번 snapshot 안에서 같은 종류의
/// 다른 후보와 겹치거나, 이전 후보 둘 이상과 맞으면 다시 쓰지 않는다. 모델이 이름을 바꾸면 새 ID가
/// 되는 것은 받아들인 한계다.
pub fn build(
    features: &[Feature],
    technologies: &[Claim],
    previous: &[Candidate],
    mut mint: impl FnMut(CandidateKind) -> String,
) -> Built {
    let mut excluded = 0;
    let mut items = Vec::new();
    for (source, feature) in features.iter().enumerate() {
        let detail = json!({
            "evidence": feature.evidence.iter().map(reference).collect::<Vec<_>>(),
            // snapshot에 없어 버린 참조 수. 개수라 코드 내용이 아니다.
            "dropped": feature.dropped,
            "flow": feature.flow.iter().map(|step| step.as_ref().map(|s| json!({
                "step": s.step,
                "evidence": s.evidence.iter().map(reference).collect::<Vec<_>>(),
            }))).collect::<Vec<_>>(),
        });
        items.push(Item {
            kind: CandidateKind::Feature,
            name: &feature.name,
            evidence: feature.level,
            references: feature.evidence.len(),
            detail,
            source,
        });
    }
    for (source, claim) in technologies.iter().enumerate() {
        let detail = json!({
            "evidence": claim.evidence.iter().map(reference).collect::<Vec<_>>(),
            "usage": claim.text,
        });
        items.push(Item {
            kind: CandidateKind::Technology,
            name: &claim.name,
            evidence: claim.level,
            references: claim.evidence.len(),
            detail,
            source,
        });
    }
    items.retain(|item| {
        let fits = item.name.chars().count() <= MAX_NAME_CHARS && detail_fits(&item.detail);
        if !fits {
            excluded += 1;
        }
        fits
    });

    let mut now: BTreeMap<(u8, String), usize> = BTreeMap::new();
    for item in &items {
        *now.entry((tag(item.kind), key(item.name))).or_default() += 1;
    }
    let mut before: BTreeMap<(u8, String), Vec<&str>> = BTreeMap::new();
    for old in previous {
        before
            .entry((tag(old.kind), key(&old.name)))
            .or_default()
            .push(&old.id);
    }

    let drafts = items
        .into_iter()
        .map(|item| {
            let k = (tag(item.kind), key(item.name));
            let reuse = if k.1.is_empty() || now.get(&k) != Some(&1) {
                None
            } else {
                match before.get(&k).map(Vec::as_slice) {
                    Some([only]) => Some((*only).to_owned()),
                    _ => None,
                }
            };
            Draft {
                id: reuse.unwrap_or_else(|| mint(item.kind)),
                kind: item.kind,
                name: item.name.to_owned(),
                evidence: item.evidence,
                references: u32::try_from(item.references).unwrap_or(u32::MAX),
                detail: item.detail,
                source: item.source,
            }
        })
        .collect();
    Built { drafts, excluded }
}

struct Item<'a> {
    kind: CandidateKind,
    name: &'a str,
    evidence: EvidenceLevel,
    references: usize,
    detail: Value,
    source: usize,
}

fn tag(kind: CandidateKind) -> u8 {
    match kind {
        CandidateKind::Feature => 0,
        CandidateKind::Technology => 1,
    }
}

/// ID 재사용용 정규화: 유니코드 영숫자만 남기고 소문자로. #44의 `key()`는 ASCII만 남겨 한글 이름이
/// 빈 문자열이 되므로 쓰지 않는다.
fn key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn reference(found: &Reference) -> Value {
    json!({
        "path": found.path,
        "blob_sha": found.blob_sha,
        "lines": [found.lines.0, found.lines.1],
        // 불리언이라 코드 내용이 아니다. `symbol`은 #101 전까지 저장하지 않는다.
        "cites_declaration": found.cites_declaration,
    })
}

/// DB는 `detail::text` 길이로 제한하는데, jsonb 텍스트는 `:`와 `,` 뒤에 공백을 하나 더한다.
/// 그래서 간결한 JSON 길이에 `:`와 `,` 개수를 더해 넉넉히 센다(문자열 안의 것도 세므로 보수적이다).
fn detail_fits(detail: &Value) -> bool {
    let text = detail.to_string();
    let spaces = text.bytes().filter(|b| matches!(b, b':' | b',')).count();
    text.len() + spaces <= MAX_DETAIL_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::interpretation::feature::FlowStep;

    fn reference(path: &str, lines: (u32, u32), symbol: Option<&str>) -> Reference {
        Reference {
            path: path.to_owned(),
            blob_sha: "b".repeat(40),
            lines,
            symbol: symbol.map(str::to_owned),
            cites_declaration: symbol.is_some(),
        }
    }

    fn feature(name: &str, flow: Vec<Option<FlowStep>>) -> Feature {
        Feature {
            name: name.to_owned(),
            level: EvidenceLevel::Direct,
            evidence: vec![reference("src/login.ts", (3, 9), Some("login"))],
            flow,
            dropped: 2,
        }
    }

    fn claim(name: &str) -> Claim {
        Claim {
            name: name.to_owned(),
            text: "HTTP server".to_owned(),
            level: EvidenceLevel::Partial,
            evidence: vec![
                reference("src/app.ts", (1, 1), None),
                reference("src/app.ts", (5, 6), None),
            ],
            dropped: 0,
        }
    }

    fn old(id: &str, kind: CandidateKind, name: &str) -> Candidate {
        Candidate {
            id: id.to_owned(),
            kind,
            name: name.to_owned(),
            evidence: EvidenceLevel::Direct,
            references: 1,
        }
    }

    /// `feature:new1`, `technology:new2`처럼 호출 순서대로 새 ID를 낸다.
    fn minter() -> impl FnMut(CandidateKind) -> String {
        let mut n = 0;
        move |kind| {
            n += 1;
            let prefix = match kind {
                CandidateKind::Feature => "feature",
                CandidateKind::Technology => "technology",
            };
            format!("{prefix}:new{n}")
        }
    }

    fn ids(built: &Built) -> Vec<&str> {
        built.drafts.iter().map(|d| d.id.as_str()).collect()
    }

    #[test]
    fn a_feature_keeps_its_flow_and_references_without_code_or_symbols() {
        let flow = vec![
            Some(FlowStep {
                step: "validate input".to_owned(),
                evidence: vec![reference("src/login.ts", (4, 5), Some("validate"))],
            }),
            None,
        ];
        let built = build(&[feature("Login", flow)], &[], &[], minter());
        let draft = &built.drafts[0];
        assert_eq!(
            (
                draft.kind,
                draft.name.as_str(),
                draft.evidence,
                draft.references
            ),
            (CandidateKind::Feature, "Login", EvidenceLevel::Direct, 1)
        );
        assert_eq!(
            draft.detail,
            json!({
                "evidence": [{"path": "src/login.ts", "blob_sha": "b".repeat(40), "lines": [3, 9], "cites_declaration": true}],
                "dropped": 2,
                "flow": [
                    {"step": "validate input", "evidence": [
                        {"path": "src/login.ts", "blob_sha": "b".repeat(40), "lines": [4, 5], "cites_declaration": true}
                    ]},
                    null
                ],
            })
        );
        // 근거가 없어 지운 단계는 null로 남고, 심볼 이름은 어디에도 없다.
        let text = draft.detail.to_string();
        assert!(!text.contains("symbol") && !text.contains("validate\""));
        assert_eq!(built.excluded, 0);
    }

    #[test]
    fn a_technology_keeps_its_usage_text_and_counts_its_references() {
        let built = build(&[], &[claim("Express")], &[], minter());
        let draft = &built.drafts[0];
        assert_eq!(
            (draft.kind, draft.evidence, draft.references),
            (CandidateKind::Technology, EvidenceLevel::Partial, 2)
        );
        assert_eq!(draft.detail["usage"], "HTTP server");
        assert_eq!(draft.detail["evidence"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn features_come_before_technologies_each_in_input_order() {
        let built = build(
            &[feature("B", vec![]), feature("A", vec![])],
            &[claim("Z"), claim("Y")],
            &[],
            minter(),
        );
        let names: Vec<_> = built.drafts.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["B", "A", "Z", "Y"]);
        assert_eq!(
            ids(&built),
            [
                "feature:new1",
                "feature:new2",
                "technology:new3",
                "technology:new4"
            ]
        );
    }

    #[test]
    fn the_same_name_in_a_new_spelling_keeps_the_previous_id() {
        let previous = [old("feature:abc", CandidateKind::Feature, "User Login")];
        let built = build(&[feature("user-login", vec![])], &[], &previous, minter());
        assert_eq!(ids(&built), ["feature:abc"]);
        // 순서가 달라져도 같은 이름은 같은 ID를 받는다.
        let two = build(
            &[feature("Other", vec![]), feature("USER LOGIN", vec![])],
            &[],
            &previous,
            minter(),
        );
        assert_eq!(ids(&two), ["feature:new1", "feature:abc"]);
    }

    #[test]
    fn a_different_kind_or_name_gets_a_new_id() {
        let previous = [old("technology:t1", CandidateKind::Technology, "Login")];
        let built = build(&[feature("Login", vec![])], &[], &previous, minter());
        assert_eq!(ids(&built), ["feature:new1"]);
        let renamed = build(
            &[feature("Sign in", vec![])],
            &[],
            &[old("feature:abc", CandidateKind::Feature, "Login")],
            minter(),
        );
        assert_eq!(ids(&renamed), ["feature:new1"]);
    }

    #[test]
    fn an_ambiguous_match_does_not_reuse_an_id() {
        // 이전 snapshot에서 정규화 이름이 같은 후보가 둘이면 어느 쪽인지 알 수 없다.
        let previous = [
            old("feature:a", CandidateKind::Feature, "Login"),
            old("feature:b", CandidateKind::Feature, "login!"),
        ];
        let built = build(&[feature("Login", vec![])], &[], &previous, minter());
        assert_eq!(ids(&built), ["feature:new1"]);
        // 이번 snapshot 안에서 겹치면 둘 다 새 ID를 받는다.
        let single = [old("feature:a", CandidateKind::Feature, "Login")];
        let clash = build(
            &[feature("Login", vec![]), feature("login", vec![])],
            &[],
            &single,
            minter(),
        );
        assert_eq!(ids(&clash), ["feature:new1", "feature:new2"]);
    }

    #[test]
    fn non_ascii_names_are_compared_and_empty_keys_never_match() {
        let previous = [
            old("feature:ko", CandidateKind::Feature, "로그인"),
            old("feature:sym", CandidateKind::Feature, "---"),
        ];
        let built = build(
            &[
                feature("로그인 ", vec![]),
                feature("회원가입", vec![]),
                feature("---", vec![]),
            ],
            &[],
            &previous,
            minter(),
        );
        // 한글 이름은 같은 이름끼리만 맞고, 영숫자가 없어 key가 빈 이름은 다시 쓰지 않는다.
        assert_eq!(ids(&built), ["feature:ko", "feature:new1", "feature:new2"]);
    }

    #[test]
    fn candidates_that_cannot_be_stored_are_counted_not_cut() {
        let huge = vec![Some(FlowStep {
            step: "x".repeat(MAX_DETAIL_BYTES),
            evidence: vec![reference("a.ts", (1, 1), None)],
        })];
        let long_name = "n".repeat(MAX_NAME_CHARS + 1);
        let built = build(
            &[
                feature("Fits", vec![]),
                feature("Huge", huge),
                feature(&long_name, vec![]),
            ],
            &[claim(&long_name), claim("Express")],
            &[],
            minter(),
        );
        assert_eq!(built.excluded, 3);
        let names: Vec<_> = built.drafts.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Fits", "Express"]);
        // 제외된 후보는 ID를 소비하지 않는다.
        assert_eq!(ids(&built), ["feature:new1", "technology:new2"]);
        // 남은 후보는 제외된 것을 건너뛰어도 자기 입력 위치를 가리킨다.
        let sources: Vec<_> = built.drafts.iter().map(|d| d.source).collect();
        assert_eq!(sources, [0, 1]);
    }
}
