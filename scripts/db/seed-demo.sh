#!/usr/bin/env bash
# Mengisi basis data demo: data referensi, data demo, lalu akun basis data aplikasi (DB_APP_USER di .env, bila ada).
# Dipanggil `make docker/demo/up` sesudah migrasi; aman diulang.
#
# Menolak bila kontainer PostgreSQL tidak memakai volume demo. Nama kontainernya sama dengan stack pengembangan, jadi
# tanpa pemeriksaan ini data demo bisa tertulis ke basis data dev.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

PG_CONTAINER=${PG_CONTAINER:-garda-postgres}
VOLUME_DEMO=${POSTGRES_VOLUME:-garda_demo_postgres_data}

[[ "$VOLUME_DEMO" == *demo* ]] || { echo "Volume '$VOLUME_DEMO' bukan volume demo; tidak ada yang ditulis." >&2; exit 1; }
volume=$(docker inspect "$PG_CONTAINER" \
  --format '{{range .Mounts}}{{if eq .Destination "/var/lib/postgresql/data"}}{{.Name}}{{end}}{{end}}')
if [[ "$volume" != "$VOLUME_DEMO" ]]; then
  echo "$PG_CONTAINER memakai volume '$volume', bukan '$VOLUME_DEMO'; tidak ada yang ditulis." >&2
  exit 1
fi

user=$(docker exec "$PG_CONTAINER" printenv POSTGRES_USER)
db=$(docker exec "$PG_CONTAINER" printenv POSTGRES_DB)
for f in db/seeds/reference/*.sql db/seeds/demo/*.sql; do
  docker exec -i "$PG_CONTAINER" psql -q -v ON_ERROR_STOP=1 -U "$user" -d "$db" <"$f" >/dev/null
done

# Hanya dua variabel ini yang dibaca dari .env; berkasnya tidak dijalankan sebagai skrip.
dari_env() { sed -n "s/^$1=//p" .env 2>/dev/null | tail -1 | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'\$/\1/"; }
DB_APP_USER=${DB_APP_USER:-$(dari_env DB_APP_USER)}
DB_APP_PASSWORD=${DB_APP_PASSWORD:-$(dari_env DB_APP_PASSWORD)}
if [[ -n "$DB_APP_USER" && -n "$DB_APP_PASSWORD" ]]; then
  export DB_APP_USER DB_APP_PASSWORD DB_USER="$user" DB_NAME="$db"
  PSQL_CMD="docker exec -i $PG_CONTAINER psql -q -U $user -d $db" scripts/provision_db_app_user.sh >/dev/null
fi
echo "Data demo siap di $PG_CONTAINER ($volume)."
