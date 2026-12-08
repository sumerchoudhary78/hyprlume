//! Real Linux OS backends for every live overlay control in `hyprlume-shell`.
//!
//! Every function here shells out (`nmcli`, `bluetoothctl`, `wpctl`, `playerctl`,
//! `powerprofilesctl`, `wl-paste`/`wl-copy`, `lsblk`/`udisksctl`) and must only be
//! called from a background executor thread, never the GPUI UI thread.
//!
//! The pure parsers are kept separate from the subprocess runners so they can be
//! unit-tested without any of the underlying tools installed.

#![allow(dead_code)]

use crate::overlays::{
    BluetoothDeviceItem, PowerProfileKind, RemovableDriveItem, VpnConnectionItem,
};
use hyprlume_services::audio::{parse_wpctl_volume, AppStream, AudioDevice, MediaPlayer};
use hyprlume_services::config::{Accent, AppColor, CcTile, Config, NightLight};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Fast queries (`wpctl`, `playerctl`, `lsblk`, clipboard) must never hang a worker.
const QUICK_TIMEOUT: Duration = Duration::from_secs(3);
/// `bluetoothctl show/devices/info` can be slow while BlueZ starts up.
const BLUETOOTH_TIMEOUT: Duration = Duration::from_secs(5);
/// Connecting, mounting, and radio changes may wait on hardware or polkit.
const ACTION_TIMEOUT: Duration = Duration::from_secs(20);
/// Bounded clipboard history entry, in characters (never bytes: UTF-8 safe).
const CLIPBOARD_LIMIT: usize = 4096;

/// Powered state plus known Bluetooth devices from `bluetoothctl`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BluetoothSnapshot {
    pub available: bool,
    pub powered: bool,
    pub devices: Vec<BluetoothDeviceItem>,
}

struct CommandOutput {
    success: bool,
    stdout: String,
    stderr: String,
}

impl CommandOutput {
    /// Best human-readable diagnostic: stderr first, then stdout.
    fn diagnostic(&self) -> String {
        let stderr = self.stderr.trim();
        if !stderr.is_empty() {
            return stderr.to_owned();
        }
        self.stdout.trim().to_owned()
    }
}

fn spawn_command(
    program: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    capture: bool,
) -> Result<Child, String> {
    let mut command = Command::new(program);
    command.args(args).stdin(if stdin_bytes.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    if capture {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    } else {
        // Long-lived forked helpers (wl-copy) must not keep our pipes open.
        command.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    if let Some(bytes) = stdin_bytes {
        if let Some(mut pipe) = child.stdin.take() {
            pipe.write_all(bytes)
                .map_err(|error| format!("{program}: {error}"))?;
        }
    }
    Ok(child)
}

fn wait_with_timeout(
    child: &mut Child,
    program: &str,
    timeout: Duration,
) -> Result<std::process::ExitStatus, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} timed out"));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(format!("{program}: {error}")),
        }
    }
}

fn read_pipe(mut pipe: impl Read) -> String {
    let mut buffer = Vec::new();
    let _ = pipe.read_to_end(&mut buffer);
    String::from_utf8_lossy(&buffer).into_owned()
}

fn read_pipe_bytes(mut pipe: impl Read) -> Vec<u8> {
    let mut buffer = Vec::new();
    let _ = pipe.read_to_end(&mut buffer);
    buffer
}

/// Run a command, capturing stdout/stderr, with a hard timeout.
fn run(
    program: &str,
    args: &[&str],
    stdin_text: Option<&str>,
    timeout: Duration,
) -> Result<CommandOutput, String> {
    let mut child = spawn_command(program, args, stdin_text.map(str::as_bytes), true)?;
    let status = wait_with_timeout(&mut child, program, timeout)?;
    Ok(CommandOutput {
        success: status.success(),
        stdout: child.stdout.take().map(read_pipe).unwrap_or_default(),
        stderr: child.stderr.take().map(read_pipe).unwrap_or_default(),
    })
}

/// Like [`run`] but stdout is kept as raw bytes (clipboard images).
fn run_bytes(
    program: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    timeout: Duration,
) -> Result<(bool, Vec<u8>, String), String> {
    let mut child = spawn_command(program, args, stdin_bytes, true)?;
    let status = wait_with_timeout(&mut child, program, timeout)?;
    Ok((
        status.success(),
        child.stdout.take().map(read_pipe_bytes).unwrap_or_default(),
        child.stderr.take().map(read_pipe).unwrap_or_default(),
    ))
}

/// Run a command whose output is irrelevant, with a hard timeout.
fn run_quiet(
    program: &str,
    args: &[&str],
    stdin_text: Option<&str>,
    timeout: Duration,
) -> Result<(), String> {
    run_quiet_bytes(program, args, stdin_text.map(str::as_bytes), timeout)
}

/// [`run_quiet`] with raw stdin bytes (clipboard images).
fn run_quiet_bytes(
    program: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    timeout: Duration,
) -> Result<(), String> {
    let mut child = spawn_command(program, args, stdin_bytes, false)?;
    let status = wait_with_timeout(&mut child, program, timeout)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}

/// Treat a non-zero exit *or* a "Failed …" line on success as an error.
///
/// `bluetoothctl` notoriously exits 0 after printing
/// `Failed to connect: org.bluez.Error.Failed`, so the exit status alone is
/// not trustworthy.
fn ensure_command(output: &CommandOutput, what: &str) -> Result<(), String> {
    let text = output.diagnostic();
    let reported_failure = text.to_ascii_lowercase().contains("failed");
    if output.success && !reported_failure {
        return Ok(());
    }
    Err(if text.is_empty() {
        format!("{what} failed")
    } else {
        text
    })
}

// ---------------------------------------------------------------------------
// Bluetooth
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct BluetoothInfo {
    connected: bool,
    name: Option<String>,
    icon: Option<String>,
    battery: Option<u8>,
}

/// Parse `Powered: yes|no` from `bluetoothctl show`.
fn parse_bluetooth_show(stdout: &str) -> Option<bool> {
    stdout.lines().find_map(|line| {
        let value = line.trim().strip_prefix("Powered:")?.trim();
        match value.to_ascii_lowercase().as_str() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        }
    })
}

/// Parse `Device XX:XX:… Name` lines, de-duplicated by address.
fn parse_bluetooth_devices(stdout: &str) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    stdout
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("Device ")?;
            let (address, name) = rest.split_once(' ').unwrap_or((rest, ""));
            let address = address.trim();
            if address.is_empty() || !seen.insert(address.to_ascii_uppercase()) {
                return None;
            }
            Some((address.to_owned(), name.trim().to_owned()))
        })
        .collect()
}

/// Parse `Battery Percentage: 0x56 (86)` (prefers the decimal value) or `0x56`.
fn parse_battery_percentage(raw: &str) -> Option<u8> {
    let raw = raw.trim();
    if let Some(open) = raw.find('(') {
        if let Some(decimal) = raw[open + 1..].split(')').next() {
            if let Ok(value) = decimal.trim().parse::<u8>() {
                return Some(value);
            }
        }
    }
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        return u8::from_str_radix(hex.trim(), 16).ok();
    }
    raw.parse::<u8>().ok()
}

/// Parse `bluetoothctl info <mac>` into connection, name, icon and battery.
fn parse_bluetooth_info(stdout: &str) -> BluetoothInfo {
    let mut info = BluetoothInfo::default();
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("Connected:") {
            info.connected = value.trim().eq_ignore_ascii_case("yes");
        } else if let Some(value) = line.strip_prefix("Name:") {
            let value = value.trim();
            if !value.is_empty() {
                info.name = Some(value.to_owned());
            }
        } else if let Some(value) = line.strip_prefix("Icon:") {
            let value = value.trim();
            if !value.is_empty() {
                info.icon = Some(value.to_owned());
            }
        } else if let Some(value) = line.strip_prefix("Battery Percentage:") {
            info.battery = parse_battery_percentage(value);
        }
    }
    info
}

/// Map a BlueZ icon name to the friendly device kind shown in Connections.
fn bluetooth_kind(icon: &str) -> &'static str {
    match icon.trim() {
        "audio-headphones" => "Audio",
        "input-keyboard" => "Keyboard",
        "input-mouse" => "Pointer",
        "phone" => "Phone",
        "computer" => "Computer",
        _ => "Other",
    }
}

/// Parse `upower -e` output (one device path per line).
fn parse_upower_device_paths(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("/org/freedesktop/UPower/devices/"))
        .map(str::to_owned)
        .collect()
}

/// Whether a UPower device path belongs to a Bluetooth MAC: paths encode
/// `bluetooth_A4_83_E7_...`, the MAC uses colons.
fn upower_path_matches_address(path: &str, address: &str) -> bool {
    let wanted = address.trim().to_ascii_uppercase().replace(':', "_");
    !wanted.is_empty()
        && path
            .trim_end_matches('/')
            .to_ascii_uppercase()
            .ends_with(&wanted)
}

/// Parse `percentage:` from `upower -i <device>` (e.g. `percentage: 72%`).
fn parse_upower_percentage(stdout: &str) -> Option<u8> {
    stdout.lines().find_map(|line| {
        let value = line.trim().strip_prefix("percentage:")?.trim();
        let value = value.trim_end_matches('%').trim();
        value
            .parse::<f32>()
            .ok()
            .map(|v| v.round().clamp(0.0, 100.0) as u8)
    })
}

/// Battery fallback for devices where BlueZ reports no `Battery Percentage`:
/// UPower exposes the same hardware as `bluetooth_<MAC>` devices.
fn upower_battery_for(address: &str, paths: &[String]) -> Option<u8> {
    let path = paths
        .iter()
        .find(|path| upower_path_matches_address(path, address))?;
    let output = run("upower", &["-i", path], None, QUICK_TIMEOUT).ok()?;
    if !output.success {
        return None;
    }
    parse_upower_percentage(&output.stdout)
}

