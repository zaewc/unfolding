//! Document store tests with synthetic bytes only.

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::document_store::{get, list, open, store, sweep_expired};
use unfolding_domain::consent::{Attestations, ConsentItem::*, ConsentStore, Gate};
use unfolding_domain::document::{DocumentError, Quota};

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
            .grant_attested(u, Storage, "kr.v1", 1, Attestations::BOTH)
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
        store(
            &pool,
            &c,
            Gate::default(),
            none,
            BYTES,
            14,
            unfolding_domain::document::Quota::UNLIMITED
        )
        .await
        .unwrap_err(),
        DocumentError::ConsentRequired
    );

    let a = user(&pool, true).await;
    let b = user(&pool, true).await;
    let meta = store(
        &pool,
        &c,
        Gate::default(),
        a,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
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
    let again = store(
        &pool,
        &c,
        Gate::default(),
        a,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    assert_eq!(again.id, meta.id);
    let other = store(
        &pool,
        &c,
        Gate::default(),
        b,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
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
    store(
        &pool,
        &c,
        Gate::default(),
        a,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    store(
        &pool,
        &c,
        Gate::default(),
        b,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    PgConsentStore::new(pool.clone())
        .withdraw(a, Storage)
        .await
        .unwrap();
    assert!(list(&pool, a).await.unwrap().is_empty());
    assert_eq!(list(&pool, b).await.unwrap().len(), 1);
    assert_eq!(
        store(
            &pool,
            &c,
            Gate::default(),
            a,
            BYTES,
            14,
            unfolding_domain::document::Quota::UNLIMITED
        )
        .await
        .unwrap_err(),
        DocumentError::ConsentRequired
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn sweeper_deletes_expired_documents_only(pool: PgPool) {
    let c = cipher();
    let a = user(&pool, true).await;
    let old = store(
        &pool,
        &c,
        Gate::default(),
        a,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    let fresh = store(
        &pool,
        &c,
        Gate::default(),
        a,
        b"%PDF-1.4 other",
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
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
    store(
        &pool,
        &cipher(),
        Gate::default(),
        a,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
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
        store(
            &pool,
            &cipher(),
            Gate::default(),
            u,
            BYTES,
            14,
            unfolding_domain::document::Quota::UNLIMITED,
        )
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

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn upload_needs_both_attestations_on_the_current_storage_consent(pool: PgPool) {
    let c = cipher();
    let u: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let other: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    // Storage consent as written before #304 does not allow upload.
    for who in [u, other] {
        sqlx::query(
            "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope)
             VALUES ($1, 'storage', 'granted', 1, 1, 'kr.v1')",
        )
        .bind(who)
        .execute(&pool)
        .await
        .unwrap();
    }
    let consent = PgConsentStore::new(pool.clone());
    assert_eq!(
        store(
            &pool,
            &c,
            Gate::default(),
            u,
            BYTES,
            14,
            unfolding_domain::document::Quota::UNLIMITED
        )
        .await
        .unwrap_err(),
        DocumentError::ConsentRequired
    );
    // Re-granting with the same scope records the attestations; only this user.
    consent
        .grant_attested(u, Storage, "kr.v1", 1, Attestations::BOTH)
        .await
        .unwrap();
    store(
        &pool,
        &c,
        Gate::default(),
        u,
        BYTES,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    assert_eq!(
        store(
            &pool,
            &c,
            Gate::default(),
            other,
            BYTES,
            14,
            unfolding_domain::document::Quota::UNLIMITED
        )
        .await
        .unwrap_err(),
        DocumentError::ConsentRequired
    );
    // Withdrawal removes the ability, and a plain re-grant is refused.
    consent.withdraw(u, Storage).await.unwrap();
    assert_eq!(
        store(
            &pool,
            &c,
            Gate::default(),
            u,
            b"%PDF-1.7 other",
            14,
            unfolding_domain::document::Quota::UNLIMITED
        )
        .await
        .unwrap_err(),
        DocumentError::ConsentRequired
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn quota_refuses_new_documents_and_stores_nothing(pool: PgPool) {
    let c = cipher();
    let (a, b) = (user(&pool, true).await, user(&pool, true).await);
    let rows = |u: Uuid| {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM document_versions WHERE user_id = $1")
            .bind(u)
            .fetch_one(&pool)
    };
    let two = Quota {
        max_documents: 2,
        max_bytes: 1 << 20,
    };
    let first = store(&pool, &c, Gate::default(), a, b"%PDF-1.7 one", 14, two)
        .await
        .unwrap();
    store(&pool, &c, Gate::default(), a, b"%PDF-1.7 two", 14, two)
        .await
        .unwrap();
    // Count cap: a third document is refused; Retry-After points at the oldest expiry.
    let DocumentError::QuotaExceeded { retry_after_secs } =
        store(&pool, &c, Gate::default(), a, b"%PDF-1.7 three", 14, two)
            .await
            .unwrap_err()
    else {
        panic!("expected a quota refusal");
    };
    assert!((13 * 86_400..=14 * 86_400).contains(&retry_after_secs));
    assert_eq!(rows(a).await.unwrap(), 2);
    // Same bytes again are not a new document: still answered, nothing added.
    let again = store(&pool, &c, Gate::default(), a, b"%PDF-1.7 one", 14, two)
        .await
        .unwrap();
    assert_eq!(again.id, first.id);
    // Per user: another user's quota is untouched.
    store(&pool, &c, Gate::default(), b, b"%PDF-1.7 three", 14, two)
        .await
        .unwrap();
    // Expired documents do not count.
    sqlx::query(
        "UPDATE document_versions SET expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(first.id)
    .execute(&pool)
    .await
    .unwrap();
    store(&pool, &c, Gate::default(), a, b"%PDF-1.7 three", 14, two)
        .await
        .unwrap();
    // Byte cap: 21 bytes stored; 12 more would pass 30.
    let c2 = user(&pool, true).await;
    let small = Quota {
        max_documents: 10,
        max_bytes: 30,
    };
    store(
        &pool,
        &c,
        Gate::default(),
        c2,
        b"%PDF-1.7 twenty-bytes",
        14,
        small,
    )
    .await
    .unwrap();
    assert!(matches!(
        store(&pool, &c, Gate::default(), c2, b"%PDF-1.7 abc", 14, small).await,
        Err(DocumentError::QuotaExceeded { .. })
    ));
    assert_eq!(rows(c2).await.unwrap(), 1);
}
