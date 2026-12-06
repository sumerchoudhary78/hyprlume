//! GPUI Wayland layer-shell host for `hyprlume-shell` (`--features gpui-backend`).
//!
//! Renders the Phase 1 + Phase 2 Caldera Editorial Glass surfaces:
//! - `hyprlume-bar`: per-output top bar (workspace pill, Apps, clock, Quick Settings)
//! - `hyprlume-sheet`: Workspace Atlas, Quick Settings, and App Launcher / Window Switcher
//! - `hyprlume-osd`: floating System Feedback OSD pill

use crate::quick_settings::QuickTileId;
use crate::state::{LauncherItem, LauncherMode, OsdFeedback, ShellState};
use gpui::{
    div, px, relative, App, AppContext, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, Styled, Window, WindowBounds, WindowHandle, WindowKind,
    WindowOptions,
};
use hyprlume_comp_client::{CompAction, CompClient, CompRequest, WorkspaceReference};
use hyprlume_ui::gpui_components::{
    caldera_button, caldera_card, chip, color, editorial_heading, glass_surface, progress_bar,
    quick_tile, section_divider,
};
use hyprlume_ui::LayerNamespaces;

/// Shared reactive GPUI model backing all `hyprlume-shell` layer-shell surfaces.
pub struct ShellModel {
    pub state: ShellState,
    pub preview: bool,
    pub sheet_window: Option<WindowHandle<SheetHostView>>,
    pub osd_window: Option<WindowHandle<OsdView>>,
}

impl ShellModel {
    fn sync_sheet_window(entity: &Entity<Self>, cx: &mut App) {
        let (needs_sheet, existing, preview, sheet_size) = {
            let model = entity.read(cx);
            let s = &model.state;
            let size = if s.atlas.open {
                Some(gpui::size(px(820.0), px(280.0)))
            } else if s.launcher.open {
                Some(gpui::size(px(620.0), px(520.0)))
            } else if s.quick_settings.open {
                Some(gpui::size(px(444.0), px(560.0)))
            } else {
                None
            };
            (size.is_some(), model.sheet_window, model.preview, size)
        };

        if !needs_sheet {
            if let Some(handle) = existing {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                entity.update(cx, |m, _| m.sheet_window = None);
            }
            return;
        }

        if let Some(handle) = existing {
            let _ = handle.update(cx, |_, _, cx| cx.notify());
            return;
        }

        let size = sheet_size.unwrap_or_else(|| gpui::size(px(620.0), px(480.0)));
        let options = overlay_window_options(LayerNamespaces::SHEET, size, preview, true, cx);
        let model_for_sheet = entity.clone();
        if let Ok(handle) = cx.open_window(options, |_, cx| {
            let view_model = model_for_sheet.clone();
            cx.new(|cx| {
                cx.observe(&view_model, |_, _, cx| cx.notify()).detach();
                SheetHostView { model: view_model }
            })
        }) {
            entity.update(cx, |m, _| m.sheet_window = Some(handle));
        }
    }

    fn sync_osd_window(entity: &Entity<Self>, cx: &mut App) {
        let (visible, existing, preview) = {
            let model = entity.read(cx);
            (
                model.state.active_osd().is_some(),
                model.osd_window,
                model.preview,
            )
        };

        if !visible {
            if let Some(handle) = existing {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                entity.update(cx, |m, _| m.osd_window = None);
            }
            return;
        }

        if let Some(handle) = existing {
            let _ = handle.update(cx, |_, _, cx| cx.notify());
            return;
        }

        let options = overlay_window_options(
            LayerNamespaces::OSD,
            gpui::size(px(340.0), px(96.0)),
            preview,
            false,
            cx,
        );
        let model_for_osd = entity.clone();
        if let Ok(handle) = cx.open_window(options, |_, cx| {
            let view_model = model_for_osd.clone();
            cx.new(|cx| {
                cx.observe(&view_model, |_, _, cx| cx.notify()).detach();
                OsdView { model: view_model }
            })
        }) {
            entity.update(cx, |m, _| m.osd_window = Some(handle));
        }
    }

    fn show_osd(entity: &Entity<Self>, feedback: OsdFeedback, cx: &mut App) {
        entity.update(cx, |m, cx| {
            m.state.trigger_osd(feedback);
            cx.notify();
        });
        Self::sync_osd_window(entity, cx);
    }
}

pub struct TopBarView {
    pub model: Entity<ShellModel>,
}

