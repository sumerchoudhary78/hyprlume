//! GPUI Wayland layer-shell host for `hyprlume-shell` (`--features gpui-backend`).
//!
//! Caldera Prism × Liquid Glass spatial shell:
//! - `hyprlume-bar`: transparent full-width canvas hosting 3 floating Liquid Glass islands:
//!   - Left Island (The Compass): live scrollable-column pips, workspace pill, Apps lens
//!   - Center Island (Chrono / Live Activity): tabular clock that morphs into inline OSD feedback
//!   - Right Island (Telemetry Cluster): audio level bars, connectivity dot, DND, Quick Settings
//! - `hyprlume-sheet`: Bento Quick Settings Deck, Cinematic Workspace Atlas, Spotlight Command Lens
//! - `hyprlume-osd`: optional standalone OSD pill

use crate::gpui_overlays;
use crate::overlays::{ActiveSheet, PendingPowerAction};
use crate::quick_settings::QuickTileId;
use crate::state::{LauncherItem, LauncherMode, LauncherState, OsdFeedback, ShellState};
use gpui::{
    div, px, relative, App, AppContext, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, Styled,
    Window, WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use hyprlume_comp_client::{CompAction, CompClient, CompEvent, CompRequest, WorkspaceReference};
use hyprlume_services::audio::apply_pipewire_volume;
use hyprlume_ui::gpui_components::{
    caldera_button, caldera_card, chip, color, column_pip, editorial_heading, glass_island,
    glass_surface, icon_button, progress_bar, quick_tile, section_divider, tactile_slider,
    vertical_divider,
};
use hyprlume_ui::LayerNamespaces;
use std::borrow::Cow;
use std::time::{Duration, Instant};

const INSTRUMENT_SERIF_TTF: &[u8] =
    include_bytes!("../../../assets/fonts/instrument-serif/InstrumentSerif-Regular.ttf");

/// OSD expiry is checked at 10 Hz so a 1.7 s pill disappears within 100 ms.
const OSD_TICK: Duration = Duration::from_millis(100);
/// Clock/telemetry stay on their original 15 s cadence.
const TELEMETRY_EVERY_TICKS: u64 = 15_000 / OSD_TICK.as_millis() as u64;

fn sheet_dimensions(sheet: ActiveSheet) -> gpui::Size<gpui::Pixels> {
    match sheet {
        ActiveSheet::Atlas => gpui::size(px(888.0), px(264.0)),
        ActiveSheet::Launcher(_) => gpui::size(px(624.0), px(424.0)),
        ActiveSheet::QuickSettings => gpui::size(px(440.0), px(548.0)),
        ActiveSheet::Sound => gpui::size(px(464.0), px(452.0)),
        ActiveSheet::Connections => gpui::size(px(480.0), px(528.0)),
        ActiveSheet::Notifications => gpui::size(px(448.0), px(352.0)),
        ActiveSheet::Power => gpui::size(px(448.0), px(316.0)),
        ActiveSheet::Tools => gpui::size(px(480.0), px(492.0)),
        ActiveSheet::Tray => gpui::size(px(424.0), px(258.0)),
        ActiveSheet::Settings => gpui::size(px(480.0), px(356.0)),
    }
}

/// Shared reactive GPUI model backing all `hyprlume-shell` layer-shell surfaces.
pub struct ShellModel {
    pub state: ShellState,
    pub preview: bool,
    pub sheet_window: Option<(ActiveSheet, WindowHandle<SheetHostView>)>,
}

impl ShellModel {
    pub(crate) fn sync_sheet_window(entity: &Entity<Self>, cx: &mut App) {
        let (target_sheet, existing, preview) = {
            let model = entity.read(cx);
            (model.state.active_sheet, model.sheet_window, model.preview)
        };

        let Some(sheet) = target_sheet else {
            if let Some((_, handle)) = existing {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                entity.update(cx, |m, _| m.sheet_window = None);
            }
            return;
        };

        if let Some((opened_sheet, handle)) = existing {
            if opened_sheet == sheet {
                let _ = handle.update(cx, |_, _, cx| cx.notify());
                return;
            }
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            entity.update(cx, |m, _| m.sheet_window = None);
        }

        let size = sheet_dimensions(sheet);
        let options = overlay_window_options(LayerNamespaces::SHEET, size, preview, true, cx);
        let model_for_sheet = entity.clone();
        if let Ok(handle) = cx.open_window(options, |window, cx| {
            let view_model = model_for_sheet.clone();
            cx.new(|cx| {
                let focus_handle = cx.focus_handle();
                window.focus(&focus_handle, cx);
                cx.observe(&view_model, |_, _, cx| cx.notify()).detach();
                SheetHostView {
                    model: view_model,
                    focus_handle,
                }
            })
        }) {
            entity.update(cx, |m, _| m.sheet_window = Some((sheet, handle)));
        }
    }

    pub(crate) fn show_osd(entity: &Entity<Self>, feedback: OsdFeedback, cx: &mut App) {
        entity.update(cx, |m, cx| {
            m.state.trigger_osd(feedback);
            cx.notify();
        });
    }
}

/// Floating 3-Island Top Bar (`hyprlume-bar`) with morphing Center Live Activity capsule.
pub struct TopBarView {
    pub model: Entity<ShellModel>,
}

impl Render for TopBarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.model.read(cx).state;
        let theme = &state.theme;
        let ws_label = state.active_workspace_label();
        let active_ws_id = state.comp.focused_workspace().map(|w| w.id);
        let active_windows = active_ws_id
            .map(|id| state.comp.windows_on(id))
            .unwrap_or_default();

        let (volume_pct, volume_muted) = state
            .audio
            .default_output()
            .map(|d| ((d.volume * 100.0).round() as u8, d.muted))
            .unwrap_or((0, false));
        let volume_label = if volume_muted {
            "Muted".to_owned()
        } else {
            format!("{volume_pct}%")
        };

        let atlas_open = state.atlas.open;
        let launcher_open = state.launcher.open;
        let qs_open = state.quick_settings.open;
        let wifi_connected = state.quick_settings.wifi_connected;
        let dnd = state.dnd;
        let unread = state.unread_notifications;
        let clock_label = state.clock_label.clone();
        let active_osd = state.active_osd().cloned();

        let model_ws = self.model.clone();
        let model_apps = self.model.clone();
        let model_qs = self.model.clone();
        let model_dnd = self.model.clone();

        // Build live scrollable-column pips for the Left Compass Island
        let mut pips = div().flex().items_center().gap(px(4.0));
        if active_windows.is_empty() {
            pips = pips.child(column_pip(theme, true));
        } else {
            for win in active_windows.iter().take(5) {
                pips = pips.child(column_pip(theme, win.is_focused));
            }
        }

        // Left Island: The Compass
        let left_island = glass_island(theme, atlas_open || launcher_open)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(4.0))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        model_ws.update(cx, |m, cx| {
                            m.state.toggle_atlas();
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_ws, cx);
                    })
                    .child(pips)
                    .child(
                        div()
                            .text_size(px(theme.typography.caption))
                            .text_color(color(if atlas_open { theme.copper } else { theme.ink }))
                            .child(ws_label),
                    ),
            )
            .child(vertical_divider(theme))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded_full()
                    .bg(color(if launcher_open {
                        theme.copper_tint
                    } else {
                        theme.control
                    }))
                    .text_size(px(theme.typography.caption))
                    .text_color(color(if launcher_open {
                        theme.copper
                    } else {
                        theme.ink_dim
                    }))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        model_apps.update(cx, |m, cx| {
                            m.state.toggle_launcher(LauncherMode::Apps);
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_apps, cx);
                    })
                    .child("⌘ Apps"),
            );

        // Center Island: Chrono Capsule that morphs into Live Activity OSD on system feedback
        let center_island = if let Some(osd) = active_osd {
            let mut pill = glass_island(theme, true)
                .px(px(16.0))
                .child(
                    div()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded_full()
                        .bg(color(theme.copper)),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink))
                        .child(osd.title),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .font_family(theme.typography.mono)
                        .text_color(color(theme.copper))
                        .child(osd.detail),
                );
            if let Some(pct) = osd.percent {
                pill = pill.child(
                    div()
                        .w(px(72.0))
                        .child(progress_bar(theme, pct as f32 / 100.0)),
                );
            }
            pill
        } else {
            glass_island(theme, false)
                .px(px(16.0))
                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(color(
                    if theme.reduced_effects {
                        theme.ink_faint
                    } else {
                        theme.accent
                    },
                )))
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .font_family(theme.typography.mono)
                        .text_color(color(theme.ink))
                        .child(clock_label),
                )
        };

        // Right Island: Telemetry Cluster (Audio micro-bars, connectivity dot, DND, Quick Settings)
        let active_bars = if volume_muted {
            0
        } else {
            ((volume_pct as f32 / 25.0).ceil() as usize).min(4)
        };
        let mut eq_bars = div().flex().items_end().gap(px(2.0)).h(px(12.0));
        for (i, h) in [5.0_f32, 8.0, 10.0, 12.0].into_iter().enumerate() {
            eq_bars = eq_bars.child(div().w(px(2.5)).h(px(h)).rounded_full().bg(color(
                if i < active_bars {
                    theme.copper
                } else {
                    theme.ink_faint
                },
            )));
        }

        let right_island = glass_island(theme, qs_open)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .px(px(4.0))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        model_qs.update(cx, |m, cx| {
                            m.state.toggle_quick_settings();
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_qs, cx);
                    })
                    .child(eq_bars)
                    .child(
                        div()
                            .text_size(px(theme.typography.caption))
                            .font_family(theme.typography.mono)
                            .text_color(color(if qs_open { theme.copper } else { theme.ink }))
                            .child(volume_label),
                    )
                    .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(color(
                        if wifi_connected {
                            theme.mint
                        } else {
                            theme.ink_faint
                        },
                    ))),
            )
            .child(vertical_divider(theme))
            .child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded_full()
                    .bg(color(if dnd {
                        theme.copper_tint
                    } else {
                        theme.control
                    }))
                    .text_size(px(theme.typography.caption))
                    .text_color(color(if dnd {
                        theme.copper
                    } else if unread > 0 {
                        theme.accent
                    } else {
                        theme.ink_dim
                    }))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        model_dnd.update(cx, |m, cx| {
                            m.state.toggle_sheet(ActiveSheet::Notifications);
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_dnd, cx);
                    })
                    .child(if dnd {
                        "DND".to_owned()
                    } else if unread > 0 {
                        format!("{unread}")
                    } else {
                        "Clear".to_owned()
                    }),
            );

        // Transparent floating canvas suspending the 3 Liquid Glass islands
        div()
            .w_full()
            .h(px(theme.metrics.bar_height))
            .px(px(16.0))
            .pt(px(10.0))
            .bg(color(theme.bar))
            .flex()
            .items_start()
            .justify_between()
            .child(left_island)
            .child(center_island)
            .child(right_island)
    }
}

