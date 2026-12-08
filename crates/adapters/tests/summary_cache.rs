//! 합성 파일과 mock 모델로 Postgres 캐시의 적중·project 격리·키 폐기 동작을 확인한다(#42).
//! 실제 저장소 이력의 적중률은 golden_summary_cache.rs가 잰다.

use std::time::Duration;

use sqlx::PgPool;
use unfolding_adapters::ai::summary_cache::PgSummaryCache;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType, inventory};
use unfolding_domain::analysis::interpretation::summary::*;

const SUMMARY: &str = "synthetic-summary-marker";

/// 받은 항목마다 같은 요약을 돌려준다.
struct Echo;

impl Provider for Echo {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        let items: Vec<serde_json::Value> =
            serde_json::from_str(&request.messages[1].content).unwrap();
        let files: Vec<_> = items
            .iter()
            .map(|item| serde_json::json!({ "id": item["id"], "summary": SUMMARY }))
            .collect();
        Ok(Completion {
            content: serde_json::json!({ "files": files }).to_string(),
            usage: Usage {
                prompt_tokens: 1,
                cached_tokens: 0,
                completion_tokens: 1,
            },
        })
    }
}

struct Ledger;

impl UsageLedger for Ledger {
    async fn begin(&self, _: &CallStart, _: Limits) -> Result<(), BeginError> {
        Ok(())
    }

    async fn settle(&self, _: UsageRecord) -> Result<(), LedgerError> {
        Ok(())
    }
}

fn cipher() -> EnvelopeCipher {
    EnvelopeCipher::new("k1", vec![("k1".to_owned(), [7; 32])]).unwrap()
}

fn file(path: &str, blob_sha: &str, content: &str) -> SourceFile {
    let entry = Entry {
        path,
        size_bytes: content.len() as u64,
        entry_type: EntryType::File,
        content: Some(content),
    };
    let config = Config {
        max_file_bytes: 10_000,
        user_exclude: vec![],
        vendor_dirs: vec![],
        generated_patterns: vec![],
        secret_file_patterns: vec![],
        binary_extensions: vec![],
    };
    SourceFile::from_inventory(path, blob_sha, inventory(&entry, &config)).unwrap()
}

/// (적중 수, 미스 수)
async fn analyze(
    cache: &PgSummaryCache<'_>,
    project: &str,
    files: &[SourceFile],
) -> (usize, usize) {
    let context = CallContext {
        account: "account",
        service: "service",
        call_id: "call",
        job_id: "job",
        pricing: Pricing {
            input: 1,
            cached_input: 1,
            output: 1,
        },
        limits: Limits {
            daily_micro_credits: u64::MAX,
            concurrent_calls: 1,
            margin_percent: 0,
        },
    };
    let scope = Scope {
        project,
        access_generation: 1,
    };
    let settings = Settings {
        model: "model".into(),
        max_tokens: 100,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
        max_batch_bytes: 1_000,
        max_batch_items: 2,
        max_batches: 10,
    };
    let report = summarize(&Echo, &Ledger, cache, context, scope, &settings, files)
        .await
        .unwrap();
    assert!(report.summaries.iter().all(|s| s.summary == SUMMARY));
    let hits = report.summaries.iter().filter(|s| s.cached).count();
    (hits, report.misses)
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn reanalysis_hit_rate_and_project_isolation(pool: PgPool) {
    let cipher = cipher();
    let cache = PgSummaryCache::new(pool.clone(), &cipher);
    let mut files: Vec<_> = (0..4)
        .map(|n| file(&format!("{n}.rs"), "1", &format!("fn f{n}() {{}}")))
        .collect();
    assert_eq!(analyze(&cache, "p", &files).await, (0, 4));
    assert_eq!(analyze(&cache, "p", &files).await, (4, 0));
    // 파일 하나만 바뀌면 적중률은 3/4이다.
    files[0] = file("0.rs", "2", "fn changed() {}");
    assert_eq!(analyze(&cache, "p", &files).await, (3, 1));
    assert_eq!(analyze(&cache, "q", &files).await, (0, 4));

    let plain: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM file_summaries WHERE position($1 in ciphertext) > 0",
    )
    .bind(SUMMARY.as_bytes())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(plain, 0);

    assert_eq!(cache.delete_project("p").await.unwrap(), 5);
    assert_eq!(analyze(&cache, "p", &files).await, (0, 4));
    assert_eq!(analyze(&cache, "q", &files).await, (4, 0));

    // 이전 마스터 키를 폐기하면 다시 요약해 새 키로 덮어쓴다.
    let rotated = EnvelopeCipher::new("k2", vec![("k2".to_owned(), [8; 32])]).unwrap();
    let cache = PgSummaryCache::new(pool, &rotated);
    assert_eq!(analyze(&cache, "q", &files).await, (0, 4));
    assert_eq!(analyze(&cache, "q", &files).await, (4, 0));
}
