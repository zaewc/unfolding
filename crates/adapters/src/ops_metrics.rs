//! Read-only aggregates for operational snapshots (#68): job queue health per kind
//! and AI spend per service over a recent window.
//!
//! Results hold kinds, service names, counts, durations and amounts only. No query
//! here selects payloads, error text, identifiers of users, projects or accounts.

use std::time::Duration;

use sqlx::PgPool;

/// Queue health of one job kind. Counts of finished jobs cover the window.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct JobKindStats {
    pub kind: String,
    /// Queued now and due to run.
    pub queued: i64,
    /// Age in seconds of the oldest due queued job; `None` when none is due.
    pub oldest_queued_secs: Option<f64>,
    pub running: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub cancelled: i64,
    /// Enqueue-to-finish time of jobs that succeeded in the window, in milliseconds.
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
}

/// AI spend of one service over the window. A call counts when it settled in the
/// window, or started in it and is still reserved.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AiServiceSpend {
    pub service: String,
    pub calls: i64,
    /// Calls that ended with a provider or transport error kind.
    pub failed_calls: i64,
    /// Calls whose cost is unknown and counted at the reserved amount.
    pub unconfirmed_calls: i64,
    /// Same accounting as the budget: settled amount, else the reserved amount.
    pub micro_credits: i64,
}

/// Per-kind queue health. Kinds with no live job and no finish in the window are
/// omitted.
pub async fn job_stats(pool: &PgPool, window: Duration) -> Result<Vec<JobKindStats>, sqlx::Error> {
    sqlx::query_as::<_, JobKindStats>(
        r#"SELECT kind,
                  count(*) FILTER (WHERE state = 'queued' AND run_at <= now()) AS queued,
                  extract(epoch FROM now() - min(run_at)
                      FILTER (WHERE state = 'queued' AND run_at <= now()))::float8
                      AS oldest_queued_secs,
                  count(*) FILTER (WHERE state = 'running') AS running,
                  count(*) FILTER (WHERE state = 'succeeded' AND recent) AS succeeded,
                  count(*) FILTER (WHERE state = 'failed' AND recent) AS failed,
                  count(*) FILTER (WHERE state = 'cancelled' AND recent) AS cancelled,
                  (percentile_cont(0.5) WITHIN GROUP (ORDER BY latency_ms)
                      FILTER (WHERE state = 'succeeded' AND recent))::float8 AS p50_ms,
                  (percentile_cont(0.95) WITHIN GROUP (ORDER BY latency_ms)
                      FILTER (WHERE state = 'succeeded' AND recent))::float8 AS p95_ms
           FROM (
               SELECT kind, state, run_at,
                      finished_at >= now() - $1::float8 * interval '1 second' AS recent,
                      (extract(epoch FROM finished_at - created_at) * 1000)::float8 AS latency_ms
               FROM jobs
               WHERE state IN ('queued', 'running')
                  OR finished_at >= now() - $1::float8 * interval '1 second'
           ) AS j
           GROUP BY kind
           ORDER BY kind"#,
    )
    .bind(window.as_secs_f64())
    .fetch_all(pool)
    .await
}

/// Per-service AI spend over the window.
pub async fn ai_spend(pool: &PgPool, window: Duration) -> Result<Vec<AiServiceSpend>, sqlx::Error> {
    sqlx::query_as::<_, AiServiceSpend>(
        r#"SELECT service,
                  count(*) AS calls,
                  count(*) FILTER (WHERE error_kind IS NOT NULL) AS failed_calls,
                  count(*) FILTER (WHERE state = 'unconfirmed') AS unconfirmed_calls,
                  COALESCE(sum(COALESCE(micro_credits, reserved_micro_credits, 0)), 0)::int8
                      AS micro_credits
           FROM ai_usage
           WHERE COALESCE(settled_at, started_at) >= now() - $1::float8 * interval '1 second'
           GROUP BY service
           ORDER BY service"#,
    )
    .bind(window.as_secs_f64())
    .fetch_all(pool)
    .await
}
