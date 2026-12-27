# Multi-stage Dockerfile for the Garda Inflasi mobile API (Rust, no admin routes, no migrations)
# App port: :8080 (APP_ADDR) | Internal ops port: :9090 (OPS_ADDR)

FROM rust:bookworm AS builder
WORKDIR /app

COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY xtask ./xtask
COPY apps/api ./apps/api
COPY apps/api-mobile ./apps/api-mobile
COPY apps/crawler ./apps/crawler
COPY apps/worker ./apps/worker
COPY apps/ml ./apps/ml
COPY crates ./crates

# query! memakai crates/*/.sqlx; saat build tidak ada basis data.
ENV SQLX_OFFLINE=true

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release -p api-mobile && cp /app/target/release/api-mobile /usr/local/bin/api-mobile

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home api

COPY --from=builder /usr/local/bin/api-mobile /usr/local/bin/api-mobile
USER api

ENV APP_ADDR="0.0.0.0:8080" \
    OPS_ADDR="0.0.0.0:9090"

EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s --start-period=5s --retries=3 \
  CMD ["/usr/local/bin/api-mobile", "healthcheck"]

ENTRYPOINT ["/usr/local/bin/api-mobile"]
CMD ["serve"]
