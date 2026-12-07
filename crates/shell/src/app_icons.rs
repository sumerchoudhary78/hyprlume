//! Resolve `.desktop` `Icon=` names to image files from the installed icon theme.
//!
//! A pragmatic subset of the freedesktop icon-theme lookup: the user's GTK
//! icon theme first, then common fallbacks and `hicolor`, preferring ~48px
//! raster or scalable SVG. Results (including misses) are cached for the
//! process lifetime, because the launcher asks on every frame it renders.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const FALLBACK_THEMES: &[&str] = &[
    "Papirus-Dark",
    "Papirus",
    "breeze-dark",
    "breeze",
    "Adwaita",
    "hicolor",
];
const SIZES: &[&str] = &[
    "48x48", "64x64", "scalable", "128x128", "96x96", "256x256", "32x32",
];
const BREEZE_SIZES: &[&str] = &["48", "64", "32"];
const EXTENSIONS: &[&str] = &["svg", "png"];

fn icon_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join(".local/share/icons"));
        roots.push(home.join(".icons"));
    }
    let data_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".to_owned());
    for dir in data_dirs.split(':').filter(|d| !d.is_empty()) {
        roots.push(Path::new(dir).join("icons"));
    }
    roots
}

/// `gtk-icon-theme-name` from GTK's settings.ini, if any.
fn gtk_icon_theme() -> Option<String> {
    let home = std::env::var_os("HOME")?;
    for file in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        let path = PathBuf::from(&home).join(".config").join(file);
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for line in text.lines() {
            if let Some(value) = line.trim().strip_prefix("gtk-icon-theme-name") {
                let value = value
                    .trim_start_matches([' ', '='])
                    .trim()
                    .trim_matches('"');
                if !value.is_empty() {
                    return Some(value.to_owned());
                }
            }
        }
    }
    None
}

fn themes() -> &'static [String] {
    static THEMES: OnceLock<Vec<String>> = OnceLock::new();
    THEMES.get_or_init(|| {
        let mut themes: Vec<String> = gtk_icon_theme().into_iter().collect();
        for theme in FALLBACK_THEMES {
            if !themes.iter().any(|t| t == theme) {
                themes.push((*theme).to_owned());
            }
        }
        themes
    })
}

fn lookup(name: &str) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.is_absolute() {
        return direct.is_file().then(|| direct.to_path_buf());
    }
    let roots = icon_roots();
    for theme in themes() {
        for root in &roots {
            let base = root.join(theme);
            if !base.is_dir() {
                continue;
            }
            for ext in EXTENSIONS {
                let file = format!("{name}.{ext}");
                for size in SIZES {
                    let path = base.join(size).join("apps").join(&file);
                    if path.is_file() {
                        return Some(path);
                    }
                }
                for size in BREEZE_SIZES {
                    let path = base.join("apps").join(size).join(&file);
                    if path.is_file() {
                        return Some(path);
                    }
                }
            }
        }
    }
    for ext in EXTENSIONS {
        let path = Path::new("/usr/share/pixmaps").join(format!("{name}.{ext}"));
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// Image file for an icon name or absolute path; cached, including misses.
pub fn resolve(name: &str) -> Option<PathBuf> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(hit) = cache.lock().ok()?.get(name) {
        return hit.clone();
    }
    let found = lookup(name);
    if let Ok(mut map) = cache.lock() {
        map.insert(name.to_owned(), found.clone());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_paths_resolve_only_when_present() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("app.png");
        std::fs::write(&file, b"png").unwrap();
        assert_eq!(resolve(file.to_str().unwrap()), Some(file));
        assert_eq!(resolve("/definitely/not/here.png"), None);
    }

    #[test]
    fn unknown_names_miss_without_panicking() {
        assert_eq!(resolve("hyprlume-test-no-such-icon-name"), None);
    }
}
