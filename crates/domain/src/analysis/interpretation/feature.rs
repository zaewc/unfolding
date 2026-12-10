//! #43 기능 후보의 근거 검증. 모델이 낸 참조를 snapshot에서 모델에 보낸 범위와
//! 대조해, 없는 참조는 버리고 근거가 남지 않은 후보는 제거한다.
//!
//! 참조의 실재와, 심볼 표(#37)에 있는 선언을 가리키는지만 확인한다.
//! 그 줄이 주장을 뒷받침하는지는 판단하지 않는다.

use std::fmt;

use serde::Deserialize;

use crate::ai::output::line_range;
use crate::analysis::extraction::graph::ModuleGraph;
use crate::analysis::review::EvidenceLevel;

/// 모델에 실제로 보낸 마스킹 발췌. 한 snapshot의 온전한 줄들이어야 한다.
pub struct Excerpt<'a> {
    pub path: &'a str,
    pub blob_sha: &'a str,
    /// `content` 첫 줄의 파일 내 줄 번호(1부터).
    pub first_line: u32,
    pub content: &'a str,
}

/// 모델이 낸 검증 전 후보.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub name: String,
    /// `경로:줄` 또는 `경로:시작-끝`, 뒤에 `#식별자`를 붙일 수 있다.
    pub evidence: Vec<String>,
    /// 실행·데이터 흐름의 단계. 순서가 의미를 가진다.
    #[serde(default)]
    pub flow: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub step: String,
    pub evidence: Vec<String>,
}

/// 근거가 확인된 흐름 단계. 단계 사이의 호출 관계는 확인하지 않는다.
#[derive(Clone, PartialEq, Eq)]
pub struct FlowStep {
    pub step: String,
    /// 비어 있지 않다.
    pub evidence: Vec<Reference>,
}

/// snapshot에 존재가 확인된 참조.
#[derive(Clone, PartialEq, Eq)]
pub struct Reference {
    pub path: String,
    pub blob_sha: String,
    /// 양끝을 포함하는 줄 범위.
    pub lines: (u32, u32),
    pub symbol: Option<String>,
    /// `symbol`이 그 파일 심볼 표의 이름이고 선언 줄이 범위 안에 있다.
    pub cites_declaration: bool,
}

/// `symbol`은 저장소 코드의 글자라 출력하지 않는다.
impl fmt::Debug for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reference")
            .field("path", &self.path)
            .field("blob_sha", &self.blob_sha)
            .field("lines", &self.lines)
            .field("has_symbol", &self.symbol.is_some())
            .field("cites_declaration", &self.cites_declaration)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Feature {
    pub name: String,
    /// `Direct`는 남은 근거가 모두 심볼 표의 선언을 가리킬 때만 준다. 호출 관계는 확인하지 않는다.
    pub level: EvidenceLevel,
    /// 비어 있지 않다.
    pub evidence: Vec<Reference>,
    /// `None`은 근거가 없어 지운 단계다. 앞뒤를 이어진 흐름으로 보이면 안 된다.
    pub flow: Vec<Option<FlowStep>>,
    /// 흐름을 포함해 snapshot에 없어 버린 참조 수.
    pub dropped: usize,
}

/// 이름과 흐름 설명은 모델이 저장소에서 만든 글이라 출력하지 않는다.
impl fmt::Debug for Feature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Feature")
            .field("level", &self.level)
            .field("evidence_count", &self.evidence.len())
            .field("flow_steps", &self.flow.len())
            .field("dropped", &self.dropped)
            .finish()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Verified {
    pub features: Vec<Feature>,
    /// 이름이 비었거나 남은 근거가 없어 제거한 후보 수.
    pub removed: usize,
}

