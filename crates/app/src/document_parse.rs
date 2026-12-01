//! Parse job for stored documents (#291): configuration, the `parse_document`
//! handler and the `POST /documents/{id}/parse` endpoint.
//!
//! The feature is off unless every limit is configured (there are deliberately no
//! defaults; production values are owner decisions, #178). The handler works only
//! while storage and analysis consent are granted, checks them again in the same
//! transaction that publishes (together with the job fence), and logs codes only,
//! never document text, ids or hashes.

use std::sync::Arc;
use std::time::Duration;

use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::document_parse_store::{self, JOB_KIND, JobLease, Published};
use unfolding_adapters::document_store::{self, DocumentMeta};
use unfolding_adapters::jobs::{self, Claimed, NewJob};
use unfolding_adapters::pdf_parser::PARSER_VERSION;
use unfolding_adapters::sessions;
use unfolding_domain::consent::{ConsentItem, ConsentStore, Gate};
use unfolding_domain::credentials::CredentialCipher;
use unfolding_domain::document_parse::{DocumentParser, ParseConfig, ParseLimits};

use crate::auth::{require_web_origin, signed_in_user};
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::worker::{JobError, Registry};

const MAX_ATTEMPTS: i32 = 3;

/// Parse limits from the environment. Every value is required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseSettings {
    pub config: ParseConfig,
}

impl ParseSettings {
    /// `Ok(None)`: none of the settings is present, so the feature is off. A partly
    /// set or invalid configuration is an error that names the variable, not its value.
    pub fn from_env() -> Result<Option<Self>, String> {
        Self::from_lookup(|name| std::env::var(name))
    }

    pub fn from_lookup(
        lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
    ) -> Result<Option<Self>, String> {
        const NAMES: [&str; 5] = [
            "UNFOLDING_PARSE_MAX_PAGES",
            "UNFOLDING_PARSE_MAX_DECOMPRESSED_BYTES",
            "UNFOLDING_PARSE_TIMEOUT_SECS",
            "UNFOLDING_PARSE_MAX_OBJECTS",
            "UNFOLDING_PARSE_MIN_PAGE_CHARS",
        ];
        if NAMES.iter().all(|n| lookup(n).is_err()) {
            return Ok(None);
        }
        let number = |name: &str| -> Result<u64, String> {
            lookup(name)
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("{name} must be set to a positive integer"))
        };
        let [pages, bytes, secs, objects, min_chars] = NAMES.map(number);
        Ok(Some(Self {
            config: ParseConfig {
                limits: ParseLimits {
                    max_pages: u32::try_from(pages?)
                        .map_err(|_| format!("{} is too large", NAMES[0]))?,
                    max_decompressed_bytes: bytes?,
                    timeout: Duration::from_secs(secs?),
                    max_objects: objects?,
                },
                min_page_chars: usize::try_from(min_chars?)
                    .map_err(|_| format!("{} is too large", NAMES[4]))?,
            },
        }))
    }

    /// Part of the dedupe key: a different limit set parses again.
    pub fn limits_version(&self) -> String {
        let l = &self.config.limits;
        format!(
            "p{}-b{}-t{}-o{}-c{}",
            l.max_pages,
            l.max_decompressed_bytes,
            l.timeout.as_secs(),
            l.max_objects,
            self.config.min_page_chars
        )
    }
}

/// Typed job context: identifiers only, never document content.
#[derive(Debug, Serialize, Deserialize)]
struct Payload {
    user_id: String,
    document_id: String,
}

/// The queue refused the job (database error or the account is being deleted).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnqueueFailed;

/// Enqueues a parse of `meta` for `user`. Repeating it for the same document,
/// parser and limits while a job is queued, running or done is a no-op.
pub async fn enqueue(
    pool: &PgPool,
    settings: &ParseSettings,
    user: uuid::Uuid,
    meta: &DocumentMeta,
) -> Result<(), EnqueueFailed> {
    let sha: String = meta.sha256.iter().map(|b| format!("{b:02x}")).collect();
    let payload = Payload {
        user_id: user.to_string(),
        document_id: meta.id.to_string(),
    };
    let mut job = NewJob::new(
        JOB_KIND,
        serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
    );
    job.dedupe_key = Some(format!(
        "{user}:{}:{sha}:{PARSER_VERSION}:{}",
        meta.id,
        settings.limits_version()
    ));
    job.max_attempts = MAX_ATTEMPTS;
    job.owner_id = Some(user);
    jobs::enqueue(pool, &job)
        .await
        .map(|_| ())
        .map_err(|_| EnqueueFailed)
}

/// Everything the handler needs. The parser is a port so tests can observe timing.
pub struct ParseJob<P> {
    pub pool: PgPool,
    pub cipher: Arc<dyn CredentialCipher>,
    pub gate: Gate,
    pub settings: ParseSettings,
    pub parser: P,
}

const fn fail(code: &'static str, retryable: bool) -> JobError {
    JobError {
        code,
        retryable,
        wait: None,
    }
}

/// Registers the `parse_document` handler.
pub fn register<P>(registry: &mut Registry, job: ParseJob<P>)
where
    P: DocumentParser + Send + Sync + 'static,
{
    let job = Arc::new(job);
    registry.register(JOB_KIND, move |claimed| {
        let job = job.clone();
        async move { job.run(claimed).await }
    });
}

