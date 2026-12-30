//! 증분 분석 job `analysis_incremental` (#574). push 병합(#61) 뒤 대상 SHA를 받아 현재 게시
//! snapshot을 기준선으로 `decision::decide`(#64)를 돌리고, 결과에 따라 끝낸다:
//!
//! - `Noop`(같은 SHA, 늦게 끝난 오래된 대상): 게시하지 않는다.
//! - `FullReanalysis`(기준선 유실·조상 아님·한도 초과·파이프라인 버전 변경·되돌린 branch):
//!   같은 SHA의 `analysis_initial` job을 넣고 끝낸다. 그 job의 dedupe가 중복을 막는다.
//!   기준선에 비교할 파일 목록(`file_inventory`, #411)이 없거나 생략 표시만 있을 때도 같다.
//! - `Incremental`: 공통 단계(`analysis_stages`)를 대상 SHA에 실행하고, 어느 기준선에서
//!   만들었는지를 `incremental_base` 단계 결과로 더해 새 snapshot을 게시한다. 게시는 판단에 쓴
//!   기준선이 아직 현재 게시일 때만 한다(#606). 그 사이 다른 게시가 있었으면 `baseline_moved`로
//!   재시도하고, 다음 실행이 새 기준선으로 다시 판단한다.
//!
//! 이 골격은 AI 단계를 실행하지 않는다(#500 PR B와 같은 게이트, zaewc 2026-12-21). 영향 집합
//! 계산은 #411이 이 job 위에 붙인다. `analysis_initial`과 같은 이유로 `main`에는 아직 등록하지
//! 않는다(#99·#101 게이트, 사용자용 시작 API·운영 `Locator`·`Ancestry`는 후속 이슈).
//!
//! 소스 작업 공간은 handler가 끝나면(성공·실패·취소) 지워진다(#101). 로그와 job 오류에는 안정
//! 코드만 남긴다. 저장소 내용과 diff는 데이터로만 읽는다.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;
use unfolding_adapters::analysis_snapshots::{self, JobRef, NewSnapshot, Published, StageResult};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::jobs::{self, Claimed, NewJob};
use unfolding_domain::analysis::incremental::decision::{self, Decision, Input, Reason};
use unfolding_domain::analysis::incremental::file_inventory::{self, FileEntry, FileInventory};
use unfolding_domain::source::{CommitArchiveSource, SourceLimits};
use uuid::Uuid;

use crate::analysis_initial::{self, ANALYZER_VERSION, EMPTY_CONFIG_HASH, Locator};
use crate::analysis_stages::{self as stages, fail, valid_sha};
use crate::worker::{JobError, Registry};

pub const JOB_KIND: &str = "analysis_incremental";
/// `analysis_snapshot_results.stage`. 이 snapshot을 만든 기준선(#114 2026-12-23 기록).
pub const BASE_STAGE: &str = "incremental_base";
pub const BASE_SCHEMA_VERSION: &str = "incremental-base-v1";
/// **[제안]** 기준선에서 대상까지 이 수보다 커밋이 많으면 전체 분석으로 넘긴다.
pub const DEFAULT_COMPARE_COMMIT_LIMIT: u32 = 250;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Payload {
    owner_id: String,
    sha: String,
    generation: i64,
}

/// push 병합 결과의 대상 SHA로 증분 분석 job을 만든다. `baseline`은 넣는 쪽이 읽은 현재 게시
/// snapshot이다(없으면 `None`). 같은 프로젝트·generation·SHA·분석기 버전·기준선은 대기·실행·
/// 성공 job이 있으면 다시 넣지 않는다. 기준선이 키에 있어서 이미 분석한 SHA로 branch를 되돌린
/// push도 다시 판단되고, generation이 있어서 재활성화한 프로젝트도 다시 분석한다(#606). job은
/// 실행할 때 기준선을 다시 읽는다. 키의 기준선은 중복 판단에만 쓴다.
pub fn new_job(
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    sha: &str,
    baseline: Option<Uuid>,
) -> NewJob {
    let payload = Payload {
        owner_id: owner_id.to_string(),
        sha: sha.to_owned(),
        generation,
    };
    let mut job = NewJob::new(
        JOB_KIND,
        serde_json::to_value(payload).expect("payload serializes"),
    );
    job.project_id = Some(project_id);
    job.owner_id = Some(owner_id);
    job.dedupe_key = Some(format!(
        "{JOB_KIND}:{project_id}:{generation}:{sha}:{ANALYZER_VERSION}:{}",
        analysis_initial::baseline_key(baseline)
    ));
    job
}

