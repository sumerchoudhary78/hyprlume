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
    /// Night Light daemon running (wlsunset/gammastep child kept in the model).
    pub night_light: bool,
    /// A gamma tool was found on PATH; the tile hides entirely without one.
    pub night_light_available: bool,
    /// Idle/sleep inhibition held (`systemd-inhibit` child kept in the model).
    pub keep_awake: bool,
}

impl Default for QuickSettingsState {
    fn default() -> Self {
        Self {
            open: false,
            brightness_percent: 78,
            wifi_label: "Disconnected".into(),
            wifi_connected: false,
            output_list_expanded: false,
            night_light: false,
            night_light_available: false,
            keep_awake: false,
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
            night_light: false,
            night_light_available: true,
            keep_awake: false,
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

    /// Tile detail for Night Light at `now_minutes` since local midnight: the
    /// daemon owns the schedule, so an enabled tile reads "Scheduled" by day
    /// and "On" inside the configured window.
    pub fn night_light_detail(
        &self,
        schedule: &hyprlume_services::config::NightLight,
        now_minutes: u16,
    ) -> String {
        if !self.night_light_available {
            "Unavailable".into()
        } else if !self.night_light {
            "Off".into()
        } else if schedule.is_night_at(now_minutes) {
            "On".into()
        } else {
            "Scheduled".into()
        }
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
    fn night_light_detail_follows_availability_toggle_and_schedule() {
        use hyprlume_services::config::NightLight;
        let schedule = NightLight::default(); // 20:00–07:00
        let mut qs = QuickSettingsState::sample();
        assert_eq!(qs.night_light_detail(&schedule, 22 * 60), "Off");

        qs.night_light = true;
        assert_eq!(qs.night_light_detail(&schedule, 22 * 60), "On");
        assert_eq!(qs.night_light_detail(&schedule, 3 * 60), "On");
        assert_eq!(qs.night_light_detail(&schedule, 12 * 60), "Scheduled");

        qs.night_light_available = false;
        assert_eq!(qs.night_light_detail(&schedule, 22 * 60), "Unavailable");
        assert!(!QuickSettingsState::default().night_light_available);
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
