//! Worker loop against a real database: success, retry to dead letter, and
//! cancellation of a running handler.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use tokio::sync::watch;
use unfolding_adapters::jobs::{self, NewJob};
use unfolding_app::worker::{self, JobError, Registry, Settings};

fn fast() -> Settings {
    Settings {
        lease: Duration::from_secs(5),
        heartbeat: Duration::from_millis(50),
        idle_poll: Duration::from_millis(20),
        retry_base: Duration::from_millis(10),
        retry_max: Duration::from_millis(50),
        max_wait: Duration::from_secs(3600),
    }
}

async fn state(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT state FROM jobs LIMIT 1")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn wait_for(pool: &PgPool, want: &str) {
    for _ in 0..250 {
        if state(pool).await == want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("job never reached {want}; last state {}", state(pool).await);
}

async fn with_worker(pool: &PgPool, registry: Registry, until: &str) {
    let (stop, shutdown) = watch::channel(false);
    let handle = tokio::spawn(worker::run(pool.clone(), registry, fast(), shutdown));
    wait_for(pool, until).await;
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .expect("worker stops on shutdown")
        .unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn successful_handler_completes_the_job(pool: PgPool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    let seen = calls.clone();
    registry.register("ok", move |_job| {
        let seen = seen.clone();
        async move {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    });
    jobs::enqueue(&pool, &NewJob::new("ok", json!({})))
        .await
        .unwrap();
    with_worker(&pool, registry, "succeeded").await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn retryable_failures_end_in_dead_letter(pool: PgPool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    let seen = calls.clone();
    registry.register("flaky", move |_job| {
        let seen = seen.clone();
        async move {
            seen.fetch_add(1, Ordering::SeqCst);
            Err(JobError {
                code: "upstream_error",
                retryable: true,
                wait: None,
            })
        }
    });
    let mut job = NewJob::new("flaky", json!({}));
    job.max_attempts = 3;
    jobs::enqueue(&pool, &job).await.unwrap();
    with_worker(&pool, registry, "failed").await;
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_waiting_job_runs_again_without_using_an_attempt(pool: PgPool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    let seen = calls.clone();
    registry.register("budget", move |_job| {
        let seen = seen.clone();
        async move {
            if seen.fetch_add(1, Ordering::SeqCst) > 0 {
                return Ok(());
            }
            Err(JobError {
                code: "ai_budget_wait",
                retryable: false,
                wait: Some(Duration::ZERO),
            })
        }
    });
    let mut job = NewJob::new("budget", json!({}));
    job.max_attempts = 1;
    jobs::enqueue(&pool, &job).await.unwrap();
    with_worker(&pool, registry, "succeeded").await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn cancellation_stops_a_running_handler(pool: PgPool) {
    let finished = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    let done = finished.clone();
    registry.register("slow", move |_job| {
        let done = done.clone();
        async move {
            tokio::time::sleep(Duration::from_secs(30)).await;
            done.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    });
    let id = jobs::enqueue(&pool, &NewJob::new("slow", json!({})))
        .await
        .unwrap()
        .unwrap();
    let (stop, shutdown) = watch::channel(false);
    let handle = tokio::spawn(worker::run(pool.clone(), registry, fast(), shutdown));
    wait_for(&pool, "running").await;
    assert!(jobs::cancel(&pool, id).await.unwrap());
    wait_for(&pool, "cancelled").await;
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(finished.load(Ordering::SeqCst), 0, "handler was dropped");
}

#[test]
fn backoff_doubles_and_caps() {
    let s = Settings {
        retry_base: Duration::from_secs(5),
        retry_max: Duration::from_secs(60),
        ..Settings::default()
    };
    assert_eq!(worker::backoff(&s, 1), Duration::from_secs(5));
    assert_eq!(worker::backoff(&s, 3), Duration::from_secs(20));
    assert_eq!(worker::backoff(&s, 10), Duration::from_secs(60));
    assert_eq!(worker::backoff(&s, 0), Duration::from_secs(5));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn worker_sweeps_expired_documents_and_keeps_fresh_ones(pool: PgPool) {
    use unfolding_adapters::consent_store::PgConsentStore;
    use unfolding_adapters::credential_cipher::EnvelopeCipher;
    use unfolding_adapters::document_store::store;
    use unfolding_domain::consent::{Attestations, ConsentItem::Storage, ConsentStore, Gate};

    let user: sqlx::types::Uuid =
        sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    PgConsentStore::new(pool.clone())
        .grant_attested(user, Storage, "kr.v1", 1, Attestations::BOTH)
        .await
        .unwrap();
    let cipher = EnvelopeCipher::new("k1", vec![("k1".to_owned(), [7; 32])]).unwrap();
    let old = store(
        &pool,
        &cipher,
        Gate::default(),
        user,
        b"%PDF-1.7 old",
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    store(
        &pool,
        &cipher,
        Gate::default(),
        user,
        b"%PDF-1.7 new",
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    sqlx::query(
        "UPDATE document_versions SET expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(old.id)
    .execute(&pool)
    .await
    .unwrap();

    let (stop, shutdown) = watch::channel(false);
    let handle = tokio::spawn(worker::run(
        pool.clone(),
        Registry::default(),
        fast(),
        shutdown,
    ));
    let mut left = 2i64;
    for _ in 0..250 {
        left = sqlx::query_scalar("SELECT count(*) FROM document_versions")
            .fetch_one(&pool)
            .await
            .unwrap();
        if left == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    stop.send(true).unwrap();
    handle.await.unwrap();
    assert_eq!(left, 1);
    let old_left: i64 = sqlx::query_scalar("SELECT count(*) FROM document_versions WHERE id = $1")
        .bind(old.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(old_left, 0);
}