impl Render for TopBarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.model.read(cx).state;
        let theme = &state.theme;
        let ws_label = state.active_workspace_label();
        let volume_label = state
            .audio
            .default_output()
            .map(|d| {
                if d.muted {
                    "Muted".to_owned()
                } else {
                    format!("{}%", (d.volume * 100.0).round() as u8)
                }
            })
            .unwrap_or_else(|| "—".to_owned());
        let atlas_open = state.atlas.open;
        let launcher_open = state.launcher.open;
        let qs_open = state.quick_settings.open;
        let dnd = state.dnd;
        let unread = state.unread_notifications;
        let clock_label = state.clock_label.clone();

        let model_ws = self.model.clone();
        let model_apps = self.model.clone();
        let model_qs = self.model.clone();
        let model_dnd = self.model.clone();

        div()
            .w_full()
            .h(px(theme.metrics.bar_height))
            .px(px(14.0))
            .bg(color(theme.bar))
            .border_b_1()
            .border_color(color(theme.divider))
            .flex()
            .items_center()
            .justify_between()
            .text_color(color(theme.ink))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        chip(theme, ws_label, true || atlas_open).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                model_ws.update(cx, |m, cx| {
                                    m.state.toggle_atlas();
                                    cx.notify();
                                });
                                ShellModel::sync_sheet_window(&model_ws, cx);
                            },
                        ),
                    )
                    .child(chip(theme, "Apps", launcher_open).on_mouse_down(
                        MouseButton::Left,
                        move |_, _, cx| {
                            model_apps.update(cx, |m, cx| {
                                m.state.toggle_launcher(LauncherMode::Apps);
                                cx.notify();
                            });
                            ShellModel::sync_sheet_window(&model_apps, cx);
                        },
                    )),
            )
            .child(
                div()
                    .text_size(px(theme.typography.body))
                    .font_family(theme.typography.mono)
                    .child(clock_label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        chip(theme, format!("Vol {volume_label}"), qs_open).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                model_qs.update(cx, |m, cx| {
                                    m.state.toggle_quick_settings();
                                    cx.notify();
                                });
                                ShellModel::sync_sheet_window(&model_qs, cx);
                            },
                        ),
                    )
                    .child(
                        chip(
                            theme,
                            if dnd {
                                "DND".to_owned()
                            } else {
                                format!("{unread} alerts")
                            },
                            unread > 0 && !dnd,
                        )
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            let now_dnd = model_dnd.update(cx, |m, cx| {
                                m.state.dnd = !m.state.dnd;
                                cx.notify();
                                m.state.dnd
                            });
                            ShellModel::show_osd(
                                &model_dnd,
                                OsdFeedback::show(
                                    "Do not disturb",
                                    if now_dnd { "Silenced" } else { "Allowing alerts" },
                                    "dnd",
                                    None,
                                ),
                                cx,
                            );
                        }),
                    ),
            )
    }
}

/// Hosts whichever Phase 1 / Phase 2 sheet is currently open in `hyprlume-sheet`.
pub struct SheetHostView {
    pub model: Entity<ShellModel>,
}

impl Render for SheetHostView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (atlas_open, launcher_open, qs_open) = {
            let s = &self.model.read(cx).state;
            (s.atlas.open, s.launcher.open, s.quick_settings.open)
        };

        if atlas_open {
            render_workspace_atlas(&self.model, cx)
        } else if launcher_open {
            render_launcher(&self.model, cx)
        } else if qs_open {
            render_quick_settings(&self.model, cx)
        } else {
            div()
        }
    }
}

