#!/usr/bin/env bash
# ==============================================================================
#  Garda Inflasi — scripts/deploy/remote-deploy.sh (100% Rust Stack)
#
#  ⚠️  THIS SCRIPT RUNS ON THE VM, NOT ON THE MAC.
#  Server-Build + Clean-Server Workflow (PostgreSQL + Redis + S3/R2, zero MongoDB):
#    1. Builds selected Rust & Next.js service image(s) sequentially on the VM
#       from `${REMOTE_DIR}/.build-src` (safe for 3.6 GiB RAM).
#    2. Immediately removes `${REMOTE_DIR}/.build-src` (including via EXIT trap).
#    3. Updates `.env.tags` selectively, runs SQL migrations via `garda-api migrate`
#       when `api`/`worker` updated, restarts target services (`--no-build --no-deps`),
#       and verifies native healthchecks.
#
#  Usage (on the VM):
#      bash scripts/deploy/remote-deploy.sh --tag=<tag> [--only=svc1,svc2] ...
# ==============================================================================

set -euo pipefail

REMOTE_DIR="${REMOTE_DIR:-$(pwd)}"
cd "$REMOTE_DIR"

BUILD_SRC_DIR="${REMOTE_DIR}/.build-src"
KEEP_SRC=0

cleanup_build_src() {
  if [[ "$KEEP_SRC" -ne 1 && -d "$BUILD_SRC_DIR" ]]; then
    rm -rf "$BUILD_SRC_DIR"
  fi
}

__garda_remote_err() {
  local exit_code=$?
  printf '\n[ERROR] remote-deploy gagal (exit=%s) di %s:%s\n' \
    "$exit_code" "${BASH_SOURCE[0]:-remote-deploy.sh}" "${1:-?}" >&2
  printf '        Perintah: %s\n' "${2:-?}" >&2
  cleanup_build_src
  exit "$exit_code"
}
trap '__garda_remote_err "$LINENO" "$BASH_COMMAND"' ERR
trap 'cleanup_build_src' EXIT

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
if [[ -f "${SCRIPT_DIR}/../lib/common.sh" ]]; then
  # shellcheck source=../lib/common.sh
  source "${SCRIPT_DIR}/../lib/common.sh"
elif [[ -f "${REMOTE_DIR}/scripts/lib/common.sh" ]]; then
  # shellcheck source=/dev/null
  source "${REMOTE_DIR}/scripts/lib/common.sh"
else
  log_info()    { printf '[INFO ] %s\n' "$*" >&2; }
  log_warn()    { printf '[WARN ] %s\n' "$*" >&2; }
  log_error()   { printf '[ERROR] %s\n' "$*" >&2; }
  log_success() { printf '[ OK  ] %s\n' "$*" >&2; }
  log_section() { printf '\n── %s ──\n' "$*" >&2; }
  log_debug()   { :; }
  die() { log_error "${1:-Unknown error}"; [[ -n "${2:-}" ]] && printf '        ↳ Solusi: %s\n' "$2" >&2; exit 1; }
fi