/// 기준선 SHA와 대상 SHA의 관계. 저장소 좌표는 운영 구현이 프로젝트에서 찾는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Comparison {
    /// 기준선이 대상의 조상인지(대상이 앞섬).
    pub is_ancestor: bool,
    /// 대상이 기준선의 조상인지(대상이 뒤처짐, GitHub compare의 `behind`).
    pub target_is_ancestor: bool,
    /// 기준선이 대상의 조상일 때 그 사이의 커밋 수. 모르면 `None`이고 전체 분석으로 넘어간다.
    pub commit_count: Option<u32>,
}

/// 두 SHA의 관계와 branch의 지금 head를 읽는다. 운영 구현(GitHub compare·branch 조회)은 운영
/// `Locator`와 같은 후속 이슈다.
pub trait Ancestry: Send + Sync {
    fn compare(
        &self,
        project_id: Uuid,
        base_sha: &str,
        target_sha: &str,
    ) -> impl Future<Output = Result<Comparison, JobError>> + Send;

    /// 프로젝트가 고정한 branch의 지금 head SHA. 읽지 못하면 재시도 가능한 오류를 돌려준다.
    /// 호출자는 판단하지 않고 그 오류로 끝낸다(zaewc, #606 2026-12-24).
    fn branch_head(
        &self,
        project_id: Uuid,
    ) -> impl Future<Output = Result<String, JobError>> + Send;
}

pub struct IncrementalAnalysis<L, A, S> {
    pub pool: PgPool,
    pub locator: L,
    pub ancestry: A,
    pub source: S,
    pub limits: SourceLimits,
    /// 작업 공간을 만들 비공개 디렉터리.
    pub workspace_base: PathBuf,
    pub compare_commit_limit: u32,
}

/// `analysis_incremental` handler를 등록한다.
pub fn register<L, A, S>(registry: &mut Registry, job: IncrementalAnalysis<L, A, S>)
where
    L: Locator + 'static,
    A: Ancestry + 'static,
    S: CommitArchiveSource + Send + Sync + 'static,
{
    let job = Arc::new(job);
    registry.register(JOB_KIND, move |claimed| {
        let job = job.clone();
        async move { job.run(claimed).await }
    });
}

const fn reason_code(reason: Reason) -> &'static str {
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

/// 기준선 snapshot의 파일 목록(#411). 단계가 없거나(이 단계 전 snapshot) 상한을 넘어 생략됐으면
/// `None`이다.
fn baseline_inventory(baseline: &Published) -> Option<Vec<FileEntry>> {
    let stage = baseline
        .results
        .iter()
        .find(|r| r.stage == file_inventory::STAGE)?;
    FileInventory::files_from(&stage.schema_version, &stage.result)
}

/// 프로젝트는 브랜치 하나를 고정하고(`selected_branch`), 다른 브랜치는 새 프로젝트다. 그래서
/// 이 job 안에서는 브랜치가 바뀌지 않는다. **[추론]**
const PROJECT_BRANCH: &str = "selected_branch";

