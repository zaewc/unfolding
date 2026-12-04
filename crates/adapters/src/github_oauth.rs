//! GitHub App user authorization: build the authorize URL, exchange the
//! callback code for a user token, and read the user's numeric id and login.
//!
//! The token is used for the single `/user` call and then dropped; login does not
//! store any GitHub credential. Repository access uses installation tokens
//! (separate issue), never this token. Secrets never appear in `Debug`, errors
//! or logs.

use std::fmt;
use std::time::Duration;

use reqwest::Url;

pub use reqwest::Client as HttpClient;
use reqwest::Client;
use serde::Deserialize;

const AUTHORIZE_URL: &str = "https://github.com/login/oauth/authorize";
const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const USER_URL: &str = "https://api.github.com/user";

/// The registered GitHub App's user-authorization settings.
#[derive(Clone)]
pub struct OAuthApp {
    pub client_id: String,
    client_secret: String,
    pub redirect_uri: String,
}

impl OAuthApp {
    pub fn new(
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
        redirect_uri: impl Into<String>,
    ) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            redirect_uri: redirect_uri.into(),
        }
    }
}

impl fmt::Debug for OAuthApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthApp")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("redirect_uri", &self.redirect_uri)
            .finish()
    }
}

/// Endpoints; overridden only by tests.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub user: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: AUTHORIZE_URL.into(),
            token: TOKEN_URL.into(),
            user: USER_URL.into(),
        }
    }
}

/// The GitHub identity behind a login. `id` is stable; `login` can be renamed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GithubUser {
    pub id: i64,
    pub login: String,
}

#[derive(Debug)]
pub enum Error {
    /// Network failure or timeout talking to GitHub.
    Transport,
    /// GitHub rejected the code or the app credentials (code is GitHub's error name).
    Rejected(String),
    /// GitHub answered with something unexpected.
    Unexpected(u16),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport => f.write_str("github request failed"),
            Self::Rejected(code) => write!(f, "github rejected the request: {code}"),
            Self::Unexpected(status) => write!(f, "unexpected github response: {status}"),
        }
    }
}

impl std::error::Error for Error {}

/// HTTP client with bounded time and no redirect following.
pub fn http_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .user_agent("unfolding")
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// The URL to send the browser to. `state` ties the callback to this browser.
pub fn authorize_url(app: &OAuthApp, endpoints: &Endpoints, state: &str) -> String {
    let mut url = Url::parse(&endpoints.authorize).expect("authorize endpoint is a valid URL");
    url.query_pairs_mut()
        .append_pair("client_id", &app.client_id)
        .append_pair("redirect_uri", &app.redirect_uri)
        .append_pair("state", state);
    url.into()
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: Option<String>,
    error: Option<String>,
}

/// Exchanges the one-time `code` for a user access token.
pub async fn exchange_code(
    http: &Client,
    app: &OAuthApp,
    endpoints: &Endpoints,
    code: &str,
) -> Result<String, Error> {
    let response = http
        .post(&endpoints.token)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", app.client_id.as_str()),
            ("client_secret", app.client_secret.as_str()),
            ("code", code),
            ("redirect_uri", app.redirect_uri.as_str()),
        ])
        .send()
        .await
        .map_err(|_| Error::Transport)?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Unexpected(status.as_u16()));
    }
    let reply: TokenReply = response.json().await.map_err(|_| Error::Unexpected(200))?;
    match (reply.access_token, reply.error) {
        (Some(token), _) if !token.is_empty() => Ok(token),
        (_, Some(code)) => Err(Error::Rejected(code)),
        _ => Err(Error::Unexpected(200)),
    }
}

/// Reads the authenticated user.
pub async fn fetch_user(
    http: &Client,
    endpoints: &Endpoints,
    access_token: &str,
) -> Result<GithubUser, Error> {
    let response = http
        .get(&endpoints.user)
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|_| Error::Transport)?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Unexpected(status.as_u16()));
    }
    response.json().await.map_err(|_| Error::Unexpected(200))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_encodes_parameters_and_omits_the_secret() {
        let app = OAuthApp::new(
            "Iv1.abc",
            "top-secret",
            "http://127.0.0.1:3001/auth/github/callback",
        );
        let url = authorize_url(&app, &Endpoints::default(), "a b&c=d");
        assert!(url.starts_with("https://github.com/login/oauth/authorize?"));
        assert!(url.contains("client_id=Iv1.abc"));
        assert!(
            url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A3001%2Fauth%2Fgithub%2Fcallback")
        );
        assert!(url.contains("state=a+b%26c%3Dd"));
        assert!(!url.contains("top-secret"));
    }

    #[test]
    fn debug_output_redacts_the_secret() {
        let app = OAuthApp::new("id", "top-secret", "http://x/cb");
        assert!(!format!("{app:?}").contains("top-secret"));
    }
}
