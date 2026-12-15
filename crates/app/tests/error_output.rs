//! #303: document content never reaches an HTTP error body, a log line or a tracing
//! field on the preview, parse job, parse endpoint and upload paths. A sentinel is
//! planted in hostile PDFs (names, metadata, filters, malformed structure) and in
//! request inputs; everything observable is searched for it. Synthetic data only.

use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::json;
use sqlx::PgPool;
use sqlx::types::Uuid;
use tokio::sync::watch;
use tower::ServiceExt;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::document_parse_store::JOB_KIND;
use unfolding_adapters::document_store;
use unfolding_adapters::jobs::{self, NewJob};
use unfolding_adapters::pdf_parser::LopdfParser;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::document::{DocumentState, routes as document_routes};
use unfolding_app::document_parse::{
    ParseJob, ParseSettings, ParseState, enqueue, register, routes as parse_routes,
};
use unfolding_app::http::router_with;
use unfolding_app::preview::{PreviewConfig, PreviewState, routes as preview_routes};
use unfolding_app::worker::{self, Registry, Settings};
use unfolding_domain::consent::{Attestations, ConsentItem::*, ConsentStore, Gate};
use unfolding_domain::document_parse::{ParseConfig, ParseLimits};

const S: &str = "SENTINEL-4be81d";
const WEB: &str = "http://127.0.0.1:3000";

fn config() -> ParseConfig {
    ParseConfig {
        limits: ParseLimits {
            max_pages: 50,
            max_decompressed_bytes: 8 << 20,
            timeout: Duration::from_secs(10),
            max_objects: 10_000,
        },
        min_page_chars: 10,
    }
}

fn settings() -> ParseSettings {
    ParseSettings {
        config: config(),
        ocr: false,
    }
}

fn cipher() -> Arc<EnvelopeCipher> {
    Arc::new(EnvelopeCipher::new("k1", vec![("k1".to_owned(), [7; 32])]).unwrap())
}

fn app(pool: &PgPool) -> axum::Router {
    router_with(
        document_routes(DocumentState {
            pool: pool.clone(),
            policy: Policy::default(),
            web_origin: WEB.into(),
            gate: Gate::default(),
            cipher: cipher(),
            max_bytes: 1 << 20,
            retention_days: 14,
            quota: unfolding_domain::document::Quota::UNLIMITED,
            limit: unfolding_app::rate_limit::Limiter::unlimited(),
        })
        .merge(parse_routes(ParseState {
            pool: pool.clone(),
            policy: Policy::default(),
            web_origin: WEB.into(),
            gate: Gate::default(),
            settings: settings(),
        }))
        .merge(preview_routes(PreviewState {
            pool: pool.clone(),
            policy: Policy::default(),
            web_origin: WEB.into(),
            gate: Gate::default(),
            cipher: cipher(),
            config: PreviewConfig(config()),
            parser: Default::default(),
            parses: std::sync::Arc::new(tokio::sync::Semaphore::new(8)),
            limit: unfolding_app::rate_limit::Limiter::unlimited(),
        })),
    )
}

fn job(pool: &PgPool) -> ParseJob<LopdfParser> {
    ParseJob {
        pool: pool.clone(),
        cipher: cipher(),
        gate: Gate::default(),
        settings: settings(),
        parser: LopdfParser,
    }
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

/// One process-wide capturing subscriber (a per-thread default races with callsite
/// interest caching). Everything at TRACE, every target, JSON with all fields.
fn capture_logs() -> Sink {
    static SINK: OnceLock<Sink> = OnceLock::new();
    SINK.get_or_init(|| {
        let sink = Sink::default();
        tracing::subscriber::set_global_default(
            tracing_subscriber::fmt()
                .json()
                .with_writer(sink.clone())
                .with_max_level(tracing::Level::TRACE)
                .finish(),
        )
        .unwrap();
        sink
    })
    .clone()
}

fn logs(sink: &Sink) -> String {
    String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned()
}

fn build(bodies: &[String], trailer_extra: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        write!(out, "{} 0 obj\n{body}\nendobj\n", i + 1).unwrap();
    }
    let xref = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", bodies.len() + 1).unwrap();
    for o in offsets {
        writeln!(out, "{o:010} 00000 n ").unwrap();
    }
    write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref}\n%%EOF\n",
        bodies.len() + 1
    )
    .unwrap();
    out
}