fn render_quick_settings(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let volume = state
        .audio
        .default_output()
        .map(|d| if d.muted { 0.0 } else { d.volume })
        .unwrap_or(0.0);
    let volume_pct = (volume * 100.0).round() as u8;
    let brightness_pct = state.quick_settings.brightness_percent;
    let brightness = brightness_pct as f32 / 100.0;
    let tiles = state
        .quick_settings
        .tiles(&state.audio, state.dnd, theme.reduced_effects, 0);

    let mut grid = div().flex().flex_wrap().gap(px(8.0)).w_full();
    for tile in tiles {
        let model_tile = model.clone();
        let tile_id = tile.id;
        grid = grid.child(
            quick_tile(theme, tile.badge, tile.title, tile.detail, tile.highlighted)
                .w(px(180.0))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    handle_quick_tile_click(&model_tile, tile_id, cx);
                }),
        );
    }

    let model_close = model.clone();
    let model_bright = model.clone();

    glass_surface(theme)
        .w(px(408.0))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(13.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(editorial_heading(theme, "Quick settings"))
                .child(caldera_button(theme, "Close", false).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        model_close.update(cx, |m, cx| {
                            m.state.close_all_sheets();
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_close, cx);
                    },
                )),
        )
        .child(
            caldera_card(theme, false)
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(theme.typography.caption))
                        .child("Output volume")
                        .child(format!("{volume_pct}%")),
                )
                .child(progress_bar(theme, volume))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(theme.typography.caption))
                        .child("Display brightness")
                        .child(format!("{brightness_pct}%"))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            let next = model_bright.update(cx, |m, cx| {
                                let next = if m.state.quick_settings.brightness_percent >= 95 {
                                    40
                                } else {
                                    m.state.quick_settings.brightness_percent.saturating_add(15)
                                };
                                m.state.quick_settings.set_brightness(next);
                                cx.notify();
                                m.state.quick_settings.brightness_percent
                            });
                            ShellModel::show_osd(
                                &model_bright,
                                OsdFeedback::show(
                                    "Brightness",
                                    format!("{next}%"),
                                    "brightness",
                                    Some(next),
                                ),
                                cx,
                            );
                        }),
                )
                .child(progress_bar(theme, brightness)),
        )
        .child(grid)
        .child(section_divider(theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(caldera_button(theme, "Settings", false))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(caldera_button(theme, "Lock", false))
                        .child(caldera_button(theme, "Power", true)),
                ),
        )
}

fn handle_quick_tile_click(model: &Entity<ShellModel>, id: QuickTileId, cx: &mut App) {
    match id {
        QuickTileId::GlassEffects => {
            let reduced = model.update(cx, |m, cx| {
                m.state.toggle_reduced_effects();
                cx.notify();
                m.state.theme.reduced_effects
            });
            ShellModel::show_osd(
                model,
                OsdFeedback::show(
                    "Effects",
                    if reduced { "Reduced" } else { "Liquid Glass" },
                    "effects",
                    None,
                ),
                cx,
            );
        }
        QuickTileId::DoNotDisturb => {
            let dnd = model.update(cx, |m, cx| {
                m.state.dnd = !m.state.dnd;
                cx.notify();
                m.state.dnd
            });
            ShellModel::show_osd(
                model,
                OsdFeedback::show(
                    "Do not disturb",
                    if dnd { "Silenced" } else { "Allowing alerts" },
                    "dnd",
                    None,
                ),
                cx,
            );
        }
        QuickTileId::Sound => {
            let muted = model.update(cx, |m, cx| {
                if let Some(dev) = m.state.audio.outputs.iter_mut().find(|d| d.is_default) {
                    dev.muted = !dev.muted;
                    cx.notify();
                    return dev.muted;
                }
                false
            });
            ShellModel::show_osd(
                model,
                OsdFeedback::show(
                    "Sound",
                    if muted { "Muted" } else { "Unmuted" },
                    "audio",
                    if muted { Some(0) } else { Some(64) },
                ),
                cx,
            );
        }
        QuickTileId::Connections | QuickTileId::DesktopTools | QuickTileId::AppTray => {
            ShellModel::show_osd(
                model,
                OsdFeedback::show(
                    "Quick settings",
                    format!("{id:?} panel scheduled in Phase 3"),
                    "info",
                    None,
                ),
                cx,
            );
        }
    }
}

