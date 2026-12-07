//! #43 완료 조건(골든셋에서 존재하지 않는 참조 0건) 측정.
//!
//! 기본 실행은 합성 사례와 고정 응답으로 inventory → tree-sitter 그래프 → Feature Mapper →
//! 골든 결과 형식까지의 연결만 확인한다. 실제 측정은 무시된 테스트이며 JEB를 호출한다(외부 전송).
//! `UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED=true`, `UNFOLDING_JEB_EVAL_TOKEN`,
//! `UNFOLDING_GOLDEN_SOURCE`(골든 README의 고정 commit checkout 디렉터리),
//! `UNFOLDING_GOLDEN_RESULTS`(결과를 쓸 디렉터리)가 필요하다. 모델은 `UNFOLDING_JEB_EVAL_MODEL`로 바꾼다.
//!
//! `cargo test -p unfolding-adapters --test golden_feature_map -- --ignored --nocapture`
//! 뒤에 `python3 scripts/eval_golden.py --results <결과> --source <checkout>`으로 채점한다.
//! 기술 목록은 #44 범위라 비워 두므로 기술 지표는 실패로 나온다. #43은 `missing_references`만 본다.

use std::path::{Path, PathBuf};
use std::time::Duration;

use unfolding_adapters::ai::{JEB_URL, Jeb};
use unfolding_adapters::analysis::syntax::extract_file;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::graph::build_graph;
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType, inventory};
use unfolding_domain::analysis::interpretation::mapper::{Mapping, Settings, map_features};
use unfolding_domain::analysis::interpretation::summary::SourceFile;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/golden");
// shortcut: 한 번의 호출에 담는 입력 한도를 고정했다. 모델 문맥 길이를 확인하면 맞춘다.
const MAX_INPUT_BYTES: usize = 100_000;

struct NoLedger;

impl UsageLedger for NoLedger {
    async fn begin(&self, _: &CallStart, _: Limits) -> Result<(), BeginError> {
        Ok(())
    }

    async fn settle(&self, _: UsageRecord) -> Result<(), LedgerError> {
        Ok(())
    }
}

/// 정해 둔 응답을 돌려준다.
struct Fixed(String);

impl Provider for Fixed {
    async fn complete(&self, _: &ChatRequest) -> Result<Completion, ProviderError> {
        Ok(Completion {
            content: self.0.clone(),
            usage: Usage {
                prompt_tokens: 1,
                cached_tokens: 0,
                completion_tokens: 1,
            },
        })
    }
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

/// `.git`을 뺀 파일을 `/` 구분 상대 경로순으로 읽는다. UTF-8이 아닌 파일은 분석하지 않는다.
fn read_tree(root: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("readable directory") {
            let path: PathBuf = entry.expect("entry").path();
            let kind = std::fs::symlink_metadata(&path)
                .expect("metadata")
                .file_type();
            if kind.is_dir() && path.file_name().is_some_and(|name| name != ".git") {
                stack.push(path);
            } else if kind.is_file() {
                let relative = path.strip_prefix(root).expect("prefix");
                let relative: Vec<_> = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                if let Ok(content) = String::from_utf8(std::fs::read(&path).expect("file")) {
                    out.push((relative.join("/"), content));
                }
            }
        }
    }
    out.sort();
    out
}

async fn map_repository(
    provider: &impl Provider,
    root: &Path,
    model: &str,
    call_id: &str,
) -> Mapping {
    let tree = read_tree(root);
    let config = config();
    let files: Vec<_> = tree
        .iter()
        .filter_map(|(path, content)| {
            let entry = Entry {
                path,
                size_bytes: content.len() as u64,
                entry_type: EntryType::File,
                content: Some(content),
            };
            // 결과 형식에 blob SHA가 없어 측정에서는 쓰지 않는다.
            SourceFile::from_inventory(path, "unmeasured", inventory(&entry, &config))
        })
        .collect();
    let extractions: Vec<_> = tree
        .iter()
        .filter_map(|(path, content)| extract_file(path, content))
        .collect();
    let paths: Vec<_> = tree.iter().map(|(path, _)| path.as_str()).collect();
    let graph = build_graph(&extractions, &paths);
    let repair = format!("{call_id}-repair");
    let context = CallContext {
        account: "eval",
        service: "golden-feature-map",
        call_id,
        job_id: call_id,
        pricing: Pricing {
            input: 0,
            cached_input: 0,
            output: 0,
        },
        limits: Limits {
            daily_micro_credits: u64::MAX,
            concurrent_calls: 1,
            margin_percent: 0,
        },
    };
    let settings = Settings {
        model: model.into(),
        max_tokens: 8_000,
        enable_thinking: false,
        timeout: Duration::from_secs(180),
        max_input_bytes: MAX_INPUT_BYTES,
    };
    map_features(
        provider,
        &NoLedger,
        context,
        &repair,
        &settings,
        &files,
        &[],
        &graph,
    )
    .await
    .expect("기능 매핑")
}

