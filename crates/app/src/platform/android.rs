// SPDX-License-Identifier: GPL-3.0-only
//! Calls into MainActivity (android/app/src/main/java) through JNI.
//!
//! Built on every platform so that the desktop build type-checks it, but
//! only used on Android.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::tr;
use jni::objects::{JByteArray, JObject, JString, JValue};
use jni::{Env, JavaVM, jni_sig, jni_str};

use super::{
    AccessScreen, CameraState, Frame, Shared, UpdateInstall, Volume, parse_frame, parse_shared,
    parse_volumes,
};

/// The JavaVM and the activity object, as android-activity hands them out.
static HANDLES: OnceLock<(usize, usize)> = OnceLock::new();

/// Remembers the VM and activity; call once from android_main.
///
/// # Safety
/// The pointers must be AndroidApp::vm_as_ptr() and activity_as_ptr(),
/// which stay valid for the life of the process.
pub unsafe fn init(vm: *mut std::ffi::c_void, activity: *mut std::ffi::c_void) {
    let _ = HANDLES.set((vm as usize, activity as usize));
}

fn with_activity<R>(
    what: &str,
    f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<R>,
) -> Option<R> {
    let &(vm, activity) = HANDLES.get()?;
    let vm = JavaVM::singleton().unwrap_or_else(|_| unsafe {
        // Safety: vm_as_ptr() from android-activity, as documented there.
        JavaVM::from_raw(vm as *mut _)
    });
    let result = vm.attach_current_thread(|env| -> jni::errors::Result<R> {
        let raw = activity as jni::sys::jobject;
        // Safety: the activity outlives the process's native code.
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw)? };
        f(env, &activity)
    });
    match result {
        Ok(v) => Some(v),
        Err(e) => {
            log::warn!("JNI call {what} failed: {e}");
            None
        }
    }
}

fn call_bool(name: &'static str, method: &jni::strings::JNIStr) -> bool {
    with_activity(name, |env, a| {
        env.call_method(a, method, jni_sig!("()Z"), &[])?.z()
    })
    .unwrap_or(false)
}

fn call_int(name: &'static str, method: &jni::strings::JNIStr) -> Option<i32> {
    with_activity(name, |env, a| {
        env.call_method(a, method, jni_sig!("()I"), &[])?.i()
    })
}

fn call_void(name: &'static str, method: &jni::strings::JNIStr) {
    with_activity(name, |env, a| {
        env.call_method(a, method, jni_sig!("()V"), &[])?;
        Ok(())
    });
}

fn call_string(name: &'static str, method: &jni::strings::JNIStr) -> Option<String> {
    with_activity(name, |env, a| {
        let obj = env
            .call_method(a, method, jni_sig!("()Ljava/lang/String;"), &[])?
            .l()?;
        if obj.is_null() {
            return Ok(None);
        }
        let s = env.cast_local::<JString>(obj)?;
        Ok(Some(s.try_to_string(env)?))
    })
    .flatten()
}

fn call_with_string(name: &'static str, method: &jni::strings::JNIStr, arg: &str) {
    with_activity(name, |env, a| {
        let arg = JString::new(env, arg)?;
        env.call_method(
            a,
            method,
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&arg)],
        )?;
        Ok(())
    });
}

fn call_transfer(name: &'static str, method: &jni::strings::JNIStr, t: &str, x: &str, p: i32) {
    with_activity(name, |env, a| {
        let t = JString::new(env, t)?;
        let x = JString::new(env, x)?;
        env.call_method(
            a,
            method,
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;I)V"),
            &[JValue::Object(&t), JValue::Object(&x), JValue::Int(p)],
        )?;
        Ok(())
    });
}

pub fn has_all_files_access() -> bool {
    call_bool("hasAllFilesAccess", jni_str!("hasAllFilesAccess"))
}

/// Opens the system screen for "All files access", or the app's info page
/// where it lacks, as on some TV boxes.
pub fn request_all_files_access() -> AccessScreen {
    match call_int("requestAllFilesAccess", jni_str!("requestAllFilesAccess")) {
        Some(1) => AccessScreen::AllFilesAccess,
        Some(2) => AccessScreen::AppInfo,
        _ => AccessScreen::None,
    }
}

pub fn open_app_settings() -> bool {
    call_bool("openAppSettings", jni_str!("openAppSettings"))
}

pub fn volumes() -> Vec<Volume> {
    call_string("storageVolumes", jni_str!("storageVolumes"))
        .map(|json| parse_volumes(&json))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            vec![Volume {
                path: "/storage/emulated/0".into(),
                label: tr!("Internal storage").into(),
                removable: false,
            }]
        })
}

pub fn download_dir() -> PathBuf {
    call_string("downloadDir", jni_str!("downloadDir"))
        .map(PathBuf::from)
        .unwrap_or_else(|| "/storage/emulated/0/Download".into())
}

