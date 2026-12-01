//! Masking preview of a stored document for its owner (#292).
//!
//! `GET /documents/{id}/preview?identifier=<name>&identifier=<address>` returns what
//! would be sent after local preparation: the parse outcome, the masked minimal
//! text, counts per kind and residual-risk warnings. Nothing is persisted, cached,
//! logged or sent anywhere: there is no AI call and no external-transfer consent is
//! read or implied. Masking lowers the amount of personal data; it is not a
//! guarantee of complete removal.
//!
//! - The user comes from the session cookie only; another user's id is `404`.
//! - Storage and analysis consent must both be granted, else `403 consent_required`.
//! - The `identifier` values (the user's own name, address) exist only for this
//!   request; the query string is never logged (only the matched route is).
//! - Warning ranges are char offsets into the minimal text before masking.
//! - Parse failures (`unsupported_scanned`, `rejected_encrypted`, ...) are `200`
//!   with a `state` and no text.
//! - The route is only mounted when every `UNFOLDING_PARSE_*` limit is set. There
//!   are no defaults. Output size is bounded by the parse limits.

use std::collections::BTreeMap;
use std::env::VarError;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::document_store;
use unfolding_adapters::pdf_parser::LopdfParser;
use unfolding_adapters::sessions;
use unfolding_domain::consent::{ConsentItem, ConsentStore, Gate};
use unfolding_domain::credentials::CredentialCipher;
use unfolding_domain::document_parse::{
    DocumentParser, ParseConfig, ParseFailure, ParseLimits, ParseOutcome,
};
use unfolding_domain::profile::masking::{Identifiers, mask};
use unfolding_domain::profile::minimal::{Confidence, minimal_text};
use unfolding_domain::profile::residual::WarningKind;

use crate::auth::signed_in_user;
use crate::error::{ApiError, ErrorKind, RequestId};

/// Parse limits for the preview. Every value is required; there are no defaults.
/// `UNFOLDING_PARSE_COVERAGE_THRESHOLD` is the minimum non-whitespace characters
/// for a page to count as text. The same names are used by the parse job; the two
/// readers may be merged later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewConfig(pub ParseConfig);

impl PreviewConfig {
    pub fn from_env() -> Result<Option<Self>, String> {
        Self::from_lookup(|name| std::env::var(name))
    }

    /// `Ok(None)` when none is set (feature off); an error naming the setting when
    /// only some are set or a value is invalid.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Result<String, VarError>,
    ) -> Result<Option<Self>, String> {
        const NAMES: [&str; 5] = [
            "UNFOLDING_PARSE_MAX_PAGES",
            "UNFOLDING_PARSE_MAX_DECOMPRESSED_BYTES",
            "UNFOLDING_PARSE_TIMEOUT_MS",
            "UNFOLDING_PARSE_MAX_OBJECTS",
            "UNFOLDING_PARSE_COVERAGE_THRESHOLD",
        ];
        let mut values = [0u64; 5];
        let mut set = 0;
        for (slot, name) in values.iter_mut().zip(NAMES) {
            match lookup(name) {
                Ok(v) if v.is_empty() => {}
                Ok(v) => {
                    *slot = v
                        .parse::<u64>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| format!("{name} must be a positive integer"))?;
                    set += 1;
                }
                Err(VarError::NotPresent) => {}
                Err(_) => return Err(format!("{name} must be valid Unicode")),
            }
        }
        if set == 0 {
            return Ok(None);
        }
        if let Some(i) = values.iter().position(|v| *v == 0) {
            return Err(format!(
                "{} is required when other parse limits are set",
                NAMES[i]
            ));
        }
        let [pages, bytes, ms, objects, coverage] = values;
        Ok(Some(Self(ParseConfig {
            limits: ParseLimits {
                max_pages: u32::try_from(pages)
                    .map_err(|_| format!("{} is too large", NAMES[0]))?,
                max_decompressed_bytes: bytes,
                timeout: Duration::from_millis(ms),
                max_objects: objects,
            },
            min_page_chars: usize::try_from(coverage)
                .map_err(|_| format!("{} is too large", NAMES[4]))?,
        })))
    }
}

#[derive(Clone)]
pub struct PreviewState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    pub gate: Gate,
    pub cipher: Arc<dyn CredentialCipher>,
    pub config: PreviewConfig,
}

