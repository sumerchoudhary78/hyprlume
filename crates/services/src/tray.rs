//! System tray (StatusNotifierItem + DBusMenu) state models and D-Bus query helpers for `hyprlume-shell`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub icon_name: Option<String>,
    pub has_menu: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayState {
    pub available: bool,
    pub items: Vec<TrayItem>,
}

impl TrayState {
    pub fn sample() -> Self {
        Self {
            available: true,
            items: vec![
                TrayItem {
                    id: "org.kde.StatusNotifierItem-obs".into(),
                    title: "OBS Studio".into(),
                    status: "Active".into(),
                    icon_name: Some("obs".into()),
                    has_menu: true,
                },
                TrayItem {
                    id: "org.kde.StatusNotifierItem-discord".into(),
                    title: "Discord".into(),
                    status: "Passive".into(),
                    icon_name: Some("discord".into()),
                    has_menu: true,
                },
                TrayItem {
                    id: "org.kde.StatusNotifierItem-tailscale".into(),
                    title: "Tailscale".into(),
                    status: "Active".into(),
                    icon_name: Some("network-vpn".into()),
                    has_menu: true,
                },
            ],
        }
    }

    pub fn active_count(&self) -> usize {
        self.items.len()
    }
}

/// Discover registered StatusNotifierItems from the session D-Bus watcher.
#[cfg(target_os = "linux")]
pub async fn discover_status_notifier_items() -> TrayState {
    let Ok(conn) = zbus::Connection::session().await else {
        return TrayState::default();
    };
    let Ok(proxy) = zbus::Proxy::new(
        &conn,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    )
    .await
    else {
        return TrayState::default();
    };
    let Ok(registered) = proxy
        .get_property::<Vec<String>>("RegisteredStatusNotifierItems")
        .await
    else {
        return TrayState::default();
    };

    let items = registered
        .into_iter()
        .map(|entry| {
            let label = entry
                .split('/')
                .next()
                .unwrap_or(&entry)
                .rsplit('.')
                .next()
                .unwrap_or(&entry)
                .to_owned();
            TrayItem {
                id: entry,
                title: label,
                status: "Active".into(),
                icon_name: None,
                has_menu: true,
            }
        })
        .collect();

    TrayState {
        available: true,
        items,
    }
}

/// StatusNotifierItem discovery needs a Linux session D-Bus; elsewhere the tray is empty.
#[cfg(not(target_os = "linux"))]
pub async fn discover_status_notifier_items() -> TrayState {
    TrayState::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_tray_state_exposes_three_items() {
        let tray = TrayState::sample();
        assert!(tray.available);
        assert_eq!(tray.active_count(), 3);
        assert_eq!(tray.items[0].title, "OBS Studio");
    }
}