pub fn read_bluetooth() -> BluetoothSnapshot {
    let Ok(show) = run("bluetoothctl", &["show"], None, BLUETOOTH_TIMEOUT) else {
        return BluetoothSnapshot::default();
    };
    if !show.success {
        return BluetoothSnapshot::default();
    }
    let powered = parse_bluetooth_show(&show.stdout).unwrap_or(false);
    let mut devices = Vec::new();
    if let Ok(list) = run("bluetoothctl", &["devices"], None, BLUETOOTH_TIMEOUT) {
        if list.success {
            // UPower paths fetched lazily, only if some device lacks a
            // BlueZ battery reading.
            let mut upower_paths: Option<Vec<String>> = None;
            for (address, listed_name) in parse_bluetooth_devices(&list.stdout) {
                let info = run("bluetoothctl", &["info", &address], None, BLUETOOTH_TIMEOUT)
                    .ok()
                    .filter(|output| output.success)
                    .map(|output| parse_bluetooth_info(&output.stdout))
                    .unwrap_or_default();
                let battery = match info.battery {
                    Some(battery) => Some(battery),
                    None => {
                        if upower_paths.is_none() {
                            upower_paths = Some(
                                run("upower", &["-e"], None, QUICK_TIMEOUT)
                                    .ok()
                                    .filter(|output| output.success)
                                    .map(|output| parse_upower_device_paths(&output.stdout))
                                    .unwrap_or_default(),
                            );
                        }
                        upower_battery_for(&address, upower_paths.as_deref().unwrap_or(&[]))
                    }
                };
                devices.push(BluetoothDeviceItem {
                    address,
                    name: info.name.unwrap_or(listed_name),
                    kind: bluetooth_kind(info.icon.as_deref().unwrap_or("")).to_owned(),
                    connected: info.connected,
                    battery,
                });
            }
        }
    }
    BluetoothSnapshot {
        available: true,
        powered,
        devices,
    }
}

pub fn set_bluetooth_power(on: bool) -> Result<(), String> {
    let output = run(
        "bluetoothctl",
        &["power", if on { "on" } else { "off" }],
        None,
        BLUETOOTH_TIMEOUT,
    )?;
    ensure_command(&output, "bluetoothctl power")
}

pub fn set_bluetooth_device(address: &str, connect: bool) -> Result<(), String> {
    let output = run(
        "bluetoothctl",
        &[if connect { "connect" } else { "disconnect" }, address],
        None,
        ACTION_TIMEOUT,
    )?;
    ensure_command(&output, "bluetoothctl")
}

// ---------------------------------------------------------------------------
// Wi-Fi (NetworkManager)
// ---------------------------------------------------------------------------

pub fn set_wifi_radio(on: bool) -> Result<(), String> {
    let output = run(
        "nmcli",
        &["radio", "wifi", if on { "on" } else { "off" }],
        None,
        QUICK_TIMEOUT,
    )?;
    ensure_command(&output, "nmcli radio wifi")
}

pub fn connect_wifi(ssid: &str) -> Result<(), String> {
    let output = run(
        "nmcli",
        &["device", "wifi", "connect", ssid],
        None,
        ACTION_TIMEOUT,
    )?;
    if output.success {
        return Ok(());
    }
    let text = output.diagnostic();
    let lower = text.to_ascii_lowercase();
    let needs_password = lower.contains("secrets were required")
        || lower.contains("password")
        || lower.contains("802-11-wireless-security")
        || lower.contains("psk");
    Err(if needs_password {
        format!("Wi-Fi password required for {ssid}: {text}")
    } else if text.is_empty() {
        format!("Could not connect to {ssid}")
    } else {
        format!("Could not connect to {ssid}: {text}")
    })
}

/// Connection types NetworkManager reports for VPNs (`nmcli -f TYPE`).
fn is_vpn_type(kind: &str) -> bool {
    let kind = kind.trim().to_ascii_lowercase();
    kind.contains("vpn") || kind.contains("wireguard") || kind.contains("openvpn")
}

/// Parse `nmcli -t -f NAME,TYPE,ACTIVE connection show`, keeping only VPNs.
/// Escaped colons in names (`Home\:VPN`) stay intact via the shared splitter.
fn parse_nmcli_vpn(stdout: &str) -> Vec<VpnConnectionItem> {
    let mut seen = std::collections::HashSet::new();
    let mut vpns = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts = crate::live::split_nmcli_fields(trimmed, 3);
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0].trim();
        let kind = parts[1].trim();
        if name.is_empty() || !is_vpn_type(kind) || !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        vpns.push(VpnConnectionItem {
            name: name.to_owned(),
            kind: kind.to_ascii_lowercase(),
            active: parts[2].trim() == "yes",
        });
    }
    vpns.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.name.cmp(&b.name)));
    vpns
}

pub fn read_vpn_connections() -> Vec<VpnConnectionItem> {
    let Ok(output) = run(
        "nmcli",
        &["-t", "-f", "NAME,TYPE,ACTIVE", "connection", "show"],
        None,
        QUICK_TIMEOUT,
    ) else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    parse_nmcli_vpn(&output.stdout)
}

pub fn set_vpn_connection(name: &str, active: bool) -> Result<(), String> {
    let output = run(
        "nmcli",
        &["connection", if active { "up" } else { "down" }, name],
        None,
        ACTION_TIMEOUT,
    )?;
    ensure_command(&output, "nmcli connection")
}

// ---------------------------------------------------------------------------
// PipeWire / WirePlumber
// ---------------------------------------------------------------------------

/// Remove the `│ ├─ └─` tree glyphs and indentation from a `wpctl status` line.
fn strip_tree(line: &str) -> &str {
    line.trim_start_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '│' | '├'
                    | '└'
                    | '─'
                    | '┬'
                    | '┴'
                    | '┼'
                    | '╰'
                    | '╭'
                    | '╮'
                    | '╯'
                    | '┌'
                    | '┐'
            )
    })
}

/// Parse one sink line such as `*   48. Built-in Audio Analog Stereo  [vol: 0.40]`.
fn parse_wpctl_sink_line(line: &str) -> Option<AudioDevice> {
    let line = line.trim_start();
    let is_default = line.starts_with('*');
    let line = line.trim_start_matches('*').trim_start();
    let (id, rest) = line.split_once('.')?;
    let id: u32 = id.trim().parse().ok()?;
    let rest = rest.trim();
    let (name, volume) = match rest.rfind("[vol:") {
        Some(index) => {
            let volume = rest[index + 5..]
                .split_whitespace()
                .next()
                .and_then(|token| token.trim_end_matches(']').parse::<f32>().ok());
            (rest[..index].trim(), volume)
        }
        None => (rest, None),
    };
    if name.is_empty() {
        return None;
    }
    Some(AudioDevice {
        id,
        name: name.to_owned(),
        is_default,
        volume: volume.unwrap_or(0.0),
        muted: false,
    })
}

/// Parse the `Audio → Sinks:` section of `wpctl status`; sources are never included.
fn parse_wpctl_sinks(stdout: &str) -> Vec<AudioDevice> {
    let mut in_sinks = false;
    let mut sinks = Vec::new();
    for line in stdout.lines() {
        let rest = strip_tree(line).trim_end();
        if rest.is_empty() {
            continue;
        }
        if rest.ends_with(':') {
            in_sinks = rest.eq_ignore_ascii_case("Sinks:");
            continue;
        }
        if !in_sinks {
            continue;
        }
        if let Some(sink) = parse_wpctl_sink_line(rest) {
            sinks.push(sink);
        }
    }
    sinks
}

pub fn read_wpctl_sinks() -> Vec<AudioDevice> {
    let Ok(status) = run("wpctl", &["status"], None, QUICK_TIMEOUT) else {
        return Vec::new();
    };
    if !status.success {
        return Vec::new();
    }
    let mut sinks = parse_wpctl_sinks(&status.stdout);
    if sinks.is_empty() {
        return sinks;
    }
    // `wpctl status` only shows per-node volume; overlay the live default
    // volume/mute so the master slider is truthful.
    if let Ok(volume) = run(
        "wpctl",
        &["get-volume", "@DEFAULT_AUDIO_SINK@"],
        None,
        QUICK_TIMEOUT,
    ) {
        if volume.success {
            if let Some((value, muted)) = parse_wpctl_volume(&volume.stdout) {
                if let Some(default) = sinks.iter_mut().find(|sink| sink.is_default) {
                    default.volume = value;
                    default.muted = muted;
                }
            }
        }
    }
    sinks
}

pub fn set_default_sink(id: u32) -> Result<(), String> {
    let id = id.to_string();
    let output = run("wpctl", &["set-default", &id], None, QUICK_TIMEOUT)?;
    ensure_command(&output, "wpctl set-default")
}

/// Parse `playerctl metadata --format '{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{position}}\t{{mpris:length}}'`.
fn parse_player_metadata(stdout: &str) -> Option<MediaPlayer> {
    let line = stdout.lines().find(|line| !line.trim().is_empty())?;
    let mut fields = line.splitn(6, '\t');
    let player = fields.next()?.trim();
    let status = fields.next()?.trim();
    let title = fields.next().unwrap_or("").trim();
    let artist = fields.next().unwrap_or("").trim();
    let position_us = fields
        .next()
        .and_then(|value| value.trim().parse::<u64>().ok());
    let duration_us = fields
        .next()
        .and_then(|value| value.trim().parse::<u64>().ok());
    if player.is_empty() {
        return None;
    }
    Some(MediaPlayer {
        bus_name: format!("org.mpris.MediaPlayer2.{player}"),
        identity: player.to_owned(),
        title: title.to_owned(),
        artist: artist.to_owned(),
        playing: status.eq_ignore_ascii_case("playing"),
        position_us,
        duration_us,
    })
}

