#!/usr/bin/env bash
# Semua pemeriksaan aplikasi dan SDK-nya (mobile/app, mobile/sdk). Dipanggil `make app/check`.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

langkah() { printf '\n== %s\n' "$1"; }

langkah "Batas arsitektur"
cargo xtask check-arch
cd mobile/sdk
langkah "Format"
cargo fmt --all --check
langkah "Tipe hasil generate sama dengan openapi/mobile.json"
cargo run -q --locked -p contract-codegen -- check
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
cd ../app
langkah "Aplikasi: analyze dan tes"
# Swift milik Xcode, walau ada toolchain Swift lain yang terpasang.
export TOOLCHAINS=com.apple.dt.toolchain.XcodeDefault
flutter pub get --enforce-lockfile >/dev/null
flutter analyze
flutter test
printf '\nSemua pemeriksaan aplikasi dan SDK lulus.\n'
