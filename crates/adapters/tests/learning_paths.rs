//! 학습 경로·진척 저장(#434): 불변 경로, 사용자·프로젝트 격리, 버전을 넘는 완료 보존,
//! 가드, 차단 후 정리와 삭제 cascade. 합성 데이터만 쓴다.

use std::time::Duration;

use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::analysis_snapshots::{NewSnapshot, Publish, publish};
use unfolding_adapters::learning_paths::*;
use unfolding_adapters::projects::{
    ConnectionState, ConnectionTransition, NewProject, create_project, transition_connection,
};
use unfolding_domain::learning::mastery::{LessonProgress, Stage, TransitionError};
use unfolding_domain::learning::path::{FeaturePath, ModuleRole, PathModule, TechnologyPath};
use unfolding_domain::learning::progress::completed_concepts;

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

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

fn module(concept: &str, role: ModuleRole, prerequisites: &[&str]) -> PathModule {
    PathModule {
        concept: concept.into(),
        role,
        evidence: match role {
            ModuleRole::Evidenced => vec!["src/login.tsx:12".into()],
            _ => vec![],
        },
        prerequisites: prerequisites.iter().map(|p| p.to_string()).collect(),
    }
}

fn paths() -> (Vec<FeaturePath>, Vec<TechnologyPath>) {
    let state = module("react.state", ModuleRole::Prerequisite, &[]);
    let effects = module("react.effects", ModuleRole::Evidenced, &["react.state"]);
    let feature = |id: &str| FeaturePath {
        feature_id: id.into(),
        catalog_version: 1,
        modules: vec![state.clone(), effects.clone()],
    };
    let technology = TechnologyPath {
        technology: "react".into(),
        catalog_version: 1,
        evidence: vec!["package.json:3".into()],
        modules: vec![
            module("react.state", ModuleRole::Owned, &[]),
            module("react.effects", ModuleRole::Owned, &["react.state"]),
        ],
    };
    (vec![feature("signup"), feature("login")], vec![technology])
}

/// 게시 snapshot과 경로가 있는 활성 프로젝트. (소유자, 프로젝트, snapshot)
async fn with_paths(pool: &PgPool) -> (Uuid, Uuid, Uuid) {
    let owner = user(pool).await;
    let id = project(pool, owner).await;
    let snapshot = NewSnapshot {
        project_id: id,
        generation: 1,
        target_sha: "a".repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![],
        code_transfer_consent: None,
        candidates: vec![],
    };
    let Publish::Published(snapshot_id) = publish(pool, owner, &snapshot, None).await.unwrap()
    else {
        panic!("publish fenced");
    };
    let (features, technologies) = paths();
    assert!(
        save_paths(pool, owner, id, 1, snapshot_id, &features, &technologies)
            .await
            .unwrap()
    );
    (owner, id, snapshot_id)
}

