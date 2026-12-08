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

/// Segment selected inside the Top-Center Morphing Dashboard Drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DashboardTab {
    #[default]
    Dashboard,
    Media,
    Performance,
    System,
    Weather,
}

impl DashboardTab {
    /// Every segment, in the order the segmented glass tab bar renders them.
    pub const ALL: [Self; 5] = [
        Self::Dashboard,
        Self::Media,
        Self::Performance,
        Self::System,
        Self::Weather,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Media => "Media",
            Self::Performance => "Performance",
            Self::System => "System",
            Self::Weather => "Weather",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Dashboard => 0,
            Self::Media => 1,
            Self::Performance => 2,
            Self::System => 3,
            Self::Weather => 4,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Media,
            2 => Self::Performance,
            3 => Self::System,
            4 => Self::Weather,
            _ => Self::Dashboard,
        }
    }
}

/// Mutually-exclusive overlay sheet currently open in `hyprlume-sheet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSheet {
    Atlas,
    Launcher(LauncherMode),
    QuickSettings,
    /// Top-Center Morphing Liquid Glass Dashboard Drawer on one segment.
    Dashboard(DashboardTab),
    Sound,
    Connections,
    Notifications,
    Power,
    Tools,
    Tray,
    Settings,
    /// Wallpaper picker: thumbnail grid over the configured folders.
    Wallpaper,
    /// First-login setup, shown once when no config file existed at startup.
    Setup,
    /// Focused-window actions menu, anchored under the bar's app-name pill.
    WindowMenu,
}

/// One row of the focused-window menu in the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMenuChoice {
    Fullscreen,
    ToggleFloating,
    MaximizeColumn,
    MoveToWorkspace(u8),
    CenterColumn,
    CloseWindow,
    AllWindows,
}

impl WindowMenuChoice {
    /// Row label; the float/tile row reflects the window's current state.
    pub fn label(self, is_floating: bool) -> &'static str {
        match self {
            Self::Fullscreen => "Fullscreen",
            Self::ToggleFloating if is_floating => "Tile",
            Self::ToggleFloating => "Float",
            Self::MaximizeColumn => "Maximize column",
            Self::MoveToWorkspace(_) => "Move to workspace",
            Self::CenterColumn => "Center column",
            Self::CloseWindow => "Close window",
            Self::AllWindows => "All windows…",
        }
    }

    /// The niri IPC action for this choice, acting on the focused window.
    ///
    /// `AllWindows` is shell-local (it opens the Windows launcher instead).
    pub fn comp_action(self) -> Option<hyprlume_comp_client::CompAction> {
        use hyprlume_comp_client::{CompAction, WorkspaceReference};
        Some(match self {
            Self::Fullscreen => CompAction::FullscreenWindow { id: None },
            Self::ToggleFloating => CompAction::ToggleWindowFloating { id: None },
            Self::MaximizeColumn => CompAction::MaximizeColumn {},
            Self::CenterColumn => CompAction::CenterColumn {},
            Self::MoveToWorkspace(idx) => CompAction::MoveWindowToWorkspace {
                window_id: None,
                reference: WorkspaceReference::Index(idx),
                focus: true,
            },
            Self::CloseWindow => CompAction::CloseWindow { id: None },
            Self::AllWindows => return None,
        })
    }
}

