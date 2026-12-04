//! GitHub App installation token minting (#33).
//!
//! Checked against GitHub docs on 2026-11-30 (generating a JWT for a GitHub App;
//! REST "create an installation access token"):
//! - the JWT is signed with RS256 and carries `iat`, `exp`, `iss`; `iat` should be
//!   set 60 seconds in the past for clock drift; `exp` must be at most 10 minutes
//!   in the future; the request uses `Authorization: Bearer <jwt>`;
//! - `POST /app/installations/{id}/access_tokens` accepts optional `repository_ids`
//!   and `permissions`; installation tokens expire one hour after creation.
//!
//! Not verified: whether `iss` must be a JSON string or number (we send a string,
//! which also fits a client id), and the exact `expires_at` timestamp variants
//! (we accept only the `...Z` form from the docs and treat anything else as an
//! unreadable response).
//!
//! The private key is read once at startup from a file path, never logged, and
//! never appears in `Debug` output or errors. Tokens are cached per
//! (installation, repository set) until shortly before expiry.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};
use unfolding_domain::source::InstallationToken;

pub const ENV_APP_ID: &str = "UNFOLDING_GITHUB_APP_ID";
pub const ENV_PRIVATE_KEY_PATH: &str = "UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH";

const IAT_BACKDATE_SECS: u64 = 60;
const JWT_LIFETIME_SECS: u64 = 9 * 60; // below the documented 10 minute maximum
const REFRESH_MARGIN: Duration = Duration::from_secs(5 * 60);

/// Why App credentials could not be loaded. Never carries the path or key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    /// Only one of the two variables is set.
    Incomplete,
    InvalidAppId,
    KeyUnreadable,
    KeyInvalid,
}

impl ConfigError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Incomplete => "github_app_config_incomplete",
            Self::InvalidAppId => "github_app_id_invalid",
            Self::KeyUnreadable => "github_app_key_unreadable",
            Self::KeyInvalid => "github_app_key_invalid",
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ConfigError {}

/// App id plus parsed signing key. `Debug` is redacted.
pub struct GithubAppCredentials {
    app_id: String,
    key: EncodingKey,
}

impl fmt::Debug for GithubAppCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GithubAppCredentials")
            .field("app_id", &self.app_id)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl GithubAppCredentials {
    /// Parses an RSA private key PEM.
    pub fn from_pem(app_id: &str, pem: &[u8]) -> Result<Self, ConfigError> {
        if app_id.is_empty()
            || app_id.len() > 64
            || !app_id.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(ConfigError::InvalidAppId);
        }
        let key = EncodingKey::from_rsa_pem(pem).map_err(|_| ConfigError::KeyInvalid)?;
        Ok(Self {
            app_id: app_id.into(),
            key,
        })
    }

    /// `Ok(None)` when both variables are unset (feature off); an error when only
    /// one is set. Reads the key file once.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Self>, ConfigError> {
        let id = lookup(ENV_APP_ID).filter(|v| !v.is_empty());
        let path = lookup(ENV_PRIVATE_KEY_PATH).filter(|v| !v.is_empty());
        let (id, path) = match (id, path) {
            (None, None) => return Ok(None),
            (Some(id), Some(path)) => (id, path),
            _ => return Err(ConfigError::Incomplete),
        };
        let pem = std::fs::read(path).map_err(|_| ConfigError::KeyUnreadable)?;
        Self::from_pem(&id, &pem).map(Some)
    }

    pub fn from_env() -> Result<Option<Self>, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }
}

#[derive(Serialize)]
struct Claims<'a> {
    iat: u64,
    exp: u64,
    iss: &'a str,
}

#[derive(Serialize)]
struct Permissions {
    contents: &'static str,
    metadata: &'static str,
}

#[derive(Serialize)]
struct TokenRequest<'a> {
    permissions: Permissions,
    #[serde(skip_serializing_if = "<[u64]>::is_empty")]
    repository_ids: &'a [u64],
}

#[derive(Deserialize)]
struct TokenResponse {
    token: String,
    expires_at: String,
}

type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;
type CacheKey = (u64, Vec<u64>);

/// Mints and caches installation tokens. Share one instance (it is `Send + Sync`).
pub struct GithubAppTokenProvider {
    http: reqwest::Client,
    api_base: String,
    credentials: GithubAppCredentials,
    clock: Clock,
    cache: Mutex<HashMap<CacheKey, (String, SystemTime)>>,
}

impl fmt::Debug for GithubAppTokenProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GithubAppTokenProvider")
            .field("api_base", &self.api_base)
            .finish_non_exhaustive()
    }
}

impl GithubAppTokenProvider {
    pub fn new(credentials: GithubAppCredentials) -> Self {
        Self::with_base(
            credentials,
            "https://api.github.com",
            Arc::new(SystemTime::now),
        )
    }

