//! Periodic cleanup of rows that can never be valid again (#412): expired or revoked
//! sessions, expired or spent GitHub connection states, and analysis snapshots and lesson
//! progress (#434), file summaries and review overrides (#560) of projects blocked for longer than the #101 retention. Runs in worker
//! mode.
//!
//! Each purge is one idempotent `DELETE`, so several replicas running it at once is
//! harmless. A failed run is logged and retried at the next tick. Logs carry the purge
//! name and a row count or a stable code, never state values, session or user IDs.

use std::time::Duration;

use tokio::sync::watch;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::{
    ai::summary_cache, analysis_snapshots, connection_states, learning_paths, review_overrides,
    sessions,
};

/// #101: derived data of a blocked project is deleted within 7 days of the block. The
/// purge interval is at most one day (`config`), so deleting after 6 days keeps the
/// deletion inside 7 days.
pub const BLOCKED_RETENTION: Duration = Duration::from_secs(6 * 24 * 60 * 60);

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
