//! Control Center (the Quick Settings sheet), laid out like macOS: a
//! connectivity module and focus tiles on top, display and sound sliders
//! (the sound module carries the inline output switcher), a power-profile
//! segmented control while power-profiles-daemon is reachable, now playing,
//! and a row of session buttons.

use gpui::{
    div, prelude::FluentBuilder, px, App, Context, Entity, InteractiveElement, MouseButton,
    ParentElement, Styled,
};
use hyprlume_services::audio::dispatch_mpris_action;
use hyprlume_ui::gpui_components::{color, icon};
use hyprlume_ui::{icons, CalderaTheme};

use crate::controls;
use crate::gpui_app::{SheetHostView, ShellModel};
use crate::gpui_overlays::spawn_backend;
use crate::overlays::{ActiveSheet, PendingPowerAction, PowerProfileKind};
use crate::state::OsdFeedback;

/// Width of the Control Center panel.
pub const WIDTH: f32 = 400.0;
const GAP: f32 = 10.0;
const ROUND_ICON: f32 = 30.0;

fn open_sheet(model: &Entity<ShellModel>, sheet: ActiveSheet, cx: &mut App) {
    model.update(cx, |m, cx| {
        m.state.open_sheet(sheet);
        cx.notify();
    });
    ShellModel::sync_sheet_window(model, cx);
}

/// A rounded module card, the building block of the panel.
fn module(theme: &CalderaTheme) -> gpui::Div {
    div()
        .rounded(px(theme.metrics.radius_card))
        .bg(color(theme.card))
        .border_1()
        .border_color(color(theme.rim))
        .p(px(10.0))
}

/// Round glyph button that is accent-filled while `on`.
fn round_toggle(theme: &CalderaTheme, glyph: &'static str, on: bool) -> gpui::Div {
    div()
        .size(px(ROUND_ICON))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(color(if on { theme.accent } else { theme.control }))
        .text_color(color(if on { theme.on_accent } else { theme.ink }))
        .hover(|s| s.opacity(0.85))
        .child(icon(theme, glyph, 14.0))
}

fn two_line(theme: &CalderaTheme, title: &str, detail: String) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.typography.body))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color(theme.ink))
                .truncate()
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_dim))
                .truncate()
                .child(detail),
        )
}

/// Wi-Fi or Bluetooth row: the round icon flips the radio, the label opens
/// the Connections sheet.
fn radio_row(
    model: &Entity<ShellModel>,
    theme: &CalderaTheme,
    glyph: &'static str,
    title: &'static str,
    detail: String,
    on: bool,
    toggle: fn(&Entity<ShellModel>, &mut App),
) -> gpui::Div {
    let model_toggle = model.clone();
    let model_open = model.clone();
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            round_toggle(theme, glyph, on).on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                toggle(&model_toggle, cx);
            }),
        )
        .child(
            two_line(theme, title, detail)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    open_sheet(&model_open, ActiveSheet::Connections, cx);
                }),
        )
}

fn connectivity_module(model: &Entity<ShellModel>, cx: &App) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let conn = &state.overlays.connections;

    let wifi_detail = if !conn.wifi_enabled {
        "Off".to_owned()
    } else if state.quick_settings.wifi_connected {
        state.quick_settings.wifi_label.clone()
    } else {
        "Not connected".to_owned()
    };
    let bt_detail = conn.connected_bluetooth_summary();

    module(theme)
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(12.0))
        .child(radio_row(
            model,
            theme,
            if conn.wifi_enabled {
                icons::WIFI
            } else {
                icons::WIFI_OFF
            },
            "Wi-Fi",
            wifi_detail,
            conn.wifi_enabled,
            controls::toggle_wifi,
        ))
        .child(radio_row(
            model,
            theme,
            if conn.bluetooth_enabled {
                icons::BLUETOOTH
            } else {
                icons::BLUETOOTH_OFF
            },
            "Bluetooth",
            bt_detail,
            conn.bluetooth_enabled,
            controls::toggle_bluetooth,
        ))
}

/// Small tile: round icon beside a label, the whole tile clickable.
pub fn small_tile(
    theme: &CalderaTheme,
    glyph: &'static str,
    title: &'static str,
    detail: String,
    on: bool,
) -> gpui::Div {
    module(theme)
        .flex()
        .items_center()
        .gap(px(10.0))
        .cursor_pointer()
        .hover(|s| s.bg(color(theme.card_hover)))
        .child(round_toggle(theme, glyph, on))
        .child(two_line(theme, title, detail))
}

