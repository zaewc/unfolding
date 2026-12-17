//! GitHub install, setup and reauthorize callbacks with the real router and database
//! (#282). GitHub is a local synthetic fixture; no live calls.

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
    app_at(pool, "http://127.0.0.1:9")
}

fn app_at(pool: &PgPool, github: &str) -> axum::Router {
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
        endpoints: Endpoints {
            authorize: Endpoints::default().authorize,
            token: format!("{github}/token"),
            user: format!("{github}/user"),
        },
        http: unfolding_adapters::github_oauth::http_client().unwrap(),
        api_base: github.into(),
        scope: (10, "development"),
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

/// Synthetic GitHub: user 40 can see installations 20 (personal) and 22 (organization 30).
async fn github() -> String {
    use axum::{
        Json,
        routing::{get, post},
    };
    use serde_json::json;
    let fixture = axum::Router::new()
        .route(
            "/token",
            post(|body: String| async move {
                Json(if body.contains("code=good") {
                    json!({"access_token": "user-token"})
                } else {
                    json!({"error": "bad_verification_code"})
                })
            }),
        )
        .route("/user", get(|| async { Json(json!({"id": 40})) }))
        .route(
            "/user/installations",
            get(|| async {
                Json(json!({"installations": [
                {"id": 20, "app_id": 10, "suspended_at": null},
                {"id": 22, "app_id": 10, "suspended_at": null}]}))
            }),
        )
        .route(
            "/user/installations/{id}/repositories",
            get(|| async { Json(json!({"repositories": [{"id": 100}]})) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, fixture).await.unwrap() });
    base
}

/// A signed-webhook observation as #280 stores it.
async fn webhook(pool: &PgPool, installation: i64, account: (i64, &str), read: bool) {
    let delivery = format!("d-{installation}-{}", uuid_suffix());
    sqlx::query(
        "INSERT INTO development_events (provider, delivery_id, event_type, installation_id)
                 VALUES ('github', $1, 'installation', $2)",
    )
    .bind(&delivery)
    .bind(installation)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO github_installation_events (delivery_id, app_id, environment, installation_id, observation)
                 VALUES ($1, 10, 'development', $2, $3)")
        .bind(&delivery).bind(installation)
        .bind(serde_json::json!({"action": "created", "account_id": account.0, "account_type": account.1,
            "repository_selection": "all", "contents_read": read, "metadata_read": read,
            "repositories_added": [], "repositories_removed": [], "repositories": []}))
        .execute(pool).await.unwrap();
}

/// Install, setup with `installation`, and the reauthorize state from the authorize URL.
async fn reauthorize_state(app: &axum::Router, cookie: &str, installation: i64) -> String {
    let state = start(app, cookie).await;
    let uri = format!(
        "/integrations/github/setup?installation_id={installation}&setup_action=install&state={state}"
    );
    let (_, location) = call(app, "GET", &uri, Some(cookie), None).await;
    location
        .rsplit_once("state=")
        .expect("authorize URL")
        .1
        .to_owned()
}

async fn active_links(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM github_integrations WHERE status = 'active'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn reauthorize_binds_only_verified_installations_of_the_signed_in_user(pool: PgPool) {
    let app = app_at(&pool, &github().await);
    let user = unfolding_adapters::identities::user_for_github(&pool, 40, "octo")
        .await
        .unwrap();
    let cookie = session(&pool, Some(user)).await;
    let other_session = session(&pool, Some(user)).await;
    let back = |state: &str, code: &str| {
        format!("/integrations/github/reauthorize?code={code}&state={state}")
    };

    // Callback before the webhook: nothing bound, the user is told to check again (#552).
    let state = reauthorize_state(&app, &cookie, 20).await;
    assert_eq!(
        call(&app, "GET", &back(&state, "good"), Some(&cookie), None)
            .await
            .1,
        result("syncing")
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM github_integrations")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );

    webhook(&pool, 20, (40, "User"), true).await;
    webhook(&pool, 21, (41, "User"), true).await;
    webhook(&pool, 22, (30, "Organization"), true).await;
    // Spoofed: installation 21 exists but is not one the user can access on GitHub.
    let state = reauthorize_state(&app, &cookie, 21).await;
    assert_eq!(
        call(&app, "GET", &back(&state, "good"), Some(&cookie), None)
            .await
            .1,
        result("invalid")
    );
    // Wrong session, rejected code, declined consent and replay never bind.
    let state = reauthorize_state(&app, &cookie, 20).await;
    assert_eq!(
        call(
            &app,
            "GET",
            &back(&state, "good"),
            Some(&other_session),
            None
        )
        .await
        .1,
        result("invalid")
    );
    assert_eq!(
        call(&app, "GET", &back(&state, "bad"), Some(&cookie), None)
            .await
            .1,
        result("invalid")
    );
    assert_eq!(
        call(&app, "GET", &back(&state, "good"), Some(&cookie), None)
            .await
            .1,
        result("invalid"),
        "spent"
    );
    let state = reauthorize_state(&app, &cookie, 20).await;
    let declined = format!("/integrations/github/reauthorize?error=access_denied&state={state}");
    assert_eq!(
        call(&app, "GET", &declined, Some(&cookie), None).await.1,
        result("cancelled")
    );
    assert_eq!(active_links(&pool).await, 0);

    for installation in [20, 22] {
        let state = reauthorize_state(&app, &cookie, installation).await;
        let (status, location) =
            call(&app, "GET", &back(&state, "good"), Some(&cookie), None).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let id = location
            .strip_prefix(&format!("{}&integration=", result("connected")))
            .expect("connected");
        let owner: sqlx::types::Uuid = sqlx::query_scalar(
            "SELECT user_id FROM github_integrations WHERE id = $1::uuid AND status = 'active'",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(owner, user);
        assert!(!location.contains("user-token") && !location.contains("good"));
    }
    assert_eq!(active_links(&pool).await, 2);
    // Connecting an active link again re-verifies it, refreshing the #284 access snapshot.
    sqlx::query("UPDATE github_integrations SET verified_at = now() - interval '1 hour'")
        .execute(&pool)
        .await
        .unwrap();
    let state = reauthorize_state(&app, &cookie, 20).await;
    let (_, location) = call(&app, "GET", &back(&state, "good"), Some(&cookie), None).await;
    assert!(location.starts_with(&result("connected")));
    let fresh: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM github_integrations WHERE verified_at > now() - interval '1 minute'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((fresh, active_links(&pool).await), (1, 2));
}

fn uuid_suffix() -> String {
    sqlx::types::Uuid::new_v4().simple().to_string()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn later_grants_connect_and_reductions_never_break_an_active_row(pool: PgPool) {
    use unfolding_adapters::github_integrations::{
        installation_from_webhook, verified_installation,
    };
    let app = app_at(&pool, &github().await);
    let user = unfolding_adapters::identities::user_for_github(&pool, 40, "octo")
        .await
        .unwrap();
    let cookie = session(&pool, Some(user)).await;
    let connect = async |app: &axum::Router| {
        let state = reauthorize_state(app, &cookie, 20).await;
        let uri = format!("/integrations/github/reauthorize?code=good&state={state}");
        call(app, "GET", &uri, Some(&cookie), None).await.1
    };
    webhook(&pool, 20, (40, "User"), false).await;
    assert_eq!(connect(&app).await, result("invalid"), "no read access yet");
    webhook(&pool, 20, (40, "User"), true).await;
    let location = connect(&app).await;
    let id = location
        .rsplit_once("integration=")
        .expect("connected")
        .1
        .parse()
        .unwrap();
    webhook(&pool, 20, (40, "User"), false).await;
    assert!(
        installation_from_webhook(&pool, (10, "development"), 20)
            .await
            .unwrap()
            .is_some()
    );
    // Kept active until #287; the installation token still cannot read without the grant.
    assert!(
        verified_installation(&pool, user, id)
            .await
            .unwrap()
            .is_some()
    );
}

/// Location and the `unfolding_reconnect` cookie value (empty when cleared) of a GET.
async fn get_with_retry_cookie(
    app: &axum::Router,
    uri: &str,
    cookies: &str,
) -> (String, Option<String>) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::COOKIE, cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let location = response.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_owned();
    let retry = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|c| c.strip_prefix("unfolding_reconnect="))
        .map(|rest| {
            assert!(rest.contains("HttpOnly") && rest.contains("Path=/integrations/github"));
            rest.split(';').next().unwrap().to_owned()
        });
    (location, retry)
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_late_webhook_can_be_finished_by_reconnecting_without_the_install_page(pool: PgPool) {
    let app = app_at(&pool, &github().await);
    let user = unfolding_adapters::identities::user_for_github(&pool, 40, "octo")
        .await
        .unwrap();
    let cookie = session(&pool, Some(user)).await;
    let back = |state: &str| format!("/integrations/github/reauthorize?code=good&state={state}");

    // The authorization comes back first: nothing is created and a retry state is kept.
    let state = reauthorize_state(&app, &cookie, 20).await;
    let (location, retry) = get_with_retry_cookie(&app, &back(&state), &cookie).await;
    assert_eq!(location, result("syncing"));
    let retry = retry.expect("a retry state is remembered");
    assert!(!retry.is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM github_integrations")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );

    // No cookie, or no session: nothing to continue.
    let (nothing, cleared) =
        get_with_retry_cookie(&app, "/integrations/github/reconnect", &cookie).await;
    assert_eq!(nothing, result("invalid"));
    assert_eq!(cleared.as_deref(), Some(""));
    let stranger = session(&pool, None).await;
    let (location, _) = get_with_retry_cookie(
        &app,
        "/integrations/github/reconnect",
        &format!("{stranger}; unfolding_reconnect={retry}"),
    )
    .await;
    assert!(location.starts_with("https://github.com/login/oauth/authorize"));
    // ... and another user's session cannot spend it: the callback says invalid.
    let (location, _) = get_with_retry_cookie(
        &app,
        &format!("/integrations/github/reauthorize?code=good&state={retry}"),
        &stranger,
    )
    .await;
    assert_eq!(location, result("invalid"));

    // The webhook arrives later; the same user continues from the remembered state.
    webhook(&pool, 20, (40, "User"), true).await;
    let (location, cleared) = get_with_retry_cookie(
        &app,
        "/integrations/github/reconnect",
        &format!("{cookie}; unfolding_reconnect={retry}"),
    )
    .await;
    assert_eq!(cleared.as_deref(), Some(""));
    let state = location
        .rsplit_once("state=")
        .expect("authorize URL")
        .1
        .to_owned();
    assert_eq!(state, retry);
    let (location, cleared) = get_with_retry_cookie(&app, &back(&state), &cookie).await;
    assert!(location.starts_with(&result("connected")), "{location}");
    assert_eq!(cleared.as_deref(), Some(""));
    assert_eq!(active_links(&pool).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_remembered_installation_the_user_cannot_see_is_still_invalid(pool: PgPool) {
    let app = app_at(&pool, &github().await);
    let user = unfolding_adapters::identities::user_for_github(&pool, 40, "octo")
        .await
        .unwrap();
    let cookie = session(&pool, Some(user)).await;
    // Installation 21 is forged: GitHub does not list it for this user.
    let state = reauthorize_state(&app, &cookie, 21).await;
    let back = |state: &str| format!("/integrations/github/reauthorize?code=good&state={state}");
    let (_, retry) = get_with_retry_cookie(&app, &back(&state), &cookie).await;
    let retry = retry.unwrap();
    webhook(&pool, 21, (41, "User"), true).await;
    let (location, _) = get_with_retry_cookie(&app, &back(&retry), &cookie).await;
    assert_eq!(location, result("invalid"));
    assert_eq!(active_links(&pool).await, 0);
}
