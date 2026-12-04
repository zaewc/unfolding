//! Selectable repositories for one verified Integration (#284).
//!
//! One GitHub page per call: `GET /installation/repositories` with an installation
//! token, intersected with the repository IDs the user could access at the #281
//! connect-time check and filtered by #280 denials. Nothing is stored; no token,
//! repository name or response body is logged.
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, types::Uuid};
use unfolding_domain::installation_token::{InstallationTokenProvider, TokenError};

pub const PER_PAGE: usize = 100;
pub const MAX_PAGE: u32 = 10;
/// ponytail: fixed 24h age; the snapshot only refreshes on reconnect (no stored user token).
const STALE_AFTER_SECS: f64 = 24.0 * 3600.0;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Not this user's Integration, or no such Integration (indistinguishable).
    NotFound,
    /// The user's own Integration is not usable: not active, suspended, denied or revoked.
    Forbidden,
    RateLimited,
    ProviderUnavailable,
    Store,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Repository {
    pub id: i64,
    pub name: String,
    pub private: bool,
    pub default_branch: String,
}

#[derive(Debug)]
pub struct Page {
    pub repositories: Vec<Repository>,
    /// The next GitHub page to request, if any.
    pub next_page: Option<u32>,
    /// True only on the last page when nothing was cut and the snapshot is fresh.
    pub complete: bool,
    /// The connect-time access snapshot is older than 24 hours or missing;
    /// private repositories are then withheld until the user re-verifies.
    pub stale: bool,
}

#[derive(Deserialize)]
struct Repositories {
    repositories: Vec<Repository>,
}

/// Injectable token provider (share the cached `GithubAppTokenProvider`) and HTTP base.
pub struct Lister<P> {
    pub pool: PgPool,
    pub tokens: P,
    pub http: Client,
    pub api_base: String,
}

impl<P: InstallationTokenProvider + Sync> Lister<P> {
    pub async fn list(
        &self,
        user_id: Uuid,
        integration_id: Uuid,
        page: u32,
    ) -> Result<Page, Error> {
        let store = |_| Error::Store;
        // (usable, installation id, app id, environment, access snapshot, snapshot age in seconds)
        type Row = (bool, i64, i64, String, Option<Vec<i64>>, f64);
        let (usable, installation_id, app_id, environment, access, age): Row = sqlx::query_as(
            "SELECT g.status = 'active' AND g.verified_at IS NOT NULL
                    AND i.status = 'active' AND i.verified_at IS NOT NULL
                    AND i.contents_read AND i.metadata_read
                    AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
                      WHERE d.app_id = i.app_id AND d.environment = i.environment
                        AND d.installation_id = i.installation_id AND d.repository_id = 0),
                    i.installation_id, i.app_id, i.environment, g.accessible_repository_ids,
                    COALESCE(EXTRACT(EPOCH FROM now() - g.verified_at)::float8, 0)
             FROM github_integrations g JOIN github_installations i ON i.id = g.installation_id
             WHERE g.id = $1 AND g.user_id = $2",
        )
        .bind(integration_id)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(store)?
        .ok_or(Error::NotFound)?;
        if !usable {
            return Err(Error::Forbidden);
        }
        let token = match self
            .tokens
            .installation_token(installation_id.unsigned_abs(), &[])
            .await
        {
            Ok(issued) => issued.token,
            Err(
                TokenError::Forbidden
                | TokenError::InstallationNotFound
                | TokenError::InvalidRequest,
            ) => return Err(Error::Forbidden),
            Err(_) => return Err(Error::ProviderUnavailable),
        };
        let response = self
            .http
            .get(format!(
                "{}/installation/repositories?per_page={PER_PAGE}&page={page}",
                self.api_base
            ))
            .timeout(Duration::from_secs(10))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .bearer_auth(token.expose())
            .send()
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        let limited = response.headers().contains_key("retry-after")
            || response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0");
        match response.status().as_u16() {
            200 => {}
            403 if limited => return Err(Error::RateLimited),
            429 => return Err(Error::RateLimited),
            403 | 404 => return Err(Error::Forbidden),
            _ => return Err(Error::ProviderUnavailable),
        }
        let reply: Repositories = response
            .json()
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        let count = reply.repositories.len();
        if count > PER_PAGE
            || reply
                .repositories
                .iter()
                .any(|r| r.id <= 0 || r.default_branch.is_empty())
        {
            return Err(Error::ProviderUnavailable);
        }
        let ids: Vec<i64> = reply.repositories.iter().map(|r| r.id).collect();
        let denied: Vec<i64> = sqlx::query_scalar(
            "SELECT repository_id FROM github_installation_denials
             WHERE app_id = $1 AND environment = $2 AND installation_id = $3
               AND repository_id = ANY($4)",
        )
        .bind(app_id)
        .bind(&environment)
        .bind(installation_id)
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(store)?;
        let allowed = access.as_deref().unwrap_or_default();
        let more = count == PER_PAGE;
        // An old snapshot may no longer match the user's access: withhold private names.
        let stale = access.is_none() || age > STALE_AFTER_SECS;
        Ok(Page {
            repositories: reply
                .repositories
                .into_iter()
                .filter(|r| allowed.contains(&r.id) && !denied.contains(&r.id))
                .filter(|r| !(stale && r.private))
                .collect(),
            next_page: (more && page < MAX_PAGE).then_some(page + 1),
            complete: !more && !stale,
            stale,
        })
    }
}
