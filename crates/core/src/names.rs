// SPDX-License-Identifier: GPL-3.0-only
// Filename sanitizing derived from wormhole-app/wormhole
// (rust/src/wormhole/helpers.rs at 9b6c328), Copyright (C) 2025 Lukas
// Heiligenbrunner, GPL-3.0-or-later. Changes: Android rules on every
// platform (we only target Android), numbered names instead of "(copy)".

use std::path::{Path, PathBuf};

/// Characters that FAT and ext filesystems on Android refuse, after
/// android.os.FileUtils. Received names are untrusted, so they get
/// replaced, including path separators.
fn is_valid_filename_char(c: char) -> bool {
    !(c.is_control() || matches!(c, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|'))
}

/// Makes a file name received from a peer safe to create in a folder.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if is_valid_filename_char(c) { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim();
    // "." and ".." would point outside the file; an empty name is no file.
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '.') {
        "received-file".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Returns `dir/name`, or `dir/stem (n).ext` with the lowest n whose path
/// does not exist yet. None if all numbers up to 9999 are taken.
pub fn free_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let first = dir.join(name);
    if !first.exists() {
        return Some(first);
    }
    let as_path = Path::new(name);
    let stem = as_path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = as_path.extension().and_then(|s| s.to_str());
    (1..10_000)
        .map(|n| match ext {
            Some(ext) => dir.join(format!("{stem} ({n}).{ext}")),
            None => dir.join(format!("{stem} ({n})")),
        })
        .find(|p| !p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_untrusted_names() {
        assert_eq!(sanitize_filename("report.txt"), "report.txt");
        assert_eq!(sanitize_filename("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(sanitize_filename("a:b*c?.log"), "a_b_c_.log");
        assert_eq!(sanitize_filename(".."), "received-file");
        assert_eq!(sanitize_filename("  "), "received-file");
        assert_eq!(sanitize_filename("line\nbreak"), "line_break");
    }

    #[test]
    fn numbers_taken_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert_eq!(free_path(d, "a.txt").unwrap(), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), "x").unwrap();
        assert_eq!(free_path(d, "a.txt").unwrap(), d.join("a (1).txt"));
        std::fs::write(d.join("a (1).txt"), "x").unwrap();
        assert_eq!(free_path(d, "a.txt").unwrap(), d.join("a (2).txt"));
        std::fs::write(d.join("noext"), "x").unwrap();
        assert_eq!(free_path(d, "noext").unwrap(), d.join("noext (1)"));
    }
}
