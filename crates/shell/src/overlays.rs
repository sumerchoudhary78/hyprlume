//! Phase 3 overlay state models and unified `ActiveSheet` router for `hyprlume-shell`.
//!
//! Covers all desktop service overlays in the Caldera Prism × Liquid Glass system:
//! - Sound & Media (PipeWire devices + MPRIS player)
//! - Connections (Wi-Fi networks + Bluetooth devices + radio toggles)
//! - Notifications (bounded notification centre + DND)
//! - Power & Session (battery, power profiles, confirmed session actions)
//! - Tools & Storage (clipboard history, screenshot/recording capture, removable drives)
//! - App Tray (StatusNotifier items)
//! - Settings (accent, scale, Liquid Glass / reduced effects, high contrast)

#![cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]

use crate::state::LauncherMode;
use hyprlume_services::tray::TrayState;

/// Mutually-exclusive overlay sheet currently open in `hyprlume-sheet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSheet {
    Atlas,
    Launcher(LauncherMode),
    QuickSettings,
    Sound,
    Connections,
    Notifications,
    Power,
    Tools,
    Tray,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkItem {
    pub ssid: String,
    pub signal: u8,
    pub secured: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDeviceItem {
    pub address: String,
    pub name: String,
    pub kind: String,
    pub connected: bool,
    pub battery: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct ConnectionsOverlayState {
    pub wifi_enabled: bool,
    pub bluetooth_enabled: bool,
    pub networks: Vec<WifiNetworkItem>,
    pub bluetooth_devices: Vec<BluetoothDeviceItem>,
}

impl Default for ConnectionsOverlayState {
    fn default() -> Self {
        Self {
            wifi_enabled: true,
            bluetooth_enabled: true,
            networks: Vec::new(),
            bluetooth_devices: Vec::new(),
        }
    }
}

impl ConnectionsOverlayState {
    pub fn sample() -> Self {
        Self {
            wifi_enabled: true,
            bluetooth_enabled: true,
            networks: vec![
                WifiNetworkItem {
                    ssid: "Orbital Uplink 6E".into(),
                    signal: 92,
                    secured: true,
                    connected: true,
                },
                WifiNetworkItem {
                    ssid: "Caldera Studio".into(),
                    signal: 74,
                    secured: true,
                    connected: false,
                },
                WifiNetworkItem {
                    ssid: "Arch Lab Guest".into(),
                    signal: 58,
                    secured: false,
                    connected: false,
                },
            ],
            bluetooth_devices: vec![
                BluetoothDeviceItem {
                    address: "A4:83:E7:20:11:09".into(),
                    name: "AirPods Pro".into(),
                    kind: "Audio".into(),
                    connected: true,
                    battery: Some(88),
                },
                BluetoothDeviceItem {
                    address: "D8:3A:DD:91:44:12".into(),
                    name: "Keychron Q1 Pro".into(),
                    kind: "Keyboard".into(),
                    connected: true,
                    battery: Some(74),
                },
                BluetoothDeviceItem {
                    address: "F0:99:19:02:88:3A".into(),
                    name: "MX Master 3S".into(),
                    kind: "Pointer".into(),
                    connected: false,
                    battery: Some(61),
                },
            ],
        }
    }

    pub fn active_ssid(&self) -> Option<&str> {
        if !self.wifi_enabled {
            return None;
        }
        self.networks
            .iter()
            .find(|n| n.connected)
            .map(|n| n.ssid.as_str())
    }

    pub fn connect_network(&mut self, ssid: &str) {
        self.wifi_enabled = true;
        for net in &mut self.networks {
            net.connected = net.ssid == ssid;
        }
    }

    pub fn toggle_bluetooth_device(&mut self, address: &str) -> Option<bool> {
        self.bluetooth_enabled = true;
        if let Some(dev) = self
            .bluetooth_devices
            .iter_mut()
            .find(|d| d.address == address)
        {
            dev.connected = !dev.connected;
            return Some(dev.connected);
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
    pub time_label: String,
}

#[derive(Debug, Clone, Default)]
pub struct NotificationsOverlayState {
    pub items: Vec<NotificationItem>,
}

impl NotificationsOverlayState {
    pub fn sample() -> Self {
        Self {
            items: vec![
                NotificationItem {
                    id: 1,
                    app: "Cargo".into(),
                    title: "Release build finished".into(),
                    body: "hyprlume-shell 1.0.0 compiled in 3.9s with zero errors.".into(),
                    time_label: "2m ago".into(),
                },
                NotificationItem {
                    id: 2,
                    app: "System".into(),
                    title: "Liquid Glass active".into(),
                    body: "hyprlume-comp dual-Kawase refraction running at 120 Hz.".into(),
                    time_label: "9m ago".into(),
                },
            ],
        }
    }

    pub fn dismiss(&mut self, id: u32) {
        self.items.retain(|n| n.id != id);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerProfileKind {
    PowerSaver,
    Balanced,
    Performance,
}

impl PowerProfileKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::PowerSaver => "Power saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingPowerAction {
    Lock,
    Suspend,
    Reboot,
    PowerOff,
}

impl PendingPowerAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock session",
            Self::Suspend => "Suspend",
            Self::Reboot => "Restart",
            Self::PowerOff => "Shut down",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PowerOverlayState {
    pub battery_percent: u8,
    pub charging: bool,
    pub profile: PowerProfileKind,
    pub pending_confirm: Option<PendingPowerAction>,
}

impl Default for PowerOverlayState {
    fn default() -> Self {
        Self {
            battery_percent: 100,
            charging: true,
            profile: PowerProfileKind::Balanced,
            pending_confirm: None,
        }
    }
}

impl PowerOverlayState {
    pub fn sample() -> Self {
        Self {
            battery_percent: 84,
            charging: false,
            profile: PowerProfileKind::Balanced,
            pending_confirm: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovableDriveItem {
    pub id: String,
    pub label: String,
    pub size_label: String,
    pub mounted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ToolsOverlayState {
    pub clipboard_history: Vec<String>,
    pub drives: Vec<RemovableDriveItem>,
}

impl ToolsOverlayState {
    pub fn sample() -> Self {
        Self {
            clipboard_history: vec![
                "cargo build --release -p hyprlume-shell --features gpui-backend".into(),
                "hyprlume-shell --demo --open quick-settings".into(),
                "systemctl --user status hyprlume-shell.service".into(),
            ],
            drives: vec![
                RemovableDriveItem {
                    id: "nvme-backup".into(),
                    label: "CALDERA_SSD".into(),
                    size_label: "1.0 TB · Mounted".into(),
                    mounted: true,
                },
                RemovableDriveItem {
                    id: "arch-iso".into(),
                    label: "ARCH_202612".into(),
                    size_label: "64 GB · Ready".into(),
                    mounted: false,
                },
            ],
        }
    }

    pub fn toggle_drive_mount(&mut self, id: &str) -> Option<bool> {
        if let Some(drive) = self.drives.iter_mut().find(|d| d.id == id) {
            drive.mounted = !drive.mounted;
            drive.size_label = if drive.mounted {
                drive.size_label.replace("Ready", "Mounted")
            } else {
                drive.size_label.replace("Mounted", "Ready")
            };
            return Some(drive.mounted);
        }
        None
    }
}

/// Aggregated Phase 3 desktop overlay state held inside `ShellState`.
#[derive(Debug, Clone, Default)]
pub struct OverlayStates {
    pub connections: ConnectionsOverlayState,
    pub notifications: NotificationsOverlayState,
    pub power: PowerOverlayState,
    pub tools: ToolsOverlayState,
    pub tray: TrayState,
}

impl OverlayStates {
    pub fn sample() -> Self {
        Self {
            connections: ConnectionsOverlayState::sample(),
            notifications: NotificationsOverlayState::sample(),
            power: PowerOverlayState::sample(),
            tools: ToolsOverlayState::sample(),
            tray: TrayState::sample(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase3_overlay_states_update_cleanly() {
        let mut overlays = OverlayStates::sample();
        assert_eq!(
            overlays.connections.active_ssid(),
            Some("Orbital Uplink 6E")
        );
        overlays.connections.connect_network("Caldera Studio");
        assert_eq!(overlays.connections.active_ssid(), Some("Caldera Studio"));

        assert_eq!(overlays.notifications.items.len(), 2);
        overlays.notifications.dismiss(1);
        assert_eq!(overlays.notifications.items.len(), 1);
        overlays.notifications.clear();
        assert!(overlays.notifications.items.is_empty());

        assert_eq!(overlays.tools.toggle_drive_mount("arch-iso"), Some(true));
        assert_eq!(overlays.tray.active_count(), 3);
    }
}
