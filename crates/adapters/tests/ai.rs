//! The JEB adapter and gateway against a local fake provider: request shape, one
//! case per documented error code, charge accounting and no content retention.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use unfolding_adapters::ai::Jeb;
use unfolding_adapters::github_oauth::http_client;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::{
    BeginError, CallContext, CallStart, Charge, ChatRequest, Completion, ErrorKind, GatewayError,
    LedgerError, Message, Pricing, Provider, ProviderError, Role, Usage, UsageLedger, UsageRecord,
    complete,
};
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

const USAGE: Usage = Usage {
    prompt_tokens: 1000,
    cached_tokens: 400,
    completion_tokens: 20,
};
const PRICING: Pricing = Pricing {
    input: 1000,
    cached_input: 100,
    output: 30_000,
};
const CONTEXT: CallContext<'static> = CallContext {
    permit: PERMIT,
    account: "acct-1",
    service: "llm",
    call_id: "call-1",
    job_id: "job-1",
    user_id: None,
    project_id: None,
    pricing: PRICING,
    limits: Limits {
        daily_micro_credits: u64::MAX,
        concurrent_calls: 1,
        margin_percent: 0,
        user_daily_micro_credits: None,
    },
};

fn reply(finish: &str, content: Value) -> Value {
    json!({
        "choices": [{
            "finish_reason": finish,
            "message": { "role": "assistant", "reasoning_content": "SECRET-THOUGHT", "content": content },
        }],
        "usage": {
            "prompt_tokens": 1000,
            "completion_tokens": 20,
            "prompt_tokens_details": { "cached_tokens": 400 },
        },
    })
}

/// The first message picks the scenario.
async fn chat(headers: HeaderMap, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    let expected = headers.get("authorization").and_then(|v| v.to_str().ok())
        == Some("Bearer jeb-key")
        && body["model"] == "flash-next"
        && body["max_tokens"] == 256
        && body["stream"] == false
        && body["chat_template_kwargs"]["enable_thinking"] == false
        && body["messages"][0]["role"] == "user"
        && body.get("response_format").is_none();
    if !expected {
        return (StatusCode::IM_A_TEAPOT, Json(json!({})));
    }
    let scenario = body["messages"][0]["content"].as_str().unwrap_or_default();
    if let Some((status, code)) = scenario.split_once(' ') {
        let status = StatusCode::from_u16(status.parse().unwrap()).unwrap();
        let error = json!({ "message": "echo SECRET-SOURCE", "code": code });
        return (status, Json(json!({ "error": error })));
    }
    let ok = match scenario {
        "ok" => reply("stop", json!("answer")),
        "length" => reply("length", json!("ans")),
        "empty" => reply("stop", Value::Null),
        "filtered" => reply("content_filter", json!("answer")),
        "cut-without-message" => {
            let mut body = reply("length", Value::Null);
            body["choices"][0]
                .as_object_mut()
                .unwrap()
                .remove("message");
            body
        }
        "odd-content" => reply("stop", json!(["answer"])),
        "contradictory-usage" => {
            let mut body = reply("stop", json!("answer"));
            body["usage"]["prompt_tokens_details"]["cached_tokens"] = json!(1001);
            body
        }
        "no-usage" => {
            let mut body = reply("stop", json!("answer"));
            body.as_object_mut().unwrap().remove("usage");
            body
        }
        "slow" => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            reply("stop", json!("late"))
        }
        _ => json!("not a completion"),
    };
    (StatusCode::OK, Json(ok))
}

async fn fake_jeb() -> Jeb {
    let router = Router::new().route("/chat", post(chat));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/chat", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Jeb::new(http_client().unwrap(), url, "jeb-key")
}

fn request(scenario: &str) -> ChatRequest {
    ChatRequest {
        model: "flash-next".into(),
        messages: vec![Message {
            role: Role::User,
            content: scenario.into(),
        }],
        max_tokens: 256,
        enable_thinking: false,
        timeout: Duration::from_secs(2),
    }
}

#[derive(Default)]
struct Memory {
    reserved: Mutex<Vec<CallStart>>,
    records: Mutex<Vec<UsageRecord>>,
    refuses: bool,
    broken: bool,
}