/// Hosts whichever Caldera Prism sheet is currently open in `hyprlume-sheet`.
pub struct SheetHostView {
    pub model: Entity<ShellModel>,
    pub focus_handle: FocusHandle,
}

impl Focusable for SheetHostView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SheetHostView {
    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            self.model.update(cx, |m, cx| {
                m.state.close_all_sheets();
                cx.notify();
            });
            ShellModel::sync_sheet_window(&self.model, cx);
            return;
        }

        let active = self.model.read(cx).state.active_sheet;
        match active {
            Some(ActiveSheet::Launcher(_)) => match key {
                "up" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.launcher.results(&m.state.comp).len();
                        m.state.launcher.move_visible_selection(-1, total);
                        cx.notify();
                    });
                }
                "down" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.launcher.results(&m.state.comp).len();
                        m.state.launcher.move_visible_selection(1, total);
                        cx.notify();
                    });
                }
                "tab" => {
                    self.model.update(cx, |m, cx| {
                        let next_mode = match m.state.launcher.mode {
                            LauncherMode::Apps => LauncherMode::Windows,
                            LauncherMode::Windows => LauncherMode::Apps,
                        };
                        m.state.launcher.open_mode(next_mode);
                        m.state.active_sheet = Some(ActiveSheet::Launcher(next_mode));
                        cx.notify();
                    });
                }
                "backspace" => {
                    self.model.update(cx, |m, cx| {
                        m.state.launcher.query.pop();
                        m.state.launcher.selected = 0;
                        cx.notify();
                    });
                }
                "enter" => {
                    let action = self.model.update(cx, |m, cx| {
                        let chosen = m.state.launcher.selected_item(&m.state.comp);
                        let demo = m.state.demo;
                        if chosen.is_some() {
                            m.state.close_all_sheets();
                            cx.notify();
                        }
                        (demo, chosen)
                    });
                    if let (false, Some(item)) = action {
                        match item {
                            LauncherItem::Window { id, .. } => {
                                send_compositor_action(CompAction::FocusWindow { id });
                            }
                            LauncherItem::App { id, .. } => {
                                let _ = std::process::Command::new("gtk-launch").arg(id).spawn();
                            }
                        }
                    }
                    ShellModel::sync_sheet_window(&self.model, cx);
                }
                _ => {
                    let mods = &event.keystroke.modifiers;
                    if !mods.control && !mods.alt && !mods.platform {
                        if let Some(ch) = event.keystroke.key_char.as_deref() {
                            if !ch.is_empty() && !ch.chars().any(|c| c.is_control()) {
                                self.model.update(cx, |m, cx| {
                                    m.state.launcher.query.push_str(ch);
                                    m.state.launcher.selected = 0;
                                    cx.notify();
                                });
                            }
                        }
                    }
                }
            },
            Some(ActiveSheet::Atlas) => match key {
                "left" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.comp.workspaces.len();
                        m.state.atlas.move_selection(-1, total);
                        cx.notify();
                    });
                }
                "right" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.comp.workspaces.len();
                        m.state.atlas.move_selection(1, total);
                        cx.notify();
                    });
                }
                "home" => {
                    self.model.update(cx, |m, cx| {
                        m.state.atlas.select_first();
                        cx.notify();
                    });
                }
                "end" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.comp.workspaces.len();
                        m.state.atlas.select_last(total);
                        cx.notify();
                    });
                }
                "enter" => {
                    let picked = self.model.update(cx, |m, cx| {
                        let target = m
                            .state
                            .atlas
                            .selected_workspace(&m.state.comp)
                            .map(|ws| (ws.id, ws.idx));
                        if let Some((ws_id, _)) = target {
                            for ws in &mut m.state.comp.workspaces {
                                ws.is_focused = ws.id == ws_id;
                                ws.is_active = ws.id == ws_id;
                            }
                            m.state.close_all_sheets();
                            cx.notify();
                        }
                        (m.state.demo, target)
                    });
                    if let (false, Some((_, ws_idx))) = picked {
                        send_compositor_action(CompAction::FocusWorkspace {
                            reference: WorkspaceReference::Index(ws_idx),
                        });
                    }
                    ShellModel::sync_sheet_window(&self.model, cx);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

impl Render for SheetHostView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.model.read(cx).state.active_sheet;
        let content = match active {
            Some(ActiveSheet::Atlas) => render_workspace_atlas(&self.model, cx),
            Some(ActiveSheet::Launcher(_)) => render_launcher(&self.model, cx),
            Some(ActiveSheet::QuickSettings) => render_quick_settings(&self.model, cx),
            Some(ActiveSheet::Sound) => gpui_overlays::render_sound(&self.model, cx),
            Some(ActiveSheet::Connections) => gpui_overlays::render_connections(&self.model, cx),
            Some(ActiveSheet::Notifications) => {
                gpui_overlays::render_notifications(&self.model, cx)
            }
            Some(ActiveSheet::Power) => gpui_overlays::render_power(&self.model, cx),
            Some(ActiveSheet::Tools) => gpui_overlays::render_tools(&self.model, cx),
            Some(ActiveSheet::Tray) => gpui_overlays::render_tray(&self.model, cx),
            Some(ActiveSheet::Settings) => gpui_overlays::render_settings(&self.model, cx),
            None => div(),
        };
        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(content)
    }
}

