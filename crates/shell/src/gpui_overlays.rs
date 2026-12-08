//! Phase 3 GPUI Caldera Prism × Liquid Glass overlay views:
//! - Dashboard (Top-Center Morphing Liquid Glass Drawer: clock, calendar, media,
//!   jewel toggles, luminous sliders, performance telemetry, system hub)
//! - Sound & Media (PipeWire devices + MPRIS player)
//! - Connections (Wi-Fi + Bluetooth)
//! - Notifications (Notification centre + DND)
//! - Power & Session (Battery, profiles, confirmed actions)
//! - Tools & Storage (Clipboard, capture, removable drives)
//! - App Tray (StatusNotifier items)
//! - Settings (Appearance, accent, Liquid Glass, high contrast, scale)

use crate::gpui_app::{SheetHostView, ShellModel};
use crate::overlays::{
    workspace_chips, ActiveSheet, DashboardTab, PendingPowerAction, PowerProfileKind,
    WindowMenuChoice,
};
use crate::state::{OsdFeedback, ShellState};
use gpui::{
    div, prelude::FluentBuilder, px, Context, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled,
};
use hyprlume_services::audio::{apply_pipewire_mute, dispatch_mpris_action};
use hyprlume_services::config::{Accent, ClipboardRetention, Input};
use hyprlume_services::services::notifications::Request as NotifyRequest;
use hyprlume_ui::gpui_components::{
    caldera_button, caldera_card, chip, color, editorial_heading, glass_surface, icon, icon_button,
    liquid_glass_drawer, luminous_slider, progress_bar, section_divider, segmented_glass_tabs,
};
use hyprlume_ui::icons;
use hyprlume_ui::theme::RgbaHex;
use hyprlume_ui::CalderaTheme;

/// Run blocking OS work on the background executor, then apply its result to
/// the shell model on the UI thread and report the outcome in the OSD.
///
/// Mirrors the `cx.spawn` pattern used by the session actions: subprocesses
/// never run on the GPUI UI thread.
pub(crate) fn spawn_backend<T>(
    model: Entity<ShellModel>,
    cx: &gpui::App,
    work: impl FnOnce() -> T + Send + 'static,
    apply: impl FnOnce(&mut ShellModel, T) -> Option<OsdFeedback> + 'static,
) where
    T: Send + 'static,
{
    cx.spawn(async move |cx| {
        let value = cx.background_executor().spawn(async move { work() }).await;
        cx.update(move |cx| {
            let mut osd = None;
            model.update(cx, |m, cx| {
                osd = apply(m, value);
                cx.notify();
            });
            if let Some(osd) = osd {
                ShellModel::show_osd(&model, osd, cx);
            }
        });
    })
    .detach();
}

/// Persist the current Caldera appearance after a Settings chip has already
/// updated the in-memory theme, surfacing any failure in the OSD.
fn persist_appearance(
    model: Entity<ShellModel>,
    accent: Accent,
    reduced_effects: bool,
    high_contrast: bool,
    scale: f32,
    cx: &gpui::App,
) {
    spawn_backend(
        model,
        cx,
        move || crate::backends::persist_appearance(accent, reduced_effects, high_contrast, scale),
        |_model, result| match result {
            Ok(()) => None,
            Err(error) => Some(OsdFeedback::show(
                "Settings failed",
                error,
                "settings",
                None,
            )),
        },
    );
}

/// Show or hide one top-bar module, then save the layout.
fn toggle_bar_module(
    model: &Entity<ShellModel>,
    module: hyprlume_services::config::BarModule,
    cx: &mut gpui::App,
) {
    let (demo, bar) = model.update(cx, |m, cx| {
        let on = !m.state.bar.shows(module);
        m.state.set_bar_module(module, on);
        m.bar_wants.send_replace(m.state.bar_wants());
        cx.notify();
        (m.state.demo, m.state.bar.clone())
    });
    if demo {
        return;
    }
    spawn_backend(
        model.clone(),
        cx,
        move || crate::backends::persist_bar(bar),
        |_model, result| match result {
            Ok(()) => None,
            Err(error) => Some(OsdFeedback::show(
                "Settings failed",
                error,
                "settings",
                None,
            )),
        },
    );
}

/// Show/hide or reorder one Control Center tile, then save the layout.
fn mutate_cc_tiles(
    model: &Entity<ShellModel>,
    mutate: impl FnOnce(&mut ShellState),
    cx: &mut gpui::App,
) {
    let (demo, tiles) = model.update(cx, |m, cx| {
        mutate(&mut m.state);
        cx.notify();
        (m.state.demo, m.state.cc_tiles.clone())
    });
    if demo {
        return;
    }
    spawn_backend(
        model.clone(),
        cx,
        move || crate::backends::persist_control_center(tiles),
        |_model, result| match result {
            Ok(()) => None,
            Err(error) => Some(OsdFeedback::show(
                "Settings failed",
                error,
                "settings",
                None,
            )),
        },
    );
}

/// Toggle the app-theme export opt-in; when switching on, regenerate the
/// GTK/foot/kitty files for the current palette right away.
fn toggle_app_theme_export(model: &Entity<ShellModel>, cx: &mut gpui::App) {
    let (demo, enabled, theme) = model.update(cx, |m, cx| {
        m.state.export_app_theme = !m.state.export_app_theme;
        cx.notify();
        (
            m.state.demo,
            m.state.export_app_theme,
            m.state.theme.clone(),
        )
    });
    ShellModel::show_osd(
        model,
        OsdFeedback::show(
            "App theme",
            if enabled {
                "Exporting palette to GTK, foot and kitty"
            } else {
                "App theme export off (files kept, no longer updated)"
            },
            "settings",
            None,
        ),
        cx,
    );
    if demo {
        return;
    }
    spawn_backend(
        model.clone(),
        cx,
        move || {
            crate::backends::persist_app_theme_export(enabled)?;
            if enabled {
                crate::theme_export::export_all(&theme).map(|_| ())
            } else {
                Ok(())
            }
        },
        |_model, result| match result {
            Ok(()) => None,
            Err(error) => Some(OsdFeedback::show(
                "App theme failed",
                error,
                "settings",
                None,
            )),
        },
    );
}

/// Apply one `[preferences.input]` change in memory, persist it off the UI
/// thread, and report it in the OSD. Hyprlume never edits the compositor's
/// own input/gesture config; these stored preferences are the shell-side
/// record (see docs/input.md).
fn update_input(
    model: &Entity<ShellModel>,
    cx: &mut gpui::App,
    label: &str,
    mutate: impl FnOnce(&mut Input),
) {
    let (demo, input) = model.update(cx, |m, cx| {
        mutate(&mut m.state.input);
        cx.notify();
        (m.state.demo, m.state.input.clone())
    });
    ShellModel::show_osd(
        model,
        OsdFeedback::show("Touchpad", label.to_owned(), "settings", None),
        cx,
    );
    if !demo {
        spawn_backend(
            model.clone(),
            cx,
            move || crate::backends::persist_input(input),
            |_model, result| match result {
                Ok(()) => None,
                Err(error) => Some(OsdFeedback::show(
                    "Touchpad failed",
                    error,
                    "settings",
                    None,
                )),
            },
        );
    }
}

/// Width shared by every side sheet, so drawers line up as they swap.
const SHEET_WIDTH: f32 = 460.0;
/// Size of the mute button beside the volume pill.
const VOLUME_BAR_HEIGHT: f32 = crate::controls::PILL_HEIGHT;

/// Sound sheet volume control: the shared pill slider with a round mute
/// button beside it.
fn volume_bar(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let muted = state.audio.default_output().is_some_and(|d| d.muted);
    let h = VOLUME_BAR_HEIGHT;
    let pill = div()
        .flex_1()
        .child(crate::controls::volume_pill(model, "sound-volume", cx));

    let mute_model = model.clone();
    let mute = div()
        .size(px(h))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(color(if muted {
            theme.accent_tint
        } else {
            theme.control
        }))
        .hover(|s| s.bg(color(theme.control_hover)))
        .text_color(color(if muted {
            theme.on_accent_container
        } else {
            theme.ink
        }))
        .child(icon(
            theme,
            if muted {
                icons::VOLUME_MUTED
            } else {
                icons::VOLUME
            },
            16.0,
        ))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            let changed = mute_model.update(cx, |m, cx| {
                let muted = m.state.audio.toggle_output_mute()?;
                cx.notify();
                Some((m.state.demo, muted))
            });
            if let Some((false, muted)) = changed {
                apply_pipewire_mute(muted);
            }
        });

    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(pill)
        .child(mute)
}

fn sheet_header(
    model: &Entity<ShellModel>,
    cx: &Context<SheetHostView>,
    title: &str,
    badge: String,
    back_to_qs: bool,
) -> gpui::Div {
    let theme = &model.read(cx).state.theme;
    let model_close = model.clone();
    let model_back = model.clone();

    let mut left = div().flex().items_center().gap(px(10.0));
    if back_to_qs {
        left = left.child(icon_button(theme, "‹").on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                model_back.update(cx, |m, cx| {
                    m.state.open_sheet(ActiveSheet::QuickSettings);
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model_back, cx);
            },
        ));
    }
    // Badges were developer jargon ("NM + BLUEZ"); the title says enough.
    let _ = badge;
    left = left.child(editorial_heading(theme, title));

    div()
        .flex()
        .items_center()
        .justify_between()
        .child(left)
        .child(
            icon_button(theme, "×").on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_close.update(cx, |m, cx| {
                    m.state.close_all_sheets();
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model_close, cx);
            }),
        )
}

/// Sound & Media overlay (PipeWire outputs/inputs + MPRIS Now Playing card).
pub fn render_sound(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let outputs = state.audio.outputs.clone();
    let player = state.audio.active_player.clone();

    let mut out_list = div().flex().flex_col().gap(px(6.0)).w_full();
    for dev in outputs {
        let dev_id = dev.id;
        let dev_name = dev.name.clone();
        let model_dev = model.clone();
        out_list = out_list.child(
            caldera_card(theme, dev.is_default)
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let demo = model_dev.read(cx).state.demo;
                    if demo {
                        model_dev.update(cx, |m, cx| {
                            m.state.audio.set_default_output(dev_id);
                            cx.notify();
                        });
                        ShellModel::show_osd(
                            &model_dev,
                            OsdFeedback::show("Output", dev_name.clone(), "audio", None),
                            cx,
                        );
                        return;
                    }
                    let name = dev_name.clone();
                    spawn_backend(
                        model_dev.clone(),
                        cx,
                        move || {
                            let result = crate::backends::set_default_sink(dev_id);
                            let sinks = crate::backends::read_wpctl_sinks();
                            let player = crate::backends::read_player();
                            (result, sinks, player)
                        },
                        move |m, (result, sinks, player)| {
                            if let Err(error) = result {
                                return Some(OsdFeedback::show(
                                    "Audio failed",
                                    error,
                                    "audio",
                                    None,
                                ));
                            }
                            if sinks.is_empty() {
                                m.state.audio.set_default_output(dev_id);
                            } else {
                                m.state.audio.available = true;
                                m.state.audio.outputs = sinks;
                            }
                            m.state.audio.active_player = player;
                            Some(OsdFeedback::show("Output", name, "audio", None))
                        },
                    );
                })
                .child(div().text_size(px(theme.typography.body)).child(dev.name))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(if dev.is_default {
                            theme.accent
                        } else {
                            theme.ink_faint
                        }))
                        .child(if dev.is_default { "In use" } else { "" }),
                ),
        );
    }

    let mut card = glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Sound & media",
            "PIPEWIRE".into(),
            true,
        ))
        .child(volume_bar(model, cx));

    if let Some(p) = player {
        let model_prev = model.clone();
        let model_play = model.clone();
        let model_next = model.clone();
        card = card.child(
            caldera_card(theme, p.playing)
                .p(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.accent))
                                .child(format!("NOW PLAYING · {}", p.identity.to_uppercase())),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.body))
                                .text_color(color(theme.ink))
                                .child(p.title),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.ink_dim))
                                .child(p.artist),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon_button(theme, "⏮").on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                if !model_prev.read(cx).state.demo {
                                    dispatch_mpris_action("Previous");
                                }
                                ShellModel::show_osd(
                                    &model_prev,
                                    OsdFeedback::show("Media", "Previous track", "media", None),
                                    cx,
                                );
                            },
                        ))
                        .child(
                            caldera_button(theme, if p.playing { "Pause" } else { "Play" }, true)
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    let (demo, playing) = model_play.update(cx, |m, cx| {
                                        let playing =
                                            m.state.audio.toggle_playback().unwrap_or(false);
                                        cx.notify();
                                        (m.state.demo, playing)
                                    });
                                    if !demo {
                                        dispatch_mpris_action("PlayPause");
                                    }
                                    ShellModel::show_osd(
                                        &model_play,
                                        OsdFeedback::show(
                                            "Media",
                                            if playing { "Playing" } else { "Paused" },
                                            "media",
                                            None,
                                        ),
                                        cx,
                                    );
                                }),
                        )
                        .child(icon_button(theme, "⏭").on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                if !model_next.read(cx).state.demo {
                                    dispatch_mpris_action("Next");
                                }
                                ShellModel::show_osd(
                                    &model_next,
                                    OsdFeedback::show("Media", "Next track", "media", None),
                                    cx,
                                );
                            },
                        )),
                ),
        );
    }

    card = card.child(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .font_family(theme.typography.mono)
                    .text_size(px(theme.typography.micro))
                    .text_color(color(theme.ink_faint))
                    .child("OUTPUT DEVICES"),
            )
            .child(out_list),
    );

    // Per-application mixer (#19): one pill per playing app. Pill ids must be
    // 'static, so rows draw from a small fixed pool and the list is capped.
    const STREAM_PILL_IDS: [&str; 12] = [
        "stream-0",
        "stream-1",
        "stream-2",
        "stream-3",
        "stream-4",
        "stream-5",
        "stream-6",
        "stream-7",
        "stream-8",
        "stream-9",
        "stream-10",
        "stream-11",
    ];
    let streams = state.audio.streams.clone();
    if !streams.is_empty() {
        let mut stream_list = div().flex().flex_col().gap(px(10.0)).w_full();
        for (index, stream) in streams.iter().take(STREAM_PILL_IDS.len()).enumerate() {
            let shown = if stream.muted {
                0.0
            } else {
                stream.volume.clamp(0.0, 1.0)
            };
            let pct = (shown * 100.0).round() as u8;
            let stream_id = stream.id;
            let model_mute = model.clone();
            let model_pill = model.clone();
            stream_list = stream_list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(theme.typography.body))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(color(theme.ink))
                                    .child(stream.name.clone()),
                            )
                            .child(
                                div()
                                    .size(px(24.0))
                                    .flex_none()
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(color(if stream.muted {
                                        theme.accent_tint
                                    } else {
                                        theme.control
                                    }))
                                    .hover(|s| s.bg(color(theme.control_hover)))
                                    .text_color(color(if stream.muted {
                                        theme.on_accent_container
                                    } else {
                                        theme.ink
                                    }))
                                    .child(icon(
                                        theme,
                                        if stream.muted {
                                            icons::VOLUME_MUTED
                                        } else {
                                            icons::VOLUME
                                        },
                                        13.0,
                                    ))
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        crate::controls::toggle_stream_mute(
                                            &model_mute,
                                            stream_id,
                                            cx,
                                        );
                                    }),
                            ),
                    )
                    .child(crate::controls::pill_slider(
                        theme,
                        crate::controls::PillSlider {
                            id: STREAM_PILL_IDS[index],
                            value: shown,
                            glyph: if stream.muted || pct == 0 {
                                icons::VOLUME_MUTED
                            } else {
                                icons::VOLUME
                            },
                            readout: if stream.muted {
                                "Muted".into()
                            } else {
                                format!("{pct}%")
                            },
                            dimmed: stream.muted,
                            enabled: true,
                        },
                        move |f, cx| {
                            crate::controls::set_stream_volume(&model_pill, stream_id, f, cx)
                        },
                    )),
            );
        }
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("APPLICATIONS"),
                )
                .child(stream_list),
        );
    }

    card
}

