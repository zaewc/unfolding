use std::sync::Mutex;
use std::time::Duration;

use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::output::StageError;
use unfolding_domain::ai::*;
use unfolding_domain::analysis::extraction::graph::{External, ModuleGraph};
use unfolding_domain::analysis::extraction::inventory::{Config, Entry, EntryType, inventory};
use unfolding_domain::analysis::extraction::manifest::{SourceFile as ManifestFile, extract};
use unfolding_domain::analysis::interpretation::feature::{Feature, Reference};
use unfolding_domain::analysis::interpretation::mapper::Settings;
use unfolding_domain::analysis::interpretation::summary::SourceFile;
use unfolding_domain::analysis::interpretation::technology::*;
use unfolding_domain::analysis::review::EvidenceLevel;
use unfolding_domain::analysis::technology_versions::link;
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

/// 정해 둔 응답을 돌려주고 사용자 메시지를 남긴다.
struct Fixed {
    reply: String,
    requests: Mutex<Vec<String>>,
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
    reply: serde_json::Value,
    max_input_bytes: usize,
    files: &[SourceFile],
    graph: &ModuleGraph,
    features: &[Feature],
) -> (Result<Analysis, StageError>, Vec<String>) {
    let provider = Fixed {
        reply: reply.to_string(),
        requests: Mutex::default(),
    };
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
    let result = analyze(
        &provider,
        &Ledger,
        context,
        "call-repair",
        &settings,
        files,
        graph,
        features,
    )
    .await;
    (result, provider.requests.into_inner().unwrap())
}

fn files() -> [SourceFile; 4] {
    [
        file(
            "src/index.js",
            "import ReactDOM from 'react-dom';\nReactDOM.render(app);\n",
        ),
        file("src/api.js", "export const get = (url) => fetch(url);\n"),
        file(
            "src/store.js",
            "import { get } from './api';\nexport const load = () => get('/x');\n",
        ),
        file(
            "package.json",
            "{\"dependencies\":{\"prop-types\":\"1\"}}\n",
        ),
    ]
}

fn graph() -> ModuleGraph {
    ModuleGraph {
        external: vec![External {
            from: "src/index.js".into(),
            line: 1,
            module: "react-dom".into(),
        }],
        ..ModuleGraph::default()
    }
}

#[tokio::test]
async fn claims_keep_sent_evidence_and_grade_technology_use() {
    let reply = serde_json::json!({
        "technologies": [
            { "name": "React", "usage": "renders the app", "evidence": ["src/index.js:1-2#ReactDOM"] },
            // 같은 파일에 이름이 맞는 import가 있지만 인용 범위 밖이다.
            { "name": "React DOM", "usage": "renders", "evidence": ["src/index.js:2#render"] },
            { "name": "JavaScript", "usage": "language", "evidence": ["src/api.js:1", "src/api.js:99"] },
            // import 없이 호출만 보이거나 manifest에만 있으면 쓰임을 확인할 수 없다.
            { "name": "Fetch API", "usage": "HTTP calls", "evidence": ["src/api.js:1#fetch"] },
            { "name": "PropTypes", "usage": "declared", "evidence": ["package.json:1#prop-types"] },
            // 이름이 맞지 않는 import 줄도, 짧은 모듈 이름에 우연히 걸리는 것도 근거가 아니다.
            { "name": "Redux", "usage": "state", "evidence": ["src/index.js:1"] },
            { "name": "Express", "usage": "server", "evidence": ["server.js:1"] },
        ],
        "patterns": [],
    });
    let (analysis, _) = run(reply, 10_000, &files(), &graph(), &[]).await;
    let analysis = analysis.unwrap();
    let graded: Vec<_> = analysis
        .technologies
        .iter()
        .map(|claim| (claim.name.as_str(), claim.level, claim.dropped))
        .collect();
    assert_eq!(
        graded,
        [
            ("React", EvidenceLevel::Direct, 0),
            ("React DOM", EvidenceLevel::Partial, 0),
            ("JavaScript", EvidenceLevel::Partial, 1),
            ("Fetch API", EvidenceLevel::Insufficient, 0),
            ("PropTypes", EvidenceLevel::Insufficient, 0),
            ("Redux", EvidenceLevel::Insufficient, 0),
        ]
    );
    assert_eq!(analysis.removed, 1);
    assert_eq!(
        cite(&analysis.technologies[0].evidence[0]),
        "src/index.js:1-2#ReactDOM"
    );
}

#[tokio::test]
async fn a_short_module_name_does_not_vouch_for_a_longer_technology() {
    let graph = ModuleGraph {
        external: vec![External {
            from: "src/api.js".into(),
            line: 1,
            module: "re".into(),
        }],
        ..ModuleGraph::default()
    };
    let reply = serde_json::json!({
        "technologies": [{ "name": "React", "usage": "x", "evidence": ["src/api.js:1"] }],
        "patterns": [],
    });
    let (analysis, _) = run(reply, 10_000, &files(), &graph, &[]).await;
    assert_eq!(
        analysis.unwrap().technologies[0].level,
        EvidenceLevel::Insufficient
    );
}

