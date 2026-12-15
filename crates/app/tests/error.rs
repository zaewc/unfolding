use axum::{body::to_bytes, response::IntoResponse};
use serde_json::Value;
use unfolding_app::error::{ApiError, ErrorKind, RequestId};

#[tokio::test]
async fn error_taxonomy_maps_status_and_retry_policy() {
    use ErrorKind as E;
    for (kind, status, retryable) in [
        (E::InvalidRequest, 400, false),
        (E::Unauthorized, 401, false),
        (E::Forbidden, 403, false),
        (E::BudgetExceeded, 429, false),
        (E::RateLimited, 429, true),
        (E::ProviderUnavailable, 503, true),
        (E::InvalidEvidence, 422, false),
        (E::DeletionPending, 503, true),
        (E::Internal, 500, false),
    ] {
        let response = ApiError::new(kind, RequestId("trace-policy".into())).into_response();
        assert_eq!(response.status().as_u16(), status);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(body["error"]["retryable"], retryable);
        assert_eq!(body["error"]["request_id"], "trace-policy");
    }
}
