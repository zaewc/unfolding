//! 최초 분석 job `analysis_initial` (#428). 고정 SHA의 소스를 작업 공간에 가져와 게시
//! snapshot을 저장한다. 단계는 manifest(#401)와 routes(#405)이고, AI 단계 설정이 있으면 요약·기능
//! 매핑·기술 분석으로 후보를 만들어 같은 게시에 넣는다(#500, [`Interpretation`]). 이때 기술 후보의
//! manifest 버전 연결도 단계 `technology_versions`로 남긴다(#402).
//!
//! job은 자동으로 넣지 않는다(zaewc 2026-12-10, #114): 실제 코드 분석은 #99·#101 게이트가
//! 열려 있어 동의 지점이 필요하다. 저장소 이름·설치 token을 찾는 운영 `Locator`는
//! `analysis_locator`에 있다(#607). 사용자용 "분석 시작" API(#608)와 `main` 등록(#609)은 아직 없다.
//!
//! 소스 작업 공간은 handler가 끝나면(성공·실패·취소) 지워진다(#101 원본 소스 정책).
//! 로그와 job 오류에는 안정 코드만 남기고 payload·저장소 이름·token은 남기지 않는다.
//! 증분 분석과 함께 쓸 단계는 `analysis_stages`로 옮겼다(#574, 증분 job 연결은 후속 PR).

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use unfolding_adapters::analysis_snapshots::{self, JobRef, NewSnapshot, Published};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::jobs::{Claimed, NewJob};
use unfolding_domain::ai::Provider;
use unfolding_domain::source::{CommitArchiveSource, CommitRef, InstallationToken, SourceLimits};
use uuid::Uuid;

use crate::analysis_incremental::Ancestry;
use crate::analysis_interpretation::{Interpretation, Target};
use crate::analysis_stages::{self as stages, fail, valid_sha};
use crate::worker::{JobError, Registry};

pub const JOB_KIND: &str = "analysis_initial";
/// 분석 단계가 바뀌면 올린다. snapshot 식별의 일부다.
/// `analysis-v5`: 파일 목록 단계(#411).
pub const ANALYZER_VERSION: &str = "analysis-v5";
/// AI 단계 없이 만든 snapshot의 설정. 빈 설정의 SHA-256이다.
pub const EMPTY_CONFIG_HASH: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
/// AI 단계를 실행한 snapshot의 설정(`ai-stages-v1`의 SHA-256). AI 없이 게시한 SHA를 동의한 뒤
/// 다시 분석하면 다른 snapshot이 되어야 후보가 저장된다(#608, 같은 식별의 snapshot은 불변).
pub const AI_CONFIG_HASH: &str = "e4ba25d0f81ab34b4c4a33ac2331d2af431c2480b06600900944df8afade1978";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Payload {
    owner_id: String,
    sha: String,
    generation: i64,
    /// 동의하지 않은 사용자의 AI 없는 분석(#608). 넣을 때 정한다: 실행할 때 동의가 없다고
    /// 건너뛰면, 대기 중에 철회한 job이 후보 없는 snapshot으로 이전 게시를 덮는다.
    #[serde(default)]
    without_ai: bool,
}

/// dedupe 키의 기준선 자리. 넣는 쪽이 읽은 현재 게시 snapshot ID, 없으면 `none`.
pub(crate) fn baseline_key(baseline: Option<Uuid>) -> String {
    baseline.map_or_else(|| "none".to_owned(), |id| id.to_string())
}

/// 프로젝트의 고정 SHA 분석 job. `baseline`은 넣는 쪽이 읽은 현재 게시 snapshot이다(없으면
/// `None`). 같은 프로젝트·generation·SHA·분석기 버전·기준선의 대기·실행·성공 job이 있으면 넣지
/// 않는다(#606). 버전이 있어 분석기가 바뀐 뒤(#574), 기준선이 있어 이미 분석한 SHA로 branch를
/// 되돌린 뒤, generation이 있어 재활성화한 뒤에도 같은 SHA를 다시 분석할 수 있다. job은 시작할
/// 때 현재 게시를 다시 읽는다. 키의 기준선은 중복 판단에만 쓴다.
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
        without_ai: false,
    };
    let mut job = NewJob::new(
        JOB_KIND,
        serde_json::to_value(payload).expect("payload serializes"),
    );
    job.project_id = Some(project_id);
    job.owner_id = Some(owner_id);
    job.dedupe_key = Some(format!(
        "analysis:{project_id}:{generation}:{sha}:{ANALYZER_VERSION}:{}",
        baseline_key(baseline)
    ));
    job
}

/// AI 단계를 실행하지 않는 분석 job(#608). 코드를 공급자에 보내지 않으므로 전송 동의가 필요
/// 없고, 기능·기술 후보는 만들지 않는다. 동의한 뒤의 분석을 막지 않게 dedupe 키가 다르다.
pub fn new_job_without_ai(
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    sha: &str,
    baseline: Option<Uuid>,
) -> NewJob {
    let mut job = new_job(owner_id, project_id, generation, sha, baseline);
    job.payload["without_ai"] = true.into();
    job.dedupe_key = job.dedupe_key.map(|key| format!("{key}:without-ai"));
    job
}

/// 현재 게시가 이미 이 SHA를 지금 분석기로 분석한 것이라 다시 분석할 필요가 없는지. 후보가 있는
/// 게시는 AI 없는 분석이 덮지 않는다(#608). `ai`는 이 분석이 AI 단계를 실행하는지다.
pub fn already_published(current: Option<&Published>, sha: &str, ai: bool) -> bool {
    current.is_some_and(|c| {
        c.target_sha == sha
            && c.analyzer_version == ANALYZER_VERSION
            && (c.config_hash == AI_CONFIG_HASH || (!ai && c.config_hash == EMPTY_CONFIG_HASH))
    })
}

