//! Fast readings for the top bar: CPU / memory / network history for the
//! sparklines, privacy (microphone, camera) and Caps Lock.
//!
//! Sampled every [`SAMPLE_INTERVAL`] only while a module that needs them is
//! shown, so an idle bar with those modules off costs nothing. Parsers are
//! pure functions over `/proc` and `pw-dump` text so they are testable.

use std::collections::VecDeque;
use std::time::Duration;

pub const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);
/// Points kept per sparkline (2 minutes at the sample interval).
pub const HISTORY: usize = 60;

/// Rolling series for one sparkline.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Series {
    pub points: VecDeque<f32>,
}

impl Series {
    pub fn push(&mut self, value: f32) {
        if self.points.len() == HISTORY {
            self.points.pop_front();
        }
        self.points.push_back(value);
    }

    pub fn last(&self) -> Option<f32> {
        self.points.back().copied()
    }
}

/// Everything the bar's status modules show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BarStatus {
    /// CPU busy percent (0..=100).
    pub cpu: Series,
    /// Memory used percent (0..=100).
    pub memory: Series,
    /// Network receive + transmit, bytes per second.
    pub network: Series,
    pub mic_in_use: bool,
    pub camera_in_use: bool,
    pub caps_lock: bool,
    /// Default microphone muted (`wpctl`), for the mic-mute OSD.
    pub mic_muted: bool,
    /// Keyboard backlight percent when the machine has one (`None`
    /// otherwise), for the backlight OSD.
    pub kbd_backlight: Option<u8>,
}

impl BarStatus {
    /// Plausible readings for `--demo`.
    pub fn sample() -> Self {
        let mut status = Self::default();
        for i in 0..HISTORY {
            let t = i as f32 / 6.0;
            status
                .cpu
                .push(22.0 + 14.0 * t.sin() + 6.0 * (t * 2.7).cos());
            status.memory.push(46.0 + 3.0 * (t / 3.0).sin());
            status
                .network
                .push((180_000.0 * (t * 1.3).sin().max(0.0)).max(2_000.0));
        }
        status.mic_in_use = true;
        status
    }
}

/// Aggregate CPU jiffies from the first line of `/proc/stat`: (busy, total).
pub fn parse_proc_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let values: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse().ok())
        .collect();
    if values.len() < 4 {
        return None;
    }
    let total: u64 = values.iter().take(8).sum();
    // idle + iowait count as not busy.
    let idle = values[3] + values.get(4).copied().unwrap_or(0);
    Some((total.saturating_sub(idle), total))
}

/// CPU busy percent between two `/proc/stat` readings.
pub fn cpu_percent(prev: (u64, u64), now: (u64, u64)) -> f32 {
    let busy = now.0.saturating_sub(prev.0) as f32;
    let total = now.1.saturating_sub(prev.1) as f32;
    if total <= 0.0 {
        0.0
    } else {
        (busy / total * 100.0).clamp(0.0, 100.0)
    }
}

/// Memory used percent from `/proc/meminfo` (MemTotal - MemAvailable).
pub fn parse_meminfo(text: &str) -> Option<f32> {
    let field = |name: &str| {
        text.lines()
            .find(|l| l.starts_with(name))?
            .split_whitespace()
            .nth(1)?
            .parse::<f64>()
            .ok()
    };
    let total = field("MemTotal:")?;
    let available = field("MemAvailable:")?;
    if total <= 0.0 {
        return None;
    }
    Some((((total - available) / total) * 100.0).clamp(0.0, 100.0) as f32)
}

/// Total bytes received + sent by every interface except loopback, from
/// `/proc/net/dev`.
pub fn parse_net_dev(text: &str) -> u64 {
    text.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            if name.trim() == "lo" {
                return None;
            }
            let fields: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            Some(fields.first().copied().unwrap_or(0) + fields.get(8).copied().unwrap_or(0))
        })
        .sum()
}

/// Microphone and camera use from `pw-dump` JSON: a running capture stream
/// (`Stream/Input/Audio` or `Stream/Input/Video`) owned by another process.
/// Monitor captures (recording what plays, like the shell's own visualizer)
/// are not microphone use.
pub fn parse_pw_dump(json: &str, own_pid: u32) -> (bool, bool) {
    let Ok(serde_json::Value::Array(objects)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return (false, false);
    };
    let mut mic = false;
    let mut camera = false;
    for object in &objects {
        let info = &object["info"];
        if info["state"].as_str() != Some("running") {
            continue;
        }
        let props = &info["props"];
        let pid = props["application.process.id"]
            .as_u64()
            .or_else(|| props["application.process.id"].as_str()?.parse().ok());
        if pid == Some(u64::from(own_pid)) {
            continue;
        }
        let monitor = props["stream.capture.sink"].as_bool() == Some(true)
            || props["stream.capture.sink"].as_str() == Some("true")
            || props["target.object"]
                .as_str()
                .is_some_and(|t| t.ends_with(".monitor"));
        match props["media.class"].as_str() {
            Some("Stream/Input/Audio") if !monitor => mic = true,
            Some("Stream/Input/Video") => camera = true,
            _ => {}
        }
    }
    (mic, camera)
}