/// Connections overlay (Wi-Fi networks + Bluetooth devices + radio toggles).
pub fn render_connections(
    model: &Entity<ShellModel>,
    cx: &mut Context<SheetHostView>,
) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let conn = &state.overlays.connections;
    let wifi_on = conn.wifi_enabled;
    let bt_on = conn.bluetooth_enabled;
    let networks = conn.networks.clone();
    let bt_devices = conn.bluetooth_devices.clone();
    let vpn_connections = conn.vpn_connections.clone();
    let vpn_active = conn.active_vpn_name().map(str::to_owned);

    let model_wifi = model.clone();
    let model_bt = model.clone();

    let mut net_list = div().flex().flex_col().gap(px(6.0)).w_full();
    for net in networks {
        let ssid = net.ssid.clone();
        let model_net = model.clone();
        net_list = net_list.child(
            caldera_card(theme, net.connected && wifi_on)
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let target = ssid.clone();
                    let demo = model_net.read(cx).state.demo;
                    if demo {
                        model_net.update(cx, |m, cx| {
                            m.state.overlays.connections.connect_network(&target);
                            m.state.quick_settings.wifi_label = target.clone();
                            m.state.quick_settings.wifi_connected = true;
                            cx.notify();
                        });
                        ShellModel::show_osd(
                            &model_net,
                            OsdFeedback::show("Wi-Fi", ssid.clone(), "wifi", None),
                            cx,
                        );
                        return;
                    }
                    spawn_backend(
                        model_net.clone(),
                        cx,
                        move || {
                            let result = crate::backends::connect_wifi(&target);
                            let networks = crate::live::read_nmcli_wifi();
                            let radio = crate::live::read_nmcli_radio_wifi();
                            (target, result, networks, radio)
                        },
                        move |m, (target, result, networks, radio)| match result {
                            Ok(()) => {
                                m.state.overlays.connections.apply_scan(networks, radio);
                                m.state.overlays.connections.connect_network(&target);
                                m.state.quick_settings.wifi_label = target.clone();
                                m.state.quick_settings.wifi_connected = true;
                                Some(OsdFeedback::show("Wi-Fi", target, "wifi", None))
                            }
                            Err(error) => {
                                Some(OsdFeedback::show("Wi-Fi failed", error, "wifi", None))
                            }
                        },
                    );
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().text_size(px(theme.typography.body)).child(net.ssid))
                        .child(
                            div()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(if net.secured { "WPA3" } else { "OPEN" }),
                        ),
                )
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.caption))
                        .text_color(color(if net.connected && wifi_on {
                            theme.accent
                        } else {
                            theme.ink_dim
                        }))
                        .child(if net.connected && wifi_on {
                            format!("{}% · Connected", net.signal)
                        } else {
                            format!("{}%", net.signal)
                        }),
                ),
        );
    }

    let mut bt_list = div().flex().flex_col().gap(px(6.0)).w_full();
    for dev in bt_devices {
        let status = conn.bluetooth_status_label(&dev);
        let addr = dev.address.clone();
        let name = dev.name.clone();
        let model_dev = model.clone();
        bt_list = bt_list.child(
            caldera_card(theme, dev.connected && bt_on)
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let demo = model_dev.read(cx).state.demo;
                    if demo {
                        let linked = model_dev.update(cx, |m, cx| {
                            let linked = m
                                .state
                                .overlays
                                .connections
                                .toggle_bluetooth_device(&addr)
                                .unwrap_or(false);
                            cx.notify();
                            linked
                        });
                        ShellModel::show_osd(
                            &model_dev,
                            OsdFeedback::show(
                                "Bluetooth",
                                format!(
                                    "{} {}",
                                    name,
                                    if linked { "connected" } else { "disconnected" }
                                ),
                                "bt",
                                None,
                            ),
                            cx,
                        );
                        return;
                    }
                    let connect = !model_dev
                        .read(cx)
                        .state
                        .overlays
                        .connections
                        .bluetooth_devices
                        .iter()
                        .find(|device| device.address == addr)
                        .map(|device| device.connected)
                        .unwrap_or(false);
                    let address = addr.clone();
                    let apply_address = addr.clone();
                    let label = name.clone();
                    spawn_backend(
                        model_dev.clone(),
                        cx,
                        move || {
                            let result = crate::backends::set_bluetooth_device(&address, connect);
                            let snapshot = crate::backends::read_bluetooth();
                            (result, snapshot)
                        },
                        move |m, (result, snapshot)| match result {
                            Ok(()) => {
                                if snapshot.available {
                                    m.state.overlays.connections.bluetooth_enabled =
                                        snapshot.powered;
                                    m.state.overlays.connections.bluetooth_devices =
                                        snapshot.devices;
                                } else if let Some(device) = m
                                    .state
                                    .overlays
                                    .connections
                                    .bluetooth_devices
                                    .iter_mut()
                                    .find(|device| device.address == apply_address)
                                {
                                    device.connected = connect;
                                }
                                Some(OsdFeedback::show(
                                    "Bluetooth",
                                    format!(
                                        "{} {}",
                                        label,
                                        if connect { "connected" } else { "disconnected" }
                                    ),
                                    "bt",
                                    None,
                                ))
                            }
                            Err(error) => {
                                Some(OsdFeedback::show("Bluetooth failed", error, "bt", None))
                            }
                        },
                    );
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(div().text_size(px(theme.typography.body)).child(dev.name))
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(dev.kind),
                        ),
                )
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.caption))
                        .text_color(color(if dev.connected && bt_on {
                            theme.accent
                        } else {
                            theme.ink_dim
                        }))
                        .child(status),
                ),
        );
    }

    let mut sheet = glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Connections",
            "NM + BLUEZ".into(),
            true,
        ))
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    chip(
                        theme,
                        if wifi_on {
                            "Wi-Fi · On"
                        } else {
                            "Wi-Fi · Off"
                        },
                        wifi_on,
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let demo = model_wifi.read(cx).state.demo;
                        if demo {
                            model_wifi.update(cx, |m, cx| {
                                m.state.overlays.connections.wifi_enabled =
                                    !m.state.overlays.connections.wifi_enabled;
                                m.state.quick_settings.wifi_connected =
                                    m.state.overlays.connections.active_ssid().is_some();
                                cx.notify();
                            });
                            return;
                        }
                        let target = !model_wifi.read(cx).state.overlays.connections.wifi_enabled;
                        spawn_backend(
                            model_wifi.clone(),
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
                                            "Disconnected".into()
                                        } else {
                                            "Wi-Fi off".into()
                                        };
                                        m.state.quick_settings.wifi_connected = false;
                                    }
                                    Some(OsdFeedback::show(
                                        "Wi-Fi",
                                        if target { "Radio on" } else { "Radio off" },
                                        "wifi",
                                        None,
                                    ))
                                }
                                Err(error) => {
                                    Some(OsdFeedback::show("Wi-Fi failed", error, "wifi", None))
                                }
                            },
                        );
                    }),
                )
                .child(
                    chip(
                        theme,
                        if bt_on {
                            "Bluetooth · On"
                        } else {
                            "Bluetooth · Off"
                        },
                        bt_on,
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let demo = model_bt.read(cx).state.demo;
                        if demo {
                            model_bt.update(cx, |m, cx| {
                                m.state.overlays.connections.bluetooth_enabled =
                                    !m.state.overlays.connections.bluetooth_enabled;
                                cx.notify();
                            });
                            return;
                        }
                        let target = !model_bt
                            .read(cx)
                            .state
                            .overlays
                            .connections
                            .bluetooth_enabled;
                        spawn_backend(
                            model_bt.clone(),
                            cx,
                            move || {
                                let result = crate::backends::set_bluetooth_power(target);
                                let snapshot = crate::backends::read_bluetooth();
                                (result, snapshot)
                            },
                            move |m, (result, snapshot)| match result {
                                Ok(()) => {
                                    m.state.overlays.connections.bluetooth_enabled =
                                        if snapshot.available {
                                            snapshot.powered
                                        } else {
                                            target
                                        };
                                    if snapshot.available {
                                        m.state.overlays.connections.bluetooth_devices =
                                            snapshot.devices;
                                    }
                                    Some(OsdFeedback::show(
                                        "Bluetooth",
                                        if target { "Radio on" } else { "Radio off" },
                                        "bt",
                                        None,
                                    ))
                                }
                                Err(error) => {
                                    Some(OsdFeedback::show("Bluetooth failed", error, "bt", None))
                                }
                            },
                        );
                    }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("WI-FI NETWORKS"),
                )
                .child(net_list),
        )
        .child(section_divider(theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("BLUETOOTH DEVICES"),
                )
                .child(bt_list),
        );

    // VPN (#28): only when NetworkManager has VPN connections configured.
    if !vpn_connections.is_empty() {
        let mut vpn_list = div().flex().flex_col().gap(px(6.0)).w_full();
        for vpn in vpn_connections {
            let name = vpn.name.clone();
            let model_vpn = model.clone();
            vpn_list = vpn_list.child(
                caldera_card(theme, vpn.active)
                    .px(px(12.0))
                    .py(px(9.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let demo = model_vpn.read(cx).state.demo;
                        if demo {
                            let active = model_vpn.update(cx, |m, cx| {
                                let active = m
                                    .state
                                    .overlays
                                    .connections
                                    .toggle_vpn(&name)
                                    .unwrap_or(false);
                                cx.notify();
                                active
                            });
                            ShellModel::show_osd(
                                &model_vpn,
                                OsdFeedback::show(
                                    "VPN",
                                    format!(
                                        "{} {}",
                                        name,
                                        if active { "connected" } else { "disconnected" }
                                    ),
                                    "wifi",
                                    None,
                                ),
                                cx,
                            );
                            return;
                        }
                        let connect = !model_vpn
                            .read(cx)
                            .state
                            .overlays
                            .connections
                            .vpn_connections
                            .iter()
                            .find(|v| v.name == name)
                            .map(|v| v.active)
                            .unwrap_or(false);
                        let target_name = name.clone();
                        let label = name.clone();
                        spawn_backend(
                            model_vpn.clone(),
                            cx,
                            move || {
                                let result =
                                    crate::backends::set_vpn_connection(&target_name, connect);
                                let vpns = crate::backends::read_vpn_connections();
                                (result, vpns)
                            },
                            move |m, (result, vpns)| match result {
                                Ok(()) => {
                                    if vpns.is_empty() {
                                        let _ = m.state.overlays.connections.toggle_vpn(&label);
                                    } else {
                                        m.state.overlays.connections.apply_vpn_connections(vpns);
                                    }
                                    Some(OsdFeedback::show(
                                        "VPN",
                                        format!(
                                            "{} {}",
                                            label,
                                            if connect { "connected" } else { "disconnected" }
                                        ),
                                        "wifi",
                                        None,
                                    ))
                                }
                                Err(error) => {
                                    Some(OsdFeedback::show("VPN failed", error, "wifi", None))
                                }
                            },
                        );
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(div().text_size(px(theme.typography.body)).child(vpn.name))
                            .child(
                                div()
                                    .text_size(px(theme.typography.micro))
                                    .text_color(color(theme.ink_faint))
                                    .child(vpn.kind),
                            ),
                    )
                    .child(
                        div()
                            .font_family(theme.typography.mono)
                            .text_size(px(theme.typography.caption))
                            .text_color(color(if vpn.active {
                                theme.accent
                            } else {
                                theme.ink_dim
                            }))
                            .child(if vpn.active {
                                "Connected"
                            } else {
                                "Disconnected"
                            }),
                    ),
            );
        }
        sheet = sheet.child(section_divider(theme)).child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child(match &vpn_active {
                            Some(name) => format!("VPN · {name}"),
                            None => "VPN".into(),
                        }),
                )
                .child(vpn_list),
        );
    }

    sheet
}

/// One notification card. `extra_count` is set for the newest entry of a
/// collapsed stack: the footer row then expands the whole app group.
fn notification_card(
    theme: &CalderaTheme,
    model: &Entity<ShellModel>,
    item: &crate::overlays::NotificationItem,
    extra_count: usize,
) -> gpui::Div {
    let (id, revision) = (item.id, item.revision);
    let model_dismiss = model.clone();
    let mut card = caldera_card(theme, false)
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.accent))
                                .child(item.app.to_uppercase()),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(item.time_label.clone()),
                        ),
                )
                .child(icon_button(theme, "×").on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        model_dismiss.update(cx, |m, cx| {
                            m.state.overlays.notifications.dismiss(id);
                            m.state.unread_notifications =
                                m.state.overlays.notifications.items.len();
                            cx.notify();
                        });
                        crate::gpui_app::notify_request(
                            &model_dismiss,
                            NotifyRequest::Remove { id, revision },
                            cx,
                        );
                    },
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .when_some(
                    crate::gpui_app::notification_thumbnail(item, 40.0),
                    |row, thumb| row.child(thumb),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.body))
                                .text_color(color(theme.ink))
                                .child(item.title.clone()),
                        )
                        .when(!item.body.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_size(px(theme.typography.caption))
                                    .text_color(color(theme.ink_dim))
                                    .child(crate::gpui_app::styled_notification_body(theme, item)),
                            )
                        }),
                ),
        );
    if extra_count > 0 {
        card = card.child(group_toggle_row(
            theme,
            model,
            &item.app,
            extra_count,
            false,
        ));
    }
    card
}

/// "N more from App" / "Show less" row that expands or collapses a stack.
fn group_toggle_row(
    theme: &CalderaTheme,
    model: &Entity<ShellModel>,
    app: &str,
    extra_count: usize,
    expanded: bool,
) -> gpui::Div {
    let app_key = app.to_owned();
    let model_toggle = model.clone();
    div()
        .mt(px(4.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .text_size(px(theme.typography.micro))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(color(theme.ink_dim))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            model_toggle.update(cx, |m, cx| {
                m.state.overlays.notifications.toggle_group(&app_key);
                cx.notify();
            });
        })
        .child(icon(
            theme,
            if expanded { icons::MINUS } else { icons::PLUS },
            12.0,
        ))
        .child(if expanded {
            "Show less".to_owned()
        } else {
            format!("{extra_count} more from {app}")
        })
}

