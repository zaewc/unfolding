//! GitHub disconnect endpoint with the real router and database (#34).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use sqlx::PgPool;
use sqlx::types::Uuid;
use tower::ServiceExt;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::github_disconnect::{DisconnectState, routes};
use unfolding_app::http::router_with;

const WEB: &str = "http://127.0.0.1:3000";
const PATH: &str = "/integrations/github/disconnect";

fn app(pool: &PgPool) -> axum::Router {
    router_with(routes(DisconnectState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
    }))
}

async fn signed_in(pool: &PgPool) -> (Uuid, String) {
    let user: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO github_credentials (user_id, key_id, wrapped_key, ciphertext)
         VALUES ($1, 'k1', '\\x01', '\\x02')",
    )
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    (user, format!("unfolding_session={}", issued.token))
}

async fn call(
    app: &axum::Router,
    cookie: Option<&str>,
    origin: Option<&str>,
) -> (StatusCode, Option<String>) {
    let mut request = Request::builder().method("POST").uri(PATH);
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
    let set_cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().to_owned());
    (response.status(), set_cookie)
}

async fn credentials(pool: &PgPool, user: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM github_credentials WHERE user_id = $1")
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn requires_a_session_and_the_web_origin(pool: PgPool) {
    let app = app(&pool);
    let (user, cookie) = signed_in(&pool).await;
    assert_eq!(
        call(&app, None, Some(WEB)).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, Some(&cookie), None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, Some(&cookie), Some("https://evil.example"))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(credentials(&pool, user).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn disconnects_only_the_signed_in_user_and_ends_the_session(pool: PgPool) {
    let app = app(&pool);
    let (user, cookie) = signed_in(&pool).await;
    let (other, other_cookie) = signed_in(&pool).await;

    let (status, set_cookie) = call(&app, Some(&cookie), Some(WEB)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(set_cookie.unwrap().contains("Max-Age=0"));
    assert_eq!(credentials(&pool, user).await, 0);
    assert_eq!(credentials(&pool, other).await, 1);

    // The old session no longer authenticates; the other user's still does.
    assert_eq!(
        call(&app, Some(&cookie), Some(WEB)).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, _) = call(&app, Some(&other_cookie), Some(WEB)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

async fn link(pool: &PgPool, user: Uuid, installation: i64, status: &str, account: &str) -> Uuid {
    let row: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations
           (app_id, environment, installation_id, account_id, account_type, repository_selection,
            contents_read, metadata_read, status, verified_at)
         VALUES (1, 'development', $1, $1, $2, 'selected', true, true, 'active', now()) RETURNING id",
    )
    .bind(installation)
    .bind(account)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status, verified_at)
         VALUES ($1, $2, $3, $4, CASE WHEN $4 = 'active' THEN now() END) RETURNING id",
    )
    .bind(user)
    .bind(row)
    .bind(installation)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn list(app: &axum::Router, cookie: Option<&str>) -> (StatusCode, Option<String>, String) {
    let mut request = Request::builder().method("GET").uri("/integrations/github");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let cache = response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, cache, String::from_utf8(bytes.to_vec()).unwrap())
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn lists_only_the_signed_in_users_connected_integrations(pool: PgPool) {
    let app = app(&pool);
    let (user, cookie) = signed_in(&pool).await;
    let (other, _) = signed_in(&pool).await;
    let mine = link(&pool, user, 11, "active", "User").await;
    link(&pool, user, 12, "disconnected", "User").await;
    let theirs = link(&pool, other, 13, "active", "Organization").await;

    assert_eq!(list(&app, None).await.0, StatusCode::UNAUTHORIZED);

    let (status, cache, body) = list(&app, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cache.as_deref(), Some("no-store"));
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    let items = json["integrations"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["integration_id"], mine.to_string());
    assert_eq!(items[0]["status"], "active");
    assert_eq!(items[0]["account_type"], "User");
    assert_eq!(items[0]["repository_selection"], "selected");
    assert!(!body.contains(&theirs.to_string()));
    assert!(!body.contains("installation_id"));
}