/// Focus/Capture column; tile order and visibility come from
/// `[preferences.control_center]` (#18), so reordering in Settings shows here.
fn side_tiles(model: &Entity<ShellModel>, cx: &App) -> gpui::Div {
    use hyprlume_services::config::CcTile;
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let dnd = state.dnd;

    let mut column = div()
        .w(px(150.0))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(GAP));
    for tile in &state.cc_tiles {
        match tile {
            CcTile::Focus => {
                let model_focus = model.clone();
                column = column.child(
                    small_tile(
                        theme,
                        icons::MOON,
                        "Focus",
                        if dnd { "On" } else { "Off" }.to_owned(),
                        dnd,
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        controls::toggle_focus(&model_focus, cx);
                    }),
                );
            }
            CcTile::Capture => {
                let model_tools = model.clone();
                column = column.child(
                    small_tile(
                        theme,
                        icons::CAMERA,
                        "Capture",
                        "Screenshots".to_owned(),
                        false,
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        open_sheet(&model_tools, ActiveSheet::Tools, cx);
                    }),
                );
            }
            CcTile::NightLight | CcTile::KeepAwake | CcTile::DarkMode => {}
        }
    }
    column
}

/// Row of system tiles under the top modules, in configured order (#18).
/// Night Light additionally needs a gamma tool; the row hides when empty.
fn system_tiles(model: &Entity<ShellModel>, cx: &App) -> Option<gpui::Div> {
    use hyprlume_services::config::CcTile;
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let qs = &state.quick_settings;

    let mut row = div().flex().gap(px(GAP));
    let mut any = false;
    for tile in &state.cc_tiles {
        match tile {
            CcTile::NightLight if qs.night_light_available => {
                any = true;
                let model_night = model.clone();
                row = row.child(
                    small_tile(
                        theme,
                        icons::SUN_MOON,
                        "Night light",
                        qs.night_light_detail(&state.night_light, state.local_minutes),
                        qs.night_light,
                    )
                    .flex_1()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        controls::toggle_night_light(&model_night, cx);
                    }),
                );
            }
            CcTile::KeepAwake => {
                any = true;
                let model_awake = model.clone();
                row = row.child(
                    small_tile(
                        theme,
                        icons::COFFEE,
                        "Keep awake",
                        if qs.keep_awake {
                            "On".into()
                        } else {
                            "Off".into()
                        },
                        qs.keep_awake,
                    )
                    .flex_1()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        controls::toggle_keep_awake(&model_awake, cx);
                    }),
                );
            }
            CcTile::DarkMode => {
                any = true;
                let model_dark = model.clone();
                row = row.child(
                    small_tile(
                        theme,
                        icons::CONTRAST,
                        "Dark mode",
                        if state.theme.dark {
                            "Dark".into()
                        } else {
                            "Light".into()
                        },
                        state.theme.dark,
                    )
                    .flex_1()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        controls::toggle_dark_mode(&model_dark, cx);
                    }),
                );
            }
            CcTile::Focus | CcTile::Capture | CcTile::NightLight => {}
        }
    }
    any.then_some(row)
}

fn slider_module(
    theme: &CalderaTheme,
    title: &'static str,
    pill: gpui::Stateful<gpui::Div>,
    more: Option<gpui::Div>,
    below_pill: Option<gpui::Div>,
) -> gpui::Div {
    module(theme)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
                .when_some(more, |el, more| el.child(more)),
        )
        .child(pill)
        .when_some(below_pill, |el, below| el.child(below))
}

/// Character budget for an output name in the switcher row and list.
const DEVICE_NAME_MAX_CHARS: usize = 36;

/// Shorten a device name for a one-line row: collapse whitespace runs, then
/// truncate on a char boundary with an ellipsis when over `max_chars`.
pub fn shorten_device_name(name: &str, max_chars: usize) -> String {
    let collapsed = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    if max_chars == 0 {
        return String::new();
    }
    if max_chars == 1 {
        return "…".to_owned();
    }
    let mut shortened: String = collapsed.chars().take(max_chars - 1).collect();
    shortened.push('…');
    shortened
}

