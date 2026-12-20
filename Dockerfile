# syntax=docker/dockerfile:1

# --- Stage 1: Build & cache dependencies (musl) ---
FROM rust:1.85-alpine3.21 AS builder
WORKDIR /app

RUN apk add --no-cache musl-dev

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

# --- Stage 3: Minimal Alpine runtime (~10-12 MB, non-root, multi-arch) ---
FROM alpine:3.21 AS runtime
RUN apk add --no-cache ca-certificates \
    && addgroup -S -g 10001 appgroup \
    && adduser -S -u 10001 -G appgroup -H -s /sbin/nologin appuser

COPY --from=builder /app/target/release/rust-clin-vet /usr/local/bin/rust-clin-vet

USER 10001:10001
ENV PORT=8080 \
    STRICT_PARITY=true

EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/rust-clin-vet"]
