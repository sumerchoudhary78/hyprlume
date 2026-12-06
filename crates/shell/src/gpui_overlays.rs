//! Phase 3 GPUI Caldera Prism × Liquid Glass overlay views:
//! - Sound & Media (PipeWire devices + MPRIS player)
//! - Connections (Wi-Fi + Bluetooth)
//! - Notifications (Notification centre + DND)
//! - Power & Session (Battery, profiles, confirmed actions)
//! - Tools & Storage (Clipboard, capture, removable drives)
//! - App Tray (StatusNotifier items)
//! - Settings (Appearance, accent, Liquid Glass, high contrast, scale)

use crate::gpui_app::{SheetHostView, ShellModel};
use crate::overlays::{ActiveSheet, PendingPowerAction, PowerProfileKind};
use crate::state::OsdFeedback;
use gpui::{div, px, Context, Entity, InteractiveElement, MouseButton, ParentElement, Styled};
use hyprlume_services::audio::{apply_pipewire_mute, apply_pipewire_volume, dispatch_mpris_action};
use hyprlume_services::config::Accent;
use hyprlume_ui::gpui_components::{
    caldera_button, caldera_card, chip, color, editorial_heading, glass_surface, icon_button,
    progress_bar, section_divider, tactile_slider,
};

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
    left = left.child(editorial_heading(theme, title)).child(
        div()
            .px(px(8.0))
            .py(px(2.0))
            .rounded_full()
            .bg(color(theme.accent_tint))
            .font_family(theme.typography.mono)
            .text_size(px(theme.typography.micro))
            .text_color(color(theme.accent))
            .child(badge),
    );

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
                    model_dev.update(cx, |m, cx| {
                        m.state.audio.set_default_output(dev_id);
                        cx.notify();
                    });
                    ShellModel::show_osd(
                        &model_dev,
                        OsdFeedback::show("Output", dev_name.clone(), "audio", None),
                        cx,
                    );
                })
                .child(div().text_size(px(theme.typography.body)).child(dev.name))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(if dev.is_default {
                            theme.copper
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
                                        .text_color(color(theme.copper))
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
                            theme.copper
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
                        model_wifi.update(cx, |m, cx| {
                            m.state.overlays.connections.wifi_enabled =
                                !m.state.overlays.connections.wifi_enabled;
                            m.state.quick_settings.wifi_connected =
                                m.state.overlays.connections.active_ssid().is_some();
                            cx.notify();
                        });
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
                        model_bt.update(cx, |m, cx| {
                            m.state.overlays.connections.bluetooth_enabled =
                                !m.state.overlays.connections.bluetooth_enabled;
                            cx.notify();
                        });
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
            let id = item.id;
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
                                            .text_color(color(theme.copper))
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
                        model_dnd.update(cx, |m, cx| {
                            m.state.dnd = !m.state.dnd;
                            cx.notify();
                        });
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
                model_p.update(cx, |m, cx| {
                    m.state.overlays.power.profile = p;
                    cx.notify();
                });
                ShellModel::show_osd(
                    &model_p,
                    OsdFeedback::show("Power profile", p.label(), "power", None),
                    cx,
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

    let model_shot = model.clone();
    let model_rec = model.clone();

    let mut clip_list = div().flex().flex_col().gap(px(6.0));
    for entry in clip_items.into_iter().take(4) {
        let model_copy = model.clone();
        let preview = entry.clone();
        clip_list = clip_list.child(
            caldera_card(theme, false)
                .px(px(12.0))
                .py(px(8.0))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    ShellModel::show_osd(
                        &model_copy,
                        OsdFeedback::show("Clipboard", "Copied to selection", "clip", None),
                        cx,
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

    let mut drive_list = div().flex().flex_col().gap(px(6.0));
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
                            theme.copper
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
        (Accent::Cyan, "Glacial Teal"),
        (Accent::Violet, "Nebula Violet"),
        (Accent::Mint, "Phosphor Mint"),
    ] {
        let model_a = model.clone();
        accents = accents.child(chip(theme, label, accent == kind).on_mouse_down(
            MouseButton::Left,
            move |_, _, cx| {
                model_a.update(cx, |m, cx| {
                    m.state.set_accent(kind);
                    cx.notify();
                });
                ShellModel::show_osd(
                    &model_a,
                    OsdFeedback::show("Accent", label, "settings", None),
                    cx,
                );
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
                model_s.update(cx, |m, cx| {
                    m.state.set_scale(val);
                    cx.notify();
                });
                ShellModel::show_osd(
                    &model_s,
                    OsdFeedback::show("UI Scale", label, "settings", None),
                    cx,
                );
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
                                    model_fx.update(cx, |m, cx| {
                                        m.state.toggle_reduced_effects();
                                        cx.notify();
                                    });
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
                                    model_hc.update(cx, |m, cx| {
                                        m.state.toggle_high_contrast();
                                        cx.notify();
                                    });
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
                        .text_color(color(theme.copper))
                        .child("hyprlume-comp + GPUI 0.3"),
                ),
        )
}
