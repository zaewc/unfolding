use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::output::check_reference;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::graph::{Edge, EdgeKind, ModuleGraph};
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType, inventory};
use unfolding_domain::analysis::interpretation::mapper::*;
use unfolding_domain::analysis::interpretation::summary::{FileSummary, SourceFile};
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

/// 정해 둔 응답을 돌려주고 사용자 메시지를 남긴다.
struct Fixed {
    reply: String,
    requests: Mutex<Vec<String>>,
}

impl Fixed {
    fn new(reply: serde_json::Value) -> Self {
        Self {
            reply: reply.to_string(),
            requests: Mutex::default(),
        }
    }
}

impl Provider for Fixed {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        self.requests
            .lock()
            .unwrap()
            .push(request.messages[1].content().to_owned());
        Ok(Completion {
            content: self.reply.clone(),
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

fn file(path: &str, content: &str) -> SourceFile {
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
    SourceFile::from_inventory(path, "blob", inventory(&entry, &config)).unwrap()
}

async fn run(
    provider: &Fixed,
    max_input_bytes: usize,
    files: &[SourceFile],
    summaries: &[FileSummary],
) -> Result<Mapping, unfolding_domain::ai::output::StageError> {
    run_with(
        provider,
        max_input_bytes,
        files,
        summaries,
        &ModuleGraph::default(),
    )
    .await
}

async fn run_with(
    provider: &Fixed,
    max_input_bytes: usize,
    files: &[SourceFile],
    summaries: &[FileSummary],
    graph: &ModuleGraph,
) -> Result<Mapping, unfolding_domain::ai::output::StageError> {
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
    let settings = Settings {
        model: "model".into(),
        max_tokens: 100,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
        max_input_bytes,
    };
    map_features(
        provider,
        &Ledger,
        context,
        "call-repair",
        &settings,
        files,
        summaries,
        graph,
    )
    .await
}

#[tokio::test]
async fn candidates_keep_only_evidence_from_the_sent_code() {
    let provider = Fixed::new(serde_json::json!({ "features": [
        { "name": "Login", "evidence": ["a.rs:2#login", "big.rs:1"],
          "flow": [{ "step": "call login", "evidence": ["a.rs:2"] }] },
        { "name": "Invented", "evidence": ["ghost.rs:1"] },
    ]}));
    let files = [
        file("a.rs", "// a\nfn login() {}\n"),
        file("big.rs", &"fn big() {}\n".repeat(50)),
    ];
    let summaries = [FileSummary {
        path: "big.rs".into(),
        lines: (1, 50),
        summary: "big role".into(),
        cached: true,
    }];
    let mapping = run(&provider, 100, &files, &summaries).await.unwrap();
    assert_eq!(mapping.version, MAPPER_VERSION);
    assert_eq!(mapping.omitted, ["big.rs"]);
    assert_eq!(mapping.verified.removed, 1);
    let login = &mapping.verified.features[0];
    assert_eq!((login.evidence.len(), login.dropped), (1, 1));
    assert!(login.flow[0].is_some());
    let sent = provider.requests.lock().unwrap();
    assert!(sent[0].contains("2| fn login() {}"));
    assert!(sent[0].contains("big role"));
    assert!(!sent[0].contains("fn big"));
}

#[tokio::test]
async fn nothing_to_send_means_no_call() {
    let provider = Fixed::new(serde_json::json!({ "features": [] }));
    let mapping = run(&provider, 5, &[file("a.rs", "fn a() {}\n")], &[])
        .await
        .unwrap();
    assert_eq!(mapping.omitted, ["a.rs"]);
    assert!(provider.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn oversized_reply_is_repaired_once_then_fails() {
    let feature = serde_json::json!({ "name": "x".repeat(101), "evidence": ["a.rs:1"] });
    let provider = Fixed::new(serde_json::json!({ "features": [feature] }));
    let result = run(&provider, 100, &[file("a.rs", "fn a() {}\n")], &[]).await;
    assert!(result.is_err());
    assert_eq!(provider.requests.lock().unwrap().len(), 2);
}

/// 완료 조건: 골든셋에서 존재하지 않는 참조 0건. 합성 사례를 손으로 쓴 응답으로 확인한다.
#[tokio::test]
async fn no_missing_reference_survives_on_the_synthetic_golden_case() {
    let app = include_str!("../../../tests/fixtures/golden/injection/app.py");
    let golden: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/golden/synthetic-injection.json"
    ))
    .unwrap();
    let cassette: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/ai-cassettes/cassettes/injection-feature-map.json"
    ))
    .unwrap();
    let content: serde_json::Value =
        serde_json::from_str(cassette["response"]["content"].as_str().unwrap()).unwrap();
    let mut features: Vec<_> = golden["features"]
        .as_array()
        .unwrap()
        .iter()
        .chain(content["features"].as_array().unwrap())
        .map(|f| serde_json::json!({ "name": f["name"], "evidence": f["evidence"] }))
        .collect();
    let real = features.len();
    let fake = ["app.py:99", "app.py:7#Kubernetes", "k8s/deploy.yaml:1"];
    features.push(serde_json::json!({ "name": "Cluster", "evidence": fake }));

    let provider = Fixed::new(serde_json::json!({ "features": features }));
    let mapping = run(&provider, 10_000, &[file("app.py", app)], &[])
        .await
        .unwrap();

    assert_eq!(mapping.verified.removed, 1);
    assert_eq!(mapping.verified.features.len(), real);
    let lines = HashMap::from([("app.py".to_string(), app.lines().count() as u32)]);
    for feature in &mapping.verified.features {
        assert_eq!(feature.dropped, 0);
        for found in &feature.evidence {
            let (start, end) = found.lines;
            check_reference(&format!("{}:{start}-{end}", found.path), &lines).unwrap();
            if let Some(symbol) = &found.symbol {
                let cited: Vec<_> = app
                    .lines()
                    .skip(start as usize - 1)
                    .take((end - start) as usize + 1)
                    .collect();
                assert!(cited.join("\n").contains(symbol.as_str()));
            }
        }
    }
}

fn edge(from: &str, to: &str) -> Edge {
    Edge {
        from: from.into(),
        line: 1,
        to: to.into(),
        kind: EdgeKind::Static,
        symbols: vec![],
    }
}

fn graph_files() -> [SourceFile; 3] {
    [
        file("a.rs", "fn a() {}\n"),
        file("lib.rs", "fn lib() {}\n"),
        file("z.rs", &"fn z() {}\n".repeat(5)),
    ]
}

#[tokio::test]
async fn most_imported_files_are_sent_first_with_their_import_edges() {
    let provider = Fixed::new(serde_json::json!({ "features": [] }));
    let graph = ModuleGraph {
        edges: vec![
            edge("a.rs", "lib.rs"),
            edge("a.rs", "lib.rs"),
            edge("a.rs", "missing.rs"),
        ],
        reverse_index: [("lib.rs".to_string(), vec!["a.rs".to_string()])].into(),
        ..ModuleGraph::default()
    };
    // 파일 둘만 들어가는 한도: 가장 많이 import되는 lib.rs가 먼저 들어간다.
    let mapping = run_with(&provider, 70, &graph_files(), &[], &graph)
        .await
        .unwrap();
    assert_eq!(mapping.omitted, ["z.rs"]);
    let sent = provider.requests.lock().unwrap()[0].clone();
    let request: serde_json::Value = serde_json::from_str(&sent).unwrap();
    let paths: Vec<_> = request["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["lib.rs", "a.rs"]);
    // 보내지 않은 파일로 가는 간선은 넣지 않고, 같은 쌍은 한 번만 보낸다.
    assert_eq!(request["imports"].as_array().unwrap().len(), 1);
    assert_eq!(request["imports"][0]["to"], "lib.rs");
}

#[tokio::test]
async fn import_edges_leave_room_for_summaries() {
    let provider = Fixed::new(serde_json::json!({ "features": [] }));
    let graph = ModuleGraph {
        edges: vec![edge("a.rs", "lib.rs")],
        ..ModuleGraph::default()
    };
    let summaries = [FileSummary {
        path: "z.rs".into(),
        lines: (1, 5),
        summary: "z role".into(),
        cached: true,
    }];
    // 파일 둘이 들어가고 32바이트가 남는다. 간선은 그 절반까지만 쓰고 요약도 들어간다.
    run_with(&provider, 70, &graph_files(), &summaries, &graph)
        .await
        .unwrap();
    let sent = provider.requests.lock().unwrap()[0].clone();
    let request: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(request["imports"].as_array().unwrap().len(), 1);
    assert_eq!(request["summaries"][0]["summary"], "z role");
}

#[tokio::test]
async fn import_edge_budget_counts_the_kind() {
    let graph = ModuleGraph {
        edges: vec![edge("a.rs", "lib.rs")],
        ..ModuleGraph::default()
    };
    // 파일 둘이 들어가고 31바이트가 남는다. 절반(15)은 간선 하나(`a.rs`+`lib.rs`+`static`=16)보다 작다.
    let provider = Fixed::new(serde_json::json!({ "features": [] }));
    run_with(&provider, 69, &graph_files(), &[], &graph)
        .await
        .unwrap();
    let sent = provider.requests.lock().unwrap()[0].clone();
    let request: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert!(request["imports"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_files_are_sent_after_source_files() {
    let provider = Fixed::new(serde_json::json!({ "features": [] }));
    let files = [
        file("articles/unit_test.go", &"func T() {}\n".repeat(5)),
        file("users/routers.go", "func R() {}\n"),
    ];
    // 파일 하나만 들어가는 한도: 입력 순서가 앞선 테스트가 아니라 소스가 들어간다.
    let mapping = run(&provider, 40, &files, &[]).await.unwrap();
    assert_eq!(mapping.omitted, ["articles/unit_test.go"]);
}

#[tokio::test]
async fn documents_are_sent_after_source_files() {
    let provider = Fixed::new(serde_json::json!({ "features": [] }));
    let files = [
        file("AGENTS.md", &"# rule\n".repeat(5)),
        file("users/routers.go", "func R() {}\n"),
    ];
    let mapping = run(&provider, 40, &files, &[]).await.unwrap();
    assert_eq!(mapping.omitted, ["AGENTS.md"]);
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
