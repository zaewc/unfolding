//! Storage for sealed GitHub credentials (#34). Plaintext only exists inside the
//! caller's memory and the cipher; the table holds sealed bytes and a key id.
//! The owning user id is the cipher context, so a row moved to another user fails.

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_domain::credentials::{CredentialCipher, CredentialError, SealedCredential};

#[derive(Debug)]
pub enum StoreError {
    Db(sqlx::Error),
    Cipher(CredentialError),
}

impl From<sqlx::Error> for StoreError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

impl From<CredentialError> for StoreError {
    fn from(e: CredentialError) -> Self {
        Self::Cipher(e)
    }
}

/// Seals and stores (or replaces) the user's credential.
pub async fn save(
    pool: &PgPool,
    cipher: &dyn CredentialCipher,
    user_id: Uuid,
    token: &str,
) -> Result<(), StoreError> {
    let sealed = cipher.seal(token.as_bytes(), user_id.as_bytes())?;
    sqlx::query(
        "INSERT INTO github_credentials (user_id, key_id, wrapped_key, ciphertext)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id) DO UPDATE SET key_id = $2, wrapped_key = $3,
             ciphertext = $4, created_at = now(), rewrapped_at = NULL",
    )
    .bind(user_id)
    .bind(&sealed.key_id)
    .bind(&sealed.wrapped_key)
    .bind(&sealed.ciphertext)
    .execute(pool)
    .await?;
    Ok(())
}

/// The decrypted credential, or `None` when the user has none (never connected
/// or disconnected).
pub async fn load(
    pool: &PgPool,
    cipher: &dyn CredentialCipher,
    user_id: Uuid,
) -> Result<Option<String>, StoreError> {
    let row: Option<(String, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT key_id, wrapped_key, ciphertext FROM github_credentials WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    let Some((key_id, wrapped_key, ciphertext)) = row else {
        return Ok(None);
    };
    let sealed = SealedCredential {
        key_id,
        wrapped_key,
        ciphertext,
    };
    let plain = cipher.open(&sealed, user_id.as_bytes())?;
    String::from_utf8(plain)
        .map(Some)
        .map_err(|_| CredentialError::Unauthentic.into())
}

/// Disconnect: removes the stored credential. Returns whether one existed.
/// Revoking the token at GitHub is the caller's job and must happen before this
/// (it needs the plaintext from [`load`]); that call lands with the GitHub App issue.
pub async fn delete(pool: &PgPool, user_id: Uuid) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("DELETE FROM github_credentials WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// Key rotation: re-wraps every row not yet under the primary key, up to `limit`
/// rows per call. During a rolling deploy, old-key writers can add rows after a
/// zero result; drain those writers, then call until a run returns zero.
pub async fn rewrap_all(
    pool: &PgPool,
    cipher: &dyn CredentialCipher,
    limit: i64,
) -> Result<u64, StoreError> {
    let rows: Vec<(Uuid, String, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT user_id, key_id, wrapped_key, ciphertext FROM github_credentials
         WHERE key_id <> $1 ORDER BY user_id LIMIT $2",
    )
    .bind(cipher.primary_key_id())
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut moved = 0;
    for (user_id, key_id, wrapped_key, ciphertext) in rows {
        let sealed = SealedCredential {
            key_id: key_id.clone(),
            wrapped_key: wrapped_key.clone(),
            ciphertext: ciphertext.clone(),
        };
        let next = cipher.rewrap(&sealed, user_id.as_bytes())?;
        // Compare the full snapshot so a concurrent save using the same key is not overwritten.
        let done = sqlx::query(
            "UPDATE github_credentials SET key_id = $5, wrapped_key = $6, rewrapped_at = now()
             WHERE user_id = $1 AND key_id = $2 AND wrapped_key = $3 AND ciphertext = $4",
        )
        .bind(user_id)
        .bind(&key_id)
        .bind(&wrapped_key)
        .bind(&ciphertext)
        .bind(&next.key_id)
        .bind(&next.wrapped_key)
        .execute(pool)
        .await?;
        moved += done.rows_affected();
    }
    Ok(moved)
}
