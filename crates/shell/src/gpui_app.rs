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
use crate::overlays::{ActiveSheet, DashboardTab, PendingPowerAction};
use crate::quick_settings::QuickTileId;
use crate::state::{LauncherItem, LauncherMode, LauncherState, OsdFeedback, ShellState};
use gpui::{
    div, px, relative, Animation, AnimationExt, App, AppContext, Context, Entity, Filter,
    FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Render, Styled, Window, WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use hyprlume_comp_client::{CompAction, CompClient, CompEvent, CompRequest, WorkspaceReference};
use hyprlume_services::audio::apply_pipewire_volume;
use hyprlume_ui::gpui_components::{
    caldera_button, caldera_card, chip, color, editorial_heading, glass_surface, icon_button,
    liquid_glass_rail, quick_tile, section_divider, tactile_slider, workspace_rail_pill,
};
use hyprlume_ui::motion;
use hyprlume_ui::theme::{CalderaTheme, RgbaHex};
use hyprlume_ui::LayerNamespaces;
use std::borrow::Cow;
use std::sync::{atomic::AtomicBool, atomic::Ordering, Arc};
use std::time::{Duration, Instant};

const INSTRUMENT_SERIF_TTF: &[u8] =
    include_bytes!("../../../assets/fonts/instrument-serif/InstrumentSerif-Regular.ttf");

/// OSD expiry is checked at 10 Hz so a 1.7 s pill disappears within 100 ms.
const OSD_TICK: Duration = Duration::from_millis(100);
/// Clock/telemetry stay on their original 15 s cadence.
const TELEMETRY_EVERY_TICKS: u64 = 15_000 / OSD_TICK.as_millis() as u64;

/// Screen edge the morphing drawer extrudes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SheetEdge {
    Top,
    Bottom,
}

/// Dashboard and the utility sheets drop from the top center; the launcher and
/// Workspace Atlas filmstrip rise from the bottom center.
fn sheet_edge(sheet: ActiveSheet) -> SheetEdge {
    match sheet {
        ActiveSheet::Launcher(_) | ActiveSheet::Atlas => SheetEdge::Bottom,
        _ => SheetEdge::Top,
    }
}

/// Layer-shell namespace per sheet family, so `hyprlume-comp` can blur the
/// drawer top, drawer bottom and classic sheet surfaces independently.
fn sheet_namespace(sheet: ActiveSheet) -> &'static str {
    match sheet_edge(sheet) {
        SheetEdge::Top => LayerNamespaces::DRAWER_TOP,
        SheetEdge::Bottom => LayerNamespaces::DRAWER_BOTTOM,
    }
}

fn sheet_dimensions(sheet: ActiveSheet) -> gpui::Size<gpui::Pixels> {
    match sheet {
        ActiveSheet::Atlas => gpui::size(px(888.0), px(264.0)),
        ActiveSheet::Launcher(_) => gpui::size(px(624.0), px(424.0)),
        ActiveSheet::QuickSettings => gpui::size(px(440.0), px(440.0)),
        ActiveSheet::Dashboard(tab) => match tab {
            DashboardTab::Dashboard => gpui::size(px(760.0), px(520.0)),
            DashboardTab::Media => gpui::size(px(700.0), px(500.0)),
            DashboardTab::Performance => gpui::size(px(720.0), px(480.0)),
            DashboardTab::System => gpui::size(px(760.0), px(540.0)),
        },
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
    pub osd_active: Arc<AtomicBool>,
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

        let size = sheet_dimensions(sheet);
        if let Some((opened_sheet, handle)) = existing {
            if opened_sheet == sheet {
                let _ = handle.update(cx, |_, _, cx| cx.notify());
                return;
            }
            if sheet_edge(opened_sheet) == sheet_edge(sheet) {
                // Reuse the live Wayland layer-shell surface & Vulkan swapchain in place
                // instead of tearing down and recreating the GPU window on sheet switches.
                let resized = handle.update(cx, |view, window, cx| {
                    window.resize(size);
                    window.focus(&view.focus_handle, cx);
                    cx.notify();
                });
                if resized.is_ok() {
                    entity.update(cx, |m, _| m.sheet_window = Some((sheet, handle)));
                    return;
                }
            }
            // Cross-family switch (top drawer <-> bottom launcher): the layer-shell
            // anchor cannot change on a live surface, so recreate it exactly once.
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            entity.update(cx, |m, _| m.sheet_window = None);
        }

        let options = overlay_window_options(
            sheet_namespace(sheet),
            size,
            preview,
            true,
            sheet_edge(sheet),
            cx,
        );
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
            m.osd_active.store(true, Ordering::Release);
            cx.notify();
        });
    }
}

