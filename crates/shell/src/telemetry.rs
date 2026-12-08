//! Background live-telemetry worker for `hyprlume-shell`.
//!
//! All subprocess polling (`wpctl`, `playerctl`, `nmcli`, `bluetoothctl`,
//! `powerprofilesctl`, `lsblk`, sysfs) runs on a Tokio worker thread and is
//! delivered to the GPUI thread as a [`LiveTelemetrySnapshot`] over an
//! unbounded channel. The UI thread only applies plain data.

#![allow(dead_code)]

use std::time::Duration;

use crate::overlays::{ClipboardEntry, PowerProfileKind};
use crate::state::ShellState;
use hyprlume_services::audio::{AppStream, AudioDevice, MediaPlayer};

use crate::backends::BluetoothSnapshot;
use crate::overlays::{RemovableDriveItem, VpnConnectionItem, WifiNetworkItem};

/// How often the worker re-polls the system when nobody asks for a refresh.
pub const TELEMETRY_INTERVAL: Duration = Duration::from_secs(15);

/// A clipboard PNG selection, already dimension-checked off-thread.
#[derive(Debug, Clone, Default)]
pub struct ClipboardImageData {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// One complete poll of live desktop state, collected off the UI thread.
#[derive(Debug, Clone, Default)]
pub struct LiveTelemetrySnapshot {
    pub clock_label: Option<String>,
    pub battery: Option<(u8, bool)>,
    pub brightness: Option<u8>,
    pub wifi_networks: Vec<WifiNetworkItem>,
    pub wifi_radio: Option<bool>,
    pub bluetooth: BluetoothSnapshot,
    pub audio_outputs: Vec<AudioDevice>,
    pub audio_streams: Vec<AppStream>,
    pub player: Option<MediaPlayer>,
    pub power_profile: Option<PowerProfileKind>,
    pub clipboard: Option<String>,
    /// PNG selection, present only when no text selection was found.
    pub clipboard_image: Option<ClipboardImageData>,
    pub drives: Vec<RemovableDriveItem>,
    /// `(used_mib, total_mib, percent)` from `/proc/meminfo`.
    pub memory: Option<(u64, u64, u8)>,
    /// Formatted `/proc/uptime`, e.g. `2h 14m`.
    pub uptime_label: Option<String>,
    /// 1-minute `/proc/loadavg`, e.g. `1.23`.
    pub load_1m: Option<String>,
    /// Current-month grid for the dashboard calendar.
    pub calendar: Option<crate::live::MonthCalendar>,
    /// Local minutes since midnight, for the Night Light schedule detail.
    pub local_minutes: Option<u16>,
    /// NetworkManager VPN connections for the Connections sheet.
    pub vpn_connections: Vec<VpnConnectionItem>,
    /// `(value, writable)` sysfs charge limit; `None` when unsupported (the
    /// outer `Option` is the snapshot presence, inner value may be unread).
    pub charge_limit: Option<(Option<u8>, bool)>,
}

/// Requests the UI can send to the telemetry worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TelemetryCommand {
    /// Poll everything again now (after a user action mutates the system).
    Refresh,
}

/// Cheap cloneable handle used by overlay click handlers to force a refresh.
#[derive(Debug, Clone)]
pub struct TelemetryHandle {
    tx: tokio::sync::mpsc::UnboundedSender<TelemetryCommand>,
}

impl TelemetryHandle {
    /// Queue an immediate refresh; returns false once the worker has stopped.
    pub fn refresh(&self) -> bool {
        self.tx.send(TelemetryCommand::Refresh).is_ok()
    }
}