/// Notifications centre overlay with dismiss, Clear All, and DND toggle.
pub fn render_notifications(
    model: &Entity<ShellModel>,
    cx: &mut Context<SheetHostView>,
) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let items = state.overlays.notifications.items.clone();
    let dnd = state.dnd;
    let count = items.len();

    let model_dnd = model.clone();
    let model_clear = model.clone();

    let mut list = div().flex().flex_col().gap(px(8.0)).w_full();
    if items.is_empty() {
        list = list.child(empty_state(theme, icons::BELL, "You're all caught up."));
    } else {
        let groups_state = state.overlays.notifications.clone();
        for group in groups_state.groups() {
            let expanded = groups_state.is_expanded(&group.app);
            if !group.is_stacked() || expanded {
                for item in &group.items {
                    list = list.child(notification_card(theme, model, item, 0));
                }
                if expanded {
                    list = list.child(div().px(px(4.0)).child(group_toggle_row(
                        theme,
                        model,
                        &group.app,
                        group.items.len().saturating_sub(1),
                        true,
                    )));
                }
            } else if let Some(newest) = group.newest() {
                list = list.child(notification_card(
                    theme,
                    model,
                    newest,
                    group.items.len() - 1,
                ));
            }
        }
    }

    glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Notifications",
            format!("{count} UNREAD"),
            false,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    chip(
                        theme,
                        if dnd {
                            "Do not disturb · On"
                        } else {
                            "Do not disturb · Off"
                        },
                        dnd,
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let enabled = model_dnd.update(cx, |m, cx| {
                            m.state.dnd = !m.state.dnd;
                            cx.notify();
                            m.state.dnd
                        });
                        crate::gpui_app::notify_request(
                            &model_dnd,
                            NotifyRequest::Dnd { enabled },
                            cx,
                        );
                    }),
                )
                .child(caldera_button(theme, "Clear all", false).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        model_clear.update(cx, |m, cx| {
                            m.state.overlays.notifications.clear();
                            m.state.unread_notifications = 0;
                            cx.notify();
                        });
                        crate::gpui_app::notify_request(&model_clear, NotifyRequest::Clear, cx);
                    },
                )),
        )
        .child(list)
}

/// Power & Session overlay (Battery gauge, power profile switcher, two-step confirmed actions).
pub fn render_power(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let power = &state.overlays.power;
    let pct = power.battery_percent;
    let charging = power.charging;
    let profile = power.profile;
    let pending = power.pending_confirm;

    let mut profiles = div().flex().gap(px(8.0));
    for p in [
        PowerProfileKind::PowerSaver,
        PowerProfileKind::Balanced,
        PowerProfileKind::Performance,
    ] {
        let model_p = model.clone();
        profiles = profiles.child(chip(theme, p.label(), profile == p).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                let demo = model_p.read(cx).state.demo;
                if demo {
                    model_p.update(cx, |m, cx| {
                        m.state.overlays.power.profile = p;
                        cx.notify();
                    });
                    ShellModel::show_osd(
                        &model_p,
                        OsdFeedback::show("Power profile", p.label(), "power", None),
                        cx,
                    );
                    return;
                }
                spawn_backend(
                    model_p.clone(),
                    cx,
                    move || crate::backends::set_power_profile(p),
                    move |m, result| match result {
                        Ok(()) => {
                            m.state.overlays.power.profile = p;
                            Some(OsdFeedback::show("Power profile", p.label(), "power", None))
                        }
                        Err(error) => Some(OsdFeedback::show(
                            "Power profile failed",
                            error,
                            "power",
                            None,
                        )),
                    },
                );
            },
        ));
    }

    let mut actions = div().flex().flex_wrap().gap(px(8.0));
    for act in [
        PendingPowerAction::Lock,
        PendingPowerAction::Suspend,
        PendingPowerAction::Reboot,
        PendingPowerAction::PowerOff,
    ] {
        let model_a = model.clone();
        let destructive = matches!(
            act,
            PendingPowerAction::PowerOff | PendingPowerAction::Reboot
        );
        actions =
            actions.child(
                caldera_button(theme, act.label(), destructive && pending == Some(act))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        model_a.update(cx, |m, cx| {
                            m.state.overlays.power.pending_confirm = Some(act);
                            cx.notify();
                        });
                    }),
            );
    }

    // Battery charge limit (#43): shown only when the battery exposes a
    // threshold; chips only when writable without root, else read-only status.
    let charge_section = if power.charge_limit_supported {
        let current = power.charge_limit;
        let mut limits = div().flex().gap(px(8.0));
        if power.charge_limit_writable {
            for limit in [80_u8, 100] {
                let model_l = model.clone();
                limits = limits.child(
                    chip(
                        theme,
                        if limit == 100 { "Full" } else { "80%" },
                        current == Some(limit),
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let (demo, previous) = model_l.update(cx, |m, cx| {
                            let previous = m.state.overlays.power.begin_charge_limit_change(limit);
                            cx.notify();
                            (m.state.demo, previous)
                        });
                        if demo {
                            return;
                        }
                        spawn_backend(
                            model_l.clone(),
                            cx,
                            move || crate::backends::set_charge_limit(limit),
                            move |m, result| match result {
                                Ok(()) => Some(OsdFeedback::show(
                                    "Charge limit",
                                    crate::overlays::charge_limit_label(Some(limit)),
                                    "power",
                                    None,
                                )),
                                Err(error) => {
                                    m.state
                                        .overlays
                                        .power
                                        .revert_charge_limit_change(limit, previous);
                                    Some(OsdFeedback::show(
                                        "Charge limit failed",
                                        error,
                                        "power",
                                        None,
                                    ))
                                }
                            },
                        );
                    }),
                );
            }
        }
        let mut section = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .font_family(theme.typography.mono)
                    .text_size(px(theme.typography.micro))
                    .text_color(color(theme.ink_faint))
                    .child("BATTERY CHARGE LIMIT"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(theme.typography.body))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(color(theme.ink))
                            .child(crate::overlays::charge_limit_label(current)),
                    )
                    .when(power.charge_limit_writable, |el| el.child(limits)),
            );
        if !power.charge_limit_writable {
            section = section.child(
                div()
                    .text_size(px(theme.typography.caption))
                    .text_color(color(theme.ink_dim))
                    .child("Read-only on this machine — changing it needs root."),
            );
        }
        Some(section)
    } else {
        None
    };

    let mut sheet = glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Power & session",
            format!("{pct}%"),
            true,
        ))
        .child(
            div()
                .p(px(14.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.glass_deep))
                .border_1()
                .border_color(color(theme.rim))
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
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.ink_dim))
                                .child(if charging {
                                    "Battery · Charging"
                                } else {
                                    "Battery · Discharging"
                                }),
                        )
                        .child(
                            div()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.mint))
                                .child(format!("{pct}%")),
                        ),
                )
                .child(progress_bar(theme, pct as f32 / 100.0)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("PERFORMANCE PROFILE"),
                )
                .child(profiles),
        )
        .when_some(charge_section, |el, section| {
            el.child(section_divider(theme)).child(section)
        })
        .child(section_divider(theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("SESSION ACTIONS"),
                )
                .child(actions),
        );

    if let Some(act) = pending {
        let model_cancel = model.clone();
        let model_confirm = model.clone();
        sheet = sheet.child(
            caldera_card(theme, true)
                .p(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink))
                        .child(format!("Confirm {}?", act.label())),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(caldera_button(theme, "Cancel", false).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                model_cancel.update(cx, |m, cx| {
                                    m.state.overlays.power.pending_confirm = None;
                                    cx.notify();
                                });
                            },
                        ))
                        .child(caldera_button(theme, "Confirm", true).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                let demo = model_confirm.update(cx, |m, cx| {
                                    m.state.close_all_sheets();
                                    cx.notify();
                                    m.state.demo
                                });
                                ShellModel::sync_sheet_window(&model_confirm, cx);
                                if demo {
                                    ShellModel::show_osd(
                                        &model_confirm,
                                        OsdFeedback::show("Session", act.label(), "power", None),
                                        cx,
                                    );
                                } else {
                                    // Process spawning/waiting happens off the UI thread; the
                                    // OSD reports the real outcome afterwards.
                                    let model_task = model_confirm.clone();
                                    cx.spawn(async move |cx| {
                                        let outcome = cx
                                            .background_executor()
                                            .spawn(async move {
                                                let mut commands =
                                                    crate::overlays::SystemSessionCommands;
                                                crate::overlays::execute_session_action(
                                                    act,
                                                    &mut commands,
                                                )
                                            })
                                            .await;
                                        let _ = cx.update(|cx| {
                                            let osd = match outcome {
                                                Ok(()) => OsdFeedback::show(
                                                    "Session",
                                                    act.label(),
                                                    "power",
                                                    None,
                                                ),
                                                Err(error) => {
                                                    tracing::warn!(
                                                        %error,
                                                        "session action failed"
                                                    );
                                                    OsdFeedback::show(
                                                        "Session failed",
                                                        error,
                                                        "power",
                                                        None,
                                                    )
                                                }
                                            };
                                            ShellModel::show_osd(&model_task, osd, cx);
                                        });
                                    })
                                    .detach();
                                }
                            },
                        )),
                ),
        );
    }

    sheet
}

/// Width of the focused-window menu sheet.
pub(crate) const WINDOW_MENU_WIDTH: f32 = 340.0;

/// Activate one focused-window menu choice: close the menu, then dispatch it
/// to the compositor (or open the Windows launcher for `AllWindows`).
fn activate_window_menu_choice(
    model: &Entity<ShellModel>,
    choice: WindowMenuChoice,
    cx: &mut gpui::App,
) {
    if choice == WindowMenuChoice::AllWindows {
        model.update(cx, |m, cx| {
            m.state
                .open_sheet(ActiveSheet::Launcher(crate::state::LauncherMode::Windows));
            cx.notify();
        });
        ShellModel::sync_sheet_window(model, cx);
        return;
    }
    let demo = model.update(cx, |m, cx| {
        m.state.close_all_sheets();
        cx.notify();
        m.state.demo
    });
    ShellModel::sync_sheet_window(model, cx);
    if !demo {
        if let Some(action) = choice.comp_action() {
            crate::gpui_app::send_compositor_action(action);
        }
    }
}

/// One icon + label row of the focused-window menu.
fn window_menu_row(
    model: &Entity<ShellModel>,
    theme: &CalderaTheme,
    glyph: &'static str,
    choice: WindowMenuChoice,
    is_floating: bool,
) -> gpui::Div {
    let rose = choice == WindowMenuChoice::CloseWindow;
    let hover_bg = color(theme.control);
    let model_row = model.clone();
    div()
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(10.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .text_size(px(theme.typography.body))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(color(if rose { theme.rose } else { theme.ink }))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            activate_window_menu_choice(&model_row, choice, cx);
        })
        .child(icon(theme, glyph, 16.0))
        .child(div().truncate().child(choice.label(is_floating).to_owned()))
}

/// Focused-window actions menu from the bar's app-name pill: fullscreen,
/// float/tile, column placement, workspace moves, close, and the full list.
pub fn render_window_menu(
    model: &Entity<ShellModel>,
    cx: &mut Context<SheetHostView>,
) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let Some(window) = state.comp.windows.iter().find(|w| w.is_focused) else {
        return glass_surface(theme)
            .w(px(WINDOW_MENU_WIDTH))
            .p(px(18.0))
            .child(
                div()
                    .text_color(color(theme.ink_dim))
                    .child("No focused window"),
            );
    };
    let is_floating = window.is_floating;
    let current_idx = window
        .workspace_id
        .and_then(|id| state.comp.workspaces.iter().find(|ws| ws.id == id))
        .map(|ws| ws.idx);
    let existing: Vec<u8> = state.comp.workspaces.iter().map(|ws| ws.idx).collect();
    let title = window
        .app_id
        .as_deref()
        .map(|id| state.launcher.app_display_name(id))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| window.display_title().to_owned());

    let mut chips = div().flex().flex_wrap().gap(px(6.0));
    for (idx, is_new) in workspace_chips(&existing) {
        let is_current = current_idx == Some(idx);
        let label = if is_new {
            "New".to_owned()
        } else {
            idx.to_string()
        };
        let model_chip = model.clone();
        chips = chips.child(chip(theme, label, is_current).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                if is_current {
                    model_chip.update(cx, |m, cx| {
                        m.state.close_all_sheets();
                        cx.notify();
                    });
                    ShellModel::sync_sheet_window(&model_chip, cx);
                } else {
                    activate_window_menu_choice(
                        &model_chip,
                        WindowMenuChoice::MoveToWorkspace(idx),
                        cx,
                    );
                }
            },
        ));
    }

    glass_surface(theme)
        .w(px(WINDOW_MENU_WIDTH))
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(sheet_header(model, cx, &title, String::new(), false))
        .child(window_menu_row(
            model,
            theme,
            icons::FULLSCREEN,
            WindowMenuChoice::Fullscreen,
            is_floating,
        ))
        .child(window_menu_row(
            model,
            theme,
            if is_floating {
                icons::GRID
            } else {
                icons::FLOAT
            },
            WindowMenuChoice::ToggleFloating,
            is_floating,
        ))
        .child(window_menu_row(
            model,
            theme,
            icons::COLUMNS,
            WindowMenuChoice::MaximizeColumn,
            is_floating,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .px(px(10.0))
                .pt(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .text_size(px(theme.typography.body))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(color(theme.ink_dim))
                        .child(icon(theme, icons::ARROW_RIGHT_TO_LINE, 16.0))
                        .child(WindowMenuChoice::MoveToWorkspace(0).label(is_floating)),
                )
                .child(div().px(px(26.0)).child(chips)),
        )
        .child(window_menu_row(
            model,
            theme,
            icons::ALIGN_CENTER_HORIZONTAL,
            WindowMenuChoice::CenterColumn,
            is_floating,
        ))
        .child(div().py(px(6.0)).child(section_divider(theme)))
        .child(window_menu_row(
            model,
            theme,
            icons::APP_WINDOW,
            WindowMenuChoice::AllWindows,
            is_floating,
        ))
        .child(div().py(px(6.0)).child(section_divider(theme)))
        .child(window_menu_row(
            model,
            theme,
            icons::X,
            WindowMenuChoice::CloseWindow,
            is_floating,
        ))
}

