use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::Value;
use tower::ServiceExt;
use unfolding_app::http::router;

#[tokio::test]
async fn health_and_request_ids() {
    let response = router()
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/json");
    uuid::Uuid::parse_str(response.headers()["x-request-id"].to_str().unwrap()).unwrap();
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(body, serde_json::json!({"status":"ok"}));
    for id in [
        "trace-001_ok.test".to_owned(),
        "".into(),
        "a".repeat(65),
        "bad id".into(),
    ] {
        let response = router()
            .oneshot(
                Request::get("/health")
                    .header("x-request-id", &id)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let actual = response.headers()["x-request-id"].to_str().unwrap();
        if id == "trace-001_ok.test" {
            assert_eq!(actual, id);
        } else {
            uuid::Uuid::parse_str(actual).unwrap();
        }
    }
    let response = router()
        .oneshot(
            Request::get("/health")
                .header("x-request-id", "first")
                .header("x-request-id", "second")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    uuid::Uuid::parse_str(response.headers()["x-request-id"].to_str().unwrap()).unwrap();
}

#[tokio::test]
async fn fallback_errors_keep_request_context_without_echoing_input() {
    for (method, uri, status, code) in [
        (
            "GET",
            "/missing?private-input=hidden",
            StatusCode::NOT_FOUND,
            "not_found",
        ),
        (
            "POST",
            "/health",
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
        ),
    ] {
        let response = router()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("x-request-id", "trace-error")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()["x-request-id"], "trace-error");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(body["error"]["code"], code);
        assert_eq!(body["error"]["request_id"], "trace-error");
        assert_eq!(body["error"]["retryable"], false);
        assert!(body["error"]["action"].as_str().is_some());
        assert!(!body.to_string().contains("private-input"));
    }
}

#[tokio::test]
async fn every_response_carries_security_headers() {
    for (method, uri, status) in [
        ("GET", "/health", StatusCode::OK),
        ("POST", "/health", StatusCode::METHOD_NOT_ALLOWED),
        ("GET", "/missing", StatusCode::NOT_FOUND),
    ] {
        let response = router()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let headers = response.headers();
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["referrer-policy"], "no-referrer");
        assert_eq!(
            headers["content-security-policy"],
            "default-src 'none'; frame-ancestors 'none'"
        );
        assert_eq!(headers["x-frame-options"], "DENY");
    }
}
