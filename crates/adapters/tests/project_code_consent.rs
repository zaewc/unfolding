//! 프로젝트 단위 코드 전송 동의(#558): 부여 조건, append-only 최신 행, 철회, 사용자 동의와의 결합.

use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::project_code_consent::{ConsentRecordError, current_grant, permit, record};
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_domain::consent::{Attestations, ConsentItem::*, ConsentStore, Gate};

const ON: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const OFF: Gate = Gate {
    external_ai_enabled: false,
    external_image_enabled: false,
};

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 만 14세 이상 확인만 담은 `ai_code` 동의. 문서 동의는 하나도 없다(#614).
const AGE: Attestations = Attestations {
    third_party: false,
    age_14_plus: true,
};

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

async fn user_consents(pool: &PgPool, user: Uuid) {
    let store = PgConsentStore::new(pool.clone());
    store
        .grant_attested(user, AiCode, "provider", 1, AGE)
        .await
        .unwrap();
}

async fn rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM project_code_transfer_consents")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_grant_needs_the_users_own_code_consent_not_the_document_one(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u).await;
    let store = PgConsentStore::new(pool.clone());
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    store.grant(u, Analysis, "local", 1).await.unwrap();
    store.grant(u, AiText, "provider", 1).await.unwrap();
    assert_eq!(
        record(&pool, &ON, p, u, true, 1).await.unwrap_err(),
        ConsentRecordError::UserConsentMissing
    );
    assert_eq!(rows(&pool).await, 0);
    user_consents(&pool, u).await;
    // The transfer switch off keeps the user consent unusable, so a grant is still refused.
    assert_eq!(
        record(&pool, &OFF, p, u, true, 1).await.unwrap_err(),
        ConsentRecordError::UserConsentMissing
    );
    record(&pool, &ON, p, u, true, 1).await.unwrap();
    assert!(current_grant(&pool, p).await.unwrap().is_some());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn without_a_record_there_is_no_permit(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u).await;
    user_consents(&pool, u).await;
    assert!(permit(&pool, &ON, p, u).await.unwrap().is_none());
    assert!(current_grant(&pool, p).await.unwrap().is_none());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_withdrawal_stops_the_permit_and_keeps_the_history(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u).await;
    user_consents(&pool, u).await;
    record(&pool, &ON, p, u, true, 1).await.unwrap();
    assert!(permit(&pool, &ON, p, u).await.unwrap().is_some());
    let first = current_grant(&pool, p).await.unwrap();
    record(&pool, &ON, p, u, false, 1).await.unwrap();
    assert!(permit(&pool, &ON, p, u).await.unwrap().is_none());
    assert!(current_grant(&pool, p).await.unwrap().is_none());
    assert_eq!(rows(&pool).await, 2);
    record(&pool, &ON, p, u, true, 1).await.unwrap();
    assert_ne!(current_grant(&pool, p).await.unwrap(), first);
    assert_eq!(rows(&pool).await, 3);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_project_consent_does_not_outlive_the_users_or_the_switch(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u).await;
    user_consents(&pool, u).await;
    record(&pool, &ON, p, u, true, 1).await.unwrap();
    assert!(permit(&pool, &OFF, p, u).await.unwrap().is_none());
    PgConsentStore::new(pool.clone())
        .withdraw(u, AiCode)
        .await
        .unwrap();
    assert!(permit(&pool, &ON, p, u).await.unwrap().is_none());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn one_projects_consent_does_not_open_another(pool: PgPool) {
    let u = user(&pool).await;
    let a = project(&pool, u).await;
    user_consents(&pool, u).await;
    record(&pool, &ON, a, u, true, 1).await.unwrap();
    let other = Uuid::max();
    assert!(permit(&pool, &ON, other, u).await.unwrap().is_none());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_grant_from_before_the_code_consent_allows_nothing(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u).await;
    user_consents(&pool, u).await;
    let old_grant = || {
        sqlx::query(
            "INSERT INTO project_code_transfer_consents
                 (project_id, user_id, granted, notice_version, user_ai_text_revision)
             VALUES ($1, $2, true, 1, 1)",
        )
        .bind(p)
        .bind(u)
        .execute(&pool)
    };
    assert!(old_grant().await.is_err(), "new rows name the code consent");
    sqlx::query(
        "ALTER TABLE project_code_transfer_consents
             DROP CONSTRAINT project_code_transfer_consents_grant_check",
    )
    .execute(&pool)
    .await
    .unwrap();
    old_grant().await.unwrap();
    assert!(current_grant(&pool, p).await.unwrap().is_none());
    assert!(permit(&pool, &ON, p, u).await.unwrap().is_none());
    record(&pool, &ON, p, u, true, 1).await.unwrap();
    assert!(permit(&pool, &ON, p, u).await.unwrap().is_some());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_withdrawal_racing_a_finished_deletion_leaves_no_row(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u).await;
    // The deletion holds the Project row; the withdrawal waits for it and then sees it gone.
    let mut deletion = pool.begin().await.unwrap();
    sqlx::query("UPDATE projects SET connection_state = 'deleted' WHERE id = $1")
        .bind(p)
        .execute(&mut *deletion)
        .await
        .unwrap();
    let (withdrawal, ()) = tokio::join!(record(&pool, &ON, p, u, false, 1), async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        deletion.commit().await.unwrap();
    });
    assert_eq!(withdrawal, Err(ConsentRecordError::ProjectGone));
    assert_eq!(rows(&pool).await, 0);
}