fn stream(dict: &str, content: &str) -> String {
    format!(
        "<< /Length {} {dict} >>\nstream\n{content}\nendstream",
        content.len()
    )
}

const READABLE: &str = "BT /F1 11 Tf 40 780 Td (Readable plain line of text) Tj ET";

fn page_doc(content_dict: &str, content: &str, info: &str, trailer: &str) -> Vec<u8> {
    build(
        &[
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
                .into(),
            stream(content_dict, content),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
            info.into(),
        ],
        trailer,
    )
}

/// Documents that fail or parse oddly. None may put the sentinel into any output.
/// (The sentinel is never in visible page text: a successful preview shows text.)
fn hostile() -> Vec<(&'static str, Vec<u8>)> {
    let info = format!("<< /Title ({S}) /{S} ({S}) >>");
    let mut truncated = page_doc("", READABLE, "<<>>", "");
    truncated.truncate(truncated.len() / 2);
    truncated.extend_from_slice(S.as_bytes());
    vec![
        (
            "garbage xref",
            format!("%PDF-1.4\n1 0 obj\n<<>>\nendobj\nxref\n0 1\n{S} {S}\ntrailer\n<< /Root ({S}) >>\nstartxref\n{S}\n%%EOF").into_bytes(),
        ),
        ("no objects", format!("%PDF-1.4\n{S} {S}\n%%EOF").into_bytes()),
        ("truncated", truncated),
        (
            "unknown filter name",
            page_doc(&format!("/Filter /{S}"), READABLE, &info, "/Info 6 0 R"),
        ),
        (
            "flate garbage",
            page_doc("/Filter /FlateDecode", &format!("{S}{S}"), &info, "/Info 6 0 R"),
        ),
        (
            "content syntax error",
            page_doc("", &format!("BT ({S} Tj << /{S} [ ET"), &info, "/Info 6 0 R"),
        ),
        (
            "encrypt handler named sentinel",
            build(
                &[
                    "<< /Type /Catalog /Pages 2 0 R >>".into(),
                    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
                    "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".into(),
                    stream("", READABLE),
                    format!("<< /Filter /{S} /V 99 /R 99 /O ({S}) /U ({S}) /P -1 >>"),
                ],
                "/Encrypt 5 0 R /ID [(a) (b)]",
            ),
        ),
        (
            "metadata only carries the sentinel",
            page_doc("", READABLE, &info, "/Info 6 0 R"),
        ),
    ]
}

async fn user(pool: &PgPool) -> (Uuid, String) {
    let u: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let consent = PgConsentStore::new(pool.clone());
    consent
        .grant_attested(u, Storage, "kr.v1", 1, Attestations::BOTH)
        .await
        .unwrap();
    consent.grant(u, Analysis, "kr.v1", 1).await.unwrap();
    let issued = sessions::issue(pool, u, Policy::default()).await.unwrap();
    (u, format!("unfolding_session={}", issued.token))
}

