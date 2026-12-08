//! Control Center (the Quick Settings sheet), laid out like macOS: a
//! connectivity module and focus tiles on top, display and sound sliders,
//! now playing, and a row of session buttons.

use gpui::{
    div, prelude::FluentBuilder, px, App, Context, Entity, InteractiveElement, MouseButton,
    ParentElement, Styled,
};
use hyprlume_services::audio::dispatch_mpris_action;
use hyprlume_ui::gpui_components::{color, icon};
use hyprlume_ui::{icons, CalderaTheme};

use crate::controls;
use crate::gpui_app::{SheetHostView, ShellModel};
use crate::overlays::{ActiveSheet, PendingPowerAction};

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
    let bt_detail = if !conn.bluetooth_enabled {
        "Off".to_owned()
    } else {
        conn.bluetooth_devices
            .iter()
            .find(|d| d.connected)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "On".to_owned())
    };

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

/// Small square tile: round icon over a label, the whole tile clickable.
fn small_tile(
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

fn side_tiles(model: &Entity<ShellModel>, cx: &App) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let dnd = state.dnd;
    let model_focus = model.clone();
    let model_tools = model.clone();

    div()
        .w(px(150.0))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(GAP))
        .child(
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
        )
        .child(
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
        )
}

fn slider_module(
    theme: &CalderaTheme,
    title: &'static str,
    pill: gpui::Stateful<gpui::Div>,
    more: Option<gpui::Div>,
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
        .child(slider_module(
            &theme,
            "Display",
            controls::brightness_pill(model, "cc-brightness", cx),
            None,
        ))
        .child(slider_module(
            &theme,
            "Sound",
            controls::volume_pill(model, "cc-volume", cx),
            Some(sound_more),
        ))
        .when_some(now_playing(model, cx), |el, card| el.child(card))
        .child(footer(model, cx))
}
