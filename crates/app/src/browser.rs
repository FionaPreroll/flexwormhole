// SPDX-License-Identifier: GPL-3.0-only
//! Built-in file browser, for devices without a system file picker. It lists
//! folders directly, which on Android 11+ needs "All files access".

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::platform::Volume;
use crate::tr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Volume,
    Parent,
    Dir,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
    /// Bytes, for files.
    pub size: u64,
    /// For volumes: the folder; for files: the size; else empty.
    pub detail: String,
}

/// Where the browser is and what is selected. Selections survive folder
/// changes, so files from several folders can be sent together.
#[derive(Debug, Default)]
pub struct Browser {
    /// None: the list of storage volumes.
    pub location: Option<PathBuf>,
    pub entries: Vec<Entry>,
    pub selected: BTreeSet<PathBuf>,
    /// Why the folder could not be read, if it could not.
    pub error: Option<String>,
    volumes: Vec<Volume>,
}

impl Browser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Shows the storage volumes, plus the Download folder as a shortcut.
    pub fn show_volumes(&mut self, volumes: Vec<Volume>, downloads: &Path) {
        self.volumes = volumes;
        self.location = None;
        self.error = None;
        let mut entries: Vec<Entry> = self
            .volumes
            .iter()
            .map(|v| Entry {
                name: v.label.clone(),
                path: v.path.clone(),
                kind: Kind::Volume,
                size: 0,
                detail: v.path.to_string_lossy().into_owned(),
            })
            .collect();
        if downloads.is_dir() {
            entries.insert(
                entries.len().min(1),
                Entry {
                    name: "Download".into(),
                    path: downloads.to_path_buf(),
                    kind: Kind::Volume,
                    size: 0,
                    detail: downloads.to_string_lossy().into_owned(),
                },
            );
        }
        self.entries = entries;
    }

    /// Opens a folder. Returns false and keeps the old listing if it cannot
    /// be read; `error` then says why.
    pub fn open(&mut self, dir: &Path) -> bool {
        match list_dir(dir) {
            Ok(mut entries) => {
                entries.insert(
                    0,
                    Entry {
                        name: tr!("Parent folder").into(),
                        path: dir.parent().map(Path::to_path_buf).unwrap_or_default(),
                        kind: Kind::Parent,
                        size: 0,
                        detail: String::new(),
                    },
                );
                self.location = Some(dir.to_path_buf());
                self.entries = entries;
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(tr!("Cannot open “{}”: {}", dir.display(), e));
                false
            }
        }
    }

    /// Lists the current folder again, e.g. after access was granted.
    /// Takes a new list of volumes (for their names after a change of
    /// language) and lists the current place again.
    pub fn set_volumes(&mut self, volumes: Vec<Volume>, downloads: &Path) {
        self.volumes = volumes;
        self.refresh(downloads);
    }

    pub fn refresh(&mut self, downloads: &Path) {
        match self.location.clone() {
            Some(dir) => {
                if !self.open(&dir) {
                    self.show_volumes(self.volumes.clone(), downloads);
                }
            }
            None => self.show_volumes(self.volumes.clone(), downloads),
        }
    }

    /// Goes one folder up; from a volume's top folder back to the volume
    /// list. Returns false if already at the volume list.
    pub fn up(&mut self, downloads: &Path) -> bool {
        let Some(dir) = self.location.clone() else {
            return false;
        };
        let at_top = self.volumes.iter().any(|v| v.path == dir) || dir == downloads;
        match dir.parent() {
            Some(parent) if !at_top && self.open(parent) => true,
            _ => {
                self.show_volumes(self.volumes.clone(), downloads);
                true
            }
        }
    }

    /// Selects or deselects a file; returns whether it is selected now.
    pub fn toggle(&mut self, path: &Path) -> bool {
        if self.selected.remove(path) {
            false
        } else {
            self.selected.insert(path.to_path_buf());
            true
        }
    }

    pub fn is_selected(&self, path: &Path) -> bool {
        self.selected.contains(path)
    }

    /// Index of the entry for `path`, e.g. to focus the folder just left.
    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|e| e.path == path)
    }

    /// Whether `path` is a removable volume, like a USB drive.
    pub fn is_removable(&self, path: &Path) -> bool {
        self.volumes.iter().any(|v| v.removable && v.path == path)
    }

    pub fn location_label(&self) -> String {
        match &self.location {
            None => tr!("Storage").into(),
            Some(dir) => dir.to_string_lossy().into_owned(),
        }
    }
}

fn list_dir(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for item in std::fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = item.path();
        // Follow links, as the Android storage folders often are some.
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            dirs.push(Entry {
                name,
                path,
                kind: Kind::Dir,
                size: 0,
                detail: String::new(),
            });
        } else if meta.is_file() {
            files.push(Entry {
                name,
                path,
                kind: Kind::File,
                size: meta.len(),
                detail: format_size(meta.len()),
            });
        }
    }
    let key = |e: &Entry| e.name.to_lowercase();
    dirs.sort_by_key(key);
    files.sort_by_key(key);
    dirs.extend(files);
    Ok(dirs)
}

/// "1.5 MB" ("1,5 MB" in German), in powers of 1000 like Android's own UI.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value < 10.0 {
        format!("{:.1} {}", value, UNITS[unit]).replace('.', tr!("."))
    } else {
        format!("{:.0} {}", value, UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(path: &Path) -> Volume {
        Volume {
            path: path.to_path_buf(),
            label: "Internal".into(),
            removable: false,
        }
    }

    #[test]
    fn sizes() {
        assert_eq!(format_size(999), "999 B");
        assert_eq!(format_size(1_500_000), "1.5 MB");
        assert_eq!(format_size(25_000_000_000), "25 GB");
    }

    #[test]
    fn lists_folders_first_and_navigates_up() {
        let root = tempfile::tempdir().unwrap();
        let downloads = root.path().join("Download");
        std::fs::create_dir_all(downloads.join("sub")).unwrap();
        std::fs::write(downloads.join("b.txt"), "x").unwrap();
        std::fs::write(downloads.join("A.log"), "yy").unwrap();
        std::fs::write(downloads.join(".hidden"), "").unwrap();

        let mut b = Browser::new();
        b.show_volumes(vec![volume(root.path())], &downloads);
        let names: Vec<_> = b.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Internal", "Download"]);

        assert!(b.open(root.path()));
        assert!(b.open(&downloads));
        let names: Vec<_> = b.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Parent folder", "sub", "A.log", "b.txt"]);
        assert_eq!(b.entries[2].detail, "2 B");

        assert!(b.toggle(&downloads.join("b.txt")));
        assert!(b.up(&downloads));
        assert_eq!(b.location, None, "Download is a top folder");
        assert!(b.is_selected(&downloads.join("b.txt")));

        assert!(b.open(&downloads.join("sub")));
        assert!(b.up(&downloads));
        assert_eq!(b.location.as_deref(), Some(downloads.as_path()));
        assert!(!b.open(&root.path().join("missing")));
        assert!(b.error.is_some());
        assert_eq!(b.location.as_deref(), Some(downloads.as_path()));
    }
}
