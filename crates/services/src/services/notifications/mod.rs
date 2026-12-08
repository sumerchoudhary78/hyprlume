//! Session notification service and private UI topic, independent of AI plans.
#[cfg(all(test, target_os = "linux"))]
mod bus_tests;
mod markup;
#[cfg(target_os = "linux")]
mod native;
mod store;
#[cfg(test)]
mod tests;
mod types;
pub use types::{Action, ImageData, Notice, Request, State, TextSegment};

use anyhow::Result;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use store::Store;
use tokio::sync::{watch, Notify};
use types::Signal;

pub struct Controller {
    store: Mutex<Store>,
    state: watch::Sender<State>,
    changed: Notify,
    demo: bool,
    #[cfg(target_os = "linux")]
    bus: Mutex<Option<zbus::Connection>>,
}

impl Controller {
    pub fn new(demo: bool) -> Arc<Self> {
        let (state, _) = watch::channel(State::default());
        Arc::new(Self {
            store: Mutex::new(Store::default()),
            state,
            changed: Notify::new(),
            demo,
            #[cfg(target_os = "linux")]
            bus: Mutex::new(None),
        })
    }

    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }
    pub fn subscribe(&self) -> watch::Receiver<State> {
        self.state.subscribe()
    }

    fn change<T>(&self, update: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        let mut store = self.store.lock().unwrap();
        let result = update(&mut store)?;
        self.state.send_replace(store.snapshot());
        self.changed.notify_one();
        Ok(result)
    }

    pub(crate) fn close(&self) {
        let _ = self.change(|store| store.request(Request::Close));
    }

    /// Install the user's scheduled-Focus config (from
    /// `[preferences.notifications]`); `tz_offset_secs` is the shell's
    /// local UTC offset sampled at startup.
    pub fn set_focus_schedule(&self, focus: crate::config::Notifications, tz_offset_secs: i64) {
        let _ = self.change(|store| {
            store.configure_focus(focus, tz_offset_secs);
            Ok(())
        });
    }

    pub async fn handle(&self, request: Request) -> Result<Value> {
        if matches!(request, Request::Invoke { .. }) {
            anyhow::ensure!(
                self.state().available,
                "Notification service is unavailable"
            );
        }
        let signals = self.change(|store| store.request(request))?;
        self.emit(signals).await?;
        Ok(json!(self.state()))
    }

    async fn emit(&self, signals: Vec<Signal>) -> Result<()> {
        for signal in &signals {
            if let Signal::Sound(sound) = signal {
                play_notification_sound(sound);
            }
        }
        #[cfg(target_os = "linux")]
        if !signals.is_empty() {
            let connection = self.bus.lock().unwrap().clone();
            if let Some(connection) = connection {
                tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    native::emit(&connection, signals),
                )
                .await??;
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = signals;
        Ok(())
    }

    fn unavailable(&self, message: &str) {
        let _ = self.change(|store| {
            store.offline(message);
            Ok(())
        });
    }

    pub async fn run(self: Arc<Self>) {
        if self.demo {
            self.unavailable("Notification delivery is disabled in demo mode");
            return;
        }
        #[cfg(not(target_os = "linux"))]
        self.unavailable("Desktop notifications require a Linux session bus");
        #[cfg(target_os = "linux")]
        {
            let mut attempt = 0u32;
            loop {
                match native::run(self.clone()).await {
                    Ok(()) => {
                        tracing::debug!("notification service stream ended");
                        attempt = 0;
                    }
                    Err(error) => {
                        tracing::debug!(%error, "notification service unavailable");
                        self.unavailable("Could not connect to the session notification service");
                    }
                }
                tokio::time::sleep(crate::services::retry_delay(attempt)).await;
                attempt = attempt.saturating_add(1);
            }
        }
    }

    #[cfg(target_os = "linux")]
    async fn expire_loop(&self) {
        loop {
            let deadline = self.store.lock().unwrap().deadline();
            let timer = async {
                if let Some(deadline) = deadline {
                    tokio::time::sleep_until(deadline.into()).await;
                } else {
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                _ = self.changed.notified() => {},
                _ = timer => {
                    if let Ok(signals) = self.change(|store| Ok(store.expire(std::time::Instant::now()))) {
                        let _ = self.emit(signals).await;
                    }
                }
            }
        }
    }
}

/// Player commands for one configured sound, in preference order. A
/// path-like value (contains `/` or an audio extension) is a file for
/// `pw-play` (falling back to `canberra-gtk-play -f`); anything else is
/// a libcanberra sound-event name.
pub(super) fn sound_commands(sound: &str) -> Vec<(String, Vec<String>)> {
    let sound = sound.trim();
    let is_file = sound.contains('/')
        || [".ogg", ".oga", ".wav", ".mp3", ".flac"]
            .iter()
            .any(|ext| sound.to_ascii_lowercase().ends_with(ext));
    if is_file {
        vec![
            ("pw-play".into(), vec![sound.to_owned()]),
            (
                "canberra-gtk-play".into(),
                vec!["-f".into(), sound.to_owned()],
            ),
        ]
    } else {
        vec![(
            "canberra-gtk-play".into(),
            vec!["-i".into(), sound.to_owned()],
        )]
    }
}

/// Play `sound` with the first installed player; missing players are
/// silently ignored (sounds are optional and off by default).
fn play_notification_sound(sound: &str) {
    for (program, args) in sound_commands(sound) {
        let mut command = std::process::Command::new(&program);
        command.args(&args);
        if crate::process::spawn_reaped(&mut command).is_ok() {
            return;
        }
    }
}