/// Extract the tabular `HH` / `MM` pair from a clock label such as
/// `Mon 07 Dec · 14:05`, falling back to `12:00` when no time is present.
fn rail_clock_parts(label: &str) -> (String, String) {
    let bytes = label.as_bytes();
    if let Some(colon) = bytes.iter().position(|&b| b == b':') {
        let start = bytes[..colon]
            .iter()
            .rposition(|b| !b.is_ascii_digit())
            .map(|index| index + 1)
            .unwrap_or(0);
        let end = bytes[colon + 1..]
            .iter()
            .position(|b| !b.is_ascii_digit())
            .map(|index| colon + 1 + index)
            .unwrap_or(bytes.len());
        let hour = label[start..colon].trim();
        let minute = label[colon + 1..end].trim();
        if !hour.is_empty() && hour.len() <= 2 && !minute.is_empty() {
            return (format!("{hour:0>2}"), format!("{minute:0>2}"));
        }
    }
    ("12".into(), "00".into())
}

/// One stacked monochrome status/control button in the rail's bottom cluster.
fn rail_status_button(
    theme: &CalderaTheme,
    glyph: &'static str,
    caption: String,
    active: bool,
    accent: RgbaHex,
) -> gpui::Div {
    div()
        .w(px(theme.metrics.rail_width - 20.0))
        .h(px(36.0))
        .rounded(px(10.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(1.0))
        .bg(color(if active {
            theme.copper_tint
        } else {
            theme.glass_deep
        }))
        .hover(move |s| s.bg(color(theme.control_hover)))
        .transitions(|t| {
            t.bg(motion::FAST)
                .border_color(motion::FAST)
                .text_color(motion::FAST)
        })
        .border_1()
        .border_color(color(if active { accent } else { theme.rim }))
        .text_size(px(theme.typography.caption))
        .text_color(color(if active { accent } else { theme.ink_dim }))
        .cursor_pointer()
        .child(glyph)
        .child(
            div()
                .font_family(theme.typography.mono)
                .text_size(px(7.0))
                .text_color(color(theme.ink_faint))
                .child(caption),
        )
}

/// Open (or toggle closed) the Dashboard drawer on one segment and morph the
/// shared sheet surface in place.
pub(crate) fn toggle_dashboard(model: &Entity<ShellModel>, tab: DashboardTab, cx: &mut App) {
    model.update(cx, |m, cx| {
        if m.state.active_sheet == Some(ActiveSheet::Dashboard(tab)) {
            m.state.close_all_sheets();
        } else {
            m.state.open_sheet(ActiveSheet::Dashboard(tab));
        }
        cx.notify();
    });
    ShellModel::sync_sheet_window(model, cx);
}

/// Focus a workspace from a rail pill, updating the local snapshot and asking
/// `hyprlume-comp` to switch for real.
fn focus_workspace(model: &Entity<ShellModel>, idx: u8, cx: &mut App) {
    let demo = model.update(cx, |m, cx| {
        for ws in &mut m.state.comp.workspaces {
            ws.is_focused = ws.idx == idx;
            ws.is_active = ws.idx == idx;
        }
        cx.notify();
        m.state.demo
    });
    if !demo {
        send_compositor_action(CompAction::FocusWorkspace {
            reference: WorkspaceReference::Index(idx),
        });
    }
}

/// Left Vertical Liquid Glass Rail (`hyprlume-rail`).
///
/// Replaces the legacy horizontal top bar: prism mark, glowing workspace
/// capsules, atlas lens, live OSD/clock column, and stacked telemetry controls.
pub struct RailView {
    pub model: Entity<ShellModel>,
}

impl Render for RailView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.model.read(cx).state;
        let theme = &state.theme;

        let active_osd = state.active_osd().cloned();
        let clock_label = state.clock_label.clone();
        let (hour, minute) = rail_clock_parts(&clock_label);
        let unread = state.unread_notifications;
        let wifi_connected = state.quick_settings.wifi_connected;
        let bt_enabled = state.overlays.connections.bluetooth_enabled;
        let battery = state.overlays.power.battery_percent;
        let charging = state.overlays.power.charging;
        let (volume_pct, volume_muted) = state
            .audio
            .default_output()
            .map(|d| ((d.volume * 100.0).round() as u8, d.muted))
            .unwrap_or((0, false));
        let dnd = state.dnd;
        let dashboard_open = matches!(state.active_sheet, Some(ActiveSheet::Dashboard(_)));
        let atlas_open = state.atlas.open;
        let launcher_open = state.launcher.open;
        let workspaces: Vec<(u8, bool, bool, usize)> = state
            .comp
            .workspaces
            .iter()
            .map(|ws| {
                (
                    ws.idx,
                    ws.is_active,
                    ws.is_focused,
                    state.comp.windows_on(ws.id).len(),
                )
            })
            .collect();

        // Prism mark: toggles the Top-Center Morphing Dashboard Drawer.
        let model_mark = self.model.clone();
        let mark = div()
            .w(px(theme.metrics.rail_width - 20.0))
            .h(px(36.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(color(if dashboard_open {
                theme.copper_tint
            } else {
                theme.glass_deep
            }))
            .border_1()
            .border_color(color(if dashboard_open {
                theme.rim_strong
            } else {
                theme.rim_highlight
            }))
            .text_size(px(theme.typography.title))
            .text_color(color(if dashboard_open {
                theme.copper
            } else {
                theme.ink
            }))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                toggle_dashboard(&model_mark, DashboardTab::Dashboard, cx);
            })
            .child("◇");

        // Glowing vertical workspace capsules (actual workspaces, padded to 5).
        let mut workspace_list = div().flex().flex_col().items_center().gap(px(6.0));
        let highest = workspaces.iter().map(|row| row.0).max().unwrap_or(0).max(5);
        for idx in 1..=highest {
            if let Some((_, active, focused, count)) =
                workspaces.iter().find(|row| row.0 == idx).copied()
            {
                let model_ws = self.model.clone();
                let full_w = theme.metrics.rail_width - 20.0;
                let pill = workspace_rail_pill(theme, idx, active, focused, count).with_animation(
                    ("ws-pill", idx as u64 * 2 + active as u64),
                    Animation::new(motion::BASE).with_easing(gpui::ease_out_quint()),
                    move |el, delta| {
                        if active {
                            el.w(px(full_w - 4.0 + 4.0 * delta))
                                .opacity(0.7 + 0.3 * delta)
                        } else {
                            el.w(px(full_w))
                        }
                    },
                );
                workspace_list = workspace_list.child(
                    div()
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            focus_workspace(&model_ws, idx, cx);
                        })
                        .child(pill),
                );
            } else {
                workspace_list = workspace_list
                    .child(workspace_rail_pill(theme, idx, false, false, 0).opacity(0.35));
            }
        }

        let model_atlas = self.model.clone();
        let atlas_button = div()
            .w(px(theme.metrics.rail_width - 20.0))
            .h(px(30.0))
            .rounded(px(9.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(color(if atlas_open || launcher_open {
                theme.copper_tint
            } else {
                theme.control
            }))
            .hover(move |s| s.bg(color(theme.control_hover)))
            .transitions(|t| {
                t.bg(motion::FAST)
                    .border_color(motion::FAST)
                    .text_color(motion::FAST)
            })
            .border_1()
            .border_color(color(if atlas_open || launcher_open {
                theme.rim_strong
            } else {
                theme.rim
            }))
            .text_size(px(theme.typography.caption))
            .text_color(color(if atlas_open || launcher_open {
                theme.copper
            } else {
                theme.ink_dim
            }))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_atlas.update(cx, |m, cx| {
                    m.state.toggle_atlas();
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model_atlas, cx);
            })
            .child("▦");

        // Lower-middle: compact live OSD dot + vertical tabular clock (HH / MM).
        let mut clock_group = div().flex().flex_col().items_center().gap(px(7.0));
        if let Some(osd) = active_osd {
            let detail = osd
                .percent
                .map(|pct| format!("{pct}%"))
                .unwrap_or_else(|| osd.detail.chars().take(4).collect());
            clock_group = clock_group.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .w(px(7.0))
                            .h(px(7.0))
                            .rounded_full()
                            .bg(color(theme.copper)),
                    )
                    .child(
                        div()
                            .font_family(theme.typography.mono)
                            .text_size(px(theme.typography.micro))
                            .text_color(color(theme.copper))
                            .child(detail),
                    ),
            );
        } else {
            clock_group = clock_group.child(
                div()
                    .w(px(7.0))
                    .h(px(7.0))
                    .rounded_full()
                    .bg(color(theme.accent)),
            );
        }
        clock_group = clock_group.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.label))
                        .text_color(color(theme.ink))
                        .child(hour),
                )
                .child(div().w(px(14.0)).h(px(1.0)).bg(color(theme.rim)))
                .child(
                    div()
                        .font_family(theme.typography.mono)
                        .text_size(px(theme.typography.body))
                        .text_color(color(theme.ink_dim))
                        .child(minute),
                ),
        );

        // Bottom: stacked telemetry/control icons, each opening its drawer tab.
        let wifi_icon =
            {
                let model_click = self.model.clone();
                rail_status_button(theme, "≋", "NET".into(), wifi_connected, theme.mint)
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        toggle_dashboard(&model_click, DashboardTab::System, cx);
                    })
            };
        let bt_icon = {
            let model_click = self.model.clone();
            rail_status_button(theme, "◉", "BT".into(), bt_enabled, theme.accent).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    toggle_dashboard(&model_click, DashboardTab::System, cx);
                },
            )
        };
        let audio_icon = {
            let model_click = self.model.clone();
            rail_status_button(
                theme,
                "♪",
                if volume_muted {
                    "MUTE".into()
                } else {
                    format!("{volume_pct}")
                },
                !volume_muted && volume_pct > 0,
                theme.copper,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                toggle_dashboard(&model_click, DashboardTab::Media, cx);
            })
        };
        let battery_icon = {
            let model_click = self.model.clone();
            rail_status_button(theme, "▮", format!("{battery}%"), charging, theme.mint)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    toggle_dashboard(&model_click, DashboardTab::Performance, cx);
                })
        };
        let notifications_icon = {
            let model_click = self.model.clone();
            rail_status_button(
                theme,
                "✳",
                if unread > 0 {
                    format!("{unread}")
                } else {
                    "N".into()
                },
                dnd || unread > 0,
                theme.amber,
            )
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                toggle_dashboard(&model_click, DashboardTab::Dashboard, cx);
            })
        };

        liquid_glass_rail(theme)
            .h_full()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(mark)
                    .child(div().w(px(20.0)).h(px(1.0)).bg(color(theme.divider))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(workspace_list)
                    .child(atlas_button),
            )
            .child(clock_group)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(wifi_icon)
                    .child(bt_icon)
                    .child(audio_icon)
                    .child(battery_icon)
                    .child(notifications_icon),
            )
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
                "home" => {
                    self.model.update(cx, |m, cx| {
                        m.state.launcher.selected = 0;
                        cx.notify();
                    });
                }
                "end" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.launcher.results(&m.state.comp).len();
                        m.state
                            .launcher
                            .move_visible_selection(total as isize, total);
                        cx.notify();
                    });
                }
                "pageup" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.launcher.results(&m.state.comp).len();
                        m.state
                            .launcher
                            .move_visible_selection(-(LauncherState::VISIBLE_ROWS as isize), total);
                        cx.notify();
                    });
                }
                "pagedown" => {
                    self.model.update(cx, |m, cx| {
                        let total = m.state.launcher.results(&m.state.comp).len();
                        m.state
                            .launcher
                            .move_visible_selection(LauncherState::VISIBLE_ROWS as isize, total);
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
                                launch_app_by_id(&self.model, &id, cx);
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
            Some(ActiveSheet::Dashboard(tab)) => {
                let next = match key {
                    "left" | "up" => Some(DashboardTab::from_index(
                        (tab.index() + DashboardTab::ALL.len() - 1) % DashboardTab::ALL.len(),
                    )),
                    "right" | "down" | "tab" => Some(DashboardTab::from_index(
                        (tab.index() + 1) % DashboardTab::ALL.len(),
                    )),
                    "1" => Some(DashboardTab::Dashboard),
                    "2" => Some(DashboardTab::Media),
                    "3" => Some(DashboardTab::Performance),
                    "4" => Some(DashboardTab::System),
                    _ => None,
                };
                if let Some(next) = next {
                    self.model.update(cx, |m, cx| {
                        m.state.open_sheet(ActiveSheet::Dashboard(next));
                        cx.notify();
                    });
                    ShellModel::sync_sheet_window(&self.model, cx);
                }
            }
            _ => {}
        }
    }
}

