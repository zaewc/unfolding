//! Parse job and endpoint (#291) with the real router, worker types and database.
//! Synthetic PDF fixtures only.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use sqlx::PgPool;
use sqlx::types::Uuid;
use tower::ServiceExt;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::document_parse_store::{JOB_KIND, open_pages, summary};
use unfolding_adapters::document_store::{self, DocumentMeta};
use unfolding_adapters::jobs::{self, Claimed};
use unfolding_adapters::pdf_parser::LopdfParser;
use unfolding_adapters::sessions::{self, Policy};
use unfolding_app::document::{DocumentState, routes as document_routes};
use unfolding_app::document_parse::{
    ParseJob, ParseSettings, ParseState, enqueue, routes as parse_routes,
};
use unfolding_app::http::router_with;
use unfolding_domain::consent::{Attestations, ConsentItem::*, ConsentStore, Gate};
use unfolding_domain::document_parse::{
    DocumentParser, ParseConfig, ParseFailure, ParseLimits, ParseOutcome,
};

const WEB: &str = "http://127.0.0.1:3000";
const GOOD: &str = "d1_korean_single_column.pdf";

fn settings() -> ParseSettings {
    ParseSettings {
        ocr: false,
        config: ParseConfig {
            limits: ParseLimits {
                max_pages: 500,
                max_decompressed_bytes: 8 << 20,
                timeout: Duration::from_secs(10),
                max_objects: 10_000,
            },
            min_page_chars: 10,
        },
    }
}

fn cipher() -> Arc<EnvelopeCipher> {
    Arc::new(EnvelopeCipher::new("k1", vec![("k1".to_owned(), [5; 32])]).unwrap())
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/pdf")
            .join(name),
    )
    .expect("fixture")
}

fn job<P>(pool: &PgPool, parser: P) -> ParseJob<P> {
    ParseJob {
        pool: pool.clone(),
        cipher: cipher(),
        gate: Gate::default(),
        settings: settings(),
        parser,
    }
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
        })),
    )
}

async fn user(pool: &PgPool, storage: bool, analysis: bool) -> Uuid {
    let u: Uuid = sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let consent = PgConsentStore::new(pool.clone());
    if storage {
        consent
            .grant_attested(u, Storage, "kr.v1", 1, Attestations::BOTH)
            .await
            .unwrap();
    }
    if analysis {
        consent.grant(u, Analysis, "kr.v1", 1).await.unwrap();
    }
    u
}

async fn cookie(pool: &PgPool, user: Uuid) -> String {
    let issued = sessions::issue(pool, user, Policy::default())
        .await
        .unwrap();
    format!("unfolding_session={}", issued.token)
}

