//! 게시 snapshot 저장(#428): 게시·불변·실패 시 이전 게시 유지·가드·차단 후 삭제.

use std::time::Duration;

use serde_json::json;
use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::analysis_snapshots::*;
use unfolding_adapters::projects::{
    ConnectionState, ConnectionTransition, NewProject, create_project, transition_connection,
};
use unfolding_domain::analysis::review::{CandidateKind, EvidenceLevel};

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 사용자 한 명이 소유한 활성 프로젝트를 만든다.
async fn project(pool: &PgPool, owner_id: Uuid) -> Uuid {
    let installation_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',20,30,'Organization','selected',true,true,'active',now())
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE SET account_id = 30
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status,
         verified_at) VALUES ($1,$2,40,'active',now()) RETURNING id",
    )
    .bind(owner_id)
    .bind(installation_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let record = NewProject {
        owner_id,
        integration_id,
        repository_id: 50,
        selected_branch: "main".into(),
    };
    create_project(pool, &record).await.unwrap().unwrap()
}

fn snapshot(project_id: Uuid, generation: i64, sha: char) -> NewSnapshot {
    NewSnapshot {
        project_id,
        generation,
        target_sha: sha.to_string().repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![StageResult {
            stage: "manifest".into(),
            schema_version: "manifest-v1".into(),
            result: json!({ "sha": sha.to_string() }),
        }],
        code_transfer_consent: None,
        candidates: vec![],
    }
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let sql = match table {
        "analysis_snapshots" => "SELECT count(*) FROM analysis_snapshots",
        "analysis_snapshot_results" => "SELECT count(*) FROM analysis_snapshot_results",
        "analysis_publications" => "SELECT count(*) FROM analysis_publications",
        "analysis_candidates" => "SELECT count(*) FROM analysis_candidates",
        other => panic!("unexpected table {other}"),
    };
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn publishing_moves_the_pointer_and_keeps_snapshots_immutable(pool: PgPool) {
    let owner = user(&pool).await;
    let id = project(&pool, owner).await;
    assert_eq!(current(&pool, owner, id).await.unwrap(), None);

    let first = snapshot(id, 1, 'a');
    let Publish::Published(first_id) = publish(&pool, owner, &first, None).await.unwrap() else {
        panic!("first publish fenced");
    };
    let now = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(now.snapshot_id, first_id);
    assert_eq!(now.target_sha, first.target_sha);
    assert_eq!(now.results, first.results);

    let Publish::Published(second_id) =
        publish(&pool, owner, &snapshot(id, 1, 'b'), Some(first_id))
            .await
            .unwrap()
    else {
        panic!("second publish fenced");
    };
    assert_eq!(
        current(&pool, owner, id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_id,
        second_id
    );

    // 같은 식별로 다시 게시하면 결과를 덮지 않고 기존 snapshot을 다시 가리킨다.
    let mut again = snapshot(id, 1, 'a');
    again.results[0].result = json!({ "changed": true });
    assert_eq!(
        publish(&pool, owner, &again, Some(second_id))
            .await
            .unwrap(),
        Publish::Published(first_id)
    );
    let now = current(&pool, owner, id).await.unwrap().unwrap();
    assert_eq!(now.snapshot_id, first_id);
    assert_eq!(now.results, first.results);
    assert_eq!(count(&pool, "analysis_snapshots").await, 2);
}

/// #606: 게시는 호출자가 판단에 쓴 현재 게시가 아직 현재일 때만 포인터를 옮긴다. 진 쪽은
/// snapshot도 결과도 남기지 않는다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_publish_over_a_moved_pointer_writes_nothing(pool: PgPool) {
    let owner = user(&pool).await;
    let id = project(&pool, owner).await;
    let Publish::Published(a) = publish(&pool, owner, &snapshot(id, 1, 'a'), None)
        .await
        .unwrap()
    else {
        panic!("first publish fenced");
    };
    let Publish::Published(c) = publish(&pool, owner, &snapshot(id, 1, 'c'), Some(a))
        .await
        .unwrap()
    else {
        panic!("second publish fenced");
    };

    // 둘 다 `a`를 보고 시작했는데 `c`가 먼저 게시됐다.
    for expected in [Some(a), None] {
        assert_eq!(
            publish(&pool, owner, &snapshot(id, 1, 'b'), expected)
                .await
                .unwrap(),
            Publish::BaselineMoved
        );
    }
    assert_eq!(
        current(&pool, owner, id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_id,
        c
    );
    assert_eq!(count(&pool, "analysis_snapshots").await, 2);
    assert_eq!(count(&pool, "analysis_snapshot_results").await, 2);
}

/// 게시가 없을 때 동시에 첫 게시를 하면 하나만 이긴다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn concurrent_first_publishes_move_the_pointer_once(pool: PgPool) {
    let owner = user(&pool).await;
    let id = project(&pool, owner).await;
    let runs: Vec<_> = ['a', 'b', 'c', 'd', 'e', 'f']
        .into_iter()
        .map(|sha| {
            let pool = pool.clone();
            tokio::spawn(async move { publish(&pool, owner, &snapshot(id, 1, sha), None).await })
        })
        .collect();
    let mut won = Vec::new();
    for run in runs {
        match run.await.unwrap().unwrap() {
            Publish::Published(snapshot_id) => won.push(snapshot_id),
            other => assert_eq!(other, Publish::BaselineMoved),
        }
    }
    assert_eq!(won.len(), 1);
    assert_eq!(
        current(&pool, owner, id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_id,
        won[0]
    );
    assert_eq!(count(&pool, "analysis_snapshots").await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_failed_publish_keeps_the_previous_publication(pool: PgPool) {
    let owner = user(&pool).await;
    let id = project(&pool, owner).await;
    let Publish::Published(kept) = publish(&pool, owner, &snapshot(id, 1, 'a'), None)
        .await
        .unwrap()
    else {
        panic!("publish fenced");
    };

    // 결과 행이 두 번째에서 실패하도록 같은 단계를 두 번 넣는다(PK 충돌).
    let mut broken = snapshot(id, 1, 'b');
    broken.results.push(broken.results[0].clone());
    assert!(publish(&pool, owner, &broken, Some(kept)).await.is_err());

    // 계약 밖 값(SHA 형식)도 마찬가지다.
    let mut invalid = snapshot(id, 1, 'c');
    invalid.target_sha = "not-a-sha".into();
    assert!(publish(&pool, owner, &invalid, Some(kept)).await.is_err());
    let mut bad_stage = snapshot(id, 1, 'd');
    bad_stage.results[0].stage = "Manifest-Stage".into();
    assert!(publish(&pool, owner, &bad_stage, Some(kept)).await.is_err());
    let mut oversized = snapshot(id, 1, 'e');
    oversized.results[0].result = json!({ "blob": "x".repeat(1_048_577) });
    assert!(publish(&pool, owner, &oversized, Some(kept)).await.is_err());

    assert_eq!(
        current(&pool, owner, id)
            .await
            .unwrap()
            .unwrap()
            .snapshot_id,
        kept
    );
    assert_eq!(count(&pool, "analysis_snapshots").await, 1);
    assert_eq!(count(&pool, "analysis_snapshot_results").await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_guard_fences_stale_generations_strangers_and_blocked_projects(pool: PgPool) {
    let owner = user(&pool).await;
    let stranger = user(&pool).await;
    let id = project(&pool, owner).await;
    let Publish::Published(a) = publish(&pool, owner, &snapshot(id, 1, 'a'), None)
        .await
        .unwrap()
    else {
        panic!("publish fenced");
    };

    assert_eq!(
        publish(&pool, stranger, &snapshot(id, 1, 'b'), Some(a))
            .await
            .unwrap(),
        Publish::Fenced
    );
    assert_eq!(current(&pool, stranger, id).await.unwrap(), None);
    assert_eq!(
        publish(&pool, owner, &snapshot(id, 2, 'b'), Some(a))
            .await
            .unwrap(),
        Publish::Fenced
    );

    let suspend = ConnectionTransition {
        project_id: id,
        owner_id: owner,
        generation: 1,
        target: ConnectionState::Suspended,
    };
    assert!(transition_connection(&pool, &suspend).await.unwrap());
    // 소스를 가져올 때의 generation(1)으로는 게시할 수 없고, 읽기도 바로 막힌다.
    assert_eq!(
        publish(&pool, owner, &snapshot(id, 1, 'b'), Some(a))
            .await
            .unwrap(),
        Publish::Fenced
    );
    assert_eq!(
        publish(&pool, owner, &snapshot(id, 2, 'b'), Some(a))
            .await
            .unwrap(),
        Publish::Fenced
    );
    assert_eq!(current(&pool, owner, id).await.unwrap(), None);
    assert_eq!(count(&pool, "analysis_snapshots").await, 1);
}

async fn move_to(pool: &PgPool, owner: Uuid, id: Uuid, generation: i64, target: ConnectionState) {
    let change = ConnectionTransition {
        project_id: id,
        owner_id: owner,
        generation,
        target,
    };
    assert!(transition_connection(pool, &change).await.unwrap());
}

/// 소유자가 다른 프로젝트를 만들고 snapshot 하나를 게시한다.
async fn published(pool: &PgPool) -> (Uuid, Uuid) {
    let owner = user(pool).await;
    let id = project(pool, owner).await;
    publish(pool, owner, &snapshot(id, 1, 'a'), None)
        .await
        .unwrap();
    (owner, id)
}

async fn snapshots_of(pool: &PgPool, id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM analysis_snapshots WHERE project_id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn backdate(pool: &PgPool, sql: &'static str) {
    sqlx::query(sql).execute(pool).await.unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn blocked_snapshots_are_purged_after_the_retention_only(pool: PgPool) {
    use ConnectionState::*;
    let week = Duration::from_secs(7 * 24 * 60 * 60);
    let (s_owner, suspended) = published(&pool).await;
    let (d_owner, disconnected) = published(&pool).await;
    let (x_owner, deleting) = published(&pool).await;
    let (y_owner, deleted) = published(&pool).await;
    let (r_owner, reactivated) = published(&pool).await;
    let (q_owner, reblocked) = published(&pool).await;
    let (_, active) = published(&pool).await;
    move_to(&pool, s_owner, suspended, 1, Suspended).await;
    move_to(&pool, d_owner, disconnected, 1, Disconnected).await;
    move_to(&pool, x_owner, deleting, 1, Deleting).await;
    move_to(&pool, y_owner, deleted, 1, Deleting).await;
    move_to(&pool, y_owner, deleted, 2, Deleted).await;
    move_to(&pool, r_owner, reactivated, 1, Suspended).await;
    move_to(&pool, q_owner, reblocked, 1, Suspended).await;

    // 차단 직후에는 지우지 않는다.
    assert_eq!(purge_blocked(&pool, week).await.unwrap(), 0);
    backdate(
        &pool,
        "UPDATE analysis_publications SET blocked_since = now() - interval '8 days'
         WHERE blocked_since IS NOT NULL",
    )
    .await;
    // 차단 상태끼리의 전이(정지 -> 연결 해제)는 기한을 다시 시작하지 않는다.
    move_to(&pool, s_owner, suspended, 2, Disconnected).await;
    // 다시 활성이 되면 기록이 지워진다.
    move_to(&pool, r_owner, reactivated, 2, Active).await;
    // 정리 주기 사이에 재활성화 뒤 다시 차단되면 새 기한이 시작된다.
    move_to(&pool, q_owner, reblocked, 2, Active).await;
    move_to(&pool, q_owner, reblocked, 3, Suspended).await;

    assert_eq!(purge_blocked(&pool, week).await.unwrap(), 4);
    for id in [suspended, disconnected, deleting, deleted] {
        assert_eq!(snapshots_of(&pool, id).await, 0);
    }
    for id in [reactivated, reblocked, active] {
        assert_eq!(snapshots_of(&pool, id).await, 1);
    }
    let cleared: bool = sqlx::query_scalar(
        "SELECT blocked_since IS NULL FROM analysis_publications WHERE project_id = $1",
    )
    .bind(reactivated)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(cleared);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn deleting_the_project_cascades_to_every_snapshot_row(pool: PgPool) {
    let owner = user(&pool).await;
    let id = project(&pool, owner).await;
    let mut with_candidate = snapshot(id, 1, 'a');
    with_candidate.candidates = vec![NewCandidate {
        id: "feature:1".into(),
        kind: CandidateKind::Feature,
        name: "Login".into(),
        evidence: EvidenceLevel::Direct,
        references: 1,
        detail: json!({}),
    }];
    publish(&pool, owner, &with_candidate, None).await.unwrap();
    assert_eq!(count(&pool, "analysis_candidates").await, 1);
    // 프로젝트 행이 지워지면(#67) snapshot·결과·게시·후보도 함께 지워진다.
    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    for table in [
        "analysis_snapshots",
        "analysis_snapshot_results",
        "analysis_publications",
        "analysis_candidates",
    ] {
        assert_eq!(count(&pool, table).await, 0, "{table}");
    }
}

async fn derived_rows(pool: &PgPool, id: Uuid) -> (i64, i64) {
    (
        sqlx::query_scalar("SELECT count(*) FROM file_summaries WHERE project = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap(),
        sqlx::query_scalar("SELECT count(*) FROM review_overrides WHERE project_id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap(),
    )
}

async fn seed_derived(pool: &PgPool, owner: Uuid, id: Uuid) {
    sqlx::query(
        "INSERT INTO file_summaries (key_hash, project, key_id, wrapped_key, ciphertext)
         VALUES (sha256($1::text::bytea), $1, 'k1', '\\x01', '\\x02')",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO review_overrides (project_id, author_id, target, seen_name, decision)
         VALUES ($1, $2, 'f-login', 'Login', '{\"kind\":\"hide\"}')",
    )
    .bind(id)
    .bind(owner)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn blocked_summaries_and_overrides_are_purged_after_the_retention_only(pool: PgPool) {
    use ConnectionState::*;
    let week = Duration::from_secs(7 * 24 * 60 * 60);
    let (s_owner, suspended) = published(&pool).await;
    let (r_owner, reactivated) = published(&pool).await;
    let (q_owner, reblocked) = published(&pool).await;
    let (a_owner, active) = published(&pool).await;
    for (owner, id) in [
        (s_owner, suspended),
        (r_owner, reactivated),
        (q_owner, reblocked),
        (a_owner, active),
    ] {
        seed_derived(&pool, owner, id).await;
    }
    move_to(&pool, s_owner, suspended, 1, Suspended).await;
    move_to(&pool, r_owner, reactivated, 1, Suspended).await;
    move_to(&pool, q_owner, reblocked, 1, Suspended).await;

    // Right after the block nothing is deleted.
    let before = (
        unfolding_adapters::ai::summary_cache::purge_blocked(&pool, week)
            .await
            .unwrap(),
        unfolding_adapters::review_overrides::purge_blocked(&pool, week)
            .await
            .unwrap(),
    );
    assert_eq!(before, (0, 0));
    backdate(
        &pool,
        "UPDATE analysis_publications SET blocked_since = now() - interval '8 days'
         WHERE blocked_since IS NOT NULL",
    )
    .await;
    // A transition between blocked states keeps the clock; reactivation clears it and a
    // re-block starts a new one.
    move_to(&pool, s_owner, suspended, 2, Disconnected).await;
    move_to(&pool, r_owner, reactivated, 2, Active).await;
    move_to(&pool, q_owner, reblocked, 2, Active).await;
    move_to(&pool, q_owner, reblocked, 3, Suspended).await;

    assert_eq!(
        unfolding_adapters::ai::summary_cache::purge_blocked(&pool, week)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        unfolding_adapters::review_overrides::purge_blocked(&pool, week)
            .await
            .unwrap(),
        1
    );
    assert_eq!(derived_rows(&pool, suspended).await, (0, 0));
    for id in [reactivated, reblocked, active] {
        assert_eq!(derived_rows(&pool, id).await, (1, 1));
    }
    // Idempotent.
    assert_eq!(
        unfolding_adapters::review_overrides::purge_blocked(&pool, week)
            .await
            .unwrap(),
        0
    );
}
