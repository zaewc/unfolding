//! Postgres storage for document parse outcomes (#291).
//!
//! The extracted page text is sealed with the credential envelope cipher before it
//! reaches the database (context `user id || document id`, so a row moved to another
//! user or document no longer opens). Every other column is a number, a state or a
//! stable code. `publish` runs in one transaction under the same user row lock as the
//! consent writers: it re-checks storage and analysis consent, the job fence and the
//! document, and writes nothing if any of them no longer holds. Errors and `Debug`
//! output never carry text, ids or hashes.

use serde::{Deserialize, Serialize};
use sqlx::types::Uuid;
use sqlx::{PgConnection, PgPool};
use unfolding_domain::consent::{ConsentItem, Gate};
use unfolding_domain::credentials::{CredentialCipher, SealedCredential};
use unfolding_domain::document::DocumentError;
use unfolding_domain::document_parse::{ParseFailure, ParseOutcome, ParsedDocument};

use crate::consent_store::{load, lock_user};

pub const JOB_KIND: &str = "parse_document";

/// What is shown about a parse: state, numbers and codes only, never text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseSummary {
    pub state: String,
    pub parser_version: String,
    pub page_count: Option<i32>,
    /// `(page_index, non-whitespace characters)` of pages that yielded text.
    pub coverage: Vec<(i32, i32)>,
    pub missing_pages: Vec<i32>,
    pub warnings: Vec<String>,
    pub limit_kind: Option<String>,
    pub created_at: i64,
}

/// One decrypted page. `Debug` redacts the text.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredPage {
    pub page_index: u32,
    pub text: String,
    pub warnings: Vec<String>,
}

impl std::fmt::Debug for StoredPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredPage")
            .field("page_index", &self.page_index)
            .field("text", &"<redacted>")
            .finish()
    }
}

/// Result of [`publish`]. Everything but `Published` wrote nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Published {
    Published,
    /// Storage or analysis consent is no longer granted.
    ConsentWithdrawn,
    /// The job was cancelled or another claim took it over.
    StaleJob,
    /// The document expired or was deleted.
    DocumentGone,
}

fn unavailable<E>(_: E) -> DocumentError {
    DocumentError::Unavailable
}

fn context(user: Uuid, document: Uuid) -> Vec<u8> {
    [
        b"document_parse:".as_slice(),
        user.as_bytes().as_slice(),
        document.as_bytes().as_slice(),
    ]
    .concat()
}

struct Row {
    state: &'static str,
    parser_version: String,
    page_count: Option<i32>,
    coverage_pages: Vec<i32>,
    coverage_chars: Vec<i32>,
    missing: Vec<i32>,
    warnings: Vec<String>,
    limit_kind: Option<&'static str>,
    pages: Option<Vec<u8>>,
}

fn to_i32(n: impl TryInto<i32>) -> i32 {
    n.try_into().unwrap_or(i32::MAX)
}

fn document_row(
    state: &'static str,
    doc: &ParsedDocument,
    missing: &[u32],
) -> Result<Row, DocumentError> {
    let pages: Vec<StoredPage> = doc
        .pages
        .iter()
        .map(|p| StoredPage {
            page_index: p.page_index,
            text: p.text.clone(),
            warnings: p.warnings.iter().map(|w| w.code().to_owned()).collect(),
        })
        .collect();
    Ok(Row {
        state,
        parser_version: doc.parser_version.clone(),
        page_count: Some(to_i32(doc.page_count)),
        coverage_pages: doc.pages.iter().map(|p| to_i32(p.page_index)).collect(),
        coverage_chars: doc
            .pages
            .iter()
            .map(|p| to_i32(p.coverage.text_chars))
            .collect(),
        missing: missing.iter().map(|m| to_i32(*m)).collect(),
        warnings: doc.warnings.iter().map(|w| w.code().to_owned()).collect(),
        limit_kind: None,
        pages: Some(serde_json::to_vec(&pages).map_err(unavailable)?),
    })
}

