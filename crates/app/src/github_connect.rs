//! GitHub App install start and setup callback (#282, part A).
//!
//! - `POST /integrations/github/install` (session cookie and `Origin` equal to the
//!   web origin): 303 to `https://github.com/apps/<slug>/installations/new?state=`
//!   with a one-use install state bound to this user and session. JSON ApiError:
//!   403 wrong Origin, 401 no session, 500 store failure.
//! - `GET /integrations/github/setup` (browser, from GitHub): always a redirect.
//!   It spends the install state, then goes to `/connect/github?result=` with
//!   `invalid` (no session, missing/wrong/expired/spent/cross-session state, bad
//!   query), `pending` (`setup_action=request`), `cancelled` (no installation ID)
//!   or `app-unavailable` (store failure). An install or update goes on to GitHub
//!   user authorization with a separate reauthorize state that carries the
//!   unverified installation ID. Nothing is bound here.
//! - `GET /integrations/github/reauthorize` (browser, GitHub user authorization
//!   callback): always a redirect. It spends the reauthorize state of this user and
//!   session, exchanges the code for a user token kept in memory only, creates the
//!   installation row from the newest signed webhook observation (`pending` when no
//!   webhook has arrived yet), records a pending Integration and runs the #281
//!   Verifier. Success: `connected&integration=<uuid>`. `access_denied`:
//!   `cancelled`. State, code, identity or access failures: `invalid`. GitHub or
//!   store failures: `app-unavailable`.
//!
//! - `syncing` (#552): the user authorization finished before the installation webhook was
//!   recorded. Nothing is bound. A fresh one-use reauthorize state for the same
//!   installation is kept in an HttpOnly cookie scoped to `/integrations/github`, and
//!   `GET /integrations/github/reconnect` spends nothing itself: it only redirects to GitHub
//!   user authorization with that state, so the user can retry without the install page
//!   (which GitHub skips for an app that is already installed). The installation ID is never
//!   trusted on its own: the #281 Verifier still checks it with the user's token.
//!
//! Targets are fixed: no return path is accepted. Request logs carry the route,
//! never the query.