fn render_workspace_atlas(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let cards = state.atlas.cards(&state.comp);

    let mut strip = div().flex().gap(px(12.0)).w_full();
    for (idx, card) in cards.into_iter().enumerate() {
        let mut map = div()
            .relative()
            .w(px(220.0))
            .h(px(110.0))
            .rounded(px(8.0))
            .bg(color(theme.glass_deep))
            .border_1()
            .border_color(color(if card.is_focused || card.is_selected {
                theme.copper
            } else {
                theme.rim
            }));

        if card.tiles.is_empty() {
            map = map.flex().items_center().justify_center().child(
                div()
                    .text_size(px(theme.typography.caption))
                    .text_color(color(theme.ink_faint))
                    .font_family(theme.typography.mono)
                    .child("Empty"),
            );
        } else {
            for tile in card.tiles {
                map = map.child(
                    div()
                        .absolute()
                        .left(relative(tile.x))
                        .top(relative(tile.y))
                        .w(relative(tile.w))
                        .h(relative(tile.h))
                        .rounded(px(4.0))
                        .bg(color(if tile.is_focused {
                            theme.copper_tint
                        } else {
                            theme.card
                        }))
                        .border_1()
                        .border_color(color(if tile.is_focused {
                            theme.copper
                        } else {
                            theme.rim
                        }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(theme.typography.micro))
                        .text_color(color(theme.ink))
                        .child(tile.app),
                );
            }
        }

        let model_pick = model.clone();
        let ws_id = card.workspace_id;
        let ws_idx = card.idx;
        strip = strip.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let demo = model_pick.update(cx, |m, cx| {
                        m.state.atlas.selected_index = idx;
                        for ws in &mut m.state.comp.workspaces {
                            ws.is_focused = ws.id == ws_id;
                            ws.is_active = ws.id == ws_id;
                        }
                        m.state.close_all_sheets();
                        cx.notify();
                        m.state.demo
                    });
                    if !demo {
                        send_compositor_action(CompAction::FocusWorkspace {
                            reference: WorkspaceReference::Index(ws_idx),
                        });
                    }
                    ShellModel::sync_sheet_window(&model_pick, cx);
                })
                .child(map)
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .text_color(color(theme.ink))
                        .child(card.label),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(if card.is_focused {
                            theme.copper
                        } else {
                            theme.ink_dim
                        }))
                        .child(if card.is_focused {
                            format!("Current · {} windows", card.window_count)
                        } else {
                            format!("{} windows", card.window_count)
                        }),
                ),
        );
    }

    let model_close = model.clone();
    glass_surface(theme)
        .w(px(780.0))
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(editorial_heading(theme, "Workspace atlas"))
                .child(caldera_button(theme, "Close", false).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        model_close.update(cx, |m, cx| {
                            m.state.close_all_sheets();
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_close, cx);
                    },
                )),
        )
        .child(strip)
}

fn render_launcher(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let items = state.launcher.results(&state.comp);
    let mode = state.launcher.mode;
    let heading = match mode {
        LauncherMode::Apps => "Applications",
        LauncherMode::Windows => "Windows",
    };

    let mut list = div().flex().flex_col().gap(px(6.0)).w_full();
    for (idx, item) in items.iter().take(8).enumerate() {
        let active = idx == state.launcher.selected;
        let model_item = model.clone();
        let chosen = item.clone();
        list = list.child(
            caldera_card(theme, active)
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let demo = model_item.update(cx, |m, cx| {
                        m.state.launcher.selected = idx;
                        m.state.close_all_sheets();
                        cx.notify();
                        m.state.demo
                    });
                    if !demo {
                        match &chosen {
                            LauncherItem::Window { id, .. } => {
                                send_compositor_action(CompAction::FocusWindow { id: *id });
                            }
                            LauncherItem::App { id, .. } => {
                                let _ = std::process::Command::new("gtk-launch").arg(id).spawn();
                            }
                        }
                    }
                    ShellModel::sync_sheet_window(&model_item, cx);
                })
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .child(item.title().to_owned()),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink_dim))
                        .child(item.subtitle().to_owned()),
                ),
        );
    }

    let model_apps = model.clone();
    let model_wins = model.clone();
    let model_close = model.clone();

    glass_surface(theme)
        .w(px(580.0))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(editorial_heading(theme, heading))
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(chip(theme, "Apps", mode == LauncherMode::Apps).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                model_apps.update(cx, |m, cx| {
                                    m.state.launcher.open_mode(LauncherMode::Apps);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(
                            chip(theme, "Windows", mode == LauncherMode::Windows).on_mouse_down(
                                MouseButton::Left,
                                move |_, _, cx| {
                                    model_wins.update(cx, |m, cx| {
                                        m.state.launcher.open_mode(LauncherMode::Windows);
                                        cx.notify();
                                    });
                                },
                            ),
                        )
                        .child(caldera_button(theme, "Close", false).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                model_close.update(cx, |m, cx| {
                                    m.state.close_all_sheets();
                                    cx.notify();
                                });
                                ShellModel::sync_sheet_window(&model_close, cx);
                            },
                        )),
                ),
        )
        .child(
            div()
                .w_full()
                .px(px(12.0))
                .py(px(10.0))
                .rounded(px(theme.metrics.radius_tile))
                .bg(color(theme.field))
                .border_1()
                .border_color(color(theme.rim_strong))
                .text_size(px(theme.typography.body))
                .child(if state.launcher.query.is_empty() {
                    "Search applications or windows…".to_owned()
                } else {
                    state.launcher.query.clone()
                }),
        )
        .child(list)
}

pub struct OsdView {
    pub model: Entity<ShellModel>,
}

