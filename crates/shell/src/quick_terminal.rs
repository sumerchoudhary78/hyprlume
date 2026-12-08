//! Drop-down quick terminal (#7): one floating terminal toggled with Mod+`.
//!
//! The terminal is a plain external window with the fixed app-id
//! [`QUICK_TERM_APP_ID`]. Toggling is decided from the compositor snapshot:
//! spawn it when absent, move it onto the focused workspace (and float it)
//! when it lives elsewhere, focus it when it is here but unfocused, and park
//! it on another workspace when it is already focused here. Hiding uses a
//! dedicated workspace named [`HIDDEN_WORKSPACE_NAME`] when one exists,
//! otherwise the nearest other workspace, otherwise the next index (which
//! the compositor creates on demand). The matching compositor window rule
//! is documented in `docs/quick-terminal.md`.

#![allow(dead_code)]

use hyprlume_comp_client::{CompAction, CompState, Window, WorkspaceReference};

/// Fixed `app_id` of the quick terminal window.
pub const QUICK_TERM_APP_ID: &str = "hyprlume-quick-term";

/// Name of the dedicated parking workspace used to hide the terminal.
pub const HIDDEN_WORKSPACE_NAME: &str = "__hyprlume_quick_term__";

/// What one toggle should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickTermDecision {
    /// No quick-terminal window exists: spawn one.
    Spawn,
    /// Move/focus an existing window.
    Act(Vec<CompAction>),
}

impl QuickTermDecision {
    /// Compositor actions for this decision (empty when spawning).
    pub fn actions(&self) -> &[CompAction] {
        match self {
            Self::Spawn => &[],
            Self::Act(actions) => actions,
        }
    }
}

/// The quick-terminal window in `comp`, if one is open.
pub fn find_quick_terminal(comp: &CompState) -> Option<&Window> {
    comp.windows
        .iter()
        .find(|win| win.app_id.as_deref() == Some(QUICK_TERM_APP_ID))
}

/// Workspace index that hides the terminal from `current_idx`.
fn hide_target_idx(comp: &CompState, current_idx: u8) -> u8 {
    if let Some(hidden) = comp
        .workspaces
        .iter()
        .find(|ws| ws.name.as_deref() == Some(HIDDEN_WORKSPACE_NAME) && ws.idx != current_idx)
    {
        return hidden.idx;
    }
    // Nearest other existing workspace (prefer below, then above).
    let below = comp
        .workspaces
        .iter()
        .map(|ws| ws.idx)
        .filter(|&idx| idx < current_idx)
        .max();
    if let Some(idx) = below {
        return idx;
    }
    if let Some(idx) = comp
        .workspaces
        .iter()
        .map(|ws| ws.idx)
        .filter(|&idx| idx > current_idx)
        .min()
    {
        return idx;
    }
    // Single workspace: the next index creates the parking workspace.
    current_idx.saturating_add(1).max(1)
}

/// Decide one toggle from the current compositor snapshot.
pub fn decide(comp: &CompState) -> QuickTermDecision {
    let Some(term) = find_quick_terminal(comp) else {
        return QuickTermDecision::Spawn;
    };
    let focused_ws = comp.focused_workspace();
    let (focused_id, focused_idx) = match focused_ws {
        Some(ws) => (Some(ws.id), ws.idx),
        None => (None, 1),
    };
    let on_focused = focused_id.is_some() && term.workspace_id == focused_id;

    if on_focused && term.is_focused {
        // Visible and focused: park it away from here.
        let target = hide_target_idx(comp, focused_idx);
        return QuickTermDecision::Act(vec![CompAction::MoveWindowToWorkspace {
            window_id: Some(term.id),
            reference: WorkspaceReference::Index(target),
            focus: false,
        }]);
    }
    if on_focused {
        // Here but unfocused: just focus it (floating toggle only if tiled,
        // so a window-rule-floating terminal is never tiled by us).
        let mut actions = vec![CompAction::FocusWindow { id: term.id }];
        if !term.is_floating {
            actions.push(CompAction::ToggleWindowFloating { id: Some(term.id) });
        }
        return QuickTermDecision::Act(actions);
    }
    // Elsewhere: bring it onto the focused workspace and focus it.
    let mut actions = vec![CompAction::MoveWindowToWorkspace {
        window_id: Some(term.id),
        reference: WorkspaceReference::Index(focused_idx),
        focus: true,
    }];
    if !term.is_floating {
        actions.push(CompAction::ToggleWindowFloating { id: Some(term.id) });
    }
    QuickTermDecision::Act(actions)
}