/// Parse `pw-dump` JSON into per-application output streams.
///
/// Only `Stream/Output/Audio` nodes are kept: sinks, sources and WirePlumber
/// internals are filtered out. The display name is `application.name`, then
/// `media.name`, then `node.name`. Volume/mute come from the first `Props`
/// param's `channelVolumes[0]` / `mute`, clamped to 0.0..=1.0 (the mixer
/// never boosts past 100% per app).
fn parse_pw_dump_streams(json: &str) -> Vec<AppStream> {
    let Ok(serde_json::Value::Array(nodes)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    let mut streams = Vec::new();
    for node in &nodes {
        let info = node.get("info").and_then(|info| info.as_object());
        let Some(info) = info else { continue };
        let props = info.get("props").and_then(|props| props.as_object());
        let Some(props) = props else { continue };
        if props.get("media.class").and_then(|v| v.as_str()) != Some("Stream/Output/Audio") {
            continue;
        }
        let Some(id) = node.get("id").and_then(|v| v.as_u64()) else {
            continue;
        };
        let prop_str = |key: &str| {
            props
                .get(key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let name = prop_str("application.name")
            .or_else(|| prop_str("media.name"))
            .or_else(|| prop_str("node.name"))
            .unwrap_or("Audio stream")
            .to_owned();
        let stream_props = info
            .get("params")
            .and_then(|params| params.get("Props"))
            .and_then(|arr| arr.as_array())
            .and_then(|arr| arr.first())
            .and_then(|first| first.as_object());
        let (volume, muted) = match stream_props {
            Some(params) => {
                let volume = params
                    .get("channelVolumes")
                    .and_then(|v| v.as_array())
                    .and_then(|channels| channels.first())
                    .and_then(|v| v.as_f64())
                    .map(|v| (v as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                let muted = params
                    .get("mute")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                (volume, muted)
            }
            None => (0.0, false),
        };
        streams.push(AppStream {
            id: id as u32,
            name,
            volume,
            muted,
        });
    }
    streams.sort_by_key(|s| s.id);
    streams
}

/// Parse one `wpctl status` sink-input line such as `*   60. Firefox`.
fn parse_wpctl_stream_line(line: &str) -> Option<(u32, String)> {
    let line = line.trim_start().trim_start_matches('*').trim_start();
    let (id, rest) = line.split_once('.')?;
    let id: u32 = id.trim().parse().ok()?;
    let name = rest.split('[').next().unwrap_or(rest).trim();
    if name.is_empty() {
        return None;
    }
    Some((id, name.to_owned()))
}

/// Parse the `Audio → Sink Inputs:` section of `wpctl status`.
fn parse_wpctl_streams(stdout: &str) -> Vec<(u32, String)> {
    let mut in_inputs = false;
    let mut streams = Vec::new();
    for line in stdout.lines() {
        let rest = strip_tree(line).trim_end();
        if rest.is_empty() {
            continue;
        }
        if rest.ends_with(':') {
            in_inputs = rest.eq_ignore_ascii_case("Sink Inputs:");
            continue;
        }
        if in_inputs {
            if let Some(stream) = parse_wpctl_stream_line(rest) {
                streams.push(stream);
            }
        }
    }
    streams
}

/// Live per-application streams: `pw-dump` first, `wpctl status` (enriched
/// with `wpctl get-volume <id>`) when PipeWire's dump is unavailable.
pub fn read_app_streams() -> Vec<AppStream> {
    if let Ok(output) = run("pw-dump", &[], None, QUICK_TIMEOUT) {
        if output.success {
            let streams = parse_pw_dump_streams(&output.stdout);
            if !streams.is_empty() {
                return streams;
            }
        }
    }
    let Ok(status) = run("wpctl", &["status"], None, QUICK_TIMEOUT) else {
        return Vec::new();
    };
    if !status.success {
        return Vec::new();
    }
    parse_wpctl_streams(&status.stdout)
        .into_iter()
        .map(|(id, name)| {
            let (volume, muted) = run(
                "wpctl",
                &["get-volume", &id.to_string()],
                None,
                QUICK_TIMEOUT,
            )
            .ok()
            .filter(|output| output.success)
            .and_then(|output| parse_wpctl_volume(&output.stdout))
            .map(|(value, muted)| (value.clamp(0.0, 1.0), muted))
            .unwrap_or((0.0, false));
            AppStream {
                id,
                name,
                volume,
                muted,
            }
        })
        .collect()
}

pub fn read_player() -> Option<MediaPlayer> {
    let output = run(
        "playerctl",
        &[
            "metadata",
            "--format",
            "{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{position}}\t{{mpris:length}}",
        ],
        None,
        QUICK_TIMEOUT,
    )
    .ok()?;
    if !output.success {
        return None;
    }
    parse_player_metadata(&output.stdout)
}

// ---------------------------------------------------------------------------
// Power profiles
// ---------------------------------------------------------------------------

fn parse_power_profile(raw: &str) -> Option<PowerProfileKind> {
    PowerProfileKind::from_daemon_name(raw)
}

pub fn read_power_profile() -> Option<PowerProfileKind> {
    let output = run("powerprofilesctl", &["get"], None, QUICK_TIMEOUT).ok()?;
    if !output.success {
        return None;
    }
    parse_power_profile(&output.stdout)
}

/// Write `pct` to a charge-threshold file directly (never via sudo). Caller
/// checks writability first and surfaces permission errors honestly.
fn write_charge_limit_to(path: &std::path::Path, pct: u8) -> Result<(), String> {
    std::fs::write(path, format!("{pct}\n")).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn set_charge_limit(pct: u8) -> Result<(), String> {
    let path = crate::live::find_charge_limit_path(std::path::Path::new("/sys/class/power_supply"))
        .ok_or_else(|| "No battery charge limit control found".to_owned())?;
    write_charge_limit_to(&path, pct)
}

pub fn set_power_profile(profile: PowerProfileKind) -> Result<(), String> {
    let output = run(
        "powerprofilesctl",
        &["set", profile.daemon_name()],
        None,
        QUICK_TIMEOUT,
    )?;
    ensure_command(&output, "powerprofilesctl set")
}

// ---------------------------------------------------------------------------
// Clipboard
// ---------------------------------------------------------------------------

/// Keep a non-blank selection, capped in characters so UTF-8 stays valid.
fn clipboard_entry(text: &str) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    Some(text.chars().take(CLIPBOARD_LIMIT).collect())
}

pub fn read_clipboard() -> Option<String> {
    let output = run("wl-paste", &["--no-newline"], None, QUICK_TIMEOUT).ok()?;
    if !output.success {
        return None;
    }
    clipboard_entry(&output.stdout)
}

pub fn write_clipboard(text: &str) -> Result<(), String> {
    // wl-copy forks a daemon that owns the selection: never capture its pipes.
    run_quiet("wl-copy", &[], Some(text), QUICK_TIMEOUT)
}

/// Largest clipboard PNG kept in history.
const CLIPBOARD_IMAGE_LIMIT: usize = 8 * 1024 * 1024;

/// Read a PNG from the selection when one is offered (`image/png` in
/// `wl-paste --list-types`). Bounded; `None` for text selections, other
/// image types, oversized or unreadable selections.
pub fn read_clipboard_image() -> Option<Vec<u8>> {
    let types = run("wl-paste", &["--list-types"], None, QUICK_TIMEOUT).ok()?;
    if !types.success {
        return None;
    }
    if !types
        .stdout
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case("image/png"))
    {
        return None;
    }
    let (success, bytes, _stderr) = run_bytes(
        "wl-paste",
        &["--type", "image/png", "--no-newline"],
        None,
        QUICK_TIMEOUT,
    )
    .ok()?;
    if !success || bytes.is_empty() || bytes.len() > CLIPBOARD_IMAGE_LIMIT {
        return None;
    }
    Some(bytes)
}

/// Copy PNG bytes back to the selection as `image/png`.
pub fn write_clipboard_image(bytes: &[u8]) -> Result<(), String> {
    run_quiet_bytes(
        "wl-copy",
        &["--type", "image/png"],
        Some(bytes),
        QUICK_TIMEOUT,
    )
}

/// Copy a stored clipboard PNG file back to the selection.
pub fn write_clipboard_image_path(path: &std::path::Path) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    write_clipboard_image(&bytes)
}

/// `(width, height)` from a PNG's IHDR chunk, validating the signature.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[0..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let be32 =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let (width, height) = (be32(16), be32(20));
    (width > 0 && height > 0).then_some((width, height))
}

/// FNV-1a 64-bit hash for stable cache/commit file names.
pub(crate) fn stable_hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Persist the clipboard-history opt-in and retention window.
pub fn persist_clipboard_history(
    enabled: bool,
    retention: hyprlume_services::config::ClipboardRetention,
) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.services.clipboard_history = enabled;
    config.preferences.services.clipboard_retention = retention;
    config
        .validate()
        .map_err(|error| format!("Invalid clipboard preferences: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

// ---------------------------------------------------------------------------
// Removable drives (lsblk + UDisks2)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct LsblkOutput {
    #[serde(default)]
    blockdevices: Vec<LsblkNode>,
}

#[derive(Debug, Deserialize)]
struct LsblkNode {
    #[serde(default)]
    name: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    size: Option<serde_json::Value>,
    #[serde(default)]
    mountpoint: Option<String>,
    #[serde(default)]
    rm: Option<serde_json::Value>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    children: Vec<LsblkNode>,
}

fn json_u64(value: &Option<serde_json::Value>) -> Option<u64> {
    match value.as_ref()? {
        serde_json::Value::Number(number) => number.as_u64(),
        serde_json::Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn json_flag(value: &Option<serde_json::Value>) -> bool {
    match value {
        Some(serde_json::Value::Bool(flag)) => *flag,
        Some(serde_json::Value::Number(number)) => number.as_u64().is_some_and(|n| n != 0),
        Some(serde_json::Value::String(text)) => matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        ),
        _ => false,
    }
}

/// Decimal (SI) size label matching how drive vendors print capacity.
fn humanize_size(bytes: u64) -> String {
    const UNIT: f64 = 1000.0;
    let value = bytes as f64;
    if value >= UNIT * UNIT * UNIT * UNIT {
        format!("{:.1} TB", value / (UNIT * UNIT * UNIT * UNIT))
    } else if value >= UNIT * UNIT * UNIT {
        format!("{:.1} GB", value / (UNIT * UNIT * UNIT))
    } else if value >= UNIT * UNIT {
        format!("{:.0} MB", value / (UNIT * UNIT))
    } else if value >= UNIT {
        format!("{:.0} KB", value / UNIT)
    } else {
        format!("{bytes} B")
    }
}

fn collect_drives(node: &LsblkNode, drives: &mut Vec<RemovableDriveItem>) {
    let kind = node.kind.as_deref().unwrap_or("");
    let mounted = node
        .mountpoint
        .as_deref()
        .is_some_and(|mountpoint| !mountpoint.trim().is_empty());
    // A removable disk with partitions is represented by its partitions: the
    // whole-disk row would duplicate the same volume and cannot be mounted.
    let is_mountable = match kind {
        "part" => true,
        "disk" => node.children.is_empty(),
        _ => false,
    };
    if json_flag(&node.rm) && is_mountable && !node.name.is_empty() {
        let label = node
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .unwrap_or(&node.name)
            .to_owned();
        let capacity = json_u64(&node.size);
        let size_label = match capacity {
            Some(size) => format!(
                "{} · {}",
                humanize_size(size),
                if mounted { "Mounted" } else { "Ready" }
            ),
            None => {
                if mounted {
                    "Mounted".to_owned()
                } else {
                    "Ready".to_owned()
                }
            }
        };
        drives.push(RemovableDriveItem {
            id: node.name.clone(),
            label,
            size_label,
            mounted,
        });
    }
    for child in &node.children {
        collect_drives(child, drives);
    }
}

fn parse_lsblk_drives(json: &str) -> Vec<RemovableDriveItem> {
    let Ok(parsed) = serde_json::from_str::<LsblkOutput>(json) else {
        return Vec::new();
    };
    let mut drives = Vec::new();
    for node in &parsed.blockdevices {
        collect_drives(node, &mut drives);
    }
    drives
}

pub fn read_removable_drives() -> Vec<RemovableDriveItem> {
    let Ok(output) = run(
        "lsblk",
        &["-J", "-b", "-o", "NAME,LABEL,SIZE,MOUNTPOINT,RM,TYPE"],
        None,
        QUICK_TIMEOUT,
    ) else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    parse_lsblk_drives(&output.stdout)
}

fn device_path(device: &str) -> String {
    if device.starts_with("/dev/") {
        device.to_owned()
    } else {
        format!("/dev/{device}")
    }
}

pub fn mount_drive(device: &str) -> Result<(), String> {
    let path = device_path(device);
    let output = run("udisksctl", &["mount", "-b", &path], None, ACTION_TIMEOUT)?;
    ensure_command(&output, "udisksctl mount")
}

pub fn unmount_drive(device: &str) -> Result<(), String> {
    let path = device_path(device);
    let output = run("udisksctl", &["unmount", "-b", &path], None, ACTION_TIMEOUT)?;
    ensure_command(&output, "udisksctl unmount")
}

// ---------------------------------------------------------------------------
// Wallpaper
// ---------------------------------------------------------------------------

/// Wallpaper shipped with the session, used when none is configured.
pub const DEFAULT_WALLPAPER: &str = "/usr/share/hyprlume/backgrounds/caldera.jpg";

fn is_wallpaper_image(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp"
            )
        })
}

/// Images offered by `>wall`, dedicated wallpaper folders first. Only those
/// folders are searched a level deep; `~/Pictures` itself contributes loose
/// files only, so screenshots and photo albums never show up. Bounded so a
/// huge folder cannot stall a keystroke.
pub fn wallpaper_candidates() -> Vec<std::path::PathBuf> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let mut roots: Vec<(std::path::PathBuf, bool)> = Vec::new();
    if let Some(home) = &home {
        for rel in [
            "Pictures/Wallpapers",
            "Pictures/wallpapers",
            ".local/share/backgrounds",
        ] {
            roots.push((home.join(rel), true));
        }
    }
    roots.push(("/usr/share/hyprlume/backgrounds".into(), false));
    roots.push(("/usr/share/backgrounds".into(), true));
    if let Some(home) = &home {
        roots.push((home.join("Pictures"), false));
    }
    scan_wallpaper_roots(roots)
}

