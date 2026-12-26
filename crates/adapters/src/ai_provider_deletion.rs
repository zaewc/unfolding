//! Requests to the AI provider to delete what we sent it (#587). This module only records
//! that a request is due; nothing here calls the provider.
//!
//! An item is one user and one provider account/service. It is created when a withdrawal or
//! deletion covers calls that were sent (any `ai_usage` state: a `reserved` call may already
//! have reached the provider). That scope only decides whether to act: the period and count
//! always cover all of the user's calls for the account/service, because the provider cannot
//! tell our projects apart. An open (`pending`) item is widened instead of duplicated; after
//! an item was requested, a new one is created only for calls started after its period.
//! The caller runs [`record`] in the transaction of the withdrawal or deletion, so neither
//! commits without the other. [`sweep`] catches calls that started after the event (a permit
//! minted before a withdrawal can still be used) and is idempotent.
//!
//! Limits: `ai_usage` is purged after 180 days, so a withdrawal after the last call aged out
//! creates nothing. Only code calls exist (`ai_code`); `ai_text` is wired when document AI
//! calls exist and `ai_usage` records the data kind. Errors and logs carry no ids.

use sqlx::{PgConnection, PgPool, types::Uuid};

/// Why an item was created or widened. Stored in `triggers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// The user's own `AiCode` consent was withdrawn.
    AiCodeWithdrawn,
    /// A Project's code transfer consent was withdrawn.
    CodeTransferWithdrawn,
    ProjectDeleted,
    AccountDeleted,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AiCodeWithdrawn => "ai_code_withdrawn",
            Self::CodeTransferWithdrawn => "code_transfer_withdrawn",
            Self::ProjectDeleted => "project_deleted",
            Self::AccountDeleted => "account_deleted",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [
            Self::AiCodeWithdrawn,
            Self::CodeTransferWithdrawn,
            Self::ProjectDeleted,
            Self::AccountDeleted,
        ]
        .into_iter()
        .find(|t| t.as_str() == value)
    }
}

/// Creates or widens the user's items for every account/service where `project` (all of
/// the user's calls when `None`) has a call not yet covered by a requested item. Returns
/// the number of items written. Idempotent; run it inside the caller's transaction.
pub async fn record(
    conn: &mut PgConnection,
    user: Uuid,
    project: Option<Uuid>,
    trigger: Trigger,
) -> Result<u64, sqlx::Error> {
    let written = sqlx::query(
        "WITH asked AS (
             SELECT account, service, max(last_call_at) AS until
             FROM ai_provider_deletion_requests
             WHERE user_id = $1 AND status <> 'pending'
             GROUP BY account, service
         ), due AS (
             SELECT DISTINCT u.account, u.service
             FROM ai_usage u LEFT JOIN asked a USING (account, service)
             WHERE u.user_id = $1 AND ($2::uuid IS NULL OR u.project_id = $2)
               AND u.started_at > COALESCE(a.until, '-infinity')
         )
         INSERT INTO ai_provider_deletion_requests AS r
             (user_id, account, service, first_call_at, last_call_at, call_count, triggers)
         SELECT $1, u.account, u.service, min(u.started_at), max(u.started_at), count(*),
                ARRAY[$3::text]
         FROM ai_usage u JOIN due USING (account, service)
         WHERE u.user_id = $1
         GROUP BY u.account, u.service
         ON CONFLICT (user_id, account, service) WHERE status = 'pending' DO UPDATE SET
             first_call_at = LEAST(r.first_call_at, EXCLUDED.first_call_at),
             last_call_at = GREATEST(r.last_call_at, EXCLUDED.last_call_at),
             call_count = GREATEST(r.call_count, EXCLUDED.call_count),
             triggers = CASE WHEN $3 = ANY (r.triggers) THEN r.triggers
                             ELSE r.triggers || $3::text END",
    )
    .bind(user)
    .bind(project)
    .bind(trigger.as_str())
    .execute(conn)
    .await?;
    Ok(written.rows_affected())
}

/// Periodic pass: finds calls inside a withdrawal or deletion scope that no item covers yet
/// (started after its period) and runs [`record`] for them. A withdrawal scope ends at the
/// next grant, so calls made after consent was given again are left alone. A scope has no
/// start: an event recorded before this table existed is caught up too. Handles up to
/// `limit` scopes per run and returns the items written.
pub async fn sweep(pool: &PgPool, limit: i64) -> Result<u64, sqlx::Error> {
    let due: Vec<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "WITH events AS (
             SELECT user_id, NULL::uuid AS project_id, 'ai_code_withdrawn' AS reason, until
             FROM (SELECT user_id, action,
                          lead(created_at) OVER (PARTITION BY user_id ORDER BY seq) AS until
                   FROM consent_records WHERE item = 'ai_code') c
             WHERE action = 'withdrawn'
             UNION ALL
             SELECT user_id, project_id, 'code_transfer_withdrawn', until
             FROM (SELECT user_id, project_id, granted,
                          lead(created_at) OVER (PARTITION BY project_id ORDER BY seq) AS until
                   FROM project_code_transfer_consents) c
             WHERE NOT granted
             UNION ALL
             SELECT owner_id, id, 'project_deleted', NULL FROM projects
             WHERE connection_state IN ('deleting', 'deleted')
             UNION ALL
             SELECT id, NULL, 'account_deleted', NULL FROM users
             WHERE deletion_started_at IS NOT NULL
         )
         SELECT DISTINCT e.user_id, e.project_id, e.reason
         FROM events e
         JOIN ai_usage u ON u.user_id = e.user_id
          AND (e.project_id IS NULL OR u.project_id = e.project_id)
          AND (e.until IS NULL OR u.started_at < e.until)
         WHERE u.started_at > COALESCE(
             (SELECT max(r.last_call_at) FROM ai_provider_deletion_requests r
              WHERE r.user_id = u.user_id AND r.account = u.account AND r.service = u.service),
             '-infinity')
         LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut written = 0;
    for (user, project, reason) in due {
        let Some(trigger) = Trigger::parse(&reason) else {
            continue;
        };
        let mut conn = pool.acquire().await?;
        written += record(&mut conn, user, project, trigger).await?;
    }
    Ok(written)
}
