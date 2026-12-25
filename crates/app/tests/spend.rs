//! Operator view of AI spend with the real router and database (#461).

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::types::Uuid;
use tower::ServiceExt;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::http::router_with;
use unfolding_app::spend::{SpendState, routes};

const OPERATOR: i64 = 1001;
const RANGE: &str = "/ai/spend?from=2026-12-09&to=2026-12-10";

/// The router as the server runs it: every request has a peer address.
fn app(pool: &PgPool) -> axum::Router {
    let address = std::net::SocketAddr::from(([192, 0, 2, 7], 443));
    app_without_peer(pool).layer(axum::Extension(axum::extract::ConnectInfo(address)))
}

fn app_without_peer(pool: &PgPool) -> axum::Router {
    router_with(routes(SpendState {
        pool: pool.clone(),
        policy: Policy::default(),
        operators: vec![OPERATOR],
    }))
}

/// A user linked to `github_user_id`, and their session cookie.
async fn signed_in(pool: &PgPool, github_user_id: i64) -> (Uuid, String) {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO github_identities (github_user_id, user_id, login) VALUES ($1, $2, 'u')",
    )
    .bind(github_user_id)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    (user, format!("unfolding_session={}", issued.token))
}

async fn get(app: &axum::Router, uri: &str, cookie: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::builder().uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Calls of `user` ($1) and system calls. `unconfirmed` rows are charged their
/// reserved estimate; `reserved` rows and the 8th (KST) fall outside the read.
/// 15:30 UTC on the 9th is 00:30 KST on the 10th.
const SEED: &str = "
INSERT INTO ai_usage (account, service, call_id, job_id, model, state, micro_credits,
                      reserved_micro_credits, settled_at, expires_at, user_id)
VALUES ('a', 'llm', 'c1', 'c1', 'm', 'confirmed', 10, 50, '2026-12-09T01:00:00Z', now(), $1),
       ('a', 'llm', 'c2', 'c2', 'm', 'unconfirmed', NULL, 40, '2026-12-09T02:00:00Z', now(), $1),
       ('a', 'llm', 'c3', 'c3', 'm', 'confirmed', 7, 7, '2026-12-09T15:30:00Z', now(), NULL),
       ('a', 'image', 'c4', 'c4', 'm', 'confirmed', 3, 3, '2026-12-10T01:00:00Z', now(), $1),
       ('a', 'llm', 'c5', 'c5', 'm', 'reserved', NULL, 99, NULL, now(), $1),
       ('a', 'llm', 'c6', 'c6', 'm', 'confirmed', 1, 1, '2026-12-08T01:00:00Z', now(), NULL)";

async fn seed(pool: &PgPool, user: Uuid) {
    sqlx::query(SEED).bind(user).execute(pool).await.unwrap();
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn only_listed_operators_can_read(pool: PgPool) {
    let app = app(&pool);
    let (other_user, other) = signed_in(&pool, 2002).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    seed(&pool, other_user).await;

    assert_eq!(get(&app, RANGE, None).await.0, StatusCode::NOT_FOUND);
    let (status, body) = get(&app, RANGE, Some(&other)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.to_string().contains("micro_credits"));
    assert_eq!(get(&app, RANGE, Some(&operator)).await.0, StatusCode::OK);
    for bad in [
        "/ai/spend?from=2026-12-10&to=2026-12-09",
        "/ai/spend?from=2026-02-30&to=2026-03-01",
        "/ai/spend?from=2025-01-01&to=2026-12-10",
        "/ai/spend?from=2026-12-09",
    ] {
        let (status, _) = get(&app, bad, Some(&operator)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn spend_is_grouped_by_kst_day_user_and_service_with_a_system_group(pool: PgPool) {
    let app = app(&pool);
    let (user, operator) = signed_in(&pool, OPERATOR).await;
    seed(&pool, user).await;

    let (status, body) = get(&app, RANGE, Some(&operator)).await;
    assert_eq!(status, StatusCode::OK);
    let user = user.to_string();
    let group = |day: &str, user: Value, service: &str, micro_credits: i64, calls: i64| {
        json!({"day": day, "user_id": user, "project_id": null, "service": service,
               "micro_credits": micro_credits, "calls": calls})
    };
    assert_eq!(
        body,
        json!({
            "from": "2026-12-09",
            "to": "2026-12-10",
            "groups": [
                group("2026-12-09", json!(user), "llm", 50, 2),
                group("2026-12-10", json!(user), "image", 3, 1),
                group("2026-12-10", Value::Null, "llm", 7, 1),
            ]
        })
    );
}

/// (operator, source, action, subjects) of every record, oldest first.
async fn records(pool: &PgPool) -> Vec<(i64, String, String, Vec<Uuid>)> {
    sqlx::query_as(
        "SELECT operator_github_user_id, host(source_address), action, subject_user_ids
           FROM operator_access_records ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn an_answer_is_recorded_first_and_a_refusal_is_not(pool: PgPool) {
    let app = app(&pool);
    let (subject, other) = signed_in(&pool, 2002).await;
    let (_, operator) = signed_in(&pool, OPERATOR).await;
    seed(&pool, subject).await;

    get(&app, RANGE, None).await;
    get(&app, RANGE, Some(&other)).await;
    get(&app, "/ai/spend?from=2026-12-09", Some(&operator)).await;
    assert_eq!(records(&pool).await, [], "nothing was read");

    assert_eq!(get(&app, RANGE, Some(&operator)).await.0, StatusCode::OK);
    let empty = "/ai/spend?from=2026-01-01&to=2026-01-02";
    assert_eq!(get(&app, empty, Some(&operator)).await.0, StatusCode::OK);
    let row = |subjects| {
        let (source, action) = ("192.0.2.7".to_owned(), "ai_spend.read".to_owned());
        (OPERATOR, source, action, subjects)
    };
    assert_eq!(records(&pool).await, [row(vec![subject]), row(vec![])]);

    // Without an address or a record there is no answer.
    let (status, _) = get(&app_without_peer(&pool), RANGE, Some(&operator)).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(records(&pool).await.len(), 2);
    sqlx::query("ALTER TABLE operator_access_records ADD CHECK (id < 0) NOT VALID")
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = get(&app, RANGE, Some(&operator)).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!body.to_string().contains("micro_credits"));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn records_stay_for_a_year_through_purges_and_account_deletion(pool: PgPool) {
    let app = app(&pool);
    let (subject, _) = signed_in(&pool, 2002).await;
    let (operator_user, operator) = signed_in(&pool, OPERATOR).await;
    seed(&pool, subject).await;
    assert_eq!(get(&app, RANGE, Some(&operator)).await.0, StatusCode::OK);
    let kept = records(&pool).await;

    unfolding_app::purge::purge_once(&pool).await;
    sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind([subject, operator_user])
        .execute(&pool)
        .await
        .unwrap();
    for change in [
        "UPDATE operator_access_records SET action = 'other'",
        "DELETE FROM operator_access_records",
        "TRUNCATE operator_access_records",
    ] {
        let error = sqlx::query(change).execute(&pool).await.unwrap_err();
        assert!(error.to_string().contains("append-only"), "{change}");
    }
    assert_eq!(records(&pool).await, kept);

    // Only rows past the year can go.
    sqlx::query(
        "INSERT INTO operator_access_records
             (operator_github_user_id, accessed_at, source_address, action, subject_user_ids)
         VALUES (1, now() - interval '1 year', '192.0.2.1', 'old', '{}'),
                (1, now() - interval '364 days', '192.0.2.1', 'recent', '{}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (action, removed) in [("old", true), ("recent", false)] {
        let delete = sqlx::query("DELETE FROM operator_access_records WHERE action = $1")
            .bind(action)
            .execute(&pool)
            .await;
        assert_eq!(delete.is_ok(), removed, "{action}");
    }
}
