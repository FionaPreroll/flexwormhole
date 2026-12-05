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
