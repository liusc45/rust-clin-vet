use axum::body::Bytes;
use axum::extract::rejection::PathRejection;
use axum::extract::{FromRequest, FromRequestParts, OriginalUri, Path, Request};
use axum::http::header;
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use crate::error::{prefers_html, AppError};

/// Custom JSON extractor matching Spring Boot 3.2.4 `HttpMessageNotReadableException`
/// and `HttpMediaTypeNotSupportedException` semantics:
/// - missing or non-JSON `Content-Type` -> `415 Unsupported Media Type`
/// - empty body -> `400 Bad Request`
/// - malformed JSON syntax -> `400 Bad Request`
/// - JSON type mismatch -> `400 Bad Request` (NOT Axum's default `422`)
///
/// All errors render Spring Boot's default JSON body (or Whitelabel HTML for `Accept: text/html`).
pub struct AppJson<T>(pub T);

impl<S, T> FromRequest<S> for AppJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let path = request_path(req.extensions().get::<OriginalUri>(), req.uri());
        let html = prefers_html(req.headers());

        if !has_json_content_type(req.headers().get(header::CONTENT_TYPE)) {
            return Err(AppError::unsupported_media_type(
                path,
                "Content-Type must be application/json",
                html,
            ));
        }

        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|err| AppError::bad_request(path.clone(), err.to_string(), html))?;

        if bytes.is_empty() {
            return Err(AppError::bad_request(
                path,
                "Required request body is missing",
                html,
            ));
        }

        let value = serde_json::from_slice::<T>(&bytes)
            .map_err(|err| AppError::bad_request(path, err.to_string(), html))?;

        Ok(Self(value))
    }
}

/// Custom path extractor converting Axum `PathRejection` into Spring Boot `400 Bad Request` JSON.
pub struct AppPath<T>(pub T);

impl<S, T> FromRequestParts<S> for AppPath<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Path::<T>::from_request_parts(parts, state).await {
            Ok(Path(value)) => Ok(Self(value)),
            Err(rejection) => Err(path_rejection_to_error(parts, rejection)),
        }
    }
}

fn path_rejection_to_error(parts: &Parts, rejection: PathRejection) -> AppError {
    let path = request_path(parts.extensions.get::<OriginalUri>(), &parts.uri);
    let html = prefers_html(&parts.headers);
    AppError::bad_request(path, rejection.body_text(), html)
}

fn has_json_content_type(header_val: Option<&header::HeaderValue>) -> bool {
    let Some(raw) = header_val.and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let mime = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    mime == "application/json" || mime.ends_with("+json")
}

pub fn request_path(original_uri: Option<&OriginalUri>, fallback_uri: &axum::http::Uri) -> String {
    original_uri
        .map(|u| u.0.path())
        .unwrap_or_else(|| fallback_uri.path())
        .to_string()
}