/// Workspace chips for the window menu: one per index `1..=max(existing)`,
/// plus a trailing "New" chip at `max + 1` that creates the next workspace.
///
/// Returns `(idx, is_new)` pairs in ascending order. With no existing
/// workspaces the single chip is `(1, true)`.
pub fn workspace_chips(existing_idxs: &[u8]) -> Vec<(u8, bool)> {
    let max = existing_idxs.iter().copied().max().unwrap_or(0);
    (1..=max.saturating_add(1))
        .map(|idx| (idx, idx > max))
        .collect()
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpnConnectionItem {
    pub name: String,
    /// NetworkManager connection type (`wireguard`, `openvpn`, `vpn`, …).
    pub kind: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct ConnectionsOverlayState {
    pub wifi_enabled: bool,
    pub bluetooth_enabled: bool,
    pub networks: Vec<WifiNetworkItem>,
    pub bluetooth_devices: Vec<BluetoothDeviceItem>,
    /// NetworkManager VPN connections (`nmcli connection show`).
    pub vpn_connections: Vec<VpnConnectionItem>,
}

impl Default for ConnectionsOverlayState {
    fn default() -> Self {
        Self {
            wifi_enabled: true,
            bluetooth_enabled: true,
            networks: Vec::new(),
            bluetooth_devices: Vec::new(),
            vpn_connections: Vec::new(),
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
            vpn_connections: vec![
                VpnConnectionItem {
                    name: "Caldera VPN".into(),
                    kind: "wireguard".into(),
                    active: true,
                },
                VpnConnectionItem {
                    name: "Office".into(),
                    kind: "openvpn".into(),
                    active: false,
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

    /// Replace the scan results and, when known, the radio switch state.
    ///
    /// Always assigns the fresh list so stale networks vanish when the radio is
    /// off or the scan returns nothing. Returns the active SSID, if any.
    pub fn apply_scan(
        &mut self,
        networks: Vec<WifiNetworkItem>,
        wifi_enabled: Option<bool>,
    ) -> Option<String> {
        self.networks = networks;
        if let Some(enabled) = wifi_enabled {
            self.wifi_enabled = enabled;
        }
        self.active_ssid().map(str::to_owned)
    }

    pub fn connect_network(&mut self, ssid: &str) {
        self.wifi_enabled = true;
        for net in &mut self.networks {
            net.connected = net.ssid == ssid;
        }
    }

    /// Right-hand status for one Bluetooth row in Connections: battery stays
    /// visible for paired (disconnected) devices too, not only while connected.
    pub fn bluetooth_status_label(&self, device: &BluetoothDeviceItem) -> String {
        if device.connected && self.bluetooth_enabled {
            match device.battery {
                Some(battery) => format!("Connected · {battery}%"),
                None => "Connected".into(),
            }
        } else {
            match device.battery {
                Some(battery) => format!("{battery}% · Paired"),
                None => "Paired".into(),
            }
        }
    }

    /// Control Center Bluetooth summary: radio state, else the connected
    /// device with its battery when known (`AirPods Pro · 88%`).
    pub fn connected_bluetooth_summary(&self) -> String {
        if !self.bluetooth_enabled {
            return "Off".into();
        }
        match self.bluetooth_devices.iter().find(|d| d.connected) {
            Some(device) => match device.battery {
                Some(battery) => format!("{} · {battery}%", device.name),
                None => device.name.clone(),
            },
            None => "On".into(),
        }
    }

    /// Replace the VPN list from a fresh `nmcli` scan (authoritative, like Wi-Fi).
    pub fn apply_vpn_connections(&mut self, vpn_connections: Vec<VpnConnectionItem>) {
        self.vpn_connections = vpn_connections;
    }

    pub fn active_vpn_name(&self) -> Option<&str> {
        self.vpn_connections
            .iter()
            .find(|vpn| vpn.active)
            .map(|vpn| vpn.name.as_str())
    }

    /// Flip one VPN connection optimistically; returns its new active state.
    pub fn toggle_vpn(&mut self, name: &str) -> Option<bool> {
        let vpn = self.vpn_connections.iter_mut().find(|v| v.name == name)?;
        vpn.active = !vpn.active;
        Some(vpn.active)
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
    /// Daemon revision, required to dismiss the exact notice shown.
    pub revision: u64,
    pub app: String,
    pub title: String,
    /// Plain body text (markup stripped); `segments` carries the styling.
    pub body: String,
    pub time_label: String,
    /// Parsed body markup (`body-markup`); empty means render `body` plain.
    pub segments: Vec<hyprlume_services::services::notifications::TextSegment>,
    /// Absolute `image-path` hint path, when the sender provided one.
    pub image_path: Option<String>,
    /// Bounded RGBA pixels from the `image-data` hint, when provided.
    pub image: Option<hyprlume_services::services::notifications::ImageData>,
    /// Sender's `app_icon` (themed name or absolute path), when provided.
    pub app_icon: Option<String>,
}

/// All notifications from one app, newest first (the order the daemon
/// stores them in). A group with more than one item renders collapsed to
/// its newest entry with a count until the user expands it (#31).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationGroup {
    pub app: String,
    pub items: Vec<NotificationItem>,
}

impl NotificationGroup {
    /// Whether this group stacks more than one notification.
    pub fn is_stacked(&self) -> bool {
        self.items.len() > 1
    }

    /// The newest notification: the one a collapsed group shows.
    pub fn newest(&self) -> Option<&NotificationItem> {
        self.items.first()
    }
}

#[derive(Debug, Clone, Default)]
pub struct NotificationsOverlayState {
    pub items: Vec<NotificationItem>,
    /// App names whose notification stack is currently expanded.
    pub expanded: std::collections::HashSet<String>,
}

impl NotificationsOverlayState {
    pub fn sample() -> Self {
        Self {
            items: vec![
                NotificationItem {
                    id: 1,
                    revision: 0,
                    app: "Cargo".into(),
                    title: "Release build finished".into(),
                    body: "hyprlume-shell 1.0.0 compiled in 3.9s with zero errors.".into(),
                    time_label: "2m ago".into(),
                    segments: Vec::new(),
                    image_path: None,
                    image: None,
                    app_icon: None,
                },
                NotificationItem {
                    id: 2,
                    revision: 0,
                    app: "System".into(),
                    title: "Wallpaper colors applied".into(),
                    body: "The shell recolored itself to match your wallpaper.".into(),
                    time_label: "9m ago".into(),
                    segments: Vec::new(),
                    image_path: None,
                    image: None,
                    app_icon: None,
                },
            ],
            expanded: std::collections::HashSet::new(),
        }
    }

    pub fn dismiss(&mut self, id: u32) {
        self.items.retain(|n| n.id != id);
        self.retain_expanded();
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.expanded.clear();
    }

    /// Group the items per app. Groups keep the order of their newest
    /// notification (the daemon lists newest first), and items inside a
    /// group keep that same newest-first order.
    pub fn groups(&self) -> Vec<NotificationGroup> {
        let mut groups: Vec<NotificationGroup> = Vec::new();
        for item in &self.items {
            match groups.iter_mut().find(|group| group.app == item.app) {
                Some(group) => group.items.push(item.clone()),
                None => groups.push(NotificationGroup {
                    app: item.app.clone(),
                    items: vec![item.clone()],
                }),
            }
        }
        groups
    }

    pub fn is_expanded(&self, app: &str) -> bool {
        self.expanded.contains(app)
    }

    /// Flip one app's stack between collapsed and expanded, returning the
    /// new state. Singleton groups never report expanded.
    pub fn toggle_group(&mut self, app: &str) -> bool {
        if self.expanded.remove(app) {
            false
        } else {
            self.expanded.insert(app.to_owned());
            true
        }
    }

    /// Drop expanded flags for apps that no longer have a stacked group,
    /// so a stale flag cannot resurrect an expanded stack later.
    pub fn retain_expanded(&mut self) {
        let groups = self.groups();
        let stacked: std::collections::HashSet<&str> = groups
            .iter()
            .filter(|group| group.is_stacked())
            .map(|group| group.app.as_str())
            .collect();
        self.expanded.retain(|app| stacked.contains(app.as_str()));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerProfileKind {
    PowerSaver,
    Balanced,
    Performance,
}

impl PowerProfileKind {
    /// Every profile, in segmented-control order.
    pub const ALL: [Self; 3] = [Self::PowerSaver, Self::Balanced, Self::Performance];

    pub fn label(self) -> &'static str {
        match self {
            Self::PowerSaver => "Power saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    /// Name power-profiles-daemon uses for this profile (`powerprofilesctl set`).
    pub const fn daemon_name(self) -> &'static str {
        match self {
            Self::PowerSaver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    /// Parse a daemon-reported profile name, tolerating case and spacing.
    pub fn from_daemon_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "power-saver" | "power_saver" | "power saver" => Some(Self::PowerSaver),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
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

/// Minimal process boundary for session power actions, injectable in tests.
pub trait SessionCommands {
    fn spawn(&mut self, program: &str, args: &[&str]) -> std::io::Result<()>;
    fn run(&mut self, program: &str, args: &[&str]) -> std::io::Result<bool>;
}

/// Real process runner used by the power overlay.
pub struct SystemSessionCommands;

impl SessionCommands for SystemSessionCommands {
    fn spawn(&mut self, program: &str, args: &[&str]) -> std::io::Result<()> {
        std::process::Command::new(program)
            .args(args)
            .spawn()
            .map(|_| ())
    }

    fn run(&mut self, program: &str, args: &[&str]) -> std::io::Result<bool> {
        std::process::Command::new(program)
            .args(args)
            .status()
            .map(|status| status.success())
    }
}

/// Execute a confirmed power action, locking the session before suspend.
///
/// Suspend only proceeds when the lock process reports success, so a failed
/// lock can never leave the machine suspended with an unlocked session.
pub fn execute_session_action(
    action: PendingPowerAction,
    commands: &mut impl SessionCommands,
) -> Result<(), String> {
    match action {
        PendingPowerAction::Lock => commands
            .spawn("swaylock", &[])
            .map_err(|error| format!("Could not lock the session: {error}")),
        PendingPowerAction::Suspend => {
            let locked = commands
                .run("swaylock", &["--daemonize"])
                .map_err(|error| format!("Could not lock the session: {error}"))?;
            if !locked {
                return Err("Session lock failed; suspend cancelled".into());
            }
            commands
                .spawn("systemctl", &["suspend"])
                .map_err(|error| format!("Could not suspend: {error}"))
        }
        PendingPowerAction::Reboot => commands
            .spawn("systemctl", &["reboot"])
            .map_err(|error| format!("Could not restart: {error}")),
        PendingPowerAction::PowerOff => commands
            .spawn("systemctl", &["poweroff"])
            .map_err(|error| format!("Could not shut down: {error}")),
    }
}

#[derive(Debug, Clone)]
pub struct PowerOverlayState {
    pub battery_percent: u8,
    pub charging: bool,
    pub profile: PowerProfileKind,
    /// Whether power-profiles-daemon answered the last read. The segmented
    /// profile control hides entirely while this is false.
    pub profile_available: bool,
    pub pending_confirm: Option<PendingPowerAction>,
    /// Current `charge_control_end_threshold` (`100` = charge fully); `None`
    /// until read. The section hides while `charge_limit_supported` is false.
    pub charge_limit: Option<u8>,
    pub charge_limit_supported: bool,
    /// The threshold file is writable without root; otherwise read-only.
    pub charge_limit_writable: bool,
}

/// Human label for a charge-limit reading.
pub fn charge_limit_label(value: Option<u8>) -> String {
    match value {
        Some(100) => "No limit".into(),
        Some(0) => "Disabled".into(),
        Some(v) => format!("Stops at {v}%"),
        None => "Unknown".into(),
    }
}

impl Default for PowerOverlayState {
    fn default() -> Self {
        Self {
            battery_percent: 100,
            charging: true,
            profile: PowerProfileKind::Balanced,
            profile_available: false,
            pending_confirm: None,
            charge_limit: None,
            charge_limit_supported: false,
            charge_limit_writable: false,
        }
    }
}

impl PowerOverlayState {
    pub fn sample() -> Self {
        Self {
            battery_percent: 84,
            charging: false,
            profile: PowerProfileKind::Balanced,
            profile_available: true,
            pending_confirm: None,
            charge_limit: Some(100),
            charge_limit_supported: true,
            charge_limit_writable: true,
        }
    }

    /// Fold one sysfs reading in: `Some((value, writable))` marks support;
    /// `None` (no battery/threshold file) hides the section entirely.
    pub fn apply_charge_limit_snapshot(&mut self, reading: Option<(Option<u8>, bool)>) {
        match reading {
            Some((value, writable)) => {
                self.charge_limit_supported = true;
                self.charge_limit = value;
                self.charge_limit_writable = writable;
            }
            None => {
                self.charge_limit_supported = false;
                self.charge_limit = None;
                self.charge_limit_writable = false;
            }
        }
    }

    /// Optimistically set the end threshold, returning the previous value so
    /// a failed sysfs write can revert to it.
    pub fn begin_charge_limit_change(&mut self, next: u8) -> Option<u8> {
        let previous = self.charge_limit;
        self.charge_limit = Some(next);
        previous
    }

    /// Undo the optimistic `attempted` threshold unless a newer click moved on.
    pub fn revert_charge_limit_change(&mut self, attempted: u8, previous: Option<u8>) {
        if self.charge_limit == Some(attempted) {
            self.charge_limit = previous;
        }
    }

    /// Fold one daemon reading into the state: `Some` marks the daemon
    /// available and selects its active profile; `None` hides the control but
    /// keeps the last known profile, so a transient read failure does not
    /// rewrite history.
    pub fn apply_profile_snapshot(&mut self, profile: Option<PowerProfileKind>) {
        self.profile_available = profile.is_some();
        if let Some(profile) = profile {
            self.profile = profile;
        }
    }

    /// Optimistically select `next`, returning the profile it replaced so a
    /// failed daemon write can revert to it.
    pub fn begin_profile_change(&mut self, next: PowerProfileKind) -> PowerProfileKind {
        let previous = self.profile;
        self.profile = next;
        previous
    }

    /// Undo the optimistic `attempted` selection, unless a newer click has
    /// already moved the profile on.
    pub fn revert_profile_change(
        &mut self,
        attempted: PowerProfileKind,
        previous: PowerProfileKind,
    ) {
        if self.profile == attempted {
            self.profile = previous;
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

/// Most clipboard entries (text + images together) kept at once.
pub const CLIPBOARD_HISTORY_LIMIT: usize = 12;

/// One clipboard-history entry: either text or a PNG image (bytes held in
/// memory; the store also writes them under the data dir when persisted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub text: Option<String>,
    /// PNG bytes for image entries; empty for text.
    pub image_bytes: Vec<u8>,
    /// Cache path the store writes `image_bytes` to (deterministic per
    /// content); empty for text entries.
    pub image_path: Option<std::path::PathBuf>,
    pub image_width: u32,
    pub image_height: u32,
    /// Capture time, Unix seconds (drives retention pruning).
    pub captured_at: u64,
}

impl ClipboardEntry {
    pub fn text(text: String, captured_at: u64) -> Self {
        Self {
            text: Some(text),
            image_bytes: Vec::new(),
            image_path: None,
            image_width: 0,
            image_height: 0,
            captured_at,
        }
    }

    pub fn image(
        bytes: Vec<u8>,
        path: std::path::PathBuf,
        width: u32,
        height: u32,
        captured_at: u64,
    ) -> Self {
        Self {
            text: None,
            image_bytes: bytes,
            image_path: Some(path),
            image_width: width,
            image_height: height,
            captured_at,
        }
    }

    pub fn is_image(&self) -> bool {
        self.text.is_none()
    }

    /// One-line preview for lists: first text line, or image dimensions.
    pub fn preview(&self) -> String {
        match &self.text {
            Some(text) => text.lines().next().unwrap_or("").chars().take(80).collect(),
            None => format!("Image · {}×{}", self.image_width, self.image_height),
        }
    }

    /// Title for launcher rows: a shortened first line, or `Image 800×600`.
    pub fn title(&self) -> String {
        match &self.text {
            Some(text) => {
                let first = text.lines().next().unwrap_or("").trim();
                let shortened: String = first.chars().take(60).collect();
                if first.chars().count() > 60 {
                    format!("{shortened}…")
                } else {
                    shortened
                }
            }
            None => format!("Image {}×{}", self.image_width, self.image_height),
        }
    }

    /// Case-insensitive search match (`>clip`): text contents, the word
    /// "image", or the dimensions string.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() {
            return true;
        }
        match &self.text {
            Some(text) => text.to_ascii_lowercase().contains(&query),
            None => {
                "image".contains(&query)
                    || format!("{}x{}", self.image_width, self.image_height).contains(&query)
                    || format!("{}×{}", self.image_width, self.image_height).contains(&query)
            }
        }
    }

    fn same_content(&self, other: &Self) -> bool {
        match (&self.text, &other.text) {
            (Some(a), Some(b)) => a == b,
            (None, None) => !self.image_bytes.is_empty() && self.image_bytes == other.image_bytes,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ToolsOverlayState {
    /// Most-recent-first clipboard history (text and images).
    pub clipboard: Vec<ClipboardEntry>,
    pub drives: Vec<RemovableDriveItem>,
    /// `grim` + `slurp` + `tesseract` + `wl-copy` all present: the
    /// "Text from screenshot" (OCR) action only shows then.
    pub ocr_available: bool,
    /// `wf-recorder` installed: real recording is possible.
    pub recording_available: bool,
    /// `ffmpeg` installed: the GIF export toggle only shows then.
    pub ffmpeg_available: bool,
    /// Record the microphone along with the screen (next recording).
    pub record_mic: bool,
    /// Export a GIF when the recording stops.
    pub record_as_gif: bool,
    /// PID of the running recorder, while recording.
    pub recorder_pid: Option<u32>,
    /// File the running (or last) recording is being written to.
    pub recording_path: Option<std::path::PathBuf>,
    /// `satty` or `swappy` installed: the annotate toggle only shows then.
    pub editor_available: bool,
    /// Open the screenshot in the annotation editor right after capture.
    pub annotate_after_capture: bool,
}

impl ToolsOverlayState {
    pub fn sample() -> Self {
        let now = crate::launch_history::now_secs();
        Self {
            ocr_available: true,
            recording_available: true,
            ffmpeg_available: true,
            editor_available: true,
            annotate_after_capture: true,
            clipboard: vec![
                ClipboardEntry::text(
                    "cargo build --release -p hyprlume-shell --features gpui-backend".into(),
                    now,
                ),
                ClipboardEntry::text("hyprlume-shell --demo --open quick-settings".into(), now),
                ClipboardEntry::text("systemctl --user status hyprlume-shell.service".into(), now),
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
            ..Default::default()
        }
    }

    /// Flip the microphone toggle for the next recording; returns its new
    /// state. Ignored while a recording is running (the recorder was
    /// already started with the previous choice).
    pub fn toggle_record_mic(&mut self) -> bool {
        if self.recorder_pid.is_some() {
            return self.record_mic;
        }
        self.record_mic = !self.record_mic;
        self.record_mic
    }

    /// Flip the GIF-export toggle; returns its new state. Like the
    /// microphone toggle it only applies to the next recording.
    pub fn toggle_record_as_gif(&mut self) -> bool {
        if self.recorder_pid.is_some() {
            return self.record_as_gif;
        }
        self.record_as_gif = !self.record_as_gif;
        self.record_as_gif
    }

    /// Flip the annotate-after-capture toggle; returns its new state.
    pub fn toggle_annotate(&mut self) -> bool {
        self.annotate_after_capture = !self.annotate_after_capture;
        self.annotate_after_capture
    }

    /// Record one entry: most-recent-first, deduplicated by content,
    /// bounded. Returns true when the history changed.
    pub fn push_clipboard(&mut self, entry: ClipboardEntry) -> bool {
        let was_front = self
            .clipboard
            .first()
            .is_some_and(|front| front.same_content(&entry));
        self.clipboard
            .retain(|existing| !existing.same_content(&entry));
        self.clipboard.insert(0, entry);
        self.clipboard.truncate(CLIPBOARD_HISTORY_LIMIT);
        !was_front || self.clipboard.len() > 1
    }

    /// Drop entries older than the retention window. Returns true when
    /// anything was pruned.
    pub fn prune_clipboard(&mut self, now: u64, retention_secs: u64) -> bool {
        let before = self.clipboard.len();
        self.clipboard
            .retain(|entry| now.saturating_sub(entry.captured_at) <= retention_secs);
        self.clipboard.len() != before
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
    fn clipboard_entry_titles_truncate_and_match_search() {
        let long = format!("{} tail", "x".repeat(80));
        let entry = ClipboardEntry::text(format!("{long}\nsecond line"), 5);
        assert!(entry.title().ends_with('…'));
        assert_eq!(entry.title().chars().count(), 61);
        assert_eq!(entry.preview().chars().count(), 80);
        assert!(entry.matches("TAIL"));
        assert!(
            entry.matches("second"),
            "search covers the full text, not just line one"
        );
    }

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

    fn notice(id: u32, app: &str, title: &str) -> NotificationItem {
        NotificationItem {
            id,
            revision: 0,
            app: app.into(),
            title: title.into(),
            body: String::new(),
            time_label: "now".into(),
            segments: Vec::new(),
            image_path: None,
            image: None,
            app_icon: None,
        }
    }

    #[test]
    fn notification_groups_stack_per_app_newest_first() {
        let mut notifications = NotificationsOverlayState {
            items: vec![
                notice(3, "Mail", "third mail"),
                notice(2, "Cargo", "build done"),
                notice(1, "Mail", "first mail"),
                notice(4, "Mail", "fourth mail"),
            ],
            expanded: Default::default(),
        };
        let groups = notifications.groups();
        assert_eq!(groups.len(), 2);
        // Group order follows each app's newest notification.
        assert_eq!(groups[0].app, "Mail");
        assert!(groups[0].is_stacked());
        assert_eq!(groups[0].newest().unwrap().id, 3);
        assert_eq!(
            groups[0]
                .items
                .iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [3, 1, 4]
        );
        assert_eq!(groups[1].app, "Cargo");
        assert!(!groups[1].is_stacked());

        assert!(!notifications.is_expanded("Mail"));
        assert!(notifications.toggle_group("Mail"));
        assert!(notifications.is_expanded("Mail"));
        assert!(!notifications.toggle_group("Mail"));
        assert!(!notifications.is_expanded("Mail"));

        // Expanding then dismissing down to a singleton prunes the flag.
        notifications.toggle_group("Mail");
        notifications.dismiss(3);
        notifications.dismiss(1);
        assert!(!notifications.is_expanded("Mail"));
        assert_eq!(notifications.groups().len(), 2);

        notifications.clear();
        assert!(notifications.items.is_empty() && notifications.expanded.is_empty());
    }

    #[test]
    fn suspend_requires_a_successful_lock_and_actions_spawn_expected_commands() {
        #[derive(Default)]
        struct FakeCommands {
            calls: Vec<String>,
            lock_ok: bool,
        }

        impl SessionCommands for FakeCommands {
            fn spawn(&mut self, program: &str, args: &[&str]) -> std::io::Result<()> {
                self.calls.push(
                    format!("spawn {program} {}", args.join(" "))
                        .trim_end()
                        .to_owned(),
                );
                Ok(())
            }
            fn run(&mut self, program: &str, args: &[&str]) -> std::io::Result<bool> {
                self.calls.push(
                    format!("run {program} {}", args.join(" "))
                        .trim_end()
                        .to_owned(),
                );
                Ok(self.lock_ok)
            }
        }

        // A failed lock must cancel suspend instead of suspending unlocked.
        let mut commands = FakeCommands::default();
        assert!(execute_session_action(PendingPowerAction::Suspend, &mut commands).is_err());
        assert_eq!(commands.calls, ["run swaylock --daemonize"]);

        let mut commands = FakeCommands {
            lock_ok: true,
            ..Default::default()
        };
        assert_eq!(
            execute_session_action(PendingPowerAction::Suspend, &mut commands),
            Ok(())
        );
        assert_eq!(
            commands.calls,
            ["run swaylock --daemonize", "spawn systemctl suspend"]
        );

        let mut commands = FakeCommands::default();
        assert_eq!(
            execute_session_action(PendingPowerAction::Lock, &mut commands),
            Ok(())
        );
        assert_eq!(
            execute_session_action(PendingPowerAction::Reboot, &mut commands),
            Ok(())
        );
        assert_eq!(
            execute_session_action(PendingPowerAction::PowerOff, &mut commands),
            Ok(())
        );
        assert_eq!(
            commands.calls,
            [
                "spawn swaylock",
                "spawn systemctl reboot",
                "spawn systemctl poweroff"
            ]
        );
    }

    #[test]
    fn recording_toggles_apply_to_the_next_recording_only() {
        let mut tools = ToolsOverlayState::sample();
        assert!(!tools.record_mic && !tools.record_as_gif);

        assert!(tools.toggle_record_mic());
        assert!(tools.toggle_record_as_gif());
        assert!(!tools.toggle_record_mic());

        // While the recorder runs, toggles are locked to its settings.
        tools.recorder_pid = Some(42);
        assert!(!tools.toggle_record_mic());
        assert!(tools.toggle_record_as_gif());
        assert!(!tools.record_mic && tools.record_as_gif);

        // The annotate toggle is independent of recording.
        assert!(!tools.toggle_annotate());
        assert!(tools.toggle_annotate());
    }

    #[test]
    fn wifi_scan_replaces_stale_networks_and_tracks_radio_state() {
        let mut connections = ConnectionsOverlayState::sample();
        assert!(connections.wifi_enabled);

        let fresh = vec![WifiNetworkItem {
            ssid: "Lab".into(),
            signal: 80,
            secured: true,
            connected: true,
        }];
        assert_eq!(
            connections.apply_scan(fresh.clone(), Some(true)),
            Some("Lab".into())
        );
        assert_eq!(connections.networks.len(), 1);

        // Radio off: the fresh (empty) scan must clear stale networks and the SSID.
        assert_eq!(connections.apply_scan(Vec::new(), Some(false)), None);
        assert!(!connections.wifi_enabled);
        assert!(connections.networks.is_empty());
        assert_eq!(connections.active_ssid(), None);

        // Unknown radio state keeps the previous switch but still replaces the list.
        connections.apply_scan(fresh, None);
        assert!(!connections.wifi_enabled);
        assert_eq!(connections.networks.len(), 1);
        assert_eq!(connections.active_ssid(), None);
    }

    #[test]
    fn bluetooth_battery_shows_connected_and_paired_and_in_control_center() {
        let mut conn = ConnectionsOverlayState::sample();
        let airpods = conn.bluetooth_devices[0].clone();
        let mouse = conn.bluetooth_devices[2].clone();

        // Connected headphones surface battery in both places.
        assert_eq!(conn.bluetooth_status_label(&airpods), "Connected · 88%");
        assert_eq!(conn.connected_bluetooth_summary(), "AirPods Pro · 88%");

        // Paired-but-disconnected mouse still reports its last battery.
        assert_eq!(conn.bluetooth_status_label(&mouse), "61% · Paired");

        // No battery reading yet: plain states, no fabricated percentages.
        let mut bare = airpods.clone();
        bare.battery = None;
        assert_eq!(conn.bluetooth_status_label(&bare), "Connected");
        bare.connected = false;
        assert_eq!(conn.bluetooth_status_label(&bare), "Paired");

        // Radio off wins over device state in the summary.
        conn.bluetooth_enabled = false;
        assert_eq!(conn.connected_bluetooth_summary(), "Off");
        assert_eq!(conn.bluetooth_status_label(&airpods), "88% · Paired");

        // Nothing connected: bare "On".
        conn.bluetooth_enabled = true;
        for device in &mut conn.bluetooth_devices {
            device.connected = false;
        }
        assert_eq!(conn.connected_bluetooth_summary(), "On");
    }

    #[test]
    fn vpn_connections_toggle_and_replace_like_wifi() {
        let mut conn = ConnectionsOverlayState::sample();
        assert_eq!(conn.active_vpn_name(), Some("Caldera VPN"));
        assert_eq!(conn.toggle_vpn("Office"), Some(true));
        assert_eq!(conn.toggle_vpn("Caldera VPN"), Some(false));
        assert_eq!(conn.active_vpn_name(), Some("Office"));
        assert_eq!(conn.toggle_vpn("missing"), None);

        conn.apply_vpn_connections(vec![VpnConnectionItem {
            name: "Home".into(),
            kind: "wireguard".into(),
            active: false,
        }]);
        assert_eq!(conn.vpn_connections.len(), 1);
        assert_eq!(conn.active_vpn_name(), None);
        conn.apply_vpn_connections(Vec::new());
        assert!(
            conn.vpn_connections.is_empty(),
            "empty scan clears stale VPNs"
        );
    }

    #[test]
    fn dashboard_tabs_roundtrip_and_route_like_sheets() {
        for (index, tab) in DashboardTab::ALL.into_iter().enumerate() {
            assert_eq!(tab.index(), index);
            assert_eq!(DashboardTab::from_index(index), tab);
            assert_eq!(DashboardTab::from_index(tab.index()), tab);
            assert!(!tab.label().is_empty());
        }
        // Out-of-range indices clamp to the hero tab instead of panicking.
        assert_eq!(DashboardTab::from_index(99), DashboardTab::Dashboard);
        assert_eq!(DashboardTab::default(), DashboardTab::Dashboard);
        // Each tab is a distinct sheet variant, so a tab switch resizes/morphs.
        assert_ne!(
            ActiveSheet::Dashboard(DashboardTab::Media),
            ActiveSheet::Dashboard(DashboardTab::System)
        );
    }

    #[test]
    fn window_menu_choices_map_to_niri_actions_on_the_focused_window() {
        use hyprlume_comp_client::{CompAction, WorkspaceReference};
        assert_eq!(
            WindowMenuChoice::Fullscreen.comp_action(),
            Some(CompAction::FullscreenWindow { id: None })
        );
        assert_eq!(
            WindowMenuChoice::ToggleFloating.comp_action(),
            Some(CompAction::ToggleWindowFloating { id: None })
        );
        assert_eq!(
            WindowMenuChoice::MaximizeColumn.comp_action(),
            Some(CompAction::MaximizeColumn {})
        );
        assert_eq!(
            WindowMenuChoice::CenterColumn.comp_action(),
            Some(CompAction::CenterColumn {})
        );
        assert_eq!(
            WindowMenuChoice::MoveToWorkspace(2).comp_action(),
            Some(CompAction::MoveWindowToWorkspace {
                window_id: None,
                reference: WorkspaceReference::Index(2),
                focus: true,
            })
        );
        assert_eq!(
            WindowMenuChoice::CloseWindow.comp_action(),
            Some(CompAction::CloseWindow { id: None })
        );
        // "All windows…" stays in the shell: it opens the Windows launcher.
        assert_eq!(WindowMenuChoice::AllWindows.comp_action(), None);
    }

    #[test]
    fn window_menu_float_label_reflects_current_state() {
        assert_eq!(WindowMenuChoice::ToggleFloating.label(false), "Float");
        assert_eq!(WindowMenuChoice::ToggleFloating.label(true), "Tile");
        assert_eq!(WindowMenuChoice::Fullscreen.label(false), "Fullscreen");
        assert_eq!(WindowMenuChoice::CloseWindow.label(false), "Close window");
        assert_eq!(WindowMenuChoice::AllWindows.label(false), "All windows…");
    }

    #[test]
    fn workspace_chips_cover_existing_indices_plus_one_new() {
        assert_eq!(
            workspace_chips(&[1, 2, 3]),
            [(1, false), (2, false), (3, false), (4, true)]
        );
        // Unsorted input still yields ascending chips; gaps are filled so a
        // chip's number always matches the workspace it moves to.
        assert_eq!(
            workspace_chips(&[3, 1]),
            [(1, false), (2, false), (3, false), (4, true)]
        );
        assert_eq!(workspace_chips(&[]), [(1, true)]);
    }

    #[test]
    fn power_profile_daemon_names_round_trip() {
        for profile in PowerProfileKind::ALL {
            assert_eq!(
                PowerProfileKind::from_daemon_name(profile.daemon_name()),
                Some(profile),
                "{}",
                profile.label()
            );
        }
        assert_eq!(
            PowerProfileKind::from_daemon_name(" Power-Saver\n"),
            Some(PowerProfileKind::PowerSaver)
        );
        assert_eq!(
            PowerProfileKind::from_daemon_name("power_saver"),
            Some(PowerProfileKind::PowerSaver)
        );
        assert_eq!(
            PowerProfileKind::from_daemon_name("power saver"),
            Some(PowerProfileKind::PowerSaver)
        );
        assert_eq!(PowerProfileKind::from_daemon_name("turbo"), None);
        assert_eq!(PowerProfileKind::from_daemon_name(""), None);
        assert_eq!(PowerProfileKind::from_daemon_name("performance-mode"), None);
    }

    #[test]
    fn power_profile_availability_follows_the_last_daemon_reading() {
        assert!(PowerOverlayState::sample().profile_available);

        let mut power = PowerOverlayState::default();
        assert!(!power.profile_available);

        power.apply_profile_snapshot(Some(PowerProfileKind::Performance));
        assert!(power.profile_available);
        assert_eq!(power.profile, PowerProfileKind::Performance);

        power.apply_profile_snapshot(None);
        assert!(!power.profile_available);
        assert_eq!(
            power.profile,
            PowerProfileKind::Performance,
            "the last known profile survives a failed reading"
        );
    }

    #[test]
    fn charge_limit_labels_snapshots_and_optimistic_revert() {
        assert_eq!(charge_limit_label(Some(100)), "No limit");
        assert_eq!(charge_limit_label(Some(80)), "Stops at 80%");
        assert_eq!(charge_limit_label(Some(0)), "Disabled");
        assert_eq!(charge_limit_label(None), "Unknown");

        let mut power = PowerOverlayState::default();
        assert!(!power.charge_limit_supported);
        power.apply_charge_limit_snapshot(Some((Some(80), false)));
        assert!(power.charge_limit_supported);
        assert!(
            !power.charge_limit_writable,
            "root-owned sysfs stays read-only"
        );
        assert_eq!(power.charge_limit, Some(80));

        let previous = power.begin_charge_limit_change(100);
        assert_eq!(previous, Some(80));
        power.revert_charge_limit_change(100, previous);
        assert_eq!(power.charge_limit, Some(80));

        // A newer click supersedes an older in-flight attempt.
        let first = power.begin_charge_limit_change(100);
        power.begin_charge_limit_change(80);
        power.revert_charge_limit_change(100, first);
        assert_eq!(power.charge_limit, Some(80));

        power.apply_charge_limit_snapshot(None);
        assert!(!power.charge_limit_supported);
        assert_eq!(power.charge_limit, None);
        assert!(PowerOverlayState::sample().charge_limit_writable);
    }

    #[test]
    fn optimistic_profile_change_reverts_only_its_own_attempt() {
        let mut power = PowerOverlayState::sample();
        let previous = power.begin_profile_change(PowerProfileKind::Performance);
        assert_eq!(previous, PowerProfileKind::Balanced);
        assert_eq!(power.profile, PowerProfileKind::Performance);

        power.revert_profile_change(PowerProfileKind::Performance, previous);
        assert_eq!(power.profile, PowerProfileKind::Balanced);

        // A newer click supersedes an older in-flight attempt: its late
        // failure must not clobber the newer selection.
        let first_previous = power.begin_profile_change(PowerProfileKind::Performance);
        power.begin_profile_change(PowerProfileKind::PowerSaver);
        power.revert_profile_change(PowerProfileKind::Performance, first_previous);
        assert_eq!(power.profile, PowerProfileKind::PowerSaver);
    }
}
