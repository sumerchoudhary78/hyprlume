//! On-disk clipboard history: `history.json` plus one PNG file per image
//! entry under `data_dir()/clipboard/` (directory 0700, files 0600).
//! Loaded once at startup and saved whenever the history changes while the
//! opt-in is on; image bytes are always written next to the JSON so a
//! round trip restores entry contents exactly. Unreferenced PNGs are
//! cleaned up on save so pruned images do not linger.

#![allow(dead_code)]

use crate::overlays::ClipboardEntry;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredEntry {
    text: Option<String>,
    image: Option<String>,
    image_width: u32,
    image_height: u32,
    captured_at: u64,
}

pub fn store_dir() -> PathBuf {
    hyprlume_services::config::data_dir().join("clipboard")
}

/// Deterministic cache path for image bytes in the default store dir.
pub fn image_cache_path(bytes: &[u8]) -> PathBuf {
    store_dir().join(format!("{:016x}.png", crate::backends::stable_hash(bytes)))
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent", path.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("create {}: {error}", parent.display()))?;
    let temporary = parent.join(format!(".{}-{}.tmp", std::process::id(), {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }));
    let result = (|| -> Result<(), String> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|error| format!("create {}: {error}", temporary.display()))?;
        file.write_all(bytes)
            .map_err(|error| format!("write {}: {error}", temporary.display()))?;
        file.sync_all()
            .map_err(|error| format!("sync {}: {error}", temporary.display()))?;
        drop(file);
        std::fs::rename(&temporary, path)
            .map_err(|error| format!("replace {}: {error}", path.display()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn image_file_name(entry: &ClipboardEntry) -> String {
    entry
        .image_path
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            format!(
                "{:016x}.png",
                crate::backends::stable_hash(&entry.image_bytes)
            )
        })
}

/// Persist `entries` under `dir`, writing image PNGs that are still
/// referenced and deleting ones that are not.
pub fn save_in(dir: &Path, entries: &[ClipboardEntry]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let mut stored = Vec::with_capacity(entries.len());
    let mut referenced: Vec<String> = Vec::new();
    for entry in entries {
        let image = if entry.is_image() {
            let name = image_file_name(entry);
            if !entry.image_bytes.is_empty() {
                write_private(&dir.join(&name), &entry.image_bytes)?;
            }
            referenced.push(name.clone());
            Some(name)
        } else {
            None
        };
        stored.push(StoredEntry {
            text: entry.text.clone(),
            image,
            image_width: entry.image_width,
            image_height: entry.image_height,
            captured_at: entry.captured_at,
        });
    }
    let json = serde_json::to_vec_pretty(&stored)
        .map_err(|error| format!("serialize history: {error}"))?;
    write_private(&dir.join("history.json"), &json)?;
    if let Ok(read_dir) = std::fs::read_dir(dir) {
        for file in read_dir.flatten() {
            let path = file.path();
            let is_png = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if is_png && !referenced.contains(&name) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    Ok(())
}

/// Persist `entries` to the default store dir.
pub fn save(entries: &[ClipboardEntry]) -> Result<(), String> {
    save_in(&store_dir(), entries)
}

/// Load entries from `dir`, restoring image bytes from their PNG files.
/// Missing/corrupt stores load as empty; image entries whose PNG is gone
/// are dropped rather than shown as broken.
pub fn load_from(dir: &Path) -> Vec<ClipboardEntry> {
    let Ok(bytes) = std::fs::read(dir.join("history.json")) else {
        return Vec::new();
    };
    let Ok(stored) = serde_json::from_slice::<Vec<StoredEntry>>(&bytes) else {
        return Vec::new();
    };
    stored
        .into_iter()
        .filter_map(|entry| match (entry.text, entry.image) {
            (Some(text), _) => Some(ClipboardEntry::text(text, entry.captured_at)),
            (None, Some(name)) => {
                let path = dir.join(&name);
                let bytes = std::fs::read(&path).ok()?;
                if bytes.is_empty() {
                    return None;
                }
                Some(ClipboardEntry::image(
                    bytes,
                    path,
                    entry.image_width,
                    entry.image_height,
                    entry.captured_at,
                ))
            }
            (None, None) => None,
        })
        .collect()
}

/// Load entries from the default store dir.
pub fn load() -> Vec<ClipboardEntry> {
    load_from(&store_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image_entry(dir: &Path, bytes: &[u8], at: u64) -> ClipboardEntry {
        ClipboardEntry::image(
            bytes.to_vec(),
            dir.join(format!("{:016x}.png", crate::backends::stable_hash(bytes))),
            800,
            600,
            at,
        )
    }

    #[test]
    fn round_trips_text_and_images_with_private_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("clipboard");
        let entries = vec![
            ClipboardEntry::text("hello clipboard".into(), 100),
            image_entry(&store, b"\x89PNG-fake-bytes", 200),
        ];
        save_in(&store, &entries).unwrap();
        assert!(store.join("history.json").exists());
        let png = store.join(format!(
            "{:016x}.png",
            crate::backends::stable_hash(b"\x89PNG-fake-bytes")
        ));
        assert_eq!(std::fs::read(&png).unwrap(), b"\x89PNG-fake-bytes");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&png).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_eq!(load_from(&store), entries);
    }

    #[test]
    fn save_deletes_unreferenced_pngs_and_load_tolerates_missing_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("clipboard");
        save_in(&store, &[image_entry(&store, b"img-one", 1)]).unwrap();
        let png = store.join(format!(
            "{:016x}.png",
            crate::backends::stable_hash(b"img-one")
        ));
        assert!(png.exists());
        // Saving without the image (e.g. after retention pruning) removes it.
        save_in(&store, &[ClipboardEntry::text("kept".into(), 2)]).unwrap();
        assert!(!png.exists());
        assert_eq!(load_from(&store), [ClipboardEntry::text("kept".into(), 2)]);
        assert!(load_from(&dir.path().join("missing")).is_empty());
    }
}
