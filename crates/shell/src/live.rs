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

/// Parse a `date +%z` offset such as `+0530` or `-0400` into seconds.
pub fn parse_tz_offset(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (sign, digits) = match raw.strip_prefix('-') {
        Some(rest) => (-1i64, rest),
        None => (1i64, raw.strip_prefix('+')?),
    };
    if digits.len() != 4 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let hours: i64 = digits[..2].parse().ok()?;
    let minutes: i64 = digits[2..].parse().ok()?;
    (hours < 24 && minutes < 60).then_some(sign * (hours * 3600 + minutes * 60))
}

/// The local UTC offset in seconds, sampled once at startup via
/// `date +%z` (the same source as the clock label). Used to evaluate
/// scheduled Focus windows against local time; refreshed on restart.
pub fn local_utc_offset_secs() -> i64 {
    if let Ok(out) = Command::new("date").arg("+%z").output() {
        if out.status.success() {
            if let Some(offset) = parse_tz_offset(&String::from_utf8_lossy(&out.stdout)) {
                return offset;
            }
        }
    }
    0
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

/// Battery charge-limit reading from sysfs `charge_control_end_threshold`:
/// `value` is the current end threshold (`100` = charge fully), `writable`
/// whether the current user may write it without root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeLimitInfo {
    pub value: Option<u8>,
    pub writable: bool,
}

/// Parse a `charge_control_end_threshold` body (`80\n`); 0..=100 accepted
/// (some drivers report 0 for "disabled"), anything else is junk.
pub fn parse_charge_limit(raw: &str) -> Option<u8> {
    let value: u32 = raw.trim().parse().ok()?;
    u8::try_from(value).ok().filter(|v| *v <= 100)
}

/// Writable without root only when we own the file and it has an owner write
/// bit. Sysfs thresholds are normally root-owned `0644`, i.e. read-only here.
pub fn charge_limit_writable(mode: u32, owner_uid: u32, euid: u32) -> bool {
    owner_uid == euid && mode & 0o200 != 0
}

/// First `BAT*/charge_control_end_threshold` under `root`, if any.
pub fn find_charge_limit_path(root: &Path) -> Option<std::path::PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut found = None;
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with("BAT") {
            continue;
        }
        let path = entry.path().join("charge_control_end_threshold");
        if path.is_file() {
            found = Some(path);
            break;
        }
    }
    found
}

pub fn read_charge_limit_from_dir(root: &Path) -> Option<ChargeLimitInfo> {
    let path = find_charge_limit_path(root)?;
    let value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| parse_charge_limit(&raw));
    let writable = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            match std::fs::metadata(&path) {
                Ok(meta) => {
                    // SAFETY: geteuid takes no arguments and cannot fail.
                    extern "C" {
                        fn geteuid() -> u32;
                    }
                    let euid = unsafe { geteuid() };
                    charge_limit_writable(meta.mode(), meta.uid(), euid)
                }
                Err(_) => false,
            }
        }
        #[cfg(not(unix))]
        {
            false
        }
    };
    Some(ChargeLimitInfo { value, writable })
}

pub fn read_charge_limit_sysfs() -> Option<ChargeLimitInfo> {
    read_charge_limit_from_dir(Path::new("/sys/class/power_supply"))
}

/// Read display brightness percentage from Linux sysfs (`/sys/class/backlight/*`).
pub fn read_backlight_sysfs() -> Option<u8> {
    read_backlight_from_dir(Path::new("/sys/class/backlight"))
}

fn backlight_driver_priority(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("amdgpu_bl")
        || lower.starts_with("intel_backlight")
        || lower.starts_with("apple-panel-bl")
    {
        3
    } else if lower.starts_with("nvidia_") || lower.contains("backlight") {
        2
    } else if lower.starts_with("acpi_video") {
        0
    } else {
        1
    }
}

pub fn read_backlight_from_dir(root: &Path) -> Option<u8> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut best: Option<(u8, f64, u8)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(cur_raw) = std::fs::read_to_string(path.join("brightness")) else {
            continue;
        };
        let Ok(max_raw) = std::fs::read_to_string(path.join("max_brightness")) else {
            continue;
        };
        let Some(pct) = parse_backlight_percent(&cur_raw, &max_raw) else {
            continue;
        };
        let max_val = max_raw.trim().parse::<f64>().unwrap_or(0.0);
        let prio = backlight_driver_priority(&entry.file_name().to_string_lossy());
        let candidate = (prio, max_val, pct);
        if best
            .map(|b| (candidate.0, candidate.1) > (b.0, b.1))
            .unwrap_or(true)
        {
            best = Some(candidate);
        }
    }
    best.map(|(_, _, pct)| pct)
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
    let _ = hyprlume_services::process::spawn_reaped(
        Command::new("brightnessctl").args(["set", &format!("{clamped}%")]),
    );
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