/// Bento Quick Settings Deck with concentric Liquid Glass framing & tactile hardware sliders.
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

    let mut grid = div().flex().flex_wrap().gap(px(10.0)).w_full();
    for tile in tiles {
        let model_tile = model.clone();
        let tile_id = tile.id;
        grid = grid.child(
            quick_tile(theme, tile.badge, tile.title, tile.detail, tile.highlighted)
                .w(px(196.0))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    handle_quick_tile_click(&model_tile, tile_id, cx);
                }),
        );
    }

    let model_close = model.clone();
    let model_vol_dn = model.clone();
    let model_vol_up = model.clone();
    let model_br_dn = model.clone();
    let model_br_up = model.clone();

    glass_surface(theme)
        .w(px(436.0))
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(editorial_heading(theme, "Quick settings"))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded_full()
                                .bg(color(theme.accent_tint))
                                .text_size(px(theme.typography.micro))
                                .font_family(theme.typography.mono)
                                .text_color(color(theme.accent))
                                .child(if theme.reduced_effects {
                                    "REDUCED"
                                } else {
                                    "LIQUID GLASS"
                                }),
                        ),
                )
                .child(icon_button(theme, "×").on_mouse_down(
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
        // Tactile hardware slider deck
        .child(
            div()
                .p(px(14.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.glass_deep))
                .border_1()
                .border_color(color(theme.rim))
                .flex()
                .flex_col()
                .gap(px(12.0))
                // Output volume row
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(theme.typography.caption))
                                        .text_color(color(theme.ink_dim))
                                        .child("Output volume"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(icon_button(theme, "−").on_mouse_down(
                                            MouseButton::Left,
                                            move |_, _, cx| {
                                                adjust_volume(&model_vol_dn, -0.10, cx);
                                            },
                                        ))
                                        .child(
                                            div()
                                                .w(px(36.0))
                                                .flex()
                                                .justify_center()
                                                .font_family(theme.typography.mono)
                                                .text_size(px(theme.typography.caption))
                                                .text_color(color(theme.copper))
                                                .child(format!("{volume_pct}%")),
                                        )
                                        .child(icon_button(theme, "+").on_mouse_down(
                                            MouseButton::Left,
                                            move |_, _, cx| {
                                                adjust_volume(&model_vol_up, 0.10, cx);
                                            },
                                        )),
                                ),
                        )
                        .child(tactile_slider(theme, volume, false)),
                )
                // Display brightness row
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(theme.typography.caption))
                                        .text_color(color(theme.ink_dim))
                                        .child("Display brightness"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(icon_button(theme, "−").on_mouse_down(
                                            MouseButton::Left,
                                            move |_, _, cx| {
                                                adjust_brightness(&model_br_dn, -10, cx);
                                            },
                                        ))
                                        .child(
                                            div()
                                                .w(px(36.0))
                                                .flex()
                                                .justify_center()
                                                .font_family(theme.typography.mono)
                                                .text_size(px(theme.typography.caption))
                                                .text_color(color(theme.accent))
                                                .child(format!("{brightness_pct}%")),
                                        )
                                        .child(icon_button(theme, "+").on_mouse_down(
                                            MouseButton::Left,
                                            move |_, _, cx| {
                                                adjust_brightness(&model_br_up, 10, cx);
                                            },
                                        )),
                                ),
                        )
                        .child(tactile_slider(theme, brightness, true)),
                ),
        )
        .child(grid)
        .child(section_divider(theme))
        .child({
            let model_settings = model.clone();
            let model_lock = model.clone();
            let model_power = model.clone();
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(caldera_button(theme, "Settings", false).on_mouse_down(
                    MouseButton::Left,
                    move |_, _, cx| {
                        model_settings.update(cx, |m, cx| {
                            m.state.open_sheet(ActiveSheet::Settings);
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_settings, cx);
                    },
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(caldera_button(theme, "Lock", false).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                model_lock.update(cx, |m, cx| {
                                    m.state.open_sheet(ActiveSheet::Power);
                                    m.state.overlays.power.pending_confirm =
                                        Some(PendingPowerAction::Lock);
                                    cx.notify();
                                });
                                ShellModel::sync_sheet_window(&model_lock, cx);
                            },
                        ))
                        .child(caldera_button(theme, "Power", true).on_mouse_down(
                            MouseButton::Left,
                            move |_, _, cx| {
                                model_power.update(cx, |m, cx| {
                                    m.state.open_sheet(ActiveSheet::Power);
                                    cx.notify();
                                });
                                ShellModel::sync_sheet_window(&model_power, cx);
                            },
                        )),
                )
        })
}

