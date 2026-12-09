use sqlx::{PgPool, types::Uuid};
use std::time::{Duration, SystemTime};
use unfolding_adapters::github_integrations::*;
use unfolding_domain::github_integration::*;

fn live() -> SystemTime {
    SystemTime::now() + Duration::from_secs(60)
}

fn installation() -> Installation {
    Installation {
        app_id: 10,
        environment: Environment::Development,
        installation_id: 20,
        account_id: 30,
        account_type: AccountType::Organization,
        repository_selection: RepositorySelection::Selected,
        contents_read: true,
        metadata_read: true,
    }
}

async fn link(pool: &PgPool, installation_id: Uuid, github_user_id: i64) -> UserIntegration {
    UserIntegration {
        user_id: sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap(),
        installation_id,
        github_user_id,
    }
}

async fn session(pool: &PgPool, user: Uuid) -> Uuid {
    unfolding_adapters::sessions::issue(pool, user, Default::default())
        .await
        .unwrap()
        .session_id
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn scoped_external_ids_and_user_links_are_unique(pool: PgPool) {
    let mut record = installation();
    let id = record_installation(&pool, &record).await.unwrap();
    assert!(
        record_installation(&pool, &record)
            .await
            .unwrap_err()
            .as_database_error()
            .unwrap()
            .is_unique_violation()
    );
    record.environment = Environment::Production;
    assert_ne!(record_installation(&pool, &record).await.unwrap(), id);
    record.environment = Environment::Development;
    record.app_id = 11;
    assert_ne!(record_installation(&pool, &record).await.unwrap(), id);
    let user = link(&pool, id, 40).await;
    record_integration(&pool, &user).await.unwrap();
    assert!(
        record_integration(&pool, &user)
            .await
            .unwrap_err()
            .as_database_error()
            .unwrap()
            .is_unique_violation()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn shared_organization_links_require_independent_verification(pool: PgPool) {
    let id = record_installation(&pool, &installation()).await.unwrap();
    let a = link(&pool, id, 40).await;
    let b = link(&pool, id, 41).await;
    let a_id = record_integration(&pool, &a).await.unwrap();
    let b_id = record_integration(&pool, &b).await.unwrap();
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        None
    );
    assert!(
        verify_integration(
            &pool,
            session(&pool, a.user_id).await,
            a.user_id,
            a_id,
            live(),
            &[]
        )
        .await
        .unwrap()
    );
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        None
    );
    assert!(verify_installation(&pool, id).await.unwrap());
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        Some(id)
    );
    assert_eq!(
        verified_installation(&pool, b.user_id, b_id).await.unwrap(),
        None
    );
    assert!(
        !verify_integration(
            &pool,
            session(&pool, a.user_id).await,
            a.user_id,
            b_id,
            live(),
            &[]
        )
        .await
        .unwrap()
    );
    assert!(
        verify_integration(
            &pool,
            session(&pool, b.user_id).await,
            b.user_id,
            b_id,
            live(),
            &[]
        )
        .await
        .unwrap()
    );
    assert_eq!(
        verified_installation(&pool, b.user_id, b_id).await.unwrap(),
        Some(id)
    );
    assert_eq!(
        verified_installation(&pool, a.user_id, b_id).await.unwrap(),
        None
    );
    assert_eq!(
        verified_installation(&pool, b.user_id, a_id).await.unwrap(),
        None
    );
    sqlx::query("UPDATE github_installations SET status = 'suspended' WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        None
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn missing_permissions_and_unverified_active_rows_are_rejected(pool: PgPool) {
    let mut record = installation();
    record.contents_read = false;
    let id = record_installation(&pool, &record).await.unwrap();
    assert!(!verify_installation(&pool, id).await.unwrap());
    let user = link(&pool, id, 40).await;
    let integration_id = record_integration(&pool, &user).await.unwrap();
    for (query, row) in [
        (
            "UPDATE github_installations SET status = 'active' WHERE id = $1",
            id,
        ),
        (
            "UPDATE github_integrations SET status = 'active' WHERE id = $1",
            integration_id,
        ),
    ] {
        let error = sqlx::query(query)
            .bind(row)
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(error.as_database_error().unwrap().is_check_violation());
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn expired_authorization_never_persists_activation(pool: PgPool) {
    let id = record_installation(&pool, &installation()).await.unwrap();
    assert!(verify_installation(&pool, id).await.unwrap());
    let a = link(&pool, id, 40).await;
    let a_id = record_integration(&pool, &a).await.unwrap();
    let past = SystemTime::now() - Duration::from_secs(1);
    assert!(
        !verify_integration(
            &pool,
            session(&pool, a.user_id).await,
            a.user_id,
            a_id,
            past,
            &[]
        )
        .await
        .unwrap()
    );
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        None
    );
    // Still pending, so a live authorization can activate it afterwards.
    assert!(
        verify_integration(
            &pool,
            session(&pool, a.user_id).await,
            a.user_id,
            a_id,
            live(),
            &[]
        )
        .await
        .unwrap()
    );
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        Some(id)
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn denied_installation_never_activates_integration(pool: PgPool) {
    let id = record_installation(&pool, &installation()).await.unwrap();
    assert!(verify_installation(&pool, id).await.unwrap());
    let a = link(&pool, id, 40).await;
    let a_id = record_integration(&pool, &a).await.unwrap();
    sqlx::query("INSERT INTO github_installation_denials VALUES (10, 'development', 20, 7)")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        !verify_integration(
            &pool,
            session(&pool, a.user_id).await,
            a.user_id,
            a_id,
            live(),
            &[]
        )
        .await
        .unwrap()
    );
    sqlx::query("DELETE FROM github_installation_denials")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        verify_integration(
            &pool,
            session(&pool, a.user_id).await,
            a.user_id,
            a_id,
            live(),
            &[]
        )
        .await
        .unwrap()
    );
}
