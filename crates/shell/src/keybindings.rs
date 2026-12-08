//! Compositor keybinding cheat sheet data for the launcher's `?` mode.
//!
//! Bindings are parsed once from the compositor's KDL config
//! (`binds { ... }` block) by a pure function, so the launcher never does
//! file I/O while rendering. Each entry keeps its raw combo and action
//! statement plus a human description: the config's
//! `hotkey-overlay-title` when present, else a readable form of the action
//! (`focus-workspace-down` -> "Focus workspace down", `spawn "foot"` ->
//! "Run foot").

use std::path::PathBuf;

/// One `binds {}` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBinding {
    /// Raw combo as written, e.g. `Mod+Shift+E`.
    pub combo: String,
    /// Human description shown as the row title.
    pub description: String,
    /// Raw action statement, e.g. `spawn "foot"`.
    pub action: String,
}

impl KeyBinding {
    /// Keycap labels for the combo (`Mod` shown as `Super`).
    pub fn labels(&self) -> Vec<String> {
        key_labels(&self.combo)
    }
}

/// Split a combo into display labels: `Mod+Shift+E` -> `[Super, Shift, E]`.
pub fn key_labels(combo: &str) -> Vec<String> {
    combo
        .split('+')
        .filter(|part| !part.is_empty())
        .map(|part| match part {
            "Mod" => "Super".to_owned(),
            "Control" | "Ctrl" => "Ctrl".to_owned(),
            "Return" => "Enter".to_owned(),
            _ if part.chars().count() == 1 => part.to_ascii_uppercase(),
            _ => part.to_owned(),
        })
        .collect()
}

/// Readable form of an action statement, used when the binding has no
/// `hotkey-overlay-title`.
pub fn describe_action(statement: &str) -> String {
    let tokens = tokenize_action(statement);
    let Some((head, args)) = tokens.split_first() else {
        return String::new();
    };
    if head == "spawn" {
        return if args.is_empty() {
            "Run".to_owned()
        } else {
            format!("Run {}", args.join(" "))
        };
    }
    let human = head
        .split('-')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut description = match human.chars().next() {
        Some(first) => {
            first.to_ascii_uppercase().to_string() + human[first.len_utf8()..].trim_start()
        }
        None => human,
    };
    if !args.is_empty() {
        description.push(' ');
        description.push_str(&args.join(" "));
    }
    description.trim().to_owned()
}

fn tokenize_action(statement: &str) -> Vec<String> {
    let chars: Vec<char> = statement.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == ';' {
            i += 1;
        } else if c == '"' {
            let (value, next) = parse_string(&chars, i);
            tokens.push(value);
            i = next;
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() && chars[i] != ';' {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        }
    }
    tokens
}

/// Parse a KDL string starting at the opening quote; returns the unescaped
/// contents and the index just past the closing quote.
fn parse_string(chars: &[char], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start + 1;
    while i < chars.len() {
        match chars[i] {
            '"' => return (out, i + 1),
            '\\' => {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                match chars[i] {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '0' => out.push('\0'),
                    'u' if chars.get(i + 1) == Some(&'{') => {
                        let mut j = i + 2;
                        let mut hex = String::new();
                        while j < chars.len() && chars[j] != '}' {
                            hex.push(chars[j]);
                            j += 1;
                        }
                        if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            out.push(c);
                        }
                        i = j;
                    }
                    other => out.push(other),
                }
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    (out, i)
}

/// Remove `//` and `/* */` comments outside strings (newlines preserved).
fn strip_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
        } else if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            out.push(' ');
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Index just past the `{` opening the first `binds` block.
fn find_binds_block(chars: &[char]) -> Option<usize> {
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            i = parse_string(chars, i).1;
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '-')
            {
                i += 1;
            }
            if chars[start..i].iter().collect::<String>() == "binds" {
                let mut j = i;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if chars.get(j) == Some(&'{') {
                    return Some(j + 1);
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Extract `hotkey-overlay-title="..."` from a segment, returning the title
/// and the segment with that property removed.
fn extract_title(segment: &str) -> (Option<String>, String) {
    let chars: Vec<char> = segment.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            i = parse_string(&chars, i).1;
            continue;
        }
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '-')
            {
                i += 1;
            }
            if chars[start..i].iter().collect::<String>() == "hotkey-overlay-title" {
                let mut j = i;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if chars.get(j) == Some(&'=') {
                    j += 1;
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    if chars.get(j) == Some(&'"') {
                        let (title, end) = parse_string(&chars, j);
                        let mut rest: String = chars[..start].iter().collect();
                        rest.extend(&chars[end..]);
                        return (Some(title), rest);
                    }
                }
            }
            continue;
        }
        i += 1;
    }
    (None, segment.to_owned())
}

