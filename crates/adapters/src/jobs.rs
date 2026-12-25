//! PostgreSQL job queue: idempotent enqueue, priority claim with
//! `FOR UPDATE SKIP LOCKED`, leases with fencing, retry with backoff and a
//! terminal `failed` state as the dead letter.
//!
//! Guarantees: a job is held by at most one live lease, and only the holder of
//! the current fence can heartbeat, complete or fail it. Work itself may run
//! more than once (a worker can stall past its lease), so handlers publish
//! results idempotently and check the fence before publishing.

use std::time::Duration;

use serde_json::Value;
use sqlx::types::Uuid;
use sqlx::{PgExecutor, PgPool};

/// A job to enqueue.
#[derive(Debug, Clone)]
pub struct NewJob {
    pub kind: String,
    pub project_id: Option<Uuid>,
    /// Same (kind, key) as a queued, running or succeeded job: enqueue is a no-op.
    pub dedupe_key: Option<String>,
    pub payload: Value,
    pub priority: i16,
    pub max_attempts: i32,
    /// The user this job works for; account deletion cancels and removes it.
    pub owner_id: Option<Uuid>,
}

impl NewJob {
    pub fn new(kind: impl Into<String>, payload: Value) -> Self {
        Self {
            kind: kind.into(),
            project_id: None,
            dedupe_key: None,
            payload,
            priority: 0,
            max_attempts: 5,
            owner_id: None,
        }
    }
}

/// A claimed job. `fence` must accompany every later state change.
#[derive(Debug, Clone)]
pub struct Claimed {
    pub id: Uuid,
    pub kind: String,
    pub project_id: Option<Uuid>,
    pub payload: Value,
    pub attempt: i32,
    pub fence: i64,
}

/// Result of a heartbeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lease {
    /// Still the owner; `cancel` asks the handler to stop early.
    Held { cancel: bool },
    /// Another claim or a state change took the job; stop and publish nothing.
    Lost,
}

/// Whether a failure leaves the job for another attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailOutcome {
    Retrying,
    DeadLettered,
    /// A cancellation was requested, so the job ended `cancelled` instead of retrying.
    Cancelled,
    /// The fence was stale; nothing changed.
    Lost,
}

fn secs(d: Duration) -> f64 {
    d.as_secs_f64()
}

/// Inserts a job, or returns `None` when the dedupe key is already live or done. Takes a
/// pool, or a transaction when the job must commit together with a check.
pub async fn enqueue(
    executor: impl PgExecutor<'_>,
    job: &NewJob,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"INSERT INTO jobs (kind, project_id, dedupe_key, payload, priority, max_attempts, owner_id)
           VALUES ($1, $2, $3, $4, $5, $6, $7)
           ON CONFLICT (kind, dedupe_key)
               WHERE dedupe_key IS NOT NULL AND state IN ('queued', 'running', 'succeeded')
               DO NOTHING
           RETURNING id"#,
        job.kind,
        job.project_id,
        job.dedupe_key,
        job.payload,
        job.priority,
        job.max_attempts,
        job.owner_id,
    )
    .fetch_optional(executor)
    .await
}

/// The newest job of a kind for one Project, as its owner may see it (#69).
#[derive(Debug, Clone, PartialEq)]
pub struct Latest {
    pub payload: Value,
    /// `queued`, `running`, `succeeded`, `failed` or `cancelled`.
    pub state: String,
    pub cancel_requested: bool,
    /// The last failure or wait code; it stays set after a later attempt starts.
    pub last_error: Option<String>,
    /// When a delayed queued job runs again (UTC, RFC 3339). `None` once it is due.
    pub resumes_at: Option<String>,
}

