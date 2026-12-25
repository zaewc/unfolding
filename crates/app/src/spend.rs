//! Operator view of AI spend (#461 decision A).
//!
//! `GET /ai/spend?from=YYYY-MM-DD&to=YYYY-MM-DD` answers only a session user whose
//! GitHub id is in `UNFOLDING_OPERATOR_GITHUB_IDS`; everyone else gets 404, as if
//! the route did not exist. An empty list leaves the route unmounted. Logs carry no ids.
//! Every answer is recorded first as an operator access (#589); without the record there is
//! no answer.

use std::collections::BTreeSet;

use axum::{
    Extension, Json, Router,
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
    routing::get,
};
use serde::Deserialize;
use unfolding_adapters::ai::spend;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::{operator_access, sessions};

use crate::auth::signed_in_user;
use crate::error::{ApiError, ErrorKind, RequestId};
use crate::rate_limit::ClientIp;

/// Widest range one request may read, in days.
const MAX_DAYS: i64 = 366;

#[derive(Clone)]
pub struct SpendState {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    /// Numeric GitHub user ids allowed to read spend.
    pub operators: Vec<i64>,
}

pub fn routes(state: SpendState) -> Router {
    Router::new()
        .route("/ai/spend", get(read))
        .with_state(state)
}

#[derive(Deserialize)]
struct Range {
    from: String,
    to: String,
}

async fn read(
    State(state): State<SpendState>,
    Extension(id): Extension<RequestId>,
    ClientIp(source): ClientIp,
    headers: HeaderMap,
    range: Result<Query<Range>, QueryRejection>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    let user = signed_in_user(&state.pool, state.policy, &headers, &id)
        .await
        .map_err(|e| match e.kind {
            ErrorKind::Unauthorized => fail(ErrorKind::NotFound),
            _ => e,
        })?;
    if !spend::is_operator(&state.pool, user, &state.operators)
        .await
        .map_err(|_| fail(ErrorKind::Internal))?
    {
        return Err(fail(ErrorKind::NotFound));
    }
    let Ok(Query(range)) = range else {
        return Err(fail(ErrorKind::InvalidRequest));
    };
    match (day_number(&range.from), day_number(&range.to)) {
        (Some(from), Some(to)) if from <= to && to - from < MAX_DAYS => {}
        _ => return Err(fail(ErrorKind::InvalidRequest)),
    }
    let rows = spend::by_day(&state.pool, &range.from, &range.to)
        .await
        .map_err(|_| fail(ErrorKind::Internal))?;
    let subjects: BTreeSet<_> = (rows.iter())
        .filter_map(|row| row.user_id.as_deref()?.parse().ok())
        .collect();
    let subjects: Vec<_> = subjects.into_iter().collect();
    // `ClientIp` falls back to the unspecified address; a record must not claim it.
    if source.is_unspecified() {
        return Err(fail(ErrorKind::Internal));
    }
    if !operator_access::record(&state.pool, user, source, "ai_spend.read", &subjects)
        .await
        .map_err(|_| fail(ErrorKind::Internal))?
    {
        return Err(fail(ErrorKind::Internal));
    }
    Ok(Json(serde_json::json!({
        "from": range.from,
        "to": range.to,
        "groups": rows,
    })))
}

/// Days since 1970-01-01 of a strict `YYYY-MM-DD` date, or `None`.
fn day_number(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let shaped = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        });
    if !shaped {
        return None;
    }
    let num = |r: std::ops::Range<usize>| text[r].parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let feb = if leap { 29 } else { 28 };
    let month_days = [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=12).contains(&m) || !(1..=month_days[(m - 1) as usize]).contains(&d) {
        return None;
    }
    // Inverse of civil-from-days (Howard Hinnant's algorithm).
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468)
}

#[cfg(test)]
mod tests {
    use super::day_number;

    #[test]
    fn days_are_strict_dates() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        let span = |a, b| Some(day_number(b)? - day_number(a)?);
        assert_eq!(span("2024-02-28", "2024-03-01"), Some(2));
        assert_eq!(span("2026-01-01", "2026-12-31"), Some(364));
        for bad in [
            "2026-02-29",
            "2026-13-01",
            "2026-1-01",
            "+026-01-01",
            "2026-12-00",
            "",
        ] {
            assert_eq!(day_number(bad), None, "{bad}");
        }
    }
}
