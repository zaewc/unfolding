use axum::{routing::get, Router};

async fn list() -> &'static str {
    "list"
}

pub fn routes() -> Router {
    Router::new().route("/orders", get(list))
}
