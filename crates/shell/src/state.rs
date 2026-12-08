//! Phase 1 reactive shell state: Top Bar, App Launcher / Window Switcher, and System Feedback OSD.

#![allow(dead_code)]

use hyprlume_comp_client::{CompState, Window};
use hyprlume_services::{audio::AudioState, desktop::AppEntry};
use hyprlume_ui::CalderaTheme;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherMode {
    Apps,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherItem {
    App {
        id: String,
        title: String,
        subtitle: String,
        icon: Option<String>,
    },
    Window {
        id: u64,
        title: String,
        subtitle: String,
        workspace_id: Option<u64>,
    },
    /// A `>` command, the inline calculator or a wallpaper choice.
    Command {
        title: String,
        subtitle: String,
        glyph: &'static str,
        command: LauncherCommand,
    },
    /// An emoji from the `:` picker; Enter copies `glyph`.
    Emoji {
        glyph: String,
        name: String,
        shortcode: String,
    },
    /// A `[Desktop Action]` of an app, listed under (or instead of) it.
    AppAction {
        app_id: String,
        action_id: String,
        title: String,
        subtitle: String,
        icon: Option<String>,
    },
    /// A compositor keybinding from the `?` cheat sheet; informational.
    Keybind {
        keys: Vec<String>,
        title: String,
        subtitle: String,
    },
}

/// What a launcher command row does when chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherCommand {
    /// Copy text (a calculator result) to the clipboard.
    Copy(String),
    /// Replace the query, e.g. `>calc ` to start typing an expression.
    Complete(String),
    /// Set the wallpaper and regenerate the color scheme from it.
    SetWallpaper(std::path::PathBuf),
    /// Open the Power sheet with this action awaiting confirmation.
    Power(crate::overlays::PendingPowerAction),
    OpenSettings,
    /// Set (or, with `name: None`, clear) a workspace's name via compositor
    /// IPC. `workspace: None` targets the focused workspace.
    WorkspaceName {
        name: Option<String>,
        workspace: Option<hyprlume_comp_client::WorkspaceReference>,
    },
    /// Open a shell sheet (settings search, #17).
    OpenSheet(crate::overlays::ActiveSheet),
    /// Run a shell command detached via `sh -c`.
    RunShell(String),
    /// Run a shell command inside a terminal via `sh -c`.
    RunShellInTerminal(String),
    /// Open a URL in the default browser.
    OpenUrl(String),
    /// Open a file found by the `/` search.
    OpenFile(std::path::PathBuf),
    /// Run the colour picker (`hyprpicker -a`).
    PickColour,
    /// Open the wallpaper picker sheet (thumbnail grid).
    OpenWallpaperPicker,
    /// Copy one clipboard-history entry (text or image) back to the selection.
    CopyClipboard(crate::overlays::ClipboardEntry),
}

/// Percent-encode a query value for a URL (RFC 3986 unreserved kept).
pub fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// DuckDuckGo search URL for `query`.
pub fn web_search_url(query: &str) -> String {
    format!("https://duckduckgo.com/?q={}", url_encode(query))
}

impl LauncherItem {
    pub fn title(&self) -> &str {
        match self {
            Self::App { title, .. }
            | Self::Window { title, .. }
            | Self::Command { title, .. }
            | Self::AppAction { title, .. }
            | Self::Keybind { title, .. }
            | Self::Emoji { name: title, .. } => title,
        }
    }

    pub fn subtitle(&self) -> &str {
        match self {
            Self::App { subtitle, .. }
            | Self::Window { subtitle, .. }
            | Self::Command { subtitle, .. }
            | Self::AppAction { subtitle, .. }
            | Self::Keybind { subtitle, .. } => subtitle,
            Self::Emoji { shortcode, .. } => shortcode,
        }
    }
}

/// Built-in `>` commands: (keyword, title, subtitle, glyph, command).
fn builtin_commands() -> Vec<(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    LauncherCommand,
)> {
    use crate::overlays::PendingPowerAction as P;
    use hyprlume_ui::icons;
    vec![
        (
            "calc",
            "Calculator",
            "Evaluate an expression and copy the result",
            icons::CALCULATOR,
            LauncherCommand::Complete(">calc ".into()),
        ),
        (
            "wall",
            "Wallpaper",
            "Pick a wallpaper; the shell recolors to match",
            icons::IMAGE,
            LauncherCommand::Complete(">wall ".into()),
        ),
        (
            "wallpapers",
            "Wallpapers",
            "Browse wallpapers with previews and rotation",
            icons::IMAGE,
            LauncherCommand::OpenWallpaperPicker,
        ),
        (
            "clip",
            "Clipboard",
            "Search your clipboard history",
            icons::CLIPBOARD,
            LauncherCommand::Complete(">clip ".into()),
        ),
        (
            "keys",
            "Keybindings",
            "Browse compositor keybindings",
            icons::KEYBOARD,
            LauncherCommand::Complete("?".into()),
        ),
        (
            "settings",
            "Settings",
            "Appearance, scale and accessibility",
            icons::SETTINGS,
            LauncherCommand::OpenSettings,
        ),
        (
            "name",
            "Name workspace",
            "Rename a workspace, e.g. >name ws dev",
            icons::COLUMNS,
            LauncherCommand::Complete(">name ws ".into()),
        ),
        (
            "pick",
            "Colour picker",
            "Copy the colour under the cursor (hyprpicker)",
            icons::SPARKLES,
            LauncherCommand::PickColour,
        ),
        (
            "lock",
            "Lock",
            "Lock the session",
            icons::LOCK,
            LauncherCommand::Power(P::Lock),
        ),
        (
            "suspend",
            "Suspend",
            "Lock, then sleep",
            icons::MOON,
            LauncherCommand::Power(P::Suspend),
        ),
        (
            "reboot",
            "Restart",
            "Asks for confirmation",
            icons::RESTART,
            LauncherCommand::Power(P::Reboot),
        ),
        (
            "shutdown",
            "Shut down",
            "Asks for confirmation",
            icons::POWER,
            LauncherCommand::Power(P::PowerOff),
        ),
    ]
}

fn calc_item(expression: &str) -> Option<LauncherItem> {
    let value = match crate::calc::eval(expression) {
        Some(n) => crate::calc::format(n),
        None => {
            let c = crate::calc::convert(expression)?;
            format!("{} {}", crate::calc::format(c.value), c.unit)
        }
    };
    Some(LauncherItem::Command {
        title: format!("= {value}"),
        subtitle: format!("{}  ·  Enter copies the result", expression.trim()),
        glyph: hyprlume_ui::icons::CALCULATOR,
        command: LauncherCommand::Copy(value),
    })
}

/// Results for a query that starts with `?` (the keybinding cheat sheet).
fn keybind_results(rest: &str, bindings: &[crate::keybindings::KeyBinding]) -> Vec<LauncherItem> {
    crate::keybindings::search_keybindings(bindings, rest)
        .into_iter()
        .map(|binding| LauncherItem::Keybind {
            keys: binding.labels(),
            title: binding.description,
            subtitle: binding.action,
        })
        .collect()
}

/// Results for a query that starts with `:` (the emoji picker).
fn emoji_results(rest: &str, recent: &[String]) -> Vec<LauncherItem> {
    crate::emoji::search(rest, recent, 24)
        .into_iter()
        .map(|hit| LauncherItem::Emoji {
            glyph: hit.glyph.to_owned(),
            name: hit.name.to_owned(),
            shortcode: format!(":{}", hit.shortcode()),
        })
        .collect()
}

/// Results for a query that starts with `/`: recently used files (cached
/// in state) followed by async `plocate`/`fd` hits for the same query.
fn file_results(state: &LauncherState, rest: &str) -> Vec<LauncherItem> {
    let mut paths: Vec<std::path::PathBuf> =
        crate::filesearch::recent_matches(rest, &state.recent_files)
            .into_iter()
            .map(std::path::Path::to_path_buf)
            .collect();
    // Async hits are only shown for the exact query they were fetched for.
    if state.file_hits_for == state.query {
        for hit in &state.file_hits {
            if !paths.contains(hit) {
                paths.push(hit.clone());
            }
        }
    }
    paths.truncate(crate::filesearch::SEARCH_LIMIT);
    paths
        .into_iter()
        .map(|path| LauncherItem::Command {
            title: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            subtitle: path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            glyph: hyprlume_ui::icons::SEARCH,
            command: LauncherCommand::OpenFile(path),
        })
        .collect()
}

/// One Quick Keys row for `alias -> target` plus any typed `args`.
/// URLs open in the browser; anything else runs via `sh -c`.
fn quick_key_item(alias: &str, target: &str, args: &str) -> LauncherItem {
    let args = args.trim();
    let target = target.trim();
    if target.starts_with("http://") || target.starts_with("https://") {
        let url = if args.is_empty() {
            target.to_owned()
        } else {
            format!("{target}/{}", url_encode(args))
        };
        LauncherItem::Command {
            title: format!("{alias}: {target}"),
            subtitle: "Quick Key  ·  Enter opens in your browser".to_owned(),
            glyph: hyprlume_ui::icons::SEARCH,
            command: LauncherCommand::OpenUrl(url),
        }
    } else {
        let command = if args.is_empty() {
            target.to_owned()
        } else {
            format!("{target} {args}")
        };
        LauncherItem::Command {
            title: format!("{alias}: {target}"),
            subtitle: "Quick Key  ·  Enter runs the command".to_owned(),
            glyph: hyprlume_ui::icons::TERMINAL,
            command: LauncherCommand::RunShell(command),
        }
    }
}

/// Bare-query Quick Key match: the query is the alias alone, or the alias
/// plus whitespace-separated arguments.
fn quick_key_bare_match<'a>(
    query: &'a str,
    keys: &'a std::collections::BTreeMap<String, String>,
) -> Option<(&'a str, &'a str, &'a str)> {
    let q = query.trim();
    for (alias, target) in keys {
        if q == alias {
            return Some((alias, target, ""));
        }
        if let Some(args) = q
            .strip_prefix(alias.as_str())
            .filter(|a| a.starts_with(char::is_whitespace))
        {
            return Some((alias, target, args.trim()));
        }
    }
    None
}

/// Results for a query that starts with `!`: run the text as a shell command.
fn run_results(rest: &str) -> Vec<LauncherItem> {
    let command = rest.trim();
    if command.is_empty() {
        return Vec::new();
    }
    vec![
        LauncherItem::Command {
            title: format!("Run: {command}"),
            subtitle: "Shell command  ·  Enter runs detached".to_owned(),
            glyph: hyprlume_ui::icons::TERMINAL,
            command: LauncherCommand::RunShell(command.to_owned()),
        },
        LauncherItem::Command {
            title: format!("Run in terminal: {command}"),
            subtitle: "Shell command  ·  Enter opens a terminal".to_owned(),
            glyph: hyprlume_ui::icons::TERMINAL,
            command: LauncherCommand::RunShellInTerminal(command.to_owned()),
        },
    ]
}