pub fn verify(
    candidates: Vec<Candidate>,
    excerpts: &[Excerpt<'_>],
    graph: &ModuleGraph,
) -> Verified {
    let mut verified = Verified::default();
    for candidate in candidates {
        let mut dropped = 0;
        let mut check = |references: &[String]| {
            let found: Vec<_> = references
                .iter()
                .filter_map(|reference| resolve(reference, excerpts, graph))
                .collect();
            dropped += references.len() - found.len();
            found
        };
        let evidence = check(&candidate.evidence);
        if candidate.name.trim().is_empty() || evidence.is_empty() {
            verified.removed += 1;
            continue;
        }
        let level = if evidence
            .iter()
            .all(|found| is_declaration_only(&found.path) || is_repository_automation(&found.path))
        {
            EvidenceLevel::Insufficient
        } else if evidence.iter().all(|found| found.cites_declaration) {
            EvidenceLevel::Direct
        } else {
            EvidenceLevel::Partial
        };
        let flow = candidate
            .flow
            .into_iter()
            .map(|step| {
                let evidence = check(&step.evidence);
                (!step.step.trim().is_empty() && !evidence.is_empty()).then_some(FlowStep {
                    step: step.step,
                    evidence,
                })
            })
            .collect();
        verified.features.push(Feature {
            name: candidate.name,
            level,
            evidence,
            flow,
            dropped,
        });
    }
    verified
}

/// 경로는 정확히 같아야 하고, 범위는 발췌 하나에 모두 들어야 한다.
// shortcut: 이어지는 두 청크에 걸친 참조는 버린다. 실제로 잃는 근거가 보이면 합쳐서 본다.
// shortcut: 심볼 표를 참조마다 선형 탐색한다. 느려지면 파일별 색인을 만든다.
pub(super) fn resolve(
    reference: &str,
    excerpts: &[Excerpt<'_>],
    graph: &ModuleGraph,
) -> Option<Reference> {
    let (path, rest) = reference.split_once(':')?;
    let (range, symbol) = match rest.split_once('#') {
        Some((range, symbol)) => (range, Some(symbol)),
        None => (rest, None),
    };
    if !is_scorable_path(path)
        || is_agent_instruction(path)
        || symbol.is_some_and(|symbol| symbol.trim().is_empty())
    {
        return None;
    }
    let (start, end) = line_range(range)?;
    excerpts
        .iter()
        .filter(|excerpt| excerpt.path == path)
        .find(|excerpt| {
            let Some(skip) = start.checked_sub(excerpt.first_line) else {
                return false;
            };
            let count = (end - start) as usize + 1;
            let lines: Vec<_> = excerpt
                .content
                .lines()
                .skip(skip as usize)
                .take(count)
                .collect();
            lines.len() == count
                && symbol.is_none_or(|symbol| contains_source(&lines.join("\n"), symbol))
        })
        .map(|excerpt| Reference {
            path: path.into(),
            blob_sha: excerpt.blob_sha.into(),
            lines: (start, end),
            symbol: symbol.map(Into::into),
            cites_declaration: symbol.is_some_and(|symbol| {
                graph.symbols.iter().any(|declared| {
                    declared.file == path
                        && declared.name == symbol
                        && (start..=end).contains(&declared.line)
                })
            }),
        })
}

/// 골든 채점기(`scripts/eval_golden.py`)가 받는 저장소 상대 경로. 아니면 결과 전체가 무효가 된다.
fn is_scorable_path(path: &str) -> bool {
    !path.contains('#')
        && !path.starts_with('/')
        && !path
            .split(['/', '\\'])
            .any(|part| part.ends_with(['.', ' ']))
}

/// 에이전트 지시·설정 문서는 저장소가 AI에게 거는 말이지 구현이 아니다. 근거로 인용되면 버린다.
fn is_agent_instruction(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit(['/', '\\']).next().unwrap_or(&lower);
    // 소스 파일(`claude.py`)은 이름이 같아도 지시 문서가 아니다. 문서 확장자나 확장자 없음만 본다.
    let stem = match name.rsplit_once('.') {
        Some((stem, "md" | "mdx" | "txt" | "rst")) => stem,
        Some(_) => "",
        None => name,
    };
    matches!(
        stem,
        "agents" | "claude" | "gemini" | "copilot-instructions"
    ) || stem.ends_with("_instructions")
        || stem.ends_with("-instructions")
        || matches!(name, ".cursorrules" | ".windsurfrules")
        || format!("/{lower}").contains("/.cursor/rules/")
}

/// 마스킹 표식(`[REDACTED:규칙]`)은 원본에 없는 글자라 식별자 대조에서 뺀다.
fn contains_source(masked: &str, symbol: &str) -> bool {
    let mut rest = masked;
    while let Some((before, marker)) = rest.split_once("[REDACTED:") {
        if before.contains(symbol) {
            return true;
        }
        rest = marker.split_once(']').map_or("", |(_, after)| after);
    }
    rest.contains(symbol)
}

/// CI·저장소 설정(`.github/`)은 제품 기능이 아니다.
// shortcut: GitHub만 본다. 다른 CI 설정이 기능으로 나오면 더한다.
fn is_repository_automation(path: &str) -> bool {
    path.starts_with(".github/")
}

/// 문서와 manifest·lockfile은 선언일 뿐 기능이 구현됐다는 근거가 아니다.
pub(super) fn is_declaration_only(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let document = [".md", ".mdx", ".rst", ".txt"]
        .iter()
        .any(|extension| name.ends_with(extension));
    document
        || matches!(
            name.as_str(),
            "readme"
                | "package.json"
                | "package-lock.json"
                | "pnpm-lock.yaml"
                | "yarn.lock"
                | "cargo.toml"
                | "cargo.lock"
                | "pyproject.toml"
                | "poetry.lock"
                | "pipfile"
                | "pipfile.lock"
                | "go.mod"
                | "go.sum"
        )
}
