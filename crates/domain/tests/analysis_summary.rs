use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType, inventory};
use unfolding_domain::analysis::interpretation::summary::*;
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

/// 받은 파일마다 요약을 돌려주고 요청 본문을 남긴다.
#[derive(Default)]
struct Echo {
    requests: Mutex<Vec<String>>,
    /// 첫 응답에서 파일 하나를 빠뜨린다.
    drop_first: bool,
    /// 번호(0부터)별로 넣는 공급자 오류.
    errors: HashMap<usize, ErrorKind>,
}

impl Provider for Echo {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        let mut requests = self.requests.lock().unwrap();
        let input = request.messages[1].content();
        let files: Vec<serde_json::Value> = serde_json::from_str(input).unwrap();
        let skip = usize::from(self.drop_first && requests.is_empty());
        requests.push(input.to_owned());
        if let Some(&kind) = self.errors.get(&(requests.len() - 1)) {
            return Err(ProviderError {
                kind,
                charge: Charge::None,
            });
        }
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
    try_run(provider, cache, project, files, 10).await.unwrap()
}

async fn try_run(
    provider: &Echo,
    cache: &Memory,
    project: &str,
    files: &[SourceFile],
    max_batches: usize,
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
        max_batch_bytes: 100,
        max_batch_items: 2,
        max_batches,
    };
    summarize(provider, &Ledger, cache, context, scope, &settings, files).await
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
        file(&"p".repeat(100), "4", "x"),
    ];
    let first = run(&provider, &cache, "p", &files).await;
    assert_eq!(hits(&first), (0, 3));
    assert_eq!(first.path_too_long, ["p".repeat(100)]);
    assert_eq!(first.misses, 3);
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
async fn large_file_is_summarized_in_chunks() {
    let (provider, cache) = (Echo::default(), Memory::default());
    // 40바이트 줄 4개와, 한도보다 긴 여러 바이트 글자 한 줄.
    let content = format!("{}\n", "a".repeat(39)).repeat(4) + &"가".repeat(50);
    let files = [file("big.rs", "1", &content)];
    let report = run(&provider, &cache, "p", &files).await;
    let lines: Vec<_> = report.summaries.iter().map(|s| s.lines).collect();
    assert_eq!(lines, [(1, 2), (3, 4), (5, 5), (5, 5)]);

    // 보낸 청크를 이어 붙이면 빠짐없이 원래 내용이다.
    let sent: String = provider
        .requests
        .lock()
        .unwrap()
        .iter()
        .flat_map(|r| serde_json::from_str::<Vec<serde_json::Value>>(r).unwrap())
        .map(|item| item["content"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(sent, content);

    assert_eq!(hits(&run(&provider, &cache, "p", &files).await), (4, 4));
}

#[tokio::test]
async fn small_content_fits_beside_a_long_path() {
    // 경로를 빼면 3바이트가 남는다. 들어가면 보내고, 나눠야 하면 건너뛴다.
    let (fits, splits) = ("a".repeat(97), "b".repeat(97));
    let files = [file(&fits, "1", "x"), file(&splits, "2", "xxxx")];
    let report = run(&Echo::default(), &Memory::default(), "p", &files).await;
    assert_eq!(report.summaries[0].path, fits);
    assert_eq!(report.summaries.len(), 1);
    assert_eq!(report.path_too_long, [splits]);
}

#[tokio::test]
async fn bad_batch_is_skipped_but_other_errors_stop_with_the_partial_report() {
    let provider = Echo {
        errors: HashMap::from([(0, ErrorKind::Truncated), (2, ErrorKind::Upstream)]),
        ..Echo::default()
    };
    // 파일 2개씩 네 묶음이 되며, 세 번 호출만 허용한다. 빈 파일은 보내지 않는다.
    let mut files: Vec<_> = (0..7)
        .map(|n| file(&format!("{n}.rs"), "1", "fn f() {}"))
        .collect();
    files.push(file("empty.rs", "1", "\n"));
    let failure = try_run(&provider, &Memory::default(), "p", &files, 3)
        .await
        .unwrap_err();
    assert!(matches!(failure.error, SummaryError::Stage(_)));
    let report = failure.report;
    assert_eq!(report.misses, 7);
    assert_eq!(report.failed.len(), 2);
    assert_eq!(report.summaries.len(), 2);
    assert_eq!(report.deferred.len(), 1);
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

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();

/// #586: 공급자로 가는 요청에는 마스킹된 내용과 경로·묶음 id만 있다. 이메일·전화번호 원문,
/// 커밋 작성자나 저장소 주소 같은 필드는 없다.
#[tokio::test]
async fn provider_request_carries_masked_content_and_no_identity_fields() {
    let (provider, cache) = (Echo::default(), Memory::default());
    let files = [file("users.ts", "9", "// a@example.com 010-1234-5678\n")];
    run(&provider, &cache, "p", &files).await;

    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let sent: Vec<serde_json::Value> = serde_json::from_str(&requests[0]).unwrap();
    for item in &sent {
        let mut keys: Vec<&str> = item
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["content", "id", "path"]);
    }
    assert!(!requests[0].contains("a@example.com"));
    assert!(!requests[0].contains("010-1234-5678"));
    assert!(requests[0].contains("[REDACTED:email_address]"));
    assert!(requests[0].contains("[REDACTED:phone_number]"));
}