/// Newest job of `kind` that `owner` started for this Project at `generation` (its payload
/// holds the generation). Jobs from before a block or reconnection are not returned.
pub async fn latest(
    pool: &PgPool,
    kind: &str,
    owner: Uuid,
    project: Uuid,
    generation: i64,
) -> Result<Option<Latest>, sqlx::Error> {
    sqlx::query_as!(
        Latest,
        r#"SELECT payload, state, cancel_requested, last_error,
                  CASE WHEN state = 'queued' AND run_at > now()
                       THEN to_char(run_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
                  END AS resumes_at
           FROM jobs
           WHERE owner_id = $1 AND project_id = $2 AND kind = $3
             AND payload->'generation' = to_jsonb($4::bigint)
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
        owner,
        project,
        kind,
        generation,
    )
    .fetch_optional(pool)
    .await
}

/// Claims the most urgent runnable job of the given kinds: queued and due, or
/// running with an expired lease and attempts left.
pub async fn claim(
    pool: &PgPool,
    kinds: &[String],
    lease: Duration,
) -> Result<Option<Claimed>, sqlx::Error> {
    let row = sqlx::query!(
        r#"UPDATE jobs SET state = 'running', attempts = attempts + 1, fence = fence + 1,
                  lease_until = now() + $2::float8 * interval '1 second', updated_at = now()
           WHERE id = (
               SELECT id FROM jobs
               WHERE kind = ANY($1)
                 AND NOT cancel_requested
                 AND (wait_deadline IS NULL OR wait_deadline > now())
                 AND ((state = 'queued' AND run_at <= now())
                   OR (state = 'running' AND lease_until < now() AND attempts < max_attempts))
               ORDER BY priority DESC, run_at, created_at
               FOR UPDATE SKIP LOCKED
               LIMIT 1)
           RETURNING id, kind, project_id, payload, attempts, fence"#,
        kinds,
        secs(lease),
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| Claimed {
        id: r.id,
        kind: r.kind,
        project_id: r.project_id,
        payload: r.payload,
        attempt: r.attempts,
        fence: r.fence,
    }))
}

/// Extends the lease if `fence` still owns the job.
pub async fn heartbeat(
    pool: &PgPool,
    id: Uuid,
    fence: i64,
    lease: Duration,
) -> Result<Lease, sqlx::Error> {
    let cancel = sqlx::query_scalar!(
        r#"UPDATE jobs SET lease_until = now() + $3::float8 * interval '1 second', updated_at = now()
           WHERE id = $1 AND fence = $2 AND state = 'running'
           RETURNING cancel_requested"#,
        id,
        fence,
        secs(lease),
    )
    .fetch_optional(pool)
    .await?;
    Ok(cancel.map_or(Lease::Lost, |cancel| Lease::Held { cancel }))
}

/// Marks the job succeeded. `false` means the fence was stale: do not publish.
pub async fn complete(pool: &PgPool, id: Uuid, fence: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        r#"UPDATE jobs SET state = 'succeeded', lease_until = NULL, finished_at = now(), updated_at = now()
           WHERE id = $1 AND fence = $2 AND state = 'running'"#,
        id,
        fence,
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Records a failure. Retries after `retry_in` while attempts remain, else
/// dead-letters (`failed`). A job with a cancellation request ends `cancelled` rather than
/// being requeued, since `claim` skips cancel-requested rows. `error` is a short code, never user data or secrets.
pub async fn fail(
    pool: &PgPool,
    id: Uuid,
    fence: i64,
    error: &str,
    retryable: bool,
    retry_in: Duration,
) -> Result<FailOutcome, sqlx::Error> {
    let state = sqlx::query_scalar!(
        r#"UPDATE jobs SET
               state = CASE WHEN $4 AND attempts < max_attempts
                            THEN (CASE WHEN cancel_requested THEN 'cancelled' ELSE 'queued' END)
                            ELSE 'failed' END,
               run_at = CASE WHEN $4 AND attempts < max_attempts AND NOT cancel_requested
                             THEN now() + $5::float8 * interval '1 second' ELSE run_at END,
               finished_at = CASE WHEN $4 AND attempts < max_attempts AND NOT cancel_requested
                                  THEN NULL ELSE now() END,
               lease_until = NULL, last_error = $3, updated_at = now()
           WHERE id = $1 AND fence = $2 AND state = 'running'
           RETURNING state"#,
        id,
        fence,
        error,
        retryable,
        secs(retry_in),
    )
    .fetch_optional(pool)
    .await?;
    Ok(match state.as_deref() {
        Some("queued") => FailOutcome::Retrying,
        Some("cancelled") => FailOutcome::Cancelled,
        Some(_) => FailOutcome::DeadLettered,
        None => FailOutcome::Lost,
    })
}

/// [`defer`]의 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeferOutcome {
    Deferred,
    /// 대기 상한을 넘어 `failed`로 끝냈다. `last_error`는 마지막 대기 사유다.
    Expired,
    Cancelled,
    /// fence가 낡아 아무것도 바꾸지 않았다.
    Lost,
}