/// Shell sheets reachable from the launcher by keyword (#17).
/// `(title, subtitle, keywords, glyph, sheet)`.
fn settings_sheet_catalog() -> Vec<(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    crate::overlays::ActiveSheet,
)> {
    use crate::overlays::{ActiveSheet, DashboardTab};
    use hyprlume_ui::icons;
    vec![
        (
            "Settings",
            "Appearance, scale and accessibility",
            "settings appearance theme accent colour color scale accessibility contrast wallpaper",
            icons::SETTINGS,
            ActiveSheet::Settings,
        ),
        (
            "Sound",
            "Output devices, volume and microphone",
            "sound audio volume speaker speakers output microphone mic headphones mute",
            icons::VOLUME,
            ActiveSheet::Sound,
        ),
        (
            "Connections",
            "Wi-Fi, Bluetooth and network radios",
            "connections connect wifi wi-fi wireless bluetooth network internet ethernet",
            icons::WIFI,
            ActiveSheet::Connections,
        ),
        (
            "Power",
            "Battery, power profile and session",
            "power battery profile saver performance suspend charging",
            icons::BATTERY,
            ActiveSheet::Power,
        ),
        (
            "Control Center",
            "Quick settings toggles and brightness",
            "control center quick settings toggles brightness disturb dnd",
            icons::SLIDERS,
            ActiveSheet::QuickSettings,
        ),
        (
            "Notifications",
            "Notification centre and do-not-disturb",
            "notifications notification alerts bell disturb dnd",
            icons::BELL,
            ActiveSheet::Notifications,
        ),
        (
            "Dashboard",
            "Media, performance and system overview",
            "dashboard media performance system monitor cpu memory overview",
            icons::GAUGE,
            ActiveSheet::Dashboard(DashboardTab::Dashboard),
        ),
        (
            "Tools",
            "Clipboard history, capture and storage",
            "tools clipboard screenshot recording storage drives capture history",
            icons::CLIPBOARD,
            ActiveSheet::Tools,
        ),
        (
            "Tray",
            "Status icons and indicators",
            "tray status icons indicators system tray applets",
            icons::LAYERS,
            ActiveSheet::Tray,
        ),
    ]
}

/// Sheet rows whose title/keywords contain every query word. Title matches
/// rank ahead of keyword-only matches; catalog order breaks ties.
fn settings_sheet_results(query: &str) -> Vec<LauncherItem> {
    let words: Vec<String> = query
        .to_ascii_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(usize, usize, LauncherItem)> = Vec::new();
    for (idx, (title, subtitle, keywords, glyph, sheet)) in
        settings_sheet_catalog().into_iter().enumerate()
    {
        let title_lc = title.to_ascii_lowercase();
        let haystack = format!("{title_lc} {keywords}");
        if !words.iter().all(|w| haystack.contains(w.as_str())) {
            continue;
        }
        let rank = if words.iter().all(|w| title_lc.contains(w.as_str())) {
            0
        } else {
            1
        };
        scored.push((
            rank,
            idx,
            LauncherItem::Command {
                title: title.to_owned(),
                subtitle: format!("{subtitle}  ·  Open sheet"),
                glyph,
                command: LauncherCommand::OpenSheet(sheet),
            },
        ));
    }
    scored.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    scored.into_iter().map(|(_, _, item)| item).collect()
}

/// Results for `>name …` (workspace naming, #5).
///
/// Forms: `>name ws <new name>` renames the focused workspace,
/// `>name <index> <new name>` renames by index, `>name clear [ws|<index>]`
/// clears a name, and bare `>name`/`>name ws` complete the hint. The
/// workspace argument may be omitted only for `clear` (focused workspace).
fn name_command_results(rest: &str, comp: &CompState) -> Vec<LauncherItem> {
    use hyprlume_comp_client::WorkspaceReference;
    let focused_label = comp
        .focused_workspace()
        .map(|ws| ws.display_label())
        .unwrap_or_else(|| "current workspace".into());
    let mut words = rest.split_whitespace();
    let target_word = words.next().unwrap_or("");
    let remainder = words.collect::<Vec<_>>().join(" ");

    let hint = |title: String, subtitle: String, query: String| LauncherItem::Command {
        title,
        subtitle,
        glyph: hyprlume_ui::icons::COLUMNS,
        command: LauncherCommand::Complete(query),
    };
    let action = |name: Option<String>,
                  workspace: Option<WorkspaceReference>,
                  title: String,
                  subtitle: String| LauncherItem::Command {
        title,
        subtitle,
        glyph: hyprlume_ui::icons::COLUMNS,
        command: LauncherCommand::WorkspaceName { name, workspace },
    };

    if target_word.is_empty() {
        return vec![hint(
            "Name a workspace".into(),
            format!(">{focused_label}  ·  type >name ws <name> (or >name clear)"),
            ">name ws ".into(),
        )];
    }
    if target_word.eq_ignore_ascii_case("clear") {
        let (workspace, label) = match remainder.parse::<u8>() {
            Ok(idx) if !remainder.is_empty() => (
                Some(WorkspaceReference::Index(idx)),
                format!("workspace {idx}"),
            ),
            _ => (None, focused_label.clone()),
        };
        return vec![action(
            None,
            workspace,
            format!("Clear the name of {label}"),
            ">name clear  ·  compositor workspace name removed".into(),
        )];
    }
    let (workspace, label) =
        if target_word.eq_ignore_ascii_case("ws") || target_word.eq_ignore_ascii_case("current") {
            (None, focused_label.clone())
        } else if let Ok(idx) = target_word.parse::<u8>() {
            if idx == 0 {
                return vec![hint(
                    "Workspace indices start at 1".into(),
                    ">name 1 dev  ·  rename workspace 1".into(),
                    ">name 1 ".into(),
                )];
            }
            (
                Some(WorkspaceReference::Index(idx)),
                format!("workspace {idx}"),
            )
        } else {
            return vec![hint(
                format!("Rename “{target_word}”"),
                ">name ws <name> renames the focused workspace; >name 2 <name> by index".into(),
                format!(">name ws {target_word}"),
            )];
        };
    if remainder.is_empty() {
        return vec![hint(
            format!("Rename {label} to…"),
            ">name ws dev  ·  type the new name after the workspace".into(),
            if workspace.is_none() {
                ">name ws ".into()
            } else {
                format!(">name {} ", target_word)
            },
        )];
    }
    vec![action(
        Some(remainder.clone()),
        workspace,
        format!("Rename {label} to “{remainder}”"),
        ">name  ·  sent to the compositor".into(),
    )]
}

