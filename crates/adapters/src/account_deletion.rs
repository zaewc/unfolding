//! Account deletion (#256). Order matters and every step is idempotent, so a
//! retry after any failure converges:
//!
//! 1. `Block`: mark the user deleting and revoke sessions. From here session
//!    validation fails, so every authenticated route is unauthorized (state
//!    `Blocked`).
//! 2. `Withdraw`: withdraw all consents and record the AI provider deletion request
//!    for calls already sent (#587).
//! 3. `Credentials`: delete the stored GitHub credential.
//! 4. `Jobs`: cancel the user's queued and running jobs and bump their fence, so
//!    a stale worker's heartbeat, complete and fail all report the lease lost
//!    and it must not publish.
//! 5. `Erase`: in one transaction delete the user's jobs and the user row (FK
//!    cascades remove identity, sessions, consent records, credentials) and
//!    write the PII-free tombstone (opaque id and time only). State `Deleted`. Just
//!    before, the provider deletion request is widened to the calls made since step 2;
//!    the user row delete then clears its `user_id` and keeps it.
//!
//! The tombstone and triggers keep the same id from being re-created or given
//! new jobs. `ai_usage` rows are kept for the account budget: deleting the user
//! row clears their `user_id` and `project_id` (FK `ON DELETE SET NULL`), leaving
//! the opaque account id and counters. Errors carry the step only, never ids.

use std::fmt;

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_domain::consent::{ConsentItem, ConsentStore};

use crate::ai_provider_deletion::{self, Trigger};
use crate::{consent_store::PgConsentStore, credential_store};

/// Deletion steps in execution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Block,
    Withdraw,
    Credentials,
    Jobs,
    Erase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepFailed(pub Step);

impl fmt::Display for StepFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "account deletion step {:?} failed", self.0)
    }
}

impl std::error::Error for StepFailed {}

/// Visible deletion state of an account id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountState {
    Active,
    /// Access is blocked; the remaining steps may still be pending.
    Blocked,
    /// The user row is gone and the tombstone exists.
    Deleted,
    Unknown,
}

pub async fn state(pool: &PgPool, user: Uuid) -> Result<AccountState, sqlx::Error> {
    let blocked: Option<bool> =
        sqlx::query_scalar("SELECT deletion_started_at IS NOT NULL FROM users WHERE id = $1")
            .bind(user)
            .fetch_optional(pool)
            .await?;
    if let Some(blocked) = blocked {
        return Ok(if blocked {
            AccountState::Blocked
        } else {
            AccountState::Active
        });
    }
    let tombstone: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM deleted_accounts WHERE id = $1)")
            .bind(user)
            .fetch_one(pool)
            .await?;
    Ok(if tombstone {
        AccountState::Deleted
    } else {
        AccountState::Unknown
    })
}

/// Starts deletion: blocks access immediately. `false` when the user does not exist.
pub async fn begin(pool: &PgPool, user: Uuid) -> Result<bool, StepFailed> {
    block(pool, user).await.map_err(|_| StepFailed(Step::Block))
}

async fn block(pool: &PgPool, user: Uuid) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let found = sqlx::query(
        "UPDATE users SET deletion_started_at = COALESCE(deletion_started_at, now())
         WHERE id = $1",
    )
    .bind(user)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(found)
}

/// Runs the remaining steps up to and including `last`. Safe to call repeatedly.
/// Returns the state afterwards. `last` lets tests stop midway.
pub async fn run_until(pool: &PgPool, user: Uuid, last: Step) -> Result<AccountState, StepFailed> {
    let current = state(pool, user).await.map_err(fail_at(Step::Block))?;
    if current != AccountState::Blocked {
        return Ok(current);
    }
    if Step::Withdraw <= last {
        let store = PgConsentStore::new(pool.clone());
        for item in ConsentItem::ROOTS {
            (store.withdraw(user, item).await).map_err(fail_at(Step::Withdraw))?;
        }
        let mut conn = pool.acquire().await.map_err(fail_at(Step::Withdraw))?;
        ai_provider_deletion::record(&mut conn, user, None, Trigger::AccountDeleted)
            .await
            .map_err(fail_at(Step::Withdraw))?;
    }
    if Step::Credentials <= last {
        credential_store::delete(pool, user)
            .await
            .map_err(fail_at(Step::Credentials))?;
    }
    if Step::Jobs <= last {
        cancel_jobs(pool, user).await.map_err(fail_at(Step::Jobs))?;
    }
    if Step::Erase <= last {
        erase(pool, user).await.map_err(fail_at(Step::Erase))?;
    }
    state(pool, user).await.map_err(fail_at(Step::Erase))
}

fn fail_at<E>(step: Step) -> impl FnOnce(E) -> StepFailed {
    move |_| StepFailed(step)
}

/// Finishes a started deletion (all steps).
pub async fn finish(pool: &PgPool, user: Uuid) -> Result<AccountState, StepFailed> {
    run_until(pool, user, Step::Erase).await
}

async fn cancel_jobs(pool: &PgPool, user: Uuid) -> Result<(), sqlx::Error> {
    // The fence moves for running jobs: the old holder can no longer heartbeat,
    // complete or fail, so it cannot publish.
    sqlx::query(
        "UPDATE jobs SET state = 'cancelled', cancel_requested = true,
             fence = fence + 1, lease_until = NULL, finished_at = now(), updated_at = now()
         WHERE owner_id = $1 AND state IN ('queued', 'running')",
    )
    .bind(user)
    .execute(pool)
    .await
    .map(|_| ())
}

async fn erase(pool: &PgPool, user: Uuid) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM jobs WHERE owner_id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    // Copy the call period again just before ai_usage loses the user link: a call may have
    // started between `Withdraw` and `Jobs` (#587).
    ai_provider_deletion::record(&mut tx, user, None, Trigger::AccountDeleted).await?;
    let removed =
        sqlx::query("DELETE FROM users WHERE id = $1 AND deletion_started_at IS NOT NULL")
            .bind(user)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    if removed == 1 {
        sqlx::query("INSERT INTO deleted_accounts (id) VALUES ($1) ON CONFLICT (id) DO NOTHING")
            .bind(user)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// Completes every started-but-unfinished deletion. Returns `(completed, failed)`.
pub async fn sweep(pool: &PgPool, limit: i64) -> Result<(u64, u64), sqlx::Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE deletion_started_at IS NOT NULL
         ORDER BY deletion_started_at LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let (mut done, mut failed) = (0, 0);
    for id in ids {
        match finish(pool, id).await {
            Ok(AccountState::Deleted) => done += 1,
            _ => failed += 1,
        }
    }
    Ok((done, failed))
}