/// 진척 행 하나(쓰기 endpoint는 #434 다음 PR). (단계, 현재 버전, 마지막 검증 버전)
async fn progress(pool: &PgPool, owner: Uuid, id: Uuid, row: (&str, &str, Option<&str>)) {
    sqlx::query(
        "INSERT INTO lesson_progress (project_id, user_id, concept, stage, version, last_verified)
         VALUES ($1, $2, 'react.state', $3, $4, $5)",
    )
    .bind(id)
    .bind(owner)
    .bind(row.0)
    .bind(row.1)
    .bind(row.2)
    .execute(pool)
    .await
    .unwrap();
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

async fn progress_rows(pool: &PgPool, id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM lesson_progress WHERE project_id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn paths_round_trip_sorted_and_stay_immutable(pool: PgPool) {
    let owner = user(&pool).await;
    let empty = project(&pool, owner).await;
    let none = read(&pool, owner, empty, 1).await.unwrap().unwrap();
    assert_eq!(none.snapshot, None);
    assert!(none.features.is_empty() && none.technologies.is_empty());

    let (owner, id, snapshot_id) = with_paths(&pool).await;
    let learning = read(&pool, owner, id, 1).await.unwrap().unwrap();
    assert_eq!(learning.snapshot, Some((snapshot_id, "a".repeat(40))));
    let (mut features, technologies) = paths();
    features.sort_by(|a, b| a.feature_id.cmp(&b.feature_id));
    assert_eq!(learning.features, features);
    assert_eq!(learning.technologies, technologies);

    // 같은 snapshot에 다시 저장해도 기존 경로를 바꾸지 않는다.
    let changed = vec![FeaturePath {
        feature_id: "other".into(),
        catalog_version: 2,
        modules: vec![],
    }];
    assert!(
        save_paths(&pool, owner, id, 1, snapshot_id, &changed, &[])
            .await
            .unwrap()
    );
    assert_eq!(read(&pool, owner, id, 1).await.unwrap().unwrap(), learning);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn other_users_and_projects_cannot_read_or_write(pool: PgPool) {
    let (owner, id, snapshot_id) = with_paths(&pool).await;
    let (other, other_id, _) = with_paths(&pool).await;
    progress(&pool, owner, id, ("verified", "v1", Some("v1"))).await;

    assert_eq!(read(&pool, other, id, 1).await.unwrap(), None);
    let (features, _) = paths();
    assert!(
        !save_paths(&pool, other, id, 1, snapshot_id, &features, &[])
            .await
            .unwrap()
    );
    // 다른 프로젝트의 진척은 섞이지 않는다.
    let theirs = read(&pool, other, other_id, 1).await.unwrap().unwrap();
    assert!(theirs.progress.is_empty());
    assert_eq!(progress_rows(&pool, id).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_restarted_concept_keeps_its_last_verified_version(pool: PgPool) {
    let (owner, id, _) = with_paths(&pool).await;
    // v1을 검증한 뒤 v2를 시작한 상태.
    progress(&pool, owner, id, ("learning", "v2", Some("v1"))).await;
    let learning = read(&pool, owner, id, 1).await.unwrap().unwrap();
    let stored = &learning.progress["react.state"];
    assert_eq!(stored.stage(), Stage::Learning);
    assert_eq!(stored.last_verified(), Some("v1"));
    assert!(stored.needs_reverification());
    assert!(completed_concepts(&learning.progress).contains("react.state"));

    // 전이로 만들 수 없는 행은 DB가 거부한다.
    let unreachable = [
        ("verified", Some("v2"), Some("v1")),
        ("learning", None, None),
    ];
    for (stage, version, last) in unreachable {
        let refused = sqlx::query(
            "INSERT INTO lesson_progress (project_id, user_id, concept, stage, version,
             last_verified) VALUES ($1, $2, 'react.effects', $3, $4, $5)",
        )
        .bind(id)
        .bind(owner)
        .bind(stage)
        .bind(version)
        .bind(last)
        .execute(&pool)
        .await;
        assert!(refused.is_err(), "{stage}");
    }
    // 차단된 프로젝트는 어떤 generation으로도 읽을 수 없다.
    move_to(&pool, owner, id, 1, ConnectionState::Suspended).await;
    assert_eq!(read(&pool, owner, id, 1).await.unwrap(), None);
    assert_eq!(read(&pool, owner, id, 2).await.unwrap(), None);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn blocked_progress_is_purged_and_deletion_cascades(pool: PgPool) {
    let week = Duration::from_secs(7 * 24 * 60 * 60);
    let (d_owner, disconnected, _) = with_paths(&pool).await;
    let (a_owner, active, _) = with_paths(&pool).await;
    let verified = ("verified", "v1", Some("v1"));
    progress(&pool, d_owner, disconnected, verified).await;
    progress(&pool, a_owner, active, verified).await;
    move_to(
        &pool,
        d_owner,
        disconnected,
        1,
        ConnectionState::Disconnected,
    )
    .await;

    assert_eq!(purge_blocked(&pool, week).await.unwrap(), 0);
    sqlx::query(
        "UPDATE analysis_publications SET blocked_since = now() - interval '8 days'
         WHERE blocked_since IS NOT NULL",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(purge_blocked(&pool, week).await.unwrap(), 1);
    assert_eq!(progress_rows(&pool, disconnected).await, 0);
    assert_eq!(progress_rows(&pool, active).await, 1);

    // 프로젝트 행이 지워지면(#67) 경로와 진척도 cascade로 지워진다.
    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(active)
        .execute(&pool)
        .await
        .unwrap();
    let sql = "SELECT count(*) FROM learning_paths WHERE project_id = $1";
    let paths: i64 = sqlx::query_scalar(sql)
        .bind(active)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(paths, 0);
    assert_eq!(progress_rows(&pool, active).await, 0);
}

async fn step(
    pool: &PgPool,
    (owner, id): (Uuid, Uuid),
    concept: &str,
    change: impl FnOnce(&mut LessonProgress) -> Result<(), TransitionError>,
) -> Recorded {
    record(pool, owner, id, 1, concept, change).await.unwrap()
}

fn at(version: &'static str) -> impl FnOnce(&mut LessonProgress) -> Result<(), TransitionError> {
    move |p| {
        p.start(version);
        Ok(())
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn recording_keeps_a_verified_concept_complete_in_a_new_version(pool: PgPool) {
    let (owner, id, _) = with_paths(&pool).await;
    let verified = step(&pool, (owner, id), "react.state", |p| {
        p.start("v1");
        p.practice("v1")?;
        p.verify("v1")
    })
    .await;
    assert!(matches!(verified, Recorded::Saved(_)), "{verified:?}");
    let Recorded::Saved(moved) = step(&pool, (owner, id), "react.state", at("v2")).await else {
        panic!("not saved");
    };
    assert_eq!(moved.stage(), Stage::Learning);
    let learning = read(&pool, owner, id, 1).await.unwrap().unwrap();
    assert_eq!(learning.progress["react.state"], moved);
    assert!(moved.needs_reverification());
    assert!(completed_concepts(&learning.progress).contains("react.state"));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn rejected_unknown_foreign_and_fenced_records_write_nothing(pool: PgPool) {
    let (owner, id, _) = with_paths(&pool).await;
    let (other, _, _) = with_paths(&pool).await;
    let early = step(&pool, (owner, id), "react.effects", |p| {
        p.start("v1");
        p.verify("v1")
    })
    .await;
    let too_early = TransitionError::TooEarly {
        stage: Stage::Learning,
    };
    assert_eq!(early, Recorded::Rejected(too_early));
    let unknown = step(&pool, (owner, id), "vue.refs", at("v1")).await;
    assert_eq!(unknown, Recorded::UnknownConcept);
    let foreign = step(&pool, (other, id), "react.state", at("v1")).await;
    assert_eq!(foreign, Recorded::Fenced);
    move_to(&pool, owner, id, 1, ConnectionState::Suspended).await;
    let fenced = step(&pool, (owner, id), "react.state", at("v1")).await;
    assert_eq!(fenced, Recorded::Fenced);
    assert_eq!(progress_rows(&pool, id).await, 0);
}
