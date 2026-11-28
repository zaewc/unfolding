//! Maps a GitHub account to a service user. Matching uses only GitHub's numeric
//! id; the login is display data refreshed on every sign-in.

use sqlx::PgPool;
use sqlx::types::Uuid;

/// The user for this GitHub account, created on first sign-in. Safe to call
/// concurrently: two first sign-ins of the same account yield one user.
pub async fn user_for_github(
    pool: &PgPool,
    github_user_id: i64,
    login: &str,
) -> Result<Uuid, sqlx::Error> {
    for _ in 0..3 {
        let mut tx = pool.begin().await?;
        let existing = sqlx::query_scalar!(
            "UPDATE github_identities SET login = $2, updated_at = now()
             WHERE github_user_id = $1 RETURNING user_id",
            github_user_id,
            login,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(user_id) = existing {
            tx.commit().await?;
            return Ok(user_id);
        }
        let user_id = sqlx::query_scalar!("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(&mut *tx)
            .await?;
        let inserted = sqlx::query!(
            "INSERT INTO github_identities (github_user_id, user_id, login)
             VALUES ($1, $2, $3) ON CONFLICT (github_user_id) DO NOTHING",
            github_user_id,
            user_id,
            login,
        )
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 1 {
            tx.commit().await?;
            return Ok(user_id);
        }
        // Another sign-in created the identity first: drop our user and look it up.
        tx.rollback().await?;
    }
    Err(sqlx::Error::RowNotFound)
}

/// The display name last seen for a user's GitHub account, if linked.
pub async fn login_for_user(pool: &PgPool, user_id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT login FROM github_identities WHERE user_id = $1",
        user_id
    )
    .fetch_optional(pool)
    .await
}
