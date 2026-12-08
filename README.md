# Flexwormhole

[![CI](https://github.com/FionaPreroll/flexwormhole/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/FionaPreroll/flexwormhole/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/FionaPreroll/flexwormhole/branch/main/graph/badge.svg)](https://codecov.io/gh/FionaPreroll/flexwormhole)

Send and receive files with the [magic-wormhole](https://magic-wormhole.readthedocs.io/)
protocol on Android, built for TV boxes that have no system file picker and
are driven by a remote control (D-pad).

The app speaks English and German: it follows the system language, which
can be changed in the settings.

Written in Rust with [Slint](https://slint.dev). Status: all planned
features are in, but only the desktop build has been tested end to end so far;
the Android side (storage access, share menu, camera, notification) still
needs testing on real devices.

## Features

- **Built-in file browser** for internal storage, SD cards, USB drives and
  the Download folder, so no system file picker is needed. Select files from
  several folders, or send a whole folder (as a zip file). Needs "All files
  access" (`MANAGE_EXTERNAL_STORAGE`); on boxes without that settings screen:
  `adb shell appops set --uid io.github.fionapreroll.flexwormhole MANAGE_EXTERNAL_STORAGE allow`
- **Remote-friendly**: everything works with the D-pad, OK and Back, also with
  a game controller; touch works too, in landscape and portrait.
- **Receiving codes** with an on-screen keyboard and word suggestions, so a
  few letters per word are enough; or with the system keyboard, by pasting,
  or by scanning a QR code with the camera.
- **QR code** shown next to each code (`wormhole-transfer:` link, as other
  magic-wormhole apps use).
- **Clipboard**: send the clipboard's text, as a text message or as a
  `.txt` file (the `wormhole` command line tool prints received text with
  escapes such as `\n`; a file arrives byte for byte); received text goes
  into the clipboard and can be saved as a file. Compatible with
  `wormhole send --text` and `wormhole receive`.
- **Share menu**: files, media and text shared from other apps are sent
  right away. `wormhole-transfer:` links open the app and start receiving.
- **Background transfers** with a progress notification (foreground
  service), so a transfer goes on when the app is left.
- Received files land in Download/ (or a folder chosen in the settings) and
  never overwrite: a taken name gets a number.
- **Settings** by remote: receive folder, own rendezvous and relay servers,
  help for file access, project page (as a QR code where there is no
  browser), licences and privacy notice. Stored in the app's private folder
  (`settings.json`).
- **English and German**, following the system language or chosen in the
  settings.

## Plan

1. Skeleton and D-pad prototype (done)
2. Transfer core: port the magic-wormhole send/receive code from
   [wormhole-app/wormhole](https://github.com/wormhole-app/wormhole), plus
   text messages, tested against the `wormhole` CLI (done)
3. Built-in file browser with "All files access" and adb fallback (done)
4. Send and receive by remote: code entry with word completion, QR code
   display (done)
5. Clipboard as source and target, Android share menu (done)
6. QR code scanning with the camera (done)
7. Foreground service for long transfers (done)
8. Testing on phones and TV boxes, then maybe F-Droid

## Code layout

- `crates/core`: transfers (magic-wormhole), codes, zip files, file names
- `crates/app`: Slint UI (`ui/app.slint`), app logic (`src/app.rs`), D-pad
  focus (`src/nav.rs`), file browser, QR codes, platform layer
  (`src/platform/`, JNI calls into the Java side on Android)
- `android/`: Gradle project; `MainActivity` (a NativeActivity) adds storage
  access, shared files, camera frames and `TransferService`

## Try it on the desktop

```sh
cargo run -p flexwormhole-app
```

Arrow keys move the focus, Enter selects, Escape works like the remote's Back
button. `cargo run -p flexwormhole-app -- FILE...` or `-- --text TEXT` acts
like sharing from another app, `-- --open wormhole-transfer:CODE` like opening
a link. `FLEXWORMHOLE_RENDEZVOUS` and `FLEXWORMHOLE_TRANSIT` select other
servers (and win over the settings), `FLEXWORMHOLE_DOWNLOADS` the Download
folder, `FLEXWORMHOLE_CONFIG` the folder for `settings.json` (default
`~/.config/flexwormhole`).

## Try the transfer core

`crates/core/examples/fwh.rs` is a small command line that talks to the
`wormhole` CLI or to itself:

```sh
cargo run -p flexwormhole-core --example fwh -- send some/file or/folder
cargo run -p flexwormhole-core --example fwh -- send-text "hello"
cargo run -p flexwormhole-core --example fwh -- receive 7-guitarist-revenge ./in
cargo run -p flexwormhole-core --example fwh -- complete 7-gui
```

`FWH_RENDEZVOUS` and `FWH_TRANSIT` select other servers, e.g. local ones
from `magic-wormhole-mailbox-server` and `magic-wormhole-transit-relay`.

## Build the APK

Needs Rust (Android targets come from `rust-toolchain.toml`),
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk), an Android SDK with platform
36 and build-tools 35 or newer, an NDK and JDK 17:

```sh
cargo install cargo-ndk --locked
export ANDROID_HOME=... ANDROID_NDK_HOME=...
scripts/build-apk.sh            # arm64-v8a and armeabi-v7a, GitHub flavor
adb install android/app/build/outputs/apk/github/debug/app-github-debug.apk
```

CI builds the same APK on every push; download it from the run's artifacts.

There are three flavors, `scripts/build-apk.sh --flavor github|fdroid|play`:

| Flavor | Updates | All files access |
| --- | --- | --- |
| `github` (default, snapshots and releases) | opt-in updater from GitHub releases (Rust feature `self-update`, `REQUEST_INSTALL_PACKAGES`) | yes |
| `fdroid` | by F-Droid; no updater code | yes |
| `play` | by Google Play; no updater code (skeleton, not published) | no |

Version name and code come from the last `vX.Y.Z` tag (`scripts/version.sh`):
code = X·10000000 + Y·100000 + Z·1000 + commits since the tag, so every
snapshot installs over the last release and the next release over every
snapshot. Pushing a tag `vX.Y.Z` runs `.github/workflows/release.yml`, which
publishes the signed APK and `version.json` for the updater.

## Snapshot releases

Every push to `main` also builds a release APK signed with the project's fixed
key and publishes it as the pre-release
[snapshot](https://github.com/FionaPreroll/flexwormhole/releases/tag/snapshot)
([direct APK link](https://github.com/FionaPreroll/flexwormhole/releases/download/snapshot/flexwormhole-snapshot.apk)).
Because the signature stays the same, a new snapshot installs as an update.
It does not install over a debug APK: uninstall that first.

**On a Fire TV or Android TV:** install with ADB over USB/WiFi (with Developer
Mode enabled) or use
[Downloader](https://play.google.com/store/apps/details?id=com.esaba.downloader)
by AFTVnews, enter the code `8962780` (or the short URL `aftv.news/8962780`),
and it downloads and installs `flexwormhole-snapshot.apk` from here.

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
dependencies. `crates/app/licenses.txt` lists every Rust library in the
Android app with its licence text; the app shows it under Settings.
Regenerate it with `scripts/update-licenses.sh` (needs
`cargo install cargo-about --features cli`) when dependencies change.

## Translations

The texts in the code are English: `tr!("...")` in Rust, `@tr("...")` in
Slint. Each language has a gettext file,
`crates/app/lang/<code>/LC_MESSAGES/flexwormhole-app.po`, that Slint compiles
into the app and that `crates/app/src/i18n.rs` reads for the Rust texts.
Longer texts (privacy notice, adb help, update consent) are files in
`crates/app/text/<code>/`. After changing texts:

```sh
scripts/i18n.py update   # add new texts to the .po files, drop old ones
# fill in the empty msgstr lines
scripts/i18n.py check    # CI runs this: every text needs a translation
```

A new language needs a folder under `lang/` and `text/`, a variant in
`Lang` (`src/i18n.rs`) and, for the share menu and notification channel,
`android/app/src/main/res/values-<code>/strings.xml`.

## Store listing

`fastlane/metadata/android/` holds the texts (de-DE, en-US), changelogs
(`changelogs/<versionCode>.txt`), icon, banners and screenshots in the layout
F-Droid reads. `scripts/make-store-images.py` redraws icon and banners; the
screenshots come from the desktop build.

## Privacy

Flexwormhole collects no data. See [PRIVACY.md](PRIVACY.md) for what the
rendezvous and relay servers see.
