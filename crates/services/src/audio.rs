//! Audio (PipeWire/WirePlumber) and media (MPRIS over D-Bus) controller for `hyprlume-shell`.

use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioDevice {
    pub id: u32,
    pub name: String,
    pub is_default: bool,
    pub volume: f32,
    pub muted: bool,
}

/// One playing application's PipeWire output stream (`Stream/Output/Audio`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppStream {
    /// PipeWire node id, as shown by `pw-dump` / `wpctl status`.
    pub id: u32,
    /// `application.name` when known, else the media/node name.
    pub name: String,
    /// Per-app volume, 0.0..=1.0.
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaPlayer {
    pub bus_name: String,
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Playback position reported by MPRIS, in microseconds.
    #[serde(default)]
    pub position_us: Option<u64>,
    /// Track length reported by MPRIS, in microseconds.
    #[serde(default)]
    pub duration_us: Option<u64>,
}

impl MediaPlayer {
    /// Position as a `0.0..=1.0` fraction when both position and length are known.
    pub fn progress_fraction(&self) -> Option<f32> {
        let duration = self.duration_us.filter(|duration| *duration > 0)?;
        let position = self.position_us.unwrap_or(0).min(duration);
        Some((position as f32 / duration as f32).clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioState {
    pub available: bool,
    pub outputs: Vec<AudioDevice>,
    pub inputs: Vec<AudioDevice>,
    /// Per-application output streams for the mixer in the Sound sheet.
    #[serde(default)]
    pub streams: Vec<AppStream>,
    pub active_player: Option<MediaPlayer>,
}

impl AudioState {
    pub fn default_output(&self) -> Option<&AudioDevice> {
        self.outputs
            .iter()
            .find(|d| d.is_default)
            .or_else(|| self.outputs.first())
    }

    pub fn default_input(&self) -> Option<&AudioDevice> {
        self.inputs
            .iter()
            .find(|d| d.is_default)
            .or_else(|| self.inputs.first())
    }

    pub fn set_default_output(&mut self, id: u32) {
        for dev in &mut self.outputs {
            dev.is_default = dev.id == id;
        }
    }

    pub fn set_default_input(&mut self, id: u32) {
        for dev in &mut self.inputs {
            dev.is_default = dev.id == id;
        }
    }

    /// The default output, falling back to the first device like [`Self::default_output`].
    fn default_output_mut(&mut self) -> Option<&mut AudioDevice> {
        if let Some(index) = self.outputs.iter().position(|d| d.is_default) {
            self.outputs.get_mut(index)
        } else {
            self.outputs.first_mut()
        }
    }

    /// Toggle mute on the effective default output; `None` when there is no output at all.
    pub fn toggle_output_mute(&mut self) -> Option<bool> {
        let dev = self.default_output_mut()?;
        dev.muted = !dev.muted;
        Some(dev.muted)
    }

    pub fn toggle_input_mute(&mut self) -> bool {
        if let Some(dev) = self.inputs.iter_mut().find(|d| d.is_default) {
            dev.muted = !dev.muted;
            return dev.muted;
        }
        false
    }

    /// Adjust volume on the effective default output; `None` when there is no output at all.
    pub fn adjust_output_volume(&mut self, delta: f32) -> Option<u8> {
        let dev = self.default_output_mut()?;
        dev.muted = false;
        dev.volume = (dev.volume + delta).clamp(0.0, 1.0);
        Some((dev.volume * 100.0).round() as u8)
    }

    /// Set one app stream's volume (0.0..=1.0) and unmute it, returning the
    /// whole-percent value applied. `None` when the stream is gone.
    pub fn set_stream_volume(&mut self, id: u32, fraction: f32) -> Option<u8> {
        let stream = self.streams.iter_mut().find(|s| s.id == id)?;
        stream.muted = false;
        stream.volume = fraction.clamp(0.0, 1.0);
        Some((stream.volume * 100.0).round() as u8)
    }

    /// Toggle mute on one app stream; `None` when the stream is gone.
    pub fn toggle_stream_mute(&mut self, id: u32) -> Option<bool> {
        let stream = self.streams.iter_mut().find(|s| s.id == id)?;
        stream.muted = !stream.muted;
        Some(stream.muted)
    }

    pub fn toggle_playback(&mut self) -> Option<bool> {
        if let Some(player) = &mut self.active_player {
            player.playing = !player.playing;
            return Some(player.playing);
        }
        None
    }

    /// Query live default sink volume/mute from WirePlumber (`wpctl`), falling back cleanly if unavailable.
    pub fn refresh_from_pipewire(&mut self) -> bool {
        let output = match Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
            .output()
        {
            Ok(out) if out.status.success() => out,
            _ => return false,
        };
        let text = String::from_utf8_lossy(&output.stdout);
        let Some((volume, muted)) = parse_wpctl_volume(&text) else {
            return false;
        };
        self.available = true;
        if let Some(dev) = self.outputs.iter_mut().find(|d| d.is_default) {
            dev.volume = volume;
            dev.muted = muted;
        } else {
            self.outputs.push(AudioDevice {
                id: 1,
                name: "System Output".into(),
                is_default: true,
                volume,
                muted,
            });
        }
        true
    }

    pub fn sample() -> Self {
        Self {
            available: true,
            outputs: vec![
                AudioDevice {
                    id: 1,
                    name: "Caldera Studio Monitors".into(),
                    is_default: true,
                    volume: 0.64,
                    muted: false,
                },
                AudioDevice {
                    id: 2,
                    name: "AirPods Pro · Bluetooth".into(),
                    is_default: false,
                    volume: 0.52,
                    muted: false,
                },
                AudioDevice {
                    id: 3,
                    name: "HDMI Display Audio".into(),
                    is_default: false,
                    volume: 0.80,
                    muted: false,
                },
            ],
            inputs: vec![
                AudioDevice {
                    id: 10,
                    name: "Built-in Array Mic".into(),
                    is_default: true,
                    volume: 0.80,
                    muted: true,
                },
                AudioDevice {
                    id: 11,
                    name: "USB Condenser".into(),
                    is_default: false,
                    volume: 0.72,
                    muted: false,
                },
            ],
            streams: vec![
                AppStream {
                    id: 60,
                    name: "Firefox".into(),
                    volume: 0.64,
                    muted: false,
                },
                AppStream {
                    id: 61,
                    name: "Spotify".into(),
                    volume: 0.32,
                    muted: false,
                },
            ],
            active_player: Some(MediaPlayer {
                bus_name: "org.mpris.MediaPlayer2.sample".into(),
                identity: "Music".into(),
                title: "Obsidian Drift".into(),
                artist: "Caldera Sessions".into(),
                playing: true,
                position_us: Some(96_000_000),
                duration_us: Some(240_000_000),
            }),
        }
    }
}

/// Apply volume to `@DEFAULT_AUDIO_SINK@` via `wpctl` on live Linux sessions.
pub fn apply_pipewire_volume(fraction: f32) {
    let clamped = fraction.clamp(0.0, 1.0);
    let _ = crate::process::spawn_reaped(Command::new("wpctl").args([
        "set-volume",
        "@DEFAULT_AUDIO_SINK@",
        &format!("{clamped:.2}"),
    ]));
}

/// Toggle `@DEFAULT_AUDIO_SINK@` mute via `wpctl` on live Linux sessions.
pub fn apply_pipewire_mute(muted: bool) {
    let _ = crate::process::spawn_reaped(Command::new("wpctl").args([
        "set-mute",
        "@DEFAULT_AUDIO_SINK@",
        if muted { "1" } else { "0" },
    ]));
}

/// Apply a volume to one app stream node via `wpctl set-volume <id>`.
pub fn apply_pipewire_stream_volume(id: u32, fraction: f32) {
    let clamped = fraction.clamp(0.0, 1.0);
    let _ = crate::process::spawn_reaped(Command::new("wpctl").args([
        "set-volume",
        &id.to_string(),
        &format!("{clamped:.2}"),
    ]));
}

/// Toggle mute on one app stream node via `wpctl set-mute <id>`.
pub fn apply_pipewire_stream_mute(id: u32, muted: bool) {
    let _ = crate::process::spawn_reaped(Command::new("wpctl").args([
        "set-mute",
        &id.to_string(),
        if muted { "1" } else { "0" },
    ]));
}

/// Dispatch an MPRIS transport action (`PlayPause`, `Next`, `Previous`) via `playerctl` or `busctl`.
pub fn dispatch_mpris_action(action: &str) {
    let playerctl_arg = match action {
        "PlayPause" => "play-pause",
        "Next" => "next",
        "Previous" => "previous",
        _ => return,
    };
    let _ = crate::process::spawn_reaped(Command::new("playerctl").arg(playerctl_arg));
}

/// Parse `wpctl get-volume` stdout such as `"Volume: 0.64"` or `"Volume: 0.40 [MUTED]"`.
pub fn parse_wpctl_volume(raw: &str) -> Option<(f32, bool)> {
    let trimmed = raw.trim();
    let muted = trimmed.contains("[MUTED]");
    let number = trimmed
        .strip_prefix("Volume:")?
        .split_whitespace()
        .next()?
        .parse::<f32>()
        .ok()?;
    Some((number.clamp(0.0, 1.5), muted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_volume_and_mutates_audio_state() {
        assert_eq!(parse_wpctl_volume("Volume: 0.64\n"), Some((0.64, false)));
        assert_eq!(
            parse_wpctl_volume("Volume: 0.40 [MUTED]\n"),
            Some((0.40, true))
        );
        assert_eq!(parse_wpctl_volume("unexpected"), None);

        let mut state = AudioState::sample();
        assert_eq!(state.default_output().unwrap().id, 1);
        state.set_default_output(2);
        assert_eq!(state.default_output().unwrap().id, 2);

        let pct = state.adjust_output_volume(0.10);
        assert_eq!(pct, Some(62));
        assert_eq!(state.toggle_output_mute(), Some(true));
        assert_eq!(state.toggle_playback(), Some(false));
    }

    #[test]
    fn volume_and_mute_fall_back_to_first_output_when_none_is_default() {
        let mut state = AudioState {
            available: true,
            outputs: vec![AudioDevice {
                id: 7,
                name: "Fallback Output".into(),
                is_default: false,
                volume: 0.40,
                muted: false,
            }],
            ..AudioState::default()
        };

        // No device is marked default: operate on the first, never return a silencing 0.
        assert_eq!(state.adjust_output_volume(0.10), Some(50));
        assert_eq!(state.outputs[0].volume, 0.50);
        assert_eq!(state.toggle_output_mute(), Some(true));
        assert!(state.outputs[0].muted);

        let mut sampled = AudioState::sample();
        assert_eq!(sampled.streams.len(), 2);
        assert_eq!(sampled.set_stream_volume(60, 0.5), Some(50));
        assert_eq!(sampled.set_stream_volume(999, 0.5), None);
        assert_eq!(sampled.toggle_stream_mute(61), Some(true));
        assert_eq!(sampled.toggle_stream_mute(999), None);
        assert_eq!(sampled.set_stream_volume(61, 2.0), Some(100));
        assert!(!sampled.streams.iter().find(|s| s.id == 61).unwrap().muted);

        // Truly no output: callers must be told to skip wpctl instead of muting.
        let mut empty = AudioState::default();
        assert_eq!(empty.adjust_output_volume(0.10), None);
        assert_eq!(empty.toggle_output_mute(), None);
    }
}
