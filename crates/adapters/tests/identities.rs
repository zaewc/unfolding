use sqlx::PgPool;
use unfolding_adapters::{db, identities};

async fn users(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn identities_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM github_identities")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn first_sign_in_creates_one_user_and_repeats_reuse_it(pool: PgPool) {
    let first = identities::user_for_github(&pool, 583231, "octo")
        .await
        .unwrap();
    let again = identities::user_for_github(&pool, 583231, "octo")
        .await
        .unwrap();
    assert_eq!(first, again);
    assert_eq!(users(&pool).await, 1);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn renamed_login_keeps_the_user_and_updates_the_display_name(pool: PgPool) {
    let before = identities::user_for_github(&pool, 7, "old-name")
        .await
        .unwrap();
    let after = identities::user_for_github(&pool, 7, "new-name")
        .await
        .unwrap();
    assert_eq!(before, after);
    let login: String = sqlx::query_scalar("SELECT login FROM github_identities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(login, "new-name");
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_login_reclaimed_by_another_account_is_a_different_user(pool: PgPool) {
    let a = identities::user_for_github(&pool, 1, "shared-name")
        .await
        .unwrap();
    let b = identities::user_for_github(&pool, 2, "shared-name")
        .await
        .unwrap();
    assert_ne!(a, b);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn concurrent_first_sign_ins_create_a_single_user(pool: PgPool) {
    let tasks: Vec<_> = (0..12)
        .map(|_| {
            let pool = pool.clone();
            tokio::spawn(async move {
                identities::user_for_github(&pool, 99, "racer")
                    .await
                    .unwrap()
            })
        })
        .collect();
    let mut ids = Vec::new();
    for t in tasks {
        ids.push(t.await.unwrap());
    }
    assert!(
        ids.windows(2).all(|w| w[0] == w[1]),
        "all callers got the same user"
    );
    assert_eq!(users(&pool).await, 1, "no orphan users");
    assert_eq!(identities_count(&pool).await, 1);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn deleting_the_user_removes_the_identity(pool: PgPool) {
    let user = identities::user_for_github(&pool, 5, "gone").await.unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(identities_count(&pool).await, 0);
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn login_is_looked_up_by_user_and_absent_without_an_identity(pool: PgPool) {
    let user = identities::user_for_github(&pool, 8, "octo").await.unwrap();
    assert_eq!(
        identities::login_for_user(&pool, user)
            .await
            .unwrap()
            .as_deref(),
        Some("octo")
    );
    let bare: sqlx::types::Uuid =
        sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(identities::login_for_user(&pool, bare).await.unwrap(), None);
}
