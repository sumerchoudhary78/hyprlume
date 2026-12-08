//! Launch history for the launcher: how often and how recently each app was
//! opened, so the apps you use float to the top like they do in Spotlight.
//! Stored as JSON in `$XDG_STATE_HOME/hyprlume/launch-history.json`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Most apps remembered; the least recently used are dropped beyond this.
// Launches are recorded only by the GPUI frontend; headless builds just read.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
const MAX_ENTRIES: usize = 200;
/// Age at which a launch counts half as much as one made just now.
const HALF_LIFE_SECS: f64 = 7.0 * 24.0 * 3600.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Usage {
    count: u32,
    /// Unix seconds of the last launch.
    last: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LaunchHistory {
    apps: HashMap<String, Usage>,
}

/// `$XDG_STATE_HOME/hyprlume/<name>` (or `~/.local/state/...`).
pub(crate) fn state_file(name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("hyprlume").join(name))
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl LaunchHistory {
    // Launches are recorded only by the GPUI frontend; headless builds just read.
    #[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
    pub fn record(&mut self, id: &str, now: u64) {
        let usage = self.apps.entry(id.to_owned()).or_default();
        usage.count = usage.count.saturating_add(1);
        usage.last = now;

        if self.apps.len() > MAX_ENTRIES {
            if let Some(oldest) = self
                .apps
                .iter()
                .min_by_key(|(_, u)| u.last)
                .map(|(id, _)| id.clone())
            {
                self.apps.remove(&oldest);
            }
        }
    }

    /// Frecency: launch count, decayed by the time since the last launch.
    /// Zero for apps never launched.
    pub fn score(&self, id: &str, now: u64) -> f64 {
        let Some(usage) = self.apps.get(id) else {
            return 0.0;
        };
        let age = now.saturating_sub(usage.last) as f64;
        f64::from(usage.count) * 0.5_f64.powf(age / HALF_LIFE_SECS)
    }

    fn path() -> Option<PathBuf> {
        state_file("launch-history.json")
    }

    /// Load the saved history; a missing or unreadable file means no history.
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Write atomically (temp file + rename) so a crash never leaves half a file.
    // Launches are recorded only by the GPUI frontend; headless builds just read.
    #[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::path() else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    #[test]
    fn frequent_and_recent_apps_score_higher() {
        let mut h = LaunchHistory::default();
        let now = 100 * DAY;
        h.record("old-favourite", now - 60 * DAY);
        for _ in 0..4 {
            h.record("old-favourite", now - 60 * DAY);
        }
        h.record("daily", now - DAY);
        h.record("daily", now - DAY);

        assert_eq!(h.score("never", now), 0.0);
        assert!(h.score("daily", now) > h.score("old-favourite", now));

        h.record("daily", now);
        assert!(h.score("daily", now) > 2.5);
    }

    #[test]
    fn caps_entries_by_dropping_the_least_recent() {
        let mut h = LaunchHistory::default();
        for i in 0..=MAX_ENTRIES as u64 {
            h.record(&format!("app{i}"), i + 1);
        }
        assert_eq!(h.apps.len(), MAX_ENTRIES);
        assert!(!h.apps.contains_key("app0"));
        assert!(h.apps.contains_key(&format!("app{MAX_ENTRIES}")));
    }

    #[test]
    fn round_trips_through_json() {
        let mut h = LaunchHistory::default();
        h.record("firefox", 42);
        let json = serde_json::to_vec(&h).unwrap();
        let back: LaunchHistory = serde_json::from_slice(&json).unwrap();
        assert_eq!(back, h);
    }
}
