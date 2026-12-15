//! Parse-outcome store tests (#291): synthetic PDF fixtures only, real Postgres.

use std::path::PathBuf;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::consent_store::PgConsentStore;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::document_parse_store::{
    JOB_KIND, JobLease, Published, open_pages, publish, summary,
};
use unfolding_adapters::document_store::{store, sweep_expired};
use unfolding_adapters::jobs::{self, NewJob};
use unfolding_adapters::pdf_parser::{LopdfParser, PARSER_VERSION};
use unfolding_domain::consent::{Attestations, ConsentItem::*, ConsentStore, Gate};
use unfolding_domain::document::DocumentError;
use unfolding_domain::document_parse::{
    DocumentParser, ParseConfig, ParseFailure, ParseLimits, ParseOutcome,
};

fn cipher() -> EnvelopeCipher {
    EnvelopeCipher::new("k1", vec![("k1".to_owned(), [9; 32])]).unwrap()
}

fn config() -> ParseConfig {
    ParseConfig {
        limits: ParseLimits {
            max_pages: 500,
            max_decompressed_bytes: 8 << 20,
            timeout: Duration::from_secs(10),
            max_objects: 10_000,
        },
        min_page_chars: 10,
    }
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/pdf")
            .join(name),
    )
    .expect("fixture")
}

async fn user(pool: &PgPool) -> Uuid {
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
    u
}

async fn document(pool: &PgPool, user: Uuid, name: &str) -> Uuid {
    store(
        pool,
        &cipher(),
        Gate::default(),
        user,
        &fixture(name),
        14,
        unfolding_domain::document::Quota::UNLIMITED,
    )
    .await
    .unwrap()
    .id
}

/// Enqueues and claims a job, as the worker would, and returns its lease.
async fn claimed(pool: &PgPool, user: Uuid) -> JobLease {
    let mut job = NewJob::new(JOB_KIND, serde_json::json!({}));
    job.owner_id = Some(user);
    jobs::enqueue(pool, &job).await.unwrap().unwrap();
    let c = jobs::claim(pool, &[JOB_KIND.to_owned()], Duration::from_secs(60))
        .await
        .unwrap()
        .unwrap();
    JobLease {
        id: c.id,
        fence: c.fence,
    }
}

async fn parse_and_publish(pool: &PgPool, user: Uuid, name: &str) -> (Uuid, Published) {
    let doc = document(pool, user, name).await;
    let result = LopdfParser.parse(fixture(name), config()).await;
    let lease = claimed(pool, user).await;
    let published = publish(
        pool,
        &cipher(),
        Gate::default(),
        (user, doc),
        lease,
        &result,
        PARSER_VERSION,
    )
    .await
    .unwrap();
    jobs::complete(pool, lease.id, lease.fence).await.unwrap();
    (doc, published)
}

