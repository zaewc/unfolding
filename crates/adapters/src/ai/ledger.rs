//! PostgreSQL usage ledger. A row is inserted as `reserved` before the call and
//! settled once afterwards; a settled row is never overwritten.

use std::time::{Duration, UNIX_EPOCH};

use sqlx::PgPool;
use unfolding_domain::ai::budget::{Limits, Refusal, Spend, admit, admit_user, next_reset, used};
use unfolding_domain::ai::{
    BeginError, CallStart, Charge, ErrorKind, LedgerError, Usage, UsageLedger, UsageRecord,
};

/// 제한 시간이 끝난 호출이 결과를 기록할 여유.
const SETTLE_GRACE: Duration = Duration::from_secs(60);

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
    async fn begin(&self, call: &CallStart, limits: Limits) -> Result<(), BeginError> {
        // 상한이 있는 계정은 사용자를 모르는 호출을 계정 상태와 관계없이 먼저 거절한다(fail closed, #69).
        if limits.user_daily_micro_credits.is_some() && call.user_id.is_none() {
            return Err(BeginError::Refused(Refusal::UserRequired));
        }
        let broken = |_: sqlx::Error| BeginError::Ledger;
        let mut tx = self.0.begin().await.map_err(broken)?;
        // 계정×서비스 lane 잠금. 트랜잭션이 끝나면 풀리므로 여러 워커의 검사와 삽입이
        // 겹치지 않는다.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, hashtextextended($2, 0)))")
            .bind(&call.account)
            .bind(&call.service)
            .execute(&mut *tx)
            .await
            .map_err(broken)?;
        // 워커가 죽으면 예약이 남아 lane과 job을 계속 막는다. 만료된 예약은 청구됐을 수
        // 있으므로 환불하지 않는다. 거절로 되돌려지면 행은 `reserved`로 남아 다음 예약에서
        // 다시 마감한다. `settled_at`이 만료 시각이라 언제 마감해도 같은 일자의 사용액이다.
        sqlx::query!(
            r#"UPDATE ai_usage SET state = 'unconfirmed', settled_at = expires_at
               WHERE account = $1 AND service = $2
                 AND state = 'reserved' AND expires_at < clock_timestamp()"#,
            call.account,
            call.service,
        )
        .execute(&mut *tx)
        .await
        .map_err(broken)?;
        // 잠금을 기다린 시간이 있으므로 `now()`가 아닌 `clock_timestamp()`를 읽는다.
        let now = sqlx::query_scalar!(
            r#"SELECT floor(extract(epoch FROM clock_timestamp()))::bigint AS "now!""#
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(broken)?;
        // 오늘(KST) 마감분은 모두 최근 24시간 안에 있고, 날짜 판정은 `used`가 한다.
        // shortcut: 계정의 지난 행까지 훑는다. 느려지면 `settled_at` 인덱스를 추가한다.
        let rows = sqlx::query!(
            r#"SELECT COALESCE(micro_credits, reserved_micro_credits, 0) AS "amount!",
                   floor(extract(epoch FROM settled_at))::bigint AS settled_at,
                   COALESCE(error_kind = 'quota_exhausted', false) AS "quota!"
               FROM ai_usage
               WHERE account = $1 AND service = $2
                 AND (state = 'reserved' OR settled_at > clock_timestamp() - interval '1 day')"#,
            call.account,
            call.service,
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(broken)?;

        let at = |secs: i64| UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64);
        let now = at(now);
        // 공급자가 오늘 한도 소진을 알렸으면 로컬 원장의 잔액과 관계없이 정지한다.
        // shortcut: 한도를 올려도 KST 자정까지 정지한다. 필요하면 사용자 재개를 추가한다.
        let reset = next_reset(now);
        if rows
            .iter()
            .any(|row| row.quota && row.settled_at.is_some_and(|s| next_reset(at(s)) == reset))
        {
            return Err(BeginError::Refused(Refusal::QuotaExhausted {
                until: reset,
            }));
        }
        let running = rows.iter().filter(|row| row.settled_at.is_none()).count();
        if running >= limits.concurrent_calls as usize {
            return Err(BeginError::LaneBusy);
        }
        let spend = |amount: i64, settled_at: Option<i64>| {
            let amount = amount.max(0) as u64;
            match settled_at {
                None => Spend::Reserved(amount),
                Some(secs) => Spend::Settled {
                    amount,
                    at: at(secs),
                },
            }
        };
        // 사용자별 상한(#69): 한 사용자의 사용액은 계정의 모든 서비스를 합치므로 lane 잠금과
        // 별도로 사용자 잠금을 잡는다.
        if let (Some(_), Some(user)) = (limits.user_daily_micro_credits, &call.user_id) {
            sqlx::query(
                "SELECT pg_advisory_xact_lock(hashtextextended($1, hashtextextended($2, 1)))",
            )
            .bind(&call.account)
            .bind(user)
            .execute(&mut *tx)
            .await
            .map_err(broken)?;
            // `ai_usage_user_started_idx`를 쓴다. 오늘(KST) 마감분과 살아 있는 예약은 모두
            // 최근 이틀 안에 시작했다. 다른 서비스에 남은 만료 예약은 만료 시각에 마감한 것으로 본다.
            let mine = sqlx::query!(
                r#"SELECT COALESCE(micro_credits, reserved_micro_credits, 0) AS "amount!",
                       floor(extract(epoch FROM COALESCE(settled_at,
                           CASE WHEN expires_at < clock_timestamp() THEN expires_at END)))::bigint
                           AS settled_at
                   FROM ai_usage
                   WHERE user_id = $1::text::uuid AND account = $2
                     AND started_at > clock_timestamp() - interval '2 days'"#,
                user,
                call.account,
            )
            .fetch_all(&mut *tx)
            .await
            .map_err(broken)?;
            let mine: Vec<_> = mine
                .iter()
                .map(|row| spend(row.amount, row.settled_at))
                .collect();
            admit_user(
                limits.user_daily_micro_credits,
                used(&mine, now),
                call.reserved_micro_credits,
                now,
            )
            .map_err(BeginError::Refused)?;
        }
        let spends: Vec<_> = rows
            .iter()
            .map(|row| spend(row.amount, row.settled_at))
            .collect();
        admit(
            limits.daily_micro_credits,
            used(&spends, now),
            call.reserved_micro_credits,
            now,
        )
        .map_err(BeginError::Refused)?;

        // 중복 call id와 미정산 job은 기본키와 `ai_usage_one_reserved_idx`가 거절한다.
        let reserved = column(call.reserved_micro_credits).map_err(|_| BeginError::Ledger)?;
        sqlx::query!(
            r#"INSERT INTO ai_usage
                   (account, service, call_id, job_id, model, state, reserved_micro_credits,
                    expires_at, user_id, project_id)
               VALUES ($1, $2, $3, $4, $5, 'reserved', $6,
                       clock_timestamp() + $7::float8 * interval '1 second',
                       $8::text::uuid, $9::text::uuid)"#,
            call.account,
            call.service,
            call.call_id,
            call.job_id,
            call.model,
            reserved,
            (call.timeout + SETTLE_GRACE).as_secs_f64(),
            call.user_id,
            call.project_id,
        )
        .execute(&mut *tx)
        .await
        .map_err(broken)?;
        tx.commit().await.map_err(broken)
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

/// #593: deletes usage rows that started more than `after` ago (#101: 180 days, a
/// provisional value before legal review). A `reserved` row goes too once its reservation
/// has expired: only the next `begin` on the same lane settles an expired reservation, so
/// an abandoned one would otherwise stay forever. A live reservation stays. Returns the
/// number of rows removed.
pub async fn purge_older_than(pool: &PgPool, after: Duration) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM ai_usage
         WHERE started_at < now() - make_interval(secs => $1)
           AND (state <> 'reserved' OR expires_at < now())",
    )
    .bind(after.as_secs_f64())
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}
