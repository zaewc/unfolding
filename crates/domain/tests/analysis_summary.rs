use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType, inventory};
use unfolding_domain::analysis::interpretation::summary::*;

/// 받은 파일마다 요약을 돌려주고 요청 본문을 남긴다.
#[derive(Default)]
struct Echo {
    requests: Mutex<Vec<String>>,
    /// 첫 응답에서 파일 하나를 빠뜨린다.
    drop_first: bool,
}

impl Provider for Echo {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        let mut requests = self.requests.lock().unwrap();
        let input = &request.messages[1].content;
        let files: Vec<serde_json::Value> = serde_json::from_str(input).unwrap();
        let skip = usize::from(self.drop_first && requests.is_empty());
        requests.push(input.clone());
        let files: Vec<_> = files
            .iter()
            .skip(skip)
            .map(|file| serde_json::json!({ "id": file["id"], "summary": "role" }))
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

#[derive(Default)]
struct Memory(Mutex<HashMap<SummaryKey, String>>);

impl SummaryCache for Memory {
    async fn get(&self, key: &SummaryKey) -> Result<Option<String>, CacheError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }

    async fn put(&self, key: SummaryKey, summary: String) -> Result<(), CacheError> {
        self.0.lock().unwrap().insert(key, summary);
        Ok(())
    }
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

async fn run(provider: &Echo, cache: &Memory, project: &str, files: &[SourceFile]) -> Report {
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
        max_batch_bytes: 100,
        max_batch_items: 2,
    };
    summarize(provider, &Ledger, cache, context, scope, &settings, files)
        .await
        .unwrap()
}

/// (적중 수, 전체 수)
fn hits(report: &Report) -> (usize, usize) {
    let cached = report.summaries.iter().filter(|s| s.cached).count();
    (cached, report.summaries.len())
}

#[tokio::test]
async fn reanalysis_only_sends_changed_files() {
    let (provider, cache) = (Echo::default(), Memory::default());
    let mut files = vec![
        file("a.rs", "1", "fn a() {}"),
        file("b.rs", "2", "fn b() {}"),
        file("c.rs", "3", "fn c() {}"),
        file("big.rs", "4", &"x".repeat(200)),
        file("empty.rs", "6", "\n"),
    ];
    let first = run(&provider, &cache, "p", &files).await;
    assert_eq!(hits(&first), (0, 3));
    assert_eq!(first.too_large, ["big.rs"]);
    // 파일 2개 제한으로 두 묶음이 된다.
    assert_eq!(provider.requests.lock().unwrap().len(), 2);

    assert_eq!(hits(&run(&provider, &cache, "p", &files).await), (3, 3));
    assert_eq!(provider.requests.lock().unwrap().len(), 2);

    files[1] = file("b.rs", "5", "fn b2() {}");
    assert_eq!(hits(&run(&provider, &cache, "p", &files).await), (2, 3));
    assert!(!provider.requests.lock().unwrap()[2].contains("a.rs"));

    // 다른 project는 같은 blob이어도 재사용하지 않는다.
    assert_eq!(hits(&run(&provider, &cache, "q", &files).await), (0, 3));
}

#[tokio::test]
async fn same_blob_with_different_masked_input_misses() {
    let (provider, cache) = (Echo::default(), Memory::default());
    // 마스킹 결과가 길이까지 같게 달라져도 다시 요약한다.
    run(&provider, &cache, "p", &[file("a.rs", "1", "old")]).await;
    let report = run(&provider, &cache, "p", &[file("a.rs", "1", "new")]).await;
    assert_eq!(hits(&report), (0, 1));
}

#[tokio::test]
async fn secrets_are_masked_and_a_missing_path_is_repaired() {
    let provider = Echo {
        drop_first: true,
        ..Echo::default()
    };
    // 합성 값이며 저장소의 secret 검사에 걸리지 않게 나눠 쓴다.
    let secret = format!("AKIA{}", "ABCDEFGHIJKLMNOP");
    let files = [file("a.rs", "1", &secret)];
    let report = run(&provider, &Memory::default(), "p", &files).await;
    assert_eq!(hits(&report), (0, 1));
    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("REDACTED") && !requests[0].contains(&secret));
}
