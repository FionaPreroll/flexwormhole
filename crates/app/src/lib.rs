// SPDX-License-Identifier: GPL-3.0-only
//! Flexwormhole app: Slint UI, D-pad navigation and the Android entry point.

mod app;
pub mod browser;
pub mod code_entry;
pub mod i18n;
pub mod jobs;
pub mod nav;
pub mod platform;
pub mod qr;
pub mod settings;
#[cfg(feature = "self-update")]
pub mod update;

slint::include_modules!();

/// Builds the window and runs the event loop until the app quits.
pub fn run() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let _timer = app::App::install(&ui);
    ui.run()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    // Safety: the pointers come from android-activity and live as long as
    // the process.
    unsafe { platform::init(app.vm_as_ptr(), app.activity_as_ptr()) };
    slint::android::init(app).expect("Slint Android backend failed to start");
    run().expect("Flexwormhole UI failed");
}
