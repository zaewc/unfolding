//! Document upload intake for the signed-in user only (#257). The user comes from
//! the session cookie, never from the path, query or body.
//!
//! - `POST /documents?extension=pdf` raw bytes, `Content-Type: application/pdf`.
//!   `201 {"state":"stored","document":{..}}`, `415 rejected_type`,
//!   `413 rejected_limit`, `403 consent_required` (storage consent not granted).
//! - `GET /documents` and `GET /documents/{id}` metadata of the caller's own
//!   documents (another user's id is `404`).
//!
//! Writes require `Origin` equal to the web origin. The body is read with a hard
//! byte cap and never logged; no file name is accepted or stored. The routes are
//! only mounted when the feature flag is on and a byte cap is configured.

use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    body::{Body, to_bytes},
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::document_parse_store;
use unfolding_adapters::document_store::{self, DocumentMeta};
use unfolding_adapters::sessions;
use unfolding_domain::consent::Gate;
use unfolding_domain::credentials::CredentialCipher;
use unfolding_domain::document::{DocumentError, IntakeState, check_content, check_declared};

use crate::auth::{require_web_origin, signed_in_user};
use crate::error::{ApiError, ErrorKind, RequestId};

#[derive(Clone)]
pub struct DocumentState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    pub web_origin: String,
    pub gate: Gate,
    pub cipher: Arc<dyn CredentialCipher>,
    /// Required: there is deliberately no default cap.
    pub max_bytes: u64,
    pub retention_days: i32,
    /// Live documents per user (#509): count and total bytes.
    pub quota: unfolding_domain::document::Quota,
    /// Uploads per user (#509).
    pub limit: Arc<crate::rate_limit::Limiter<uuid::Uuid>>,
}

pub fn routes(state: DocumentState) -> Router {
    Router::new()
        .route("/documents", get(list).post(upload))
        .route("/documents/{id}", get(read))
        .with_state(state)
}

#[derive(Serialize)]
struct DocumentView {
    id: String,
    sha256: String,
    byte_size: i64,
    media_type: String,
    state: String,
    created_at: i64,
    expires_at: i64,
}

fn view(m: DocumentMeta) -> DocumentView {
    DocumentView {
        id: m.id.to_string(),
        sha256: m.sha256.iter().map(|b| format!("{b:02x}")).collect(),
        byte_size: m.byte_size,
        media_type: m.media_type,
        state: m.state,
        created_at: m.created_at,
        expires_at: m.expires_at,
    }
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

fn internal(_: DocumentError, id: &RequestId) -> ApiError {
    api(ErrorKind::Internal, id)
}

fn rejection(status: StatusCode, state: IntakeState) -> Response {
    no_store(
        (
            status,
            Json(serde_json::json!({ "state": state.as_str(), "code": state.as_str() })),
        )
            .into_response(),
    )
}

#[derive(Deserialize)]
struct UploadQuery {
    extension: String,
}

async fn upload(
    State(state): State<DocumentState>,
    Extension(id): Extension<RequestId>,
    Query(query): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, ApiError> {
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    state
        .limit
        .check(user)
        .map_err(|wait| ApiError::rate_limited(wait, id.clone()))?;
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if check_declared(&query.extension, content_type).is_err() {
        return Ok(rejection(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            IntakeState::RejectedType,
        ));
    }
    // Hard cap while reading: one byte over the limit is enough to reject.
    let cap = usize::try_from(state.max_bytes).unwrap_or(usize::MAX);
    let Ok(bytes) = to_bytes(body, cap.saturating_add(1)).await else {
        return Ok(rejection(
            StatusCode::PAYLOAD_TOO_LARGE,
            IntakeState::RejectedLimit,
        ));
    };
    match check_content(&bytes, state.max_bytes) {
        Ok(()) => {}
        Err(IntakeState::RejectedLimit) => {
            return Ok(rejection(
                StatusCode::PAYLOAD_TOO_LARGE,
                IntakeState::RejectedLimit,
            ));
        }
        Err(other) => return Ok(rejection(StatusCode::UNSUPPORTED_MEDIA_TYPE, other)),
    }
    match document_store::store(
        &state.pool,
        state.cipher.as_ref(),
        state.gate,
        user,
        &bytes,
        state.retention_days,
        state.quota,
    )
    .await
    {
        Ok(meta) => Ok(no_store(
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "state": IntakeState::Stored.as_str(),
                    "document": view(meta),
                })),
            )
                .into_response(),
        )),
        Err(DocumentError::ConsentRequired) => Ok(no_store(
            (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "code": "consent_required",
                    "request_id": id.0,
                })),
            )
                .into_response(),
        )),
        Err(DocumentError::QuotaExceeded { retry_after_secs }) => {
            Err(ApiError::quota_exceeded(retry_after_secs, id))
        }
        Err(e) => Err(internal(e, &id)),
    }
}

async fn list(
    State(state): State<DocumentState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let docs = document_store::list(&state.pool, user)
        .await
        .map_err(|e| internal(e, &id))?;
    let docs: Vec<_> = docs.into_iter().map(view).collect();
    Ok(no_store(
        Json(serde_json::json!({ "documents": docs })).into_response(),
    ))
}

async fn read(
    State(state): State<DocumentState>,
    Extension(id): Extension<RequestId>,
    Path(doc): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let doc = uuid::Uuid::parse_str(&doc).map_err(|_| api(ErrorKind::NotFound, &id))?;
    let meta = document_store::get(&state.pool, user, doc)
        .await
        .map_err(|e| internal(e, &id))?
        .ok_or_else(|| api(ErrorKind::NotFound, &id))?;
    // Parse state only (state, numbers, codes); the parsed text is never returned.
    let parse = document_parse_store::summary(&state.pool, user, doc)
        .await
        .map_err(|e| internal(e, &id))?;
    let mut body = serde_json::to_value(view(meta)).map_err(|_| api(ErrorKind::Internal, &id))?;
    body["parse"] = parse.map_or(serde_json::Value::Null, |p| {
        serde_json::json!({
            "state": p.state,
            "parser_version": p.parser_version,
            "page_count": p.page_count,
            "coverage": p.coverage.iter()
                .map(|(page, chars)| serde_json::json!({ "page_index": page, "text_chars": chars }))
                .collect::<Vec<_>>(),
            "missing_pages": p.missing_pages,
            "warnings": p.warnings,
            "limit": p.limit_kind,
            "created_at": p.created_at,
        })
    });
    Ok(no_store(Json(body).into_response()))
}