/// Tools & Storage overlay (Capture controls, clipboard history, removable UDisks2 drives).
pub fn render_tools(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let clip_items = state.overlays.tools.clipboard.clone();
    let drives = state.overlays.tools.drives.clone();
    let ocr_available = state.overlays.tools.ocr_available;
    let empty_hint = |glyph: &'static str, text: &'static str| empty_state(theme, glyph, text);
    let clip_empty = clip_items.is_empty();
    let drives_empty = drives.is_empty();

    let model_shot = model.clone();
    let model_rec = model.clone();
    let model_ocr = model.clone();

    let mut clip_list = div().flex().flex_col().gap(px(6.0));
    for entry in clip_items.into_iter().take(6) {
        let model_copy = model.clone();
        let preview = entry.preview();
        let is_image = entry.is_image();
        let entry_copy = entry;
        let body = if is_image {
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .size(px(32.0))
                        .flex_none()
                        .rounded_full()
                        .bg(color(theme.control))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(color(theme.ink))
                        .child(icon(theme, icons::IMAGE, 15.0)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.body))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(color(theme.ink))
                                .child(preview.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child("Click to copy the image back"),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_dim))
                .child(preview)
                .into_any_element()
        };
        clip_list = clip_list.child(
            caldera_card(theme, false)
                .px(px(12.0))
                .py(px(8.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let demo = model_copy.read(cx).state.demo;
                    if demo {
                        ShellModel::show_osd(
                            &model_copy,
                            OsdFeedback::show("Clipboard", "Copied to selection", "clip", None),
                            cx,
                        );
                        return;
                    }
                    let entry = entry_copy.clone();
                    spawn_backend(
                        model_copy.clone(),
                        cx,
                        move || match &entry.text {
                            Some(text) => crate::backends::write_clipboard(text),
                            None => crate::backends::write_clipboard_image(&entry.image_bytes),
                        },
                        |_model, result| match result {
                            Ok(()) => Some(OsdFeedback::show(
                                "Clipboard",
                                "Copied to selection",
                                "clip",
                                None,
                            )),
                            Err(error) => {
                                Some(OsdFeedback::show("Clipboard failed", error, "clip", None))
                            }
                        },
                    );
                })
                .child(body),
        );
    }

    if clip_empty {
        clip_list = clip_list.child(empty_hint(
            icons::CLIPBOARD,
            "Nothing copied yet. Enable history in Settings → Clipboard, then copied text and images show up here.",
        ));
    } else {
        clip_list = clip_list.child(
            div()
                .text_size(px(theme.typography.micro))
                .text_color(color(theme.ink_faint))
                .child("Search everything with >clip in the launcher."),
        );
    }

    let mut drive_list = div().flex().flex_col().gap(px(6.0));
    if drives_empty {
        drive_list = drive_list.child(empty_hint(
            icons::DISK,
            "No removable drives. Plug one in to mount it here.",
        ));
    }
    for drv in drives {
        let drv_id = drv.id.clone();
        let drv_label = drv.label.clone();
        let model_drv = model.clone();
        drive_list = drive_list.child(
            caldera_card(theme, drv.mounted)
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let demo = model_drv.read(cx).state.demo;
                    if demo {
                        let mounted = model_drv.update(cx, |m, cx| {
                            let res = m
                                .state
                                .overlays
                                .tools
                                .toggle_drive_mount(&drv_id)
                                .unwrap_or(false);
                            cx.notify();
                            res
                        });
                        ShellModel::show_osd(
                            &model_drv,
                            OsdFeedback::show(
                                "Storage",
                                format!(
                                    "{} {}",
                                    drv_label,
                                    if mounted { "mounted" } else { "ejected" }
                                ),
                                "storage",
                                None,
                            ),
                            cx,
                        );
                        return;
                    }
                    let was_mounted = model_drv
                        .read(cx)
                        .state
                        .overlays
                        .tools
                        .drives
                        .iter()
                        .find(|drive| drive.id == drv_id)
                        .map(|drive| drive.mounted)
                        .unwrap_or(false);
                    let device = drv_id.clone();
                    let label = drv_label.clone();
                    spawn_backend(
                        model_drv.clone(),
                        cx,
                        move || {
                            let result = if was_mounted {
                                crate::backends::unmount_drive(&device)
                            } else {
                                crate::backends::mount_drive(&device)
                            };
                            let drives = crate::backends::read_removable_drives();
                            (result, drives)
                        },
                        move |m, (result, drives)| {
                            m.state.overlays.tools.drives = drives;
                            match result {
                                Ok(()) => Some(OsdFeedback::show(
                                    "Storage",
                                    format!(
                                        "{} {}",
                                        label,
                                        if was_mounted { "ejected" } else { "mounted" }
                                    ),
                                    "storage",
                                    None,
                                )),
                                Err(error) => Some(OsdFeedback::show(
                                    "Storage failed",
                                    error,
                                    "storage",
                                    None,
                                )),
                            }
                        },
                    );
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(div().text_size(px(theme.typography.body)).child(drv.label))
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(drv.size_label),
                        ),
                )
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(if drv.mounted {
                            theme.accent
                        } else {
                            theme.accent
                        }))
                        .child(if drv.mounted { "EJECT" } else { "MOUNT" }),
                ),
        );
    }

    // Recording options for the *next* recording: microphone capture and
    // GIF export. The GIF chip only appears when ffmpeg can do the export.
    let show_rec_toggles = state.overlays.tools.recording_available
        || state.overlays.tools.ffmpeg_available
        || state.overlays.tools.editor_available;
    let mut rec_toggles = div().flex().flex_wrap().gap(px(8.0));
    if state.overlays.tools.recording_available {
        let model_mic = model.clone();
        rec_toggles = rec_toggles.child(
            chip(theme, "Microphone", state.overlays.tools.record_mic).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    model_mic.update(cx, |m, cx| {
                        m.state.overlays.tools.toggle_record_mic();
                        cx.notify();
                    });
                },
            ),
        );
    }
    if state.overlays.tools.ffmpeg_available {
        let model_gif = model.clone();
        rec_toggles = rec_toggles.child(
            chip(theme, "GIF output", state.overlays.tools.record_as_gif).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    model_gif.update(cx, |m, cx| {
                        m.state.overlays.tools.toggle_record_as_gif();
                        cx.notify();
                    });
                },
            ),
        );
    }
    if state.overlays.tools.editor_available {
        let model_annotate = model.clone();
        rec_toggles = rec_toggles.child(
            chip(
                theme,
                "Annotate",
                state.overlays.tools.annotate_after_capture,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_annotate.update(cx, |m, cx| {
                    m.state.overlays.tools.toggle_annotate();
                    cx.notify();
                });
            }),
        );
    }

    glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Desktop tools",
            "CAPTURE + STORAGE".into(),
            true,
        ))
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(caldera_button(theme, "Screenshot", true).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        if model_shot.read(cx).state.demo {
                            ShellModel::show_osd(
                                &model_shot,
                                OsdFeedback::show("Capture", "Screenshot saved", "capture", None),
                                cx,
                            );
                            return;
                        }
                        // `grim` blocks until the capture is written: run it off the UI thread
                        // and only report success once the PNG actually exists.
                        let model_task = model_shot.clone();
                        cx.spawn(async move |cx| {
                            let result = cx
                                .background_executor()
                                .spawn(async { crate::live::capture_screenshot() })
                                .await;
                            let _ = cx.update(|cx| {
                                let osd = match &result {
                                    Ok(path) => {
                                        let name = path
                                            .file_name()
                                            .map(|name| name.to_string_lossy().into_owned())
                                            .unwrap_or_else(|| path.display().to_string());
                                        // Optional annotate step: hand the PNG
                                        // to satty/swappy when toggled on.
                                        let detail = if model_task
                                            .read(cx)
                                            .state
                                            .overlays
                                            .tools
                                            .annotate_after_capture
                                        {
                                            match crate::live::screenshot_editor() {
                                                Some(editor) => {
                                                    match crate::live::launch_editor(editor, path) {
                                                        Ok(()) => {
                                                            format!(
                                                                "Saved {name} \u{00b7} {editor}"
                                                            )
                                                        }
                                                        Err(_) => format!("Saved {name}"),
                                                    }
                                                }
                                                None => format!("Saved {name}"),
                                            }
                                        } else {
                                            format!("Saved {name}")
                                        };
                                        OsdFeedback::show("Capture", detail, "capture", None)
                                    }
                                    Err(error) => {
                                        tracing::warn!(%error, "screenshot failed");
                                        OsdFeedback::show(
                                            "Capture failed",
                                            error.clone(),
                                            "capture",
                                            None,
                                        )
                                    }
                                };
                                ShellModel::show_osd(&model_task, osd, cx);
                            });
                        })
                        .detach();
                    },
                ))
                .child(
                    caldera_button(
                        theme,
                        if state.overlays.tools.recorder_pid.is_some() || state.recording {
                            "Stop recording"
                        } else {
                            "Record screen"
                        },
                        state.overlays.tools.recorder_pid.is_some() || state.recording,
                    )
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let (demo, pid, path, mic, gif) = {
                            let tools = &model_rec.read(cx).state.overlays.tools;
                            (
                                model_rec.read(cx).state.demo,
                                tools.recorder_pid,
                                tools.recording_path.clone(),
                                tools.record_mic,
                                tools.record_as_gif,
                            )
                        };
                        if demo {
                            let rec = model_rec.update(cx, |m, cx| {
                                m.state.recording = !m.state.recording;
                                cx.notify();
                                m.state.recording
                            });
                            ShellModel::show_osd(
                                &model_rec,
                                OsdFeedback::show(
                                    "Recorder",
                                    if rec { "Recording active" } else { "Stopped" },
                                    "capture",
                                    None,
                                ),
                                cx,
                            );
                            return;
                        }
                        if let (Some(pid), Some(path)) = (pid, path) {
                            // SIGINT finalizes the file; the GIF export (if
                            // toggled) runs right after, still off-thread.
                            spawn_backend(
                                model_rec.clone(),
                                cx,
                                move || crate::live::finish_recording(pid, &path, gif),
                                |m, result| {
                                    m.state.overlays.tools.recorder_pid = None;
                                    m.state.overlays.tools.recording_path = None;
                                    m.state.recording = false;
                                    match result {
                                        Ok(final_path) => {
                                            let name = final_path
                                                .file_name()
                                                .map(|n| n.to_string_lossy().into_owned())
                                                .unwrap_or_else(|| {
                                                    final_path.display().to_string()
                                                });
                                            Some(OsdFeedback::show(
                                                "Recording saved",
                                                name,
                                                "capture",
                                                None,
                                            ))
                                        }
                                        Err(error) => Some(OsdFeedback::show(
                                            "Recording issue",
                                            error,
                                            "capture",
                                            None,
                                        )),
                                    }
                                },
                            );
                            return;
                        }
                        // Dismiss the sheet so it is not recorded, then start
                        // the recorder with the toggled options.
                        model_rec.update(cx, |m, cx| {
                            m.state.close_all_sheets();
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_rec, cx);
                        spawn_backend(
                            model_rec.clone(),
                            cx,
                            move || crate::live::start_recording(mic),
                            move |m, result| match result {
                                Ok((pid, path)) => {
                                    m.state.overlays.tools.recorder_pid = Some(pid);
                                    m.state.overlays.tools.recording_path = Some(path);
                                    m.state.recording = true;
                                    let detail = match (mic, gif) {
                                        (true, true) => "With microphone \u{00b7} GIF on stop",
                                        (true, false) => "With microphone",
                                        (false, true) => "GIF on stop",
                                        (false, false) => "Screen only",
                                    };
                                    Some(OsdFeedback::show("Recording", detail, "capture", None))
                                }
                                Err(error) => Some(OsdFeedback::show(
                                    "Recording failed",
                                    error,
                                    "capture",
                                    None,
                                )),
                            },
                        );
                    }),
                ),
        )
        .when(show_rec_toggles, |el| el.child(rec_toggles))
        .when(ocr_available, |el| {
            el.child(div().flex().gap(px(8.0)).child(
                caldera_button(theme, "Text from screenshot", false).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        if model_ocr.read(cx).state.demo {
                            ShellModel::show_osd(
                                &model_ocr,
                                OsdFeedback::show(
                                    "Text copied",
                                    "Recognized text is on the clipboard (demo)",
                                    "clipboard",
                                    None,
                                ),
                                cx,
                            );
                            return;
                        }
                        // Dismiss the sheet first so the region selector
                        // and capture never include it.
                        model_ocr.update(cx, |m, cx| {
                            m.state.close_all_sheets();
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_ocr, cx);
                        spawn_backend(
                            model_ocr.clone(),
                            cx,
                            crate::live::capture_region_ocr,
                            |_model, result| match result {
                                Ok(text) => Some(OsdFeedback::show(
                                    "Text copied",
                                    crate::live::ocr_preview(&text, 64),
                                    "clipboard",
                                    None,
                                )),
                                Err(error) if error.contains("cancelled") => None,
                                Err(error) => {
                                    Some(OsdFeedback::show("OCR failed", error, "clipboard", None))
                                }
                            },
                        );
                    },
                ),
            ))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("CLIPBOARD HISTORY"),
                )
                .child(clip_list),
        )
        .child(section_divider(theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("REMOVABLE DRIVES"),
                )
                .child(drive_list),
        )
}

/// System Tray overlay (StatusNotifierItem list).
pub fn render_tray(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let items = state.overlays.tray.items.clone();
    let count = items.len();

    let mut list = div().flex().flex_col().gap(px(7.0));
    if items.is_empty() {
        list = list.child(empty_state(
            theme,
            icons::GRID,
            "No background apps. Apps with a tray icon show up here.",
        ));
    } else {
        for item in items {
            let title = item.title.clone();
            let model_act = model.clone();
            list = list.child(
                caldera_card(theme, item.status == "Active")
                    .px(px(12.0))
                    .py(px(10.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        ShellModel::show_osd(
                            &model_act,
                            OsdFeedback::show(
                                "App tray",
                                format!("Activated {title}"),
                                "tray",
                                None,
                            ),
                            cx,
                        );
                    })
                    .child(div().text_size(px(theme.typography.body)).child(item.title))
                    .child(
                        div()
                            .font_family(theme.typography.mono)
                            .text_size(px(theme.typography.micro))
                            .text_color(color(if item.status == "Active" {
                                theme.mint
                            } else {
                                theme.ink_faint
                            }))
                            .child(item.status.to_uppercase()),
                    ),
            );
        }
    }

    glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "App tray",
            format!("{count} ACTIVE"),
            true,
        ))
        .child(list)
}

/// Wallpaper picker: thumbnail grid over the configured folders, plus the
/// automatic-rotation interval. Candidates and previews are scanned and
/// decoded off the UI thread (see `ShellModel::sync_sheet_window`).
pub fn render_wallpaper(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let (current, candidates, thumbs, loading, rotation) = {
        let m = model.read(cx);
        (
            m.wallpaper.clone(),
            m.wallpaper_candidates.clone(),
            m.wallpaper_thumbs.clone(),
            m.wallpaper_loading,
            m.state.wallpaper_rotation_minutes,
        )
    };
    let state = &model.read(cx).state;
    let theme = &state.theme;

    let mut grid = div().flex().flex_wrap().gap(px(10.0));
    for candidate in &candidates {
        let selected = current == candidate.to_string_lossy();
        let name = candidate
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let model_tile = model.clone();
        let path_string = candidate.to_string_lossy().into_owned();
        let tile = caldera_card(theme, selected)
            .w(px(144.0))
            .p(px(6.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                if model_tile.read(cx).state.demo {
                    model_tile.update(cx, |m, cx| {
                        m.wallpaper = path_string.clone();
                        m.wallpaper_rotated_at = Some(std::time::Instant::now());
                        m.state.refresh_theme();
                        cx.notify();
                    });
                    return;
                }
                crate::gpui_app::set_wallpaper(&model_tile, path_string.clone(), true, cx);
            })
            .child(match thumbs.get(candidate) {
                Some(thumb) => gpui::img(thumb.clone())
                    .w(px(132.0))
                    .h(px(84.0))
                    .flex_none()
                    .into_any_element(),
                None => div()
                    .w(px(132.0))
                    .h(px(84.0))
                    .flex_none()
                    .rounded(px(8.0))
                    .bg(color(theme.control))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(color(theme.ink_faint))
                    .child(icon(theme, icons::IMAGE, 22.0))
                    .into_any_element(),
            })
            .child(
                div()
                    .text_size(px(theme.typography.micro))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(color(if selected {
                        theme.on_accent_container
                    } else {
                        theme.ink_dim
                    }))
                    .truncate()
                    .child(name),
            );
        grid = grid.child(tile);
    }

    let mut rotation_row = div().flex().flex_wrap().gap(px(8.0));
    for (minutes, label) in [
        (0_u32, "Off"),
        (30, "30 min"),
        (60, "Hourly"),
        (360, "6 hours"),
        (720, "12 hours"),
        (1440, "Daily"),
    ] {
        let model_rot = model.clone();
        rotation_row = rotation_row.child(chip(theme, label, rotation == minutes).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                let (demo, minutes) = model_rot.update(cx, |m, cx| {
                    m.state.wallpaper_rotation_minutes = minutes;
                    cx.notify();
                    (m.state.demo, m.state.wallpaper_rotation_minutes)
                });
                ShellModel::show_osd(
                    &model_rot,
                    OsdFeedback::show(
                        "Rotation",
                        if minutes == 0 {
                            "Off".into()
                        } else {
                            format!("Every {minutes} minutes")
                        },
                        "settings",
                        None,
                    ),
                    cx,
                );
                if !demo {
                    spawn_backend(
                        model_rot.clone(),
                        cx,
                        move || crate::backends::persist_wallpaper_rotation(minutes),
                        |_model, result| match result {
                            Ok(()) => None,
                            Err(error) => Some(OsdFeedback::show(
                                "Rotation failed",
                                error,
                                "settings",
                                None,
                            )),
                        },
                    );
                }
            },
        ));
    }

    let body = if candidates.is_empty() {
        div().flex().flex_col().gap(px(6.0)).child(empty_state(
            theme,
            icons::IMAGE,
            if loading {
                "Loading wallpapers…"
            } else {
                "No wallpapers found. Add images to ~/Pictures/Wallpapers or list folders in [preferences.desktop]."
            },
        ))
    } else {
        grid
    };

    glass_surface(theme)
        .w(px(500.0))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Wallpapers",
            "PREVIEWS · ROTATION".into(),
            true,
        ))
        .child(body)
        .child(section_divider(theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("ROTATE AUTOMATICALLY"),
                )
                .child(rotation_row),
        )
}

