//! Database tests. Each `#[sqlx::test]` gets a fresh database created from
//! `DATABASE_URL` with all migrations applied, and dropped afterwards.

use sqlx::PgPool;
use unfolding_adapters::db;

async fn insert_user(pool: &PgPool) -> sqlx::types::Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn insert_session(
    pool: &PgPool,
    user: sqlx::types::Uuid,
    hash: &[u8],
    ttl: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, expires_at) \
         VALUES ($1, $2, now() + $3::interval)",
    )
    .bind(user)
    .bind(hash)
    .bind(ttl)
    .execute(pool)
    .await
    .map(|_| ())
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn migrations_apply_and_ping_succeeds(pool: PgPool) {
    db::ping(&pool).await.unwrap();
    // Running again is a no-op.
    db::migrate(&pool).await.unwrap();
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn session_token_hash_is_unique_and_sized(pool: PgPool) {
    let user = insert_user(&pool).await;
    insert_session(&pool, user, &[7; 32], "1 hour")
        .await
        .unwrap();
    assert!(
        insert_session(&pool, user, &[7; 32], "1 hour")
            .await
            .is_err()
    );
    assert!(
        insert_session(&pool, user, &[1; 16], "1 hour")
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn session_must_expire_after_creation(pool: PgPool) {
    let user = insert_user(&pool).await;
    assert!(
        insert_session(&pool, user, &[2; 32], "-1 second")
            .await
            .is_err()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn deleting_a_user_removes_their_sessions(pool: PgPool) {
    let user = insert_user(&pool).await;
    insert_session(&pool, user, &[3; 32], "1 hour")
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