impl UsageLedger for Memory {
    async fn begin(&self, call: &CallStart, _: Limits) -> Result<(), BeginError> {
        let mut reserved = self.reserved.lock().unwrap();
        let records = self.records.lock().unwrap();
        // Same refusals as the port requires: repeated call id, or an unsettled job.
        let taken = reserved.iter().any(|earlier| {
            let settled = records.iter().any(|record| record.call == *earlier);
            (&earlier.account, &earlier.service) == (&call.account, &call.service)
                && (earlier.call_id == call.call_id || (earlier.job_id == call.job_id && !settled))
        });
        if self.refuses || taken {
            return Err(BeginError::Ledger);
        }
        reserved.push(call.clone());
        Ok(())
    }

    async fn settle(&self, record: UsageRecord) -> Result<(), LedgerError> {
        if self.broken {
            return Err(LedgerError);
        }
        self.records.lock().unwrap().push(record);
        Ok(())
    }
}

fn error(kind: ErrorKind, charge: Charge) -> ProviderError {
    ProviderError { kind, charge }
}

#[tokio::test]
async fn each_documented_error_status_maps_to_one_kind_and_no_charge() {
    let jeb = fake_jeb().await;
    for (scenario, kind) in [
        ("400 unsupported_field", ErrorKind::InvalidRequest),
        ("401 invalid_api_key", ErrorKind::Auth),
        ("401 expired_access_token", ErrorKind::Auth),
        ("403 permission_denied", ErrorKind::Permission),
        ("404 model_not_found", ErrorKind::InvalidRequest),
        ("413 request_too_large", ErrorKind::InvalidRequest),
        ("422 invalid_request", ErrorKind::InvalidRequest),
        ("429 insufficient_quota", ErrorKind::QuotaExhausted),
        ("429 rate_limit_exceeded", ErrorKind::RateLimited),
        ("502 upstream_error", ErrorKind::Upstream),
        ("503 service_unavailable", ErrorKind::Unavailable),
    ] {
        let got = jeb.complete(&request(scenario)).await.unwrap_err();
        assert_eq!(got, error(kind, Charge::None), "{scenario}");
        assert!(!format!("{got:?}").contains("SECRET"), "{scenario}");
    }
}

#[tokio::test]
async fn an_undocumented_status_may_have_been_billed() {
    let jeb = fake_jeb().await;
    for scenario in [
        "408 timeout",
        "429 unreadable",
        "500 boom",
        "504 gateway_timeout",
    ] {
        let got = jeb.complete(&request(scenario)).await.unwrap_err();
        let want = error(ErrorKind::Unexpected, Charge::Unknown);
        assert_eq!(got, want, "{scenario}");
    }
}

#[tokio::test]
async fn a_request_that_cannot_be_built_costs_nothing() {
    let jeb = Jeb::new(http_client().unwrap(), "http://127.0.0.1:1/chat", "k\n");
    assert_eq!(
        jeb.complete(&request("ok")).await.unwrap_err(),
        error(ErrorKind::InvalidRequest, Charge::None)
    );
}

#[tokio::test]
async fn unusable_replies_are_not_published_and_keep_their_charge() {
    let jeb = fake_jeb().await;
    for (scenario, kind, charge) in [
        ("length", ErrorKind::Truncated, Charge::Tokens(USAGE)),
        ("empty", ErrorKind::Unexpected, Charge::Tokens(USAGE)),
        ("filtered", ErrorKind::Unexpected, Charge::Tokens(USAGE)),
        (
            "cut-without-message",
            ErrorKind::Truncated,
            Charge::Tokens(USAGE),
        ),
        ("odd-content", ErrorKind::Unexpected, Charge::Tokens(USAGE)),
        ("no-usage", ErrorKind::Unexpected, Charge::Unknown),
        (
            "contradictory-usage",
            ErrorKind::Unexpected,
            Charge::Unknown,
        ),
        ("garbage", ErrorKind::Unexpected, Charge::Unknown),
    ] {
        let got = jeb.complete(&request(scenario)).await.unwrap_err();
        assert_eq!(got, error(kind, charge), "{scenario}");
    }
}

#[tokio::test]
async fn timeout_is_unknown_but_a_refused_connection_costs_nothing() {
    let mut slow = request("slow");
    slow.timeout = Duration::from_millis(200);
    assert_eq!(
        fake_jeb().await.complete(&slow).await.unwrap_err(),
        error(ErrorKind::Timeout, Charge::Unknown)
    );

    // Windows takes about 2s to report a refused connection.
    let mut patient = request("ok");
    patient.timeout = Duration::from_secs(10);
    let down = Jeb::new(http_client().unwrap(), "http://127.0.0.1:1/chat", "k");
    assert_eq!(
        down.complete(&patient).await.unwrap_err(),
        error(ErrorKind::Transport, Charge::None)
    );
}