/// Images offered by the wallpaper picker: the folders configured in
/// `[preferences.desktop] wallpaper_folders` when set (searched a level
/// deep, after the shipped backgrounds), else the `>wall` defaults.
pub fn wallpaper_candidates_configured() -> Vec<std::path::PathBuf> {
    let folders: Vec<String> = Config::load(None)
        .map(|config| config.preferences.desktop.wallpaper_folders.clone())
        .unwrap_or_default();
    let folders: Vec<std::path::PathBuf> = folders
        .iter()
        .filter(|folder| !folder.is_empty())
        .map(std::path::PathBuf::from)
        .collect();
    if folders.is_empty() {
        return wallpaper_candidates();
    }
    let mut roots: Vec<(std::path::PathBuf, bool)> =
        vec![("/usr/share/hyprlume/backgrounds".into(), false)];
    roots.extend(folders.into_iter().map(|folder| (folder, true)));
    roots.push(("/usr/share/backgrounds".into(), true));
    scan_wallpaper_roots(roots)
}

/// The wallpaper after `current` in rotation order, wrapping at the end.
/// An unknown current wallpaper starts at the first candidate.
pub fn next_in_rotation(
    candidates: &[std::path::PathBuf],
    current: &str,
) -> Option<std::path::PathBuf> {
    if candidates.is_empty() {
        return None;
    }
    let index = candidates
        .iter()
        .position(|path| path.to_string_lossy() == current)
        .map(|index| (index + 1) % candidates.len())
        .unwrap_or(0);
    candidates.get(index).cloned()
}

/// The next wallpaper to rotate to, from the configured folders.
pub fn next_wallpaper_after(current: &str) -> Option<std::path::PathBuf> {
    next_in_rotation(&wallpaper_candidates_configured(), current)
}

/// Rotation interval from config, or `None` when rotation is off.
pub fn rotation_interval() -> Option<Duration> {
    let minutes = Config::load(None)
        .ok()?
        .preferences
        .desktop
        .wallpaper_rotation_minutes;
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
}

/// Persist the rotation interval (0 = off) to the desktop preferences.
pub fn persist_wallpaper_rotation(minutes: u32) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.desktop.wallpaper_rotation_minutes = minutes;
    config
        .validate()
        .map_err(|error| format!("Invalid rotation: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

/// Cache file for a candidate's picker thumbnail: a stable hash of the
/// source path inside `data_dir()/wallpaper-thumbs/`, so regenerated
/// thumbnails land in the same place and stale ones are overwritten.
pub fn thumbnail_cache_path(source: &std::path::Path) -> std::path::PathBuf {
    let hash = stable_hash(source.to_string_lossy().as_bytes());
    hyprlume_services::config::data_dir()
        .join("wallpaper-thumbs")
        .join(format!("{hash:016x}.png"))
}

/// Decode (off the UI thread) and cache a preview for `source`, reusing the
/// cached file when one already exists. Returns the thumbnail path.
pub fn make_thumbnail(source: &std::path::Path) -> Option<std::path::PathBuf> {
    let target = thumbnail_cache_path(source);
    if target.exists() {
        return Some(target);
    }
    let png = hyprlume_ui::palette::thumbnail_png(source, 480)?;
    let parent = target.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    let temporary = parent.join(format!(".{}-{}.tmp", std::process::id(), {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }));
    std::fs::write(&temporary, png).ok()?;
    std::fs::rename(&temporary, &target).ok()?;
    Some(target)
}

/// Thumbnails for every candidate that decodes, in candidate order.
/// Blocking (directory scans + image decode): background thread only.
pub fn wallpaper_thumbnails(
    candidates: &[std::path::PathBuf],
) -> std::collections::BTreeMap<std::path::PathBuf, std::path::PathBuf> {
    candidates
        .iter()
        .filter_map(|candidate| make_thumbnail(candidate).map(|thumb| (candidate.clone(), thumb)))
        .collect()
}

fn scan_wallpaper_roots(roots: Vec<(std::path::PathBuf, bool)>) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for (root, recurse) in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut here = Vec::new();
        for entry in entries.flatten().take(512) {
            let path = entry.path();
            if path.is_dir() {
                if recurse {
                    if let Ok(inner) = std::fs::read_dir(&path) {
                        here.extend(inner.flatten().take(256).map(|e| e.path()));
                    }
                }
            } else {
                here.push(path);
            }
        }
        here.retain(|p| {
            is_wallpaper_image(p)
                && !p.file_name().is_some_and(|n| {
                    n.to_string_lossy()
                        .to_ascii_lowercase()
                        .contains("screenshot")
                })
        });
        here.sort_by_key(|p| p.file_name().map(|n| n.to_ascii_lowercase()));
        for path in here {
            if !found.contains(&path) {
                found.push(path);
            }
        }
    }
    found
}