RELEASE_TAG=""
ONLY_RAW=""
GATEWAY_MODE="${GATEWAY_MODE:-external}"
GATEWAY_NETWORK="${GATEWAY_NETWORK:-caddy-gardainflasi_edge}"
PUBLIC_HOST="${PUBLIC_HOST:-app.gardainflasi.id}"
NEXT_PUBLIC_API_BASE_URL="${NEXT_PUBLIC_API_BASE_URL:-/api}"
NEXT_PUBLIC_APP_URL="${NEXT_PUBLIC_APP_URL:-https://${PUBLIC_HOST}}"
NO_CACHE=0
SKIP_BUILD=0
SKIP_MIGRATE=0
WITH_MIGRATE=0
WITH_PIPELINE="${ENABLE_PIPELINE:-1}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tag=*)                     RELEASE_TAG="${1#*=}" ;;
    --tag)                       shift; RELEASE_TAG="${1:-}" ;;
    --only=*)                    ONLY_RAW="${1#*=}" ;;
    --only)                      shift; ONLY_RAW="${1:-}" ;;
    --with-pipeline)             WITH_PIPELINE=1 ;;
    --without-pipeline)          WITH_PIPELINE=0 ;;
    --gateway=*)                 GATEWAY_MODE="${1#*=}" ;;
    --gateway)                   shift; GATEWAY_MODE="${1:-}" ;;
    --public-host=*)             PUBLIC_HOST="${1#*=}" ;;
    --public-host)               shift; PUBLIC_HOST="${1:-}" ;;
    --next-public-api-base=*)    NEXT_PUBLIC_API_BASE_URL="${1#*=}" ;;
    --next-public-app-url=*)     NEXT_PUBLIC_APP_URL="${1#*=}" ;;
    --no-cache)                  NO_CACHE=1 ;;
    --skip-build)                SKIP_BUILD=1 ;;
    --keep-src)                  KEEP_SRC=1 ;;
    --skip-migrate)              SKIP_MIGRATE=1 ;;
    --with-migrate)              WITH_MIGRATE=1 ;;
    *)
      if [[ -z "$RELEASE_TAG" && "$1" != -* ]]; then
        RELEASE_TAG="$1"
      else
        die "Opsi tidak dikenal di remote-deploy: $1"
      fi
      ;;
  esac
  shift
done

[[ -n "$RELEASE_TAG" ]] || die "RELEASE_TAG wajib diberikan (--tag=<tag>)."

COMPOSE_INFRA="compose/compose.infra.yaml"
COMPOSE_APP="compose/compose.yaml"
COMPOSE_PROD="compose/compose.prod.yaml"
COMPOSE_GATEWAY="compose/compose.gateway.yaml"
NETWORK_NAME="garda_inflasi_net"
INFRA_SERVICE_COUNT=2
HEALTH_TIMEOUT_SECONDS="${HEALTH_TIMEOUT_SECONDS:-60}"
HTTP_HEALTH_RETRIES="${HTTP_HEALTH_RETRIES:-20}"
HTTP_HEALTH_DELAY="${HTTP_HEALTH_DELAY:-3}"

DEPLOY_SERVICES=()
if [[ -n "$ONLY_RAW" ]]; then
  IFS=',' read -r -a DEPLOY_SERVICES <<< "$ONLY_RAW"
else
  if [[ "$GATEWAY_MODE" == "builtin" ]]; then
    DEPLOY_SERVICES=(worker api api-mobile ml web caddy)
  else
    DEPLOY_SERVICES=(worker api api-mobile ml web)
  fi
  if [[ "$WITH_PIPELINE" -eq 1 ]]; then
    DEPLOY_SERVICES+=(crawler ml-worker)
  fi
fi

NEED_API_IMG=0
NEED_API_MOBILE_IMG=0
NEED_WORKER_IMG=0
NEED_WEB_IMG=0
NEED_ML_IMG=0
NEED_CRAWLER_IMG=0
NEED_CADDY_IMG=0
RUN_MIGRATE=0

for svc in "${DEPLOY_SERVICES[@]}"; do
  case "$svc" in
    api)          NEED_API_IMG=1; RUN_MIGRATE=1 ;;
    api-mobile)   NEED_API_MOBILE_IMG=1; RUN_MIGRATE=1 ;;
    worker)       NEED_WORKER_IMG=1; RUN_MIGRATE=1 ;;
    web)          NEED_WEB_IMG=1 ;;
    ml|ml-worker) NEED_ML_IMG=1 ;;
    crawler)      NEED_CRAWLER_IMG=1 ;;
    caddy)
      [[ "$GATEWAY_MODE" == "external" ]] && die "Service 'caddy' tidak bisa dideploy saat GATEWAY_MODE=external."
      NEED_CADDY_IMG=1
      ;;
    *) die "Service tidak dikenal di remote-deploy: '$svc'" ;;
  esac
done

[[ "$SKIP_MIGRATE" -eq 1 ]] && RUN_MIGRATE=0
[[ "$WITH_MIGRATE" -eq 1 ]] && RUN_MIGRATE=1

log_section "Remote deploy (Rust Server-Build) — Garda Inflasi"
log_info "RELEASE_TAG  : ${RELEASE_TAG}"
log_info "REMOTE_DIR   : ${REMOTE_DIR}"
log_info "Services     : ${DEPLOY_SERVICES[*]}"
log_info "Gateway mode : ${GATEWAY_MODE}"

