mod desktop;
pub use desktop::{AppColor, DesktopPreferences, QtStyle};
mod input;
mod preferences;
pub use input::Input;
pub use preferences::{Accent, Appearance, Idle, Preferences, Services, Shortcuts};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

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

pub(crate) fn config_dir() -> PathBuf {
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
