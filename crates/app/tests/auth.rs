//! Login flow end to end: real router and database, fake GitHub.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::{Body, to_bytes};
use axum::extract::{Form, State};
use axum::http::{HeaderMap, Request, Response, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::github_oauth::{Endpoints, OAuthApp, http_client};
use unfolding_adapters::sessions::Policy;
use unfolding_app::auth::{AuthState, SESSION_COOKIE, STATE_COOKIE};
use unfolding_app::http::router_with_auth;

const WEB: &str = "http://127.0.0.1:3000";

#[derive(Clone, Default)]
struct Fake {
    token_calls: Arc<AtomicUsize>,
}

async fn token(State(f): State<Fake>, Form(form): Form<HashMap<String, String>>) -> Json<Value> {
    f.token_calls.fetch_add(1, Ordering::SeqCst);
    match form.get("code").map(String::as_str) {
        Some("good") => Json(json!({ "access_token": "ghu_good" })),
        _ => Json(json!({ "error": "bad_verification_code" })),
    }
}

async fn user(headers: HeaderMap) -> (StatusCode, Json<Value>) {
    if headers.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer ghu_good") {
        (StatusCode::OK, Json(json!({ "id": 42, "login": "octo" })))
    } else {
        (StatusCode::UNAUTHORIZED, Json(json!({})))
    }
}

struct Harness {
    app: Router,
    pool: PgPool,
    fake: Fake,
}

async fn harness(pool: PgPool, web_origin: &str) -> Harness {
    let fake = Fake::default();
    let github = Router::new()
        .route("/token", post(token))
        .route("/user", get(user))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, github).await.unwrap() });
    let app = router_with_auth(AuthState {
        pool: pool.clone(),
        app: OAuthApp::new(
            "Iv1.test",
            "s3cret",
            "http://127.0.0.1:3001/auth/github/callback",
        ),
        endpoints: Endpoints {
            authorize: format!("http://{addr}/authorize"),
            token: format!("http://{addr}/token"),
            user: format!("http://{addr}/user"),
        },
        http: http_client().unwrap(),
        policy: Policy::default(),
        web_origin: web_origin.into(),
        limit: unfolding_app::rate_limit::Limiter::unlimited(),
    });
    Harness { app, pool, fake }
}

async fn send(app: &Router, request: Request<Body>) -> Response<Body> {
    app.clone().oneshot(request).await.unwrap()
}

fn get_with(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut request = Request::get(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    request.body(Body::empty()).unwrap()
}

fn set_cookies(response: &Response<Body>) -> Vec<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .collect()
}

fn cookie_named(response: &Response<Body>, name: &str) -> Option<String> {
    set_cookies(response)
        .into_iter()
        .find(|c| c.starts_with(&format!("{name}=")))
}

fn value_of(set_cookie: &str) -> &str {
    set_cookie
        .split(';')
        .next()
        .unwrap()
        .split_once('=')
        .unwrap()
        .1
}

