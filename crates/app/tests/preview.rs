//! Masking preview endpoint with the real router and database; synthetic PDFs only.

use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::document_store;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::http::router_with;
use unfolding_app::preview::{PreviewConfig, PreviewState, routes};
use unfolding_domain::document_parse::{ParseConfig, ParseLimits};

const SENTINEL_NAME: &str = "Zyxwv Qrstu";

fn config() -> PreviewConfig {
    PreviewConfig(ParseConfig {
        limits: ParseLimits {
            max_pages: 50,
            max_decompressed_bytes: 8 << 20,
            timeout: std::time::Duration::from_secs(10),
            max_objects: 10_000,
        },
        min_page_chars: 10,
    })
}

fn cipher() -> Arc<EnvelopeCipher> {
    Arc::new(EnvelopeCipher::new("k1", vec![("k1".to_owned(), [3; 32])]).unwrap())
}

fn app(pool: &PgPool) -> axum::Router {
    router_with(routes(PreviewState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        gate: Default::default(),
        cipher: cipher(),
        config: config(),
        parser: Default::default(),
        parses: std::sync::Arc::new(tokio::sync::Semaphore::new(8)),
        limit: unfolding_app::rate_limit::Limiter::unlimited(),
    }))
}

/// A one-page text PDF (Helvetica, uncompressed) with one line per input line.
fn text_pdf(lines: &[&str]) -> Vec<u8> {
    let mut content = String::from("BT /F1 11 Tf 14 TL 40 780 Td\n");
    for line in lines {
        let escaped = line
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        content.push_str(&format!("({escaped}) Tj T*\n"));
    }
    content.push_str("ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        write!(out, "{} 0 obj\n{body}\nendobj\n", i + 1).unwrap();
    }
    let xref = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).unwrap();
    for o in offsets {
        writeln!(out, "{o:010} 00000 n ").unwrap();
    }
    write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    )
    .unwrap();
    out
}

fn resume_pdf() -> Vec<u8> {
    text_pdf(&[
        "Alex Synthetic",
        "Personal Details",
        "Phone: 010-0000-9999",
        "",
        "Work Experience",
        "Backend Engineer, Example Corp (2022.05-2024.02)",
        "- Contact dev@example.org or +82 10-1234-5678 or (02) 555-0199",
        "- Repo https://github.com/example/ledger and www.example.org/me",
        "- Pair-programmed with Zyxwv Qrstu on billing",
        "- Reviewed by Dr. Jane Doe",
        "",
        "Skills",
        "Rust, Go, SQL",
    ])
}

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../tests/fixtures/pdf/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

async fn user(pool: &PgPool, items: &[&str]) -> (sqlx::types::Uuid, String) {
    let user: sqlx::types::Uuid =
        sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
    for item in items {
        sqlx::query(
            "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope,
                                          third_party_attested_at, age_14_plus_attested_at)
             VALUES ($1, $2, 'granted', 1, 1, 'kr.v1',
                     CASE WHEN $2 = 'storage' THEN now() END,
                     CASE WHEN $2 = 'storage' THEN now() END)",
        )
        .bind(user)
        .bind(item)
        .execute(pool)
        .await
        .unwrap();
    }
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    (user, format!("unfolding_session={}", issued.token))
}

/// Stores `bytes` for `owner` (storage consent is granted first when missing).
async fn stored(pool: &PgPool, owner: sqlx::types::Uuid, bytes: &[u8]) -> String {
    let have: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM consent_records WHERE user_id = $1 AND item = 'storage'",
    )
    .bind(owner)
    .fetch_one(pool)
    .await
    .unwrap();
    if have == 0 {
        sqlx::query(
            "INSERT INTO consent_records (user_id, item, action, consent_revision, notice_version, scope,
                                          third_party_attested_at, age_14_plus_attested_at)
             VALUES ($1, 'storage', 'granted', 1, 1, 'kr.v1', now(), now())",
        )
        .bind(owner)
        .execute(pool)
        .await
        .unwrap();
    }
    document_store::store(
        pool,
        cipher().as_ref(),
        Default::default(),
        owner,
        bytes,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap()
    .id
    .to_string()
}

const WEB: &str = "http://127.0.0.1:3000";

/// POST with the web origin and no identifiers.
async fn get(
    app: &axum::Router,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    send(app, uri, cookie, Some(WEB), "{}").await
}

