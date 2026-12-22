//! The PostgreSQL usage ledger: reserve then settle, one unsettled call per job,
//! no overwrite and no column for content.

use std::time::Duration;

use sqlx::PgPool;
use unfolding_adapters::ai::ledger::{PgLedger, purge_older_than};
use unfolding_adapters::db;
use unfolding_domain::ai::budget::{Limits, Refusal};
use unfolding_domain::ai::{
    BeginError, CallStart, Charge, ErrorKind, LedgerError, Usage, UsageLedger, UsageRecord,
};

const OPEN: Limits = Limits {
    daily_micro_credits: 1_000_000_000,
    concurrent_calls: 10,
    margin_percent: 0,
    user_daily_micro_credits: None,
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
        user_id: None,
        project_id: None,
        model: "flash-next".into(),
        reserved_micro_credits: 100,
        timeout: Duration::from_secs(60),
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
        ("lost", Charge::Unknown, None, Some(ErrorKind::Timeout)),
        (
            "refused",
            Charge::None,
            Some(0),
            Some(ErrorKind::QuotaExhausted),
        ),
    ] {
        // One job: each settled call, even an unconfirmed one, frees it.
        let start = call(id, "job-1");
        ledger.begin(&start, OPEN).await.unwrap();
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
    ledger.begin(&call("c1", "job-1"), OPEN).await.unwrap();
    assert_eq!(
        ledger.begin(&call("c2", "job-1"), OPEN).await,
        Err(BeginError::Ledger)
    );
    ledger.begin(&call("c3", "job-2"), OPEN).await.unwrap();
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
    let (a, b) = tokio::join!(ledger.begin(&one, OPEN), ledger.begin(&two, OPEN));
    assert_ne!(a.is_ok(), b.is_ok());
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn settled_and_unknown_calls_are_never_overwritten(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let start = call("c1", "job-1");
    ledger.begin(&start, OPEN).await.unwrap();
    ledger
        .settle(outcome(start.clone(), Charge::None, Some(0)))
        .await
        .unwrap();
    assert_eq!(ledger.begin(&start, OPEN).await, Err(BeginError::Ledger));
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
        ledger.begin(&start, OPEN).await.unwrap();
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
            "expires_at",
            "job_id",
            "latency_ms",
            "micro_credits",
            "model",
            "project_id",
            "prompt_tokens",
            "reserved_micro_credits",
            "service",
            "settled_at",
            "started_at",
            "state",
            "user_id",
        ]
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_call_records_the_user_and_project_its_caller_knows(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let user: String = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    let known = CallStart {
        user_id: Some(user.clone()),
        ..call("c1", "j1")
    };
    ledger.begin(&known, OPEN).await.unwrap();
    ledger.begin(&call("c2", "j2"), OPEN).await.unwrap();
    let sql = "SELECT user_id::text, project_id::text FROM ai_usage ORDER BY call_id";
    let stored: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as(sql).fetch_all(&pool).await.unwrap();
    assert_eq!(stored, [(Some(user), None), (None, None)]);
}

fn limits(daily_micro_credits: u64, concurrent_calls: u32) -> Limits {
    Limits {
        daily_micro_credits,
        concurrent_calls,
        margin_percent: 0,
        user_daily_micro_credits: None,
    }
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn calls_of_one_account_share_the_lane_and_the_budget(pool: PgPool) {
    let ledger = PgLedger(pool);
    let (one, two) = (call("c1", "job-1"), call("c2", "job-2"));
    // lane 1개: 서로 다른 job이어도 하나만 들어간다.
    let (a, b) = tokio::join!(
        ledger.begin(&one, limits(1_000, 1)),
        ledger.begin(&two, limits(1_000, 1))
    );
    assert_ne!(a.is_ok(), b.is_ok());
    assert!([a, b].contains(&Err(BeginError::LaneBusy)));
    // 예산 250: 예약 100짜리는 합쳐서 둘까지다.
    let (three, four) = (call("c3", "job-3"), call("c4", "job-4"));
    let (a, b) = tokio::join!(
        ledger.begin(&three, limits(250, 9)),
        ledger.begin(&four, limits(250, 9))
    );
    assert_ne!(a.is_ok(), b.is_ok());
    assert!(matches!(
        a.and(b),
        Err(BeginError::Refused(Refusal::Wait { .. }))
    ));
    // 다른 계정은 별도 lane과 예산이다.
    let mut other = call("c5", "job-5");
    other.account = "acct-2".into();
    ledger.begin(&other, limits(100, 1)).await.unwrap();
    assert_eq!(
        ledger.begin(&call("c6", "job-6"), limits(99, 9)).await,
        Err(BeginError::Refused(Refusal::ExceedsDailyLimit))
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn settled_spend_counts_for_its_day_and_unknown_keeps_the_estimate(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    for (id, charge, credits) in [
        ("cheap", Charge::None, Some(10)),
        ("lost", Charge::Unknown, None),
    ] {
        let start = call(id, id);
        ledger.begin(&start, OPEN).await.unwrap();
        ledger
            .settle(outcome(start, charge, credits))
            .await
            .unwrap();
    }
    // 사용액 10 + 100(unknown의 예약액)에 새 호출 100.
    let next = call("next", "next");
    assert!(matches!(
        ledger.begin(&next, limits(209, 1)).await,
        Err(BeginError::Refused(_))
    ));
    ledger.begin(&next, limits(210, 1)).await.unwrap();
    // 지난 일자에 마감한 금액은 빠지고, 남은 예약은 계속 차감한다.
    sqlx::query(
        "UPDATE ai_usage SET settled_at = settled_at - interval '1 day' WHERE state <> 'reserved'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let after = call("after", "after");
    assert!(matches!(
        ledger.begin(&after, limits(199, 9)).await,
        Err(BeginError::Refused(_))
    ));
    ledger.begin(&after, limits(200, 9)).await.unwrap();
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn an_exhausted_quota_stops_the_account_until_the_reset(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let start = call("c1", "job-1");
    ledger.begin(&start, OPEN).await.unwrap();
    let mut record = outcome(start, Charge::None, Some(0));
    record.error = Some(ErrorKind::QuotaExhausted);
    ledger.settle(record).await.unwrap();

    assert!(matches!(
        ledger.begin(&call("c2", "job-2"), OPEN).await,
        Err(BeginError::Refused(Refusal::QuotaExhausted { .. }))
    ));
    let mut other = call("c3", "job-3");
    other.account = "acct-2".into();
    ledger.begin(&other, OPEN).await.unwrap();
    // 지난 일자의 소진 기록은 막지 않는다.
    sqlx::query(
        "UPDATE ai_usage SET settled_at = settled_at - interval '1 day' WHERE call_id = 'c1'",
    )
    .execute(&pool)
    .await
    .unwrap();
    ledger.begin(&call("c4", "job-4"), OPEN).await.unwrap();
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn an_abandoned_reservation_expires_without_a_refund(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let dead = call("c1", "job-1");
    ledger.begin(&dead, limits(200, 1)).await.unwrap();
    let retry = call("c2", "job-1");
    assert_eq!(
        ledger.begin(&retry, limits(200, 1)).await,
        Err(BeginError::LaneBusy)
    );
    sqlx::query("UPDATE ai_usage SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    // 만료돼도 예약액 100은 사용액으로 남는다.
    assert!(matches!(
        ledger.begin(&retry, limits(199, 1)).await,
        Err(BeginError::Refused(_))
    ));
    // 거절된 예약은 만료 마감까지 되돌린다.
    assert_eq!(
        rows(&pool).await,
        [row("c1", "reserved", None, None, None, None)]
    );
    ledger.begin(&retry, limits(200, 1)).await.unwrap();
    assert_eq!(
        rows(&pool).await,
        [
            row("c1", "unconfirmed", None, None, None, None),
            row("c2", "reserved", None, None, None, None),
        ]
    );
    // 늦게 돌아온 결과는 마감된 행을 덮어쓰지 않는다.
    assert_eq!(
        ledger.settle(outcome(dead, Charge::None, Some(0))).await,
        Err(LedgerError)
    );
}

#[sqlx::test(migrator = "db::MIGRATOR")]
async fn a_user_cap_refuses_only_that_user_until_the_reset(pool: PgPool) {
    let ledger = PgLedger(pool.clone());
    let sql = "INSERT INTO users DEFAULT VALUES RETURNING id::text";
    let user: String = sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap();
    let other: String = sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap();
    let capped = Limits {
        user_daily_micro_credits: Some(250),
        ..OPEN
    };
    let by = |id: &str, user: &str| CallStart {
        user_id: Some(user.into()),
        ..call(id, id)
    };
    // 상한 250: 예약 100짜리는 둘까지이고, 계정의 다른 서비스에서 쓴 것도 합친다.
    let (first, second) = (by("c1", &user), by("c2", &user));
    ledger.begin(&first, capped).await.unwrap();
    ledger.begin(&second, capped).await.unwrap();
    let mut third = by("c3", &user);
    third.service = "vision".into();
    assert!(matches!(
        ledger.begin(&third, capped).await,
        Err(BeginError::Refused(Refusal::UserCapReached { .. }))
    ));
    // 다른 사용자, 다른 계정은 막지 않는다.
    ledger.begin(&by("c4", &other), capped).await.unwrap();
    // 상한이 있는 계정에서 사용자를 모르는 호출은 예약 없이 거절하고, 상한이 없으면 통과한다.
    assert!(matches!(
        ledger.begin(&call("c5", "c5"), capped).await,
        Err(BeginError::Refused(Refusal::UserRequired))
    ));
    ledger.begin(&call("c5", "c5"), OPEN).await.unwrap();
    let mut away = by("c6", &user);
    away.account = "acct-2".into();
    ledger.begin(&away, capped).await.unwrap();
    // 마감한 사용액도 오늘은 계속 차감하고, 지난 일자가 되면 빠진다.
    for done in [first, second] {
        ledger
            .settle(outcome(done, Charge::None, Some(100)))
            .await
            .unwrap();
    }
    assert!(matches!(
        ledger.begin(&third, capped).await,
        Err(BeginError::Refused(Refusal::UserCapReached { .. }))
    ));
    sqlx::query(
        "UPDATE ai_usage SET settled_at = settled_at - interval '1 day' WHERE state <> 'reserved'",
    )
    .execute(&pool)
    .await
    .unwrap();
    ledger.begin(&third, capped).await.unwrap();
}

/// Inserts one usage row that started `days_ago` days ago, settled or still reserved.
/// A reserved row expires an hour after it started, or in an hour when `live`.
async fn usage_row(pool: &PgPool, call_id: &str, days_ago: i32, settled: bool, live: bool) {
    sqlx::query(
        "INSERT INTO ai_usage (account, service, call_id, job_id, model, state, micro_credits,
         started_at, settled_at, expires_at)
         VALUES ('account', 'service', $1, $1, 'model',
                 CASE WHEN $3 THEN 'confirmed' ELSE 'reserved' END,
                 CASE WHEN $3 THEN 1 END,
                 now() - make_interval(days => $2),
                 CASE WHEN $3 THEN now() - make_interval(days => $2) END,
                 CASE WHEN $4 THEN now() ELSE now() - make_interval(days => $2) END
                     + interval '1 hour')",
    )
    .bind(call_id)
    .bind(days_ago)
    .bind(settled)
    .bind(live)
    .execute(pool)
    .await
    .unwrap();
}

/// #593: rows past the retention go, an abandoned expired reservation included; newer rows
/// and a reservation that has not expired stay.
#[sqlx::test(migrator = "db::MIGRATOR")]
async fn settled_usage_past_the_retention_is_purged(pool: PgPool) {
    usage_row(&pool, "old", 181, true, false).await;
    usage_row(&pool, "recent", 179, true, false).await;
    usage_row(&pool, "old-reserved", 181, false, false).await;
    usage_row(&pool, "recent-reserved", 179, false, false).await;
    usage_row(&pool, "old-live", 181, false, true).await;

    let retention = Duration::from_secs(180 * 24 * 60 * 60);
    assert_eq!(purge_older_than(&pool, retention).await.unwrap(), 2);

    let mut left: Vec<String> = sqlx::query_scalar("SELECT call_id FROM ai_usage")
        .fetch_all(&pool)
        .await
        .unwrap();
    left.sort();
    assert_eq!(left, ["old-live", "recent", "recent-reserved"]);
    // A second pass, as another replica would run it, removes nothing more.
    assert_eq!(purge_older_than(&pool, retention).await.unwrap(), 0);
}