/// Read the Wi-Fi radio switch (`nmcli radio wifi`); `None` when nmcli is unavailable.
pub fn read_nmcli_radio_wifi() -> Option<bool> {
    let out = Command::new("nmcli")
        .args(["radio", "wifi"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_nmcli_radio_wifi(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_nmcli_radio_wifi(stdout: &str) -> Option<bool> {
    match stdout.trim().to_ascii_lowercase().as_str() {
        "enabled" | "enable" => Some(true),
        "disabled" | "disable" => Some(false),
        _ => None,
    }
}

/// Split a terse `nmcli` line on unescaped `:` and undo `\:` / `\\` escaping.
///
/// `nmcli -t` escapes colons and backslashes in values (SSIDs such as `5G:Home`),
/// so a plain `splitn` would shift every following field.
pub(crate) fn split_nmcli_fields(line: &str, max_fields: usize) -> Vec<String> {
    let mut fields = Vec::with_capacity(max_fields);
    let mut current = String::new();
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            }
            ':' if fields.len() + 1 < max_fields => fields.push(std::mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

pub fn parse_nmcli_wifi(stdout: &str) -> Vec<WifiNetworkItem> {
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts = split_nmcli_fields(trimmed, 4);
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

/// Directory screenshots are written to (`$XDG_SCREENSHOTS_DIR` or `~/Pictures/Screenshots`).
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn screenshot_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_SCREENSHOTS_DIR")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| {
                    std::path::PathBuf::from(home)
                        .join("Pictures")
                        .join("Screenshots")
                })
        })
}

pub fn screenshot_path(dir: &Path, stamp: u64) -> std::path::PathBuf {
    dir.join(format!("hyprlume-{stamp}.png"))
}

/// Capture the screen with `grim` into a timestamped PNG. Blocking: run off the UI thread.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn capture_screenshot() -> Result<std::path::PathBuf, String> {
    let dir = screenshot_dir().ok_or_else(|| "No screenshots directory".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|error| format!("Create {}: {error}", dir.display()))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let path = screenshot_path(&dir, stamp);
    let status = Command::new("grim")
        .arg(&path)
        .status()
        .map_err(|error| format!("Launch grim: {error}"))?;
    if !status.success() {
        return Err(format!("grim exited with {status}"));
    }
    Ok(path)
}

/// Whether `program` resolves to an executable file in any of `paths`.
/// Metadata only — never spawns a process. Kept separate from [`available`]
/// so tests can pass a fixture directory instead of mutating `PATH`.
pub fn available_in(program: &str, paths: &[std::path::PathBuf]) -> bool {
    use std::os::unix::fs::PermissionsExt;
    paths.iter().any(|dir| {
        std::fs::metadata(dir.join(program))
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    })
}

/// Whether `program` is on `PATH` (capability check for capture tools).
pub fn available(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        available_in(program, &std::env::split_paths(&paths).collect::<Vec<_>>())
    })
}

/// OCR needs the full chain: select (`slurp`), capture (`grim`), read
/// (`tesseract`) and copy (`wl-copy`). The Tools action hides unless all
/// four are installed.
pub fn ocr_available() -> bool {
    ["grim", "slurp", "tesseract", "wl-copy"]
        .into_iter()
        .all(available)
}

/// Validate a `slurp` geometry string (`"x,y wxh"`) before it is handed to
/// `grim -g` as a single argument. Coordinates may be negative (multi-output
/// layouts); width/height must be positive.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn validate_geometry(geometry: &str) -> Result<(), String> {
    let invalid = || format!("invalid region: {geometry:?}");
    let (origin, size) = geometry.trim().split_once(' ').ok_or_else(invalid)?;
    let (x, y) = origin.split_once(',').ok_or_else(invalid)?;
    let (w, h) = size.trim().split_once('x').ok_or_else(invalid)?;
    let parse = |value: &str| value.trim().parse::<i32>().map_err(|_| invalid());
    let (x, y, w, h) = (parse(x)?, parse(y)?, parse(w)?, parse(h)?);
    let _ = (x, y);
    if w <= 0 || h <= 0 {
        return Err(invalid());
    }
    Ok(())
}

/// Clean raw `tesseract` stdout for the clipboard: drop the form feed it
/// appends per page and surrounding blank lines.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn trim_ocr_text(raw: &str) -> String {
    raw.replace('\u{c}', "").trim().to_owned()
}

/// One-line OSD preview of recognized text: first non-empty line, clipped.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn ocr_preview(text: &str, max_chars: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let mut preview: String = line.chars().take(max_chars).collect();
    if line.chars().count() > max_chars {
        preview.push('\u{2026}');
    }
    preview
}

