//! Session restore (#56): remember which app sat on which workspace and
//! reopen them after the next login.
//!
//! The snapshot is saved to `~/.local/state/hyprlume/session.json`
//! (`$XDG_STATE_HOME` honoured) on every workspace/window change while
//! restore is enabled (`session_restore` in `[preferences.desktop]`).
//! On startup the saved apps are relaunched once per
//! `(app_id, workspace_idx)` pair, and as each restored window appears it
//! is moved to its saved workspace (without stealing focus).
//!
//! Only identity is saved — never titles beyond a display label, never
//! window contents — so the file is safe to inspect or delete.

#![allow(dead_code)]

use hyprlume_comp_client::CompState;
use hyprlume_services::desktop::AppEntry;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

/// Saved-session format version.
pub const SESSION_VERSION: u32 = 1;
/// File name inside the hyprlume state directory.
pub const SESSION_FILE: &str = "session.json";

/// `$XDG_STATE_HOME/hyprlume`, else `~/.local/state/hyprlume`.
pub fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".local/state")
        })
        .join("hyprlume")
}

/// [`SESSION_FILE`] inside [`state_dir`].
pub fn session_path() -> PathBuf {
    state_dir().join(SESSION_FILE)
}

/// One remembered window-to-workspace placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWindow {
    pub app_id: String,
    /// Workspace index (1-based), as shown in the bar.
    pub workspace_idx: u8,
    /// Window title at save time, for humans reading the file only.
    #[serde(default)]
    pub title: Option<String>,
}

/// The whole saved session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFile {
    pub version: u32,
    #[serde(default)]
    pub saved_at_unix: u64,
    pub windows: Vec<SessionWindow>,
}

impl SessionFile {
    pub fn new(saved_at_unix: u64, windows: Vec<SessionWindow>) -> Self {
        Self {
            version: SESSION_VERSION,
            saved_at_unix,
            windows,
        }
    }
}

/// Windows that must never be part of a restored session: the shell itself
/// and the drop-down quick terminal.
fn is_ephemeral_app(app_id: &str) -> bool {
    app_id.eq_ignore_ascii_case(crate::quick_terminal::QUICK_TERM_APP_ID)
        || app_id.eq_ignore_ascii_case("hyprlume-shell")
}

/// Snapshot the current placements from a compositor state.
///
/// Windows without an `app_id` or without a resolvable workspace are
/// skipped. Order is workspace index, then app-id, for stable diffs.
pub fn snapshot(comp: &CompState) -> Vec<SessionWindow> {
    let mut windows: Vec<SessionWindow> = Vec::new();
    for win in &comp.windows {
        let Some(app_id) = win.app_id.as_deref().filter(|id| !id.trim().is_empty()) else {
            continue;
        };
        if is_ephemeral_app(app_id) {
            continue;
        }
        let Some(workspace_idx) = win
            .workspace_id
            .and_then(|id| comp.workspaces.iter().find(|ws| ws.id == id))
            .map(|ws| ws.idx)
        else {
            continue;
        };
        windows.push(SessionWindow {
            app_id: app_id.to_owned(),
            workspace_idx,
            title: win.title.clone(),
        });
    }
    windows.sort_by(|a, b| {
        a.workspace_idx
            .cmp(&b.workspace_idx)
            .then_with(|| a.app_id.cmp(&b.app_id))
    });
    windows
}

/// Write `session` to `path` atomically (temp file in the same directory,
/// then rename), creating the parent directory first.
pub fn save_to(path: &std::path::Path, session: &SessionFile) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let contents = serde_json::to_string_pretty(session)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, contents)?;
    std::fs::rename(&temporary, path)
}

/// Load a saved session; missing, unreadable, corrupt, or future-version
/// files yield `None` (restore simply does nothing then).
pub fn load_from(path: &std::path::Path) -> Option<SessionFile> {
    let text = std::fs::read_to_string(path).ok()?;
    let session: SessionFile = serde_json::from_str(&text).ok()?;
    (session.version <= SESSION_VERSION).then_some(session)
}

