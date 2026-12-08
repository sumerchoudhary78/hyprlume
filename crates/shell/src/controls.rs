//! Shared controls for the Control Center, Dashboard and Sound sheet: the
//! macOS-style pill slider, and the radio / focus toggles wired to their
//! backends. Each surface used to carry its own copy of these.

use std::{cell::Cell, rc::Rc};

use gpui::{
    div, prelude::FluentBuilder, px, App, Bounds, Entity, InteractiveElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Styled,
};
use hyprlume_services::audio::apply_pipewire_volume;
use hyprlume_ui::gpui_components::{color, icon};
use hyprlume_ui::CalderaTheme;

use crate::gpui_app::ShellModel;
use crate::gpui_overlays::spawn_backend;
use crate::state::OsdFeedback;

/// Height of every pill slider.
pub const PILL_HEIGHT: f32 = 34.0;

/// What a pill slider shows; the caller decides how a new value is applied.
pub struct PillSlider {
    pub id: &'static str,
    /// Current value, 0..=1.
    pub value: f32,
    pub glyph: &'static str,
    /// Right-aligned readout, e.g. `"64%"` or `"Muted"`.
    pub readout: String,
    /// Paint the fill as inactive (muted output, missing device).
    pub dimmed: bool,
    pub enabled: bool,
}

/// One pill you click or drag anywhere to set the level, with the glyph riding
/// the start of the fill, like the macOS Control Center sliders.
pub fn pill_slider(
    theme: &CalderaTheme,
    slider: PillSlider,
    on_set: impl Fn(f32, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let h = PILL_HEIGHT;
    let shown = slider.value.clamp(0.0, 1.0);

    // Track bounds, captured during paint for the mouse handlers.
    let track: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let probe_track = track.clone();
    let probe = gpui::canvas(
        move |bounds, _, _| probe_track.set(Some(bounds)),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    let on_set = Rc::new(on_set);
    let set_at = {
        let track = track.clone();
        let on_set = on_set.clone();
        move |x: Pixels, cx: &mut App| {
            if let Some(b) = track.get() {
                let w = f32::from(b.size.width).max(1.0);
                on_set((f32::from(x - b.origin.x) / w).clamp(0.0, 1.0), cx);
            }
        }
    };
    let set_on_down = set_at.clone();
    let enabled = slider.enabled;
    // The readout is drawn twice: dim over the empty track, and inside the
    // (clipping) fill in on-accent ink, so the fill edge can cross the text
    // without making it unreadable.
    let readout = |ink| {
        div()
            .absolute()
            .top_0()
            .right(px(14.0))
            .h_full()
            .flex()
            .items_center()
            .text_size(px(theme.typography.caption))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(color(ink))
            .child(slider.readout.clone())
    };
    let track_layer = readout(theme.ink_dim);
    let fill_layer = div()
        .absolute()
        .top_0()
        .left_0()
        .h_full()
        // Track-wide box inside the fill, so the copy lines up with the other.
        .w(gpui::relative(1.0 / shown.max(0.01)))
        .child(readout(if slider.dimmed {
            theme.ink_dim
        } else {
            theme.on_accent
        }));

    div()
        .id(slider.id)
        .relative()
        .w_full()
        .h(px(h))
        .rounded_full()
        .overflow_hidden()
        .bg(color(theme.field))
        .when(enabled, |el| el.cursor_pointer())
        .child(probe)
        .child(track_layer)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .w(gpui::relative(shown))
                .overflow_hidden()
                // Never narrower than the glyph well, so the icon stays on it.
                .min_w(px(h))
                .rounded_full()
                .bg(color(if slider.dimmed {
                    theme.control
                } else {
                    theme.accent
                }))
                .child(fill_layer),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size(px(h))
                .flex()
                .items_center()
                .justify_center()
                .text_color(color(if slider.dimmed {
                    theme.ink_dim
                } else {
                    theme.on_accent
                }))
                .child(icon(theme, slider.glyph, 15.0)),
        )
        .when(enabled, |el| {
            el.on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, _, cx| {
                set_on_down(e.position.x, cx);
            })
            .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    set_at(e.position.x, cx);
                }
            })
        })
}

