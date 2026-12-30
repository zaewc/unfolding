//! 분석 job들이 함께 쓸 단계(#574). 지금 호출자는 최초 분석(`analysis_initial`)이고, 증분 분석
//! job(#574 후속 PR)이 같은 순서로 부를 예정이다: [`start`]로 차단·generation·lease와 코드 전송 동의 기록을 확인하고, [`collect_and_parse`]로
//! 고정 SHA의 소스를 가져와 AI 없는 단계(manifest, routes, graph, 파일 목록)를 실행한 뒤,
//! 게시 결과를 [`finish`]로 job 결과로 바꾼다.
//!
//! 로그와 job 오류에는 안정 코드만 남기고 payload·저장소 이름·token은 남기지 않는다. 저장소
//! 내용은 데이터로만 읽는다.

use std::path::Path;

use unfolding_adapters::analysis::file_inventory_stage::file_inventory_stage;
use unfolding_adapters::analysis::graph_stage::{Parsed, routes_and_graph};
use unfolding_adapters::analysis::manifest_stage::{Extracted, StageError, manifest_stage};
use unfolding_adapters::analysis::route_stage::declared_from_manifest;
use unfolding_adapters::analysis_snapshots::{self, JobRef, Publish, StageResult};
use unfolding_adapters::commit_source::{SourceWorkspace, collect_commit_source};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::project_code_consent;
use unfolding_domain::source::{
    CommitArchiveSource, CommitRef, InstallationToken, SourceFailure, SourceLimits,
};
use uuid::Uuid;

use crate::worker::JobError;

pub(crate) const fn fail(code: &'static str, retryable: bool) -> JobError {
    JobError {
        code,
        retryable,
        wait: None,
    }
}

/// snapshot은 40자 소문자 hex SHA만 받는다.
pub(crate) fn valid_sha(sha: &str) -> bool {
    sha.len() == 40
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn source_failure(failure: SourceFailure) -> JobError {
    let retryable = matches!(
        failure,
        SourceFailure::ProviderUnavailable | SourceFailure::WorkspaceIo
    );
    fail(failure.code(), retryable)
}

/// 토큰 발급·소스 요청 전에 차단·generation·lease를 확인한다(#377). 통과하면 이 분석이
/// 시작될 때의 코드 전송 동의 행을 돌려준다(#558). 기록일 뿐이고, AI 호출은 호출 직전에
/// `project_code_consent::permit`으로 다시 확인해야 한다.
pub(crate) async fn start(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    job: JobRef,
) -> Result<Option<i64>, JobError> {
    let before = analysis_snapshots::fence(pool, owner_id, project_id, generation, job)
        .await
        .map_err(|_| fail("publish_unavailable", true))?;
    match before {
        Some(Publish::StaleJob) => return Err(fail("stale_job", false)),
        Some(_) => return Err(fail("project_fenced", false)),
        None => {}
    }
    project_code_consent::current_grant(pool, project_id)
        .await
        .map_err(|_| fail("publish_unavailable", true))
}

/// 고정 SHA의 소스와 그 위에서 실행한 AI 없는 단계의 결과. 작업 공간은 이 값이 drop될 때
/// 지워지므로, 게시가 끝날 때까지 들고 있다가 버린다(#101 원본 소스 정책).
pub(crate) struct Collected {
    pub workspace: SourceWorkspace,
    /// manifest 단계 결과와 같은 추출의 타입 있는 manifest·의존성(#402). 타입 있는 값은 저장하지 않는다.
    pub manifest: Extracted,
    /// route 단계 결과, 모듈 그래프, 마스킹된 소스. 그래프와 소스는 저장하지 않는다.
    pub parsed: Parsed,
    /// 파일 경로와 blob SHA 목록(#411). 다음 증분 분석이 기준선으로 비교한다.
    pub inventory: StageResult,
}

/// 소스를 작업 공간에 가져와 manifest(#401), routes·graph(#405), 파일 목록(#411) 단계를 실행한다.
pub(crate) async fn collect_and_parse<S: CommitArchiveSource>(
    source: &S,
    commit: &CommitRef,
    token: &InstallationToken,
    limits: &SourceLimits,
    workspace_base: &Path,
) -> Result<Collected, JobError> {
    let (workspace, _report) = collect_commit_source(source, commit, token, limits, workspace_base)
        .await
        .map_err(source_failure)?;
    // 파일 읽기는 동기라 blocking 스레드에서 한다. 내용은 데이터로만 읽는다.
    let root = workspace.path().to_path_buf();
    let manifest = tokio::task::spawn_blocking(move || manifest_stage(&root))
        .await
        .map_err(|_| fail("manifest_stage_failed", true))?
        .map_err(|e| match e {
            StageError::Io => fail("manifest_stage_failed", true),
            StageError::TooLarge => fail("manifest_result_too_large", false),
        })?;
    // route 단계는 manifest 단계의 직접 의존성을 `declared`로 받는다. 같은 파싱으로 모듈
    // 그래프와 마스킹된 소스도 만든다.
    let declared = declared_from_manifest(&manifest.stage.result);
    let root = workspace.path().to_path_buf();
    let parsed = tokio::task::spawn_blocking(move || routes_and_graph(&root, &declared))
        .await
        .map_err(|_| fail("route_stage_failed", true))?
        .map_err(|e| match e {
            StageError::Io => fail("route_stage_failed", true),
            StageError::TooLarge => fail("route_result_too_large", false),
        })?;
    // 파일 목록은 크기를 넘어도 실패하지 않고 생략 표시만 남긴다(#411).
    let root = workspace.path().to_path_buf();
    let inventory = tokio::task::spawn_blocking(move || file_inventory_stage(&root))
        .await
        .map_err(|_| fail("file_inventory_stage_failed", true))?
        .map_err(|_| fail("file_inventory_stage_failed", true))?;
    Ok(Collected {
        workspace,
        manifest,
        parsed,
        inventory,
    })
}

/// 게시 결과를 job 결과로 바꾼다. 차단·lease 상실·기준선 이동이면 아무것도 게시되지 않았다.
/// 기준선 이동(`baseline_moved`, #606)은 재시도한다. 다음 실행은 현재 게시를 다시 읽어 다시
/// 판단하므로 같은 이유로 계속 지지 않는다.
pub(crate) fn finish<E>(published: Result<Publish, E>) -> Result<(), JobError> {
    match published.map_err(|_| fail("publish_unavailable", true))? {
        Publish::Published(_) => Ok(()),
        Publish::Fenced => Err(fail("project_fenced", false)),
        Publish::StaleJob => Err(fail("stale_job", false)),
        Publish::BaselineMoved => Err(fail("baseline_moved", true)),
    }
}
