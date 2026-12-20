# syntax=docker/dockerfile:1

# --- Stage 1: Build & cache dependencies ---
FROM rust:1.85-slim-bookworm AS builder
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && echo 'fn main() {}' > src/main.rs \
    && echo '' > src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src

# --- Stage 2: Build application binary ---
COPY src ./src
RUN touch src/main.rs src/lib.rs \
    && cargo build --release --locked

# --- Stage 3: Minimal distroless runtime (~22 MB, non-root, multi-arch) ---
FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
COPY --from=builder /app/target/release/rust-clin-vet /usr/local/bin/rust-clin-vet

USER nonroot:nonroot
ENV PORT=8080 \
    STRICT_PARITY=true

EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/rust-clin-vet"]
