use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;

#[derive(Clone)]
pub struct RequestId(pub String);

#[derive(Clone, Copy)]
pub enum ErrorKind {
    InvalidRequest,
    AttestationRequired,
    Unauthorized,
    Forbidden,
    /// Sending this Project's code to the external AI has no usable consent (#558). The
    /// cause (Project or user consent, switch) is deliberately not told apart.
    ConsentRequired,
    BudgetExceeded,
    /// Too many requests from this client or user (#509); see `ApiError::rate_limited`.
    RateLimited,
    /// The user's stored-document quota is full (#509); `Retry-After` is when the
    /// oldest live document expires.
    QuotaExceeded,
    ProviderUnavailable,
    InvalidEvidence,
    DeletionPending,
    NotFound,
    MethodNotAllowed,
    Internal,
}

impl ErrorKind {
    fn details(self) -> (StatusCode, &'static str, &'static str, &'static str, bool) {
        use StatusCode as S;
        match self {
            Self::InvalidRequest => (
                S::BAD_REQUEST,
                "invalid_request",
                "요청을 처리할 수 없습니다.",
                "입력과 지원 범위를 확인해 주세요.",
                false,
            ),
            Self::AttestationRequired => (
                S::BAD_REQUEST,
                "attestation_required",
                "업로드 전 확인 항목이 필요합니다.",
                "필요한 확인 항목을 모두 확인해 주세요.",
                false,
            ),
            Self::Unauthorized => (
                S::UNAUTHORIZED,
                "unauthorized",
                "로그인이 필요합니다.",
                "다시 로그인해 주세요.",
                false,
            ),
            Self::Forbidden => (
                S::FORBIDDEN,
                "forbidden",
                "접근 권한이 없습니다.",
                "연결과 저장소 권한을 확인해 주세요.",
                false,
            ),
            Self::ConsentRequired => (
                S::FORBIDDEN,
                "code_transfer_consent_required",
                "코드를 외부 AI로 보내는 동의가 필요합니다.",
                "프로젝트의 코드 전송 동의와 내 AI 전송 동의를 확인해 주세요.",
                false,
            ),
            Self::BudgetExceeded => (
                S::TOO_MANY_REQUESTS,
                "budget_exceeded",
                "사용 한도에 도달했습니다.",
                "사용량과 재개 가능 시점을 확인해 주세요.",
                false,
            ),
            Self::RateLimited => (
                S::TOO_MANY_REQUESTS,
                "rate_limited",
                "요청이 너무 많습니다.",
                "잠시 후 다시 시도해 주세요.",
                true,
            ),
            Self::QuotaExceeded => (
                S::TOO_MANY_REQUESTS,
                "quota_exceeded",
                "저장 한도에 도달했습니다.",
                "보관 기간이 지난 문서가 정리된 뒤 다시 시도해 주세요.",
                false,
            ),
            Self::ProviderUnavailable => (
                S::SERVICE_UNAVAILABLE,
                "provider_unavailable",
                "외부 서비스에 연결할 수 없습니다.",
                "잠시 후 다시 시도해 주세요.",
                true,
            ),
            Self::InvalidEvidence => (
                S::UNPROCESSABLE_ENTITY,
                "invalid_evidence",
                "코드 근거를 검증하지 못했습니다.",
                "분석 결과와 근거를 다시 확인해 주세요.",
                false,
            ),
            Self::DeletionPending => (
                S::SERVICE_UNAVAILABLE,
                "deletion_pending",
                "데이터 정리가 완료되지 않았습니다.",
                "처리 상태를 다시 확인해 주세요.",
                true,
            ),
            Self::NotFound => (
                S::NOT_FOUND,
                "not_found",
                "요청한 경로를 찾을 수 없습니다.",
                "주소를 확인해 주세요.",
                false,
            ),
            Self::MethodNotAllowed => (
                S::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "지원하지 않는 요청 방식입니다.",
                "요청 방식을 확인해 주세요.",
                false,
            ),
            Self::Internal => (
                S::INTERNAL_SERVER_ERROR,
                "internal_error",
                "요청을 완료하지 못했습니다.",
                "요청 ID와 함께 문의해 주세요.",
                false,
            ),
        }
    }
}

pub struct ApiError {
    pub kind: ErrorKind,
    pub request_id: RequestId,
    /// Whole seconds for `Retry-After`; set by `rate_limited` and `quota_exceeded`.
    retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(kind: ErrorKind, request_id: RequestId) -> Self {
        Self {
            kind,
            request_id,
            retry_after: None,
        }
    }

    /// `429 quota_exceeded` with `Retry-After` in whole seconds (at least 1).
    pub fn quota_exceeded(retry_after_secs: u64, request_id: RequestId) -> Self {
        Self {
            retry_after: Some(retry_after_secs.max(1)),
            ..Self::new(ErrorKind::QuotaExceeded, request_id)
        }
    }

    /// `429 rate_limited` with `Retry-After` rounded up to whole seconds (at least 1).
    pub fn rate_limited(wait: std::time::Duration, request_id: RequestId) -> Self {
        // Whole microseconds first: float noise (sub-µs) in `wait` cannot add a
        // second, while any real remainder still rounds up.
        let secs = u64::try_from(wait.as_micros().div_ceil(1_000_000)).unwrap_or(u64::MAX);
        Self {
            retry_after: Some(secs.max(1)),
            ..Self::new(ErrorKind::RateLimited, request_id)
        }
    }
}

#[derive(Serialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    message: &'static str,
    action: &'static str,
    retryable: bool,
    request_id: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message, action, retryable) = self.kind.details();
        let mut response = (
            status,
            Json(ErrorEnvelope {
                error: ErrorBody {
                    code,
                    message,
                    action,
                    retryable,
                    request_id: self.request_id.0,
                },
            }),
        )
            .into_response();
        if let Some(secs) = self.retry_after {
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, secs.into());
        }
        response
    }
}
