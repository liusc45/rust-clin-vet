use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use serde::Serialize;
use thiserror::Error;

/// Persistence-layer errors translated according to `STRICT_PARITY` at the service/handler layer.
#[derive(Debug, Error)]
pub enum RepoError {
    #[error("referenced owner is transient (id_duenio is null)")]
    TransientOwner,
    #[error("foreign key constraint violation: {0}")]
    FkViolation(String),
    #[error("unique constraint violation: {0}")]
    UniqueViolation(String),
    #[error("record not found")]
    NotFound,
    #[error("database error: {0}")]
    Database(String),
}

/// Spring Boot default error JSON body (`{"timestamp","status","error","path"}`).
#[derive(Debug, Clone, Serialize)]
pub struct SpringErrorBody {
    pub timestamp: String,
    pub status: u16,
    pub error: &'static str,
    pub path: String,
}

impl SpringErrorBody {
    pub fn new(status: StatusCode, path: impl Into<String>) -> Self {
        Self {
            timestamp: Utc::now().format("%Y-%m-%dT%H:%M:%S%.3f+00:00").to_string(),
            status: status.as_u16(),
            error: status.canonical_reason().unwrap_or("Error"),
            path: path.into(),
        }
    }
}

/// Application error carrying HTTP status, request path, and content negotiation preference.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("bad request: {detail}")]
    BadRequest {
        path: String,
        detail: String,
        html: bool,
    },
    #[error("not found")]
    NotFound { path: String, html: bool },
    #[error("method not allowed")]
    MethodNotAllowed { path: String, html: bool },
    #[error("conflict: {detail}")]
    Conflict {
        path: String,
        detail: String,
        html: bool,
    },
    #[error("unsupported media type: {detail}")]
    UnsupportedMediaType {
        path: String,
        detail: String,
        html: bool,
    },
    #[error("internal server error: {detail}")]
    Internal {
        path: String,
        detail: String,
        html: bool,
    },
}

impl AppError {
    pub fn bad_request(path: impl Into<String>, detail: impl Into<String>, html: bool) -> Self {
        Self::BadRequest {
            path: path.into(),
            detail: detail.into(),
            html,
        }
    }

    pub fn not_found(path: impl Into<String>, html: bool) -> Self {
        Self::NotFound {
            path: path.into(),
            html,
        }
    }

    pub fn method_not_allowed(path: impl Into<String>, html: bool) -> Self {
        Self::MethodNotAllowed {
            path: path.into(),
            html,
        }
    }

    pub fn conflict(path: impl Into<String>, detail: impl Into<String>, html: bool) -> Self {
        Self::Conflict {
            path: path.into(),
            detail: detail.into(),
            html,
        }
    }

    pub fn unsupported_media_type(
        path: impl Into<String>,
        detail: impl Into<String>,
        html: bool,
    ) -> Self {
        Self::UnsupportedMediaType {
            path: path.into(),
            detail: detail.into(),
            html,
        }
    }

    pub fn internal(path: impl Into<String>, detail: impl Into<String>, html: bool) -> Self {
        Self::Internal {
            path: path.into(),
            detail: detail.into(),
            html,
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest { .. } => StatusCode::BAD_REQUEST,
            Self::NotFound { .. } => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed { .. } => StatusCode::METHOD_NOT_ALLOWED,
            Self::Conflict { .. } => StatusCode::CONFLICT,
            Self::UnsupportedMediaType { .. } => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::Internal { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn from_repo(err: RepoError, path: impl Into<String>, strict_parity: bool, html: bool) -> Self {
        let path = path.into();
        match err {
            RepoError::TransientOwner => {
                if strict_parity {
                    Self::internal(path, err.to_string(), html)
                } else {
                    Self::bad_request(path, err.to_string(), html)
                }
            }
            RepoError::FkViolation(detail) | RepoError::UniqueViolation(detail) => {
                if strict_parity {
                    Self::internal(path, detail, html)
                } else {
                    Self::conflict(path, detail, html)
                }
            }
            RepoError::NotFound => Self::not_found(path, html),
            RepoError::Database(detail) => Self::internal(path, detail, html),
        }
    }

    pub fn with_request_context(self, path: String, html: bool) -> Self {
        match self {
            Self::BadRequest { detail, .. } => Self::BadRequest { path, detail, html },
            Self::NotFound { .. } => Self::NotFound { path, html },
            Self::MethodNotAllowed { .. } => Self::MethodNotAllowed { path, html },
            Self::Conflict { detail, .. } => Self::Conflict { path, detail, html },
            Self::UnsupportedMediaType { detail, .. } => {
                Self::UnsupportedMediaType { path, detail, html }
            }
            Self::Internal { detail, .. } => Self::Internal { path, detail, html },
        }
    }

    pub fn to_error_response(&self) -> Response {
        let status = self.status();
        let (path, html) = match self {
            Self::BadRequest { path, html, .. }
            | Self::NotFound { path, html }
            | Self::MethodNotAllowed { path, html }
            | Self::Conflict { path, html, .. }
            | Self::UnsupportedMediaType { path, html, .. }
            | Self::Internal { path, html, .. } => (path.as_str(), *html),
        };
        if status == StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!(path = %path, error = %self, "request failed with 500");
        } else {
            tracing::debug!(path = %path, status = %status.as_u16(), error = %self, "request failed");
        }
        build_error_response(status, path, html)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        self.to_error_response()
    }
}

/// Build a Spring Boot default error response (JSON or Whitelabel HTML when `Accept: text/html`).
pub fn build_error_response(status: StatusCode, path: &str, html: bool) -> Response {
    let body = SpringErrorBody::new(status, path);
    if html {
        let page = format!(
            "<html><body><h1>Whitelabel Error Page</h1>\
             <p>This application has no explicit mapping for /error, so you are seeing this as a fallback.</p>\
             <div id='created'>{}</div>\
             <div>There was an unexpected error (type={}, status={}).</div>\
             </body></html>",
            escape_html(&body.timestamp),
            escape_html(body.error),
            body.status
        );
        (
            status,
            [(header::CONTENT_TYPE, "text/html;charset=UTF-8")],
            page,
        )
            .into_response()
    } else {
        let json = serde_json::to_vec(&body).unwrap_or_else(|_| {
            b"{\"timestamp\":\"\",\"status\":500,\"error\":\"Internal Server Error\",\"path\":\"\"}"
                .to_vec()
        });
        (
            status,
            [(header::CONTENT_TYPE, "application/json")],
            json,
        )
            .into_response()
    }
}

/// Detect whether the client explicitly prefers `text/html` over `application/json`.
pub fn prefers_html(headers: &HeaderMap) -> bool {
    let Some(accept) = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let lower = accept.to_ascii_lowercase();
    lower.contains("text/html") && !lower.contains("application/json")
}

/// Detect whether the client explicitly asks for `application/json` (excluding `text/plain` and `*/*`).
pub fn prefers_json_for_string(headers: &HeaderMap) -> bool {
    let Some(accept) = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let lower = accept.to_ascii_lowercase();
    lower.contains("application/json")
        && !lower.contains("text/plain")
        && !lower.contains("*/*")
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}
