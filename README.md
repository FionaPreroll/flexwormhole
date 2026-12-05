# Flexwormhole

Send and receive files with the [magic-wormhole](https://magic-wormhole.readthedocs.io/)
protocol on Android, built for TV boxes that have no system file picker and
are driven by a remote control (D-pad).

Written in Rust with [Slint](https://slint.dev). Status: **milestone 1**, a
prototype that checks D-pad navigation on real TV hardware. It cannot transfer
files yet.

## Plan

1. Skeleton and D-pad prototype (this)
2. Transfer core: port the magic-wormhole send/receive code from
   [wormhole-app/wormhole](https://github.com/wormhole-app/wormhole), test it
   against the `wormhole` CLI
3. Built-in file browser (internal storage, USB, SD) using "All files access"
   (`MANAGE_EXTERNAL_STORAGE`), with an adb fallback for boxes that lack the
   settings screen
4. Send and receive by remote: code entry with word completion, receive code
   shown as a QR code
5. Foreground service for long transfers, release APK, maybe F-Droid

## Try it on the desktop

```sh
cargo run -p flexwormhole-app
```

Arrow keys move the focus, Enter selects, Escape works like the remote's Back
button.

## Build the APK

Needs Rust (Android targets come from `rust-toolchain.toml`),
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk), an Android SDK with platform
36 and build-tools 35 or newer, an NDK and JDK 17:

```sh
cargo install cargo-ndk --locked
export ANDROID_HOME=... ANDROID_NDK_HOME=...
scripts/build-apk.sh            # arm64-v8a and armeabi-v7a
adb install android/app/build/outputs/apk/debug/app-debug.apk
```

CI builds the same APK on every push; download it from the run's artifacts.

## Snapshot releases

Every push to `main` also builds a release APK signed with the project's fixed
key and publishes it as the pre-release
[snapshot](https://github.com/FionaPreroll/flexwormhole/releases/tag/snapshot)
([direct APK link](https://github.com/FionaPreroll/flexwormhole/releases/download/snapshot/flexwormhole-snapshot.apk)).
Because the signature stays the same, a new snapshot installs as an update.
It does not install over a debug APK: uninstall that first.

The key lives in the GitHub environment `android-release`
(see `.github/workflows/snapshot.yml`). To create it:

```sh
keytool -genkeypair -storetype PKCS12 -keystore flexwormhole-release.p12 \
    -alias flexwormhole -keyalg RSA -keysize 4096 -validity 10000 \
    -dname "CN=Flexwormhole"
base64 -w0 flexwormhole-release.p12 | gh secret set ANDROID_KEYSTORE_BASE64 --env android-release
gh secret set ANDROID_KEYSTORE_PASSWORD --env android-release   # prompts
gh secret set ANDROID_KEY_ALIAS --env android-release --body flexwormhole
```

Keep a backup of the keystore: without it, later APKs can't update installed ones.

## License

Flexwormhole is free software, licensed under the
[GNU General Public License version 3 only](LICENSE) (GPL-3.0-only).
See [NOTICE](NOTICE) for the code it reuses and the licenses of its
dependencies.
