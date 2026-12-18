//! Worker mode: claims jobs of the registered kinds and runs them one at a time.
//!
//! While a handler runs, the worker extends its lease on every heartbeat. If the
//! lease is lost or cancellation is requested, the handler future is dropped and
//! nothing is published. Logs carry job id, kind, attempt and error code only,
//! never payloads.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use unfolding_adapters::account_deletion;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::document_store;
use unfolding_adapters::jobs::{self, Claimed, Lease};
use unfolding_adapters::project_deletion;

/// A handler failure: a short stable code and whether a retry can help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobError {
    pub code: &'static str,
    pub retryable: bool,
    /// 한도 대기. 있으면 `retryable` 대신 시도 횟수를 쓰지 않고 이만큼 미룬다.
    /// 다시 실행해도 `attempt`가 같으므로 호출 식별자는 `fence`로 만든다.
    pub wait: Option<Duration>,
}

type HandlerFuture = Pin<Box<dyn Future<Output = Result<(), JobError>> + Send>>;
type Handler = Arc<dyn Fn(Claimed) -> HandlerFuture + Send + Sync>;

/// Job kinds this worker runs.
#[derive(Default, Clone)]
pub struct Registry {
    handlers: HashMap<String, Handler>,
}

impl Registry {
    pub fn register<F, Fut>(&mut self, kind: &str, handler: F)
    where
        F: Fn(Claimed) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), JobError>> + Send + 'static,
    {
        self.handlers
            .insert(kind.to_owned(), Arc::new(move |job| Box::pin(handler(job))));
    }

    fn kinds(&self) -> Vec<String> {
        let mut kinds: Vec<_> = self.handlers.keys().cloned().collect();
        kinds.sort();
        kinds
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub lease: Duration,
    pub heartbeat: Duration,
    pub idle_poll: Duration,
    pub retry_base: Duration,
    pub retry_max: Duration,
    /// 한도 대기를 반복하는 job은 생성 후 이 시간이 지나면 실패한다.
    pub max_wait: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lease: Duration::from_secs(60),
            heartbeat: Duration::from_secs(20),
            idle_poll: Duration::from_secs(2),
            retry_base: Duration::from_secs(5),
            retry_max: Duration::from_secs(15 * 60),
            max_wait: Duration::from_secs(72 * 60 * 60),
        }
    }
}

/// Exponential backoff for the given 1-based attempt, capped at `retry_max`.
pub fn backoff(settings: &Settings, attempt: i32) -> Duration {
    let exp = u32::try_from(attempt.saturating_sub(1))
        .unwrap_or(0)
        .min(20);
    settings
        .retry_base
        .saturating_mul(1u32 << exp)
        .min(settings.retry_max)
}

/// Runs until `shutdown` becomes true. A job in progress finishes first.
pub async fn run(
    pool: PgPool,
    registry: Registry,
    settings: Settings,
    mut shutdown: watch::Receiver<bool>,
) {
    let kinds = registry.kinds();
    if kinds.is_empty() {
        tracing::warn!("worker_no_handlers");
    }
    tracing::info!(kinds = ?kinds, "worker_started");
    while !*shutdown.borrow() {
        if let Err(error) = jobs::reap_expired(&pool).await {
            tracing::warn!(error = %error, "worker_reap_failed");
        }
        // Finish account deletions whose request failed midway (#256).
        match account_deletion::sweep(&pool, 20).await {
            Ok((_, 0)) => {}
            Ok((_, failed)) => tracing::warn!(failed, "worker_account_deletion_retry_pending"),
            Err(error) => tracing::warn!(error = %error, "worker_account_deletion_sweep_failed"),
        }
        // Erase `deleting` projects and mark them `deleted` once nothing is left (#67).
        match project_deletion::sweep(&pool, 20).await {
            Ok((_, 0)) => {}
            Ok((_, failed)) => tracing::warn!(failed, "worker_project_deletion_retry_pending"),
            Err(error) => tracing::warn!(error = %error, "worker_project_deletion_sweep_failed"),
        }
        // Delete unreviewed documents past their retention (#257). Always on: with
        // upload disabled it deletes nothing new but lets leftovers expire. Logs a
        // stable code only, never document, hash or user identifiers.
        if document_store::sweep_expired(&pool).await.is_err() {
            tracing::warn!(
                code = "document_sweep_failed",
                "worker_document_sweep_failed"
            );
        }
        match jobs::claim(&pool, &kinds, settings.lease).await {
            Ok(Some(job)) => run_one(&pool, &registry, &settings, job).await,
            Ok(None) => idle(&settings, &mut shutdown).await,
            Err(error) => {
                tracing::warn!(error = %error, "worker_claim_failed");
                idle(&settings, &mut shutdown).await;
            }
        }
    }
    tracing::info!("worker_stopped");
}