/// Select a region, screenshot it, OCR it and copy the text. Blocking (the
/// selector waits for the user): run off the UI thread. The caller closes
/// the sheet first; the short sleep lets its surface unmap before `slurp`.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn capture_region_ocr() -> Result<String, String> {
    std::thread::sleep(std::time::Duration::from_millis(250));

    let selection = Command::new("slurp")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("Launch slurp: {error}"))?;
    if !selection.status.success() {
        return Err("Region selection cancelled".into());
    }
    let geometry = String::from_utf8_lossy(&selection.stdout).trim().to_owned();
    validate_geometry(&geometry)?;

    let path = std::env::temp_dir().join(format!("hyprlume-ocr-{}.png", std::process::id()));
    let result = (|| -> Result<String, String> {
        let shot = Command::new("grim")
            .args(["-g", &geometry, "-t", "png"])
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|error| format!("Launch grim: {error}"))?;
        if !shot.success() {
            return Err(format!("grim exited with {shot}"));
        }
        let read = Command::new("tesseract")
            .args([&path.to_string_lossy(), "stdout"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .map_err(|error| format!("Launch tesseract: {error}"))?;
        if !read.status.success() {
            return Err(format!("tesseract exited with {}", read.status));
        }
        let text = trim_ocr_text(&String::from_utf8_lossy(&read.stdout));
        if text.is_empty() {
            return Err("No text found in the selected region".into());
        }
        crate::backends::write_clipboard(&text)?;
        Ok(text)
    })();
    let _ = std::fs::remove_file(&path);
    result
}

// ---------------------------------------------------------------------------
// Screen recording (`wf-recorder`, optional microphone, optional GIF export)
// ---------------------------------------------------------------------------

/// Directory recordings are written to, mirroring the capture service:
/// `$XDG_VIDEOS_DIR/Hyprlume` or `~/Videos/Hyprlume`.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn recording_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
    let base = std::env::var_os("XDG_VIDEOS_DIR")
        .filter(|value| {
            let path = std::path::PathBuf::from(value);
            path.is_absolute()
        })
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(&home).join("Videos"));
    Some(base.join("Hyprlume"))
}

/// Timestamped recording path inside `dir`.
pub fn recording_path(dir: &Path, stamp: u64) -> std::path::PathBuf {
    dir.join(format!("hyprlume-{stamp}.mkv"))
}

/// `wf-recorder` arguments for one recording. `--audio` (microphone input)
/// is only passed when the user toggled it on; an installed recorder that
/// predates the flag exits immediately and start-up reports that.
pub fn recorder_args(path: &Path, with_mic: bool) -> Vec<String> {
    let mut args = vec![
        "--overwrite".to_owned(),
        "--no-damage".to_owned(),
        "--muxer".to_owned(),
        "matroska".to_owned(),
        "--framerate".to_owned(),
        "30".to_owned(),
    ];
    if with_mic {
        args.push("--audio".to_owned());
    }
    args.push("--file".to_owned());
    args.push(path.to_string_lossy().into_owned());
    args
}

/// `ffmpeg` arguments turning a recording into a small looping GIF.
pub fn gif_args(input: &Path, output: &Path) -> Vec<String> {
    vec![
        "-y".to_owned(),
        "-i".to_owned(),
        input.to_string_lossy().into_owned(),
        "-vf".to_owned(),
        "fps=12,scale=640:-2:flags=lanczos".to_owned(),
        output.to_string_lossy().into_owned(),
    ]
}

/// Convert a finished recording to GIF next to it. Blocking: run off the UI
/// thread.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn convert_to_gif(input: &Path) -> Result<std::path::PathBuf, String> {
    let output = input.with_extension("gif");
    let status = Command::new("ffmpeg")
        .args(gif_args(input, &output))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|error| format!("Launch ffmpeg: {error}"))?;
    if !status.success() {
        return Err(format!("ffmpeg exited with {status}"));
    }
    Ok(output)
}

/// Poll until `pid` is gone or `timeout` passes. Blocking.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn wait_for_exit(pid: u32, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if !hyprlume_services::process::process_alive(pid) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Start recording with `wf-recorder`, returning its PID and output path.
/// The child is owned by a reaper thread (see `spawn_reaped_pid`) and is
/// stopped later with SIGINT so the file finalizes. Blocking briefly (it
/// confirms the recorder survived its first moments, which catches bad
/// flag combinations): run off the UI thread.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn start_recording(with_mic: bool) -> Result<(u32, std::path::PathBuf), String> {
    let dir = recording_dir().ok_or_else(|| "No videos directory".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|error| format!("Create {}: {error}", dir.display()))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let path = recording_path(&dir, stamp);
    let mut command = Command::new("wf-recorder");
    command.args(recorder_args(&path, with_mic));
    let pid = hyprlume_services::process::spawn_reaped_pid(&mut command)
        .map_err(|error| format!("Launch wf-recorder: {error}"))?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    if !hyprlume_services::process::process_alive(pid) {
        return Err(
            "wf-recorder exited immediately; check the microphone option and your encoder".into(),
        );
    }
    Ok((pid, path))
}