impl Render for SheetHostView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (active, reduced_effects) = {
            let state = &self.model.read(cx).state;
            (state.active_sheet, state.theme.reduced_effects)
        };
        let content = match active {
            Some(ActiveSheet::Atlas) => render_workspace_atlas(&self.model, cx),
            Some(ActiveSheet::Launcher(_)) => render_launcher(&self.model, cx),
            Some(ActiveSheet::QuickSettings) => render_quick_settings(&self.model, cx),
            Some(ActiveSheet::Dashboard(tab)) => {
                gpui_overlays::render_dashboard(&self.model, tab, cx)
            }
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
        let root = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(content);

        if reduced_effects || active.is_none() {
            root.into_any_element()
        } else {
            let anim_id = match active.unwrap() {
                ActiveSheet::Atlas => "sheet-enter-atlas",
                ActiveSheet::Launcher(_) => "sheet-enter-launcher",
                ActiveSheet::QuickSettings => "sheet-enter-qs",
                ActiveSheet::Dashboard(tab) => match tab {
                    crate::overlays::DashboardTab::Dashboard => "drawer-enter-dashboard",
                    crate::overlays::DashboardTab::Media => "drawer-enter-media",
                    crate::overlays::DashboardTab::Performance => "drawer-enter-performance",
                    crate::overlays::DashboardTab::System => "drawer-enter-system",
                },
                ActiveSheet::Sound => "sheet-enter-sound",
                ActiveSheet::Connections => "sheet-enter-conn",
                ActiveSheet::Notifications => "sheet-enter-notif",
                ActiveSheet::Power => "sheet-enter-power",
                ActiveSheet::Tools => "sheet-enter-tools",
                ActiveSheet::Tray => "sheet-enter-tray",
                ActiveSheet::Settings => "sheet-enter-settings",
            };
            let edge = active.map(sheet_edge).unwrap_or(SheetEdge::Top);
            root.with_animation(
                anim_id,
                Animation::new(motion::SLOW).with_easing(gpui::ease_out_quint()),
                move |el, delta| {
                    let el = match edge {
                        SheetEdge::Top => el.mt(px((1.0 - delta) * 14.0)),
                        SheetEdge::Bottom => el.mb(px((1.0 - delta) * 14.0)),
                    }
                    .opacity(0.25 + 0.75 * delta);
                    if reduced_effects {
                        el
                    } else {
                        el.filter(vec![Filter::Blur(px((1.0 - delta) * 4.0))])
                    }
                },
            )
            .into_any_element()
        }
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

pub(crate) fn adjust_volume(model: &Entity<ShellModel>, delta: f32, cx: &mut App) {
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

pub(crate) fn adjust_brightness(model: &Entity<ShellModel>, delta: i16, cx: &mut App) {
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
            let (reduced, demo, accent, hc, scale) = model.update(cx, |m, cx| {
                m.state.toggle_reduced_effects();
                cx.notify();
                (
                    m.state.theme.reduced_effects,
                    m.state.demo,
                    m.state.theme.accent_kind,
                    m.state.theme.high_contrast,
                    m.state.theme.scale,
                )
            });
            if !demo {
                let task_model = model.clone();
                cx.spawn(async move |cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            crate::backends::persist_appearance(accent, reduced, hc, scale)
                        })
                        .await;
                    if let Err(error) = result {
                        let _ = cx.update(|cx| {
                            ShellModel::show_osd(
                                &task_model,
                                OsdFeedback::show("Settings not saved", error, "settings", None),
                                cx,
                            );
                        });
                    }
                })
                .detach();
            }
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child("←/→ select · Enter focus · Esc close"),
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
        .child(div().flex_1().flex().items_center().child(strip))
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

    let mut list = div()
        .flex()
        .flex_col()
        .gap(px(7.0))
        .w_full()
        .flex_1()
        .overflow_hidden();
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
                                launch_app_by_id(&model_item, id, cx);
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
                                .w(px(3.0))
                                .h(px(28.0))
                                .rounded_full()
                                .bg(color(if active { theme.copper } else { theme.divider }))
                                .transitions(|t| t.bg(motion::BASE)),
                        )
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
                .py(px(11.0))
                .rounded(px(theme.metrics.radius_card))
                .bg(color(theme.field))
                .border_1()
                .border_color(color(theme.rim_highlight))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.copper))
                                .child("⌕"),
                        )
                        .child(
                            div()
                                .text_size(px(theme.typography.label))
                                .text_color(color(if state.launcher.query.is_empty() {
                                    theme.ink_faint
                                } else {
                                    theme.ink
                                }))
                                .child(if state.launcher.query.is_empty() {
                                    "Search apps, windows, or commands…".to_owned()
                                } else {
                                    state.launcher.query.clone()
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(color(theme.glass_deep))
                                .border_1()
                                .border_color(color(theme.rim))
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_dim))
                                .child("⌘K"),
                        )
                        .child(
                            div()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.micro))
                                .text_color(color(theme.ink_faint))
                                .child(format!("{} hits", items.len().min(24))),
                        ),
                ),
        )
        .child(list)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.micro))
                .text_color(color(theme.ink_faint))
                .child("↑↓ move · PgUp/PgDn jump · Tab apps/windows · Enter open")
                .child("Esc close"),
        )
}

