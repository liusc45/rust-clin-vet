# rust-clin-vet

Rust (Axum 0.8 + SQLx 0.8 MySQL runtime queries) migration of `clinica_veterinaria` (Spring Boot 3.2.4 / Hibernate 6.4.4.Final / MySQL 8.0.33).

Phase 1 reproduces the Java HTTP contract strictly (default `STRICT_PARITY=true`). Phase 2 clean behavior sits behind `STRICT_PARITY=false` without changing routes or JSON shapes.

## Project layout

- `src/config.rs` — env-only config (`DATABASE_URL` or `DB_HOST`/`DB_PORT`/`DB_USER`/`DB_PASSWORD`/`DB_NAME`, `PORT`, `STRICT_PARITY`, `DB_MAX_CONNECTIONS`); passwords redacted in `Debug`.
- `src/db.rs` — SQLx MySQL pool (UTC `time_zone = '+00:00'`) and `*_seq` table detection.
- `src/models.rs` — `Duenio` and `Mascota` with exact Jackson field names (`Option::None` serialized as `null`, unknown fields ignored).
- `src/dto.rs` — `MascoDuenioDTO`.
- `src/repositories/` — `ClinicRepository` trait, `MysqlRepository` (runtime `sqlx::query` only, no macros or `.sqlx/` cache), `PooledSequenceAllocator` (Hibernate 6 block-50 protocol + `AUTO_INCREMENT` fallback), and `InMemoryRepository` for DB-free tests.
- `src/services.rs` — CRUD logic, pure `filter_caniches`, pure `build_masco_duenios`, and strict vs clean behavior.
- `src/extractors.rs` — `AppJson<T>` (415/400 instead of Axum 422) and `AppPath<T>` (400).
- `src/error.rs` — Spring Boot default error JSON (`timestamp`, `status`, `error`, `path`) and Whitelabel HTML when `Accept: text/html`.
- `src/handlers.rs` — all 10 endpoints + `Accept: application/json` negotiation for `String` responses + 404 fallback.
- `src/app.rs` — router builder and `405 Method Not Allowed` middleware preserving Axum's `Allow` header.
- `src/main.rs` — startup, tracing, and graceful shutdown.
- `db/schema.sql` — inferred Hibernate 6 schema (compare with `SHOW CREATE TABLE` from Java in Phase 0).
- `Dockerfile` — multi-stage build (`rust:1.85-slim` -> non-root `debian:bookworm-slim`).
- `docker-compose.yml` — side-by-side Java (`:8080`) and Rust (`:8081`) with separate MySQL 8.0.33 databases.
- `parity_benchmark.sh` — A/B contract comparison plus optional Docker/load benchmarks.

## Configuration

For normal operation, supply `DATABASE_URL` or the individual database settings below. For Compose, see the VPS instructions at the end.

| Variable | Default | Description |
| --- | --- | --- |
| `DATABASE_URL` | — | Full MySQL DSN (`mysql://...`). Takes precedence over `DB_*` variables. |
| `DB_HOST`, `DB_PORT`, `DB_USER`, `DB_PASSWORD`, `DB_NAME` | `DB_PORT=3306` | Component fallback used when `DATABASE_URL` is unset. |
| `DEMO_MODE` | `false` | Seed in-memory data and bind to loopback. The `--demo` flag also enables this mode. |
| `PORT` | `8080` | HTTP bind port. |
| `HOST` | `127.0.0.1` in demo mode, `0.0.0.0` otherwise | Bind IP address. Set `HOST=::` on platforms whose probes use IPv6 (e.g. Laravel Cloud). |
| `STRICT_PARITY` | `true` | `true` = Phase 1 Java parity; `false` = Phase 2 clean mode. |
| `DB_MAX_CONNECTIONS` | `10` | SQLx pool cap (matches HikariCP default). |

## Endpoints

1. `GET /duenio/traer`
2. `POST /duenio/crear`
3. `DELETE /duenio/borrar/{id}`
4. `PUT /duenio/editar`
5. `GET /mascotas/traer`
6. `POST /mascotas/crear`
7. `DELETE /mascotas/borrar/{id_mascota}`
8. `PUT /mascotas/editar`
9. `GET /mascotas/traer-caniches`
10. `GET /mascotas/traer-duenios`

## `STRICT_PARITY=true` vs `STRICT_PARITY=false`

