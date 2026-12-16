//! Trusted internal persistence; the HTTP caller is the #282 reauthorize callback.
use std::time::SystemTime;

use sqlx::{PgPool, types::Uuid};
use unfolding_domain::github_integration::Installation;

/// Inserts an unverified observation; duplicate scoped external IDs are errors.
pub async fn record_installation(
    pool: &PgPool,
    record: &Installation,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO github_installations
         (app_id, environment, installation_id, account_id, account_type,
          repository_selection, contents_read, metadata_read)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
    )
    .bind(record.app_id)
    .bind(record.environment.as_str())
    .bind(record.installation_id)
    .bind(record.account_id)
    .bind(record.account_type.as_str())
    .bind(record.repository_selection.as_str())
    .bind(record.contents_read)
    .bind(record.metadata_read)
    .fetch_one(pool)
    .await
}

pub struct UserIntegration {
    pub user_id: Uuid,
    pub installation_id: Uuid,
    pub github_user_id: i64,
}

/// Records a pending link, never service membership or current GitHub access.
pub async fn record_integration(
    pool: &PgPool,
    link: &UserIntegration,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id)
         VALUES ($1,$2,$3) RETURNING id",
    )
    .bind(link.user_id)
    .bind(link.installation_id)
    .bind(link.github_user_id)
    .fetch_one(pool)
    .await
}

/// Only call after independently verifying the installation and its permissions.
pub async fn verify_installation(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE github_installations SET status = 'active', verified_at = now()
         WHERE id = $1 AND status = 'pending' AND contents_read AND metadata_read
           AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
             WHERE d.app_id = github_installations.app_id AND d.environment = github_installations.environment
               AND d.installation_id = github_installations.installation_id)",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Locks the authorizing session row `FOR SHARE` in `tx` and says whether it is still
/// live (#386). `github_disconnect::disconnect` revokes sessions first, so a reconnect
/// either holds this lock and commits before the disconnect, or sees the revocation.
async fn live_session(
    tx: &mut sqlx::PgConnection,
    session_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let live: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM sessions WHERE id = $1 AND user_id = $2
           AND revoked_at IS NULL AND expires_at > now() FOR SHARE",
    )
    .bind(session_id)
    .bind(user_id)
    .fetch_optional(tx)
    .await?;
    Ok(live.is_some())
}

/// Only call after verifying this user's current access, never from a webhook.
/// `session_id` is the session that authorized the flow; a revoked or expired
/// session writes nothing (#386).
pub async fn verify_integration(
    pool: &PgPool,
    session_id: Uuid,
    user_id: Uuid,
    id: Uuid,
    authorization_expires_at: SystemTime,
    accessible_repository_ids: &[i64],
) -> Result<bool, sqlx::Error> {
    // Cutoff is checked by the write itself with clock_timestamp() (read after any row-lock
    // wait, unlike transaction-stable now()), so activation never persists after expiry.
    let cutoff = authorization_expires_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let mut tx = pool.begin().await?;
    if !live_session(&mut tx, session_id, user_id).await? {
        return Ok(false);
    }
    let done = sqlx::query(
        "UPDATE github_integrations SET status = 'active', verified_at = now(),
           accessible_repository_ids = $4
         WHERE id = $1 AND user_id = $2 AND status IN ('pending', 'active')
           AND to_timestamp($3) > clock_timestamp()
           AND EXISTS (SELECT 1 FROM github_installations i
                       WHERE i.id = github_integrations.installation_id
                         AND i.status IN ('pending', 'active')
                         AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
                           WHERE d.app_id = i.app_id AND d.environment = i.environment
                             AND d.installation_id = i.installation_id
                             AND (github_integrations.status = 'pending'
                                  OR d.repository_id = 0)))",
    )
    .bind(id)
    .bind(user_id)
    .bind(cutoff)
    .bind(accessible_repository_ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(done.rows_affected() == 1)
}

