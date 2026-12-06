//! Regression test suite for `hyprlume-shell` state transitions, keyboard navigation,
//! theme invariants, and hardware parsers.

#[cfg(test)]
mod tests {
    use crate::live::{parse_backlight_percent, parse_battery_reading, parse_nmcli_wifi};
    use crate::overlays::{ActiveSheet, PendingPowerAction};
    use crate::state::{LauncherMode, OsdFeedback, ShellState};
    use hyprlume_comp_client::{CompEvent, CompState, Window, WindowLayout, Workspace};
    use hyprlume_services::config::Accent;
    use hyprlume_services::desktop::sample_apps;
    use hyprlume_ui::CalderaTheme;
    use std::time::{Duration, Instant};

    fn demo_shell() -> ShellState {
        ShellState::new(
            true,
            CalderaTheme::default(),
            CompState::sample(),
            sample_apps(),
        )
    }

    #[test]
    fn sheet_router_enforces_mutual_exclusion_and_clears_pending_power_confirm() {
        let mut s = demo_shell();
        s.open_sheet(ActiveSheet::Power);
        s.overlays.power.pending_confirm = Some(PendingPowerAction::Reboot);
        assert_eq!(s.active_sheet, Some(ActiveSheet::Power));

        // Switching to Settings must clear pending power confirmation and open only Settings.
        s.open_sheet(ActiveSheet::Settings);
        assert_eq!(s.active_sheet, Some(ActiveSheet::Settings));
        assert_eq!(s.overlays.power.pending_confirm, None);
        assert!(!s.atlas.open);
        assert!(!s.launcher.open);
        assert!(!s.quick_settings.open);

        // Toggling the same sheet closes it cleanly.
        s.toggle_sheet(ActiveSheet::Settings);
        assert_eq!(s.active_sheet, None);
    }

    #[test]
    fn launcher_and_atlas_keyboard_navigation_clamps_on_bounds() {
        let mut s = demo_shell();
        s.open_sheet(ActiveSheet::Launcher(LauncherMode::Apps));
        let total = s.launcher.results(&s.comp).len();
        assert!(total >= 3);

        // Moving past start stays at 0; moving past end clamps at total - 1.
        s.launcher.move_selection(-5, total);
        assert_eq!(s.launcher.selected, 0);
        s.launcher.move_selection(99, total);
        assert_eq!(s.launcher.selected, total - 1);

        // Filtering to a non-matching query clamps safely to 0 with no panic.
        s.launcher.set_query("zzznomatch");
        assert!(s.launcher.results(&s.comp).is_empty());
        s.launcher.move_selection(1, 0);
        assert_eq!(s.launcher.selected, 0);

        // Atlas keyboard nav clamps cleanly.
        s.open_sheet(ActiveSheet::Atlas);
        let ws_count = s.comp.workspaces.len();
        s.atlas.select_last(ws_count);
        assert_eq!(s.atlas.selected_index, ws_count - 1);
        s.atlas.move_selection(5, ws_count);
        assert_eq!(s.atlas.selected_index, ws_count - 1);
        s.atlas.select_first();
        assert_eq!(s.atlas.selected_index, 0);
        assert!(s.atlas.selected_workspace(&s.comp).is_some());
    }

    #[test]
    fn osd_expires_and_reverts_center_island_cleanly() {
        let mut s = demo_shell();
        let mut osd = OsdFeedback::show("Volume", "80%", "audio", Some(80));
        osd.expires_at = Instant::now() + Duration::from_secs(1);
        s.trigger_osd(osd);
        assert!(s.active_osd().is_some());

        // Simulate expiry
        s.osd.as_mut().unwrap().expires_at = Instant::now() - Duration::from_millis(1);
        assert!(s.active_osd().is_none());
    }

    #[test]
    fn theme_mutations_preserve_contrast_and_scale_clamping() {
        let mut s = demo_shell();
        s.set_accent(Accent::Violet);
        assert_eq!(s.theme.accent_kind, Accent::Violet);

        s.toggle_reduced_effects();
        assert!(s.theme.reduced_effects);
        let reduced_alpha = s.theme.glass.a();

        s.toggle_high_contrast();
        assert!(s.theme.high_contrast);
        assert_eq!(s.theme.glass.a(), 0xff);
        assert!(s.theme.glass.a() >= reduced_alpha);

        // Extreme scale values must clamp cleanly inside Metrics.
        s.set_scale(3.5);
        assert!(s.theme.metrics.bar_height <= 64.0);
        s.set_scale(0.1);
        assert!(s.theme.metrics.bar_height >= 40.0);
    }

    #[test]
    fn multi_output_workspace_activation_and_window_focus_regressions() {
        let mut comp = CompState::default();
        comp.apply_event(CompEvent::WorkspacesChanged {
            workspaces: vec![
                Workspace {
                    id: 1,
                    idx: 1,
                    name: Some("Left".into()),
                    output: Some("DP-1".into()),
                    is_active: true,
                    is_focused: true,
                    active_window_id: Some(10),
                },
                Workspace {
                    id: 2,
                    idx: 2,
                    name: Some("Right".into()),
                    output: Some("DP-2".into()),
                    is_active: true,
                    is_focused: false,
                    active_window_id: Some(20),
                },
            ],
        });
        comp.apply_event(CompEvent::WindowOpenedOrChanged {
            window: Window {
                id: 10,
                title: Some("Editor".into()),
                app_id: Some("dev.zed.Zed".into()),
                workspace_id: Some(1),
                is_focused: true,
                is_floating: false,
                layout: WindowLayout::default(),
            },
        });
        comp.apply_event(CompEvent::WindowOpenedOrChanged {
            window: Window {
                id: 20,
                title: Some("Browser".into()),
                app_id: Some("org.mozilla.firefox".into()),
                workspace_id: Some(2),
                is_focused: false,
                is_floating: false,
                layout: WindowLayout::default(),
            },
        });

        // Focusing workspace 2 on DP-2 must leave DP-1's workspace 1 active on DP-1.
        comp.apply_event(CompEvent::WorkspaceActivated {
            id: 2,
            focused: true,
        });
        assert_eq!(comp.focused_workspace().unwrap().id, 2);
        assert!(comp.workspaces[0].is_active);
        assert!(!comp.workspaces[0].is_focused);

        // Focusing window 20 unfocuses window 10.
        comp.apply_event(CompEvent::WindowFocusChanged { id: Some(20) });
        assert!(!comp.windows[0].is_focused);
        assert!(comp.windows[1].is_focused);
    }

    #[test]
    fn hardware_parsers_handle_malformed_and_edge_inputs() {
        assert_eq!(parse_battery_reading("", ""), None);
        assert_eq!(parse_backlight_percent("-1", "100"), None);
        assert!(parse_nmcli_wifi("malformed_line_without_colons").is_empty());
    }
}
