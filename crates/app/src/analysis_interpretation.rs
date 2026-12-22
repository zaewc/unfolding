//! 최초 분석 job의 AI 단계 (#500 PR B). 파일 요약(#42) → 기능 매핑(#43) → 기술 분석(#44)을
//! 차례로 부르고, 이전 게시 후보와 맞춰 안정 ID를 붙인 후보를 돌려준다. 저장은 job이 게시
//! 트랜잭션에서 한다.
//!
//! 세 단계(요약 묶음 전체, 기능 매핑과 그 수정 요청, 기술 분석과 그 수정 요청)마다 시작 직전에
//! 코드 전송 허가를 새로 받는다(#558). 한 단계 안의 호출은 그 허가를 함께 쓴다. 프로젝트·사용자
//! 동의나 외부 전송 스위치(#511) 중 하나라도 없으면 그 단계의 공급자를 부르지 않고
//! `code_transfer_consent_required`로 끝난다. 해석 코드(`interpretation/`, #113 묶음)는 부르기만 하고 바꾸지 않는다.
//!
//! 저장소 내용과 모델 출력은 데이터다. 로그와 job 오류에는 안정 코드만 남긴다.

use std::sync::Arc;

use unfolding_adapters::ai::ledger::PgLedger;
use unfolding_adapters::ai::summary_cache::PgSummaryCache;
use unfolding_adapters::analysis_review;
use unfolding_adapters::analysis_snapshots::{JobRef, NewCandidate};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::project_code_consent;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::output::StageError;
use unfolding_domain::ai::{CallContext, GatewayError, Pricing, Provider};
use unfolding_domain::analysis::candidate_build::build;
use unfolding_domain::analysis::extraction::graph::ModuleGraph;
use unfolding_domain::analysis::interpretation::mapper::{self, map_features};
use unfolding_domain::analysis::interpretation::summary::{
    self, Scope, SourceFile, SummaryError, summarize,
};
use unfolding_domain::analysis::interpretation::technology::analyze;
use unfolding_domain::analysis::review::CandidateKind;
use unfolding_domain::consent::{Gate, TransferPermit};
use unfolding_domain::credentials::CredentialCipher;
use uuid::Uuid;

use crate::worker::JobError;

/// AI 단계 설정. 모델·가격·한도는 등록하는 쪽이 정한다(job은 아직 `main`에 등록하지 않는다).
pub struct Interpretation<P> {
    pub provider: P,
    pub gate: Gate,
    /// 파일 요약 캐시 암호화(#42).
    pub cipher: Arc<dyn CredentialCipher>,
    /// 공급자 계정과 서비스. 원장의 lane이다.
    pub account: String,
    pub service: String,
    pub pricing: Pricing,
    pub limits: Limits,
    pub summary: summary::Settings,
    pub mapper: mapper::Settings,
    /// 기술 분석(#44)은 기능 매핑과 같은 형식의 설정을 쓴다.
    pub technology: mapper::Settings,
}

/// 한 job 실행의 대상.
pub struct Target<'a> {
    pub owner_id: Uuid,
    pub project_id: Uuid,
    pub generation: i64,
    pub job: JobRef,
    pub files: &'a [SourceFile],
    pub graph: &'a ModuleGraph,
}

const fn fail(code: &'static str, retryable: bool) -> JobError {
    JobError {
        code,
        retryable,
        wait: None,
    }
}

/// 공급자·출력 오류를 안정 코드로 바꾼다. 내용은 남기지 않는다.
fn stage_failure(error: &StageError) -> JobError {
    match error {
        StageError::Gateway(GatewayError::NotPermitted) => {
            fail("code_transfer_consent_required", false)
        }
        StageError::Gateway(GatewayError::NotStarted(_)) => fail("ai_not_started", true),
        // 크기 한도 위반은 같은 입력으로 다시 해도 같다.
        StageError::Gateway(GatewayError::Invalid(_)) => fail("ai_content_invalid", false),
        StageError::Gateway(_) => fail("ai_call_failed", true),
        StageError::Output(_) => fail("ai_output_invalid", true),
    }
}

fn summary_failure(error: &SummaryError) -> JobError {
    match error {
        SummaryError::Cache(_) => fail("summary_cache_unavailable", true),
        SummaryError::Stage(stage) => stage_failure(stage),
    }
}

fn mint(kind: CandidateKind) -> String {
    let prefix = match kind {
        CandidateKind::Feature => "feature",
        CandidateKind::Technology => "technology",
    };
    format!("{prefix}:{}", Uuid::new_v4())
}