use axum::{
    Extension, Router,
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use std::time::{Duration, SystemTime};
use unfolding_adapters::connection_states::{self, Purpose};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::github_integrations;
use unfolding_adapters::github_oauth::{self, Endpoints, HttpClient, OAuthApp};
use unfolding_adapters::github_user_access::{self, Authorization, Verifier};
use unfolding_adapters::sessions;

use crate::auth::{
    SESSION_COOKIE, clear_cookie, cookie_value, require_web_origin, set_cookie, with_cookies,
};
use crate::error::{ApiError, ErrorKind, RequestId};

#[derive(Clone)]
pub struct ConnectState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    pub web_origin: String,
    /// GitHub App slug from configuration (development: `unfolding-dev`).
    pub app_slug: String,
    /// User authorization whose `redirect_uri` is the reauthorize callback.
    pub reauthorize: OAuthApp,
    pub endpoints: Endpoints,
    pub http: HttpClient,
    /// GitHub REST base for the #281 Verifier, e.g. `https://api.github.com`.
    pub api_base: String,
    /// Webhook App ID and environment; installation rows come only from this scope.
    pub scope: (i64, &'static str),
}

pub fn routes(state: ConnectState) -> Router {
    Router::new()
        .route("/integrations/github/install", post(install))
        .route("/integrations/github/setup", get(setup))
        .route("/integrations/github/reauthorize", get(reauthorize))
        .route("/integrations/github/reconnect", get(reconnect))
        .with_state(state)
}

async fn session(
    state: &ConnectState,
    headers: &HeaderMap,
) -> Result<Option<sessions::Active>, sessions::Error> {
    match cookie_value(headers, SESSION_COOKIE) {
        Some(token) => sessions::validate(&state.pool, token, state.policy).await,
        None => Ok(None),
    }
}

async fn install(
    State(state): State<ConnectState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let internal = || ApiError::new(ErrorKind::Internal, id.clone());
    require_web_origin(&headers, &state.web_origin, &id)?;
    let active = session(&state, &headers)
        .await
        .map_err(|_| internal())?
        .ok_or_else(|| ApiError::new(ErrorKind::Unauthorized, id.clone()))?;
    let token = connection_states::issue(&state.pool, active, Purpose::Install)
        .await
        .map_err(|_| internal())?
        .ok_or_else(|| ApiError::new(ErrorKind::Unauthorized, id.clone()))?;
    let url = format!(
        "https://github.com/apps/{}/installations/new?state={token}",
        state.app_slug
    );
    Ok(with_cookies(Redirect::to(&url).into_response(), vec![]))
}

#[derive(Deserialize)]
struct SetupQuery {
    state: Option<String>,
    installation_id: Option<i64>,
    setup_action: Option<String>,
}

async fn setup(
    State(state): State<ConnectState>,
    headers: HeaderMap,
    query: Result<Query<SetupQuery>, QueryRejection>,
) -> Response {
    let target = match next_step(&state, &headers, query).await {
        Ok(url) => url,
        Err(result) => format!("{}/connect/github?result={result}", state.web_origin),
    };
    with_cookies(Redirect::to(&target).into_response(), vec![])
}

/// The GitHub authorize URL, or the fixed result code to show.
async fn next_step(
    state: &ConnectState,
    headers: &HeaderMap,
    query: Result<Query<SetupQuery>, QueryRejection>,
) -> Result<String, &'static str> {
    let unavailable = |step: &'static str| {
        tracing::error!(step, "github_setup_store_failed");
        "app-unavailable"
    };
    let Ok(Query(query)) = query else {
        return Err("invalid");
    };
    let active = session(state, headers)
        .await
        .map_err(|_| unavailable("session"))?
        .ok_or("invalid")?;
    // No state means a direct install from GitHub: it needs a fresh start from our page.
    let supplied = query.state.as_deref().ok_or("invalid")?;
    connection_states::consume(&state.pool, active, "install", supplied)
        .await
        .map_err(|_| unavailable("consume"))?
        .ok_or("invalid")?;
    match (query.setup_action.as_deref(), query.installation_id) {
        (Some("request"), _) => Err("pending"),
        (Some("install" | "update"), Some(installation)) if installation > 0 => {
            let token =
                connection_states::issue(&state.pool, active, Purpose::Reauthorize(installation))
                    .await
                    .map_err(|_| unavailable("reauthorize"))?
                    .ok_or("invalid")?;
            Ok(github_oauth::authorize_url(
                &state.reauthorize,
                &state.endpoints,
                &token,
            ))
        }
        (None | Some("install" | "update"), None) => Err("cancelled"),
        _ => Err("invalid"),
    }
}

#[derive(Deserialize)]
struct ReauthorizeQuery {
    state: Option<String>,
    code: Option<String>,
    error: Option<String>,
}

async fn reauthorize(
    State(state): State<ConnectState>,
    headers: HeaderMap,
    query: Result<Query<ReauthorizeQuery>, QueryRejection>,
) -> Response {
    let mut retry = None;
    let result = match bind(&state, &headers, query, &mut retry).await {
        Ok(integration) => format!("connected&integration={integration}"),
        Err(code) => code.to_owned(),
    };
    let secure = state.web_origin.starts_with("https://");
    let cookie = match retry {
        Some(token) => set_cookie(RETRY_COOKIE, &token, 600, RETRY_PATH, secure),
        None => clear_cookie(RETRY_COOKIE, RETRY_PATH, secure),
    };
    let target = format!("{}/connect/github?result={result}", state.web_origin);
    with_cookies(Redirect::to(&target).into_response(), vec![cookie])
}

const RETRY_COOKIE: &str = "unfolding_reconnect";
const RETRY_PATH: &str = "/integrations/github";

