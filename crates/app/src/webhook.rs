//! `POST /webhooks/github`: verified, deduplicated intake (#32).
//!
//! Order: body size limit → signature → delivery headers → metadata →
//! record by delivery id → enqueue a job that carries only the delivery id.
//! The response does not wait for processing. A redelivery is recorded once but
//! still tries to enqueue (the job's dedupe key makes that a no-op), so a crash
//! between the two steps is repaired by GitHub's redelivery. Nothing from the
//! payload except the metadata columns is stored or logged.

use axum::{
    Extension, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use unfolding_adapters::{db::PgPool, jobs, webhooks};

use crate::error::{ApiError, ErrorKind, RequestId};
use crate::rate_limit::{ClientIp, Limiter};

pub const JOB_KIND: &str = "development_event.process";
const MAX_BODY: usize = 1024 * 1024;

#[derive(Clone)]
pub struct WebhookState {
    pub pool: PgPool,
    pub secret: Vec<u8>,
    pub installation_scope: Option<(i64, &'static str)>,
    /// Failed signatures per client IP (#509): past the limit a failure is 429
    /// instead of 401. The HMAC always runs (bounded by the body cap), so a valid
    /// delivery is never refused even when forgeries share its address.
    pub failures: std::sync::Arc<Limiter<std::net::IpAddr>>,
}

pub fn routes(state: WebhookState) -> Router {
    Router::new()
        .route("/webhooks/github", post(receive))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(state)
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn delivery_id(headers: &HeaderMap) -> Option<&str> {
    header(headers, "x-github-delivery")
        .filter(|id| !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_graphic()))
}

fn event_name(headers: &HeaderMap) -> Option<&str> {
    header(headers, "x-github-event").filter(|name| {
        !name.is_empty()
            && name.len() <= 64
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

async fn receive(
    State(state): State<WebhookState>,
    Extension(id): Extension<RequestId>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    let signed = header(&headers, "x-hub-signature-256")
        .is_some_and(|sig| webhooks::verify_signature(&state.secret, &body, sig));
    if !signed {
        tracing::warn!("webhook_signature_rejected");
        state
            .failures
            .check(ip)
            .map_err(|wait| ApiError::rate_limited(wait, id.clone()))?;
        return Err(fail(ErrorKind::Unauthorized));
    }
    let (Some(delivery), Some(event)) = (delivery_id(&headers), event_name(&headers)) else {
        return Err(fail(ErrorKind::InvalidRequest));
    };
    let payload: Value =
        serde_json::from_slice(&body).map_err(|_| fail(ErrorKind::InvalidRequest))?;
    if event == "ping" {
        return Ok(StatusCode::OK);
    }
    if matches!(event, "installation" | "installation_repositories") {
        let observation = state
            .installation_scope
            .and_then(|scope| {
                unfolding_adapters::installation_events::InstallationEvent::parse(
                    event, &payload, scope,
                )
            })
            .ok_or_else(|| fail(ErrorKind::InvalidRequest))?;
        let fresh = observation
            .record(&state.pool, delivery, event)
            .await
            .map_err(|_| {
                tracing::error!("installation_event_record_failed");
                fail(ErrorKind::Internal)
            })?;
        return Ok(if fresh {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        });
    }
    let record = webhooks::Delivery {
        id: delivery.to_owned(),
        event: event.to_owned(),
        installation_id: payload.pointer("/installation/id").and_then(Value::as_i64),
        repository_id: payload.pointer("/repository/id").and_then(Value::as_i64),
        git_ref: payload
            .get("ref")
            .and_then(Value::as_str)
            .filter(|git_ref| git_ref.len() <= 512)
            .map(str::to_owned),
    };
    let fresh = webhooks::record(&state.pool, &record).await.map_err(|_| {
        tracing::error!("webhook_record_failed");
        fail(ErrorKind::Internal)
    })?;
    let mut job = jobs::NewJob::new(JOB_KIND, json!({ "delivery_id": delivery }));
    job.dedupe_key = Some(delivery.to_owned());
    jobs::enqueue(&state.pool, &job).await.map_err(|_| {
        tracing::error!("webhook_enqueue_failed");
        fail(ErrorKind::Internal)
    })?;
    tracing::info!(event, fresh, "webhook_accepted");
    Ok(if fresh {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    })
}
