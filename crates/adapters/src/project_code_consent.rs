//! Project-level consent to send repository code to the external AI (#558).
//!
//! Append-only: this module only INSERTs and SELECTs `project_code_transfer_consents`;
//! the newest row for a Project is its current state. The Project consent never
//! replaces the user's own `AiCode` consent: a transfer needs both, checked together
//! just before the provider call ([`permit`]), so a withdrawal of either stops queued
//! work. Callers must already have established that `user` owns `project`; nothing
//! here reads a request path value as authority. Errors carry no ids or scope values.

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_domain::consent::{ConsentItem, ConsentStore, Gate, TransferPermit};

use crate::ai_provider_deletion::{self, Trigger};
use crate::consent_store::PgConsentStore;

#[derive(Debug, PartialEq, Eq)]
pub enum ConsentRecordError {
    /// Granting needs the user's own `AiCode` consent to be usable now.
    UserConsentMissing,
    /// The Project is being deleted or already is; nothing was recorded.
    ProjectGone,
    Unavailable,
}

fn unavailable<E>(_: E) -> ConsentRecordError {
    ConsentRecordError::Unavailable
}

/// Records a grant or a withdrawal for the Project. A grant is refused unless the
/// user's `AiCode` consent is usable right now; a withdrawal never needs that. The Project
/// row is locked while the row is written, so a deletion that finishes first leaves no
/// consent behind on the tombstone. A withdrawal also records, in the same transaction,
/// the provider deletion request for code already sent ([`ai_provider_deletion::record`]).
pub async fn record(
    pool: &PgPool,
    gate: &Gate,
    project: Uuid,
    user: Uuid,
    granted: bool,
    notice_version: i32,
) -> Result<(), ConsentRecordError> {
    let revision = if granted {
        let snapshot = PgConsentStore::new(pool.clone())
            .snapshot(user)
            .await
            .map_err(unavailable)?;
        if !gate.can_use(&snapshot, ConsentItem::AiCode) {
            return Err(ConsentRecordError::UserConsentMissing);
        }
        snapshot.state(ConsentItem::AiCode).map(|s| s.revision)
    } else {
        None
    };
    let mut tx = pool.begin().await.map_err(unavailable)?;
    let written = sqlx::query(
        "INSERT INTO project_code_transfer_consents
           (project_id, user_id, granted, notice_version, user_ai_code_revision)
         SELECT p.id, $2, $3, $4, $5 FROM projects p
         WHERE p.id = $1 AND p.connection_state NOT IN ('deleting', 'deleted')
         FOR SHARE",
    )
    .bind(project)
    .bind(user)
    .bind(granted)
    .bind(notice_version)
    .bind(revision)
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?
    .rows_affected();
    if written == 0 {
        return Err(ConsentRecordError::ProjectGone);
    }
    if !granted {
        // Same transaction: the withdrawal never commits without its provider request (#587).
        ai_provider_deletion::record(&mut tx, user, Some(project), Trigger::CodeTransferWithdrawn)
            .await
            .map_err(unavailable)?;
    }
    tx.commit().await.map_err(unavailable)
}

/// The id of the Project's current consent row when it is a grant: what an analysis
/// snapshot records at job start. `None` when never given, withdrawn, or given on the
/// user's `ai_text` consent before `ai_code` existed (#614).
pub async fn current_grant(
    pool: &PgPool,
    project: Uuid,
) -> Result<Option<i64>, ConsentRecordError> {
    let row: Option<(i64, bool)> = sqlx::query_as(
        "SELECT seq, granted AND user_ai_code_revision IS NOT NULL FROM project_code_transfer_consents
         WHERE project_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(project)
    .fetch_optional(pool)
    .await
    .map_err(unavailable)?;
    Ok(row.and_then(|(seq, granted)| granted.then_some(seq)))
}

/// What the owner sees for one Project (#630).
#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    /// The notice of the current grant, or `None` when there is no grant (see
    /// [`current_grant`]).
    pub notice_version: Option<i32>,
    /// The user's own `AiCode` consent can be used now and the transfer switch is on, so a
    /// grant would be accepted.
    pub user_consent_usable: bool,
}

/// Two separate reads, for display only: nothing may be sent on this, see [`permit`].
pub async fn status(
    pool: &PgPool,
    gate: &Gate,
    project: Uuid,
    user: Uuid,
) -> Result<Status, ConsentRecordError> {
    let latest: Option<(i32, bool)> = sqlx::query_as(
        "SELECT notice_version, granted AND user_ai_code_revision IS NOT NULL
         FROM project_code_transfer_consents
         WHERE project_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(project)
    .fetch_optional(pool)
    .await
    .map_err(unavailable)?;
    let snapshot = PgConsentStore::new(pool.clone())
        .snapshot(user)
        .await
        .map_err(unavailable)?;
    Ok(Status {
        notice_version: latest.and_then(|(version, granted)| granted.then_some(version)),
        user_consent_usable: gate.can_use(&snapshot, ConsentItem::AiCode),
    })
}

/// The permit the AI gateway requires for sending this Project's code, or `None`.
/// It needs the Project's current grant, the user's own `AiCode` consent and the
/// transfer switch, all read now. Mint it just before the call.
pub async fn permit(
    pool: &PgPool,
    gate: &Gate,
    project: Uuid,
    user: Uuid,
) -> Result<Option<TransferPermit>, ConsentRecordError> {
    if current_grant(pool, project).await?.is_none() {
        return Ok(None);
    }
    let snapshot = PgConsentStore::new(pool.clone())
        .snapshot(user)
        .await
        .map_err(unavailable)?;
    Ok(gate.permit(&snapshot, ConsentItem::AiCode))
}
