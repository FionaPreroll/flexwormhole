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
# Usage: scripts/build-apk.sh [--release] [abi ...]
#        (default ABIs: arm64-v8a armeabi-v7a)
# The APK ends up in android/app/build/outputs/apk/{debug,release}/.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
variant=debug
if [ "${1:-}" = "--release" ]; then
    variant=release
    shift
fi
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
rm -rf android/app/src/main/jniLibs
cargo ndk "${targets[@]}" --platform 26 -o android/app/src/main/jniLibs \
    build --release -p flexwormhole-app --lib

cd android
if [ "$variant" = release ]; then
    ./gradlew --no-daemon assembleRelease
else
    ./gradlew --no-daemon assembleDebug
fi
ls -l "app/build/outputs/apk/$variant/"
