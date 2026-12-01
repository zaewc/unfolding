//! Account deletion endpoint for the signed-in user only (#256).
//!
//! `DELETE /account` needs `Origin` equal to the web origin (same rule as logout).
//! The user comes from the session cookie, never from the path or body. Access is
//! blocked before anything else (every route is unauthorized from then on), then
//! the remaining steps run:
//!
//! - 204 and the session cookie cleared: deletion complete.
//! - 202 `{"state":"blocked"}`: access is blocked and a step failed; the worker
//!   sweeper finishes it. The session is already revoked, so the client cannot retry.
//!
//! Logs carry no ids.

use axum::{
    Extension, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::delete,
};
use serde_json::json;
use unfolding_adapters::account_deletion::{self, AccountState};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::sessions;

use crate::auth::{SESSION_COOKIE, clear_cookie, require_web_origin, signed_in_user, with_cookies};
use crate::error::{ApiError, ErrorKind, RequestId};

#[derive(Clone)]
pub struct DeletionState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    /// Browser origin of the web app, e.g. `http://127.0.0.1:3000`.
    pub web_origin: String,
}

pub fn routes(state: DeletionState) -> Router {
    Router::new()
        .route("/account", delete(remove))
        .with_state(state)
}

async fn remove(
    State(state): State<DeletionState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let internal = || ApiError::new(ErrorKind::Internal, id.clone());
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    if !account_deletion::begin(&state.pool, user)
        .await
        .map_err(|_| internal())?
    {
        return Err(ApiError::new(ErrorKind::Unauthorized, id.clone()));
    }
    match account_deletion::finish(&state.pool, user).await {
        Ok(AccountState::Deleted) => {
            let secure = state.web_origin.starts_with("https://");
            Ok(with_cookies(
                StatusCode::NO_CONTENT.into_response(),
                vec![clear_cookie(SESSION_COOKIE, "/", secure)],
            ))
        }
        other => {
            tracing::warn!(failed = other.is_err(), "account_deletion_pending_sweeper");
            Ok(with_cookies(
                (StatusCode::ACCEPTED, Json(json!({ "state": "blocked" }))).into_response(),
                vec![],
            ))
        }
    }
}