/// Percent for an LED brightness reading; `0` is a real reading (off),
/// unlike display backlight which clamps to a visible minimum.
pub fn parse_led_percent(brightness: u32, max_brightness: u32) -> Option<u8> {
    if max_brightness == 0 {
        return None;
    }
    Some(((brightness.min(max_brightness) as u64 * 100) / max_brightness as u64) as u8)
}

/// Keyboard backlight percent from an LED sysfs directory: the first
/// `*kbd_backlight*` entry with a readable brightness/max pair.
pub fn read_keyboard_backlight_from(dir: &std::path::Path) -> Option<u8> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .contains("kbd_backlight")
        {
            continue;
        }
        let brightness = std::fs::read_to_string(entry.path().join("brightness"))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()?;
        let max = std::fs::read_to_string(entry.path().join("max_brightness"))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()?;
        if let Some(percent) = parse_led_percent(brightness, max) {
            return Some(percent);
        }
    }
    None
}

/// Keyboard backlight percent (`/sys/class/leds/*kbd_backlight*`), if the
/// machine exposes one.
pub fn read_keyboard_backlight() -> Option<u8> {
    read_keyboard_backlight_from(std::path::Path::new("/sys/class/leds"))
}

/// Whether any Caps Lock LED is lit (`/sys/class/leds/*capslock*/brightness`).
pub fn read_caps_lock() -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/class/leds") else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_name().to_string_lossy().contains("capslock")
            && std::fs::read_to_string(entry.path().join("brightness"))
                .map(|v| v.trim() != "0")
                .unwrap_or(false)
    })
}

/// Stateful sampler: keeps the previous counters to turn them into rates.
#[derive(Debug, Default)]
pub struct Sampler {
    prev_cpu: Option<(u64, u64)>,
    prev_net: Option<u64>,
}

/// What to sample this round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wants {
    pub graphs: bool,
    pub privacy: bool,
    pub caps_lock: bool,
    /// Keyboard-backlight sysfs reads (for the backlight OSD).
    pub kbd_backlight: bool,
    /// Pending-updates checks (slow; see [`crate::updates`]).
    pub updates: bool,
}

impl Wants {
    /// Whether the fast sampler has anything to do.
    pub fn any(self) -> bool {
        self.graphs || self.privacy || self.caps_lock || self.kbd_backlight
    }
}

impl Sampler {
    /// Take one sample into `status`. Blocking (reads `/proc`, runs `pw-dump`):
    /// call it off the UI thread.
    pub fn sample(&mut self, status: &mut BarStatus, wants: Wants) {
        if wants.graphs {
            if let Some(now) = std::fs::read_to_string("/proc/stat")
                .ok()
                .as_deref()
                .and_then(parse_proc_stat)
            {
                if let Some(prev) = self.prev_cpu {
                    status.cpu.push(cpu_percent(prev, now));
                }
                self.prev_cpu = Some(now);
            }
            if let Some(memory) = std::fs::read_to_string("/proc/meminfo")
                .ok()
                .as_deref()
                .and_then(parse_meminfo)
            {
                status.memory.push(memory);
            }
            if let Ok(text) = std::fs::read_to_string("/proc/net/dev") {
                let now = parse_net_dev(&text);
                if let Some(prev) = self.prev_net {
                    let rate = now.saturating_sub(prev) as f32 / SAMPLE_INTERVAL.as_secs_f32();
                    status.network.push(rate);
                }
                self.prev_net = Some(now);
            }
        }
        if wants.privacy {
            let (mic, camera) = std::process::Command::new("pw-dump")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| parse_pw_dump(&String::from_utf8_lossy(&out.stdout), std::process::id()))
                .unwrap_or((false, false));
            status.mic_in_use = mic;
            status.camera_in_use = camera;
            // Default-source mute for the mic-mute OSD (same wpctl
            // output format as the sink volume).
            if let Ok(out) = std::process::Command::new("wpctl")
                .args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
            {
                if out.status.success() {
                    if let Some((_, muted)) = hyprlume_services::audio::parse_wpctl_volume(
                        &String::from_utf8_lossy(&out.stdout),
                    ) {
                        status.mic_muted = muted;
                    }
                }
            }
        }
        if wants.caps_lock {
            status.caps_lock = read_caps_lock();
        }
        if wants.kbd_backlight {
            status.kbd_backlight = read_keyboard_backlight();
        }
    }
}

