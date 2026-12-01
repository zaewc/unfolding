//! Document store tests with synthetic bytes only.

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::document_store::{get, list, open, store, sweep_expired};
use unfolding_domain::consent::{ConsentItem::*, ConsentStore, Gate};
use unfolding_domain::document::DocumentError;

const BYTES: &[u8] = b"%PDF-1.7 synthetic-marker-bytes";

fn cipher() -> EnvelopeCipher {
    EnvelopeCipher::new("k1", vec![("k1".to_owned(), [7; 32])]).unwrap()
}

async fn user(pool: &PgPool, consented: bool) -> Uuid {
    let u: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    if consented {
        PgConsentStore::new(pool.clone())
            .grant(u, Storage, "kr.v1", 1)
            .await
            .unwrap();
    }
    u
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn needs_consent_stores_ciphertext_and_isolates_users(pool: PgPool) {
    let c = cipher();
    let none = user(&pool, false).await;
    assert_eq!(
        store(&pool, &c, Gate::default(), none, BYTES, 14)
            .await
            .unwrap_err(),
        DocumentError::ConsentRequired
    );

    let a = user(&pool, true).await;
    let b = user(&pool, true).await;
    let meta = store(&pool, &c, Gate::default(), a, BYTES, 14)
        .await
        .unwrap();
    assert_eq!(meta.byte_size, BYTES.len() as i64);
    assert_eq!(meta.state, "stored");
    assert!(meta.expires_at > meta.created_at);

    // Ciphertext at rest: neither the magic nor the content appears in the row.
    let (wrapped, cipher_bytes): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT wrapped_key, ciphertext FROM document_versions WHERE id = $1")
            .bind(meta.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    for stored in [&wrapped, &cipher_bytes] {
        assert!(!stored.windows(5).any(|w| w == b"%PDF-"));
        assert!(!stored.windows(16).any(|w| w == b"synthetic-marker"));
    }
    assert_eq!(open(&pool, &c, a, meta.id).await.unwrap().unwrap(), BYTES);

    // Another user sees and opens nothing, even with the id.
    assert!(get(&pool, b, meta.id).await.unwrap().is_none());
    assert!(open(&pool, &c, b, meta.id).await.unwrap().is_none());
    assert!(list(&pool, b).await.unwrap().is_empty());
    assert_eq!(list(&pool, a).await.unwrap(), vec![meta.clone()]);

    // Same bytes again by the same user: same row; other user gets their own.
    let again = store(&pool, &c, Gate::default(), a, BYTES, 14)
        .await
        .unwrap();
    assert_eq!(again.id, meta.id);
    let other = store(&pool, &c, Gate::default(), b, BYTES, 14)
        .await
        .unwrap();
    assert_ne!(other.id, meta.id);

    // A row moved to another user does not open (cipher context binds the owner).
    sqlx::query("UPDATE document_versions SET user_id = $1 WHERE id = $2")
        .bind(none)
        .bind(meta.id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        open(&pool, &c, none, meta.id).await.unwrap_err(),
        DocumentError::Unavailable
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn withdrawing_storage_consent_deletes_only_that_users_bytes(pool: PgPool) {
    let c = cipher();
    let a = user(&pool, true).await;
    let b = user(&pool, true).await;
    store(&pool, &c, Gate::default(), a, BYTES, 14)
        .await
        .unwrap();
    store(&pool, &c, Gate::default(), b, BYTES, 14)
        .await
        .unwrap();
    PgConsentStore::new(pool.clone())
        .withdraw(a, Storage)
        .await
        .unwrap();
    assert!(list(&pool, a).await.unwrap().is_empty());
    assert_eq!(list(&pool, b).await.unwrap().len(), 1);
    assert_eq!(
        store(&pool, &c, Gate::default(), a, BYTES, 14)
            .await
            .unwrap_err(),
        DocumentError::ConsentRequired
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn sweeper_deletes_expired_documents_only(pool: PgPool) {
    let c = cipher();
    let a = user(&pool, true).await;
    let old = store(&pool, &c, Gate::default(), a, BYTES, 14)
        .await
        .unwrap();
    let fresh = store(&pool, &c, Gate::default(), a, b"%PDF-1.4 other", 14)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE document_versions SET expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(old.id)
    .execute(&pool)
    .await
    .unwrap();
    // Expired documents are invisible even before the sweep runs.
    assert!(get(&pool, a, old.id).await.unwrap().is_none());
    assert_eq!(sweep_expired(&pool).await.unwrap(), 1);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM document_versions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1);
    assert!(get(&pool, a, fresh.id).await.unwrap().is_some());
    assert_eq!(sweep_expired(&pool).await.unwrap(), 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn deleting_the_user_cascades(pool: PgPool) {
    let a = user(&pool, true).await;
    store(&pool, &cipher(), Gate::default(), a, BYTES, 14)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM document_versions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn account_deletion_removes_documents(pool: PgPool) {
    let a = user(&pool, true).await;
    let b = user(&pool, true).await;
    for u in [a, b] {
        store(&pool, &cipher(), Gate::default(), u, BYTES, 14)
            .await
            .unwrap();
    }
    assert!(
        unfolding_adapters::account_deletion::begin(&pool, a)
            .await
            .unwrap()
    );
    unfolding_adapters::account_deletion::finish(&pool, a)
        .await
        .unwrap();
    assert!(list(&pool, a).await.unwrap().is_empty());
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM document_versions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1);
}
