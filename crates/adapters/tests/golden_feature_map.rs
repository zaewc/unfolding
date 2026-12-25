//! #43 완료 조건(골든셋에서 존재하지 않는 참조 0건) 측정.
//!
//! 기본 실행은 합성 사례와 고정 응답으로 inventory → tree-sitter 그래프 → Feature Mapper →
//! 골든 결과 형식까지의 연결만 확인한다. 실제 측정은 무시된 테스트이며 JEB를 호출한다(외부 전송).
//! 실제 측정은 공개 저장소의 고정 commit만 보내고, 누적 비용이 2,000크레딧에 닿으면 멈춘다.
//! `UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED=true`, `UNFOLDING_JEB_EVAL_TOKEN`,
//! `UNFOLDING_GOLDEN_SOURCE`(골든 README의 고정 commit checkout 디렉터리),
//! `UNFOLDING_GOLDEN_RESULTS`(결과를 쓸 디렉터리)가 필요하다. 모델은 `UNFOLDING_JEB_EVAL_MODEL`로 바꾼다.
//!
//! `cargo test -p unfolding-adapters --test golden_feature_map -- --ignored --nocapture`
//! 뒤에 `python3 scripts/eval_golden.py --results <결과> --source <checkout>`으로 채점한다.
//! 없는 참조 수는 채점기의 `missing_references`가 센다. 기술 목록은 같은 입력과 검증된 기능으로
//! Architecture/Technology Analyst(#44)를 한 번 더 호출해 채운다. 먼저 #42 파일 요약을 만들어 입력 한도를
//! 넘는 파일의 요약을 Feature Mapper에 넘긴다. Technology Analyst는 요약 입력이 없어 한도를 넘는 파일을
//! 보지 못하고, 검증된 기능 목록으로만 그 영향을 받는다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use unfolding_adapters::ai::{JEB_URL, Jeb};
use unfolding_adapters::analysis::syntax::extract_file;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::graph::{build_graph_with_go_module, go_module_path};
use unfolding_domain::analysis::extraction::inventory::{
    Config, Entry, EntryType, Outcome, inventory,
};
use unfolding_domain::analysis::interpretation::feature::Reference;
use unfolding_domain::analysis::interpretation::mapper::{
    MAPPER_VERSION, Mapping, Settings, map_features,
};
use unfolding_domain::analysis::interpretation::summary::{
    self, CacheError, Scope, SourceFile, SummaryCache, SummaryKey, summarize,
};
use unfolding_domain::analysis::interpretation::technology::{
    ANALYST_VERSION, Analysis, analyze, cite,
};
use unfolding_domain::analysis::review::EvidenceLevel;
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/golden");
// shortcut: 한 번의 호출에 담는 입력 한도를 고정했다. 모델 문맥 길이를 확인하면 맞춘다.
const MAX_INPUT_BYTES: usize = 100_000;

// ai-architecture.md의 JEB 크레딧 공식(신규입력×0.001 + 캐시입력×0.0001 + 출력×0.03)을 백만 토큰당으로 적었다.
const JEB_PRICING: Pricing = Pricing {
    input: 1_000,
    cached_input: 100,
    output: 30_000,
};
// #43 측정 승인 조건: 2,000크레딧에 닿으면 다음 저장소를 호출하지 않고 보고한다.
const BUDGET_MICRO_CREDITS: u64 = 2_000 * 1_000_000;

/// 정산된 비용을 더한다. 값을 모르는 호출은 따로 센다.
#[derive(Default)]
struct Tally {
    calls: AtomicU64,
    repairs: AtomicU64,
    micro_credits: AtomicU64,
    unknown: AtomicU64,
}

impl UsageLedger for Tally {
    async fn begin(&self, call: &CallStart, _: Limits) -> Result<(), BeginError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let repair = call.call_id.ends_with("-repair");
        self.repairs.fetch_add(repair.into(), Ordering::Relaxed);
        Ok(())
    }

    async fn settle(&self, record: UsageRecord) -> Result<(), LedgerError> {
        match record.micro_credits {
            Some(cost) => self.micro_credits.fetch_add(cost, Ordering::Relaxed),
            None => self.unknown.fetch_add(1, Ordering::Relaxed),
        };
        Ok(())
    }
}

