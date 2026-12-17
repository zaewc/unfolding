//! Request limits (#509) on the real routers and database: a burst of one per
//! 60 s, a clock the test moves instead of sleeping, and synthetic values only.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::github_oauth::{Endpoints, OAuthApp, http_client};
use unfolding_adapters::github_repositories::Lister;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_adapters::webhooks::sign;
use unfolding_app::http::router_with;
use unfolding_app::rate_limit::{Limiter, Rule};
use unfolding_domain::installation_token::{InstallationTokenProvider, IssuedToken, TokenError};

const WEB: &str = "http://127.0.0.1:3000";
const SENTINEL: &str = "sentinel-request-content";

struct Clock(Arc<Mutex<Instant>>);

impl Clock {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Instant::now())))
    }

    /// A limiter of one request per 60 s that reads this clock.
    fn limiter<K: std::hash::Hash + Eq>(&self) -> Arc<Limiter<K>> {
        let now = self.0.clone();
        Arc::new(Limiter::with_clock(
            Rule::new(1, 60),
            Arc::new(move || *now.lock().unwrap()),
        ))
    }

    fn advance(&self, secs: u64) {
        *self.0.lock().unwrap() += Duration::from_secs(secs);
    }
}

struct NoTokens;

impl InstallationTokenProvider for NoTokens {
    async fn installation_token(&self, _: u64, _: &[u64]) -> Result<IssuedToken, TokenError> {
        Err(TokenError::Unavailable)
    }
}

fn lister(pool: &PgPool) -> Lister<NoTokens> {
    Lister {
        pool: pool.clone(),
        tokens: NoTokens,
        http: http_client().unwrap(),
        api_base: "http://127.0.0.1:9".into(),
    }
}

fn cipher() -> Arc<EnvelopeCipher> {
    Arc::new(EnvelopeCipher::new("k1", vec![("k1".to_owned(), [3; 32])]).unwrap())
}

async fn session(pool: &PgPool) -> String {
    let user: sqlx::types::Uuid =
        sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
    let token = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap()
        .token;
    format!("unfolding_session={token}")
}

fn from(ip: [u8; 4], request: axum::http::request::Builder) -> axum::http::request::Builder {
    request.extension(ConnectInfo(SocketAddr::from((ip, 40_000))))
}

