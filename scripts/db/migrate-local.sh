#!/usr/bin/env bash
# Applies db/migrations to the local garda-postgres with the runner of the api image, as the deployment does.
# It connects as the database owner; the application role (DB_APP_USER) may not change the schema.
set -euo pipefail
cd "$(dirname "$0")/../.."

owner_env() { docker exec garda-postgres printenv "$1"; }

DATABASE_URL="postgres://$(owner_env POSTGRES_USER):$(owner_env POSTGRES_PASSWORD)@postgres:5432/$(owner_env POSTGRES_DB)?sslmode=disable"
export DATABASE_URL

docker compose --project-directory . -f docker/compose.yaml run --rm --no-deps \
  -e DATABASE_URL -v "$PWD/db/migrations:/migrations:ro" api migrate --dir /migrations