fn call_string_args(
    name: &'static str,
    method: &jni::strings::JNIStr,
    args: &[&str],
) -> Option<String> {
    with_activity(name, |env, a| {
        let mut strings = Vec::new();
        for arg in args {
            strings.push(JString::new(env, arg)?);
        }
        let values: Vec<JValue> = strings.iter().map(|s| JValue::Object(s)).collect();
        let sig = match args.len() {
            1 => jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
            _ => jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
        };
        let obj = env.call_method(a, method, sig, &values)?.l()?;
        if obj.is_null() {
            return Ok(None);
        }
        let s = env.cast_local::<JString>(obj)?;
        Ok(Some(s.try_to_string(env)?))
    })
    .flatten()
}

/// Name and code of the installed APK.
/// The system language as a tag such as "de-DE".
pub fn system_language() -> String {
    call_string("systemLanguage", jni_str!("systemLanguage")).unwrap_or_default()
}

pub fn app_version() -> Option<(String, i64)> {
    let s = call_string("appVersion", jni_str!("appVersion"))?;
    let (name, code) = s.split_once('\n')?;
    Some((name.to_string(), code.trim().parse().ok()?))
}

/// True in the GitHub build, which can update itself.
pub fn updater_available() -> bool {
    call_bool("updaterAvailable", jni_str!("updaterAvailable"))
}

/// Fetches a small text file over https; blocks.
pub fn update_fetch(url: &str) -> Option<String> {
    call_string_args("updateFetch", jni_str!("updateFetch"), &[url])
}

/// Downloads and checks an update APK; blocks. Returns its path.
pub fn update_download(url: &str, sha256: &str) -> Result<PathBuf, String> {
    match call_string_args("updateDownload", jni_str!("updateDownload"), &[url, sha256]) {
        Some(s) if s.starts_with('!') => Err(s[1..].to_string()),
        Some(s) => Ok(s.into()),
        None => Err("Download failed".into()),
    }
}

/// Hands the APK to Android's installer.
pub fn update_install(path: &Path) -> UpdateInstall {
    let code = with_activity("updateInstall", |env, a| {
        let arg = JString::new(env, path.to_string_lossy())?;
        env.call_method(
            a,
            jni_str!("updateInstall"),
            jni_sig!("(Ljava/lang/String;)I"),
            &[JValue::Object(&arg)],
        )?
        .i()
    });
    match code {
        Some(0) => UpdateInstall::Started,
        Some(1) => UpdateInstall::NeedsPermission,
        _ => UpdateInstall::Failed,
    }
}

/// The installer's last error or cancellation, once.
pub fn update_status() -> Option<String> {
    call_string("updateStatus", jni_str!("updateStatus"))
}

pub fn config_dir() -> PathBuf {
    call_string("filesDir", jni_str!("filesDir"))
        .map(PathBuf::from)
        .unwrap_or_else(|| cache_dir().join("config"))
}

/// Opens a web page in the browser; false if there is no browser.
pub fn open_url(url: &str) -> bool {
    with_activity("openUrl", |env, a| {
        let arg = JString::new(env, url)?;
        env.call_method(
            a,
            jni_str!("openUrl"),
            jni_sig!("(Ljava/lang/String;)Z"),
            &[JValue::Object(&arg)],
        )?
        .z()
    })
    .unwrap_or(false)
}

pub fn cache_dir() -> PathBuf {
    call_string("cacheDir", jni_str!("cacheDir"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

pub fn scan_file(path: &Path) {
    call_with_string("scanFile", jni_str!("scanFile"), &path.to_string_lossy());
}

pub fn take_shared() -> Option<Shared> {
    call_string("takeShared", jni_str!("takeShared")).and_then(|json| parse_shared(&json))
}

pub fn has_camera() -> bool {
    call_bool("hasCamera", jni_str!("hasCamera"))
}

pub fn start_camera() -> CameraState {
    CameraState::from_code(call_int("startCamera", jni_str!("startCamera")).unwrap_or(3))
}

pub fn camera_state() -> CameraState {
    CameraState::from_code(call_int("cameraState", jni_str!("cameraState")).unwrap_or(0))
}

pub fn take_camera_frame() -> Option<Frame> {
    with_activity("takeCameraFrame", |env, a| {
        let obj = env
            .call_method(a, jni_str!("takeCameraFrame"), jni_sig!("()[B"), &[])?
            .l()?;
        if obj.is_null() {
            return Ok(None);
        }
        let array = env.cast_local::<JByteArray>(obj)?;
        Ok(Some(env.convert_byte_array(&array)?))
    })
    .flatten()
    .and_then(parse_frame)
}

pub fn stop_camera() {
    call_void("stopCamera", jni_str!("stopCamera"));
}

pub fn transfer_started(title: &str, text: &str, percent: i32) {
    call_transfer(
        "transferStarted",
        jni_str!("transferStarted"),
        title,
        text,
        percent,
    );
}

pub fn transfer_progress(title: &str, text: &str, percent: i32) {
    call_transfer(
        "transferProgress",
        jni_str!("transferProgress"),
        title,
        text,
        percent,
    );
}

pub fn transfer_finished() {
    call_void("transferFinished", jni_str!("transferFinished"));
}
