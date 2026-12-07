//! Job queue invariants: no double execution under concurrent claims, fencing
//! after lease expiry, retry and dead letter, cancellation, priority, dedupe.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use unfolding_adapters::db;
use unfolding_adapters::jobs::{self, DeferOutcome, FailOutcome, Lease, NewJob};

const LEASE: Duration = Duration::from_secs(60);

fn kinds() -> Vec<String> {
    vec!["test".into()]
}

async fn expire_leases(pool: &PgPool) {
    sqlx::query(
        "UPDATE jobs SET lease_until = now() - interval '1 second' WHERE state = 'running'",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn concurrent_workers_claim_each_job_exactly_once(pool: PgPool) {
    for i in 0..20 {
        jobs::enqueue(&pool, &NewJob::new("test", json!({ "i": i })))
            .await
            .unwrap();
    }
    let workers: Vec<_> = (0..8)
        .map(|_| {
            let pool = pool.clone();
            tokio::spawn(async move {
                let mut mine = Vec::new();
                while let Some(job) = jobs::claim(&pool, &kinds(), LEASE).await.unwrap() {
                    mine.push(job.id);
                }
                mine
            })
        })
        .collect();
    let mut all = Vec::new();
    for w in workers {
        all.extend(w.await.unwrap());
    }
    let unique: HashSet<_> = all.iter().collect();
    assert_eq!(all.len(), 20, "every job claimed");
    assert_eq!(unique.len(), 20, "no job claimed twice");
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn expired_lease_is_reclaimed_and_old_fence_cannot_publish(pool: PgPool) {
    jobs::enqueue(&pool, &NewJob::new("test", json!({})))
        .await
        .unwrap();
    let first = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());

    expire_leases(&pool).await;
    let second = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert_eq!(second.id, first.id);
    assert!(second.fence > first.fence);

    assert_eq!(
        jobs::heartbeat(&pool, first.id, first.fence, LEASE)
            .await
            .unwrap(),
        Lease::Lost
    );
    assert!(!jobs::complete(&pool, first.id, first.fence).await.unwrap());
    assert_eq!(
        jobs::fail(&pool, first.id, first.fence, "x", true, Duration::ZERO)
            .await
            .unwrap(),
        FailOutcome::Lost
    );
    assert!(
        jobs::complete(&pool, second.id, second.fence)
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn failures_retry_then_dead_letter(pool: PgPool) {
    let mut job = NewJob::new("test", json!({}));
    job.max_attempts = 2;
    jobs::enqueue(&pool, &job).await.unwrap();

    let a = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    let delayed = jobs::fail(
        &pool,
        a.id,
        a.fence,
        "boom",
        true,
        Duration::from_secs(3600),
    )
    .await
    .unwrap();
    assert_eq!(delayed, FailOutcome::Retrying);
    assert!(
        jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none(),
        "backoff delays the retry"
    );

    sqlx::query("UPDATE jobs SET run_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    let b = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert_eq!(b.attempt, 2);
    let last = jobs::fail(&pool, b.id, b.fence, "boom", true, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(last, FailOutcome::DeadLettered);
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn non_retryable_failure_dead_letters_at_once(pool: PgPool) {
    jobs::enqueue(&pool, &NewJob::new("test", json!({})))
        .await
        .unwrap();
    let a = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    let outcome = jobs::fail(&pool, a.id, a.fence, "invalid", false, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(outcome, FailOutcome::DeadLettered);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn expired_lease_without_attempts_left_is_reaped(pool: PgPool) {
    let mut job = NewJob::new("test", json!({}));
    job.max_attempts = 1;
    jobs::enqueue(&pool, &job).await.unwrap();
    jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    expire_leases(&pool).await;
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());
    assert_eq!(jobs::reap_expired(&pool).await.unwrap(), 1);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn cancellation_stops_queued_and_signals_running(pool: PgPool) {
    let queued = jobs::enqueue(&pool, &NewJob::new("test", json!({})))
        .await
        .unwrap()
        .unwrap();
    assert!(jobs::cancel(&pool, queued).await.unwrap());
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());

    jobs::enqueue(&pool, &NewJob::new("test", json!({})))
        .await
        .unwrap();
    let running = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert!(jobs::cancel(&pool, running.id).await.unwrap());
    assert_eq!(
        jobs::heartbeat(&pool, running.id, running.fence, LEASE)
            .await
            .unwrap(),
        Lease::Held { cancel: true }
    );
    expire_leases(&pool).await;
    assert!(
        jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none(),
        "cancelled work is not reclaimed"
    );
    assert_eq!(jobs::reap_expired(&pool).await.unwrap(), 1);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn higher_priority_and_matching_kind_first(pool: PgPool) {
    let mut low = NewJob::new("test", json!({ "p": "low" }));
    low.priority = 0;
    let mut high = NewJob::new("test", json!({ "p": "high" }));
    high.priority = 10;
    jobs::enqueue(&pool, &low).await.unwrap();
    jobs::enqueue(&pool, &high).await.unwrap();
    jobs::enqueue(&pool, &NewJob::new("other", json!({})))
        .await
        .unwrap();

    let first = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert_eq!(first.payload["p"], "high");
    let second = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert_eq!(second.payload["p"], "low");
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn dedupe_key_blocks_live_and_done_but_not_failed(pool: PgPool) {
    let mut job = NewJob::new("test", json!({}));
    job.dedupe_key = Some("project:sha:v1".into());
    job.max_attempts = 1;
    assert!(jobs::enqueue(&pool, &job).await.unwrap().is_some());
    assert!(
        jobs::enqueue(&pool, &job).await.unwrap().is_none(),
        "queued"
    );

    let a = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert!(
        jobs::enqueue(&pool, &job).await.unwrap().is_none(),
        "running"
    );
    jobs::fail(&pool, a.id, a.fence, "boom", false, Duration::ZERO)
        .await
        .unwrap();
    assert!(
        jobs::enqueue(&pool, &job).await.unwrap().is_some(),
        "failed key can run again"
    );

    let b = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert!(jobs::complete(&pool, b.id, b.fence).await.unwrap());
    assert!(
        jobs::enqueue(&pool, &job).await.unwrap().is_none(),
        "succeeded"
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn deferred_job_keeps_its_attempts_until_the_wait_limit(pool: PgPool) {
    let mut job = NewJob::new("test", json!({}));
    job.max_attempts = 1;
    jobs::enqueue(&pool, &job).await.unwrap();
    let hour = Duration::from_secs(3600);
    let defer = async |id, fence, reason: &str, max_age| {
        jobs::defer(&pool, id, fence, reason, hour, max_age)
            .await
            .unwrap()
    };
    let stored = async || -> (String, i32, String) {
        sqlx::query_as("SELECT state, attempts, last_error FROM jobs")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let due = async || {
        sqlx::query("UPDATE jobs SET state = 'queued', finished_at = NULL, run_at = now(), wait_deadline = NULL")
            .execute(&pool)
            .await
            .unwrap();
    };

    let first = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert_eq!(
        defer(first.id, first.fence, "ai_budget_wait", hour).await,
        DeferOutcome::Deferred
    );
    // 재개 시각 전에는 가져가지 않는다.
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());
    assert_eq!(
        stored().await,
        ("queued".into(), 0, "ai_budget_wait".into())
    );

    due().await;
    let second = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert_eq!(second.attempt, 1);
    assert_eq!(
        defer(first.id, first.fence, "x", hour).await,
        DeferOutcome::Lost
    );
    // 상한이 지난 job은 사유를 남기고 실패한다.
    assert_eq!(
        defer(second.id, second.fence, "ai_lane_busy", Duration::ZERO).await,
        DeferOutcome::Expired
    );
    assert_eq!(stored().await, ("failed".into(), 0, "ai_lane_busy".into()));

    // 실행 중 취소를 요청한 job은 대기 사유와 시도 횟수를 바꾸지 않고 취소한다.
    due().await;
    let third = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert!(jobs::cancel(&pool, third.id).await.unwrap());
    assert_eq!(
        defer(third.id, third.fence, "x", hour).await,
        DeferOutcome::Cancelled
    );
    assert_eq!(
        stored().await,
        ("cancelled".into(), 1, "ai_lane_busy".into())
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_job_past_its_wait_deadline_never_starts_again(pool: PgPool) {
    jobs::enqueue(&pool, &NewJob::new("test", json!({})))
        .await
        .unwrap();
    let job = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    let hour = Duration::from_secs(3600);
    jobs::defer(&pool, job.id, job.fence, "ai_budget_wait", hour, hour)
        .await
        .unwrap();
    // 재개 시각과 마감이 모두 지난 뒤에 워커가 돌아온 상황.
    sqlx::query("UPDATE jobs SET run_at = now(), wait_deadline = now()")
        .execute(&pool)
        .await
        .unwrap();
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());
    assert_eq!(jobs::reap_expired(&pool).await.unwrap(), 1);
    let stored: (String, String) = sqlx::query_as("SELECT state, last_error FROM jobs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, ("failed".into(), "ai_budget_wait".into()));
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_retryable_failure_after_a_cancel_request_ends_cancelled(pool: PgPool) {
    jobs::enqueue(&pool, &NewJob::new("test", json!({})))
        .await
        .unwrap();
    let a = jobs::claim(&pool, &kinds(), LEASE).await.unwrap().unwrap();
    assert!(jobs::cancel(&pool, a.id).await.unwrap());
    let outcome = jobs::fail(&pool, a.id, a.fence, "boom", true, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(outcome, FailOutcome::Cancelled);
    let (state, finished): (String, bool) =
        sqlx::query_as("SELECT state, finished_at IS NOT NULL FROM jobs WHERE id = $1")
            .bind(a.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((state.as_str(), finished), ("cancelled", true));
    assert!(jobs::claim(&pool, &kinds(), LEASE).await.unwrap().is_none());
}