async fn rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM document_parses")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn every_outcome_is_persisted_with_its_state(pool: PgPool) {
    let u = user(&pool).await;
    let cases = [
        ("d1_korean_single_column.pdf", "parsed"),
        ("d4_mixed_text_and_image.pdf", "partial"),
        ("d3_image_only.pdf", "unsupported_scanned"),
        ("d6_encrypted.pdf", "rejected_encrypted"),
        ("d7_flate_bomb.pdf", "rejected_limit"),
        ("d7_truncated.pdf", "rejected_corrupt"),
    ];
    for (name, state) in cases {
        let (doc, published) = parse_and_publish(&pool, u, name).await;
        assert_eq!(published, Published::Published, "{name}");
        let s = summary(&pool, u, doc).await.unwrap().unwrap();
        assert_eq!(s.state, state, "{name}");
        assert_eq!(s.parser_version, PARSER_VERSION);
        let has_text = matches!(state, "parsed" | "partial");
        assert_eq!(
            open_pages(&pool, &cipher(), u, doc)
                .await
                .unwrap()
                .is_some(),
            has_text,
            "{name}"
        );
        assert_eq!(s.limit_kind.is_some(), state == "rejected_limit");
    }

    let (doc, _) = parse_and_publish(&pool, u, "d4_mixed_text_and_image.pdf").await;
    let s = summary(&pool, u, doc).await.unwrap().unwrap();
    assert_eq!(s.page_count, Some(3));
    assert_eq!(s.missing_pages, vec![1]);
    assert_eq!(
        s.coverage.iter().map(|c| c.0).collect::<Vec<_>>(),
        vec![0, 2]
    );
    assert!(s.coverage.iter().all(|c| c.1 > 0));
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn text_is_ciphertext_at_rest_and_round_trips(pool: PgPool) {
    let u = user(&pool).await;
    let (doc, _) = parse_and_publish(&pool, u, "d9_prompt_injection_text.pdf").await;
    let pages = open_pages(&pool, &cipher(), u, doc).await.unwrap().unwrap();
    let sentinel: String = pages[0].text.trim().chars().take(8).collect();
    assert!(sentinel.chars().count() == 8);
    let (wrapped, ct): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT wrapped_key, ciphertext FROM document_parses")
            .fetch_one(&pool)
            .await
            .unwrap();
    for stored in [&wrapped, &ct] {
        assert!(
            !stored
                .windows(sentinel.len())
                .any(|w| w == sentinel.as_bytes())
        );
    }
    // No column of the row holds the text (rendered as one text value).
    let row: String = sqlx::query_scalar("SELECT p::text FROM document_parses p")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!row.contains(&sentinel));
    // Debug of a decrypted page never prints the text.
    assert!(!format!("{pages:?}").contains(&sentinel));
    // Moved to another user: the cipher context no longer matches.
    let other = user(&pool).await;
    sqlx::query("UPDATE document_parses SET user_id = $1")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE document_versions SET user_id = $1")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        open_pages(&pool, &cipher(), other, doc).await.unwrap_err(),
        DocumentError::Unavailable
    );
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn consent_withdrawn_before_publish_writes_nothing(pool: PgPool) {
    for item in [Analysis, Storage] {
        let u = user(&pool).await;
        let name = "d1_korean_single_column.pdf";
        let doc = document(&pool, u, name).await;
        let result = LopdfParser.parse(fixture(name), config()).await;
        let lease = claimed(&pool, u).await;
        PgConsentStore::new(pool.clone())
            .withdraw(u, item)
            .await
            .unwrap();
        let outcome = publish(
            &pool,
            &cipher(),
            Gate::default(),
            (u, doc),
            lease,
            &result,
            PARSER_VERSION,
        )
        .await
        .unwrap();
        // Storage withdrawal deletes the document too; either way nothing is written.
        assert!(matches!(
            outcome,
            Published::ConsentWithdrawn | Published::DocumentGone
        ));
        assert_eq!(rows(&pool).await, 0);
    }
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn stale_fence_and_cancelled_job_publish_nothing(pool: PgPool) {
    let u = user(&pool).await;
    let name = "d1_korean_single_column.pdf";
    let doc = document(&pool, u, name).await;
    let result = LopdfParser.parse(fixture(name), config()).await;

    let stale = claimed(&pool, u).await;
    sqlx::query("UPDATE jobs SET fence = fence + 1 WHERE id = $1")
        .bind(stale.id)
        .execute(&pool)
        .await
        .unwrap();
    let cancelled = claimed(&pool, u).await;
    jobs::cancel(&pool, cancelled.id).await.unwrap();
    for lease in [stale, cancelled] {
        let outcome = publish(
            &pool,
            &cipher(),
            Gate::default(),
            (u, doc),
            lease,
            &result,
            PARSER_VERSION,
        )
        .await
        .unwrap();
        assert_eq!(outcome, Published::StaleJob);
    }
    assert_eq!(rows(&pool).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn other_users_see_and_publish_nothing(pool: PgPool) {
    let a = user(&pool).await;
    let b = user(&pool).await;
    let (doc, _) = parse_and_publish(&pool, a, "d1_korean_single_column.pdf").await;
    assert!(summary(&pool, b, doc).await.unwrap().is_none());
    assert!(
        open_pages(&pool, &cipher(), b, doc)
            .await
            .unwrap()
            .is_none()
    );
    // B cannot publish onto A's document.
    let result: Result<ParseOutcome, ParseFailure> = Err(ParseFailure::RejectedCorrupt);
    let lease = claimed(&pool, b).await;
    let outcome = publish(
        &pool,
        &cipher(),
        Gate::default(),
        (b, doc),
        lease,
        &result,
        PARSER_VERSION,
    )
    .await
    .unwrap();
    assert_eq!(outcome, Published::DocumentGone);
    assert_eq!(rows(&pool).await, 1);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn expiry_withdrawals_and_deletion_remove_parsed_rows(pool: PgPool) {
    let consent = PgConsentStore::new(pool.clone());

    // Expiry sweep.
    let u = user(&pool).await;
    let (doc, _) = parse_and_publish(&pool, u, "d1_korean_single_column.pdf").await;
    sqlx::query("UPDATE document_versions SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(summary(&pool, u, doc).await.unwrap().is_none());
    sweep_expired(&pool).await.unwrap();
    assert_eq!(rows(&pool).await, 0);

    // Analysis withdrawal deletes parsed rows and finished parse jobs (so a later
    // grant can parse again); the document itself stays.
    let (doc, _) = parse_and_publish(&pool, u, "d4_mixed_text_and_image.pdf").await;
    let other = user(&pool).await;
    parse_and_publish(&pool, other, "d1_korean_single_column.pdf").await;
    let running = claimed(&pool, u).await;
    consent.withdraw(u, Analysis).await.unwrap();
    let (state, cancel): (String, bool) =
        sqlx::query_as("SELECT state, cancel_requested FROM jobs WHERE id = $1")
            .bind(running.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(state == "running" && cancel, "running job is asked to stop");
    let finished: i64 =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE owner_id = $1 AND state = 'succeeded'")
            .bind(u)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        finished, 0,
        "finished parse jobs no longer block a new parse"
    );
    assert!(summary(&pool, u, doc).await.unwrap().is_none());
    assert_eq!(rows(&pool).await, 1, "other user's row is untouched");
    let docs: i64 = sqlx::query_scalar("SELECT count(*) FROM document_versions WHERE user_id = $1")
        .bind(u)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(docs > 0);

    // Storage withdrawal (documents deleted, rows cascade).
    let s = user(&pool).await;
    parse_and_publish(&pool, s, "d1_korean_single_column.pdf").await;
    assert_eq!(rows(&pool).await, 2);
    consent.withdraw(s, Storage).await.unwrap();
    assert_eq!(rows(&pool).await, 1);

    // User deletion.
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(rows(&pool).await, 0);
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn republishing_replaces_the_row(pool: PgPool) {
    let u = user(&pool).await;
    let name = "d1_korean_single_column.pdf";
    let doc = document(&pool, u, name).await;
    for result in [
        LopdfParser.parse(fixture(name), config()).await,
        Err(ParseFailure::ParserFailed),
    ] {
        let lease = claimed(&pool, u).await;
        publish(
            &pool,
            &cipher(),
            Gate::default(),
            (u, doc),
            lease,
            &result,
            PARSER_VERSION,
        )
        .await
        .unwrap();
    }
    assert_eq!(rows(&pool).await, 1);
    let s = summary(&pool, u, doc).await.unwrap().unwrap();
    assert_eq!(s.state, "parse_failed");
    assert!(
        open_pages(&pool, &cipher(), u, doc)
            .await
            .unwrap()
            .is_none()
    );
}