impl<P: DocumentParser + Send + Sync> ParseJob<P> {
    async fn consent_granted(&self, user: uuid::Uuid) -> Result<bool, JobError> {
        let snapshot = PgConsentStore::new(self.pool.clone())
            .snapshot(user)
            .await
            .map_err(|_| fail("consent_unavailable", true))?;
        Ok(self.gate.can_use(&snapshot, ConsentItem::Storage)
            && self.gate.can_use(&snapshot, ConsentItem::Analysis))
    }

    /// Runs one claimed job. A consent withdrawal, an expired document or a stale
    /// fence ends it without publishing; a parser verdict (including a rejection)
    /// is published as the document's parse state.
    pub async fn run(&self, claimed: Claimed) -> Result<(), JobError> {
        let payload: Payload = serde_json::from_value(claimed.payload.clone())
            .map_err(|_| fail("bad_payload", false))?;
        let (Ok(user), Ok(document)) = (
            uuid::Uuid::parse_str(&payload.user_id),
            uuid::Uuid::parse_str(&payload.document_id),
        ) else {
            return Err(fail("bad_payload", false));
        };
        if !self.consent_granted(user).await? {
            return Err(fail("consent_withdrawn", false));
        }
        let bytes = document_store::open(&self.pool, self.cipher.as_ref(), user, document)
            .await
            .map_err(|_| fail("document_unavailable", true))?
            .ok_or_else(|| fail("document_gone", false))?;
        let result = self.parser.parse(bytes, self.settings.config).await;
        let lease = JobLease {
            id: claimed.id,
            fence: claimed.fence,
        };
        match document_parse_store::publish(
            &self.pool,
            self.cipher.as_ref(),
            self.gate,
            (user, document),
            lease,
            &result,
            PARSER_VERSION,
        )
        .await
        {
            Ok(Published::Published) => Ok(()),
            // The worker's `complete` fails on the stale fence and logs it.
            Ok(Published::StaleJob) => Ok(()),
            Ok(Published::ConsentWithdrawn) => Err(fail("consent_withdrawn", false)),
            Ok(Published::DocumentGone) => Err(fail("document_gone", false)),
            Err(_) => Err(fail("publish_failed", true)),
        }
    }
}

#[derive(Clone)]
pub struct ParseState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    pub web_origin: String,
    pub gate: Gate,
    pub settings: ParseSettings,
}

/// Mount only when [`ParseSettings`] are configured.
pub fn routes(state: ParseState) -> Router {
    Router::new()
        .route("/documents/{id}/parse", post(start))
        .with_state(state)
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// `202 {"state":"accepted"}`; `403 consent_required`; `404` for a document that
/// is not the caller's. The user comes from the session cookie only.
async fn start(
    State(state): State<ParseState>,
    Extension(id): Extension<RequestId>,
    Path(doc): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let internal = || ApiError::new(ErrorKind::Internal, id.clone());
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let not_found = || ApiError::new(ErrorKind::NotFound, id.clone());
    let doc = uuid::Uuid::parse_str(&doc).map_err(|_| not_found())?;
    let meta = document_store::get(&state.pool, user, doc)
        .await
        .map_err(|_| internal())?
        .ok_or_else(not_found)?;
    let snapshot = PgConsentStore::new(state.pool.clone())
        .snapshot(user)
        .await
        .map_err(|_| internal())?;
    if !state.gate.can_use(&snapshot, ConsentItem::Storage)
        || !state.gate.can_use(&snapshot, ConsentItem::Analysis)
    {
        return Ok(no_store(
            (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "code": "consent_required", "request_id": id.0 })),
            )
                .into_response(),
        ));
    }
    enqueue(&state.pool, &state.settings, user, &meta)
        .await
        .map_err(|_| internal())?;
    Ok(no_store(
        (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "state": "accepted" })),
        )
            .into_response(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env::VarError;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Result<String, VarError> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
                .ok_or(VarError::NotPresent)
        }
    }

    const ALL: [(&str, &str); 5] = [
        ("UNFOLDING_PARSE_MAX_PAGES", "500"),
        ("UNFOLDING_PARSE_MAX_DECOMPRESSED_BYTES", "8388608"),
        ("UNFOLDING_PARSE_TIMEOUT_SECS", "10"),
        ("UNFOLDING_PARSE_MAX_OBJECTS", "10000"),
        ("UNFOLDING_PARSE_MIN_PAGE_CHARS", "10"),
    ];

    #[test]
    fn off_without_settings_and_never_partly_on() {
        assert_eq!(ParseSettings::from_lookup(env(&[])), Ok(None));
        for (skip, missing) in ALL.iter().enumerate() {
            let partial: Vec<_> = ALL
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, p)| *p)
                .collect();
            let error = ParseSettings::from_lookup(env(&partial)).unwrap_err();
            assert!(error.contains(missing.0), "{error}");
        }
    }

    #[test]
    fn parses_all_values_and_rejects_bad_ones_without_echoing() {
        let s = ParseSettings::from_lookup(env(&ALL)).unwrap().unwrap();
        assert_eq!(s.config.limits.max_pages, 500);
        assert_eq!(s.config.limits.timeout, Duration::from_secs(10));
        assert_eq!(s.config.min_page_chars, 10);
        assert_eq!(s.limits_version(), "p500-b8388608-t10-o10000-c10");
        for bad in ["0", "many", "-1", ""] {
            let mut pairs = ALL.to_vec();
            pairs[0].1 = bad;
            let error = ParseSettings::from_lookup(env(&pairs)).unwrap_err();
            assert!(error.contains("UNFOLDING_PARSE_MAX_PAGES"));
            assert!(bad.is_empty() || !error.contains(bad));
        }
    }
}
