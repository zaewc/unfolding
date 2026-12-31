//! AI 공급자 삭제 요청 기록(#587): 네 사건에서 생성, 보낸 호출이 없으면 만들지 않기, 겹칠 때
//! 합치기, 진행 중 호출, 주기 정리, 프로젝트·계정 삭제 뒤에도 남기, 상태 전이 제약.

use sqlx::{PgPool, types::Uuid};
use unfolding_adapters::account_deletion::{self, Step};
use unfolding_adapters::ai_provider_deletion::{self, Trigger, sweep};
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::project_code_consent::record;
use unfolding_adapters::project_deletion;
use unfolding_adapters::projects::{NewProject, create_project, request_deletion};
use unfolding_domain::consent::{Attestations, ConsentItem::*, ConsentStore, Gate};

const ON: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};

const AGE: Attestations = Attestations {
    third_party: false,
    age_14_plus: true,
};

async fn user(pool: &PgPool) -> Uuid {
    let u = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    PgConsentStore::new(pool.clone())
        .grant_attested(u, AiCode, "provider", 1, AGE)
        .await
        .unwrap();
    u
}

/// `owner`의 활성 프로젝트. 저장소 ID로 구분한다.
async fn project(pool: &PgPool, owner_id: Uuid, repository_id: i64) -> Uuid {
    let installation_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',20,30,'Organization','selected',true,true,'active',now())
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE SET account_id = 30
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status,
         verified_at) VALUES ($1,$2,40,'active',now())
         ON CONFLICT (user_id, installation_id) DO UPDATE SET status = 'active' RETURNING id",
    )
    .bind(owner_id)
    .bind(installation_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let new = NewProject {
        owner_id,
        integration_id,
        repository_id,
        selected_branch: "main".into(),
    };
    let id = create_project(pool, &new).await.unwrap().unwrap();
    record(pool, &ON, id, owner_id, true, 1).await.unwrap();
    id
}

/// 공급자 호출 한 건. `at`은 지금부터의 초(음수는 과거).
async fn call(
    pool: &PgPool,
    user: Uuid,
    project: Option<Uuid>,
    account: &str,
    state: &str,
    at: i64,
) {
    sqlx::query(
        "INSERT INTO ai_usage (account, service, call_id, job_id, model, state, micro_credits,
             settled_at, expires_at, started_at, user_id, project_id)
         VALUES ($1, 'chat', gen_random_uuid()::text, gen_random_uuid()::text, 'm', $2,
             CASE WHEN $2 = 'confirmed' THEN 1 END,
             CASE WHEN $2 <> 'reserved' THEN clock_timestamp() END,
             CASE WHEN $2 = 'reserved' THEN clock_timestamp() + interval '1 hour' END,
             clock_timestamp() + make_interval(secs => $3), $4, $5)",
    )
    .bind(account)
    .bind(state)
    .bind(at as f64)
    .bind(user)
    .bind(project)
    .execute(pool)
    .await
    .unwrap();
}

#[derive(Debug, PartialEq)]
struct Item {
    account: String,
    count: i64,
    triggers: Vec<String>,
    status: String,
    /// 이 사용자의 해당 계정 호출 전체가 기간 안에 있다.
    covers_all: bool,
}

async fn items(pool: &PgPool, user: Option<Uuid>) -> Vec<Item> {
    let rows: Vec<(String, i64, Vec<String>, String, bool)> = sqlx::query_as(
        "SELECT r.account, r.call_count, r.triggers, r.status,
                NOT EXISTS (SELECT 1 FROM ai_usage u
                            WHERE u.user_id = r.user_id AND u.account = r.account
                              AND u.started_at NOT BETWEEN r.first_call_at AND r.last_call_at)
         FROM ai_provider_deletion_requests r
         WHERE r.user_id IS NOT DISTINCT FROM $1
         ORDER BY r.created_at, r.account",
    )
    .bind(user)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(account, count, triggers, status, covers_all)| Item {
            account,
            count,
            triggers,
            status,
            covers_all,
        })
        .collect()
}

fn item(account: &str, count: i64, triggers: &[&str], status: &str) -> Item {
    Item {
        account: account.into(),
        count,
        triggers: triggers.iter().map(|t| (*t).into()).collect(),
        status: status.into(),
        covers_all: true,
    }
}

