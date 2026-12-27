#!/usr/bin/env bash
# Build a release of the app together with its SDK: build.sh android|ios [dev|staging|prod]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../mobile"

flavor=${2:-staging}
config=config/$flavor.json
[[ -f app/$config ]] || { echo "No such flavor: $flavor" >&2; exit 2; }
# The SDK of a release accepts only https, so any other address could never work.
grep -q '"API_BASE_URL": "https://' "app/$config" || { echo "app/$config has no https address" >&2; exit 2; }
options=(--release --flavor "$flavor" --dart-define-from-file="$config")
# Google and Firebase, not in git; see app/config/local.example.json. Without them those features stay off.
if [[ -f app/config/$flavor.local.json ]]; then options+=(--dart-define-from-file="config/$flavor.local.json"); fi

case "${1:-}" in
android)
  # Gradle needs JDK 17+.
  export JAVA_HOME=${APP_JAVA_HOME:-/opt/homebrew/opt/openjdk@21}
  export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$HOME/Library/Android/sdk/ndk/28.2.13676358}
  (cd sdk && cargo ndk -t arm64-v8a -t armeabi-v7a --platform 28 -o ../app/android/app/src/main/jniLibs \
    build --release --locked --lib -p garda-sdk-ffi)
  cd app && flutter build apk "${options[@]}" --split-per-abi --target-platform android-arm64,android-arm
  ;;
ios)
  # The Swift of Xcode, even when another Swift toolchain is installed.
  export TOOLCHAINS=com.apple.dt.toolchain.XcodeDefault
  (cd sdk && IPHONEOS_DEPLOYMENT_TARGET=15.0 cargo build --release --locked --lib -p garda-sdk-ffi --target aarch64-apple-ios)
  cd app && flutter build ios "${options[@]}" --no-codesign
  ;;
*) sed -n '2p' "$0" >&2; exit 2 ;;
esac
