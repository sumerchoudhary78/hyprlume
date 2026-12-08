//! Quick Settings state and control tiles for `hyprlume-shell`.

#![allow(dead_code)]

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_settings_clamps_brightness() {
        let mut qs = QuickSettingsState::sample();
        qs.set_brightness(0);
        assert_eq!(qs.brightness_percent, 5);
        qs.set_brightness(140);
        assert_eq!(qs.brightness_percent, 100);
    }
}
