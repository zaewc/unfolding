use serde_json::json;
use sqlx::{PgPool, types::Uuid};
use std::time::{Duration, SystemTime};
use unfolding_adapters::{github_integrations::*, installation_events::InstallationEvent};
use unfolding_domain::github_integration::*;

fn live() -> SystemTime {
    SystemTime::now() + Duration::from_secs(60)
}

async fn observe(pool: &PgPool, delivery: &str, action: &str, contents: &str) {
    let body = json!({
        "action": action,
        "installation": {
            "id": 20,
            "app_id": 10,
            "account": {"id": 30, "type": "Organization"},
            "repository_selection": "selected",
            "permissions": {"contents": contents, "metadata": "read"}
        }
    });
    InstallationEvent::parse("installation", &body, (10, "development"))
        .unwrap()
        .record(pool, delivery, "installation")
        .await
        .unwrap();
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

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn installation_projection_serializes_and_distinguishes_ineligible_observations(
    pool: PgPool,
) {
    use ObservedInstallation::{Ineligible, Missing, Ready};

    observe(&pool, "projection-1", "created", "read").await;
    let installation_id = match record_observed_installation(&pool, (10, "development"), 20)
        .await
        .unwrap()
    {
        Ready(id) => id,
        _ => panic!("latest signed observation should be materialized"),
    };
    let user_id = unfolding_adapters::identities::user_for_github(&pool, 40, "synthetic")
        .await
        .unwrap();
    let attempt = record_or_get_integration(
        &pool,
        &UserIntegration {
            user_id,
            installation_id,
            github_user_id: 40,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        verify_link(&pool, user_id, attempt.integration_id, live())
            .await
            .unwrap()
    );
    finish_verification_attempt(&pool, user_id, &attempt, true)
        .await
        .unwrap();

    observe(&pool, "projection-2", "new_permissions_accepted", "none").await;
    let (a, b) = tokio::join!(
        record_observed_installation(&pool, (10, "development"), 20),
        record_observed_installation(&pool, (10, "development"), 20)
    );
    assert!(matches!(a.unwrap(), Ready(id) if id == installation_id));
    assert!(matches!(b.unwrap(), Ready(id) if id == installation_id));
    let state: (String, bool, bool) = sqlx::query_as(
        "SELECT status, contents_read, verified_at IS NOT NULL
         FROM github_installations WHERE id = $1",
    )
    .bind(installation_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(state, ("pending".into(), false, false));

    sqlx::query("INSERT INTO github_installation_denials VALUES (10, 'development', 20, 0)")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        record_observed_installation(&pool, (10, "development"), 20)
            .await
            .unwrap(),
        Ineligible
    ));
    assert!(matches!(
        record_observed_installation(&pool, (10, "development"), 21)
            .await
            .unwrap(),
        Missing
    ));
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
    assert!(verify_link(&pool, a.user_id, a_id, live()).await.unwrap());
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        Some(id)
    );
    assert_eq!(
        verified_installation(&pool, b.user_id, b_id).await.unwrap(),
        None
    );
    assert!(
        !verify_integration(&pool, a.user_id, b_id, live())
            .await
            .unwrap()
    );
    assert!(verify_link(&pool, b.user_id, b_id, live()).await.unwrap());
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
async fn verification_attempt_cleanup_preserves_shared_or_active_links(pool: PgPool) {
    let installation_id = record_installation(&pool, &installation()).await.unwrap();
    let user_id = unfolding_adapters::identities::user_for_github(&pool, 40, "synthetic")
        .await
        .unwrap();
    let link = UserIntegration {
        user_id,
        installation_id,
        github_user_id: 40,
    };
    let first = record_or_get_integration(&pool, &link)
        .await
        .unwrap()
        .unwrap();
    let second = record_or_get_integration(&pool, &link)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.integration_id, second.integration_id);

    finish_verification_attempt(&pool, user_id, &first, false)
        .await
        .unwrap();
    let pending: Option<String> =
        sqlx::query_scalar("SELECT status FROM github_integrations WHERE id = $1")
            .bind(first.integration_id)
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(pending.as_deref(), Some("pending"));

    assert!(
        verify_link(&pool, user_id, first.integration_id, live())
            .await
            .unwrap()
    );
    finish_verification_attempt(&pool, user_id, &second, false)
        .await
        .unwrap();
    assert_eq!(
        verified_installation(&pool, user_id, first.integration_id)
            .await
            .unwrap(),
        Some(installation_id)
    );

    let failed_installation = record_installation(
        &pool,
        &Installation {
            installation_id: 21,
            ..installation()
        },
    )
    .await
    .unwrap();
    let failed = record_or_get_integration(
        &pool,
        &UserIntegration {
            user_id,
            installation_id: failed_installation,
            github_user_id: 40,
        },
    )
    .await
    .unwrap()
    .unwrap();
    finish_verification_attempt(&pool, user_id, &failed, false)
        .await
        .unwrap();
    let removed: i64 = sqlx::query_scalar("SELECT count(*) FROM github_integrations WHERE id = $1")
        .bind(failed.integration_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(removed, 0);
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
    let a = link(&pool, id, 40).await;
    let a_id = record_integration(&pool, &a).await.unwrap();
    let past = SystemTime::now() - Duration::from_secs(1);
    assert!(!verify_link(&pool, a.user_id, a_id, past).await.unwrap());
    let statuses: (String, String, bool) = sqlx::query_as(
        "SELECT i.status, g.status, i.verified_at IS NOT NULL
         FROM github_installations i JOIN github_integrations g ON g.installation_id = i.id
         WHERE i.id = $1 AND g.id = $2",
    )
    .bind(id)
    .bind(a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(statuses, ("pending".into(), "pending".into(), false));
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        None
    );
    assert!(verify_link(&pool, a.user_id, a_id, live()).await.unwrap());
    assert_eq!(
        verified_installation(&pool, a.user_id, a_id).await.unwrap(),
        Some(id)
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn denied_installation_never_activates_integration(pool: PgPool) {
    let id = record_installation(&pool, &installation()).await.unwrap();
    let a = link(&pool, id, 40).await;
    let a_id = record_integration(&pool, &a).await.unwrap();
    sqlx::query("INSERT INTO github_installation_denials VALUES (10, 'development', 20, 7)")
        .execute(&pool)
        .await
        .unwrap();
    assert!(!verify_link(&pool, a.user_id, a_id, live()).await.unwrap());
    sqlx::query("DELETE FROM github_installation_denials")
        .execute(&pool)
        .await
        .unwrap();
    assert!(verify_link(&pool, a.user_id, a_id, live()).await.unwrap());
}
