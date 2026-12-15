//! GitHub webhook intake end to end: real router and database.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::webhooks::sign;
use unfolding_app::http::router_with;
use unfolding_app::webhook::{WebhookState, routes};

const SECRET: &[u8] = b"hook-secret";

fn app(pool: &PgPool) -> Router {
    router_with(routes(WebhookState {
        pool: pool.clone(),
        secret: SECRET.to_vec(),
        installation_scope: Some((10, "development")),
        failures: unfolding_app::rate_limit::Limiter::unlimited(),
    }))
}

struct Hook<'a> {
    body: Vec<u8>,
    secret: &'a [u8],
    delivery: Option<&'a str>,
    event: Option<&'a str>,
}

impl<'a> Hook<'a> {
    fn installation(delivery: &'a str, action: &str) -> Self {
        let mut hook = Self::push(delivery);
        hook.event = Some(if matches!(action, "added" | "removed") {
            "installation_repositories"
        } else {
            "installation"
        });
        hook.body = serde_json::to_vec(&json!({
            "action": action, "installation": {"id": 20, "app_id": 10,
                "account": {"id": 30, "type": "Organization", "login": "private name"},
                "repository_selection": "selected", "permissions": {"contents": "read", "metadata": "read"}},
            "repositories_added": [{"id": 77, "name": "private name"}],
            "repositories_removed": [{"id": 78}], "token": "raw secret"
        })).unwrap();
        hook
    }

    fn push(delivery: &'a str) -> Self {
        let body = json!({
            "ref": "refs/heads/main",
            "repository": { "id": 77 },
            "installation": { "id": 9 },
            "commits": [{ "message": "secret source text" }],
        });
        Self {
            body: serde_json::to_vec(&body).unwrap(),
            secret: SECRET,
            delivery: Some(delivery),
            event: Some("push"),
        }
    }

    fn request(&self) -> Request<Body> {
        let mut request = Request::post("/webhooks/github")
            .header("x-hub-signature-256", sign(self.secret, &self.body));
        if let Some(delivery) = self.delivery {
            request = request.header("x-github-delivery", delivery);
        }
        if let Some(event) = self.event {
            request = request.header("x-github-event", event);
        }
        request.body(Body::from(self.body.clone())).unwrap()
    }
}

async fn send(app: &Router, request: Request<Body>) -> Response<Body> {
    app.clone().oneshot(request).await.unwrap()
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn rows(pool: &PgPool) -> i64 {
    count(pool, "SELECT count(*) FROM development_events").await
}

async fn queued(pool: &PgPool) -> i64 {
    count(
        pool,
        "SELECT count(*) FROM jobs WHERE kind = 'development_event.process'",
    )
    .await
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_signed_push_is_recorded_as_metadata_and_queued(pool: PgPool) {
    let app = app(&pool);
    let response = send(&app, Hook::push("d-1").request()).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let row: (String, Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT event_type, installation_id, repository_id, git_ref
         FROM development_events WHERE delivery_id = 'd-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            "push".into(),
            Some(9),
            Some(77),
            Some("refs/heads/main".into())
        )
    );
    assert_eq!(queued(&pool).await, 1);
    let payload: String = sqlx::query_scalar("SELECT payload::text FROM jobs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!payload.contains("secret source text"), "{payload}");
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_redelivery_is_ok_and_creates_nothing_new(pool: PgPool) {
    let app = app(&pool);
    assert_eq!(
        send(&app, Hook::push("d-2").request()).await.status(),
        StatusCode::ACCEPTED
    );
    let again = send(&app, Hook::push("d-2").request()).await;
    assert_eq!(again.status(), StatusCode::OK);
    assert_eq!(rows(&pool).await, 1);
    assert_eq!(queued(&pool).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_redelivery_repairs_a_missing_job(pool: PgPool) {
    let app = app(&pool);
    send(&app, Hook::push("d-3").request()).await;
    sqlx::query("DELETE FROM jobs")
        .execute(&pool)
        .await
        .unwrap();
    let again = send(&app, Hook::push("d-3").request()).await;
    assert_eq!(again.status(), StatusCode::OK);
    assert_eq!(rows(&pool).await, 1);
    assert_eq!(queued(&pool).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn forged_or_unsigned_requests_store_nothing(pool: PgPool) {
    let app = app(&pool);
    let mut wrong_secret = Hook::push("d-4");
    wrong_secret.secret = b"another-secret";
    let mut tampered = Hook::push("d-5");
    let request = tampered.request();
    tampered.body.push(b' ');
    let (parts, _) = request.into_parts();
    let tampered_request = Request::from_parts(parts, Body::from(tampered.body.clone()));
    let unsigned = Request::post("/webhooks/github")
        .header("x-github-delivery", "d-6")
        .header("x-github-event", "push")
        .body(Body::from(Hook::push("d-6").body))
        .unwrap();
    for request in [wrong_secret.request(), tampered_request, unsigned] {
        let response = send(&app, request).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert_eq!(rows(&pool).await, 0);
    assert_eq!(queued(&pool).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn bad_delivery_headers_and_bodies_are_rejected_after_the_signature(pool: PgPool) {
    let app = app(&pool);
    let mut no_delivery = Hook::push("x");
    no_delivery.delivery = None;
    let mut no_event = Hook::push("d-7");
    no_event.event = None;
    let long = "a".repeat(129);
    let long_id = Hook::push(&long);
    let mut not_json = Hook::push("d-8");
    not_json.body = b"not json".to_vec();
    for hook in [no_delivery, no_event, long_id, not_json] {
        let response = send(&app, hook.request()).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    assert_eq!(rows(&pool).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn ping_is_acknowledged_without_storing_and_big_bodies_are_refused(pool: PgPool) {
    let app = app(&pool);
    let mut ping = Hook::push("d-9");
    ping.event = Some("ping");
    ping.body = br#"{"zen":"hi"}"#.to_vec();
    assert_eq!(send(&app, ping.request()).await.status(), StatusCode::OK);
    assert_eq!(rows(&pool).await, 0);

    let mut big = Hook::push("d-10");
    big.body = vec![b' '; 1024 * 1024 + 1];
    assert_eq!(
        send(&app, big.request()).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(rows(&pool).await, 0);
}

#[path = "webhook/installations.rs"]
mod installations;
