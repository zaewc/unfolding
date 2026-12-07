//! Live reconciliation for queued installation webhook jobs (#280 part B).
//!
//! Webhook bodies can arrive late, twice or out of order, so the job asks GitHub
//! for the current state before converging `github_installation_denials`.
//! Restrictive denials are written at intake and may be added here at any time.
//! Clearing only happens under a per-installation lock, with the job fence still
//! held, and when no installation event committed after the live check began:
//! an older live snapshot never undoes a newer denial. Codes only; no token,
//! payload or repository name is stored or logged.
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use unfolding_domain::installation_token::{InstallationTokenProvider, TokenError};

use crate::jobs::Claimed;

pub const JOB_KIND: &str = "development_event.process";

/// Installation deliveries recorded so far; the argument is the installation id placeholder.
macro_rules! events {
    ($id:literal) => {
        concat!(
            "(SELECT count(*) FROM development_events WHERE installation_id = ",
            $id,
            " AND event_type IN ('installation', 'installation_repositories'))"
        )
    };
}

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub retryable: bool,
}

fn fail(code: &'static str, retryable: bool) -> Failure {
    Failure { code, retryable }
}

fn store(_: sqlx::Error) -> Failure {
    fail("reconcile_store_failed", true)
}

enum Live {
    Denied,
    Active(Vec<i64>),
}

#[derive(Deserialize)]
struct Repository {
    id: i64,
}

#[derive(Deserialize)]
struct Repositories {
    repositories: Vec<Repository>,
}

/// Injectable token provider and HTTP client/base (use `github_oauth::http_client`).
pub struct Reconciler<P> {
    pub pool: PgPool,
    pub tokens: P,
    pub http: Client,
    pub api_base: String,
    /// The configured App and environment; other scopes are never touched.
    pub scope: (i64, &'static str),
}

impl<P: InstallationTokenProvider + Sync> Reconciler<P> {
    async fn live(&self, installation_id: i64) -> Result<Live, Failure> {
        // The token request asks for Contents and Metadata read, so a suspended,
        // uninstalled or under-permissioned installation fails here.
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
            ) => return Ok(Live::Denied),
            Err(error) => return Err(fail(error.code(), true)),
        };
        let unavailable = || fail("reconcile_provider_unavailable", true);
        let mut ids = Vec::new();
        for page in 1..=10 {
            let response = self
                .http
                .get(format!(
                    "{}/installation/repositories?per_page=100&page={page}",
                    self.api_base
                ))
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .bearer_auth(token.expose())
                .send()
                .await
                .map_err(|_| unavailable())?;
            let status = response.status().as_u16();
            let limited = response.headers().contains_key("retry-after")
                || response
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|v| v == "0");
            match status {
                200 => {}
                // A cached token GitHub already revoked also lands here; retrying never
                // grants access. Provider cache eviction is a follow-up if it matters.
                401 => return Err(fail("reconcile_token_rejected", true)),
                403 if limited => return Err(unavailable()),
                403 | 404 => return Ok(Live::Denied),
                _ => return Err(unavailable()),
            }
            let reply: Repositories = response.json().await.map_err(|_| unavailable())?;
            let count = reply.repositories.len();
            if count > 100 || reply.repositories.iter().any(|r| r.id <= 0) {
                return Err(unavailable());
            }
            ids.extend(reply.repositories.iter().map(|r| r.id));
            if count < 100 {
                return Ok(Live::Active(ids));
            }
        }
        Err(fail("reconcile_repository_limit", false))
    }

    /// Runs one claimed job. A stale fence or cancellation publishes nothing.
    pub async fn run(&self, job: &Claimed) -> Result<(), Failure> {
        let delivery = job
            .payload
            .get("delivery_id")
            .and_then(Value::as_str)
            .ok_or(fail("bad_payload", false))?;
        let (app_id, environment, installation_id): (i64, String, i64) = sqlx::query_as(
            "SELECT app_id, environment, installation_id FROM github_installation_events
             WHERE delivery_id = $1",
        )
        .bind(delivery)
        .fetch_optional(&self.pool)
        .await
        .map_err(store)?
        .ok_or(fail("installation_event_missing", false))?;
        if (app_id, environment.as_str()) != self.scope {
            return Err(fail("installation_scope_mismatch", false));
        }
        // Serializes fetch + publish per installation, so a later holder always
        // fetched later. Intake does not take this lock.
        let mut tx = self.pool.begin().await.map_err(store)?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended($1 || ':' || $2 || ':' || $3, 0))",
        )
        .bind(app_id.to_string())
        .bind(&environment)
        .bind(installation_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(store)?;
        // development_events rows are never deleted, so this count only grows.
        let seen: i64 = sqlx::query_scalar(concat!("SELECT ", events!("$1")))
            .bind(installation_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(store)?;
        let live = self.live(installation_id).await?;
        let held: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM jobs WHERE id = $1 AND fence = $2 AND state = 'running'
               AND NOT cancel_requested FOR UPDATE",
        )
        .bind(job.id)
        .bind(job.fence)
        .fetch_optional(&mut *tx)
        .await
        .map_err(store)?;
        if held.is_none() {
            return Ok(()); // the worker's `complete` fails on the stale fence
        }
        let scope = |sql: &'static str| {
            sqlx::query(sql)
                .bind(app_id)
                .bind(environment.clone())
                .bind(installation_id)
        };
        match live {
            Live::Denied => {
                scope(
                    "INSERT INTO github_installation_denials
                     (app_id, environment, installation_id, repository_id)
                     VALUES ($1, $2, $3, 0) ON CONFLICT DO NOTHING",
                )
                .execute(&mut *tx)
                .await
                .map_err(store)?;
                crate::projects::fence_denials(
                    &mut tx,
                    (app_id, &environment),
                    installation_id,
                    &[0],
                )
                .await
                .map_err(store)?;
            }
            Live::Active(ids) => {
                // One statement, one snapshot: an event committed after `seen` was
                // counted (and its denials) blocks the clear; its job re-checks later.
                scope(concat!(
                    "DELETE FROM github_installation_denials
                     WHERE app_id = $1 AND environment = $2 AND installation_id = $3
                       AND (repository_id = 0 OR repository_id = ANY($4)) AND ",
                    events!("$3"),
                    " = $5"
                ))
                .bind(ids)
                .bind(seen)
                .execute(&mut *tx)
                .await
                .map_err(store)?;
            }
        }
        tx.commit().await.map_err(store)
    }
}