/// 정해 둔 응답을 호출 순서대로 돌려주고, 받은 사용자 메시지를 기록한다.
struct Fixed {
    replies: Mutex<Vec<String>>,
    requests: Mutex<Vec<String>>,
}

impl Fixed {
    fn new(replies: Vec<String>) -> Self {
        Self {
            replies: Mutex::new(replies),
            requests: Mutex::default(),
        }
    }
}

impl Provider for Fixed {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        self.requests
            .lock()
            .expect("요청 목록")
            .push(request.messages[1].content().to_owned());
        Ok(Completion {
            content: self.replies.lock().expect("응답 목록").remove(0),
            usage: Usage {
                prompt_tokens: 1,
                cached_tokens: 0,
                completion_tokens: 1,
            },
        })
    }
}

/// 측정 한 번 동안만 쓰는 요약 캐시. 저장소마다 새로 만든다.
#[derive(Default)]
struct MemoryCache(Mutex<HashMap<SummaryKey, String>>);

impl SummaryCache for MemoryCache {
    async fn get(&self, key: &SummaryKey) -> Result<Option<String>, CacheError> {
        Ok(self.0.lock().expect("캐시").get(key).cloned())
    }

    async fn put(&self, key: SummaryKey, summary: String) -> Result<(), CacheError> {
        self.0.lock().expect("캐시").insert(key, summary);
        Ok(())
    }
}

/// 한 저장소의 측정 결과.
struct Measured {
    mapping: Mapping,
    analysis: Analysis,
    /// 요약하지 못한 항목(실패·미룸·경로 과다) 수.
    unsummarized: usize,
}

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

/// 골든 디렉터리 안의 합성 사례 파일을 `/` 구분 상대 경로로 나열한다.
fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("읽을 수 있는 디렉터리") {
            let path: PathBuf = entry.expect("디렉터리 항목").path();
            if std::fs::symlink_metadata(&path)
                .expect("파일 정보")
                .is_dir()
            {
                stack.push(path);
                continue;
            }
            let relative: Vec<_> = path
                .strip_prefix(root)
                .expect("checkout 안의 경로")
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push(relative.join("/"));
        }
    }
    out
}

/// 외부 checkout에서 커밋된 파일만 나열한다. 무시된 로컬 파일은 `git status`에 나오지 않으므로
/// 작업 트리를 훑지 않는다.
fn tracked(root: &Path) -> Vec<String> {
    git(root, &["ls-files", "-z"])
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect()
}

/// 경로·크기로 inventory 제외를 먼저 판단하고, 남은 UTF-8 파일만 읽는다.
fn read_files(root: &Path, paths: Vec<String>, config: &Config) -> Vec<(String, String)> {
    let mut out: Vec<_> = paths
        .into_iter()
        .filter_map(|path| {
            let full = root.join(&path);
            let meta = std::fs::symlink_metadata(&full).expect("파일 정보");
            let entry_type = if meta.is_symlink() {
                EntryType::Symlink
            } else if meta.is_dir() {
                // ls-files는 submodule을 디렉터리 경로로 돌려준다.
                EntryType::Submodule
            } else {
                EntryType::File
            };
            let probe = Entry {
                path: &path,
                size_bytes: meta.len(),
                entry_type,
                content: None,
            };
            if let Outcome::Exclude(_) = inventory(&probe, config) {
                return None;
            }
            let content = String::from_utf8(std::fs::read(&full).expect("파일 읽기")).ok()?;
            Some((path, content))
        })
        .collect();
    out.sort();
    out
}

