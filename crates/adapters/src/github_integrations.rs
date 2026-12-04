//! Installation metadata and user links derived from trusted webhook observations
//! and connect-time GitHub access verification.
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

pub enum ObservedInstallation {
    Missing,
    Ineligible,
    Ready(Uuid),
}

/// Materializes the latest trusted webhook observation for a scoped installation.
/// A transaction-scoped lock serializes the read and projection for this external ID.
pub async fn record_observed_installation(
    pool: &PgPool,
    scope: (i64, &str),
    installation_id: i64,
) -> Result<ObservedInstallation, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("{}:{}:{installation_id}", scope.0, scope.1))
        .execute(&mut *tx)
        .await?;
    let observation: Option<(i64, String, String, bool, bool)> = sqlx::query_as(
        "SELECT (e.observation->>'account_id')::bigint,
                e.observation->>'account_type',
                e.observation->>'repository_selection',
                (e.observation->>'contents_read')::boolean,
                (e.observation->>'metadata_read')::boolean
         FROM github_installation_events e
         JOIN development_events d
           ON d.provider = e.provider AND d.delivery_id = e.delivery_id
         WHERE e.app_id = $1 AND e.environment = $2 AND e.installation_id = $3
         ORDER BY d.received_at DESC, d.delivery_id DESC
         LIMIT 1",
    )
    .bind(scope.0)
    .bind(scope.1)
    .bind(installation_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((account_id, account_type, repository_selection, contents_read, metadata_read)) =
        observation
    else {
        tx.commit().await?;
        return Ok(ObservedInstallation::Missing);
    };
    let denied: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM github_installation_denials
         WHERE app_id = $1 AND environment = $2 AND installation_id = $3)",
    )
    .bind(scope.0)
    .bind(scope.1)
    .bind(installation_id)
    .fetch_one(&mut *tx)
    .await?;
    if denied {
        tx.commit().await?;
        return Ok(ObservedInstallation::Ineligible);
    }
    if account_id <= 0 {
        tx.commit().await?;
        return Ok(ObservedInstallation::Ineligible);
    }
    let (Some(account_type), Some(repository_selection)) = (
        matches!(account_type.as_str(), "User" | "Organization").then_some(account_type),
        matches!(repository_selection.as_str(), "all" | "selected").then_some(repository_selection),
    ) else {
        tx.commit().await?;
        return Ok(ObservedInstallation::Ineligible);
    };
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO github_installations
         (app_id, environment, installation_id, account_id, account_type,
          repository_selection, contents_read, metadata_read)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE SET
           account_id = EXCLUDED.account_id,
           account_type = EXCLUDED.account_type,
           repository_selection = EXCLUDED.repository_selection,
           contents_read = EXCLUDED.contents_read,
           metadata_read = EXCLUDED.metadata_read,
           status = CASE WHEN ROW(
             github_installations.account_id, github_installations.account_type,
             github_installations.repository_selection, github_installations.contents_read,
             github_installations.metadata_read
           ) IS DISTINCT FROM ROW(
             EXCLUDED.account_id, EXCLUDED.account_type, EXCLUDED.repository_selection,
             EXCLUDED.contents_read, EXCLUDED.metadata_read
           ) THEN 'pending' ELSE github_installations.status END,
           verified_at = CASE WHEN ROW(
             github_installations.account_id, github_installations.account_type,
             github_installations.repository_selection, github_installations.contents_read,
             github_installations.metadata_read
           ) IS DISTINCT FROM ROW(
             EXCLUDED.account_id, EXCLUDED.account_type, EXCLUDED.repository_selection,
             EXCLUDED.contents_read, EXCLUDED.metadata_read
           ) THEN NULL ELSE github_installations.verified_at END
         WHERE github_installations.status IN ('pending', 'active')
         RETURNING id",
    )
    .bind(scope.0)
    .bind(scope.1)
    .bind(installation_id)
    .bind(account_id)
    .bind(account_type)
    .bind(repository_selection)
    .bind(contents_read)
    .bind(metadata_read)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id.map_or(
        ObservedInstallation::Ineligible,
        ObservedInstallation::Ready,
    ))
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

/// Reuses a pending or active link only for the already-linked GitHub identity.
pub struct VerificationAttempt {
    pub integration_id: Uuid,
    pub attempt_id: Uuid,
}

pub async fn record_or_get_integration(
    pool: &PgPool,
    link: &UserIntegration,
) -> Result<Option<VerificationAttempt>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let integration_id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id)
         SELECT $1, $2, $3
         WHERE EXISTS (
           SELECT 1 FROM github_identities
           WHERE user_id = $1 AND github_user_id = $3
         )
         ON CONFLICT (user_id, installation_id) DO UPDATE
           SET github_user_id = EXCLUDED.github_user_id
           WHERE github_integrations.github_user_id = EXCLUDED.github_user_id
             AND github_integrations.status IN ('pending', 'active')
         RETURNING id",
    )
    .bind(link.user_id)
    .bind(link.installation_id)
    .bind(link.github_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(integration_id) = integration_id else {
        tx.commit().await?;
        return Ok(None);
    };
    sqlx::query(
        "DELETE FROM github_integration_verification_attempts
         WHERE integration_id = $1 AND expires_at <= clock_timestamp()",
    )
    .bind(integration_id)
    .execute(&mut *tx)
    .await?;
    let attempt_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_integration_verification_attempts (integration_id)
         VALUES ($1) RETURNING id",
    )
    .bind(integration_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(VerificationAttempt {
        integration_id,
        attempt_id,
    }))
}