/// 한도 대기: 이번 시도를 되돌리고 `after` 뒤에 다시 실행한다. 사유(`last_error`)와
/// 재개 시각(`run_at`)이 사용자 안내의 근거다. 대기는 시도 횟수를 쓰지 않으므로
/// 생성 후 `max_age`가 지나면 실패로 끝낸다. 취소 요청이 있으면 취소만 한다.
pub async fn defer(
    pool: &PgPool,
    id: Uuid,
    fence: i64,
    reason: &str,
    after: Duration,
    max_age: Duration,
) -> Result<DeferOutcome, sqlx::Error> {
    let state = sqlx::query_scalar!(
        r#"UPDATE jobs SET
               state = CASE WHEN cancel_requested THEN 'cancelled'
                            WHEN created_at + $5::float8 * interval '1 second' <= now() THEN 'failed'
                            ELSE 'queued' END,
               finished_at = CASE WHEN cancel_requested
                                    OR created_at + $5::float8 * interval '1 second' <= now()
                                  THEN now() END,
               attempts = CASE WHEN cancel_requested THEN attempts
                               ELSE GREATEST(attempts - 1, 0) END,
               run_at = CASE WHEN cancel_requested THEN run_at
                             ELSE now() + $4::float8 * interval '1 second' END,
               last_error = CASE WHEN cancel_requested THEN last_error ELSE $3 END,
               wait_deadline = created_at + $5::float8 * interval '1 second',
               lease_until = NULL, updated_at = now()
           WHERE id = $1 AND fence = $2 AND state = 'running'
           RETURNING state"#,
        id,
        fence,
        reason,
        secs(after),
        secs(max_age),
    )
    .fetch_optional(pool)
    .await?;
    Ok(match state.as_deref() {
        Some("queued") => DeferOutcome::Deferred,
        Some("cancelled") => DeferOutcome::Cancelled,
        Some(_) => DeferOutcome::Expired,
        None => DeferOutcome::Lost,
    })
}

/// Cancels a queued job immediately, or asks a running one to stop (seen on its
/// next heartbeat). Returns `false` for finished or unknown jobs.
pub async fn cancel(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query!(
        r#"UPDATE jobs SET
               state = CASE WHEN state = 'queued' THEN 'cancelled' ELSE state END,
               finished_at = CASE WHEN state = 'queued' THEN now() ELSE finished_at END,
               cancel_requested = true, updated_at = now()
           WHERE id = $1 AND state IN ('queued', 'running')"#,
        id,
    )
    .execute(pool)
    .await?;
    Ok(changed.rows_affected() == 1)
}

/// Dead-letters running jobs whose lease expired with no attempts left, and
/// finishes expired jobs whose cancellation was requested. 대기열에서 대기 마감이 지난 job은
/// 마지막 대기 사유를 남기고 실패로 끝낸다. Returns rows changed.
pub async fn reap_expired(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let reaped = sqlx::query!(
        r#"UPDATE jobs SET
               state = CASE WHEN cancel_requested THEN 'cancelled' ELSE 'failed' END,
               last_error = CASE WHEN cancel_requested OR state = 'queued' THEN last_error
                                 ELSE 'lease_expired' END,
               lease_until = NULL, finished_at = now(), updated_at = now()
           WHERE (state = 'running' AND lease_until < now()
                  AND (attempts >= max_attempts OR cancel_requested OR wait_deadline <= now()))
              OR (state = 'queued' AND wait_deadline <= now())"#,
    )
    .execute(pool)
    .await?;
    Ok(reaped.rows_affected())
}

/// Finishes a running job whose cancellation was requested, if `fence` still owns it.
pub async fn acknowledge_cancel(pool: &PgPool, id: Uuid, fence: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        r#"UPDATE jobs SET state = 'cancelled', lease_until = NULL, finished_at = now(), updated_at = now()
           WHERE id = $1 AND fence = $2 AND state = 'running' AND cancel_requested"#,
        id,
        fence,
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}