async fn map_repository(
    provider: &impl Provider,
    ledger: &Tally,
    root: &Path,
    paths: Vec<String>,
    model: &str,
    call_id: &str,
    max_input_bytes: usize,
) -> Measured {
    let config = config();
    // 제품처럼 inventory(#35)를 통과한 파일만 그래프와 모델 입력에 쓴다.
    let included: Vec<_> = read_files(root, paths, &config)
        .into_iter()
        .filter_map(|(path, content)| {
            let entry = Entry {
                path: &path,
                size_bytes: content.len() as u64,
                entry_type: EntryType::File,
                content: Some(&content),
            };
            match inventory(&entry, &config) {
                outcome @ Outcome::Include { .. } => Some((path, outcome)),
                Outcome::Exclude(_) => None,
            }
        })
        .collect();
    let extractions: Vec<_> = included
        .iter()
        .filter_map(|(path, outcome)| match outcome {
            Outcome::Include { masked_content, .. } => extract_file(path, masked_content.as_str()),
            Outcome::Exclude(_) => None,
        })
        .collect();
    let paths: Vec<_> = included.iter().map(|(path, _)| path.as_str()).collect();
    // 루트 go.mod의 module 경로로 Go import의 내부·외부를 가른다(#444).
    let go_module = included.iter().find_map(|(path, outcome)| match outcome {
        Outcome::Include { masked_content, .. } if path == "go.mod" => {
            go_module_path(masked_content.as_str())
        }
        _ => None,
    });
    let graph = build_graph_with_go_module(&extractions, &paths, go_module.as_deref());
    // 결과 형식에 blob SHA가 없어 측정에서는 쓰지 않는다.
    let files: Vec<_> = included
        .iter()
        .filter_map(|(path, outcome)| {
            SourceFile::from_inventory(path, "unmeasured", outcome.clone())
        })
        .collect();
    let repair = format!("{call_id}-repair");
    let context = CallContext {
        permit: PERMIT,
        account: "eval",
        service: "golden-feature-map",
        call_id,
        job_id: call_id,
        user_id: None,
        project_id: None,
        pricing: JEB_PRICING,
        limits: Limits {
            daily_micro_credits: u64::MAX,
            concurrent_calls: 1,
            margin_percent: 0,
            user_daily_micro_credits: None,
        },
    };
    let settings = Settings {
        model: model.into(),
        max_tokens: 8_000,
        enable_thinking: false,
        timeout: Duration::from_secs(180),
        max_input_bytes,
    };
    // #42 요약을 먼저 만들어 입력 한도를 넘는 파일의 역할을 Feature Mapper에 알린다.
    // 한도에 든 파일도 함께 요약하며, 매퍼는 빠진 파일의 요약만 쓴다.
    let summary_call = format!("{call_id}-summary");
    let report = summarize(
        provider,
        ledger,
        &MemoryCache::default(),
        CallContext {
            call_id: &summary_call,
            job_id: &summary_call,
            ..context
        },
        Scope {
            project: "golden",
            access_generation: 1,
        },
        &summary::Settings {
            model: model.into(),
            max_tokens: 4_000,
            enable_thinking: false,
            timeout: Duration::from_secs(180),
            max_batch_bytes: 50_000,
            max_batch_items: 20,
            max_batches: 50,
        },
        &files,
    )
    .await
    .map_err(|failure| failure.error)
    .expect("파일 요약");
    let unsummarized = report.failed.len() + report.deferred.len() + report.path_too_long.len();
    let mapping = map_features(
        provider,
        ledger,
        context,
        &repair,
        &settings,
        &files,
        &report.summaries,
        &graph,
    )
    .await
    .expect("기능 매핑");
    let tech_call = format!("{call_id}-tech");
    let analysis = analyze(
        provider,
        ledger,
        CallContext {
            call_id: &tech_call,
            ..context
        },
        &format!("{tech_call}-repair"),
        &settings,
        &files,
        &graph,
        &mapping.verified.features,
    )
    .await
    .expect("기술 분석");
    Measured {
        mapping,
        analysis,
        unsummarized,
    }
}

