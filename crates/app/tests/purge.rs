//! Periodic cleanup of dead sessions and connection states (#412) against the real schema.

use std::time::Duration;

use serde_json::json;
use sqlx::PgPool;
use tokio::sync::watch;
use unfolding_adapters::analysis_snapshots::{NewSnapshot, StageResult, publish};
use unfolding_adapters::connection_states::{Purpose, consume, issue};
use unfolding_adapters::project_names;
use unfolding_adapters::projects::{
    ConnectionState, ConnectionTransition, NewProject, create_project, transition_connection,
};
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

/// A suspended Project with one published snapshot, blocked `blocked_for` ago.
async fn blocked_project(
    pool: &PgPool,
    repository_id: i64,
    blocked_for: Duration,
) -> sqlx::types::Uuid {
    let owner = user(pool).await;
    let installation_id: sqlx::types::Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',20,30,'Organization','selected',true,true,'active',now())
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE SET account_id = 30
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration_id: sqlx::types::Uuid = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status,
         verified_at) VALUES ($1,$2,40,'active',now()) RETURNING id",
    )
    .bind(owner)
    .bind(installation_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let record = NewProject {
        owner_id: owner,
        integration_id,
        repository_id,
        selected_branch: "main".into(),
    };
    let project = create_project(pool, &record).await.unwrap().unwrap();
    let snapshot = NewSnapshot {
        project_id: project,
        generation: 1,
        target_sha: "a".repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![StageResult {
            stage: "manifest".into(),
            schema_version: "manifest-v1".into(),
            result: json!({}),
        }],
        code_transfer_consent: None,
        candidates: vec![],
    };
    publish(pool, owner, &snapshot, None).await.unwrap();
    assert!(
        project_names::store(pool, owner, project, 1, "octo/name")
            .await
            .unwrap()
    );
    let change = ConnectionTransition {
        project_id: project,
        owner_id: owner,
        generation: 1,
        target: ConnectionState::Suspended,
    };
    assert!(transition_connection(pool, &change).await.unwrap());
    sqlx::query(
        "UPDATE analysis_publications SET blocked_since = now() - make_interval(secs => $2)
         WHERE project_id = $1",
    )
    .bind(project)
    .bind(blocked_for.as_secs_f64())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE project_display_names SET blocked_since = now() - make_interval(secs => $2)
         WHERE project_id = $1",
    )
    .bind(project)
    .bind(blocked_for.as_secs_f64())
    .execute(pool)
    .await
    .unwrap();
    project
}

async fn snapshots_of(pool: &PgPool, project: sqlx::types::Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM analysis_snapshots WHERE project_id = $1")
        .bind(project)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// #588: a pass removes derived data blocked for longer than `BLOCKED_RETENTION` and keeps
/// data blocked for less, so deletion stays inside the 5-day target.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_run_deletes_blocked_data_past_the_retention_and_keeps_newer(pool: PgPool) {
    let hour = Duration::from_secs(60 * 60);
    let newer = blocked_project(&pool, 51, purge::BLOCKED_RETENTION - hour).await;
    let older = blocked_project(&pool, 52, purge::BLOCKED_RETENTION + hour).await;

    purge::purge_once(&pool).await;

    assert_eq!(
        snapshots_of(&pool, newer).await,
        1,
        "kept before the retention"
    );
    assert_eq!(
        snapshots_of(&pool, older).await,
        0,
        "deleted after the retention"
    );
    let named: Vec<sqlx::types::Uuid> =
        sqlx::query_scalar("SELECT project_id FROM project_display_names")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(named, [newer]);
}
