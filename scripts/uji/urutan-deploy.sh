#!/usr/bin/env bash
# Uji urutan scripts/deploy/remote-deploy.sh tanpa server: `docker` diganti tiruan yang hanya mencatat perintahnya.
# Memastikan migrasi → worker sehat → layanan lain, dan worker yang sakit menghentikan deploy sebelum API disentuh.
# Dijalankan di kontainer karena skrip itu butuh bash 4 ke atas (macOS membawa 3.2):
#   make deploy/uji
set -euo pipefail

AKAR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
if [[ "${1:-}" != "--di-dalam" ]]; then
  exec docker run --rm --network none -v "${AKAR}:/repo:ro" debian:bookworm-slim \
    bash /repo/scripts/uji/urutan-deploy.sh --di-dalam
fi

KERJA="$(mktemp -d)"
mkdir -p "$KERJA/bin" "$KERJA/compose" "$KERJA/db/migrations"
touch "$KERJA/compose/"{compose.infra,compose,compose.prod,compose.gateway}.yaml
rahasia() { printf 'x%.0s' $(seq 1 "$1"); }
cat > "$KERJA/.env" <<EOF
POSTGRES_PASSWORD=$(rahasia 20)
REDIS_PASSWORD=$(rahasia 20)
ADMIN_CLIENT_KEY=$(rahasia 20)
JWT_SECRET=$(rahasia 40)
AES_KEY=$(rahasia 32)
APP_ALLOWED_ORIGINS=https://uji.invalid
DEPLOY_ENV=staging
S3_BUCKET_STAGING=uji
S3_ENDPOINT=https://uji.invalid
S3_ACCESS_KEY_ID=$(rahasia 20)
S3_SECRET_ACCESS_KEY=$(rahasia 20)
EOF
cat > "$KERJA/bin/docker" <<'EOF'
#!/bin/bash
semua="$*"
case "$semua" in
  *" up -d "*postgres*) ;;
  *" up -d "*) echo "up ${semua##*--force-recreate }" >> "$CATATAN" ;;
  "run --rm "*migrate*) echo "migrasi" >> "$CATATAN" ;;
  "exec "*) echo "sehat? $2" >> "$CATATAN"; [[ "$2" != "${SAKIT:-}" ]] ;;
  *" ps") printf 'a (healthy)\nb (healthy)\n' ;;
esac
EOF
chmod +x "$KERJA/bin/docker"
export PATH="$KERJA/bin:$PATH" REMOTE_DIR="$KERJA" CATATAN="$KERJA/catatan" HTTP_HEALTH_RETRIES=2 HTTP_HEALTH_DELAY=0

jalankan() {
  : > "$CATATAN"
  bash "/repo/scripts/deploy/remote-deploy.sh" --tag=uji --skip-build --gateway=external "$@" > "$KERJA/log" 2>&1
}
periksa() {
  local nama="$1" harap="$2" ada
  ada="$(uniq "$CATATAN" | paste -sd';' -)"
  if [[ "$ada" != "$harap" ]]; then
    printf 'GAGAL %s\n  harap: %s\n  ada  : %s\n' "$nama" "$harap" "$ada" >&2
    tail -20 "$KERJA/log" >&2
    exit 1
  fi
  printf 'lulus %s\n' "$nama"
}

jalankan --without-pipeline
periksa "semua layanan" "migrasi;up worker;sehat? garda-worker;up api api-mobile ml web;sehat? garda-worker;sehat? garda-api;sehat? garda-api-mobile;sehat? garda-ml;sehat? garda-web"

jalankan --only=web,api-mobile,api,worker
periksa "urutan --only tidak berpengaruh" "migrasi;up worker;sehat? garda-worker;up web api-mobile api;sehat? garda-web;sehat? garda-api-mobile;sehat? garda-api;sehat? garda-worker"

jalankan --only=web
periksa "tanpa worker dan migrasi" "up web;sehat? garda-web"

jalankan --only=api
periksa "hanya api" "migrasi;up api;sehat? garda-api"
grep -q "API dideploy tanpa worker" "$KERJA/log" || { echo "GAGAL peringatan tanpa worker" >&2; exit 1; }

if SAKIT=garda-worker jalankan --only=worker,api,api-mobile,web; then
  echo "GAGAL worker sakit seharusnya menghentikan deploy" >&2
  exit 1
fi
periksa "worker sakit menghentikan deploy" "migrasi;up worker;sehat? garda-worker"