/// Sends `make()` twice: the second is refused with the error contract and
/// `Retry-After: 60`, carrying none of the request. After 60 s it passes again.
async fn limited_then_recovers(app: &Router, clock: &Clock, make: impl Fn() -> Request<Body>) {
    let first = app.clone().oneshot(make()).await.unwrap();
    assert_ne!(first.status(), StatusCode::TOO_MANY_REQUESTS);
    let refused = app.clone().oneshot(make()).await.unwrap();
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.headers()[header::RETRY_AFTER], "60");
    let text =
        String::from_utf8(to_bytes(refused.into_body(), 4096).await.unwrap().to_vec()).unwrap();
    assert!(!text.contains(SENTINEL) && !text.contains("unfolding_session"));
    assert!(!text.contains("127.0.0.1") && !text.contains("203.0.113"));
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["error"]["code"], "rate_limited");
    assert_eq!(body["error"]["retryable"], true);
    clock.advance(59);
    let early = app.clone().oneshot(make()).await.unwrap();
    assert_eq!(early.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(early.headers()[header::RETRY_AFTER], "1");
    clock.advance(1);
    let again = app.clone().oneshot(make()).await.unwrap();
    assert_ne!(again.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn login_and_callback_are_limited_per_client_ip(pool: PgPool) {
    use unfolding_app::auth::{AuthState, routes};
    let clock = Clock::new();
    let app = router_with(routes(AuthState {
        pool: pool.clone(),
        app: OAuthApp::new("Iv1.test", "s3cret", "http://127.0.0.1:3001/cb"),
        endpoints: Endpoints {
            authorize: "http://127.0.0.1:9/authorize".into(),
            token: "http://127.0.0.1:9/token".into(),
            user: "http://127.0.0.1:9/user".into(),
        },
        http: http_client().unwrap(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        limit: clock.limiter(),
    }));
    let callback = |ip| {
        from(
            ip,
            Request::get(format!("/auth/github/callback?code={SENTINEL}&state=x")),
        )
        .header(header::COOKIE, "unfolding_oauth_state=y")
        .body(Body::empty())
        .unwrap()
    };
    limited_then_recovers(&app, &clock, || callback([203, 0, 113, 7])).await;
    // A refused callback is not processed, so it leaves the state cookie alone.
    let refused = app
        .clone()
        .oneshot(callback([203, 0, 113, 7]))
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.headers().get(header::SET_COOKIE).is_none());
    // Another address has its own bucket; login shares the callback's.
    let other = app
        .clone()
        .oneshot(callback([203, 0, 113, 8]))
        .await
        .unwrap();
    assert_eq!(other.status(), StatusCode::SEE_OTHER);
    let login = from([203, 0, 113, 8], Request::get("/auth/github/login"))
        .body(Body::empty())
        .unwrap();
    let login = app.clone().oneshot(login).await.unwrap();
    assert_eq!(login.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn project_create_and_repository_list_are_limited_per_user(pool: PgPool) {
    use unfolding_app::github_repositories::{RepositoryState, routes as repository_routes};
    use unfolding_app::projects::{ProjectState, routes as project_routes};
    let clock = Clock::new();
    let cookie = session(&pool).await;
    let create = router_with(project_routes(ProjectState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        lister: lister(&pool),
        limit: clock.limiter(),
        gate: unfolding_app::consent::Gate {
            external_ai_enabled: false,
            external_image_enabled: false,
        },
    }));
    limited_then_recovers(&create, &clock, || {
        Request::post("/projects")
            .header(header::ORIGIN, WEB)
            .header(header::COOKIE, &cookie)
            .body(Body::from(format!("{{\"branch\":\"{SENTINEL}\"}}")))
            .unwrap()
    })
    .await;
    let list = router_with(repository_routes(RepositoryState {
        pool: pool.clone(),
        policy: Policy::default(),
        lister: lister(&pool),
        limit: clock.limiter(),
    }));
    let path = format!("/integrations/github/{}/repositories", uuid::Uuid::nil());
    limited_then_recovers(&list, &clock, || {
        Request::get(&path)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    })
    .await;
    // A different user is not affected by the first one's empty bucket.
    let other = session(&pool).await;
    let response = list
        .clone()
        .oneshot(
            Request::get(&path)
                .header(header::COOKIE, &other)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(response.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn upload_and_preview_are_limited_per_user(pool: PgPool) {
    use unfolding_app::document::{DocumentState, routes as document_routes};
    use unfolding_app::preview::{PreviewConfig, PreviewState, routes as preview_routes};
    use unfolding_domain::document_parse::{ParseConfig, ParseLimits};
    let clock = Clock::new();
    let cookie = session(&pool).await;
    let upload = router_with(document_routes(DocumentState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        gate: Default::default(),
        cipher: cipher(),
        max_bytes: 64,
        retention_days: 14,
        quota: unfolding_domain::document::Quota::UNLIMITED,
        limit: clock.limiter(),
    }));
    limited_then_recovers(&upload, &clock, || {
        Request::post("/documents?extension=pdf")
            .header(header::ORIGIN, WEB)
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from(SENTINEL))
            .unwrap()
    })
    .await;
    let preview = router_with(preview_routes(PreviewState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        gate: Default::default(),
        cipher: cipher(),
        config: PreviewConfig(ParseConfig {
            limits: ParseLimits {
                max_pages: 1,
                max_decompressed_bytes: 1 << 20,
                timeout: Duration::from_secs(1),
                max_objects: 100,
            },
            min_page_chars: 10,
        }),
        parser: Default::default(),
        parses: Arc::new(tokio::sync::Semaphore::new(8)),
        limit: clock.limiter(),
    }));
    limited_then_recovers(&preview, &clock, || {
        Request::post(format!("/documents/{}/preview", uuid::Uuid::nil()))
            .header(header::ORIGIN, WEB)
            .header(header::COOKIE, &cookie)
            .body(Body::from(format!("{{\"identifiers\":[\"{SENTINEL}\"]}}")))
            .unwrap()
    })
    .await;
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn webhook_signature_failures_are_limited_per_client_ip(pool: PgPool) {
    use unfolding_app::webhook::{WebhookState, routes};
    const SECRET: &[u8] = b"hook-secret";
    let clock = Clock::new();
    let app = router_with(routes(WebhookState {
        pool: pool.clone(),
        secret: SECRET.to_vec(),
        installation_scope: None,
        failures: clock.limiter(),
    }));
    let body = br#"{"zen":"ping"}"#;
    let hook = |signature: String| {
        from([203, 0, 113, 9], Request::post("/webhooks/github"))
            .header("x-hub-signature-256", signature)
            .header("x-github-delivery", "d-1")
            .header("x-github-event", "ping")
            .body(Body::from(&body[..]))
            .unwrap()
    };
    // The first forgery is a 401 and takes the token; the next is refused unread.
    limited_then_recovers(&app, &clock, || hook(format!("sha256={}", "0".repeat(64)))).await;
    // The address is out of failures again, yet a valid delivery still passes.
    let forged = app
        .clone()
        .oneshot(hook(format!("sha256={}", "0".repeat(64))))
        .await
        .unwrap();
    assert_eq!(forged.status(), StatusCode::TOO_MANY_REQUESTS);
    let valid = app.clone().oneshot(hook(sign(SECRET, body))).await.unwrap();
    assert_eq!(valid.status(), StatusCode::OK);
}