/// Wallpaper path from the user's config, or the session default.
pub fn configured_wallpaper() -> String {
    Config::load(None)
        .ok()
        .map(|config| config.preferences.desktop.wallpaper)
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| DEFAULT_WALLPAPER.to_owned())
}

/// Show `path` with swaybg. The new instance starts before the old ones are
/// stopped, so the desktop never flashes empty.
pub fn apply_wallpaper(path: &str) -> Result<(), String> {
    let previous: Vec<String> = Command::new("pgrep")
        .args(["-x", "swaybg"])
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut command = Command::new("swaybg");
    command
        .args(["-m", "fill", "-i", path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start swaybg: {error}"))?;
    // Reap it when a later wallpaper replaces it, so no zombie is left behind.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    // Give the new swaybg time to paint before the old one goes, so the switch
    // never flashes the backdrop. Done off-thread: this used to block shell
    // startup (and `>wall`) for the whole 400 ms.
    if !previous.is_empty() {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let _ = Command::new("kill").args(&previous).status();
        });
    }
    Ok(())
}

/// Persist the chosen wallpaper to `~/.config/hyprlume/config.toml`.
pub fn persist_wallpaper(path: &str) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.desktop.wallpaper = path.to_owned();
    config
        .validate()
        .map_err(|error| format!("Invalid wallpaper: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

// ---------------------------------------------------------------------------
// Night Light (wlsunset / gammastep)
// ---------------------------------------------------------------------------

/// Gamma tool driving the Night Light tile, in preference order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NightLightTool {
    WlSunset,
    GammaStep,
}

impl NightLightTool {
    pub const fn program(self) -> &'static str {
        match self {
            Self::WlSunset => "wlsunset",
            Self::GammaStep => "gammastep",
        }
    }
}

