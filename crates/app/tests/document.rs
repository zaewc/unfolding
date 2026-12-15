//! Document upload endpoints with the real router and database; synthetic bytes only.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::document::{DocumentState, routes};
use unfolding_app::http::router_with;

const WEB: &str = "http://127.0.0.1:3000";
const PDF: &[u8] = b"%PDF-1.7 synthetic-marker-bytes";

fn app(pool: &PgPool) -> axum::Router {
    app_with(pool, unfolding_domain::document::Quota::UNLIMITED)
}

fn app_with(pool: &PgPool, quota: unfolding_domain::document::Quota) -> axum::Router {
    router_with(routes(DocumentState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        gate: Default::default(),
        cipher: Arc::new(EnvelopeCipher::new("k1", vec![("k1".to_owned(), [3; 32])]).unwrap()),
        max_bytes: 64,
        retention_days: 14,
        quota,
        limit: unfolding_app::rate_limit::Limiter::unlimited(),
    }))
}

async fn signed_in(pool: &PgPool, consent: bool) -> String {
    let user: sqlx::types::Uuid =
        sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
    if consent {
        sqlx::query(
            "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope,
                                          third_party_attested_at, age_14_plus_attested_at)
             VALUES ($1, 'storage', 'granted', 1, 1, 'kr.v1', now(), now())",
        )
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    }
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
    content_type: Option<&str>,
    body: &[u8],
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(v) = cookie {
        request = request.header(header::COOKIE, v);
    }
    if let Some(v) = origin {
        request = request.header(header::ORIGIN, v);
    }
    if let Some(v) = content_type {
        request = request.header(header::CONTENT_TYPE, v);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body.to_vec())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn upload(
    app: &axum::Router,
    cookie: &str,
    ext: &str,
    ct: &str,
    body: &[u8],
) -> (StatusCode, Value) {
    call(
        app,
        "POST",
        &format!("/documents?extension={ext}"),
        Some(cookie),
        Some(WEB),
        Some(ct),
        body,
    )
    .await
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn session_and_origin_are_required(pool: PgPool) {
    let app = app(&pool);
    let cookie = signed_in(&pool, true).await;
    let uri = "/documents?extension=pdf";
    let pdf = Some("application/pdf");
    let (s, _) = call(&app, "POST", uri, None, Some(WEB), pdf, PDF).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = call(&app, "POST", uri, Some(&cookie), None, pdf, PDF).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = call(
        &app,
        "POST",
        uri,
        Some(&cookie),
        Some("http://evil.example"),
        pdf,
        PDF,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = call(&app, "GET", "/documents", None, None, None, b"").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn validation_states_and_consent_gate(pool: PgPool) {
    let app = app(&pool);
    let cookie = signed_in(&pool, true).await;

    // Type spoofing: each of extension, MIME and magic alone is enough to reject.
    for (ext, ct, body) in [
        ("exe", "application/pdf", PDF),
        ("pdf", "text/plain", PDF),
        ("pdf", "application/pdf", b"MZ synthetic exe".as_slice()),
    ] {
        let (s, v) = upload(&app, &cookie, ext, ct, body).await;
        assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(v["state"], "rejected_type");
    }
    // Oversize (cap is 64 bytes).
    let big = [b"%PDF-".as_slice(), &[b'a'; 100]].concat();
    let (s, v) = upload(&app, &cookie, "pdf", "application/pdf", &big).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(v["state"], "rejected_limit");
    let count = |pool: PgPool| async move {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM document_versions")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(count(pool.clone()).await, 0);

    let (s, v) = upload(&app, &cookie, "PDF", "application/pdf", PDF).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["state"], "stored");
    assert!(v["document"].get("filename").is_none());

    // No storage consent: refused, nothing stored.
    let unconsented = signed_in(&pool, false).await;
    let (s, v) = upload(&app, &unconsented, "pdf", "application/pdf", PDF).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(v["code"], "consent_required");
    assert_eq!(count(pool).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn owner_only_metadata(pool: PgPool) {
    let app = app(&pool);
    let a = signed_in(&pool, true).await;
    let b = signed_in(&pool, true).await;
    let (_, v) = upload(&app, &a, "pdf", "application/pdf", PDF).await;
    let id = v["document"]["id"].as_str().unwrap().to_owned();
    let uri = format!("/documents/{id}");

    let (s, v) = call(&app, "GET", &uri, Some(&a), None, None, b"").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["byte_size"], PDF.len());
    let (s, _) = call(&app, "GET", &uri, Some(&b), None, None, b"").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(
        &app,
        "GET",
        "/documents/not-a-uuid",
        Some(&a),
        None,
        None,
        b"",
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = call(&app, "GET", "/documents", Some(&b), None, None, b"").await;
    assert_eq!(v["documents"].as_array().unwrap().len(), 0);
    let (_, v) = call(&app, "GET", "/documents", Some(&a), None, None, b"").await;
    assert_eq!(v["documents"].as_array().unwrap().len(), 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn old_storage_consent_without_attestations_cannot_upload(pool: PgPool) {
    let app = app(&pool);
    let attested = signed_in(&pool, true).await;
    let old = signed_in(&pool, false).await;
    // A storage row as written before #304 (no attestations) for the second user.
    sqlx::query(
        "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope)
         SELECT user_id, 'storage', 'granted', 1, 1, 'kr.v1' FROM sessions
          WHERE user_id NOT IN (SELECT user_id FROM consent_records)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (s, v) = upload(&app, &old, "pdf", "application/pdf", PDF).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(v["code"], "consent_required");
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM document_versions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
    // The attested user is unaffected.
    let (s, _) = upload(&app, &attested, "pdf", "application/pdf", PDF).await;
    assert_eq!(s, StatusCode::CREATED);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn upload_over_the_quota_is_429_and_stores_nothing(pool: PgPool) {
    let quota = unfolding_domain::document::Quota {
        max_documents: 1,
        max_bytes: 1 << 20,
    };
    let app = app_with(&pool, quota);
    let cookie = signed_in(&pool, true).await;
    let (s, _) = upload(&app, &cookie, "pdf", "application/pdf", PDF).await;
    assert_eq!(s, StatusCode::CREATED);
    let other = b"%PDF-1.7 second-synthetic-doc";
    let response = app
        .clone()
        .oneshot(
            Request::post("/documents?extension=pdf")
                .header(header::COOKIE, &cookie)
                .header(header::ORIGIN, WEB)
                .header(header::CONTENT_TYPE, "application/pdf")
                .body(Body::from(&other[..]))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry: u64 = response.headers()[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(retry > 13 * 86_400, "{retry}");
    let text =
        String::from_utf8(to_bytes(response.into_body(), 4096).await.unwrap().to_vec()).unwrap();
    assert!(!text.contains("second-synthetic") && !text.contains("unfolding_session"));
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["error"]["code"], "quota_exceeded");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM document_versions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}
