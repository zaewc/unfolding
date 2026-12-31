//! Selectable repositories for one verified Integration (#284).
//!
//! One GitHub page per call, only within 15 minutes of the last #281 check: `GET /installation/repositories` with an installation
//! token, intersected with the repository IDs the user could access at the #281
//! connect-time check and filtered by #280 denials. Nothing is stored here; no token,
//! repository name or response body is logged. The checks return the repository's display
//! name for the caller to store (#651).
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, types::Uuid};
use unfolding_domain::installation_token::{InstallationTokenProvider, TokenError};
use unfolding_domain::source::{InstallationToken, repository_display_name};

pub const PER_PAGE: usize = 100;
pub const MAX_PAGE: u32 = 10;
/// The user access snapshot is trusted this long after the last #281 re-authorization
/// (no stored user token); after it the user must re-authorize (design value).
pub const ACCESS_FRESH_SECS: f64 = 15.0 * 60.0;
/// Reads of code excerpts or derived data accept a younger snapshot (#498 decision D).
pub const DERIVED_ACCESS_FRESH_SECS: f64 = 5.0 * 60.0;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Not this user's Integration, or no such Integration (indistinguishable).
    NotFound,
    /// The user's own Integration is not usable: not active, suspended, denied, revoked,
    /// or its user access check is older than `ACCESS_FRESH_SECS` (re-authorize).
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
    /// For the display name only (#651); never part of the listing response.
    #[serde(default, skip_serializing)]
    pub owner: Option<Owner>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Owner {
    pub login: Option<String>,
}

impl Repository {
    /// Current `owner/name`, or `None` when GitHub sent no usable owner or name.
    fn display_name(&self) -> Option<String> {
        let owner = self.owner.as_ref()?.login.as_deref()?;
        repository_display_name(owner, &self.name)
    }
}

