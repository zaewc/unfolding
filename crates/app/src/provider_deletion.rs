//! Operator routes for AI provider deletion requests (#587). An operator asks the provider
//! outside the service and records it here; nothing in this module calls the provider.
//!
//! - `GET /operator/ai-provider-deletions?status=pending|requested|completed|refused`
//! - `POST /operator/ai-provider-deletions/{id}/requested`: fixes the period and returns it.
//!   Send the provider the returned period, not one from an earlier list.
//! - `POST /operator/ai-provider-deletions/{id}/resolved` with `{"outcome": "..."}`
//!
//! Access is as in [`crate::spend`]: 404 for everyone but the listed operators, no routes
//! with an empty list, and no answer without an access record (#589). A change and its
//! record commit together. Writes also need `Origin` equal to the web origin. Answers never
//! carry the user id; logs carry no ids.

use std::collections::BTreeSet;
use std::net::IpAddr;

use axum::{
    Extension, Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::HeaderMap,
    routing::{get, post},
};
use serde::Deserialize;
use unfolding_adapters::ai_provider_deletion::{self, Advance, OperatorItem, Outcome, Step};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::{operator_access, sessions};
use uuid::Uuid;

use crate::auth::require_web_origin;
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::operator::{known_source, signed_in_operator};
use crate::rate_limit::ClientIp;

#[derive(Clone)]
pub struct ProviderDeletionState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    /// Browser origin of the web app, e.g. `http://127.0.0.1:3000`.
    pub web_origin: String,
    /// Numeric GitHub user ids allowed to use these routes.
    pub operators: Vec<i64>,
}

pub fn routes(state: ProviderDeletionState) -> Router {
    Router::new()
        .route("/operator/ai-provider-deletions", get(list))
        .route(
            "/operator/ai-provider-deletions/{id}/requested",
            post(requested),
        )
        .route(
            "/operator/ai-provider-deletions/{id}/resolved",
            post(resolved),
        )
        .with_state(state)
}

#[derive(Deserialize)]
struct Filter {
    status: String,
}

async fn list(
    State(state): State<ProviderDeletionState>,
    Extension(id): Extension<RequestId>,
    ClientIp(source): ClientIp,
    headers: HeaderMap,
    filter: Result<Query<Filter>, QueryRejection>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    let internal = |_| fail(ErrorKind::Internal);
    let operator =
        signed_in_operator(&state.pool, state.policy, &state.operators, &headers, &id).await?;
    let status = match filter {
        Ok(Query(Filter { status }))
            if ["pending", "requested", "completed", "refused"].contains(&status.as_str()) =>
        {
            status
        }
        _ => return Err(fail(ErrorKind::InvalidRequest)),
    };
    let source = known_source(source, &id)?;
    let (items, more) = ai_provider_deletion::list(&state.pool, &status)
        .await
        .map_err(internal)?;
    let subjects: BTreeSet<_> = items.iter().filter_map(|item| item.user_id).collect();
    let subjects: Vec<_> = subjects.into_iter().collect();
    let action = "ai_provider_deletion.list";
    if !operator_access::record(&state.pool, operator, source, action, &subjects)
        .await
        .map_err(internal)?
    {
        return Err(fail(ErrorKind::Internal));
    }
    Ok(Json(serde_json::json!({ "requests": items, "more": more })))
}

async fn requested(
    State(state): State<ProviderDeletionState>,
    Extension(id): Extension<RequestId>,
    ClientIp(source): ClientIp,
    Path(item): Path<String>,
    headers: HeaderMap,
) -> Result<Json<OperatorItem>, ApiError> {
    let operator = writer(&state, &headers, &id).await?;
    let action = "ai_provider_deletion.requested";
    advance(
        &state,
        &id,
        operator,
        source,
        &item,
        Step::Requested,
        action,
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolution {
    outcome: Outcome,
}

async fn resolved(
    State(state): State<ProviderDeletionState>,
    Extension(id): Extension<RequestId>,
    ClientIp(source): ClientIp,
    Path(item): Path<String>,
    headers: HeaderMap,
    body: Result<Json<Resolution>, JsonRejection>,
) -> Result<Json<OperatorItem>, ApiError> {
    let operator = writer(&state, &headers, &id).await?;
    let Ok(Json(Resolution { outcome })) = body else {
        return Err(ApiError::new(ErrorKind::InvalidRequest, id));
    };
    let step = Step::Resolved(outcome);
    let action = "ai_provider_deletion.resolved";
    advance(&state, &id, operator, source, &item, step, action).await
}

/// Operator first, so others see 404 whatever origin they send.
async fn writer(
    state: &ProviderDeletionState,
    headers: &HeaderMap,
    id: &RequestId,
) -> Result<Uuid, ApiError> {
    let operator =
        signed_in_operator(&state.pool, state.policy, &state.operators, headers, id).await?;
    require_web_origin(headers, &state.web_origin, id)?;
    Ok(operator)
}

async fn advance(
    state: &ProviderDeletionState,
    id: &RequestId,
    operator: Uuid,
    source: IpAddr,
    item: &str,
    step: Step,
    action: &'static str,
) -> Result<Json<OperatorItem>, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    let internal = |_| fail(ErrorKind::Internal);
    let item: Uuid = item.parse().map_err(|_| fail(ErrorKind::NotFound))?;
    let source = known_source(source, id)?;
    // Any early return drops the transaction, so an unrecorded change is rolled back.
    let mut tx = state.pool.begin().await.map_err(internal)?;
    let item = match ai_provider_deletion::advance(&mut tx, item, step)
        .await
        .map_err(internal)?
    {
        Advance::Item(item) => *item,
        Advance::NotFound => return Err(fail(ErrorKind::NotFound)),
        Advance::Conflict => return Err(fail(ErrorKind::InvalidRequest)),
    };
    if !operator_access::record(&mut *tx, operator, source, action, item.user_id.as_slice())
        .await
        .map_err(internal)?
    {
        return Err(fail(ErrorKind::Internal));
    }
    tx.commit().await.map_err(internal)?;
    Ok(Json(item))
}