fn adjust_volume(model: &Entity<ShellModel>, delta: f32, cx: &mut App) {
    let (demo, pct) = model.update(cx, |m, cx| {
        let pct = m.state.audio.adjust_output_volume(delta);
        cx.notify();
        (m.state.demo, pct)
    });
    let Some(pct) = pct else {
        ShellModel::show_osd(
            model,
            OsdFeedback::show("Volume", "No output device", "audio", None),
            cx,
        );
        return;
    };
    if !demo {
        apply_pipewire_volume(pct as f32 / 100.0);
    }
    ShellModel::show_osd(
        model,
        OsdFeedback::show("Volume", format!("{pct}%"), "audio", Some(pct)),
        cx,
    );
}

fn adjust_brightness(model: &Entity<ShellModel>, delta: i16, cx: &mut App) {
    let (demo, next) = model.update(cx, |m, cx| {
        let cur = m.state.quick_settings.brightness_percent as i16;
        let updated = (cur + delta).clamp(5, 100) as u8;
        m.state.quick_settings.set_brightness(updated);
        cx.notify();
        (m.state.demo, updated)
    });
    if !demo {
        crate::live::apply_brightness_percent(next);
    }
    ShellModel::show_osd(
        model,
        OsdFeedback::show("Brightness", format!("{next}%"), "brightness", Some(next)),
        cx,
    );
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
            model.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Sound);
                cx.notify();
            });
            ShellModel::sync_sheet_window(model, cx);
        }
        QuickTileId::Connections => {
            model.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Connections);
                cx.notify();
            });
            ShellModel::sync_sheet_window(model, cx);
        }
        QuickTileId::DesktopTools => {
            model.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Tools);
                cx.notify();
            });
            ShellModel::sync_sheet_window(model, cx);
        }
        QuickTileId::AppTray => {
            model.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Tray);
                cx.notify();
            });
            ShellModel::sync_sheet_window(model, cx);
        }
    }
}