for f in "$COMPOSE_INFRA" "$COMPOSE_APP" "$COMPOSE_PROD"; do
  [[ -f "$f" ]] || die "File compose wajib tidak ditemukan: ${REMOTE_DIR}/${f}"
done
[[ "$GATEWAY_MODE" != "external" || -f "$COMPOSE_GATEWAY" ]] || die "File gateway tidak ditemukan: ${REMOTE_DIR}/${COMPOSE_GATEWAY}"
[[ -f ./.env ]] || die "File .env tidak ditemukan di ${REMOTE_DIR}."

set -a
# shellcheck source=/dev/null
source ./.env
set +a

require_secret() {
  local name="$1" value="${!1:-}" min_len="${2:-16}"
  [[ -n "$value" ]] || die "${name} kosong di ${REMOTE_DIR}/.env."
  case "$value" in
    *GANTI_DENGAN*|*garda_secret*|*change-in-production*|*dev-secret*|0123456789abcdef*)
      die "${name} masih berisi nilai contoh/bawaan." ;;
  esac
  [[ "${#value}" -ge "$min_len" ]] || die "${name} terlalu pendek (minimal ${min_len} karakter)."
}
require_secret POSTGRES_PASSWORD 16
require_secret JWT_SECRET 32
require_secret AES_KEY 32
[[ "${#AES_KEY}" -eq 32 ]] || die "AES_KEY harus tepat 32 karakter."
[[ -n "${APP_ALLOWED_ORIGINS:-}" ]] || die "APP_ALLOWED_ORIGINS kosong di .env."
# Bucket terpisah per lingkungan: server wajib menyebut lingkungannya dan bucket miliknya sendiri.
case "${DEPLOY_ENV:-}" in
  staging|prod) ;;
  *) die "DEPLOY_ENV di ${REMOTE_DIR}/.env harus 'staging' atau 'prod' (sekarang: '${DEPLOY_ENV:-kosong}')." ;;
esac
s3_suffix="${DEPLOY_ENV^^}"
require_secret "S3_BUCKET_${s3_suffix}" 3
for spec in S3_ENDPOINT:10 S3_ACCESS_KEY_ID:10 S3_SECRET_ACCESS_KEY:16; do
  own="${spec%%:*}_${s3_suffix}"
  [[ -n "${!own:-}" ]] || own="${spec%%:*}"
  require_secret "$own" "${spec##*:}"
done
bucket_var="S3_BUCKET_${s3_suffix}"
log_info "Lingkungan ${DEPLOY_ENV}: bucket ${!bucket_var}"

export POSTGRES_DB="${POSTGRES_DB:-garda_inflasi}"
export POSTGRES_USER="${POSTGRES_USER:-garda}"
export DB_USER="${DB_USER:-$POSTGRES_USER}"
export DB_PASSWORD="${DB_PASSWORD:-$POSTGRES_PASSWORD}"
export DB_NAME="${DB_NAME:-$POSTGRES_DB}"
export S3_REGION="${S3_REGION:-auto}"
export S3_RAW_PREFIX="${S3_RAW_PREFIX:-raw}"
export APP_ENV=production
if [[ -z "${ADMIN_CLIENT_KEY:-}" ]]; then
  ADMIN_CLIENT_KEY="$(openssl rand -hex 24)"
  printf 'ADMIN_CLIENT_KEY=%s\n' "$ADMIN_CLIENT_KEY" >> ./.env
  chmod 600 ./.env
  log_info "ADMIN_CLIENT_KEY baru dibuat otomatis di .env VM (SEC-07)."
fi
export ADMIN_CLIENT_KEY
if [[ -z "${REDIS_PASSWORD:-}" ]]; then
  REDIS_PASSWORD="$(openssl rand -hex 32)"
  printf 'REDIS_PASSWORD=%s\n' "$REDIS_PASSWORD" >> ./.env
  chmod 600 ./.env
  log_info "REDIS_PASSWORD baru dibuat otomatis di .env VM."
fi
export REDIS_PASSWORD

