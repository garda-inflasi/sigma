# Multi-stage Dockerfile for Garda Inflasi Crawler (100% Rust)
# Control plane: :8091 (internal) | Internal ops port: :9094 (/healthz, /readyz, /metrics)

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
    cargo build --release -p crawler && cp /app/target/release/crawler /usr/local/bin/crawler

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home crawler

COPY --from=builder /usr/local/bin/crawler /usr/local/bin/crawler
USER crawler

# glibc keeps one heap per thread and rarely returns freed memory: one large sync plus the BPS tables
# grew past the 192 MB limit and the container was killed mid-crawl.
ENV CRAWLER_CONTROL_ADDR="0.0.0.0:8091" \
    CRAWLER_OPS_ADDR="0.0.0.0:9094" \
    MALLOC_ARENA_MAX="1" \
    MALLOC_MMAP_THRESHOLD_="131072" \
    MALLOC_TRIM_THRESHOLD_="131072"

EXPOSE 8091
HEALTHCHECK --interval=15s --timeout=3s --start-period=10s --retries=3 \
  CMD ["/usr/local/bin/crawler", "healthcheck"]

ENTRYPOINT ["/usr/local/bin/crawler"]
CMD ["serve"]