/// Spawn argv for the quick terminal.
///
/// `$TERMINAL` (which may carry arguments, e.g. `foot -s`) wins; otherwise
/// `foot`, then `ghostty`, `kitty`, `alacritty` — the first found by
/// `path_lookup`. The app-id flag is terminal-specific:
/// `foot`/`kitty` take `--app-id`, `ghostty`/`alacritty` take `--class`.
/// Unknown terminals get `--app-id` (the most common spelling) and rely on
/// the user window rule matching whatever the terminal reports.
pub fn quick_terminal_argv(
    terminal_env: Option<&str>,
    path_lookup: impl Fn(&str) -> Option<std::path::PathBuf>,
) -> Option<Vec<String>> {
    let mut argv = match terminal_env
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(hyprlume_services::desktop::split_exec_argv)
        .filter(|argv| !argv.is_empty())
    {
        Some(argv) => argv,
        None => {
            let program = ["foot", "ghostty", "kitty", "alacritty"]
                .into_iter()
                .find_map(|name| path_lookup(name).map(|path| path.to_string_lossy().into_owned()))
                .or_else(|| Some("foot".to_owned()))?;
            vec![program]
        }
    };
    let program_name = argv
        .first()
        .and_then(|p| std::path::Path::new(p).file_name())
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let flag = match program_name.as_str() {
        "ghostty" | "alacritty" => format!("--class={QUICK_TERM_APP_ID}"),
        _ => format!("--app-id={QUICK_TERM_APP_ID}"),
    };
    // Insert after the program (and any $TERMINAL args would come after it);
    // terminals accept their class flag anywhere before `-e`/command args —
    // we spawn an interactive shell, so there are no trailing args.
    argv.insert(1, flag);
    Some(argv)
}