/// Results for a query that starts with `>`.
fn command_results(
    rest: &str,
    quick_keys: &std::collections::BTreeMap<String, String>,
    comp: &CompState,
    clipboard: &[crate::overlays::ClipboardEntry],
) -> Vec<LauncherItem> {
    let rest = rest.trim_start();
    let (head, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let head = head.to_ascii_lowercase();
    // Exact Quick Key (`>gh`, `>ss args`) wins over built-ins.
    if let Some(target) = quick_keys.get(&head) {
        return vec![quick_key_item(&head, target, arg)];
    }
    match head.as_str() {
        "name" => name_command_results(arg, comp),
        "calc" if !arg.trim().is_empty() => calc_item(arg).into_iter().collect(),
        "wall" => {
            let filter = arg.trim().to_ascii_lowercase();
            crate::backends::wallpaper_candidates()
                .into_iter()
                .filter(|path| {
                    filter.is_empty()
                        || path.file_name().is_some_and(|n| {
                            n.to_string_lossy().to_ascii_lowercase().contains(&filter)
                        })
                })
                .take(24)
                .map(|path| LauncherItem::Command {
                    title: path
                        .file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    subtitle: path
                        .parent()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    glyph: hyprlume_ui::icons::IMAGE,
                    command: LauncherCommand::SetWallpaper(path),
                })
                .collect()
        }
        "clip" => clipboard
            .iter()
            .filter(|entry| entry.matches(arg.trim()))
            .take(8)
            .map(|entry| LauncherItem::Command {
                title: entry.title(),
                subtitle: "Clipboard history · Enter copies".into(),
                glyph: if entry.is_image() {
                    hyprlume_ui::icons::IMAGE
                } else {
                    hyprlume_ui::icons::CLIPBOARD
                },
                command: LauncherCommand::CopyClipboard(entry.clone()),
            })
            .collect(),
        _ => {
            let mut rows: Vec<LauncherItem> = builtin_commands()
                .into_iter()
                .filter(|(keyword, ..)| keyword.starts_with(&head))
                .map(
                    |(keyword, title, subtitle, glyph, command)| LauncherItem::Command {
                        title: title.to_owned(),
                        subtitle: format!(">{keyword}  ·  {subtitle}"),
                        glyph,
                        command,
                    },
                )
                .collect();
            // Quick Keys whose alias starts with the typed head (`>g` -> gh).
            for (alias, target) in quick_keys {
                if alias.starts_with(&head) {
                    rows.push(quick_key_item(alias, target, ""));
                }
            }
            rows
        }
    }
}

/// Keyboard-driven App Launcher & Window Switcher state.
#[derive(Debug, Clone)]
pub struct LauncherState {
    pub open: bool,
    pub mode: LauncherMode,
    pub query: String,
    pub selected: usize,
    pub apps: Vec<AppEntry>,
    /// What was launched when, for ranking.
    pub history: crate::launch_history::LaunchHistory,
    /// Emoji most recently copied from the `:` picker.
    pub emoji_history: crate::emoji::EmojiHistory,
    /// Compositor keybindings for the `?` cheat sheet, loaded once.
    pub keybindings: Vec<crate::keybindings::KeyBinding>,
    /// Recently used files for the `/` search, loaded once at startup.
    pub recent_files: Vec<std::path::PathBuf>,
    /// Async `plocate`/`fd` hits for `file_hits_for`.
    pub file_hits: Vec<std::path::PathBuf>,
    /// The full `/…` query `file_hits` belongs to (stale-guard).
    pub file_hits_for: String,
    /// The full `/…` query an async file search was last started for.
    pub file_search_for: String,
    /// Quick Keys aliases (#12): alias -> shell command or URL.
    pub quick_keys: std::collections::BTreeMap<String, String>,
    /// Clipboard history mirror for `>clip` search (kept in sync by telemetry).
    pub clipboard: Vec<crate::overlays::ClipboardEntry>,
}

impl LauncherState {
    /// Number of result rows the launcher sheet renders.
    pub const VISIBLE_ROWS: usize = 7;

    pub fn new(apps: Vec<AppEntry>) -> Self {
        Self {
            open: false,
            mode: LauncherMode::Apps,
            query: String::new(),
            selected: 0,
            apps,
            history: Default::default(),
            emoji_history: Default::default(),
            keybindings: Vec::new(),
            recent_files: Vec::new(),
            file_hits: Vec::new(),
            file_hits_for: String::new(),
            file_search_for: String::new(),
            quick_keys: Default::default(),
            clipboard: Vec::new(),
        }
    }

    pub fn with_quick_keys(
        mut self,
        quick_keys: std::collections::BTreeMap<String, String>,
    ) -> Self {
        self.quick_keys = quick_keys;
        self
    }

    pub fn with_recent_files(mut self, recent_files: Vec<std::path::PathBuf>) -> Self {
        self.recent_files = recent_files;
        self
    }

    /// Human name for a window's `app_id`: the matching desktop entry's name
    /// (`google-chrome` -> "Google Chrome"), else the id's last segment with a
    /// capital (`org.gnome.Nautilus` -> "Nautilus").
    /// The desktop entry for a window's `app_id` (exact id, then last
    /// reverse-DNS component).
    pub fn app_for_id(&self, app_id: &str) -> Option<&AppEntry> {
        let wanted = app_id.trim().to_ascii_lowercase();
        let stem = |id: &str| id.trim_end_matches(".desktop").to_ascii_lowercase();
        let last = |id: &str| id.rsplit('.').next().unwrap_or(id).to_owned();
        self.apps
            .iter()
            .find(|a| stem(&a.id) == wanted)
            .or_else(|| self.apps.iter().find(|a| last(&stem(&a.id)) == wanted))
    }

    pub fn app_display_name(&self, app_id: &str) -> String {
        if let Some(app) = self.app_for_id(app_id) {
            return app.name.clone();
        }
        let last = |id: &str| id.rsplit('.').next().unwrap_or(id).to_owned();
        let tail = last(app_id.trim());
        let mut chars = tail.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }

    pub fn with_history(mut self, history: crate::launch_history::LaunchHistory) -> Self {
        self.history = history;
        self
    }

    pub fn with_emoji_history(mut self, history: crate::emoji::EmojiHistory) -> Self {
        self.emoji_history = history;
        self
    }

    pub fn with_keybindings(mut self, keybindings: Vec<crate::keybindings::KeyBinding>) -> Self {
        self.keybindings = keybindings;
        self
    }

    pub fn with_clipboard(mut self, clipboard: Vec<crate::overlays::ClipboardEntry>) -> Self {
        self.clipboard = clipboard;
        self
    }

    pub fn open_mode(&mut self, mode: LauncherMode) {
        self.open = true;
        self.mode = mode;
        self.query.clear();
        self.selected = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.selected = 0;
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.selected = 0;
    }

    pub fn results(&self, comp: &CompState) -> Vec<LauncherItem> {
        self.results_at(comp, crate::launch_history::now_secs())
    }

    /// Results ranked as of `now` (Unix seconds).
    pub fn results_at(&self, comp: &CompState, now: u64) -> Vec<LauncherItem> {
        match self.mode {
            LauncherMode::Apps => {
                if let Some(rest) = self.query.strip_prefix('?') {
                    return keybind_results(rest, &self.keybindings);
                }
                if let Some(rest) = self.query.strip_prefix(':') {
                    return emoji_results(rest, self.emoji_history.recent());
                }
                if let Some(rest) = self.query.strip_prefix('>') {
                    return command_results(rest, &self.quick_keys, comp, &self.clipboard);
                }
                if let Some(rest) = self.query.strip_prefix('!') {
                    return run_results(rest);
                }
                if let Some(rest) = self.query.strip_prefix('/') {
                    return file_results(self, rest);
                }
                let calc = (crate::calc::looks_like_math(&self.query)
                    || crate::calc::looks_like_conversion(&self.query))
                .then(|| calc_item(&self.query))
                .flatten();
                // Rank by how well the name matches, then by how often and how
                // recently the app was opened, then alphabetically. With no query
                // every app matches equally, so the apps you use come first.
                let mut scored: Vec<(u32, f64, &AppEntry)> = self
                    .apps
                    .iter()
                    .filter_map(|app| {
                        let score = app.match_score(&self.query)?;
                        Some((score, self.history.score(&app.id, now), app))
                    })
                    .collect();
                scored.sort_by(|a, b| {
                    b.0.cmp(&a.0)
                        .then_with(|| b.1.total_cmp(&a.1))
                        .then_with(|| {
                            a.2.name
                                .to_ascii_lowercase()
                                .cmp(&b.2.name.to_ascii_lowercase())
                        })
                });
                // Apps first, each followed by its matching desktop actions;
                // actions whose app did not match at all are appended after.
                let make_action =
                    |app: &AppEntry, action: &hyprlume_services::desktop::DesktopAction| {
                        LauncherItem::AppAction {
                            app_id: app.id.clone(),
                            action_id: action.id.clone(),
                            title: format!("{}: {}", app.name, action.name),
                            subtitle: "Desktop action".to_owned(),
                            icon: action.icon.clone().or_else(|| app.icon.clone()),
                        }
                    };
                let mut rows: Vec<LauncherItem> = Vec::new();
                let mut emitted_app_ids: Vec<&str> = Vec::new();
                for (_, _, app) in &scored {
                    if rows.len() >= 24 {
                        break;
                    }
                    emitted_app_ids.push(app.id.as_str());
                    rows.push(LauncherItem::App {
                        id: app.id.clone(),
                        title: app.name.clone(),
                        subtitle: app.subtitle().to_owned(),
                        icon: app.icon.clone(),
                    });
                    let mut actions: Vec<(u32, &hyprlume_services::desktop::DesktopAction)> = app
                        .matching_actions(&self.query)
                        .into_iter()
                        .filter(|(_, action)| {
                            hyprlume_services::desktop::desktop_action_argv(action).is_ok()
                        })
                        .collect();
                    actions.sort_by(|a, b| {
                        b.0.cmp(&a.0).then_with(|| {
                            a.1.name
                                .to_ascii_lowercase()
                                .cmp(&b.1.name.to_ascii_lowercase())
                        })
                    });
                    for (_, action) in actions {
                        if rows.len() >= 24 {
                            break;
                        }
                        rows.push(make_action(app, action));
                    }
                }
                // Orphan actions: the action name matched but its app did not
                // (`private` -> Firefox: New Private Window).
                let mut orphans: Vec<(
                    u32,
                    f64,
                    &AppEntry,
                    &hyprlume_services::desktop::DesktopAction,
                )> = Vec::new();
                for app in &self.apps {
                    if emitted_app_ids.contains(&app.id.as_str()) {
                        continue;
                    }
                    for (score, action) in app.matching_actions(&self.query) {
                        if hyprlume_services::desktop::desktop_action_argv(action).is_ok() {
                            orphans.push((score, self.history.score(&app.id, now), app, action));
                        }
                    }
                }
                orphans.sort_by(|a, b| {
                    b.0.cmp(&a.0)
                        .then_with(|| b.1.total_cmp(&a.1))
                        .then_with(|| {
                            a.2.name
                                .to_ascii_lowercase()
                                .cmp(&b.2.name.to_ascii_lowercase())
                        })
                        .then_with(|| {
                            a.3.name
                                .to_ascii_lowercase()
                                .cmp(&b.3.name.to_ascii_lowercase())
                        })
                });
                for (_, _, app, action) in orphans {
                    if rows.len() >= 24 {
                        break;
                    }
                    rows.push(make_action(app, action));
                }
                let mut all: Vec<LauncherItem> = calc.into_iter().chain(rows).collect();
                // Settings/sheet jumps (#17) follow app rows, before the web
                // fallback, capped with the rest of the list.
                for item in settings_sheet_results(&self.query) {
                    if all.len() >= 24 {
                        break;
                    }
                    all.push(item);
                }
                // A bare Quick Key (#12) leads the list when the query is the
                // alias (plus optional arguments).
                if let Some((alias, target, args)) =
                    quick_key_bare_match(&self.query, &self.quick_keys)
                {
                    all.insert(0, quick_key_item(alias, target, args));
                }
                // Web fallback: a non-empty query with no app/calc match can
                // still search the web in the default browser.
                let query = self.query.trim();
                if all.is_empty() && !query.is_empty() {
                    all.push(LauncherItem::Command {
                        title: format!("Search the web for “{query}”"),
                        subtitle: "DuckDuckGo  ·  Enter opens your browser".to_owned(),
                        glyph: hyprlume_ui::icons::SEARCH,
                        command: LauncherCommand::OpenUrl(web_search_url(query)),
                    });
                }
                all
            }
            LauncherMode::Windows => {
                let q = self.query.trim().to_ascii_lowercase();
                let mut matches: Vec<&Window> = comp
                    .windows
                    .iter()
                    .filter(|win| {
                        q.is_empty()
                            || win.display_title().to_ascii_lowercase().contains(&q)
                            || win.display_app().to_ascii_lowercase().contains(&q)
                    })
                    .collect();
                matches.sort_by_key(|win| (!win.is_focused, win.workspace_id.unwrap_or(u64::MAX)));
                matches
                    .into_iter()
                    .take(24)
                    .map(|win| LauncherItem::Window {
                        id: win.id,
                        title: win.display_title().to_owned(),
                        subtitle: win.display_app().to_owned(),
                        workspace_id: win.workspace_id,
                    })
                    .collect()
            }
        }
    }

    pub fn move_selection(&mut self, delta: isize, total: usize) {
        if total == 0 {
            self.selected = 0;
            return;
        }
        let next = (self.selected as isize + delta).clamp(0, (total - 1) as isize);
        self.selected = next as usize;
    }

    /// Move within the rows the launcher actually renders, so Enter never
    /// launches an item the user cannot see.
    pub fn move_visible_selection(&mut self, delta: isize, total: usize) {
        self.move_selection(delta, total.min(Self::VISIBLE_ROWS));
    }

    pub fn selected_item(&self, comp: &CompState) -> Option<LauncherItem> {
        let items = self.results(comp);
        items.get(self.selected).cloned()
    }
}

/// System feedback OSD pill (volume, brightness, mute, media).
#[derive(Debug, Clone)]
pub struct OsdFeedback {
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub percent: Option<u8>,
    pub expires_at: Instant,
}

impl OsdFeedback {
    pub fn show(
        title: impl Into<String>,
        detail: impl Into<String>,
        icon: impl Into<String>,
        percent: Option<u8>,
    ) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            icon: icon.into(),
            percent: percent.map(|p| p.min(100)),
            expires_at: Instant::now() + Duration::from_millis(1700),
        }
    }

    pub fn is_visible(&self, now: Instant) -> bool {
        now < self.expires_at
    }
}

/// Live system metrics for the Performance tab and rail status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemMetrics {
    pub memory_used_mib: u64,
    pub memory_total_mib: u64,
    pub memory_percent: u8,
    pub uptime_label: String,
    pub load_1m: String,
}

impl Default for SystemMetrics {
    fn default() -> Self {
        Self {
            memory_used_mib: 0,
            memory_total_mib: 0,
            memory_percent: 0,
            uptime_label: "0m".into(),
            load_1m: "0.00".into(),
        }
    }
}

impl SystemMetrics {
    /// Demo values so `--demo` renders a populated Performance tab.
    pub fn sample() -> Self {
        Self {
            memory_used_mib: 6_144,
            memory_total_mib: 16_384,
            memory_percent: 38,
            uptime_label: "2h 14m".into(),
            load_1m: "0.42".into(),
        }
    }
}

