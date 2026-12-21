#!/usr/bin/env bash
# Provision PostgreSQL least-privilege runtime role (`DB_APP_USER`) as a member of `garda_aplikasi`
# (created by `db/migrations/000119_03c_hak_minimum_pengguna_aplikasi.sql`).
#
# Guarantees:
# - DB_APP_USER has NO UPDATE, DELETE, or TRUNCATE privileges on `audit_log` (append-only).
# - DB_APP_USER cannot be the schema owner (`DB_USER`/`POSTGRES_USER`) or a superuser.
# - Safe and idempotent to re-run.
#
# Usage:
#   DB_APP_USER=garda_app DB_APP_PASSWORD='<strong-password>' ./scripts/provision_db_app_user.sh
#   # Optional: PSQL_CMD="docker exec -i garda-postgres psql -U garda -d garda_inflasi"

set -euo pipefail

: "${DB_APP_USER:?DB_APP_USER wajib diisi (contoh: garda_app)}"
: "${DB_APP_PASSWORD:?DB_APP_PASSWORD wajib diisi}"

DB_OWNER="${DB_USER:-${POSTGRES_USER:-garda}}"
DB_NAME="${DB_NAME:-${POSTGRES_DB:-garda_inflasi}}"
PSQL_CMD="${PSQL_CMD:-psql -U ${DB_OWNER} -d ${DB_NAME}}"

if [[ ! "${DB_APP_USER}" =~ ^[a-z_][a-z0-9_]{2,48}$ ]]; then
  echo "ERROR: DB_APP_USER '${DB_APP_USER}' tidak valid (huruf kecil, angka, garis bawah, 3-49 karakter)." >&2
  exit 1
fi
if [[ "${DB_APP_USER}" == "${DB_OWNER}" ]]; then
  echo "ERROR: DB_APP_USER tidak boleh sama dengan pemilik skema (${DB_OWNER})." >&2
  exit 1
fi

# Escape single quotes for SQL literal safely.
ESC_PASS="${DB_APP_PASSWORD//\'/\'\'}"

${PSQL_CMD} -v ON_ERROR_STOP=1 <<SQL
DO \$\$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
    RAISE EXCEPTION 'role garda_aplikasi belum ada; jalankan migrasi 000119 terlebih dahulu';
  END IF;

  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '${DB_APP_USER}' AND (rolsuper OR rolcreaterole)) THEN
    RAISE EXCEPTION 'DB_APP_USER ${DB_APP_USER} tidak boleh superuser atau createrole';
  END IF;

  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '${DB_APP_USER}') THEN
    EXECUTE format('CREATE ROLE %I LOGIN PASSWORD %L NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT', '${DB_APP_USER}', '${ESC_PASS}');
  ELSE
    EXECUTE format('ALTER ROLE %I LOGIN PASSWORD %L NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT', '${DB_APP_USER}', '${ESC_PASS}');
  END IF;
  -- PostgreSQL 16 stores inherit_option per membership edge; explicitly grant WITH INHERIT TRUE.
  EXECUTE format('GRANT garda_aplikasi TO %I WITH INHERIT TRUE', '${DB_APP_USER}');
END
\$\$;

SELECT garda_terapkan_hak_aplikasi();

-- Verification assertions (must print f, f, f, t, t):
SELECT
  has_table_privilege('${DB_APP_USER}', 'audit_log', 'UPDATE')   AS audit_can_update,
  has_table_privilege('${DB_APP_USER}', 'audit_log', 'DELETE')   AS audit_can_delete,
  has_table_privilege('${DB_APP_USER}', 'audit_log', 'TRUNCATE') AS audit_can_truncate,
  has_table_privilege('${DB_APP_USER}', 'audit_log', 'SELECT')   AS audit_can_select,
  has_table_privilege('${DB_APP_USER}', 'audit_log', 'INSERT')   AS audit_can_insert;
DO \$\$
BEGIN
  IF has_table_privilege('${DB_APP_USER}', 'audit_log', 'UPDATE')
     OR has_table_privilege('${DB_APP_USER}', 'audit_log', 'DELETE')
     OR has_table_privilege('${DB_APP_USER}', 'audit_log', 'TRUNCATE') THEN
    RAISE EXCEPTION 'GAGAL: ${DB_APP_USER} masih memiliki hak UPDATE/DELETE/TRUNCATE pada audit_log';
  END IF;
  IF NOT has_table_privilege('${DB_APP_USER}', 'audit_log', 'SELECT')
     OR NOT has_table_privilege('${DB_APP_USER}', 'audit_log', 'INSERT') THEN
    RAISE EXCEPTION 'GAGAL: ${DB_APP_USER} tidak mewarisi hak SELECT/INSERT pada audit_log dari garda_aplikasi';
  END IF;
END
\$\$;
SQL

echo "OK: role '${DB_APP_USER}' siap digunakan (member of garda_aplikasi, append-only pada audit_log)."
