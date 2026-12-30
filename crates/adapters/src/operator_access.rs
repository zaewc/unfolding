//! Access records of operators who read users' data (#589). One row per answered request,
//! kept for at least a year by the table's trigger. No purge deletes them: the retention
//! rules are in docs/security/developer-data-privacy.md.

use std::net::IpAddr;

use sqlx::PgExecutor;
use sqlx::types::Uuid;

/// Records one access and must succeed before the data is returned. `action` is a fixed
/// name such as `ai_spend.read`. Returns `false`, with nothing recorded, when the user has no
/// linked GitHub account to name as the operator. Pass a transaction to commit it with a change.
pub async fn record(
    db: impl PgExecutor<'_>,
    operator: Uuid,
    source: IpAddr,
    action: &'static str,
    subjects: &[Uuid],
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        r#"INSERT INTO operator_access_records
               (operator_github_user_id, source_address, action, subject_user_ids)
           SELECT github_user_id, $2::text::inet, $3, $4
           FROM github_identities WHERE user_id = $1"#,
        operator,
        source.to_string(),
        action,
        subjects,
    )
    .execute(db)
    .await?;
    Ok(done.rows_affected() == 1)
}