/// 호출 맥락에 들어가는 이 실행의 식별자.
struct Ids<'a> {
    job: &'a str,
    owner: &'a str,
    project: &'a str,
}

impl<P: Provider + Sync> Interpretation<P> {
    fn context<'a>(
        &'a self,
        permit: TransferPermit,
        call_id: &'a str,
        ids: &Ids<'a>,
    ) -> CallContext<'a> {
        CallContext {
            account: &self.account,
            service: &self.service,
            call_id,
            job_id: ids.job,
            user_id: Some(ids.owner),
            project_id: Some(ids.project),
            pricing: self.pricing,
            limits: self.limits,
            permit,
        }
    }

    /// 단계 시작 직전의 허가. 없으면 공급자를 부르지 않는다.
    async fn permit(&self, pool: &PgPool, target: &Target<'_>) -> Result<TransferPermit, JobError> {
        project_code_consent::permit(pool, &self.gate, target.project_id, target.owner_id)
            .await
            .map_err(|_| fail("consent_unavailable", true))?
            .ok_or(fail("code_transfer_consent_required", false))
    }

    /// 세 단계를 실행해 게시할 후보를 만든다. 실패하면 아무것도 돌려주지 않고, job은 이전 게시를
    /// 그대로 둔다. 끝난 요약 묶음은 캐시에 남아 재시도에서 다시 부르지 않는다.
    pub async fn candidates(
        &self,
        pool: &PgPool,
        target: &Target<'_>,
    ) -> Result<Vec<NewCandidate>, JobError> {
        let ledger = PgLedger(pool.clone());
        let cache = PgSummaryCache::new(pool.clone(), self.cipher.as_ref());
        let owner = target.owner_id.to_string();
        let project = target.project_id.to_string();
        let job = target.job.id.to_string();
        // call id는 실행마다 달라야 하므로 시도 횟수가 아니라 fence를 넣는다.
        let run = format!("{job}:{}", target.job.fence);
        let (summary_call, map_call, map_repair, tech_call, tech_repair) = (
            format!("{run}:summary"),
            format!("{run}:map"),
            format!("{run}:map:repair"),
            format!("{run}:technology"),
            format!("{run}:technology:repair"),
        );
        let ids = Ids {
            job: &job,
            owner: &owner,
            project: &project,
        };
        let ctx = |permit, call_id| self.context(permit, call_id, &ids);

        // 이전 게시 후보는 가드를 거쳐 읽는다. 차단·generation 변경이면 게시도 막히므로 빈 목록이다.
        // 공급자를 부르기 전에 읽어, 읽기 실패로 이미 쓴 호출이 버려지지 않게 한다.
        let previous =
            analysis_review::read(pool, target.owner_id, target.project_id, target.generation)
                .await
                .map_err(|_| fail("publish_unavailable", true))?
                .map(|data| data.candidates)
                .unwrap_or_default();

        let permit = self.permit(pool, target).await?;
        let scope = Scope {
            project: &project,
            access_generation: u64::try_from(target.generation)
                .map_err(|_| fail("bad_payload", false))?,
        };
        let report = summarize(
            &self.provider,
            &ledger,
            &cache,
            ctx(permit, &summary_call),
            scope,
            &self.summary,
            target.files,
        )
        .await
        .map_err(|failure| summary_failure(&failure.error))?;

        let permit = self.permit(pool, target).await?;
        let mapping = map_features(
            &self.provider,
            &ledger,
            ctx(permit, &map_call),
            &map_repair,
            &self.mapper,
            target.files,
            &report.summaries,
            target.graph,
        )
        .await
        .map_err(|e| stage_failure(&e))?;

        let permit = self.permit(pool, target).await?;
        let analysis = analyze(
            &self.provider,
            &ledger,
            ctx(permit, &tech_call),
            &tech_repair,
            &self.technology,
            target.files,
            target.graph,
            &mapping.verified.features,
        )
        .await
        .map_err(|e| stage_failure(&e))?;

        let built = build(
            &mapping.verified.features,
            &analysis.technologies,
            &previous,
            mint,
        );
        Ok(built
            .drafts
            .into_iter()
            .map(|d| NewCandidate {
                id: d.id,
                kind: d.kind,
                name: d.name,
                evidence: d.evidence,
                references: d.references,
                detail: d.detail,
            })
            .collect())
    }
}