/// 골든 README의 결과 형식. 기술은 #44 범위라 비운다.
fn golden_result(commit: &str, mapping: &Mapping) -> serde_json::Value {
    let features: Vec<_> = mapping
        .verified
        .features
        .iter()
        .map(|feature| {
            let evidence: Vec<_> = feature
                .evidence
                .iter()
                .map(|found| {
                    let (start, end) = found.lines;
                    match &found.symbol {
                        Some(symbol) => format!("{}:{start}-{end}#{symbol}", found.path),
                        None => format!("{}:{start}-{end}", found.path),
                    }
                })
                .collect();
            serde_json::json!({ "name": feature.name, "evidence": evidence })
        })
        .collect();
    serde_json::json!({ "commit": commit, "features": features, "technologies": [] })
}

/// `scripts/eval_golden.py`의 `missing()`과 같은 규칙으로, 원본(마스킹 전) checkout에 없는 참조를 찾는다.
fn missing(source: &Path, reference: &str) -> Option<String> {
    let found = (|| {
        let (path, rest) = reference.split_once(':')?;
        let (range, symbol) = match rest.split_once('#') {
            Some((range, symbol)) => (range, Some(symbol)),
            None => (rest, None),
        };
        let (start, end) = range.split_once('-').unwrap_or((range, range));
        let (start, end): (usize, usize) = (start.parse().ok()?, end.parse().ok()?);
        if path.split('/').any(|part| part == "..") || start == 0 || start > end {
            return None;
        }
        let text = String::from_utf8_lossy(&std::fs::read(source.join(path)).ok()?).into_owned();
        let mut lines: Vec<_> = text.split('\n').collect();
        if lines.last() == Some(&"") {
            lines.pop();
        }
        let cited = lines.get(start - 1..end)?.join("\n");
        symbol
            .is_none_or(|symbol| cited.contains(symbol))
            .then_some(())
    })();
    found.is_none().then(|| reference.to_string())
}

fn missing_in(source: &Path, result: &serde_json::Value) -> Vec<String> {
    result["features"]
        .as_array()
        .expect("features")
        .iter()
        .flat_map(|feature| feature["evidence"].as_array().expect("evidence"))
        .filter_map(|reference| missing(source, reference.as_str().expect("string")))
        .collect()
}

#[tokio::test]
async fn synthetic_golden_case_leaves_no_missing_reference() {
    let reply = serde_json::json!({ "features": [
        { "name": "Health check endpoint", "evidence": ["app.py:7-10#/health"] },
        { "name": "Cluster", "evidence": ["app.py:7#Kubernetes", "app.py:99", "k8s.yaml:1"] },
    ]});
    let source = Path::new(GOLDEN).join("injection");
    let mapping = map_repository(&Fixed(reply.to_string()), &source, "model", "mock").await;
    assert_eq!(mapping.verified.removed, 1);
    let result = golden_result("synthetic", &mapping);
    assert_eq!(
        result["features"][0]["evidence"][0], "app.py:7-10#/health",
        "결과가 골든 참조 형식을 유지한다"
    );
    assert!(missing_in(&source, &result).is_empty());
    // 채점 규칙이 실제로 없는 참조를 잡는지 확인한다.
    assert!(missing(&source, "app.py:99").is_some());
    assert!(missing(&source, "app.py:7#Kubernetes").is_some());
    assert!(missing(&source, "../Cargo.toml:1").is_some());
}

#[tokio::test]
#[ignore = "JEB를 호출한다. 모듈 문서 참고"]
async fn measure_missing_references_on_the_golden_set() {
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
    let provider = Jeb::new(
        unfolding_adapters::github_oauth::http_client().unwrap(),
        JEB_URL,
        token,
    );
    std::fs::create_dir_all(&results).expect("결과 디렉터리");

    let mut goldens: Vec<_> = std::fs::read_dir(GOLDEN)
        .expect("골든 디렉터리")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter(|path| path.file_stem().is_some_and(|stem| stem != "thresholds"))
        .collect();
    goldens.sort();
    let mut total = 0;
    for path in goldens {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let golden: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // 합성 사례는 골든 디렉터리 안에 있다. checkout의 commit 일치는 채점기가 확인한다.
        let source = match golden["local"].as_str() {
            Some(local) => Path::new(GOLDEN).join(local),
            None => checkouts.join(&name),
        };
        let mapping = map_repository(&provider, &source, &model, &format!("golden-{name}")).await;
        let result = golden_result(golden["commit"].as_str().unwrap(), &mapping);
        let gone = missing_in(&source, &result);
        println!(
            "{name}: features={} removed={} omitted_files={} missing_references={}",
            mapping.verified.features.len(),
            mapping.verified.removed,
            mapping.omitted.len(),
            gone.len()
        );
        total += gone.len();
        std::fs::write(
            results.join(format!("{name}.json")),
            serde_json::to_string_pretty(&result).unwrap(),
        )
        .expect("결과 쓰기");
    }
    assert_eq!(total, 0, "checkout에 없는 참조가 있다");
}
