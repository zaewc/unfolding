//! GitHub App installation token port (#33).
//!
//! Adapters mint short-lived tokens; callers pass them to `CommitArchiveSource`.
//! Failures carry stable codes and never the token, key or response body.

use std::fmt;
use std::future::Future;
use std::time::SystemTime;

use crate::source::InstallationToken;

/// A minted token and the instant GitHub says it stops working. `Debug` is
/// redacted through `InstallationToken`.
#[derive(Debug)]
pub struct IssuedToken {
    pub token: InstallationToken,
    pub expires_at: SystemTime,
}

/// Why minting failed (stable codes for job state and logs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    /// The App's own credentials were rejected (bad or revoked key, wrong App id).
    AppUnauthorized,
    /// The installation is suspended or the App lacks the permission.
    Forbidden,
    /// The installation does not exist or was uninstalled.
    InstallationNotFound,
    /// GitHub refused the request body (for example an unknown repository id).
    InvalidRequest,
    /// Network failure, 5xx or an unreadable response; retry later.
    Unavailable,
    /// GitHub rate limit (429, or 403 with `retry-after`/`x-ratelimit-remaining: 0`); retry later.
    RateLimited,
}

impl TokenError {
    pub fn code(self) -> &'static str {
        match self {
            Self::AppUnauthorized => "token_app_unauthorized",
            Self::Forbidden => "token_forbidden",
            Self::InstallationNotFound => "token_installation_not_found",
            Self::InvalidRequest => "token_invalid_request",
            Self::Unavailable => "token_provider_unavailable",
            Self::RateLimited => "token_rate_limited",
        }
    }
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for TokenError {}

/// Port: a token for one installation, limited to `repository_ids` when non-empty.
/// Tokens for different installations or repository sets must never be shared.
pub trait InstallationTokenProvider {
    fn installation_token(
        &self,
        installation_id: u64,
        repository_ids: &[u64],
    ) -> impl Future<Output = Result<IssuedToken, TokenError>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable_and_issued_debug_is_redacted() {
        assert_eq!(TokenError::AppUnauthorized.code(), "token_app_unauthorized");
        let t = IssuedToken {
            token: InstallationToken::new("ghs_secret"),
            expires_at: SystemTime::UNIX_EPOCH,
        };
        assert!(!format!("{t:?}").contains("ghs_secret"));
    }
}
