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
use crate::overlays::{ActiveSheet, DashboardTab, PendingPowerAction, PowerProfileKind};
use crate::state::OsdFeedback;
use gpui::{
    div, prelude::FluentBuilder, px, Context, Entity, InteractiveElement, MouseButton,
    ParentElement, Styled,
};
use hyprlume_services::audio::{apply_pipewire_mute, apply_pipewire_volume, dispatch_mpris_action};
use hyprlume_services::config::Accent;
use hyprlume_services::services::notifications::Request as NotifyRequest;
use hyprlume_ui::gpui_components::{
    caldera_button, caldera_card, chip, color, editorial_heading, glass_surface, icon, icon_button,
    liquid_glass_drawer, luminous_slider, progress_bar, section_divider, segmented_glass_tabs,
    spherical_glass_toggle, tactile_slider,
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
    let output_vol = state
        .audio
        .default_output()
        .map(|d| if d.muted { 0.0 } else { d.volume })
        .unwrap_or(0.0);
    let output_pct = (output_vol * 100.0).round() as u8;
    let outputs = state.audio.outputs.clone();
    let player = state.audio.active_player.clone();

    let model_dn = model.clone();
    let model_up = model.clone();
    let model_mute = model.clone();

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
                        .child(if dev.is_default { "ACTIVE" } else { "SELECT" }),
                ),
        );
    }

    let mut card = glass_surface(theme)
        .w(px(460.0))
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
        .child(
            div()
                .p(px(14.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.glass_deep))
                .border_1()
                .border_color(color(theme.rim))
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
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.ink_dim))
                                .child("Master volume"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(icon_button(theme, "−").on_mouse_down(
                                    MouseButton::Left,
                                    move |_, _, cx| {
                                        let (demo, pct) = model_dn.update(cx, |m, cx| {
                                            let p = m.state.audio.adjust_output_volume(-0.10);
                                            cx.notify();
                                            (m.state.demo, p)
                                        });
                                        match pct {
                                            Some(pct) => {
                                                if !demo {
                                                    apply_pipewire_volume(pct as f32 / 100.0);
                                                }
                                                ShellModel::show_osd(
                                                    &model_dn,
                                                    OsdFeedback::show(
                                                        "Volume",
                                                        format!("{pct}%"),
                                                        "audio",
                                                        Some(pct),
                                                    ),
                                                    cx,
                                                );
                                            }
                                            None => ShellModel::show_osd(
                                                &model_dn,
                                                OsdFeedback::show(
                                                    "Volume",
                                                    "No output device",
                                                    "audio",
                                                    None,
                                                ),
                                                cx,
                                            ),
                                        }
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
                                        .child(format!("{output_pct}%")),
                                )
                                .child(icon_button(theme, "+").on_mouse_down(
                                    MouseButton::Left,
                                    move |_, _, cx| {
                                        let (demo, pct) = model_up.update(cx, |m, cx| {
                                            let p = m.state.audio.adjust_output_volume(0.10);
                                            cx.notify();
                                            (m.state.demo, p)
                                        });
                                        match pct {
                                            Some(pct) => {
                                                if !demo {
                                                    apply_pipewire_volume(pct as f32 / 100.0);
                                                }
                                                ShellModel::show_osd(
                                                    &model_up,
                                                    OsdFeedback::show(
                                                        "Volume",
                                                        format!("{pct}%"),
                                                        "audio",
                                                        Some(pct),
                                                    ),
                                                    cx,
                                                );
                                            }
                                            None => ShellModel::show_osd(
                                                &model_up,
                                                OsdFeedback::show(
                                                    "Volume",
                                                    "No output device",
                                                    "audio",
                                                    None,
                                                ),
                                                cx,
                                            ),
                                        }
                                    },
                                ))
                                .child(caldera_button(theme, "Mute", false).on_mouse_down(
                                    MouseButton::Left,
                                    move |_, _, cx| {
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
                                    },
                                )),
                        ),
                )
                .child(tactile_slider(theme, output_vol, false)),
        );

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

    card.child(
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
    )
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
                            theme.mint
                        } else {
                            theme.ink_dim
                        }))
                        .child(if net.connected && wifi_on {
                            format!("{}% · LINKED", net.signal)
                        } else {
                            format!("{}%", net.signal)
                        }),
                ),
        );
    }

    let mut bt_list = div().flex().flex_col().gap(px(6.0)).w_full();
    for dev in bt_devices {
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
                        .child(match (dev.connected && bt_on, dev.battery) {
                            (true, Some(b)) => format!("{b}% · ON"),
                            (true, None) => "CONNECTED".into(),
                            (false, _) => "IDLE".into(),
                        }),
                ),
        );
    }

    glass_surface(theme)
        .w(px(476.0))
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
        )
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
        list = list.child(
            div()
                .p(px(22.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.glass_deep))
                .border_1()
                .border_color(color(theme.rim))
                .flex()
                .justify_center()
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_faint))
                .child("All caught up — no unread notifications."),
        );
    } else {
        for item in items {
            let (id, revision) = (item.id, item.revision);
            let model_dismiss = model.clone();
            list = list.child(
                caldera_card(theme, false)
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
                                            .child(item.time_label),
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
                            .text_size(px(theme.typography.body))
                            .text_color(color(theme.ink))
                            .child(item.title),
                    )
                    .child(
                        div()
                            .text_size(px(theme.typography.caption))
                            .text_color(color(theme.ink_dim))
                            .child(item.body),
                    ),
            );
        }
    }

    glass_surface(theme)
        .w(px(444.0))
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

    let mut sheet = glass_surface(theme)
        .w(px(444.0))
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

