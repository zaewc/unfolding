//! AI Gateway contract (#39): the provider port, normalized errors and the usage
//! ledger port. Records hold numbers and identifiers only, never prompt or
//! response text.

use std::fmt;
use std::future::Future;
use std::time::{Duration, Instant};

pub mod budget;
pub mod output;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

/// `content` can be repository source, so it is never printed.
impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}({} bytes)", self.role, self.content.len())
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    /// Output limit, including thinking tokens.
    pub max_tokens: u32,
    pub enable_thinking: bool,
    pub timeout: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub prompt_tokens: u64,
    /// Part of `prompt_tokens` served from the provider cache.
    pub cached_tokens: u64,
    /// Includes thinking tokens.
    pub completion_tokens: u64,
}

/// A complete answer. The provider's reasoning text is not part of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Completion {
    pub content: String,
    pub usage: Usage,
}

impl fmt::Debug for Completion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Completion")
            .field("content_bytes", &self.content.len())
            .field("usage", &self.usage)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The request breaks the provider contract; fix it, do not resend.
    InvalidRequest,
    /// Credential missing, wrong or expired; reconnect.
    Auth,
    /// The credential may not use this service.
    Permission,
    /// Daily quota is used up; wait for the reset or a user choice.
    QuotaExhausted,
    /// Concurrency limit; reschedule on the shared queue.
    RateLimited,
    /// Model server failure; a bounded, jittered retry is allowed.
    Upstream,
    /// Provider queue is full; a bounded, jittered retry is allowed.
    Unavailable,
    /// No answer in time; the call may still have run.
    Timeout,
    /// Connection failure.
    Transport,
    /// Output hit the token limit and must not be published.
    Truncated,
    /// A reply outside the documented contract.
    Unexpected,
}

/// What a call consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    None,
    Tokens(Usage),
    /// May have been billed; keep any reservation until reconciled.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub charge: Charge,
}

pub trait Provider {
    /// One attempt. Retry and queueing decisions belong to the caller.
    fn complete(
        &self,
        request: &ChatRequest,
    ) -> impl Future<Output = Result<Completion, ProviderError>> + Send;
}

/// Credits per million tokens, read from the account's settings. There is no
/// default because the current provider prices are unverified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pricing {
    pub input: u64,
    pub cached_input: u64,
    pub output: u64,
}

impl Pricing {
    /// Tokens times credits-per-million is exactly micro-credits: no rounding.
    pub fn micro_credits(&self, usage: Usage) -> u64 {
        let cached = usage.cached_tokens.min(usage.prompt_tokens);
        (usage.prompt_tokens - cached)
            .saturating_mul(self.input)
            .saturating_add(cached.saturating_mul(self.cached_input))
            .saturating_add(usage.completion_tokens.saturating_mul(self.output))
    }
}

/// Who a call is billed to and which job asked for it.
#[derive(Debug, Clone, Copy)]
pub struct CallContext<'a> {
    /// Provider account (not the API key): quota is per account and service.
    pub account: &'a str,
    pub service: &'a str,
    /// Unique per provider call, so retries of one job stay distinct.
    pub call_id: &'a str,
    pub job_id: &'a str,
    pub pricing: Pricing,
}

/// A call about to be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallStart {
    pub account: String,
    pub service: String,
    pub call_id: String,
    pub job_id: String,
    pub model: String,
}

/// How that call ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRecord {
    pub call: CallStart,
    pub charge: Charge,
    /// `None` when the charge is unknown.
    pub micro_credits: Option<u64>,
    pub error: Option<ErrorKind>,
    pub latency: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerError;

pub trait UsageLedger {
    /// Reserves the call before it is made. Must fail for a repeated call id, and
    /// while the job still has a reserved call whose outcome was never settled.
    fn begin(&self, call: &CallStart) -> impl Future<Output = Result<(), LedgerError>> + Send;

    /// Records the outcome of a reserved call.
    fn settle(&self, record: UsageRecord) -> impl Future<Output = Result<(), LedgerError>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayError {
    Provider(ProviderError),
    /// The reservation was refused, so nothing was called or charged.
    NotStarted,
    /// The outcome could not be recorded, so any answer is withheld. The call
    /// already ran: `charge` is what it consumed. Its reservation stays, which
    /// blocks further calls for the job. `provider` keeps the call's own failure.
    Ledger {
        charge: Charge,
        provider: Option<ProviderError>,
    },
}

/// Reserves, calls the provider once and records what it consumed. A job makes
/// one call at a time.
// shortcut: a dropped or unsettled call stays reserved and blocks its job until
// someone resolves the row; add reconciliation when calls are wired to jobs.
pub async fn complete(
    provider: &impl Provider,
    ledger: &impl UsageLedger,
    context: CallContext<'_>,
    request: &ChatRequest,
) -> Result<Completion, GatewayError> {
    let call = CallStart {
        account: context.account.into(),
        service: context.service.into(),
        call_id: context.call_id.into(),
        job_id: context.job_id.into(),
        model: request.model.clone(),
    };
    ledger
        .begin(&call)
        .await
        .map_err(|LedgerError| GatewayError::NotStarted)?;
    let started = Instant::now();
    let result = provider.complete(request).await;
    let (charge, error) = match &result {
        Ok(completion) => (Charge::Tokens(completion.usage), None),
        Err(error) => (error.charge, Some(error.kind)),
    };
    let micro_credits = match charge {
        Charge::None => Some(0),
        Charge::Tokens(usage) => Some(context.pricing.micro_credits(usage)),
        Charge::Unknown => None,
    };
    ledger
        .settle(UsageRecord {
            call,
            charge,
            micro_credits,
            error,
            latency: started.elapsed(),
        })
        .await
        .map_err(|LedgerError| GatewayError::Ledger {
            charge,
            provider: result.as_ref().err().copied(),
        })?;
    result.map_err(GatewayError::Provider)
}
