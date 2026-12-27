#!/usr/bin/env bash
# Semua pemeriksaan SDK aplikasi (mobile/rust). Dipanggil `make app/periksa`.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

langkah() { printf '\n== %s\n' "$1"; }

langkah "Batas arsitektur"
cargo xtask check-arch
cd mobile/rust
langkah "Format"
cargo fmt --all --check
langkah "Tipe hasil generate sama dengan openapi/mobile.json"
cargo run -q --locked -p kontrak -- periksa
langkah "Clippy"
cargo clippy -q --locked --workspace --all-targets -- -D warnings
langkah "Dependensi"
cargo deny --locked check
langkah "Tes"
cargo test -q --locked --workspace
langkah "http:// ditolak di build rilis"
# Tanpa debug_assertions, seperti build rilis, tetapi hanya untuk crate ini supaya dependensinya tidak dibangun ulang.
hasil=$(cargo test --locked -p garda-sdk-adapters --lib \
  --config 'profile.dev.package.garda-sdk-adapters.debug-assertions=false' plain_http_is_refused)
grep -q '1 passed' <<<"$hasil" || { echo "$hasil"; exit 1; }
printf '\nSemua pemeriksaan SDK aplikasi lulus.\n'
