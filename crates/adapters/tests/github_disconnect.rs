//! User-initiated GitHub disconnect (#34) against the real schema.

use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::github_disconnect::disconnect;
use unfolding_adapters::github_integrations::{link_integration, verify_integration};
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_adapters::sessions::{self, Policy};

/// A user with identity, session, credential, an active Integration and two
/// Projects (one active, one suspended), each with a queued and a running job.
struct Fixture {
    user: Uuid,
    session: Uuid,
    installation: Uuid,
    integration: Uuid,
    projects: [Uuid; 2],
    jobs: [Uuid; 4],
}

async fn fixture(pool: &PgPool, github_id: i64) -> Fixture {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO github_identities (github_user_id, user_id, login) VALUES ($1, $2, 'someone')",
    )
    .bind(github_id)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    let session = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap()
        .session_id;
    let cipher = EnvelopeCipher::new("k1", [("k1".to_owned(), [1u8; 32])].into()).unwrap();
    unfolding_adapters::credential_store::save(pool, &cipher, user, "gho_secret_token")
        .await
        .unwrap();
    let installation: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',20,30,'Organization','selected',true,true,'active',now())
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE SET account_id = 30
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration: Uuid = sqlx::query_scalar(
        "INSERT INTO github_integrations
           (user_id, installation_id, github_user_id, status, verified_at, accessible_repository_ids)
         VALUES ($1,$2,$3,'active',now(),'{50,51}') RETURNING id",
    )
    .bind(user)
    .bind(installation)
    .bind(github_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let mut projects = [Uuid::nil(); 2];
    for (slot, repository_id) in projects.iter_mut().zip([50, 51]) {
        let record = NewProject {
            owner_id: user,
            integration_id: integration,
            repository_id,
            selected_branch: "main".into(),
        };
        *slot = create_project(pool, &record).await.unwrap().unwrap();
    }
    sqlx::query("UPDATE projects SET connection_state = 'suspended' WHERE id = $1")
        .bind(projects[1])
        .execute(pool)
        .await
        .unwrap();
    let mut jobs = [Uuid::nil(); 4];
    for (i, slot) in jobs.iter_mut().enumerate() {
        *slot = sqlx::query_scalar(
            "INSERT INTO jobs (kind, project_id, state, lease_until)
             VALUES ('x', $1, $2, CASE WHEN $2 = 'running' THEN now() + interval '1 hour' END)
             RETURNING id",
        )
        .bind(projects[i / 2])
        .bind(if i % 2 == 0 { "queued" } else { "running" })
        .fetch_one(pool)
        .await
        .unwrap();
    }
    Fixture {
        user,
        session,
        installation,
        integration,
        projects,
        jobs,
    }
}

