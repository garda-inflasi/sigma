# syntax=docker/dockerfile:1
# Use glibc-based Debian slim instead of Alpine/musl to avoid ARM64 `@next/swc-linux-arm64-musl` SIGBUS.
FROM node:22-bookworm-slim AS builder

WORKDIR /app

# Install pnpm (pin to v10 for lockfile compatibility)
RUN corepack enable && corepack prepare pnpm@10 --activate

# Set CI to avoid interactive prompts
ENV CI=true
# Store pnpm di cache mount BuildKit (bertahan antar build): lockfile yang berubah hanya mengunduh paket
# yang belum ada, dan unduhan yang putus di jaringan lambat diulang lebih sabar.
ENV npm_config_store_dir=/pnpm/store npm_config_fetch_retries=5 npm_config_fetch_retry_maxtimeout=120000

# Copy workspace configuration files (no root package.json — pnpm works without it)
COPY pnpm-workspace.yaml turbo.json ./
COPY pnpm-lock.yaml ./

# Unduh paket hanya dari lockfile. Layer ini tetap di cache selama pnpm-lock.yaml tidak
# berubah, sehingga perubahan kode tidak memicu unduh ulang seluruh paket npm.
RUN --mount=type=cache,id=garda-pnpm-store,target=/pnpm/store pnpm fetch --frozen-lockfile

# Copy all packages (needed for workspace dependencies)
COPY packages/ ./packages/

# Copy the web app
COPY apps/web/ ./apps/web/

# Public (browser-visible) configuration. These MUST be declared as ARG and
# promoted to ENV before `next build`, otherwise Next.js cannot inline them
# into the client bundle and the app silently falls back to mock mode.
ARG NEXT_PUBLIC_API_BASE_URL
ARG NEXT_PUBLIC_APP_URL
# Sumber data bawaan di browser: kosong = Prod (Real, data resmi + hasil ML); "staging" = data demo PostgreSQL.
ARG NEXT_PUBLIC_DEFAULT_DATA_ENV=
ENV NEXT_PUBLIC_API_BASE_URL=$NEXT_PUBLIC_API_BASE_URL
ENV NEXT_PUBLIC_APP_URL=$NEXT_PUBLIC_APP_URL
ENV NEXT_PUBLIC_DEFAULT_DATA_ENV=$NEXT_PUBLIC_DEFAULT_DATA_ENV

# Pasang dependensi dari store hasil `pnpm fetch` (tanpa jaringan)
RUN --mount=type=cache,id=garda-pnpm-store,target=/pnpm/store pnpm install --offline --frozen-lockfile

# Batasi heap V8 agar next build aman di VM ber-RAM 3.6 GiB
ARG NODE_OPTIONS="--max-old-space-size=2048"
ENV NODE_OPTIONS=$NODE_OPTIONS

# Build the web app (package name is garda-inflasi-web, not web)
RUN pnpm --filter garda-inflasi-web build

# ── Runtime stage ──────────────────────────────────────────────────────
FROM node:22-bookworm-slim

ENV TZ=UTC

# Create non-root user
RUN groupadd -r appgroup && useradd -r -g appgroup -u 10001 -s /usr/sbin/nologin appuser

WORKDIR /app

# Copy standalone output
COPY --from=builder /app/apps/web/.next/standalone ./
COPY --from=builder /app/apps/web/.next/static ./apps/web/.next/static
COPY --from=builder /app/apps/web/public ./apps/web/public

# Use non-root user
USER appuser

EXPOSE 3000

ENV NODE_ENV=production
ENV HOSTNAME=0.0.0.0

HEALTHCHECK --interval=30s --timeout=5s --retries=3 \
  CMD node -e "fetch('http://127.0.0.1:3000/').then(r=>process.exit(r.status<500?0:1)).catch(()=>process.exit(1))"

CMD ["node", "apps/web/server.js"]

