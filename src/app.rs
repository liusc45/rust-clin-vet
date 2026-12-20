use std::sync::Arc;

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get, post, put};
use axum::Router;

use crate::error::{build_error_response, prefers_html};
use crate::handlers;
use crate::repositories::ClinicRepository;
use crate::services::ClinicService;

/// Shared application state cloned per request (cheap `Arc` handle).
#[derive(Clone)]
pub struct AppState {
    pub service: ClinicService,
}

impl AppState {
    pub fn new(repo: Arc<dyn ClinicRepository>, strict_parity: bool) -> Self {
        Self {
            service: ClinicService::new(repo, strict_parity),
        }
    }
}

/// Build the Axum router used by both `main` and database-free integration tests.
pub fn build_router(repo: Arc<dyn ClinicRepository>, strict_parity: bool) -> Router {
    let state = AppState::new(repo, strict_parity);

    Router::new()
        .route("/duenio/traer", get(handlers::get_duenios))
        .route("/duenio/crear", post(handlers::create_duenio))
        .route("/duenio/borrar/{id}", delete(handlers::delete_duenio))
        .route("/duenio/editar", put(handlers::edit_duenio))
        .route("/mascotas/traer", get(handlers::get_mascotas))
        .route("/mascotas/crear", post(handlers::create_mascota))
        .route(
            "/mascotas/borrar/{id_mascota}",
            delete(handlers::delete_mascota),
        )
        .route("/mascotas/editar", put(handlers::edit_mascota))
        .route("/mascotas/traer-caniches", get(handlers::get_caniches))
        .route(
            "/mascotas/traer-duenios",
            get(handlers::get_masco_duenios),
        )
        .fallback(handlers::not_found_handler)
        .layer(middleware::from_fn(format_method_not_allowed))
        .with_state(state)
}

/// Preserve Axum's generated `Allow` header on `405 Method Not Allowed` responses while
/// replacing the plain-text rejection body with Spring Boot's error JSON (or Whitelabel HTML).
async fn format_method_not_allowed(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let html = prefers_html(req.headers());
    let resp = next.run(req).await;

    if resp.status() == StatusCode::METHOD_NOT_ALLOWED {
        let allow = resp.headers().get(header::ALLOW).cloned();
        let mut formatted = build_error_response(StatusCode::METHOD_NOT_ALLOWED, &path, html);
        if let Some(allow_val) = allow {
            formatted.headers_mut().insert(header::ALLOW, allow_val);
        }
        return formatted;
    }

    resp
}
