//! Stored display name of a Project: the GitHub `owner/name` (#651, #476 decision).
//!
//! The name comes only from a repository listing the server read from GitHub, never from
//! a client. It is sent only by the overview read (`project_overview`), never logged, and
//! analysis jobs do not use it (#607).

use std::time::Duration;

use sqlx::{PgPool, types::Uuid};

use crate::learning_paths::guarded;

/// Stores `name` when it is new or different. `false` means the guard refused and nothing
/// was written: a Project blocked or changed after the caller's check never gets its name
/// back. The guard's share lock keeps a block from committing in between.
pub async fn store(
    pool: &PgPool,
    owner_id: Uuid,
    project_id: Uuid,
    generation: i64,
    name: &str,
) -> Result<bool, sqlx::Error> {
    let Some(mut tx) = guarded(pool, owner_id, project_id, generation).await? else {
        return Ok(false);
    };
    sqlx::query(
        "INSERT INTO project_display_names AS n (project_id, display_name) VALUES ($1, $2)
         ON CONFLICT (project_id) DO UPDATE
             SET display_name = EXCLUDED.display_name, updated_at = now()
             WHERE n.display_name <> EXCLUDED.display_name",
    )
    .bind(project_id)
    .bind(name)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Deletes names of Projects blocked for longer than `after` (#101, #588). The clock is the
/// table's own `blocked_since`, so it also covers Projects that never published anything.
/// One statement, so several workers may run it at once.
pub async fn purge_blocked(pool: &PgPool, after: Duration) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM project_display_names
         WHERE blocked_since < now() - make_interval(secs => $1)",
    )
    .bind(after.as_secs_f64())
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}
