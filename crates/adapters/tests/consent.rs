use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_domain::consent::{ConsentError, ConsentItem::*, ConsentStore, Gate};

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
    store.grant(u, Storage, "kr", 1).await.unwrap();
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
            external_ai_enabled: true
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
            store.grant(u, Storage, scope, 1).await.unwrap_err(),
            ConsentError::Invalid
        );
    }
    assert_eq!(
        store.grant(u, Storage, "kr", 0).await.unwrap_err(),
        ConsentError::Invalid
    );
    assert_eq!(rows(&pool).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn revision_bumps_on_scope_change_only(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let u = user(&pool).await;
    store.grant(u, Storage, "kr", 1).await.unwrap();
    // Same grant again appends nothing.
    store.grant(u, Storage, "kr", 1).await.unwrap();
    assert_eq!(rows(&pool).await, 1);
    // Notice version alone: recorded, revision unchanged (F7).
    let s = store.grant(u, Storage, "kr", 2).await.unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 1);
    assert_eq!(s.state(Storage).unwrap().notice_version, 2);
    // Scope change: new revision (F6).
    let s = store.grant(u, Storage, "other", 2).await.unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 2);
    assert_eq!(s.state(Storage).unwrap().scope, "other");
    // Re-grant after withdrawal under changed scope bumps again.
    store.withdraw(u, Storage).await.unwrap();
    let s = store.grant(u, Storage, "third", 2).await.unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 3);
    // Re-grant after withdrawal under the same scope keeps the revision.
    store.withdraw(u, Storage).await.unwrap();
    let s = store.grant(u, Storage, "third", 2).await.unwrap();
    assert_eq!(s.state(Storage).unwrap().revision, 3);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn withdrawal_blocks_immediately_bumps_generation_and_cascades(pool: PgPool) {
    let store = PgConsentStore::new(pool.clone());
    let open = Gate {
        external_ai_enabled: true,
    };
    let u = user(&pool).await;
    store.grant(u, Storage, "kr", 1).await.unwrap();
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
    store.grant(a, Storage, "kr", 1).await.unwrap();
    store.grant(b, Storage, "kr", 1).await.unwrap();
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
    store.grant(u, Storage, "kr", 1).await.unwrap();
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
    let error = store.grant(u, Storage, "bad scope", 1).await.unwrap_err();
    let text = format!("{store:?} {error:?} {error}");
    assert!(!text.contains("bad scope") && !text.contains(&u.to_string()));
}