/// Tools & Storage overlay (Capture controls, clipboard history, removable UDisks2 drives).
pub fn render_tools(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let clip_items = state.overlays.tools.clipboard_history.clone();
    let drives = state.overlays.tools.drives.clone();
    let empty_hint = |glyph: &'static str, text: &'static str| {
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
    };
    let clip_empty = clip_items.is_empty();
    let drives_empty = drives.is_empty();

    let model_shot = model.clone();
    let model_rec = model.clone();

    let mut clip_list = div().flex().flex_col().gap(px(6.0));
    for entry in clip_items.into_iter().take(4) {
        let model_copy = model.clone();
        let preview = entry.clone();
        let entry_copy = entry;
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
                    let text = entry_copy.clone();
                    spawn_backend(
                        model_copy.clone(),
                        cx,
                        move || crate::backends::write_clipboard(&text),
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
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink_dim))
                        .child(preview),
                ),
        );
    }

    if clip_empty {
        clip_list = clip_list.child(empty_hint(
            icons::CLIPBOARD,
            "Nothing copied yet. Text you copy shows up here.",
        ));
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

    glass_surface(theme)
        .w(px(476.0))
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
                                        OsdFeedback::show(
                                            "Capture",
                                            format!("Saved {name}"),
                                            "capture",
                                            None,
                                        )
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
                .child(caldera_button(theme, "Record screen", false).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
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
                    },
                )),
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
        list = list.child(
            div()
                .p(px(20.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.glass_deep))
                .border_1()
                .border_color(color(theme.rim))
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_faint))
                .child("No background StatusNotifier apps registered."),
        );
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
        .w(px(420.0))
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
    for (val, label) in [(0.90_f32, "90%"), (1.00, "100%"), (1.10, "110%")] {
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

    let model_fx = model.clone();
    let model_hc = model.clone();

    glass_surface(theme)
        .w(px(476.0))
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
                        .child("ACCENT SPECTRUM"),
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
                        .child("OPTICS & ACCESSIBILITY"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            chip(
                                theme,
                                if reduced {
                                    "Liquid Glass · Reduced"
                                } else {
                                    "Liquid Glass · Active"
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
        .child(section_divider(theme))
        .child(
            div()
                .p(px(12.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.glass_deep))
                .border_1()
                .border_color(color(theme.rim))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink_dim))
                        .child("Session stack"),
                )
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.accent))
                        .child("hyprlume-comp + GPUI 0.3"),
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
    let workspaces = state.comp.workspaces.len();
    let windows = state.comp.windows.len();
    let comp_live = workspaces > 0 || windows > 0;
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
                .flex()
                .items_center()
                .justify_between()
                .child(micro_label(&theme, "LOCAL TIME"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(color(if comp_live { theme.mint } else { theme.amber })),
                        )
                        .child(micro_label(&theme, if comp_live { "LIVE" } else { "IDLE" })),
                ),
        )
        .child(
            div()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.headline * 1.4))
                .text_color(color(theme.ink))
                .child(time),
        )
        .child(
            div()
                .text_size(px(theme.typography.caption))
                .text_color(color(theme.ink_dim))
                .child(date),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(micro_label(&theme, "WORKSPACE"))
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink))
                        .child(workspace),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(micro_label(
                    &theme,
                    format!("{workspaces} WS · {windows} WIN"),
                ))
                .child(micro_label(
                    &theme,
                    if comp_live {
                        "hyprlume-comp · live"
                    } else {
                        "awaiting compositor"
                    },
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(chip(
                    &theme,
                    if wifi_connected {
                        "Wi-Fi · linked"
                    } else {
                        "Wi-Fi · off"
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
        .w(px(300.0))
        .p(px(9.0))
        .flex()
        .flex_col()
        .gap(px(4.0));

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
                .h(px(18.0))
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
            if is_today {
                cell_div = cell_div
                    .rounded_full()
                    .bg(color(theme.accent_tint))
                    .border_1()
                    .border_color(color(theme.accent))
                    .shadow_md();
            }
            row = row.child(cell_div.child(day.map(|d| d.to_string()).unwrap_or_default()));
        }
        weeks = weeks.child(row);
    }

    card.child(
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
    .child(weeks)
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
                    .child(micro_label(
                        &theme,
                        "MPRIS idle · start a player to populate this card",
                    )),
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

    let model_wifi = model.clone();
    let wifi = spherical_glass_toggle(&theme, "⌁", "Wi-Fi", wifi_on, theme.mint).on_mouse_down(
        MouseButton::Left,
        move |_, _, cx| {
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
                    Err(error) => Some(OsdFeedback::show("Wi-Fi failed", error, "wifi", None)),
                },
            );
        },
    );

    let model_bt = model.clone();
    let bt = spherical_glass_toggle(&theme, "ᛒ", "Bluetooth", bt_on, theme.accent).on_mouse_down(
        MouseButton::Left,
        move |_, _, cx| {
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
                        m.state.overlays.connections.bluetooth_enabled = if snapshot.available {
                            snapshot.powered
                        } else {
                            target
                        };
                        if snapshot.available {
                            m.state.overlays.connections.bluetooth_devices = snapshot.devices;
                        }
                        Some(OsdFeedback::show(
                            "Bluetooth",
                            if target { "Radio on" } else { "Radio off" },
                            "bt",
                            None,
                        ))
                    }
                    Err(error) => Some(OsdFeedback::show("Bluetooth failed", error, "bt", None)),
                },
            );
        },
    );

    let model_focus = model.clone();
    let focus = spherical_glass_toggle(&theme, "◉", "Focus", focus_on, theme.amber).on_mouse_down(
        MouseButton::Left,
        move |_, _, cx| {
            let dnd = model_focus.update(cx, |m, cx| {
                m.state.dnd = !m.state.dnd;
                cx.notify();
                m.state.dnd
            });
            ShellModel::show_osd(
                &model_focus,
                OsdFeedback::show(
                    "Focus",
                    if dnd {
                        "Notifications silenced"
                    } else {
                        "Notifications on"
                    },
                    "dnd",
                    None,
                ),
                cx,
            );
        },
    );

    let model_power = model.clone();
    let power = spherical_glass_toggle(&theme, "⏻", "Power", power_on, theme.accent).on_mouse_down(
        MouseButton::Left,
        move |_, _, cx| {
            model_power.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Power);
                cx.notify();
            });
            ShellModel::sync_sheet_window(&model_power, cx);
        },
    );

    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .child(wifi)
        .child(bt)
        .child(focus)
        .child(power)
}