/// Parse the inside of a `{ ... }` block; `pos` starts just past `{` and
/// ends just past the matching `}`.
fn parse_block(chars: &[char], pos: &mut usize) -> String {
    let start = *pos;
    let mut depth = 1usize;
    while *pos < chars.len() && depth > 0 {
        match chars[*pos] {
            '"' => *pos = parse_string(chars, *pos).1,
            '{' => {
                depth += 1;
                *pos += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                *pos += 1;
            }
            _ => *pos += 1,
        }
    }
    let inner: String = chars[start..*pos].iter().collect();
    if *pos < chars.len() {
        *pos += 1; // consume the closing brace
    }
    inner
}

/// First statement of an action block (up to the first top-level `;`).
fn first_statement(block: &str) -> String {
    let chars: Vec<char> = block.chars().collect();
    let mut i = 0;
    let mut depth = 0i32;
    while i < chars.len() {
        match chars[i] {
            '"' => i = parse_string(&chars, i).1,
            '{' => {
                depth += 1;
                i += 1;
            }
            '}' => {
                depth -= 1;
                i += 1;
            }
            ';' if depth == 0 => break,
            _ => i += 1,
        }
    }
    chars[..i].iter().collect::<String>().trim().to_owned()
}

/// Parse every binding in the config's `binds { ... }` block, in file
/// order. Input without a `binds` block yields no bindings.
pub fn parse_keybindings(input: &str) -> Vec<KeyBinding> {
    let cleaned = strip_comments(input);
    let chars: Vec<char> = cleaned.chars().collect();
    let Some(mut pos) = find_binds_block(&chars) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    'entries: loop {
        while pos < chars.len() && (chars[pos].is_whitespace() || chars[pos] == ';') {
            pos += 1;
        }
        if pos >= chars.len() || chars[pos] == '}' {
            break;
        }
        // Key combo token.
        let key_start = pos;
        while pos < chars.len()
            && !chars[pos].is_whitespace()
            && chars[pos] != '{'
            && chars[pos] != ';'
            && chars[pos] != '}'
        {
            pos += 1;
        }
        if pos == key_start {
            pos += 1;
            continue;
        }
        let combo: String = chars[key_start..pos].iter().collect();
        // Segment after the combo (properties) up to its terminator.
        let seg_start = pos;
        let mut seg_end = pos;
        let mut terminator = None;
        while pos < chars.len() {
            match chars[pos] {
                '"' => pos = parse_string(&chars, pos).1,
                '{' | ';' | '\n' | '}' => {
                    terminator = Some(chars[pos]);
                    seg_end = pos;
                    break;
                }
                _ => pos += 1,
            }
        }
        if pos >= chars.len() {
            seg_end = chars.len();
        }
        let segment: String = chars[seg_start..seg_end].iter().collect();
        let (title, rest) = extract_title(&segment);
        let action: String;
        match terminator {
            Some('{') => {
                pos += 1;
                let inner = parse_block(&chars, &mut pos);
                action = first_statement(&inner);
            }
            Some(';') => {
                pos += 1;
                action = rest.trim().to_owned();
            }
            Some('\n') => {
                // An action block may open on the next line.
                let mut j = pos;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if chars.get(j) == Some(&'{') {
                    pos = j + 1;
                    let inner = parse_block(&chars, &mut pos);
                    action = first_statement(&inner);
                } else {
                    action = rest.trim().to_owned();
                }
            }
            Some('}') => {
                action = rest.trim().to_owned();
                if !action.is_empty() {
                    push_binding(&mut out, combo, title, action);
                }
                break 'entries;
            }
            None => action = rest.trim().to_owned(),
            // Only the terminators above are produced by the segment scan.
            Some(_) => action = rest.trim().to_owned(),
        }
        if !action.is_empty() {
            push_binding(&mut out, combo, title, action);
        }
    }
    out
}

