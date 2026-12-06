// SPDX-License-Identifier: GPL-3.0-only
//! What differs between Android and the desktop build used for development:
//! storage, shared files, the camera and the transfer notification.

use std::path::PathBuf;

use crate::tr_noop;

mod android;
#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(not(target_os = "android"))]
pub use android::init;
#[cfg(target_os = "android")]
pub use android::*;
#[cfg(not(target_os = "android"))]
pub use desktop::*;

/// Translates a status message of the Java updater, which is English and
/// may end in details after a colon.
pub fn translate_status(msg: &str) -> String {
    let known = [
        tr_noop!("Download failed"),
        tr_noop!("Checksum mismatch"),
        tr_noop!("Installation failed"),
        tr_noop!("Installation cancelled"),
        tr_noop!("Not available"),
    ];
    let (head, detail) = match msg.split_once(": ") {
        Some((head, detail)) => (head, Some(detail)),
        None => (msg, None),
    };
    match known.iter().find(|k| **k == head) {
        Some(k) => match detail {
            Some(detail) => format!("{}: {detail}", crate::i18n::tr(k)),
            None => crate::i18n::tr(k).to_string(),
        },
        None => msg.to_string(),
    }
}

/// A place to browse: internal storage, an SD card, a USB drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub path: PathBuf,
    pub label: String,
    pub removable: bool,
}

/// Something another app shared with Flexwormhole, or a link it opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shared {
    /// Files are still being copied out of the other app.
    Busy,
    /// Files to send; `error` if some could not be read.
    Files {
        files: Vec<PathBuf>,
        error: Option<String>,
    },
    /// Text to send.
    Text(String),
    /// A `wormhole-transfer:` link to receive from.
    Code(String),
}

/// Which settings screen request_all_files_access() opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessScreen {
    AllFilesAccess,
    /// The app's info page, since the device lacks the other one.
    AppInfo,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraState {
    Stopped,
    /// Starting, or waiting for the user to allow the camera.
    Waiting,
    Running,
    Failed,
    Denied,
}

impl CameraState {
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => CameraState::Waiting,
            2 => CameraState::Running,
            3 => CameraState::Failed,
            4 => CameraState::Denied,
            _ => CameraState::Stopped,
        }
    }
}

/// A grayscale camera image.
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    /// How far to turn the image clockwise to show it upright.
    pub rotation: u32,
    pub luma: Vec<u8>,
}

/// What happened when an update was handed to the installer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateInstall {
    /// Android asks the user now.
    Started,
    /// The screen to allow installing apps from Flexwormhole was opened.
    NeedsPermission,
    Failed,
}

/// Parses the JSON that MainActivity.takeShared() returns.
pub fn parse_shared(json: &str) -> Option<Shared> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v.get("busy").and_then(|b| b.as_bool()) == Some(true) {
        return Some(Shared::Busy);
    }
    if let Some(text) = v.get("text").and_then(|t| t.as_str()) {
        return Some(Shared::Text(text.to_string()));
    }
    if let Some(code) = v.get("code").and_then(|t| t.as_str()) {
        return Some(Shared::Code(code.to_string()));
    }
    let files = v.get("files")?.as_array()?;
    Some(Shared::Files {
        files: files
            .iter()
            .filter_map(|f| f.as_str().map(PathBuf::from))
            .collect(),
        error: v.get("error").and_then(|e| e.as_str()).map(String::from),
    })
}

/// Parses the JSON that MainActivity.storageVolumes() returns.
pub fn parse_volumes(json: &str) -> Vec<Volume> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| {
            Some(Volume {
                path: PathBuf::from(v.get("path")?.as_str()?),
                label: v.get("label")?.as_str()?.to_string(),
                removable: v.get("removable")?.as_bool()?,
            })
        })
        .collect()
}

/// Parses MainActivity.takeCameraFrame(): a header of three big-endian
/// ints (width, height, rotation), then the luminance bytes.
pub fn parse_frame(bytes: Vec<u8>) -> Option<Frame> {
    let int = |i: usize| -> Option<u32> {
        Some(u32::from_be_bytes(bytes.get(i..i + 4)?.try_into().ok()?))
    };
    let (width, height, rotation) = (int(0)? as usize, int(4)? as usize, int(8)?);
    if width == 0 || height == 0 || bytes.len() != 12 + width * height {
        return None;
    }
    let mut luma = bytes;
    luma.drain(..12);
    Some(Frame {
        width,
        height,
        rotation,
        luma,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shared_items() {
        assert_eq!(parse_shared(r#"{"busy":true}"#), Some(Shared::Busy));
        assert_eq!(
            parse_shared(r#"{"text":"hi"}"#),
            Some(Shared::Text("hi".into()))
        );
        assert_eq!(
            parse_shared(r#"{"code":"wormhole-transfer:1-a-b"}"#),
            Some(Shared::Code("wormhole-transfer:1-a-b".into()))
        );
        assert_eq!(
            parse_shared(r#"{"files":["/c/0/a.txt"],"error":"x"}"#),
            Some(Shared::Files {
                files: vec![PathBuf::from("/c/0/a.txt")],
                error: Some("x".into())
            })
        );
        assert_eq!(parse_shared("nonsense"), None);
    }

    #[test]
    fn parses_volumes_and_frames() {
        let v = parse_volumes(
            r#"[{"path":"/storage/emulated/0","label":"Interner Speicher","removable":false}]"#,
        );
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].label, "Interner Speicher");
        let mut bytes = vec![0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 90];
        bytes.extend([7, 8]);
        let f = parse_frame(bytes).unwrap();
        assert_eq!(
            (f.width, f.height, f.rotation, f.luma),
            (2, 1, 90, vec![7, 8])
        );
        assert!(parse_frame(vec![0; 13]).is_none());
    }
}