/// Stop a recording started by [`start_recording`]: SIGINT lets the recorder
/// finalize the file, then (optionally) ffmpeg exports a GIF. Returns the
/// final file's path. Blocking: run off the UI thread.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn finish_recording(
    pid: u32,
    source: &Path,
    as_gif: bool,
) -> Result<std::path::PathBuf, String> {
    hyprlume_services::process::signal_int(pid);
    if !wait_for_exit(pid, std::time::Duration::from_secs(10)) {
        return Err(format!(
            "Recorder did not stop; partial file kept at {}",
            source.display()
        ));
    }
    if as_gif {
        return convert_to_gif(source)
            .map_err(|error| format!("{error}; the video is kept at {}", source.display()));
    }
    Ok(source.to_path_buf())
}

// ---------------------------------------------------------------------------
// Screenshot annotation (`satty` / `swappy` when installed)
// ---------------------------------------------------------------------------

/// Preferred annotation editor among `satty`, then `swappy`, using the
/// caller's availability check so the choice is testable without a PATH.
pub fn pick_editor(available: impl Fn(&str) -> bool) -> Option<&'static str> {
    ["satty", "swappy"]
        .into_iter()
        .find(|candidate| available(candidate))
}

/// The annotation editor to offer after a screenshot, if one is installed.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn screenshot_editor() -> Option<&'static str> {
    pick_editor(available)
}

/// Open `path` in the annotation editor (fire-and-forget, reaped).
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
pub fn launch_editor(editor: &str, path: &Path) -> Result<(), String> {
    hyprlume_services::process::spawn_reaped(Command::new(editor).arg(path))
        .map_err(|error| format!("Launch {editor}: {error}"))
}

// ---------------------------------------------------------------------------
// Pure-Rust calendar (Howard Hinnant's days-from-civil / civil-from-days).
// ---------------------------------------------------------------------------

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// One month rendered as a Sunday-first calendar grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthCalendar {
    pub year: i32,
    pub month: u32,
    pub month_name: &'static str,
    /// Blank cells before day 1 (Sunday-first, matching `S M T W T F S`).
    pub leading_blanks: usize,
    pub days_in_month: u32,
    /// Leading blanks followed by day numbers, padded to whole weeks.
    pub cells: Vec<Option<u32>>,
    /// Day number to highlight when it belongs to this month.
    pub today: Option<u32>,
}

/// English month name for `month` (1..=12), `None` outside that range.
pub fn month_name(month: u32) -> Option<&'static str> {
    MONTH_NAMES.get((month as usize).checked_sub(1)?).copied()
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let m = i64::from(month);
    let d = i64::from(day);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = (m + 9) % 12; // March = 0 .. February = 11
    let doy = (153 * mp + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe - 719_468
}

/// Civil `(year, month, day)` for days since 1970-01-01 (Hinnant's algorithm).
pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    ((y + i64::from(month <= 2)) as i32, month as u32, day as u32)
}

/// Sunday-first weekday index (Sunday = 0) for days since 1970-01-01.
/// 1970-01-01 was a Thursday, index 4.
fn weekday_sunday_first(days: i64) -> usize {
    (days + 4).rem_euclid(7) as usize
}

/// Build the Sunday-first month grid, or `None` when `month` is not 1..=12.
pub fn build_month_calendar(year: i32, month: u32, today: Option<u32>) -> Option<MonthCalendar> {
    let month_name = month_name(month)?;
    let days = days_in_month(year, month);
    if days == 0 {
        return None;
    }
    let leading_blanks = weekday_sunday_first(days_from_civil(year, month, 1));
    let mut cells = vec![None; leading_blanks];
    cells.extend((1..=days).map(Some));
    while cells.len() % 7 != 0 {
        cells.push(None);
    }
    Some(MonthCalendar {
        year,
        month,
        month_name,
        leading_blanks,
        days_in_month: days,
        cells,
        today: today.filter(|day| (1..=days).contains(day)),
    })
}

/// Parse `date "+%H %M"` output into minutes since local midnight.
pub fn parse_local_minutes(hour_raw: &str, minute_raw: &str) -> Option<u16> {
    let hour: u16 = hour_raw.trim().parse().ok()?;
    let minute: u16 = minute_raw.trim().parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

/// Local minutes since midnight via `date`, falling back to UTC epoch minutes.
pub fn local_minutes_now() -> u16 {
    if let Ok(out) = Command::new("date").args(["+%H", "+%M"]).output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut parts = text.split_whitespace();
            if let (Some(hour), Some(minute)) = (parts.next(), parts.next()) {
                if let Some(minutes) = parse_local_minutes(hour, minute) {
                    return minutes;
                }
            }
        }
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ((secs / 60) % 1440) as u16
}

/// Today's local date, via `date` when available and UTC epoch days otherwise.
pub fn local_today() -> (i32, u32, u32) {
    if let Ok(out) = Command::new("date").arg("+%Y %m %d").output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut parts = text.split_whitespace();
            if let (Some(year), Some(month), Some(day)) = (parts.next(), parts.next(), parts.next())
            {
                if let (Ok(year), Ok(month), Ok(day)) = (
                    year.parse::<i32>(),
                    month.parse::<u32>(),
                    day.parse::<u32>(),
                ) {
                    if (1..=12).contains(&month) && (1..=31).contains(&day) {
                        return (year, month, day);
                    }
                }
            }
        }
    }
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| (duration.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    civil_from_days(days)
}

