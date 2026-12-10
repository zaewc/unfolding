//! Periodic operational snapshot (#68), emitted as structured log events in worker
//! mode: job queue health per kind (`job_queue_snapshot`) and AI spend per service
//! (`ai_spend_snapshot`). A log pipeline can turn these into latency, failure-rate
//! and credit-burn metrics; which backend and alert channel to use is still open.
//!
//! Events carry kinds, service names, counts, durations and amounts only, never
//! payloads, error text, user, project, account or session identifiers. A failed
//! query is logged with a stable code and retried at the next tick. Several
//! replicas emit duplicate snapshots; consumers aggregate with `max`, not `sum`.

use std::time::Duration;

use tokio::sync::watch;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::ops_metrics;

/// How often a snapshot is taken.
pub const INTERVAL: Duration = Duration::from_secs(60);
/// The look-back for finished jobs and AI spend.
pub const WINDOW: Duration = Duration::from_secs(15 * 60);

/// Takes one snapshot and logs it.
pub async fn emit_once(pool: &PgPool, window: Duration) {
    let window_secs = window.as_secs();
    match ops_metrics::job_stats(pool, window).await {
        Ok(stats) => {
            for s in stats {
                let finished = s.succeeded + s.failed;
                tracing::info!(
                    kind = %s.kind,
                    window_secs,
                    queued = s.queued,
                    oldest_queued_secs = s.oldest_queued_secs.unwrap_or(0.0),
                    running = s.running,
                    succeeded = s.succeeded,
                    failed = s.failed,
                    cancelled = s.cancelled,
                    failure_rate = failure_rate(s.failed, finished),
                    p50_ms = s.p50_ms.unwrap_or(0.0),
                    p95_ms = s.p95_ms.unwrap_or(0.0),
                    "job_queue_snapshot"
                );
            }
        }
        Err(_) => tracing::warn!(code = "job_snapshot_failed", "ops_snapshot_failed"),
    }
    match ops_metrics::ai_spend(pool, window).await {
        Ok(spend) => {
            for s in spend {
                tracing::info!(
                    service = %s.service,
                    window_secs,
                    calls = s.calls,
                    failed_calls = s.failed_calls,
                    unconfirmed_calls = s.unconfirmed_calls,
                    micro_credits = s.micro_credits,
                    micro_credits_per_hour = per_hour(s.micro_credits, window),
                    "ai_spend_snapshot"
                );
            }
        }
        Err(_) => tracing::warn!(code = "ai_snapshot_failed", "ops_snapshot_failed"),
    }
}

/// Failed share of finished jobs; 0 when nothing finished. Cancellations are left
/// out: they are a user's choice, not a failure.
pub fn failure_rate(failed: i64, finished: i64) -> f64 {
    if finished <= 0 {
        0.0
    } else {
        failed as f64 / finished as f64
    }
}

/// Spend in the window scaled to one hour.
pub fn per_hour(amount: i64, window: Duration) -> f64 {
    let secs = window.as_secs_f64();
    if secs <= 0.0 {
        0.0
    } else {
        amount as f64 * 3600.0 / secs
    }
}

/// Emits a snapshot every `interval` until `shutdown` turns true.
pub async fn run(pool: PgPool, interval: Duration, mut shutdown: watch::Receiver<bool>) {
    while !*shutdown.borrow() {
        emit_once(&pool, WINDOW).await;
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            // A dropped sender also ends the loop instead of spinning.
            changed = shutdown.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_rate_ignores_empty_windows() {
        assert_eq!(failure_rate(0, 0), 0.0);
        assert_eq!(failure_rate(1, 4), 0.25);
    }

    #[test]
    fn per_hour_scales_the_window() {
        assert_eq!(per_hour(250, Duration::from_secs(15 * 60)), 1000.0);
        assert_eq!(per_hour(5, Duration::ZERO), 0.0);
    }
}