    /// Custom API base (tests) and clock (expiry tests).
    pub fn with_base(credentials: GithubAppCredentials, api_base: &str, clock: Clock) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            http,
            api_base: api_base.trim_end_matches('/').into(),
            credentials,
            clock,
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn jwt(&self, now: SystemTime) -> Result<String, TokenError> {
        let secs = now
            .duration_since(UNIX_EPOCH)
            .map_err(|_| TokenError::Unavailable)?
            .as_secs();
        let claims = Claims {
            iat: secs.saturating_sub(IAT_BACKDATE_SECS),
            exp: secs + JWT_LIFETIME_SECS,
            iss: &self.credentials.app_id,
        };
        jsonwebtoken::encode(
            &Header::new(Algorithm::RS256),
            &claims,
            &self.credentials.key,
        )
        .map_err(|_| TokenError::AppUnauthorized)
    }

    fn cached(&self, key: &CacheKey, now: SystemTime) -> Option<IssuedToken> {
        let cache = self.cache.lock().ok()?;
        let (token, expires_at) = cache.get(key)?;
        (*expires_at > now + REFRESH_MARGIN).then(|| IssuedToken {
            token: InstallationToken::new(token.clone()),
            expires_at: *expires_at,
        })
    }
}

impl InstallationTokenProvider for GithubAppTokenProvider {
    async fn installation_token(
        &self,
        installation_id: u64,
        repository_ids: &[u64],
    ) -> Result<IssuedToken, TokenError> {
        let mut ids = repository_ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let key = (installation_id, ids);
        let now = (self.clock)();
        if let Some(hit) = self.cached(&key, now) {
            return Ok(hit);
        }

        let jwt = self.jwt(now)?;
        let url = format!(
            "{}/app/installations/{}/access_tokens",
            self.api_base, installation_id
        );
        let response = self
            .http
            .post(url)
            .bearer_auth(jwt)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "unfolding")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .json(&TokenRequest {
                permissions: Permissions {
                    contents: "read",
                    metadata: "read",
                },
                repository_ids: &key.1,
            })
            .send()
            .await
            .map_err(|_| TokenError::Unavailable)?;
        let limited = response.headers().contains_key("retry-after")
            || response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0");
        match response.status().as_u16() {
            200 | 201 => {}
            401 => return Err(TokenError::AppUnauthorized),
            403 if limited => return Err(TokenError::RateLimited),
            429 => return Err(TokenError::RateLimited),
            403 => return Err(TokenError::Forbidden),
            404 => return Err(TokenError::InstallationNotFound),
            400 | 422 => return Err(TokenError::InvalidRequest),
            _ => return Err(TokenError::Unavailable),
        }
        let body: TokenResponse = response.json().await.map_err(|_| TokenError::Unavailable)?;
        let expires_at = parse_utc(&body.expires_at).ok_or(TokenError::Unavailable)?;
        if body.token.is_empty() {
            return Err(TokenError::Unavailable);
        }
        if let Ok(mut cache) = self.cache.lock() {
            cache.retain(|_, (_, exp)| *exp > now); // drop expired entries
            cache.insert(key, (body.token.clone(), expires_at));
        }
        Ok(IssuedToken {
            token: InstallationToken::new(body.token),
            expires_at,
        })
    }
}

/// Parses `YYYY-MM-DDTHH:MM:SSZ` (UTC only).
fn parse_utc(s: &str) -> Option<SystemTime> {
    let b = s.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' {
        return None;
    }
    if b[16] != b':' || b[19] != b'Z' || !s.is_ascii() {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    // Days since 1970-01-01 (civil-from-days inverse, proleptic Gregorian).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + sec;
    u64::try_from(secs)
        .ok()
        .map(|s| UNIX_EPOCH + Duration::from_secs(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utc_timestamps() {
        let t = |s| parse_utc(s).map(|t| t.duration_since(UNIX_EPOCH).unwrap().as_secs());
        assert_eq!(t("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(t("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(t("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(t("2024-02-29T12:00:00+00:00"), None);
        assert_eq!(t("garbage"), None);
    }

    #[test]
    fn config_errors_do_not_leak_and_require_both_names() {
        let only_id = |n: &str| (n == ENV_APP_ID).then(|| "123".to_string());
        assert_eq!(
            GithubAppCredentials::from_lookup(only_id).unwrap_err(),
            ConfigError::Incomplete
        );
        assert!(
            GithubAppCredentials::from_lookup(|_| None)
                .unwrap()
                .is_none()
        );
        let bad_path = |n: &str| {
            Some(
                if n == ENV_APP_ID {
                    "123"
                } else {
                    "/nonexistent/k.pem"
                }
                .to_string(),
            )
        };
        let e = GithubAppCredentials::from_lookup(bad_path).unwrap_err();
        assert_eq!(e, ConfigError::KeyUnreadable);
        assert!(!e.to_string().contains("nonexistent"));
        assert_eq!(
            GithubAppCredentials::from_pem("12 3", b"x").unwrap_err(),
            ConfigError::InvalidAppId
        );
        assert_eq!(
            GithubAppCredentials::from_pem("123", b"not a key").unwrap_err(),
            ConfigError::KeyInvalid
        );
    }
}
