mod desktop;
pub use desktop::{AppColor, DesktopPreferences, QtStyle};
mod input;
mod preferences;
pub use input::Input;
pub use preferences::{
    parse_hhmm, validate_quick_keys, Accent, Appearance, Bar, BarModule, Calendar, CcTile,
    ClipboardRetention, ControlCenter, FocusWindow, Idle, NightLight, Notifications, Preferences,
    Services, Shortcuts, Weather,
};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
// Unknown top-level sections are ignored on purpose: configs written for older
// releases (e.g. a leftover `[voice]`) must not discard the valid settings.
// Nested preference structs keep their own strict parsing.
#[serde(default)]
pub struct Config {
    /// Optional shortcut app aliases mapping to literal argv, never a shell string.
    pub apps: BTreeMap<String, Vec<String>>,
    pub preferences: Preferences,
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"))
        .join("hyprlume")
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

pub fn config_path() -> PathBuf {
    config_dir().join("hyprlume/config.toml")
}

pub fn socket_path() -> Result<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .context("XDG_RUNTIME_DIR is required; run inside your user session")?;
    Ok(PathBuf::from(runtime).join("hyprlume/shell.sock"))
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

impl Config {
    pub fn load(path: Option<PathBuf>) -> Result<Self> {
        let path = path.unwrap_or_else(config_path);
        if !path.exists() {
            return Ok(Self::default());
        }
        let config: Self = toml::from_str(
            &std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?,
        )?;
        config.validate()?;
        Ok(config)
    }

    /// Persist to `~/.config/hyprlume/config.toml` atomically with private permissions.
    pub fn save(&self) -> Result<()> {
        self.save_to(&config_path())
    }

    /// Persist to an explicit path (used by tests and the settings service).
    ///
    /// The TOML is validated first, written to a same-directory temporary file
    /// with mode 0600, flushed, and renamed over the destination so a crash can
    /// never leave a half-written config behind.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let parent = path
            .parent()
            .context("Config path has no parent directory")?;
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        let contents = toml::to_string_pretty(self).context("serialize config")?;
        let temporary = temporary_path(parent);
        let result = (|| {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temporary)
                .with_context(|| format!("create {}", temporary.display()))?;
            file.write_all(contents.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temporary, path)
                .with_context(|| format!("replace {}", path.display()))?;
            Ok::<_, anyhow::Error>(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }

    pub fn validate(&self) -> Result<()> {
        self.preferences.validate()?;
        for (name, argv) in &self.apps {
            if name.is_empty()
                || name.len() > 64
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ' ')
            {
                bail!("app names must contain only ASCII letters, digits, spaces or dashes");
            }
            if argv.is_empty() || argv[0].is_empty() || argv.iter().any(|s| s.contains('\0')) {
                bail!("app {name} needs nonempty argv");
            }
            if name != &name.to_ascii_lowercase() {
                bail!("app name {name} must be lowercase");
            }
        }
        Ok(())
    }
}

/// Unique same-directory temporary path so the final rename stays atomic.
fn temporary_path(parent: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(
        ".hyprlume-config-{}-{stamp}-{sequence}.tmp",
        std::process::id()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn sample_config() -> Config {
        let mut config = Config::default();
        config.preferences.appearance.accent = Accent::Violet;
        config.preferences.appearance.reduced_effects = true;
        config.preferences.appearance.high_contrast = true;
        config.preferences.appearance.scale = 1.1;
        config
            .apps
            .insert("terminal".into(), vec!["foot".into(), "-e".into()]);
        config
    }

    #[test]
    fn save_roundtrips_pretty_toml_atomically_with_private_permissions() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested/hyprlume/config.toml");
        let config = sample_config();
        config.save_to(&path).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("accent = \"violet\""), "{text}");
        assert!(text.contains("[preferences.appearance]"), "{text}");
        assert_eq!(Config::load(Some(path.clone())).unwrap(), config);
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(directory
            .path()
            .join("nested/hyprlume")
            .read_dir()
            .unwrap()
            .all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")));
    }

    #[test]
    fn save_replaces_existing_file_and_rejects_invalid_values() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        std::fs::write(&path, "# previous\n").unwrap();
        let config = sample_config();
        config.save_to(&path).unwrap();
        assert_eq!(Config::load(Some(path.clone())).unwrap(), config);

        let before = std::fs::read(&path).unwrap();
        let mut invalid = config;
        invalid.preferences.appearance.scale = 9.0;
        assert!(invalid.save_to(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(directory.path().read_dir().unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp")));
    }
}
