// SPDX-License-Identifier: GPL-3.0-only
//! Desktop stand-ins, for development. Files passed on the command line act
//! as if shared from another app.

use std::path::PathBuf;
use std::sync::Mutex;

use super::{AccessScreen, CameraState, Frame, Shared, UpdateInstall, Volume};
use crate::tr;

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
            label: tr!("Home folder").into(),
            removable: false,
        },
        Volume {
            path: "/".into(),
            label: tr!("File system").into(),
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

/// The language of the environment, as gettext reads it.
pub fn system_language() -> String {
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var) {
            let first = value.split(':').next().unwrap_or("");
            if !first.is_empty() && first != "C" && first != "POSIX" {
                return first.to_string();
            }
        }
    }
    String::new()
}

pub fn app_version() -> Option<(String, i64)> {
    None
}

/// For trying the update settings on the desktop: FLEXWORMHOLE_UPDATE_JSON
/// names a local version.json that stands in for the one on GitHub.
pub fn updater_available() -> bool {
    std::env::var_os("FLEXWORMHOLE_UPDATE_JSON").is_some()
}

pub fn update_fetch(_url: &str) -> Option<String> {
    let path = std::env::var_os("FLEXWORMHOLE_UPDATE_JSON")?;
    std::fs::read_to_string(path).ok()
}

pub fn update_download(_url: &str, _sha256: &str) -> Result<PathBuf, String> {
    Err(tr!("There are no updates on the desktop.").into())
}

pub fn update_install(_path: &std::path::Path) -> UpdateInstall {
    UpdateInstall::Failed
}

pub fn update_status() -> Option<String> {
    None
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
