//! Operational snapshot aggregates (#68): queue health per kind and AI spend per
//! service, limited to the window.

use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use unfolding_adapters::db;
use unfolding_adapters::jobs::{self, NewJob};
use unfolding_adapters::ops_metrics::{self, AiServiceSpend};

const WINDOW: Duration = Duration::from_secs(15 * 60);

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn job_stats_count_live_and_recent_jobs_per_kind(pool: PgPool) {
    for i in 0..4 {
        jobs::enqueue(&pool, &NewJob::new("snap", json!({ "i": i })))
            .await
            .unwrap();
    }
    let kinds = vec!["snap".to_string()];
    let lease = Duration::from_secs(60);
    let done = jobs::claim(&pool, &kinds, lease).await.unwrap().unwrap();
    assert!(jobs::complete(&pool, done.id, done.fence).await.unwrap());
    jobs::claim(&pool, &kinds, lease).await.unwrap().unwrap();
    // A failure long before the window must not count.
    sqlx::query(
        "INSERT INTO jobs (kind, state, finished_at) VALUES ('snap', 'failed', now() - interval '1 day')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let stats = ops_metrics::job_stats(&pool, WINDOW).await.unwrap();
    assert_eq!(stats.len(), 1);
    let s = &stats[0];
    assert_eq!(s.kind, "snap");
    assert_eq!((s.queued, s.running), (2, 1));
    assert_eq!((s.succeeded, s.failed, s.cancelled), (1, 0, 0));
    assert!(s.oldest_queued_secs.is_some_and(|age| age >= 0.0));
    assert!(s.p50_ms.is_some_and(|ms| ms >= 0.0));
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn ai_spend_uses_budget_accounting_within_the_window(pool: PgPool) {
    sqlx::query(
        r#"INSERT INTO ai_usage (account, service, call_id, job_id, model, state,
                                 micro_credits, reserved_micro_credits, error_kind,
                                 started_at, settled_at, expires_at)
           VALUES ('a', 'lesson', '1', 'j1', 'm', 'confirmed', 30, 50, NULL,
                   now(), now(), NULL),
                  ('a', 'lesson', '2', 'j2', 'm', 'unconfirmed', NULL, 40, 'timeout',
                   now(), now(), NULL),
                  ('a', 'lesson', '3', 'j3', 'm', 'reserved', NULL, 20, NULL,
                   now(), NULL, now() + interval '1 hour'),
                  ('a', 'lesson', '4', 'j4', 'm', 'confirmed', 999, 999, NULL,
                   now() - interval '1 day', now() - interval '1 day', NULL)"#,
    )
    .execute(&pool)
    .await
    .unwrap();

    let spend = ops_metrics::ai_spend(&pool, WINDOW).await.unwrap();
    assert_eq!(
        spend,
        [AiServiceSpend {
            service: "lesson".into(),
            calls: 3,
            failed_calls: 1,
            unconfirmed_calls: 1,
            micro_credits: 90,
        }]
    );
}
