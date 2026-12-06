//! Versioned, validated and atomic configuration editing.
mod shortcuts;
pub(crate) mod storage;
use crate::config::{Config, Preferences};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Values {
    pub preferences: Preferences,
}
impl From<&Config> for Values {
    fn from(config: &Config) -> Self {
        Self {
            preferences: config.preferences.clone(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub values: Values,
    pub revision: u64,
    pub restart_required: bool,
    pub path: String,
    pub message: String,
    pub hyprlang: String,
    pub lua: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Save { revision: u64, values: Box<Values> },
    Reload,
}
struct Store {
    config: Config,
    source: Option<Vec<u8>>,
    revision: u64,
}
pub struct Controller {
    store: Mutex<Store>,
    state: watch::Sender<State>,
    active: Config,
    path: PathBuf,
    demo: bool,
}
impl Controller {
    pub fn new(config: &Config, path: PathBuf, demo: bool) -> Arc<Self> {
        let source = std::fs::read(&path).ok();
        let saved = source
            .as_ref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .and_then(|text| toml::from_str::<Config>(text).ok())
            .filter(|config| config.validate().is_ok())
            .unwrap_or_else(|| config.clone());
        let values = Values::from(&saved);
        let (state, _) = watch::channel(State {
            revision: 1,
            restart_required: restart_required(config, &saved),
            path: path.to_string_lossy().into_owned(),
            hyprlang: shortcuts::hyprlang(&values.preferences.shortcuts),
            lua: shortcuts::lua(&values.preferences.shortcuts),
            values,
            message: "Appearance and idle policy apply now. Service startup defaults apply on next session start.".into(),
        });
        Arc::new(Self {
            store: Mutex::new(Store {
                config: saved,
                source,
                revision: 1,
            }),
            state,
            active: config.clone(),
            path,
            demo,
        })
    }
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }
    pub fn subscribe(&self) -> watch::Receiver<State> {
        self.state.subscribe()
    }
    pub async fn handle(self: &Arc<Self>, request: Request) -> Result<State> {
        let controller = self.clone();
        tokio::task::spawn_blocking(move || controller.edit(request))
            .await
            .context("Settings worker stopped")?
    }
    pub async fn write_desktop_profile(
        self: &Arc<Self>,
        revision: u64,
        contents: String,
    ) -> Result<PathBuf> {
        let path = crate::config::config_dir().join("environment.d/80-hyprlume-desktop.conf");
        self.write_profile(
            revision,
            path,
            crate::config::DesktopPreferences::ENV_HEADER,
            contents,
        )
        .await
    }

    async fn write_profile(
        self: &Arc<Self>,
        revision: u64,
        path: PathBuf,
        header: &'static str,
        contents: String,
    ) -> Result<PathBuf> {
        ensure!(path.is_absolute(), "The profile path must be absolute");
        let controller = self.clone();
        tokio::task::spawn_blocking(move || {
            let store = controller.store.lock().unwrap();
            ensure!(
                store.revision == revision,
                "Settings changed. Reload before writing the profile."
            );
            ensure!(
                !controller.demo,
                "Demo mode cannot write configuration profiles"
            );
            let existing = storage::read(&path)?;
            ensure!(
                existing
                    .as_deref()
                    .is_none_or(|bytes| bytes.starts_with(header.as_bytes())),
                "An unmanaged file already exists at the profile path"
            );
            storage::save(&path, existing.as_deref(), contents.as_bytes())?;
            Ok(path)
        })
        .await
        .context("Configuration profile writer stopped")?
    }

    fn edit(&self, request: Request) -> Result<State> {
        let mut store = self.store.lock().unwrap();
        let reload = matches!(&request, Request::Reload);
        match request {
            Request::Save { revision, values } => {
                ensure!(
                    revision == store.revision,
                    "Settings changed in another view; reload before saving"
                );
                let config = Config {
                    apps: store.config.apps.clone(),
                    preferences: values.preferences,
                };
                config.validate()?;
                if config.preferences.desktop.wallpaper
                    != store.config.preferences.desktop.wallpaper
                {
                    config.preferences.desktop.validate_wallpaper()?;
                }
                let contents = toml::to_string_pretty(&config)?;
                ensure!(contents.len() <= 256 * 1024, "Configuration is too large");
                if !self.demo {
                    storage::save(&self.path, store.source.as_deref(), contents.as_bytes())?;
                }
                store.config = config;
                store.source = Some(contents.into_bytes());
            }
            Request::Reload => {
                if !self.demo {
                    let contents = storage::read(&self.path)?;
                    let config = match &contents {
                        Some(bytes) => toml::from_str(std::str::from_utf8(bytes)?)?,
                        None => Config::default(),
                    };
                    config.validate()?;
                    store.config = config;
                    store.source = contents;
                }
            }
        }
        store.revision += 1;
        let values = Values::from(&store.config);
        let message = if self.demo {
            "Demo settings · no file was changed"
        } else if reload {
            "Configuration reloaded. Appearance is live; startup defaults apply on restart."
        } else {
            "Settings saved. Appearance is live; startup defaults apply on restart."
        };
        let state = State {
            values: values.clone(),
            revision: store.revision,
            restart_required: restart_required(&self.active, &store.config),
            path: self.path.to_string_lossy().into_owned(),
            message: message.into(),
            hyprlang: shortcuts::hyprlang(&values.preferences.shortcuts),
            lua: shortcuts::lua(&values.preferences.shortcuts),
        };
        self.state.send_replace(state.clone());
        Ok(state)
    }
}
fn restart_required(active: &Config, saved: &Config) -> bool {
    active.preferences.services != saved.preferences.services || active.apps != saved.apps
}
#[cfg(test)]
mod tests;
