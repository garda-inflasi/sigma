#!/usr/bin/env bash
# Semua pemeriksaan aplikasi dan SDK-nya (mobile/app, mobile/sdk). Dipanggil `make app/check`.
# SDK dan aplikasi diperiksa bersamaan; keluaran masing-masing dicetak utuh setelah selesai.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

langkah() { printf '\n== %s\n' "$1"; }

periksa_sdk() {
  set -euo pipefail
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
}

periksa_aplikasi() {
  set -euo pipefail
  langkah "Impor R1-R3 dan nilai desain"
  python3 scripts/app/check_imports.py
  cd mobile/app
  # Swift milik Xcode, walau ada toolchain Swift lain yang terpasang.
  export TOOLCHAINS=com.apple.dt.toolchain.XcodeDefault
  langkah "Aplikasi: format, analyze, dan tes"
  flutter pub get --enforce-lockfile >/dev/null
  dart format --output=none --set-exit-if-changed lib test testing integration_test
  flutter analyze
  # Huruf digambar berbeda di tiap sistem operasi, jadi golden dibuat dan dibandingkan hanya di macOS.
  if [[ $(uname) == Darwin ]]; then
    flutter test
  else
    echo "Golden dilewati: hanya dibandingkan di macOS."
    flutter test --exclude-tags golden
  fi
}

keluaran=$(mktemp -d)
trap 'rm -rf "$keluaran"' EXIT
(periksa_sdk) >"$keluaran/sdk" 2>&1 & sdk=$!
(periksa_aplikasi) >"$keluaran/aplikasi" 2>&1 & aplikasi=$!
gagal=0
wait $aplikasi || gagal=1
cat "$keluaran/aplikasi"
wait $sdk || gagal=1
cat "$keluaran/sdk"
((gagal == 0)) || { printf '\nPemeriksaan GAGAL.\n'; exit 1; }
printf '\nSemua pemeriksaan aplikasi dan SDK lulus.\n'
