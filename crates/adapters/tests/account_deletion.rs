use std::time::Duration;

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::account_deletion::{
    AccountState, Step, begin, finish, run_until, state, sweep,
};
use unfolding_adapters::ai::ledger::PgLedger;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::jobs::{self, Lease, NewJob};
use unfolding_adapters::sessions::{self, Policy};
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::{CallStart, UsageLedger};
use unfolding_domain::consent::{Attestations, ConsentItem, ConsentStore};

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool, table: &str, column: &str, id: Uuid) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM {table} WHERE {column} = $1"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A user with a session, identity, consent, credential and one queued job.
async fn populated(pool: &PgPool, github_id: i64) -> (Uuid, String) {
    let u = user(pool).await;
    let issued = sessions::issue(pool, u, Policy::default()).await.unwrap();
    sqlx::query(
        "INSERT INTO github_identities (github_user_id, user_id, login) VALUES ($1, $2, 'someone')",
    )
    .bind(github_id)
    .bind(u)
    .execute(pool)
    .await
    .unwrap();
    // Both roots: neither withdrawal implies the other (#614).
    for item in ConsentItem::ROOTS {
        PgConsentStore::new(pool.clone())
            .grant_attested(u, item, "kr", 1, Attestations::BOTH)
            .await
            .unwrap();
    }
    let cipher = EnvelopeCipher::new("k1", [("k1".to_owned(), [1u8; 32])].into()).unwrap();
    unfolding_adapters::credential_store::save(pool, &cipher, u, "gho_secret_token")
        .await
        .unwrap();
    let mut job = NewJob::new("analysis", serde_json::json!({}));
    job.owner_id = Some(u);
    jobs::enqueue(pool, &job).await.unwrap();
    (u, issued.token)
}