/// Spawn argv using the real environment (`$TERMINAL`, then `PATH`).
pub fn quick_terminal_argv_from_env() -> Option<Vec<String>> {
    let terminal = std::env::var("TERMINAL").ok();
    quick_terminal_argv(terminal.as_deref(), |name| {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(name))
                .find(|candidate| candidate.is_file())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprlume_comp_client::{Window, Workspace};

    fn ws(id: u64, idx: u8, name: Option<&str>, focused: bool) -> Workspace {
        Workspace {
            id,
            idx,
            name: name.map(str::to_owned),
            is_focused: focused,
            is_active: focused,
            ..Default::default()
        }
    }

    fn term(id: u64, ws_id: u64, focused: bool, floating: bool) -> Window {
        Window {
            id,
            app_id: Some(QUICK_TERM_APP_ID.into()),
            workspace_id: Some(ws_id),
            is_focused: focused,
            is_floating: floating,
            ..Default::default()
        }
    }

    #[test]
    fn absent_terminal_spawns() {
        let comp = CompState {
            workspaces: vec![ws(1, 1, None, true)],
            ..Default::default()
        };
        assert_eq!(decide(&comp), QuickTermDecision::Spawn);
        // Another terminal with a different app-id does not count.
        let comp = CompState {
            windows: vec![Window {
                app_id: Some("foot".into()),
                workspace_id: Some(1),
                ..Default::default()
            }],
            ..comp
        };
        assert_eq!(decide(&comp), QuickTermDecision::Spawn);
    }

    #[test]
    fn terminal_elsewhere_moves_to_focused_workspace_and_floats() {
        let comp = CompState {
            workspaces: vec![ws(1, 1, None, true), ws(2, 2, None, false)],
            windows: vec![term(9, 2, false, false)],
            ..Default::default()
        };
        assert_eq!(
            decide(&comp),
            QuickTermDecision::Act(vec![
                CompAction::MoveWindowToWorkspace {
                    window_id: Some(9),
                    reference: WorkspaceReference::Index(1),
                    focus: true,
                },
                CompAction::ToggleWindowFloating { id: Some(9) },
            ])
        );
    }

    #[test]
    fn focused_terminal_here_parks_on_the_hidden_workspace() {
        let comp = CompState {
            workspaces: vec![
                ws(1, 1, None, true),
                ws(2, 2, Some(HIDDEN_WORKSPACE_NAME), false),
            ],
            windows: vec![term(9, 1, true, true)],
            ..Default::default()
        };
        assert_eq!(
            decide(&comp),
            QuickTermDecision::Act(vec![CompAction::MoveWindowToWorkspace {
                window_id: Some(9),
                reference: WorkspaceReference::Index(2),
                focus: false,
            }])
        );
    }

    #[test]
    fn focused_terminal_here_without_hidden_workspace_parks_on_nearest_other() {
        let comp = CompState {
            workspaces: vec![ws(1, 1, None, false), ws(2, 2, None, true)],
            windows: vec![term(9, 2, true, true)],
            ..Default::default()
        };
        // Below (1) is preferred over creating a new index.
        assert_eq!(
            decide(&comp).actions(),
            [CompAction::MoveWindowToWorkspace {
                window_id: Some(9),
                reference: WorkspaceReference::Index(1),
                focus: false,
            }]
        );
        // A single workspace parks at the next index (created on demand).
        let comp = CompState {
            workspaces: vec![ws(1, 1, None, true)],
            windows: vec![term(9, 1, true, true)],
            ..Default::default()
        };
        assert_eq!(
            decide(&comp).actions(),
            [CompAction::MoveWindowToWorkspace {
                window_id: Some(9),
                reference: WorkspaceReference::Index(2),
                focus: false,
            }]
        );
    }

    #[test]
    fn unfocused_terminal_here_is_focused_without_unfloating() {
        let comp = CompState {
            workspaces: vec![ws(1, 1, None, true)],
            windows: vec![term(9, 1, false, true)],
            ..Default::default()
        };
        assert_eq!(
            decide(&comp),
            QuickTermDecision::Act(vec![CompAction::FocusWindow { id: 9 }])
        );
        // Tiled here: focus plus one floating toggle.
        let comp = CompState {
            windows: vec![term(9, 1, false, false)],
            ..comp
        };
        assert_eq!(decide(&comp).actions().len(), 2);
    }

    #[test]
    fn spawn_argv_sets_the_fixed_app_id_per_terminal() {
        let found = |name: &str| Some(std::path::PathBuf::from(format!("/usr/bin/{name}")));
        assert_eq!(
            quick_terminal_argv(None, found).unwrap(),
            ["/usr/bin/foot", &format!("--app-id={QUICK_TERM_APP_ID}")].map(str::to_owned)
        );
        assert_eq!(
            quick_terminal_argv(Some("ghostty"), found).unwrap()[1],
            format!("--class={QUICK_TERM_APP_ID}")
        );
        assert_eq!(
            quick_terminal_argv(Some("/usr/bin/kitty"), found).unwrap()[1],
            format!("--app-id={QUICK_TERM_APP_ID}")
        );
        // $TERMINAL with arguments keeps them, flag follows the program name.
        assert_eq!(
            quick_terminal_argv(Some("foot -s"), found).unwrap(),
            ["foot", &format!("--app-id={QUICK_TERM_APP_ID}"), "-s"].map(str::to_owned)
        );
        // Nothing found on PATH still yields the documented default.
        let missing = |_: &str| None;
        assert_eq!(quick_terminal_argv(None, missing).unwrap()[0], "foot");
    }
}