/// First-login setup: wallpaper, accent, touchpad natural scroll and a
/// keyboard-layout hint. Every choice persists immediately; Finish writes
/// the config once more so the sheet never appears again.
pub fn render_setup(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let (current_wallpaper, candidates, loading) = {
        let m = model.read(cx);
        (
            m.wallpaper.clone(),
            m.wallpaper_candidates.clone(),
            m.wallpaper_loading,
        )
    };
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let accent = theme.accent_kind;
    let natural_scroll = state.input.touchpad_natural_scroll;
    let layouts = state.input.layouts.clone();

    let mut walls = div().flex().flex_wrap().gap(px(8.0));
    for candidate in candidates.iter().take(6) {
        let model_w = model.clone();
        let path_string = candidate.to_string_lossy().into_owned();
        let label = candidate
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        walls = walls.child(
            chip(
                theme,
                label,
                current_wallpaper == candidate.to_string_lossy(),
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                if model_w.read(cx).state.demo {
                    model_w.update(cx, |m, cx| {
                        m.wallpaper = path_string.clone();
                        m.state.refresh_theme();
                        cx.notify();
                    });
                    return;
                }
                crate::gpui_app::set_wallpaper(&model_w, path_string.clone(), true, cx);
            }),
        );
    }
    if candidates.is_empty() {
        walls = walls.child(
            div()
                .text_size(px(theme.typography.micro))
                .text_color(color(theme.ink_faint))
                .child(if loading {
                    "Loading wallpapers…"
                } else {
                    "Using the shipped Caldera wallpaper."
                }),
        );
    }
    let model_more = model.clone();
    walls = walls.child(chip(theme, "More wallpapers…", false).on_mouse_down(
        MouseButton::Left,
        move |_, _, cx| {
            model_more.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Wallpaper);
                cx.notify();
            });
            ShellModel::sync_sheet_window(&model_more, cx);
        },
    ));

    let mut accents = div().flex().gap(px(8.0));
    for (kind, label) in [
        (Accent::Dynamic, "Wallpaper"),
        (Accent::Blue, "Blue"),
        (Accent::Cyan, "Cyan"),
        (Accent::Violet, "Violet"),
        (Accent::Mint, "Mint"),
    ] {
        let model_a = model.clone();
        accents = accents.child(chip(theme, label, accent == kind).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                let (demo, accent, reduced, high_contrast, scale) = model_a.update(cx, |m, cx| {
                    m.state.set_accent(kind);
                    cx.notify();
                    (
                        m.state.demo,
                        m.state.theme.accent_kind,
                        m.state.theme.reduced_effects,
                        m.state.theme.high_contrast,
                        m.state.theme.scale,
                    )
                });
                if !demo {
                    persist_appearance(model_a.clone(), accent, reduced, high_contrast, scale, cx);
                }
            },
        ));
    }

    let model_pad = model.clone();
    let model_finish = model.clone();
    let section = |title: &'static str| {
        div()
            .font_family(theme.typography.mono)
            .text_size(px(theme.typography.micro))
            .text_color(color(theme.ink_faint))
            .child(title)
    };

    glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Welcome to Hyprlume",
            "FIRST LOGIN SETUP".into(),
            true,
        ))
        .child(div().flex().flex_col().gap(px(8.0)).child(section("WALLPAPER")).child(walls))
        .child(div().flex().flex_col().gap(px(8.0)).child(section("ACCENT")).child(accents))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(section("TOUCHPAD"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            chip(
                                theme,
                                if natural_scroll {
                                    "Natural scroll · On"
                                } else {
                                    "Natural scroll · Off"
                                },
                                natural_scroll,
                            )
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                let (demo, input) = model_pad.update(cx, |m, cx| {
                                    m.state.input.touchpad_natural_scroll =
                                        !m.state.input.touchpad_natural_scroll;
                                    cx.notify();
                                    (m.state.demo, m.state.input.clone())
                                });
                                ShellModel::show_osd(
                                    &model_pad,
                                    OsdFeedback::show(
                                        "Touchpad",
                                        if input.touchpad_natural_scroll {
                                            "Natural scroll on"
                                        } else {
                                            "Natural scroll off"
                                        },
                                        "settings",
                                        None,
                                    ),
                                    cx,
                                );
                                if !demo {
                                    spawn_backend(
                                        model_pad.clone(),
                                        cx,
                                        move || crate::backends::persist_input(input),
                                        |_model, result| match result {
                                            Ok(()) => None,
                                            Err(error) => Some(OsdFeedback::show(
                                                "Touchpad failed",
                                                error,
                                                "settings",
                                                None,
                                            )),
                                        },
                                    );
                                }
                            }),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(
                                    "Saved in Hyprlume settings; your compositor's input section still applies and Hyprlume never edits it.",
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(section("KEYBOARD"))
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .child(format!("Keyboard layout: {layouts}")),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child(
                            "Layouts come from your compositor config; switch them from the bar.",
                        ),
                ),
        )
        .child(
            caldera_button(theme, "Finish setup", true).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    let (demo, accent, reduced, high_contrast, scale, input) =
                        model_finish.update(cx, |m, cx| {
                            let values = (
                                m.state.demo,
                                m.state.theme.accent_kind,
                                m.state.theme.reduced_effects,
                                m.state.theme.high_contrast,
                                m.state.theme.scale,
                                m.state.input.clone(),
                            );
                            m.state.close_all_sheets();
                            cx.notify();
                            values
                        });
                    ShellModel::sync_sheet_window(&model_finish, cx);
                    ShellModel::show_osd(
                        &model_finish,
                        OsdFeedback::show("Welcome", "Hyprlume is set up", "settings", None),
                        cx,
                    );
                    if !demo {
                        spawn_backend(
                            model_finish.clone(),
                            cx,
                            move || {
                                crate::backends::persist_appearance(
                                    accent,
                                    reduced,
                                    high_contrast,
                                    scale,
                                )?;
                                crate::backends::persist_input(input)
                            },
                            |_model, result| match result {
                                Ok(()) => None,
                                Err(error) => Some(OsdFeedback::show(
                                    "Setup failed",
                                    error,
                                    "settings",
                                    None,
                                )),
                            },
                        );
                    }
                },
            ),
        )
}