/// Spawn the polling worker, returning its handle and snapshot receiver.
///
/// The worker polls once immediately, then every [`TELEMETRY_INTERVAL`], and
/// again as soon as a [`TelemetryCommand::Refresh`] arrives. It stops when the
/// snapshot receiver (or the command sender) is dropped.
pub fn spawn_worker() -> (
    TelemetryHandle,
    tokio::sync::mpsc::UnboundedReceiver<LiveTelemetrySnapshot>,
) {
    let (command_tx, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let (snapshot_tx, snapshot_rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(run_worker(command_rx, snapshot_tx));
    (TelemetryHandle { tx: command_tx }, snapshot_rx)
}

/// Async worker loop: the blocking poll always runs on `spawn_blocking` so a
/// slow `nmcli`/`wpctl`/`lsblk` call can never stall the async runtime.
async fn run_worker(
    mut command_rx: tokio::sync::mpsc::UnboundedReceiver<TelemetryCommand>,
    snapshot_tx: tokio::sync::mpsc::UnboundedSender<LiveTelemetrySnapshot>,
) {
    // `interval_at` starts in the future: the first poll happens right away
    // below, then the timer fires every TELEMETRY_INTERVAL.
    let mut interval = tokio::time::interval_at(
        tokio::time::Instant::now() + TELEMETRY_INTERVAL,
        TELEMETRY_INTERVAL,
    );
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut commands_open = true;

    loop {
        match tokio::task::spawn_blocking(collect_snapshot).await {
            Ok(snapshot) => {
                if snapshot_tx.send(snapshot).is_err() {
                    break; // The UI dropped the receiver.
                }
            }
            Err(error) => tracing::warn!(%error, "live telemetry poll failed"),
        }

        tokio::select! {
            _ = interval.tick() => {}
            _ = snapshot_tx.closed() => break,
            command = command_rx.recv(), if commands_open => match command {
                Some(TelemetryCommand::Refresh) => {}
                // Handle dropped: keep the periodic poll until the receiver goes too.
                None => commands_open = false,
            },
        }
    }
}

/// Blocking full poll; call from a background thread only (`spawn_blocking`).
///
/// Every reader degrades to `None`/empty when its tool or hardware is missing,
/// so a bare-metal desktop without a battery, backlight or Bluetooth adapter
/// still produces a usable snapshot instead of an error.
pub fn collect_snapshot() -> LiveTelemetrySnapshot {
    // Clipboard history is opt-in (`[preferences.services]`): with it off
    // the selection is never read at all.
    let clipboard_enabled = hyprlume_services::config::Config::load(None)
        .map(|config| config.preferences.services.clipboard_history)
        .unwrap_or(false);
    let clipboard = if clipboard_enabled {
        crate::backends::read_clipboard()
    } else {
        None
    };
    let clipboard_image = if clipboard_enabled && clipboard.is_none() {
        crate::backends::read_clipboard_image().and_then(|bytes| {
            crate::backends::png_dimensions(&bytes).map(|(width, height)| ClipboardImageData {
                bytes,
                width,
                height,
            })
        })
    } else {
        None
    };
    LiveTelemetrySnapshot {
        clock_label: Some(crate::live::current_clock_label()),
        battery: crate::live::read_battery_sysfs(),
        brightness: crate::live::read_backlight_sysfs(),
        audio_outputs: crate::backends::read_wpctl_sinks(),
        audio_streams: crate::backends::read_app_streams(),
        player: crate::backends::read_player(),
        wifi_networks: crate::live::read_nmcli_wifi(),
        wifi_radio: crate::live::read_nmcli_radio_wifi(),
        bluetooth: crate::backends::read_bluetooth(),
        power_profile: crate::backends::read_power_profile(),
        clipboard,
        clipboard_image,
        drives: crate::backends::read_removable_drives(),
        memory: crate::live::read_proc_meminfo(),
        uptime_label: crate::live::read_proc_uptime(),
        load_1m: crate::live::read_proc_loadavg(),
        calendar: Some(crate::live::current_month_calendar()),
        local_minutes: Some(crate::live::local_minutes_now()),
        vpn_connections: crate::backends::read_vpn_connections(),
        charge_limit: crate::live::read_charge_limit_sysfs()
            .map(|info| (info.value, info.writable)),
    }
}

/// Apply a snapshot to the reactive shell state (pure, never shells out).
pub fn apply_snapshot(state: &mut ShellState, snapshot: LiveTelemetrySnapshot) {
    // Optional sensors: keep the last known reading when this poll came back empty
    // (desktop without a battery/backlight, or `powerprofilesctl` missing).
    if let Some(clock) = snapshot.clock_label {
        state.clock_label = clock;
    }
    if let Some((percent, charging)) = snapshot.battery {
        state.overlays.power.battery_percent = percent;
        state.overlays.power.charging = charging;
    }
    if let Some(brightness) = snapshot.brightness {
        state.quick_settings.set_brightness(brightness);
    }
    state
        .overlays
        .power
        .apply_profile_snapshot(snapshot.power_profile);
    state
        .overlays
        .power
        .apply_charge_limit_snapshot(snapshot.charge_limit);
    if let Some((used_mib, total_mib, percent)) = snapshot.memory {
        state.system.memory_used_mib = used_mib;
        state.system.memory_total_mib = total_mib;
        state.system.memory_percent = percent;
    }
    if let Some(uptime) = snapshot.uptime_label {
        state.system.uptime_label = uptime;
    }
    if let Some(load) = snapshot.load_1m {
        state.system.load_1m = load;
    }
    if let Some(calendar) = snapshot.calendar {
        state.calendar = Some(calendar);
    }
    if let Some(minutes) = snapshot.local_minutes {
        state.local_minutes = minutes;
    }

    // The scan is authoritative: an empty list clears stale networks, and an
    // unknown radio state keeps the previous switch position.
    let active_ssid = state
        .overlays
        .connections
        .apply_scan(snapshot.wifi_networks, snapshot.wifi_radio);
    if let Some(ssid) = active_ssid {
        state.quick_settings.wifi_label = ssid;
        state.quick_settings.wifi_connected = true;
    } else {
        state.quick_settings.wifi_label = "Disconnected".into();
        state.quick_settings.wifi_connected = false;
    }

    state.overlays.connections.bluetooth_enabled = snapshot.bluetooth.powered;
    state.overlays.connections.bluetooth_devices = snapshot.bluetooth.devices;
    state
        .overlays
        .connections
        .apply_vpn_connections(snapshot.vpn_connections);

    // `wpctl` may be missing or PipeWire may be restarting: an empty poll must
    // not erase the outputs the UI is already showing.
    if !snapshot.audio_outputs.is_empty() {
        state.audio.available = true;
        state.audio.outputs = snapshot.audio_outputs;
    }
    // Streams are authoritative like the Wi-Fi scan: an app that stopped
    // playing must leave the mixer, not linger at its last volume.
    state.audio.streams = snapshot.audio_streams;
    state.audio.active_player = snapshot.player;

    // Clipboard: record text or image selections, prune by the retention
    // window, and persist when anything changed (live sessions only; the
    // writes are small and happen at most once per poll).
    let now = crate::launch_history::now_secs();
    let mut clipboard_changed = false;
    if let Some(text) = snapshot.clipboard.filter(|text| !text.is_empty()) {
        clipboard_changed |= state
            .overlays
            .tools
            .push_clipboard(ClipboardEntry::text(text, now));
    }
    if let Some(image) = snapshot.clipboard_image {
        let path = crate::clipboard_store::image_cache_path(&image.bytes);
        clipboard_changed |= state.overlays.tools.push_clipboard(ClipboardEntry::image(
            image.bytes,
            path,
            image.width,
            image.height,
            now,
        ));
    }
    clipboard_changed |= state
        .overlays
        .tools
        .prune_clipboard(now, state.clipboard_retention.secs());
    if clipboard_changed {
        state.launcher.clipboard = state.overlays.tools.clipboard.clone();
        if !state.demo {
            if let Err(error) = crate::clipboard_store::save(&state.overlays.tools.clipboard) {
                tracing::warn!("clipboard history save: {error}");
            }
        }
    }

    state.overlays.tools.drives = snapshot.drives;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlays::BluetoothDeviceItem;
    use crate::state::OsdFeedback;
    use hyprlume_comp_client::CompState;
    use hyprlume_ui::CalderaTheme;

    fn shell() -> ShellState {
        let mut state = ShellState::new(
            true,
            CalderaTheme::default(),
            CompState::default(),
            Vec::new(),
        );
        // Demo overlays seed sample clipboard entries; these tests assert on
        // what telemetry does, so start from an empty history.
        state.overlays.tools.clipboard.clear();
        state.launcher.clipboard.clear();
        state
    }

    fn texts(state: &ShellState) -> Vec<String> {
        state
            .overlays
            .tools
            .clipboard
            .iter()
            .map(|entry| entry.text.clone().unwrap_or_default())
            .collect()
    }

    fn populated() -> LiveTelemetrySnapshot {
        LiveTelemetrySnapshot {
            clock_label: Some("Mon 07 Dec · 14:05".into()),
            battery: Some((84, false)),
            brightness: Some(55),
            wifi_networks: vec![WifiNetworkItem {
                ssid: "Orbital 6E".into(),
                signal: 91,
                secured: true,
                connected: true,
            }],
            wifi_radio: Some(true),
            bluetooth: BluetoothSnapshot {
                available: true,
                powered: true,
                devices: vec![BluetoothDeviceItem {
                    address: "A4:83:E7:20:11:09".into(),
                    name: "AirPods Pro".into(),
                    kind: "Audio".into(),
                    connected: true,
                    battery: Some(88),
                }],
            },
            audio_outputs: vec![AudioDevice {
                id: 7,
                name: "Studio Monitors".into(),
                is_default: true,
                volume: 0.6,
                muted: false,
            }],
            audio_streams: vec![AppStream {
                id: 60,
                name: "Firefox".into(),
                volume: 0.64,
                muted: false,
            }],
            player: Some(MediaPlayer {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                identity: "Spotify".into(),
                title: "Obsidian Drift".into(),
                artist: "Caldera Sessions".into(),
                playing: true,
                position_us: Some(30_000_000),
                duration_us: Some(120_000_000),
            }),
            power_profile: Some(PowerProfileKind::Performance),
            clipboard: Some("hello".into()),
            clipboard_image: None,
            drives: vec![RemovableDriveItem {
                id: "/dev/sda1".into(),
                label: "CALDERA".into(),
                size_label: "64 GB · Mounted".into(),
                mounted: true,
            }],
            memory: Some((8000, 16000, 50)),
            uptime_label: Some("2h 14m".into()),
            load_1m: Some("0.42".into()),
            calendar: Some(crate::live::build_month_calendar(2026, 12, Some(7)).unwrap()),
            local_minutes: Some(22 * 60 + 5),
            vpn_connections: vec![VpnConnectionItem {
                name: "Caldera VPN".into(),
                kind: "wireguard".into(),
                active: true,
            }],
            charge_limit: Some((Some(80), false)),
        }
    }

    fn clipboard_snapshot(text: &str) -> LiveTelemetrySnapshot {
        LiveTelemetrySnapshot {
            clipboard: Some(text.to_owned()),
            ..Default::default()
        }
    }

    #[test]
    fn telemetry_interval_is_fifteen_seconds() {
        assert_eq!(TELEMETRY_INTERVAL, Duration::from_secs(15));
    }

    #[test]
    fn applies_every_field_of_a_populated_snapshot() {
        let mut state = shell();
        apply_snapshot(&mut state, populated());

        assert_eq!(state.clock_label, "Mon 07 Dec · 14:05");
        assert_eq!(state.overlays.power.battery_percent, 84);
        assert!(!state.overlays.power.charging);
        assert_eq!(state.quick_settings.brightness_percent, 55);
        assert_eq!(state.overlays.power.profile, PowerProfileKind::Performance);
        assert!(state.overlays.power.profile_available);

        assert!(state.overlays.connections.wifi_enabled);
        assert_eq!(state.overlays.connections.networks.len(), 1);
        assert_eq!(state.quick_settings.wifi_label, "Orbital 6E");
        assert!(state.quick_settings.wifi_connected);

        assert!(state.overlays.connections.bluetooth_enabled);
        assert_eq!(state.overlays.connections.bluetooth_devices.len(), 1);

        assert_eq!(state.audio.outputs.len(), 1);
        assert_eq!(state.audio.outputs[0].id, 7);
        assert_eq!(state.audio.streams.len(), 1);
        assert_eq!(state.audio.streams[0].name, "Firefox");
        assert!(state.audio.available);
        assert_eq!(
            state
                .audio
                .active_player
                .as_ref()
                .map(|p| p.identity.as_str()),
            Some("Spotify")
        );

        assert_eq!(texts(&state), ["hello"]);
        assert_eq!(state.overlays.tools.drives.len(), 1);

        assert_eq!(state.system.memory_used_mib, 8000);
        assert_eq!(state.system.memory_total_mib, 16000);
        assert_eq!(state.system.memory_percent, 50);
        assert_eq!(state.system.uptime_label, "2h 14m");
        assert_eq!(state.system.load_1m, "0.42");
        let calendar = state.calendar.as_ref().unwrap();
        assert_eq!(
            (calendar.year, calendar.month, calendar.today),
            (2026, 12, Some(7))
        );
        assert_eq!(state.local_minutes, 22 * 60 + 5);
        assert_eq!(
            state.overlays.connections.active_vpn_name(),
            Some("Caldera VPN")
        );
        assert!(state.overlays.power.charge_limit_supported);
        assert_eq!(state.overlays.power.charge_limit, Some(80));
        assert!(!state.overlays.power.charge_limit_writable);
    }

    #[test]
    fn empty_snapshot_keeps_optional_readings_and_existing_audio_outputs() {
        let mut state = shell();
        apply_snapshot(&mut state, populated());
        apply_snapshot(&mut state, LiveTelemetrySnapshot::default());

        // Optional sensors keep their last known values when the poll is empty.
        assert_eq!(state.clock_label, "Mon 07 Dec · 14:05");
        assert_eq!(state.overlays.power.battery_percent, 84);
        assert_eq!(state.quick_settings.brightness_percent, 55);
        assert_eq!(state.overlays.power.profile, PowerProfileKind::Performance);
        assert!(
            !state.overlays.power.profile_available,
            "a poll without a profile hides the control when the daemon is gone"
        );

        // The Wi-Fi scan is authoritative, so stale networks disappear.
        assert!(state.overlays.connections.networks.is_empty());
        assert_eq!(state.quick_settings.wifi_label, "Disconnected");
        assert!(!state.quick_settings.wifi_connected);

        // Bluetooth and drives follow the poll; audio outputs must survive it.
        assert!(!state.overlays.connections.bluetooth_enabled);
        assert!(state.overlays.connections.bluetooth_devices.is_empty());
        assert!(state.overlays.tools.drives.is_empty());

        assert_eq!(state.audio.outputs.len(), 1);
        assert_eq!(state.audio.outputs[0].name, "Studio Monitors");
        assert!(state.audio.available);
        assert!(state.audio.active_player.is_none());

        // Clipboard history is not cleared by a poll without a selection.
        assert_eq!(texts(&state), ["hello"]);

        // System metrics and the calendar also keep their last known values.
        assert_eq!(state.system.memory_percent, 50);
        assert_eq!(state.system.uptime_label, "2h 14m");
        assert_eq!(state.system.load_1m, "0.42");
        assert_eq!(
            state.calendar.as_ref().map(|cal| (cal.year, cal.month)),
            Some((2026, 12))
        );
    }

    #[test]
    fn clipboard_history_is_deduplicated_bounded_and_most_recent_first() {
        use crate::overlays::CLIPBOARD_HISTORY_LIMIT;
        let mut state = shell();
        for text in ["alpha", "beta", "alpha"] {
            apply_snapshot(&mut state, clipboard_snapshot(text));
        }
        assert_eq!(texts(&state), ["alpha", "beta"]);

        for index in 0..20 {
            apply_snapshot(&mut state, clipboard_snapshot(&format!("entry {index}")));
        }
        let history = texts(&state);
        assert_eq!(history.len(), CLIPBOARD_HISTORY_LIMIT);
        assert_eq!(history[0], "entry 19");
        assert_eq!(history[CLIPBOARD_HISTORY_LIMIT - 1], "entry 8");

        // Re-copying an older entry moves it to the front without duplicating it.
        apply_snapshot(&mut state, clipboard_snapshot("entry 10"));
        let history = texts(&state);
        assert_eq!(history[0], "entry 10");
        assert_eq!(
            history.iter().filter(|entry| *entry == "entry 10").count(),
            1
        );
        assert_eq!(history.len(), CLIPBOARD_HISTORY_LIMIT);

        // An empty selection is ignored instead of polluting the history.
        apply_snapshot(&mut state, clipboard_snapshot(""));
        assert_eq!(texts(&state).len(), CLIPBOARD_HISTORY_LIMIT);
        assert_eq!(texts(&state)[0], "entry 10");
    }

    #[test]
    fn clipboard_images_are_recorded_and_retention_prunes_by_age() {
        use hyprlume_services::config::ClipboardRetention;
        let mut state = shell();
        apply_snapshot(
            &mut state,
            LiveTelemetrySnapshot {
                clipboard_image: Some(ClipboardImageData {
                    bytes: vec![0x89, 0x50, 1, 2, 3],
                    width: 800,
                    height: 600,
                }),
                ..Default::default()
            },
        );
        let entry = &state.overlays.tools.clipboard[0];
        assert!(entry.is_image());
        assert_eq!((entry.image_width, entry.image_height), (800, 600));
        assert_eq!(entry.title(), "Image 800×600");
        // The launcher mirror carries the image entry too.
        assert_eq!(state.launcher.clipboard.len(), 1);

        // The same image again deduplicates instead of stacking entries.
        apply_snapshot(
            &mut state,
            LiveTelemetrySnapshot {
                clipboard_image: Some(ClipboardImageData {
                    bytes: vec![0x89, 0x50, 1, 2, 3],
                    width: 800,
                    height: 600,
                }),
                ..Default::default()
            },
        );
        assert_eq!(state.overlays.tools.clipboard.len(), 1);

        // Retention: an entry from two hours ago survives 8 h but not 30 min.
        let now = crate::launch_history::now_secs();
        state
            .overlays
            .tools
            .push_clipboard(ClipboardEntry::text("old".into(), now - 2 * 60 * 60));
        apply_snapshot(&mut state, LiveTelemetrySnapshot::default());
        assert!(texts(&state).contains(&"old".to_owned()), "8 h keeps it");
        state.clipboard_retention = ClipboardRetention::ThirtyMinutes;
        apply_snapshot(&mut state, LiveTelemetrySnapshot::default());
        assert!(
            !texts(&state).contains(&"old".to_owned()),
            "30 min prunes it"
        );
        state.clipboard_retention = ClipboardRetention::SevenDays;
        state.overlays.tools.push_clipboard(ClipboardEntry::text(
            "ancient".into(),
            now - 2 * 24 * 60 * 60,
        ));
        apply_snapshot(&mut state, LiveTelemetrySnapshot::default());
        assert!(
            texts(&state).contains(&"ancient".to_owned()),
            "7 d keeps it"
        );
    }

    #[test]
    fn applying_snapshots_leaves_the_osd_expiry_untouched() {
        let mut state = shell();
        state.trigger_osd(OsdFeedback::show("Volume", "80%", "audio", Some(80)));
        let expires_at = state.osd.as_ref().unwrap().expires_at;

        apply_snapshot(&mut state, populated());

        // The OSD is still governed by its in-memory Instant deadline (the UI
        // thread's 100 ms expiry tick); telemetry must never touch it.
        assert_eq!(state.osd.as_ref().unwrap().expires_at, expires_at);
        assert!(state.active_osd().is_some());
    }
}
