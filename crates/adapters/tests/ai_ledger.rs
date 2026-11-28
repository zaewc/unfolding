//! The PostgreSQL usage ledger: reserve then settle, one unsettled call per job,
//! no overwrite and no column for content.

use std::time::Duration;

use sqlx::PgPool;
use unfolding_adapters::ai::ledger::PgLedger;
use unfolding_adapters::db;
use unfolding_domain::ai::{
    CallStart, Charge, ErrorKind, LedgerError, Usage, UsageLedger, UsageRecord,
};

/// call_id, state, prompt_tokens, micro_credits, error_kind, latency_ms
type Stored = (
    String,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<i64>,
);

fn call(call_id: &str, job_id: &str) -> CallStart {
    CallStart {
        account: "acct-1".into(),
        service: "llm".into(),
        call_id: call_id.into(),
        job_id: job_id.into(),
        model: "flash-next".into(),
    }
}

fn outcome(call: CallStart, charge: Charge, micro_credits: Option<u64>) -> UsageRecord {
    UsageRecord {
        call,
        charge,
        micro_credits,
        error: None,
        latency: Duration::from_millis(1500),
    }
}

async fn rows(pool: &PgPool) -> Vec<Stored> {
    sqlx::query_as(
        "SELECT call_id, state, prompt_tokens, micro_credits, error_kind, latency_ms
         FROM ai_usage ORDER BY call_id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

fn row(
    call_id: &str,
    state: &str,
    prompt_tokens: Option<i64>,
    micro_credits: Option<i64>,
    error_kind: Option<&str>,
    latency_ms: Option<i64>,
) -> Stored {
    (
        call_id.into(),
        state.into(),
        prompt_tokens,
        micro_credits,
        error_kind.map(Into::into),
        latency_ms,
    )
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn known_and_unknown_charges_are_stored_apart(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let usage = Usage {
        prompt_tokens: 1000,
        cached_tokens: 400,
        completion_tokens: 20,
    };
    for (id, charge, credits, error) in [
        ("ok", Charge::Tokens(usage), Some(1_240_000), None),
        (
            "refused",
            Charge::None,
            Some(0),
            Some(ErrorKind::QuotaExhausted),
        ),
        ("lost", Charge::Unknown, None, Some(ErrorKind::Timeout)),
    ] {
        // One job: each settled call, even an unconfirmed one, frees it.
        let start = call(id, "job-1");
        ledger.begin(&start).await.unwrap();
        let mut record = outcome(start, charge, credits);
        record.error = error;
        ledger.settle(record).await.unwrap();
    }

    assert_eq!(
        rows(&pool).await,
        [
            row(
                "lost",
                "unconfirmed",
                None,
                None,
                Some("timeout"),
                Some(1500)
            ),
            row(
                "ok",
                "confirmed",
                Some(1000),
                Some(1_240_000),
                None,
                Some(1500)
            ),
            row(
                "refused",
                "confirmed",
                Some(0),
                Some(0),
                Some("quota_exhausted"),
                Some(1500)
            ),
        ]
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn an_unsettled_call_blocks_only_its_own_job(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    ledger.begin(&call("c1", "job-1")).await.unwrap();
    assert_eq!(ledger.begin(&call("c2", "job-1")).await, Err(LedgerError));
    ledger.begin(&call("c3", "job-2")).await.unwrap();
    assert_eq!(
        rows(&pool).await,
        [
            row("c1", "reserved", None, None, None, None),
            row("c3", "reserved", None, None, None, None),
        ]
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn concurrent_reservations_for_a_job_admit_one(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let (one, two) = (call("c1", "job-1"), call("c2", "job-1"));
    let (a, b) = tokio::join!(ledger.begin(&one), ledger.begin(&two));
    assert_ne!(a.is_ok(), b.is_ok());
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn settled_and_unknown_calls_are_never_overwritten(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let start = call("c1", "job-1");
    ledger.begin(&start).await.unwrap();
    ledger
        .settle(outcome(start.clone(), Charge::None, Some(0)))
        .await
        .unwrap();
    assert_eq!(ledger.begin(&start).await, Err(LedgerError));
    for record in [
        outcome(start, Charge::Unknown, None),
        outcome(call("never-begun", "job-1"), Charge::None, Some(0)),
    ] {
        assert_eq!(ledger.settle(record).await, Err(LedgerError));
    }
    assert_eq!(
        rows(&pool).await,
        [row("c1", "confirmed", Some(0), Some(0), None, Some(1500))]
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn numbers_that_cannot_be_stored_leave_the_call_reserved(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let contradictory = Usage {
        prompt_tokens: 1,
        cached_tokens: 2,
        completion_tokens: 0,
    };
    for (id, charge, credits) in [
        ("huge", Charge::None, Some(u64::MAX)),
        ("odd", Charge::Tokens(contradictory), Some(0)),
    ] {
        let start = call(id, id);
        ledger.begin(&start).await.unwrap();
        assert_eq!(
            ledger.settle(outcome(start, charge, credits)).await,
            Err(LedgerError)
        );
    }
    assert_eq!(
        rows(&pool).await,
        [
            row("huge", "reserved", None, None, None, None),
            row("odd", "reserved", None, None, None, None),
        ]
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn the_table_has_no_place_for_content(pool: PgPool) {
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns
         WHERE table_name = 'ai_usage' ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        columns,
        [
            "account",
            "cached_tokens",
            "call_id",
            "completion_tokens",
            "error_kind",
            "job_id",
            "latency_ms",
            "micro_credits",
            "model",
            "prompt_tokens",
            "service",
            "settled_at",
            "started_at",
            "state",
        ]
    );
}
