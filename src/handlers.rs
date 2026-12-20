use axum::extract::{OriginalUri, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::app::AppState;
use crate::dto::MascoDuenioDTO;
use crate::error::{prefers_html, prefers_json_for_string, AppError};
use crate::extractors::{AppJson, AppPath};
use crate::models::{Duenio, Mascota};

const MSG_DUENIO_CREATED: &str = "La persona fue creada correctamente";
const MSG_DUENIO_DELETED: &str = "La persona fue eliminada correctamente";
const MSG_MASCOTA_CREATED: &str = "La mascota fue creada correctamente";
const MSG_MASCOTA_DELETED: &str = "La mascota fue borrada correctamente";
const MSG_MASCOTA_EDITED_CLEAN: &str = "La mascota fue editada correctamente";

/// GET /duenio/traer
pub async fn get_duenios(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
) -> Result<Json<Vec<Duenio>>, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    let list = state.service.list_duenios(path, html).await?;
    Ok(Json(list))
}

/// POST /duenio/crear
pub async fn create_duenio(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
    AppJson(duenio): AppJson<Duenio>,
) -> Result<Response, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    state.service.create_duenio(duenio, path, html).await?;
    Ok(string_response(&headers, MSG_DUENIO_CREATED))
}

/// DELETE /duenio/borrar/{id}
pub async fn delete_duenio(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
    AppPath(id): AppPath<i64>,
) -> Result<Response, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    state.service.delete_duenio(id, path, html).await?;
    Ok(string_response(&headers, MSG_DUENIO_DELETED))
}

/// PUT /duenio/editar
pub async fn edit_duenio(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
    AppJson(duenio): AppJson<Duenio>,
) -> Result<Response, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    match state.service.edit_duenio(duenio, path, html).await? {
        Some(updated) => Ok(Json(updated).into_response()),
        // Spring MVC returns an empty 0-byte 200 OK with NO Content-Type header when a
        // @RestController method returns Java null (never JSON `null`).
        None => Ok(StatusCode::OK.into_response()),
    }
}

/// GET /mascotas/traer
pub async fn get_mascotas(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
) -> Result<Json<Vec<Mascota>>, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    let list = state.service.list_mascotas(path, html).await?;
    Ok(Json(list))
}

/// POST /mascotas/crear
pub async fn create_mascota(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
    AppJson(mascota): AppJson<Mascota>,
) -> Result<Response, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    state.service.create_mascota(mascota, path, html).await?;
    Ok(string_response(&headers, MSG_MASCOTA_CREATED))
}

/// DELETE /mascotas/borrar/{id_mascota}
pub async fn delete_mascota(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
    AppPath(id_mascota): AppPath<i64>,
) -> Result<Response, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    state
        .service
        .delete_mascota(id_mascota, path, html)
        .await?;
    Ok(string_response(&headers, MSG_MASCOTA_DELETED))
}

/// PUT /mascotas/editar
pub async fn edit_mascota(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
    AppJson(mascota): AppJson<Mascota>,
) -> Result<Response, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    state.service.edit_mascota(mascota, path, html).await?;
    let msg = if state.service.strict_parity() {
        // Legacy bug preserved in Phase 1 strict parity (MascotaController.java:43).
        MSG_MASCOTA_DELETED
    } else {
        MSG_MASCOTA_EDITED_CLEAN
    };
    Ok(string_response(&headers, msg))
}

/// GET /mascotas/traer-caniches
pub async fn get_caniches(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
) -> Result<Json<Vec<Mascota>>, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    let list = state.service.get_caniches(path, html).await?;
    Ok(Json(list))
}

/// GET /mascotas/traer-duenios
pub async fn get_masco_duenios(
    State(state): State<AppState>,
    original_uri: OriginalUri,
    headers: HeaderMap,
) -> Result<Json<Vec<MascoDuenioDTO>>, AppError> {
    let html = prefers_html(&headers);
    let path = original_uri.0.path();
    let list = state.service.get_masco_duenios(path, html).await?;
    Ok(Json(list))
}

/// Fallback handler for unknown routes (`404 Not Found` with Spring Boot error JSON/HTML).
pub async fn not_found_handler(original_uri: OriginalUri, headers: HeaderMap) -> Response {
    let path = original_uri.0.path().to_string();
    let html = prefers_html(&headers);
    AppError::not_found(path, html).into_response()
}

/// Return a `String` response matching Spring MVC content negotiation:
/// - Default (`*/*`, `text/plain`, omitted): `text/plain;charset=UTF-8` raw string.
/// - Explicit `Accept: application/json` (without `text/plain` or `*/*`): JSON string.
fn string_response(headers: &HeaderMap, message: &str) -> Response {
    if prefers_json_for_string(headers) {
        let json = serde_json::to_vec(message).unwrap_or_else(|_| format!("\"{message}\"").into_bytes());
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            json,
        )
            .into_response()
    } else {
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain;charset=UTF-8")],
            message.to_string(),
        )
            .into_response()
    }
}
