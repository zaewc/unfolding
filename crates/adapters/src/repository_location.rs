//! Repository coordinates and a short-lived token for one Project's analysis job (#607).
//!
//! A Project stores only the repository id, so the current `owner/name` is read from
//! GitHub on every run; a stored display name may be outdated. Stored state is checked
//! before any provider call, so an outage never hides a denial. The token covers this
//! one repository, and neither it nor the name is stored or logged.
//!
//! The user access snapshot must hold the repository but has no age limit here: a job may
//! wait in the queue longer than the request windows (#498). The caller that enqueues the
//! job checks freshness, and the installation's live access is checked below.

use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use sqlx::{PgPool, types::Uuid};
use unfolding_domain::installation_token::{InstallationTokenProvider, TokenError};
use unfolding_domain::source::{CommitRef, InstallationToken};

use crate::github_repositories::{MAX_PAGE, PER_PAGE};
use crate::projects::{self, SourceRepository};

/// Carries no repository name, token or response body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocateError {
    /// The Project is not active, access is denied, or the installation lost the repository.
    Denied,
    RateLimited,
    Unavailable,
    Store,
}

pub struct RepositoryLocator<P> {
    pub pool: PgPool,
    pub tokens: P,
    pub http: Client,
    pub api_base: String,
}

#[derive(Deserialize)]
struct Reply {
    repositories: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    id: i64,
    name: String,
    owner: Owner,
}

#[derive(Deserialize)]
struct Owner {
    login: String,
}

impl<P: InstallationTokenProvider + Sync> RepositoryLocator<P> {
    pub async fn locate(
        &self,
        project_id: Uuid,
        sha: &str,
    ) -> Result<(CommitRef, InstallationToken), LocateError> {
        let source = self.stored(project_id).await?;
        let id = |value: i64| u64::try_from(value).map_err(|_| LocateError::Store);
        let token = self
            .tokens
            .installation_token(id(source.installation_id)?, &[id(source.repository_id)?])
            .await
            .map_err(|e| match e {
                // GitHub rejects a repository id the installation no longer has.
                TokenError::Forbidden
                | TokenError::InstallationNotFound
                | TokenError::InvalidRequest => LocateError::Denied,
                TokenError::RateLimited => LocateError::RateLimited,
                // A rejected App key is a deployment fault; retries leave time to fix it.
                TokenError::AppUnauthorized | TokenError::Unavailable => LocateError::Unavailable,
            })?
            .token;
        let found = self.find(&token, source.repository_id).await?;
        // Access may have been blocked during the calls above; the token must not go out then.
        if self.stored(project_id).await? != source {
            return Err(LocateError::Denied);
        }
        // Names are untrusted input: only validated ones reach a URL path.
        let commit =
            CommitRef::new(&found.owner.login, &found.name, sha).ok_or(LocateError::Unavailable)?;
        Ok((commit, token))
    }
    async fn stored(&self, project_id: Uuid) -> Result<SourceRepository, LocateError> {
        projects::source_repository(&self.pool, project_id)
            .await
            .map_err(|_| LocateError::Store)?
            .ok_or(LocateError::Denied)
    }

    /// GitHub does not document that this listing follows the token's repository limit, so
    /// it is paged like `Lister` instead of trusting one page.
    async fn find(
        &self,
        token: &InstallationToken,
        repository_id: i64,
    ) -> Result<Found, LocateError> {
        for page in 1..=MAX_PAGE {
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
                .map_err(|_| LocateError::Unavailable)?;
            let limited = response.headers().contains_key("retry-after")
                || response
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|v| v == "0");
            match response.status().as_u16() {
                200 => {}
                429 => return Err(LocateError::RateLimited),
                403 if limited => return Err(LocateError::RateLimited),
                403 | 404 => return Err(LocateError::Denied),
                _ => return Err(LocateError::Unavailable),
            }
            let reply: Reply = response
                .json()
                .await
                .map_err(|_| LocateError::Unavailable)?;
            let last = reply.repositories.len() < PER_PAGE;
            if let Some(found) = reply
                .repositories
                .into_iter()
                .find(|r| r.id == repository_id)
            {
                return Ok(found);
            }
            if last {
                break;
            }
        }
        Err(LocateError::Denied)
    }
}
