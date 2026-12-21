#!/usr/bin/env bash
# ==============================================================================
#  Garda Inflasi — scripts/routing/build-tiles.sh
#  Builds the road tiles of the routing engine (Valhalla) ON THE LAPTOP. The VM
#  only serves the finished archive; building there would need far more RAM and
#  disk than it has.
#
#  Steps: download OpenStreetMap Sumatra (Geofabrik) and check its md5 → clip to
#  Aceh with its islands and the roads over the border (Kutacane–Subulussalam
#  runs through North Sumatra) → drop ferry lines (sea legs come from the tables
#  `pelabuhan` and `rute_penyeberangan`) → build → pack one tar.
#
#  Emergency roads: some main roads broken by the 2025 floods lead over a small
#  temporary road. emergency-roads.txt lists these, because long routes would
#  skip them otherwise and make a detour of hundreds of kilometres.
#
#  Speeds: a posted limit is not a travel speed, so `maxspeed` is dropped and
#  every road class gets the speed in speeds.json. National roads are fitted to
#  the 2.1–2.2 hours per 100 km that Bina Marga measured in 2021:
#  https://ekonomi.bisnis.com/read/20211026/45/1458535/kementerian-pupr-targetkan-waktu-tempuh-jaringan-jalan-capai-19-jam-per-100-km-di-2024
#
#  Usage:
#      bash scripts/routing/build-tiles.sh [options]
#
#  Options:
#      --out DIR     Where the result goes (default: data/routing)
#      --pbf FILE    Use an OSM extract that is already on disk (no download)
#      --smoke       Start the engine on the result and ask two distances
#      -h, --help    Show this help
#
#  Result in DIR:
#      valhalla.json   engine settings with limits fitted to Aceh
#      tiles.tar       road tiles, served straight from this file
#      SHA256SUMS, SUMBER.txt
#
#  Copy to the VM (about once per quarter, or when a new road opens):
#      rsync -avP data/routing/ <user>@<vm>:<remote dir>/data/routing/
#  Then, on the VM, in the remote dir:
#      (cd data/routing && sha256sum -c SHA256SUMS)
#      set COMPOSE_PROFILES=routing in .env, then start the service once (a
#      deploy does not start or restart it):
#      docker compose --project-directory . -f compose/compose.yaml \
#        -f compose/compose.prod.yaml up -d --no-deps valhalla
#  After new tiles, run the last command with --force-recreate.
#
#  Needs Docker, curl, about 2 GB of free disk and 3 GB of Docker memory.
#  Map data © OpenStreetMap contributors, ODbL 1.0.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../lib/common.sh
source "${SCRIPT_DIR}/../lib/common.sh"

# Keep this tag equal to the `valhalla` service in docker/compose.yaml.
VALHALLA_IMAGE="${VALHALLA_IMAGE:-ghcr.io/valhalla/valhalla:3.6.0}"
OSMIUM_BASE="debian:bookworm-slim"
PBF_URL="${SUMATRA_PBF_URL:-https://download.geofabrik.de/asia/indonesia/sumatra-latest.osm.pbf}"
BBOX="94.8,1.7,99.2,6.3"
SMOKE_PORT="${SMOKE_PORT:-18003}"

OUT="$(cd "${SCRIPT_DIR}/../.." && pwd)/data/routing"
PBF=""
SMOKE=0

usage() { sed -n '2,45p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out)   shift; OUT="${1:?--out butuh nama direktori}" ;;
    --pbf)   shift; PBF="${1:?--pbf butuh nama berkas}" ;;
    --smoke) SMOKE=1 ;;
    -h|--help) usage; exit 0 ;;
    *) die "Opsi tidak dikenal: $1" "Jalankan 'bash scripts/routing/build-tiles.sh --help'." ;;
  esac
  shift
