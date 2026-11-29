//! #64 기준선 유실·강제 push·브랜치 변경 판단 (baseline-decision-v1).
//!
//! 순수 함수만 둔다. 계약과 사례는 `tests/fixtures/analysis/baseline/`에 있다.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Noop,
    Incremental,
    FullReanalysis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    SameSha,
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
    pub is_ancestor: bool,
    /// 조상일 때만 의미가 있다. 조상인데 `None`이면 개수를 모르므로 전체 재분석한다.
    pub compare_commit_count: Option<u32>,
    pub pipeline_version_baseline: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config<'a> {
    pub compare_commit_limit: u32,
    pub pipeline_version_current: &'a str,
}

/// 검사 순서가 사유를 정한다: 같은 SHA, 파이프라인 버전, 브랜치, 스냅샷, 조상, 한도.
pub fn decide(input: &Input, config: &Config) -> Outcome {
    if input.target_sha == input.baseline_sha {
        return outcome(Decision::Noop, Reason::SameSha, false);
    }
    if input.pipeline_version_baseline != config.pipeline_version_current {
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
    use super::*;

    const SHA_A: &str = "1111111111111111111111111111111111111111";
    const SHA_B: &str = "2222222222222222222222222222222222222222";
    const SHA_C: &str = "3333333333333333333333333333333333333333";
    const SHA_D: &str = "4444444444444444444444444444444444444444";
    const SHA_E: &str = "5555555555555555555555555555555555555555";
    const PIPE_NOW: &str = "analysis-pipeline-2";

    fn base<'a>() -> Input<'a> {
        Input {
            branch_before: "main",
            branch_after: "main",
            baseline_sha: SHA_A,
            target_sha: SHA_B,
            baseline_snapshot_exists: true,
            is_ancestor: true,
            compare_commit_count: Some(3),
            pipeline_version_baseline: PIPE_NOW,
        }
    }

    fn config() -> Config<'static> {
        Config {
            compare_commit_limit: 500,
            pipeline_version_current: PIPE_NOW,
        }
    }

    fn check(name: &str, input: Input, want: (Decision, Reason, bool)) {
        let got = decide(&input, &config());
        assert_eq!(
            (got.decision, got.reason, got.reuse_blob_cache),
            want,
            "case {name}"
        );
    }

    #[test]
    fn fixture_cases_match_expected() {
        check(
            "ancestor-small-push",
            base(),
            (Decision::Incremental, Reason::AncestorWithinLimit, true),
        );

        let mut force = base();
        force.target_sha = SHA_C;
        force.is_ancestor = false;
        force.compare_commit_count = None;
        check(
            "force-push-non-ancestor",
            force,
            (Decision::FullReanalysis, Reason::BaselineNotAncestor, true),
        );

        let mut limit = base();
        limit.target_sha = SHA_D;
        limit.compare_commit_count = Some(800);
        check(
            "compare-limit-exceeded",
            limit,
            (Decision::FullReanalysis, Reason::CompareLimitExceeded, true),
        );

        let mut missing = base();
        missing.baseline_snapshot_exists = false;
        check(
            "baseline-snapshot-missing",
            missing,
            (
                Decision::FullReanalysis,
                Reason::BaselineSnapshotMissing,
                true,
            ),
        );

        let mut branch = base();
        branch.branch_after = "feature/search";
        branch.target_sha = SHA_E;
        branch.is_ancestor = false;
        branch.compare_commit_count = None;
        check(
            "branch-switched",
            branch,
            (Decision::FullReanalysis, Reason::BranchChanged, true),
        );

        let mut pipe = base();
        pipe.pipeline_version_baseline = "analysis-pipeline-1";
        check(
            "pipeline-version-changed",
            pipe,
            (
                Decision::FullReanalysis,
                Reason::PipelineVersionChanged,
                false,
            ),
        );

        let mut same = base();
        same.target_sha = SHA_A;
        same.compare_commit_count = Some(0);
        check(
            "same-sha-noop",
            same,
            (Decision::Noop, Reason::SameSha, false),
        );
    }

    #[test]
    fn unknown_count_on_ancestor_is_full_reanalysis() {
        let mut input = base();
        input.compare_commit_count = None;
        check(
            "ancestor-unknown-count",
            input,
            (Decision::FullReanalysis, Reason::CompareLimitExceeded, true),
        );
    }
}
