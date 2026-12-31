//! Periodic cleanup of rows that can never be valid again or are past their #101 retention
//! (#412): expired or revoked
//! sessions, expired or spent GitHub connection states, and analysis snapshots and lesson
//! progress (#434), file summaries and review overrides (#560) and display names (#651) of projects blocked for longer than the #101 retention, and AI usage
//! records older than 180 days (#593). Before that last purge it records AI provider deletion
//! requests for calls made after a withdrawal or deletion (#587). Runs in worker mode.
//!
//! Each purge is idempotent, so several replicas running it at once is
//! harmless. A failed run is logged and retried at the next tick. Logs carry the purge
//! name and a row count or a stable code, never state values, session or user IDs.

use std::time::Duration;

use tokio::sync::watch;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::{
    ai::ledger, ai::summary_cache, ai_provider_deletion, analysis_snapshots, connection_states,
    learning_paths, project_names, review_overrides, sessions,
};

/// #101, #588: derived data of a blocked project is deleted within 5 days of the block.
/// Rows blocked for longer than this are removed by the next pass. Passes start at most
/// one interval apart (`config::MAX_PURGE_INTERVAL_SECS`) plus the time a pass takes, so
/// 3.5 days leaves `PASS_BUDGET` for pass duration and drift. This is a target: it holds
/// while a worker runs and its passes succeed (a failed pass retries at the next tick).
pub const BLOCKED_RETENTION: Duration = Duration::from_secs((3 * 24 + 12) * 60 * 60);

/// Time reserved for a pass's own duration and scheduling drift.
pub const PASS_BUDGET: Duration = Duration::from_secs(12 * 60 * 60);

/// #101, #593: AI usage records are kept 180 days (provisional, before legal review).
pub const USAGE_RETENTION: Duration = Duration::from_secs(180 * 24 * 60 * 60);

/// #587: withdrawal or deletion scopes handled per pass; the rest wait for the next tick.
pub const PROVIDER_DELETION_SCOPES: i64 = 500;

/// The deletion target `BLOCKED_RETENTION`, the interval and `PASS_BUDGET` stay inside.
pub const DELETION_TARGET: Duration = Duration::from_secs(5 * 24 * 60 * 60);

/// Runs every purge once, sessions first (their deletion cascades to connection
/// states, so the second call removes the rest). The purges are independent: a failure
/// in one does not skip the others.
pub async fn purge_once(pool: &PgPool) {
    match sessions::purge_dead(pool).await {
        Ok(removed) => tracing::info!(purge = "sessions", removed, "purge_done"),
        Err(_) => tracing::warn!(purge = "sessions", code = "purge_failed", "purge_failed"),
    }
    match connection_states::purge_dead(pool).await {
        Ok(removed) => tracing::info!(purge = "connection_states", removed, "purge_done"),
        Err(_) => tracing::warn!(
            purge = "connection_states",
            code = "purge_failed",
            "purge_failed"
        ),
    }
    match analysis_snapshots::purge_blocked(pool, BLOCKED_RETENTION).await {
        Ok(removed) => tracing::info!(purge = "analysis_snapshots", removed, "purge_done"),
        Err(_) => tracing::warn!(
            purge = "analysis_snapshots",
            code = "purge_failed",
            "purge_failed"
        ),
    }
    // After the snapshots: progress whose publication is already gone is removed too.
    match learning_paths::purge_blocked(pool, BLOCKED_RETENTION).await {
        Ok(removed) => tracing::info!(purge = "learning_paths", removed, "purge_done"),
        Err(_) => tracing::warn!(
            purge = "learning_paths",
            code = "purge_failed",
            "purge_failed"
        ),
    }
    // Source-derived text the snapshot cascade does not reach (#560). Same clock and rule.
    match summary_cache::purge_blocked(pool, BLOCKED_RETENTION).await {
        Ok(removed) => tracing::info!(purge = "file_summaries", removed, "purge_done"),
        Err(_) => tracing::warn!(
            purge = "file_summaries",
            code = "purge_failed",
            "purge_failed"
        ),
    }
    match review_overrides::purge_blocked(pool, BLOCKED_RETENTION).await {
        Ok(removed) => tracing::info!(purge = "review_overrides", removed, "purge_done"),
        Err(_) => tracing::warn!(
            purge = "review_overrides",
            code = "purge_failed",
            "purge_failed"
        ),
    }
    match project_names::purge_blocked(pool, BLOCKED_RETENTION).await {
        Ok(removed) => tracing::info!(purge = "project_names", removed, "purge_done"),
        Err(_) => tracing::warn!(
            purge = "project_names",
            code = "purge_failed",
            "purge_failed"
        ),
    }
    // Before the usage purge: calls that started after a withdrawal or deletion get their
    // provider deletion request while ai_usage still has them (#587).
    match ai_provider_deletion::sweep(pool, PROVIDER_DELETION_SCOPES).await {
        Ok(written) => tracing::info!(purge = "ai_provider_deletion", written, "purge_done"),
        Err(_) => tracing::warn!(
            purge = "ai_provider_deletion",
            code = "purge_failed",
            "purge_failed"
        ),
    }
    match ledger::purge_older_than(pool, USAGE_RETENTION).await {
        Ok(removed) => tracing::info!(purge = "ai_usage", removed, "purge_done"),
        Err(_) => tracing::warn!(purge = "ai_usage", code = "purge_failed", "purge_failed"),
    }
}

/// Purges immediately and then every `interval` until `shutdown` turns true.
pub async fn run(pool: PgPool, interval: Duration, mut shutdown: watch::Receiver<bool>) {
    while !*shutdown.borrow() {
        purge_once(&pool).await;
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = shutdown.changed() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MAX_PURGE_INTERVAL_SECS;

    #[test]
    fn blocked_data_is_deleted_inside_the_five_day_target_at_the_longest_interval() {
        let latest = BLOCKED_RETENTION + Duration::from_secs(MAX_PURGE_INTERVAL_SECS) + PASS_BUDGET;
        assert!(latest <= DELETION_TARGET);
        assert_eq!(DELETION_TARGET, Duration::from_secs(5 * 24 * 60 * 60));
    }
}