if [[ -f ./.env.tags ]]; then
  cp ./.env.tags ./.env.tags.prev
  set -a
  # shellcheck source=/dev/null
  source ./.env.tags
  set +a
else
  cat > ./.env.tags <<EOF
IMAGE_TAG=latest
API_IMAGE_TAG=latest
API_MOBILE_IMAGE_TAG=latest
WORKER_IMAGE_TAG=latest
WEB_IMAGE_TAG=latest
ML_IMAGE_TAG=latest
CRAWLER_IMAGE_TAG=latest
CADDY_IMAGE_TAG=latest
EOF
  cp ./.env.tags ./.env.tags.prev
fi

export IMAGE_TAG="${RELEASE_TAG}"
export API_IMAGE_TAG="${API_IMAGE_TAG:-latest}"
export API_MOBILE_IMAGE_TAG="${API_MOBILE_IMAGE_TAG:-latest}"
export WORKER_IMAGE_TAG="${WORKER_IMAGE_TAG:-latest}"
export WEB_IMAGE_TAG="${WEB_IMAGE_TAG:-latest}"
export ML_IMAGE_TAG="${ML_IMAGE_TAG:-latest}"
export CRAWLER_IMAGE_TAG="${CRAWLER_IMAGE_TAG:-latest}"
export CADDY_IMAGE_TAG="${CADDY_IMAGE_TAG:-latest}"

compose_infra() {
  docker compose --project-directory "$REMOTE_DIR" -f "$COMPOSE_INFRA" -f "$COMPOSE_PROD" "$@"
}

compose_app() {
  if [[ "$GATEWAY_MODE" == "external" ]]; then
    docker compose --project-directory "$REMOTE_DIR" -f "$COMPOSE_APP" -f "$COMPOSE_PROD" -f "$COMPOSE_GATEWAY" "$@"
  else
    docker compose --project-directory "$REMOTE_DIR" -f "$COMPOSE_APP" -f "$COMPOSE_PROD" "$@"
  fi
}

log_info "Validasi konfigurasi Docker Compose produksi ..."
compose_infra config --quiet || die "Validasi ${COMPOSE_INFRA} + ${COMPOSE_PROD} gagal."
compose_app config --quiet || die "Validasi ${COMPOSE_APP} + ${COMPOSE_PROD} gagal."
log_success "Konfigurasi Docker Compose valid."

# ------------------------------------------------------------------------------
#  1. Build selected image(s) sequentially on VM
# ------------------------------------------------------------------------------
build_vm_image() {
  local target="$1"
  local dockerfile="${BUILD_SRC_DIR}/docker/${target}.Dockerfile"
  local image="garda-${target}"

  [[ -f "$dockerfile" ]] || die "Dockerfile tidak ditemukan di ${dockerfile}."

  local args=(
    buildx build
    --load
    -t "${image}:${RELEASE_TAG}"
    -t "${image}:latest"
    -f "$dockerfile"
  )
  [[ "$NO_CACHE" -eq 1 ]] && args+=(--no-cache)

  if [[ "$target" == "web" ]]; then
    if [[ "${PUBLIC_HOST:-}" != "localhost"* ]]; then
      case "${NEXT_PUBLIC_API_BASE_URL:-}" in
        *localhost*|*127.0.0.1*|http://*)
          die "NEXT_PUBLIC_API_BASE_URL tidak valid untuk produksi: '${NEXT_PUBLIC_API_BASE_URL}'." ;;
      esac
      case "${NEXT_PUBLIC_APP_URL:-}" in
        *localhost*|*127.0.0.1*)
          die "NEXT_PUBLIC_APP_URL tidak valid untuk produksi: '${NEXT_PUBLIC_APP_URL}'." ;;
      esac
    fi
    args+=(
      --build-arg "NEXT_PUBLIC_API_BASE_URL=${NEXT_PUBLIC_API_BASE_URL}"
      --build-arg "NEXT_PUBLIC_APP_URL=${NEXT_PUBLIC_APP_URL}"
      --build-arg "NODE_OPTIONS=--max-old-space-size=2048"
    )
  fi

  args+=("$BUILD_SRC_DIR")

  log_info "Building ${image}:${RELEASE_TAG} langsung di server ..."
  local start_ts
  start_ts="$(date +%s)"
  DOCKER_BUILDKIT=1 docker "${args[@]}"
  local elapsed=$(( $(date +%s) - start_ts ))
  log_success "Image ${image}:${RELEASE_TAG} selesai dibangun dalam ${elapsed}s."
}

