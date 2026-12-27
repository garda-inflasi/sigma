# Multi-stage Dockerfile for Garda Inflasi Worker (Rust)
# Internal ops port: :9092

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
    cargo build --release -p worker && cp /app/target/release/worker /usr/local/bin/worker

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home worker

COPY --from=builder /usr/local/bin/worker /usr/local/bin/worker
USER worker

EXPOSE 9092
HEALTHCHECK --interval=15s --timeout=3s --start-period=10s --retries=3 \
  CMD ["/usr/local/bin/worker", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/worker"]
CMD ["serve"]
