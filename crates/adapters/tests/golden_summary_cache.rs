//! #42 완료 조건(재분석 시 캐시 적중률) 측정.
//!
//! 골든 공개 저장소의 고정 commit까지 first-parent 이력을 오래된 순서로 하나의 캐시에 요약하고,
//! commit마다 적중 수를 출력한다. 적중 여부는 캐시 키(blob SHA·마스킹 청크 SHA-256·요약 버전 등)로만
//! 정해지므로 받은 항목을 그대로 요약해 돌려주는 mock 모델을 쓴다. 외부 전송과 비용은 없다.
//!
//! `UNFOLDING_GOLDEN_SOURCE`(골든 README의 checkout 디렉터리, 이력 포함 clone)가 필요하다.
//! `cargo test -p unfolding-adapters --test golden_summary_cache -- --ignored --nocapture`

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::inventory::{
    Config, Entry, EntryType, Outcome, inventory,
};
use unfolding_domain::analysis::interpretation::summary::*;
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/golden");
// 고정 commit을 포함해 측정할 first-parent commit 수.
const HISTORY: usize = 20;

/// 받은 항목마다 같은 요약을 돌려준다.
struct Echo;

impl Provider for Echo {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        let items: Vec<serde_json::Value> =
            serde_json::from_str(request.messages[1].content()).unwrap();
        let files: Vec<_> = items
            .iter()
            .map(|item| serde_json::json!({ "id": item["id"], "summary": "summary" }))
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
/// 요약 캐시의 메모리 구현.
struct MemoryCache(Mutex<HashMap<SummaryKey, String>>);

impl SummaryCache for MemoryCache {
    async fn get(&self, key: &SummaryKey) -> Result<Option<String>, CacheError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }

    async fn put(&self, key: SummaryKey, summary: String) -> Result<(), CacheError> {
        self.0.lock().unwrap().insert(key, summary);
        Ok(())
    }
}

// golden_feature_map.rs와 같은 inventory 설정.
fn config() -> Config {
    Config {
        max_file_bytes: 1_048_576,
        user_exclude: vec![],
        vendor_dirs: vec!["node_modules".into(), "vendor".into(), "third_party".into()],
        generated_patterns: vec!["dist/**".into(), "build/**".into(), "*.min.js".into()],
        secret_file_patterns: vec![
            ".env*".into(),
            "*.pem".into(),
            "*.key".into(),
            "id_rsa*".into(),
        ],
        binary_extensions: vec![
            ".png".into(),
            ".jpg".into(),
            ".gif".into(),
            ".pdf".into(),
            ".zip".into(),
        ],
    }
}

fn git(source: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new("git")
        .arg("-C")
        .arg(source)
        .args(args)
        .output()
        .expect("git 실행");
    assert!(
        output.status.success(),
        "git {args:?} 실패: {}",
        source.display()
    );
    output.stdout
}

/// commit의 트리에서 inventory를 통과한 소스 파일을 실제 blob SHA와 함께 만든다.
fn files_at(source: &Path, commit: &str, config: &Config) -> Vec<SourceFile> {
    let tree = git(source, &["ls-tree", "-r", "-z", "--long", commit]);
    String::from_utf8(tree)
        .expect("ls-tree 출력")
        .split('\0')
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            // `<mode> <type> <sha> <size>\t<path>`
            let (meta, path) = line.split_once('\t').expect("ls-tree 형식");
            let meta: Vec<_> = meta.split_whitespace().collect();
            let (mode, sha, size) = (meta[0], meta[2], meta[3]);
            let entry_type = match (mode, meta[1]) {
                ("120000", _) => EntryType::Symlink,
                (_, "commit") => EntryType::Submodule,
                _ => EntryType::File,
            };
            let probe = Entry {
                path,
                size_bytes: size.parse().unwrap_or(0),
                entry_type,
                content: None,
            };
            if let Outcome::Exclude(_) = inventory(&probe, config) {
                return None;
            }
            let content = String::from_utf8(git(source, &["cat-file", "blob", sha])).ok()?;
            let entry = Entry {
                path,
                size_bytes: content.len() as u64,
                entry_type: EntryType::File,
                content: Some(&content),
            };
            SourceFile::from_inventory(path, sha, inventory(&entry, config))
        })
        .collect()
}