/// Current month grid for the local date.
pub fn current_month_calendar() -> MonthCalendar {
    let (year, month, day) = local_today();
    build_month_calendar(year, month, Some(day)).unwrap_or_else(|| {
        build_month_calendar(1970, 1, None).expect("January 1970 is always a valid month")
    })
}

/// Today's UTC date without spawning any process (safe on the UI thread).
pub fn utc_today() -> (i32, u32, u32) {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| (duration.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    civil_from_days(days)
}

/// Current month grid without shelling out: used while constructing shell state.
pub fn current_month_calendar_utc() -> MonthCalendar {
    let (year, month, day) = utc_today();
    build_month_calendar(year, month, Some(day)).unwrap_or_else(|| {
        build_month_calendar(1970, 1, None).expect("January 1970 is always a valid month")
    })
}

// ---------------------------------------------------------------------------
// Pure-Rust `/proc` telemetry parsers (Linux); readers return `None` elsewhere.
// ---------------------------------------------------------------------------

/// Parse `/proc/meminfo` into `(used_mib, total_mib, percent)`.
///
/// Uses `MemTotal` and `MemAvailable` (kB, rounded to MiB). A missing or zero
/// `MemTotal` yields `(0, 0, 0)`; a missing `MemAvailable` counts as fully used
/// because Linux always reports it.
pub fn parse_proc_meminfo(raw: &str) -> (u64, u64, u8) {
    let mut total_kib: Option<u64> = None;
    let mut available_kib: Option<u64> = None;
    for line in raw.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let Some(kib) = value
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u64>().ok())
        else {
            continue;
        };
        match key.trim() {
            "MemTotal" => total_kib = Some(kib),
            "MemAvailable" => available_kib = Some(kib),
            _ => {}
        }
    }
    let Some(total_kib) = total_kib.filter(|total| *total > 0) else {
        return (0, 0, 0);
    };
    let available_kib = available_kib.unwrap_or(0).min(total_kib);
    let used_kib = total_kib - available_kib;
    let to_mib = |kib: u64| (kib + 512) / 1024;
    let percent = ((used_kib * 100 + total_kib / 2) / total_kib).min(100) as u8;
    (to_mib(used_kib), to_mib(total_kib), percent)
}