async fn mark_requested(pool: &PgPool) {
    sqlx::query(
        "UPDATE ai_provider_deletion_requests SET status = 'requested', requested_at = now()
         WHERE status = 'pending'",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn code_withdrawal_asks_per_account_for_all_calls_including_reserved(pool: PgPool) {
    let (u, other) = (user(&pool).await, user(&pool).await);
    let (p, q) = (project(&pool, u, 1).await, project(&pool, u, 2).await);
    call(&pool, u, Some(p), "a", "confirmed", -300).await;
    call(&pool, u, Some(q), "a", "unconfirmed", -200).await;
    call(&pool, u, Some(p), "b", "reserved", -100).await;
    call(&pool, other, None, "a", "confirmed", -50).await;

    let store = PgConsentStore::new(pool.clone());
    store.withdraw(u, AiCode).await.unwrap();
    store.withdraw(u, AiCode).await.unwrap();

    let expected = vec![
        item("a", 2, &["ai_code_withdrawn"], "pending"),
        item("b", 1, &["ai_code_withdrawn"], "pending"),
    ];
    assert_eq!(items(&pool, Some(u)).await, expected);
    assert!(items(&pool, Some(other)).await.is_empty());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn nothing_is_asked_without_a_sent_call_in_scope(pool: PgPool) {
    let u = user(&pool).await;
    let (p, q) = (project(&pool, u, 1).await, project(&pool, u, 2).await);
    // Document consents carry no code calls; their withdrawal asks nothing.
    let store = PgConsentStore::new(pool.clone());
    store
        .grant_attested(u, Storage, "kr", 1, Attestations::BOTH)
        .await
        .unwrap();
    store.grant(u, Analysis, "local", 1).await.unwrap();
    store.grant(u, AiText, "provider", 1).await.unwrap();
    call(&pool, u, Some(q), "a", "confirmed", -10).await;

    store.withdraw(u, Storage).await.unwrap();
    record(&pool, &ON, p, u, false, 1).await.unwrap();
    request_deletion(&pool, u, p).await.unwrap();
    assert!(items(&pool, Some(u)).await.is_empty());

    let lonely = user(&pool).await;
    store.withdraw(lonely, AiCode).await.unwrap();
    assert!(items(&pool, Some(lonely)).await.is_empty());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn overlapping_events_merge_and_a_requested_period_is_not_asked_again(pool: PgPool) {
    let u = user(&pool).await;
    let (a, b) = (project(&pool, u, 1).await, project(&pool, u, 2).await);
    // B's call is older than A's: the period still covers it (all of the user's calls).
    call(&pool, u, Some(b), "acct", "confirmed", -500).await;
    call(&pool, u, Some(a), "acct", "confirmed", -400).await;

    record(&pool, &ON, a, u, false, 1).await.unwrap();
    request_deletion(&pool, u, a).await.unwrap();
    let merged = item(
        "acct",
        2,
        &["code_transfer_withdrawn", "project_deleted"],
        "pending",
    );
    assert_eq!(items(&pool, Some(u)).await, vec![merged]);

    mark_requested(&pool).await;
    record(&pool, &ON, b, u, false, 1).await.unwrap();
    assert_eq!(items(&pool, Some(u)).await.len(), 1, "B is already asked");

    // A later call in B makes a new item over the whole period again.
    record(&pool, &ON, b, u, true, 1).await.unwrap();
    call(&pool, u, Some(b), "acct", "reserved", -100).await;
    record(&pool, &ON, b, u, false, 1).await.unwrap();
    let found = items(&pool, Some(u)).await;
    assert_eq!(found.len(), 2);
    assert_eq!(
        found[1],
        item("acct", 3, &["code_transfer_withdrawn"], "pending")
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn the_sweep_adds_calls_started_after_the_event_once(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u, 1).await;
    call(&pool, u, Some(p), "a", "confirmed", -100).await;
    let store = PgConsentStore::new(pool.clone());
    store.withdraw(u, AiCode).await.unwrap();

    // A permit minted before the withdrawal starts one more call.
    call(&pool, u, Some(p), "a", "reserved", 1).await;
    assert_eq!(sweep(&pool, 100).await.unwrap(), 1);
    assert_eq!(sweep(&pool, 100).await.unwrap(), 0);
    assert_eq!(
        items(&pool, Some(u)).await,
        vec![item("a", 2, &["ai_code_withdrawn"], "pending")]
    );

    // After the request went out, a straggler opens a new item.
    mark_requested(&pool).await;
    call(&pool, u, Some(p), "a", "confirmed", 2).await;
    assert!(sweep(&pool, 100).await.unwrap() > 0);
    assert_eq!(sweep(&pool, 100).await.unwrap(), 0);
    assert_eq!(items(&pool, Some(u)).await.len(), 2);

    // Calls after consent is given again are not part of the withdrawal.
    mark_requested(&pool).await;
    store
        .grant_attested(u, AiCode, "provider", 1, AGE)
        .await
        .unwrap();
    call(&pool, u, None, "a", "confirmed", 60).await;
    assert_eq!(sweep(&pool, 100).await.unwrap(), 0);
}

async fn record_twice(pool: &PgPool, u: Uuid) {
    let mut conn = pool.acquire().await.unwrap();
    for _ in 0..2 {
        ai_provider_deletion::record(&mut conn, u, None, Trigger::AiCodeWithdrawn)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn widening_keeps_calls_already_purged_from_usage_in_the_count(pool: PgPool) {
    let u = user(&pool).await;
    call(&pool, u, None, "a", "confirmed", -300).await;
    call(&pool, u, None, "a", "confirmed", -200).await;
    let store = PgConsentStore::new(pool.clone());
    store.withdraw(u, AiCode).await.unwrap();
    // Nothing purged yet: repeating counts nothing twice.
    record_twice(&pool, u).await;
    let both = vec![item("a", 2, &["ai_code_withdrawn"], "pending")];
    assert_eq!(items(&pool, Some(u)).await, both);

    // The usage purge removes the older call while the item is still pending.
    let purged = sqlx::query(
        "DELETE FROM ai_usage WHERE started_at = (SELECT min(started_at) FROM ai_usage)",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(purged.rows_affected(), 1);

    call(&pool, u, None, "a", "reserved", 1).await;
    let widened = vec![item("a", 3, &["ai_code_withdrawn"], "pending")];
    assert_eq!(sweep(&pool, 100).await.unwrap(), 1);
    assert_eq!(items(&pool, Some(u)).await, widened);
    // Repeating either path counts nothing twice.
    assert_eq!(sweep(&pool, 100).await.unwrap(), 0);
    store.withdraw(u, AiCode).await.unwrap();
    record_twice(&pool, u).await;
    assert_eq!(items(&pool, Some(u)).await, widened);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn items_outlive_project_and_account_deletion(pool: PgPool) {
    let u = user(&pool).await;
    let p = project(&pool, u, 1).await;
    call(&pool, u, Some(p), "a", "confirmed", -100).await;
    request_deletion(&pool, u, p).await.unwrap();
    assert!(project_deletion::complete(&pool, p).await.unwrap());
    assert_eq!(
        items(&pool, Some(u)).await,
        vec![item("a", 1, &["project_deleted"], "pending")]
    );

    let q = project(&pool, u, 2).await;
    call(&pool, u, Some(q), "a", "confirmed", -50).await;
    account_deletion::begin(&pool, u).await.unwrap();
    account_deletion::run_until(&pool, u, Step::Withdraw)
        .await
        .unwrap();
    // Started between the withdrawal and the job cancellation.
    call(&pool, u, Some(q), "a", "reserved", 1).await;
    account_deletion::finish(&pool, u).await.unwrap();

    let gone = items(&pool, None).await;
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0].count, 3);
    assert_eq!(
        gone[0].triggers,
        ["project_deleted", "ai_code_withdrawn", "account_deleted"]
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn status_only_moves_forward_with_a_matching_outcome(pool: PgPool) {
    let u = user(&pool).await;
    call(&pool, u, None, "a", "confirmed", -10).await;
    PgConsentStore::new(pool.clone())
        .withdraw(u, AiCode)
        .await
        .unwrap();
    let set = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(sql)
                .execute(&pool)
                .await
                .map(|done| done.rows_affected())
        }
    };
    assert!(
        set("UPDATE ai_provider_deletion_requests SET status = 'requested'")
            .await
            .is_err()
    );
    assert!(
        set(
            "UPDATE ai_provider_deletion_requests SET status = 'completed',
             requested_at = now(), resolved_at = now(), outcome = 'provider_confirmed'"
        )
        .await
        .is_err(),
        "skips requested"
    );
    set("UPDATE ai_provider_deletion_requests SET status = 'requested', requested_at = now()")
        .await
        .unwrap();
    assert!(
        set("UPDATE ai_provider_deletion_requests SET call_count = 9")
            .await
            .is_err()
    );
    assert!(
        set("UPDATE ai_provider_deletion_requests SET status = 'pending', requested_at = NULL")
            .await
            .is_err()
    );
    assert!(
        set(
            "UPDATE ai_provider_deletion_requests SET status = 'completed', resolved_at = now(),
             outcome = 'provider_refused'"
        )
        .await
        .is_err()
    );
    assert!(
        set(
            "UPDATE ai_provider_deletion_requests SET status = 'refused', resolved_at = now(),
             outcome = 'provider_confirmed'"
        )
        .await
        .is_err()
    );
    set(
        "UPDATE ai_provider_deletion_requests SET status = 'refused', resolved_at = now(),
         outcome = 'provider_unidentifiable'",
    )
    .await
    .unwrap();
    assert!(
        set(
            "UPDATE ai_provider_deletion_requests SET status = 'completed',
             outcome = 'provider_confirmed'"
        )
        .await
        .is_err()
    );
}
