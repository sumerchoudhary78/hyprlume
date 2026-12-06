//! Live Linux hardware & desktop telemetry readers for `hyprlume-shell`.
//!
//! Pure-Rust parsers with safe fallbacks so desktop machines without batteries
//! or backlights never error or spam logs.

use crate::overlays::WifiNetworkItem;
use std::path::Path;
use std::process::Command;

/// Format the current local wall-clock time for the Center Chrono Island.
pub fn current_clock_label() -> String {
    if let Ok(out) = Command::new("date").arg("+%a %d %b · %H:%M").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "12:00".into()
}

/// Read battery `(percent, charging)` from Linux sysfs (`/sys/class/power_supply/BAT*`).
pub fn read_battery_sysfs() -> Option<(u8, bool)> {
    read_battery_from_dir(Path::new("/sys/class/power_supply"))
}

pub fn read_battery_from_dir(root: &Path) -> Option<(u8, bool)> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("BAT") {
            continue;
        }
        let path = entry.path();
        let cap_raw = std::fs::read_to_string(path.join("capacity")).ok()?;
        let status_raw = std::fs::read_to_string(path.join("status")).unwrap_or_default();
        if let Some(parsed) = parse_battery_reading(&cap_raw, &status_raw) {
            return Some(parsed);
        }
    }
    None
}

pub fn parse_battery_reading(capacity_raw: &str, status_raw: &str) -> Option<(u8, bool)> {
    let pct = capacity_raw.trim().parse::<u8>().ok()?.min(100);
    let status = status_raw.trim().to_ascii_lowercase();
    let charging = matches!(status.as_str(), "charging" | "full");
    Some((pct, charging))
}

/// Read display brightness percentage from Linux sysfs (`/sys/class/backlight/*`).
pub fn read_backlight_sysfs() -> Option<u8> {
    read_backlight_from_dir(Path::new("/sys/class/backlight"))
}

pub fn read_backlight_from_dir(root: &Path) -> Option<u8> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let cur = std::fs::read_to_string(path.join("brightness")).ok()?;
        let max = std::fs::read_to_string(path.join("max_brightness")).ok()?;
        if let Some(pct) = parse_backlight_percent(&cur, &max) {
            return Some(pct);
        }
    }
    None
}

pub fn parse_backlight_percent(current_raw: &str, max_raw: &str) -> Option<u8> {
    let cur = current_raw.trim().parse::<f64>().ok()?;
    let max = max_raw.trim().parse::<f64>().ok()?;
    if max <= 0.0 || cur < 0.0 {
        return None;
    }
    let pct = ((cur / max) * 100.0).round().clamp(5.0, 100.0) as u8;
    Some(pct)
}

/// Apply display brightness percentage via `brightnessctl` on live Linux sessions.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn apply_brightness_percent(percent: u8) {
    let clamped = percent.clamp(5, 100);
    let _ = Command::new("brightnessctl")
        .args(["set", &format!("{clamped}%")])
        .spawn();
}

/// Query Wi-Fi networks via `nmcli` (`ACTIVE:SSID:SIGNAL:SECURITY`).
pub fn read_nmcli_wifi() -> Vec<WifiNetworkItem> {
    let Ok(out) = Command::new("nmcli")
        .args(["-t", "-f", "ACTIVE,SSID,SIGNAL,SECURITY", "dev", "wifi"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_nmcli_wifi(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_nmcli_wifi(stdout: &str) -> Vec<WifiNetworkItem> {
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.splitn(4, ':').collect();
        if parts.len() < 4 {
            continue;
        }
        let connected = parts[0] == "yes";
        let ssid = parts[1].trim();
        if ssid.is_empty() || !seen.insert(ssid.to_owned()) {
            continue;
        }
        let signal = parts[2].trim().parse::<u8>().unwrap_or(0).min(100);
        let secured = !parts[3].trim().is_empty() && parts[3].trim() != "--";
        items.push(WifiNetworkItem {
            ssid: ssid.to_owned(),
            signal,
            secured,
            connected,
        });
    }
    items.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    items.truncate(8);
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_battery_and_backlight_safely() {
        assert_eq!(
            parse_battery_reading("84\n", "Discharging\n"),
            Some((84, false))
        );
        assert_eq!(parse_battery_reading("100", "Full"), Some((100, true)));
        assert_eq!(parse_battery_reading("120", "Charging"), Some((100, true)));
        assert_eq!(parse_battery_reading("bad", "Charging"), None);

        assert_eq!(parse_backlight_percent("500\n", "1000\n"), Some(50));
        assert_eq!(parse_backlight_percent("0", "1000"), Some(5));
        assert_eq!(parse_backlight_percent("100", "0"), None);
    }

    #[test]
    fn parses_and_deduplicates_nmcli_wifi_lines() {
        let raw = "\
no:Guest:42:--
yes:Orbital 6E:91:WPA3
no:Orbital 6E:60:WPA3
no::80:WPA2
no:Studio:75:WPA2
";
        let nets = parse_nmcli_wifi(raw);
        assert_eq!(nets.len(), 3);
        assert_eq!(nets[0].ssid, "Orbital 6E");
        assert!(nets[0].connected);
        assert!(nets[0].secured);
        assert_eq!(nets[1].ssid, "Studio");
        assert_eq!(nets[2].ssid, "Guest");
        assert!(!nets[2].secured);
    }
}
