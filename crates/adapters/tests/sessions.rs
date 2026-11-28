//! Session lifecycle against a real database.

use std::time::Duration;

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::db;
use unfolding_adapters::sessions::{self, Policy};

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn issued_token_validates_and_only_its_hash_is_stored(pool: PgPool) {
    let uid = user(&pool).await;
    let issued = sessions::issue(&pool, uid, Policy::default())
        .await
        .unwrap();
    let active = sessions::validate(&pool, &issued.token, Policy::default())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (active.user_id, active.session_id),
        (uid, issued.session_id)
    );

    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, sessions::hash_token(&issued.token));
    assert!(!String::from_utf8_lossy(&stored).contains(&issued.token));

    assert!(
        sessions::validate(&pool, "not-a-real-token", Policy::default())
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn revoked_expired_and_idle_sessions_are_rejected(pool: PgPool) {
    let uid = user(&pool).await;
    let p = Policy::default();

    let revoked = sessions::issue(&pool, uid, p).await.unwrap();
    assert!(sessions::revoke(&pool, &revoked.token).await.unwrap());
    assert!(!sessions::revoke(&pool, &revoked.token).await.unwrap());
    assert!(
        sessions::validate(&pool, &revoked.token, p)
            .await
            .unwrap()
            .is_none()
    );

    let expired = sessions::issue(&pool, uid, p).await.unwrap();
    sqlx::query("UPDATE sessions SET created_at = now() - interval '2 days', expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(expired.session_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        sessions::validate(&pool, &expired.token, p)
            .await
            .unwrap()
            .is_none()
    );

    let idle = sessions::issue(&pool, uid, p).await.unwrap();
    sqlx::query("UPDATE sessions SET last_seen_at = now() - interval '8 days' WHERE id = $1")
        .bind(idle.session_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        sessions::validate(&pool, &idle.token, p)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn validation_refreshes_idle_time(pool: PgPool) {
    let uid = user(&pool).await;
    let p = Policy {
        idle: Duration::from_secs(3600),
        ..Policy::default()
    };
    let s = sessions::issue(&pool, uid, p).await.unwrap();
    sqlx::query("UPDATE sessions SET last_seen_at = now() - interval '59 minutes' WHERE id = $1")
        .bind(s.session_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        sessions::validate(&pool, &s.token, p)
            .await
            .unwrap()
            .is_some()
    );
    let age: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM now() - last_seen_at)::float8 FROM sessions WHERE id = $1",
    )
    .bind(s.session_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(age < 60.0, "visit was recorded, age {age}s");
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn rotation_replaces_the_token_for_the_same_user(pool: PgPool) {
    let uid = user(&pool).await;
    let p = Policy::default();
    let old = sessions::issue(&pool, uid, p).await.unwrap();
    let new = sessions::rotate(&pool, &old.token, p)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(old.token, new.token);
    assert!(
        sessions::validate(&pool, &old.token, p)
            .await
            .unwrap()
            .is_none()
    );
    let active = sessions::validate(&pool, &new.token, p)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(active.user_id, uid);
    // The old token cannot be rotated again (no session fixation replay).
    assert!(
        sessions::rotate(&pool, &old.token, p)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn revoke_all_only_touches_that_user(pool: PgPool) {
    let (a, b) = (user(&pool).await, user(&pool).await);
    let p = Policy::default();
    let a1 = sessions::issue(&pool, a, p).await.unwrap();
    let a2 = sessions::issue(&pool, a, p).await.unwrap();
    let b1 = sessions::issue(&pool, b, p).await.unwrap();
    assert_eq!(sessions::revoke_all(&pool, a).await.unwrap(), 2);
    assert!(
        sessions::validate(&pool, &a1.token, p)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions::validate(&pool, &a2.token, p)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions::validate(&pool, &b1.token, p)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn purge_removes_only_dead_sessions(pool: PgPool) {
    let uid = user(&pool).await;
    let p = Policy::default();
    let live = sessions::issue(&pool, uid, p).await.unwrap();
    let dead = sessions::issue(&pool, uid, p).await.unwrap();
    sqlx::query("UPDATE sessions SET revoked_at = now() - interval '2 days' WHERE id = $1")
        .bind(dead.session_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sessions::purge_dead(&pool).await.unwrap(), 1);
    assert!(
        sessions::validate(&pool, &live.token, p)
            .await
            .unwrap()
            .is_some()
    );
}
