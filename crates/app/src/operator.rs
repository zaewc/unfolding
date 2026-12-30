//! Who may use operator routes, shared by [`crate::spend`] and [`crate::provider_deletion`].

use std::net::IpAddr;

use axum::http::HeaderMap;
use unfolding_adapters::ai::spend;
use unfolding_adapters::db::PgPool;
use unfolding_adapters::sessions;
use uuid::Uuid;

use crate::auth::signed_in_user;
use crate::error::{ApiError, ErrorKind, RequestId};

/// The signed-in user when their GitHub id is in `operators`; everyone else gets 404, as if
/// the route did not exist.
pub(crate) async fn signed_in_operator(
    pool: &PgPool,
    policy: sessions::Policy,
    operators: &[i64],
    headers: &HeaderMap,
    id: &RequestId,
) -> Result<Uuid, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    let user = signed_in_user(pool, policy, headers, id)
        .await
        .map_err(|e| match e.kind {
            ErrorKind::Unauthorized => fail(ErrorKind::NotFound),
            _ => e,
        })?;
    match spend::is_operator(pool, user, operators).await {
        Ok(true) => Ok(user),
        Ok(false) => Err(fail(ErrorKind::NotFound)),
        Err(_) => Err(fail(ErrorKind::Internal)),
    }
}

/// `ClientIp` falls back to the unspecified address; an access record must not claim it.
pub(crate) fn known_source(source: IpAddr, id: &RequestId) -> Result<IpAddr, ApiError> {
    if source.is_unspecified() {
        return Err(ApiError::new(ErrorKind::Internal, id.clone()));
    }
    Ok(source)
}
