//! GitHub login, session cookie and logout.
//!
//! - `GET /auth/github/login` sets a short-lived `state` cookie and redirects to GitHub.
//! - `GET /auth/github/callback` checks `state`, exchanges the code, signs the
//!   user in and always issues a fresh session (an existing one is revoked), so a
//!   pre-set session cookie cannot be fixated. Any failure redirects to the web
//!   app as `/?login=<cancelled|invalid|rejected|unavailable>`.
//! - `GET /auth/session` reports the current user; `POST /auth/logout` ends it.
//!
//! Cookies are HttpOnly and SameSite=Lax (the callback is a top-level GET from
//! github.com, which Lax allows), `Secure` when the web origin is https. Logout
//! is a state-changing request and requires `Origin` to equal the web origin;
//! a missing or different `Origin` is refused. Logs and errors carry no codes,
//! tokens or secrets.

use axum::{
    Extension, Json, Router,
    extract::{Query, State, rejection::QueryRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::github_oauth::{
    self, Endpoints, Error as GithubError, HttpClient, OAuthApp,
};
use unfolding_adapters::{identities, sessions};

use crate::error::{ApiError, ErrorKind, RequestId};
use crate::rate_limit::{ClientIp, Limiter};

pub const SESSION_COOKIE: &str = "unfolding_session";
pub const STATE_COOKIE: &str = "unfolding_oauth_state";
const STATE_PATH: &str = "/auth/github";
const STATE_MAX_AGE: u64 = 600;

#[derive(Clone)]
pub struct AuthState {
    pub pool: PgPool,
    pub app: OAuthApp,
    pub endpoints: Endpoints,
    pub http: HttpClient,
    pub policy: sessions::Policy,
    /// Browser origin of the web app, e.g. `http://127.0.0.1:3000`.
    pub web_origin: String,
    /// Login and callback requests per client IP (#509): the callback spends the
    /// App's client secret at GitHub's token endpoint.
    pub limit: std::sync::Arc<Limiter<std::net::IpAddr>>,
}

impl AuthState {
    fn secure(&self) -> bool {
        self.web_origin.starts_with("https://")
    }
}

pub fn routes(state: AuthState) -> Router {
    Router::new()
        .route("/auth/github/login", get(login))
        .route("/auth/github/callback", get(callback))
        .route("/auth/session", get(session))
        .route("/auth/logout", post(logout))
        .with_state(state)
}

pub(crate) fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
}

pub(crate) fn set_cookie(
    name: &str,
    value: &str,
    max_age: u64,
    path: &str,
    secure: bool,
) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{name}={value}; Path={path}; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}"
    ))
    .expect("cookie values are base64url or empty")
}

pub(crate) fn clear_cookie(name: &str, path: &str, secure: bool) -> HeaderValue {
    set_cookie(name, "", 0, path, secure)
}

/// Equality that does not stop at the first differing byte.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |diff, (x, y)| diff | (x ^ y))
            == 0
}

fn error(kind: ErrorKind, id: &RequestId) -> ApiError {
    ApiError::new(kind, id.clone())
}