#[tokio::test]
async fn technology_and_pattern_fields_are_not_interchangeable() {
    let reply = serde_json::json!({
        "technologies": [{ "name": "React", "explanation": "x", "evidence": ["src/index.js:1"] }],
        "patterns": [],
    });
    let (analysis, requests) = run(reply, 10_000, &files(), &graph(), &[]).await;
    assert!(matches!(analysis, Err(StageError::Output(_))));
    // 쓸 수 없는 응답은 수리 호출을 한 번 한다.
    assert_eq!(requests.len(), 2);
}

#[tokio::test]
async fn patterns_below_the_file_threshold_are_withheld() {
    let reply = serde_json::json!({
        "technologies": [],
        "patterns": [
            { "name": "API layer", "explanation": "store calls api", "evidence": ["src/store.js:1-2", "src/api.js:1#get"] },
            { "name": "Single file", "explanation": "one file", "evidence": ["src/store.js:1", "src/store.js:2"] },
            { "name": "Manifest", "explanation": "doc", "evidence": ["src/api.js:1", "package.json:1"] },
        ],
    });
    let (analysis, _) = run(reply, 10_000, &files(), &graph(), &[]).await;
    let analysis = analysis.unwrap();
    let names: Vec<_> = analysis
        .patterns
        .iter()
        .map(|claim| claim.name.as_str())
        .collect();
    assert_eq!(names, ["API layer"]);
    assert_eq!(analysis.withheld, 2);
    assert_eq!(analysis.version, ANALYST_VERSION);
}

#[tokio::test]
async fn request_carries_external_imports_and_supported_features() {
    let reference = |path: &str| Reference {
        path: path.into(),
        blob_sha: "blob".into(),
        lines: (1, 1),
        symbol: None,
        cites_declaration: false,
    };
    let feature = |name: &str, level| Feature {
        name: name.into(),
        level,
        evidence: vec![reference("src/store.js")],
        flow: vec![],
        dropped: 0,
    };
    let features = [
        feature("Load items", EvidenceLevel::Partial),
        feature("Declared only", EvidenceLevel::Insufficient),
    ];
    let reply = serde_json::json!({ "technologies": [], "patterns": [] });
    let (_, requests) = run(reply, 10_000, &files(), &graph(), &features).await;
    let sent: serde_json::Value = serde_json::from_str(&requests[0]).unwrap();
    assert_eq!(
        sent["external_imports"],
        serde_json::json!([{ "from": "src/index.js", "line": 1, "module": "react-dom" }])
    );
    assert_eq!(
        sent["features"],
        serde_json::json!([{ "name": "Load items", "evidence": ["src/store.js:1-1"] }])
    );
}

/// #402: 버전 연결은 기술 등급을 정한 import를 그대로 따르고 다른 import로 잇지 않는다.
#[tokio::test]
async fn the_version_link_uses_the_import_that_graded_the_technology() {
    // 1번 줄 `react-dom`은 React 인용 범위 안이고, 2번 줄 `react`는 밖이다.
    let graph = ModuleGraph {
        external: vec![
            External {
                from: "src/index.js".into(),
                line: 1,
                module: "react-dom".into(),
            },
            External {
                from: "src/index.js".into(),
                line: 2,
                module: "react".into(),
            },
        ],
        ..ModuleGraph::default()
    };
    let reply = serde_json::json!({
        "technologies": [
            { "name": "React", "usage": "renders", "evidence": ["src/index.js:1"] },
            { "name": "React DOM", "usage": "renders", "evidence": ["src/index.js:2"] },
            { "name": "Redux", "usage": "state", "evidence": ["src/index.js:1"] },
        ],
        "patterns": [],
    });
    let (analysis, _) = run(reply, 10_000, &files(), &graph, &[]).await;
    let technologies = analysis.unwrap().technologies;
    let levels: Vec<_> = technologies.iter().map(|claim| claim.level).collect();
    assert_eq!(
        levels,
        [
            EvidenceLevel::Direct,
            EvidenceLevel::Partial,
            EvidenceLevel::Insufficient
        ]
    );

    let manifest = extract(&[ManifestFile {
        path: "package.json",
        content: r#"{"dependencies":{"react":"^18.2.0","react-dom":"^18.2.0"}}"#,
    }]);
    let linked = link(
        technologies
            .iter()
            .map(|claim| (claim.name.as_str(), claim)),
        &manifest.manifests,
        &manifest.dependencies,
        &graph,
    );
    let via: Vec<_> = linked
        .iter()
        .flat_map(|t| {
            t.manifest_links.iter().map(|l| {
                (
                    t.technology.as_str(),
                    l.package.as_str(),
                    l.via.path.as_str(),
                    l.via.module.as_str(),
                )
            })
        })
        .collect();
    // React는 1번 줄 `react-dom`으로 Direct이므로 그 import만 잇고 2번 줄 `react`는 잇지 않는다.
    // React DOM은 범위 밖의 같은 import로 Partial이다. Redux는 잇지 않는다.
    assert_eq!(
        via,
        [
            ("React", "react-dom", "src/index.js", "react-dom"),
            ("React DOM", "react-dom", "src/index.js", "react-dom"),
        ]
    );
}

#[tokio::test]
async fn nothing_to_send_means_no_call() {
    let reply = serde_json::json!({ "technologies": [], "patterns": [] });
    let (analysis, requests) = run(reply, 5, &files(), &graph(), &[]).await;
    assert!(requests.is_empty());
    assert_eq!(analysis.unwrap().omitted.len(), 4);
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
