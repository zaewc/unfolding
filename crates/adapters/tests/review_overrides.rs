//! Analysis Review override 저장(#301): 기록 순서 유지, 프로젝트·멤버 경계.

use serde_json::json;
use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::analysis_review::read;
use unfolding_adapters::analysis_snapshots::{NewCandidate, NewSnapshot, Publish, publish};
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_adapters::review_overrides::{append, list};
use unfolding_domain::analysis::review::{
    CandidateKind, Decision, EvidenceLevel, Override, Status, apply,
};

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 사용자 한 명이 소유한 활성 프로젝트를 만든다.
async fn project(pool: &PgPool, owner_id: Uuid, repository_id: i64) -> Uuid {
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
         verified_at) VALUES ($1,$2,40,'active',now())
         ON CONFLICT (user_id, installation_id) DO UPDATE SET status = 'active'
         RETURNING id",
    )
    .bind(owner_id)
    .bind(installation_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let record = NewProject {
        owner_id,
        integration_id,
        repository_id,
        selected_branch: "main".into(),
    };
    create_project(pool, &record).await.unwrap().unwrap()
}

fn renamed_to(name: &str) -> Decision {
    Decision::Rename { name: name.into() }
}

fn merge(into: &str) -> Decision {
    Decision::Merge { into: into.into() }
}

fn decide(target: &str, decision: Decision) -> Override {
    Override {
        target: target.into(),
        seen_name: "로그인".into(),
        decision,
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn overrides_keep_their_order_within_one_project(pool: PgPool) {
    let owner = user(&pool).await;
    let first = project(&pool, owner, 50).await;
    let second = project(&pool, owner, 51).await;
    let written = [
        decide("f-login", Decision::Accept),
        decide("f-login", renamed_to("로그인 흐름")),
        decide("f-signin", merge("f-login")),
    ];
    for value in &written {
        assert!(append(&pool, owner, first, value).await.unwrap());
    }
    assert_eq!(list(&pool, owner, first).await.unwrap().unwrap(), written);
    assert!(
        list(&pool, owner, second)
            .await
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn non_members_can_neither_read_nor_write(pool: PgPool) {
    let owner = user(&pool).await;
    let stranger = user(&pool).await;
    let id = project(&pool, owner, 50).await;
    let value = decide("f-login", Decision::Hide);
    assert!(append(&pool, owner, id, &value).await.unwrap());

    assert!(!append(&pool, stranger, id, &value).await.unwrap());
    assert_eq!(list(&pool, stranger, id).await.unwrap(), None);
    let unknown = Uuid::from_u128(1);
    assert!(!append(&pool, owner, unknown, &value).await.unwrap());
    assert_eq!(list(&pool, owner, unknown).await.unwrap(), None);

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM review_overrides")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

fn candidate(id: &str, kind: CandidateKind, name: &str) -> NewCandidate {
    NewCandidate {
        id: id.into(),
        kind,
        name: name.into(),
        evidence: EvidenceLevel::Direct,
        references: 2,
        detail: json!({}),
    }
}

async fn publish_with(pool: &PgPool, owner: Uuid, project: Uuid, sha: char, c: Vec<NewCandidate>) {
    let snapshot = NewSnapshot {
        project_id: project,
        generation: 1,
        target_sha: sha.to_string().repeat(40),
        analyzer_version: "analysis-v1".into(),
        config_hash: "0".repeat(64),
        job: None,
        results: vec![],
        candidates: c,
    };
    assert!(matches!(
        publish(pool, owner, &snapshot).await.unwrap(),
        Publish::Published(_)
    ));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn decisions_follow_stable_ids_across_snapshots_and_orphans_are_kept(pool: PgPool) {
    let owner = user(&pool).await;
    let id = project(&pool, owner, 50).await;
    let feature = CandidateKind::Feature;
    let first = vec![
        candidate("f-login", feature, "로그인"),
        candidate("f-signin", feature, "로그인 화면"),
    ];
    publish_with(&pool, owner, id, 'a', first).await;
    let accept = decide("f-login", Decision::Accept);
    assert!(append(&pool, owner, id, &accept).await.unwrap());
    let hide = decide("f-signin", Decision::Hide);
    assert!(append(&pool, owner, id, &hide).await.unwrap());

    // New snapshot: another name and order, and `f-signin` is gone.
    let second = vec![candidate("f-login", feature, "계정 로그인")];
    publish_with(&pool, owner, id, 'b', second).await;
    let data = read(&pool, owner, id, 1).await.unwrap().unwrap();
    assert_eq!(data.snapshot.unwrap().1, "b".repeat(40));
    assert_eq!(data.candidates.len(), 1);
    assert_eq!(data.candidates[0].name, "계정 로그인");
    // Both records stay, in order; the seen name is the analysis name at decision time.
    let targets: Vec<_> = data.overrides.iter().map(|o| o.target.as_str()).collect();
    assert_eq!(targets, ["f-login", "f-signin"]);
    assert_eq!(data.overrides[0].seen_name, "로그인");
    let reviewed = apply(&data.candidates, &data.overrides);
    assert_eq!(reviewed.items[0].status, Status::Accepted);
    assert_eq!(reviewed.orphaned.len(), 1);
    assert_eq!(reviewed.orphaned[0].target, "f-signin");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn other_users_and_stale_generations_cannot_read(pool: PgPool) {
    let owner = user(&pool).await;
    let stranger = user(&pool).await;
    let id = project(&pool, owner, 50).await;
    let c = vec![candidate("f-a", CandidateKind::Feature, "A")];
    publish_with(&pool, owner, id, 'a', c).await;
    assert_eq!(read(&pool, stranger, id, 1).await.unwrap(), None);
    assert_eq!(read(&pool, owner, id, 9).await.unwrap(), None);
    assert!(
        read(&pool, owner, id, 1)
            .await
            .unwrap()
            .unwrap()
            .overrides
            .is_empty()
    );
}
