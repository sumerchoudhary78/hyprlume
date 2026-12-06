//! XDG desktop application indexing and launching, plus bounded subprocess runner.

pub mod applications;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// Indexed XDG desktop application entry for the GPUI App Launcher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    pub icon: Option<String>,
    pub keywords: Vec<String>,
}

impl AppEntry {
    /// Score how well this entry matches a case-insensitive search query.
    /// Higher score = stronger match; `None` means no match.
    pub fn match_score(&self, query: &str) -> Option<u32> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Some(10);
        }
        let name = self.name.to_ascii_lowercase();
        if name == q {
            return Some(100);
        }
        if name.starts_with(&q) {
            return Some(85);
        }
        if name.contains(&q) {
            return Some(65);
        }
        if self.generic_name.to_ascii_lowercase().contains(&q)
            || self.id.to_ascii_lowercase().contains(&q)
        {
            return Some(45);
        }
        if self
            .keywords
            .iter()
            .any(|k| k.to_ascii_lowercase().contains(&q))
            || self.comment.to_ascii_lowercase().contains(&q)
        {
            return Some(30);
        }
        None
    }

    pub fn subtitle(&self) -> &str {
        if !self.generic_name.is_empty() {
            &self.generic_name
        } else if !self.comment.is_empty() {
            &self.comment
        } else {
            &self.id
        }
    }
}

/// Sample desktop apps for `--demo` / `--preview` mode.
pub fn sample_apps() -> Vec<AppEntry> {
    vec![
        AppEntry {
            id: "com.mitchellh.ghostty.desktop".into(),
            name: "Ghostty".into(),
            generic_name: "Terminal".into(),
            comment: "Fast GPU-accelerated terminal emulator".into(),
            icon: Some("utilities-terminal".into()),
            keywords: vec!["shell".into(), "console".into(), "tty".into()],
        },
        AppEntry {
            id: "dev.zed.Zed.desktop".into(),
            name: "Zed".into(),
            generic_name: "Code Editor".into(),
            comment: "High-performance multiplayer code editor".into(),
            icon: Some("text-editor".into()),
            keywords: vec!["ide".into(), "rust".into(), "code".into()],
        },
        AppEntry {
            id: "org.mozilla.firefox.desktop".into(),
            name: "Firefox".into(),
            generic_name: "Web Browser".into(),
            comment: "Browse the World Wide Web".into(),
            icon: Some("web-browser".into()),
            keywords: vec!["internet".into(), "web".into()],
        },
        AppEntry {
            id: "org.gnome.Nautilus.desktop".into(),
            name: "Files".into(),
            generic_name: "File Manager".into(),
            comment: "Access and organize files".into(),
            icon: Some("system-file-manager".into()),
            keywords: vec!["folder".into(), "explorer".into()],
        },
    ]
}

/// Scan standard XDG `applications/` directories for visible `.desktop` entries.
pub fn scan_xdg_applications() -> Vec<AppEntry> {
    let mut dirs = Vec::new();
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(data_home).join("applications"));
    } else if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }
    let data_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for dir in data_dirs.split(':').filter(|s| !s.is_empty()) {
        dirs.push(PathBuf::from(dir).join("applications"));
    }

    let mut seen: BTreeMap<String, AppEntry> = BTreeMap::new();
    for dir in dirs {
        scan_dir(&dir, &mut seen);
    }
    let mut entries: Vec<_> = seen.into_values().collect();
    entries.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    entries
}

fn scan_dir(dir: &Path, seen: &mut BTreeMap<String, AppEntry>) {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
            continue;
        }
        let Some(id) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if seen.contains_key(id) {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Some(parsed) = parse_desktop_entry(id, &raw) {
                seen.insert(id.to_owned(), parsed);
            }
        }
    }
}

pub fn parse_desktop_entry(id: &str, raw: &str) -> Option<AppEntry> {
    let mut in_desktop_entry = false;
    let mut entry_type = String::new();
    let mut name = String::new();
    let mut generic_name = String::new();
    let mut comment = String::new();
    let mut icon = None;
    let mut keywords = Vec::new();
    let mut no_display = false;
    let mut hidden = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_desktop_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Type" => entry_type = value.trim().to_owned(),
            "Name" => name = value.trim().to_owned(),
            "GenericName" => generic_name = value.trim().to_owned(),
            "Comment" => comment = value.trim().to_owned(),
            "Icon" => {
                let v = value.trim();
                if !v.is_empty() {
                    icon = Some(v.to_owned());
                }
            }
            "Keywords" => {
                keywords = value
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
            "NoDisplay" => no_display = value.trim().eq_ignore_ascii_case("true"),
            "Hidden" => hidden = value.trim().eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if entry_type != "Application" || name.is_empty() || no_display || hidden {
        return None;
    }

    Some(AppEntry {
        id: id.to_owned(),
        name,
        generic_name,
        comment,
        icon,
        keywords,
    })
}

/// Launch a desktop application by its validated `.desktop` ID.
pub async fn launch_desktop_id(id: &str, demo: bool) -> Result<String> {
    let argv = applications::desktop_argv(id)?;
    if demo {
        return Ok(format!("Demo · launch {id}"));
    }
    applications::launch("desktop", &argv).await
}

pub(crate) async fn run(program: &str, args: &[&str]) -> Result<String> {
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("start {program}"))?;
    let output = tokio::time::timeout(Duration::from_secs(3), child.wait_with_output())
        .await
        .context("desktop action timed out")??;
    if !output.status.success() {
        bail!(
            "{program}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_visible_desktop_entry_and_ranks_queries() {
        let raw = r#"
[Desktop Entry]
Type=Application
Name=Ghostty
GenericName=Terminal Emulator
Comment=Fast GPU terminal
Icon=utilities-terminal
Keywords=shell;console;
"#;
        let entry = parse_desktop_entry("com.mitchellh.ghostty.desktop", raw).unwrap();
        assert_eq!(entry.name, "Ghostty");
        assert_eq!(entry.match_score("ghostty"), Some(100));
        assert_eq!(entry.match_score("gho"), Some(85));
        assert_eq!(entry.match_score("shell"), Some(30));
        assert_eq!(entry.match_score("firefox"), None);

        let hidden = "[Desktop Entry]\nType=Application\nName=Hidden\nNoDisplay=true\n";
        assert!(parse_desktop_entry("hidden.desktop", hidden).is_none());
    }
}