async fn stored(pool: &PgPool, user: Uuid, name: &str) -> DocumentMeta {
    document_store::store(
        pool,
        cipher().as_ref(),
        Gate::default(),
        user,
        &fixture(name),
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap()
}

async fn claim(pool: &PgPool) -> Claimed {
    jobs::claim(pool, &[JOB_KIND.to_owned()], Duration::from_secs(60))
        .await
        .unwrap()
        .expect("a queued parse job")
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    origin: Option<&str>,
) -> (StatusCode, String) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(v) = cookie {
        request = request.header(header::COOKIE, v);
    }
    if let Some(v) = origin {
        request = request.header(header::ORIGIN, v);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn job_parses_a_stored_document_and_publishes_it(pool: PgPool) {
    let u = user(&pool, true, true).await;
    let doc = stored(&pool, u, GOOD).await;
    enqueue(&pool, &settings(), u, &doc).await.unwrap();
    // Same document, parser and limits: a second enqueue is a no-op.
    enqueue(&pool, &settings(), u, &doc).await.unwrap();
    assert_eq!(count(&pool, "SELECT count(*) FROM jobs").await, 1);
    let owner: Option<Uuid> = sqlx::query_scalar("SELECT owner_id FROM jobs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(owner, Some(u));
    let payload: String = sqlx::query_scalar("SELECT payload::text FROM jobs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(payload.contains(&doc.id.to_string()) && !payload.contains("sha"));

    let claimed = claim(&pool).await;
    job(&pool, LopdfParser).run(claimed).await.unwrap();
    let s = summary(&pool, u, doc.id).await.unwrap().unwrap();
    assert_eq!(s.state, "parsed");
    let pages = open_pages(&pool, cipher().as_ref(), u, doc.id)
        .await
        .unwrap()
        .unwrap();
    assert!(!pages.is_empty());
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn hostile_documents_publish_a_rejection_not_a_job_failure(pool: PgPool) {
    let u = user(&pool, true, true).await;
    for (name, state) in [
        ("d7_flate_bomb.pdf", "rejected_limit"),
        ("d6_encrypted.pdf", "rejected_encrypted"),
        ("d3_image_only.pdf", "unsupported_scanned"),
    ] {
        let doc = stored(&pool, u, name).await;
        enqueue(&pool, &settings(), u, &doc).await.unwrap();
        let claimed = claim(&pool).await;
        job(&pool, LopdfParser).run(claimed).await.unwrap();
        assert_eq!(
            summary(&pool, u, doc.id).await.unwrap().unwrap().state,
            state
        );
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn consent_withdrawn_before_start_parses_and_publishes_nothing(pool: PgPool) {
    let u = user(&pool, true, true).await;
    let doc = stored(&pool, u, GOOD).await;
    enqueue(&pool, &settings(), u, &doc).await.unwrap();
    let claimed = claim(&pool).await;
    PgConsentStore::new(pool.clone())
        .withdraw(u, Analysis)
        .await
        .unwrap();
    let error = job(&pool, LopdfParser).run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("consent_withdrawn", false));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM document_parses").await,
        0
    );
}

/// Runs a side effect while the parse is "in flight", then parses for real.
struct Meddling<F>(F);

impl<F, Fut> DocumentParser for Meddling<F>
where
    F: Fn() -> Fut + Send + Sync,
    Fut: std::future::Future<Output = ()> + Send,
{
    async fn parse(
        &self,
        bytes: Vec<u8>,
        config: ParseConfig,
    ) -> Result<ParseOutcome, ParseFailure> {
        (self.0)().await;
        LopdfParser.parse(bytes, config).await
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn consent_withdrawn_during_the_parse_publishes_nothing(pool: PgPool) {
    let u = user(&pool, true, true).await;
    let doc = stored(&pool, u, GOOD).await;
    enqueue(&pool, &settings(), u, &doc).await.unwrap();
    let claimed = claim(&pool).await;
    let p = pool.clone();
    let parser = Meddling(move || {
        let p = p.clone();
        async move {
            PgConsentStore::new(p).withdraw(u, Analysis).await.unwrap();
        }
    });
    let error = job(&pool, parser).run(claimed).await.unwrap_err();
    assert_eq!(error.code, "consent_withdrawn");
    assert_eq!(
        count(&pool, "SELECT count(*) FROM document_parses").await,
        0
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn stale_fence_during_the_parse_publishes_nothing(pool: PgPool) {
    let u = user(&pool, true, true).await;
    let doc = stored(&pool, u, GOOD).await;
    enqueue(&pool, &settings(), u, &doc).await.unwrap();
    let claimed = claim(&pool).await;
    let p = pool.clone();
    let parser = Meddling(move || {
        let p = p.clone();
        async move {
            // Another worker claimed the job after this lease expired.
            sqlx::query("UPDATE jobs SET fence = fence + 1")
                .execute(&p)
                .await
                .unwrap();
        }
    });
    job(&pool, parser).run(claimed).await.unwrap();
    assert_eq!(
        count(&pool, "SELECT count(*) FROM document_parses").await,
        0
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn bad_payload_and_missing_document_fail_without_retry(pool: PgPool) {
    let u = user(&pool, true, true).await;
    let doc = stored(&pool, u, GOOD).await;
    enqueue(&pool, &settings(), u, &doc).await.unwrap();
    sqlx::query("UPDATE jobs SET payload = '{\"x\":1}'")
        .execute(&pool)
        .await
        .unwrap();
    let claimed = claim(&pool).await;
    let error = job(&pool, LopdfParser).run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("bad_payload", false));

    sqlx::query("DELETE FROM jobs")
        .execute(&pool)
        .await
        .unwrap();
    enqueue(&pool, &settings(), u, &doc).await.unwrap();
    sqlx::query("DELETE FROM document_versions")
        .execute(&pool)
        .await
        .unwrap();
    let claimed = claim(&pool).await;
    let error = job(&pool, LopdfParser).run(claimed).await.unwrap_err();
    assert_eq!((error.code, error.retryable), ("document_gone", false));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn endpoint_accepts_for_the_owner_only_and_shows_state_without_text(pool: PgPool) {
    let app = app(&pool);
    let a = user(&pool, true, true).await;
    let b = user(&pool, true, true).await;
    let (ca, cb) = (cookie(&pool, a).await, cookie(&pool, b).await);
    let doc = stored(&pool, a, GOOD).await;
    let uri = format!("/documents/{}/parse", doc.id);

    let (s, _) = call(&app, "POST", &uri, None, Some(WEB)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = call(&app, "POST", &uri, Some(&ca), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = call(&app, "POST", &uri, Some(&ca), Some("http://evil.example")).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Another user's document and a non-id are 404; nothing is queued.
    let (s, _) = call(&app, "POST", &uri, Some(&cb), Some(WEB)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(&app, "POST", "/documents/nope/parse", Some(&ca), Some(WEB)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(count(&pool, "SELECT count(*) FROM jobs").await, 0);

    let read = format!("/documents/{}", doc.id);
    let (s, body) = call(&app, "GET", &read, Some(&ca), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["parse"],
        Value::Null
    );

    let (s, _) = call(&app, "POST", &uri, Some(&ca), Some(WEB)).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let (s, _) = call(&app, "POST", &uri, Some(&ca), Some(WEB)).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(count(&pool, "SELECT count(*) FROM jobs").await, 1);

    let claimed = claim(&pool).await;
    job(&pool, LopdfParser).run(claimed).await.unwrap();
    let pages = open_pages(&pool, cipher().as_ref(), a, doc.id)
        .await
        .unwrap()
        .unwrap();
    let (s, body) = call(&app, "GET", &read, Some(&ca), None).await;
    assert_eq!(s, StatusCode::OK);
    let view: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(view["parse"]["state"], "parsed");
    assert!(view["parse"]["coverage"][0]["text_chars"].as_i64().unwrap() > 0);
    let sentinel: String = pages[0].text.trim().chars().take(8).collect();
    assert!(!body.contains(&sentinel), "metadata never carries text");
    // The other user sees no parse state and no document.
    let (s, _) = call(&app, "GET", &read, Some(&cb), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn endpoint_needs_storage_and_analysis_consent(pool: PgPool) {
    let app = app(&pool);
    let u = user(&pool, true, false).await;
    let c = cookie(&pool, u).await;
    let doc = stored(&pool, u, GOOD).await;
    let uri = format!("/documents/{}/parse", doc.id);
    let (s, body) = call(&app, "POST", &uri, Some(&c), Some(WEB)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(body.contains("consent_required"));
    assert_eq!(count(&pool, "SELECT count(*) FROM jobs").await, 0);

    PgConsentStore::new(pool.clone())
        .grant(u, Analysis, "kr.v1", 1)
        .await
        .unwrap();
    let (s, _) = call(&app, "POST", &uri, Some(&c), Some(WEB)).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    PgConsentStore::new(pool.clone())
        .withdraw(u, Analysis)
        .await
        .unwrap();
    // Withdrawal stops the queued job; a new grant can start a fresh parse.
    assert_eq!(
        count(&pool, "SELECT count(*) FROM jobs WHERE state = 'queued'").await,
        0
    );
    PgConsentStore::new(pool.clone())
        .grant(u, Analysis, "kr.v1", 1)
        .await
        .unwrap();
    let (s, _) = call(&app, "POST", &uri, Some(&c), Some(WEB)).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM jobs WHERE state = 'queued'").await,
        1
    );
}