/// Set the default output to `fraction` (0..=1). Pushes to PipeWire only when
/// the whole-percent value changes, so a drag spawns few `wpctl` calls.
pub fn set_output_volume(model: &Entity<ShellModel>, fraction: f32, cx: &mut App) {
    let target = (fraction.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    let applied = model.update(cx, |m, cx| {
        let current = m
            .state
            .audio
            .default_output()
            .map(|d| (d.volume, d.muted))?;
        if (current.0 - target).abs() < 0.005 && !current.1 {
            return None;
        }
        let pct = m.state.audio.adjust_output_volume(target - current.0)?;
        cx.notify();
        Some((m.state.demo, pct))
    });
    if let Some((false, pct)) = applied {
        apply_pipewire_volume(pct as f32 / 100.0);
    }
}

/// Set one app stream to `fraction` (0..=1). Pushes to PipeWire only when the
/// whole-percent value changes, like the master volume.
pub fn set_stream_volume(model: &Entity<ShellModel>, id: u32, fraction: f32, cx: &mut App) {
    let target = (fraction.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    let applied = model.update(cx, |m, cx| {
        let current = m
            .state
            .audio
            .streams
            .iter()
            .find(|s| s.id == id)
            .map(|s| (s.volume, s.muted))?;
        if (current.0 - target).abs() < 0.005 && !current.1 {
            return None;
        }
        let pct = m.state.audio.set_stream_volume(id, target)?;
        cx.notify();
        Some((m.state.demo, pct))
    });
    if let Some((false, pct)) = applied {
        hyprlume_services::audio::apply_pipewire_stream_volume(id, pct as f32 / 100.0);
    }
}

/// Toggle mute on one app stream.
pub fn toggle_stream_mute(model: &Entity<ShellModel>, id: u32, cx: &mut App) {
    let applied = model.update(cx, |m, cx| {
        let muted = m.state.audio.toggle_stream_mute(id)?;
        cx.notify();
        Some((m.state.demo, muted))
    });
    if let Some((false, muted)) = applied {
        hyprlume_services::audio::apply_pipewire_stream_mute(id, muted);
    }
}

/// Set the backlight to `fraction` (0..=1), floored at 5% so the screen never
/// goes black. Calls `brightnessctl` only when the whole percent changes.
pub fn set_brightness(model: &Entity<ShellModel>, fraction: f32, cx: &mut App) {
    let target = brightness_percent_for(fraction);
    let applied = model.update(cx, |m, cx| {
        if m.state.quick_settings.brightness_percent == target {
            return None;
        }
        m.state.quick_settings.set_brightness(target);
        cx.notify();
        Some(m.state.demo)
    });
    if applied == Some(false) {
        crate::live::apply_brightness_percent(target);
    }
}

/// Slider position to backlight percent, never below 5%.
pub fn brightness_percent_for(fraction: f32) -> u8 {
    ((fraction.clamp(0.0, 1.0) * 100.0).round() as u8).clamp(5, 100)
}

/// Volume pill for the default output.
pub fn volume_pill(
    model: &Entity<ShellModel>,
    id: &'static str,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let state = &model.read(cx).state;
    let output = state.audio.default_output();
    let (volume, muted) = output.map_or((0.0, false), |d| (d.volume, d.muted));
    let shown = if muted { 0.0 } else { volume.clamp(0.0, 1.0) };
    let pct = (shown * 100.0).round() as u8;
    let model = model.clone();
    pill_slider(
        &state.theme,
        PillSlider {
            id,
            value: shown,
            glyph: if muted || pct == 0 {
                hyprlume_ui::icons::VOLUME_MUTED
            } else {
                hyprlume_ui::icons::VOLUME
            },
            readout: if output.is_none() {
                "No output".into()
            } else if muted {
                "Muted".into()
            } else {
                format!("{pct}%")
            },
            dimmed: muted || output.is_none(),
            enabled: output.is_some(),
        },
        move |f, cx| set_output_volume(&model, f, cx),
    )
}

/// Brightness pill for the built-in display.
pub fn brightness_pill(
    model: &Entity<ShellModel>,
    id: &'static str,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let state = &model.read(cx).state;
    let pct = state.quick_settings.brightness_percent;
    let model = model.clone();
    pill_slider(
        &state.theme,
        PillSlider {
            id,
            value: pct as f32 / 100.0,
            glyph: hyprlume_ui::icons::SUN,
            readout: format!("{pct}%"),
            dimmed: false,
            enabled: true,
        },
        move |f, cx| set_brightness(&model, f, cx),
    )
}

/// Flip the Wi-Fi radio through NetworkManager and refresh the network list.
pub fn toggle_wifi(model: &Entity<ShellModel>, cx: &mut App) {
    if model.read(cx).state.demo {
        model.update(cx, |m, cx| {
            let c = &mut m.state.overlays.connections;
            c.wifi_enabled = !c.wifi_enabled;
            m.state.quick_settings.wifi_connected = c.wifi_enabled && c.active_ssid().is_some();
            cx.notify();
        });
        return;
    }
    let target = !model.read(cx).state.overlays.connections.wifi_enabled;
    spawn_backend(
        model.clone(),
        cx,
        move || {
            let result = crate::backends::set_wifi_radio(target);
            let networks = crate::live::read_nmcli_wifi();
            let radio = crate::live::read_nmcli_radio_wifi();
            (result, networks, radio)
        },
        move |m, (result, networks, radio)| match result {
            Ok(()) => {
                let active = m
                    .state
                    .overlays
                    .connections
                    .apply_scan(networks, radio.or(Some(target)));
                if let Some(ssid) = active {
                    m.state.quick_settings.wifi_label = ssid;
                    m.state.quick_settings.wifi_connected = true;
                } else {
                    m.state.quick_settings.wifi_label = if target {
                        "Not connected".into()
                    } else {
                        "Off".into()
                    };
                    m.state.quick_settings.wifi_connected = false;
                }
                None
            }
            Err(error) => Some(OsdFeedback::show("Wi-Fi failed", error, "wifi", None)),
        },
    );
}

/// Power the Bluetooth adapter on or off and refresh its device list.
pub fn toggle_bluetooth(model: &Entity<ShellModel>, cx: &mut App) {
    if model.read(cx).state.demo {
        model.update(cx, |m, cx| {
            let c = &mut m.state.overlays.connections;
            c.bluetooth_enabled = !c.bluetooth_enabled;
            cx.notify();
        });
        return;
    }
    let target = !model.read(cx).state.overlays.connections.bluetooth_enabled;
    spawn_backend(
        model.clone(),
        cx,
        move || {
            let result = crate::backends::set_bluetooth_power(target);
            let snapshot = crate::backends::read_bluetooth();
            (result, snapshot)
        },
        move |m, (result, snapshot)| match result {
            Ok(()) => {
                m.state.overlays.connections.bluetooth_enabled = if snapshot.available {
                    snapshot.powered
                } else {
                    target
                };
                if snapshot.available {
                    m.state.overlays.connections.bluetooth_devices = snapshot.devices;
                }
                None
            }
            Err(error) => Some(OsdFeedback::show("Bluetooth failed", error, "bt", None)),
        },
    );
}

/// Toggle Night Light. Optimistic like the power profile: the tile flips at
/// once, the gamma daemon starts/stops off-thread (its `Child` is kept in the
/// model while on), and a spawn failure reverts the tile with an OSD.
pub fn toggle_night_light(model: &Entity<ShellModel>, cx: &mut App) {
    let (demo, turning_on, schedule) = model.update(cx, |m, cx| {
        m.state.quick_settings.night_light = !m.state.quick_settings.night_light;
        cx.notify();
        (
            m.state.demo,
            m.state.quick_settings.night_light,
            m.state.night_light.clone(),
        )
    });
    if demo {
        return;
    }
    if !turning_on {
        let child = model.update(cx, |m, _| m.night_light_child.take());
        match child {
            Some(child) => spawn_backend(
                model.clone(),
                cx,
                move || crate::backends::terminate_child(child),
                |_m, ()| None,
            ),
            None => {}
        }
        ShellModel::show_osd(
            model,
            OsdFeedback::show("Night light", "Off", "display", None),
            cx,
        );
        return;
    }
    let window = schedule.window_label();
    spawn_backend(
        model.clone(),
        cx,
        move || {
            let tool = crate::backends::night_light_tool()
                .ok_or_else(|| "Install wlsunset or gammastep to use Night Light".to_owned())?;
            crate::backends::start_night_light(tool, &schedule)
        },
        move |m, result| match result {
            Ok(child) => {
                m.night_light_child = Some(child);
                Some(OsdFeedback::show("Night light", window, "display", None))
            }
            Err(error) => {
                m.state.quick_settings.night_light = false;
                Some(OsdFeedback::show(
                    "Night light failed",
                    error,
                    "display",
                    None,
                ))
            }
        },
    );
}

/// Toggle dark/light for the shell and synced apps. Optimistic: the theme
/// flips at once, `app_color` + `gsettings` persist off-thread, and a failure
/// reverts the shell scheme with an OSD.
pub fn toggle_dark_mode(model: &Entity<ShellModel>, cx: &mut App) {
    let (demo, dark) = model.update(cx, |m, cx| {
        let dark = m.state.toggle_dark_mode();
        cx.notify();
        (m.state.demo, dark)
    });
    let label = if dark { "Dark" } else { "Light" };
    if demo {
        ShellModel::show_osd(
            model,
            OsdFeedback::show("Appearance", label, "settings", None),
            cx,
        );
        return;
    }
    spawn_backend(
        model.clone(),
        cx,
        move || crate::backends::persist_dark_mode(dark),
        move |m, result| match result {
            Ok(()) => Some(OsdFeedback::show("Appearance", label, "settings", None)),
            Err(error) => {
                m.state.set_dark_mode(!dark);
                Some(OsdFeedback::show(
                    "Appearance failed",
                    error,
                    "settings",
                    None,
                ))
            }
        },
    );
}

/// Toggle Keep Awake. Optimistic like Night Light: the tile flips at once,
/// the `systemd-inhibit` child starts/stops off-thread (kept in the model
/// while on so the inhibition survives), and a spawn failure reverts.
pub fn toggle_keep_awake(model: &Entity<ShellModel>, cx: &mut App) {
    let (demo, turning_on) = model.update(cx, |m, cx| {
        m.state.quick_settings.keep_awake = !m.state.quick_settings.keep_awake;
        cx.notify();
        (m.state.demo, m.state.quick_settings.keep_awake)
    });
    if demo {
        return;
    }
    if !turning_on {
        let child = model.update(cx, |m, _| m.keep_awake_child.take());
        match child {
            Some(child) => spawn_backend(
                model.clone(),
                cx,
                move || crate::backends::terminate_child(child),
                |_m, ()| None,
            ),
            None => {}
        }
        ShellModel::show_osd(
            model,
            OsdFeedback::show("Keep awake", "Off", "power", None),
            cx,
        );
        return;
    }
    spawn_backend(
        model.clone(),
        cx,
        crate::backends::start_keep_awake,
        move |m, result| match result {
            Ok(child) => {
                m.keep_awake_child = Some(child);
                Some(OsdFeedback::show("Keep awake", "On", "power", None))
            }
            Err(error) => {
                m.state.quick_settings.keep_awake = false;
                Some(OsdFeedback::show("Keep awake failed", error, "power", None))
            }
        },
    );
}

/// Focus (do not disturb): silence notification toasts.
pub fn toggle_focus(model: &Entity<ShellModel>, cx: &mut App) {
    model.update(cx, |m, cx| {
        m.state.dnd = !m.state.dnd;
        cx.notify();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_never_goes_dark_and_rounds_to_whole_percent() {
        assert_eq!(brightness_percent_for(0.0), 5);
        assert_eq!(brightness_percent_for(-1.0), 5);
        assert_eq!(brightness_percent_for(0.424), 42);
        assert_eq!(brightness_percent_for(1.0), 100);
        assert_eq!(brightness_percent_for(7.0), 100);
    }
}
