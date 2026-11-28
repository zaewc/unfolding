//! PostgreSQL usage ledger. A row is inserted as `reserved` before the call and
//! settled once afterwards; a settled row is never overwritten.

use sqlx::PgPool;
use unfolding_domain::ai::{
    CallStart, Charge, ErrorKind, LedgerError, Usage, UsageLedger, UsageRecord,
};

#[derive(Debug, Clone)]
pub struct PgLedger(pub PgPool);

/// Refuses a number the column cannot hold instead of storing a wrong one.
fn column(value: impl TryInto<i64>) -> Result<i64, LedgerError> {
    value.try_into().map_err(|_| LedgerError)
}

fn error_code(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::InvalidRequest => "invalid_request",
        ErrorKind::Auth => "auth",
        ErrorKind::Permission => "permission",
        ErrorKind::QuotaExhausted => "quota_exhausted",
        ErrorKind::RateLimited => "rate_limited",
        ErrorKind::Upstream => "upstream",
        ErrorKind::Unavailable => "unavailable",
        ErrorKind::Timeout => "timeout",
        ErrorKind::Transport => "transport",
        ErrorKind::Truncated => "truncated",
        ErrorKind::Unexpected => "unexpected",
    }
}

impl UsageLedger for PgLedger {
    async fn begin(&self, call: &CallStart) -> Result<(), LedgerError> {
        // The primary key and `ai_usage_one_reserved_idx` do the refusing, so two
        // workers cannot both reserve.
        sqlx::query!(
            r#"INSERT INTO ai_usage (account, service, call_id, job_id, model, state)
               VALUES ($1, $2, $3, $4, $5, 'reserved')"#,
            call.account,
            call.service,
            call.call_id,
            call.job_id,
            call.model,
        )
        .execute(&self.0)
        .await
        .map_err(|_| LedgerError)?;
        Ok(())
    }

    async fn settle(&self, record: UsageRecord) -> Result<(), LedgerError> {
        let usage = match record.charge {
            Charge::None => Some(Usage {
                prompt_tokens: 0,
                cached_tokens: 0,
                completion_tokens: 0,
            }),
            Charge::Tokens(usage) => Some(usage),
            Charge::Unknown => None,
        };
        let state = if usage.is_some() {
            "confirmed"
        } else {
            "unconfirmed"
        };
        let count = |pick: fn(Usage) -> u64| usage.map(|u| column(pick(u))).transpose();
        let done = sqlx::query!(
            r#"UPDATE ai_usage SET state = $4, prompt_tokens = $5, cached_tokens = $6,
                   completion_tokens = $7, micro_credits = $8, error_kind = $9,
                   latency_ms = $10, settled_at = now()
               WHERE account = $1 AND service = $2 AND call_id = $3 AND state = 'reserved'"#,
            record.call.account,
            record.call.service,
            record.call.call_id,
            state,
            count(|u| u.prompt_tokens)?,
            count(|u| u.cached_tokens)?,
            count(|u| u.completion_tokens)?,
            record.micro_credits.map(column).transpose()?,
            record.error.map(error_code),
            column(record.latency.as_millis())?,
        )
        .execute(&self.0)
        .await
        .map_err(|_| LedgerError)?;
        if done.rows_affected() == 1 {
            Ok(())
        } else {
            Err(LedgerError)
        }
    }
}
