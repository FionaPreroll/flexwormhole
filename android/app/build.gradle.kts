// SPDX-License-Identifier: GPL-3.0-only
//
// Packages the Rust library built by scripts/build-apk.sh (cargo-ndk puts it
// into src/main/jniLibs). The app has no Java code of its own yet: its only
// activity is android.app.NativeActivity, which loads libflexwormhole.so.

plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.fionapreroll.flexwormhole"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.fionapreroll.flexwormhole"
        // Android 8. The target device is an Android 11 TV box.
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    packaging {
        jniLibs {
            // NativeActivity loads the library from the APK's lib/ folder.
            useLegacyPackaging = true
        }
    }
}