if [[ "$SKIP_BUILD" -eq 1 ]]; then
  log_section "1/8 — Build dilewati (--skip-build)"
else
  log_section "1/8 — Build image Rust & Web langsung di server (${BUILD_SRC_DIR})"
  [[ -d "$BUILD_SRC_DIR" ]] || die "Direktori staging source tidak ditemukan: ${BUILD_SRC_DIR}"

  [[ "$NEED_API_IMG" -eq 1 ]]     && build_vm_image "api"
  [[ "$NEED_API_MOBILE_IMG" -eq 1 ]] && build_vm_image "api-mobile"
  [[ "$NEED_WORKER_IMG" -eq 1 ]]  && build_vm_image "worker"
  [[ "$NEED_ML_IMG" -eq 1 ]]      && build_vm_image "ml"
  [[ "$NEED_CRAWLER_IMG" -eq 1 ]] && build_vm_image "crawler"
  [[ "$NEED_WEB_IMG" -eq 1 ]]     && build_vm_image "web"
  [[ "$NEED_CADDY_IMG" -eq 1 ]]   && build_vm_image "caddy"
fi

# ------------------------------------------------------------------------------
#  2. Remove staging source code immediately
# ------------------------------------------------------------------------------
log_section "2/8 — Bersihkan source code di server"
if [[ "$KEEP_SRC" -eq 1 ]]; then
  log_warn "--keep-src aktif: ${BUILD_SRC_DIR} dipertahankan."
else
  rm -rf "$BUILD_SRC_DIR"
  docker image prune -f >/dev/null 2>&1 || true
  log_success "Source code build (${BUILD_SRC_DIR}) dan dangling layers telah dihapus."
fi

# ------------------------------------------------------------------------------
#  3. Verify built images & update .env.tags
# ------------------------------------------------------------------------------
log_section "3/8 — Verifikasi image target"
check_image() {
  local svc="$1"
  local img="garda-${svc}:${RELEASE_TAG}"
  docker image inspect "$img" >/dev/null 2>&1 || die "Image '${img}' tidak ditemukan di server."
  log_success "Image OK: ${img}"
}

[[ "$NEED_API_IMG" -eq 1 ]]     && { check_image api;     export API_IMAGE_TAG="$RELEASE_TAG"; }
[[ "$NEED_API_MOBILE_IMG" -eq 1 ]] && { check_image api-mobile; export API_MOBILE_IMAGE_TAG="$RELEASE_TAG"; }
[[ "$NEED_WORKER_IMG" -eq 1 ]]  && { check_image worker;  export WORKER_IMAGE_TAG="$RELEASE_TAG"; }
[[ "$NEED_WEB_IMG" -eq 1 ]]     && { check_image web;     export WEB_IMAGE_TAG="$RELEASE_TAG"; }
[[ "$NEED_ML_IMG" -eq 1 ]]      && { check_image ml;      export ML_IMAGE_TAG="$RELEASE_TAG"; }
[[ "$NEED_CRAWLER_IMG" -eq 1 ]] && { check_image crawler; export CRAWLER_IMAGE_TAG="$RELEASE_TAG"; }
[[ "$NEED_CADDY_IMG" -eq 1 ]]   && { check_image caddy;   export CADDY_IMAGE_TAG="$RELEASE_TAG"; }