async fn project(pool: &PgPool, id: Uuid) -> (String, i64) {
    sqlx::query_as("SELECT connection_state, generation FROM projects WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn job(pool: &PgPool, id: Uuid) -> (String, bool) {
    sqlx::query_as("SELECT state, cancel_requested FROM jobs WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn integration(pool: &PgPool, id: Uuid) -> (String, bool, Option<Vec<i64>>) {
    sqlx::query_as(
        "SELECT status, verified_at IS NOT NULL, accessible_repository_ids
         FROM github_integrations WHERE id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn count(pool: &PgPool, sql: &'static str, user: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

const CREDENTIALS: &str = "SELECT count(*) FROM github_credentials WHERE user_id = $1";
const LIVE_SESSIONS: &str =
    "SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL";

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn disconnect_restricts_everything_of_the_user_only(pool: PgPool) {
    let f = fixture(&pool, 1).await;
    let other = fixture(&pool, 2).await;

    assert_eq!(disconnect(&pool, f.user).await.unwrap(), 2);

    assert_eq!(
        integration(&pool, f.integration).await,
        ("disconnected".into(), true, None)
    );
    assert_eq!(
        project(&pool, f.projects[0]).await,
        ("disconnected".into(), 2)
    );
    assert_eq!(
        project(&pool, f.projects[1]).await,
        ("disconnected".into(), 2)
    );
    for (i, id) in f.jobs.into_iter().enumerate() {
        let expected = if i % 2 == 0 { "cancelled" } else { "running" };
        assert_eq!(job(&pool, id).await, (expected.into(), true));
    }
    assert_eq!(count(&pool, CREDENTIALS, f.user).await, 0);
    assert_eq!(count(&pool, LIVE_SESSIONS, f.user).await, 0);

    // The other user and the shared installation are untouched.
    assert_eq!(integration(&pool, other.integration).await.0, "active");
    assert_eq!(
        project(&pool, other.projects[0]).await,
        ("active".into(), 1)
    );
    assert_eq!(job(&pool, other.jobs[0]).await, ("queued".into(), false));
    assert_eq!(count(&pool, CREDENTIALS, other.user).await, 1);
    assert_eq!(count(&pool, LIVE_SESSIONS, other.user).await, 1);
    let installation: String =
        sqlx::query_scalar("SELECT status FROM github_installations WHERE id = $1")
            .bind(f.installation)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(installation, "active");

    // Repeating changes nothing further.
    assert_eq!(disconnect(&pool, f.user).await.unwrap(), 0);
    assert_eq!(
        project(&pool, f.projects[0]).await,
        ("disconnected".into(), 2)
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn failure_rolls_back_every_step(pool: PgPool) {
    let f = fixture(&pool, 1).await;
    sqlx::raw_sql(
        "CREATE FUNCTION boom() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'injected'; END $$;
         CREATE TRIGGER boom BEFORE DELETE ON github_credentials
         FOR EACH ROW EXECUTE FUNCTION boom();",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(disconnect(&pool, f.user).await.is_err());
    assert_eq!(integration(&pool, f.integration).await.0, "active");
    assert_eq!(project(&pool, f.projects[0]).await, ("active".into(), 1));
    assert_eq!(job(&pool, f.jobs[0]).await, ("queued".into(), false));
    assert_eq!(count(&pool, LIVE_SESSIONS, f.user).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn reconnect_needs_fresh_verification_and_restores_no_project(pool: PgPool) {
    let f = fixture(&pool, 1).await;
    disconnect(&pool, f.user).await.unwrap();

    let fresh = sessions::issue(&pool, f.user, Policy::default())
        .await
        .unwrap()
        .session_id;
    let (id, status) = link_integration(&pool, fresh, f.user, f.installation)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(id, f.integration);
    assert_eq!(status, "pending");
    assert_eq!(
        integration(&pool, f.integration).await,
        ("pending".into(), false, None)
    );
    assert_eq!(project(&pool, f.projects[0]).await.0, "disconnected");

    // A link that was not disconnected is reused as it is.
    let other = fixture(&pool, 2).await;
    let (_, status) = link_integration(&pool, other.session, other.user, other.installation)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(status, "active");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_revoked_session_cannot_reconnect_or_verify(pool: PgPool) {
    let f = fixture(&pool, 1).await;
    disconnect(&pool, f.user).await.unwrap();
    let before = integration(&pool, f.integration).await;
    assert_eq!(before.0, "disconnected");

    // The callback that started before the disconnect still holds the old session.
    assert!(
        link_integration(&pool, f.session, f.user, f.installation)
            .await
            .unwrap()
            .is_none()
    );
    let live = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    assert!(
        !verify_integration(&pool, f.session, f.user, f.integration, live, &[7])
            .await
            .unwrap()
    );
    assert_eq!(integration(&pool, f.integration).await, before);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_reconnect_holding_its_session_lock_finishes_before_the_disconnect(pool: PgPool) {
    let f = fixture(&pool, 1).await;
    // A reconnect in flight: it holds the session row `FOR SHARE`.
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM sessions WHERE id = $1 FOR SHARE")
        .bind(f.session)
        .fetch_one(&mut *holder)
        .await
        .unwrap();
    let racing = tokio::spawn({
        let (pool, user) = (pool.clone(), f.user);
        async move { disconnect(&pool, user).await }
    });
    // The disconnect waits for the reconnect instead of overtaking it.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!racing.is_finished());
    assert_eq!(integration(&pool, f.integration).await.0, "active");
    holder.commit().await.unwrap();
    racing.await.unwrap().unwrap();
    // Once it has committed, the old session writes nothing.
    assert!(
        link_integration(&pool, f.session, f.user, f.installation)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(integration(&pool, f.integration).await.0, "disconnected");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_disconnect_cancels_a_job_added_while_it_waited_for_the_project(pool: PgPool) {
    let f = fixture(&pool, 1).await;
    // A start in flight: it holds the project and has not added its job yet (#608).
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM projects WHERE id = $1 FOR SHARE")
        .bind(f.projects[0])
        .fetch_one(&mut *holder)
        .await
        .unwrap();
    let racing = tokio::spawn({
        let (pool, user) = (pool.clone(), f.user);
        async move { disconnect(&pool, user).await }
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!racing.is_finished());
    let added: Uuid =
        sqlx::query_scalar("INSERT INTO jobs (kind, project_id) VALUES ('x', $1) RETURNING id")
            .bind(f.projects[0])
            .fetch_one(&mut *holder)
            .await
            .unwrap();
    holder.commit().await.unwrap();
    assert_eq!(racing.await.unwrap().unwrap(), 2);
    assert_eq!(job(&pool, added).await, ("cancelled".into(), true));
}
