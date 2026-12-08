//! One-use connection states (#282/#319) against a real database: binding, single use
//! including concurrent consumption, expiry, session and user lifecycle, and hash-only storage.

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::connection_states::{Purpose, consume, issue, purge_dead};
use unfolding_adapters::db;
use unfolding_adapters::sessions::{self, Active, Policy};

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A live session of `user`: (cookie token, validated session).
async fn session(pool: &PgPool, user: Uuid) -> (String, Active) {
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    let active = sessions::validate(pool, &issued.token, Policy::default())
        .await
        .unwrap()
        .unwrap();
    (issued.token, active)
}

async fn count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM github_connection_states")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_state_is_stored_only_as_its_hash_and_is_spent_once(pool: PgPool) {
    let (_, active) = session(&pool, user(&pool).await).await;
    let token = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT state_hash FROM github_connection_states")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, sessions::hash_token(&token));
    // The opaque value itself is never a stored key.
    let raw: i64 =
        sqlx::query_scalar("SELECT count(*) FROM github_connection_states WHERE state_hash = $1")
            .bind(token.as_bytes())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(raw, 0);

    assert_eq!(
        consume(&pool, active, "install", &token).await.unwrap(),
        Some(None)
    );
    assert_eq!(
        consume(&pool, active, "install", &token).await.unwrap(),
        None,
        "replay"
    );
    let hint = issue(&pool, active, Purpose::Reauthorize(77))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        consume(&pool, active, "reauthorize", &hint).await.unwrap(),
        Some(Some(77))
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_wrong_purpose_session_user_or_value_cannot_spend_it_and_changes_nothing(pool: PgPool) {
    let owner = user(&pool).await;
    let (_, first) = session(&pool, owner).await;
    let (_, second) = session(&pool, owner).await;
    let (_, stranger) = session(&pool, user(&pool).await).await;
    let token = issue(&pool, first, Purpose::Install)
        .await
        .unwrap()
        .unwrap();

    for (who, purpose, value) in [
        (first, "reauthorize", token.as_str()),
        (second, "install", token.as_str()),
        (stranger, "install", token.as_str()),
        (first, "install", "not-the-value"),
        (first, "install", ""),
    ] {
        assert_eq!(consume(&pool, who, purpose, value).await.unwrap(), None);
    }
    let spent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM github_connection_states WHERE consumed_at IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(spent, 0, "failed attempts must not spend the state");
    assert_eq!(
        consume(&pool, first, "install", &token).await.unwrap(),
        Some(None)
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn concurrent_consumption_spends_exactly_once(pool: PgPool) {
    let (_, active) = session(&pool, user(&pool).await).await;
    let token = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let pool = pool.clone();
            let token = token.clone();
            tokio::spawn(async move { consume(&pool, active, "install", &token).await.unwrap() })
        })
        .collect();
    let mut spent = 0;
    for task in tasks {
        if task.await.unwrap().is_some() {
            spent += 1;
        }
    }
    assert_eq!(spent, 1);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn an_expired_state_is_rejected_and_cleanup_removes_only_dead_rows(pool: PgPool) {
    let (_, active) = session(&pool, user(&pool).await).await;
    let expired = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    let spent = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    let live = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE github_connection_states SET expires_at = now() - interval '1 second' WHERE state_hash = $1")
        .bind(&sessions::hash_token(&expired)[..])
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        consume(&pool, active, "install", &expired).await.unwrap(),
        None
    );
    assert!(
        consume(&pool, active, "install", &spent)
            .await
            .unwrap()
            .is_some()
    );

    assert_eq!(purge_dead(&pool).await.unwrap(), 2);
    assert_eq!(count(&pool).await, 1);
    assert_eq!(
        consume(&pool, active, "install", &live).await.unwrap(),
        Some(None),
        "the live state survives cleanup"
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_revoked_or_expired_session_can_neither_issue_nor_spend(pool: PgPool) {
    let owner = user(&pool).await;
    let (cookie, active) = session(&pool, owner).await;
    let token = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();

    assert!(sessions::revoke(&pool, &cookie).await.unwrap());
    // `active` is a stale handle obtained before the revocation.
    assert_eq!(
        consume(&pool, active, "install", &token).await.unwrap(),
        None
    );
    assert!(
        issue(&pool, active, Purpose::Install)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(count(&pool).await, 1, "nothing was stored or spent");

    let (_, past_expiry) = session(&pool, owner).await;
    let live = issue(&pool, past_expiry, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE sessions SET created_at = now() - interval '2 days', expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(past_expiry.session_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        consume(&pool, past_expiry, "install", &live).await.unwrap(),
        None
    );
    assert!(
        issue(&pool, past_expiry, Purpose::Install)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn account_deletion_blocks_states_and_session_or_user_deletion_cascades(pool: PgPool) {
    let owner = user(&pool).await;
    let (_, active) = session(&pool, owner).await;
    let token = issue(&pool, active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE users SET deletion_started_at = now() WHERE id = $1")
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        consume(&pool, active, "install", &token).await.unwrap(),
        None
    );
    assert!(
        issue(&pool, active, Purpose::Install)
            .await
            .unwrap()
            .is_none()
    );

    sqlx::query("DELETE FROM sessions WHERE id = $1")
        .bind(active.session_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        count(&pool).await,
        0,
        "deleting the session removes its states"
    );

    let other = user(&pool).await;
    let (_, other_active) = session(&pool, other).await;
    issue(&pool, other_active, Purpose::Install)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(count(&pool).await, 1);
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        count(&pool).await,
        0,
        "deleting the user removes its states"
    );
}
