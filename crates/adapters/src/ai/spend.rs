//! Operator read of AI spend (#461): settled `ai_usage` rows summed per KST day,
//! user, project and service. Rows without a user or project (system calls) form
//! their own group with NULL there. Calls still `reserved` are not spend yet.

use sqlx::PgPool;

/// One group of the spend read. `micro_credits` counts the reserved estimate of
/// calls whose usage is unknown, as the budget does.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow, serde::Serialize)]
pub struct SpendRow {
    /// KST accounting day, `YYYY-MM-DD`.
    pub day: String,
    pub user_id: Option<String>,
    pub project_id: Option<String>,
    pub service: String,
    pub micro_credits: i64,
    pub calls: i64,
}

/// Spend settled on KST days `from..=to` (`YYYY-MM-DD`, validated by the caller).
// ponytail: runtime query, so no .sqlx offline entry; switch to `query_as!` when it changes.
// shortcut: scans every settled row. Add a `settled_at` index when the read gets slow.
pub async fn by_day(pool: &PgPool, from: &str, to: &str) -> Result<Vec<SpendRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT to_char(kst_day, 'YYYY-MM-DD') AS day, user_id::text AS user_id,
                project_id::text AS project_id, service,
                sum(COALESCE(micro_credits, reserved_micro_credits, 0))::bigint AS micro_credits,
                count(*) AS calls
           FROM (SELECT (settled_at AT TIME ZONE 'Asia/Seoul')::date AS kst_day, user_id,
                        project_id, service, micro_credits, reserved_micro_credits
                   FROM ai_usage WHERE state <> 'reserved') settled
          WHERE kst_day BETWEEN $1::text::date AND $2::text::date
          GROUP BY kst_day, user_id, project_id, service
          ORDER BY kst_day, user_id NULLS LAST, project_id NULLS LAST, service",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
}

/// Whether the user's linked GitHub account is one of `operators`.
pub async fn is_operator(
    pool: &PgPool,
    user_id: sqlx::types::Uuid,
    operators: &[i64],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM github_identities
                         WHERE user_id = $1 AND github_user_id = ANY($2))",
    )
    .bind(user_id)
    .bind(operators)
    .fetch_one(pool)
    .await
}
