use std::time::{Duration, SystemTime, UNIX_EPOCH};

use unfolding_domain::ai::budget::{Refusal, Spend, admit, admit_user, estimate, next_reset, used};
use unfolding_domain::ai::{ChatRequest, Message, Pricing, Role};

/// 2026-11-29 00:00:00 KST (= 2026-11-28 15:00:00 UTC).
const MIDNIGHT: u64 = 1_795_878_000;

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn estimate_reserves_uncached_input_full_output_and_margin() {
    let pricing = Pricing {
        input: 1_000,
        cached_input: 100,
        output: 30_000,
    };
    let request = ChatRequest {
        model: "synthetic".into(),
        messages: vec![Message {
            role: Role::User,
            content: "가나".into(), // 6바이트
        }],
        max_tokens: 10,
        enable_thinking: false,
        timeout: Duration::from_secs(1),
    };
    let cost = (6 + 16) * 1_000 + 10 * 30_000;
    assert_eq!(estimate(pricing, &request, 0), cost);
    assert_eq!(estimate(pricing, &request, 10), cost + cost / 10);
}

#[test]
fn day_resets_at_kst_midnight() {
    assert_eq!(next_reset(at(MIDNIGHT - 1)), at(MIDNIGHT));
    assert_eq!(next_reset(at(MIDNIGHT)), at(MIDNIGHT + 86_400));
}

#[test]
fn reservations_survive_midnight_but_settled_spend_does_not() {
    let spends = [
        Spend::Reserved(5),
        Spend::Settled {
            amount: 100,
            at: at(MIDNIGHT - 1),
        },
        Spend::Settled {
            amount: 20,
            at: at(MIDNIGHT),
        },
    ];
    assert_eq!(used(&spends, at(MIDNIGHT - 1)), 105);
    assert_eq!(used(&spends, at(MIDNIGHT)), 25);
}

#[test]
fn over_budget_waits_for_reset_or_is_refused_for_good() {
    let now = at(MIDNIGHT - 60);
    assert_eq!(admit(100, 60, 40, now), Ok(()));
    assert_eq!(
        admit(100, 60, 41, now),
        Err(Refusal::Wait {
            until: at(MIDNIGHT)
        })
    );
    assert_eq!(admit(100, 0, 101, now), Err(Refusal::ExceedsDailyLimit));
    // 확정액이 예약을 넘겨 상한을 초과해도 빼기가 넘치지 않는다.
    assert_eq!(
        admit(100, 150, 1, now),
        Err(Refusal::Wait {
            until: at(MIDNIGHT)
        })
    );
}

#[test]
fn user_cap_refuses_until_the_same_reset_and_is_off_when_unset() {
    let now = at(MIDNIGHT - 60);
    assert_eq!(admit_user(None, u64::MAX, u64::MAX, now), Ok(()));
    assert_eq!(admit_user(Some(100), 60, 40, now), Ok(()));
    assert_eq!(
        admit_user(Some(100), 60, 41, now),
        Err(Refusal::UserCapReached {
            until: at(MIDNIGHT)
        })
    );
    // 상한보다 큰 호출은 기다려도 시작할 수 없다.
    assert_eq!(
        admit_user(Some(100), 0, 101, now),
        Err(Refusal::ExceedsDailyLimit)
    );
}