/// Caps Lock is polled this often (a sysfs read), so the indicator feels live.
const CAPS_INTERVAL: Duration = Duration::from_millis(400);

/// Run the sampler on the tokio runtime. A new [`BarStatus`] is sent only when
/// a reading changed; with nothing wanted the task sleeps until `wants` does.
pub fn spawn_worker(
    mut wants: tokio::sync::watch::Receiver<Wants>,
) -> tokio::sync::mpsc::UnboundedReceiver<BarStatus> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut status = BarStatus::default();
        let mut sampler = Sampler::default();
        let mut last_slow: Option<std::time::Instant> = None;
        loop {
            let want = *wants.borrow_and_update();
            if !want.any() {
                if wants.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let mut next = status.clone();
            if want.caps_lock {
                next.caps_lock = read_caps_lock();
            }
            if want.kbd_backlight {
                next.kbd_backlight = read_keyboard_backlight();
            }
            let slow_due = last_slow.is_none_or(|at| at.elapsed() >= SAMPLE_INTERVAL);
            if slow_due && (want.graphs || want.privacy) {
                last_slow = Some(std::time::Instant::now());
                let slow = Wants {
                    caps_lock: false,
                    kbd_backlight: false,
                    ..want
                };
                let result = tokio::task::spawn_blocking(move || {
                    sampler.sample(&mut next, slow);
                    (sampler, next)
                })
                .await;
                match result {
                    Ok((s, n)) => {
                        sampler = s;
                        next = n;
                    }
                    Err(_) => return,
                }
            }
            if next != status {
                status = next;
                if tx.send(status.clone()).is_err() {
                    return;
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(CAPS_INTERVAL) => {}
                changed = wants.changed() => if changed.is_err() { return },
            }
        }
    });
    rx
}

/// A user-visible hardware state change worth an OSD (#54).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdEvent {
    CapsLock(bool),
    MicMuted(bool),
    KbdBacklight(u8),
}

/// Diff two readings into the OSD events between them. Callers skip the
/// first reading (no previous state) so startup never flashes an OSD.
pub fn osd_events(prev: &BarStatus, next: &BarStatus) -> Vec<OsdEvent> {
    let mut events = Vec::new();
    if prev.caps_lock != next.caps_lock {
        events.push(OsdEvent::CapsLock(next.caps_lock));
    }
    if prev.mic_muted != next.mic_muted {
        events.push(OsdEvent::MicMuted(next.mic_muted));
    }
    if let (Some(percent), Some(previous)) = (next.kbd_backlight, prev.kbd_backlight) {
        if percent != previous {
            events.push(OsdEvent::KbdBacklight(percent));
        }
    }
    events
}

