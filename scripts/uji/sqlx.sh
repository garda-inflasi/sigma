#!/usr/bin/env bash
# Data luring sqlx (.sqlx/) untuk crate yang memakai query!. Skemanya dibaca dari uji_templat, bukan DB dev.
# Ada migrasi baru? Jalankan `scripts/uji/rust.sh siapkan` lebih dulu.
#
#   scripts/uji/sqlx.sh siapkan   tulis ulang .sqlx/ setelah kueri berubah; ikut di-commit
#   scripts/uji/sqlx.sh periksa   gagal bila .sqlx/ tidak cocok dengan kueri atau skema
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
PG_CONTAINER=${PG_CONTAINER:-garda-postgres}
PAKET=(crates/pg-app)

case "${1:-}" in
siapkan) opsi=() ;;
periksa) opsi=(--check) ;;
*) sed -n '2,7p' "$0"; exit 2 ;;
esac
u=$(docker exec "$PG_CONTAINER" printenv POSTGRES_USER)
p=$(docker exec "$PG_CONTAINER" printenv POSTGRES_PASSWORD)
export DATABASE_URL="postgres://$u:$p@localhost:${POSTGRES_PORT:-5432}/uji_templat?sslmode=disable"
for paket in "${PAKET[@]}"; do
  (cd "$paket" && cargo sqlx prepare ${opsi[@]+"${opsi[@]}"})
done
