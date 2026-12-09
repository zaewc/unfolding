use axum::{routing::{get, post}, Router};

async fn health() -> &'static str {
    "ok"
}

async fn create() -> &'static str {
    "created"
}

pub fn app() -> Router {
    let api = Router::new().route("/items", post(create));
    Router::new()
        .route("/health", get(health))
        .nest("/api", api)
}

pub fn admin(prefix: &str) -> Router {
    let stats = Router::new().route("/stats", get(health));
    Router::new().nest(prefix, stats)
}

mod api;

pub fn versioned() -> Router {
    Router::new().nest("/v1", api::routes())
}
