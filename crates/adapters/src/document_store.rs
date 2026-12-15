//! Postgres storage for quarantined uploaded documents (#257).
//!
//! Bytes are sealed with the credential envelope cipher before they reach the
//! database; the cipher context is `user id || sha256`, so a row moved to another
//! user or given another hash no longer opens. Storing takes the same user row lock
//! as the consent writers and re-checks the consent gate inside the transaction, so
//! an upload cannot slip in after a withdrawal. Metadata never contains a file
//! name or text, and errors carry no ids or content.

use sha2::{Digest, Sha256};
use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_domain::consent::Gate;
use unfolding_domain::credentials::{CredentialCipher, SealedCredential};
use unfolding_domain::document::{DocumentError, PDF_MEDIA_TYPE, Quota};

use crate::consent_store::{load, lock_user};

/// Metadata of one stored document. Timestamps are Unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentMeta {
    pub id: Uuid,
    pub sha256: [u8; 32],
    pub byte_size: i64,
    pub media_type: String,
    pub state: String,
    pub created_at: i64,
    pub expires_at: i64,
}

type SealedRow = (Vec<u8>, String, Vec<u8>, Vec<u8>);
type MetaRow = (Uuid, Vec<u8>, i64, String, String, i64, i64);

/// Column list as a macro so queries stay static strings (sqlx refuses dynamic SQL).
macro_rules! meta_columns {
    () => {
        "id, sha256, byte_size, media_type, state,
         EXTRACT(EPOCH FROM created_at)::bigint, EXTRACT(EPOCH FROM expires_at)::bigint"
    };
}

fn meta(row: MetaRow) -> Result<DocumentMeta, DocumentError> {
    Ok(DocumentMeta {
        id: row.0,
        sha256: row.1.try_into().map_err(|_| DocumentError::Unavailable)?,
        byte_size: row.2,
        media_type: row.3,
        state: row.4,
        created_at: row.5,
        expires_at: row.6,
    })
}

fn unavailable<E>(_: E) -> DocumentError {
    DocumentError::Unavailable
}

fn context(user: Uuid, sha256: &[u8]) -> Vec<u8> {
    [b"document:", user.as_bytes().as_slice(), sha256].concat()
}

/// Seals and stores `bytes` (already validated) for `user`, expiring after
/// `retention_days`. Requires storage consent to be currently granted. The same
/// bytes uploaded again by the same user return the existing row unchanged.
/// A new document that would pass `quota` is refused and nothing is written; the
/// check runs under the per-user lock, so concurrent uploads cannot overshoot.
pub async fn store(
    pool: &PgPool,
    cipher: &dyn CredentialCipher,
    gate: Gate,
    user: Uuid,
    bytes: &[u8],
    retention_days: i32,
    quota: Quota,
) -> Result<DocumentMeta, DocumentError> {
    let sha256: [u8; 32] = Sha256::digest(bytes).into();
    let mut tx = pool.begin().await.map_err(unavailable)?;
    lock_user(&mut tx, user).await.map_err(unavailable)?;
    let snapshot = load(&mut tx, user).await.map_err(unavailable)?;
    // The current storage record must carry both attestations (#304); rows from
    // before that change do not, so those users must grant storage again.
    if !gate.can_store(&snapshot) {
        return Err(DocumentError::ConsentRequired);
    }
    let existing: Option<MetaRow> = sqlx::query_as(concat!(
        "SELECT ",
        meta_columns!(),
        " FROM document_versions WHERE user_id = $1 AND sha256 = $2"
    ))
    .bind(user)
    .bind(sha256.as_slice())
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    if let Some(row) = existing {
        return meta(row);
    }
    let (count, total, oldest): (i64, i64, Option<f64>) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(byte_size), 0)::int8,
                extract(epoch FROM min(expires_at) - now())::float8
         FROM document_versions WHERE user_id = $1 AND expires_at > now()",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    let over_count = u64::try_from(count).unwrap_or(0) >= u64::from(quota.max_documents);
    let over_bytes = u64::try_from(total)
        .unwrap_or(0)
        .saturating_add(bytes.len() as u64)
        > quota.max_bytes;
    if over_count || over_bytes {
        return Err(DocumentError::QuotaExceeded {
            retry_after_secs: oldest.map_or(1, |secs| secs.ceil().max(1.0) as u64),
        });
    }
    let sealed = cipher
        .seal(bytes, &context(user, &sha256))
        .map_err(unavailable)?;
    let row: MetaRow = sqlx::query_as(concat!(
        "INSERT INTO document_versions
             (user_id, sha256, byte_size, media_type, state, key_id, wrapped_key,
              ciphertext, expires_at)
         VALUES ($1, $2, $3, $4, 'stored', $5, $6, $7, now() + make_interval(days => $8))
         RETURNING ",
        meta_columns!()
    ))
    .bind(user)
    .bind(sha256.as_slice())
    .bind(bytes.len() as i64)
    .bind(PDF_MEDIA_TYPE)
    .bind(&sealed.key_id)
    .bind(&sealed.wrapped_key)
    .bind(&sealed.ciphertext)
    .bind(retention_days)
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    meta(row)
}

/// The owner's documents, newest first. Never returns another user's rows.
pub async fn list(pool: &PgPool, user: Uuid) -> Result<Vec<DocumentMeta>, DocumentError> {
    sqlx::query_as::<_, MetaRow>(concat!(
        "SELECT ",
        meta_columns!(),
        " FROM document_versions
         WHERE user_id = $1 AND expires_at > now() ORDER BY created_at DESC, id"
    ))
    .bind(user)
    .fetch_all(pool)
    .await
    .map_err(unavailable)?
    .into_iter()
    .map(meta)
    .collect()
}

/// One document's metadata, only if `user` owns it and it has not expired.
pub async fn get(
    pool: &PgPool,
    user: Uuid,
    id: Uuid,
) -> Result<Option<DocumentMeta>, DocumentError> {
    sqlx::query_as::<_, MetaRow>(concat!(
        "SELECT ",
        meta_columns!(),
        " FROM document_versions
         WHERE id = $1 AND user_id = $2 AND expires_at > now()"
    ))
    .bind(id)
    .bind(user)
    .fetch_optional(pool)
    .await
    .map_err(unavailable)?
    .map(meta)
    .transpose()
}

/// Decrypts the stored bytes for the owner (for the later parser stage).
pub async fn open(
    pool: &PgPool,
    cipher: &dyn CredentialCipher,
    user: Uuid,
    id: Uuid,
) -> Result<Option<Vec<u8>>, DocumentError> {
    let row: Option<SealedRow> = sqlx::query_as(
        "SELECT sha256, key_id, wrapped_key, ciphertext FROM document_versions
         WHERE id = $1 AND user_id = $2 AND expires_at > now()",
    )
    .bind(id)
    .bind(user)
    .fetch_optional(pool)
    .await
    .map_err(unavailable)?;
    let Some((sha256, key_id, wrapped_key, ciphertext)) = row else {
        return Ok(None);
    };
    let sealed = SealedCredential {
        key_id,
        wrapped_key,
        ciphertext,
    };
    cipher
        .open(&sealed, &context(user, &sha256))
        .map(Some)
        .map_err(unavailable)
}

/// Expiry sweeper: deletes every document past `expires_at`. Returns how many.
/// Safe to run repeatedly and concurrently.
pub async fn sweep_expired(pool: &PgPool) -> Result<u64, DocumentError> {
    sqlx::query("DELETE FROM document_versions WHERE expires_at <= now()")
        .execute(pool)
        .await
        .map(|done| done.rows_affected())
        .map_err(unavailable)
}