| Behavior | `true` (Phase 1 default) | `false` (Phase 2 clean) |
| --- | --- | --- |
| `PUT /mascotas/editar` body | `"La mascota fue borrada correctamente"` | `"La mascota fue editada correctamente"` |
| `DELETE` missing ID | `200 OK` silent no-op (Spring Data JPA 3.2.4) | `404 Not Found` |
| `PUT` missing/null ID | `duenio`: ghost-insert + empty 0-byte `200 OK` (no `Content-Type`); `mascota`: ghost-insert + `200` | `404 Not Found` |
| FK (1451/1452) / UNIQUE (1062) | `500 Internal Server Error` | `409 Conflict` |
| Transient nested `duenio` (`id_duenio: null`) | `500 Internal Server Error` | `400 Bad Request` |
| `GET /mascotas/traer-caniches` nulls | `500` NPE if `especie` is null, or `especie` matches `"perro"` and `raza` is null | Null-safe filter |
| `GET /mascotas/traer-duenios` null `duenio` | `500` NPE | Null-safe DTO (`nombre_duenio`/`apellido_duenio`: `null`) |

## Hibernate 6 pooled sequence allocator

When `duenio_seq` / `mascota_seq` exist, `PooledSequenceAllocator` mirrors Hibernate 6's `PooledOptimizer` (`allocationSize = 50`) inside its own transaction (`SELECT next_val ... LIMIT 1 FOR UPDATE`, then `UPDATE ... SET next_val = ? WHERE next_val = ?`):

- `next_val = 1` (fresh table) -> updates DB to `51`, grants `[1, 1]`.
- `next_val = 51` -> updates DB to `101`, grants `[2, 51]`.
- `next_val = N` -> updates DB to `N + 50`, grants `[max(1, N - 49), N]`.

`next_val` is never incremented by 1, so rolling back to Java will not produce duplicate or negative IDs. If `*_seq` tables are absent, `MysqlRepository` falls back to `LAST_INSERT_ID()` for `AUTO_INCREMENT` schemas.

## Verification

Tests run without MySQL using `tower::ServiceExt::oneshot` and `InMemoryRepository`:

```bash
cargo check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Note: `db/schema.sql` is inferred from the Java entities and Hibernate 6 defaults. During A/B comparison, each service owns its own MySQL 8.0.33 database (`mysql_java` and `mysql_rust`); Rust never runs DDL.

## Demo Antes vs Despues

Run from this directory with Bash 5+, Cargo, curl, Python 3, ps and diff.

```bash
./demo.sh
KEEP_RUNNING=1 PORT=8090 ./demo.sh
```

Cargo builds the release binary if needed. The script starts it on 127.0.0.1, preferring port 8081 or the supplied `PORT`. It picks a free port if that one is busy. It stops the process on exit unless you set `KEEP_RUNNING=1`, which prints the PID and stop command.

For a standalone server use `cargo run --release -- --demo` or `DEMO_MODE=true cargo run --release` (default port 8080). Each start creates three synthetic owners and three linked pets in memory. Writes disappear at shutdown. `STRICT_PARITY` still defaults to true. Without either demo switch the server requires MySQL.

The script prints HTTP status, Content-Type and JSON for these requests.

- `GET /mascotas/traer` returns the three pets with their owners.
- `GET /mascotas/traer-duenios` returns the three flattened pet and owner records.
- `GET /mascotas/traer-caniches` returns Firulais, the Perro/Caniche.

Cold start runs from process launch to the first observed 200 on `GET /duenio/traer`, including polling overhead. RSS is sampled immediately afterwards. The sequential sample uses the same route with oha, wrk, hey or 200 curl transfers. The curl fallback reports per-transfer latency and throughput over the full curl run.

Use `JAVA_URL=http://127.0.0.1:8080 ./demo.sh` with a synthetic Java fixture matching the demo. The script displays both responses, ignores object key order, preserves array order and exits with status 1 on differences. A different dataset or generated IDs will also produce differences. Only HTTP measurements are available for Java through this URL. Rust still uses memory in this run.

### VPS comparison with MySQL

On an isolated test VPS with Docker Compose, check out the Java build context at `../clin_vet/clinica_veterinaria`. Supply the Compose variables listed in `.env.example` through the shell with disposable test credentials. Restrict access to ports 8080 and 8081. Start with fresh synthetic databases and wait for both APIs to respond.

```bash
docker compose -f docker-compose.yml up --build -d
docker compose ps
curl -fsS http://127.0.0.1:8080/duenio/traer
curl -fsS http://127.0.0.1:8081/duenio/traer
JAVA_CONTAINER=$(docker compose ps -q app_java) \
RUST_CONTAINER=$(docker compose ps -q app_rust) \
./parity_benchmark.sh
docker compose down
```

The benchmark writes test records to Java (8080) and Rust (8081), each backed by its own MySQL instance. With container IDs it also collects Docker stats and image sizes and restarts both applications to measure startup. Install oha, wrk or hey on the host for the load phase.