/// Is `path` an executable regular file? (PATH probe without shelling out.)
fn is_executable_file(path: &std::path::Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// First installed gamma tool on `PATH`, preferring `wlsunset` (it honours
/// fixed sunset/sunrise times; `gammastep` needs a location/config for them).
pub fn night_light_tool() -> Option<NightLightTool> {
    night_light_tool_in(std::env::var_os("PATH").as_deref(), |dir, program| {
        is_executable_file(&dir.join(program))
    })
}

fn night_light_tool_in(
    path_var: Option<&std::ffi::OsStr>,
    mut exists: impl FnMut(&std::path::Path, &str) -> bool,
) -> Option<NightLightTool> {
    let path_var = path_var?;
    for tool in [NightLightTool::WlSunset, NightLightTool::GammaStep] {
        for dir in std::env::split_paths(path_var) {
            if exists(&dir, tool.program()) {
                return Some(tool);
            }
        }
    }
    None
}

/// Command line for the scheduled daemon. `wlsunset -s/-S` take the fixed
/// config times; `gammastep` takes only temperatures on the CLI (custom
/// times need its config file), so its schedule falls back to its default.
pub fn night_light_args(tool: NightLightTool, schedule: &NightLight) -> Vec<String> {
    match tool {
        NightLightTool::WlSunset => vec![
            "-s".into(),
            schedule.sunrise.clone(),
            "-S".into(),
            schedule.sunset.clone(),
            "-t".into(),
            schedule.temperature.to_string(),
            "-T".into(),
            "6500".into(),
        ],
        NightLightTool::GammaStep => vec![
            "-O".into(),
            schedule.temperature.to_string(),
            "-P".into(),
            "6500".into(),
        ],
    }
}

/// Start the gamma daemon, returning the child the model must keep alive.
/// The child runs in its own process group so stopping it never signals the
/// shell; callers keep the handle and terminate it on toggle-off.
pub fn start_night_light(tool: NightLightTool, schedule: &NightLight) -> Result<Child, String> {
    let mut command = Command::new(tool.program());
    command
        .args(night_light_args(tool, schedule))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .spawn()
        .map_err(|error| format!("{}: {error}", tool.program()))
}

/// `systemd-inhibit` argv holding idle+sleep inhibition while `sleep` runs.
pub fn keep_awake_args() -> Vec<String> {
    [
        "--what=idle:sleep",
        "--who=hyprlume-shell",
        "--why=Keep awake",
        "--",
        "sleep",
        "infinity",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Hold idle/sleep inhibition for as long as the returned child lives. The
/// `Child` MUST be kept by the caller and terminated on toggle-off — unlike
/// fire-and-forget helpers this one is deliberately not reaped early.
pub fn start_keep_awake() -> Result<Child, String> {
    let mut command = Command::new("systemd-inhibit");
    command
        .args(keep_awake_args())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .spawn()
        .map_err(|error| format!("systemd-inhibit: {error}"))
}

/// Kill a long-lived helper child and reap it. Off-the-UI-thread work only.
/// Helpers run in their own process group, so signal the group first: that
/// also stops grandchildren (e.g. `sleep infinity` under `systemd-inhibit`)
/// instead of orphaning them.
pub fn terminate_child(mut child: Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

// ---------------------------------------------------------------------------
// Settings persistence
// ---------------------------------------------------------------------------

/// Persist one appearance change to `~/.config/hyprlume/config.toml`.
pub fn persist_appearance(
    accent: Accent,
    reduced_effects: bool,
    high_contrast: bool,
    scale: f32,
) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    let appearance = &mut config.preferences.appearance;
    appearance.accent = accent;
    appearance.reduced_effects = reduced_effects;
    appearance.high_contrast = high_contrast;
    appearance.scale = scale;
    config
        .validate()
        .map_err(|error| format!("Invalid appearance: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

/// `gsettings` color-scheme value for the mode (`prefer-dark`/`default`).
pub fn color_scheme_value(dark: bool) -> &'static str {
    if dark {
        "prefer-dark"
    } else {
        "default"
    }
}

/// GTK theme name carrying the mode variant, when the configured theme
/// already encodes one (`Adwaita:dark`, `Yaru-dark`). A bare name is left
/// alone: appending `-dark` to a theme without that variant would point GTK
/// at a missing theme, while `color-scheme` still reaches portal-aware apps.
pub fn gtk_theme_for_mode(dark: bool, configured: &str) -> Option<String> {
    let configured = configured.trim();
    if configured.is_empty() {
        return None;
    }
    let variant = if dark { "dark" } else { "light" };
    if let Some((base, _)) = configured.split_once(':') {
        return Some(format!("{base}:{variant}"));
    }
    for suffix in ["-dark", "-light"] {
        if let Some(base) = configured.strip_suffix(suffix) {
            return Some(
                if suffix == "-dark" && dark || suffix == "-light" && !dark {
                    configured.to_owned()
                } else {
                    format!("{base}-{variant}")
                },
            );
        }
    }
    None
}

/// Full `gsettings set …` argv lists for syncing GTK/Qt/portal apps to the
/// shell mode. Pure so the command shape is testable without gsettings.
pub fn app_color_gsettings_commands(dark: bool, gtk_theme: &str) -> Vec<Vec<String>> {
    let mut commands = vec![vec![
        "set".into(),
        "org.gnome.desktop.interface".into(),
        "color-scheme".into(),
        color_scheme_value(dark).into(),
    ]];
    if let Some(theme) = gtk_theme_for_mode(dark, gtk_theme) {
        commands.push(vec![
            "set".into(),
            "org.gnome.desktop.interface".into(),
            "gtk-theme".into(),
            theme,
        ]);
    }
    commands
}

/// Persist dark/light as `appearance.app_color` (which also feeds the
/// appearance portal), then mirror it into `gsettings` for GTK/Qt apps.
/// The config write happens first; a `gsettings` failure is still reported
/// so the caller can revert the optimistic shell flip honestly.
pub fn persist_dark_mode(dark: bool) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.appearance.app_color = if dark {
        AppColor::Dark
    } else {
        AppColor::Light
    };
    config
        .validate()
        .map_err(|error| format!("Invalid appearance: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))?;

    let gtk_theme = config.preferences.desktop.gtk_theme.clone();
    for argv in app_color_gsettings_commands(dark, &gtk_theme) {
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        let output = run("gsettings", &args, None, QUICK_TIMEOUT)?;
        ensure_command(&output, "gsettings set")?;
    }
    Ok(())
}

/// Persist the Control Center tile list (visibility and order).
pub fn persist_control_center(tiles: Vec<CcTile>) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.control_center.tiles = tiles;
    config
        .validate()
        .map_err(|error| format!("Invalid control center: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

/// Persist the app-theme export opt-in (`export_app_theme`).
pub fn persist_app_theme_export(enabled: bool) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.desktop.export_app_theme = enabled;
    config
        .validate()
        .map_err(|error| format!("Invalid opt-in: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

/// Persist the keyboard/pointer preferences (`[preferences.input]`).
pub fn persist_input(input: hyprlume_services::config::Input) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.input = input;
    config
        .validate()
        .map_err(|error| format!("Invalid input preferences: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

// ---------------------------------------------------------------------------
// Settings backup (export / import ~/.config/hyprlume as .tar.gz)
// ---------------------------------------------------------------------------

/// Well-known backup location: `~/Downloads/hyprlume-settings.tar.gz`.
pub fn settings_archive_path() -> std::path::PathBuf {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    home.join("Downloads/hyprlume-settings.tar.gz")
}

/// Validate the plain `tar -tzf` listing before any extraction: every entry
/// must live under a top-level `hyprlume/` directory, with no absolute
/// paths and no `..` components that could escape the config home.
pub fn validate_archive_names(listing: &str) -> Result<(), String> {
    let mut any = false;
    for line in listing.lines() {
        let entry = line.trim();
        if entry.is_empty() {
            continue;
        }
        any = true;
        if entry.starts_with('/') || entry.starts_with('\\') {
            return Err(format!("archive entry escapes the config folder: {entry}"));
        }
        let mut components = entry.split('/');
        if components.next() != Some("hyprlume") {
            return Err(format!("archive entry is outside hyprlume/: {entry}"));
        }
        if entry.split('/').any(|part| part == "..") {
            return Err(format!("archive entry escapes the config folder: {entry}"));
        }
    }
    if any {
        Ok(())
    } else {
        Err("archive is empty".into())
    }
}

/// True when a verbose `tar -tvzf` listing contains symlink/hardlink
/// entries, which could point outside the extraction directory.
pub fn archive_has_link_entries(verbose_listing: &str) -> bool {
    verbose_listing
        .lines()
        .any(|line| matches!(line.chars().next(), Some('l' | 'h')))
}

/// Export `~/.config/hyprlume` to the well-known archive path. Blocking
/// (tar subprocess): background thread only.
pub fn export_settings() -> Result<std::path::PathBuf, String> {
    let config_home = hyprlume_services::config::config_dir();
    let source = config_home.join("hyprlume");
    if !source.exists() {
        return Err("No settings folder to export yet (setup creates it on first change)".into());
    }
    let archive = settings_archive_path();
    if let Some(parent) = archive.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let output = run(
        "tar",
        &[
            "-czf",
            &archive.to_string_lossy(),
            "-C",
            &config_home.to_string_lossy(),
            "hyprlume",
        ],
        None,
        ACTION_TIMEOUT,
    )?;
    if output.success {
        Ok(archive)
    } else {
        Err(format!("tar export failed: {}", output.diagnostic()))
    }
}

/// Import the well-known archive after validating its listing. The current
/// settings folder is moved aside first and restored if extraction fails;
/// on success its backup path is returned. Blocking: background only.
pub fn import_settings() -> Result<std::path::PathBuf, String> {
    let archive = settings_archive_path();
    if !archive.exists() {
        return Err(format!(
            "No backup found at {} — export settings first",
            archive.display()
        ));
    }
    let names = run(
        "tar",
        &["-tzf", &archive.to_string_lossy()],
        None,
        QUICK_TIMEOUT,
    )?;
    if !names.success {
        return Err(format!("could not read archive: {}", names.diagnostic()));
    }
    validate_archive_names(&names.stdout)?;
    let verbose = run(
        "tar",
        &["-tvzf", &archive.to_string_lossy()],
        None,
        QUICK_TIMEOUT,
    )?;
    if archive_has_link_entries(&verbose.stdout) {
        return Err("archive contains symlinks and was rejected".into());
    }
    let config_home = hyprlume_services::config::config_dir();
    std::fs::create_dir_all(&config_home)
        .map_err(|error| format!("create {}: {error}", config_home.display()))?;
    let current = config_home.join("hyprlume");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup = config_home.join(format!("hyprlume-backup-{stamp}"));
    let had_current = current.exists();
    if had_current {
        std::fs::rename(&current, &backup)
            .map_err(|error| format!("back up current settings: {error}"))?;
    }
    let extract = run(
        "tar",
        &[
            "-xzf",
            &archive.to_string_lossy(),
            "-C",
            &config_home.to_string_lossy(),
        ],
        None,
        ACTION_TIMEOUT,
    );
    match extract {
        Ok(output) if output.success => Ok(if had_current {
            backup.clone()
        } else {
            config_home
        }),
        Ok(output) => Err(format!("tar import failed: {}", output.diagnostic())),
        Err(error) => Err(error),
    }
    .inspect_err(|_error| {
        // Restore the previous settings so a failed import never leaves
        // the user without a configuration.
        if had_current && backup.exists() {
            let _ = std::fs::remove_dir_all(&current);
            let _ = std::fs::rename(&backup, &current);
        }
    })
}

/// Persist the top bar's module layout.
pub fn persist_bar(bar: hyprlume_services::config::Bar) -> Result<(), String> {
    let mut config = Config::load(None).map_err(|error| format!("Load config: {error}"))?;
    config.preferences.bar = bar;
    config
        .validate()
        .map_err(|error| format!("Invalid bar layout: {error}"))?;
    config
        .save()
        .map_err(|error| format!("Save config: {error}"))
}

/// Open a terminal running the system upgrade; it waits for Enter at the end
/// so the result stays readable.
pub fn run_upgrade_in_terminal() -> Result<(), String> {
    let upgrade = crate::updates::upgrade_command().join(" ");
    let script = format!("{upgrade}; echo; read -r -p 'Done. Press Enter to close.' _");
    let terminal = std::env::var("TERMINAL").ok();
    let argv = hyprlume_services::desktop::terminal_argv(
        terminal.as_deref(),
        &["sh".to_owned(), "-c".to_owned(), script],
    );
    if argv.first().map(String::as_str) == Some("sh") {
        return Err("No terminal emulator found (set $TERMINAL)".to_owned());
    }
    let (program, args) = argv.split_first().ok_or("no terminal found")?;
    hyprlume_services::process::spawn_reaped(Command::new(program).args(args))
        .map(|_| ())
        .map_err(|error| format!("{program}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bluetooth_show_powered_state() {
        let show = "\
Controller 00:1A:7D:DA:71:13 (public)
\tManufacturer: 0x000d
\tPowered: yes
\tDiscoverable: no
";
        assert_eq!(parse_bluetooth_show(show), Some(true));
        assert_eq!(parse_bluetooth_show("\tPowered: no\n"), Some(false));
        assert_eq!(parse_bluetooth_show("Controller only"), None);
    }

    #[test]
    fn parses_and_deduplicates_bluetooth_devices() {
        let devices = parse_bluetooth_devices(
            "\
Device A4:83:E7:20:11:09 AirPods Pro
Device D8:3A:DD:91:44:12 Keychron Q1 Pro
Device a4:83:e7:20:11:09 AirPods Pro (duplicate)
Device F0:99:19:02:88:3A
",
        );
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].0, "A4:83:E7:20:11:09");
        assert_eq!(devices[0].1, "AirPods Pro");
        assert_eq!(devices[1].1, "Keychron Q1 Pro");
        assert_eq!(devices[2].1, "");
    }

    #[test]
    fn parses_bluetooth_info_battery_icon_and_connection() {
        let info = parse_bluetooth_info(
            "\
Device A4:83:E7:20:11:09 (public)
\tName: AirPods Pro
\tIcon: audio-headphones
\tConnected: yes
\tBattery Percentage: 0x56 (86)
",
        );
        assert!(info.connected);
        assert_eq!(info.name.as_deref(), Some("AirPods Pro"));
        assert_eq!(info.icon.as_deref(), Some("audio-headphones"));
        assert_eq!(info.battery, Some(86));

        // Older BlueZ prints only the hex value; missing fields stay default.
        let hex_only = parse_bluetooth_info("\tBattery Percentage: 0x4a\n");
        assert_eq!(hex_only.battery, Some(74));
        assert!(!hex_only.connected);
        assert_eq!(hex_only.name, None);
        assert_eq!(parse_battery_percentage("not a number"), None);
    }

    #[test]
    fn parses_upower_bluetooth_battery_fallback() {
        let paths = parse_upower_device_paths(
            "/org/freedesktop/UPower/devices/DisplayDevice\n\
             /org/freedesktop/UPower/devices/bluetooth_A4_83_E7_20_11_09\n\
             /org/freedesktop/UPower/devices/battery_BAT0\n\
             not-a-path\n",
        );
        assert_eq!(paths.len(), 3);
        assert!(upower_path_matches_address(&paths[1], "A4:83:E7:20:11:09"));
        assert!(upower_path_matches_address(&paths[1], "a4:83:e7:20:11:09"));
        assert!(!upower_path_matches_address(&paths[1], "D8:3A:DD:91:44:12"));
        assert!(!upower_path_matches_address(&paths[2], ""));

        let info = "\
  native-path:          A4-83-E7-20-11-09
  percentage:           72%
  state:                discharging
";
        assert_eq!(parse_upower_percentage(info), Some(72));
        assert_eq!(parse_upower_percentage("percentage: 33.6%\n"), Some(34));
        assert_eq!(parse_upower_percentage("no battery here"), None);
    }

    #[test]
    fn maps_bluetooth_icons_to_friendly_kinds() {
        assert_eq!(bluetooth_kind("audio-headphones"), "Audio");
        assert_eq!(bluetooth_kind("input-keyboard"), "Keyboard");
        assert_eq!(bluetooth_kind("input-mouse"), "Pointer");
        assert_eq!(bluetooth_kind("phone"), "Phone");
        assert_eq!(bluetooth_kind("computer"), "Computer");
        assert_eq!(bluetooth_kind("printer"), "Other");
        assert_eq!(bluetooth_kind(""), "Other");
    }

    #[test]
    fn parses_nmcli_vpn_connections_and_skips_plain_networks() {
        let raw = "\
Caldera VPN:wireguard:yes
Office:openvpn:no
Wired connection 1:802-3-ethernet:yes
Home\\:VPN:vpn:no
caldera vpn:wireguard:no
Home wifi:802-11-wireless:yes
";
        let vpns = parse_nmcli_vpn(raw);
        // Active first; ethernet/wifi skipped; duplicate name (any case) dropped.
        assert_eq!(vpns.len(), 3);
        assert_eq!(vpns[0].name, "Caldera VPN");
        assert!(vpns[0].active);
        assert_eq!(vpns[0].kind, "wireguard");
        assert!(vpns.iter().any(|v| v.name == "Home:VPN" && !v.active));
        assert!(vpns.iter().any(|v| v.name == "Office"));
        assert!(is_vpn_type("WireGuard"));
        assert!(!is_vpn_type("802-3-ethernet"));
        assert!(parse_nmcli_vpn("").is_empty());
        assert!(parse_nmcli_vpn("garbage line").is_empty());
    }

    #[test]
    fn parses_wpctl_status_sinks_only() {
        let status = "\
Audio
 ├─ Devices:
 │      46. Built-in Audio Analog Stereo      [vol: 0.40]
 │      47. USB Audio
 ├─ Sinks:
 │  *   48. Built-in Audio Analog Stereo      [vol: 0.40]
 │      52. HDMI Audio                       [vol: 0.90]
 ├─ Sources:
 │  *   49. Built-in Audio Analog Stereo      [vol: 0.80]
 ├─ Sink Inputs:
 │      60. Firefox
";
        let sinks = parse_wpctl_sinks(status);
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[0].id, 48);
        assert_eq!(sinks[0].name, "Built-in Audio Analog Stereo");
        assert!(sinks[0].is_default);
        assert!((sinks[0].volume - 0.40).abs() < f32::EPSILON);
        assert!(!sinks[0].muted);
        assert_eq!(sinks[1].id, 52);
        assert_eq!(sinks[1].name, "HDMI Audio");
        assert!(!sinks[1].is_default);
        assert!((sinks[1].volume - 0.90).abs() < f32::EPSILON);
    }

    #[test]
    fn wpctl_parser_tolerates_missing_volume_and_junk_lines() {
        let status = "\
 ├─ Sinks:
 │      7. Speaker without volume
 │  *   8. Headset                      [vol: 0.25 MUTED]
 │      not a sink line
 ├─ Sources:
 │      9. Microphone                   [vol: 0.50]
";
        let sinks = parse_wpctl_sinks(status);
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[0].volume, 0.0);
        assert!(!sinks[0].is_default);
        assert_eq!(sinks[1].id, 8);
        assert!(sinks[1].is_default);
        assert!((sinks[1].volume - 0.25).abs() < f32::EPSILON);
        // Sources are never merged into outputs.
        assert!(sinks.iter().all(|sink| sink.id != 9));
    }

    #[test]
    fn parses_pw_dump_output_streams_and_skips_other_nodes() {
        let json = r#"[
            {"id": 48, "type": "PipeWire:Interface:Node",
             "info": {"props": {"media.class": "Audio/Sink", "node.name": "Speakers"},
                      "params": {}}},
            {"id": 60, "type": "PipeWire:Interface:Node",
             "info": {"props": {"media.class": "Stream/Output/Audio",
                                 "application.name": "Firefox",
                                 "media.name": "AudioStream"},
                      "params": {"Props": [{"channelVolumes": [0.64, 0.64], "mute": false}]}}},
            {"id": 61, "type": "PipeWire:Interface:Node",
             "info": {"props": {"media.class": "Stream/Output/Audio",
                                 "node.name": "spotify"},
                      "params": {"Props": [{"channelVolumes": [0.32], "mute": true}]}}},
            {"id": 62, "type": "PipeWire:Interface:Node",
             "info": {"props": {"media.class": "Stream/Output/Audio"},
                      "params": {}}}
        ]"#;
        let streams = parse_pw_dump_streams(json);
        assert_eq!(streams.len(), 3);
        assert_eq!(streams[0].id, 60);
        assert_eq!(streams[0].name, "Firefox");
        assert!((streams[0].volume - 0.64).abs() < 0.001);
        assert!(!streams[0].muted);
        // No application.name: fall back to node.name.
        assert_eq!(streams[1].name, "spotify");
        assert!(streams[1].muted);
        // No name and no Props: defaults, still listed.
        assert_eq!(streams[2].name, "Audio stream");
        assert_eq!(streams[2].volume, 0.0);
        assert!(parse_pw_dump_streams("not json").is_empty());
        assert!(parse_pw_dump_streams("{}").is_empty());
    }

    #[test]
    fn parses_wpctl_sink_inputs_section_only() {
        let status = "\
Audio
 ├─ Sinks:
 │  *   48. Speakers                      [vol: 0.40]
 ├─ Sink Inputs:
 │      60. Firefox
 │  *   61. Spotify                       [vol: 0.32]
 ├─ Sources:
 │      49. Microphone
";
        let streams = parse_wpctl_streams(status);
        assert_eq!(
            streams,
            vec![(60, "Firefox".to_owned()), (61, "Spotify".to_owned())]
        );
        assert_eq!(parse_wpctl_stream_line("not a stream"), None);
        assert_eq!(
            parse_wpctl_stream_line("  *  7. mpv [vol: 0.10]"),
            Some((7, "mpv".to_owned()))
        );
    }

    #[test]
    fn parses_playerctl_metadata() {
        let player = parse_player_metadata(
            "spotify\tPlaying\tObsidian Drift\tCaldera Sessions\t96000000\t240000000\n",
        )
        .unwrap();
        assert_eq!(player.identity, "spotify");
        assert_eq!(player.bus_name, "org.mpris.MediaPlayer2.spotify");
        assert_eq!(player.title, "Obsidian Drift");
        assert_eq!(player.artist, "Caldera Sessions");
        assert!(player.playing);
        assert_eq!(player.position_us, Some(96_000_000));
        assert_eq!(player.duration_us, Some(240_000_000));
        assert_eq!(player.progress_fraction(), Some(0.4));

        // artist may be empty and paused is not playing
        let paused = parse_player_metadata("mpv\tPaused\tNo Title\t").unwrap();
        assert!(!paused.playing);
        assert_eq!(paused.artist, "");
        assert_eq!(paused.position_us, None);
        assert_eq!(paused.progress_fraction(), None);

        // A zero-length stream never divides by zero.
        let stream = parse_player_metadata("mpv\tPlaying\tRadio\tDJ\t10\t0").unwrap();
        assert_eq!(stream.progress_fraction(), None);

        assert_eq!(parse_player_metadata(""), None);
        assert_eq!(parse_player_metadata("only-one-field"), None);
        assert_eq!(parse_player_metadata("\tPlaying\ttitle\tartist"), None);
    }

    #[test]
    fn parses_lsblk_json_removable_drives_with_mounts() {
        let json = r#"{
            "blockdevices": [
                {"name":"nvme0n1","label":null,"size":512110190592,"mountpoint":null,"rm":false,"type":"disk",
                 "children":[
                    {"name":"nvme0n1p2","label":"Root","size":500107862016,"mountpoint":"/","rm":false,"type":"part"}
                 ]},
                {"name":"sdb","label":"CALDERA_SSD","size":64000000000,"mountpoint":"/run/media/me/CALDERA_SSD","rm":true,"type":"disk",
                 "children":[
                    {"name":"sdb1","label":"CALDERA_SSD","size":64000000000,"mountpoint":"/run/media/me/CALDERA_SSD","rm":true,"type":"part"}
                 ]},
                {"name":"sdc","label":null,"size":32000000000,"mountpoint":null,"rm":true,"type":"disk","children":[]},
                {"name":"sr0","label":null,"size":1073741312,"mountpoint":null,"rm":true,"type":"rom","children":[]}
            ]
        }"#;
        let drives = parse_lsblk_drives(json);
        // The non-removable disk, its partition, and the ROM are excluded; the
        // partitioned removable disk is represented by its mountable partition.
        assert_eq!(drives.len(), 2);
        assert_eq!(drives[0].id, "sdb1");
        assert_eq!(drives[0].label, "CALDERA_SSD");
        assert_eq!(drives[0].size_label, "64.0 GB · Mounted");
        assert!(drives[0].mounted);
        assert_eq!(drives[1].id, "sdc");
        assert_eq!(drives[1].label, "sdc");
        assert_eq!(drives[1].size_label, "32.0 GB · Ready");
        assert!(!drives[1].mounted);
    }

    #[test]
    fn lsblk_parser_accepts_string_flags_and_survives_bad_json() {
        let json = r#"{"blockdevices":[
            {"name":"sdd","size":"16000000000","mountpoint":"/media/usb","rm":"1","type":"part"}
        ]}"#;
        let drives = parse_lsblk_drives(json);
        assert_eq!(drives.len(), 1);
        assert_eq!(drives[0].size_label, "16.0 GB · Mounted");
        assert!(parse_lsblk_drives("not json").is_empty());
        assert!(parse_lsblk_drives("{}").is_empty());
    }

    #[test]
    fn humanizes_drive_capacity() {
        assert_eq!(humanize_size(64_000_000_000), "64.0 GB");
        assert_eq!(humanize_size(1_000_204_886_016), "1.0 TB");
        assert_eq!(humanize_size(512_110_190_592), "512.1 GB");
        assert_eq!(humanize_size(32_000_000), "32 MB");
        assert_eq!(humanize_size(1_500), "2 KB");
        assert_eq!(humanize_size(0), "0 B");
    }

    #[test]
    fn writes_charge_limit_threshold_to_sysfs_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("charge_control_end_threshold");
        std::fs::write(&path, "100\n").unwrap();
        write_charge_limit_to(&path, 80).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "80\n");
        // A missing directory is a reported error, not a silent pass.
        assert!(write_charge_limit_to(&dir.path().join("nope/x"), 80).is_err());
    }

    #[test]
    fn maps_power_profiles() {
        assert_eq!(
            parse_power_profile("power-saver\n"),
            Some(PowerProfileKind::PowerSaver)
        );
        assert_eq!(
            parse_power_profile(" balanced "),
            Some(PowerProfileKind::Balanced)
        );
        assert_eq!(
            parse_power_profile("performance\n"),
            Some(PowerProfileKind::Performance)
        );
        assert_eq!(parse_power_profile("turbo"), None);
        assert_eq!(parse_power_profile(""), None);
    }

    #[test]
    fn clipboard_entries_skip_blank_text_and_cap_characters() {
        assert_eq!(clipboard_entry("   \n\t"), None);
        assert_eq!(clipboard_entry("hello"), Some("hello".to_owned()));
        let long = "é".repeat(CLIPBOARD_LIMIT + 500);
        let capped = clipboard_entry(&long).unwrap();
        assert_eq!(capped.chars().count(), CLIPBOARD_LIMIT);
        // Byte length is larger than the character cap: the slice stayed on a
        // UTF-8 boundary instead of panicking or truncating mid-character.
        assert_eq!(capped.len(), CLIPBOARD_LIMIT * 'é'.len_utf8());
    }

    #[test]
    fn night_light_prefers_wlsunset_and_builds_scheduled_args() {
        use hyprlume_services::config::NightLight;
        let both = |dir: &std::path::Path, program: &str| {
            dir.join(program).to_string_lossy().contains("wl") || program == "gammastep"
        };
        let path = std::env::temp_dir();
        // Probe logic: wlsunset wins when both exist, gammastep is the fallback.
        assert_eq!(
            night_light_tool_in(Some(path.as_os_str()), both),
            Some(NightLightTool::WlSunset)
        );
        let only_gamma = |_: &std::path::Path, program: &str| program == "gammastep";
        assert_eq!(
            night_light_tool_in(Some(path.as_os_str()), only_gamma),
            Some(NightLightTool::GammaStep)
        );
        assert_eq!(
            night_light_tool_in(Some(path.as_os_str()), |_, _| false),
            None
        );
        assert_eq!(night_light_tool_in(None, both), None);

        let schedule = NightLight {
            sunset: "20:00".into(),
            sunrise: "07:00".into(),
            temperature: 3500,
        };
        assert_eq!(
            night_light_args(NightLightTool::WlSunset, &schedule),
            ["-s", "07:00", "-S", "20:00", "-t", "3500", "-T", "6500"]
        );
        assert_eq!(
            night_light_args(NightLightTool::GammaStep, &schedule),
            ["-O", "3500", "-P", "6500"]
        );
        assert_eq!(NightLightTool::WlSunset.program(), "wlsunset");
    }

    #[test]
    fn app_color_sync_builds_gsettings_commands_with_variant_themes() {
        assert_eq!(color_scheme_value(true), "prefer-dark");
        assert_eq!(color_scheme_value(false), "default");

        // Variant-encoded themes flip; bare names and empty stay untouched.
        assert_eq!(
            gtk_theme_for_mode(true, "Adwaita:light"),
            Some("Adwaita:dark".into())
        );
        assert_eq!(
            gtk_theme_for_mode(false, "Adwaita:dark"),
            Some("Adwaita:light".into())
        );
        assert_eq!(
            gtk_theme_for_mode(true, "Yaru-light"),
            Some("Yaru-dark".into())
        );
        assert_eq!(
            gtk_theme_for_mode(false, "Yaru-dark"),
            Some("Yaru-light".into())
        );
        assert_eq!(
            gtk_theme_for_mode(true, "Yaru-dark"),
            Some("Yaru-dark".into())
        );
        assert_eq!(gtk_theme_for_mode(true, "MyTheme"), None);
        assert_eq!(gtk_theme_for_mode(false, "MyTheme"), None);
        assert_eq!(gtk_theme_for_mode(true, ""), None);
        assert_eq!(gtk_theme_for_mode(true, "  "), None);

        let dark = app_color_gsettings_commands(true, "Adwaita:dark");
        assert_eq!(dark.len(), 2);
        assert_eq!(dark[0][3], "prefer-dark");
        assert_eq!(dark[1][3], "Adwaita:dark");
        let bare = app_color_gsettings_commands(false, "MyTheme");
        assert_eq!(bare.len(), 1, "no gtk-theme override for a bare theme");
        assert_eq!(bare[0][3], "default");
    }

    #[test]
    fn keep_awake_holds_idle_and_sleep_inhibition() {
        assert_eq!(
            keep_awake_args(),
            [
                "--what=idle:sleep",
                "--who=hyprlume-shell",
                "--why=Keep awake",
                "--",
                "sleep",
                "infinity"
            ]
        );
        // Terminating an already-exited helper is a no-op, never a panic.
        let child = Command::new("true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("true spawns");
        terminate_child(child);
    }

    #[test]
    fn command_failures_surface_the_process_diagnostic() {
        let ok = CommandOutput {
            success: true,
            stdout: "Connection successful".into(),
            stderr: String::new(),
        };
        assert_eq!(ensure_command(&ok, "bluetoothctl"), Ok(()));

        let reported = CommandOutput {
            success: true,
            stdout: "Failed to connect: org.bluez.Error.Failed".into(),
            stderr: String::new(),
        };
        assert!(ensure_command(&reported, "bluetoothctl")
            .unwrap_err()
            .contains("Failed to connect"));

        let failed = CommandOutput {
            success: false,
            stdout: String::new(),
            stderr: "Error: No Wi-Fi device found.\n".into(),
        };
        assert_eq!(
            ensure_command(&failed, "nmcli"),
            Err("Error: No Wi-Fi device found.".into())
        );
        let empty = CommandOutput {
            success: false,
            stdout: String::new(),
            stderr: String::new(),
        };
        assert_eq!(ensure_command(&empty, "wpctl"), Err("wpctl failed".into()));
    }

    #[test]
    fn png_dimensions_read_ihdr_and_reject_other_bytes() {
        let mut png = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(&[0, 0, 0, 13]);
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&800_u32.to_be_bytes());
        png.extend_from_slice(&600_u32.to_be_bytes());
        assert_eq!(png_dimensions(&png), Some((800, 600)));
        assert_eq!(png_dimensions(b"not a png at all, nope"), None);
        assert_eq!(png_dimensions(&png[..10]), None);
        let mut zero = png.clone();
        zero[16..20].copy_from_slice(&[0, 0, 0, 0]);
        assert_eq!(png_dimensions(&zero), None, "zero width is not an image");
    }

    #[test]
    fn rotation_advances_wraps_and_starts_at_the_first_candidate() {
        let candidates: Vec<std::path::PathBuf> = ["/walls/a.jpg", "/walls/b.jpg", "/walls/c.jpg"]
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        assert_eq!(
            next_in_rotation(&candidates, "/walls/a.jpg")
                .unwrap()
                .to_string_lossy(),
            "/walls/b.jpg"
        );
        assert_eq!(
            next_in_rotation(&candidates, "/walls/c.jpg")
                .unwrap()
                .to_string_lossy(),
            "/walls/a.jpg",
            "the last wallpaper wraps to the first"
        );
        assert_eq!(
            next_in_rotation(&candidates, "/elsewhere.jpg")
                .unwrap()
                .to_string_lossy(),
            "/walls/a.jpg",
            "an unknown current wallpaper starts at the first candidate"
        );
        assert_eq!(next_in_rotation(&[], "/walls/a.jpg"), None);
    }

    #[test]
    fn thumbnail_cache_paths_are_stable_and_distinct() {
        let a = thumbnail_cache_path(std::path::Path::new("/walls/a.jpg"));
        assert_eq!(
            a,
            thumbnail_cache_path(std::path::Path::new("/walls/a.jpg"))
        );
        assert_ne!(
            a,
            thumbnail_cache_path(std::path::Path::new("/walls/b.jpg"))
        );
        assert_eq!(a.extension().and_then(|e| e.to_str()), Some("png"));
        assert_eq!(
            a.parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy()),
            Some(std::borrow::Cow::Borrowed("wallpaper-thumbs"))
        );
    }

    #[test]
    fn settings_archive_validation_rejects_escapes_and_foreign_entries() {
        assert!(validate_archive_names("hyprlume/\nhyprlume/config.toml\n").is_ok());
        assert!(validate_archive_names("hyprlume/config.toml").is_ok());
        assert!(validate_archive_names("/etc/passwd").is_err());
        assert!(validate_archive_names("hyprlume/../../etc/passwd").is_err());
        assert!(validate_archive_names("hyprlume/../escape").is_err());
        assert!(validate_archive_names("other/config.toml").is_err());
        assert!(validate_archive_names("").is_err());
        assert!(validate_archive_names("hyprlume/\n/etc/shadow").is_err());
    }

    #[test]
    fn verbose_listings_expose_link_entries() {
        let verbose = "\
-rw------- 1000/users 42 2026-12-09 10:00 hyprlume/config.toml
drwx------ 1000/users 0 2026-12-09 10:00 hyprlume/
";
        assert!(!archive_has_link_entries(verbose));
        let linked = "\
lrwxrwxrwx 1000/users 0 2026-12-09 10:00 hyprlume/evil -> /etc
";
        assert!(archive_has_link_entries(linked));
    }

    #[test]
    fn settings_archive_lives_in_downloads() {
        let path = settings_archive_path();
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("hyprlume-settings.tar.gz")
        );
        assert_eq!(
            path.parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy()),
            Some(std::borrow::Cow::Borrowed("Downloads"))
        );
    }

    #[test]
    fn device_paths_are_absolute() {
        assert_eq!(device_path("sdb1"), "/dev/sdb1");
        assert_eq!(device_path("/dev/sdb1"), "/dev/sdb1");
    }
}