async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::ORIGIN, WEB)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(v) = cookie {
        request = request.header(header::COOKIE, v);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn assert_clean(what: &str, text: &str) {
    assert!(!text.contains(S), "{what} leaked the sentinel: {text}");
    assert!(
        !text.contains(&hex(S)),
        "{what} leaked it hex-encoded: {text}"
    );
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn preview_parse_job_and_routes_never_echo_document_content(pool: PgPool) {
    let sink = capture_logs();
    let (owner, cookie) = user(&pool).await;
    let app = app(&pool);

    for (name, bytes) in hostile() {
        let meta = document_store::store(
            &pool,
            cipher().as_ref(),
            Gate::default(),
            owner,
            &bytes,
            14,
            unfolding_domain::document::Quota::UNLIMITED,
        )
        .await
        .unwrap();
        let doc = meta.id.to_string();

        // (c) preview response body, with and without identifiers.
        for body in [
            json!({}).to_string(),
            json!({ "identifiers": [S, "x"] }).to_string(),
        ] {
            let (status, text) = send(
                &app,
                "POST",
                &format!("/documents/{doc}/preview"),
                Some(&cookie),
                body.into_bytes(),
            )
            .await;
            assert_ne!(status, StatusCode::INTERNAL_SERVER_ERROR, "{name}: {text}");
            assert_clean(&format!("{name}: preview body"), &text);
        }

        // (b) the parse job: the handler result, the published state and the
        // endpoint's state view.
        enqueue(&pool, &settings(), owner, &meta).await.unwrap();
        let claimed = jobs::claim(&pool, &[JOB_KIND.to_owned()], Duration::from_secs(60))
            .await
            .unwrap()
            .expect("queued parse job");
        let result = job(&pool).run(claimed).await;
        assert_clean(&format!("{name}: job result"), &format!("{result:?}"));
        let (_, text) = send(
            &app,
            "POST",
            &format!("/documents/{doc}/parse"),
            Some(&cookie),
            Vec::new(),
        )
        .await;
        assert_clean(&format!("{name}: parse endpoint body"), &text);
        let (_, text) = send(
            &app,
            "GET",
            &format!("/documents/{doc}"),
            Some(&cookie),
            Vec::new(),
        )
        .await;
        assert_clean(&format!("{name}: document read body"), &text);
    }

    // Hostile inputs in the request itself.
    let bad_doc = format!("/documents/{S}");
    for (method, uri, body) in [
        ("POST", format!("{bad_doc}/preview"), json!({}).to_string()),
        ("POST", format!("{bad_doc}/parse"), String::new()),
        ("GET", bad_doc.clone(), String::new()),
        ("POST", "/documents?extension=pdf".to_owned(), S.to_owned()),
        ("POST", format!("/documents?extension={S}"), S.to_owned()),
        ("POST", format!("/documents?{S}={S}"), S.to_owned()),
        (
            "POST",
            format!("/documents/{}/preview", Uuid::nil()),
            format!("{{\"identifiers\":\"{S}\",\"{S}\":1}}"),
        ),
        (
            "POST",
            format!("/documents/{}/preview", Uuid::nil()),
            format!("{{\"identifiers\": [\"{S}\""),
        ),
        (
            "POST",
            format!("/documents/{}/preview", Uuid::nil()),
            format!("not json {S}"),
        ),
    ] {
        for cookie in [Some(cookie.as_str()), None] {
            let (_, text) = send(&app, method, &uri, cookie, body.clone().into_bytes()).await;
            assert_clean(&format!("{method} {uri} response"), &text);
        }
    }

    // (b) logs of everything above: all targets, all levels, all fields, with
    // the request line (path and query) as the router sees it.
    let captured = logs(&sink);
    assert!(
        captured.contains("request_complete"),
        "logging was not captured"
    );
    assert_clean("captured tracing output", &captured);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn worker_and_job_failures_log_codes_not_payload_or_content(pool: PgPool) {
    let sink = capture_logs();
    let (owner, _) = user(&pool).await;
    // A payload whose ids are the sentinel, and a real hostile document.
    let meta = document_store::store(
        &pool,
        cipher().as_ref(),
        Gate::default(),
        owner,
        &hostile().remove(0).1,
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap();
    for payload in [
        json!({ "user_id": S, "document_id": S }),
        json!({ "user_id": owner.to_string(), "document_id": S }),
        json!({ S: S }),
        json!(S),
        json!({ "user_id": owner.to_string(), "document_id": meta.id.to_string() }),
    ] {
        jobs::enqueue(&pool, &NewJob::new(JOB_KIND, payload))
            .await
            .unwrap();
    }

    let mut registry = Registry::default();
    register(&mut registry, job(&pool));
    let (stop, shutdown) = watch::channel(false);
    let fast = Settings {
        lease: Duration::from_secs(5),
        heartbeat: Duration::from_millis(50),
        idle_poll: Duration::from_millis(20),
        retry_base: Duration::from_millis(10),
        retry_max: Duration::from_millis(50),
        max_wait: Duration::from_secs(3600),
    };
    let handle = tokio::spawn(worker::run(pool.clone(), registry, fast, shutdown));
    for _ in 0..250 {
        let open: i64 =
            sqlx::query_scalar("SELECT count(*) FROM jobs WHERE state IN ('queued', 'running')")
                .fetch_one(&pool)
                .await
                .unwrap();
        if open == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .expect("worker stops")
        .unwrap();

    // The stored failure code is a stable code, never the payload.
    let errors: Vec<Option<String>> = sqlx::query_scalar("SELECT last_error FROM jobs")
        .fetch_all(&pool)
        .await
        .unwrap();
    for e in errors.into_iter().flatten() {
        assert_clean("jobs.last_error", &e);
    }
    let captured = logs(&sink);
    assert!(
        captured.contains("job_failed"),
        "worker logs not captured: {captured}"
    );
    assert_clean("worker tracing output", &captured);
}
