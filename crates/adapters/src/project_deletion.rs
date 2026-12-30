//! Completes a project deletion (#67): erases everything the project owns, then moves
//! it from `deleting` to the `deleted` tombstone.
//!
//! The tombstone row stays (it frees the repository key and keeps the opaque id), so the
//! `ON DELETE CASCADE` foreign keys never fire for it. This module deletes the project's
//! rows explicitly instead. Everything runs in one transaction per project: the state
//! only becomes `deleted` when a residual check finds nothing left, so "deleted" never
//! hides remaining data. A failure leaves the project in `deleting` and the next sweep
//! retries; every step is idempotent and safe with several workers (`SKIP LOCKED`).
//!
//! `ai_usage` rows stay on purpose: they are account budget usage with an opaque
//! project id and no content (see `docs/development.md`, account deletion). So do
//! `ai_provider_deletion_requests` (#587): they have no project column, are per user and
//! provider account, and are the record that we asked the provider to delete this
//! project's code, so `residual_rows` leaves them out.

use sqlx::{PgConnection, PgPool, types::Uuid};

/// Rows that still belong to `project` in every project-scoped table. Snapshot results
/// and candidates have no project column; they go with their snapshots (FK cascade), so
/// zero snapshots means zero of those too.
pub async fn residual_rows(conn: &mut PgConnection, project: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM jobs WHERE project_id = $1)
              + (SELECT count(*) FROM analysis_snapshots WHERE project_id = $1)
              + (SELECT count(*) FROM analysis_publications WHERE project_id = $1)
              + (SELECT count(*) FROM learning_paths WHERE project_id = $1)
              + (SELECT count(*) FROM lesson_progress WHERE project_id = $1)
              + (SELECT count(*) FROM review_overrides WHERE project_id = $1)
              + (SELECT count(*) FROM file_summaries WHERE project = $1)
              + (SELECT count(*) FROM project_code_transfer_consents WHERE project_id = $1)
              + (SELECT count(*) FROM project_display_names WHERE project_id = $1)",
    )
    .bind(project)
    .fetch_one(conn)
    .await
}

/// Why a project could not be completed. Carries no data.
#[derive(Debug)]
pub enum Failure {
    Database(sqlx::Error),
    /// Rows were still there after the erase; nothing was changed.
    Residual,
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// Erases one `deleting` project and marks it `deleted`. `Ok(false)` when it is not (or
/// no longer) `deleting`, or another worker holds it.
pub async fn complete(pool: &PgPool, project: Uuid) -> Result<bool, Failure> {
    let mut tx = pool.begin().await?;
    let held: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM projects WHERE id = $1 AND connection_state = 'deleting'
         FOR UPDATE SKIP LOCKED",
    )
    .bind(project)
    .fetch_optional(&mut *tx)
    .await?;
    if held.is_none() {
        return Ok(false);
    }
    // Queued jobs vanish; a running one loses its row and can no longer heartbeat or
    // complete (same as account deletion).
    for statement in [
        "DELETE FROM jobs WHERE project_id = $1",
        // Results, publication pointer, candidates and learning paths cascade.
        "DELETE FROM analysis_snapshots WHERE project_id = $1",
        "DELETE FROM lesson_progress WHERE project_id = $1",
        "DELETE FROM review_overrides WHERE project_id = $1",
        "DELETE FROM file_summaries WHERE project = $1",
        "DELETE FROM project_code_transfer_consents WHERE project_id = $1",
        "DELETE FROM project_display_names WHERE project_id = $1",
    ] {
        sqlx::query(statement)
            .bind(project)
            .execute(&mut *tx)
            .await?;
    }
    if residual_rows(&mut tx, project).await? != 0 {
        return Err(Failure::Residual);
    }
    sqlx::query(
        "UPDATE projects SET connection_state = 'deleted', generation = generation + 1,
             updated_at = now() WHERE id = $1",
    )
    .bind(project)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Completes up to `limit` `deleting` projects, oldest first. Returns
/// `(completed, failed)`.
pub async fn sweep(pool: &PgPool, limit: i64) -> Result<(u64, u64), sqlx::Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM projects WHERE connection_state = 'deleting'
         ORDER BY updated_at LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let (mut done, mut failed) = (0, 0);
    for id in ids {
        match complete(pool, id).await {
            Ok(true) => done += 1,
            Ok(false) => {}
            Err(_) => failed += 1,
        }
    }
    Ok((done, failed))
}