/// 골든 README의 결과 형식. 근거 부족 기능·기술은 게시하지 않으므로 뺀다. 패턴은 채점 대상이 아니다.
fn golden_result(commit: &str, mapping: &Mapping, analysis: &Analysis) -> serde_json::Value {
    let claim = |name: &str, level: EvidenceLevel, evidence: &[Reference]| {
        (level != EvidenceLevel::Insufficient).then(|| {
            let evidence: Vec<_> = evidence.iter().map(cite).collect();
            serde_json::json!({ "name": name, "evidence": evidence })
        })
    };
    let features: Vec<_> = (mapping.verified.features.iter())
        .filter_map(|feature| claim(&feature.name, feature.level, &feature.evidence))
        .collect();
    let technologies: Vec<_> = (analysis.technologies.iter())
        .filter_map(|tech| claim(&tech.name, tech.level, &tech.evidence))
        .collect();
    serde_json::json!({ "commit": commit, "features": features, "technologies": technologies })
}

/// 전후 비교(`scripts/compare_golden.py`)에 쓰는 실행 정보. 개수와 버전만 담고 코드는 담지 않는다.
fn run_block(model: &str, ledger: &Tally, measured: &Measured) -> serde_json::Value {
    let Measured {
        mapping, analysis, ..
    } = measured;
    let kept = mapping.verified.features.len()
        + analysis.technologies.len()
        + analysis.patterns.len()
        + analysis.withheld;
    serde_json::json!({
        "model": model,
        "versions": [summary::SUMMARY_VERSION, mapping.version, analysis.version],
        "calls": ledger.calls.load(Ordering::Relaxed),
        "repairs": ledger.repairs.load(Ordering::Relaxed),
        "micro_credits": ledger.micro_credits.load(Ordering::Relaxed),
        "unknown_charges": ledger.unknown.load(Ordering::Relaxed),
        "kept": kept,
        "removed": mapping.verified.removed + analysis.removed,
        "omitted_files": mapping.omitted.len(),
        "unsummarized": measured.unsummarized,
    })
}

/// 근거 부족으로 결과에서 빠진 기술의 이름과 근거. #444의 "Go 기술이 Insufficient로 걸러진다" 추정을 확인한다.
fn filtered_technologies(analysis: &Analysis) -> Vec<serde_json::Value> {
    (analysis.technologies.iter())
        .filter(|tech| tech.level == EvidenceLevel::Insufficient)
        .map(|tech| {
            let evidence: Vec<_> = tech.evidence.iter().map(cite).collect();
            serde_json::json!({ "name": tech.name, "evidence": evidence })
        })
        .collect()
}

fn git(source: &Path, args: &[&str]) -> String {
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
    String::from_utf8(output.stdout).expect("git 출력")
}

#[tokio::test]
async fn synthetic_golden_case_keeps_only_existing_references() {
    let reply = serde_json::json!({ "features": [
        { "name": "Health check endpoint", "evidence": ["app.py:7-10#/health", "app.py:99"] },
        { "name": "Cluster", "evidence": ["app.py:7#Kubernetes", "k8s.yaml:1"] },
    ]});
    let tech_reply = serde_json::json!({
        "technologies": [
            { "name": "Python", "usage": "app code", "evidence": ["app.py:7-10"] },
            { "name": "Kubernetes", "usage": "only named", "evidence": ["k8s.yaml:1"] },
        ],
        "patterns": [{ "name": "One file", "explanation": "x", "evidence": ["app.py:7"] }],
    });
    let source = Path::new(GOLDEN).join("injection");
    let paths = walk(&source);
    let summary_reply =
        serde_json::json!({ "files": [{ "id": 0, "summary": "Health endpoint." }] });
    let ledger = Tally::default();
    let measured = map_repository(
        &Fixed::new(vec![
            summary_reply.to_string(),
            reply.to_string(),
            tech_reply.to_string(),
        ]),
        &ledger,
        &source,
        paths,
        "model",
        "mock",
        MAX_INPUT_BYTES,
    )
    .await;
    assert_eq!(
        run_block("model", &ledger, &measured),
        serde_json::json!({
            "model": "model",
            "versions": [summary::SUMMARY_VERSION, MAPPER_VERSION, ANALYST_VERSION],
            "calls": 3,
            "repairs": 0,
            "micro_credits": 93_000,
            "unknown_charges": 0,
            "kept": 1 + measured.analysis.technologies.len() + 1,
            "removed": 2,
            "omitted_files": 0,
            "unsummarized": 0,
        })
    );
    let Measured {
        mapping, analysis, ..
    } = measured;
    // 고정 응답의 토큰(입력 1, 출력 1)이 요약·매퍼·분석 세 호출 모두 JEB 단가로 정산된다.
    assert_eq!(
        ledger.micro_credits.load(Ordering::Relaxed),
        3 * (1_000 + 30_000)
    );
    assert_eq!(mapping.verified.removed, 1);
    assert_eq!((analysis.removed, analysis.withheld), (1, 1));
    assert_eq!(
        golden_result("synthetic", &mapping, &analysis),
        serde_json::json!({
            "commit": "synthetic",
            "features": [{ "name": "Health check endpoint", "evidence": ["app.py:7-10#/health"] }],
            "technologies": [{ "name": "Python", "evidence": ["app.py:7-10"] }],
        })
    );
}

