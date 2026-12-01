//! Account deletion endpoint with the real router and database (#256).

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use sqlx::PgPool;
use sqlx::types::Uuid;
use tower::ServiceExt;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::account::{DeletionState, routes};
use unfolding_app::consent::{ConsentState, Gate, routes as consent_routes};
use unfolding_app::http::router_with;

const WEB: &str = "http://127.0.0.1:3000";

fn app(pool: &PgPool) -> axum::Router {
    router_with(
        routes(DeletionState {
            pool: pool.clone(),
            policy: Policy::default(),
            web_origin: WEB.into(),
        })
        .merge(consent_routes(ConsentState {
            pool: pool.clone(),
            policy: Policy::default(),
            web_origin: WEB.into(),
            gate: Gate::default(),
        })),
    )
}

async fn signed_in(pool: &PgPool) -> (Uuid, String) {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    (user, format!("unfolding_session={}", issued.token))
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    origin: Option<&str>,
) -> (StatusCode, Option<String>, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let set_cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        set_cookie,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn requires_a_session_and_the_web_origin(pool: PgPool) {
    let app = app(&pool);
    let (user, cookie) = signed_in(&pool).await;
    let (status, ..) = call(&app, "DELETE", "/account", None, Some(WEB)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, ..) = call(&app, "DELETE", "/account", Some(&cookie), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, ..) = call(
        &app,
        "DELETE",
        "/account",
        Some(&cookie),
        Some("https://evil.example"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let exists: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(exists, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn deletes_only_the_signed_in_user_and_locks_their_routes(pool: PgPool) {
    let app = app(&pool);
    let (user, cookie) = signed_in(&pool).await;
    let (other, other_cookie) = signed_in(&pool).await;

    let (status, set_cookie, _) = call(&app, "DELETE", "/account", Some(&cookie), Some(WEB)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(set_cookie.unwrap().contains("Max-Age=0"));

    let (status, ..) = call(&app, "GET", "/consents", Some(&cookie), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, ..) = call(&app, "GET", "/consents", Some(&other_cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let rows: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows, [other]);
    let tombstones: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM deleted_accounts")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(tombstones, [user]);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_failed_step_leaves_the_account_blocked_for_the_sweeper(pool: PgPool) {
    let app = app(&pool);
    let (user, cookie) = signed_in(&pool).await;
    sqlx::raw_sql(
        "CREATE FUNCTION boom() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'boom'; END; $$;
         CREATE TRIGGER boom BEFORE DELETE ON users FOR EACH ROW EXECUTE FUNCTION boom();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _, body) = call(&app, "DELETE", "/account", Some(&cookie), Some(WEB)).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["state"], "blocked");
    let (status, ..) = call(&app, "GET", "/consents", Some(&cookie), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    sqlx::raw_sql("DROP TRIGGER boom ON users")
        .execute(&pool)
        .await
        .unwrap();
    let swept = unfolding_adapters::account_deletion::sweep(&pool, 10)
        .await
        .unwrap();
    assert_eq!(swept, (1, 0));
    assert_eq!(
        unfolding_adapters::account_deletion::state(&pool, user)
            .await
            .unwrap(),
        unfolding_adapters::account_deletion::AccountState::Deleted
    );
}
