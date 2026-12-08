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

/// Issues a state that expires 10 minutes later (database clock). `None` when the session is no
/// longer live (revoked or past its absolute expiry) or its user is being deleted: nothing is
/// stored. Idle expiry is enforced by `sessions::validate`, which the caller runs just before.
pub async fn issue(
    pool: &PgPool,
    session: sessions::Active,
    purpose: Purpose,
) -> Result<Option<String>, sessions::Error> {
    let token = random_token()?;
    let (name, installation_id) = purpose.parts();
    let done = sqlx::query(
        "INSERT INTO github_connection_states
         (state_hash, purpose, user_id, session_id, installation_id, expires_at)
         SELECT $1, $2, s.user_id, s.id, $5, now() + interval '10 minutes'
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.id = $4 AND s.user_id = $3 AND s.revoked_at IS NULL
           AND s.expires_at > now() AND u.deletion_started_at IS NULL",
    )
    .bind(&hash_token(&token)[..])
    .bind(name)
    .bind(session.user_id)
    .bind(session.session_id)
    .bind(installation_id)
    .execute(pool)
    .await?;
    Ok((done.rows_affected() == 1).then_some(token))
}

/// Spends a live state of `purpose` issued to this exact user and session, while that session is
/// still live (not revoked, not past its absolute expiry, user not being deleted).
/// Returns its installation hint (`Some(None)` for install). Wrong, expired, spent,
/// cross-session or dead-session values return `None` and leave every row unchanged.
pub async fn consume(
    pool: &PgPool,
    session: sessions::Active,
    purpose: &str,
    token: &str,
) -> Result<Option<Option<i64>>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE github_connection_states c SET consumed_at = now()
         WHERE c.state_hash = $1 AND c.purpose = $2 AND c.user_id = $3 AND c.session_id = $4
           AND c.consumed_at IS NULL AND c.expires_at > now()
           AND EXISTS (SELECT 1 FROM sessions s JOIN users u ON u.id = s.user_id
                       WHERE s.id = c.session_id AND s.user_id = c.user_id
                         AND s.revoked_at IS NULL AND s.expires_at > now()
                         AND u.deletion_started_at IS NULL)
         RETURNING c.installation_id",
    )
    .bind(&hash_token(token)[..])
    .bind(purpose)
    .bind(session.user_id)
    .bind(session.session_id)
    .fetch_optional(pool)
    .await
}

/// Deletes states that can never be used again: expired or already spent. Returns rows removed.
pub async fn purge_dead(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM github_connection_states WHERE expires_at < now() OR consumed_at IS NOT NULL",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}
