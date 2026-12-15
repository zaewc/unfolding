//! The external transfer gate at the provider boundary (#511): no permit, no
//! request and no reservation.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use unfolding_domain::ai::budget::Limits;
use unfolding_domain::ai::content::{
    ContentPart, Image, ImageCaps, PNG, PartsMessage, PartsRequest, STANDARD_MEDIA_TYPES,
};
use unfolding_domain::ai::*;
use unfolding_domain::consent::{
    ConsentItem, ConsentItem::*, Gate, ItemState, Snapshot, TransferPermit,
};

/// Counts every request that would leave the service.
#[derive(Default)]
struct Counter(AtomicUsize);

impl Provider for Counter {
    async fn complete(&self, _: &ChatRequest) -> Result<Completion, ProviderError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Completion {
            content: "ok".into(),
            usage: Usage {
                prompt_tokens: 1,
                cached_tokens: 0,
                completion_tokens: 1,
            },
        })
    }

    async fn complete_parts(&self, _: &PartsRequest) -> Result<Completion, ProviderError> {
        self.complete(&text()).await
    }
}

#[derive(Default)]
struct Ledger(AtomicUsize);

impl UsageLedger for Ledger {
    async fn begin(&self, _: &CallStart, _: Limits) -> Result<(), BeginError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn settle(&self, _: UsageRecord) -> Result<(), LedgerError> {
        Ok(())
    }
}

const OPEN: Gate = Gate {
    external_ai_enabled: true,
    external_image_enabled: true,
};

fn granted(items: &[ConsentItem], generation: i64) -> Snapshot {
    let state = ItemState {
        granted: true,
        revision: 1,
        notice_version: 1,
        scope: "s".into(),
        third_party_attested: true,
        age_14_plus_attested: true,
    };
    Snapshot::new(items.iter().map(|i| (*i, state.clone())), generation)
}

fn context(permit: TransferPermit) -> CallContext<'static> {
    CallContext {
        account: "account",
        service: "service",
        call_id: "call",
        job_id: "job",
        user_id: Some("user"),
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
        permit,
    }
}

fn text() -> ChatRequest {
    ChatRequest {
        model: "model".into(),
        messages: vec![Message {
            role: Role::User,
            content: "masked excerpt".into(),
        }],
        max_tokens: 1,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
    }
}

fn with_image() -> PartsRequest {
    PartsRequest {
        model: "model".into(),
        messages: vec![PartsMessage {
            role: Role::User,
            parts: vec![
                ContentPart::Text("page".into()),
                ContentPart::Image(Image {
                    media_type: PNG.into(),
                    bytes: vec![1],
                }),
            ],
        }],
        max_tokens: 1,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
    }
}

const CAPS: ImageCaps = ImageCaps {
    max_images: 1,
    max_image_bytes: 16,
    allowed_media_types: STANDARD_MEDIA_TYPES,
};

const NO_IMAGE_PRICE: ImagePricing = ImagePricing {
    credits_per_image: 0,
};

#[test]
fn only_an_open_switch_with_current_consent_mints_a_permit() {
    let all = granted(&ConsentItem::ALL, 0);
    assert!(Gate::default().permit(&all, AiText).is_none());
    assert!(OPEN.permit(&Snapshot::default(), AiText).is_none());
    assert!(
        OPEN.permit(&granted(&[Storage, AiText], 0), AiText)
            .is_none()
    );
    for item in [Storage, Analysis] {
        assert!(OPEN.permit(&all, item).is_none() && OPEN.permit_synthetic(item).is_none());
    }
    assert_eq!(OPEN.permit(&all, AiText).map(|p| p.item()), Some(AiText));
    assert!(Gate::default().permit_synthetic(AiText).is_none());
}

#[test]
fn a_withdrawal_or_closed_switch_after_enqueue_leaves_nothing_to_call_with() {
    let at_enqueue = granted(&[Storage, Analysis, AiText], 0);
    assert!(OPEN.permit(&at_enqueue, AiText).is_some());
    // The job mints at call time from the snapshot it reads then.
    let withdrawn = granted(&[Storage, Analysis], 1);
    assert!(OPEN.permit(&withdrawn, AiText).is_none());
    let switched_off = Gate {
        external_ai_enabled: false,
        ..OPEN
    };
    assert!(switched_off.permit(&at_enqueue, AiText).is_none());
}

#[tokio::test]
async fn image_parts_need_the_image_permit_even_with_text_open() {
    let all = granted(&ConsentItem::ALL, 0);
    let text_only = Gate {
        external_image_enabled: false,
        ..OPEN
    };
    assert!(text_only.permit(&all, AiImage).is_none());
    let permit = text_only.permit(&all, AiText).unwrap();
    let (provider, ledger) = (Counter::default(), Ledger::default());
    let got = complete_parts(
        &provider,
        &ledger,
        context(permit),
        &with_image(),
        &CAPS,
        NO_IMAGE_PRICE,
    )
    .await;
    assert_eq!(got.unwrap_err(), GatewayError::NotPermitted);
    assert_eq!(provider.0.load(Ordering::SeqCst), 0, "no provider request");
    assert_eq!(ledger.0.load(Ordering::SeqCst), 0, "no reservation");
    assert_eq!(
        GatewayError::NotPermitted.blocked(UNIX_EPOCH, Duration::ZERO),
        Some(Blocked::GiveUp {
            code: "ai_transfer_not_permitted",
        })
    );

    let image = OPEN.permit(&all, AiImage).unwrap();
    complete_parts(
        &provider,
        &ledger,
        context(image),
        &with_image(),
        &CAPS,
        NO_IMAGE_PRICE,
    )
    .await
    .unwrap();
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_permitted_text_call_still_reaches_the_provider() {
    let permit = OPEN
        .permit(&granted(&[Storage, Analysis, AiText], 0), AiText)
        .unwrap();
    let (provider, ledger) = (Counter::default(), Ledger::default());
    let done = complete(&provider, &ledger, context(permit), &text()).await;
    assert_eq!(done.unwrap().content, "ok");
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    assert_eq!(ledger.0.load(Ordering::SeqCst), 1);
}
