//! 프로젝트 삭제 완료(#67): 소유 데이터를 모두 지운 뒤에만 `deleted`로 넘어가고, 다른
//! 프로젝트와 사용량 기록은 건드리지 않는다.

use std::time::Duration;

use serde_json::json;
use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::analysis_snapshots::{NewSnapshot, Publish, StageResult, publish};
use unfolding_adapters::project_deletion::{complete, residual_rows, sweep};
use unfolding_adapters::project_names::{purge_blocked, store};
use unfolding_adapters::projects::{
    ConnectionState, ConnectionTransition, NewProject, create_project, transition_connection,
};

async fn project(pool: &PgPool, repository_id: i64) -> (Uuid, Uuid) {
    let owner: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let installation_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',$1,30,'Organization','selected',true,true,'active',now())
         RETURNING id",
    )
    .bind(repository_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let integration_id: Uuid = sqlx::query_scalar(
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
    (owner, create_project(pool, &record).await.unwrap().unwrap())
}

/// One row in every project-scoped table, through the real publish path where there is one.
async fn populate(pool: &PgPool, owner: Uuid, id: Uuid) {
    let snapshot = NewSnapshot {
        project_id: id,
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
        candidates: vec![],
        code_transfer_consent: None,
    };
    let Publish::Published(snapshot_id) = publish(pool, owner, &snapshot, None).await.unwrap()
    else {
        panic!("publish fenced");
    };
    let statements = [
        "INSERT INTO learning_paths (snapshot_id, project_id, kind, subject, path)
         VALUES ($1, $2, 'feature', 'login', '{}')",
        "INSERT INTO lesson_progress (project_id, user_id, concept, stage) VALUES ($2, $3, 'c', 'not_started')",
        "INSERT INTO review_overrides (project_id, author_id, target, seen_name, decision)
         VALUES ($2, $3, 't', 'n', '{}')",
        "INSERT INTO file_summaries (key_hash, project, key_id, wrapped_key, ciphertext)
         VALUES (sha256($2::text::bytea), $2, 'k', '\\x00', '\\x00')",
        "INSERT INTO jobs (kind, project_id) VALUES ('analysis', $2)",
        "INSERT INTO project_code_transfer_consents (project_id, user_id, granted, notice_version)
         VALUES ($2, $3, false, 1)",
        "INSERT INTO project_display_names (project_id, display_name) VALUES ($2, 'octo/name')",
    ];
    for sql in statements {
        sqlx::query(sql)
            .bind(snapshot_id)
            .bind(id)
            .bind(owner)
            .execute(pool)
            .await
            .unwrap();
    }
}

async fn residual(pool: &PgPool, id: Uuid) -> i64 {
    let mut conn = pool.acquire().await.unwrap();
    residual_rows(&mut conn, id).await.unwrap()
}

async fn state(pool: &PgPool, id: Uuid) -> (String, i64) {
    sqlx::query_as("SELECT connection_state, generation FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn start(pool: &PgPool, owner: Uuid, id: Uuid) {
    let change = ConnectionTransition {
        project_id: id,
        owner_id: owner,
        generation: 1,
        target: ConnectionState::Deleting,
    };
    assert!(transition_connection(pool, &change).await.unwrap());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn completing_erases_everything_the_project_owns_and_only_that(pool: PgPool) {
    let (owner, id) = project(&pool, 1).await;
    let (other_owner, other) = project(&pool, 2).await;
    populate(&pool, owner, id).await;
    populate(&pool, other_owner, other).await;
    assert_eq!(residual(&pool, id).await, 9);
    let kept = residual(&pool, other).await;
    start(&pool, owner, id).await;

    assert!(complete(&pool, id).await.unwrap());

    assert_eq!(residual(&pool, id).await, 0);
    assert_eq!(state(&pool, id).await, ("deleted".into(), 3));
    assert_eq!(residual(&pool, other).await, kept);
    assert_eq!(state(&pool, other).await.0, "active");
    // Nothing left to do, and an already deleted project is never completed twice.
    assert!(!complete(&pool, id).await.unwrap());
    assert_eq!(state(&pool, id).await, ("deleted".into(), 3));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn only_deleting_projects_are_touched(pool: PgPool) {
    let (owner, id) = project(&pool, 1).await;
    populate(&pool, owner, id).await;
    assert!(!complete(&pool, id).await.unwrap());
    assert_eq!(residual(&pool, id).await, 9);

    let change = ConnectionTransition {
        project_id: id,
        owner_id: owner,
        generation: 1,
        target: ConnectionState::Disconnected,
    };
    assert!(transition_connection(&pool, &change).await.unwrap());
    assert_eq!(sweep(&pool, 10).await.unwrap(), (0, 0));
    assert_eq!(residual(&pool, id).await, 9);
    assert_eq!(state(&pool, id).await.0, "disconnected");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_sweep_completes_deleting_projects_and_keeps_usage(pool: PgPool) {
    let (owner, id) = project(&pool, 1).await;
    populate(&pool, owner, id).await;
    sqlx::query(
        "INSERT INTO ai_usage (account, service, call_id, job_id, model, state, user_id, project_id)
         VALUES ('a', 's', 'c', 'j', 'm', 'reserved', $1, $2)",
    )
    .bind(owner)
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    start(&pool, owner, id).await;

    assert_eq!(sweep(&pool, 10).await.unwrap(), (1, 0));
    assert_eq!(sweep(&pool, 10).await.unwrap(), (0, 0));
    assert_eq!(residual(&pool, id).await, 0);
    assert_eq!(state(&pool, id).await.0, "deleted");
    let usage: i64 = sqlx::query_scalar("SELECT count(*) FROM ai_usage WHERE project_id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(usage, 1);
}

/// #651: the name has its own block clock, so a Project that never published is covered.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_blocked_name_is_purged_on_its_own_clock_and_never_written_back(pool: PgPool) {
    let (owner, id) = project(&pool, 1).await;
    let (other_owner, other) = project(&pool, 2).await;
    for (owner, id) in [(owner, id), (other_owner, other)] {
        assert!(store(&pool, owner, id, 1, "octo/name").await.unwrap());
    }
    assert!(!store(&pool, owner, id, 2, "octo/stale").await.unwrap());
    assert!(
        !store(&pool, other_owner, id, 1, "octo/foreign")
            .await
            .unwrap()
    );

    let change = |generation, target| ConnectionTransition {
        project_id: id,
        owner_id: owner,
        generation,
        target,
    };
    let suspend = change(1, ConnectionState::Suspended);
    assert!(transition_connection(&pool, &suspend).await.unwrap());
    assert!(!store(&pool, owner, id, 2, "octo/back").await.unwrap());
    sqlx::query(
        "UPDATE project_display_names SET blocked_since = now() - interval '2 days'
         WHERE project_id = $1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    // Moving between blocked states does not restart the clock.
    let disconnect = change(2, ConnectionState::Disconnected);
    assert!(transition_connection(&pool, &disconnect).await.unwrap());

    let day = Duration::from_secs(24 * 60 * 60);
    assert_eq!(purge_blocked(&pool, 3 * day).await.unwrap(), 0);
    assert_eq!(purge_blocked(&pool, day).await.unwrap(), 1);
    let left: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT project_id, display_name FROM project_display_names")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(left, [(other, "octo/name".to_owned())]);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn reactivation_stops_the_name_clock(pool: PgPool) {
    let (owner, id) = project(&pool, 1).await;
    assert!(store(&pool, owner, id, 1, "octo/name").await.unwrap());
    for (generation, target) in [
        (1, ConnectionState::Suspended),
        (2, ConnectionState::Active),
    ] {
        let change = ConnectionTransition {
            project_id: id,
            owner_id: owner,
            generation,
            target,
        };
        assert!(transition_connection(&pool, &change).await.unwrap());
    }
    assert_eq!(purge_blocked(&pool, Duration::ZERO).await.unwrap(), 0);
}