impl<L: Locator, A: Ancestry, S: CommitArchiveSource + Send + Sync> IncrementalAnalysis<L, A, S> {
    /// 한 번 실행한다. 차단·generation 변경·lease 상실이면 아무것도 게시하지 않고 이전 게시를
    /// 그대로 둔다.
    pub async fn run(&self, claimed: Claimed) -> Result<(), JobError> {
        let project_id = claimed.project_id.ok_or(fail("bad_payload", false))?;
        let payload: Payload = serde_json::from_value(claimed.payload.clone())
            .map_err(|_| fail("bad_payload", false))?;
        let owner_id =
            Uuid::parse_str(&payload.owner_id).map_err(|_| fail("bad_payload", false))?;
        if !valid_sha(&payload.sha) {
            return Err(fail("bad_payload", false));
        }
        let job = JobRef {
            id: claimed.id,
            fence: claimed.fence,
        };
        let consent =
            stages::start(&self.pool, owner_id, project_id, payload.generation, job).await?;
        let baseline = analysis_snapshots::current(&self.pool, owner_id, project_id)
            .await
            .map_err(|_| fail("publish_unavailable", true))?;

        // 기준선이 없으면 버전 비교를 건너뛰어 사유가 `baseline_snapshot_missing`이 되게 한다
        // (`decide`는 버전을 기준선 유무보다 먼저 본다).
        let (base_sha, base_version) = baseline.as_ref().map_or(("", ANALYZER_VERSION), |b| {
            (b.target_sha.as_str(), b.analyzer_version.as_str())
        });
        let expected = baseline.as_ref().map(|b| b.snapshot_id);
        // 기준선이 있고 SHA가 다르면 분석기 버전과 상관없이 비교한다. `decide`가 뒤처짐을 버전보다
        // 먼저 보기 때문이다(zaewc, #634 리뷰 2026-12-26).
        let comparison = if baseline.is_some() && base_sha != payload.sha {
            self.ancestry
                .compare(project_id, base_sha, &payload.sha)
                .await?
        } else {
            Comparison {
                is_ancestor: false,
                target_is_ancestor: false,
                commit_count: None,
            }
        };
        // head는 뒤처진 대상에서만 쓴다. 읽지 못하면 판단하지 않고 그 오류(재시도)로 끝낸다.
        let target_is_branch_head = comparison.target_is_ancestor
            && self.ancestry.branch_head(project_id).await? == payload.sha;
        let outcome = decision::decide(
            &Input {
                branch_before: PROJECT_BRANCH,
                branch_after: PROJECT_BRANCH,
                baseline_sha: base_sha,
                target_sha: &payload.sha,
                baseline_snapshot_exists: baseline.is_some(),
                is_ancestor: comparison.is_ancestor,
                target_is_ancestor: comparison.target_is_ancestor,
                target_is_branch_head,
                compare_commit_count: comparison.commit_count,
                pipeline_version_baseline: base_version,
            },
            &decision::Config {
                compare_commit_limit: self.compare_commit_limit,
                pipeline_version_current: ANALYZER_VERSION,
            },
        );
        let baseline = match (outcome.decision, baseline) {
            (Decision::Noop, _) => return Ok(()),
            // 기준선에 파일 목록이 없거나 생략 표시만 있으면 비교할 수 없어 전체 분석으로 넘긴다(#411).
            (Decision::Incremental, Some(baseline)) if baseline_inventory(&baseline).is_some() => {
                baseline
            }
            _ => {
                // 키에 이 기준선이 들어가므로, 같은 SHA의 최초 분석이 다른 기준선에서 이미
                // 성공했어도(되돌린 branch) 새로 들어간다. 같은 기준선의 job이 대기·실행 중이거나
                // 성공했으면 `None`이고 그 job이 맡는다. 넘겨받은 job은 시작할 때 현재 게시를 다시
                // 읽어 뒤처짐·head를 직접 확인한다.
                let full = analysis_initial::new_job(
                    owner_id,
                    project_id,
                    payload.generation,
                    &payload.sha,
                    expected,
                );
                jobs::enqueue(&self.pool, &full)
                    .await
                    .map_err(|_| fail("publish_unavailable", true))?;
                return Ok(());
            }
        };

        let (commit, token) = self.locator.locate(project_id, &payload.sha).await?;
        if commit.sha() != payload.sha {
            return Err(fail("bad_payload", false));
        }
        let stages::Collected {
            workspace,
            manifest,
            parsed,
            inventory,
        } = stages::collect_and_parse(
            &self.source,
            &commit,
            &token,
            &self.limits,
            &self.workspace_base,
        )
        .await?;
        let base = StageResult {
            stage: BASE_STAGE.into(),
            schema_version: BASE_SCHEMA_VERSION.into(),
            result: json!({
                "base_sha": baseline.target_sha,
                "base_snapshot_id": baseline.snapshot_id.to_string(),
                "decision_reason": reason_code(outcome.reason),
                "reuse_blob_cache": outcome.reuse_blob_cache,
            }),
        };
        let snapshot = NewSnapshot {
            project_id,
            generation: payload.generation,
            target_sha: payload.sha,
            analyzer_version: ANALYZER_VERSION.into(),
            config_hash: EMPTY_CONFIG_HASH.into(),
            job: Some(job),
            results: vec![manifest.stage, parsed.routes, inventory, base],
            code_transfer_consent: consent,
            candidates: Vec::new(),
        };
        let published =
            analysis_snapshots::publish(&self.pool, owner_id, &snapshot, expected).await;
        drop(workspace);
        stages::finish(published)
    }
}