/// Compact keyboard-layout badge: `English (US)` -> `EN`, `German` -> `DE`
/// for the common XKB names, otherwise the first two letters.
pub fn layout_badge(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    const KNOWN: [(&str, &str); 14] = [
        ("english", "EN"),
        ("german", "DE"),
        ("french", "FR"),
        ("spanish", "ES"),
        ("italian", "IT"),
        ("portuguese", "PT"),
        ("russian", "RU"),
        ("ukrainian", "UK"),
        ("polish", "PL"),
        ("dutch", "NL"),
        ("swedish", "SV"),
        ("japanese", "JA"),
        ("hindi", "HI"),
        ("arabic", "AR"),
    ];
    if let Some((_, code)) = KNOWN.iter().find(|(lang, _)| lower.starts_with(lang)) {
        return (*code).to_owned();
    }
    name.chars()
        .filter(|c| c.is_alphabetic())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// Short rate label: `0 B/s`, `12 KB/s`, `3.4 MB/s`.
pub fn rate_label(bytes_per_sec: f32) -> String {
    let b = bytes_per_sec.max(0.0);
    if b >= 1_000_000.0 {
        format!("{:.1} MB/s", b / 1_000_000.0)
    } else if b >= 1_000.0 {
        format!("{:.0} KB/s", b / 1_000.0)
    } else {
        format!("{b:.0} B/s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_comes_from_jiffy_deltas() {
        let a = parse_proc_stat("cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 1 2 3 4\n").expect("a");
        let b = parse_proc_stat("cpu  150 0 150 800 100 0 0 0 0 0\n").expect("b");
        assert_eq!(a, (200, 1000));
        assert!((cpu_percent(a, b) - 50.0).abs() < 0.01);
        assert_eq!(cpu_percent(b, b), 0.0);
        assert_eq!(parse_proc_stat("intr 1 2"), None);
    }

    #[test]
    fn memory_uses_available_not_free() {
        let text = "MemTotal:       16000000 kB\nMemFree:         1000000 kB\nMemAvailable:    4000000 kB\n";
        assert!((parse_meminfo(text).expect("mem") - 75.0).abs() < 0.01);
        assert_eq!(parse_meminfo("MemTotal: 0 kB\n"), None);
    }

    #[test]
    fn network_total_skips_loopback() {
        let text = "Inter-|   Receive                            |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 5000 10 0 0 0 0 0 0 5000 10 0 0 0 0 0 0\n wlan0: 1200 5 0 0 0 0 0 0 300 3 0 0 0 0 0 0\n  eth0: 100 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n";
        assert_eq!(parse_net_dev(text), 1600);
    }

    #[test]
    fn privacy_detects_capture_streams_of_other_apps() {
        let dump = r#"[
            {"type":"PipeWire:Interface:Node","info":{"state":"running","props":{"media.class":"Stream/Input/Audio","application.process.id":4242,"target.object":"alsa_input.pci-0000_04_00.6.analog-stereo"}}},
            {"type":"PipeWire:Interface:Node","info":{"state":"idle","props":{"media.class":"Stream/Input/Video","application.process.id":4243}}}
        ]"#;
        assert_eq!(parse_pw_dump(dump, 1), (true, false));

        let camera = r#"[{"info":{"state":"running","props":{"media.class":"Stream/Input/Video","application.process.id":"77"}}}]"#;
        assert_eq!(parse_pw_dump(camera, 1), (false, true));

        // Our own visualizer recording the speaker monitor is neither.
        let own = r#"[
            {"info":{"state":"running","props":{"media.class":"Stream/Input/Audio","application.process.id":10,"stream.capture.sink":"true"}}},
            {"info":{"state":"running","props":{"media.class":"Stream/Input/Audio","application.process.id":11,"target.object":"alsa_output.x.monitor"}}},
            {"info":{"state":"running","props":{"media.class":"Stream/Input/Audio","application.process.id":12}}}
        ]"#;
        assert_eq!(parse_pw_dump(own, 12), (false, false));
        assert_eq!(parse_pw_dump("not json", 1), (false, false));
    }

    #[test]
    fn series_keep_a_bounded_history() {
        let mut s = Series::default();
        for i in 0..(HISTORY + 5) {
            s.push(i as f32);
        }
        assert_eq!(s.points.len(), HISTORY);
        assert_eq!(s.points.front().copied(), Some(5.0));
        assert_eq!(s.last(), Some((HISTORY + 4) as f32));
    }

    #[test]
    fn layout_badges_are_short_codes() {
        assert_eq!(layout_badge("English (US)"), "EN");
        assert_eq!(layout_badge("German (no dead keys)"), "DE");
        assert_eq!(layout_badge("Czech"), "CZ");
        assert_eq!(layout_badge(""), "");
    }

    #[test]
    fn osd_events_fire_only_on_transitions() {
        let mut prev = BarStatus::default();
        assert!(osd_events(&prev, &prev).is_empty());
        prev.caps_lock = true;
        prev.mic_muted = true;
        prev.kbd_backlight = Some(40);
        let next = BarStatus {
            caps_lock: false,
            mic_muted: false,
            kbd_backlight: Some(80),
            ..BarStatus::default()
        };
        assert_eq!(
            osd_events(&prev, &next),
            [
                OsdEvent::CapsLock(false),
                OsdEvent::MicMuted(false),
                OsdEvent::KbdBacklight(80),
            ]
        );
        // Backlight appearing/disappearing is not a level change.
        let mut no_kbd = next.clone();
        no_kbd.kbd_backlight = None;
        assert!(!osd_events(&next, &no_kbd)
            .iter()
            .any(|e| matches!(e, OsdEvent::KbdBacklight(_))));
    }

    #[test]
    fn keyboard_backlight_reads_led_sysfs_and_tolerates_absence() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_keyboard_backlight_from(dir.path()), None);
        let led = dir.path().join("input3::kbd_backlight");
        std::fs::create_dir(&led).unwrap();
        std::fs::write(led.join("brightness"), "3\n").unwrap();
        std::fs::write(led.join("max_brightness"), "4\n").unwrap();
        assert_eq!(read_keyboard_backlight_from(dir.path()), Some(75));
        assert_eq!(parse_led_percent(0, 4), Some(0));
        assert_eq!(parse_led_percent(9, 4), Some(100));
        assert_eq!(parse_led_percent(1, 0), None);
    }

    #[test]
    fn rates_read_naturally() {
        assert_eq!(rate_label(512.0), "512 B/s");
        assert_eq!(rate_label(12_400.0), "12 KB/s");
        assert_eq!(rate_label(3_400_000.0), "3.4 MB/s");
    }
}