pub(crate) fn with_cookies(mut response: Response, cookies: Vec<HeaderValue>) -> Response {
    let headers = response.headers_mut();
    for cookie in cookies {
        headers.append(header::SET_COOKIE, cookie);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn login(
    State(auth): State<AuthState>,
    Extension(id): Extension<RequestId>,
    ClientIp(ip): ClientIp,
) -> Result<Response, ApiError> {
    auth.limit
        .check(ip)
        .map_err(|wait| ApiError::rate_limited(wait, id.clone()))?;
    let state = sessions::random_token().map_err(|_| error(ErrorKind::Internal, &id))?;
    let url = github_oauth::authorize_url(&auth.app, &auth.endpoints, &state);
    Ok(with_cookies(
        Redirect::to(&url).into_response(),
        vec![set_cookie(
            STATE_COOKIE,
            &state,
            STATE_MAX_AGE,
            STATE_PATH,
            auth.secure(),
        )],
    ))
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    /// Set by GitHub when the user declines (`access_denied`) or it fails.
    error: Option<String>,
}

/// Why a login did not finish. Only this cause code reaches the web app (as
/// `/?login=<cause>`); never a code, state, token or provider message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    /// The user declined on GitHub.
    Cancelled,
    /// Missing or wrong state, missing code or a malformed query.
    Invalid,
    /// GitHub refused the code.
    Rejected,
    /// GitHub or our store did not answer; retrying may help.
    Unavailable,
}

impl Failure {
    fn cause(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Invalid => "invalid",
            Self::Rejected => "rejected",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Database details never reach the log or the client.
fn store_failure(step: &'static str) -> Failure {
    tracing::error!(step, "login_store_failed");
    Failure::Unavailable
}

fn github_failure(failure: &GithubError) -> Failure {
    tracing::warn!(reason = %failure, "login_github_failed");
    match failure {
        GithubError::Rejected(_) => Failure::Rejected,
        _ => Failure::Unavailable,
    }
}

async fn callback(
    State(auth): State<AuthState>,
    Extension(id): Extension<RequestId>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    query: Result<Query<CallbackQuery>, QueryRejection>,
) -> Response {
    // A refused callback is not processed: its state stays usable after `Retry-After`.
    if let Err(wait) = auth.limit.check(ip) {
        return with_cookies(ApiError::rate_limited(wait, id).into_response(), Vec::new());
    }
    // The state cookie is single-use: every processed outcome, success or not, spends it.
    let spent = clear_cookie(STATE_COOKIE, STATE_PATH, auth.secure());
    let result = match query {
        Ok(Query(query)) => complete_login(&auth, &headers, query).await,
        Err(_) => Err(Failure::Invalid),
    };
    let mut response = match result {
        Ok(response) => response,
        Err(failure) => with_cookies(
            Redirect::to(&format!("{}/?login={}", auth.web_origin, failure.cause()))
                .into_response(),
            Vec::new(),
        ),
    };
    response.headers_mut().append(header::SET_COOKIE, spent);
    response
}

async fn complete_login(
    auth: &AuthState,
    headers: &HeaderMap,
    query: CallbackQuery,
) -> Result<Response, Failure> {
    let state_ok = match (cookie_value(headers, STATE_COOKIE), query.state.as_deref()) {
        (Some(expected), Some(supplied)) => same_secret(expected, supplied),
        _ => false,
    };
    // A forged callback must not be able to claim "cancelled": check state first.
    if !state_ok {
        return Err(Failure::Invalid);
    }
    if let Some(error) = query.error.as_deref() {
        return Err(if error == "access_denied" {
            Failure::Cancelled
        } else {
            Failure::Rejected
        });
    }
    let Some(code) = query.code.as_deref() else {
        return Err(Failure::Invalid);
    };

    let token = github_oauth::exchange_code(&auth.http, &auth.app, &auth.endpoints, code)
        .await
        .map_err(|e| github_failure(&e))?;
    let who = github_oauth::fetch_user(&auth.http, &auth.endpoints, &token)
        .await
        .map_err(|e| github_failure(&e))?;
    drop(token);

    let user_id = identities::user_for_github(&auth.pool, who.id, &who.login)
        .await
        .map_err(|_| store_failure("identity"))?;
    // A session the browser already holds must die before a new one is issued;
    // if it cannot be revoked, refuse the login rather than leave it live.
    if let Some(previous) = cookie_value(headers, SESSION_COOKIE) {
        sessions::revoke(&auth.pool, previous)
            .await
            .map_err(|_| store_failure("revoke"))?;
    }
    let issued = sessions::issue(&auth.pool, user_id, auth.policy)
        .await
        .map_err(|_| store_failure("session"))?;
    tracing::info!(%user_id, "login_succeeded");

    Ok(with_cookies(
        Redirect::to(&format!("{}/", auth.web_origin)).into_response(),
        vec![set_cookie(
            SESSION_COOKIE,
            &issued.token,
            auth.policy.absolute.as_secs(),
            "/",
            auth.secure(),
        )],
    ))
}

#[derive(Serialize)]
struct SessionView {
    user_id: String,
    /// GitHub display name; can change, never an identifier.
    login: Option<String>,
}

async fn session(
    State(auth): State<AuthState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some(token) = cookie_value(&headers, SESSION_COOKIE) else {
        return Err(error(ErrorKind::Unauthorized, &id));
    };
    let active = sessions::validate(&auth.pool, token, auth.policy)
        .await
        .map_err(|_| error(ErrorKind::Internal, &id))?
        .ok_or_else(|| error(ErrorKind::Unauthorized, &id))?;
    let login = identities::login_for_user(&auth.pool, active.user_id)
        .await
        .map_err(|_| error(ErrorKind::Internal, &id))?;
    Ok(with_cookies(
        Json(SessionView {
            user_id: active.user_id.to_string(),
            login,
        })
        .into_response(),
        Vec::new(),
    ))
}

/// State-changing requests must carry `Origin` equal to the web origin.
pub(crate) fn require_web_origin(
    headers: &HeaderMap,
    web_origin: &str,
    id: &RequestId,
) -> Result<(), ApiError> {
    let from_web = headers
        .get(header::ORIGIN)
        .and_then(|origin| origin.to_str().ok())
        .is_some_and(|origin| origin == web_origin);
    if from_web {
        Ok(())
    } else {
        Err(error(ErrorKind::Forbidden, id))
    }
}

/// The signed-in user of the request's session cookie, or 401.
pub(crate) async fn signed_in_user(
    pool: &PgPool,
    policy: sessions::Policy,
    headers: &HeaderMap,
    id: &RequestId,
) -> Result<uuid::Uuid, ApiError> {
    let token =
        cookie_value(headers, SESSION_COOKIE).ok_or_else(|| error(ErrorKind::Unauthorized, id))?;
    sessions::validate(pool, token, policy)
        .await
        .map_err(|_| error(ErrorKind::Internal, id))?
        .map(|active| active.user_id)
        .ok_or_else(|| error(ErrorKind::Unauthorized, id))
}

async fn logout(
    State(auth): State<AuthState>,
    Extension(id): Extension<RequestId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    require_web_origin(&headers, &auth.web_origin, &id)?;
    if let Some(token) = cookie_value(&headers, SESSION_COOKIE) {
        sessions::revoke(&auth.pool, token)
            .await
            .map_err(|_| error(ErrorKind::Internal, &id))?;
    }
    Ok(with_cookies(
        StatusCode::NO_CONTENT.into_response(),
        vec![clear_cookie(SESSION_COOKIE, "/", auth.secure())],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_lookup_ignores_lookalike_names_and_empty_values() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            "other=1; unfolding_session_x=no; unfolding_session=abc; z="
                .parse()
                .unwrap(),
        );
        assert_eq!(cookie_value(&headers, SESSION_COOKIE), Some("abc"));
        assert_eq!(cookie_value(&headers, "z"), None);
        assert_eq!(cookie_value(&headers, "missing"), None);
    }

    #[test]
    fn cookies_carry_the_protective_attributes() {
        let cookie = set_cookie("n", "v", 60, "/p", true);
        let text = cookie.to_str().unwrap();
        for part in [
            "n=v",
            "Path=/p",
            "Max-Age=60",
            "HttpOnly",
            "SameSite=Lax",
            "Secure",
        ] {
            assert!(text.contains(part), "{text}");
        }
        assert!(
            !set_cookie("n", "v", 60, "/", false)
                .to_str()
                .unwrap()
                .contains("Secure")
        );
        assert!(
            clear_cookie("n", "/", false)
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );
    }

    #[test]
    fn secrets_compare_by_content_and_length() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "ab"));
    }
}