/// `GET /integrations/github/reconnect`: restarts the GitHub user authorization for the
/// installation a `syncing` result remembered. Always a redirect; no cookie, no session or a
/// state that is not this user's ends in `invalid` when it is used at the callback. The cookie is
/// cleared here: the state now travels in the authorize URL.
async fn reconnect(State(state): State<ConnectState>, headers: HeaderMap) -> Response {
    let secure = state.web_origin.starts_with("https://");
    let clear = clear_cookie(RETRY_COOKIE, RETRY_PATH, secure);
    let signed_in = matches!(session(&state, &headers).await, Ok(Some(_)));
    let target = match (signed_in, cookie_value(&headers, RETRY_COOKIE)) {
        (true, Some(token)) => {
            github_oauth::authorize_url(&state.reauthorize, &state.endpoints, token)
        }
        _ => format!("{}/connect/github?result=invalid", state.web_origin),
    };
    with_cookies(Redirect::to(&target).into_response(), vec![clear])
}

/// Binds the installation carried by the state to this user only after the #281
/// Verifier confirms it with the fresh user token.
async fn bind(
    state: &ConnectState,
    headers: &HeaderMap,
    query: Result<Query<ReauthorizeQuery>, QueryRejection>,
    retry: &mut Option<String>,
) -> Result<uuid::Uuid, &'static str> {
    let unavailable = |step: &'static str| {
        tracing::error!(step, "github_reauthorize_failed");
        "app-unavailable"
    };
    let Ok(Query(query)) = query else {
        return Err("invalid");
    };
    let active = session(state, headers)
        .await
        .map_err(|_| unavailable("session"))?
        .ok_or("invalid")?;
    let supplied = query.state.as_deref().ok_or("invalid")?;
    // State first, so a forged callback cannot claim "cancelled".
    let installation = connection_states::consume(&state.pool, active, "reauthorize", supplied)
        .await
        .map_err(|_| unavailable("consume"))?
        .flatten()
        .ok_or("invalid")?;
    if query.error.is_some() {
        return Err(if query.error.as_deref() == Some("access_denied") {
            "cancelled"
        } else {
            "invalid"
        });
    }
    let code = query.code.as_deref().ok_or("invalid")?;
    let token =
        github_oauth::exchange_code(&state.http, &state.reauthorize, &state.endpoints, code)
            .await
            .map_err(|e| match e {
                github_oauth::Error::Rejected(_) => "invalid",
                _ => unavailable("exchange"),
            })?;
    // GitHub's own expiry is not read; Authorization caps the token at 5 minutes.
    let auth = Authorization::new(token, SystemTime::now() + Duration::from_secs(300));
    let Some(row) =
        github_integrations::installation_from_webhook(&state.pool, state.scope, installation)
            .await
            .map_err(|_| unavailable("installation"))?
    else {
        // The webhook is late (#552): keep a fresh state so "다시 확인" can finish later.
        *retry = connection_states::issue(&state.pool, active, Purpose::Reauthorize(installation))
            .await
            .map_err(|_| unavailable("reconnect"))?;
        return Err("syncing");
    };
    let (integration, _status) =
        github_integrations::link_integration(&state.pool, active.session_id, active.user_id, row)
            .await
            .map_err(|_| unavailable("integration"))?
            .ok_or("invalid")?;
    // An active link is verified again: that refreshes its access snapshot (#284).
    let verifier = Verifier::new(state.http.clone(), state.api_base.clone());
    match verifier
        .verify(
            &state.pool,
            active.session_id,
            (active.user_id, integration),
            auth,
        )
        .await
    {
        Ok(_) => Ok(integration),
        Err(github_user_access::Error::ProviderUnavailable) => Err(unavailable("provider")),
        Err(github_user_access::Error::Store) => Err(unavailable("verify")),
        Err(_) => Err("invalid"),
    }
}
