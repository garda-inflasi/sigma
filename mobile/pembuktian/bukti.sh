#!/usr/bin/env bash
# Pembuktian tahap 0 di ponsel (docs/tasks-app/01-pembuktian.md). Dihapus setelah uji ponsel selesai.
#
#   mobile/pembuktian/bukti.sh android   bangun SDK dan APK rilis arm64/armv7, pasang ke ponsel yang tersambung
#   mobile/pembuktian/bukti.sh mulai     cold start 20 kali di ponsel itu, tulis p95
#   mobile/pembuktian/bukti.sh ios       bangun SDK untuk iPhone, lalu buka Xcode
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
ADB="$HOME/Library/Android/sdk/platform-tools/adb"
APP=id.sementara.garda.garda_bukti
# Hanya untuk skrip ini: JDK 17+ untuk Gradle, dan Swift milik Xcode bila ada toolchain Swift lain yang terpasang.
export JAVA_HOME=${JAVA_HOME_BUKTI:-/opt/homebrew/opt/openjdk@21}
export TOOLCHAINS=com.apple.dt.toolchain.XcodeDefault
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$HOME/Library/Android/sdk/ndk/28.2.13676358}

case "${1:-}" in
android)
  (cd rust && cargo ndk -t arm64-v8a -t armeabi-v7a --platform 28 -o ../app/android/app/src/main/jniLibs build --release --lib)
  (cd app && flutter build apk --release --split-per-abi --target-platform android-arm64,android-arm)
  abi=$("$ADB" -d shell getprop ro.product.cpu.abi | tr -d '\r')
  "$ADB" -d install -r "app/build/app/outputs/flutter-apk/app-$abi-release.apk"
  ;;
mulai)
  "$ADB" -d shell 'getprop ro.product.model; getprop ro.build.version.release; getconf PAGE_SIZE'
  for _ in $(seq 20); do
    "$ADB" -d shell am force-stop $APP; sleep 1
    "$ADB" -d shell am start -W -n $APP/.MainActivity | awk '/TotalTime/{print $2}'
  done | sort -n | awk '{a[NR]=$1} END{print "median " a[int((NR+1)/2)] " ms, p95 " a[int(NR*0.95+0.5)] " ms, terburuk " a[NR] " ms"}'
  ;;
ios)
  (cd rust && IPHONEOS_DEPLOYMENT_TARGET=15.0 cargo build --release --lib --target aarch64-apple-ios)
  (cd app && flutter pub get && open ios/Runner.xcworkspace)
  ;;
*) sed -n '2,7p' "$0" >&2; exit 2 ;;
esac