#[derive(Debug)]
pub struct Page {
    pub repositories: Vec<Repository>,
    /// The next GitHub page to request, if any.
    pub next_page: Option<u32>,
    /// True only on the last page when nothing was cut.
    pub complete: bool,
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
        let access = self
            .authorize(user_id, integration_id, None, ACCESS_FRESH_SECS)
            .await?;
        self.page(&access, page).await
    }

    /// Re-verifies that `repository_id` is selectable right now (same checks as `list`,
    /// scanning at most `MAX_PAGE` pages) and that `branch` exists on it. Anything not
    /// proven selectable is `NotFound`; the branch name never reaches a log. Returns the
    /// repository's current display name, if usable.
    pub async fn verify_selection(
        &self,
        user_id: Uuid,
        integration_id: Uuid,
        repository_id: i64,
        branch: &str,
    ) -> Result<Option<String>, Error> {
        if !valid_branch(branch) {
            return Err(Error::NotFound);
        }
        let access = self
            .authorize(
                user_id,
                integration_id,
                Some(repository_id),
                ACCESS_FRESH_SECS,
            )
            .await?;
        let name = self.find_repository(&access, repository_id).await?;
        self.branch(&access, repository_id, branch).await?;
        Ok(name)
    }

    /// The commit `branch` points at right now (#608), with the stored checks of
    /// `verify_repository`. Read by the server so a client never chooses the commit.
    pub async fn branch_head(
        &self,
        user_id: Uuid,
        integration_id: Uuid,
        repository_id: i64,
        branch: &str,
    ) -> Result<String, Error> {
        if !valid_branch(branch) {
            return Err(Error::NotFound);
        }
        let access = self
            .authorize(
                user_id,
                integration_id,
                Some(repository_id),
                ACCESS_FRESH_SECS,
            )
            .await?;
        self.branch(&access, repository_id, branch)
            .await?
            .commit
            .map(|commit| commit.sha)
            // Snapshots hold 40-digit lowercase object ids only.
            .filter(|sha| {
                sha.len() == 40
                    && sha
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or(Error::ProviderUnavailable)
    }

    /// Re-verifies, without a branch, that `repository_id` is still selectable for this
    /// user's Integration right now (#287 read recheck). Same checks and errors as
    /// `verify_selection`; the user access snapshot must still be within the window.
    pub async fn verify_repository(
        &self,
        user_id: Uuid,
        integration_id: Uuid,
        repository_id: i64,
    ) -> Result<(), Error> {
        self.verify_repository_within(user_id, integration_id, repository_id, ACCESS_FRESH_SECS)
            .await
            .map(drop)
    }

    /// `verify_repository` with a caller-chosen snapshot age limit. Reads of excerpts or
    /// derived data pass `DERIVED_ACCESS_FRESH_SECS` (#498). Returns the repository's current
    /// display name, if usable.
    pub async fn verify_repository_within(
        &self,
        user_id: Uuid,
        integration_id: Uuid,
        repository_id: i64,
        max_age_secs: f64,
    ) -> Result<Option<String>, Error> {
        let access = self
            .authorize(user_id, integration_id, Some(repository_id), max_age_secs)
            .await?;
        self.find_repository(&access, repository_id).await
    }

    async fn find_repository(
        &self,
        access: &Access,
        repository_id: i64,
    ) -> Result<Option<String>, Error> {
        let mut number = 1;
        loop {
            let page = self.page(access, number).await?;
            if let Some(found) = page.repositories.iter().find(|r| r.id == repository_id) {
                return Ok(found.display_name());
            }
            number = page.next_page.ok_or(Error::NotFound)?;
        }
    }

    /// `repository`, when given, must be in the user's access snapshot; that denial is
    /// decided before any provider call so an outage never hides it behind a 503.
    async fn authorize(
        &self,
        user_id: Uuid,
        integration_id: Uuid,
        repository: Option<i64>,
        max_age_secs: f64,
    ) -> Result<Access, Error> {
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
        // Fail closed before any provider call: no snapshot, or one past the window.
        if !usable || access.is_none() || age > max_age_secs {
            return Err(Error::Forbidden);
        }
        let allowed = access.unwrap_or_default();
        if repository.is_some_and(|id| !allowed.contains(&id)) {
            return Err(Error::NotFound);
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
            Err(TokenError::RateLimited) => return Err(Error::RateLimited),
            Err(_) => return Err(Error::ProviderUnavailable),
        };
        Ok(Access {
            installation_id,
            app_id,
            environment,
            allowed,
            token,
        })
    }

    async fn page(&self, access: &Access, page: u32) -> Result<Page, Error> {
        let store = |_| Error::Store;
        let response = self
            .http
            .get(format!(
                "{}/installation/repositories?per_page={PER_PAGE}&page={page}",
                self.api_base
            ))
            .timeout(Duration::from_secs(10))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .bearer_auth(access.token.expose())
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
        .bind(access.app_id)
        .bind(&access.environment)
        .bind(access.installation_id)
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(store)?;
        let allowed = &access.allowed;
        let more = count == PER_PAGE;
        Ok(Page {
            repositories: reply
                .repositories
                .into_iter()
                .filter(|r| allowed.contains(&r.id) && !denied.contains(&r.id))
                .collect(),
            next_page: (more && page < MAX_PAGE).then_some(page + 1),
            complete: !more,
        })
    }

    async fn branch(
        &self,
        access: &Access,
        repository_id: i64,
        branch: &str,
    ) -> Result<Branch, Error> {
        let mut url =
            reqwest::Url::parse(&self.api_base).map_err(|_| Error::ProviderUnavailable)?;
        url.path_segments_mut()
            .map_err(|()| Error::ProviderUnavailable)?
            .extend(["repositories", &repository_id.to_string(), "branches"])
            .extend(branch.split('/'));
        let response = self
            .http
            .get(url)
            .timeout(Duration::from_secs(10))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .bearer_auth(access.token.expose())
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
            404 => return Err(Error::NotFound),
            403 => return Err(Error::Forbidden),
            _ => return Err(Error::ProviderUnavailable),
        }
        let found: Branch = response
            .json()
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        if found.name == branch {
            Ok(found)
        } else {
            Err(Error::NotFound)
        }
    }
}

#[derive(Deserialize)]
struct Branch {
    name: String,
    commit: Option<BranchCommit>,
}

#[derive(Deserialize)]
struct BranchCommit {
    sha: String,
}

struct Access {
    installation_id: i64,
    app_id: i64,
    environment: String,
    /// Repository IDs the user could access at the last #281 check.
    allowed: Vec<i64>,
    token: InstallationToken,
}

/// Selectable branch names: 1 to 255 bytes, no control characters, no empty or dot-only
/// path segment and no surrounding whitespace (design bound; GitHub decides existence).
pub fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 255
        && branch == branch.trim()
        && !branch.chars().any(char::is_control)
        && branch
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}
