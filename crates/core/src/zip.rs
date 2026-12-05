// SPDX-License-Identifier: GPL-3.0-only
// Derived from wormhole-app/wormhole (rust/src/wormhole/zip.rs at 9b6c328),
// Copyright (C) 2025 Lukas Heiligenbrunner, GPL-3.0-or-later.
// Changes: streams each file instead of reading it into memory (large
// files on TV boxes), returns errors instead of sending events.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use zip::CompressionMethod;
use zip::write::{ExtendedFileOptions, FileOptions};

use crate::CancelToken;

/// Packs `files` (path on disk, name inside the archive) into a new zip
/// file in `dir`. Calls `progress(done, total)` per file. Returns None if
/// cancelled; the partial file is removed then.
pub fn create_zip(
    files: &[(PathBuf, String)],
    dir: &Path,
    mut progress: impl FnMut(u64, u64),
    cancel: &CancelToken,
) -> io::Result<Option<PathBuf>> {
    let path = dir.join(format!("flexwormhole-{}.zip", fastrand::u32(..)));
    let result = write_zip(&path, files, &mut progress, cancel);
    match result {
        Ok(true) => Ok(Some(path)),
        Ok(false) => {
            let _ = std::fs::remove_file(&path);
            Ok(None)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}

fn write_zip(
    path: &Path,
    files: &[(PathBuf, String)],
    progress: &mut impl FnMut(u64, u64),
    cancel: &CancelToken,
) -> io::Result<bool> {
    let mut zip = zip::ZipWriter::new(File::create(path)?);
    let options: FileOptions<ExtendedFileOptions> = FileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true)
        .unix_permissions(0o644);
    let total = files.len() as u64;
    progress(0, total);
    for (done, (fs_path, zip_path)) in (1..).zip(files) {
        if cancel.is_cancelled() {
            return Ok(false);
        }
        zip.start_file(zip_path.as_str(), options.clone())?;
        io::copy(&mut File::open(fs_path)?, &mut zip)?;
        progress(done, total);
    }
    zip.finish()?;
    Ok(true)
}

/// Lists all files below `folder`, with their path relative to the folder's
/// parent, so that the archive contains the folder itself. Unreadable
/// subfolders are skipped.
pub fn list_folder(folder: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    let base = folder.parent().unwrap_or(folder);
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if dir == folder => return Err(e),
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                let rel = path.strip_prefix(base).unwrap_or(&path);
                let name = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((path, name));
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn zips_folder_with_relative_names() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("logs");
        std::fs::create_dir_all(folder.join("old")).unwrap();
        std::fs::write(folder.join("a.txt"), "alpha").unwrap();
        std::fs::write(folder.join("old/b.txt"), "beta").unwrap();

        let files = list_folder(&folder).unwrap();
        let names: Vec<_> = files.iter().map(|f| f.1.as_str()).collect();
        assert_eq!(names, ["logs/a.txt", "logs/old/b.txt"]);

        let mut steps = Vec::new();
        let zip_path = create_zip(
            &files,
            tmp.path(),
            |d, t| steps.push((d, t)),
            &CancelToken::new(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(steps, [(0, 2), (1, 2), (2, 2)]);

        let mut archive = zip::ZipArchive::new(File::open(zip_path).unwrap()).unwrap();
        let mut content = String::new();
        archive
            .by_name("logs/old/b.txt")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "beta");
    }

    #[test]
    fn cancel_removes_partial_zip() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a"), "x").unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        let files = vec![(tmp.path().join("a"), "a".to_string())];
        let out = tempfile::tempdir().unwrap();
        assert!(
            create_zip(&files, out.path(), |_, _| {}, &cancel)
                .unwrap()
                .is_none()
        );
        assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
    }
}