/// Top-level reactive state owned by `hyprlume-shell`.
#[derive(Debug, Clone)]
pub struct ShellState {
    pub demo: bool,
    pub theme: CalderaTheme,
    pub comp: CompState,
    pub audio: AudioState,
    pub launcher: LauncherState,
    pub quick_settings: crate::quick_settings::QuickSettingsState,
    pub active_sheet: Option<crate::overlays::ActiveSheet>,
    pub overlays: crate::overlays::OverlayStates,
    pub osd: Option<OsdFeedback>,
    pub unread_notifications: usize,
    pub dnd: bool,
    pub recording: bool,
    pub clock_label: String,
    pub system: SystemMetrics,
    pub calendar: Option<crate::live::MonthCalendar>,
    /// Which modules the top bar shows (`[preferences.bar]`).
    pub bar: hyprlume_services::config::Bar,
    /// Fast readings for the bar's graph, privacy and Caps Lock modules.
    pub bar_status: crate::bar_status::BarStatus,
    /// Pending package updates; `None` until checked or when unsupported.
    pub updates: Option<crate::updates::UpdateCount>,
    /// Session restore opt-in (`session_restore` in `[preferences.desktop]`).
    pub session_restore: bool,
    /// Saved placements awaiting their windows after a restore (#56).
    pub session_pending: Vec<crate::session::SessionWindow>,
    /// Window ids already moved to their saved workspace by restore.
    pub session_moved: std::collections::HashSet<u64>,
    /// Unity LauncherEntry state by normalised app key (#3): progress and
    /// badge count reported by apps over D-Bus.
    pub launcher_entries:
        std::collections::HashMap<String, crate::launcher_entry::LauncherEntryState>,
    /// Latest Open-Meteo snapshot for the Weather tab; `None` until fetched.
    pub weather: Option<crate::weather::WeatherSnapshot>,
    /// Configured weather location (`[preferences.weather]`), set at startup.
    pub weather_config: hyprlume_services::config::Weather,
    /// Dashboard scratchpad (`~/.local/share/hyprlume/notes.txt`).
    pub notes: crate::notes::NotesState,
    /// Events parsed from `[preferences.calendar]` sources, under the calendar.
    pub calendar_events: Vec<crate::calendar::CalendarEvent>,
    /// Configured calendar sources, set at startup.
    pub calendar_sources: Vec<String>,
    /// `[preferences.notifications]`: scheduled Focus windows + allow-list.
    pub notification_prefs: hyprlume_services::config::Notifications,
    /// Local UTC offset (seconds) sampled at startup for Focus windows.
    pub tz_offset_secs: i64,
    /// Fixed-time Night Light schedule from `[preferences.night_light]`.
    pub night_light: hyprlume_services::config::NightLight,
    /// Local minutes since midnight, refreshed by telemetry (720 = noon at boot).
    pub local_minutes: u16,
    /// Visible Control Center tiles, in display order (`[preferences.control_center]`).
    pub cc_tiles: Vec<hyprlume_services::config::CcTile>,
    /// Automatic wallpaper rotation interval in minutes (0 = off), mirrored
    /// from `[preferences.desktop]` for the picker sheet.
    pub wallpaper_rotation_minutes: u32,
    /// Whether the palette is exported to GTK/foot/kitty theme files,
    /// mirrored from `[preferences.desktop] export_app_theme`.
    pub export_app_theme: bool,
    /// Keyboard/pointer preferences mirrored from `[preferences.input]`
    /// (setup sheet and gesture settings edit these).
    pub input: hyprlume_services::config::Input,
    /// Clipboard-history opt-in mirrored from `[preferences.services]`.
    pub clipboard_enabled: bool,
    /// Clipboard retention window mirrored from `[preferences.services]`.
    pub clipboard_retention: hyprlume_services::config::ClipboardRetention,
}

/// Most app icons one workspace shows in the bar.
pub const BAR_WS_MAX_APPS: usize = 3;
/// The bar always offers at least this many workspace slots.
pub const BAR_WS_MIN_SLOTS: u8 = 4;

/// One app on a workspace, as the bar draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct BarWorkspaceApp {
    /// Window to focus when the icon is clicked (the app's leftmost one).
    pub window_id: u64,
    /// Icon name from the desktop entry, else the `app_id` itself.
    pub icon: Option<String>,
    pub name: String,
    /// Unread notifications for this app plus its Unity launcher count (#3).
    pub unread: usize,
    /// Unity launcher progress in `0.0..=1.0`, when the app reports it (#3).
    pub progress: Option<f32>,
}

/// Normalise an app identity for badge matching: lowercase alphanumerics
/// only, so `org.mozilla.firefox`, `Firefox` and `firefox` compare sanely.
fn normalize_app_key(value: &str) -> String {
    value
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

/// Whether a notification from `notif_app` belongs to the app identified by
/// its compositor `app_id` and human `display_name` (#3). Matches on the
/// full id, its final reverse-DNS segment, or the display name.
pub fn notification_matches_app(notif_app: &str, app_id: Option<&str>, display_name: &str) -> bool {
    let needle = normalize_app_key(notif_app);
    if needle.is_empty() {
        return false;
    }
    if needle == normalize_app_key(display_name) {
        return true;
    }
    match app_id {
        Some(id) => {
            let full = normalize_app_key(id.trim_end_matches(".desktop"));
            let last = id
                .trim_end_matches(".desktop")
                .rsplit('.')
                .next()
                .unwrap_or(id);
            needle == full || needle == normalize_app_key(last)
        }
        None => false,
    }
}

/// Lucide glyph suggested by a workspace name (#5). Niri workspace names
/// carry no icon metadata, so a few unambiguous keywords get a glyph;
/// anything else has none and the bar shows the name alone.
pub fn workspace_name_glyph(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let has = |word: &str| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|token| token == word)
    };
    if has("term") || has("terminal") || has("shell") {
        Some(hyprlume_ui::icons::TERMINAL)
    } else if has("music") || has("audio") {
        Some(hyprlume_ui::icons::MUSIC)
    } else if has("video") || has("media") || has("watch") {
        Some(hyprlume_ui::icons::VIDEO)
    } else if has("chat") || has("mail") || has("message") {
        Some(hyprlume_ui::icons::MESSAGE)
    } else if has("notes") || has("note") || has("docs") || has("doc") {
        Some(hyprlume_ui::icons::CLIPBOARD)
    } else if has("calendar") || has("schedule") {
        Some(hyprlume_ui::icons::CALENDAR)
    } else {
        None
    }
}

/// One workspace slot of the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct BarWorkspace {
    pub idx: u8,
    /// Compositor workspace name, when set (#5).
    pub name: Option<String>,
    pub active: bool,
    pub apps: Vec<BarWorkspaceApp>,
    /// Distinct apps beyond [`BAR_WS_MAX_APPS`].
    pub more: usize,
}

