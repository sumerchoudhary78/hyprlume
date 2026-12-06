//! Audio (PipeWire) and media (MPRIS) state models for `hyprlume-shell`.
//!
//! Native PipeWire/MPRIS D-Bus wiring lands in Phase 3; this module provides
//! the shared state contract and sample data for Phase 1 UI surfaces.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioDevice {
    pub id: u32,
    pub name: String,
    pub is_default: bool,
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
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioState {
    pub available: bool,
    pub outputs: Vec<AudioDevice>,
    pub inputs: Vec<AudioDevice>,
    pub active_player: Option<MediaPlayer>,
}

impl AudioState {
    pub fn default_output(&self) -> Option<&AudioDevice> {
        self.outputs
            .iter()
            .find(|d| d.is_default)
            .or_else(|| self.outputs.first())
    }

    pub fn sample() -> Self {
        Self {
            available: true,
            outputs: vec![AudioDevice {
                id: 1,
                name: "Caldera Speakers".into(),
                is_default: true,
                volume: 0.64,
                muted: false,
            }],
            inputs: vec![AudioDevice {
                id: 2,
                name: "Built-in Microphone".into(),
                is_default: true,
                volume: 0.80,
                muted: true,
            }],
            active_player: Some(MediaPlayer {
                bus_name: "org.mpris.MediaPlayer2.sample".into(),
                identity: "Music".into(),
                title: "Obsidian Drift".into(),
                artist: "Caldera Sessions".into(),
                playing: false,
            }),
        }
    }
}