/// Chevron that opens a detail sheet, e.g. output devices for Sound.
fn chevron(theme: &CalderaTheme) -> gpui::Div {
    div()
        .size(px(22.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(color(theme.ink_dim))
        .hover(|s| s.bg(color(theme.control)))
        .child(icon(theme, icons::CHEVRON_RIGHT, 14.0))
}

fn profile_glyph(profile: PowerProfileKind) -> &'static str {
    match profile {
        PowerProfileKind::PowerSaver => icons::LEAF,
        PowerProfileKind::Balanced => icons::GAUGE,
        PowerProfileKind::Performance => icons::ZAP,
    }
}

/// Apply a segmented-control pick optimistically, reverting on daemon error.
fn choose_power_profile(model: &Entity<ShellModel>, next: PowerProfileKind, cx: &mut App) {
    let (demo, current) = {
        let state = &model.read(cx).state;
        (state.demo, state.overlays.power.profile)
    };
    if next == current {
        return;
    }
    if demo {
        model.update(cx, |m, cx| {
            m.state.overlays.power.profile = next;
            cx.notify();
        });
        ShellModel::show_osd(
            model,
            OsdFeedback::show("Power profile", next.label(), "power", None),
            cx,
        );
        return;
    }
    let previous = model.update(cx, |m, cx| {
        let previous = m.state.overlays.power.begin_profile_change(next);
        cx.notify();
        previous
    });
    spawn_backend(
        model.clone(),
        cx,
        move || crate::backends::set_power_profile(next),
        move |m, result| match result {
            Ok(()) => {
                m.state.overlays.power.profile = next;
                Some(OsdFeedback::show(
                    "Power profile",
                    next.label(),
                    "power",
                    None,
                ))
            }
            Err(error) => {
                m.state.overlays.power.revert_profile_change(next, previous);
                Some(OsdFeedback::show(
                    "Power profile failed",
                    error,
                    "power",
                    None,
                ))
            }
        },
    );
}

/// Compact power-profile segmented control; hidden while the daemon is away.
fn power_profile_module(model: &Entity<ShellModel>, cx: &App) -> Option<gpui::Div> {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let power = &state.overlays.power;
    if !power.profile_available {
        return None;
    }
    let active = power.profile;

    let mut track = div()
        .flex_1()
        .flex()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded_full()
        .bg(color(theme.field));
    for profile in PowerProfileKind::ALL {
        let selected = profile == active;
        let hover_bg = if selected {
            theme.accent
        } else {
            theme.control_hover
        };
        let model_profile = model.clone();
        track = track.child(
            div()
                .flex_1()
                .h(px(26.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(selected, |el| el.bg(color(theme.accent)))
                .hover(move |s| s.bg(color(hover_bg)))
                .text_color(color(if selected {
                    theme.on_accent
                } else {
                    theme.ink_dim
                }))
                .child(icon(theme, profile_glyph(profile), 15.0))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    choose_power_profile(&model_profile, profile, cx);
                }),
        );
    }

    Some(
        module(theme)
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .w(px(104.0))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(theme.typography.body))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color(theme.ink))
                            .truncate()
                            .child("Power profile"),
                    )
                    .child(
                        div()
                            .text_size(px(theme.typography.caption))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(color(theme.ink_dim))
                            .truncate()
                            .child(active.label().to_owned()),
                    ),
            )
            .child(track),
    )
}

/// Set the default output, mirroring the Sound sheet: `wpctl set-default` on
/// a background thread, then refresh the sink list from `wpctl status`.
fn choose_output(model: &Entity<ShellModel>, id: u32, name: String, cx: &mut App) {
    let demo = model.read(cx).state.demo;
    model.update(cx, |m, cx| {
        m.state.quick_settings.collapse_output_list();
        cx.notify();
    });
    if demo {
        model.update(cx, |m, cx| {
            m.state.audio.set_default_output(id);
            cx.notify();
        });
        ShellModel::show_osd(model, OsdFeedback::show("Output", name, "audio", None), cx);
        return;
    }
    spawn_backend(
        model.clone(),
        cx,
        move || {
            let result = crate::backends::set_default_sink(id);
            let sinks = crate::backends::read_wpctl_sinks();
            let player = crate::backends::read_player();
            (result, sinks, player)
        },
        move |m, (result, sinks, player)| {
            if let Err(error) = result {
                return Some(OsdFeedback::show("Audio failed", error, "audio", None));
            }
            if sinks.is_empty() {
                m.state.audio.set_default_output(id);
            } else {
                m.state.audio.available = true;
                m.state.audio.outputs = sinks;
            }
            m.state.audio.active_player = player;
            Some(OsdFeedback::show("Output", name, "audio", None))
        },
    );
}

