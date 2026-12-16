//! GitHub disconnect endpoint for the signed-in user only (#34).
//!
//! `POST /integrations/github/disconnect` needs `Origin` equal to the web origin
//! (same rule as logout). The user comes from the session cookie, never from the
//! path or body. `github_disconnect::disconnect` runs in one transaction:
//!
//! - 204 and the session cookie cleared: Integrations and Projects are
//!   disconnected, queued jobs cancelled and running ones asked to stop (they may
//!   still publish until the #287 worker guard lands), the stored credential
//!   deleted, every session revoked.
//! - 500: nothing changed; the client may retry.
//!
//! GitHub-side revocation (uninstalling the App) stays with the GitHub account
//! owner; the service keeps no user OAuth token. Logs carry no ids.

use axum::{
    Extension, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::{github_disconnect, sessions};

use crate::auth::{SESSION_COOKIE, clear_cookie, require_web_origin, signed_in_user, with_cookies};
use crate::error::{ApiError, ErrorKind, RequestId};

#[derive(Clone)]
pub struct DisconnectState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    /// Browser origin of the web app, e.g. `http://127.0.0.1:3000`.
    pub web_origin: String,
}

pub fn routes(state: DisconnectState) -> Router {
    Router::new()
        .route("/integrations/github", get(list))
        .route("/integrations/github/disconnect", post(disconnect))
        .with_state(state)
}

async fn disconnect(
    State(state): State<DisconnectState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    require_web_origin(&headers, &state.web_origin, &id)?;
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let restricted = github_disconnect::disconnect(&state.pool, user)
        .await
        .map_err(|_| ApiError::new(ErrorKind::Internal, id.clone()))?;
    tracing::info!(restricted, "github_disconnected");
    let secure = state.web_origin.starts_with("https://");
    Ok(with_cookies(
        StatusCode::NO_CONTENT.into_response(),
        vec![clear_cookie(SESSION_COOKIE, "/", secure)],
    ))
}

#[derive(Serialize)]
struct IntegrationView {
    integration_id: String,
    status: String,
    installation_status: String,
    account_type: String,
    repository_selection: String,
}

#[derive(Serialize)]
struct IntegrationList {
    integrations: Vec<IntegrationView>,
}

/// `GET /integrations/github`: the signed-in user's own Integrations (not disconnected), from
/// stored state only, `no-store`. 401 without a session, 500 on a store failure. It does not
/// prove current access: listing repositories or opening a Project does.
async fn list(
    State(state): State<DisconnectState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let user = signed_in_user(&state.pool, state.policy, &headers, &id).await?;
    let rows = unfolding_adapters::github_integrations::list_integrations(&state.pool, user)
        .await
        .map_err(|_| ApiError::new(ErrorKind::Internal, id.clone()))?;
    let body = IntegrationList {
        integrations: rows
            .into_iter()
            .map(|r| IntegrationView {
                integration_id: r.id.to_string(),
                status: r.status,
                installation_status: r.installation_status,
                account_type: r.account_type,
                repository_selection: r.repository_selection,
            })
            .collect(),
    };
    let mut response = Json(body).into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok(with_cookies(response, vec![]))
}
