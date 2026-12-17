//! #51 공용 개념 설명: 저장소 텍스트가 입력에 없고, 다른 사용자도 같은 캐시를 쓴다.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};
use unfolding_domain::learning::catalog::{Catalog, Concept, Source, seed};
use unfolding_domain::learning::explanation::*;

/// 저장소에서만 올 수 있는 글자. 어떤 요청에도 나타나면 안 된다.
const REPO_CANARY: &str = "src/secret-feature/UserBillingPanel.tsx";

/// 정해진 응답을 차례로 돌려주고 요청 본문을 남긴다.
struct Scripted {
    replies: Mutex<Vec<String>>,
    requests: Mutex<Vec<ChatRequest>>,
}

impl Scripted {
    fn new(replies: &[&str]) -> Self {
        Self {
            replies: Mutex::new(replies.iter().rev().map(|r| r.to_string()).collect()),
            requests: Mutex::new(vec![]),
        }
    }

    fn calls(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

impl Provider for Scripted {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        Ok(Completion {
            content: self.replies.lock().unwrap().pop().expect("reply"),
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
struct Memory(Mutex<HashMap<ExplanationKey, Explanation>>);

impl ExplanationCache for Memory {
    async fn get(&self, key: &ExplanationKey) -> Result<Option<Explanation>, CacheError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }

    async fn put(&self, key: &ExplanationKey, value: &Explanation) -> Result<(), CacheError> {
        self.0.lock().unwrap().insert(key.clone(), value.clone());
        Ok(())
    }
}

const GOOD: &str = r#"{"summary":"Effect는 렌더링 밖의 시스템과 동기화한다.","body":"설명","key_points":["의존성 배열"]}"#;

fn settings() -> Settings {
    Settings {
        model: "model".into(),
        max_tokens: 1_000,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
    }
}

/// 호출자가 가진 project 맥락. 식별자에 저장소 글자를 넣어도 요청에 실리지 않아야 한다.
fn context(job: &str) -> CallContext<'_> {
    CallContext {
        permit: PERMIT,
        account: "account",
        service: "service",
        call_id: job,
        job_id: job,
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
    }
}

fn subject(major: Option<u32>) -> Subject {
    Subject::from_catalog(&seed().unwrap(), "react.effects", major).unwrap()
}

async fn run(
    provider: &Scripted,
    cache: &Memory,
    job: &str,
    major: Option<u32>,
) -> Result<Explained, ExplainError> {
    explain(
        provider,
        &Ledger,
        cache,
        context(job),
        &settings(),
        &subject(major),
    )
    .await
}

#[test]
fn input_holds_only_catalog_fields() {
    let request = request(&settings(), &subject(Some(18)));
    let content = &request.messages[1].content();
    let input: serde_json::Value = serde_json::from_str(content).unwrap();
    assert_eq!(
        input,
        serde_json::json!({
            "technology": "react",
            "major_version": 18,
            "concept": "Effect와 외부 동기화",
            "prerequisites": ["상태와 렌더링", "Promise와 async/await"],
        })
    );
    assert_eq!(request.messages.len(), 2);
}

#[tokio::test]
async fn repository_text_never_reaches_the_model() {
    let provider = Scripted::new(&[GOOD]);
    let job = format!("job-{REPO_CANARY}");
    explain(
        &provider,
        &Ledger,
        &Memory::default(),
        context(&job),
        &settings(),
        &subject(Some(18)),
    )
    .await
    .unwrap();
    for request in provider.requests.lock().unwrap().iter() {
        for message in &request.messages {
            assert!(!message.content().contains(REPO_CANARY));
            assert!(!message.content().contains("job-"));
        }
    }
}

#[tokio::test]
async fn other_users_share_the_cached_explanation() {
    let provider = Scripted::new(&[GOOD]);
    let cache = Memory::default();
    let first = run(&provider, &cache, "user-a", Some(18)).await.unwrap();
    let second = run(&provider, &cache, "user-b", Some(18)).await.unwrap();
    assert!(!first.cached);
    assert!(second.cached);
    assert_eq!(first.explanation, second.explanation);
    assert_eq!(provider.calls(), 1);
}

#[tokio::test]
async fn a_different_major_version_is_a_different_entry() {
    let provider = Scripted::new(&[GOOD, GOOD]);
    let cache = Memory::default();
    for major in [Some(18), Some(19)] {
        let explained = run(&provider, &cache, "job", major).await.unwrap();
        assert!(!explained.cached);
    }
    assert_eq!(provider.calls(), 2);
}

#[tokio::test]
async fn an_invalid_reply_is_repaired_once_and_failures_are_not_cached() {
    let too_many = r#"{"summary":"s","body":"b","key_points":["1","2","3","4","5","6"]}"#;
    let provider = Scripted::new(&[too_many, GOOD]);
    let cache = Memory::default();
    let explained = run(&provider, &cache, "job", None).await.unwrap();
    assert_eq!(explained.explanation.key_points, ["의존성 배열"]);
    assert_eq!(provider.calls(), 2);

    let provider = Scripted::new(&[too_many, "no json"]);
    let cache = Memory::default();
    let error = run(&provider, &cache, "job", None).await.unwrap_err();
    assert!(matches!(error, ExplainError::Stage(_)));
    assert!(cache.0.lock().unwrap().is_empty());
}

#[test]
fn unknown_concepts_are_refused() {
    assert!(Subject::from_catalog(&seed().unwrap(), REPO_CANARY, None).is_none());
}

#[test]
fn accepted_ai_proposals_never_enter_shared_input() {
    let concept = |id: &str, source, prerequisites: &[&str]| Concept {
        id: id.into(),
        technology: "react".into(),
        title: format!("title {id}"),
        prerequisites: prerequisites.iter().map(|p| p.to_string()).collect(),
        source,
    };
    let catalog = Catalog::build(
        1,
        vec![
            concept("a", Source::Curated, &[]),
            concept("b", Source::AiAccepted, &[]),
            concept("c", Source::Curated, &["b"]),
        ],
    )
    .unwrap();
    assert!(Subject::from_catalog(&catalog, "a", None).is_some());
    assert!(Subject::from_catalog(&catalog, "b", None).is_none());
    assert!(Subject::from_catalog(&catalog, "c", None).is_none());
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