/// Output switcher under the volume pill: the current output on one row,
/// expanding to the inline device list with the current one checked.
fn output_switcher(model: &Entity<ShellModel>, cx: &App) -> Option<gpui::Div> {
    let state = &model.read(cx).state;
    if state.audio.outputs.is_empty() {
        return None;
    }
    let theme = &state.theme;
    let expanded = state.quick_settings.output_list_expanded;
    let current_id = state.audio.default_output().map(|device| device.id);
    let current_name = state
        .audio
        .default_output()
        .map(|device| shorten_device_name(&device.name, DEVICE_NAME_MAX_CHARS))
        .unwrap_or_else(|| "No output".to_owned());

    let model_toggle = model.clone();
    let switcher = div().flex().flex_col().gap(px(2.0)).child(
        div()
            .h(px(28.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(8.0))
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(color(theme.control)))
            .text_color(color(theme.ink_dim))
            .child(icon(theme, icons::VOLUME, 14.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme.typography.caption))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(color(theme.ink_dim))
                    .child(current_name),
            )
            .child(icon(
                theme,
                if expanded {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON_RIGHT
                },
                14.0,
            ))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_toggle.update(cx, |m, cx| {
                    m.state.quick_settings.toggle_output_list();
                    cx.notify();
                });
            }),
    );
    if !expanded {
        return Some(switcher);
    }

    let mut list = div().flex().flex_col().gap(px(2.0));
    for device in state.audio.outputs.clone() {
        let is_current = current_id == Some(device.id);
        let hover_bg = if is_current {
            theme.accent_tint
        } else {
            theme.control_hover
        };
        let mut check = div()
            .w(px(18.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center();
        if is_current {
            check = check.child(icon(theme, icons::CHECK, 14.0));
        }
        let device_id = device.id;
        let device_name = device.name.clone();
        let model_device = model.clone();
        list = list.child(
            div()
                .h(px(28.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .rounded_full()
                .cursor_pointer()
                .when(is_current, |el| el.bg(color(theme.accent_tint)))
                .hover(move |s| s.bg(color(hover_bg)))
                .text_color(color(if is_current {
                    theme.on_accent_container
                } else {
                    theme.ink_dim
                }))
                .child(check)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(theme.typography.caption))
                        .font_weight(if is_current {
                            gpui::FontWeight::SEMIBOLD
                        } else {
                            gpui::FontWeight::MEDIUM
                        })
                        .child(shorten_device_name(&device.name, DEVICE_NAME_MAX_CHARS)),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    choose_output(&model_device, device_id, device_name.clone(), cx);
                }),
        );
    }
    Some(switcher.child(list))
}

fn now_playing(model: &Entity<ShellModel>, cx: &App) -> Option<gpui::Div> {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let player = state.audio.active_player.clone()?;
    let demo = state.demo;

    let transport = |glyph: &'static str, action: &'static str, model: Entity<ShellModel>| {
        div()
            .size(px(28.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(color(theme.control)))
            .child(icon(theme, glyph, 15.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                if action == "PlayPause" {
                    model.update(cx, |m, cx| {
                        m.state.audio.toggle_playback();
                        cx.notify();
                    });
                }
                if !demo {
                    dispatch_mpris_action(action);
                }
            })
    };

    Some(
        module(theme)
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .size(px(40.0))
                    .flex_none()
                    .rounded(px(8.0))
                    .bg(color(theme.control))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(color(theme.ink_dim))
                    .child(icon(theme, icons::MUSIC, 18.0)),
            )
            .child(two_line(
                theme,
                &player.title,
                if player.artist.is_empty() {
                    player.identity.clone()
                } else {
                    player.artist.clone()
                },
            ))
            .child(transport(
                if player.playing {
                    icons::PAUSE
                } else {
                    icons::PLAY
                },
                "PlayPause",
                model.clone(),
            ))
            .child(transport(icons::SKIP_FORWARD, "Next", model.clone())),
    )
}

