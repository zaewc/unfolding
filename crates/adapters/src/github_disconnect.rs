//! User-initiated GitHub disconnect (#34). One transaction, so a failure changes
//! nothing and a retry is safe; repeating it on a disconnected user is a no-op:
//!
//! 1. Every Integration of the user becomes `disconnected`; the connect-time
//!    repository IDs are cleared.
//! 2. Every `active` or `suspended` Project of the user becomes `disconnected` with
//!    `generation + 1`; its queued jobs are cancelled and running ones asked to stop
//!    (same rule as `projects::fence_denials`).
//! 3. The stored GitHub credential is deleted.
//! 4. Every session of the user is revoked (done first, for lock order).
//!
//! Nothing at GitHub is revoked here: the service keeps no user OAuth token (the
//! login callback drops it) and an App installation may be shared, so uninstalling
//! it stays with the GitHub account owner. Reconnecting resets the Integration to
//! `pending` (`github_integrations::link_integration`) and needs fresh verification;
//! disconnected Projects are never restored by it. Project data deletion is the
//! #379/#67 handoff. Errors carry no ids.

use sqlx::{PgPool, types::Uuid};

/// Disconnects the user's GitHub link. Returns the number of Projects restricted.
pub async fn disconnect(pool: &PgPool, user_id: Uuid) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Sessions first: a reconnect locks its session row before writing the Integration
    // (`github_integrations::link_integration`), so both paths take locks in this order
    // and a reconnect that lost the race sees the revocation (#386).
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE github_integrations SET status = 'disconnected', accessible_repository_ids = NULL
         WHERE user_id = $1 AND status <> 'disconnected'",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    let restricted: i64 = sqlx::query_scalar(
        // Rows are locked in id order first, like `projects::fence_denials`.
        "WITH locked AS (
           SELECT id FROM projects
           WHERE owner_id = $1 AND connection_state IN ('active', 'suspended')
           ORDER BY id FOR UPDATE),
         hit AS (
           UPDATE projects p SET connection_state = 'disconnected',
               generation = p.generation + 1, updated_at = now()
           FROM locked WHERE p.id = locked.id
           RETURNING p.id),
         stopped AS (
           UPDATE jobs SET
             state = CASE WHEN state = 'queued' THEN 'cancelled' ELSE state END,
             finished_at = CASE WHEN state = 'queued' THEN now() ELSE finished_at END,
             cancel_requested = true, updated_at = now()
           WHERE project_id IN (SELECT id FROM hit) AND state IN ('queued', 'running'))
         SELECT count(*) FROM hit",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM github_credentials WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(restricted as u64)
}
