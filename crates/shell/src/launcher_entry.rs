//! Unity LauncherEntry listener (#3): apps that speak
//! `com.canonical.Unity.LauncherEntry` report a badge count and a progress
//! value by emitting `PropertiesChanged` on their own bus name at
//! `/com/canonical/unity/launcherentry/<desktop-id-with-underscores>`.
//!
//! A single session-bus match rule feeds a small map keyed by normalised
//! app identity; the shell folds the values into the bar's workspace icons
//! (`BarWorkspaceApp::unread` / `::progress`). When no session bus exists
//! (unsupported platform, no D-Bus daemon) the worker exits quietly and
//! badges simply never appear — notification badges still work.

#![allow(dead_code)]

use std::collections::HashMap;

/// Interface name apps emit launcher-entry changes on.
pub const UNITY_INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
/// Object-path namespace every launcher entry lives under.
pub const UNITY_PATH: &str = "/com/canonical/unity/launcherentry";

/// One app's launcher-entry state, as drawn on its bar icon.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LauncherEntryState {
    /// Progress in `0.0..=1.0` while the app reports it visible.
    pub progress: Option<f32>,
    /// Badge count while the app reports it visible (never negative).
    pub count: i64,
}

impl LauncherEntryState {
    /// Fold one `PropertiesChanged` delta into the state. `None` fields
    /// leave the corresponding value unchanged; hiding a value clears it.
    pub fn apply(
        &mut self,
        progress: Option<f64>,
        progress_visible: Option<bool>,
        count: Option<i64>,
        count_visible: Option<bool>,
    ) {
        // Hiding wins over a value arriving in the same delta; a bare value
        // (no visibility flag) is shown, matching how apps normally send
        // `progress` together with `progress-visible`.
        if progress_visible == Some(false) {
            self.progress = None;
        } else if let Some(value) = progress {
            self.progress = Some(value.clamp(0.0, 1.0) as f32);
        }
        if count_visible == Some(false) {
            self.count = 0;
        } else if let Some(value) = count {
            self.count = value.max(0);
        }
    }
}

/// Normalised lookup keys for an app id, most specific first: the full id
/// (alphanumerics only, lowercased), then its final reverse-DNS segment.
pub fn entry_lookup_keys(app_id: &str) -> Vec<String> {
    let clean = app_id.trim_end_matches(".desktop");
    let normalize = |value: &str| {
        value
            .chars()
            .map(|c| c.to_ascii_lowercase())
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
    };
    let mut keys = vec![normalize(clean)];
    if let Some(last) = clean.rsplit('.').next() {
        keys.push(normalize(last));
    }
    keys.dedup();
    keys
}

/// App identity from a launcher-entry object path:
/// `/com/canonical/unity/launcherentry/org_mozilla_firefox` -> the desktop
/// id with underscores turned back into dots. Paths outside the namespace
/// (or with no app segment) yield `None`.
pub fn app_id_from_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix(UNITY_PATH)?.trim_start_matches('/');
    if rest.is_empty() {
        return None;
    }
    let segment = rest.split('/').next()?;
    if segment.is_empty() {
        return None;
    }
    Some(segment.replace('_', "."))
}

/// Session-bus worker: emits `(lookup-key, merged-state)` for every
/// launcher-entry change until the receiver drops or the bus goes away.
pub async fn run(tx: tokio::sync::mpsc::UnboundedSender<(String, LauncherEntryState)>) {
    use zbus::message::Type;
    use zbus::zvariant::OwnedValue;
    use zbus::{Connection, MatchRule, MessageStream};

    let connection = match Connection::session().await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::debug!(%error, "launcher-entry listener disabled (no session bus)");
            return;
        }
    };
    let rule_result = (|| {
        Ok::<_, zbus::Error>(
            MatchRule::builder()
                .msg_type(Type::Signal)
                .interface("org.freedesktop.DBus.Properties")?
                .member("PropertiesChanged")?
                .path_namespace(UNITY_PATH)?
                .build(),
        )
    })();
    let rule = match rule_result {
        Ok(rule) => rule,
        Err(error) => {
            tracing::warn!(%error, "launcher-entry match rule rejected");
            return;
        }
    };
    let mut stream = match MessageStream::for_match_rule(rule, &connection, Some(32)).await {
        Ok(stream) => stream,
        Err(error) => {
            tracing::warn!(%error, "launcher-entry subscription failed");
            return;
        }
    };

    use futures_util::StreamExt;
    let mut entries: HashMap<String, LauncherEntryState> = HashMap::new();
    while let Some(message) = stream.next().await {
        let Ok(message) = message else { break };
        let header = message.header();
        let Some(path) = header.path() else {
            continue;
        };
        let Some(app_id) = app_id_from_path(path.as_str()) else {
            continue;
        };
        let Ok((interface, changed, _invalidated)) =
            message
                .body()
                .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
        else {
            continue;
        };
        if interface != UNITY_INTERFACE {
            continue;
        }
        let get_f64 = |key: &str| {
            changed
                .get(key)
                .and_then(|value| f64::try_from(value.clone()).ok())
        };
        let get_bool = |key: &str| {
            changed
                .get(key)
                .and_then(|value| bool::try_from(value.clone()).ok())
        };
        let get_i64 = |key: &str| {
            changed
                .get(key)
                .and_then(|value| i64::try_from(value.clone()).ok())
        };
        let key = entry_lookup_keys(&app_id)
            .into_iter()
            .next()
            .unwrap_or_else(|| app_id.to_ascii_lowercase());
        let entry = entries.entry(key.clone()).or_default();
        entry.apply(
            get_f64("progress"),
            get_bool("progress-visible"),
            get_i64("count"),
            get_bool("count-visible"),
        );
        if tx.send((key, *entry)).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_segments_become_desktop_ids() {
        assert_eq!(
            app_id_from_path("/com/canonical/unity/launcherentry/org_mozilla_firefox").as_deref(),
            Some("org.mozilla.firefox")
        );
        assert_eq!(
            app_id_from_path("/com/canonical/unity/launcherentry/firefox").as_deref(),
            Some("firefox")
        );
        assert_eq!(app_id_from_path("/com/canonical/unity/launcherentry"), None);
        assert_eq!(
            app_id_from_path("/com/canonical/unity/launcherentry/"),
            None
        );
        assert_eq!(app_id_from_path("/org/freedesktop/Notifications"), None);
    }

    #[test]
    fn lookup_keys_run_specific_to_general() {
        assert_eq!(
            entry_lookup_keys("org.mozilla.firefox.desktop"),
            ["orgmozillafirefox", "firefox"]
        );
        assert_eq!(entry_lookup_keys("foot"), ["foot"]);
    }

    #[test]
    fn deltas_merge_clamp_and_hide() {
        let mut entry = LauncherEntryState::default();
        entry.apply(Some(0.42), Some(true), Some(3), Some(true));
        assert_eq!(entry.progress, Some(0.42));
        assert_eq!(entry.count, 3);
        // Out-of-range values clamp; negative counts floor at zero.
        entry.apply(Some(7.5), None, Some(-2), None);
        assert_eq!(entry.progress, Some(1.0));
        assert_eq!(entry.count, 0);
        // Hiding clears the drawn value even in the same delta as a value.
        entry.apply(Some(0.1), Some(false), Some(9), Some(false));
        assert_eq!(entry.progress, None);
        assert_eq!(entry.count, 0);
    }
}
