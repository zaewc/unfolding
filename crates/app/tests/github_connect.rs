//! GitHub install start and setup callback with the real router and database (#282 A).

use axum::http::{Request, StatusCode, header};
use axum::{
    Json, Router,
    body::Body,
    extract::Path,
    routing::{get, post},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_adapters::{
    github_oauth::{self, Endpoints, OAuthApp},
    github_user_access::Verifier,
    identities,
    installation_events::InstallationEvent,
};
use unfolding_app::github_connect::{ConnectState, routes};
use unfolding_app::http::router_with;

const WEB: &str = "http://127.0.0.1:3000";

fn app(pool: &PgPool) -> axum::Router {
    let http = github_oauth::http_client().unwrap();
    let verifier = Verifier::new(http.clone(), "http://127.0.0.1:9".into());
    app_with(pool, http, Endpoints::default(), verifier)
}

fn app_with(
    pool: &PgPool,
    http: github_oauth::HttpClient,
    endpoints: Endpoints,
    verifier: Verifier,
) -> axum::Router {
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
        endpoints,
        http,
        verifier,
        installation_scope: Some((10, "development")),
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

async fn reauthorize_state(app: &axum::Router, cookie: &str, installation_id: i64) -> String {
    let install_state = start(app, cookie).await;
    let uri = format!(
        "/integrations/github/setup?installation_id={installation_id}&setup_action=install&state={install_state}"
    );
    let (status, location) = call(app, "GET", &uri, Some(cookie), None).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let state = location.rsplit_once("state=").expect("reauthorize URL").1;
    assert_eq!(state.len(), 43);
    state.to_owned()
}

async fn installation_event(pool: &PgPool, id: i64, account_type: &str) {
    let body = json!({
        "action": "created",
        "installation": {
            "id": id,
            "app_id": 10,
            "account": {"id": 30, "type": account_type},
            "repository_selection": "selected",
            "permissions": {"contents": "read", "metadata": "read"}
        },
        "repositories": []
    });
    InstallationEvent::parse("installation", &body, (10, "development"))
        .unwrap()
        .record(pool, &format!("delivery-{id}"), "installation")
        .await
        .unwrap();
}

async fn provider_token() -> Json<Value> {
    Json(json!({"access_token": "synthetic-user-token"}))
}

async fn provider_user() -> Json<Value> {
    Json(json!({"id": 40, "login": "synthetic"}))
}

async fn provider_installations() -> Json<Value> {
    Json(json!({"installations": [
        {"id": 7, "app_id": 10, "suspended_at": null},
        {"id": 8, "app_id": 10, "suspended_at": null}
    ]}))
}

async fn provider_repositories(Path(_id): Path<i64>) -> Json<Value> {
    Json(json!({"repositories": [{"id": 100}]}))
}

async fn fake_provider() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let provider = Router::new()
        .route("/token", post(provider_token))
        .route("/user", get(provider_user))
        .route("/user/installations", get(provider_installations))
        .route(
            "/user/installations/{id}/repositories",
            get(provider_repositories),
        );
    let task = tokio::spawn(async move {
        axum::serve(listener, provider).await.unwrap();
    });
    (base, task)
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

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn reauthorize_waits_for_webhook_then_verifies_personal_and_organization_installs(
    pool: PgPool,
) {
    let base = "http://127.0.0.1:9".to_owned();
    let http = github_oauth::http_client().unwrap();
    let app = app_with(
        &pool,
        http.clone(),
        Endpoints {
            authorize: format!("{base}/authorize"),
            token: format!("{base}/token"),
            user: format!("{base}/user"),
        },
        Verifier::new(http, base),
    );
    let user = identities::user_for_github(&pool, 40, "synthetic")
        .await
        .unwrap();
    let cookie = session(&pool, Some(user)).await;
    let state = reauthorize_state(&app, &cookie, 7).await;
    let callback = format!("/integrations/github/reauthorize?code=synthetic&state={state}");
    assert_eq!(
        call(&app, "GET", &callback, Some(&cookie), None).await,
        (StatusCode::SEE_OTHER, result("pending")),
        "missing webhook observation stays unbound"
    );
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM github_installations),
                (SELECT count(*) FROM github_integrations)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0));

    let (base, provider) = fake_provider().await;
    let http = github_oauth::http_client().unwrap();
    let app = app_with(
        &pool,
        http.clone(),
        Endpoints {
            authorize: format!("{base}/authorize"),
            token: format!("{base}/token"),
            user: format!("{base}/user"),
        },
        Verifier::new(http, base),
    );
    installation_event(&pool, 9, "Organization").await;
    let state = reauthorize_state(&app, &cookie, 9).await;
    let callback = format!("/integrations/github/reauthorize?code=synthetic&state={state}");
    assert_eq!(
        call(&app, "GET", &callback, Some(&cookie), None).await,
        (StatusCode::SEE_OTHER, result("refused")),
        "an installation absent from the user's current access is not bound"
    );
    let integrations: i64 = sqlx::query_scalar("SELECT count(*) FROM github_integrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(integrations, 0);

    installation_event(&pool, 10, "Organization").await;
    sqlx::query("INSERT INTO github_installation_denials VALUES (10, 'development', 10, 0)")
        .execute(&pool)
        .await
        .unwrap();
    let state = reauthorize_state(&app, &cookie, 10).await;
    let callback = format!("/integrations/github/reauthorize?code=synthetic&state={state}");
    assert_eq!(
        call(&app, "GET", &callback, Some(&cookie), None).await,
        (StatusCode::SEE_OTHER, result("refused")),
        "an installation with a denial is not reported as pending"
    );

    installation_event(&pool, 11, "User").await;
    sqlx::query(
        "INSERT INTO github_installations
        (app_id, environment, installation_id, account_id, account_type,
         repository_selection, contents_read, metadata_read, status)
        VALUES (10, 'development', 11, 30, 'User', 'selected', true, true, 'disconnected')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = reauthorize_state(&app, &cookie, 11).await;
    let callback = format!("/integrations/github/reauthorize?code=synthetic&state={state}");
    assert_eq!(
        call(&app, "GET", &callback, Some(&cookie), None).await,
        (StatusCode::SEE_OTHER, result("refused")),
        "a disconnected installation is not reported as pending"
    );

    for (installation_id, account_type) in [(7, "Organization"), (8, "User")] {
        installation_event(&pool, installation_id, account_type).await;
        let state = reauthorize_state(&app, &cookie, installation_id).await;
        let callback = format!("/integrations/github/reauthorize?code=synthetic&state={state}");
        let (status, location) = call(&app, "GET", &callback, Some(&cookie), None).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert!(
            location.starts_with(&format!(
                "{WEB}/connect/github?result=connected&integration="
            )),
            "{location}"
        );
        let status: (String, String, String) = sqlx::query_as(
            "SELECT i.status, g.status, i.account_type
             FROM github_installations i JOIN github_integrations g ON g.installation_id = i.id
             WHERE i.installation_id = $1",
        )
        .bind(installation_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            status,
            ("active".into(), "active".into(), account_type.into())
        );
        assert_eq!(
            call(&app, "GET", &callback, Some(&cookie), None).await,
            (StatusCode::SEE_OTHER, result("invalid")),
            "a callback state can be consumed only once"
        );
    }
    provider.abort();
}
