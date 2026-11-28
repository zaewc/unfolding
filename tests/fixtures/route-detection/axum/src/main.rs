use axum::{routing::{get, post}, Router};

async fn health() -> &'static str {
    "ok"
}

async fn create() -> &'static str {
    "created"
}

pub fn app() -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/items", post(create))
}
