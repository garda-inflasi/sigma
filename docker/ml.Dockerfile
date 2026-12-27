# Multi-stage Dockerfile for Garda Inflasi ML (Rust)
# Modes:
#   - inference (default): stateless HTTP :8000 + ops :9093
#   - control: internal control plane :8092 + ops :9093
#   - worker: scheduled cycle worker + ops :9093

FROM rust:bookworm AS builder
WORKDIR /app

ARG CARGO_FEATURES=""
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
    if [ -n "$CARGO_FEATURES" ]; then \
      cargo build --release -p ml --features "$CARGO_FEATURES"; \
    else \
      cargo build --release -p ml; \
    fi && cp /app/target/release/ml /usr/local/bin/ml

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home ml

COPY --from=builder /usr/local/bin/ml /usr/local/bin/ml
USER ml

ENV ML_INFERENCE_ADDR="0.0.0.0:8000" \
    ML_CONTROL_ADDR="0.0.0.0:8092" \
    ML_OPS_ADDR="0.0.0.0:9093"

EXPOSE 8000 8092
HEALTHCHECK --interval=15s --timeout=3s --start-period=5s --retries=3 \
  CMD ["/usr/local/bin/ml", "healthcheck"]

ENTRYPOINT ["/usr/local/bin/ml"]
CMD ["inference"]
