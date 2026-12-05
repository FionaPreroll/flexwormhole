# Patched third-party crates

## i-slint-backend-android-activity 1.19.1

Copy of the Slint Android backend from crates.io, used under GPL-3.0-only
(see its `LICENSES/`). Changes, all marked "Flexwormhole patch" in
`androidwindowadapter.rs`:

- A game controller's D-pad arrives as hat-axis motion events
  (`AXIS_HAT_X`/`AXIS_HAT_Y`). Android's View system turns them into D-pad
  keys, but a NativeActivity app only sees the raw axes, so Slint ignored
  them. The patch turns hat changes into arrow key presses and releases.
- Controller button A sends Return, button B sends Back.

TV remotes send real D-pad keys and worked without the patch.

- Unmapped keys are recorded in `LAST_UNMAPPED_KEY`, which the app shows
  as a hint, to find out what unusual controllers send.

Plan: offer the change upstream to Slint and drop this copy once a Slint
release contains it. When updating Slint, update this copy to the same
version (the crate is pinned with `=`).

## magic-wormhole 0.8.1

Copy of the magic-wormhole crate from crates.io, licensed under EUPL-1.2
(see its `LICENSE`). Left out of the copy: tests, man page, Cargo.lock and
maintainer files. Changes, all marked "Flexwormhole patch":

- `transfer::request_file_or_text` receives a file offer or a text message
  (as `wormhole send --text` sends it). The crate's `request_file` rejects
  text messages, but Flexwormhole needs them to fill the clipboard. It waits
  for the sender's first message before sending its own transit hints,
  since a text sender expects none (`src/transfer/v1.rs`).
- `transfer::send_text` sends a text message (`src/transfer/v1.rs`).
- `src/util.rs`: deprecation warnings of the `time` crate silenced.

Plan: offer text messages upstream and drop this copy once a release
supports them.
