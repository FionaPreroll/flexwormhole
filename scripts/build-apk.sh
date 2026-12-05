#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
#
# Builds an APK of Flexwormhole: debug-signed by default, or with
# --release a release APK, signed if FLEXWORMHOLE_KEYSTORE and friends are
# set (see android/app/build.gradle.kts).
#
# Needs: Rust with the Android targets (see rust-toolchain.toml), cargo-ndk,
# an Android SDK with platform 36 and build-tools >= 35 (ANDROID_HOME),
# an NDK (ANDROID_NDK_HOME) and JDK 17.
#
# Usage: scripts/build-apk.sh [--release] [--flavor github|fdroid|play] [abi ...]
#        (defaults: debug, github, ABIs arm64-v8a armeabi-v7a)
# The APK ends up in android/app/build/outputs/apk/<flavor>/<debug|release>/.
# Version name and code come from scripts/version.sh unless
# FLEXWORMHOLE_VERSION_NAME and FLEXWORMHOLE_VERSION_CODE are set.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
variant=debug
flavor=github
while [ $# -gt 0 ]; do
    case "$1" in
        --release) variant=release; shift ;;
        --flavor) flavor="$2"; shift 2 ;;
        *) break ;;
    esac
done
case "$flavor" in
    github) features=(--features self-update) ;;
    fdroid|play) features=() ;;
    *) echo "Unknown flavor $flavor" >&2; exit 1 ;;
esac
abis=("$@")
[ ${#abis[@]} -gt 0 ] || abis=(arm64-v8a armeabi-v7a)

targets=()
for abi in "${abis[@]}"; do targets+=(-t "$abi"); done

# Slint compiles a small Java helper against android.jar. cargo-ndk exports
# ANDROID_PLATFORM (our minSdk), whose platform is often not installed, so
# point the build at the newest installed platform instead.
if [ -z "${ANDROID_JAR:-}" ]; then
    sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
    ANDROID_JAR="$(ls -d "$sdk"/platforms/android-*/android.jar 2>/dev/null | sort -V | tail -n 1)"
    [ -n "$ANDROID_JAR" ] || { echo "No Android platform found in ANDROID_HOME ($sdk)" >&2; exit 1; }
    export ANDROID_JAR
fi

cd "$root"
if [ -z "${FLEXWORMHOLE_VERSION_CODE:-}" ]; then
    { read -r FLEXWORMHOLE_VERSION_NAME; read -r FLEXWORMHOLE_VERSION_CODE; } < <(scripts/version.sh)
    export FLEXWORMHOLE_VERSION_NAME FLEXWORMHOLE_VERSION_CODE
fi
echo "Version $FLEXWORMHOLE_VERSION_NAME ($FLEXWORMHOLE_VERSION_CODE), flavor $flavor"

rm -rf android/app/src/main/jniLibs
cargo ndk "${targets[@]}" --platform 26 -o android/app/src/main/jniLibs \
    build --release -p flexwormhole-app --lib "${features[@]}"

cd android
task="assemble${flavor^}${variant^}"
./gradlew --no-daemon "$task"
ls -l "app/build/outputs/apk/$flavor/$variant/"
