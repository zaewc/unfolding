//! AI Gateway contract (#39): the provider port, normalized errors and the usage
//! ledger port. Records hold numbers and identifiers only, never prompt or
//! response text.

use std::fmt;
use std::future::Future;
use std::time::{Duration, Instant, SystemTime};

use budget::{Limits, Refusal};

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
    pub limits: Limits,
}

/// A call about to be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallStart {
    pub account: String,
    pub service: String,
    pub call_id: String,
    pub job_id: String,
    pub model: String,
    /// 호출 전에 잡아 두는 예상 금액.
    pub reserved_micro_credits: u64,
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

/// 호출을 예약하지 못한 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeginError {
    /// 일일 예산이 거절했다.
    Refused(Refusal),
    /// 같은 계정×서비스의 동시 호출이 다 찼다.
    LaneBusy,
    /// 중복 call id, 미정산 job, 원장 장애.
    Ledger,
}

pub trait UsageLedger {
    /// Reserves the call before it is made. Must fail for a repeated call id, and
    /// while the job still has a reserved call whose outcome was never settled.
    /// 한도 검사와 예약은 계정×서비스 안에서 원자적이어야 한다.
    fn begin(
        &self,
        call: &CallStart,
        limits: Limits,
    ) -> impl Future<Output = Result<(), BeginError>> + Send;

    /// Records the outcome of a reserved call.
    fn settle(&self, record: UsageRecord) -> impl Future<Output = Result<(), LedgerError>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayError {
    Provider(ProviderError),
    /// The reservation was refused, so nothing was called or charged.
    NotStarted(BeginError),
    /// The outcome could not be recorded, so any answer is withheld. The call
    /// already ran: `charge` is what it consumed. Its reservation stays, which
    /// blocks further calls for the job. `provider` keeps the call's own failure.
    Ledger {
        charge: Charge,
        provider: Option<ProviderError>,
    },
}

/// 호출이 한도에 막혔을 때 job이 할 일. `code`는 사용자 안내에 쓰는 사유다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// `after`만큼 시도 횟수를 쓰지 않고 대기한다.
    Wait { after: Duration, code: &'static str },
    /// 기다려도 시작할 수 없다.
    GiveUp { code: &'static str },
}

impl GatewayError {
    /// 한도 때문이 아니면 `None`이고, 일반 실패로 처리한다.
    pub fn blocked(&self, now: SystemTime, lane_retry: Duration) -> Option<Blocked> {
        let until_reset = |until: SystemTime| until.duration_since(now).unwrap_or_default();
        let wait = |after, code| Some(Blocked::Wait { after, code });
        match *self {
            Self::NotStarted(BeginError::Refused(Refusal::Wait { until })) => {
                wait(until_reset(until), "ai_budget_wait")
            }
            Self::NotStarted(BeginError::Refused(Refusal::QuotaExhausted { until })) => {
                wait(until_reset(until), "ai_quota_exhausted")
            }
            Self::NotStarted(BeginError::Refused(Refusal::ExceedsDailyLimit)) => {
                Some(Blocked::GiveUp {
                    code: "ai_budget_too_small",
                })
            }
            Self::NotStarted(BeginError::LaneBusy) => wait(lane_retry, "ai_lane_busy"),
            Self::Provider(ProviderError { kind, .. }) => match kind {
                ErrorKind::QuotaExhausted => {
                    wait(until_reset(budget::next_reset(now)), "ai_quota_exhausted")
                }
                ErrorKind::RateLimited => wait(lane_retry, "ai_rate_limited"),
                _ => None,
            },
            // `Ledger`로 마감하지 못한 호출은 job을 계속 막으므로 대기해도 풀리지 않는다.
            Self::NotStarted(BeginError::Ledger) | Self::Ledger { .. } => None,
        }
    }
}

/// Reserves, calls the provider once and records what it consumed. A job makes
/// one call at a time.
// shortcut: a dropped or unsettled call stays reserved and blocks its job until
// someone resolves the row; add reconciliation when calls are wired to jobs.
// shortcut: 그 행은 계정의 lane과 예산도 계속 차지한다. 해소 방법은 #113에서 합의한다.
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
        reserved_micro_credits: budget::estimate(
            context.pricing,
            request,
            context.limits.margin_percent,
        ),
    };
    ledger
        .begin(&call, context.limits)
        .await
        .map_err(GatewayError::NotStarted)?;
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