async fn send(
    app: &axum::Router,
    uri: &str,
    cookie: Option<&str>,
    origin: Option<&str>,
    body: &str,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(v) = cookie {
        request = request.header(header::COOKIE, v);
    }
    if let Some(v) = origin {
        request = request.header(header::ORIGIN, v);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Sink {
    type Writer = Sink;
    fn make_writer(&'a self) -> Sink {
        self.clone()
    }
}

/// One process-wide capturing subscriber: a per-thread default races with callsite
/// interest caching when tests run in parallel.
fn capture_logs() -> Sink {
    static SINK: OnceLock<Sink> = OnceLock::new();
    SINK.get_or_init(|| {
        let sink = Sink::default();
        tracing::subscriber::set_global_default(
            tracing_subscriber::fmt()
                .with_writer(sink.clone())
                .with_max_level(tracing::Level::TRACE)
                .finish(),
        )
        .unwrap();
        sink
    })
    .clone()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn preview_masks_counts_warns_and_is_not_logged(pool: PgPool) {
    let sink = capture_logs();
    let (owner, cookie) = user(&pool, &["storage", "analysis"]).await;
    let doc = stored(&pool, owner, &resume_pdf()).await;
    let app = app(&pool);

    let uri = format!("/documents/{doc}/preview");
    let (status, headers, body) = send(
        &app,
        &uri,
        Some(&cookie),
        Some(WEB),
        r#"{"identifiers":["Zyxwv Qrstu","x"]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(body["state"], "parsed");
    assert_eq!(body["confidence"], "high");
    let text = body["text"].as_str().unwrap();
    for leaked in [
        "dev@example.org",
        "1234-5678",
        "github.com/example",
        "www.example.org",
        SENTINEL_NAME,
        "Alex Synthetic",
        "010-0000-9999",
    ] {
        assert!(!text.contains(leaked), "leaked {leaked}");
    }
    assert!(text.contains("Backend Engineer"));
    assert_eq!(body["counts_by_kind"]["EMAIL"], 1);
    assert_eq!(body["counts_by_kind"]["PHONE"], 2);
    assert_eq!(body["counts_by_kind"]["URL"], 2);
    assert_eq!(body["counts_by_kind"]["USER"], 1);
    let warnings = body["warnings"].as_array().unwrap();
    assert!(!warnings.is_empty(), "Dr. Jane Doe should be flagged");
    assert_eq!(warnings[0]["kind"], "latin_name_near_title");
    assert!(warnings[0]["start"].as_u64() < warnings[0]["end"].as_u64());
    assert_eq!(
        warnings[0].as_object().unwrap().len(),
        3,
        "kind and range only"
    );
    assert_eq!(body["missing_pages"], serde_json::json!([]));

    // Without identifiers the sentinel is not masked: they only come from the request.
    let (_, _, plain) = get(&app, &format!("/documents/{doc}/preview"), Some(&cookie)).await;
    assert!(plain["text"].as_str().unwrap().contains(SENTINEL_NAME));

    // Request validation: origin, unknown fields, bounds, malformed JSON.
    let s = |origin, body: &str| {
        let (app, uri, cookie) = (app.clone(), uri.clone(), cookie.clone());
        let body = body.to_owned();
        async move { send(&app, &uri, Some(&cookie), origin, &body).await.0 }
    };
    assert_eq!(s(None, "{}").await, StatusCode::FORBIDDEN);
    assert_eq!(
        s(Some("http://evil.example"), "{}").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        s(Some(WEB), r#"{"identifiers":[],"x":1}"#).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(s(Some(WEB), "not json").await, StatusCode::BAD_REQUEST);
    assert_eq!(s(Some(WEB), "").await, StatusCode::BAD_REQUEST);
    let many = format!(r#"{{"identifiers":[{}]}}"#, ["\"abcd\""; 9].join(","));
    assert_eq!(s(Some(WEB), &many).await, StatusCode::BAD_REQUEST);
    let long = format!(r#"{{"identifiers":["{}"]}}"#, "a".repeat(201));
    assert_eq!(s(Some(WEB), &long).await, StatusCode::BAD_REQUEST);
    // The URL never carries identifiers: a query is ignored.
    let (_, _, q) = get(
        &app,
        &format!("{uri}?identifier=Zyxwv%20Qrstu"),
        Some(&cookie),
    )
    .await;
    assert!(q["text"].as_str().unwrap().contains(SENTINEL_NAME));

    let logs = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    assert!(
        logs.contains("request_complete"),
        "logging was captured: {logs:?}"
    );
    for secret in [
        SENTINEL_NAME,
        "Zyxwv",
        "dev@example.org",
        "Backend Engineer",
    ] {
        assert!(!logs.contains(secret), "log leaked {secret}");
    }
    // Nothing was persisted besides the stored document itself.
    let tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema = 'public' AND column_name IN ('masked_text', 'parsed_text')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tables, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn consent_is_required_and_external_transfer_is_not(pool: PgPool) {
    let app = app(&pool);
    let (owner, cookie) = user(&pool, &["storage"]).await;
    let doc = stored(&pool, owner, &resume_pdf()).await;
    let uri = format!("/documents/{doc}/preview");

    // Storage only: analysis missing.
    let (status, headers, body) = get(&app, &uri, Some(&cookie)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "consent_required");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(body.get("text").is_none());

    // No consent at all.
    let (_, cookie2) = user(&pool, &[]).await;
    let (status, _, body) = get(
        &app,
        &format!("/documents/{}/preview", uuid_like()),
        Some(&cookie2),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "consent_required");

    // Storage and analysis suffice; the AI items stay ungranted and the gate stays off.
    let (owner3, cookie3) = user(&pool, &["storage", "analysis"]).await;
    let doc3 = stored(&pool, owner3, &resume_pdf()).await;
    let (status, _, _) = get(&app, &format!("/documents/{doc3}/preview"), Some(&cookie3)).await;
    assert_eq!(status, StatusCode::OK);
    let ai: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM consent_records WHERE user_id = $1 AND item LIKE 'ai%'",
    )
    .bind(owner3)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ai, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn session_owner_and_id_rules(pool: PgPool) {
    let app = app(&pool);
    let (owner, _) = user(&pool, &["storage", "analysis"]).await;
    let doc = stored(&pool, owner, &resume_pdf()).await;
    let (_, other_cookie) = user(&pool, &["storage", "analysis"]).await;
    let uri = format!("/documents/{doc}/preview");

    let (status, _, _) = get(&app, &uri, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, body) = get(&app, &uri, Some(&other_cookie)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.get("text").is_none());
    let missing = format!("/documents/{}/preview", uuid_like());
    let (status, _, _) = get(&app, &missing, Some(&other_cookie)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = get(&app, "/documents/not-a-uuid/preview", Some(&other_cookie)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

fn uuid_like() -> &'static str {
    "00000000-0000-4000-8000-000000000001"
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn unsupported_and_encrypted_documents_surface_without_text(pool: PgPool) {
    let app = app(&pool);
    let (owner, cookie) = user(&pool, &["storage", "analysis"]).await;
    for (file, state) in [
        ("d3_image_only.pdf", "unsupported_scanned"),
        ("d6_encrypted.pdf", "rejected_encrypted"),
        ("d7_truncated.pdf", "rejected_corrupt"),
    ] {
        let doc = stored(&pool, owner, &fixture(file)).await;
        let (status, headers, body) =
            get(&app, &format!("/documents/{doc}/preview"), Some(&cookie)).await;
        assert_eq!(status, StatusCode::OK, "{file}");
        assert_eq!(body["state"], state, "{file}");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert!(body.get("text").is_none(), "{file}");
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn partial_documents_list_missing_pages_and_limits_apply(pool: PgPool) {
    let (owner, cookie) = user(&pool, &["storage", "analysis"]).await;
    let doc = stored(&pool, owner, &fixture("d4_mixed_text_and_image.pdf")).await;
    let (status, _, body) = get(
        &app(&pool),
        &format!("/documents/{doc}/preview"),
        Some(&cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "partial");
    assert_eq!(body["missing_pages"], serde_json::json!([1]));

    // A tight page limit is enforced from the configured value.
    let mut tight = config();
    tight.0.limits.max_pages = 1;
    let tight_app = router_with(routes(PreviewState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        gate: Default::default(),
        cipher: cipher(),
        config: tight,
        parser: Default::default(),
        parses: std::sync::Arc::new(tokio::sync::Semaphore::new(8)),
        limit: unfolding_app::rate_limit::Limiter::unlimited(),
    }));
    let (_, _, body) = get(
        &tight_app,
        &format!("/documents/{doc}/preview"),
        Some(&cookie),
    )
    .await;
    assert_eq!(body["state"], "rejected_limit");
    assert_eq!(body["limit"], "pages");
    assert!(body.get("text").is_none());
}

#[tokio::test]
async fn route_is_unmounted_when_limits_are_unset() {
    // Without the limits no PreviewState exists, so the route is simply absent.
    assert_eq!(
        PreviewConfig::from_lookup(|_| Err(std::env::VarError::NotPresent)).unwrap(),
        None
    );
    let app = router_with(axum::Router::new());
    let (status, _, _) = get(
        &app,
        "/documents/00000000-0000-4000-8000-000000000001/preview",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn previews_past_the_concurrency_cap_are_refused_not_queued(pool: PgPool) {
    let parses = Arc::new(tokio::sync::Semaphore::new(1));
    let app = router_with(routes(PreviewState {
        pool: pool.clone(),
        policy: Policy::default(),
        web_origin: WEB.into(),
        gate: Default::default(),
        cipher: cipher(),
        config: config(),
        parser: Default::default(),
        parses: parses.clone(),
        limit: unfolding_app::rate_limit::Limiter::unlimited(),
    }));
    let (owner, cookie) = user(&pool, &["storage", "analysis"]).await;
    let doc = stored(&pool, owner, &text_pdf(&["synthetic line"])).await;
    let uri = format!("/documents/{doc}/preview");
    // Another parse holds the only slot: this one answers at once instead of waiting.
    let busy = parses.clone().try_acquire_owned().unwrap();
    let refused = get(&app, &uri, Some(&cookie));
    let (status, headers, body) = tokio::time::timeout(std::time::Duration::from_secs(5), refused)
        .await
        .expect("a full slot must refuse, not queue");
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(headers[header::RETRY_AFTER], "1");
    assert_eq!(body["error"]["code"], "rate_limited");
    drop(busy);
    let (status, _, _) = get(&app, &uri, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    // The finished preview returned its slot.
    assert_eq!(parses.available_permits(), 1);
}
