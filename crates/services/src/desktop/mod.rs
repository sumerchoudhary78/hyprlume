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
    /// Raw `Exec=` line from the `.desktop` file, if any.
    #[serde(default)]
    pub exec: Option<String>,
    /// `Terminal=true`: the command must run inside a terminal emulator.
    #[serde(default)]
    pub terminal: bool,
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
        // "code" finds "Visual Studio Code", "studio" finds "Android Studio".
        if name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with(&q))
        {
            return Some(75);
        }
        // Initials, like Spotlight: "vsc" finds "Visual Studio Code".
        if q.len() >= 2 && initials(&name).starts_with(&q) {
            return Some(70);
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
            exec: Some("ghostty".into()),
            terminal: false,
        },
        AppEntry {
            id: "dev.zed.Zed.desktop".into(),
            name: "Zed".into(),
            generic_name: "Code Editor".into(),
            comment: "High-performance multiplayer code editor".into(),
            icon: Some("text-editor".into()),
            keywords: vec!["ide".into(), "rust".into(), "code".into()],
            exec: Some("zed".into()),
            terminal: false,
        },
        AppEntry {
            id: "org.mozilla.firefox.desktop".into(),
            name: "Firefox".into(),
            generic_name: "Web Browser".into(),
            comment: "Browse the World Wide Web".into(),
            icon: Some("web-browser".into()),
            keywords: vec!["internet".into(), "web".into()],
            exec: Some("firefox".into()),
            terminal: false,
        },
        AppEntry {
            id: "org.gnome.Nautilus.desktop".into(),
            name: "Files".into(),
            generic_name: "File Manager".into(),
            comment: "Access and organize files".into(),
            icon: Some("system-file-manager".into()),
            keywords: vec!["folder".into(), "explorer".into()],
            exec: Some("nautilus".into()),
            terminal: false,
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
    let mut exec = None;
    let mut terminal = false;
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
            "Exec" => {
                let v = value.trim();
                if !v.is_empty() {
                    exec = Some(v.to_owned());
                }
            }
            "Terminal" => terminal = value.trim().eq_ignore_ascii_case("true"),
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
        exec,
        terminal,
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

/// Remove `.desktop` `Exec=` field codes (`%f`, `%U`, `%i`, …) and turn
/// `%%` into a literal `%`.
///
/// Unknown escapes such as `%z` and a lone `%` are not field codes and are
/// kept verbatim. Whitespace left behind by removed codes is collapsed.
pub fn strip_field_codes(exec: &str) -> String {
    let mut out = String::with_capacity(exec.len());
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('%') => {
                chars.next();
                out.push('%');
            }
            Some(code) if "fFuUdDnNickvm".contains(code) => {
                chars.next();
            }
            // A lone '%' or an unknown escape is not a field code.
            _ => out.push('%'),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Split a `.desktop` `Exec=` value into an argv.
///
/// Whitespace separates arguments, double and single quotes group (keeping
/// the spaces inside), and a backslash escapes the following character
/// (inside double quotes this is how `\"` and `\\` are written). Empty
/// tokens are dropped.
///
/// Malformed input is tolerated: if a quote is left unterminated, the
/// partially parsed token is discarded and only the tokens completed before
/// it are returned (possibly none).
pub fn split_exec_argv(exec: &str) -> Vec<String> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Quote {
        None,
        Double,
        Single,
    }

    let mut quote = Quote::None;
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Quote::None => match c {
                c if c.is_whitespace() => {
                    if !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                    }
                }
                '"' => quote = Quote::Double,
                '\'' => quote = Quote::Single,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                c => current.push(c),
            },
            Quote::Double => match c {
                '"' => quote = Quote::None,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                c => current.push(c),
            },
            Quote::Single => match c {
                '\'' => quote = Quote::None,
                c => current.push(c),
            },
        }
    }
    if quote != Quote::None {
        return tokens;
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Terminals tried, in order, when `$TERMINAL` is not set.
const TERMINAL_CANDIDATES: [&str; 4] = ["ghostty", "foot", "kitty", "alacritty"];

/// Wrap `command` so it runs inside a terminal emulator.
///
/// `$TERMINAL` wins when set; it may contain arguments (for example
/// `TERMINAL="foot -s"`), which are split with [`split_exec_argv`].
/// Otherwise the first of [`TERMINAL_CANDIDATES`] found on `PATH` is used.
/// The result is `<terminal> -e <command…>`. If no terminal is available the
/// command is returned unchanged.
pub fn terminal_argv(terminal: Option<&str>, command: &[String]) -> Vec<String> {
    terminal_argv_with(terminal, find_on_path, command)
}

/// [`terminal_argv`] with an injectable `PATH` lookup, for deterministic tests.
pub fn terminal_argv_with(
    terminal: Option<&str>,
    path_lookup: impl Fn(&str) -> Option<PathBuf>,
    command: &[String],
) -> Vec<String> {
    let terminal = terminal
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(split_exec_argv)
        .filter(|argv| !argv.is_empty());
    let mut argv = match terminal {
        Some(argv) => argv,
        None => match TERMINAL_CANDIDATES
            .iter()
            .find_map(|name| path_lookup(name))
        {
            Some(path) => vec![path.to_string_lossy().into_owned()],
            None => return command.to_vec(),
        },
    };
    argv.push("-e".to_owned());
    argv.extend(command.iter().cloned());
    argv
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Resolve the argv [`spawn_desktop_app`] would run for `app`.
///
/// Prefers the `Exec=` command (field codes stripped, and wrapped in a
/// terminal when `Terminal=true`); falls back to `gtk-launch <id>` when the
/// entry has no `Exec` line. `gtk-launch` itself honours `Terminal=true`, so
/// the fallback is never wrapped again.
pub fn desktop_app_argv(app: &AppEntry) -> Result<Vec<String>, String> {
    let mut argv = match app.exec.as_deref() {
        Some(exec) => {
            let argv = split_exec_argv(&strip_field_codes(exec));
            if argv.is_empty() {
                return Err(format!(
                    "{}: Exec command is empty after removing field codes",
                    app.id
                ));
            }
            argv
        }
        None => applications::desktop_argv(&app.id).map_err(|err| format!("{}: {err}", app.id))?,
    };
    if app.terminal && app.exec.is_some() {
        let terminal = std::env::var("TERMINAL").ok();
        argv = terminal_argv(terminal.as_deref(), &argv);
    }
    Ok(argv)
}

/// Launch `app` fully detached: no shell, null stdin/stdout/stderr and no
/// waiting, so closing the shell never kills the launched application.
/// First letter of every word: "visual studio code" -> "vsc".
fn initials(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .collect()
}

pub fn spawn_desktop_app(app: &AppEntry) -> Result<(), String> {
    spawn_detached(&desktop_app_argv(app)?)
}

fn spawn_detached(argv: &[String]) -> Result<(), String> {
    let Some((program, args)) = argv.split_first() else {
        return Err("empty launch command".to_owned());
    };
    // Reaped on exit so closed apps don't linger as zombies of the shell.
    crate::process::spawn_reaped(std::process::Command::new(program).args(args))
        .map_err(|err| format!("{program}: {err}"))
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

    fn app(id: &str, exec: Option<&str>, terminal: bool) -> AppEntry {
        AppEntry {
            id: id.into(),
            name: id.into(),
            generic_name: String::new(),
            comment: String::new(),
            icon: None,
            keywords: Vec::new(),
            exec: exec.map(Into::into),
            terminal,
        }
    }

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

        let mut code = app("code", None, false);
        code.name = "Visual Studio Code".into();
        assert_eq!(code.match_score("visual"), Some(85));
        assert_eq!(code.match_score("code"), Some(75));
        assert_eq!(code.match_score("vsc"), Some(70));
        assert_eq!(code.match_score("udio"), Some(65));
        assert_eq!(code.match_score("v"), Some(85));
        assert_eq!(code.match_score("x"), None);
        assert_eq!(entry.exec, None);
        assert!(!entry.terminal);

        let hidden = "[Desktop Entry]\nType=Application\nName=Hidden\nNoDisplay=true\n";
        assert!(parse_desktop_entry("hidden.desktop", hidden).is_none());
    }

    #[test]
    fn parses_exec_and_terminal_from_desktop_entries() {
        let raw = r#"
[Desktop Entry]
Type=Application
Name=htop
Exec=htop %U
Terminal=true
Icon=htop
"#;
        let entry = parse_desktop_entry("htop.desktop", raw).unwrap();
        assert_eq!(entry.exec.as_deref(), Some("htop %U"));
        assert!(entry.terminal);

        let raw = "[Desktop Entry]\nType=Application\nName=Editor\n\
                   Exec=kitty -e vim %F\nTerminal=TRUE\n";
        let entry = parse_desktop_entry("editor.desktop", raw).unwrap();
        assert_eq!(entry.exec.as_deref(), Some("kitty -e vim %F"));
        assert!(entry.terminal);

        let raw = "[Desktop Entry]\nType=Application\nName=NoExec\nExec=   \n";
        let entry = parse_desktop_entry("noexec.desktop", raw).unwrap();
        assert_eq!(entry.exec, None);
        assert!(!entry.terminal);
    }

    #[test]
    fn strips_field_codes_and_keeps_literal_percent() {
        assert_eq!(
            strip_field_codes("app %f --url %U --icon %i 50%% %z"),
            "app --url --icon 50% %z"
        );
        assert_eq!(strip_field_codes("%F %u %d %D %n %N %c %k %v %m"), "");
        // A lone % and an unknown escape are not field codes.
        assert_eq!(strip_field_codes("echo 100%"), "echo 100%");
        assert_eq!(strip_field_codes("printf %s"), "printf %s");
        // %% is a literal %, so the following f stays.
        assert_eq!(strip_field_codes("%%f"), "%f");
        assert_eq!(strip_field_codes("  a   %f   b  "), "a b");
    }

    #[test]
    fn splits_exec_argv_with_quotes_and_escapes() {
        assert_eq!(
            split_exec_argv(r#"foo --title "Hello World" 'single quoted' bar"#),
            ["foo", "--title", "Hello World", "single quoted", "bar"]
        );
        assert_eq!(
            split_exec_argv(r#"foo "a \"quoted\" word" tail"#),
            ["foo", r#"a "quoted" word"#, "tail"]
        );
        assert_eq!(
            split_exec_argv(r"foo path\ with\ spaces"),
            ["foo", "path with spaces"]
        );
        assert_eq!(split_exec_argv(r#"foo "" bar"#), ["foo", "bar"]);
        assert!(split_exec_argv("  \t ").is_empty());
        assert!(split_exec_argv("").is_empty());
        // Unterminated quote: the partial token is dropped.
        assert_eq!(split_exec_argv(r#"foo "unterminated arg"#), ["foo"]);
        assert!(split_exec_argv(r#""unterminated"#).is_empty());
    }

    #[test]
    fn wraps_commands_in_the_preferred_terminal() {
        let command = vec!["htop".to_owned(), "-d".to_owned()];

        assert_eq!(
            terminal_argv_with(Some("myterm --flag"), |_| None, &command),
            ["myterm", "--flag", "-e", "htop", "-d"]
        );
        assert_eq!(
            terminal_argv_with(
                None,
                |name| (name == "foot").then(|| PathBuf::from("/usr/bin/foot")),
                &command
            ),
            ["/usr/bin/foot", "-e", "htop", "-d"]
        );
        // ghostty is the first candidate when several are installed.
        assert_eq!(
            terminal_argv_with(
                None,
                |name| Some(PathBuf::from(format!("/bin/{name}"))),
                &command
            ),
            ["/bin/ghostty", "-e", "htop", "-d"]
        );
        // A blank $TERMINAL falls through to PATH detection.
        assert_eq!(
            terminal_argv_with(
                Some("   "),
                |name| (name == "kitty").then(|| PathBuf::from("/usr/bin/kitty")),
                &command
            ),
            ["/usr/bin/kitty", "-e", "htop", "-d"]
        );
        // No terminal at all: run the command unchanged.
        assert_eq!(terminal_argv_with(None, |_| None, &command), ["htop", "-d"]);
    }

    #[test]
    fn selects_exec_when_present_and_gtk_launch_otherwise() {
        assert_eq!(
            desktop_app_argv(&app("htop.desktop", Some("htop %U"), false)).unwrap(),
            ["htop"]
        );
        assert_eq!(
            desktop_app_argv(&app(
                "myapp.desktop",
                Some(r#""my app" --open "%f""#),
                false
            ))
            .unwrap(),
            ["my app", "--open"]
        );
        assert_eq!(
            desktop_app_argv(&app("htop.desktop", None, false)).unwrap(),
            ["gtk-launch", "--", "htop.desktop"]
        );
        assert!(desktop_app_argv(&app("bad id;sh", None, false)).is_err());
        assert!(desktop_app_argv(&app("empty.desktop", Some("  %f %U  "), false)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn spawns_detached_and_reports_spawn_errors() {
        assert!(spawn_desktop_app(&app("true.desktop", Some("/usr/bin/true"), false)).is_ok());
        let err = spawn_desktop_app(&app(
            "missing.desktop",
            Some("hyprlume-definitely-missing --flag"),
            false,
        ))
        .unwrap_err();
        assert!(err.contains("hyprlume-definitely-missing"), "{err}");
        let err = spawn_desktop_app(&app("../bad.desktop", None, false)).unwrap_err();
        assert!(err.contains("Invalid desktop application id"), "{err}");
    }
}
