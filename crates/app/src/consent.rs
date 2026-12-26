//! Consent endpoints for the signed-in user only (#252). The user comes from the
//! session cookie, never from the path or body, so one user cannot reach another's
//! records.
//!
//! - `GET /consents` current state of the five items and the withdrawal generation.
//! - `POST /consents/{item}/grant` body `{"scope": "<opaque id>", "notice_version": n}`;
//!   for `storage` also `"third_party_attested": true, "age_14_plus_confirmed": true`
//!   (either missing or false: 400 `attestation_required`) (#304); for `ai_code` only the
//!   age confirmation (#614).
//! - `POST /consents/{item}/withdraw` takes effect immediately.
//!
//! Items: `storage`, `analysis`, `ai_text`, `ai_image`, `ai_code`. Writes require `Origin` equal
//! to the web origin (same rule as logout). While the external AI gate flag is off,
//! granting `ai_text`, `ai_image` or `ai_code` is refused (403). Logs carry no scope values.

use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::sessions;
pub use unfolding_domain::consent::Gate;
use unfolding_domain::consent::{Attestations, ConsentError, ConsentItem, ConsentStore, Snapshot};

use crate::auth::{require_web_origin, signed_in_user};
use crate::error::{ApiError, ErrorKind, RequestId};

#[derive(Clone)]
pub struct ConsentState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    /// Browser origin of the web app, e.g. `http://127.0.0.1:3000`.
    pub web_origin: String,
    pub gate: Gate,
}

pub fn routes(state: ConsentState) -> Router {
    Router::new()
        .route("/consents", get(read))
        .route("/consents/{item}/grant", post(grant))
        .route("/consents/{item}/withdraw", post(withdraw))
        .with_state(state)
}

#[derive(Serialize)]
struct ItemView {
    item: &'static str,
    granted: bool,
    consent_revision: Option<i32>,
    notice_version: Option<i32>,
    scope: Option<String>,
    /// Whether the item may be used right now (chain and gate flag included).
    usable: bool,
    /// Whether the server switches open the item at all, whatever the user consented to
    /// (#631). `false`: a grant is refused now and a screen says "not yet".
    available: bool,
    /// Storage only: the current record carries the third-party attestation.
    /// Presence only, never a timestamp. `None` for other items.
    third_party_attested: Option<bool>,
    /// Storage and code only: the current record carries the 14-or-older confirmation.
    age_14_plus_attested: Option<bool>,
}

#[derive(Serialize)]
struct ConsentsView {
    generation: i64,
    items: Vec<ItemView>,
}

fn view(snapshot: &Snapshot, gate: Gate) -> Response {
    let items = ConsentItem::ALL
        .into_iter()
        .map(|item| {
            let state = snapshot.state(item);
            ItemView {
                item: item.as_str(),
                granted: state.is_some_and(|s| s.granted),
                consent_revision: state.map(|s| s.revision),
                notice_version: state.map(|s| s.notice_version),
                scope: state.map(|s| s.scope.clone()),
                usable: gate.can_use(snapshot, item),
                available: gate.allows(item),
                third_party_attested: (item == ConsentItem::Storage)
                    .then(|| state.is_some_and(|s| s.granted && s.third_party_attested)),
                age_14_plus_attested: (item.required_attestations().age_14_plus)
                    .then(|| state.is_some_and(|s| s.granted && s.age_14_plus_attested)),
            }
        })
        .collect();
    let mut response = Json(ConsentsView {
        generation: snapshot.generation,
        items,
    })
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn api(kind: ErrorKind, id: &RequestId) -> ApiError {
    ApiError::new(kind, id.clone())
}

fn parse_item(raw: &str, id: &RequestId) -> Result<ConsentItem, ApiError> {
    ConsentItem::parse(raw).ok_or_else(|| api(ErrorKind::NotFound, id))
}

fn map_error(error: ConsentError, id: &RequestId) -> ApiError {
    api(
        match error {
            ConsentError::AttestationRequired => ErrorKind::AttestationRequired,
            ConsentError::PrerequisiteMissing | ConsentError::Invalid => ErrorKind::InvalidRequest,
            ConsentError::Unavailable => ErrorKind::Internal,
        },
        id,
    )
}

async fn read(
    State(state): State<ConsentState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let snapshot = PgConsentStore::new(state.pool.clone())
        .snapshot(user)
        .await
        .map_err(|e| map_error(e, &id))?;
    Ok(view(&snapshot, state.gate))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantBody {
    scope: String,
    notice_version: i32,
    /// Storage only: the user checked the third-party-information attestation.
    #[serde(default)]
    third_party_attested: bool,
    /// Storage and code only: the user confirms being 14 or older (assertion, not a birth date).
    #[serde(default)]
    age_14_plus_confirmed: bool,
}

async fn grant(
    State(state): State<ConsentState>,
    Extension(id): Extension<RequestId>,
    Path(item): Path<String>,
    headers: HeaderMap,
    body: Result<Json<GrantBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let item = parse_item(&item, &id)?;
    let Json(body) = body.map_err(|_| api(ErrorKind::InvalidRequest, &id))?;
    if !state.gate.allows(item) {
        return Err(api(ErrorKind::Forbidden, &id));
    }
    let snapshot = PgConsentStore::new(state.pool.clone())
        .grant_attested(
            user,
            item,
            &body.scope,
            body.notice_version,
            Attestations {
                third_party: body.third_party_attested,
                age_14_plus: body.age_14_plus_confirmed,
            },
        )
        .await
        .map_err(|e| map_error(e, &id))?;
    Ok(view(&snapshot, state.gate))
}

async fn withdraw(
    State(state): State<ConsentState>,
    Extension(id): Extension<RequestId>,
    Path(item): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let item = parse_item(&item, &id)?;
    let snapshot = PgConsentStore::new(state.pool.clone())
        .withdraw(user, item)
        .await
        .map_err(|e| map_error(e, &id))?;
    Ok(view(&snapshot, state.gate))
}