/// Normalised identity for matching: lowercased, without a trailing
/// `.desktop`, split into (last reverse-DNS segment, full id).
fn app_segments(app_id: &str) -> (String, String) {
    let full = app_id.trim_end_matches(".desktop").to_ascii_lowercase();
    let last = full.rsplit('.').next().unwrap_or(&full).to_owned();
    (last, full)
}

/// Whether two app identities refer to the same app: exact (case-insensitive)
/// match, else same final reverse-DNS segment.
pub fn same_app(a: &str, b: &str) -> bool {
    let (a_last, a_full) = app_segments(a);
    let (b_last, b_full) = app_segments(b);
    a_full == b_full || a_last == b_last
}

/// Desktop entry for a saved `app_id`: exact id first, then final segment —
/// the same resolution `LauncherState::app_for_id` uses.
pub fn match_desktop_entry<'a>(app_id: &str, apps: &'a [AppEntry]) -> Option<&'a AppEntry> {
    let wanted = app_id.trim_end_matches(".desktop").to_ascii_lowercase();
    apps.iter()
        .find(|a| a.id.trim_end_matches(".desktop").to_ascii_lowercase() == wanted)
        .or_else(|| {
            let last = wanted.rsplit('.').next().unwrap_or(&wanted);
            apps.iter().find(|a| {
                a.id.trim_end_matches(".desktop")
                    .rsplit('.')
                    .next()
                    .unwrap_or(&a.id)
                    .eq_ignore_ascii_case(last)
            })
        })
}

/// One app to relaunch on startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreLaunch {
    /// Desktop entry id to launch (`gtk-launch` compatible).
    pub desktop_id: String,
    pub workspace_idx: u8,
}

/// Plan startup relaunches: one per distinct `(app, workspace)` pair whose
/// desktop entry still exists. Unknown apps are skipped silently.
pub fn plan_launches(saved: &[SessionWindow], apps: &[AppEntry]) -> Vec<RestoreLaunch> {
    let mut seen: HashSet<(String, u8)> = HashSet::new();
    let mut launches = Vec::new();
    for entry in saved {
        if !seen.insert((entry.app_id.to_ascii_lowercase(), entry.workspace_idx)) {
            continue;
        }
        if let Some(app) = match_desktop_entry(&entry.app_id, apps) {
            launches.push(RestoreLaunch {
                desktop_id: app.id.clone(),
                workspace_idx: entry.workspace_idx,
            });
        }
    }
    launches
}