/// Settings overlay (Caldera Prism accent, Liquid Glass / Reduced Effects, High Contrast, UI Scale).
pub fn render_settings(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let accent = theme.accent_kind;
    let reduced = theme.reduced_effects;
    let hc = theme.high_contrast;
    let scale = theme.scale;

    let mut accents = div().flex().gap(px(8.0));
    for (kind, label) in [
        (Accent::Dynamic, "Wallpaper"),
        (Accent::Blue, "Blue"),
        (Accent::Cyan, "Cyan"),
        (Accent::Violet, "Violet"),
        (Accent::Mint, "Mint"),
    ] {
        let model_a = model.clone();
        accents = accents.child(chip(theme, label, accent == kind).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                let (demo, accent, reduced, high_contrast, scale) = model_a.update(cx, |m, cx| {
                    m.state.set_accent(kind);
                    cx.notify();
                    (
                        m.state.demo,
                        m.state.theme.accent_kind,
                        m.state.theme.reduced_effects,
                        m.state.theme.high_contrast,
                        m.state.theme.scale,
                    )
                });
                ShellModel::show_osd(
                    &model_a,
                    OsdFeedback::show("Accent", label, "settings", None),
                    cx,
                );
                if !demo {
                    persist_appearance(model_a.clone(), accent, reduced, high_contrast, scale, cx);
                }
            },
        ));
    }

    let mut scales = div().flex().gap(px(8.0));
    for (val, label) in [
        (0.90_f32, "90%"),
        (1.00, "100%"),
        (1.10, "110%"),
        (1.20, "120%"),
    ] {
        let model_s = model.clone();
        let active = (scale - val).abs() < 0.03;
        scales = scales.child(chip(theme, label, active).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                let (demo, accent, reduced, high_contrast, scale) = model_s.update(cx, |m, cx| {
                    m.state.set_scale(val);
                    cx.notify();
                    (
                        m.state.demo,
                        m.state.theme.accent_kind,
                        m.state.theme.reduced_effects,
                        m.state.theme.high_contrast,
                        m.state.theme.scale,
                    )
                });
                ShellModel::show_osd(
                    &model_s,
                    OsdFeedback::show("UI Scale", label, "settings", None),
                    cx,
                );
                if !demo {
                    persist_appearance(model_s.clone(), accent, reduced, high_contrast, scale, cx);
                }
            },
        ));
    }

    // Top-bar modules: on/off chips. Order and sections are set in
    // `[preferences.bar]` of config.toml.
    let mut bar_modules = div().flex().flex_wrap().gap(px(8.0));
    for module in hyprlume_services::config::BarModule::ALL {
        let model_b = model.clone();
        bar_modules = bar_modules.child(
            chip(theme, module.label(), state.bar.shows(module))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    toggle_bar_module(&model_b, module, cx)
                }),
        );
    }

    // Control Center tiles (#18): toggle chips plus reorder arrows; the
    // visible order is the order rows render here.
    let mut cc_rows = div().flex().flex_col().gap(px(6.0));
    for tile in hyprlume_services::config::CcTile::ALL {
        let visible = state.cc_tile_visible(tile);
        let model_t = model.clone();
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .child(chip(theme, tile.label(), visible).on_mouse_down(
                        MouseButton::Left,
                        move |_, _, cx| {
                            mutate_cc_tiles(
                                &model_t,
                                |s| {
                                    let on = !s.cc_tile_visible(tile);
                                    s.set_cc_tile(tile, on);
                                },
                                cx,
                            );
                        },
                    )),
            );
        if visible {
            let model_l = model.clone();
            let model_r = model.clone();
            row = row
                .child(
                    icon_button(theme, "‹").on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        mutate_cc_tiles(&model_l, |s| s.move_cc_tile(tile, -1), cx);
                    }),
                )
                .child(icon_button(theme, "›").on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        mutate_cc_tiles(&model_r, |s| s.move_cc_tile(tile, 1), cx);
                    },
                ));
        }
        cc_rows = cc_rows.child(row);
    }

    let model_fx = model.clone();
    let model_hc = model.clone();
    let model_wall = model.clone();
    let model_theme = model.clone();
    let model_text = model.clone();
    let model_input = model.clone();
    let (natural_scroll, tap_to_click, disable_while_typing, pointer_speed, layouts) = {
        let i = &model.read(cx).state.input;
        (
            i.touchpad_natural_scroll,
            i.tap_to_click,
            i.disable_while_typing,
            i.pointer_speed,
            i.layouts.clone(),
        )
    };
    let mut touchpad_row = div().flex().flex_wrap().gap(px(8.0));
    {
        let m = model_input.clone();
        touchpad_row = touchpad_row.child(
            chip(
                theme,
                if natural_scroll {
                    "Natural scroll · On"
                } else {
                    "Natural scroll · Off"
                },
                natural_scroll,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                update_input(
                    &m,
                    cx,
                    if natural_scroll {
                        "Natural scroll off"
                    } else {
                        "Natural scroll on"
                    },
                    |i| i.touchpad_natural_scroll = !i.touchpad_natural_scroll,
                )
            }),
        );
    }
    {
        let m = model_input.clone();
        touchpad_row = touchpad_row.child(
            chip(
                theme,
                if tap_to_click {
                    "Tap to click · On"
                } else {
                    "Tap to click · Off"
                },
                tap_to_click,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                update_input(
                    &m,
                    cx,
                    if tap_to_click {
                        "Tap to click off"
                    } else {
                        "Tap to click on"
                    },
                    |i| i.tap_to_click = !i.tap_to_click,
                )
            }),
        );
    }
    {
        let m = model_input.clone();
        touchpad_row = touchpad_row.child(
            chip(
                theme,
                if disable_while_typing {
                    "Disable while typing · On"
                } else {
                    "Disable while typing · Off"
                },
                disable_while_typing,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                update_input(
                    &m,
                    cx,
                    if disable_while_typing {
                        "Disable while typing off"
                    } else {
                        "Disable while typing on"
                    },
                    |i| i.disable_while_typing = !i.disable_while_typing,
                )
            }),
        );
    }
    let mut speed_row = div().flex().gap(px(8.0));
    for (value, label) in [(-0.5_f32, "Slow"), (0.0, "Default"), (0.5, "Fast")] {
        let m = model_input.clone();
        speed_row = speed_row.child(
            chip(theme, label, (pointer_speed - value).abs() < 0.01).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    update_input(&m, cx, "Pointer speed saved", |i| i.pointer_speed = value)
                },
            ),
        );
    }

    let (clip_enabled, clip_retention) = {
        let s = &model.read(cx).state;
        (s.clipboard_enabled, s.clipboard_retention)
    };
    let mut clip_row = div().flex().flex_wrap().gap(px(8.0));
    {
        let m = model.clone();
        clip_row = clip_row.child(
            chip(
                theme,
                if clip_enabled {
                    "History · On"
                } else {
                    "History · Off"
                },
                clip_enabled,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let (demo, enabled, retention) = m.update(cx, |m, cx| {
                    m.state.clipboard_enabled = !m.state.clipboard_enabled;
                    cx.notify();
                    (
                        m.state.demo,
                        m.state.clipboard_enabled,
                        m.state.clipboard_retention,
                    )
                });
                ShellModel::show_osd(
                    &m,
                    OsdFeedback::show(
                        "Clipboard history",
                        if enabled { "On" } else { "Off" },
                        "settings",
                        None,
                    ),
                    cx,
                );
                if !demo {
                    spawn_backend(
                        m.clone(),
                        cx,
                        move || crate::backends::persist_clipboard_history(enabled, retention),
                        |_model, result| match result {
                            Ok(()) => None,
                            Err(error) => Some(OsdFeedback::show(
                                "Clipboard failed",
                                error,
                                "settings",
                                None,
                            )),
                        },
                    );
                }
            }),
        );
    }
    for retention in ClipboardRetention::ALL {
        let m = model.clone();
        clip_row = clip_row.child(
            chip(theme, retention.label(), clip_retention == retention).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    let (demo, enabled, retention, entries) = m.update(cx, |m, cx| {
                        m.state.clipboard_retention = retention;
                        let changed = m.state.prune_clipboard(crate::launch_history::now_secs());
                        if changed {
                            m.state.launcher.clipboard = m.state.overlays.tools.clipboard.clone();
                        }
                        cx.notify();
                        (
                            m.state.demo,
                            m.state.clipboard_enabled,
                            m.state.clipboard_retention,
                            m.state.overlays.tools.clipboard.clone(),
                        )
                    });
                    if !demo {
                        spawn_backend(
                            m.clone(),
                            cx,
                            move || {
                                crate::backends::persist_clipboard_history(enabled, retention)?;
                                crate::clipboard_store::save(&entries)
                            },
                            |_model, result| match result {
                                Ok(()) => None,
                                Err(error) => Some(OsdFeedback::show(
                                    "Clipboard failed",
                                    error,
                                    "settings",
                                    None,
                                )),
                            },
                        );
                    }
                },
            ),
        );
    }

    glass_surface(theme)
        .w(px(SHEET_WIDTH))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(sheet_header(
            model,
            cx,
            "Settings",
            "CALDERA PRISM".into(),
            true,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("ACCENT"),
                )
                .child(accents),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("WALLPAPER"),
                )
                .child(chip(theme, "Choose wallpaper…", false).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        model_wall.update(cx, |m, cx| {
                            m.state.open_sheet(ActiveSheet::Wallpaper);
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_wall, cx);
                    },
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("APP THEME"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            chip(
                                theme,
                                if state.export_app_theme {
                                    "Export palette to apps · On"
                                } else {
                                    "Export palette to apps · Off"
                                },
                                state.export_app_theme,
                            )
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                toggle_app_theme_export(&model_theme, cx)
                            }),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(
                                    "Writes Hyprlume-owned GTK, foot and kitty files; your own configs are never overwritten.",
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("TOP BAR"),
                )
                .child(bar_modules),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("CONTROL CENTER"),
                )
                .child(cc_rows),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("MOTION & CONTRAST"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            chip(
                                theme,
                                if reduced {
                                    "Animations · Reduced"
                                } else {
                                    "Animations · Full"
                                },
                                !reduced,
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                move |_, _, cx| {
                                    let (demo, accent, reduced, high_contrast, scale) = model_fx
                                        .update(cx, |m, cx| {
                                            m.state.toggle_reduced_effects();
                                            cx.notify();
                                            (
                                                m.state.demo,
                                                m.state.theme.accent_kind,
                                                m.state.theme.reduced_effects,
                                                m.state.theme.high_contrast,
                                                m.state.theme.scale,
                                            )
                                        });
                                    if !demo {
                                        persist_appearance(
                                            model_fx.clone(),
                                            accent,
                                            reduced,
                                            high_contrast,
                                            scale,
                                            cx,
                                        );
                                    }
                                },
                            ),
                        )
                        .child(
                            chip(
                                theme,
                                if hc {
                                    "High Contrast · On"
                                } else {
                                    "High Contrast · Off"
                                },
                                hc,
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                move |_, _, cx| {
                                    let (demo, accent, reduced, high_contrast, scale) = model_hc
                                        .update(cx, |m, cx| {
                                            m.state.toggle_high_contrast();
                                            cx.notify();
                                            (
                                                m.state.demo,
                                                m.state.theme.accent_kind,
                                                m.state.theme.reduced_effects,
                                                m.state.theme.high_contrast,
                                                m.state.theme.scale,
                                            )
                                        });
                                    if !demo {
                                        persist_appearance(
                                            model_hc.clone(),
                                            accent,
                                            reduced,
                                            high_contrast,
                                            scale,
                                            cx,
                                        );
                                    }
                                },
                            ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("INTERFACE SCALE"),
                )
                .child(scales),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("ACCESSIBILITY"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            chip(
                                theme,
                                if scale >= 1.18 {
                                    "Larger text · On (120%)"
                                } else {
                                    "Larger text · Off"
                                },
                                scale >= 1.18,
                            )
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                let model_t = model_text.clone();
                                let (demo, accent, reduced, high_contrast, scale) =
                                    model_t.update(cx, |m, cx| {
                                        let next = if m.state.theme.scale >= 1.18 {
                                            1.0
                                        } else {
                                            1.20
                                        };
                                        m.state.set_scale(next);
                                        cx.notify();
                                        (
                                            m.state.demo,
                                            m.state.theme.accent_kind,
                                            m.state.theme.reduced_effects,
                                            m.state.theme.high_contrast,
                                            m.state.theme.scale,
                                        )
                                    });
                                ShellModel::show_osd(
                                    &model_t,
                                    OsdFeedback::show(
                                        "Text size",
                                        if scale >= 1.18 {
                                            "Larger text on (120%)"
                                        } else {
                                            "Text size 100%"
                                        },
                                        "settings",
                                        None,
                                    ),
                                    cx,
                                );
                                if !demo {
                                    persist_appearance(
                                        model_t.clone(),
                                        accent,
                                        reduced,
                                        high_contrast,
                                        scale,
                                        cx,
                                    );
                                }
                            }),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(
                                    "Grayscale and colour-blind filters need compositor support; hyprlume-comp does not expose them yet. High contrast is under Motion & Contrast.",
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("TOUCHPAD & GESTURES"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(touchpad_row)
                        .child(speed_row)
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_dim))
                                .child(format!("Keyboard layouts: {layouts}")),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(
                                    "Stored in Hyprlume settings; your compositor's input section still applies. Finger gestures and hot corners live in its gestures config — Hyprlume never edits it.",
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("SETTINGS BACKUP"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child({
                                    let model_exp = model.clone();
                                    chip(theme, "Export settings…", false).on_mouse_down(
                                        MouseButton::Left,
                                        move |_, _, cx| {
                                            if model_exp.read(cx).state.demo {
                                                ShellModel::show_osd(
                                                    &model_exp,
                                                    OsdFeedback::show(
                                                        "Settings backup",
                                                        "Unavailable in demo",
                                                        "settings",
                                                        None,
                                                    ),
                                                    cx,
                                                );
                                                return;
                                            }
                                            spawn_backend(
                                                model_exp.clone(),
                                                cx,
                                                crate::backends::export_settings,
                                                |_model, result| match result {
                                                    Ok(path) => Some(OsdFeedback::show(
                                                        "Settings backup",
                                                        format!("Saved {}", path.display()),
                                                        "settings",
                                                        None,
                                                    )),
                                                    Err(error) => Some(OsdFeedback::show(
                                                        "Export failed",
                                                        error,
                                                        "settings",
                                                        None,
                                                    )),
                                                },
                                            );
                                        },
                                    )
                                })
                                .child({
                                    let model_imp = model.clone();
                                    chip(theme, "Import settings…", false).on_mouse_down(
                                        MouseButton::Left,
                                        move |_, _, cx| {
                                            if model_imp.read(cx).state.demo {
                                                ShellModel::show_osd(
                                                    &model_imp,
                                                    OsdFeedback::show(
                                                        "Settings backup",
                                                        "Unavailable in demo",
                                                        "settings",
                                                        None,
                                                    ),
                                                    cx,
                                                );
                                                return;
                                            }
                                            spawn_backend(
                                                model_imp.clone(),
                                                cx,
                                                crate::backends::import_settings,
                                                |_model, result| match result {
                                                    Ok(backup) => Some(OsdFeedback::show(
                                                        "Settings imported",
                                                        format!(
                                                            "Previous settings backed up at {}",
                                                            backup.display()
                                                        ),
                                                        "settings",
                                                        None,
                                                    )),
                                                    Err(error) => Some(OsdFeedback::show(
                                                        "Import failed",
                                                        error,
                                                        "settings",
                                                        None,
                                                    )),
                                                },
                                            );
                                        },
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(
                                    "~/Downloads/hyprlume-settings.tar.gz · import backs up current settings first and rejects unsafe archives.",
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child("CLIPBOARD"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(clip_row)
                        .child(
                            div()
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(
                                    "Opt-in history for copied text and images. Turning it off stops collection; existing entries stay until they age out.",
                                ),
                        ),
                ),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// Top-Center Morphing Liquid Glass Dashboard Drawer
// ─────────────────────────────────────────────────────────────────────────────

/// Split a telemetry clock label such as `Mon 07 Dec · 14:05` into its time
/// and date halves, tolerating a bare time string.
fn split_clock_label(label: &str) -> (String, String) {
    match label.split_once('·') {
        Some((date, time)) => (time.trim().to_string(), date.trim().to_string()),
        None => (label.trim().to_string(), String::new()),
    }
}

/// `m:ss` for an MPRIS microsecond offset.
fn format_track_time(micros: u64) -> String {
    let seconds = micros / 1_000_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Position caption for the Now Playing card, when MPRIS reported one.
fn track_position_note(position_us: Option<u64>, duration_us: Option<u64>) -> Option<String> {
    match (position_us, duration_us) {
        (Some(position), Some(duration)) => Some(format!(
            "{} / {}",
            format_track_time(position),
            format_track_time(duration)
        )),
        (Some(position), None) => Some(format_track_time(position)),
        _ => None,
    }
}

/// Frosted concentric inner panel: translucent glass well + hairline rim.
fn frosted_panel(theme: &CalderaTheme) -> gpui::Div {
    div()
        .rounded(px(theme.metrics.radius_card))
        .bg(color(theme.glass_deep))
        .border_1()
        .border_color(color(theme.rim))
        .overflow_hidden()
}

/// One look for every "nothing here" row: glyph + plain sentence on a card.
fn empty_state(theme: &CalderaTheme, glyph: &'static str, text: &'static str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(theme.metrics.radius_tile))
        .bg(color(theme.card))
        .text_size(px(theme.typography.caption))
        .text_color(color(theme.ink_faint))
        .child(icon(theme, glyph, 14.0))
        .child(text)
}

/// Monospace micro caption used for every eyebrow label in the drawer.
fn micro_label(theme: &CalderaTheme, text: impl Into<String>) -> gpui::Div {
    div()
        .font_family(theme.typography.mono)
        .text_size(px(theme.typography.micro))
        .text_color(color(theme.ink_faint))
        .child(text.into())
}

/// Segmented tab bar + close affordance shared by every Dashboard segment.
fn dashboard_header(
    model: &Entity<ShellModel>,
    tab: DashboardTab,
    cx: &Context<SheetHostView>,
) -> gpui::Div {
    let theme = model.read(cx).state.theme.clone();
    let labels: Vec<&'static str> = DashboardTab::ALL.iter().map(|tab| tab.label()).collect();
    let model_tabs = model.clone();
    let model_close = model.clone();

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(segmented_glass_tabs(
            &theme,
            &labels,
            tab.index(),
            move |index, cx| {
                let target = DashboardTab::from_index(index);
                model_tabs.update(cx, |m, cx| {
                    m.state.open_sheet(ActiveSheet::Dashboard(target));
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model_tabs, cx);
            },
        ))
        .child(
            icon_button(&theme, "×").on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_close.update(cx, |m, cx| {
                    m.state.close_all_sheets();
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model_close, cx);
            }),
        )
}

/// Hero clock tile: tabular time, date, active workspace and compositor vitals.
fn dashboard_clock_tile(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let (time, date) = split_clock_label(&state.clock_label);
    let workspace = state.active_workspace_label();
    let wifi_connected = state.quick_settings.wifi_connected;
    let battery = state.overlays.power.battery_percent;
    let charging = state.overlays.power.charging;

    frosted_panel(&theme)
        .flex_1()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(theme.typography.headline * 2.0))
                .font_weight(gpui::FontWeight::BOLD)
                .line_height(px(theme.typography.headline * 2.2))
                .text_color(color(theme.ink))
                .child(time),
        )
        .child(
            div()
                .text_size(px(theme.typography.label))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color(theme.ink_dim))
                .child(date),
        )
        .child(
            div()
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_faint))
                .child(workspace),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(chip(
                    &theme,
                    if wifi_connected {
                        "Wi-Fi connected"
                    } else {
                        "Wi-Fi off"
                    },
                    wifi_connected,
                ))
                .child(chip(
                    &theme,
                    format!(
                        "Battery {battery}%{}",
                        if charging { " · charging" } else { "" }
                    ),
                    charging,
                )),
        )
}

/// Mini monthly calendar with today glowing in a frosted copper circle.
fn dashboard_calendar_card(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let theme = model.read(cx).state.theme.clone();
    let calendar = model
        .read(cx)
        .state
        .calendar
        .clone()
        .or_else(|| crate::live::build_month_calendar(2026, 12, Some(7)));

    let card = frosted_panel(&theme)
        .w(px(320.0))
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(6.0));

    let Some(calendar) = calendar else {
        return card.child(micro_label(&theme, "Calendar unavailable"));
    };

    let mut weekdays = div().flex().w_full();
    for label in ["S", "M", "T", "W", "T", "F", "S"] {
        weekdays = weekdays.child(
            div()
                .flex_1()
                .flex()
                .justify_center()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.micro))
                .text_color(color(theme.ink_faint))
                .child(label),
        );
    }

    let mut weeks = div().flex().flex_col().gap(px(1.0)).w_full();
    for week in calendar.cells.chunks(7) {
        let mut row = div().flex().w_full();
        for cell in week {
            let day = *cell;
            let is_today = day.is_some() && day == calendar.today;
            let mut cell_div = div()
                .flex_1()
                .h(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.caption))
                .text_color(color(if is_today {
                    theme.accent
                } else if day.is_some() {
                    theme.ink_dim
                } else {
                    theme.ink_faint
                }));
            let label = day.map(|d| d.to_string()).unwrap_or_default();
            if is_today {
                // A true circle, centered in the flexible cell.
                cell_div = cell_div.child(
                    div()
                        .size(px(24.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(color(theme.accent))
                        .text_color(color(theme.on_accent))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(label),
                );
            } else {
                cell_div = cell_div.child(label);
            }
            row = row.child(cell_div);
        }
        weeks = weeks.child(row);
    }

    let mut card = card
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family(theme.typography.editorial)
                        .text_size(px(theme.typography.title))
                        .text_color(color(theme.ink))
                        .child(format!("{} {}", calendar.month_name, calendar.year)),
                )
                .child(micro_label(
                    &theme,
                    calendar
                        .today
                        .map(|day| format!("TODAY {day}"))
                        .unwrap_or_else(|| format!("{:02}", calendar.month)),
                )),
        )
        .child(weekdays)
        .child(weeks);

    // Events under the grid: today's list when the month knows its today,
    // otherwise the next few upcoming. Only shown when sources are
    // configured (or demo data is seeded), so unconfigured shells stay clean.
    let state = &model.read(cx).state;
    let show_events =
        state.demo || !state.calendar_sources.is_empty() || !state.calendar_events.is_empty();
    if show_events {
        let (label, day_events): (&str, Vec<&crate::calendar::CalendarEvent>) = match calendar.today
        {
            Some(day) => (
                "TODAY",
                crate::calendar::events_on(
                    &state.calendar_events,
                    (calendar.year, calendar.month, day),
                ),
            ),
            None => (
                "UPCOMING",
                crate::calendar::upcoming(
                    &state.calendar_events,
                    (calendar.year, calendar.month, 1),
                    3,
                ),
            ),
        };
        let mut list = div().flex().flex_col().gap(px(4.0));
        if day_events.is_empty() {
            list = list.child(
                div()
                    .text_size(px(theme.typography.caption))
                    .text_color(color(theme.ink_faint))
                    .child("No events"),
            );
        } else {
            for event in day_events.into_iter().take(4) {
                let mut title = event.title.clone();
                if let Some(location) = &event.location {
                    title.push_str(" \u{00b7} ");
                    title.push_str(location);
                }
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(52.0))
                                .flex_none()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(color(theme.accent))
                                .child(event.when_label().to_owned()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_size(px(theme.typography.caption))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(color(theme.ink_dim))
                                .child(title),
                        ),
                );
            }
        }
        card = card
            .child(div().py(px(2.0)).child(section_divider(&theme)))
            .child(micro_label(&theme, format!("EVENTS \u{00b7} {label}")))
            .child(list);
    }

    card
}

