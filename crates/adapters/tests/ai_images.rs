//! Image content parts against a local fake provider with synthetic bytes only:
//! request shape, caps, redaction and per-image credits in the ledger.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use unfolding_adapters::ai::{FLASH_NEXT_IMAGE_PRICING, Jeb};
use unfolding_adapters::github_oauth::http_client;
use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::content::{
    ContentError, ContentPart, Image, ImageCaps, PNG, PartsMessage, PartsRequest,
    STANDARD_MEDIA_TYPES,
};
use unfolding_domain::ai::{
    BeginError, CallContext, CallStart, Charge, ErrorKind, GatewayError, LedgerError, Pricing,
    Role, UsageLedger, UsageRecord, complete_parts,
};
use unfolding_domain::consent::{ConsentItem, Gate, TransferPermit};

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
const CAPS: ImageCaps = ImageCaps {
    max_images: 2,
    max_image_bytes: 64,
    allowed_media_types: STANDARD_MEDIA_TYPES,
};
/// Synthetic, not a decodable image.
const FAKE_BYTES: &[u8] = b"FAKE-IMAGE-SECRET-BYTES";

type Seen = Arc<Mutex<Vec<Value>>>;

async fn chat(State(seen): State<Seen>, Json(body): Json<Value>) -> Json<Value> {
    seen.lock().unwrap().push(body);
    Json(json!({
        "choices": [{ "finish_reason": "stop", "message": { "content": "answer" } }],
        "usage": { "prompt_tokens": 1000, "completion_tokens": 20 },
    }))
}

async fn fake_jeb() -> (Jeb, Seen) {
    let seen = Seen::default();
    let router = Router::new()
        .route("/chat", post(chat))
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/chat", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (Jeb::new(http_client().unwrap(), url, "jeb-key"), seen)
}

fn image(media_type: &str, bytes: &[u8]) -> ContentPart {
    ContentPart::Image(Image {
        media_type: media_type.into(),
        bytes: bytes.to_vec(),
    })
}

fn request(parts: Vec<ContentPart>) -> PartsRequest {
    PartsRequest {
        model: "flash-next".into(),
        messages: vec![PartsMessage {
            role: Role::User,
            parts,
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
}

impl UsageLedger for Memory {
    async fn begin(&self, call: &CallStart, _: Limits) -> Result<(), BeginError> {
        self.reserved.lock().unwrap().push(call.clone());
        Ok(())
    }

    async fn settle(&self, record: UsageRecord) -> Result<(), LedgerError> {
        self.records.lock().unwrap().push(record);
        Ok(())
    }
}

#[tokio::test]
async fn parts_are_serialized_as_openai_compatible_content() {
    let (jeb, seen) = fake_jeb().await;
    let ledger = Memory::default();
    let parts = vec![ContentPart::Text("describe".into()), image(PNG, FAKE_BYTES)];
    complete_parts(
        &jeb,
        &ledger,
        CONTEXT,
        &request(parts),
        &CAPS,
        FLASH_NEXT_IMAGE_PRICING,
    )
    .await
    .unwrap();
    let body = seen.lock().unwrap()[0].clone();
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(
        body["messages"][0]["content"],
        json!([
            { "type": "text", "text": "describe" },
            { "type": "image_url", "image_url": {
                "url": "data:image/png;base64,RkFLRS1JTUFHRS1TRUNSRVQtQllURVM=" } },
        ])
    );
    assert_eq!(body["max_tokens"], 256);
}

#[tokio::test]
async fn violations_are_rejected_before_reserving_or_calling() {
    let (jeb, seen) = fake_jeb().await;
    let ledger = Memory::default();
    let text = || ContentPart::Text("t".into());
    let mut assistant = request(vec![text(), image(PNG, FAKE_BYTES)]);
    assistant.messages[0].role = Role::Assistant;
    for (req, error, code) in [
        (
            request(vec![image(PNG, b"a"), image(PNG, b"b"), image(PNG, b"c")]),
            ContentError::TooManyImages,
            "ai_image_too_many",
        ),
        (
            request(vec![image(PNG, &[1; 65])]),
            ContentError::ImageTooLarge,
            "ai_image_too_large",
        ),
        (
            request(vec![image("image/gif", b"a")]),
            ContentError::UnsupportedMediaType,
            "ai_image_media_type",
        ),
        (
            request(vec![image(PNG, b"")]),
            ContentError::EmptyImage,
            "ai_image_empty",
        ),
        (
            request(vec![]),
            ContentError::EmptyMessage,
            "ai_content_empty",
        ),
        (
            assistant,
            ContentError::ImageRoleNotAllowed,
            "ai_image_role",
        ),
    ] {
        let got = complete_parts(
            &jeb,
            &ledger,
            CONTEXT,
            &req,
            &CAPS,
            FLASH_NEXT_IMAGE_PRICING,
        )
        .await
        .unwrap_err();
        assert_eq!(got, GatewayError::Invalid(error));
        assert_eq!(error.code(), code);
        assert_eq!(
            got.blocked(std::time::SystemTime::now(), Duration::ZERO),
            None
        );
    }
    assert!(ledger.reserved.lock().unwrap().is_empty());
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_adapter_refuses_an_unlisted_media_type_without_sending() {
    let (jeb, seen) = fake_jeb().await;
    let got = unfolding_domain::ai::Provider::complete_parts(
        &jeb,
        &request(vec![image("image/png;base64,x\"", FAKE_BYTES)]),
    )
    .await
    .unwrap_err();
    assert_eq!(got.kind, ErrorKind::InvalidRequest);
    assert_eq!(got.charge, Charge::None);
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn image_bytes_never_appear_in_debug_output() {
    let req = request(vec![
        ContentPart::Text("SECRET-TEXT".into()),
        image(PNG, FAKE_BYTES),
    ]);
    let shown = format!("{req:?} {:?}", req.messages[0]);
    assert!(shown.contains("Image(image/png, 23 bytes)"));
    for leak in ["SECRET", "FAKE-IMAGE", "RkFLRS1", "70, 65, 75"] {
        assert!(!shown.contains(leak), "{leak}");
    }
}

#[tokio::test]
async fn the_ledger_reserves_and_settles_per_image_credits() {
    let (jeb, _) = fake_jeb().await;
    let ledger = Memory::default();
    let req = request(vec![
        ContentPart::Text("describe".into()),
        image(PNG, FAKE_BYTES),
        image(PNG, FAKE_BYTES),
    ]);
    complete_parts(
        &jeb,
        &ledger,
        CONTEXT,
        &req,
        &CAPS,
        FLASH_NEXT_IMAGE_PRICING,
    )
    .await
    .unwrap();
    let images = 2 * 30 * 1_000_000;
    // Text bytes plus message overhead, and the whole output limit.
    let text_and_output = (8 + 16) * 1000 + 256 * 30_000;
    let reserved = ledger.reserved.lock().unwrap();
    assert_eq!(reserved[0].reserved_micro_credits, text_and_output + images);
    // 1000 prompt tokens, none cached, and 20 completion tokens.
    let settled = ledger.records.lock().unwrap();
    assert_eq!(
        settled[0].micro_credits,
        Some(1000 * 1000 + 20 * 30_000 + images)
    );
}

const GATE: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: true,
};
const PERMIT: TransferPermit = GATE.permit_synthetic(ConsentItem::AiImage).unwrap();
