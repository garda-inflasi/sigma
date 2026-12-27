#!/usr/bin/env bash
# Berhenti bila stack pengembangan sedang menyala. Demo memakai nama kontainer yang sama, jadi menyalakannya akan mengganti
# kontainer dev dengan yang memakai volume dan port demo. Dipanggil `make docker/demo/up`.
set -euo pipefail

PG_CONTAINER=${PG_CONTAINER:-garda-postgres}
[[ "$(docker inspect "$PG_CONTAINER" --format '{{.State.Running}}' 2>/dev/null)" == true ]] || exit 0
volume=$(docker inspect "$PG_CONTAINER" \
  --format '{{range .Mounts}}{{if eq .Destination "/var/lib/postgresql/data"}}{{.Name}}{{end}}{{end}}')
[[ "$volume" == *demo* ]] && exit 0
echo "$PG_CONTAINER sedang memakai volume '$volume' (bukan demo). Matikan dulu stack dev dengan \`make docker/down\`;" >&2
echo "datanya tetap ada di volume itu." >&2
exit 1