fn push_binding(out: &mut Vec<KeyBinding>, combo: String, title: Option<String>, action: String) {
    let description = title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| describe_action(&action));
    out.push(KeyBinding {
        combo,
        description,
        action,
    });
}

/// Filter bindings for a `?` query: empty lists all in config order,
/// otherwise description/action/combo matches rank first.
pub fn search_keybindings(bindings: &[KeyBinding], query: &str) -> Vec<KeyBinding> {
    let q = normalize(query);
    if q.is_empty() {
        return bindings.to_vec();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(u32, usize, KeyBinding)> = bindings
        .iter()
        .enumerate()
        .filter_map(|(index, binding)| {
            let description = normalize(&binding.description);
            let action = normalize(&binding.action);
            let labels = normalize(&binding.labels().join(" "));
            let combined = format!(
                "{description} {action} {} {labels}",
                binding.combo.to_ascii_lowercase()
            );
            let score = if description == q {
                100
            } else if description.starts_with(&q) {
                85
            } else if action.starts_with(&q) {
                75
            } else if description
                .split_whitespace()
                .any(|word| word.starts_with(words[0]))
                && (words.len() == 1 || description.contains(&q))
            {
                70
            } else if combined.contains(&q) {
                60
            } else if words.iter().all(|word| combined.contains(word)) {
                50
            } else if words.iter().all(|word| {
                combined
                    .split_whitespace()
                    .any(|token| token.starts_with(word))
            }) {
                40
            } else {
                return None;
            };
            Some((score, index, binding.clone()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, binding)| binding).collect()
}

fn normalize(text: &str) -> String {
    text.to_ascii_lowercase()
        .replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Config paths tried in order: `$XDG_CONFIG_HOME/hyprlume/` (or
/// `~/.config/hyprlume/`), then the system-wide default.
fn config_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    let home_config = xdg.or_else(|| {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".config"))
            .filter(|p| p.is_absolute())
    });
    if let Some(dir) = home_config {
        candidates.push(dir.join("hyprlume/hyprlume-comp.kdl"));
    }
    candidates.push(PathBuf::from("/usr/share/hyprlume/hyprlume-comp.kdl"));
    candidates
}

/// Load bindings from the first config candidate that exists; a present
/// but unreadable config yields an empty sheet rather than the fallback.
pub fn load_default_keybindings() -> Vec<KeyBinding> {
    for path in config_candidates() {
        if path.exists() {
            return std::fs::read_to_string(&path)
                .map(|text| parse_keybindings(&text))
                .unwrap_or_default();
        }
    }
    Vec::new()
}

/// Representative bindings for `--demo`, parsed from a fixture in the
/// real config's style so demo exercises the same parser.
pub fn sample_keybindings() -> Vec<KeyBinding> {
    parse_keybindings(
        r#"
binds {
    Mod+T hotkey-overlay-title="Open terminal" { spawn "foot"; }
    Mod+Return hotkey-overlay-title="Open terminal" { spawn "foot"; }
    Mod+Q { close-window; }
    Mod+Shift+E { quit; }
    Mod+H { focus-column-left; }
    Mod+J { focus-workspace-down; }
    Mod+K { focus-workspace-up; }
    Mod+L { focus-column-right; }
    Mod+1 { focus-workspace 1; }
    Mod+Shift+1 { move-column-to-workspace 1; }
}
"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"
// A comment mentioning Mod+X { fake; } must not parse.
title = "binds are configured below";
binds {
    Mod+T hotkey-overlay-title="Open terminal" { spawn "foot"; }
    Mod+Shift+E { quit; }
    Mod+J { focus-workspace-down; }
    Mod+Shift+J { move-workspace-down; }
    Mod+1 { focus-workspace 1; }
    Mod+Return hotkey-overlay-title="Open terminal" { spawn "foot"; }
    Mod+WheelScrollDown { focus-workspace-down; }
    Mod+Q {
        close-window;
    }
    Mod+B
    {
        spawn "backup-browser";
    }
    XF86AudioRaiseVolume { set-volume volume=+10%; }
}
Mod+Z { spawn "outside-the-block"; }
"#;

    #[test]
    fn parses_the_binds_block_in_order_with_descriptions() {
        let bindings = parse_keybindings(FIXTURE);
        let combos: Vec<&str> = bindings.iter().map(|b| b.combo.as_str()).collect();
        assert_eq!(
            combos,
            [
                "Mod+T",
                "Mod+Shift+E",
                "Mod+J",
                "Mod+Shift+J",
                "Mod+1",
                "Mod+Return",
                "Mod+WheelScrollDown",
                "Mod+Q",
                "Mod+B",
                "XF86AudioRaiseVolume",
            ]
        );
        assert_eq!(bindings[0].description, "Open terminal");
        assert_eq!(bindings[0].action, "spawn \"foot\"");
        assert_eq!(bindings[1].description, "Quit");
        assert_eq!(bindings[2].description, "Focus workspace down");
        assert_eq!(bindings[4].description, "Focus workspace 1");
        assert_eq!(bindings[5].description, "Open terminal");
        // Multi-line block and block opening on the next line both parse.
        assert_eq!(bindings[7].description, "Close window");
        assert_eq!(bindings[7].action, "close-window");
        assert_eq!(bindings[8].description, "Run backup-browser");
        assert_eq!(bindings[9].description, "Set volume volume=+10%");
    }

    #[test]
    fn no_binds_block_means_no_bindings() {
        assert!(parse_keybindings("Mod+T { spawn \"foot\"; }").is_empty());
        assert!(parse_keybindings("").is_empty());
        assert!(parse_keybindings("binds { }").is_empty());
    }

    #[test]
    fn key_labels_show_mod_as_super() {
        assert_eq!(key_labels("Mod+Shift+E"), ["Super", "Shift", "E"]);
        assert_eq!(key_labels("Mod+T"), ["Super", "T"]);
        assert_eq!(key_labels("Mod+Return"), ["Super", "Enter"]);
        assert_eq!(key_labels("XF86AudioRaiseVolume"), ["XF86AudioRaiseVolume"]);
        assert_eq!(
            key_labels("Mod+WheelScrollDown"),
            ["Super", "WheelScrollDown"]
        );
    }

    #[test]
    fn describe_action_humanizes_actions_and_spawn() {
        assert_eq!(describe_action("quit;"), "Quit");
        assert_eq!(
            describe_action("focus-workspace-down;"),
            "Focus workspace down"
        );
        assert_eq!(describe_action("focus-workspace 1;"), "Focus workspace 1");
        assert_eq!(describe_action("spawn \"foot\";"), "Run foot");
        assert_eq!(
            describe_action("spawn \"foot -e bash\";"),
            "Run foot -e bash"
        );
        assert_eq!(
            describe_action("move-column-to-workspace 2"),
            "Move column to workspace 2"
        );
        assert_eq!(describe_action(""), "");
    }

    #[test]
    fn search_filters_by_description_action_and_combo() {
        let bindings = parse_keybindings(FIXTURE);
        assert_eq!(search_keybindings(&bindings, "").len(), bindings.len());

        let hits = search_keybindings(&bindings, "work");
        assert!(
            hits.iter()
                .all(|b| b.description.to_ascii_lowercase().contains("work")),
            "{hits:?}"
        );
        assert!(hits.iter().any(|b| b.combo == "Mod+J"));

        let hits = search_keybindings(&bindings, "terminal");
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|b| b.description == "Open terminal"));

        // The displayed label participates: Super matches Mod combos only.
        let hits = search_keybindings(&bindings, "super");
        assert!(hits.iter().all(|b| b.combo.starts_with("Mod")));
        assert!(!hits.iter().any(|b| b.combo.starts_with("XF86")));

        // Raw action text is searchable too.
        let hits = search_keybindings(&bindings, "foot");
        assert_eq!(hits.len(), 2);

        assert!(search_keybindings(&bindings, "zzzznope").is_empty());
    }

    #[test]
    fn sample_keybindings_parse_to_a_usable_sheet() {
        let bindings = sample_keybindings();
        assert!(bindings.len() >= 8);
        assert!(bindings.iter().any(|b| b.description == "Open terminal"));
        assert!(bindings.iter().any(|b| b.description == "Quit"));
    }
}
