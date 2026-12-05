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
//
// Three distributions (product flavors), built from the same code:
//   github  APKs on GitHub releases; the only one with the opt-in updater
//           (REQUEST_INSTALL_PACKAGES, Java in src/github, Rust feature
//           self-update, set by scripts/build-apk.sh)
//   fdroid  F-Droid; no updater, F-Droid updates the app
//   play    Google Play; no updater and no "All files access", which Play
//           does not allow for picking files (only a skeleton so far)
// src/noupdate holds the updater stand-in of fdroid and play.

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
        // From the last git tag, see scripts/version.sh (build-apk.sh
        // sets these); every build of main installs over the last release.
        versionCode = System.getenv("FLEXWORMHOLE_VERSION_CODE")?.toInt() ?: 1
        versionName = System.getenv("FLEXWORMHOLE_VERSION_NAME") ?: "0.1.0"
    }

    flavorDimensions += "dist"
    productFlavors {
        create("github") { dimension = "dist" }
        create("fdroid") { dimension = "dist" }
        create("play") { dimension = "dist" }
    }
    sourceSets {
        getByName("fdroid").java.srcDir("src/noupdate/java")
        getByName("play").java.srcDir("src/noupdate/java")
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