fn failure_row(failure: ParseFailure, parser_version: &str) -> Row {
    Row {
        state: match failure {
            ParseFailure::UnsupportedScanned => "unsupported_scanned",
            ParseFailure::RejectedEncrypted => "rejected_encrypted",
            ParseFailure::RejectedLimit(_) => "rejected_limit",
            ParseFailure::RejectedCorrupt => "rejected_corrupt",
            ParseFailure::ParserFailed => "parse_failed",
        },
        parser_version: parser_version.to_owned(),
        page_count: None,
        coverage_pages: vec![],
        coverage_chars: vec![],
        missing: vec![],
        warnings: vec![],
        limit_kind: failure.limit_kind().map(|k| k.as_str()),
        pages: None,
    }
}

/// Which job publishes: its id and the fence it claimed with.
#[derive(Debug, Clone, Copy)]
pub struct JobLease {
    pub id: Uuid,
    pub fence: i64,
}

/// Persists a parse result for `document` if, inside one transaction, storage and
/// analysis consent are still granted, `job` still owns a running job that was not
/// cancelled, and the document still exists for `user`. A repeat replaces the
/// previous row. `parser_version` labels failures, which carry no document.
pub async fn publish(
    pool: &PgPool,
    cipher: &dyn CredentialCipher,
    gate: Gate,
    (user, document): (Uuid, Uuid),
    job: JobLease,
    result: &Result<ParseOutcome, ParseFailure>,
    parser_version: &str,
) -> Result<Published, DocumentError> {
    let row = match result {
        Ok(ParseOutcome::Parsed(doc)) => document_row("parsed", doc, &[])?,
        Ok(ParseOutcome::Partial {
            document: doc,
            missing_pages,
        }) => document_row("partial", doc, missing_pages)?,
        Err(failure) => failure_row(*failure, parser_version),
    };
    let sealed = row
        .pages
        .as_deref()
        .map(|bytes| cipher.seal(bytes, &context(user, document)))
        .transpose()
        .map_err(unavailable)?;

    let mut tx = pool.begin().await.map_err(unavailable)?;
    lock_user(&mut tx, user).await.map_err(unavailable)?;
    let snapshot = load(&mut tx, user).await.map_err(unavailable)?;
    if !gate.can_use(&snapshot, ConsentItem::Storage)
        || !gate.can_use(&snapshot, ConsentItem::Analysis)
    {
        return Ok(Published::ConsentWithdrawn);
    }
    let live: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM jobs
         WHERE id = $1 AND fence = $2 AND state = 'running' AND NOT cancel_requested
         FOR UPDATE",
    )
    .bind(job.id)
    .bind(job.fence)
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    if live.is_none() {
        return Ok(Published::StaleJob);
    }
    let present: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM document_versions
         WHERE id = $1 AND user_id = $2 AND expires_at > now() FOR SHARE",
    )
    .bind(document)
    .bind(user)
    .fetch_optional(&mut *tx)
    .await
    .map_err(unavailable)?;
    if present.is_none() {
        return Ok(Published::DocumentGone);
    }
    sqlx::query(
        "INSERT INTO document_parses
             (document_id, user_id, state, parser_version, page_count, coverage_pages,
              coverage_chars, missing_pages, warnings, limit_kind, key_id, wrapped_key,
              ciphertext)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (document_id) DO UPDATE SET
              state = EXCLUDED.state, parser_version = EXCLUDED.parser_version,
              page_count = EXCLUDED.page_count, coverage_pages = EXCLUDED.coverage_pages,
              coverage_chars = EXCLUDED.coverage_chars, missing_pages = EXCLUDED.missing_pages,
              warnings = EXCLUDED.warnings, limit_kind = EXCLUDED.limit_kind,
              key_id = EXCLUDED.key_id, wrapped_key = EXCLUDED.wrapped_key,
              ciphertext = EXCLUDED.ciphertext, created_at = now()",
    )
    .bind(document)
    .bind(user)
    .bind(row.state)
    .bind(&row.parser_version)
    .bind(row.page_count)
    .bind(&row.coverage_pages)
    .bind(&row.coverage_chars)
    .bind(&row.missing)
    .bind(&row.warnings)
    .bind(row.limit_kind)
    .bind(sealed.as_ref().map(|s| s.key_id.as_str()))
    .bind(sealed.as_ref().map(|s| s.wrapped_key.as_slice()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.as_slice()))
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(Published::Published)
}