/// Section a module goes back into when it is switched on in Settings.
fn default_section(module: BarModule) -> BarSection {
    match module {
        BarModule::Launcher | BarModule::Workspaces | BarModule::FocusedApp => BarSection::Left,
        BarModule::Clock => BarSection::Center,
        _ => BarSection::Right,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BarSection {
    Left,
    Center,
    Right,
}

use hyprlume_services::config::{BarModule, CcTile};

impl ShellState {
    /// Show or hide one bar module. A module switched on returns to its
    /// default section, in its default order relative to the modules there.
    pub fn set_bar_module(&mut self, module: BarModule, on: bool) {
        if !on {
            for section in [
                &mut self.bar.left,
                &mut self.bar.center,
                &mut self.bar.right,
            ] {
                section.retain(|m| *m != module);
            }
            return;
        }
        if self.bar.shows(module) {
            return;
        }
        let order = BarModule::ALL;
        let rank = |m: &BarModule| order.iter().position(|o| o == m).unwrap_or(usize::MAX);
        let section = match default_section(module) {
            BarSection::Left => &mut self.bar.left,
            BarSection::Center => &mut self.bar.center,
            BarSection::Right => &mut self.bar.right,
        };
        let at = section
            .iter()
            .position(|m| rank(m) > rank(&module))
            .unwrap_or(section.len());
        section.insert(at, module);
    }

    /// Whether a Control Center tile is currently shown.
    pub fn cc_tile_visible(&self, tile: CcTile) -> bool {
        self.cc_tiles.contains(&tile)
    }

    /// Show or hide one Control Center tile. A tile switched on returns to
    /// its default-order position relative to the visible tiles.
    pub fn set_cc_tile(&mut self, tile: CcTile, on: bool) {
        if !on {
            self.cc_tiles.retain(|t| *t != tile);
            return;
        }
        if self.cc_tile_visible(tile) {
            return;
        }
        let rank = |t: &CcTile| {
            CcTile::ALL
                .iter()
                .position(|o| o == t)
                .unwrap_or(usize::MAX)
        };
        let at = self
            .cc_tiles
            .iter()
            .position(|t| rank(t) > rank(&tile))
            .unwrap_or(self.cc_tiles.len());
        self.cc_tiles.insert(at, tile);
    }

    /// Reorder one visible tile by `delta` slots (clamped); hidden tiles and
    /// zero deltas are no-ops.
    pub fn move_cc_tile(&mut self, tile: CcTile, delta: isize) {
        let Some(from) = self.cc_tiles.iter().position(|t| *t == tile) else {
            return;
        };
        if delta == 0 || self.cc_tiles.len() < 2 {
            return;
        }
        let to = (from as isize + delta).clamp(0, self.cc_tiles.len() as isize - 1) as usize;
        if to == from {
            return;
        }
        let tile = self.cc_tiles.remove(from);
        self.cc_tiles.insert(to, tile);
    }

    /// Workspace slots for the bar: `1..=max(highest, BAR_WS_MIN_SLOTS)`,
    /// each with its distinct apps in column order (floating windows last).
    pub fn bar_workspaces(&self) -> Vec<BarWorkspace> {
        let highest = self
            .comp
            .workspaces
            .iter()
            .map(|ws| ws.idx)
            .max()
            .unwrap_or(0)
            .max(BAR_WS_MIN_SLOTS);
        let active = self
            .comp
            .workspaces
            .iter()
            .find(|ws| ws.is_active)
            .map(|ws| ws.idx)
            .unwrap_or(1);
        (1..=highest)
            .map(|idx| {
                let ws_name = self
                    .comp
                    .workspaces
                    .iter()
                    .find(|ws| ws.idx == idx)
                    .and_then(|ws| ws.name.clone())
                    .filter(|name| !name.trim().is_empty());
                let mut windows = self
                    .comp
                    .workspaces
                    .iter()
                    .find(|ws| ws.idx == idx)
                    .map(|ws| self.comp.windows_on(ws.id))
                    .unwrap_or_default();
                windows.sort_by_key(|w| {
                    (
                        w.layout
                            .pos_in_scrolling_layout
                            .unwrap_or((usize::MAX, usize::MAX)),
                        w.id,
                    )
                });
                let mut apps: Vec<BarWorkspaceApp> = Vec::new();
                let mut seen: Vec<String> = Vec::new();
                for window in windows {
                    let key = window
                        .app_id
                        .clone()
                        .unwrap_or_else(|| format!("window-{}", window.id));
                    if seen.contains(&key) {
                        continue;
                    }
                    seen.push(key.clone());
                    let entry = window
                        .app_id
                        .as_deref()
                        .and_then(|id| self.launcher.app_for_id(id));
                    let display_name = match window.app_id.as_deref() {
                        Some(id) => self.launcher.app_display_name(id),
                        None => window.display_title().to_owned(),
                    };
                    // Badges (#3): unread notifications from this app plus
                    // its Unity launcher count; Unity progress underlines it.
                    let unread_notifs = self
                        .overlays
                        .notifications
                        .items
                        .iter()
                        .filter(|n| {
                            notification_matches_app(
                                &n.app,
                                window.app_id.as_deref(),
                                &display_name,
                            )
                        })
                        .count();
                    let unity = window.app_id.as_deref().and_then(|id| {
                        crate::launcher_entry::entry_lookup_keys(id)
                            .iter()
                            .find_map(|key| self.launcher_entries.get(key))
                    });
                    apps.push(BarWorkspaceApp {
                        window_id: window.id,
                        icon: entry
                            .and_then(|e| e.icon.clone())
                            .or_else(|| window.app_id.clone()),
                        unread: unread_notifs
                            + unity.map_or(0, |e| usize::try_from(e.count.max(0)).unwrap_or(0)),
                        progress: unity.and_then(|e| e.progress),
                        name: display_name,
                    });
                }
                let more = apps.len().saturating_sub(BAR_WS_MAX_APPS);
                apps.truncate(BAR_WS_MAX_APPS);
                BarWorkspace {
                    idx,
                    name: ws_name,
                    active: idx == active,
                    apps,
                    more,
                }
            })
            .collect()
    }

    /// Which fast readings the shown modules need.
    pub fn bar_wants(&self) -> crate::bar_status::Wants {
        crate::bar_status::Wants {
            graphs: self.bar.shows(BarModule::SystemGraphs),
            privacy: self.bar.shows(BarModule::Privacy),
            caps_lock: self.bar.shows(BarModule::KeyboardLayout),
            // Caps Lock and keyboard-backlight OSDs share the cheap
            // sysfs poll (the module is on in the default bar).
            kbd_backlight: self.bar.shows(BarModule::KeyboardLayout),
            updates: self.bar.shows(BarModule::Updates),
        }
    }

    pub fn new(demo: bool, theme: CalderaTheme, comp: CompState, apps: Vec<AppEntry>) -> Self {
        let audio = if demo {
            AudioState::sample()
        } else {
            AudioState::default()
        };
        let quick_settings = if demo {
            crate::quick_settings::QuickSettingsState::sample()
        } else {
            crate::quick_settings::QuickSettingsState::default()
        };
        let mut overlays = if demo {
            crate::overlays::OverlayStates::sample()
        } else {
            crate::overlays::OverlayStates::default()
        };
        if !demo {
            // Metadata only (PATH stat scan): hides OCR/recording options
            // where their tools are missing. Never shells out, so
            // construction stays cheap.
            overlays.tools.ocr_available = crate::live::ocr_available();
            overlays.tools.recording_available = crate::live::available("wf-recorder");
            overlays.tools.ffmpeg_available = crate::live::available("ffmpeg");
            overlays.tools.editor_available = crate::live::screenshot_editor().is_some();
            overlays.tools.annotate_after_capture = overlays.tools.editor_available;
            // Restore persisted history (opt-in collection only writes it);
            // main() prunes it once the configured retention is mirrored in.
            overlays.tools.clipboard = crate::clipboard_store::load();
        }
        let unread_notifications = overlays.notifications.items.len();
        // Demo seeds a fixed December 2026 grid; live computes the current
        // month from the system clock without shelling out (the telemetry
        // worker refreshes it with the local date on its first snapshot).
        let (system, calendar) = if demo {
            (
                SystemMetrics::sample(),
                crate::live::build_month_calendar(2026, 12, Some(7)),
            )
        } else {
            (
                SystemMetrics::default(),
                Some(crate::live::current_month_calendar_utc()),
            )
        };
        Self {
            demo,
            theme,
            comp,
            audio,
            launcher: LauncherState::new(apps)
                .with_history(if demo {
                    Default::default()
                } else {
                    crate::launch_history::LaunchHistory::load()
                })
                .with_emoji_history(if demo {
                    Default::default()
                } else {
                    crate::emoji::EmojiHistory::load()
                })
                .with_keybindings(if demo {
                    crate::keybindings::sample_keybindings()
                } else {
                    crate::keybindings::load_default_keybindings()
                })
                .with_recent_files(if demo {
                    vec![
                        std::path::PathBuf::from("/home/user/Documents/report.pdf"),
                        std::path::PathBuf::from("/home/user/notes.txt"),
                    ]
                } else {
                    crate::filesearch::load_recent_files()
                })
                .with_clipboard(overlays.tools.clipboard.clone()),
            quick_settings,
            active_sheet: None,
            overlays,
            osd: None,
            unread_notifications,
            dnd: false,
            recording: false,
            // Placeholder only: constructing shell state must never shell out.
            // The background telemetry worker (`crate::telemetry`) replaces
            // this with real wall-clock text on its first snapshot.
            clock_label: "12:00".into(),
            system,
            calendar,
            bar: Default::default(),
            bar_status: if demo {
                crate::bar_status::BarStatus::sample()
            } else {
                Default::default()
            },
            updates: demo.then_some(crate::updates::UpdateCount { repo: 7, aur: 2 }),
            session_restore: false,
            session_pending: Vec::new(),
            session_moved: std::collections::HashSet::new(),
            launcher_entries: std::collections::HashMap::new(),
            weather: demo.then_some(crate::weather::sample_snapshot()),
            weather_config: Default::default(),
            notes: if demo {
                crate::notes::NotesState::sample()
            } else {
                crate::notes::NotesState::new(crate::notes::load_notes(&crate::notes::notes_path()))
            },
            calendar_events: if demo {
                crate::calendar::sample_events()
            } else {
                Vec::new()
            },
            calendar_sources: Vec::new(),
            notification_prefs: Default::default(),
            tz_offset_secs: 0,
            night_light: Default::default(),
            local_minutes: 12 * 60,
            cc_tiles: hyprlume_services::config::CcTile::ALL.to_vec(),
            wallpaper_rotation_minutes: 0,
            export_app_theme: false,
            input: hyprlume_services::config::Input::default(),
            clipboard_enabled: false,
            clipboard_retention: hyprlume_services::config::ClipboardRetention::default(),
        }
    }

    pub fn close_all_sheets(&mut self) {
        self.launcher.close();
        self.quick_settings.close();
        self.notes.editing = false;
        self.overlays.power.pending_confirm = None;
        self.active_sheet = None;
    }

    pub fn open_sheet(&mut self, sheet: crate::overlays::ActiveSheet) {
        self.close_all_sheets();
        match sheet {
            crate::overlays::ActiveSheet::Launcher(mode) => self.launcher.open_mode(mode),
            crate::overlays::ActiveSheet::QuickSettings => self.quick_settings.open = true,
            _ => {}
        }
        self.active_sheet = Some(sheet);
    }

    pub fn toggle_sheet(&mut self, sheet: crate::overlays::ActiveSheet) {
        if self.active_sheet == Some(sheet) {
            self.close_all_sheets();
        } else {
            self.open_sheet(sheet);
        }
    }

    pub fn toggle_quick_settings(&mut self) {
        self.toggle_sheet(crate::overlays::ActiveSheet::QuickSettings);
    }

    pub fn toggle_launcher(&mut self, mode: LauncherMode) {
        self.toggle_sheet(crate::overlays::ActiveSheet::Launcher(mode));
    }

    pub fn toggle_reduced_effects(&mut self) {
        let next = !self.theme.reduced_effects;
        self.theme = CalderaTheme::with_mode(
            self.theme.accent_kind,
            self.theme.scale,
            self.theme.high_contrast,
            next,
            self.theme.dark,
        );
    }

    pub fn toggle_high_contrast(&mut self) {
        let next = !self.theme.high_contrast;
        self.theme = CalderaTheme::with_mode(
            self.theme.accent_kind,
            self.theme.scale,
            next,
            self.theme.reduced_effects,
            self.theme.dark,
        );
    }

    /// Switch the shell between the dark and light tonal schemes, keeping the
    /// wallpaper/fixed-accent seed and every other appearance knob.
    pub fn set_dark_mode(&mut self, dark: bool) {
        self.theme = CalderaTheme::with_mode(
            self.theme.accent_kind,
            self.theme.scale,
            self.theme.high_contrast,
            self.theme.reduced_effects,
            dark,
        );
    }

    /// Flip dark/light, returning the new mode (`true` = dark).
    pub fn toggle_dark_mode(&mut self) -> bool {
        let next = !self.theme.dark;
        self.set_dark_mode(next);
        next
    }

    /// Rebuild the theme after the wallpaper seed changed.
    pub fn refresh_theme(&mut self) {
        self.set_accent(self.theme.accent_kind);
    }

    pub fn set_accent(&mut self, accent: hyprlume_services::config::Accent) {
        self.theme = CalderaTheme::with_mode(
            accent,
            self.theme.scale,
            self.theme.high_contrast,
            self.theme.reduced_effects,
            self.theme.dark,
        );
    }

    /// Prune clipboard history past the configured retention window.
    /// Returns true when entries were dropped (caller persists).
    pub fn prune_clipboard(&mut self, now: u64) -> bool {
        self.overlays
            .tools
            .prune_clipboard(now, self.clipboard_retention.secs())
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.theme = CalderaTheme::with_mode(
            self.theme.accent_kind,
            scale,
            self.theme.high_contrast,
            self.theme.reduced_effects,
            self.theme.dark,
        );
    }

    pub fn active_workspace_label(&self) -> String {
        self.comp
            .focused_workspace()
            .map(|ws| ws.display_label())
            .unwrap_or_else(|| "Workspace 1".into())
    }

    pub fn trigger_osd(&mut self, feedback: OsdFeedback) {
        self.osd = Some(feedback);
    }

    pub fn active_osd(&self) -> Option<&OsdFeedback> {
        let now = Instant::now();
        self.osd.as_ref().filter(|osd| osd.is_visible(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprlume_services::desktop::sample_apps;

    #[test]
    fn launcher_filters_and_navigates_apps_and_windows() {
        let comp = CompState::sample();
        let mut launcher = LauncherState::new(sample_apps());
        launcher.open_mode(LauncherMode::Apps);

        let all = launcher.results(&comp);
        assert_eq!(all.len(), 4);

        launcher.set_query("zed");
        let filtered = launcher.results(&comp);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].title(), "Zed");

        launcher.open_mode(LauncherMode::Windows);
        let windows = launcher.results(&comp);
        assert_eq!(windows.len(), 4);
        assert_eq!(windows[0].title(), "hyprlume — crates/shell");

        launcher.move_selection(1, windows.len());
        assert_eq!(launcher.selected, 1);
        assert_eq!(
            launcher.selected_item(&comp).unwrap().title(),
            "cargo test --workspace"
        );
    }

    #[test]
    fn app_display_names_come_from_desktop_entries() {
        let launcher = LauncherState::new(sample_apps());
        assert_eq!(
            launcher.app_display_name("com.mitchellh.ghostty"),
            "Ghostty"
        );
        assert_eq!(launcher.app_display_name("firefox"), "Firefox");
        assert_eq!(
            launcher.app_display_name("org.example.someTool"),
            "SomeTool"
        );
        assert_eq!(launcher.app_display_name("kitty"), "Kitty");
        assert_eq!(launcher.app_display_name(""), "");
    }

    #[test]
    fn launcher_ranks_used_apps_first_within_a_match_tier() {
        let comp = CompState::default();
        let mut launcher = LauncherState::new(sample_apps());
        launcher.open_mode(LauncherMode::Apps);
        let names = |l: &LauncherState| -> Vec<String> {
            l.results_at(&comp, 1_000)
                .iter()
                .map(|i| i.title().to_owned())
                .collect()
        };
        let alphabetical = names(&launcher);
        let last = alphabetical.last().unwrap().clone();
        let id = launcher
            .apps
            .iter()
            .find(|a| a.name == last)
            .unwrap()
            .id
            .clone();

        launcher.history.record(&id, 900);
        assert_eq!(
            names(&launcher)[0],
            last,
            "a launched app leads the empty query"
        );

        // A better name match still beats usage.
        let first = alphabetical[0].clone();
        launcher.set_query(first.clone());
        assert_eq!(names(&launcher)[0], first);
    }

    #[test]
    fn launcher_selection_never_leaves_the_rendered_rows() {
        let mut launcher = LauncherState::new(Vec::new());
        launcher.open_mode(LauncherMode::Apps);

        // 24 results exist but only 7 rows render: selection must clamp to row 6.
        launcher.move_visible_selection(99, 24);
        assert_eq!(launcher.selected, LauncherState::VISIBLE_ROWS - 1);
        launcher.move_visible_selection(-99, 24);
        assert_eq!(launcher.selected, 0);

        // Fewer results than rows: clamp to the last real result.
        launcher.move_visible_selection(99, 3);
        assert_eq!(launcher.selected, 2);

        // Empty list stays safe.
        launcher.move_visible_selection(1, 0);
        assert_eq!(launcher.selected, 0);
    }

    #[test]
    fn osd_clamps_percent_and_tracks_visibility() {
        let osd = OsdFeedback::show("Volume", "Caldera Speakers", "volume", Some(140));
        assert_eq!(osd.percent, Some(100));
        assert!(osd.is_visible(Instant::now()));
        assert!(!osd.is_visible(Instant::now() + Duration::from_secs(3)));
    }

    /// Regression: `ShellState::new` used to poll `wpctl`/`nmcli`/`date` on the
    /// UI thread. With an empty `PATH` no subprocess can be found, so
    /// construction must still succeed with pure in-memory defaults.
    #[cfg(unix)]
    #[test]
    fn live_state_construction_never_shells_out() {
        use std::ffi::OsString;
        use std::sync::Mutex;

        static PATH_LOCK: Mutex<()> = Mutex::new(());

        struct PathGuard(Option<OsString>);

        impl Drop for PathGuard {
            fn drop(&mut self) {
                match &self.0 {
                    Some(path) => std::env::set_var("PATH", path),
                    None => std::env::remove_var("PATH"),
                }
            }
        }

        let _lock = PATH_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let empty_path =
            std::env::temp_dir().join(format!("hyprlume-empty-path-{}", std::process::id()));
        std::fs::create_dir_all(&empty_path).unwrap();

        // Drops (restores PATH) before the mutex guard at the end of the test.
        let _restore = PathGuard(std::env::var_os("PATH"));
        std::env::set_var("PATH", &empty_path);

        let state = ShellState::new(
            false,
            CalderaTheme::default(),
            CompState::default(),
            Vec::new(),
        );

        assert!(state.audio.outputs.is_empty());
        assert!(state.audio.active_player.is_none());
        assert_eq!(state.quick_settings.wifi_label, "Disconnected");
        assert!(!state.quick_settings.wifi_connected);
        assert_eq!(state.clock_label, "12:00");
        assert_eq!(state.overlays.power.battery_percent, 100);
        // Persisted clipboard history may legitimately exist on this
        // machine; construction must simply not shell out to build it.
        let _ = &state.overlays.tools.clipboard;
        assert_eq!(state.system, SystemMetrics::default());
        assert!(state.calendar.is_some());
    }

    #[test]
    fn larger_text_scale_grows_the_type_ramp() {
        let mut state = ShellState::new(
            true,
            CalderaTheme::default(),
            CompState::default(),
            Vec::new(),
        );
        let base_body = state.theme.typography.body;
        state.set_scale(1.20);
        assert_eq!(state.theme.scale, 1.20);
        assert!(
            state.theme.typography.body > base_body,
            "120% must render larger text ({} vs {base_body})",
            state.theme.typography.body
        );
        assert!(state.theme.typography.title > state.theme.typography.body);
    }

    #[test]
    fn system_metrics_default_and_sample_are_sane() {
        let default = SystemMetrics::default();
        assert_eq!(default.memory_used_mib, 0);
        assert_eq!(default.memory_percent, 0);
        assert_eq!(default.uptime_label, "0m");
        assert_eq!(default.load_1m, "0.00");

        let sample = SystemMetrics::sample();
        assert!(sample.memory_total_mib >= sample.memory_used_mib);
        assert!(sample.memory_percent <= 100);
        assert!(!sample.uptime_label.is_empty());
        assert!(!sample.load_1m.is_empty());
    }

    #[test]
    fn dark_mode_toggle_preserves_seed_and_other_appearance_knobs() {
        let mut s = ShellState::new(
            true,
            CalderaTheme::default(),
            CompState::default(),
            Vec::new(),
        );
        s.set_accent(hyprlume_services::config::Accent::Violet);
        s.toggle_high_contrast();
        assert!(s.theme.dark);

        assert!(!s.toggle_dark_mode(), "first flip lands on light");
        assert!(!s.theme.dark);
        assert_eq!(
            s.theme.accent_kind,
            hyprlume_services::config::Accent::Violet
        );
        assert!(s.theme.high_contrast, "contrast survives the mode flip");
        assert_eq!(s.theme.glass.a(), 0xff);

        // Later appearance changes must not silently reset to dark.
        s.set_scale(1.1);
        assert!(!s.theme.dark);
        s.toggle_reduced_effects();
        assert!(!s.theme.dark);

        assert!(s.toggle_dark_mode());
        s.set_dark_mode(true);
        assert!(s.theme.dark);
    }

    #[test]
    fn demo_seeds_the_sample_calendar_and_live_builds_a_month_grid() {
        let demo = ShellState::new(
            true,
            CalderaTheme::default(),
            CompState::sample(),
            sample_apps(),
        );
        assert_eq!(demo.system, SystemMetrics::sample());
        let calendar = demo.calendar.as_ref().unwrap();
        assert_eq!((calendar.year, calendar.month), (2026, 12));
        assert_eq!(calendar.today, Some(7));
        assert_eq!(calendar.cells.len() % 7, 0);

        let live = ShellState::new(
            false,
            CalderaTheme::default(),
            CompState::default(),
            Vec::new(),
        );
        assert_eq!(live.system, SystemMetrics::default());
        let calendar = live.calendar.as_ref().unwrap();
        assert!((1..=12).contains(&calendar.month));
        assert_eq!(calendar.cells.len() % 7, 0);
    }
}

#[cfg(test)]
mod launcher_command_tests {
    use super::*;

    fn launcher(query: &str) -> LauncherState {
        let mut l = LauncherState::new(Vec::new());
        l.open_mode(LauncherMode::Apps);
        l.set_query(query);
        l
    }

    #[test]
    fn prefix_lists_and_filters_commands() {
        let comp = CompState::default();
        let all = launcher(">").results(&comp);
        assert!(all.len() >= 7);
        let reboot = launcher(">reb").results(&comp);
        assert_eq!(reboot.len(), 1);
        assert!(matches!(
            &reboot[0],
            LauncherItem::Command {
                command: LauncherCommand::Power(crate::overlays::PendingPowerAction::Reboot),
                ..
            }
        ));
        let picker = launcher(">wallp").results(&comp);
        assert!(matches!(
            picker.first(),
            Some(LauncherItem::Command {
                command: LauncherCommand::OpenWallpaperPicker,
                ..
            })
        ));
    }

    #[test]
    fn clip_query_searches_text_and_image_history() {
        use crate::overlays::ClipboardEntry;
        let comp = CompState::default();
        let mut l = launcher(">clip");
        l.clipboard = vec![
            ClipboardEntry::text("cargo build --release".into(), 10),
            ClipboardEntry::text("weekly report draft".into(), 9),
            ClipboardEntry::image(vec![1, 2, 3], "/tmp/shot.png".into(), 800, 600, 8),
        ];
        let all = l.results(&comp);
        assert_eq!(all.len(), 3, ">clip alone lists recent entries");
        assert_eq!(all[0].title(), "cargo build --release");

        l.set_query(">clip CARGO");
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 1, "text search is case-insensitive");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command {
                command: LauncherCommand::CopyClipboard(entry),
                ..
            } if entry.text.as_deref() == Some("cargo build --release")
        ));

        l.set_query(">clip image");
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title(), "Image 800×600");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command {
                command: LauncherCommand::CopyClipboard(entry),
                ..
            } if entry.is_image()
        ));

        l.set_query(">clip 800x600");
        assert_eq!(l.results(&comp).len(), 1, "dimensions are searchable");

        // `>clip` with no history offers nothing instead of panicking.
        let empty = launcher(">clip anything").results(&comp);
        assert!(empty.is_empty());
    }

    #[test]
    fn name_command_renames_by_ws_index_and_clears() {
        use hyprlume_comp_client::{Workspace, WorkspaceReference};
        let comp = CompState {
            workspaces: vec![Workspace {
                id: 1,
                idx: 1,
                name: Some("old".into()),
                is_focused: true,
                is_active: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let rename = |q: &str| {
            let l = launcher(q);
            l.results(&comp)
        };
        // Bare hints complete the syntax instead of acting.
        assert!(matches!(
            &rename(">name")[0],
            LauncherItem::Command {
                command: LauncherCommand::Complete(q),
                ..
            } if q == ">name ws "
        ));
        assert!(matches!(
            &rename(">name ws")[0],
            LauncherItem::Command {
                command: LauncherCommand::Complete(q),
                ..
            } if q == ">name ws "
        ));
        // >name ws <name> renames the focused workspace (workspace: None).
        let rows = rename(">name ws deep work");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command {
                command: LauncherCommand::WorkspaceName { name: Some(n), workspace: None },
                ..
            } if n == "deep work"
        ));
        // >name 2 <name> targets index 2.
        let rows = rename(">name 2 research");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command {
                command: LauncherCommand::WorkspaceName {
                    name: Some(n),
                    workspace: Some(WorkspaceReference::Index(2)),
                },
                ..
            } if n == "research"
        ));
        // Index 0 is rejected with a hint, never an action.
        assert!(matches!(
            &rename(">name 0 dev")[0],
            LauncherItem::Command {
                command: LauncherCommand::Complete(_),
                ..
            }
        ));
        // Clear forms: focused by default, by index when given.
        let rows = rename(">name clear");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command {
                command: LauncherCommand::WorkspaceName {
                    name: None,
                    workspace: None
                },
                ..
            }
        ));
        let rows = rename(">name clear 3");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command {
                command: LauncherCommand::WorkspaceName {
                    name: None,
                    workspace: Some(WorkspaceReference::Index(3)),
                },
                ..
            }
        ));
        // >nam still finds the builtin (prefix listing).
        let rows = launcher(">nam").results(&comp);
        assert!(rows.iter().any(|r| r.title() == "Name workspace"));
    }

    #[test]
    fn pick_command_offers_the_colour_picker() {
        let comp = CompState::default();
        let rows = launcher(">pick").results(&comp);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title(), "Colour picker");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command {
                command: LauncherCommand::PickColour,
                ..
            }
        ));
        let rows = launcher(">pi").results(&comp);
        assert!(rows.iter().any(|r| r.title() == "Colour picker"));
    }

    #[test]
    fn quick_keys_match_bare_and_greater_queries() {
        let comp = CompState::default();
        let mut l = launcher("gh");
        l.quick_keys = [
            ("gh".to_owned(), "https://github.com".to_owned()),
            ("ss".to_owned(), "grim ~/shot.png".to_owned()),
        ]
        .into_iter()
        .collect();

        // Bare alias -> browser.
        let rows = l.results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Command { command: LauncherCommand::OpenUrl(url), .. }) if url == "https://github.com"
        ));
        // Bare alias with args appends an encoded path segment.
        l.set_query("gh rust-lang");
        let rows = l.results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Command { command: LauncherCommand::OpenUrl(url), .. }) if url == "https://github.com/rust-lang"
        ));
        // Shell alias, bare and via `>`.
        l.set_query("ss");
        let rows = l.results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Command { command: LauncherCommand::RunShell(cmd), .. }) if cmd == "grim ~/shot.png"
        ));
        l.set_query(">ss");
        let rows = l.results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Command { command: LauncherCommand::RunShell(cmd), .. }) if cmd == "grim ~/shot.png"
        ));
        // `>` prefix listing surfaces the alias after built-ins.
        l.set_query(">g");
        let rows = l.results(&comp);
        assert!(rows.iter().any(|r| r.title().starts_with("gh:")));
        // A merely similar word is not the alias.
        l.set_query("ghosts");
        let rows = l.results(&comp);
        assert!(!rows.iter().any(|r| r.title().starts_with("gh:")));
    }

    #[test]
    fn sheet_keywords_open_the_matching_sheet_and_suppress_web_fallback() {
        use crate::overlays::ActiveSheet;
        let comp = CompState::default();
        let sheet_of = |q: &str| {
            launcher(q).results(&comp).iter().find_map(|r| match r {
                LauncherItem::Command {
                    command: LauncherCommand::OpenSheet(sheet),
                    ..
                } => Some(*sheet),
                _ => None,
            })
        };
        assert_eq!(sheet_of("volume"), Some(ActiveSheet::Sound));
        assert_eq!(sheet_of("speaker"), Some(ActiveSheet::Sound));
        assert_eq!(sheet_of("wifi"), Some(ActiveSheet::Connections));
        assert_eq!(sheet_of("bluetooth"), Some(ActiveSheet::Connections));
        assert_eq!(sheet_of("battery"), Some(ActiveSheet::Power));
        assert_eq!(sheet_of("appearance"), Some(ActiveSheet::Settings));
        assert_eq!(sheet_of("quick settings"), Some(ActiveSheet::QuickSettings));
        assert_eq!(sheet_of("notifications"), Some(ActiveSheet::Notifications));
        assert_eq!(
            sheet_of("dashboard"),
            Some(ActiveSheet::Dashboard(
                crate::overlays::DashboardTab::Dashboard
            ))
        );
        assert_eq!(sheet_of("clipboard"), Some(ActiveSheet::Tools));
        // Title match ranks first for its own name.
        let rows = launcher("power").results(&comp);
        assert_eq!(rows[0].title(), "Power");
        assert!(!rows.iter().any(|r| matches!(
            r,
            LauncherItem::Command {
                command: LauncherCommand::OpenUrl(_),
                ..
            }
        )));
        // Empty and unrelated queries offer no sheets.
        assert_eq!(sheet_of(""), None);
        assert_eq!(sheet_of("zzzznope"), None);
    }

    #[test]
    fn slash_query_lists_recent_files_then_async_hits() {
        let comp = CompState::default();
        let mut l = launcher("/");
        l.recent_files = vec![
            std::path::PathBuf::from("/home/u/Documents/report.pdf"),
            std::path::PathBuf::from("/home/u/notes.txt"),
        ];
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title(), "report.pdf");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command { command: LauncherCommand::OpenFile(p), .. }
                if p == std::path::Path::new("/home/u/Documents/report.pdf")
        ));

        l.set_query("/notes");
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title(), "notes.txt");

        // Async hits show only for the query they were fetched for.
        l.file_hits = vec![std::path::PathBuf::from("/var/log/notes.log")];
        l.file_hits_for = "/notes".into();
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 2);
        l.set_query("/other");
        assert!(l.results(&comp).is_empty(), "stale hits are hidden");
    }

    #[test]
    fn bang_query_offers_detached_and_terminal_run_rows() {
        let comp = CompState::default();
        assert!(launcher("!").results(&comp).is_empty());
        assert!(launcher("!  ").results(&comp).is_empty());
        let rows = launcher("!echo hi && ls").results(&comp);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title(), "Run: echo hi && ls");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command { command: LauncherCommand::RunShell(cmd), .. } if cmd == "echo hi && ls"
        ));
        assert!(matches!(
            &rows[1],
            LauncherItem::Command { command: LauncherCommand::RunShellInTerminal(cmd), .. } if cmd == "echo hi && ls"
        ));
    }

    #[test]
    fn unmatched_query_falls_back_to_web_search_but_matches_do_not() {
        use hyprlume_services::desktop::sample_apps;
        let comp = CompState::default();
        assert_eq!(url_encode("a b&c/d?e=f"), "a%20b%26c%2Fd%3Fe%3Df");
        assert_eq!(url_encode("café"), "caf%C3%A9");
        assert_eq!(
            web_search_url("rust gpui"),
            "https://duckduckgo.com/?q=rust%20gpui"
        );

        let rows = launcher("hyprlume wayland tiling").results(&comp);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].title(),
            "Search the web for “hyprlume wayland tiling”"
        );
        assert!(matches!(
            &rows[0],
            LauncherItem::Command { command: LauncherCommand::OpenUrl(url), .. }
                if url == "https://duckduckgo.com/?q=hyprlume%20wayland%20tiling"
        ));

        // A matching app suppresses the fallback.
        let mut l = LauncherState::new(sample_apps());
        l.open_mode(LauncherMode::Apps);
        l.set_query("firefox");
        let rows = l.results(&comp);
        assert!(!rows.iter().any(|r| matches!(
            r,
            LauncherItem::Command {
                command: LauncherCommand::OpenUrl(_),
                ..
            }
        )));

        // Empty query never offers a web search.
        assert!(launcher("").results(&comp).is_empty());
        // A calc result suppresses it too.
        let rows = launcher("12*7").results(&comp);
        assert!(!rows.iter().any(|r| matches!(
            r,
            LauncherItem::Command {
                command: LauncherCommand::OpenUrl(_),
                ..
            }
        )));
    }

    #[test]
    fn conversion_queries_offer_a_copyable_result_first() {
        let comp = CompState::default();
        let rows = launcher("10 km in mi").results(&comp);
        assert_eq!(rows[0].title(), "= 6.2137119224 mi");
        assert!(matches!(
            &rows[0],
            LauncherItem::Command { command: LauncherCommand::Copy(v), .. } if v == "6.2137119224 mi"
        ));
        let rows = launcher(">calc 100 fahrenheit in celsius").results(&comp);
        assert_eq!(rows[0].title(), "= 37.7777777778 °C");
        // A mismatched conversion is not a calc row (falls back to web).
        let rows = launcher("10 km in lb").results(&comp);
        assert!(!rows.iter().any(|r| r.title().starts_with("= ")));
    }

    #[test]
    fn math_queries_offer_a_copyable_result_first() {
        let comp = CompState::default();
        let rows = launcher("12*7").results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Command { command: LauncherCommand::Copy(v), .. }) if v == "84"
        ));
        let rows = launcher(">calc (1+2)^2").results(&comp);
        assert_eq!(rows[0].title(), "= 9");
        // No apps indexed: "firefox" falls back to a web search row.
        let rows = launcher("firefox").results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Command {
                command: LauncherCommand::OpenUrl(_),
                ..
            })
        ));
    }

    #[test]
    fn desktop_actions_surface_under_and_without_their_app() {
        use hyprlume_services::desktop::sample_apps;
        let comp = CompState::default();
        let with_apps = |query: &str| {
            let mut l = LauncherState::new(sample_apps());
            l.open_mode(LauncherMode::Apps);
            l.set_query(query);
            l.results(&comp)
        };

        // Strong app match: actions sit directly under Firefox.
        let rows = with_apps("firefox");
        let titles: Vec<&str> = rows.iter().map(|r| r.title()).collect();
        assert_eq!(titles[0], "Firefox");
        assert!(
            titles.contains(&"Firefox: New Private Window"),
            "{titles:?}"
        );
        assert!(titles.contains(&"Firefox: New Window"), "{titles:?}");
        assert!(
            matches!(&rows[1], LauncherItem::AppAction { app_id, .. } if app_id.contains("firefox")),
            "action row follows its app"
        );

        // Action-name match without an app match.
        let rows = with_apps("private");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title(), "Firefox: New Private Window");

        // Empty and weak (generic-name) queries surface no actions.
        let rows = with_apps("");
        assert!(!rows
            .iter()
            .any(|r| matches!(r, LauncherItem::AppAction { .. })));
        let rows = with_apps("browser");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title(), "Firefox");
    }

    #[test]
    fn actions_without_a_runnable_exec_are_not_offered() {
        let raw = "[Desktop Entry]\nType=Application\nName=Firefox\n\
                   Exec=firefox %u\nActions=broken;\n\n\
                   [Desktop Action broken]\nName=Broken Action\nExec=%u\n";
        let entry = hyprlume_services::desktop::parse_desktop_entry("firefox.desktop", raw)
            .expect("entry parses");
        let comp = CompState::default();
        let mut l = LauncherState::new(vec![entry]);
        l.open_mode(LauncherMode::Apps);
        l.set_query("firefox");
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 1, "only the app row; the action has no argv");
        assert!(matches!(rows[0], LauncherItem::App { .. }));
    }

    #[test]
    fn question_query_lists_and_filters_keybindings() {
        let comp = CompState::default();
        let mut l = LauncherState::new(Vec::new());
        l.open_mode(LauncherMode::Apps);
        l.keybindings = crate::keybindings::parse_keybindings(
            "binds {\n\
             Mod+T hotkey-overlay-title=\"Open terminal\" { spawn \"foot\"; }\n\
             Mod+Shift+E { quit; }\n\
             Mod+J { focus-workspace-down; }\n\
             }\n",
        );

        l.set_query("?");
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 3, "? alone lists every binding");
        assert!(matches!(
            &rows[0],
            LauncherItem::Keybind { keys, title, .. }
                if keys == &["Super".to_owned(), "T".to_owned()] && title == "Open terminal"
        ));
        assert_eq!(rows[1].subtitle(), "quit");

        l.set_query("?work");
        let rows = l.results(&comp);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title(), "Focus workspace down");

        // `>keys` completes to `?`.
        let rows = launcher(">key").results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Command { command: LauncherCommand::Complete(q), .. }) if q == "?"
        ));
    }

    #[test]
    fn colon_query_searches_emoji_by_name_and_keyword() {
        let comp = CompState::default();
        let rows = launcher(":fire").results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Emoji { glyph, name, .. }) if glyph == "🔥" && name == "Fire"
        ));
        assert_eq!(rows[0].subtitle(), ":fire");
        let rows = launcher(":flame").results(&comp);
        assert!(rows.iter().any(|r| r.title() == "Fire"));
        // `:` alone lists popular emoji, recents first once recorded.
        let mut l = launcher(":");
        assert!(!l.results(&comp).is_empty());
        l.emoji_history.record("🚀");
        let rows = l.results(&comp);
        assert!(matches!(
            rows.first(),
            Some(LauncherItem::Emoji { glyph, .. }) if glyph == "🚀"
        ));
        assert_eq!(
            rows.iter()
                .filter(|r| matches!(r, LauncherItem::Emoji { glyph, .. } if glyph == "🚀"))
                .count(),
            1,
            "recent emoji appears once, at the front"
        );
    }
}