/// Runs /login and returns the `state` GitHub would echo back.
async fn begin(h: &Harness) -> String {
    let response = send(&h.app, get_with("/auth/github/login", None)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let location = response.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_owned();
    let state_cookie = cookie_named(&response, STATE_COOKIE).expect("state cookie");
    let state = value_of(&state_cookie).to_owned();
    assert!(location.contains(&format!("state={state}")), "{location}");
    assert!(location.contains("client_id=Iv1.test") && !location.contains("s3cret"));
    for attr in [
        "HttpOnly",
        "SameSite=Lax",
        "Path=/auth/github",
        "Max-Age=600",
    ] {
        assert!(state_cookie.contains(attr), "{state_cookie}");
    }
    state
}

async fn session_rows(pool: &PgPool, live_only: bool) -> i64 {
    let sql = if live_only {
        "SELECT count(*) FROM sessions WHERE revoked_at IS NULL"
    } else {
        "SELECT count(*) FROM sessions"
    };
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn login(h: &Harness) -> String {
    let state = begin(h).await;
    let response = send(
        &h.app,
        get_with(
            &format!("/auth/github/callback?code=good&state={state}"),
            Some(&format!("{STATE_COOKIE}={state}")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], format!("{WEB}/"));
    value_of(&cookie_named(&response, SESSION_COOKIE).expect("session cookie")).to_owned()
}

/// A failed login sends the browser to the web app with only a cause code.
fn assert_failure_redirect(response: &Response<Body>, cause: &str) {
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response.headers()[header::LOCATION],
        format!("{WEB}/?login={cause}").as_str()
    );
    assert!(cookie_named(response, SESSION_COOKIE).is_none());
}

async fn body_json(response: Response<Body>) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn full_login_creates_a_user_a_protected_cookie_and_a_working_session(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let state = begin(&h).await;
    let response = send(
        &h.app,
        get_with(
            &format!("/auth/github/callback?code=good&state={state}"),
            Some(&format!("{STATE_COOKIE}={state}")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let session = cookie_named(&response, SESSION_COOKIE).unwrap();
    for attr in ["HttpOnly", "SameSite=Lax", "Path=/", "Max-Age=2592000"] {
        assert!(session.contains(attr), "{session}");
    }
    assert!(
        !session.contains("Secure"),
        "http origin has no Secure attribute"
    );
    let spent = cookie_named(&response, STATE_COOKIE).unwrap();
    assert!(
        spent.contains("Max-Age=0"),
        "state cookie is single-use: {spent}"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");

    let me = send(
        &h.app,
        get_with(
            "/auth/session",
            Some(&format!("{SESSION_COOKIE}={}", value_of(&session))),
        ),
    )
    .await;
    assert_eq!(me.status(), StatusCode::OK);
    let body = body_json(me).await;
    let user_id: String =
        sqlx::query_scalar("SELECT user_id::text FROM github_identities WHERE github_user_id = 42")
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(body["user_id"], user_id);
    assert_eq!(
        body["login"], "octo",
        "display name comes from the identity"
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn https_origin_marks_every_cookie_secure(pool: PgPool) {
    let web = "https://app.example";
    let h = harness(pool, web).await;
    let response = send(&h.app, get_with("/auth/github/login", None)).await;
    let state_cookie = cookie_named(&response, STATE_COOKIE).unwrap();
    assert!(state_cookie.contains("; Secure"), "{state_cookie}");
    let state = value_of(&state_cookie).to_owned();

    let response = send(
        &h.app,
        get_with(
            &format!("/auth/github/callback?code=good&state={state}"),
            Some(&format!("{STATE_COOKIE}={state}")),
        ),
    )
    .await;
    assert_eq!(response.headers()[header::LOCATION], format!("{web}/"));
    let session = cookie_named(&response, SESSION_COOKIE).unwrap();
    assert!(session.contains("; Secure"), "{session}");
    assert!(
        cookie_named(&response, STATE_COOKIE)
            .unwrap()
            .contains("; Secure")
    );

    let response = send(&h.app, logout(Some(web), value_of(&session))).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        cookie_named(&response, SESSION_COOKIE)
            .unwrap()
            .contains("; Secure")
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn malformed_callback_query_redirects_as_invalid_and_spends_the_state(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let state = begin(&h).await;
    for uri in [
        format!("/auth/github/callback?code=a&code=b&state={state}"),
        format!("/auth/github/callback?code=a&state={state}&state={state}"),
    ] {
        let response = send(
            &h.app,
            get_with(&uri, Some(&format!("{STATE_COOKIE}={state}"))),
        )
        .await;
        assert_failure_redirect(&response, "invalid");
        assert!(
            cookie_named(&response, STATE_COOKIE)
                .unwrap()
                .contains("Max-Age=0")
        );
    }
    assert_eq!(h.fake.token_calls.load(Ordering::SeqCst), 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn bad_state_never_reaches_github_or_creates_a_session(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let state = begin(&h).await;
    let cases = [
        // cookie missing, query state wrong, code missing, state missing
        (
            format!("/auth/github/callback?code=good&state={state}"),
            None,
        ),
        (
            "/auth/github/callback?code=good&state=forged".to_owned(),
            Some(format!("{STATE_COOKIE}={state}")),
        ),
        (
            format!("/auth/github/callback?state={state}"),
            Some(format!("{STATE_COOKIE}={state}")),
        ),
        (
            "/auth/github/callback?code=good".to_owned(),
            Some(format!("{STATE_COOKIE}={state}")),
        ),
    ];
    for (uri, cookie) in cases {
        let response = send(&h.app, get_with(&uri, cookie.as_deref())).await;
        assert_failure_redirect(&response, "invalid");
        assert!(cookie_named(&response, SESSION_COOKIE).is_none());
        assert!(
            cookie_named(&response, STATE_COOKIE)
                .unwrap()
                .contains("Max-Age=0")
        );
    }
    assert_eq!(h.fake.token_calls.load(Ordering::SeqCst), 0);
    assert_eq!(session_rows(&h.pool, false).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn rejected_code_redirects_as_rejected_and_leaves_no_session(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let state = begin(&h).await;
    let response = send(
        &h.app,
        get_with(
            &format!("/auth/github/callback?code=stale&state={state}"),
            Some(&format!("{STATE_COOKIE}={state}")),
        ),
    )
    .await;
    assert_failure_redirect(&response, "rejected");
    assert!(cookie_named(&response, SESSION_COOKIE).is_none());
    assert!(
        cookie_named(&response, STATE_COOKIE)
            .unwrap()
            .contains("Max-Age=0"),
        "a failed exchange still spends the state cookie"
    );
    assert_eq!(session_rows(&h.pool, false).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn declined_authorization_redirects_as_cancelled_only_with_a_valid_state(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let state = begin(&h).await;
    let cookie = format!("{STATE_COOKIE}={state}");
    let declined = send(
        &h.app,
        get_with(
            &format!("/auth/github/callback?error=access_denied&state={state}"),
            Some(&cookie),
        ),
    )
    .await;
    assert_failure_redirect(&declined, "cancelled");
    assert!(
        cookie_named(&declined, STATE_COOKIE)
            .unwrap()
            .contains("Max-Age=0")
    );
    // Another provider error is not a user decision.
    let other = send(
        &h.app,
        get_with(
            &format!("/auth/github/callback?error=server_error&state={state}"),
            Some(&cookie),
        ),
    )
    .await;
    assert_failure_redirect(&other, "rejected");
    // A forged callback cannot claim the user cancelled.
    let forged = send(
        &h.app,
        get_with(
            "/auth/github/callback?error=access_denied&state=forged",
            Some(&cookie),
        ),
    )
    .await;
    assert_failure_redirect(&forged, "invalid");
    assert_eq!(h.fake.token_calls.load(Ordering::SeqCst), 0);
    assert_eq!(session_rows(&h.pool, false).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn logging_in_again_replaces_a_planted_or_old_session(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let first = login(&h).await;
    let state = begin(&h).await;
    let response = send(
        &h.app,
        get_with(
            &format!("/auth/github/callback?code=good&state={state}"),
            Some(&format!("{STATE_COOKIE}={state}; {SESSION_COOKIE}={first}")),
        ),
    )
    .await;
    let second = value_of(&cookie_named(&response, SESSION_COOKIE).unwrap()).to_owned();
    assert_ne!(first, second, "a fresh token is issued on every login");
    let old = send(
        &h.app,
        get_with("/auth/session", Some(&format!("{SESSION_COOKIE}={first}"))),
    )
    .await;
    assert_eq!(old.status(), StatusCode::UNAUTHORIZED);
    let new = send(
        &h.app,
        get_with("/auth/session", Some(&format!("{SESSION_COOKIE}={second}"))),
    )
    .await;
    assert_eq!(new.status(), StatusCode::OK);
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(users, 1, "same GitHub account, same user");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn session_endpoint_requires_a_live_cookie(pool: PgPool) {
    let h = harness(pool, WEB).await;
    for cookie in [
        None,
        Some("unfolding_session=nope"),
        Some("unfolding_session="),
    ] {
        let response = send(&h.app, get_with("/auth/session", cookie)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{cookie:?}");
    }
}

fn logout(origin: Option<&str>, session: &str) -> Request<Body> {
    let mut request =
        Request::post("/auth/logout").header(header::COOKIE, format!("{SESSION_COOKIE}={session}"));
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    request.body(Body::empty()).unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn logout_needs_the_web_origin_and_then_ends_the_session(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let session = login(&h).await;

    for origin in [
        None,
        Some("https://evil.example"),
        Some("http://127.0.0.1:3000.evil.example"),
    ] {
        let response = send(&h.app, logout(origin, &session)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin:?}");
    }
    assert_eq!(
        session_rows(&h.pool, true).await,
        1,
        "cross-site logout changed nothing"
    );

    let response = send(&h.app, logout(Some(WEB), &session)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        cookie_named(&response, SESSION_COOKIE)
            .unwrap()
            .contains("Max-Age=0")
    );
    let after = send(
        &h.app,
        get_with(
            "/auth/session",
            Some(&format!("{SESSION_COOKIE}={session}")),
        ),
    )
    .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn health_and_request_ids_still_work_with_auth_mounted(pool: PgPool) {
    let h = harness(pool, WEB).await;
    let response = send(&h.app, get_with("/health", None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = send(&h.app, get_with("/auth/session", None)).await;
    assert!(response.headers().contains_key("x-request-id"));
}
