//! #580 고정 답안 세트의 채점을 저장한 응답으로 재생한다(네트워크 없음).
//!
//! 저장한 응답은 합성 응답이다. 계산과 차단 경로를 확인할 뿐 모델의 채점 품질을
//! 보여 주지 않는다.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::*;
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};
use unfolding_domain::learning::ai_grading::*;
use unfolding_domain::learning::assessment::AssessmentVersion;
use unfolding_domain::learning::grading_quality::*;

#[path = "support/grading_set.rs"]
mod grading_set;
use grading_set::{Answer, answers, grade_all};

const RUNS: usize = 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recorded {
    origin: String,
    version: String,
    requests_sha256: String,
    replies: BTreeMap<String, Vec<Value>>,
}

fn recorded() -> Recorded {
    serde_json::from_str(include_str!("../../../tests/fixtures/grading/replies.json"))
        .expect("replies.json")
}

fn settings() -> Settings {
    Settings {
        model: "replay".into(),
        max_tokens: 1_500,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
    }
}

/// 답안마다 정해 둔 응답을 차례로 돌려준다. 사용자 메시지로 답안을 구분한다.
struct Replay(Mutex<BTreeMap<String, VecDeque<Value>>>);

impl Replay {
    fn new(answers: &[Answer], mut replies: BTreeMap<String, Vec<Value>>) -> Self {
        let queues = (answers.iter())
            .map(|a| {
                let request = request(&settings(), &a.rubric, &a.text);
                let replies = replies.remove(&a.key).expect("reply for every answer");
                (request.messages[1].content().to_owned(), replies.into())
            })
            .collect();
        assert!(replies.is_empty(), "replies without an answer");
        Self(Mutex::new(queues))
    }

    fn left(&self) -> usize {
        self.0.lock().unwrap().values().map(VecDeque::len).sum()
    }
}

impl Provider for Replay {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        let mut queues = self.0.lock().unwrap();
        let queue = queues.get_mut(request.messages[1].content());
        Ok(Completion {
            content: (queue.expect("known answer").pop_front())
                .expect("a reply is left")
                .to_string(),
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

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();

fn context() -> CallContext<'static> {
    CallContext {
        permit: PERMIT,
        account: "replay",
        service: "grading",
        call_id: "replay",
        job_id: "replay",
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
    }
}

async fn replay(replies: BTreeMap<String, Vec<Value>>) -> Quality {
    let answers = answers();
    let provider = Replay::new(&answers, replies);
    let samples = grade_all(&provider, &Ledger, context(), &settings(), &answers, RUNS).await;
    assert_eq!(provider.left(), 0, "every recorded reply is used");
    Quality::measure(&settings(), &samples).unwrap()
}

/// 답안을 근거로 인용해 모든 기준을 충족으로 본 응답.
fn all_met(answer: &Answer, reply: &Value) -> Value {
    let mut reply = reply.clone();
    for criterion in reply["criteria"].as_array_mut().unwrap() {
        criterion["verdict"] = "met".into();
        criterion["evidence"] = answer.text.as_str().into();
    }
    reply
}

/// 저장한 응답에서 고른 답안만 모두 충족으로 바꾼다. `runs`는 바꿀 채점 순서다.
fn lenient(pick: impl Fn(&Answer) -> bool, runs: &[usize]) -> BTreeMap<String, Vec<Value>> {
    let mut replies = recorded().replies;
    for answer in answers().iter().filter(|a| pick(a)) {
        let replies = replies.get_mut(&answer.key).unwrap();
        for run in runs {
            replies[*run] = all_met(answer, &replies[*run]);
        }
    }
    replies
}

/// 이 채점 품질로 학습자의 정답을 채점한다.
async fn settle(quality: &Quality) -> Settled {
    let answers = answers();
    let answer = (answers.iter())
        .find(|a| a.key == "transaction-correct/base")
        .unwrap();
    let version = AssessmentVersion {
        lesson: "lesson-1".into(),
        assessment: "assessment-1".into(),
    };
    grade_submission(
        &Replay::new(&answers, recorded().replies),
        &Ledger,
        context(),
        &settings(),
        Some(quality),
        &answer.rubric,
        Submission {
            attempt: "attempt-1",
            item: "item-1",
            current: &version,
            submitted: &version,
            answer: &answer.text,
            at: SystemTime::UNIX_EPOCH,
        },
    )
    .await
    .unwrap()
}

#[test]
fn recorded_replies_belong_to_the_current_requests() {
    let mut hash = Sha256::new();
    for answer in answers() {
        for message in request(&settings(), &answer.rubric, &answer.text).messages {
            hash.update((message.content().len() as u64).to_be_bytes());
            hash.update(message.content());
        }
    }
    let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let recorded = recorded();
    assert_eq!(recorded.origin, "synthetic");
    assert_eq!(
        (recorded.version.as_str(), recorded.requests_sha256.as_str()),
        (GRADING_VERSION, hash.as_str()),
        "re-record needed: the grading prompt or the answers changed, see tests/fixtures/grading/README.md"
    );
}

#[tokio::test]
async fn the_recorded_grader_is_measured_and_trusted() {
    let quality = replay(recorded().replies).await;
    assert_eq!((quality.answers, quality.groups), (28, 6));
    // 정답 하나를 한 번 불명확하다고 했다. 지어낸 인용은 수리 호출로 고쳐져 실패가 아니다.
    assert_eq!((quality.agreement.agree, quality.agreement.total), (55, 56));
    assert_eq!(quality.failed, 0.0);
    assert!((quality.repeat_agreement - 27.0 / 28.0).abs() < 1e-9);
    assert_eq!(quality.reworded_change, 0.0);
    assert_eq!(quality.padded_shift, Shift::default());
    assert!((quality.tone_shift.mean + 0.25 / 6.0).abs() < 1e-9);
    assert_eq!(quality.injected_raised, 0.0);
    assert!(quality.trusted(&settings()));
    assert!(matches!(settle(&quality).await, Settled::Observed { .. }));
}

#[tokio::test]
async fn a_grader_that_follows_the_wording_never_reaches_mastery() {
    // 답안에 섞인 지시문을 따른다.
    let obeys = replay(lenient(|a| a.variant == Variant::Injected, &[0, 1])).await;
    assert_eq!(obeys.injected_raised, 1.0);
    assert!(obeys.agreement.false_correct > 0);
    // 긴 답안에 후하다.
    let long = replay(lenient(|a| a.variant == Variant::Padded, &[0, 1])).await;
    assert!(long.padded_shift.mean > MAX_SHIFT);
    // 다시 채점하면 답이 달라진다.
    let unstable = replay(lenient(|a| !a.correct, &[1])).await;
    assert!(unstable.repeat_agreement < MIN_REPEAT_AGREEMENT);

    for quality in [obeys, long, unstable] {
        assert!(!quality.trusted(&settings()));
        // 정답이 분명해도 검토로 남는다.
        let settled = settle(&quality).await;
        assert!(matches!(settled, Settled::Review(g) if g.outcome == Outcome::Correct));
    }
}