/// Moves to apply to windows that have appeared since restore started:
/// `(window_id, target_workspace_idx)` for each restored app currently on
/// the wrong workspace and not already moved (`already_moved`).
pub fn pending_moves(
    saved: &[SessionWindow],
    comp: &CompState,
    already_moved: &HashSet<u64>,
) -> Vec<(u64, u8)> {
    let mut moves = Vec::new();
    for win in &comp.windows {
        if already_moved.contains(&win.id) {
            continue;
        }
        let Some(app_id) = win.app_id.as_deref() else {
            continue;
        };
        let Some(target) = saved
            .iter()
            .find(|s| same_app(&s.app_id, app_id))
            .map(|s| s.workspace_idx)
        else {
            continue;
        };
        let current_idx = win
            .workspace_id
            .and_then(|id| comp.workspaces.iter().find(|ws| ws.id == id))
            .map(|ws| ws.idx);
        if current_idx != Some(target) {
            moves.push((win.id, target));
        }
    }
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprlume_comp_client::{Window, Workspace};
    use hyprlume_services::desktop::sample_apps;

    fn ws(id: u64, idx: u8) -> Workspace {
        Workspace {
            id,
            idx,
            ..Default::default()
        }
    }

    fn win(id: u64, app: Option<&str>, ws_id: Option<u64>) -> Window {
        Window {
            id,
            app_id: app.map(str::to_owned),
            workspace_id: ws_id,
            title: app.map(|a| format!("{a} window")),
            ..Default::default()
        }
    }

    #[test]
    fn snapshot_records_idx_skips_ephemeral_and_unknown() {
        let comp = CompState {
            workspaces: vec![ws(10, 1), ws(20, 3)],
            windows: vec![
                win(1, Some("foot"), Some(20)),
                win(2, Some("org.mozilla.firefox"), Some(10)),
                win(3, Some(crate::quick_terminal::QUICK_TERM_APP_ID), Some(10)),
                win(4, Some("hyprlume-shell"), Some(10)),
                win(5, None, Some(10)),
                win(6, Some("ghost"), Some(999)),
            ],
            ..Default::default()
        };
        let snap = snapshot(&comp);
        assert_eq!(
            snap.iter()
                .map(|s| (s.app_id.as_str(), s.workspace_idx))
                .collect::<Vec<_>>(),
            [("org.mozilla.firefox", 1), ("foot", 3)]
        );
        assert_eq!(snap[1].title.as_deref(), Some("foot window"));
    }

    #[test]
    fn save_and_load_roundtrip_and_bad_files_are_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/session.json");
        let session = SessionFile::new(
            42,
            vec![SessionWindow {
                app_id: "foot".into(),
                workspace_idx: 2,
                title: None,
            }],
        );
        save_to(&path, &session).unwrap();
        assert_eq!(load_from(&path), Some(session));
        assert!(
            !path.with_extension("json.tmp").exists(),
            "temp renamed away"
        );

        assert_eq!(load_from(&dir.path().join("missing.json")), None);
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(load_from(&path), None);
        std::fs::write(&path, r#"{"version":99,"saved_at_unix":1,"windows":[]}"#).unwrap();
        assert_eq!(load_from(&path), None, "future version ignored");
    }

    #[test]
    fn plan_launches_dedupes_and_requires_a_desktop_entry() {
        let apps = sample_apps();
        let saved = vec![
            SessionWindow {
                app_id: "com.mitchellh.ghostty".into(),
                workspace_idx: 1,
                title: None,
            },
            // Same pair again (a second terminal window): launched once.
            SessionWindow {
                app_id: "com.mitchellh.ghostty".into(),
                workspace_idx: 1,
                title: None,
            },
            // Same app, different workspace: launched again.
            SessionWindow {
                app_id: "ghostty".into(),
                workspace_idx: 2,
                title: None,
            },
            // No desktop entry: skipped.
            SessionWindow {
                app_id: "no-such-app-xyz".into(),
                workspace_idx: 1,
                title: None,
            },
        ];
        let launches = plan_launches(&saved, &apps);
        assert_eq!(launches.len(), 2);
        assert_eq!(launches[0].workspace_idx, 1);
        assert_eq!(launches[1].workspace_idx, 2);
        assert!(launches[0].desktop_id.contains("ghostty"), "{launches:?}");
    }

    #[test]
    fn pending_moves_only_for_mismatched_unmoved_windows() {
        let saved = vec![
            SessionWindow {
                app_id: "org.mozilla.firefox".into(),
                workspace_idx: 2,
                title: None,
            },
            SessionWindow {
                app_id: "foot".into(),
                workspace_idx: 1,
                title: None,
            },
        ];
        let comp = CompState {
            workspaces: vec![ws(10, 1), ws(20, 2)],
            windows: vec![
                // Firefox on 1, saved on 2 -> move. Segment match counts.
                win(1, Some("firefox"), Some(10)),
                // Foot already on 1 -> no move.
                win(2, Some("foot"), Some(10)),
                // Unknown app -> no move.
                win(3, Some("mpv"), Some(10)),
            ],
            ..Default::default()
        };
        assert_eq!(pending_moves(&saved, &comp, &HashSet::new()), [(1, 2)]);
        // Already-moved windows are never moved twice.
        let moved: HashSet<u64> = [1].into_iter().collect();
        assert!(pending_moves(&saved, &comp, &moved).is_empty());
        assert!(same_app("org.mozilla.firefox", "firefox"));
        assert!(!same_app("foot", "firefox"));
    }
}