/// Format the first `/proc/uptime` field as `3d 2h`, `2h 14m` or `5m`.
pub fn parse_proc_uptime(raw: &str) -> String {
    let seconds = raw
        .split_whitespace()
        .next()
        .and_then(|token| token.parse::<f64>().ok())
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .unwrap_or(0.0);
    let total = seconds as u64;
    let days = total / 86_400;
    let hours = (total % 86_400) / 3_600;
    let minutes = (total % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

/// Format the 1-minute `/proc/loadavg` field with two decimals (`"1.23"`).
pub fn parse_proc_loadavg(raw: &str) -> String {
    let load = raw
        .split_whitespace()
        .next()
        .and_then(|token| token.parse::<f64>().ok())
        .filter(|load| load.is_finite() && *load >= 0.0)
        .unwrap_or(0.0);
    format!("{load:.2}")
}

pub fn read_proc_meminfo() -> Option<(u64, u64, u8)> {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .map(|raw| parse_proc_meminfo(&raw))
}

pub fn read_proc_uptime() -> Option<String> {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .map(|raw| parse_proc_uptime(&raw))
}

pub fn read_proc_loadavg() -> Option<String> {
    std::fs::read_to_string("/proc/loadavg")
        .ok()
        .map(|raw| parse_proc_loadavg(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tz_offsets_for_focus_schedules() {
        assert_eq!(parse_tz_offset("+0530"), Some(5 * 3600 + 30 * 60));
        assert_eq!(parse_tz_offset("-0400"), Some(-4 * 3600));
        assert_eq!(parse_tz_offset("+0000\n"), Some(0));
        assert_eq!(parse_tz_offset("0530"), None);
        assert_eq!(parse_tz_offset("+2460"), None);
        assert_eq!(parse_tz_offset(""), None);
    }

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

    #[test]
    fn nmcli_escaped_ssids_keep_signal_and_security_fields_aligned() {
        // nmcli -t escapes ':' as '\:' and '\' as '\\' inside values.
        let raw = "\
yes:5G\\:Home:91:WPA3
no:a\\\\b:64:WPA2
no:Plain Network:48:--
";
        let nets = parse_nmcli_wifi(raw);
        assert_eq!(nets.len(), 3);
        assert_eq!(nets[0].ssid, "5G:Home");
        assert_eq!(nets[0].signal, 91);
        assert!(nets[0].secured);
        assert!(nets[0].connected);
        assert_eq!(nets[1].ssid, "a\\b");
        assert_eq!(nets[1].signal, 64);
        assert_eq!(nets[2].ssid, "Plain Network");
        assert_eq!(nets[2].signal, 48);
        assert!(!nets[2].secured);
    }

    #[test]
    fn parses_local_minutes_since_midnight() {
        assert_eq!(parse_local_minutes("07", "05"), Some(425));
        assert_eq!(parse_local_minutes("0", "0"), Some(0));
        assert_eq!(parse_local_minutes("23", "59"), Some(1439));
        assert_eq!(parse_local_minutes("24", "00"), None);
        assert_eq!(parse_local_minutes("12", "60"), None);
        assert_eq!(parse_local_minutes("noon", "0"), None);
        assert!((0..1440).contains(&local_minutes_now()));
    }

    #[test]
    fn reads_charge_limit_from_sysfs_dir_and_its_writability() {
        assert_eq!(parse_charge_limit("80\n"), Some(80));
        assert_eq!(parse_charge_limit("100"), Some(100));
        assert_eq!(parse_charge_limit("0"), Some(0));
        assert_eq!(parse_charge_limit("101"), None);
        assert_eq!(parse_charge_limit("full"), None);
        assert_eq!(parse_charge_limit(""), None);

        // Writable only for the owner with a write bit (root-owned 0644 is not).
        assert!(charge_limit_writable(0o644, 1000, 1000));
        assert!(!charge_limit_writable(0o644, 0, 1000));
        assert!(!charge_limit_writable(0o444, 1000, 1000));

        let empty = tempfile::tempdir().unwrap();
        assert_eq!(read_charge_limit_from_dir(empty.path()), None);

        let dir = tempfile::tempdir().unwrap();
        let bat = dir.path().join("BAT0");
        std::fs::create_dir_all(&bat).unwrap();
        let file = bat.join("charge_control_end_threshold");
        std::fs::write(&file, "80\n").unwrap();
        let reading = read_charge_limit_from_dir(dir.path()).unwrap();
        assert_eq!(reading.value, Some(80));
        assert!(reading.writable, "tempfile is owned by the test user");

        // Read-only mode flips writability off without hiding the value.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
            let reading = read_charge_limit_from_dir(dir.path()).unwrap();
            assert_eq!(reading.value, Some(80));
            assert!(!reading.writable);
        }

        // Non-BAT entries never count; a threshold file must exist.
        let other = tempfile::tempdir().unwrap();
        let ac = other.path().join("AC0");
        std::fs::create_dir_all(&ac).unwrap();
        std::fs::write(ac.join("charge_control_end_threshold"), "80").unwrap();
        assert_eq!(read_charge_limit_from_dir(other.path()), None);
    }

    #[test]
    fn parses_nmcli_radio_state_and_screenshot_paths() {
        assert_eq!(parse_nmcli_radio_wifi("enabled\n"), Some(true));
        assert_eq!(parse_nmcli_radio_wifi("disabled\n"), Some(false));
        assert_eq!(parse_nmcli_radio_wifi("unknown"), None);

        let path = screenshot_path(Path::new("/tmp/shots"), 1_700_000_000);
        assert_eq!(
            path,
            Path::new("/tmp/shots").join("hyprlume-1700000000.png")
        );
        assert_ne!(
            path,
            screenshot_path(Path::new("/tmp/shots"), 1_700_000_001)
        );
    }

    #[test]
    fn region_geometry_is_validated_before_grim_sees_it() {
        for valid in ["0,0 1920x1080", "-1920,-300 200x600", "10,20 1x1"] {
            assert!(validate_geometry(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "0,0",
            "0,0 0x10",
            "0,0 10x0",
            "0 10x10",
            "0,0 10x10 --file bad",
            "0;sh,0 10x10",
            "x,y wxh",
        ] {
            assert!(validate_geometry(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn ocr_text_is_trimmed_and_previewed_on_one_line() {
        assert_eq!(trim_ocr_text("  hello world\n\u{c}\n"), "hello world");
        assert_eq!(trim_ocr_text("\n\n  multi\nline \n"), "multi\nline");

        assert_eq!(ocr_preview("first line\nsecond", 64), "first line");
        assert_eq!(ocr_preview("\n\n  later line  \nrest", 64), "later line");
        assert_eq!(ocr_preview("", 64), "");
        assert_eq!(ocr_preview("abcdef", 3), "abc\u{2026}");
        assert_eq!(ocr_preview("abc", 3), "abc");
    }

    #[test]
    fn tool_availability_requires_an_executable_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("tesseract");
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        // Freshly written files are not executable until chmodded.
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let paths = vec![dir.path().to_path_buf()];
        assert!(available_in("tesseract", &paths));
        assert!(!available_in("grim", &paths));

        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(
            !available_in("tesseract", &paths),
            "non-executable files do not count"
        );
    }

    #[test]
    fn recorder_and_gif_arguments_follow_the_toggles() {
        let path = Path::new("/tmp/rec/hyprlume-1.mkv");
        let silent = recorder_args(path, false);
        assert!(silent.contains(&"--file".to_owned()));
        assert!(!silent.contains(&"--audio".to_owned()));
        assert_eq!(silent.last().unwrap(), "/tmp/rec/hyprlume-1.mkv");

        let with_mic = recorder_args(path, true);
        assert!(with_mic.contains(&"--audio".to_owned()));

        let gif = gif_args(path, Path::new("/tmp/rec/hyprlume-1.gif"));
        assert_eq!(gif[0], "-y");
        assert!(gif.iter().any(|arg| arg.contains("fps=12")), "{gif:?}");
        assert_eq!(gif.last().unwrap(), "/tmp/rec/hyprlume-1.gif");

        assert_eq!(
            recording_path(Path::new("/tmp/rec"), 42),
            Path::new("/tmp/rec/hyprlume-42.mkv")
        );
    }

    #[test]
    fn annotation_editor_prefers_satty_then_swappy() {
        assert_eq!(
            pick_editor(|tool| tool == "satty" || tool == "swappy"),
            Some("satty")
        );
        assert_eq!(pick_editor(|tool| tool == "swappy"), Some("swappy"));
        assert_eq!(pick_editor(|_| false), None);
    }

    #[test]
    fn prefers_native_gpu_backlight_over_acpi_video() {
        let dir = tempfile::tempdir().unwrap();
        let acpi = dir.path().join("acpi_video0");
        let amd = dir.path().join("amdgpu_bl1");
        std::fs::create_dir_all(&acpi).unwrap();
        std::fs::create_dir_all(&amd).unwrap();
        std::fs::write(acpi.join("brightness"), "10\n").unwrap();
        std::fs::write(acpi.join("max_brightness"), "100\n").unwrap();
        std::fs::write(amd.join("brightness"), "180\n").unwrap();
        std::fs::write(amd.join("max_brightness"), "255\n").unwrap();

        assert_eq!(read_backlight_from_dir(dir.path()), Some(71));
    }

    #[test]
    fn civil_day_conversions_round_trip() {
        for (year, month, day) in [
            (1970, 1, 1),
            (1969, 12, 31),
            (1900, 3, 1),
            (2000, 2, 29),
            (2024, 12, 31),
            (2026, 12, 7),
            (2038, 1, 19),
            (2100, 2, 28),
        ] {
            let days = days_from_civil(year, month, day);
            assert_eq!(civil_from_days(days), (year, month, day));
            if day < days_in_month(year, month) {
                assert_eq!(civil_from_days(days + 1), (year, month, day + 1));
            }
        }
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(
            days_from_civil(2024, 3, 1) - days_from_civil(2024, 2, 29),
            1
        );
    }

    #[test]
    fn leap_years_and_month_lengths() {
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2023));
        assert!(!is_leap_year(1900));
        assert!(is_leap_year(2000));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2023, 2), 28);
        assert_eq!(days_in_month(2026, 1), 31);
        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2026, 0), 0);
        assert_eq!(days_in_month(2026, 13), 0);
    }

    #[test]
    fn february_calendars_include_the_leap_day() {
        let leap = build_month_calendar(2024, 2, None).unwrap();
        assert_eq!(leap.days_in_month, 29);
        assert!(leap.cells.contains(&Some(29)));
        assert_eq!(leap.month_name, "February");

        let common = build_month_calendar(2023, 2, None).unwrap();
        assert_eq!(common.days_in_month, 28);
        assert!(common.cells.contains(&Some(28)));
        assert!(!common.cells.contains(&Some(29)));
    }

    #[test]
    fn calendar_weekday_alignment_is_sunday_first() {
        // 2026-12-01 is a Tuesday: two blanks after Sunday and Monday.
        let dec = build_month_calendar(2026, 12, Some(7)).unwrap();
        assert_eq!(dec.leading_blanks, 2);
        assert_eq!(dec.today, Some(7));
        // 2026-01-01 is a Thursday.
        assert_eq!(
            build_month_calendar(2026, 1, None).unwrap().leading_blanks,
            4
        );
        // 1970-01-01 was a Thursday.
        assert_eq!(
            build_month_calendar(1970, 1, None).unwrap().leading_blanks,
            4
        );
        // 2024-02-01 was a Thursday.
        assert_eq!(
            build_month_calendar(2024, 2, None).unwrap().leading_blanks,
            4
        );
    }

    #[test]
    fn calendar_cells_are_padded_to_whole_weeks() {
        for (year, month) in [(2026, 1), (2026, 2), (2024, 2), (2026, 12), (1970, 1)] {
            let cal = build_month_calendar(year, month, None).unwrap();
            assert_eq!(cal.cells.len() % 7, 0, "{year}-{month}");
            assert!(cal.cells.len() >= cal.leading_blanks + cal.days_in_month as usize);
            assert!(cal.cells[..cal.leading_blanks].iter().all(Option::is_none));
            assert_eq!(cal.cells[cal.leading_blanks], Some(1));
            assert_eq!(
                cal.cells[cal.leading_blanks + cal.days_in_month as usize - 1],
                Some(cal.days_in_month)
            );
            assert_eq!(
                cal.cells.iter().flatten().count(),
                cal.days_in_month as usize
            );
        }
    }

    #[test]
    fn january_and_december_boundaries_wrap_across_years() {
        let jan = build_month_calendar(2026, 1, None).unwrap();
        assert_eq!(jan.cells.iter().flatten().next(), Some(&1));
        let dec = build_month_calendar(2026, 12, None).unwrap();
        assert_eq!(dec.cells.iter().flatten().last(), Some(&31));
        assert_eq!(
            days_from_civil(2027, 1, 1) - days_from_civil(2026, 12, 31),
            1
        );
        assert_eq!(
            civil_from_days(days_from_civil(2026, 12, 31) + 1),
            (2027, 1, 1)
        );
        assert_eq!(
            civil_from_days(days_from_civil(2026, 1, 1) - 1),
            (2025, 12, 31)
        );
    }

    #[test]
    fn invalid_months_and_today_outside_the_month_are_rejected() {
        assert!(build_month_calendar(2026, 0, None).is_none());
        assert!(build_month_calendar(2026, 13, None).is_none());
        assert_eq!(month_name(0), None);
        assert_eq!(month_name(13), None);
        assert_eq!(month_name(12), Some("December"));
        assert_eq!(
            build_month_calendar(2026, 12, Some(32)).unwrap().today,
            None
        );
        assert_eq!(build_month_calendar(2026, 12, Some(0)).unwrap().today, None);
        assert_eq!(
            build_month_calendar(2026, 12, Some(31)).unwrap().today,
            Some(31)
        );
    }

    #[test]
    fn parses_proc_meminfo_into_used_total_and_percent() {
        let raw = "\
MemTotal:       16384000 kB
MemFree:         1000000 kB
MemAvailable:    8192000 kB
Buffers:          100000 kB
";
        assert_eq!(parse_proc_meminfo(raw), (8000, 16000, 50));

        // MiB values are rounded, not truncated.
        assert_eq!(
            parse_proc_meminfo("MemTotal: 1000 kB\nMemAvailable: 488 kB\n"),
            (1, 1, 51)
        );
        // MemAvailable larger than MemTotal is clamped: nothing used.
        assert_eq!(
            parse_proc_meminfo("MemTotal: 2048 kB\nMemAvailable: 4096 kB\n"),
            (0, 2, 0)
        );
    }

    #[test]
    fn malformed_or_zero_meminfo_degrades_to_zeroes() {
        assert_eq!(parse_proc_meminfo(""), (0, 0, 0));
        assert_eq!(parse_proc_meminfo("not proc meminfo at all"), (0, 0, 0));
        assert_eq!(
            parse_proc_meminfo("MemTotal: abc kB\nMemAvailable: 12 kB"),
            (0, 0, 0)
        );
        assert_eq!(
            parse_proc_meminfo("MemTotal: 0 kB\nMemAvailable: 0 kB"),
            (0, 0, 0)
        );
        // Missing MemAvailable counts as fully used; missing MemTotal is unusable.
        assert_eq!(parse_proc_meminfo("MemTotal: 2048 kB"), (2, 2, 100));
        assert_eq!(parse_proc_meminfo("MemAvailable: 1024 kB"), (0, 0, 0));
    }

    #[test]
    fn formats_proc_uptime_for_days_hours_and_minutes() {
        assert_eq!(parse_proc_uptime("12345.67 23456.78\n"), "3h 25m");
        assert_eq!(parse_proc_uptime("90000.00 1.00"), "1d 1h");
        assert_eq!(parse_proc_uptime("300.5 100.0"), "5m");
        assert_eq!(parse_proc_uptime("59.9 100.0"), "0m");
        assert_eq!(parse_proc_uptime("0.0 0.0"), "0m");
    }

    #[test]
    fn malformed_proc_uptime_and_loadavg_fall_back_to_zero() {
        assert_eq!(parse_proc_uptime(""), "0m");
        assert_eq!(parse_proc_uptime("garbage"), "0m");
        assert_eq!(parse_proc_uptime("-5.0 1.0"), "0m");

        assert_eq!(parse_proc_loadavg("1.23 0.98 0.75 2/345 12345\n"), "1.23");
        assert_eq!(parse_proc_loadavg("0.5 0.2 0.1"), "0.50");
        assert_eq!(parse_proc_loadavg(""), "0.00");
        assert_eq!(parse_proc_loadavg("nonsense"), "0.00");
        assert_eq!(parse_proc_loadavg("-1.0 0.2"), "0.00");
    }
}
