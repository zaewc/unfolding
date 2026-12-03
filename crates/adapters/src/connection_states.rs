//! One-use GitHub connection states (#282): CSRF/correlation, never authorization.
//! The browser sees the opaque value once; only its SHA-256 is stored.
use sqlx::PgPool;

use crate::sessions::{self, hash_token, random_token};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Install,
    /// Carries the unverified setup-callback installation ID to the re-auth step.
    Reauthorize(i64),
}

impl Purpose {
    fn parts(self) -> (&'static str, Option<i64>) {
        match self {
            Self::Install => ("install", None),
            Self::Reauthorize(id) => ("reauthorize", Some(id)),
        }
    }
}

/// Issues a state that expires 10 minutes later (database clock).
pub async fn issue(
    pool: &PgPool,
    session: sessions::Active,
    purpose: Purpose,
) -> Result<String, sessions::Error> {
    let token = random_token()?;
    let (name, installation_id) = purpose.parts();
    sqlx::query(
        "INSERT INTO github_connection_states
         (state_hash, purpose, user_id, session_id, installation_id, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + interval '10 minutes')",
    )
    .bind(&hash_token(&token)[..])
    .bind(name)
    .bind(session.user_id)
    .bind(session.session_id)
    .bind(installation_id)
    .execute(pool)
    .await?;
    Ok(token)
}

/// Spends a live state of `purpose` issued to this exact user and session.
/// Returns its installation hint (`Some(None)` for install). Wrong, expired,
/// spent or cross-session values return `None` and leave every row unchanged.
pub async fn consume(
    pool: &PgPool,
    session: sessions::Active,
    purpose: &str,
    token: &str,
) -> Result<Option<Option<i64>>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE github_connection_states SET consumed_at = now()
         WHERE state_hash = $1 AND purpose = $2 AND user_id = $3 AND session_id = $4
           AND consumed_at IS NULL AND expires_at > now()
         RETURNING installation_id",
    )
    .bind(&hash_token(token)[..])
    .bind(purpose)
    .bind(session.user_id)
    .bind(session.session_id)
    .fetch_optional(pool)
    .await
}