fn overlay_window_options(
    namespace: &str,
    size: gpui::Size<gpui::Pixels>,
    preview: bool,
    exclusive_keyboard: bool,
    edge: SheetEdge,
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
                    anchor: match edge {
                        SheetEdge::Top => gpui::layer_shell::Anchor::TOP,
                        SheetEdge::Bottom => gpui::layer_shell::Anchor::BOTTOM,
                    },
                    margin: Some(match edge {
                        SheetEdge::Top => (px(8.0), px(0.0), px(0.0), px(0.0)),
                        SheetEdge::Bottom => (px(0.0), px(0.0), px(8.0), px(0.0)),
                    }),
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
                let _ = (namespace, exclusive_keyboard, edge);
                WindowKind::Normal
            }
        },
        ..Default::default()
    }
}

/// Launch an indexed app through its parsed `.desktop` Exec line, falling back
/// to `gtk-launch` when the entry vanished from the index.
fn launch_app_by_id(model: &Entity<ShellModel>, id: &str, cx: &App) {
    let app = model
        .read(cx)
        .state
        .launcher
        .apps
        .iter()
        .find(|app| app.id == id)
        .cloned();
    match app {
        Some(app) => {
            if let Err(error) = hyprlume_services::desktop::spawn_desktop_app(&app) {
                tracing::warn!(%error, %id, "could not launch desktop app");
            }
        }
        None => {
            let _ = std::process::Command::new("gtk-launch").arg(id).spawn();
        }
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

pub fn run(
    state: ShellState,
    preview: bool,
    ipc_listener: Option<std::os::unix::net::UnixListener>,
) -> anyhow::Result<()> {
    let demo = state.demo;
    let rail_width = state.theme.metrics.rail_width;

    gpui_platform::application().run(move |cx: &mut App| {
        // Register bundled Instrument Serif so editorial sheet headings render crisply.
        let _ = cx
            .text_system()
            .add_fonts(vec![Cow::Borrowed(INSTRUMENT_SERIF_TTF)]);

        let osd_active = Arc::new(AtomicBool::new(state.osd.is_some()));
        let model = cx.new(|_| ShellModel {
            state,
            preview,
            sheet_window: None,
            osd_active: osd_active.clone(),
        });

        // Left Vertical Liquid Glass Rail (`hyprlume-rail`): replaces the legacy
        // top bar and reserves a 56px exclusive zone on the left edge.
        let rail_options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::centered(
                None,
                gpui::size(px(rail_width), px(900.0)),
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
                        namespace: LayerNamespaces::RAIL.to_owned(),
                        layer: gpui::layer_shell::Layer::Top,
                        anchor: gpui::layer_shell::Anchor::LEFT
                            | gpui::layer_shell::Anchor::TOP
                            | gpui::layer_shell::Anchor::BOTTOM,
                        exclusive_zone: Some(px(rail_width)),
                        keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::None,
                        ..Default::default()
                    })
                }
                #[cfg(not(target_os = "linux"))]
                {
                    let _ = LayerNamespaces::RAIL;
                    WindowKind::Normal
                }
            },
            ..Default::default()
        };

        let rail_model = model.clone();
        let _ = cx.open_window(rail_options, |_, cx| {
            let observed = rail_model.clone();
            cx.new(|cx| {
                cx.observe(&observed, |_, _, cx| cx.notify()).detach();
                RailView { model: observed }
            })
        });

        // If a sheet was requested on startup (`--open`), open it immediately.
        ShellModel::sync_sheet_window(&model, cx);

        // Control socket: compositor hotkeys (`hyprlume-shell --toggle ...`) route
        // into the same ShellModel, so a duplicate Top Bar can never stack.
        if let Some(listener) = ipc_listener {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<crate::ipc::IpcCommand>();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    if let Some(command) = crate::ipc::read_command(&mut stream) {
                        if tx.send(command).is_err() {
                            break;
                        }
                    }
                }
            });

            let ipc_model = model.clone();
            cx.spawn(async move |cx| {
                while let Some(command) = rx.recv().await {
                    let _ = cx.update(|cx| {
                        ipc_model.update(cx, |m, cx| {
                            match command {
                                crate::ipc::IpcCommand::Toggle(target) => {
                                    m.state.toggle_sheet(crate::active_sheet_for(target));
                                }
                                crate::ipc::IpcCommand::Open(target) => {
                                    m.state.open_sheet(crate::active_sheet_for(target));
                                }
                                crate::ipc::IpcCommand::Close => m.state.close_all_sheets(),
                            }
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&ipc_model, cx);
                    });
                }
            })
            .detach();
        }

        // Background zero-idle-wakeup OSD expiry & 15s telemetry cadence.
        // When no OSD is visible, the GPUI UI thread receives zero 100ms wakeups.
        {
            let (osd_tx, mut osd_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
            let telemetry_handle = if demo {
                None
            } else {
                let (handle, mut snapshots) = crate::telemetry::spawn_worker();
                let snapshot_model = model.clone();
                cx.spawn(async move |cx| {
                    while let Some(snapshot) = snapshots.recv().await {
                        let _ = cx.update(|cx| {
                            snapshot_model.update(cx, |m, cx| {
                                crate::telemetry::apply_snapshot(&mut m.state, snapshot);
                                cx.notify();
                            });
                        });
                    }
                })
                .detach();
                Some(handle)
            };

            let osd_flag = osd_active.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(OSD_TICK);
                let mut count: u64 = 0;
                loop {
                    interval.tick().await;
                    count = count.wrapping_add(1);
                    if count % TELEMETRY_EVERY_TICKS == 0 {
                        if let Some(handle) = &telemetry_handle {
                            handle.refresh();
                        }
                    }
                    if osd_flag.load(Ordering::Acquire) && osd_tx.send(()).is_err() {
                        break;
                    }
                }
            });

            let tick_model = model.clone();
            cx.spawn(async move |cx| {
                while osd_rx.recv().await.is_some() {
                    let _ = cx.update(|cx| {
                        tick_model.update(cx, |m, cx| {
                            if let Some(osd) = &m.state.osd {
                                if !osd.is_visible(Instant::now()) {
                                    m.state.osd = None;
                                    m.osd_active.store(false, Ordering::Release);
                                    cx.notify();
                                }
                            } else {
                                m.osd_active.store(false, Ordering::Release);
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

    #[test]
    fn rail_clock_extracts_tabular_hour_and_minute() {
        assert_eq!(
            rail_clock_parts("Mon 07 Dec · 14:05"),
            ("14".to_owned(), "05".to_owned())
        );
        assert_eq!(
            rail_clock_parts("12:00"),
            ("12".to_owned(), "00".to_owned())
        );
        assert_eq!(rail_clock_parts("9:5"), ("09".to_owned(), "05".to_owned()));
        assert_eq!(
            rail_clock_parts("no time here"),
            ("12".to_owned(), "00".to_owned())
        );
        assert_eq!(rail_clock_parts(""), ("12".to_owned(), "00".to_owned()));
    }

    #[test]
    fn drawer_extrudes_from_the_expected_screen_edges() {
        assert_eq!(
            sheet_edge(ActiveSheet::Dashboard(DashboardTab::Dashboard)),
            SheetEdge::Top
        );
        assert_eq!(sheet_edge(ActiveSheet::QuickSettings), SheetEdge::Top);
        assert_eq!(sheet_edge(ActiveSheet::Atlas), SheetEdge::Bottom);
        assert_eq!(
            sheet_edge(ActiveSheet::Launcher(LauncherMode::Apps)),
            SheetEdge::Bottom
        );

        // Top-family sheets share one namespace so tab morphs keep the surface.
        for tab in DashboardTab::ALL {
            assert_eq!(
                sheet_namespace(ActiveSheet::Dashboard(tab)),
                LayerNamespaces::DRAWER_TOP
            );
        }
        assert_eq!(
            sheet_namespace(ActiveSheet::Atlas),
            LayerNamespaces::DRAWER_BOTTOM
        );
    }
}