/// One luminous slider row: label, −/+, mono percentage and the glass track.
fn dashboard_slider_row<F, G>(
    theme: &CalderaTheme,
    label: &'static str,
    percent: u8,
    accent: RgbaHex,
    is_cyan: bool,
    on_down: F,
    on_up: G,
) -> gpui::Div
where
    F: Fn(&mut gpui::App) + 'static,
    G: Fn(&mut gpui::App) + 'static,
{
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
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink_dim))
                        .child(label),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            icon_button(theme, "−")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| on_down(cx)),
                        )
                        .child(
                            div()
                                .w(px(38.0))
                                .flex()
                                .justify_center()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.caption))
                                .text_color(color(accent))
                                .child(format!("{percent}%")),
                        )
                        .child(
                            icon_button(theme, "+")
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| on_up(cx)),
                        ),
                ),
        )
        .child(luminous_slider(theme, percent as f32 / 100.0, is_cyan))
}

/// Volume (warm copper) and brightness (glacial cyan) luminous slider panel.
fn dashboard_sliders(model: &Entity<ShellModel>, cx: &Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = state.theme.clone();
    let volume = state
        .audio
        .default_output()
        .map(|device| if device.muted { 0.0 } else { device.volume })
        .unwrap_or(0.0);
    let volume_pct = (volume * 100.0).round() as u8;
    let brightness_pct = state.quick_settings.brightness_percent;

    let model_vol_dn = model.clone();
    let model_vol_up = model.clone();
    let model_br_dn = model.clone();
    let model_br_up = model.clone();

    frosted_panel(&theme)
        .p(px(10.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(dashboard_slider_row(
            &theme,
            "Volume",
            volume_pct,
            theme.accent,
            false,
            move |cx| crate::gpui_app::adjust_volume(&model_vol_dn, -0.10, cx),
            move |cx| crate::gpui_app::adjust_volume(&model_vol_up, 0.10, cx),
        ))
        .child(dashboard_slider_row(
            &theme,
            "Brightness",
            brightness_pct,
            theme.accent,
            true,
            move |cx| crate::gpui_app::adjust_brightness(&model_br_dn, -10, cx),
            move |cx| crate::gpui_app::adjust_brightness(&model_br_up, 10, cx),
        ))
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
                .child(dashboard_clock_tile(model, cx))
                .child(dashboard_calendar_card(model, cx)),
        )
        .child(now_playing_card(model, cx, false))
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
    for (value, label) in [(0.90_f32, "90%"), (1.00, "100%"), (1.10, "110%")] {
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
                .child(micro_label(&theme, "ACCENT SPECTRUM"))
                .child(accents),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(micro_label(&theme, "OPTICS & ACCESSIBILITY"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            chip(
                                &theme,
                                if reduced {
                                    "Liquid Glass · Reduced"
                                } else {
                                    "Liquid Glass · Active"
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

/// Top-Center Morphing Liquid Glass Dashboard Drawer.
///
/// One drawer surface, four segments: the hero Dashboard (clock, calendar,
/// media, jewel toggles, luminous sliders), Media, Performance telemetry and
/// the System hub. Every segment shares the segmented glass header and morphs
/// the existing sheet window in place.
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
}
