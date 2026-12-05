// SPDX-License-Identifier: GPL-3.0-only
//
// Packages the Rust library built by scripts/build-apk.sh (cargo-ndk puts it
// into src/main/jniLibs). MainActivity, a NativeActivity, loads
// libflexwormhole.so; its Java code only adds what the NDK lacks (see
// src/main/java).
//
// Release signing comes from environment variables, set by the snapshot
// workflow from the "android-release" GitHub environment:
//   FLEXWORMHOLE_KEYSTORE           path to a PKCS12 keystore
//   FLEXWORMHOLE_KEYSTORE_PASSWORD  its password (also the key's password)
//   FLEXWORMHOLE_KEY_ALIAS          alias of the signing key
// Without them, assembleRelease builds an unsigned APK.

plugins {
    id("com.android.application")
}

val releaseKeystore: String? = System.getenv("FLEXWORMHOLE_KEYSTORE")

android {
    namespace = "io.github.fionapreroll.flexwormhole"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.fionapreroll.flexwormhole"
        // Android 8. The target device is an Android 11 TV box.
        minSdk = 26
        targetSdk = 36
        // CI passes a growing number, so each snapshot installs as an update.
        versionCode = System.getenv("FLEXWORMHOLE_VERSION_CODE")?.toInt() ?: 1
        versionName = System.getenv("FLEXWORMHOLE_VERSION_NAME") ?: "0.1.0"
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storeType = "PKCS12"
                storePassword = System.getenv("FLEXWORMHOLE_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("FLEXWORMHOLE_KEY_ALIAS")
                keyPassword = System.getenv("FLEXWORMHOLE_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }

    packaging {
        jniLibs {
            // NativeActivity loads the library from the APK's lib/ folder.
            useLegacyPackaging = true
        }
    }
}
