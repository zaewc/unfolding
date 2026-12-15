//! `GET /integrations/github/{integration_id}/repositories?cursor=` (#284).
//!
//! Session cookie required. 200 `{repositories:[{id,name,private,default_branch}],
//! next_cursor, complete, stale}`. ApiError: 400 bad ID or cursor, 401 no session,
//! 404 not this user's Integration (same as unknown), 403 the user's own Integration
//! is not usable (inactive, suspended, denied, revoked, or user access checked over
//! 15 minutes ago: re-authorize), 503 provider failure
//! (`Retry-After` only for a GitHub rate limit), 500 store failure.
use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use unfolding_adapters::db::PgPool;
use unfolding_adapters::github_repositories::{Error, Lister, MAX_PAGE, Repository};
use unfolding_adapters::sessions;
use unfolding_domain::installation_token::InstallationTokenProvider;
use uuid::Uuid;

use crate::auth::{SESSION_COOKIE, cookie_value, with_cookies};
use crate::error::{ApiError, ErrorKind, RequestId};

pub struct RepositoryState<P> {
    pub pool: PgPool,
    pub policy: sessions::Policy,
    pub lister: Lister<P>,
    /// Listings per user (#509): each page is a GitHub request.
    pub limit: Arc<crate::rate_limit::Limiter<Uuid>>,
}

pub fn routes<P>(state: RepositoryState<P>) -> Router
where
    P: InstallationTokenProvider + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/integrations/github/{integration_id}/repositories",
            get(list::<P>),
        )
        .with_state(Arc::new(state))
}

#[derive(Deserialize)]
struct ListQuery {
    cursor: Option<String>,
}

#[derive(Serialize)]
struct ListBody {
    repositories: Vec<Repository>,
    next_cursor: Option<String>,
    complete: bool,
    stale: bool,
}

async fn list<P: InstallationTokenProvider + Send + Sync + 'static>(
    State(state): State<Arc<RepositoryState<P>>>,
    Extension(id): Extension<RequestId>,
    headers: axum::http::HeaderMap,
    Path(integration): Path<String>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let fail = |kind| ApiError::new(kind, id.clone());
    let active = match cookie_value(&headers, SESSION_COOKIE) {
        Some(token) => sessions::validate(&state.pool, token, state.policy)
            .await
            .map_err(|_| fail(ErrorKind::Internal))?,
        None => None,
    }
    .ok_or_else(|| fail(ErrorKind::Unauthorized))?;
    // Malformed requests spend a token too.
    state
        .limit
        .check(active.user_id)
        .map_err(|wait| ApiError::rate_limited(wait, id.clone()))?;
    let (Ok(integration), Ok(Query(query))) = (Uuid::parse_str(&integration), query) else {
        return Err(fail(ErrorKind::InvalidRequest));
    };
    // The cursor is the GitHub page number; anything else is rejected, never forwarded.
    let page = match query.cursor.as_deref() {
        None => 1,
        Some(c) => c
            .parse::<u32>()
            .ok()
            .filter(|p| (1..=MAX_PAGE).contains(p) && !c.starts_with('+'))
            .ok_or_else(|| fail(ErrorKind::InvalidRequest))?,
    };
    let page = match state.lister.list(active.user_id, integration, page).await {
        Ok(page) => page,
        Err(Error::RateLimited) => {
            let mut response = fail(ErrorKind::ProviderUnavailable).into_response();
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            return Ok(with_cookies(response, vec![]));
        }
        Err(error) => {
            return Err(fail(match error {
                Error::NotFound => ErrorKind::NotFound,
                Error::Forbidden => ErrorKind::Forbidden,
                Error::Store => ErrorKind::Internal,
                _ => ErrorKind::ProviderUnavailable,
            }));
        }
    };
    let body = ListBody {
        repositories: page.repositories,
        next_cursor: page.next_page.map(|p| p.to_string()),
        complete: page.complete,
        // Stale access never reaches a 200 (403 instead); kept for the #314 client shape.
        stale: false,
    };
    Ok(with_cookies(Json(body).into_response(), vec![]))
}
