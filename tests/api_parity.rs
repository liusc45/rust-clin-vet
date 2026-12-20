use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use rust_clin_vet::app::build_router;
use rust_clin_vet::repositories::InMemoryRepository;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn send(
    app: &axum::Router,
    req: Request<Body>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

fn json_req(method: Method, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn assert_spring_error(bytes: &[u8], expected_status: u16, expected_path: &str) {
    let v: Value = serde_json::from_slice(bytes).expect("error body should be valid JSON");
    assert!(v.get("timestamp").and_then(Value::as_str).is_some());
    assert_eq!(
        v.get("status").and_then(Value::as_u64),
        Some(expected_status as u64)
    );
    assert!(v.get("error").and_then(Value::as_str).is_some());
    assert_eq!(v.get("path").and_then(Value::as_str), Some(expected_path));
}

#[tokio::test]
async fn duenio_crud_and_strict_parity_edge_cases() {
    let repo = Arc::new(InMemoryRepository::new());
    let app = build_router(repo.clone(), true);

    // 1. Empty list
    let (status, ct, body) = send(
        &app,
        Request::get("/duenio/traer").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(ct[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("application/json"));
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!([]));

    // 2. Create duenio (plain text default)
    let (status, headers, body) = send(
        &app,
        json_req(
            Method::POST,
            "/duenio/crear",
            json!({
                "dni": "12345678",
                "nombre": "Ana",
                "apellido": "Gomez",
                "celular": "555-0100"
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[header::CONTENT_TYPE].to_str().unwrap(),
        "text/plain;charset=UTF-8"
    );
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La persona fue creada correctamente"
    );
    assert_eq!(repo.duenio_seq_next_val().await, 51);

    // 2b. Create with Accept: application/json returns JSON string
    let req = Request::builder()
        .method(Method::POST)
        .uri("/duenio/crear")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .body(Body::from(json!({"nombre": "Bob"}).to_string()))
        .unwrap();
    let (status, headers, body) = send(&app, req).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("application/json"));
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!("La persona fue creada correctamente")
    );
    assert_eq!(repo.duenio_seq_next_val().await, 101);

    // 4a. PUT /duenio/editar with existing id overwrites fully (omitted -> null)
    let (status, _, body) = send(
        &app,
        json_req(
            Method::PUT,
            "/duenio/editar",
            json!({"id_duenio": 1, "nombre": "Ana Updated"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({
            "id_duenio": 1,
            "dni": null,
            "nombre": "Ana Updated",
            "apellido": null,
            "celular": null
        })
    );

    // 4b. PUT /duenio/editar with missing non-null id -> ghost-insert + EMPTY 0-byte 200, no Content-Type
    let (status, headers, body) = send(
        &app,
        json_req(
            Method::PUT,
            "/duenio/editar",
            json!({"id_duenio": 999, "nombre": "Ghost"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty(), "expected 0-byte body, got {:?}", body);
    assert!(
        !headers.contains_key(header::CONTENT_TYPE),
        "expected no Content-Type header on empty 200"
    );

    // Confirm ghost row was actually inserted with a NEW sequence id (3)
    let (_, _, list_body) = send(
        &app,
        Request::get("/duenio/traer").body(Body::empty()).unwrap(),
    )
    .await;
    let list: Vec<Value> = serde_json::from_slice(&list_body).unwrap();
    assert_eq!(list.len(), 3);
    assert!(list
        .iter()
        .any(|d| d["id_duenio"] == 3 && d["nombre"] == "Ghost"));

    // 4c. PUT /duenio/editar with null id -> inserts new row and returns it
    let (status, _, body) = send(
        &app,
        json_req(
            Method::PUT,
            "/duenio/editar",
            json!({"id_duenio": null, "nombre": "NullId"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let created: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(created["id_duenio"], 4);
    assert_eq!(created["nombre"], "NullId");

    // 3. DELETE missing id -> 200 silent no-op in Spring Data JPA 3.2.4
    let (status, _, body) = send(
        &app,
        Request::delete("/duenio/borrar/12345")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La persona fue eliminada correctamente"
    );

    // Delete existing unreferenced owner
    let (status, _, body) = send(
        &app,
        Request::delete("/duenio/borrar/4")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La persona fue eliminada correctamente"
    );
}

#[tokio::test]
async fn mascota_routes_constraints_ghost_insert_and_legacy_bugs() {
    let repo = Arc::new(InMemoryRepository::new());
    let app = build_router(repo.clone(), true);

    // Seed owner 1
    let (s, _, _) = send(
        &app,
        json_req(
            Method::POST,
            "/duenio/crear",
            json!({"nombre": "Carlos", "apellido": "Ruiz", "dni": "111"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Transient owner (id_duenio null) -> 500
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({"nombre": "X", "duenio": {"nombre": "NoId"}}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
    assert_spring_error(&body, 500, "/mascotas/crear");

    // Non-existent owner -> 500 (FK 1452)
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({"nombre": "X", "duenio": {"id_duenio": 999}}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
    assert_spring_error(&body, 500, "/mascotas/crear");

    // Create valid mascota referencing owner 1 with modified nested fields (must NOT update duenio!)
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({
                "nombre": "Firulais",
                "especie": "Perro",
                "raza": "Caniche",
                "color": "Blanco",
                "duenio": {"id_duenio": 1, "nombre": "SHOULD_NOT_OVERWRITE"}
            }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La mascota fue creada correctamente"
    );

    // Owner 1 must remain unchanged
    let (_, _, owners_body) = send(
        &app,
        Request::get("/duenio/traer").body(Body::empty()).unwrap(),
    )
    .await;
    let owners: Vec<Value> = serde_json::from_slice(&owners_body).unwrap();
    assert_eq!(owners[0]["nombre"], "Carlos");

    // Duplicate owner (UNIQUE 1062) -> 500
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({"nombre": "Second", "duenio": {"id_duenio": 1}}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
    assert_spring_error(&body, 500, "/mascotas/crear");

    // Deleting owner 1 while referenced -> 500 (FK 1451)
    let (s, _, body) = send(
        &app,
        Request::delete("/duenio/borrar/1")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
    assert_spring_error(&body, 500, "/duenio/borrar/1");

    // Ghost-insert on POST /mascotas/crear with unknown non-null id
    let (s, _, _) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({"id": 777, "nombre": "GhostPet", "especie": "Gato", "raza": null}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // Ghost-insert on PUT /mascotas/editar with unknown non-null id + LEGACY "borrada" message
    let (s, _, body) = send(
        &app,
        json_req(
            Method::PUT,
            "/mascotas/editar",
            json!({"id": 888, "nombre": "GhostEdit", "especie": "gato", "raza": null}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La mascota fue borrada correctamente"
    );

    // GET /mascotas/traer shows 3 pets (id 1, 2, 3)
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let pets: Vec<Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(pets.len(), 3);
    assert_eq!(pets[0]["id"], 1);
    assert_eq!(pets[1]["id"], 2);
    assert_eq!(pets[2]["id"], 3);

    // GET /mascotas/traer-caniches short-circuits gato with raza=null and returns Firulais
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer-caniches")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let caniches: Vec<Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(caniches.len(), 1);
    assert_eq!(caniches[0]["nombre"], "Firulais");

    // GET /mascotas/traer-duenios -> 500 NPE because pets 2 and 3 have duenio=null
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer-duenios")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR);
    assert_spring_error(&body, 500, "/mascotas/traer-duenios");

    // DELETE missing mascota -> 200 strict parity
    let (s, _, body) = send(
        &app,
        Request::delete("/mascotas/borrar/999")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La mascota fue borrada correctamente"
    );

    // Delete pets 2 and 3 -> traer-duenios succeeds
    send(
        &app,
        Request::delete("/mascotas/borrar/2")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    send(
        &app,
        Request::delete("/mascotas/borrar/3")
            .body(Body::empty())
            .unwrap(),
    )
    .await;

    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer-duenios")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!([{
            "nombre_mascota": "Firulais",
            "especie": "Perro",
            "raza": "Caniche",
            "nombre_duenio": "Carlos",
            "apellido_duenio": "Ruiz"
        }])
    );
}

#[tokio::test]
async fn clean_mode_fixes_messages_statuses_and_null_tolerance() {
    let repo = Arc::new(InMemoryRepository::new());
    let app = build_router(repo, false);

    // Missing IDs on DELETE/PUT -> 404
    let (s, _, body) = send(
        &app,
        Request::delete("/duenio/borrar/99")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_spring_error(&body, 404, "/duenio/borrar/99");

    let (s, _, body) = send(
        &app,
        Request::delete("/mascotas/borrar/99")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_spring_error(&body, 404, "/mascotas/borrar/99");

    let (s, _, body) = send(
        &app,
        json_req(Method::PUT, "/duenio/editar", json!({"id_duenio": 99})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_spring_error(&body, 404, "/duenio/editar");

    let (s, _, body) = send(
        &app,
        json_req(Method::PUT, "/mascotas/editar", json!({"id": 99})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_spring_error(&body, 404, "/mascotas/editar");

    // Seed owner 1 + pet 1 (with null fields) + pet 2 (caniche)
    send(
        &app,
        json_req(Method::POST, "/duenio/crear", json!({"nombre": "Marta"})),
    )
    .await;
    send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({"nombre": "NullPet", "duenio": {"id_duenio": 1}}),
        ),
    )
    .await;

    // FK conflict on delete owner -> 409
    let (s, _, body) = send(
        &app,
        Request::delete("/duenio/borrar/1")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_spring_error(&body, 409, "/duenio/borrar/1");

    // UNIQUE conflict on duplicate owner -> 409
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({"nombre": "Dup", "duenio": {"id_duenio": 1}}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_spring_error(&body, 409, "/mascotas/crear");

    // FK conflict on non-existent owner -> 409
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({"nombre": "NoOwner", "duenio": {"id_duenio": 555}}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_spring_error(&body, 409, "/mascotas/crear");

    // PUT /mascotas/editar returns clean message
    let (s, _, body) = send(
        &app,
        json_req(
            Method::PUT,
            "/mascotas/editar",
            json!({"id": 1, "nombre": "NullPet2", "especie": "Perro", "raza": "Caniche"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La mascota fue editada correctamente"
    );

    // Add a pet with all-null fields and null owner
    send(&app, json_req(Method::POST, "/mascotas/crear", json!({}))).await;

    // Caniches tolerates nulls
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer-caniches")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let caniches: Vec<Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(caniches.len(), 1);
    assert_eq!(caniches[0]["nombre"], "NullPet2");

    // traer-duenios tolerates null owner
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer-duenios")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let dtos: Vec<Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(dtos.len(), 2);
    assert_eq!(dtos[0]["nombre_duenio"], Value::Null);
    assert_eq!(dtos[1]["nombre_duenio"], Value::Null);
}

#[tokio::test]
async fn error_contract_400_404_405_allow_415_and_html_whitelabel() {
    let repo = Arc::new(InMemoryRepository::new());
    let app = build_router(repo, true);

    // Unknown route -> 404
    let (s, _, body) = send(
        &app,
        Request::get("/no-existe").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_spring_error(&body, 404, "/no-existe");

    // Trailing slash -> 404 (Boot 3 default)
    let (s, _, body) = send(
        &app,
        Request::get("/duenio/traer/").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_spring_error(&body, 404, "/duenio/traer/");

    // Wrong method -> 405 WITH Allow header
    let (s, headers, body) = send(
        &app,
        Request::get("/duenio/crear").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED);
    let allow = headers
        .get(header::ALLOW)
        .expect("405 must include Allow header")
        .to_str()
        .unwrap();
    assert!(allow.contains("POST"), "unexpected Allow header: {allow}");
    assert_spring_error(&body, 405, "/duenio/crear");

    // Malformed JSON -> 400
    let req = Request::builder()
        .method(Method::POST)
        .uri("/duenio/crear")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{invalid"))
        .unwrap();
    let (s, _, body) = send(&app, req).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_spring_error(&body, 400, "/duenio/crear");

    // Empty body -> 400
    let req = Request::builder()
        .method(Method::POST)
        .uri("/duenio/crear")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::empty())
        .unwrap();
    let (s, _, body) = send(&app, req).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_spring_error(&body, 400, "/duenio/crear");

    // JSON type mismatch -> 400 (NOT Axum 422!)
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/duenio/crear",
            json!({"id_duenio": "not-a-number"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_spring_error(&body, 400, "/duenio/crear");

    // Missing Content-Type -> 415
    let req = Request::builder()
        .method(Method::POST)
        .uri("/duenio/crear")
        .body(Body::from("{}"))
        .unwrap();
    let (s, _, body) = send(&app, req).await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_spring_error(&body, 415, "/duenio/crear");

    // Wrong Content-Type -> 415
    let req = Request::builder()
        .method(Method::POST)
        .uri("/duenio/crear")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("{}"))
        .unwrap();
    let (s, _, body) = send(&app, req).await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_spring_error(&body, 415, "/duenio/crear");

    // Non-numeric path id -> 400
    let (s, _, body) = send(
        &app,
        Request::delete("/duenio/borrar/abc")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_spring_error(&body, 400, "/duenio/borrar/abc");

    // Accept: text/html -> Whitelabel HTML error page
    let req = Request::builder()
        .method(Method::GET)
        .uri("/nope")
        .header(header::ACCEPT, "text/html")
        .body(Body::empty())
        .unwrap();
    let (s, headers, body) = send(&app, req).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(headers[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .contains("text/html"));
    assert!(std::str::from_utf8(&body)
        .unwrap()
        .contains("Whitelabel Error Page"));
}

#[tokio::test]
async fn all_ten_endpoints_reachable_with_expected_statuses() {
    let repo = Arc::new(InMemoryRepository::new());
    repo.seed_demo_data().await.unwrap();
    let app = build_router(repo, true);

    // 1. GET /duenio/traer
    let (s, _, body) = send(
        &app,
        Request::get("/duenio/traer").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!([
        {"id_duenio": 1, "dni": "30111222", "nombre": "Ana", "apellido": "Gomez", "celular": "555-0101"},
        {"id_duenio": 2, "dni": "31222333", "nombre": "Bruno", "apellido": "Diaz", "celular": "555-0102"},
        {"id_duenio": 3, "dni": "32333444", "nombre": "Carla", "apellido": "Ruiz", "celular": "555-0103"}
    ]));

    // 2. POST /duenio/crear -> owner 4 (next block-50 id after the seeded 1..=3)
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/duenio/crear",
            json!({"dni": "44444444", "nombre": "Diego", "apellido": "Luna", "celular": "555-0104"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La persona fue creada correctamente"
    );

    // 3. PUT /duenio/editar (existing id 4)
    let (s, _, body) = send(
        &app,
        json_req(
            Method::PUT,
            "/duenio/editar",
            json!({"id_duenio": 4, "nombre": "Diego", "apellido": "Luna", "celular": "555-0199"}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({
            "id_duenio": 4,
            "dni": null,
            "nombre": "Diego",
            "apellido": "Luna",
            "celular": "555-0199"
        })
    );

    // 4. GET /mascotas/traer
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let pets: Vec<Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(pets.len(), 3);

    // 5. POST /mascotas/crear -> pet 4 linked to owner 4 (UNIQUE id_duenio still free)
    let (s, _, body) = send(
        &app,
        json_req(
            Method::POST,
            "/mascotas/crear",
            json!({
                "nombre": "Pipo",
                "especie": "Perro",
                "raza": "Caniche",
                "color": "Negro",
                "duenio": {"id_duenio": 4}
            }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La mascota fue creada correctamente"
    );

    // 6. PUT /mascotas/editar (existing id 4; strict parity keeps the legacy message)
    let (s, _, body) = send(
        &app,
        json_req(
            Method::PUT,
            "/mascotas/editar",
            json!({
                "id": 4,
                "nombre": "Pipo",
                "especie": "Perro",
                "raza": "Caniche",
                "color": "Marron",
                "duenio": {"id_duenio": 4}
            }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La mascota fue borrada correctamente"
    );

    // 7. DELETE /mascotas/borrar/{id_mascota}
    let (s, _, body) = send(
        &app,
        Request::delete("/mascotas/borrar/4")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La mascota fue borrada correctamente"
    );

    // 8. DELETE /duenio/borrar/{id} (owner 4 is unreferenced again)
    let (s, _, body) = send(
        &app,
        Request::delete("/duenio/borrar/4")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        "La persona fue eliminada correctamente"
    );

    // 9. GET /mascotas/traer-caniches -> only Firulais
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer-caniches")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let caniches: Vec<Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(caniches.len(), 1);
    assert_eq!(caniches[0]["nombre"], "Firulais");

    // 10. GET /mascotas/traer-duenios -> 3 linked pairs
    let (s, _, body) = send(
        &app,
        Request::get("/mascotas/traer-duenios")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let pairs: Vec<Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(pairs.len(), 3);
    assert_eq!(pairs[0]["nombre_duenio"], "Ana");
}

#[tokio::test]
async fn demo_routes_return_linked_owners_and_only_the_caniche() {
    for strict in [true, false] {
        let repo = InMemoryRepository::new();
        assert_eq!(repo.seed_demo_data().await.unwrap(), (3, 3));
        let app = build_router(Arc::new(repo), strict);
        let get = async |path: &str| {
            let (status, headers, body) =
                send(&app, Request::get(path).body(Body::empty()).unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(headers[header::CONTENT_TYPE], "application/json");
            serde_json::from_slice::<Vec<Value>>(&body).unwrap()
        };
        let owners = get("/duenio/traer").await;
        let pets = get("/mascotas/traer").await;
        let pairs = get("/mascotas/traer-duenios").await;
        assert_eq!((owners.len(), pets.len(), pairs.len()), (3, 3, 3));
        for ((pet, owner), pair) in pets.iter().zip(owners).zip(pairs) {
            assert_eq!(pet["duenio"], owner);
            assert_eq!(pair["nombre_mascota"], pet["nombre"]);
            assert_eq!(pair["nombre_duenio"], owner["nombre"]);
        }
        assert_eq!(pets[0]["especie"], "Perro");
        assert_eq!(pets[0]["raza"], "Caniche");
        assert_eq!(get("/mascotas/traer-caniches").await, pets[..1]);
    }
}
