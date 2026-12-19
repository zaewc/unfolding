//! 합성 파일과 mock 모델로 Postgres 캐시의 적중·project 격리·키 폐기 동작(#42)과
//! Project 삭제 시 함께 지워지는지(#379)를 확인한다.
//! 실제 저장소 이력의 적중률은 golden_summary_cache.rs가 잰다.

use std::time::Duration;

use sqlx::PgPool;
use sqlx::types::Uuid;
use unfolding_adapters::ai::summary_cache::PgSummaryCache;
use unfolding_adapters::credential_cipher::EnvelopeCipher;
use unfolding_adapters::projects::{NewProject, create_project};
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType, inventory};
use unfolding_domain::analysis::interpretation::summary::*;
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

const SUMMARY: &str = "synthetic-summary-marker";

/// 받은 항목마다 같은 요약을 돌려준다.
struct Echo;

impl Provider for Echo {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        let items: Vec<serde_json::Value> =
            serde_json::from_str(request.messages[1].content()).unwrap();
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

async fn user(pool: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 사용자 한 명이 소유한 활성 프로젝트를 만든다.
async fn project(pool: &PgPool, owner_id: Uuid, repository_id: i64) -> Uuid {
    let installation_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_installations (app_id, environment, installation_id, account_id,
         account_type, repository_selection, contents_read, metadata_read, status, verified_at)
         VALUES (10,'development',20,30,'Organization','selected',true,true,'active',now())
         ON CONFLICT (app_id, environment, installation_id) DO UPDATE SET account_id = 30
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let integration_id: Uuid = sqlx::query_scalar(
        "INSERT INTO github_integrations (user_id, installation_id, github_user_id, status,
         verified_at) VALUES ($1,$2,40,'active',now())
         ON CONFLICT (user_id, installation_id) DO UPDATE SET status = 'active'
         RETURNING id",
    )
    .bind(owner_id)
    .bind(installation_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let record = NewProject {
        owner_id,
        integration_id,
        repository_id,
        selected_branch: "main".into(),
    };
    create_project(pool, &record).await.unwrap().unwrap()
}

async fn rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM file_summaries")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// (적중 수, 미스 수)
async fn analyze(
    cache: &PgSummaryCache<'_>,
    project: &str,
    files: &[SourceFile],
) -> (usize, usize) {
    let report = try_analyze(cache, project, files).await.unwrap();
    assert!(report.summaries.iter().all(|s| s.summary == SUMMARY));
    let hits = report.summaries.iter().filter(|s| s.cached).count();
    (hits, report.misses)
}

async fn try_analyze(
    cache: &PgSummaryCache<'_>,
    project: &str,
    files: &[SourceFile],
) -> Result<Report, Box<Failure>> {
    let context = CallContext {
        permit: PERMIT,
        account: "account",
        service: "service",
        call_id: "call",
        job_id: "job",
        user_id: None,
        project_id: None,
        pricing: Pricing {
            input: 1,
            cached_input: 1,
            output: 1,
        },
        limits: Limits {
            daily_micro_credits: u64::MAX,
            concurrent_calls: 1,
            margin_percent: 0,
            user_daily_micro_credits: None,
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
    summarize(&Echo, &Ledger, cache, context, scope, &settings, files).await
}

#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn reanalysis_hit_rate_and_project_isolation(pool: PgPool) {
    let cipher = cipher();
    let cache = PgSummaryCache::new(pool.clone(), &cipher);
    let owner = user(&pool).await;
    let (p_id, q_id) = (
        project(&pool, owner, 1).await,
        project(&pool, owner, 2).await,
    );
    let (p, q) = (&p_id.to_string(), &q_id.to_string());
    let mut files: Vec<_> = (0..4)
        .map(|n| file(&format!("{n}.rs"), "1", &format!("fn f{n}() {{}}")))
        .collect();
    assert_eq!(analyze(&cache, p, &files).await, (0, 4));
    assert_eq!(analyze(&cache, p, &files).await, (4, 0));
    // 파일 하나만 바뀌면 적중률은 3/4이다.
    files[0] = file("0.rs", "2", "fn changed() {}");
    assert_eq!(analyze(&cache, p, &files).await, (3, 1));
    assert_eq!(analyze(&cache, q, &files).await, (0, 4));

    let plain: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM file_summaries WHERE position($1 in ciphertext) > 0",
    )
    .bind(SUMMARY.as_bytes())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(plain, 0);

    assert_eq!(cache.delete_project(p_id).await.unwrap(), 5);
    assert_eq!(analyze(&cache, p, &files).await, (0, 4));
    assert_eq!(analyze(&cache, q, &files).await, (4, 0));

    // 이전 마스터 키를 폐기하면 다시 요약해 새 키로 덮어쓴다.
    let rotated = EnvelopeCipher::new("k2", vec![("k2".to_owned(), [8; 32])]).unwrap();
    let cache = PgSummaryCache::new(pool, &rotated);
    assert_eq!(analyze(&cache, q, &files).await, (0, 4));
    assert_eq!(analyze(&cache, q, &files).await, (4, 0));
}

/// #379: Project 행이 지워지면 그 요약만 지워지고, 계정 삭제 cascade도 요약까지 닿는다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn summaries_follow_project_and_account_deletion(pool: PgPool) {
    let cipher = cipher();
    let cache = PgSummaryCache::new(pool.clone(), &cipher);
    let owner = user(&pool).await;
    let (p, q) = (
        project(&pool, owner, 1).await,
        project(&pool, owner, 2).await,
    );
    let files: Vec<_> = (0..3)
        .map(|n| file(&format!("{n}.rs"), "1", &format!("fn f{n}() {{}}")))
        .collect();
    analyze(&cache, &p.to_string(), &files).await;
    analyze(&cache, &q.to_string(), &files).await;
    assert_eq!(rows(&pool).await, 6);

    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(p)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(rows(&pool).await, 3);
    assert_eq!(analyze(&cache, &q.to_string(), &files).await, (3, 0));

    // account_deletion의 마지막 단계와 같은 물리 삭제.
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(rows(&pool).await, 0);
}

/// Project를 가리키지 않는 범위는 저장하지 않는다.
#[sqlx::test(migrator = "unfolding_adapters::db::MIGRATOR")]
async fn a_scope_that_is_not_a_project_is_not_stored(pool: PgPool) {
    let cipher = cipher();
    let cache = PgSummaryCache::new(pool.clone(), &cipher);
    let files = [file("0.rs", "1", "fn f() {}")];
    assert!(try_analyze(&cache, "golden", &files).await.is_err());
    let unknown = Uuid::from_u128(1).to_string();
    assert!(try_analyze(&cache, &unknown, &files).await.is_err());
    assert_eq!(rows(&pool).await, 0);
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