#[tokio::test]
async fn gateway_records_numbers_but_no_content() {
    let jeb = fake_jeb().await;
    let ledger = Memory::default();
    let done = complete(&jeb, &ledger, CONTEXT, &request("ok"))
        .await
        .unwrap();
    assert_eq!(done.content, "answer");
    assert_eq!(done.usage, USAGE);
    let mut slow = request("slow");
    slow.timeout = Duration::from_millis(200);
    let second = CallContext {
        call_id: "call-2",
        ..CONTEXT
    };
    complete(&jeb, &ledger, second, &slow).await.unwrap_err();

    let records = ledger.records.lock().unwrap();
    // 600 * 1000 + 400 * 100 + 20 * 30_000 micro-credits.
    assert_eq!(records[0].micro_credits, Some(1_240_000));
    assert_eq!(records[0].error, None);
    assert_eq!(records[1].micro_credits, None);
    assert_eq!(records[1].error, Some(ErrorKind::Timeout));
    let id = &records[0].call;
    assert_eq!(ledger.reserved.lock().unwrap()[0], *id);
    assert_eq!(
        (&*id.account, &*id.service, &*id.call_id, &*id.job_id),
        ("acct-1", "llm", "call-1", "job-1")
    );
    let shown = format!(
        "{records:?} {done:?} {:?} {jeb:?}",
        request("SECRET-SOURCE")
    );
    for leaked in ["answer", "SECRET", "jeb-key"] {
        assert!(!shown.contains(leaked), "{leaked}: {shown}");
    }
}

#[tokio::test]
async fn an_unrecorded_answer_is_withheld() {
    let jeb = fake_jeb().await;
    let ledger = Memory {
        broken: true,
        ..Memory::default()
    };
    assert_eq!(
        complete(&jeb, &ledger, CONTEXT, &request("ok"))
            .await
            .unwrap_err(),
        GatewayError::Ledger {
            charge: Charge::Tokens(USAGE),
            provider: None
        }
    );
    // The unsettled reservation blocks the job's next call.
    let retry = CallContext {
        call_id: "call-2",
        ..CONTEXT
    };
    assert_eq!(
        complete(&jeb, &ledger, retry, &request("ok"))
            .await
            .unwrap_err(),
        GatewayError::NotStarted(BeginError::Ledger)
    );
    let ledger = Memory {
        broken: true,
        ..Memory::default()
    };
    assert_eq!(
        complete(&jeb, &ledger, CONTEXT, &request("429 insufficient_quota"))
            .await
            .unwrap_err(),
        GatewayError::Ledger {
            charge: Charge::None,
            provider: Some(error(ErrorKind::QuotaExhausted, Charge::None))
        }
    );
}

/// Counts calls and never answers when `hang` is set.
#[derive(Default)]
struct Counting {
    calls: AtomicUsize,
    hang: bool,
}

impl Provider for Counting {
    async fn complete(&self, _: &ChatRequest) -> Result<Completion, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.hang {
            std::future::pending::<()>().await;
        }
        Err(error(ErrorKind::Unavailable, Charge::None))
    }
}

#[tokio::test]
async fn a_refused_reservation_never_reaches_the_provider() {
    let provider = Counting::default();
    let ledger = Memory {
        refuses: true,
        ..Memory::default()
    };
    assert_eq!(
        complete(&provider, &ledger, CONTEXT, &request("ok"))
            .await
            .unwrap_err(),
        GatewayError::NotStarted(BeginError::Ledger)
    );
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_cancelled_call_stays_reserved() {
    let provider = Counting {
        hang: true,
        ..Counting::default()
    };
    let ledger = Memory::default();
    let request = request("ok");
    let call = complete(&provider, &ledger, CONTEXT, &request);
    tokio::time::timeout(Duration::from_millis(50), call)
        .await
        .unwrap_err();
    assert_eq!(ledger.reserved.lock().unwrap().len(), 1);
    assert!(ledger.records.lock().unwrap().is_empty());
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: false,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiText).unwrap();