/// Now Playing card: MPRIS identity, title/artist, transport controls and
/// progress. `expanded` adds the media-chip metadata row used by the Media tab.
fn now_playing_card(
    model: &Entity<ShellModel>,
    cx: &Context<SheetHostView>,
    expanded: bool,
) -> gpui::Div {
    let theme = model.read(cx).state.theme.clone();
    let player = model.read(cx).state.audio.active_player.clone();

    let Some(player) = player else {
        return frosted_panel(&theme)
            .p(px(14.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .w(px(36.0))
                    .h(px(36.0))
                    .rounded_full()
                    .bg(color(theme.control))
                    .border_1()
                    .border_color(color(theme.rim))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(theme.typography.label))
                    .text_color(color(theme.ink_faint))
                    .child("♪"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(theme.typography.body))
                            .text_color(color(theme.ink_dim))
                            .child("Nothing playing"),
                    )
                    .child(micro_label(&theme, "Play something to control it here")),
            );
    };

    let playing = player.playing;
    let progress = player.progress_fraction();
    let position_note = track_position_note(player.position_us, player.duration_us);
    let model_prev = model.clone();
    let model_play = model.clone();
    let model_next = model.clone();

    let mut card = frosted_panel(&theme)
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(micro_label(
                            &theme,
                            format!("NOW PLAYING · {}", player.identity.to_uppercase()),
                        ))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(theme.typography.body))
                                .text_color(color(theme.ink))
                                .child(player.title.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.ink_dim))
                                .child(player.artist.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon_button(&theme, "⏮").on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                if !model_prev.read(cx).state.demo {
                                    dispatch_mpris_action("Previous");
                                }
                                ShellModel::show_osd(
                                    &model_prev,
                                    OsdFeedback::show("Media", "Previous track", "media", None),
                                    cx,
                                );
                            },
                        ))
                        .child(
                            caldera_button(&theme, if playing { "Pause" } else { "Play" }, true)
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    let (demo, playing) = model_play.update(cx, |m, cx| {
                                        let playing =
                                            m.state.audio.toggle_playback().unwrap_or(playing);
                                        cx.notify();
                                        (m.state.demo, playing)
                                    });
                                    if !demo {
                                        dispatch_mpris_action("PlayPause");
                                    }
                                    ShellModel::show_osd(
                                        &model_play,
                                        OsdFeedback::show(
                                            "Media",
                                            if playing { "Playing" } else { "Paused" },
                                            "media",
                                            None,
                                        ),
                                        cx,
                                    );
                                }),
                        )
                        .child(icon_button(&theme, "⏭").on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                if !model_next.read(cx).state.demo {
                                    dispatch_mpris_action("Next");
                                }
                                ShellModel::show_osd(
                                    &model_next,
                                    OsdFeedback::show("Media", "Next track", "media", None),
                                    cx,
                                );
                            },
                        )),
                ),
        );

    if expanded {
        card = card.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(chip(&theme, player.identity.clone(), true))
                .child(chip(
                    &theme,
                    if playing { "Playing" } else { "Paused" },
                    playing,
                ))
                .child(chip(&theme, player.artist.clone(), false)),
        );
    }

    card = card.child(progress_bar(&theme, progress.unwrap_or(0.0)));
    if let Some(note) = position_note {
        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(micro_label(&theme, "POSITION"))
                .child(micro_label(&theme, note)),
        );
    }

    card
}

/// Four jewel toggles wired to the real radio, focus and power backends.
fn dashboard_toggles(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let wifi_on = state.overlays.connections.wifi_enabled;
    let bt_on = state.overlays.connections.bluetooth_enabled;
    let focus_on = state.dnd;
    let power_on = matches!(state.active_sheet, Some(ActiveSheet::Power))
        || state.overlays.power.pending_confirm.is_some();

    let tile = |glyph: &'static str, title: &'static str, detail: &str, on: bool| {
        crate::control_center::small_tile(&theme, glyph, title, detail.to_owned(), on).flex_1()
    };
    let model_wifi = model.clone();
    let model_bt = model.clone();
    let model_focus = model.clone();
    let model_power = model.clone();

    div()
        .flex()
        .gap(px(10.0))
        .child(
            tile(
                if wifi_on {
                    icons::WIFI
                } else {
                    icons::WIFI_OFF
                },
                "Wi-Fi",
                if wifi_on { "On" } else { "Off" },
                wifi_on,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                crate::controls::toggle_wifi(&model_wifi, cx)
            }),
        )
        .child(
            tile(
                icons::BLUETOOTH,
                "Bluetooth",
                if bt_on { "On" } else { "Off" },
                bt_on,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                crate::controls::toggle_bluetooth(&model_bt, cx)
            }),
        )
        .child(
            tile(
                icons::MOON,
                "Focus",
                if focus_on { "On" } else { "Off" },
                focus_on,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                crate::controls::toggle_focus(&model_focus, cx)
            }),
        )
        .child(
            tile(icons::POWER, "Power", "Lock, sleep…", power_on).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    model_power.update(cx, |m, cx| {
                        m.state.open_sheet(ActiveSheet::Power);
                        cx.notify();
                    });
                    ShellModel::sync_sheet_window(&model_power, cx);
                },
            ),
        )
}

/// Debounce window for scratchpad saves: a save only lands when no newer
/// keystroke has bumped the generation in the meantime. 600 ms feels
/// instant but collapses a typing burst into one file write.
const NOTES_SAVE_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(600);

/// Schedule a debounced notes save on the background executor. Called after
/// every edit keystroke; superseded timers no-op via the generation check,
/// so the file is written once, shortly after typing pauses.
pub(crate) fn schedule_notes_save(model: &Entity<ShellModel>, cx: &mut gpui::App) {
    let (generation, text, path, demo) = {
        let state = &model.read(cx).state;
        (
            state.notes.generation,
            state.notes.text.clone(),
            crate::notes::notes_path(),
            state.demo,
        )
    };
    if demo {
        return;
    }
    let model_task = model.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(NOTES_SAVE_DEBOUNCE).await;
        let still_current = cx.update(|cx| {
            model_task.update(cx, |m, _| {
                m.state.notes.generation == generation && !m.state.demo
            })
        });
        if !still_current {
            return;
        }
        let result = cx
            .background_executor()
            .spawn(async move { crate::notes::save_notes(&path, &text) })
            .await;
        if let Err(error) = result {
            cx.update(|cx| {
                ShellModel::show_osd(
                    &model_task,
                    OsdFeedback::show("Notes failed", error, "notes", None),
                    cx,
                );
            });
        }
    })
    .detach();
}

/// Quick-notes scratchpad card: persisted plain text, click Edit to type
/// (the sheet key handler routes keys here while editing; Esc finishes).
fn notes_card(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let editing = state.notes.editing;
    let model_edit = model.clone();
    let model_card = model.clone();

    let (lines, more) = crate::notes::preview_lines(&state.notes.text);
    let mut body = div().flex().flex_col().gap(px(1.0));
    if state.notes.is_empty() {
        body = body.child(
            div()
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_faint))
                .child(if editing {
                    "Type your note\u{2026} Esc to finish."
                } else {
                    "Nothing here yet. Click Edit and start typing."
                }),
        );
    } else {
        for line in lines {
            body = body.child(
                div()
                    .text_size(px(theme.typography.caption))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(color(theme.ink_dim))
                    .child(if line.is_empty() {
                        "\u{00a0}".to_owned()
                    } else {
                        line
                    }),
            );
        }
        if more {
            body = body.child(
                div()
                    .text_size(px(theme.typography.caption))
                    .text_color(color(theme.ink_faint))
                    .child("\u{2026}"),
            );
        }
    }

    let mut panel = frosted_panel(&theme)
        .p(px(14.0))
        .border_color(color(theme.divider));
    if editing {
        panel = panel.border_color(color(theme.accent));
    }
    panel
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w_full()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if !model_card.read(cx).state.notes.editing {
                model_card.update(cx, |m, cx| {
                    m.state.notes.set_editing(true);
                    cx.notify();
                });
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().text_color(color(theme.accent)).child(icon(
                    &theme,
                    icons::STICKY_NOTE,
                    16.0,
                )))
                .child(micro_label(&theme, "QUICK NOTES"))
                .child(div().flex_1())
                .child(
                    chip(&theme, if editing { "Done" } else { "Edit" }, editing).on_mouse_down(
                        MouseButton::Left,
                        move |event, _, cx| {
                            cx.stop_propagation();
                            let _ = event;
                            let now_editing = model_edit.update(cx, |m, cx| {
                                let next = !m.state.notes.editing;
                                m.state.notes.set_editing(next);
                                cx.notify();
                                next
                            });
                            if !now_editing && !model_edit.read(cx).state.demo {
                                schedule_notes_save(&model_edit, cx);
                            }
                        },
                    ),
                ),
        )
        .child(body)
}

/// Volume and brightness pill sliders.
fn dashboard_sliders(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    div()
        .flex()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .child(crate::controls::volume_pill(model, "dash-volume", cx)),
        )
        .child(div().flex_1().child(crate::controls::brightness_pill(
            model,
            "dash-brightness",
            cx,
        )))
}

/// Dashboard segment: clock + calendar bento, Now Playing, jewel toggles, sliders.
fn render_dashboard_tab(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .w_full()
                .child(
                    // Clock on top, Now Playing filling the space beside the calendar.
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .gap(px(12.0))
                        .child(dashboard_clock_tile(model, cx))
                        .child(now_playing_card(model, cx, false)),
                )
                .child(dashboard_calendar_card(model, cx)),
        )
        .child(notes_card(model, cx))
        .child(dashboard_toggles(model, cx))
        .child(dashboard_sliders(model, cx))
}

/// Master volume well with mute, used by the Media segment.
fn master_volume_panel(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let volume = state
        .audio
        .default_output()
        .map(|device| if device.muted { 0.0 } else { device.volume })
        .unwrap_or(0.0);
    let percent = (volume * 100.0).round() as u8;
    let muted = state
        .audio
        .default_output()
        .map(|device| device.muted)
        .unwrap_or(false);

    let model_dn = model.clone();
    let model_up = model.clone();
    let model_mute = model.clone();

    frosted_panel(&theme)
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(micro_label(&theme, "MASTER VOLUME"))
                        .child(chip(&theme, if muted { "Muted" } else { "Live" }, muted)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon_button(&theme, "−").on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                crate::gpui_app::adjust_volume(&model_dn, -0.10, cx);
                            },
                        ))
                        .child(
                            div()
                                .w(px(38.0))
                                .flex()
                                .justify_center()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.accent))
                                .child(format!("{percent}%")),
                        )
                        .child(icon_button(&theme, "+").on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                crate::gpui_app::adjust_volume(&model_up, 0.10, cx);
                            },
                        ))
                        .child(
                            caldera_button(&theme, if muted { "Unmute" } else { "Mute" }, false)
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    let (demo, muted) = model_mute.update(cx, |m, cx| {
                                        let muted = m.state.audio.toggle_output_mute();
                                        cx.notify();
                                        (m.state.demo, muted)
                                    });
                                    let Some(muted) = muted else {
                                        ShellModel::show_osd(
                                            &model_mute,
                                            OsdFeedback::show(
                                                "Sound",
                                                "No output device",
                                                "audio",
                                                None,
                                            ),
                                            cx,
                                        );
                                        return;
                                    };
                                    if !demo {
                                        apply_pipewire_mute(muted);
                                    }
                                    ShellModel::show_osd(
                                        &model_mute,
                                        OsdFeedback::show(
                                            "Sound",
                                            if muted { "Muted" } else { "Unmuted" },
                                            "audio",
                                            if muted { Some(0) } else { None },
                                        ),
                                        cx,
                                    );
                                }),
                        ),
                ),
        )
        .child(luminous_slider(&theme, volume, false))
}

/// PipeWire output sink list (`wpctl set-default`), shared with Sound & Media.
fn sink_selector(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let outputs = state.audio.outputs.clone();

    let mut list = div().flex().flex_col().gap(px(6.0)).w_full();
    for device in outputs {
        let device_id = device.id;
        let device_name = device.name.clone();
        let model_device = model.clone();
        list = list.child(
            caldera_card(&theme, device.is_default)
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let demo = model_device.read(cx).state.demo;
                    if demo {
                        model_device.update(cx, |m, cx| {
                            m.state.audio.set_default_output(device_id);
                            cx.notify();
                        });
                        ShellModel::show_osd(
                            &model_device,
                            OsdFeedback::show("Output", device_name.clone(), "audio", None),
                            cx,
                        );
                        return;
                    }
                    let name = device_name.clone();
                    spawn_backend(
                        model_device.clone(),
                        cx,
                        move || {
                            let result = crate::backends::set_default_sink(device_id);
                            let sinks = crate::backends::read_wpctl_sinks();
                            let player = crate::backends::read_player();
                            (result, sinks, player)
                        },
                        move |m, (result, sinks, player)| {
                            if let Err(error) = result {
                                return Some(OsdFeedback::show(
                                    "Audio failed",
                                    error,
                                    "audio",
                                    None,
                                ));
                            }
                            if sinks.is_empty() {
                                m.state.audio.set_default_output(device_id);
                            } else {
                                m.state.audio.available = true;
                                m.state.audio.outputs = sinks;
                            }
                            m.state.audio.active_player = player;
                            Some(OsdFeedback::show("Output", name, "audio", None))
                        },
                    );
                })
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .child(device.name),
                )
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(if device.is_default {
                            theme.accent
                        } else {
                            theme.ink_faint
                        }))
                        .child(if device.is_default {
                            "ACTIVE"
                        } else {
                            "SELECT"
                        }),
                ),
        );
    }
    list
}

/// Media segment: master volume + mute, sink selector and expanded MPRIS card.
/// Spectrum bars mirrored around a centre line, drawn from the live capture.
fn spectrum(theme: &CalderaTheme, levels: [f32; crate::visualizer::BARS]) -> gpui::Div {
    const HEIGHT: f32 = 72.0;
    let mut row = div()
        .h(px(HEIGHT))
        .w_full()
        .px(px(6.0))
        .flex()
        .items_center()
        .gap(px(4.0));
    for level in levels {
        let h = (level * HEIGHT).max(3.0);
        row = row.child(
            div().flex_1().h(px(h)).rounded_full().bg(color(
                theme
                    .accent
                    .with_alpha((0x60 as f32 + level * 0x9f as f32) as u8),
            )),
        );
    }
    row
}

