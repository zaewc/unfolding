use std::time::{Duration, UNIX_EPOCH};

use unfolding_domain::ai::budget::{Refusal, next_reset};
use unfolding_domain::ai::*;

#[test]
fn limits_become_a_wait_or_a_give_up() {
    let now = UNIX_EPOCH + Duration::from_secs(1_000);
    let retry = Duration::from_secs(30);
    let reset = next_reset(now).duration_since(now).unwrap();
    let provider = |kind| {
        GatewayError::Provider(ProviderError {
            kind,
            charge: Charge::None,
        })
    };
    let wait = |after, code| Some(Blocked::Wait { after, code });
    let until = next_reset(now);
    for (error, expected) in [
        (
            GatewayError::NotStarted(BeginError::Refused(Refusal::Wait { until })),
            wait(reset, "ai_budget_wait"),
        ),
        (
            GatewayError::NotStarted(BeginError::Refused(Refusal::QuotaExhausted { until })),
            wait(reset, "ai_quota_exhausted"),
        ),
        (
            GatewayError::NotStarted(BeginError::Refused(Refusal::UserCapReached { until })),
            wait(reset, "ai_user_cap_reached"),
        ),
        (
            GatewayError::NotStarted(BeginError::Refused(Refusal::UserRequired)),
            Some(Blocked::GiveUp {
                code: "ai_user_required",
            }),
        ),
        (
            GatewayError::NotStarted(BeginError::Refused(Refusal::ExceedsDailyLimit)),
            Some(Blocked::GiveUp {
                code: "ai_budget_too_small",
            }),
        ),
        (
            GatewayError::NotStarted(BeginError::LaneBusy),
            wait(retry, "ai_lane_busy"),
        ),
        (
            provider(ErrorKind::QuotaExhausted),
            wait(reset, "ai_quota_exhausted"),
        ),
        (
            provider(ErrorKind::RateLimited),
            wait(retry, "ai_rate_limited"),
        ),
        (provider(ErrorKind::Upstream), None),
        (GatewayError::NotStarted(BeginError::Ledger), None),
    ] {
        assert_eq!(error.blocked(now, retry), expected, "{error:?}");
    }
}