#[cfg(test)]
mod bar_module_tests {
    use super::*;
    use hyprlume_services::config::Bar;

    fn state() -> ShellState {
        ShellState::new(
            true,
            hyprlume_ui::CalderaTheme::default(),
            CompState::default(),
            Vec::new(),
        )
    }

    #[test]
    fn toggling_a_module_returns_it_to_its_default_place() {
        let mut s = state();
        assert_eq!(s.bar, Bar::default());
        s.set_bar_module(BarModule::SystemGraphs, true);
        // Graphs rank before privacy, so they lead the right section.
        assert_eq!(s.bar.right.first(), Some(&BarModule::SystemGraphs));
        s.set_bar_module(BarModule::SystemGraphs, true);
        assert!(s.bar.validate().is_ok(), "never added twice");

        s.set_bar_module(BarModule::Clock, false);
        assert!(s.bar.center.is_empty());
        s.set_bar_module(BarModule::Clock, true);
        assert_eq!(s.bar.center, vec![BarModule::Clock]);

        s.set_bar_module(BarModule::SystemGraphs, false);
        assert_eq!(s.bar, Bar::default());
    }

    #[test]
    fn control_center_tiles_add_remove_and_reorder() {
        use hyprlume_services::config::CcTile;
        let mut s = state();
        assert_eq!(s.cc_tiles, CcTile::ALL.to_vec());

        s.set_cc_tile(CcTile::KeepAwake, false);
        assert!(!s.cc_tile_visible(CcTile::KeepAwake));
        assert_eq!(s.cc_tiles.len(), 4);
        // Re-adding returns it to its default-order slot, never duplicated.
        s.set_cc_tile(CcTile::KeepAwake, true);
        s.set_cc_tile(CcTile::KeepAwake, true);
        assert_eq!(s.cc_tiles, CcTile::ALL.to_vec());

        s.move_cc_tile(CcTile::DarkMode, -2);
        assert_eq!(s.cc_tiles[2], CcTile::DarkMode);
        s.move_cc_tile(CcTile::DarkMode, -99);
        assert_eq!(s.cc_tiles[0], CcTile::DarkMode, "clamped to the front");
        s.move_cc_tile(CcTile::DarkMode, 99);
        assert_eq!(
            s.cc_tiles.last(),
            Some(&CcTile::DarkMode),
            "clamped to the end"
        );
        s.move_cc_tile(CcTile::Focus, 0);
        let before = s.cc_tiles.clone();
        s.set_cc_tile(CcTile::Focus, false);
        s.move_cc_tile(CcTile::Focus, 1);
        assert_eq!(
            s.cc_tiles.len(),
            before.len() - 1,
            "moving a hidden tile is a no-op"
        );
    }