async fn user_rows(pool: &PgPool, u: Uuid) -> i64 {
    let mut total = count(pool, "users", "id", u).await;
    for table in [
        "sessions",
        "github_identities",
        "consent_records",
        "github_credentials",
    ] {
        total += count(pool, table, "user_id", u).await;
    }
    total + count(pool, "jobs", "owner_id", u).await
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn deletion_blocks_first_then_removes_everything(pool: PgPool) {
    let (u, token) = populated(&pool, 1).await;
    let (other, other_token) = populated(&pool, 2).await;
    assert_eq!(state(&pool, u).await.unwrap(), AccountState::Active);

    assert!(begin(&pool, u).await.unwrap());
    // Blocked: the old token is dead while the data still exists.
    assert!(
        sessions::validate(&pool, &token, Policy::default())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(state(&pool, u).await.unwrap(), AccountState::Blocked);
    assert!(user_rows(&pool, u).await > 0);

    assert_eq!(finish(&pool, u).await.unwrap(), AccountState::Deleted);
    assert_eq!(user_rows(&pool, u).await, 0);
    assert_eq!(count(&pool, "deleted_accounts", "id", u).await, 1);

    // Another user is untouched and still signed in.
    assert!(user_rows(&pool, other).await >= 5);
    assert!(
        sessions::validate(&pool, &other_token, Policy::default())
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(state(&pool, other).await.unwrap(), AccountState::Active);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn retry_after_a_midway_failure_completes(pool: PgPool) {
    let (u, token) = populated(&pool, 1).await;
    begin(&pool, u).await.unwrap();
    // Credential deletion fails once.
    sqlx::raw_sql(
        "CREATE FUNCTION boom() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'boom'; END; $$;
         CREATE TRIGGER boom BEFORE DELETE ON github_credentials FOR EACH ROW EXECUTE FUNCTION boom();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_until(&pool, u, Step::Erase).await.unwrap_err();
    assert_eq!(error.0, Step::Credentials);
    assert!(!error.to_string().contains(&u.to_string()));
    assert_eq!(state(&pool, u).await.unwrap(), AccountState::Blocked);
    assert!(
        sessions::validate(&pool, &token, Policy::default())
            .await
            .unwrap()
            .is_none()
    );
    // Consents were already withdrawn before the failing step.
    let withdrawn: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM consent_records WHERE user_id = $1 AND action = 'withdrawn'",
    )
    .bind(u)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(withdrawn, 2);

    sqlx::raw_sql("DROP TRIGGER boom ON github_credentials")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sweep(&pool, 10).await.unwrap(), (1, 0));
    assert_eq!(user_rows(&pool, u).await, 0);
    // Repeating is safe and reports the same state.
    assert_eq!(finish(&pool, u).await.unwrap(), AccountState::Deleted);
    assert_eq!(sweep(&pool, 10).await.unwrap(), (0, 0));
    assert_eq!(count(&pool, "deleted_accounts", "id", u).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn stale_worker_cannot_publish_after_deletion(pool: PgPool) {
    let u = user(&pool).await;
    let mut job = NewJob::new("analysis", serde_json::json!({}));
    job.owner_id = Some(u);
    jobs::enqueue(&pool, &job).await.unwrap();
    let kinds = ["analysis".to_owned()];
    let claimed = jobs::claim(&pool, &kinds, Duration::from_secs(60))
        .await
        .unwrap()
        .unwrap();

    begin(&pool, u).await.unwrap();
    run_until(&pool, u, Step::Jobs).await.unwrap();
    // After the jobs step the fence has moved: the old holder is out.
    assert_eq!(
        jobs::heartbeat(&pool, claimed.id, claimed.fence, Duration::from_secs(60))
            .await
            .unwrap(),
        Lease::Lost
    );
    assert!(
        !jobs::complete(&pool, claimed.id, claimed.fence)
            .await
            .unwrap()
    );
    assert_eq!(finish(&pool, u).await.unwrap(), AccountState::Deleted);
    assert!(
        !jobs::complete(&pool, claimed.id, claimed.fence)
            .await
            .unwrap()
    );
    assert!(
        jobs::claim(&pool, &kinds, Duration::from_secs(60))
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn tombstone_blocks_revival_and_new_jobs(pool: PgPool) {
    let u = user(&pool).await;
    let mut job = NewJob::new("analysis", serde_json::json!({}));
    job.owner_id = Some(u);
    begin(&pool, u).await.unwrap();
    // While blocked, an old job cannot be enqueued for the account.
    assert!(jobs::enqueue(&pool, &job).await.is_err());
    finish(&pool, u).await.unwrap();
    assert!(jobs::enqueue(&pool, &job).await.is_err());
    // Re-creating the same id (restored backup, old job) is rejected.
    assert!(
        sqlx::query("INSERT INTO users (id) VALUES ($1)")
            .bind(u)
            .execute(&pool)
            .await
            .is_err()
    );
    assert_eq!(count(&pool, "users", "id", u).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn tombstone_has_no_personal_data_and_usage_rows_are_kept(pool: PgPool) {
    let (u, _) = populated(&pool, 7).await;
    let project: Uuid = sqlx::query_scalar(
        "WITH i AS (
             INSERT INTO github_installations (app_id, environment, installation_id, account_id,
                 account_type, repository_selection, contents_read, metadata_read, status, verified_at)
             VALUES (10, 'development', 20, 30, 'Organization', 'selected', true, true, 'active', now())
             RETURNING id),
         g AS (
             INSERT INTO github_integrations (user_id, installation_id, github_user_id, status, verified_at)
             SELECT $1, id, 40, 'active', now() FROM i RETURNING id)
         INSERT INTO projects (owner_id, integration_id, repository_id, selected_branch)
         SELECT $1, id, 50, 'main' FROM g RETURNING id",
    )
    .bind(u)
    .fetch_one(&pool)
    .await
    .unwrap();
    // The ledger records the user and project (#69); deletion must clear both.
    let call = CallStart {
        account: u.to_string(),
        service: "svc".into(),
        call_id: "c1".into(),
        job_id: "j1".into(),
        user_id: Some(u.to_string()),
        project_id: Some(project.to_string()),
        model: "m".into(),
        reserved_micro_credits: 1,
        timeout: Duration::from_secs(60),
    };
    let limits = Limits {
        daily_micro_credits: 10,
        concurrent_calls: 1,
        margin_percent: 0,
        user_daily_micro_credits: None,
    };
    PgLedger(pool.clone()).begin(&call, limits).await.unwrap();
    let named: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ai_usage WHERE user_id = $1 AND project_id = $2")
            .bind(u)
            .bind(project)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(named, 1);
    begin(&pool, u).await.unwrap();
    finish(&pool, u).await.unwrap();
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns
         WHERE table_name = 'deleted_accounts' ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(columns, ["deleted_at", "id"]);
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ai_usage WHERE user_id IS NULL AND project_id IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kept, 1);
    let login_left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM github_identities WHERE login = 'someone'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(login_left, 0);
}
