// SPDX-License-Identifier: GPL-3.0-only
//! Desktop stand-ins, for development. Files passed on the command line act
//! as if shared from another app.

use std::path::PathBuf;
use std::sync::Mutex;

use super::{AccessScreen, CameraState, Frame, Shared, Volume};

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// Makes the next take_shared() return this, like a share from another app.
pub fn simulate_share(shared: Shared) {
    *SHARED.lock().unwrap() = Some(shared);
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/".into())
}

pub fn has_all_files_access() -> bool {
    true
}

pub fn request_all_files_access() -> AccessScreen {
    AccessScreen::None
}

pub fn open_app_settings() -> bool {
    false
}

pub fn volumes() -> Vec<Volume> {
    vec![
        Volume {
            path: home(),
            label: "Persönlicher Ordner".into(),
            removable: false,
        },
        Volume {
            path: "/".into(),
            label: "Dateisystem".into(),
            removable: false,
        },
    ]
}

pub fn download_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FLEXWORMHOLE_DOWNLOADS") {
        return dir.into();
    }
    home().join("Downloads")
}

pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FLEXWORMHOLE_CONFIG") {
        return dir.into();
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("flexwormhole")
}

/// Opens a web page in the desktop's browser; false if that fails.
pub fn open_url(url: &str) -> bool {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(url).spawn().is_ok()
}

pub fn cache_dir() -> PathBuf {
    std::env::temp_dir().join("flexwormhole")
}

pub fn scan_file(_path: &std::path::Path) {}

pub fn take_shared() -> Option<Shared> {
    SHARED.lock().unwrap().take()
}

pub fn has_camera() -> bool {
    false
}

pub fn start_camera() -> CameraState {
    CameraState::Failed
}

pub fn camera_state() -> CameraState {
    CameraState::Stopped
}

pub fn take_camera_frame() -> Option<Frame> {
    None
}

pub fn stop_camera() {}

pub fn transfer_started(_title: &str, _text: &str, _percent: i32) {}

pub fn transfer_progress(_title: &str, _text: &str, _percent: i32) {}

pub fn transfer_finished() {}
