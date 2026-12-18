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
                for code in job_alerts(&s) {
                    tracing::warn!(code, kind = %s.kind, "ops_alert");
                }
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
                for code in ai_alerts(&s) {
                    tracing::warn!(code, service = %s.service, "ops_alert");
                }
            }
        }
        Err(_) => tracing::warn!(code = "ai_snapshot_failed", "ops_snapshot_failed"),
    }
}

/// A queue whose oldest due job has waited this long is stuck or under-provisioned.
pub const ALERT_OLDEST_QUEUED_SECS: f64 = 600.0;
/// Failed share of finished jobs (or AI calls) that raises an alert.
pub const ALERT_FAILURE_RATE: f64 = 0.5;
/// Fewer finished jobs or calls than this in the window are too few to judge a rate.
pub const ALERT_MIN_SAMPLES: i64 = 5;

/// Stable alert codes; a collector matches on `code`, never on free text.
pub fn job_alerts(s: &ops_metrics::JobKindStats) -> Vec<&'static str> {
    let mut codes = Vec::new();
    if s.oldest_queued_secs.unwrap_or(0.0) >= ALERT_OLDEST_QUEUED_SECS {
        codes.push("job_queue_stalled");
    }
    let finished = s.succeeded + s.failed;
    if finished >= ALERT_MIN_SAMPLES && failure_rate(s.failed, finished) >= ALERT_FAILURE_RATE {
        codes.push("job_failure_rate_high");
    }
    codes
}

/// Alert codes for one AI service's spend window.
pub fn ai_alerts(s: &ops_metrics::AiServiceSpend) -> Vec<&'static str> {
    let mut codes = Vec::new();
    if s.calls >= ALERT_MIN_SAMPLES && failure_rate(s.failed_calls, s.calls) >= ALERT_FAILURE_RATE {
        codes.push("ai_failure_rate_high");
    }
    if s.unconfirmed_calls > 0 {
        codes.push("ai_cost_unconfirmed");
    }
    codes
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

    fn job(oldest: Option<f64>, ok: i64, failed: i64) -> ops_metrics::JobKindStats {
        ops_metrics::JobKindStats {
            kind: "k".into(),
            queued: 0,
            oldest_queued_secs: oldest,
            running: 0,
            succeeded: ok,
            failed,
            cancelled: 0,
            p50_ms: None,
            p95_ms: None,
        }
    }

    #[test]
    fn job_alerts_need_a_stall_or_enough_failures() {
        assert!(job_alerts(&job(Some(5.0), 10, 1)).is_empty());
        assert_eq!(job_alerts(&job(Some(600.0), 0, 0)), ["job_queue_stalled"]);
        assert_eq!(job_alerts(&job(None, 2, 3)), ["job_failure_rate_high"]);
        // Too few finished jobs to call a rate.
        assert!(job_alerts(&job(None, 0, 4)).is_empty());
    }

    #[test]
    fn ai_alerts_flag_failures_and_unconfirmed_costs() {
        let s = |calls, failed, unconfirmed| ops_metrics::AiServiceSpend {
            service: "s".into(),
            calls,
            failed_calls: failed,
            unconfirmed_calls: unconfirmed,
            micro_credits: 0,
        };
        assert!(ai_alerts(&s(10, 1, 0)).is_empty());
        assert_eq!(
            ai_alerts(&s(10, 5, 1)),
            ["ai_failure_rate_high", "ai_cost_unconfirmed"]
        );
        assert!(ai_alerts(&s(3, 3, 0)).is_empty());
    }

    #[test]
    fn per_hour_scales_the_window() {
        assert_eq!(per_hour(250, Duration::from_secs(15 * 60)), 1000.0);
        assert_eq!(per_hour(5, Duration::ZERO), 0.0);
    }
}