cat > ./.env.tags <<EOF
IMAGE_TAG=${RELEASE_TAG}
API_IMAGE_TAG=${API_IMAGE_TAG}
API_MOBILE_IMAGE_TAG=${API_MOBILE_IMAGE_TAG}
WORKER_IMAGE_TAG=${WORKER_IMAGE_TAG}
WEB_IMAGE_TAG=${WEB_IMAGE_TAG}
ML_IMAGE_TAG=${ML_IMAGE_TAG}
CRAWLER_IMAGE_TAG=${CRAWLER_IMAGE_TAG}
CADDY_IMAGE_TAG=${CADDY_IMAGE_TAG}
EOF
log_info "Tag aktif: API=${API_IMAGE_TAG}, API_MOBILE=${API_MOBILE_IMAGE_TAG}, WORKER=${WORKER_IMAGE_TAG}, WEB=${WEB_IMAGE_TAG}, ML=${ML_IMAGE_TAG}, CRAWLER=${CRAWLER_IMAGE_TAG}"
compose_app config --quiet || die "Validasi konfigurasi compose dengan .env.tags baru gagal."

# ------------------------------------------------------------------------------
#  4. Ensure networks exist
# ------------------------------------------------------------------------------
log_section "4/8 — Verifikasi Docker networks"
if ! docker network inspect "$NETWORK_NAME" >/dev/null 2>&1; then
  docker network create --driver bridge --attachable "$NETWORK_NAME" >/dev/null
fi
log_success "Network internal '${NETWORK_NAME}' siap."

if [[ "$GATEWAY_MODE" == "external" ]]; then
  docker network inspect "$GATEWAY_NETWORK" >/dev/null 2>&1 || die "Network gateway eksternal '${GATEWAY_NETWORK}' tidak ditemukan."
  log_success "Network gateway eksternal '${GATEWAY_NETWORK}' siap."
fi

# ------------------------------------------------------------------------------
#  5. Ensure infrastructure (postgres & redis)
# ------------------------------------------------------------------------------
infra_services=(postgres redis)
case ",${COMPOSE_PROFILES:-}," in *,backup,*) infra_services+=(backup) ;; esac
log_section "5/8 — Pastikan infra sehat (${infra_services[*]})"
compose_infra up -d --no-build "${infra_services[@]}"

deadline=$(( $(date +%s) + HEALTH_TIMEOUT_SECONDS ))
healthy_count=0
while [[ "$(date +%s)" -lt "$deadline" ]]; do
  healthy_count="$(compose_infra ps 2>/dev/null | grep -c '(healthy)' || true)"
  [[ "${healthy_count:-0}" -ge "$INFRA_SERVICE_COUNT" ]] && break
  sleep 3
done
[[ "${healthy_count:-0}" -ge "$INFRA_SERVICE_COUNT" ]] || die "Infra belum sehat (${healthy_count}/${INFRA_SERVICE_COUNT})."
log_success "Infra healthy (${healthy_count}/${INFRA_SERVICE_COUNT})."

# ------------------------------------------------------------------------------
#  6. Database migrations via Rust `api migrate`
# ------------------------------------------------------------------------------
if [[ "$RUN_MIGRATE" -eq 1 ]]; then
  log_section "6/8 — Migrasi database via garda-api migrate"
  MIGRATE_DB_URL="postgres://${POSTGRES_USER}:${POSTGRES_PASSWORD}@postgres:5432/${POSTGRES_DB}?sslmode=disable"
  docker run --rm --network "$NETWORK_NAME" \
    -v "${REMOTE_DIR}/db/migrations:/migrations:ro" \
    -e "DATABASE_URL=${MIGRATE_DB_URL}" \
    -e "APP_ENV=production" \
    -e "STRICT_PROD_CHECK=false" \
    -e "JWT_SECRET=${JWT_SECRET}" \
    -e "AES_KEY=${AES_KEY}" \
    -e "APP_ALLOWED_ORIGINS=${APP_ALLOWED_ORIGINS}" \
    "garda-api:${API_IMAGE_TAG}" migrate --dir /migrations
  log_success "Migrasi database selesai."
else
  log_section "6/8 — Migrasi dilewati (service non-API: ${DEPLOY_SERVICES[*]})"
fi

check_container_cmd() {
  local container="$1" desc="$2" cmd="$3"
  local i
  for i in $(seq 1 "$HTTP_HEALTH_RETRIES"); do
    if docker exec "$container" sh -c "$cmd" >/dev/null 2>&1; then
      log_success "${container}: ${desc} OK"
      return 0
    fi
    sleep "$HTTP_HEALTH_DELAY"
  done
  log_error "${container}: ${desc} gagal setelah $((HTTP_HEALTH_RETRIES * HTTP_HEALTH_DELAY))s."
  docker logs --tail=80 "$container" || true
  return 1
}

