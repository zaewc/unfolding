//! JEB AI Hub adapter: non-streaming OpenAI-style Chat Completions.
//! `reasoning_content` is never read, and provider error text, which may
//! echo the request, never leaves this module.

pub mod explanation_cache;
pub mod ledger;
pub mod spend;
pub mod summary_cache;

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use unfolding_domain::ai::content::{ContentPart, PartsRequest, STANDARD_MEDIA_TYPES};
use unfolding_domain::ai::{
    Charge, ChatRequest, Completion, ErrorKind, ImagePricing, Provider, ProviderError, Role, Usage,
};

pub const JEB_URL: &str = "https://jeb.https.gsmsv.site/v1/chat/completions";

/// Credits per input image on flash-next, charged separately from tokens
/// (`per_input_image` in the public JEB /api/services listing, checked 2026-11-30).
/// Callers pass this to `complete_parts`; no path sends images unless they do.
pub const FLASH_NEXT_IMAGE_PRICING: ImagePricing = ImagePricing {
    credits_per_image: 30,
};

fn role_name(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

/// OpenAI-compatible parts. The media type is checked again because it is
/// interpolated into a data URL.
fn part_json(part: &ContentPart) -> Option<Value> {
    match part {
        ContentPart::Text(text) => Some(json!({ "type": "text", "text": text })),
        ContentPart::Image(image) if STANDARD_MEDIA_TYPES.contains(&image.media_type.as_str()) => {
            let url = format!(
                "data:{};base64,{}",
                image.media_type,
                STANDARD.encode(&image.bytes)
            );
            Some(json!({ "type": "image_url", "image_url": { "url": url } }))
        }
        ContentPart::Image(_) => None,
    }
}

/// One provider account's credential (API key or delegated user token).
#[derive(Clone)]
pub struct Jeb {
    http: Client,
    url: String,
    token: String,
}

impl Jeb {
    /// `url` is [`JEB_URL`] outside tests. `http` must not follow redirects
    /// (see `github_oauth::http_client`).
    pub fn new(http: Client, url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            http,
            url: url.into(),
            token: token.into(),
        }
    }
}

impl fmt::Debug for Jeb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Jeb")
            .field("url", &self.url)
            .field("token", &"<redacted>")
            .finish()
    }
}

#[derive(Deserialize)]
struct ReplyUsage {
    prompt_tokens: u64,
    completion_tokens: u64,
    prompt_tokens_details: Option<PromptDetails>,
}

#[derive(Deserialize)]
struct PromptDetails {
    cached_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct ErrorReply {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: Option<serde_json::Value>,
}

fn failure(kind: ErrorKind, charge: Charge) -> ProviderError {
    ProviderError { kind, charge }
}

fn transport(error: reqwest::Error) -> ProviderError {
    // A request that was never built or never connected cannot have been billed.
    if error.is_builder() {
        failure(ErrorKind::InvalidRequest, Charge::None)
    } else if error.is_connect() {
        failure(ErrorKind::Transport, Charge::None)
    } else if error.is_timeout() {
        failure(ErrorKind::Timeout, Charge::Unknown)
    } else {
        failure(ErrorKind::Transport, Charge::Unknown)
    }
}

fn status_kind(status: StatusCode, code: Option<&str>) -> ErrorKind {
    match status.as_u16() {
        400 | 404 | 413 | 422 => ErrorKind::InvalidRequest,
        401 => ErrorKind::Auth,
        403 => ErrorKind::Permission,
        429 if code == Some("insufficient_quota") => ErrorKind::QuotaExhausted,
        429 if code == Some("rate_limit_exceeded") => ErrorKind::RateLimited,
        // Includes a 429 without a readable code: it may be an exhausted quota,
        // so it must not be treated as retryable.
        502 => ErrorKind::Upstream,
        503 => ErrorKind::Unavailable,
        _ => ErrorKind::Unexpected,
    }
}

impl Provider for Jeb {
    async fn complete(&self, request: &ChatRequest) -> Result<Completion, ProviderError> {
        let messages = request
            .messages
            .iter()
            .map(|message| json!({ "role": role_name(message.role), "content": message.content() }))
            .collect();
        self.send(messages, request).await
    }

    async fn complete_parts(&self, request: &PartsRequest) -> Result<Completion, ProviderError> {
        let invalid = || failure(ErrorKind::InvalidRequest, Charge::None);
        let mut messages = Vec::new();
        for message in &request.messages {
            let parts: Option<Vec<_>> = message.parts.iter().map(part_json).collect();
            let parts = parts.ok_or_else(invalid)?;
            messages.push(json!({ "role": role_name(message.role), "content": parts }));
        }
        let shape = ChatRequest {
            model: request.model.clone(),
            messages: Vec::new(),
            max_tokens: request.max_tokens,
            enable_thinking: request.enable_thinking,
            timeout: request.timeout,
        };
        self.send(messages, &shape).await
    }
}

impl Jeb {
    async fn send(
        &self,
        messages: Vec<Value>,
        request: &ChatRequest,
    ) -> Result<Completion, ProviderError> {
        let response = self
            .http
            .post(&self.url)
            .bearer_auth(&self.token)
            .timeout(request.timeout)
            .json(&json!({
                "model": request.model,
                "messages": messages,
                "max_tokens": request.max_tokens,
                "stream": false,
                "chat_template_kwargs": { "enable_thinking": request.enable_thinking },
            }))
            .send()
            .await
            .map_err(transport)?;

        let status = response.status();
        if status != StatusCode::OK {
            let code = response
                .json::<ErrorReply>()
                .await
                .ok()
                .and_then(|reply| reply.error.code);
            let kind = status_kind(status, code.as_ref().and_then(|code| code.as_str()));
            // JEB documents that failed requests are not charged (checked 2026-11-28).
            // Any other status may come from a proxy after the model already ran.
            let charge = if kind == ErrorKind::Unexpected {
                Charge::Unknown
            } else {
                Charge::None
            };
            return Err(failure(kind, charge));
        }

        let body = response.bytes().await.map_err(transport)?;
        let reply: Value = serde_json::from_slice(&body)
            .map_err(|_| failure(ErrorKind::Unexpected, Charge::Unknown))?;
        // Usage is read on its own so a malformed choice cannot lose it.
        // Counts that contradict each other are treated as missing.
        let usage = ReplyUsage::deserialize(&reply["usage"])
            .ok()
            .map(|usage| Usage {
                prompt_tokens: usage.prompt_tokens,
                cached_tokens: usage
                    .prompt_tokens_details
                    .and_then(|details| details.cached_tokens)
                    .unwrap_or(0),
                completion_tokens: usage.completion_tokens,
            })
            .filter(|usage| usage.cached_tokens <= usage.prompt_tokens);
        let charge = usage.map_or(Charge::Unknown, Charge::Tokens);
        let choice = &reply["choices"][0];
        match (
            choice["finish_reason"].as_str(),
            choice["message"]["content"].as_str(),
            usage,
        ) {
            (Some("length"), _, _) => Err(failure(ErrorKind::Truncated, charge)),
            (Some("stop"), Some(content), Some(usage)) if !content.is_empty() => Ok(Completion {
                content: content.into(),
                usage,
            }),
            _ => Err(failure(ErrorKind::Unexpected, charge)),
        }
    }
}
