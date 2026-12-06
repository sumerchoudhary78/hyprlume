//! Quick Settings state and control tiles for `hyprlume-shell`.

#![cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]

use hyprlume_services::audio::AudioState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickTileId {
    Connections,
    Sound,
    DoNotDisturb,
    GlassEffects,
    DesktopTools,
    AppTray,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickTileModel {
    pub id: QuickTileId,
    pub badge: &'static str,
    pub title: &'static str,
    pub detail: String,
    pub highlighted: bool,
}

#[derive(Debug, Clone)]
pub struct QuickSettingsState {
    pub open: bool,
    pub brightness_percent: u8,
    pub wifi_label: String,
    pub wifi_connected: bool,
}

impl Default for QuickSettingsState {
    fn default() -> Self {
        Self {
            open: false,
            brightness_percent: 78,
            wifi_label: "Disconnected".into(),
            wifi_connected: false,
        }
    }
}

impl QuickSettingsState {
    pub fn sample() -> Self {
        Self {
            open: false,
            brightness_percent: 78,
            wifi_label: "Orbital uplink".into(),
            wifi_connected: true,
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn set_brightness(&mut self, percent: u8) {
        self.brightness_percent = percent.clamp(5, 100);
    }

    pub fn tiles(
        &self,
        audio: &AudioState,
        dnd: bool,
        reduced_effects: bool,
        tray_count: usize,
    ) -> Vec<QuickTileModel> {
        let sound_detail = audio
            .default_output()
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Sound & media".into());
        vec![
            QuickTileModel {
                id: QuickTileId::Connections,
                badge: "WF",
                title: "Connections",
                detail: self.wifi_label.clone(),
                highlighted: self.wifi_connected,
            },
            QuickTileModel {
                id: QuickTileId::Sound,
                badge: "AU",
                title: "Sound",
                detail: sound_detail,
                highlighted: false,
            },
            QuickTileModel {
                id: QuickTileId::DoNotDisturb,
                badge: "DN",
                title: "Do not disturb",
                detail: if dnd { "On".into() } else { "Off".into() },
                highlighted: dnd,
            },
            QuickTileModel {
                id: QuickTileId::GlassEffects,
                badge: "LG",
                title: "Liquid glass",
                detail: if reduced_effects {
                    "Reduced".into()
                } else {
                    "Active".into()
                },
                highlighted: !reduced_effects,
            },
            QuickTileModel {
                id: QuickTileId::DesktopTools,
                badge: "DT",
                title: "Desktop tools",
                detail: "Clipboard & capture".into(),
                highlighted: false,
            },
            QuickTileModel {
                id: QuickTileId::AppTray,
                badge: "TR",
                title: "App tray",
                detail: if tray_count == 0 {
                    "Background apps".into()
                } else {
                    format!("{tray_count} active")
                },
                highlighted: tray_count > 0,
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_settings_clamps_brightness_and_builds_six_tiles() {
        let mut qs = QuickSettingsState::sample();
        qs.set_brightness(0);
        assert_eq!(qs.brightness_percent, 5);
        qs.set_brightness(140);
        assert_eq!(qs.brightness_percent, 100);

        let tiles = qs.tiles(&AudioState::sample(), true, false, 2);
        assert_eq!(tiles.len(), 6);
        assert!(tiles[0].highlighted);
        assert!(tiles[2].highlighted);
        assert!(tiles[3].highlighted);
        assert_eq!(tiles[5].detail, "2 active");
    }
}
