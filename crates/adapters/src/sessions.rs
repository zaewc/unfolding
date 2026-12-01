//! Server-side sessions. The browser holds a random token in an HttpOnly cookie;
//! the database holds only its SHA-256 hash, so a database leak cannot be
//! replayed as a login. A session ends at its absolute expiry, after an idle
//! period, or when revoked. Rotation (after login or privilege change) issues a
//! new token and revokes the old one in one transaction.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use sqlx::types::Uuid;

/// A new session. `token` is shown once, goes into the cookie, and is never stored.
#[derive(Debug)]
pub struct Issued {
    pub session_id: Uuid,
    pub token: String,
}

/// The identity a valid token resolves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Active {
    pub session_id: Uuid,
    pub user_id: Uuid,
}

/// Lifetimes applied when issuing and validating.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub absolute: Duration,
    pub idle: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            absolute: Duration::from_secs(30 * 24 * 3600),
            idle: Duration::from_secs(7 * 24 * 3600),
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Database(sqlx::Error),
    /// The operating system random source failed; no token was issued.
    Random,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(_) => f.write_str("session database error"),
            Self::Random => f.write_str("random source unavailable"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::Random => None,
        }
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// 32 random bytes, URL-safe base64 (43 characters). Also used for OAuth `state`.
pub fn random_token() -> Result<String, Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The value stored in `sessions.token_hash`.
pub fn hash_token(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn secs(d: Duration) -> f64 {
    d.as_secs_f64()
}

/// Starts a session for `user_id`.
pub async fn issue(pool: &PgPool, user_id: Uuid, policy: Policy) -> Result<Issued, Error> {
    let token = random_token()?;
    let session_id = sqlx::query_scalar!(
        r#"INSERT INTO sessions (user_id, token_hash, expires_at)
           VALUES ($1, $2, now() + $3::float8 * interval '1 second')
           RETURNING id"#,
        user_id,
        &hash_token(&token)[..],
        secs(policy.absolute),
    )
    .fetch_one(pool)
    .await?;
    Ok(Issued { session_id, token })
}

/// Resolves a token to its session if it is live, and records the visit.
/// Unknown, expired, idle and revoked tokens all return `None`.
pub async fn validate(pool: &PgPool, token: &str, policy: Policy) -> Result<Option<Active>, Error> {
    let row = sqlx::query!(
        r#"UPDATE sessions s SET last_seen_at = now()
           FROM users u
           WHERE s.token_hash = $1
             AND u.id = s.user_id
             AND u.deletion_started_at IS NULL
             AND s.revoked_at IS NULL
             AND s.expires_at > now()
             AND s.last_seen_at > now() - $2::float8 * interval '1 second'
           RETURNING s.id, s.user_id"#,
        &hash_token(token)[..],
        secs(policy.idle),
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| Active {
        session_id: r.id,
        user_id: r.user_id,
    }))
}

/// Replaces a live session with a fresh token for the same user. The old token
/// stops working immediately. `None` when the old token is not live.
pub async fn rotate(pool: &PgPool, token: &str, policy: Policy) -> Result<Option<Issued>, Error> {
    let fresh = random_token()?;
    let mut tx = pool.begin().await?;
    let revoked = sqlx::query_scalar!(
        r#"UPDATE sessions s SET revoked_at = now()
           FROM users u
           WHERE s.token_hash = $1
             AND u.id = s.user_id
             AND u.deletion_started_at IS NULL
             AND s.revoked_at IS NULL
             AND s.expires_at > now()
             AND s.last_seen_at > now() - $2::float8 * interval '1 second'
           RETURNING s.user_id"#,
        &hash_token(token)[..],
        secs(policy.idle),
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(user_id) = revoked else {
        return Ok(None);
    };
    let session_id = sqlx::query_scalar!(
        r#"INSERT INTO sessions (user_id, token_hash, expires_at)
           VALUES ($1, $2, now() + $3::float8 * interval '1 second')
           RETURNING id"#,
        user_id,
        &hash_token(&fresh)[..],
        secs(policy.absolute),
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(Issued {
        session_id,
        token: fresh,
    }))
}

/// Ends the session for this token (logout). Returns whether one was live.
pub async fn revoke(pool: &PgPool, token: &str) -> Result<bool, Error> {
    let done = sqlx::query!(
        "UPDATE sessions SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL",
        &hash_token(token)[..],
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Ends every live session of a user (disconnect, deletion, suspected theft).
pub async fn revoke_all(pool: &PgPool, user_id: Uuid) -> Result<u64, Error> {
    let done = sqlx::query!(
        "UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
        user_id,
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Deletes rows that can never be valid again. Returns rows removed.
pub async fn purge_dead(pool: &PgPool) -> Result<u64, Error> {
    let done = sqlx::query!(
        "DELETE FROM sessions WHERE expires_at < now() OR revoked_at < now() - interval '1 day'"
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_unique_and_hash_stably() {
        let a = random_token().unwrap();
        let b = random_token().unwrap();
        assert_eq!(a.len(), 43);
        assert_ne!(a, b);
        assert_eq!(hash_token(&a), hash_token(&a));
        assert_ne!(hash_token(&a), hash_token(&b));
    }
}
