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
//!   unverified installation ID. The callback consumes it, requires a signed
//!   installation observation and verifies current user access before activation.
//!
//! Targets are fixed: no return path is accepted. Request logs carry the route,
//! never the query.

use std::time::{Duration, SystemTime};

use axum::{
    Extension, Router,
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::Deserialize;
use unfolding_adapters::connection_states::{self, Purpose};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::github_integrations;
use unfolding_adapters::github_oauth::{self, Endpoints, HttpClient, OAuthApp};
use unfolding_adapters::github_user_access::{self, Authorization, Verifier};
use unfolding_adapters::sessions;

use crate::auth::{SESSION_COOKIE, cookie_value, require_web_origin, with_cookies};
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
    pub verifier: Verifier,
    pub installation_scope: Option<(i64, &'static str)>,
}

pub fn routes(state: ConnectState) -> Router {
    Router::new()
        .route("/integrations/github/install", post(install))
        .route("/integrations/github/setup", get(setup))
        .route("/integrations/github/reauthorize", get(reauthorize))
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
        .map_err(|_| internal())?;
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
    let target = match finish_reauthorization(&state, &headers, query).await {
        Ok(url) => url,
        Err(result) => format!("{}/connect/github?result={result}", state.web_origin),
    };
    with_cookies(Redirect::to(&target).into_response(), vec![])
}

async fn finish_reauthorization(
    state: &ConnectState,
    headers: &HeaderMap,
    query: Result<Query<ReauthorizeQuery>, QueryRejection>,
) -> Result<String, &'static str> {
    let unavailable = |step: &'static str| {
        tracing::error!(step, "github_reauthorize_store_failed");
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
    let installation_id = connection_states::consume(&state.pool, active, "reauthorize", supplied)
        .await
        .map_err(|_| unavailable("consume"))?
        .flatten()
        .filter(|id| *id > 0)
        .ok_or("invalid")?;
    match query.error.as_deref() {
        Some("access_denied") => return Err("cancelled"),
        Some(_) => return Err("invalid"),
        None => {}
    }
    let code = query
        .code
        .as_deref()
        .filter(|code| !code.is_empty() && code.len() <= 4096)
        .ok_or("invalid")?;
    let scope = state.installation_scope.ok_or("app-unavailable")?;
    let installation = match github_integrations::record_observed_installation(
        &state.pool,
        scope,
        installation_id,
    )
    .await
    .map_err(|_| unavailable("installation"))?
    {
        github_integrations::ObservedInstallation::Missing => return Err("pending"),
        github_integrations::ObservedInstallation::Ineligible => return Err("refused"),
        github_integrations::ObservedInstallation::Ready(id) => id,
    };

    let token =
        github_oauth::exchange_code(&state.http, &state.reauthorize, &state.endpoints, code)
            .await
            .map_err(|error| match error {
                github_oauth::Error::Rejected(_) => "invalid",
                github_oauth::Error::Transport | github_oauth::Error::Unexpected(_) => {
                    "app-unavailable"
                }
            })?;
    let user = github_oauth::fetch_user(&state.http, &state.endpoints, &token)
        .await
        .map_err(|error| match error {
            github_oauth::Error::Unexpected(401 | 403) => "invalid",
            _ => "app-unavailable",
        })?;
    let Some(attempt) = github_integrations::record_or_get_integration(
        &state.pool,
        &github_integrations::UserIntegration {
            user_id: active.user_id,
            installation_id: installation,
            github_user_id: user.id,
        },
    )
    .await
    .map_err(|_| unavailable("integration"))?
    else {
        return Err("refused");
    };
    let integration = attempt.integration_id;
    let verification = state
        .verifier
        .verify(
            &state.pool,
            (active.user_id, integration),
            Authorization::new(token, SystemTime::now() + Duration::from_secs(300)),
        )
        .await;
    github_integrations::finish_verification_attempt(
        &state.pool,
        active.user_id,
        &attempt,
        verification.is_ok(),
    )
    .await
    .map_err(|_| unavailable("finish_verification"))?;
    verification.map_err(|error| match error {
        github_user_access::Error::InvalidRequest | github_user_access::Error::Unauthorized => {
            "invalid"
        }
        github_user_access::Error::Forbidden => "refused",
        github_user_access::Error::ProviderUnavailable | github_user_access::Error::Store => {
            "app-unavailable"
        }
    })?;
    Ok(format!(
        "{}/connect/github?result=connected&integration={integration}",
        state.web_origin
    ))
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
                    .map_err(|_| unavailable("reauthorize"))?;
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
