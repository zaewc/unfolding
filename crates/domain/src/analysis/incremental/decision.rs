//! #64 기준선 유실·강제 push·브랜치 변경 판단 (baseline-decision-v2).
//!
//! 순수 함수만 둔다. 계약과 사례는 `tests/fixtures/analysis/baseline/`에 있다.
//! v2(#606): 대상이 기준선보다 뒤처진 경우를 나눈다. 늦게 끝난 오래된 job은 게시하지 않고,
//! force push로 branch를 이전 commit으로 되돌린 경우만 그 commit을 다시 분석한다.

/// 판단 규칙이나 입력이 바뀌면 올린다. fixture의 `contract_version`과 같아야 한다.
pub const CONTRACT_VERSION: &str = "baseline-decision-v2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Noop,
    Incremental,
    FullReanalysis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    SameSha,
    /// 대상이 기준선의 조상인데 branch의 지금 head가 아니다. 늦게 끝난 오래된 job이다.
    TargetBehindBaseline,
    /// 대상이 기준선의 조상이고 branch의 지금 head다. force push로 되돌린 branch다.
    BranchRewound,
    PipelineVersionChanged,
    BranchChanged,
    BaselineSnapshotMissing,
    BaselineNotAncestor,
    CompareLimitExceeded,
    AncestorWithinLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub decision: Decision,
    pub reason: Reason,
    pub reuse_blob_cache: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input<'a> {
    pub branch_before: &'a str,
    pub branch_after: &'a str,
    pub baseline_sha: &'a str,
    pub target_sha: &'a str,
    pub baseline_snapshot_exists: bool,
    /// 기준선이 대상의 조상인지(대상이 앞섬).
    pub is_ancestor: bool,
    /// 대상이 기준선의 조상인지(대상이 뒤처짐). `is_ancestor`와 둘 다 참일 수는 없다(같은 SHA는
    /// 먼저 걸러진다).
    pub target_is_ancestor: bool,
    /// 대상 SHA가 branch의 지금 head인지. `target_is_ancestor`일 때만 쓴다. **[제안]** 호출자가
    /// head를 읽지 못하면 판단하지 않고 재시도한다(zaewc, #606 2026-12-24).
    pub target_is_branch_head: bool,
    /// 조상일 때만 의미가 있다. 조상인데 `None`이면 개수를 모르므로 전체 재분석한다.
    pub compare_commit_count: Option<u32>,
    pub pipeline_version_baseline: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config<'a> {
    pub compare_commit_limit: u32,
    pub pipeline_version_current: &'a str,
}

/// 검사 순서가 사유를 정한다:
///
/// 1. 같은 SHA
/// 2. 같은 branch에서 대상이 기준선의 조상(뒤처짐): head가 아니면 `Noop`, head면 되돌린
///    branch라 전체 재분석. 기준선 스냅샷 유무와 파이프라인 버전보다 먼저 본다. 오래된
///    commit은 head일 때만 다시 게시해야 하기 때문이다. 버전 변경은 캐시 재사용 여부에만
///    반영한다.
/// 3. 파이프라인 버전, 4. 브랜치, 5. 스냅샷, 6. 조상, 7. 한도
pub fn decide(input: &Input, config: &Config) -> Outcome {
    if input.target_sha == input.baseline_sha {
        return outcome(Decision::Noop, Reason::SameSha, false);
    }
    let same_pipeline = input.pipeline_version_baseline == config.pipeline_version_current;
    // 다른 branch의 commit과는 순서를 비교하지 않는다.
    if input.target_is_ancestor && input.branch_before == input.branch_after {
        if !input.target_is_branch_head {
            return outcome(Decision::Noop, Reason::TargetBehindBaseline, false);
        }
        // 이전 commit으로는 증분 diff를 만들지 않는다. 같은 식별의 snapshot이 남아 있으면
        // 게시가 그것을 다시 쓴다.
        return outcome(
            Decision::FullReanalysis,
            Reason::BranchRewound,
            same_pipeline,
        );
    }
    if !same_pipeline {
        return outcome(
            Decision::FullReanalysis,
            Reason::PipelineVersionChanged,
            false,
        );
    }
    if input.branch_before != input.branch_after {
        return outcome(Decision::FullReanalysis, Reason::BranchChanged, true);
    }
    if !input.baseline_snapshot_exists {
        return outcome(
            Decision::FullReanalysis,
            Reason::BaselineSnapshotMissing,
            true,
        );
    }
    if !input.is_ancestor {
        return outcome(Decision::FullReanalysis, Reason::BaselineNotAncestor, true);
    }
    let count = input.compare_commit_count.unwrap_or(u32::MAX);
    if count > config.compare_commit_limit {
        return outcome(Decision::FullReanalysis, Reason::CompareLimitExceeded, true);
    }
    outcome(Decision::Incremental, Reason::AncestorWithinLimit, true)
}