pub fn routes(state: PreviewState) -> Router {
    Router::new()
        .route("/documents/{id}/preview", get(preview))
        .with_state(state)
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn api(kind: ErrorKind, id: &RequestId) -> ApiError {
    ApiError::new(kind, id.clone())
}

fn kind_code(kind: WarningKind) -> &'static str {
    match kind {
        WarningKind::HangulNameNearTitle => "hangul_name_near_title",
        WarningKind::LatinNameNearTitle => "latin_name_near_title",
    }
}

fn confidence_code(c: Confidence) -> &'static str {
    match c {
        Confidence::Low => "low",
        Confidence::Medium => "medium",
        Confidence::High => "high",
    }
}

fn failure_body(failure: ParseFailure) -> serde_json::Value {
    let mut body = serde_json::json!({ "state": failure.code() });
    if let Some(limit) = failure.limit_kind() {
        body["limit"] = limit.as_str().into();
    }
    body
}

async fn preview(
    State(state): State<PreviewState>,
    Extension(id): Extension<RequestId>,
    Path(doc): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let doc = uuid::Uuid::parse_str(&doc).map_err(|_| api(ErrorKind::NotFound, &id))?;
    let internal = || api(ErrorKind::Internal, &id);

    let snapshot = PgConsentStore::new(state.pool.clone())
        .snapshot(user)
        .await
        .map_err(|_| internal())?;
    // Only storage and analysis; the external-transfer items are never consulted.
    if !(state.gate.can_use(&snapshot, ConsentItem::Storage)
        && state.gate.can_use(&snapshot, ConsentItem::Analysis))
    {
        return Ok(no_store(
            (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "code": "consent_required", "request_id": id.0 })),
            )
                .into_response(),
        ));
    }

    let bytes = document_store::open(&state.pool, state.cipher.as_ref(), user, doc)
        .await
        .map_err(|_| internal())?
        .ok_or_else(|| api(ErrorKind::NotFound, &id))?;

    let body = match LopdfParser.parse(bytes, state.config.0).await {
        Err(failure) => failure_body(failure),
        Ok(outcome) => {
            let identifiers = Identifiers::new(
                params
                    .iter()
                    .filter(|(k, _)| k == "identifier")
                    .map(|(_, v)| v.as_str()),
            );
            let missing: Vec<u32> = match &outcome {
                ParseOutcome::Partial { missing_pages, .. } => missing_pages.clone(),
                ParseOutcome::Parsed(_) => Vec::new(),
            };
            let text = outcome
                .document()
                .pages
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let minimal = minimal_text(&text);
            let masked = mask(&minimal.text, &identifiers);
            let counts: BTreeMap<&str, usize> = masked
                .counts_by_kind
                .iter()
                .map(|(k, n)| (k.label(), *n))
                .collect();
            let warnings: Vec<_> = masked
                .warnings
                .iter()
                .map(|w| {
                    serde_json::json!({
                        "kind": kind_code(w.kind),
                        "start": w.range.start,
                        "end": w.range.end,
                    })
                })
                .collect();
            serde_json::json!({
                "state": outcome.state(),
                "text": masked.text,
                "counts_by_kind": counts,
                "warnings": warnings,
                "confidence": confidence_code(minimal.confidence),
                "missing_pages": missing,
            })
        }
    };
    Ok(no_store(Json(body).into_response()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Result<String, VarError> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
                .ok_or(VarError::NotPresent)
        }
    }

    #[test]
    fn limits_are_all_or_nothing_without_defaults() {
        assert_eq!(PreviewConfig::from_lookup(env(&[])).unwrap(), None);
        let all = [
            ("UNFOLDING_PARSE_MAX_PAGES", "10"),
            ("UNFOLDING_PARSE_MAX_DECOMPRESSED_BYTES", "1000"),
            ("UNFOLDING_PARSE_TIMEOUT_MS", "500"),
            ("UNFOLDING_PARSE_MAX_OBJECTS", "100"),
            ("UNFOLDING_PARSE_COVERAGE_THRESHOLD", "5"),
        ];
        let cfg = PreviewConfig::from_lookup(env(&all)).unwrap().unwrap();
        assert_eq!(cfg.0.limits.max_pages, 10);
        assert_eq!(cfg.0.min_page_chars, 5);
        let error = PreviewConfig::from_lookup(env(&all[..4])).unwrap_err();
        assert!(
            error.contains("UNFOLDING_PARSE_COVERAGE_THRESHOLD"),
            "{error}"
        );
        let mut bad = all;
        bad[2].1 = "0";
        let error = PreviewConfig::from_lookup(env(&bad)).unwrap_err();
        assert!(error.contains("UNFOLDING_PARSE_TIMEOUT_MS"), "{error}");
    }
}
