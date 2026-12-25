use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_domain::consent::{Attestations, ConsentError, ConsentItem::*, ConsentStore, Gate};

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM consent_records")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn default_is_nothing_granted(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let snapshot = store.snapshot(user(&pool).await).await.unwrap();
    assert_eq!(snapshot.generation, 0);
    for item in unfolding_domain::consent::ConsentItem::ALL {
        assert!(snapshot.state(item).is_none());
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn grants_follow_the_prerequisite_chain(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    assert_eq!(
        store.grant(u, Analysis, "local", 1).await.unwrap_err(),
        ConsentError::PrerequisiteMissing
    );
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    store.grant(u, Analysis, "local", 1).await.unwrap();
    assert_eq!(
        store.grant(u, AiImage, "p", 1).await.unwrap_err(),
        ConsentError::PrerequisiteMissing
    );
    // Records for C3 exist, yet the closed gate still denies it.
    let snapshot = store.grant(u, AiText, "p", 1).await.unwrap();
    assert!(snapshot.is_granted(AiText));
    assert!(!Gate::default().can_use(&snapshot, AiText));
    assert!(
        Gate {
            external_ai_enabled: true,
            external_image_enabled: true,
        }
        .can_use(&snapshot, AiText)
    );
    assert_eq!(rows(&pool).await, 3);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn invalid_scope_and_notice_are_refused_without_writing(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    for scope in ["", "has space", "résumé text"] {
        assert_eq!(
            store
                .grant_attested(u, Storage, scope, 1, Attestations::BOTH)
                .await
                .unwrap_err(),
            ConsentError::Invalid
        );
    }
    assert_eq!(
        store
            .grant_attested(u, Storage, "kr", 0, Attestations::BOTH)
            .await
            .unwrap_err(),
        ConsentError::Invalid
    );
    assert_eq!(rows(&pool).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn revision_bumps_on_scope_change_only(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    // Same grant again appends nothing.
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    assert_eq!(rows(&pool).await, 1);
    // Notice version alone: recorded, revision unchanged (F7).
    let s = store
        .grant_attested(u, Storage, "kr", 2, Attestations::BOTH)
        .await
        .unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 1);
    assert_eq!(s.state(Storage).unwrap().notice_version, 2);
    // Scope change: new revision (F6).
    let s = store
        .grant_attested(u, Storage, "other", 2, Attestations::BOTH)
        .await
        .unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 2);
    assert_eq!(s.state(Storage).unwrap().scope, "other");
    // Re-grant after withdrawal under changed scope bumps again.
    store.withdraw(u, Storage).await.unwrap();
    let s = store
        .grant_attested(u, Storage, "third", 2, Attestations::BOTH)
        .await
        .unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 3);
    // Re-grant after withdrawal under the same scope keeps the revision.
    store.withdraw(u, Storage).await.unwrap();
    let s = store
        .grant_attested(u, Storage, "third", 2, Attestations::BOTH)
        .await
        .unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 3);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn withdrawal_blocks_immediately_bumps_generation_and_cascades(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let open = Gate {
        external_ai_enabled: true,
        external_image_enabled: true,
    };
    let u = user(&pool).await;
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    store.grant(u, Analysis, "local", 1).await.unwrap();
    let before = store.grant(u, AiText, "p", 1).await.unwrap();
    assert!(open.can_use(&before, AiText));

    let after = store.withdraw(u, Analysis).await.unwrap();
    assert!(after.generation > before.generation);
    assert!(!open.can_use(&after, Analysis));
    assert!(!open.can_use(&after, AiText));
    assert!(open.can_use(&after, Storage));
    // The dependent was withdrawn too: granting C2 again does not revive C3.
    let again = store.grant(u, Analysis, "local", 1).await.unwrap();
    assert!(!again.is_granted(AiText));

    // Withdrawing something not granted changes nothing.
    let rows_before = rows(&pool).await;
    let same = store.withdraw(u, AiImage).await.unwrap();
    assert_eq!(same.generation, again.generation);
    assert_eq!(rows(&pool).await, rows_before);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn users_are_isolated(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let (a, b) = (user(&pool).await, user(&pool).await);
    store
        .grant_attested(a, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    store
        .grant_attested(b, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    store.withdraw(a, Storage).await.unwrap();
    let sa = store.snapshot(a).await.unwrap();
    let sb = store.snapshot(b).await.unwrap();
    assert!(!sa.is_granted(Storage) && sa.generation == 1);
    assert!(sb.is_granted(Storage) && sb.generation == 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn records_cannot_be_updated_and_cascade_with_the_user(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    let update = sqlx::query("UPDATE consent_records SET action = 'withdrawn'")
        .execute(&pool)
        .await;
    assert!(update.is_err());
    assert_eq!(rows(&pool).await, 1);
    let bad_item = sqlx::query(
        "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope)
         VALUES ($1, 'C1', 'granted', 1, 1, 'kr')",
    )
    .bind(u)
    .execute(&pool)
    .await;
    assert!(bad_item.is_err());
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(u)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(rows(&pool).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn debug_output_holds_no_user_data(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    let error = store
        .grant_attested(u, Storage, "bad scope", 1, Attestations::BOTH)
        .await
        .unwrap_err();
    let text = format!("{store:?} {error:?} {error}");
    assert!(!text.contains("bad scope") && !text.contains(&u.to_string()));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn storage_grant_needs_both_attestations_and_other_items_do_not(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    for (third_party, age_14_plus) in [(false, false), (true, false), (false, true)] {
        let a = Attestations {
            third_party,
            age_14_plus,
        };
        assert_eq!(
            store
                .grant_attested(u, Storage, "kr", 1, a)
                .await
                .unwrap_err(),
            ConsentError::AttestationRequired
        );
    }
    assert_eq!(
        store.grant(u, Storage, "kr", 1).await.unwrap_err(),
        ConsentError::AttestationRequired
    );
    assert_eq!(rows(&pool).await, 0);
    let s = store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    assert!(s.storage_attested() && s.is_granted(Storage));
    // Other items need none and never store any.
    store.grant(u, Analysis, "local", 1).await.unwrap();
    let stamped: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM consent_records WHERE item <> 'storage'
           AND (third_party_attested_at IS NOT NULL OR age_14_plus_attested_at IS NOT NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stamped, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn old_records_do_not_satisfy_and_a_same_scope_regrant_adds_the_attestations(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    // A row as written before #304: no attestation columns.
    sqlx::query(
        "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope)
         VALUES ($1, 'storage', 'granted', 1, 1, 'kr')",
    )
    .bind(u)
    .execute(&pool)
    .await
    .unwrap();
    let old = store.snapshot(u).await.unwrap();
    assert!(old.is_granted(Storage) && !old.storage_attested());
    assert!(Gate::default().can_use(&old, Storage) && !Gate::default().can_store(&old));
    assert_eq!(
        store.grant(u, Storage, "kr", 1).await.unwrap_err(),
        ConsentError::AttestationRequired
    );
    let s = store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    assert!(Gate::default().can_store(&s));
    // Same scope keeps the revision; a new row was appended, nothing updated.
    assert_eq!(s.state(Storage).unwrap().revision, 1);
    assert_eq!(rows(&pool).await, 2);
    // Repeating the attested grant is a no-op.
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    assert_eq!(rows(&pool).await, 2);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn withdrawal_clears_attestation_and_a_regrant_needs_them_again(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let (a, b) = (user(&pool).await, user(&pool).await);
    for u in [a, b] {
        store
            .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
            .await
            .unwrap();
    }
    let s = store.withdraw(a, Storage).await.unwrap();
    assert!(!s.storage_attested() && !Gate::default().can_store(&s));
    assert!(store.snapshot(b).await.unwrap().storage_attested());
    assert_eq!(
        store.grant(a, Storage, "kr", 1).await.unwrap_err(),
        ConsentError::AttestationRequired
    );
    let withdrawn: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM consent_records WHERE action = 'withdrawn'
           AND (third_party_attested_at IS NOT NULL OR age_14_plus_attested_at IS NOT NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(withdrawn, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn attestation_columns_are_append_only_and_hold_no_birth_date(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    let update = sqlx::query("UPDATE consent_records SET third_party_attested_at = NULL")
        .execute(&pool)
        .await;
    assert!(update.is_err());
    // Attestations are only allowed on storage grants.
    let bad = sqlx::query(
        "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope,
                                      age_14_plus_attested_at)
         VALUES ($1, 'analysis', 'granted', 1, 1, 'kr', now())",
    )
    .bind(u)
    .execute(&pool)
    .await;
    assert!(bad.is_err());
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns WHERE table_name = 'consent_records'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(!columns.iter().any(|c| c.contains("birth") || c == "age"));
    let text = format!("{:?}", store.snapshot(u).await.unwrap());
    assert!(!text.contains(&u.to_string()));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn code_and_document_consents_do_not_touch_each_other(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    let age = Attestations {
        age_14_plus: true,
        ..Attestations::default()
    };
    assert_eq!(
        store.grant(u, AiCode, "p", 1).await.unwrap_err(),
        ConsentError::AttestationRequired
    );
    assert_eq!(rows(&pool).await, 0);
    // No document consent is needed, and only the age is stored.
    let code = store.grant_attested(u, AiCode, "p", 1, Attestations::BOTH);
    let snapshot = code.await.unwrap();
    let state = snapshot.state(AiCode).unwrap();
    assert!(state.granted && state.age_14_plus_attested && !state.third_party_attested);
    store.grant_attested(u, AiCode, "p", 1, age).await.unwrap();
    assert_eq!(rows(&pool).await, 1, "an unchanged grant appends nothing");

    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    store.grant(u, Analysis, "local", 1).await.unwrap();
    store.grant(u, AiText, "p", 1).await.unwrap();
    for item in [AiText, Analysis, Storage] {
        let after = store.withdraw(u, item).await.unwrap();
        assert!(after.is_granted(AiCode) && !after.is_granted(item));
    }
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    let after = store.withdraw(u, AiCode).await.unwrap();
    assert!(after.is_granted(Storage) && !after.is_granted(AiCode));
}
