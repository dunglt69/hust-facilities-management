use axum::Json;
use axum::http::header::RETRY_AFTER;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bk_domain::policy::PolicyError;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Serialize)]
pub struct ApiErrorEnvelope {
    pub error: ApiErrorDetail,
}

#[derive(Debug, Serialize)]
pub struct ApiErrorDetail {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pg_sqlstate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

#[derive(Debug)]
struct ApiErrorInner {
    status: StatusCode,
    code: String,
    message: String,
    pg_sqlstate: Option<String>,
    details: Option<Value>,
    retry_after_secs: Option<u64>,
}

/// Boxed API error keeping `Result<T, ApiError>` compact (8-byte pointer).
#[derive(Debug)]
pub struct ApiError(Box<ApiErrorInner>);

impl ApiError {
    #[must_use]
    pub fn new(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self(Box::new(ApiErrorInner {
            status,
            code: code.into(),
            message: message.into(),
            pg_sqlstate: None,
            details: None,
            retry_after_secs: None,
        }))
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.0.message
    }

    #[must_use]
    pub fn with_sqlstate(mut self, sqlstate: impl Into<String>) -> Self {
        self.0.pg_sqlstate = Some(sqlstate.into());
        self
    }

    #[must_use]
    pub fn with_details(mut self, details: Value) -> Self {
        self.0.details = Some(details);
        self
    }

    #[must_use]
    pub fn bad_request(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    #[must_use]
    pub fn unauthorized(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, code, message)
    }

    #[must_use]
    pub fn forbidden(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, message)
    }

    #[must_use]
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    #[must_use]
    pub fn conflict(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    #[must_use]
    pub fn unprocessable(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
    }

    #[must_use]
    pub fn rate_limited(message: impl Into<String>, retry_after_secs: u64) -> Self {
        let mut err = Self::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message);
        err.0.retry_after_secs = Some(retry_after_secs.max(1));
        err
    }

    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", message)
    }

    /// Maps PostgreSQL `sqlx::Error` into exact OUFM HTTP error responses,
    /// translating GiST `23P01` (`room_conflict`) and HUST governance/SoD `23514`
    /// (`governance_violation` / `sod_violation`) cleanly.
    #[must_use]
    pub fn from_sqlx(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => Self::not_found("Không tìm thấy bản ghi yêu cầu"),
            sqlx::Error::Database(db_err) => {
                let sqlstate = db_err.code().map(|c| c.to_string());
                let raw_msg = db_err.message().to_owned();
                let constraint = db_err.constraint().map(str::to_owned);

                match sqlstate.as_deref() {
                    Some("23P01") => Self::conflict(
                        "room_conflict",
                        "Phòng đã có lịch sử dụng trùng khung giờ này (PostgreSQL GiST exclusion 23P01).",
                    )
                    .with_sqlstate("23P01")
                    .with_details(json!({
                        "constraint": constraint.unwrap_or_else(|| "no_overlapping_active_room_allocations".to_owned())
                    })),
                    Some("23514") => {
                        let lower = raw_msg.to_ascii_lowercase();
                        if lower.contains("sod violation")
                            || lower.contains("br_sod_")
                            || lower.contains("lex_reviewer_not_self")
                            || lower.contains("lex_sponsor_not_self")
                        {
                            Self::unprocessable(
                                "sod_violation",
                                format!("Vi phạm phân tách nhiệm vụ (SoD): {raw_msg}"),
                            )
                            .with_sqlstate("23514")
                        } else if lower.contains("tqb_member_count") {
                            Self::unprocessable(
                                "invalid_group_size",
                                "Phòng học nhóm Thư viện Tạ Quang Bửu yêu cầu từ 3 đến 8 MSSV thành viên hợp lệ.",
                            )
                            .with_sqlstate("23514")
                        } else if lower.contains("br_approved_requires_endorsement") {
                            Self::unprocessable(
                                "endorsement_required",
                                "Yêu cầu sự kiện CLB bắt buộc có xác nhận của Đoàn Thanh niên / Ban CTSV trước khi duyệt phòng.",
                            )
                            .with_sqlstate("23514")
                        } else {
                            Self::unprocessable(
                                "governance_violation",
                                format!("Vi phạm quy tắc quản trị HUST: {raw_msg}"),
                            )
                            .with_sqlstate("23514")
                        }
                    }
                    Some("23505") => Self::conflict(
                        "duplicate_assignment",
                        "Bản ghi đã tồn tại hoặc trùng mã định danh duy nhất.",
                    )
                    .with_sqlstate("23505")
                    .with_details(json!({ "constraint": constraint })),
                    Some("23503") => Self::bad_request(
                        "validation_failed",
                        "Tham chiếu dữ liệu không tồn tại (khóa ngoại không hợp lệ).",
                    )
                    .with_sqlstate("23503"),
                    Some("42501") => Self::forbidden(
                        "forbidden",
                        "Không có quyền thực hiện thao tác này theo chính sách bảo mật PostgreSQL RLS.",
                    )
                    .with_sqlstate("42501"),
                    _ => {
                        tracing::error!(sqlstate = ?sqlstate, error = %raw_msg, "Unhandled PostgreSQL error");
                        Self::internal("Lỗi cơ sở dữ liệu nội bộ")
                    }
                }
            }
            other => {
                tracing::error!(error = %other, "Database transport/query error");
                Self::internal("Lỗi kết nối cơ sở dữ liệu")
            }
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        Self::from_sqlx(err)
    }
}

impl From<PolicyError> for ApiError {
    fn from(err: PolicyError) -> Self {
        match err {
            PolicyError::BuildingManagerDisallowedOnTier
            | PolicyError::LibraryManagerRequiresLibraryComplex => {
                Self::unprocessable("governance_violation", err.to_string())
            }
            PolicyError::SodSystemAdminConflict | PolicyError::SodSelfActionForbidden => {
                Self::forbidden("sod_violation", err.to_string())
            }
            PolicyError::EndorsementRequiredBeforeApproval => {
                Self::unprocessable("endorsement_required", err.to_string())
            }
            PolicyError::LabRoomNotBookable => {
                Self::unprocessable("lab_not_bookable", err.to_string())
            }
            PolicyError::Denied(msg) => Self::forbidden("forbidden", msg),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let inner = *self.0;
        let body = ApiErrorEnvelope {
            error: ApiErrorDetail {
                code: inner.code,
                message: inner.message,
                pg_sqlstate: inner.pg_sqlstate,
                details: inner.details,
            },
        };
        let mut resp = (inner.status, Json(body)).into_response();
        if let Some(secs) = inner.retry_after_secs
            && let Ok(val) = HeaderValue::from_str(&secs.to_string())
        {
            resp.headers_mut().insert(RETRY_AFTER, val);
        }
        resp
    }
}
