//! 일일 예산(#40): 호출 전 비용 추정, KST 일자 경계, 예산 판정. 단위는 모두
//! micro-credit이고 상한·단가·여유율은 계정 설정에서 받는다. 기본값은 없다.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{ChatRequest, Pricing, Usage};

const DAY_SECS: u64 = 86_400;
const KST_OFFSET_SECS: u64 = 9 * 3_600;
/// 역할 표시 등 메시지마다 붙는 토큰의 여유분.
pub(super) const MESSAGE_OVERHEAD_TOKENS: u64 = 16;

/// 계정×서비스에 적용하는 설정값. 호출자가 계정 설정에서 전달한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub daily_micro_credits: u64,
    pub concurrent_calls: u32,
    pub margin_percent: u32,
    /// 사용자 한 명이 이 계정에서 하루에 쓸 수 있는 금액(#69). 플랫폼 체험 계정의 설정에만
    /// 넣고 사용자 위임 계정은 `None`이다. `None`이면 사용자별 상한이 없다.
    pub user_daily_micro_credits: Option<u64>,
}

/// 호출 전에 예약할 금액. 캐시 할인은 없다고 보고 출력은 `max_tokens`를 다 쓴다고 본다.
// shortcut: 토크나이저가 없어 입력 1바이트를 1토큰으로 센다. 영문 코드는 몇 배 크게
// 잡히므로, 이 때문에 호출이 막히면 실측 usage로 비율을 보정한다.
pub fn estimate(pricing: Pricing, request: &ChatRequest, margin_percent: u32) -> u64 {
    let prompt_tokens = request
        .messages
        .iter()
        .map(|message| message.content().len() as u64 + MESSAGE_OVERHEAD_TOKENS)
        .fold(0, u64::saturating_add);
    let cost = pricing.micro_credits(Usage {
        prompt_tokens,
        cached_tokens: 0,
        completion_tokens: request.max_tokens.into(),
    });
    with_margin(cost, margin_percent)
}

pub(super) fn with_margin(cost: u64, margin_percent: u32) -> u64 {
    cost.saturating_add(cost.saturating_mul(margin_percent.into()).div_ceil(100))
}

/// KST 기준 일자 번호. 한국은 서머타임이 없어 UTC+9로 고정한다.
fn kst_day(at: SystemTime) -> u64 {
    let secs = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    (secs + KST_OFFSET_SECS) / DAY_SECS
}

/// `at` 다음에 오는 KST 자정.
pub fn next_reset(at: SystemTime) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs((kst_day(at) + 1) * DAY_SECS - KST_OFFSET_SECS)
}

/// 원장의 호출 한 건이 예산에서 차지하는 몫.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spend {
    /// 아직 끝나지 않은 호출의 예약액. 자정을 넘겨도 계속 잡아 둔다.
    Reserved(u64),
    /// 끝난 호출. 확정 사용액이거나, 사용량을 모르면 환불하지 않은 예약액이다.
    Settled { amount: u64, at: SystemTime },
}

/// `now`가 속한 KST 일자의 예산에서 이미 나간 금액.
pub fn used(spends: &[Spend], now: SystemTime) -> u64 {
    spends
        .iter()
        .map(|spend| match *spend {
            Spend::Reserved(amount) => amount,
            Spend::Settled { amount, at } if kst_day(at) == kst_day(now) => amount,
            Spend::Settled { .. } => 0,
        })
        .fold(0, u64::saturating_add)
}

/// 호출을 시작할 수 없는 이유. 사용자 안내에 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// 오늘 남은 예산이 모자란다. `until` 이후에 다시 판정한다.
    Wait { until: SystemTime },
    /// 공급자가 한도 소진을 알렸다. `until` 이후에 다시 시도한다.
    QuotaExhausted { until: SystemTime },
    /// 이 사용자의 오늘 사용자별 상한이 찼다(#69). `until`에 초기화된다.
    UserCapReached { until: SystemTime },
    /// 사용자별 상한이 있는 계정인데 호출이 사용자를 모른다(#69). 상한을 우회하지 않도록 거절한다.
    UserRequired,
    /// 하루 상한보다 커서 기다려도 시작할 수 없다.
    ExceedsDailyLimit,
}

/// 예약액 `estimate`를 더해도 상한 안이면 통과한다. 미정산 예약이 자정을 넘겨 남으면
/// 초기화 뒤에도 다시 거절될 수 있다.
pub fn admit(daily_limit: u64, used: u64, estimate: u64, now: SystemTime) -> Result<(), Refusal> {
    if estimate > daily_limit {
        Err(Refusal::ExceedsDailyLimit)
    } else if estimate > daily_limit.saturating_sub(used) {
        Err(Refusal::Wait {
            until: next_reset(now),
        })
    } else {
        Ok(())
    }
}

/// 사용자별 일일 상한(#69) 판정. `used`는 그 사용자가 이 계정에서 오늘 쓴 금액이다.
/// 계정 예산과 같은 KST 자정에 초기화되고, 상한이 없으면(`None`) 항상 통과한다.
/// 상한이 있는데 사용자를 모르는 호출은 원장이 `Refusal::UserRequired`로 먼저 거절한다.
pub fn admit_user(
    cap: Option<u64>,
    used: u64,
    estimate: u64,
    now: SystemTime,
) -> Result<(), Refusal> {
    let Some(cap) = cap else { return Ok(()) };
    admit(cap, used, estimate, now).map_err(|refusal| match refusal {
        Refusal::Wait { until } => Refusal::UserCapReached { until },
        other => other,
    })
}
