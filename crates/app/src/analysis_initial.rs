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

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use unfolding_adapters::analysis::graph_stage::routes_and_graph;
use unfolding_adapters::analysis::manifest_stage::{StageError, manifest_stage};
use unfolding_adapters::analysis::route_stage::declared_from_manifest;
use unfolding_adapters::analysis_snapshots::{self, JobRef, NewSnapshot, Publish};
use unfolding_adapters::commit_source::collect_commit_source;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::jobs::{Claimed, NewJob};
use unfolding_adapters::project_code_consent;
use unfolding_domain::ai::Provider;
use unfolding_domain::source::{
    CommitArchiveSource, CommitRef, InstallationToken, SourceFailure, SourceLimits,
};
use uuid::Uuid;

use crate::analysis_interpretation::{Interpretation, Target};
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

/// 프로젝트의 고정 SHA 분석 job. 같은 프로젝트·SHA의 대기·실행·성공 job이 있으면 넣지 않는다.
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
    job.dedupe_key = Some(format!("analysis:{project_id}:{sha}"));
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

/// snapshot은 40자 소문자 hex SHA만 받는다.
fn valid_sha(sha: &str) -> bool {
    sha.len() == 40
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

const fn fail(code: &'static str, retryable: bool) -> JobError {
    JobError {
        code,
        retryable,
        wait: None,
    }
}

fn source_failure(failure: SourceFailure) -> JobError {
    let retryable = matches!(
        failure,
        SourceFailure::ProviderUnavailable | SourceFailure::WorkspaceIo
    );
    fail(failure.code(), retryable)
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
        // 토큰 발급·소스 요청 전에 차단·generation·lease를 확인한다(#377).
        let job = JobRef {
            id: claimed.id,
            fence: claimed.fence,
        };
        let before =
            analysis_snapshots::fence(&self.pool, owner_id, project_id, payload.generation, job)
                .await
                .map_err(|_| fail("publish_unavailable", true))?;
        match before {
            Some(Publish::StaleJob) => return Err(fail("stale_job", false)),
            Some(_) => return Err(fail("project_fenced", false)),
            None => {}
        }
        // 이 분석이 시작될 때의 코드 전송 동의 행을 snapshot에 남긴다(#558). 기록일 뿐이고,
        // AI 호출은 호출 직전에 `project_code_consent::permit`으로 다시 확인해야 한다.
        let consent = project_code_consent::current_grant(&self.pool, project_id)
            .await
            .map_err(|_| fail("publish_unavailable", true))?;
        let (commit, token) = self.locator.locate(project_id, &payload.sha).await?;
        if commit.sha() != payload.sha {
            return Err(fail("bad_payload", false));
        }
        let (workspace, _report) = collect_commit_source(
            &self.source,
            &commit,
            &token,
            &self.limits,
            &self.workspace_base,
        )
        .await
        .map_err(source_failure)?;
        // 파일 읽기는 동기라 blocking 스레드에서 한다. 내용은 데이터로만 읽는다.
        let root = workspace.path().to_path_buf();
        let stage = tokio::task::spawn_blocking(move || manifest_stage(&root))
            .await
            .map_err(|_| fail("manifest_stage_failed", true))?
            .map_err(|e| match e {
                StageError::Io => fail("manifest_stage_failed", true),
                StageError::TooLarge => fail("manifest_result_too_large", false),
            })?;
        // route 단계는 manifest 단계의 직접 의존성을 `declared`로 받는다. 같은 파싱으로 모듈
        // 그래프와 마스킹된 소스도 만든다.
        let declared = declared_from_manifest(&stage.result);
        let root = workspace.path().to_path_buf();
        let parsed = tokio::task::spawn_blocking(move || routes_and_graph(&root, &declared))
            .await
            .map_err(|_| fail("route_stage_failed", true))?
            .map_err(|e| match e {
                StageError::Io => fail("route_stage_failed", true),
                StageError::TooLarge => fail("route_result_too_large", false),
            })?;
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
            results: vec![stage, parsed.routes],
            code_transfer_consent: consent,
            candidates,
        };
        let published = analysis_snapshots::publish(&self.pool, owner_id, &snapshot).await;
        drop(workspace);
        match published.map_err(|_| fail("publish_unavailable", true))? {
            Publish::Published(_) => Ok(()),
            Publish::Fenced => Err(fail("project_fenced", false)),
            Publish::StaleJob => Err(fail("stale_job", false)),
        }
    }
}
