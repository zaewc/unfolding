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

fn app(pool: &PgPool) -> axum::Router {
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
