//! Quick Settings state and control tiles for `hyprlume-shell`.

#![allow(dead_code)]

#[derive(Debug, Clone)]
pub struct QuickSettingsState {
    pub open: bool,
    pub brightness_percent: u8,
    pub wifi_label: String,
    pub wifi_connected: bool,
    /// Whether the inline output-device list under the volume pill is shown.
    pub output_list_expanded: bool,
}

impl Default for QuickSettingsState {
    fn default() -> Self {
        Self {
            open: false,
            brightness_percent: 78,
            wifi_label: "Disconnected".into(),
            wifi_connected: false,
            output_list_expanded: false,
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
            output_list_expanded: false,
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.output_list_expanded = false;
    }

    pub fn toggle_output_list(&mut self) {
        self.output_list_expanded = !self.output_list_expanded;
    }

    pub fn collapse_output_list(&mut self) {
        self.output_list_expanded = false;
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

    #[test]
    fn output_list_toggles_collapses_and_close_resets_it() {
        let mut qs = QuickSettingsState::sample();
        assert!(!qs.output_list_expanded);

        qs.toggle_output_list();
        assert!(qs.output_list_expanded);
        qs.toggle_output_list();
        assert!(!qs.output_list_expanded);

        qs.toggle_output_list();
        qs.collapse_output_list();
        assert!(!qs.output_list_expanded);

        qs.toggle_output_list();
        qs.open = true;
        qs.close();
        assert!(!qs.open);
        assert!(!qs.output_list_expanded);
    }
}