done

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$(mktemp -d "${OUT}/.build.XXXXXX")"
SMOKE_NAME="garda-routing-smoke-$$"
cleanup() {
  docker rm -f "$SMOKE_NAME" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

if [[ -z "$PBF" ]]; then
  log_info "Mengunduh OpenStreetMap Sumatra (sekitar 285 MB)..."
  curl -fL --retry 3 --progress-bar -o "$WORK/sumatra.osm.pbf" "$PBF_URL"
  expected="$(curl -fsSL "${PBF_URL}.md5" | awk '{print $1}')"
  actual="$(openssl md5 -r "$WORK/sumatra.osm.pbf" | awk '{print $1}')"
  [[ "$expected" == "$actual" ]] || die "md5 unduhan OSM tidak cocok" "Ulangi; berkas mungkin terpotong."
  PBF="$WORK/sumatra.osm.pbf"
fi
PBF="$(cd "$(dirname "$PBF")" && pwd)/$(basename "$PBF")"

log_info "Memotong ke Aceh (${BBOX}) lalu membuang garis feri dan batas kecepatan..."
awk '!/^#/ && NF == 2 { printf "/^w%s /s/([T,])highway=[a-z_]+/\\1highway=%s/\n", $1, $2 }' \
  "${SCRIPT_DIR}/emergency-roads.txt" > "$WORK/darurat.sed"
docker run --rm -v "$PBF:/in.osm.pbf:ro" -v "$WORK:/work" "$OSMIUM_BASE" bash -euc "
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq && apt-get install -y -qq --no-install-recommends osmium-tool >/dev/null
  osmium fileinfo -g header.option.osmosis_replication_timestamp /in.osm.pbf > /work/tanggal || true
  osmium extract --no-progress --bbox $BBOX --strategy complete_ways -o /work/potong.osm.pbf /in.osm.pbf
  osmium tags-filter --no-progress --invert-match -f opl -o - /work/potong.osm.pbf w/route=ferry \
    | sed -E '/^w/{s/,maxspeed[^=, ]*=[^, ]*//g;s/ Tmaxspeed[^=, ]*=[^, ]*,?/ T/}' \
    | sed -E -f /work/darurat.sed \
    | osmium cat --no-progress -F opl -o /work/aceh.osm.pbf -
  rm /work/potong.osm.pbf
"

log_info "Membangun ubin jalan..."
cp "${SCRIPT_DIR}/speeds.json" "$WORK/speeds.json"
# max_exclude_polygons_length: 50 closures with the largest radius (10 km) are about 3,300 km of outline.
docker run --rm -v "$WORK:/work" --entrypoint bash "$VALHALLA_IMAGE" -euc "
  valhalla_build_config \
    --mjolnir-tile-dir /work/tiles --mjolnir-tile-extract /work/tiles.tar \
    --mjolnir-concurrency 4 --mjolnir-max-cache-size 536870912 \
    --mjolnir-include-bicycle False --mjolnir-include-pedestrian False \
    --mjolnir-default-speeds-config /work/speeds.json \
    > /work/build.json
  valhalla_build_tiles -c /work/build.json /work/aceh.osm.pbf 2>&1 | grep -E 'ERROR|Finished|Number of' || true
  valhalla_build_extract -c /work/build.json --overwrite
  valhalla_build_config \
    --mjolnir-tile-dir '' --mjolnir-tile-extract /routing/tiles.tar \
    --mjolnir-admin '' --mjolnir-timezone '' --mjolnir-landmarks '' --mjolnir-traffic-extract '' \
    --mjolnir-transit-dir '' --mjolnir-transit-feeds-dir '' \
    --mjolnir-max-cache-size 67108864 --thor-clear-reserved-memory True \
    --loki-actions route,sources_to_targets,status \
    --httpd-service-listen 'tcp://*:8002' --httpd-service-timeout-seconds 20 \
    --service-limits-max-exclude-polygons-length 4000000 \
    --service-limits-truck-max-matrix-distance 1500000 \
    --service-limits-auto-max-matrix-distance 1500000 \
    --service-limits-max-distance-disable-hierarchy-culling 1500000 \
    > /work/valhalla.json
"
[[ -s "$WORK/tiles.tar" ]] || die "Ubin jalan tidak terbentuk" "Periksa memori Docker (butuh sekitar 3 GB)."

mv -f "$WORK/tiles.tar" "$WORK/valhalla.json" "$OUT/"
{
  echo "Sumber  : ${PBF_URL}"
  echo "Data OSM: $(cat "$WORK/tanggal" 2>/dev/null || echo '-')"
  echo "Kotak   : ${BBOX}, tanpa garis feri"
  echo "Mesin   : ${VALHALLA_IMAGE}"
  echo "Dibangun: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "© OpenStreetMap contributors, ODbL 1.0 (https://www.openstreetmap.org/copyright)"
} > "$OUT/SUMBER.txt"
(cd "$OUT" && shasum -a 256 tiles.tar valhalla.json > SHA256SUMS)

if [[ "$SMOKE" == 1 ]]; then
  docker run -d --name "$SMOKE_NAME" -p "127.0.0.1:${SMOKE_PORT}:8002" -v "$OUT:/routing:ro" \
    --entrypoint valhalla_service "$VALHALLA_IMAGE" /routing/valhalla.json 1 >/dev/null
  # Matrix kilometres between two points; the matrix is what the optimiser uses.
  tanya_km() {
    curl -fsS -m 10 "http://127.0.0.1:${SMOKE_PORT}/sources_to_targets" -H 'content-type: application/json' \
      -d "{\"sources\":[{\"lat\":$1,\"lon\":$2}],\"targets\":[{\"lat\":$3,\"lon\":$4}],\"costing\":\"truck\"}" 2>/dev/null \
      | grep -o '"distance":[0-9]*' | head -1 | cut -d: -f2 || true
  }
  km=""
  for _ in $(seq 1 20); do
    km="$(tanya_km 5.55 95.32 4.14 96.13)"
    [[ -n "$km" ]] && break
    sleep 1
  done
  [[ -n "$km" ]] || die "Mesin rute tidak menjawab" "Lihat: docker logs ${SMOKE_NAME}"
  log_info "Banda Aceh → Meulaboh: ${km} km"
  km="$(tanya_km 3.98 97.35 3.49 97.80)"
  log_info "Blangkejeren → Kutacane: ${km:-?} km"
  [[ "${km:-999}" -lt 200 ]] || log_warn "Jalan utama Blangkejeren–Kutacane tampak putus di OSM; periksa scripts/routing/emergency-roads.txt."
fi

log_info "Selesai: $(du -h "$OUT/tiles.tar" | cut -f1) di ${OUT}"