async fn idle(settings: &Settings, shutdown: &mut watch::Receiver<bool>) {
    tokio::select! {
        _ = tokio::time::sleep(settings.idle_poll) => {}
        _ = shutdown.changed() => {}
    }
}

async fn run_one(pool: &PgPool, registry: &Registry, settings: &Settings, job: Claimed) {
    let (id, fence, attempt) = (job.id, job.fence, job.attempt);
    let kind = job.kind.clone();
    let Some(handler) = registry.handlers.get(&kind).cloned() else {
        return; // unreachable: claim filters by registered kinds
    };
    tracing::info!(job_id = %id, kind = %kind, attempt, "job_started");

    let work = handler(job);
    tokio::pin!(work);
    let mut beat = tokio::time::interval(settings.heartbeat);
    beat.tick().await;
    let result = loop {
        tokio::select! {
            result = &mut work => break Some(result),
            _ = beat.tick() => match jobs::heartbeat(pool, id, fence, settings.lease).await {
                Ok(Lease::Held { cancel: false }) => {}
                Ok(Lease::Held { cancel: true }) => {
                    let acknowledged = jobs::acknowledge_cancel(pool, id, fence).await.unwrap_or(false);
                    tracing::info!(job_id = %id, kind = %kind, acknowledged, "job_cancelled");
                    break None;
                }
                Ok(Lease::Lost) => {
                    tracing::warn!(job_id = %id, kind = %kind, "job_lease_lost");
                    break None;
                }
                Err(error) => tracing::warn!(job_id = %id, error = %error, "job_heartbeat_failed"),
            },
        }
    };

    match result {
        None => {}
        Some(Ok(())) => match jobs::complete(pool, id, fence).await {
            Ok(true) => tracing::info!(job_id = %id, kind = %kind, "job_succeeded"),
            Ok(false) => tracing::warn!(job_id = %id, kind = %kind, "job_stale_fence"),
            Err(error) => tracing::warn!(job_id = %id, error = %error, "job_complete_failed"),
        },
        Some(Err(JobError {
            code,
            wait: Some(after),
            ..
        })) => match jobs::defer(
            pool,
            id,
            fence,
            code,
            // 0을 돌려줘도 바로 다시 가져가며 헛돌지 않게 한다.
            after.max(settings.idle_poll),
            settings.max_wait,
        )
        .await
        {
            Ok(outcome) => tracing::info!(
                job_id = %id, kind = %kind, code, wait_secs = after.as_secs(),
                outcome = ?outcome, "job_deferred"
            ),
            Err(error) => tracing::warn!(job_id = %id, error = %error, "job_defer_failed"),
        },
        Some(Err(failure)) => {
            let delay = backoff(settings, attempt);
            match jobs::fail(pool, id, fence, failure.code, failure.retryable, delay).await {
                Ok(outcome) => tracing::warn!(
                    job_id = %id, kind = %kind, attempt, code = failure.code,
                    outcome = ?outcome, "job_failed"
                ),
                Err(error) => {
                    tracing::warn!(job_id = %id, error = %error, "job_fail_record_failed")
                }
            }
        }
    }
}