fn outcome(decision: Decision, reason: Reason, reuse_blob_cache: bool) -> Outcome {
    Outcome {
        decision,
        reason,
        reuse_blob_cache,
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    const CASES: &str = include_str!("../../../../../tests/fixtures/analysis/baseline/cases.json");

    // fixture 모양. 판단 타입에는 역직렬화를 붙이지 않고 여기서 옮긴다.
    #[derive(Deserialize)]
    struct Fixture {
        contract_version: String,
        config: FixtureConfig,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct FixtureConfig {
        compare_commit_limit: u32,
        pipeline_version_current: String,
    }

    #[derive(Deserialize)]
    struct Case {
        id: String,
        input: CaseInput,
        expected: Expected,
    }

    #[derive(Deserialize)]
    struct CaseInput {
        branch_before: String,
        branch_after: String,
        baseline_sha: String,
        target_sha: String,
        baseline_snapshot_exists: bool,
        is_ancestor: bool,
        target_is_ancestor: bool,
        target_is_branch_head: bool,
        compare_commit_count: Option<u32>,
        pipeline_version_baseline: String,
    }

    #[derive(Deserialize)]
    struct Expected {
        decision: String,
        reason: String,
        reuse_blob_cache: bool,
    }

    fn decision_code(decision: Decision) -> &'static str {
        match decision {
            Decision::Noop => "noop",
            Decision::Incremental => "incremental",
            Decision::FullReanalysis => "full_reanalysis",
        }
    }

    fn reason_code(reason: Reason) -> &'static str {
        match reason {
            Reason::SameSha => "same_sha",
            Reason::TargetBehindBaseline => "target_behind_baseline",
            Reason::BranchRewound => "branch_rewound",
            Reason::PipelineVersionChanged => "pipeline_version_changed",
            Reason::BranchChanged => "branch_changed",
            Reason::BaselineSnapshotMissing => "baseline_snapshot_missing",
            Reason::BaselineNotAncestor => "baseline_not_ancestor",
            Reason::CompareLimitExceeded => "compare_limit_exceeded",
            Reason::AncestorWithinLimit => "ancestor_within_limit",
        }
    }

    #[test]
    fn fixture_cases_match_expected() {
        let fixture: Fixture = serde_json::from_str(CASES).expect("cases.json");
        assert_eq!(fixture.contract_version, CONTRACT_VERSION);
        assert!(!fixture.cases.is_empty());
        let config = Config {
            compare_commit_limit: fixture.config.compare_commit_limit,
            pipeline_version_current: &fixture.config.pipeline_version_current,
        };
        for case in &fixture.cases {
            let i = &case.input;
            let input = Input {
                branch_before: &i.branch_before,
                branch_after: &i.branch_after,
                baseline_sha: &i.baseline_sha,
                target_sha: &i.target_sha,
                baseline_snapshot_exists: i.baseline_snapshot_exists,
                is_ancestor: i.is_ancestor,
                target_is_ancestor: i.target_is_ancestor,
                target_is_branch_head: i.target_is_branch_head,
                compare_commit_count: i.compare_commit_count,
                pipeline_version_baseline: &i.pipeline_version_baseline,
            };
            let got = decide(&input, &config);
            assert_eq!(
                (
                    decision_code(got.decision),
                    reason_code(got.reason),
                    got.reuse_blob_cache
                ),
                (
                    case.expected.decision.as_str(),
                    case.expected.reason.as_str(),
                    case.expected.reuse_blob_cache
                ),
                "case {}",
                case.id
            );
        }
    }
}
