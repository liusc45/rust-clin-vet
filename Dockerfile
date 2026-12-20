# syntax=docker/dockerfile:1

FROM rust:1.85-slim AS builder
WORKDIR /app

COPY Cargo.toml Cargo.lock* ./
COPY src ./src
RUN cargo build --release --locked 2>/dev/null || cargo build --release

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin appuser

WORKDIR /app
COPY --from=builder /app/target/release/rust-clin-vet /usr/local/bin/rust-clin-vet

USER 10001:10001
ENV PORT=8080 \
    STRICT_PARITY=true

EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/rust-clin-vet"]