type SummaryRow = (
    String,
    String,
    Option<i32>,
    Vec<i32>,
    Vec<i32>,
    Vec<i32>,
    Vec<String>,
    Option<String>,
    i64,
);

/// The parse state of one document, only if `user` owns it and it has not expired.
pub async fn summary(
    pool: &PgPool,
    user: Uuid,
    document: Uuid,
) -> Result<Option<ParseSummary>, DocumentError> {
    let row: Option<SummaryRow> = sqlx::query_as(
        "SELECT p.state, p.parser_version, p.page_count, p.coverage_pages, p.coverage_chars,
                p.missing_pages, p.warnings, p.limit_kind,
                EXTRACT(EPOCH FROM p.created_at)::bigint
         FROM document_parses p JOIN document_versions d ON d.id = p.document_id
         WHERE p.document_id = $1 AND p.user_id = $2 AND d.user_id = $2 AND d.expires_at > now()",
    )
    .bind(document)
    .bind(user)
    .fetch_optional(pool)
    .await
    .map_err(unavailable)?;
    Ok(row.map(|r| ParseSummary {
        state: r.0,
        parser_version: r.1,
        page_count: r.2,
        coverage: r.3.into_iter().zip(r.4).collect(),
        missing_pages: r.5,
        warnings: r.6,
        limit_kind: r.7,
        created_at: r.8,
    }))
}

/// Decrypts the parsed pages for the owner (for later pipeline stages). `None` when
/// there is no text for this document and user.
pub async fn open_pages(
    pool: &PgPool,
    cipher: &dyn CredentialCipher,
    user: Uuid,
    document: Uuid,
) -> Result<Option<Vec<StoredPage>>, DocumentError> {
    type Sealed = (Option<String>, Option<Vec<u8>>, Option<Vec<u8>>);
    let row: Option<Sealed> = sqlx::query_as(
        "SELECT p.key_id, p.wrapped_key, p.ciphertext
         FROM document_parses p JOIN document_versions d ON d.id = p.document_id
         WHERE p.document_id = $1 AND p.user_id = $2 AND d.user_id = $2 AND d.expires_at > now()",
    )
    .bind(document)
    .bind(user)
    .fetch_optional(pool)
    .await
    .map_err(unavailable)?;
    let Some((Some(key_id), Some(wrapped_key), Some(ciphertext))) = row else {
        return Ok(None);
    };
    let sealed = SealedCredential {
        key_id,
        wrapped_key,
        ciphertext,
    };
    let bytes = cipher
        .open(&sealed, &context(user, document))
        .map_err(unavailable)?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(unavailable)
}

/// Called inside the transaction that withdraws analysis consent: deletes the
/// user's parsed rows and stops or forgets their parse jobs, so nothing parsed
/// outlives the withdrawal and a later grant can parse again.
pub(crate) async fn on_analysis_withdrawn(
    conn: &mut PgConnection,
    user: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM document_parses WHERE user_id = $1")
        .bind(user)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "DELETE FROM jobs WHERE owner_id = $1 AND kind = $2
         AND state IN ('succeeded', 'failed', 'cancelled')",
    )
    .bind(user)
    .bind(JOB_KIND)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE jobs SET
             state = CASE WHEN state = 'queued' THEN 'cancelled' ELSE state END,
             finished_at = CASE WHEN state = 'queued' THEN now() ELSE finished_at END,
             cancel_requested = true, updated_at = now()
         WHERE owner_id = $1 AND kind = $2 AND state IN ('queued', 'running')",
    )
    .bind(user)
    .bind(JOB_KIND)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
