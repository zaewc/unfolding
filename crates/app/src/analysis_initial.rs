//! 최초 분석 job `analysis_initial` (#428). 고정 SHA의 소스를 작업 공간에 가져와 게시
//! snapshot을 저장한다. 단계는 manifest(#401)와 routes(#405)이고, AI 단계 설정이 있으면 요약·기능
//! 매핑·기술 분석으로 후보를 만들어 같은 게시에 넣는다(#500, [`Interpretation`]).
//!
//! job은 자동으로 넣지 않는다(zaewc 2026-12-10, #114): 실제 코드 분석은 #99·#101 게이트가
//! 열려 있어 동의 지점이 필요하다. 사용자용 "분석 시작" API와 저장소 이름·설치 token을 찾는
//! 운영 `Locator`는 계약 이슈 뒤에 둔다. 그래서 `main`에는 아직 등록하지 않는다.
//!
//! 소스 작업 공간은 handler가 끝나면(성공·실패·취소) 지워진다(#101 원본 소스 정책).
//! 로그와 job 오류에는 안정 코드만 남기고 payload·저장소 이름·token은 남기지 않는다.
//! 증분 분석과 함께 쓸 단계는 `analysis_stages`로 옮겼다(#574, 증분 job 연결은 후속 PR).

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use unfolding_adapters::analysis_snapshots::{self, JobRef, NewSnapshot};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::jobs::{Claimed, NewJob};
use unfolding_domain::ai::Provider;
use unfolding_domain::source::{CommitArchiveSource, CommitRef, InstallationToken, SourceLimits};
use uuid::Uuid;

use crate::analysis_interpretation::{Interpretation, Target};
use crate::analysis_stages::{self as stages, fail, valid_sha};
use crate::worker::{JobError, Registry};

pub const JOB_KIND: &str = "analysis_initial";
/// 분석 단계가 바뀌면 올린다. snapshot 식별의 일부다.
pub const ANALYZER_VERSION: &str = "analysis-v3";
/// 아직 분석 설정이 없어 빈 설정의 SHA-256을 쓴다.
pub const EMPTY_CONFIG_HASH: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Payload {
    owner_id: String,
    sha: String,
    generation: i64,
}

/// 프로젝트의 고정 SHA 분석 job. 같은 프로젝트·SHA·분석기 버전의 대기·실행·성공 job이 있으면
/// 넣지 않는다. 버전이 키에 있어야 분석기가 바뀐 뒤 같은 SHA를 다시 분석할 수 있다(#574 증분
/// 분석의 전체 분석 넘김).
pub fn new_job(owner_id: Uuid, project_id: Uuid, generation: i64, sha: &str) -> NewJob {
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
    job.dedupe_key = Some(format!("analysis:{project_id}:{sha}:{ANALYZER_VERSION}"));
    job
}

/// 프로젝트의 저장소 좌표와 짧은 수명의 설치 token을 찾는다. 프로젝트에는 저장소 ID만 있어
/// 운영 구현은 GitHub에서 이름을 확인해야 한다(후속 이슈).
pub trait Locator: Send + Sync {
    fn locate(
        &self,
        project_id: Uuid,
        sha: &str,
    ) -> impl Future<Output = Result<(CommitRef, InstallationToken), JobError>> + Send;
}

pub struct InitialAnalysis<L, S, P> {
    pub pool: PgPool,
    pub locator: L,
    pub source: S,
    pub limits: SourceLimits,
    /// 작업 공간을 만들 비공개 디렉터리.
    pub workspace_base: PathBuf,
    /// AI 단계(#500). `None`이면 후보 없이 게시한다(AI 없는 분석).
    pub interpretation: Option<Interpretation<P>>,
}

/// `analysis_initial` handler를 등록한다.
pub fn register<L, S, P>(registry: &mut Registry, job: InitialAnalysis<L, S, P>)
where
    L: Locator + 'static,
    S: CommitArchiveSource + Send + Sync + 'static,
    P: Provider + Send + Sync + 'static,
{
    let job = Arc::new(job);
    registry.register(JOB_KIND, move |claimed| {
        let job = job.clone();
        async move { job.run(claimed).await }
    });
}

impl<L: Locator, S: CommitArchiveSource + Send + Sync, P: Provider + Sync>
    InitialAnalysis<L, S, P>
{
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
        // 토큰 발급·소스 요청 전에 차단·generation·lease와 동의 기록을 확인한다.
        let job = JobRef {
            id: claimed.id,
            fence: claimed.fence,
        };
        let consent =
            stages::start(&self.pool, owner_id, project_id, payload.generation, job).await?;
        let (commit, token) = self.locator.locate(project_id, &payload.sha).await?;
        if commit.sha() != payload.sha {
            return Err(fail("bad_payload", false));
        }
        let stages::Collected {
            workspace,
            manifest,
            parsed,
        } = stages::collect_and_parse(
            &self.source,
            &commit,
            &token,
            &self.limits,
            &self.workspace_base,
        )
        .await?;
        // 마스킹된 소스와 그래프는 메모리에서만 AI 단계로 넘기고 저장하지 않는다.
        let candidates = match &self.interpretation {
            Some(ai) => {
                let target = Target {
                    owner_id,
                    project_id,
                    generation: payload.generation,
                    job,
                    files: &parsed.files,
                    graph: &parsed.graph,
                };
                ai.candidates(&self.pool, &target).await?
            }
            None => Vec::new(),
        };
        let snapshot = NewSnapshot {
            project_id,
            generation: payload.generation,
            target_sha: payload.sha,
            analyzer_version: ANALYZER_VERSION.into(),
            config_hash: EMPTY_CONFIG_HASH.into(),
            job: Some(job),
            results: vec![manifest, parsed.routes],
            code_transfer_consent: consent,
            candidates,
        };
        let published = analysis_snapshots::publish(&self.pool, owner_id, &snapshot).await;
        drop(workspace);
        stages::finish(published)
    }
}
