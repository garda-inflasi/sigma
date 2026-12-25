#!/usr/bin/env bash
# Tes Rust dengan PostgreSQL: tiap berkas tes memakai salinan basis datanya sendiri, jadi hasilnya tidak bergantung
# pada urutan dan data yang ditinggalkan tes lain.
#
#   scripts/uji/rust.sh siapkan              buat templat uji_templat (migrasi + seed referensi + seed demo)
#   scripts/uji/rust.sh [argumen cargo test] bawaan: --workspace --no-fail-fast
#
# Hanya menyentuh basis data berawalan uji_ di kontainer PG_CONTAINER; basis data dev tidak dibaca maupun diubah.
set -euo pipefail
# Cargo menjalankan tes dari folder paketnya; hanya mode lain yang pindah ke akar repo.
[ "${1:-}" = jalankan ] || cd "$(dirname "${BASH_SOURCE[0]}")/../.."
PG_CONTAINER=${PG_CONTAINER:-garda-postgres}
TEMPLAT=uji_templat

sql() { docker exec -i "$PG_CONTAINER" sh -c 'psql -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d '"$1"; }
url() {
  local u p
  u=$(docker exec "$PG_CONTAINER" printenv POSTGRES_USER)
  p=$(docker exec "$PG_CONTAINER" printenv POSTGRES_PASSWORD)
  echo "postgres://$u:$p@localhost:${POSTGRES_PORT:-5432}/$1?sslmode=disable"
}

case "${1:-}" in
siapkan)
  printf 'DROP DATABASE IF EXISTS %s;\nCREATE DATABASE %s;\n' "$TEMPLAT" "$TEMPLAT" | sql postgres
  DATABASE_URL=$(url "$TEMPLAT") APP_ENV=development JWT_SECRET=$(openssl rand -hex 32) AES_KEY=$(openssl rand -hex 16) \
    cargo run -q -p api -- migrate --dir db/migrations
  for f in db/seeds/reference/*.sql db/seeds/demo/*.sql; do sql "$TEMPLAT" <"$f" >/dev/null; done
  echo "$TEMPLAT siap"
  ;;
jalankan) # Dipanggil cargo untuk tiap berkas tes.
  shift
  grep -q TEST_DATABASE_URL "$1" || exec "$@"
  db="uji_$$"
  trap 'echo "DROP DATABASE IF EXISTS $db WITH (FORCE);" | sql postgres' EXIT
  echo "CREATE DATABASE $db TEMPLATE $TEMPLAT;" | sql postgres
  TEST_DATABASE_URL=$(url "$db") "$@"
  ;;
*)
  [ $# -gt 0 ] || set -- --workspace --no-fail-fast
  host=$(rustc -vV | sed -n 's/^host: //p' | tr 'a-z-' 'A-Z_')
  env "CARGO_TARGET_${host}_RUNNER=$PWD/scripts/uji/rust.sh jalankan" cargo test "$@"
  ;;
esac