/// Releases this callback's claim and deletes an unshared failed pending link.
pub async fn finish_verification_attempt(
    pool: &PgPool,
    user_id: Uuid,
    attempt: &VerificationAttempt,
    succeeded: bool,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "DELETE FROM github_integration_verification_attempts
         WHERE integration_id = $1 AND expires_at <= clock_timestamp()",
    )
    .bind(attempt.integration_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM github_integration_verification_attempts
         WHERE id = $1 AND integration_id = $2",
    )
    .bind(attempt.attempt_id)
    .bind(attempt.integration_id)
    .execute(&mut *tx)
    .await?;
    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM github_integrations
         WHERE id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(attempt.integration_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if !succeeded && status.as_deref() == Some("pending") {
        sqlx::query(
            "DELETE FROM github_integrations
             WHERE id = $1 AND user_id = $2 AND status = 'pending'
               AND NOT EXISTS (
                 SELECT 1 FROM github_integration_verification_attempts
                 WHERE integration_id = $1 AND expires_at > clock_timestamp()
               )",
        )
        .bind(attempt.integration_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Only call after independently verifying the installation and its permissions.
pub async fn verify_installation(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE github_installations SET status = 'active', verified_at = now()
         WHERE id = $1 AND status IN ('pending', 'active') AND contents_read AND metadata_read
           AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
             WHERE d.app_id = github_installations.app_id AND d.environment = github_installations.environment
               AND d.installation_id = github_installations.installation_id)",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Only call after verifying this user's current access, never from a webhook.
pub async fn verify_integration(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    authorization_expires_at: SystemTime,
) -> Result<bool, sqlx::Error> {
    // Cutoff is checked by the write itself with clock_timestamp() (read after any row-lock
    // wait, unlike transaction-stable now()), so activation never persists after expiry.
    let cutoff = authorization_expires_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let done = sqlx::query(
        "UPDATE github_integrations SET status = 'active', verified_at = now()
         WHERE id = $1 AND user_id = $2 AND status IN ('pending', 'active')
           AND to_timestamp($3) > clock_timestamp()
           AND EXISTS (SELECT 1 FROM github_installations i
                       WHERE i.id = github_integrations.installation_id
                         AND i.status = 'active' AND i.verified_at IS NOT NULL
                         AND i.contents_read AND i.metadata_read
                         AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
                           WHERE d.app_id = i.app_id AND d.environment = i.environment
                             AND d.installation_id = i.installation_id))",
    )
    .bind(id)
    .bind(user_id)
    .bind(cutoff)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Atomically activates an installation and its user link after current access checks.
pub async fn verify_link(
    pool: &PgPool,
    user_id: Uuid,
    integration_id: Uuid,
    authorization_expires_at: SystemTime,
) -> Result<bool, sqlx::Error> {
    let cutoff = authorization_expires_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let mut tx = pool.begin().await?;
    let installation_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT installation_id FROM github_integrations
         WHERE id = $1 AND user_id = $2 AND status IN ('pending', 'active')
         FOR UPDATE",
    )
    .bind(integration_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(installation_id) = installation_id else {
        tx.commit().await?;
        return Ok(false);
    };
    let active = sqlx::query(
        "UPDATE github_installations SET status = 'active', verified_at = now()
         WHERE id = $1 AND status IN ('pending', 'active')
           AND contents_read AND metadata_read
           AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
             WHERE d.app_id = github_installations.app_id
               AND d.environment = github_installations.environment
               AND d.installation_id = github_installations.installation_id)",
    )
    .bind(installation_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !active {
        tx.rollback().await?;
        return Ok(false);
    }
    let linked = sqlx::query(
        "UPDATE github_integrations SET status = 'active', verified_at = now()
         WHERE id = $1 AND user_id = $2 AND status IN ('pending', 'active')
           AND to_timestamp($3) > clock_timestamp()
           AND EXISTS (SELECT 1 FROM github_installations i
             WHERE i.id = github_integrations.installation_id
               AND i.status = 'active' AND i.verified_at IS NOT NULL
               AND i.contents_read AND i.metadata_read
               AND NOT EXISTS (SELECT 1 FROM github_installation_denials d
                 WHERE d.app_id = i.app_id AND d.environment = i.environment
                   AND d.installation_id = i.installation_id))",
    )
    .bind(integration_id)
    .bind(user_id)
    .bind(cutoff)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !linked {
        tx.rollback().await?;
        return Ok(false);
    }
    tx.commit().await?;
    Ok(true)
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
