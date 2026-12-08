//! Quick notes: the Dashboard scratchpad card. Plain text persisted to
//! `~/.local/share/hyprlume/notes.txt` (the services data dir), saved
//! off the UI thread with a debounce handled by the caller scheduling a
//! save whenever [`NotesState::generation`] changes.
//!
//! Editing is a mode, not a widget: the sheet-host key handler routes
//! printable keys into the note while [`NotesState::editing`] is set, so
//! the pure state transitions here stay unit-testable headless.

use std::path::{Path, PathBuf};

/// Scratchpad text plus whether the Dashboard card is capturing keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotesState {
    pub text: String,
    pub editing: bool,
    /// Bumped on every text mutation; the debounced saver compares it to
    /// skip writes superseded by newer keystrokes.
    pub generation: u64,
}

impl NotesState {
    pub fn new(text: String) -> Self {
        Self {
            text,
            editing: false,
            generation: 0,
        }
    }

    /// Demo contents so `--demo` renders a populated card.
    pub fn sample() -> Self {
        Self::new(
            "Train tickets for Friday\nCall Mara about the terrace\nRead the Hyprlume roadmap"
                .into(),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn set_editing(&mut self, editing: bool) {
        self.editing = editing;
    }

    /// Append typed text (one keystroke or a pasted run).
    pub fn push_str(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        self.generation += 1;
    }

    /// Insert a line break (Enter while editing).
    pub fn insert_newline(&mut self) {
        self.text.push('\n');
        self.generation += 1;
    }

    /// Delete the last character. Returns whether anything changed.
    pub fn backspace(&mut self) -> bool {
        if self.text.pop().is_some() {
            self.generation += 1;
            true
        } else {
            false
        }
    }

    /// Replace the whole text (tests, future import paths).
    #[allow(dead_code)]
    pub fn replace_text(&mut self, text: String) {
        if self.text != text {
            self.text = text;
            self.generation += 1;
        }
    }
}

/// `~/.local/share/hyprlume/notes.txt` (honouring `XDG_DATA_HOME`).
pub fn notes_path() -> PathBuf {
    hyprlume_services::config::data_dir().join("notes.txt")
}

/// Load the scratchpad; a missing or unreadable file reads as empty.
pub fn load_notes(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Persist the scratchpad atomically (same-directory temp file + rename)
/// so a crash mid-save never leaves a half-written note. Blocking: call
/// off the UI thread.
pub fn save_notes(path: &Path, text: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "notes path has no parent directory".to_owned())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("create {}: {error}", parent.display()))?;
    let temporary = parent.join(format!(
        ".notes-{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    let write = (|| -> Result<(), String> {
        std::fs::write(&temporary, text)
            .map_err(|error| format!("write {}: {error}", temporary.display()))?;
        std::fs::rename(&temporary, path)
            .map_err(|error| format!("save {}: {error}", path.display()))
    })();
    if write.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    write
}

/// Lines shown on the card before it collapses to an ellipsis row.
pub const PREVIEW_LINES: usize = 6;

/// `(visible lines, has more)` for the card preview. Owned so the card can
/// hold the lines after the state borrow ends.
pub fn preview_lines(text: &str) -> (Vec<String>, bool) {
    let mut lines = text.lines();
    let visible: Vec<String> = lines
        .by_ref()
        .take(PREVIEW_LINES)
        .map(ToOwned::to_owned)
        .collect();
    (visible, lines.next().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprlume_comp_client::CompState;
    use hyprlume_ui::CalderaTheme;

    #[test]
    fn typing_backspace_and_newline_update_text_and_generation() {
        let mut notes = NotesState::default();
        assert!(notes.is_empty());
        assert!(!notes.backspace());
        assert_eq!(notes.generation, 0);

        notes.push_str("buy");
        notes.push_str(" milk");
        assert_eq!(notes.text, "buy milk");
        assert_eq!(notes.generation, 2);

        assert!(notes.backspace());
        assert_eq!(notes.text, "buy mil");
        notes.insert_newline();
        notes.push_str("eggs");
        assert_eq!(notes.text, "buy mil\neggs");
        assert_eq!(notes.generation, 5);

        notes.push_str("");
        assert_eq!(notes.generation, 5, "empty pushes do not bump generation");

        notes.replace_text("buy mil\neggs".into());
        assert_eq!(notes.generation, 5, "unchanged replace does not bump");
        notes.replace_text("fresh".into());
        assert_eq!(notes.text, "fresh");
        assert_eq!(notes.generation, 6);
    }

    #[test]
    fn closing_sheets_stops_notes_editing() {
        let mut state = crate::state::ShellState::new(
            true,
            CalderaTheme::default(),
            CompState::default(),
            Vec::new(),
        );
        state.open_sheet(crate::overlays::ActiveSheet::Dashboard(
            crate::overlays::DashboardTab::Dashboard,
        ));
        state.notes.set_editing(true);
        state.close_all_sheets();
        assert!(!state.notes.editing);
    }

    #[test]
    fn notes_round_trip_through_disk_and_missing_files_read_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/notes.txt");
        assert_eq!(load_notes(&path), "");

        save_notes(&path, "first line\nsecond").unwrap();
        assert_eq!(load_notes(&path), "first line\nsecond");

        save_notes(&path, "overwritten").unwrap();
        assert_eq!(load_notes(&path), "overwritten");
        // No temp files leak after a successful save.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("nested"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn notes_path_lives_in_the_hyprlume_data_dir() {
        let path = notes_path();
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("notes.txt"));
        assert_eq!(
            path.parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str()),
            Some("hyprlume")
        );
    }

    #[test]
    fn preview_caps_lines_and_reports_overflow() {
        assert_eq!(preview_lines(""), (Vec::<String>::new(), false));
        let (lines, more) = preview_lines("a\nb");
        assert_eq!(lines, ["a", "b"]);
        assert!(!more);

        let text = (0..PREVIEW_LINES + 2)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (lines, more) = preview_lines(&text);
        assert_eq!(lines.len(), PREVIEW_LINES);
        assert!(more);
    }

    #[test]
    fn sample_notes_are_populated_and_sticky_icon_is_real() {
        assert!(!NotesState::sample().is_empty());
        assert!(hyprlume_ui::icons::is_icon(hyprlume_ui::icons::STICKY_NOTE));
    }
}
