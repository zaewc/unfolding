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