/// Verified installation reference, NOT authorization: callers must still check
/// current GitHub repository access and ProjectMember at every use (#281/#285).
pub async fn verified_installation(
    pool: &PgPool,
    user_id: Uuid,
    integration_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT i.id FROM github_integrations g
         JOIN github_installations i ON i.id = g.installation_id
         WHERE g.id = $1 AND g.user_id = $2
           AND g.status = 'active' AND g.verified_at IS NOT NULL
           AND i.status = 'active' AND i.verified_at IS NOT NULL
           AND i.contents_read AND i.metadata_read
           AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
             WHERE d.app_id = i.app_id AND d.environment = i.environment
               AND d.installation_id = i.installation_id)",
    )
    .bind(integration_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

/// Creates the installation row from the newest HMAC-verified webhook observation
/// (#280) and activates it when permissions allow and no denial exists. An existing
/// row takes the newest read flags unless that would reduce an active row (#287);
/// status is never lowered here. `None`: no webhook has arrived yet (callback first).
pub async fn installation_from_webhook(
    pool: &PgPool,
    scope: (i64, &str),
    installation_id: i64,
) -> Result<Option<Uuid>, sqlx::Error> {
    // The newest-observation read and the upsert must not interleave with another callback
    // for the same installation, or an older observation could overwrite a newer one.
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "github_installation:{}:{}:{installation_id}",
            scope.0, scope.1
        ))
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO github_installations
         (app_id, environment, installation_id, account_id, account_type,
          repository_selection, contents_read, metadata_read)
         SELECT e.app_id, e.environment, e.installation_id,
                (e.observation->>'account_id')::bigint, e.observation->>'account_type',
                e.observation->>'repository_selection',
                (e.observation->>'contents_read')::boolean,
                (e.observation->>'metadata_read')::boolean
         FROM github_installation_events e
         JOIN development_events d ON d.provider = e.provider AND d.delivery_id = e.delivery_id
         WHERE e.app_id = $1 AND e.environment = $2 AND e.installation_id = $3
         ORDER BY d.received_at DESC, e.delivery_id DESC LIMIT 1
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE
           SET contents_read = EXCLUDED.contents_read, metadata_read = EXCLUDED.metadata_read
           -- A later grant can activate; a reduction on an active row is left to #287.
           WHERE github_installations.status <> 'active'
              OR (EXCLUDED.contents_read AND EXCLUDED.metadata_read)",
    )
    .bind(scope.0)
    .bind(scope.1)
    .bind(installation_id)
    .execute(&mut *tx)
    .await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM github_installations
         WHERE app_id = $1 AND environment = $2 AND installation_id = $3",
    )
    .bind(scope.0)
    .bind(scope.1)
    .bind(installation_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Some(id) = id {
        verify_installation(pool, id).await?;
    }
    Ok(id)
}

/// The user's link to an installation, created pending with the login GitHub ID
/// or reused as it is; a link the user disconnected (#34) goes back to pending and
/// must be verified again. Returns (id, status); `None` without a GitHub identity or
/// when `session_id` is no longer live (#386).
pub async fn link_integration(
    pool: &PgPool,
    session_id: Uuid,
    user_id: Uuid,
    installation_id: Uuid,
) -> Result<Option<(Uuid, String)>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if !live_session(&mut tx, session_id, user_id).await? {
        return Ok(None);
    }
    let linked = sqlx::query_as(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id)
         SELECT user_id, $2, github_user_id FROM github_identities WHERE user_id = $1
         ON CONFLICT (user_id, installation_id)
           DO UPDATE SET github_user_id = github_integrations.github_user_id,
             status = CASE WHEN github_integrations.status = 'disconnected'
                           THEN 'pending' ELSE github_integrations.status END,
             verified_at = CASE WHEN github_integrations.status = 'disconnected'
                                THEN NULL ELSE github_integrations.verified_at END
         RETURNING id, status",
    )
    .bind(user_id)
    .bind(installation_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(linked)
}

/// One of the user's Integrations as a list screen needs it. The installation id stays inside.
#[derive(Debug, sqlx::FromRow)]
pub struct IntegrationSummary {
    pub id: Uuid,
    pub status: String,
    pub installation_status: String,
    pub account_type: String,
    pub repository_selection: String,
}

/// The user's own Integrations except disconnected ones, newest first. Local data only: nothing
/// asks GitHub, so `active` here is the stored state; repository access is checked when used.
pub async fn list_integrations(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<IntegrationSummary>, sqlx::Error> {
    sqlx::query_as(
        "SELECT g.id, g.status, i.status AS installation_status, i.account_type, i.repository_selection
         FROM github_integrations g
         JOIN github_installations i ON i.id = g.installation_id
         WHERE g.user_id = $1 AND g.status <> 'disconnected'
         ORDER BY g.created_at DESC, g.id
         LIMIT 20",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}