check_service() {
  local svc="$1"
  case "$svc" in
    api)       check_container_cmd "garda-api"       "/readyz"     "/usr/local/bin/api healthcheck" ;;
    api-mobile) check_container_cmd "garda-api-mobile" "/readyz"  "/usr/local/bin/api-mobile healthcheck" ;;
    worker)    check_container_cmd "garda-worker"    ":9092"       "/usr/local/bin/worker healthcheck" ;;
    ml)        check_container_cmd "garda-ml"        ":9093"       "/usr/local/bin/ml healthcheck" ;;
    ml-worker) check_container_cmd "garda-ml-worker" ":9093"       "/usr/local/bin/ml healthcheck" ;;
    crawler)   check_container_cmd "garda-crawler"   ":9094"       "/usr/local/bin/crawler healthcheck" ;;
    web)       check_container_cmd "garda-web"       ":3000/"      "node -e \"fetch('http://127.0.0.1:3000/').then(r=>process.exit(r.status<500?0:1)).catch(()=>process.exit(1))\"" ;;
    caddy)     check_container_cmd "garda-caddy"     "health"      "true" ;;
  esac
}

# ------------------------------------------------------------------------------
#  7. Bring up target services (--no-deps preserves infra & gateway)
# ------------------------------------------------------------------------------
# Worker first, on the migrated schema: the API writes events that an older worker would mark as unknown and drop.
log_section "7/8 — Up layanan: ${DEPLOY_SERVICES[*]}"
OTHER_SERVICES=()
WORKER_FIRST=0
for svc in "${DEPLOY_SERVICES[@]}"; do
  if [[ "$svc" == "worker" ]]; then WORKER_FIRST=1; else OTHER_SERVICES+=("$svc"); fi
done
if [[ "$WORKER_FIRST" -eq 1 ]]; then
  compose_app up -d --no-build --no-deps --force-recreate worker
  check_service worker || die "Worker baru tidak sehat; layanan lain tidak disentuh."
elif [[ " ${DEPLOY_SERVICES[*]} " == *" api "* || " ${DEPLOY_SERVICES[*]} " == *" api-mobile "* ]]; then
  log_warn "API dideploy tanpa worker (worker tetap ${WORKER_IMAGE_TAG}). Bila API baru punya jenis peristiwa baru, sertakan worker."
fi
if [[ "${#OTHER_SERVICES[@]}" -gt 0 ]]; then
  compose_app up -d --no-build --no-deps --force-recreate "${OTHER_SERVICES[@]}"
fi

# Routing engine: only with the `routing` profile, and only when its tiles were copied to this server.
# A failure here must not roll back the release: without it distances fall back to a marked estimate.
if [[ ",${COMPOSE_PROFILES:-}," == *",routing,"* ]]; then
  if [[ -f "${ROUTING_DATA_DIR:-./data/routing}/tiles.tar" ]]; then
    compose_app up -d --no-deps valhalla || log_warn "Mesin rute (valhalla) gagal dinyalakan; jarak memakai perkiraan."
  else
    log_warn "Profil routing aktif, tetapi ubinnya belum ada di ${ROUTING_DATA_DIR:-./data/routing}."
  fi
fi

# ------------------------------------------------------------------------------
#  8. Targeted native healthchecks
# ------------------------------------------------------------------------------
log_section "8/8 — Healthcheck layanan ter-deploy"

for svc in "${DEPLOY_SERVICES[@]}"; do
  check_service "$svc"
done

[[ -f .last-deploy ]] && cp .last-deploy .previous-deploy
printf '%s\n' "$RELEASE_TAG" > .last-deploy
printf '%s\n' "${DEPLOY_SERVICES[*]}" > .last-deploy-services
printf '%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" > .last-deploy-time

log_section "Ringkasan container VM"
compose_infra ps || true
compose_app ps || true
log_success "Remote deploy ${RELEASE_TAG} (${DEPLOY_SERVICES[*]}) berhasil dan bersih."
