#!/usr/bin/env bash
# Semua pemeriksaan sebelum perubahan api-mobile dianggap selesai (`make mobile/periksa`). Berhenti di kegagalan pertama.
# Butuh kontainer PostgreSQL (PG_CONTAINER) dan templat uji: scripts/uji/rust.sh siapkan
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
export SQLX_OFFLINE=true
# make meneruskan isi .env ke sini: kunci sumber asli, dan JSON yang rusak karena tanda kutipnya ikut. Tes crawler
# mengatur sendiri yang dibutuhkannya.
unset BPS_API_KEY BAPANAS_API_KEY BPS_VARIABEL_JSON
# Crate yang sudah mengikuti rustfmt; sisanya menyusul saat contextnya dipindah.
RAPI=(api-mobile fcm gambar harga http-mobile identity lapangan notifikasi pg-app xtask)
MIN_DISK_GB=${MIN_DISK_GB:-8}

langkah() { printf '\n== %s\n' "$*"; }

langkah "Ruang disk"
sisa=$(df -Pk . | awk 'NR==2 {print int($4 / 1048576)}')
echo "$sisa GB kosong"
[ "$sisa" -ge "$MIN_DISK_GB" ] || { echo "Butuh minimal $MIN_DISK_GB GB; build penuh bisa memenuhi disk." >&2; exit 1; }

langkah "Batas arsitektur"
cargo xtask check-arch
langkah "Format"
for p in "${RAPI[@]}"; do cargo fmt -p "$p" --check; done
langkah "Clippy"
cargo clippy --workspace --all-targets --locked -- -D warnings
langkah "Data luring sqlx"
scripts/uji/sqlx.sh periksa
langkah "OpenAPI"
cargo run -q -p api-mobile -- openapi | diff -u openapi/mobile.json - \
  || { echo "openapi/mobile.json usang: jalankan make mobile/openapi" >&2; exit 1; }
langkah "Kompatibilitas kontrak"
python3 scripts/uji/kontrak_mobile.py uji
python3 scripts/uji/kontrak_mobile.py
langkah "Dependensi"
cargo deny --locked check
langkah "Tes"
scripts/uji/rust.sh
