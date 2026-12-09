//! Periodic cleanup of dead sessions and connection states (#412) against the real schema.

use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::watch;
use unfolding_adapters::connection_states::{Purpose, consume, issue};
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::purge;

async fn user(pool: &PgPool) -> sqlx::types::Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let sql = match table {
        "sessions" => "SELECT count(*) FROM sessions",
        _ => "SELECT count(*) FROM github_connection_states",
    };
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

/// A session that `purge_dead` removes: past its absolute expiry.
async fn expired_session(pool: &PgPool, user: sqlx::types::Uuid) {
    let id = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap()
        .session_id;
    sqlx::query(
        "UPDATE sessions SET created_at = now() - interval '3 days',
         expires_at = now() - interval '2 days' WHERE id = $1",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_run_removes_dead_rows_and_leaves_live_ones(pool: PgPool) {
    let owner = user(&pool).await;
    let live = sessions::issue(&pool, owner, Policy::default())
        .await
        .unwrap();
    let active = sessions::validate(&pool, &live.token, Policy::default())
        .await
        .unwrap()
        .unwrap();
    let kept = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    let spent = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    assert!(
        consume(&pool, active, "install", &spent)
            .await
            .unwrap()
            .is_some()
    );
    expired_session(&pool, owner).await;
    assert_eq!(
        (
            count(&pool, "sessions").await,
            count(&pool, "github_connection_states").await
        ),
        (2, 2)
    );

    purge::purge_once(&pool).await;

    assert_eq!(count(&pool, "sessions").await, 1);
    assert_eq!(count(&pool, "github_connection_states").await, 1);
    assert_eq!(
        consume(&pool, active, "install", &kept).await.unwrap(),
        Some(None),
        "the live state survives cleanup"
    );
    // Running it again, as a second replica would, removes nothing more.
    purge::purge_once(&pool).await;
    assert_eq!(count(&pool, "sessions").await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_failed_run_does_not_end_the_task_and_the_next_tick_recovers(pool: PgPool) {
    let owner = user(&pool).await;
    expired_session(&pool, owner).await;
    // Every sessions purge fails while the table is missing.
    sqlx::query("ALTER TABLE sessions RENAME TO sessions_away")
        .execute(&pool)
        .await
        .unwrap();
    let (stop, shutdown) = watch::channel(false);
    let task = tokio::spawn(purge::run(
        pool.clone(),
        Duration::from_millis(30),
        shutdown,
    ));
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(!task.is_finished(), "a failed run must not stop the task");

    sqlx::query("ALTER TABLE sessions_away RENAME TO sessions")
        .execute(&pool)
        .await
        .unwrap();
    let mut remaining = 1;
    for _ in 0..100 {
        remaining = count(&pool, "sessions").await;
        if remaining == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert_eq!(remaining, 0, "a later tick removes the dead session");

    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the task stops on shutdown")
        .unwrap();
}