/// Cinematic floating Workspace Atlas ribbon projecting `hyprlume-comp` scrollable columns.
fn render_workspace_atlas(
    model: &Entity<ShellModel>,
    cx: &mut Context<SheetHostView>,
) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let cards = state.atlas.cards(&state.comp);
    let total_ws = cards.len();
    let total_win = state.comp.windows.len();

    let mut strip = div().flex().gap(px(14.0)).w_full();
    for (idx, card) in cards.into_iter().enumerate() {
        let hover_border = color(theme.copper);
        let mut map = div()
            .relative()
            .w(px(266.0))
            .h(px(138.0))
            .rounded(px(theme.metrics.radius_tile))
            .bg(color(theme.glass_deep))
            .border_1()
            .border_color(color(if card.is_focused || card.is_selected {
                theme.copper
            } else {
                theme.rim
            }))
            .hover(move |s| s.border_color(hover_border))
            .overflow_hidden();

        if card.tiles.is_empty() {
            map = map.flex().items_center().justify_center().child(
                div()
                    .text_size(px(theme.typography.caption))
                    .text_color(color(theme.ink_faint))
                    .font_family(theme.typography.mono)
                    .child("Empty canvas"),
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
                        .rounded(px(8.0))
                        .bg(color(if tile.is_focused {
                            theme.copper_tint
                        } else {
                            theme.card
                        }))
                        .border_1()
                        .border_color(color(if tile.is_focused {
                            theme.copper
                        } else {
                            theme.rim_highlight
                        }))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.caption))
                                .text_color(color(if tile.is_focused {
                                    theme.copper
                                } else {
                                    theme.ink
                                }))
                                .child(tile.app),
                        ),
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
                .gap(px(8.0))
                .cursor_pointer()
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
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(4.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.body))
                                .text_color(color(theme.ink))
                                .child(card.label),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.caption))
                                .font_family(theme.typography.mono)
                                .text_color(color(if card.is_focused {
                                    theme.copper
                                } else {
                                    theme.ink_dim
                                }))
                                .child(if card.is_focused {
                                    format!("ACTIVE · {}", card.window_count)
                                } else {
                                    format!("{} win", card.window_count)
                                }),
                        ),
                ),
        );
    }

    let model_close = model.clone();
    glass_surface(theme)
        .w(px(884.0))
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(editorial_heading(theme, "Workspace atlas"))
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded_full()
                                .bg(color(theme.glass_deep))
                                .border_1()
                                .border_color(color(theme.rim))
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_dim))
                                .child(format!("{total_ws} spaces · {total_win} windows")),
                        ),
                )
                .child(icon_button(theme, "×").on_mouse_down(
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

/// Spotlight-grade Floating Command Lens for Apps & live Windows.
fn render_launcher(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let items = state.launcher.results(&state.comp);
    let mode = state.launcher.mode;
    let heading = match mode {
        LauncherMode::Apps => "Applications",
        LauncherMode::Windows => "Open windows",
    };

    let mut list = div().flex().flex_col().gap(px(7.0)).w_full();
    for (idx, item) in items.iter().take(LauncherState::VISIBLE_ROWS).enumerate() {
        let active = idx == state.launcher.selected;
        let model_item = model.clone();
        let chosen = item.clone();
        let monogram: String = item
            .title()
            .chars()
            .next()
            .unwrap_or('•')
            .to_uppercase()
            .collect();

        list = list.child(
            caldera_card(theme, active)
                .px(px(12.0))
                .py(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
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
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .w(px(34.0))
                                .h(px(34.0))
                                .rounded(px(10.0))
                                .bg(color(if active {
                                    theme.copper
                                } else {
                                    theme.glass_deep
                                }))
                                .border_1()
                                .border_color(color(if active {
                                    theme.rim_specular
                                } else {
                                    theme.rim
                                }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.caption))
                                .text_color(color(if active {
                                    theme.on_accent
                                } else {
                                    theme.accent
                                }))
                                .child(monogram),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(theme.typography.body))
                                        .text_color(color(theme.ink))
                                        .child(item.title().to_owned()),
                                )
                                .child(
                                    div()
                                        .text_size(px(theme.typography.caption))
                                        .text_color(color(theme.ink_dim))
                                        .child(item.subtitle().to_owned()),
                                ),
                        ),
                )
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(color(theme.glass_deep))
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.micro))
                        .text_color(color(if active {
                            theme.copper
                        } else {
                            theme.ink_faint
                        }))
                        .child("↵"),
                ),
        );
    }

    let model_apps = model.clone();
    let model_wins = model.clone();
    let model_close = model.clone();

    glass_surface(theme)
        .w(px(620.0))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(editorial_heading(theme, heading))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .p(px(3.0))
                                .rounded_full()
                                .bg(color(theme.glass_deep))
                                .border_1()
                                .border_color(color(theme.rim))
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    chip(theme, "Apps", mode == LauncherMode::Apps).on_mouse_down(
                                        MouseButton::Left,
                                        move |_, _, cx| {
                                            model_apps.update(cx, |m, cx| {
                                                m.state.launcher.open_mode(LauncherMode::Apps);
                                                cx.notify();
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    chip(theme, "Windows", mode == LauncherMode::Windows)
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            model_wins.update(cx, |m, cx| {
                                                m.state.launcher.open_mode(LauncherMode::Windows);
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .child(icon_button(theme, "×").on_mouse_down(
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
                .px(px(14.0))
                .py(px(12.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.field))
                .border_1()
                .border_color(color(theme.rim_highlight))
                .text_size(px(theme.typography.label))
                .text_color(color(if state.launcher.query.is_empty() {
                    theme.ink_faint
                } else {
                    theme.ink
                }))
                .child(if state.launcher.query.is_empty() {
                    "Search applications or jump to a window…".to_owned()
                } else {
                    state.launcher.query.clone()
                }),
        )
        .child(list)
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
                    margin: Some((px(62.0), px(0.0), px(0.0), px(0.0))),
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

const COMP_RECONNECT_BASE: Duration = Duration::from_secs(1);
const COMP_RECONNECT_MAX: Duration = Duration::from_secs(30);

fn next_reconnect_delay(current: Duration) -> Duration {
    (current * 2).min(COMP_RECONNECT_MAX)
}

/// Re-request the workspace/window snapshot after a (re)connect so a compositor
/// restart cannot leave the shell rendering stale state.
async fn hydrate_comp_snapshot(
    client: &CompClient,
    tx: &tokio::sync::mpsc::UnboundedSender<CompEvent>,
) -> bool {
    if let Ok(value) = client.send(&CompRequest::Workspaces).await {
        if let Some(list) = value.get("Workspaces") {
            if let Ok(workspaces) = serde_json::from_value(list.clone()) {
                if tx
                    .send(CompEvent::WorkspacesChanged { workspaces })
                    .is_err()
                {
                    return false;
                }
            }
        }
    }
    if let Ok(value) = client.send(&CompRequest::Windows).await {
        if let Some(list) = value.get("Windows") {
            if let Ok(windows) = serde_json::from_value(list.clone()) {
                if tx.send(CompEvent::WindowsChanged { windows }).is_err() {
                    return false;
                }
            }
        }
    }
    true
}

pub fn run(state: ShellState, preview: bool) -> anyhow::Result<()> {
    let demo = state.demo;
    let bar_height = state.theme.metrics.bar_height;

    gpui_platform::application().run(move |cx: &mut App| {
        // Register bundled Instrument Serif so editorial sheet headings render crisply.
        let _ = cx
            .text_system()
            .add_fonts(vec![Cow::Borrowed(INSTRUMENT_SERIF_TTF)]);

        let model = cx.new(|_| ShellModel {
            state,
            preview,
            sheet_window: None,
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

        // If a sheet was requested on startup (`--open`), open it immediately.
        ShellModel::sync_sheet_window(&model, cx);

        // Background 100ms OSD auto-expiry + 15s live clock/telemetry refresh ticker.
        {
            let (tick_tx, mut tick_rx) = tokio::sync::mpsc::unbounded_channel::<u64>();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(OSD_TICK);
                let mut count: u64 = 0;
                loop {
                    interval.tick().await;
                    count = count.wrapping_add(1);
                    if tick_tx.send(count).is_err() {
                        break;
                    }
                }
            });

            let tick_model = model.clone();
            cx.spawn(async move |cx| {
                while let Some(tick) = tick_rx.recv().await {
                    let _ = cx.update(|cx| {
                        tick_model.update(cx, |m, cx| {
                            let mut changed = false;
                            if let Some(osd) = &m.state.osd {
                                if !osd.is_visible(Instant::now()) {
                                    m.state.osd = None;
                                    changed = true;
                                }
                            }
                            if tick % TELEMETRY_EVERY_TICKS == 0 {
                                m.state.refresh_live_telemetry();
                                changed = true;
                            }
                            if changed {
                                cx.notify();
                            }
                        });
                    });
                }
            })
            .detach();
        }

        // Hydrate the initial snapshot and supervise the live `hyprlume-comp`
        // EventStream: reconnect with bounded backoff and re-hydrate after restarts.
        if !demo {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            tokio::spawn(async move {
                let mut delay = COMP_RECONNECT_BASE;
                loop {
                    if tx.is_closed() {
                        break;
                    }
                    match CompClient::from_env() {
                        Ok(client) => {
                            if !hydrate_comp_snapshot(&client, &tx).await {
                                break;
                            }
                            match client.subscribe().await {
                                Ok(mut events) => {
                                    delay = COMP_RECONNECT_BASE;
                                    while let Some(event) = events.recv().await {
                                        if tx.send(event).is_err() {
                                            return;
                                        }
                                    }
                                    tracing::warn!("compositor event stream ended; reconnecting");
                                }
                                Err(error) => tracing::warn!(
                                    %error,
                                    "compositor event subscription failed; retrying"
                                ),
                            }
                        }
                        Err(error) => {
                            tracing::warn!(%error, "compositor socket unavailable; retrying");
                        }
                    }
                    // Bounded backoff, cancelled as soon as the shell drops the receiver.
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {}
                        _ = tx.closed() => break,
                    }
                    delay = next_reconnect_delay(delay);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compositor_reconnect_backoff_grows_and_stays_bounded() {
        let mut delay = COMP_RECONNECT_BASE;
        assert_eq!(delay, Duration::from_secs(1));
        delay = next_reconnect_delay(delay);
        assert_eq!(delay, Duration::from_secs(2));
        for _ in 0..10 {
            delay = next_reconnect_delay(delay);
        }
        assert_eq!(delay, COMP_RECONNECT_MAX);
    }

    #[test]
    fn osd_tick_bounds_expiry_overshoot_and_keeps_telemetry_at_15s() {
        assert!(OSD_TICK <= Duration::from_millis(100));
        assert_eq!(
            OSD_TICK * TELEMETRY_EVERY_TICKS as u32,
            Duration::from_secs(15)
        );
    }
}