    #[test]
    fn readings_are_only_wanted_for_shown_modules() {
        let mut s = state();
        let wants = s.bar_wants();
        assert!(!wants.graphs && wants.privacy && wants.caps_lock && wants.kbd_backlight);
        s.set_bar_module(BarModule::Privacy, false);
        s.set_bar_module(BarModule::KeyboardLayout, false);
        assert!(!s.bar_wants().any());
    }
}

#[cfg(test)]
mod bar_workspace_tests {
    use super::*;
    use hyprlume_comp_client::{Window, WindowLayout, Workspace};

    fn ws(id: u64, idx: u8, active: bool) -> Workspace {
        Workspace {
            id,
            idx,
            is_active: active,
            ..Default::default()
        }
    }

    fn win(id: u64, ws: u64, app: &str, column: Option<usize>) -> Window {
        Window {
            id,
            app_id: Some(app.into()),
            workspace_id: Some(ws),
            layout: WindowLayout {
                pos_in_scrolling_layout: column.map(|c| (c, 1)),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn slots_list_distinct_apps_in_column_order() {
        let comp = CompState {
            workspaces: vec![ws(10, 1, false), ws(20, 2, true), ws(30, 6, false)],
            windows: vec![
                win(1, 10, "foot", Some(2)),
                win(2, 10, "firefox", Some(1)),
                win(3, 10, "foot", Some(3)),
                win(4, 10, "mpv", None),
                win(5, 10, "code", Some(4)),
                win(6, 20, "foot", Some(1)),
            ],
            ..Default::default()
        };
        let state = ShellState::new(
            false,
            hyprlume_ui::CalderaTheme::default(),
            comp,
            Vec::new(),
        );
        let slots = state.bar_workspaces();
        assert_eq!(
            slots.iter().map(|s| s.idx).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6]
        );
        let first = &slots[0];
        let ids: Vec<u64> = first.apps.iter().map(|a| a.window_id).collect();
        // firefox (column 1), foot (column 2, first window), code; mpv floats
        // and overflows.
        assert_eq!(ids, [2, 1, 5]);
        assert_eq!(first.more, 1);
        assert_eq!(first.apps[1].icon.as_deref(), Some("foot"));
        assert!(slots[1].active && !slots[0].active);
        assert!(slots[2].apps.is_empty());
    }

    #[test]
    fn slots_carry_workspace_names_and_name_glyphs() {
        let mut named = ws(10, 1, true);
        named.name = Some("term stuff".into());
        let comp = CompState {
            workspaces: vec![named, ws(20, 2, false)],
            ..Default::default()
        };
        let state = ShellState::new(
            false,
            hyprlume_ui::CalderaTheme::default(),
            comp,
            Vec::new(),
        );
        let slots = state.bar_workspaces();
        assert_eq!(slots[0].name.as_deref(), Some("term stuff"));
        assert_eq!(slots[1].name, None);
        assert_eq!(
            workspace_name_glyph("term stuff"),
            Some(hyprlume_ui::icons::TERMINAL)
        );
        assert_eq!(
            workspace_name_glyph("deep-work"),
            None,
            "hyphenated non-keyword names get no glyph"
        );
        assert_eq!(
            workspace_name_glyph("Music"),
            Some(hyprlume_ui::icons::MUSIC)
        );
    }

    #[test]
    fn notification_app_matching_covers_id_segment_and_name() {
        assert!(notification_matches_app(
            "org.mozilla.firefox",
            Some("org.mozilla.firefox"),
            "Firefox"
        ));
        assert!(notification_matches_app(
            "Firefox",
            Some("org.mozilla.firefox"),
            "Firefox"
        ));
        assert!(notification_matches_app(
            "firefox",
            Some("org.mozilla.firefox"),
            "Wrong Name"
        ));
        assert!(notification_matches_app(
            "Google Chrome",
            Some("google-chrome"),
            "Google Chrome"
        ));
        assert!(!notification_matches_app(
            "Cargo",
            Some("org.mozilla.firefox"),
            "Firefox"
        ));
        assert!(!notification_matches_app("", Some("foot"), "Foot"));
        assert!(!notification_matches_app(
            "firefox",
            None,
            "Nightly Browser"
        ));
    }

    #[test]
    fn bar_icons_carry_unread_badges_and_unity_progress() {
        use crate::launcher_entry::LauncherEntryState;
        use crate::overlays::NotificationItem;
        let mut state = ShellState::new(
            false,
            hyprlume_ui::CalderaTheme::default(),
            CompState {
                workspaces: vec![ws(10, 1, true)],
                windows: vec![win(1, 10, "org.mozilla.firefox", Some(1))],
                ..Default::default()
            },
            Vec::new(),
        );
        state.overlays.notifications.items = vec![
            NotificationItem {
                id: 1,
                revision: 0,
                app: "Firefox".into(),
                title: "t".into(),
                body: String::new(),
                time_label: String::new(),
                segments: Vec::new(),
                image_path: None,
                image: None,
                app_icon: None,
            },
            NotificationItem {
                id: 2,
                revision: 0,
                app: "org.mozilla.firefox".into(),
                title: "t".into(),
                body: String::new(),
                time_label: String::new(),
                segments: Vec::new(),
                image_path: None,
                image: None,
                app_icon: None,
            },
            NotificationItem {
                id: 3,
                revision: 0,
                app: "System".into(),
                title: "t".into(),
                body: String::new(),
                time_label: String::new(),
                segments: Vec::new(),
                image_path: None,
                image: None,
                app_icon: None,
            },
        ];
        state.launcher_entries.insert(
            "orgmozillafirefox".into(),
            LauncherEntryState {
                progress: Some(0.5),
                count: 2,
            },
        );
        let slots = state.bar_workspaces();
        let app = &slots[0].apps[0];
        assert_eq!(app.unread, 4, "2 notifications + Unity count 2");
        assert_eq!(app.progress, Some(0.5));
    }

    #[test]
    fn at_least_four_slots_even_with_one_workspace() {
        let comp = CompState {
            workspaces: vec![ws(1, 1, true)],
            ..Default::default()
        };
        let state = ShellState::new(
            false,
            hyprlume_ui::CalderaTheme::default(),
            comp,
            Vec::new(),
        );
        assert_eq!(state.bar_workspaces().len(), BAR_WS_MIN_SLOTS as usize);
    }
}
