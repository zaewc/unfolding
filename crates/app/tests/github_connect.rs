//! GitHub install start and setup callback with the real router and database (#282 A).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::github_oauth::{Endpoints, OAuthApp};
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::github_connect::{ConnectState, routes};
use unfolding_app::http::router_with;

const WEB: &str = "http://127.0.0.1:3000";

fn app(pool: &PgPool) -> axum::Router {
    router_with(routes(ConnectState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        app_slug: "unfolding-dev".into(),
        reauthorize: OAuthApp::new(
            "Iv1.test",
            "hunter2",
            "http://api/integrations/github/reauthorize",
        ),
        endpoints: Endpoints::default(),
    }))
}

async fn session(pool: &PgPool, user: Option<sqlx::types::Uuid>) -> String {
    let user = match user {
        Some(user) => user,
        None => sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap(),
    };
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    format!("unfolding_session={}", issued.token)
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    origin: Option<&str>,
) -> (StatusCode, String) {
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
    if response.status() == StatusCode::SEE_OTHER {
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }
    let location = response
        .headers()
        .get(header::LOCATION)
        .map_or("", |v| v.to_str().unwrap())
        .to_owned();
    (response.status(), location)
}

async fn start(app: &axum::Router, cookie: &str) -> String {
    let (status, location) = call(
        app,
        "POST",
        "/integrations/github/install",
        Some(cookie),
        Some(WEB),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let state = location
        .strip_prefix("https://github.com/apps/unfolding-dev/installations/new?state=")
        .expect("fixed install URL");
    assert_eq!(state.len(), 43);
    state.to_owned()
}

fn result(code: &str) -> String {
    format!("{WEB}/connect/github?result={code}")
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn install_requires_the_web_origin_and_a_session(pool: PgPool) {
    let app = app(&pool);
    let cookie = session(&pool, None).await;
    let uri = "/integrations/github/install";
    assert_eq!(
        call(&app, "POST", uri, Some(&cookie), None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            "POST",
            uri,
            Some(&cookie),
            Some("https://evil.example")
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, "POST", uri, None, Some(WEB)).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, "POST", uri, Some("unfolding_session=nope"), Some(WEB))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let state = start(&app, &cookie).await;
    let stored: Vec<u8> = sqlx::query_scalar("SELECT state_hash FROM github_connection_states")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_ne!(stored, state.as_bytes(), "only the hash is stored");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn setup_rejects_bad_states_without_spending_the_real_one(pool: PgPool) {
    let app = app(&pool);
    let cookie = session(&pool, None).await;
    let user = sqlx::query_scalar("SELECT user_id FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    let other_session = session(&pool, Some(user)).await;
    let other_user = session(&pool, None).await;
    let state = start(&app, &cookie).await;
    let with = |state: &str| {
        format!("/integrations/github/setup?installation_id=7&setup_action=install&state={state}")
    };
    for (uri, cookie) in [
        (
            "/integrations/github/setup?installation_id=7&setup_action=install".to_owned(),
            Some(cookie.as_str()),
        ),
        (with("wrong"), Some(&cookie)),
        (with(&state), None),
        (with(&state), Some(&other_session)),
        (with(&state), Some(&other_user)),
        (
            format!("/integrations/github/setup?installation_id=x&state={state}"),
            Some(&cookie),
        ),
    ] {
        assert_eq!(
            call(&app, "GET", &uri, cookie, None).await,
            (StatusCode::SEE_OTHER, result("invalid")),
            "{uri}"
        );
    }
    // Still live for its own session: spent once, then a replay is refused.
    let (status, location) = call(&app, "GET", &with(&state), Some(&cookie), None).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(location.starts_with("https://github.com/login/oauth/authorize?client_id=Iv1.test"));
    assert!(
        location.contains("redirect_uri=http%3A%2F%2Fapi%2Fintegrations%2Fgithub%2Freauthorize")
    );
    assert!(!location.contains(&state) && !location.contains("hunter2"));
    assert_eq!(
        call(&app, "GET", &with(&state), Some(&cookie), None)
            .await
            .1,
        result("invalid")
    );
    let carried: (Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT max(installation_id) FILTER (WHERE purpose = 'reauthorize'),
                count(*) FILTER (WHERE purpose = 'install' AND consumed_at IS NOT NULL)
         FROM github_connection_states",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(carried, (Some(7), Some(1)));
    let bound: i64 = sqlx::query_scalar("SELECT count(*) FROM github_integrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(bound, 0, "setup never binds an Integration");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn setup_maps_expired_pending_and_cancelled_to_fixed_results(pool: PgPool) {
    let app = app(&pool);
    let cookie = session(&pool, None).await;
    let expired = start(&app, &cookie).await;
    sqlx::query("UPDATE github_connection_states SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    for (query, code) in [
        (
            format!("installation_id=7&setup_action=install&state={expired}"),
            "invalid",
        ),
        (
            format!("setup_action=request&state={}", start(&app, &cookie).await),
            "pending",
        ),
        (format!("state={}", start(&app, &cookie).await), "cancelled"),
        (
            format!(
                "installation_id=7&setup_action=delete&state={}",
                start(&app, &cookie).await
            ),
            "invalid",
        ),
    ] {
        let uri = format!("/integrations/github/setup?{query}");
        assert_eq!(
            call(&app, "GET", &uri, Some(&cookie), None).await,
            (StatusCode::SEE_OTHER, result(code)),
            "{query}"
        );
    }
}