/// Session footer: battery on the left, round shortcuts on the right.
fn footer(model: &Entity<ShellModel>, cx: &App) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let battery = state.overlays.power.battery_percent;
    let charging = state.overlays.power.charging;
    let tray_count = state.overlays.tray.items.len();

    let button = |glyph: &'static str, sheet: ActiveSheet, lock: bool| {
        let model = model.clone();
        div()
            .size(px(32.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(color(theme.control))
            .hover(|s| s.bg(color(theme.control_hover)))
            .child(icon(theme, glyph, 14.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model.update(cx, |m, cx| {
                    m.state.open_sheet(sheet);
                    if lock {
                        m.state.overlays.power.pending_confirm = Some(PendingPowerAction::Lock);
                    }
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model, cx);
            })
    };

    let mut buttons = div().flex().items_center().gap(px(8.0));
    if tray_count > 0 {
        buttons = buttons.child(button(icons::LAYERS, ActiveSheet::Tray, false));
    }
    buttons = buttons
        .child(button(icons::SETTINGS, ActiveSheet::Settings, false))
        .child(button(icons::LOCK, ActiveSheet::Power, true))
        .child(button(icons::POWER, ActiveSheet::Power, false));

    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_dim))
                .child(icon(
                    theme,
                    if charging {
                        icons::BATTERY_CHARGING
                    } else if battery <= 20 {
                        icons::BATTERY_LOW
                    } else {
                        icons::BATTERY
                    },
                    15.0,
                ))
                .child(format!(
                    "{battery}%{}",
                    if charging { " · Charging" } else { "" }
                )),
        )
        .child(buttons)
}

pub fn render(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let theme = model.read(cx).state.theme.clone();
    let model_sound = model.clone();
    let sound_more = chevron(&theme).on_mouse_down(MouseButton::Left, move |_, _, cx| {
        open_sheet(&model_sound, ActiveSheet::Sound, cx);
    });

    div()
        .w(px(WIDTH))
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(GAP))
        .text_color(color(theme.ink))
        .text_size(px(theme.typography.body))
        .font_family(theme.typography.sans)
        .child(
            div()
                .flex()
                .gap(px(GAP))
                .child(connectivity_module(model, cx))
                .child(side_tiles(model, cx)),
        )
        .when_some(system_tiles(model, cx), |el, row| el.child(row))
        .child(slider_module(
            &theme,
            "Display",
            controls::brightness_pill(model, "cc-brightness", cx),
            None,
            None,
        ))
        .child(slider_module(
            &theme,
            "Sound",
            controls::volume_pill(model, "cc-volume", cx),
            Some(sound_more),
            output_switcher(model, cx),
        ))
        .when_some(power_profile_module(model, cx), |el, card| el.child(card))
        .when_some(now_playing(model, cx), |el, card| el.child(card))
        .child(footer(model, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_keep_short_names_and_collapse_whitespace() {
        assert_eq!(shorten_device_name("Speakers", 36), "Speakers");
        assert_eq!(shorten_device_name("Headphones", 36), "Headphones");
        assert_eq!(
            shorten_device_name("  HDMI   Display\tAudio  ", 36),
            "HDMI Display Audio"
        );
        assert_eq!(shorten_device_name("", 36), "");
        assert_eq!(shorten_device_name("   ", 36), "");
    }

    #[test]
    fn device_names_truncate_to_the_budget_with_an_ellipsis() {
        let exact = "a".repeat(36);
        assert_eq!(shorten_device_name(&exact, 36), exact);

        let long = shorten_device_name("Built-in Audio Analog Stereo Output Jack", 36);
        assert_eq!(long.chars().count(), 36);
        assert!(long.ends_with('…'));
        assert!(long.starts_with("Built-in Audio Analog"));

        assert_eq!(shorten_device_name("Speakers", 4), "Spe…");
        assert_eq!(shorten_device_name("Speakers", 1), "…");
        assert_eq!(shorten_device_name("a", 1), "a");
        assert_eq!(shorten_device_name("Speakers", 0), "");
    }

    #[test]
    fn device_name_truncation_never_splits_a_char() {
        let headphones = "🎧".repeat(50);
        let shortened = shorten_device_name(&headphones, 10);
        assert_eq!(shortened.chars().count(), 10);
        assert_eq!(shortened, format!("{}…", "🎧".repeat(9)));

        let cjk = "音響デバイス名前が長い出力機器ですこれはテストです";
        let shortened = shorten_device_name(cjk, 8);
        assert_eq!(shortened.chars().count(), 8);
        assert!(shortened.ends_with('…'));
    }

    #[test]
    fn every_power_profile_has_a_distinct_bundled_glyph() {
        let mut glyphs = Vec::new();
        for profile in PowerProfileKind::ALL {
            let glyph = profile_glyph(profile);
            assert!(icons::is_icon(glyph), "{}", profile.label());
            assert!(!glyphs.contains(&glyph), "duplicate glyph for {profile:?}");
            glyphs.push(glyph);
        }
        assert_eq!(profile_glyph(PowerProfileKind::PowerSaver), icons::LEAF);
        assert_eq!(profile_glyph(PowerProfileKind::Balanced), icons::GAUGE);
        assert_eq!(profile_glyph(PowerProfileKind::Performance), icons::ZAP);
    }
}