impl Render for OsdView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.model.read(cx).state;
        let theme = &state.theme;
        let (title, detail, percent) = match state.active_osd() {
            Some(osd) => (osd.title.clone(), osd.detail.clone(), osd.percent),
            None => ("Volume".into(), "Caldera Speakers".into(), Some(64)),
        };

        let mut card = glass_surface(theme)
            .w(px(320.0))
            .p(px(14.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(theme.typography.body)).child(title))
                    .child(
                        div()
                            .text_size(px(theme.typography.caption))
                            .text_color(color(theme.ink_dim))
                            .font_family(theme.typography.mono)
                            .child(detail),
                    ),
            );
        if let Some(pct) = percent {
            card = card.child(progress_bar(theme, pct as f32 / 100.0));
        }
        card
    }
}

fn overlay_window_options(
    namespace: &str,
    size: gpui::Size<gpui::Pixels>,
    preview: bool,
    exclusive_keyboard: bool,
    cx: &App,
) -> WindowOptions {
    WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::centered(
            None, size, cx,
        ))),
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        linux_window_background: gpui::LinuxWindowBackground::Transparent,
        #[cfg(target_os = "macos")]
        macos_window_background: gpui::MacosWindowBackground::Transparent,
        app_id: Some("hyprlume-shell".to_owned()),
        kind: if preview {
            WindowKind::Normal
        } else {
            #[cfg(target_os = "linux")]
            {
                WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
                    namespace: namespace.to_owned(),
                    layer: gpui::layer_shell::Layer::Overlay,
                    anchor: gpui::layer_shell::Anchor::TOP,
                    margin: Some((px(52.0), px(0.0), px(0.0), px(0.0))),
                    keyboard_interactivity: if exclusive_keyboard {
                        gpui::layer_shell::KeyboardInteractivity::OnDemand
                    } else {
                        gpui::layer_shell::KeyboardInteractivity::None
                    },
                    ..Default::default()
                })
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (namespace, exclusive_keyboard);
                WindowKind::Normal
            }
        },
        ..Default::default()
    }
}

fn send_compositor_action(action: CompAction) {
    tokio::spawn(async move {
        if let Ok(client) = CompClient::from_env() {
            if let Err(err) = client.send(&CompRequest::Action(action)).await {
                tracing::warn!("compositor action failed: {err}");
            }
        }
    });
}

pub fn run(state: ShellState, preview: bool) -> anyhow::Result<()> {
    let demo = state.demo;
    let bar_height = state.theme.metrics.bar_height;

    gpui_platform::application().run(move |cx: &mut App| {
        let model = cx.new(|_| ShellModel {
            state,
            preview,
            sheet_window: None,
            osd_window: None,
        });

        let bar_options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::centered(
                None,
                gpui::size(px(1280.0), px(bar_height)),
                cx,
            ))),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            linux_window_background: gpui::LinuxWindowBackground::Transparent,
            #[cfg(target_os = "macos")]
            macos_window_background: gpui::MacosWindowBackground::Transparent,
            app_id: Some("hyprlume-shell".to_owned()),
            kind: if preview {
                WindowKind::Normal
            } else {
                #[cfg(target_os = "linux")]
                {
                    WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
                        namespace: LayerNamespaces::BAR.to_owned(),
                        layer: gpui::layer_shell::Layer::Top,
                        anchor: gpui::layer_shell::Anchor::TOP
                            | gpui::layer_shell::Anchor::LEFT
                            | gpui::layer_shell::Anchor::RIGHT,
                        exclusive_zone: Some(px(bar_height)),
                        keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::None,
                        ..Default::default()
                    })
                }
                #[cfg(not(target_os = "linux"))]
                {
                    let _ = LayerNamespaces::BAR;
                    WindowKind::Normal
                }
            },
            ..Default::default()
        };

        let bar_model = model.clone();
        let _ = cx.open_window(bar_options, |_, cx| {
            let observed = bar_model.clone();
            cx.new(|cx| {
                cx.observe(&observed, |_, _, cx| cx.notify()).detach();
                TopBarView { model: observed }
            })
        });

        // Subscribe to live `hyprlume-comp` EventStream when not in `--demo` mode.
        if !demo {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            tokio::spawn(async move {
                if let Ok(client) = CompClient::from_env() {
                    if let Ok(mut events) = client.subscribe().await {
                        while let Some(event) = events.recv().await {
                            if tx.send(event).is_err() {
                                break;
                            }
                        }
                    }
                }
            });

            let stream_model = model.clone();
            cx.spawn(async move |cx| {
                while let Some(event) = rx.recv().await {
                    let _ = cx.update(|cx| {
                        stream_model.update(cx, |m, cx| {
                            m.state.comp.apply_event(event);
                            cx.notify();
                        });
                    });
                }
            })
            .detach();
        }
    });
    Ok(())
}