/// 프로젝트의 저장소 좌표와 짧은 수명의 설치 token을 찾는다. 프로젝트에는 저장소 ID만 있어
/// 운영 구현(`analysis_locator`, #607)은 GitHub에서 이름을 확인한다.
pub trait Locator: Send + Sync {
    fn locate(
        &self,
        project_id: Uuid,
        sha: &str,
    ) -> impl Future<Output = Result<(CommitRef, InstallationToken), JobError>> + Send;
}

pub struct InitialAnalysis<L, A, S, P> {
    pub pool: PgPool,
    pub locator: L,
    /// 현재 게시보다 뒤처지거나 갈라진 대상이 branch head인지 확인한다(#606).
    pub ancestry: A,
    pub source: S,
    pub limits: SourceLimits,
    /// 작업 공간을 만들 비공개 디렉터리.
    pub workspace_base: PathBuf,
    /// AI 단계(#500). `None`이면 후보 없이 게시한다(AI 없는 분석).
    pub interpretation: Option<Interpretation<P>>,
}

/// `analysis_initial` handler를 등록한다.
pub fn register<L, A, S, P>(registry: &mut Registry, job: InitialAnalysis<L, A, S, P>)
where
    L: Locator + 'static,
    A: Ancestry + 'static,
    S: CommitArchiveSource + Send + Sync + 'static,
    P: Provider + Send + Sync + 'static,
{
    let job = Arc::new(job);
    registry.register(JOB_KIND, move |claimed| {
        let job = job.clone();
        async move { job.run(claimed).await }
    });
}

impl<L: Locator, A: Ancestry, S: CommitArchiveSource + Send + Sync, P: Provider + Sync>
    InitialAnalysis<L, A, S, P>
{
    /// 한 번 실행한다. 차단·generation 변경·lease 상실이면 아무것도 게시하지 않고 이전 게시를
    /// 그대로 둔다. 현재 게시는 시작할 때 읽고, 게시는 그것이 아직 현재일 때만 한다(#606).
    pub async fn run(&self, claimed: Claimed) -> Result<(), JobError> {
        let project_id = claimed.project_id.ok_or(fail("bad_payload", false))?;
        let payload: Payload = serde_json::from_value(claimed.payload.clone())
            .map_err(|_| fail("bad_payload", false))?;
        let owner_id =
            Uuid::parse_str(&payload.owner_id).map_err(|_| fail("bad_payload", false))?;
        if !valid_sha(&payload.sha) {
            return Err(fail("bad_payload", false));
        }
        // 토큰 발급·소스 요청 전에 차단·generation·lease와 동의 기록을 확인한다.
        let job = JobRef {
            id: claimed.id,
            fence: claimed.fence,
        };
        let consent =
            stages::start(&self.pool, owner_id, project_id, payload.generation, job).await?;
        let ai = self.interpretation.as_ref().filter(|_| !payload.without_ai);
        let current = analysis_snapshots::current(&self.pool, owner_id, project_id)
            .await
            .map_err(|_| fail("publish_unavailable", true))?;
        // 같은 SHA가 이미 게시돼 있으면 끝낸다. 후보가 있는 게시를 후보 없는 snapshot으로 덮지
        // 않는다(#608).
        if already_published(current.as_ref(), &payload.sha, ai.is_some()) {
            return Ok(());
        }
        // 현재 게시보다 뒤처지거나 갈라진 대상은 branch의 지금 head일 때만 게시한다. 아니면 늦게
        // 시작한 오래된 분석이다(넘겨받은 job 포함, zaewc #634 리뷰 2026-12-26). head를 읽지
        // 못하면 판단하지 않고 그 오류(재시도)로 끝낸다.
        if let Some(c) = current.as_ref().filter(|c| c.target_sha != payload.sha) {
            let comparison = self
                .ancestry
                .compare(project_id, &c.target_sha, &payload.sha)
                .await?;
            if !comparison.is_ancestor
                && self.ancestry.branch_head(project_id).await? != payload.sha
            {
                return Ok(());
            }
        }
        let expected = current.map(|c| c.snapshot_id);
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
        // 마스킹된 소스와 그래프는 메모리에서만 AI 단계로 넘기고 저장하지 않는다.
        let config_hash = match ai {
            Some(_) => AI_CONFIG_HASH,
            None => EMPTY_CONFIG_HASH,
        };
        let (candidates, technology_versions) = match ai {
            Some(ai) => {
                let target = Target {
                    owner_id,
                    project_id,
                    generation: payload.generation,
                    job,
                    files: &parsed.files,
                    graph: &parsed.graph,
                    manifests: &manifest.manifests,
                    dependencies: &manifest.dependencies,
                };
                let interpreted = ai.candidates(&self.pool, &target).await?;
                (
                    interpreted.candidates,
                    Some(interpreted.technology_versions),
                )
            }
            None => (Vec::new(), None),
        };
        // AI 단계가 없으면 기술 후보도 없으므로 `technology_versions` 단계를 남기지 않는다.
        let mut results = vec![manifest.stage, parsed.routes, inventory];
        results.extend(technology_versions);
        let snapshot = NewSnapshot {
            project_id,
            generation: payload.generation,
            target_sha: payload.sha,
            analyzer_version: ANALYZER_VERSION.into(),
            config_hash: config_hash.into(),
            job: Some(job),
            results,
            code_transfer_consent: consent,
            candidates,
        };
        let published =
            analysis_snapshots::publish(&self.pool, owner_id, &snapshot, expected).await;
        drop(workspace);
        stages::finish(published)
    }
}