fn render_media_tab(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let theme = model.read(cx).state.theme.clone();
    let levels = model.read(cx).visualizer.as_ref().map(|v| v.levels());
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(master_volume_panel(model, cx))
        .child(now_playing_card(model, cx, true))
        .when_some(levels, |el, levels| el.child(spectrum(&theme, levels)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(micro_label(&theme, "PIPEWIRE OUTPUT SINKS"))
                .child(sink_selector(model, cx)),
        )
}

/// Compact metric tile with optional luminous progress rail.
fn perf_tile(
    theme: &CalderaTheme,
    label: &'static str,
    value: String,
    detail: String,
    accent: RgbaHex,
    fraction: Option<f32>,
) -> gpui::Div {
    let mut tile = frosted_panel(theme)
        .flex_1()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(micro_label(theme, label))
        .child(
            div()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.title))
                .text_color(color(accent))
                .child(value),
        )
        .child(
            div()
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_dim))
                .child(detail),
        );
    if let Some(fraction) = fraction {
        tile = tile.child(progress_bar(theme, fraction));
    }
    tile
}

/// Session stack card: compositor + toolkit identity.
fn stack_status_card(theme: &CalderaTheme) -> gpui::Div {
    frosted_panel(theme)
        .flex_1()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(micro_label(theme, "STACK STATUS"))
        .child(
            div()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.mint))
                .child("hyprlume-comp · Vulkan"),
        )
        .child(
            div()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.accent))
                .child("GPUI CE 0.3 · Wayland"),
        )
}

/// Performance segment: memory/battery/uptime/load telemetry + profile switcher.
fn render_performance_tab(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let system = state.system.clone();
    let battery = state.overlays.power.battery_percent;
    let charging = state.overlays.power.charging;
    let profile = state.overlays.power.profile;

    let mut profiles = div().flex().gap(px(8.0));
    for candidate in [
        PowerProfileKind::PowerSaver,
        PowerProfileKind::Balanced,
        PowerProfileKind::Performance,
    ] {
        let model_profile = model.clone();
        profiles = profiles.child(
            chip(&theme, candidate.label(), profile == candidate).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    let demo = model_profile.read(cx).state.demo;
                    if demo {
                        model_profile.update(cx, |m, cx| {
                            m.state.overlays.power.profile = candidate;
                            cx.notify();
                        });
                        ShellModel::show_osd(
                            &model_profile,
                            OsdFeedback::show("Power profile", candidate.label(), "power", None),
                            cx,
                        );
                        return;
                    }
                    spawn_backend(
                        model_profile.clone(),
                        cx,
                        move || crate::backends::set_power_profile(candidate),
                        move |m, result| match result {
                            Ok(()) => {
                                m.state.overlays.power.profile = candidate;
                                Some(OsdFeedback::show(
                                    "Power profile",
                                    candidate.label(),
                                    "power",
                                    None,
                                ))
                            }
                            Err(error) => Some(OsdFeedback::show(
                                "Power profile failed",
                                error,
                                "power",
                                None,
                            )),
                        },
                    );
                },
            ),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .w_full()
                .child(perf_tile(
                    &theme,
                    "MEMORY",
                    format!("{}%", system.memory_percent),
                    format!(
                        "{} / {} MiB",
                        system.memory_used_mib, system.memory_total_mib
                    ),
                    theme.accent,
                    Some(system.memory_percent as f32 / 100.0),
                ))
                .child(perf_tile(
                    &theme,
                    "BATTERY",
                    format!("{battery}%"),
                    if charging {
                        "Charging · AC".into()
                    } else {
                        "Discharging".into()
                    },
                    theme.mint,
                    Some(battery as f32 / 100.0),
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .w_full()
                .child(perf_tile(
                    &theme,
                    "UPTIME",
                    system.uptime_label.clone(),
                    "Session uptime".into(),
                    theme.accent,
                    None,
                ))
                .child(perf_tile(
                    &theme,
                    "LOAD 1M",
                    system.load_1m.clone(),
                    "Run queue average".into(),
                    theme.amber,
                    None,
                ))
                .child(stack_status_card(&theme)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(micro_label(&theme, "PERFORMANCE PROFILE"))
                .child(profiles),
        )
}

/// Navigation card that morphs the drawer into another sheet.
fn nav_card(
    model: &Entity<ShellModel>,
    cx: &Context<SheetHostView>,
    glyph: &'static str,
    title: &'static str,
    detail: &'static str,
    target: ActiveSheet,
    accent: RgbaHex,
) -> gpui::Div {
    let theme = model.read(cx).state.theme.clone();
    let model_click = model.clone();

    frosted_panel(&theme)
        .p(px(12.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            model_click.update(cx, |m, cx| {
                m.state.open_sheet(target);
                cx.notify();
            });
            ShellModel::sync_sheet_window(&model_click, cx);
        })
        .child(
            div()
                .w(px(38.0))
                .h(px(38.0))
                .rounded(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(color(accent.with_alpha(0x22)))
                .border_1()
                .border_color(color(accent.with_alpha(0x66)))
                .text_size(px(theme.typography.label))
                .text_color(color(accent))
                .child(glyph),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .text_color(color(theme.ink))
                        .child(title),
                )
                .child(micro_label(&theme, detail)),
        )
        .child(div().text_color(color(theme.ink_faint)).child("›"))
}

/// Appearance panel (accent, optics, contrast, UI scale) persisted like Settings.
fn appearance_panel(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let accent = theme.accent_kind;
    let reduced = theme.reduced_effects;
    let high_contrast = theme.high_contrast;
    let scale = theme.scale;

    let mut accents = div().flex().gap(px(8.0));
    for (kind, label) in [
        (Accent::Dynamic, "Wallpaper"),
        (Accent::Blue, "Blue"),
        (Accent::Cyan, "Cyan"),
        (Accent::Violet, "Violet"),
        (Accent::Mint, "Mint"),
    ] {
        let model_accent = model.clone();
        accents = accents.child(chip(&theme, label, accent == kind).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                let (demo, accent, reduced, high_contrast, scale) =
                    model_accent.update(cx, |m, cx| {
                        m.state.set_accent(kind);
                        cx.notify();
                        (
                            m.state.demo,
                            m.state.theme.accent_kind,
                            m.state.theme.reduced_effects,
                            m.state.theme.high_contrast,
                            m.state.theme.scale,
                        )
                    });
                ShellModel::show_osd(
                    &model_accent,
                    OsdFeedback::show("Accent", label, "settings", None),
                    cx,
                );
                if !demo {
                    persist_appearance(
                        model_accent.clone(),
                        accent,
                        reduced,
                        high_contrast,
                        scale,
                        cx,
                    );
                }
            },
        ));
    }

    let mut scales = div().flex().gap(px(8.0));
    for (value, label) in [
        (0.90_f32, "90%"),
        (1.00, "100%"),
        (1.10, "110%"),
        (1.20, "120%"),
    ] {
        let model_scale = model.clone();
        let active = (scale - value).abs() < 0.03;
        scales = scales.child(chip(&theme, label, active).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                let (demo, accent, reduced, high_contrast, scale) =
                    model_scale.update(cx, |m, cx| {
                        m.state.set_scale(value);
                        cx.notify();
                        (
                            m.state.demo,
                            m.state.theme.accent_kind,
                            m.state.theme.reduced_effects,
                            m.state.theme.high_contrast,
                            m.state.theme.scale,
                        )
                    });
                ShellModel::show_osd(
                    &model_scale,
                    OsdFeedback::show("UI Scale", label, "settings", None),
                    cx,
                );
                if !demo {
                    persist_appearance(
                        model_scale.clone(),
                        accent,
                        reduced,
                        high_contrast,
                        scale,
                        cx,
                    );
                }
            },
        ));
    }

    let model_fx = model.clone();
    let model_hc = model.clone();

    frosted_panel(&theme)
        .w(px(340.0))
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(micro_label(&theme, "ACCENT"))
                .child(accents),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(micro_label(&theme, "MOTION & CONTRAST"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            chip(
                                &theme,
                                if reduced {
                                    "Animations · Reduced"
                                } else {
                                    "Animations · Full"
                                },
                                !reduced,
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                move |_, _, cx| {
                                    let (demo, accent, reduced, high_contrast, scale) = model_fx
                                        .update(cx, |m, cx| {
                                            m.state.toggle_reduced_effects();
                                            cx.notify();
                                            (
                                                m.state.demo,
                                                m.state.theme.accent_kind,
                                                m.state.theme.reduced_effects,
                                                m.state.theme.high_contrast,
                                                m.state.theme.scale,
                                            )
                                        });
                                    if !demo {
                                        persist_appearance(
                                            model_fx.clone(),
                                            accent,
                                            reduced,
                                            high_contrast,
                                            scale,
                                            cx,
                                        );
                                    }
                                },
                            ),
                        )
                        .child(
                            chip(
                                &theme,
                                if high_contrast {
                                    "High Contrast · On"
                                } else {
                                    "High Contrast · Off"
                                },
                                high_contrast,
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                move |_, _, cx| {
                                    let (demo, accent, reduced, high_contrast, scale) = model_hc
                                        .update(cx, |m, cx| {
                                            m.state.toggle_high_contrast();
                                            cx.notify();
                                            (
                                                m.state.demo,
                                                m.state.theme.accent_kind,
                                                m.state.theme.reduced_effects,
                                                m.state.theme.high_contrast,
                                                m.state.theme.scale,
                                            )
                                        });
                                    if !demo {
                                        persist_appearance(
                                            model_hc.clone(),
                                            accent,
                                            reduced,
                                            high_contrast,
                                            scale,
                                            cx,
                                        );
                                    }
                                },
                            ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(micro_label(&theme, "INTERFACE SCALE"))
                .child(scales),
        )
}

/// System segment: unified navigation hub + persisted appearance settings.
fn render_system_tab(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let theme = model.read(cx).state.theme.clone();
    div()
        .flex()
        .items_start()
        .gap(px(12.0))
        .w_full()
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(nav_card(
                    model,
                    cx,
                    "⌁",
                    "Wi-Fi & Bluetooth",
                    "Networks · devices · radios",
                    ActiveSheet::Connections,
                    theme.mint,
                ))
                .child(nav_card(
                    model,
                    cx,
                    "◔",
                    "Notifications",
                    "Unread centre · do not disturb",
                    ActiveSheet::Notifications,
                    theme.amber,
                ))
                .child(nav_card(
                    model,
                    cx,
                    "▤",
                    "Desktop tools",
                    "Screenshot · clipboard · drives",
                    ActiveSheet::Tools,
                    theme.accent,
                )),
        )
        .child(appearance_panel(model, cx))
}

/// Rounded whole degrees for a temperature readout.
fn whole_degrees(celsius: f64) -> i32 {
    celsius.round() as i32
}

/// Weather segment: current conditions card over a 7-day strip (Open-Meteo).
fn render_weather_tab(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let snapshot = state.weather.clone();

    let Some(snapshot) = snapshot else {
        let detail = if state.weather_config.is_configured() {
            "Weather unavailable. Check your connection; it retries every 30 minutes."
        } else {
            "Set a city or latitude/longitude under [preferences.weather] in config.toml."
        };
        return div().flex().flex_col().gap(px(12.0)).w_full().child(
            frosted_panel(&theme)
                .p(px(14.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(icon(&theme, icons::CLOUD, 22.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.title))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(color(theme.ink))
                                .child("No weather yet"),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.ink_dim))
                                .child(detail),
                        ),
                ),
        );
    };

    let mut week = div().flex().gap(px(8.0)).w_full();
    for day in &snapshot.daily {
        week = week.child(
            frosted_panel(&theme)
                .flex_1()
                .p(px(10.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child(format!(
                            "{} {}",
                            crate::weather::weekday_label(&day.date),
                            crate::weather::day_of_month(&day.date)
                        )),
                )
                .child(div().text_color(color(theme.accent)).child(icon(
                    &theme,
                    crate::weather::condition_icon(day.weather_code, true),
                    18.0,
                )))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.caption))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(color(theme.ink))
                        .child(format!(
                            "{}\u{00b0} / {}\u{00b0}",
                            whole_degrees(day.temp_max_c),
                            whole_degrees(day.temp_min_c)
                        )),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink_faint))
                        .child(crate::weather::condition_label(day.weather_code, true)),
                ),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(
            frosted_panel(&theme)
                .p(px(16.0))
                .flex()
                .items_center()
                .gap(px(16.0))
                .child(
                    div()
                        .size(px(64.0))
                        .flex_none()
                        .rounded_full()
                        .bg(color(theme.accent_tint))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(color(theme.accent))
                        .child(icon(&theme, snapshot.condition_icon(), 30.0)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.headline * 2.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .line_height(px(theme.typography.headline * 2.2))
                                .text_color(color(theme.ink))
                                .child(format!("{}\u{00b0}C", whole_degrees(snapshot.temp_c))),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.label))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(color(theme.ink_dim))
                                .child(snapshot.condition_label()),
                        )
                        .child(micro_label(&theme, snapshot.location.clone())),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(chip(
                            &theme,
                            format!(
                                "Feels like {}\u{00b0}",
                                whole_degrees(snapshot.feels_like_c)
                            ),
                            false,
                        ))
                        .child(chip(
                            &theme,
                            format!("Humidity {}%", snapshot.humidity_percent),
                            false,
                        ))
                        .child(chip(
                            &theme,
                            format!("Wind {} km/h", whole_degrees(snapshot.wind_kph)),
                            false,
                        )),
                ),
        )
        .child(micro_label(&theme, "7-DAY FORECAST"))
        .child(week)
        .child(micro_label(
            &theme,
            "Open-Meteo \u{00b7} updates every 30 minutes",
        ))
}

/// Top-Center Morphing Liquid Glass Dashboard Drawer.
///
/// One drawer surface, five segments: the hero Dashboard (clock, calendar,
/// media, jewel toggles, luminous sliders), Media, Performance telemetry,
/// the System hub and Weather. Every segment shares the segmented glass
/// header and morphs the existing sheet window in place.
pub fn render_dashboard(
    model: &Entity<ShellModel>,
    tab: DashboardTab,
    cx: &mut Context<SheetHostView>,
) -> gpui::Div {
    let content = match tab {
        DashboardTab::Dashboard => render_dashboard_tab(model, cx),
        DashboardTab::Media => render_media_tab(model, cx),
        DashboardTab::Performance => render_performance_tab(model, cx),
        DashboardTab::System => render_system_tab(model, cx),
        DashboardTab::Weather => render_weather_tab(model, cx),
    };
    let theme = model.read(cx).state.theme.clone();

    liquid_glass_drawer(&theme)
        .w_full()
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(dashboard_header(model, tab, cx))
        .child(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_clock_labels_into_time_and_date() {
        assert_eq!(
            split_clock_label("Mon 07 Dec · 14:05"),
            ("14:05".to_owned(), "Mon 07 Dec".to_owned())
        );
        assert_eq!(
            split_clock_label("12:00"),
            ("12:00".to_owned(), String::new())
        );
        assert_eq!(split_clock_label("  "), (String::new(), String::new()));
    }

    #[test]
    fn formats_track_times_and_position_notes() {
        assert_eq!(format_track_time(0), "0:00");
        assert_eq!(format_track_time(96_000_000), "1:36");
        assert_eq!(
            track_position_note(Some(30_000_000), Some(120_000_000)),
            Some("0:30 / 2:00".to_owned())
        );
        assert_eq!(
            track_position_note(Some(30_000_000), None),
            Some("0:30".to_owned())
        );
        assert_eq!(track_position_note(None, Some(120_000_000)), None);
    }

    #[test]
    fn temperatures_round_to_whole_degrees() {
        assert_eq!(whole_degrees(6.4), 6);
        assert_eq!(whole_degrees(6.6), 7);
        assert_eq!(whole_degrees(-3.5), -4);
        assert_eq!(whole_degrees(-3.6), -4);
        assert_eq!(whole_degrees(0.0), 0);
    }
}