/// 오래된 commit부터 같은 캐시로 요약하고 commit마다 (적중 수, 미스 수)를 돌려준다.
async fn measure(source: &Path, commits: &[String]) -> Vec<(usize, usize)> {
    let config = config();
    let cache = MemoryCache::default();
    let settings = Settings {
        model: "mock".into(),
        max_tokens: 4_000,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
        max_batch_bytes: 50_000,
        max_batch_items: 20,
        max_batches: 10_000,
    };
    let mut out = Vec::new();
    for commit in commits {
        let files = files_at(source, commit, &config);
        let context = CallContext {
            permit: PERMIT,
            account: "eval",
            service: "golden-summary-cache",
            call_id: commit,
            job_id: commit,
            user_id: None,
            project_id: None,
            pricing: Pricing {
                input: 0,
                cached_input: 0,
                output: 0,
            },
            limits: Limits {
                daily_micro_credits: u64::MAX,
                concurrent_calls: 1,
                margin_percent: 0,
                user_daily_micro_credits: None,
            },
        };
        let scope = Scope {
            project: "golden",
            access_generation: 1,
        };
        let report = summarize(&Echo, &Ledger, &cache, context, scope, &settings, &files)
            .await
            .expect("요약");
        assert!(report.failed.is_empty() && report.deferred.is_empty());
        let hits = report.summaries.iter().filter(|s| s.cached).count();
        out.push((hits, report.misses));
    }
    out
}

/// `commit`까지의 first-parent 이력을 오래된 순서로 `n`개 돌려준다.
fn history(source: &Path, commit: &str, n: usize) -> Vec<String> {
    let log = git(
        source,
        &[
            "rev-list",
            "--first-parent",
            &format!("--max-count={n}"),
            commit,
        ],
    );
    let mut commits: Vec<_> = String::from_utf8(log)
        .expect("rev-list 출력")
        .lines()
        .map(str::to_string)
        .collect();
    commits.reverse();
    commits
}

#[tokio::test]
async fn changed_blob_misses_and_unchanged_blobs_hit() {
    let root = std::env::temp_dir().join(format!("golden-summary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("임시 디렉터리");
    let commit = |message: &str| {
        git(&root, &["add", "-A"]);
        git(
            &root,
            &["-c", "user.name=t", "-c", "user.email=t@example.invalid"]
                .into_iter()
                .chain(["commit", "-q", "-m", message])
                .collect::<Vec<_>>(),
        );
    };
    git(&root, &["init", "-q"]);
    for name in ["a", "b", "c"] {
        std::fs::write(
            root.join(format!("{name}.py")),
            format!("def {name}(): pass\n"),
        )
        .expect("파일 쓰기");
    }
    std::fs::write(root.join("logo.png"), "x").expect("파일 쓰기");
    commit("first");
    std::fs::write(root.join("a.py"), "def changed(): pass\n").expect("파일 쓰기");
    commit("second");
    let commits = history(&root, "HEAD", 5);
    assert_eq!(commits.len(), 2);
    // 바이너리는 빠지고, 두 번째 commit에서는 바뀐 a.py만 미스다.
    assert_eq!(measure(&root, &commits).await, [(0, 3), (2, 1)]);
    std::fs::remove_dir_all(&root).expect("임시 디렉터리 정리");
}

#[tokio::test]
#[ignore = "골든 저장소 checkout이 필요하다. 모듈 문서 참고"]
async fn report_golden_reanalysis_hit_rate() {
    let checkouts =
        PathBuf::from(std::env::var("UNFOLDING_GOLDEN_SOURCE").expect("UNFOLDING_GOLDEN_SOURCE"));
    let mut goldens: Vec<_> = std::fs::read_dir(GOLDEN)
        .expect("골든 디렉터리")
        .map(|entry| entry.expect("디렉터리 항목").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter(|path| path.file_stem().is_some_and(|stem| stem != "thresholds"))
        .collect();
    goldens.sort();
    for path in goldens {
        let golden: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("골든 읽기"))
                .expect("골든 JSON");
        // 합성 사례는 이력이 없다.
        if golden["local"].is_string() {
            continue;
        }
        let name = path.file_stem().expect("파일 이름").to_string_lossy();
        let commit = golden["commit"].as_str().expect("골든 commit");
        let source = checkouts.join(name.as_ref());
        let commits = history(&source, commit, HISTORY);
        let counts = measure(&source, &commits).await;
        // 첫 commit은 빈 캐시라 재분석 합계에서 뺀다.
        let (hits, misses) = counts[1..]
            .iter()
            .fold((0, 0), |(h, m), (hit, miss)| (h + hit, m + miss));
        let per_commit: Vec<_> = counts
            .iter()
            .map(|(h, m)| format!("{h}/{}", h + m))
            .collect();
        println!(
            "{name}: commits={} reanalysis_hits={hits}/{} rate={:.3} per_commit=[{}]",
            commits.len(),
            hits + misses,
            hits as f64 / (hits + misses).max(1) as f64,
            per_commit.join(" "),
        );
    }
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