#[tokio::test]
async fn files_over_the_input_limit_reach_the_mapper_as_summaries() {
    let root = std::env::temp_dir().join(format!("golden-summary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("임시 디렉터리");
    std::fs::write(root.join("a.py"), "def a():\n    return 1\n").expect("파일 쓰기");
    let big = "def b():\n    return 2\n".repeat(20);
    std::fs::write(root.join("b.py"), big).expect("파일 쓰기");
    let provider = Fixed::new(vec![
        serde_json::json!({ "files": [
            { "id": 0, "summary": "Small helper." },
            { "id": 1, "summary": "Large user module." },
        ]})
        .to_string(),
        serde_json::json!({ "features": [] }).to_string(),
        serde_json::json!({ "technologies": [], "patterns": [] }).to_string(),
    ]);
    let ledger = Tally::default();
    // a.py만 한도에 든다.
    let measured = map_repository(
        &provider,
        &ledger,
        &root,
        vec!["a.py".into(), "b.py".into()],
        "model",
        "mock",
        120,
    )
    .await;
    std::fs::remove_dir_all(&root).expect("임시 디렉터리 정리");

    assert_eq!(measured.mapping.omitted, ["b.py"]);
    assert_eq!(measured.unsummarized, 0);
    let requests = provider.requests.lock().expect("요청 목록");
    let mapper: serde_json::Value = serde_json::from_str(&requests[1]).expect("매퍼 입력");
    assert_eq!(
        mapper["summaries"],
        serde_json::json!([{ "path": "b.py", "summary": "Large user module." }])
    );
    assert!(!requests[1].contains("return 2"));
}

#[test]
fn external_checkouts_list_only_tracked_files() {
    let root = std::env::temp_dir().join(format!("golden-tracked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("node_modules")).expect("임시 디렉터리");
    for (path, content) in [
        (".gitignore", "local.py\n"),
        ("app.py", "print(1)\n"),
        ("local.py", "SECRET = 1\n"),
        ("untracked.py", "x = 1\n"),
        ("node_modules/lib.js", "x\n"),
    ] {
        std::fs::write(root.join(path), content).expect("파일 쓰기");
    }
    git(&root, &["init", "-q"]);
    git(
        &root,
        &["add", ".gitignore", "app.py", "node_modules/lib.js"],
    );
    let paths = tracked(&root);
    assert_eq!(paths, [".gitignore", "app.py", "node_modules/lib.js"]);
    let read: Vec<_> = read_files(&root, paths, &config())
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert_eq!(read, [".gitignore", "app.py"]);
    std::fs::remove_dir_all(&root).expect("임시 디렉터리 정리");
}

#[tokio::test]
#[ignore = "JEB를 호출한다. 모듈 문서 참고"]
async fn write_golden_feature_results() {
    assert_eq!(
        std::env::var("UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED").as_deref(),
        Ok("true"),
        "외부 AI 전송이 꺼져 있다"
    );
    let token = std::env::var("UNFOLDING_JEB_EVAL_TOKEN").expect("UNFOLDING_JEB_EVAL_TOKEN");
    let checkouts =
        PathBuf::from(std::env::var("UNFOLDING_GOLDEN_SOURCE").expect("UNFOLDING_GOLDEN_SOURCE"));
    let results =
        PathBuf::from(std::env::var("UNFOLDING_GOLDEN_RESULTS").expect("UNFOLDING_GOLDEN_RESULTS"));
    // #360과 같이 2026-12-07에 JEB가 나열한 유일한 대화 모델을 기본으로 둔다.
    let model = std::env::var("UNFOLDING_JEB_EVAL_MODEL").unwrap_or_else(|_| "flash-next".into());

    let mut goldens: Vec<_> = std::fs::read_dir(GOLDEN)
        .expect("골든 디렉터리")
        .map(|entry| entry.expect("디렉터리 항목").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter(|path| path.file_stem().is_some_and(|stem| stem != "thresholds"))
        .collect();
    goldens.sort();
    let mut runs = Vec::new();
    // 호출 전에 모든 checkout이 고정 commit이고 변경이 없는지 확인한다.
    for path in goldens {
        let name = path
            .file_stem()
            .expect("파일 이름")
            .to_string_lossy()
            .into_owned();
        let golden: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("골든 읽기"))
                .expect("골든 JSON");
        // 승인 범위는 공개 저장소의 고정 commit뿐이다. 합성 사례는 고정 응답 테스트에서만 돈다.
        if golden["local"].is_string() {
            continue;
        }
        let commit = golden["commit"].as_str().expect("골든 commit").to_string();
        let source = checkouts.join(&name);
        assert_eq!(
            git(&source, &["rev-parse", "HEAD"]).trim(),
            commit,
            "{name}"
        );
        assert!(
            git(&source, &["status", "--porcelain"]).is_empty(),
            "{name}: 변경이 있다"
        );
        let paths = tracked(&source);
        runs.push((name, commit, source, paths));
    }

    let provider = Jeb::new(
        unfolding_adapters::github_oauth::http_client().expect("HTTP 클라이언트"),
        JEB_URL,
        token,
    );
    std::fs::create_dir_all(&results).expect("결과 디렉터리");
    let (mut spent, mut unknown) = (0, 0);
    for (name, commit, source, paths) in runs {
        // 실행 정보를 저장소마다 남기려고 원장을 나눈다. 예산은 합계로 본다.
        let ledger = Tally::default();
        assert!(
            spent < BUDGET_MICRO_CREDITS,
            "2,000크레딧에 닿아 {name}부터 멈춘다: {spent} micro-credits"
        );
        let call_id = format!("golden-{name}");
        let measured = map_repository(
            &provider,
            &ledger,
            &source,
            paths,
            &model,
            &call_id,
            MAX_INPUT_BYTES,
        )
        .await;
        spent += ledger.micro_credits.load(Ordering::Relaxed);
        unknown += ledger.unknown.load(Ordering::Relaxed);
        let run = run_block(&model, &ledger, &measured);
        let Measured {
            mapping,
            analysis,
            unsummarized,
        } = measured;
        println!(
            "{name}: features={} removed={} technologies={} patterns={} withheld_patterns={} omitted_files={} unsummarized={} total_micro_credits={} unknown_charges={}",
            mapping.verified.features.len(),
            mapping.verified.removed,
            analysis.technologies.len(),
            analysis.patterns.len(),
            analysis.withheld,
            mapping.omitted.len(),
            unsummarized,
            spent,
            unknown,
        );
        println!(
            "{name}: filtered_technologies={}",
            serde_json::Value::Array(filtered_technologies(&analysis))
        );
        let mut result = golden_result(&commit, &mapping, &analysis);
        result["run"] = run;
        std::fs::write(
            results.join(format!("{name}.json")),
            serde_json::to_string_pretty(&result).expect("결과 JSON"),
        )
        .expect("결과 쓰기");
    }
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
