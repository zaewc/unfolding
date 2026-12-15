use axum::{
    Extension, Json, Router,
    extract::{MatchedPath, Request},
    http::HeaderValue,
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use serde::Serialize;
use std::time::Instant;
use tracing::Instrument;

pub use crate::error::{ApiError, ErrorKind, RequestId};

pub fn router() -> Router {
    assemble(Router::new())
}

/// The API with GitHub login, session and logout routes mounted.
pub fn router_with_auth(auth: crate::auth::AuthState) -> Router {
    assemble(crate::auth::routes(auth))
}

/// The API with the given extra routes mounted (auth, webhooks).
pub fn router_with(extra: Router) -> Router {
    assemble(extra)
}

fn assemble(extra: Router) -> Router {
    Router::new()
        .route("/health", get(health))
        .merge(extra)
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn(request_context))
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

async fn not_found(Extension(id): Extension<RequestId>) -> ApiError {
    ApiError::new(ErrorKind::NotFound, id)
}

async fn method_not_allowed(Extension(id): Extension<RequestId>) -> ApiError {
    ApiError::new(ErrorKind::MethodNotAllowed, id)
}

/// Baseline security headers set on every API response (#510).
const SECURITY_HEADERS: [(&str, &str); 4] = [
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "no-referrer"),
    (
        "content-security-policy",
        "default-src 'none'; frame-ancestors 'none'",
    ),
    ("x-frame-options", "DENY"),
];

async fn request_context(mut request: Request, next: Next) -> Response {
    let mut supplied = request.headers().get_all("x-request-id").iter();
    let id = supplied
        .next()
        .filter(|_| supplied.next().is_none())
        .filter(|value| {
            value.to_str().is_ok_and(|id| {
                !id.is_empty()
                    && id.len() <= 64
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            })
        })
        .cloned()
        .unwrap_or_else(|| {
            HeaderValue::from_str(&uuid::Uuid::new_v4().to_string())
                .expect("UUID is a valid header")
        });
    let request_id = id.to_str().expect("validated request ID").to_owned();
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("<unmatched>", MatchedPath::as_str);
    let span = tracing::info_span!("http_request", %request_id, method = %request.method(), route);
    async move {
        let started = Instant::now();
        let mut response = next.run(request).await;
        let headers = response.headers_mut();
        headers.insert("x-request-id", id);
        // Defense in depth for every response, JSON included (#510).
        for (name, value) in SECURITY_HEADERS {
            headers.insert(name, HeaderValue::from_static(value));
        }
        tracing::info!(
            status = response.status().as_u16(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "request_complete"
        );
        response
    }
    .instrument(span)
    .await
}
