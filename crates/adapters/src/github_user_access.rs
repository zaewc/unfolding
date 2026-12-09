//! Connect-time verification for the #282 reauthorize callback; never stores tokens.
use std::time::{Duration, SystemTime};

use reqwest::Client;
use serde::{Deserialize, de::DeserializeOwned};
use sqlx::{PgPool, types::Uuid};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidRequest,
    Unauthorized,
    Forbidden,
    ProviderUnavailable,
    Store,
}

/// Created by the secure re-authorization callback, not browser input. No Debug.
pub struct Authorization {
    token: String,
    expires_at: SystemTime,
}

impl Authorization {
    pub fn new(token: String, provider_expiry: SystemTime) -> Self {
        Self {
            token,
            expires_at: provider_expiry.min(SystemTime::now() + Duration::from_secs(300)),
        }
    }
}

#[derive(Debug)]
pub struct VerifiedAccess {
    pub repository_ids: Vec<i64>,
    pub verified_at: SystemTime,
}

#[derive(Deserialize)]
struct Identity {
    id: i64,
}

#[derive(Deserialize)]
struct Installation {
    id: i64,
    app_id: i64,
    // deserialize_with makes a missing field an error (fail closed); explicit null = not suspended.
    #[serde(deserialize_with = "Option::deserialize")]
    suspended_at: Option<String>,
}

#[derive(Deserialize)]
struct Installations {
    installations: Vec<Installation>,
}

#[derive(Deserialize)]
struct Repositories {
    repositories: Vec<Identity>,
}

/// Injectable HTTP client/base, following github_oauth; callers use http_client().
pub struct Verifier {
    http: Client,
    api_base: String,
}

impl Verifier {
    pub fn new(http: Client, api_base: String) -> Self {
        Self { http, api_base }
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, auth: &Authorization) -> Result<T, Error> {
        let remaining = auth
            .expires_at
            .duration_since(SystemTime::now())
            .map_err(|_| Error::Unauthorized)?;
        if remaining.is_zero() || auth.token.is_empty() {
            return Err(Error::Unauthorized);
        }
        let response = self
            .http
            .get(format!("{}{path}", self.api_base))
            .timeout(remaining.min(Duration::from_secs(10)))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .bearer_auth(&auth.token)
            .send()
            .await
            .map_err(|_| Error::ProviderUnavailable)?;
        match response.status().as_u16() {
            200 => response
                .json()
                .await
                .map_err(|_| Error::ProviderUnavailable),
            401 => Err(Error::Unauthorized),
            403 if response.headers().contains_key("retry-after")
                || response
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|v| v == "0") =>
            {
                Err(Error::ProviderUnavailable)
            }
            403 | 404 => Err(Error::Forbidden),
            _ => Err(Error::ProviderUnavailable),
        }
    }

    /// Service identity and external IDs come from the store, never a request body.
    /// Consumes the short-lived token; no credentials, repository names or payloads persist.
    /// `session_id` is the session that authorized the flow; once it is revoked nothing is
    /// written and the result is `Forbidden` (#386).
    pub async fn verify(
        &self,
        pool: &PgPool,
        session_id: Uuid,
        link: (Uuid, Uuid),
        auth: Authorization,
    ) -> Result<VerifiedAccess, Error> {
        let (user_id, integration_id) = link;
        if user_id.is_nil() || integration_id.is_nil() {
            return Err(Error::InvalidRequest);
        }
        let (github_id, installation_id, app_id): (i64, i64, i64) = sqlx::query_as(
            "SELECT g.github_user_id, i.installation_id, i.app_id
             FROM github_integrations g JOIN github_installations i ON i.id = g.installation_id
             JOIN github_identities u ON u.user_id = g.user_id AND u.github_user_id = g.github_user_id
             WHERE g.id = $1 AND g.user_id = $2 AND g.status IN ('pending', 'active')
               AND i.status = 'active' AND i.contents_read AND i.metadata_read
               AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
                 WHERE d.app_id = i.app_id AND d.environment = i.environment
                   AND d.installation_id = i.installation_id
                   -- Pending: any denial blocks. Active refresh: only a whole-installation
                   -- denial; listings still drop denied repositories (#284).
                   AND (g.status = 'pending' OR d.repository_id = 0))",
        ).bind(integration_id).bind(user_id).fetch_optional(pool).await
            .map_err(|_| Error::Store)?.ok_or(Error::Forbidden)?;
        let who: Identity = self.get("/user", &auth).await?;
        if who.id != github_id {
            return Err(Error::Forbidden);
        }
        let mut found = false;
        for page in 1..=10 {
            let reply: Installations = self
                .get(
                    &format!("/user/installations?per_page=100&page={page}"),
                    &auth,
                )
                .await?;
            if reply.installations.len() > 100 {
                return Err(Error::ProviderUnavailable);
            }
            found |= reply
                .installations
                .iter()
                .any(|i| i.id == installation_id && i.app_id == app_id && i.suspended_at.is_none());
            if reply.installations.len() < 100 {
                break;
            }
            if page == 10 {
                return Err(Error::ProviderUnavailable);
            }
        }
        if !found {
            return Err(Error::Forbidden);
        }
        let mut repository_ids = Vec::new();
        for page in 1..=10 {
            let reply: Repositories = self.get(
                &format!("/user/installations/{installation_id}/repositories?per_page=100&page={page}"), &auth,
            ).await?;
            let count = reply.repositories.len();
            if count > 100 || reply.repositories.iter().any(|r| r.id <= 0) {
                return Err(Error::ProviderUnavailable);
            }
            repository_ids.extend(reply.repositories.into_iter().map(|r| r.id));
            if count < 100 {
                break;
            }
            if page == 10 {
                return Err(Error::ProviderUnavailable);
            }
        }
        repository_ids.sort_unstable();
        repository_ids.dedup();
        if SystemTime::now() >= auth.expires_at {
            return Err(Error::Unauthorized);
        }
        if !super::github_integrations::verify_integration(
            pool,
            session_id,
            user_id,
            integration_id,
            auth.expires_at,
            &repository_ids,
        )
        .await
        .map_err(|_| Error::Store)?
        {
            // Not distinguishable here: lost authorization race or link no longer pending.
            return Err(Error::Forbidden);
        }
        Ok(VerifiedAccess {
            repository_ids,
            verified_at: SystemTime::now(),
        })
    }
}
