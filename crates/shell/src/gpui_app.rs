//! GPUI Wayland layer-shell host for `hyprlume-shell` (`--features gpui-backend`).
//!
//! Graphite glass spatial shell:
//! - `hyprlume-bar`: transparent full-width canvas hosting 3 floating Liquid Glass islands:
//!   - Left Island (The Compass): live scrollable-column pips, workspace pill, Apps lens
//!   - Center Island (Chrono / Live Activity): tabular clock that morphs into inline OSD feedback
//!   - Right Island (Telemetry Cluster): audio level bars, connectivity dot, DND, Quick Settings
//! - `hyprlume-sheet`: Bento Quick Settings Deck, Cinematic Workspace Atlas, Spotlight Command Lens
//! - `hyprlume-osd`: optional standalone OSD pill

use crate::gpui_overlays;
use crate::overlays::{ActiveSheet, DashboardTab};
use crate::state::{
    LauncherCommand, LauncherItem, LauncherMode, LauncherState, OsdFeedback, ShellState,
};
use gpui::{
    div, prelude::FluentBuilder, px, Animation, AnimationExt, App, AppContext, Context, Entity,
    FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Render, Styled, Window, WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use hyprlume_comp_client::{CompAction, CompClient, CompEvent, CompRequest, WorkspaceReference};
use hyprlume_services::audio::apply_pipewire_volume;
use hyprlume_services::config::BarModule;
use hyprlume_services::services::notifications::{
    Controller as NotifyController, Request as NotifyRequest, State as NotifyState,
};
use hyprlume_ui::frame::{self, DrawerEdge};
use hyprlume_ui::gpui_components::{
    color, fade, glass_surface, icon, icon_button, progress_bar, section_divider,
    segmented_glass_tabs,
};
use hyprlume_ui::icons;
use hyprlume_ui::motion;
use hyprlume_ui::theme::{CalderaTheme, RgbaHex};
use hyprlume_ui::LayerNamespaces;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{atomic::AtomicBool, atomic::Ordering, Arc};
use std::time::{Duration, Instant};

const INSTRUMENT_SERIF_TTF: &[u8] =
    include_bytes!("../../../assets/fonts/instrument-serif/InstrumentSerif-Regular.ttf");
/// Lucide line icons (ISC), referenced by `hyprlume_ui::icons`.
const LUCIDE_TTF: &[u8] = include_bytes!("../../../assets/fonts/lucide/lucide.ttf");

/// OSD expiry is checked at 10 Hz so a 1.7 s pill disappears within 100 ms.
const OSD_TICK: Duration = Duration::from_millis(100);
/// Clock/telemetry stay on their original 15 s cadence.
const TELEMETRY_EVERY_TICKS: u64 = 15_000 / OSD_TICK.as_millis() as u64;

/// Screen edge the morphing drawer extrudes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SheetEdge {
    /// Centered under the bar: dashboard (from the clock) and the launcher.
    Top,
    /// Under the status cluster, like Control Center: quick settings, its
    /// sub-pages and notifications.
    TopRight,
    /// Under the app-name pill at the left of the bar: the window menu.
    TopLeft,
    /// Legacy `atlas` target; it opens niri's overview and never draws.
    Bottom,
}

/// Dashboard and the utility sheets drop from the top center; the launcher and
/// Workspace Atlas filmstrip rise from the bottom center.
fn sheet_edge(sheet: ActiveSheet) -> SheetEdge {
    match sheet {
        ActiveSheet::Atlas => SheetEdge::Bottom,
        ActiveSheet::Dashboard(_) | ActiveSheet::Launcher(_) => SheetEdge::Top,
        ActiveSheet::WindowMenu => SheetEdge::TopLeft,
        _ => SheetEdge::TopRight,
    }
}

/// Layer-shell namespace per sheet family, so `hyprlume-comp` can blur the
/// drawer top, drawer bottom and classic sheet surfaces independently.
fn sheet_namespace(sheet: ActiveSheet) -> &'static str {
    match sheet_edge(sheet) {
        SheetEdge::Top => LayerNamespaces::DRAWER_TOP,
        SheetEdge::TopRight | SheetEdge::TopLeft => LayerNamespaces::SHEET,
        SheetEdge::Bottom => LayerNamespaces::DRAWER_BOTTOM,
    }
}

fn sheet_dimensions(sheet: ActiveSheet) -> gpui::Size<gpui::Pixels> {
    match sheet {
        ActiveSheet::Atlas => gpui::size(px(888.0), px(264.0)),
        ActiveSheet::Launcher(_) => gpui::size(px(624.0), px(424.0)),
        ActiveSheet::QuickSettings => gpui::size(px(crate::control_center::WIDTH), px(610.0)),
        ActiveSheet::Dashboard(tab) => match tab {
            DashboardTab::Dashboard => gpui::size(px(760.0), px(640.0)),
            DashboardTab::Media => gpui::size(px(700.0), px(500.0)),
            DashboardTab::Performance => gpui::size(px(720.0), px(480.0)),
            DashboardTab::System => gpui::size(px(760.0), px(540.0)),
            DashboardTab::Weather => gpui::size(px(760.0), px(460.0)),
        },
        ActiveSheet::Sound => gpui::size(px(464.0), px(640.0)),
        ActiveSheet::Connections => gpui::size(px(480.0), px(610.0)),
        ActiveSheet::Notifications => gpui::size(px(448.0), px(352.0)),
        ActiveSheet::Power => gpui::size(px(448.0), px(400.0)),
        ActiveSheet::Tools => gpui::size(px(480.0), px(492.0)),
        ActiveSheet::Tray => gpui::size(px(424.0), px(258.0)),
        ActiveSheet::Settings => gpui::size(
            px(480.0),
            px(gpui_overlays::SETTINGS_BODY_MAX_HEIGHT + 120.0),
        ),
        ActiveSheet::Wallpaper => gpui::size(px(524.0), px(600.0)),
        ActiveSheet::Setup => gpui::size(px(500.0), px(560.0)),
        ActiveSheet::WindowMenu => gpui::size(px(gpui_overlays::WINDOW_MENU_WIDTH), px(420.0)),
    }
}

/// Shared reactive GPUI model backing all `hyprlume-shell` layer-shell surfaces.
pub struct ShellModel {
    pub state: ShellState,
    pub preview: bool,
    pub sheet_window: Option<(ActiveSheet, WindowHandle<SheetHostView>)>,
    pub osd_active: Arc<AtomicBool>,
    /// When the last sheet request arrived, for open-latency tracing.
    pub sheet_requested_at: Option<Instant>,
    /// Wallpaper currently shown (and seeding the color scheme).
    pub wallpaper: String,
    /// Wallpaper-picker candidates, scanned lazily the first time it opens.
    pub wallpaper_candidates: Vec<std::path::PathBuf>,
    /// Decoded picker thumbnails (candidate -> cache PNG), filled off-thread.
    pub wallpaper_thumbs: std::collections::BTreeMap<std::path::PathBuf, std::path::PathBuf>,
    /// Whether a candidate/thumbnail scan is already running.
    pub wallpaper_loading: bool,
    /// When the last automatic rotation happened (drives the next one).
    pub wallpaper_rotated_at: Option<Instant>,
    /// Desktop notification daemon (`org.freedesktop.Notifications`).
    pub notifications: Option<Arc<NotifyController>>,
    /// Newest notification awaiting a toast, and the toast surface.
    pub toast: Option<crate::overlays::NotificationItem>,
    pub toast_window: Option<WindowHandle<ToastView>>,
    /// Spectrum capture, alive only while the Media tab is open.
    pub visualizer: Option<crate::visualizer::Visualizer>,
    /// Which readings the bar modules need; the bar workers follow it.
    pub bar_wants: tokio::sync::watch::Sender<crate::bar_status::Wants>,
    /// Night Light gamma daemon, alive only while the tile is on.
    pub night_light_child: Option<std::process::Child>,
    /// `systemd-inhibit` helper, alive only while Keep Awake is on.
    pub keep_awake_child: Option<std::process::Child>,
}

impl ShellModel {
    pub(crate) fn sync_sheet_window(entity: &Entity<Self>, cx: &mut App) {
        let (target_sheet, existing, preview) = {
            let model = entity.read(cx);
            (model.state.active_sheet, model.sheet_window, model.preview)
        };
        // The daemon marks notices read and holds popups while the list is open.
        let was_list = existing.map(|(sheet, _)| sheet) == Some(ActiveSheet::Notifications);
        let is_list = target_sheet == Some(ActiveSheet::Notifications);
        if is_list && !was_list {
            notify_request(entity, NotifyRequest::Toggle, cx);
        } else if was_list && !is_list {
            notify_request(entity, NotifyRequest::Close, cx);
        }
        sync_toast(entity, cx);
        let wants_spectrum = target_sheet == Some(ActiveSheet::Dashboard(DashboardTab::Media));
        entity.update(cx, |m, _| {
            if wants_spectrum && m.visualizer.is_none() && !m.state.demo && !preview {
                m.visualizer = crate::visualizer::Visualizer::start();
            } else if !wants_spectrum {
                m.visualizer = None;
            }
        });

        // Wallpaper picker: scan the configured folders and decode previews
        // off the UI thread, once, the first time the sheet opens.
        if matches!(
            target_sheet,
            Some(ActiveSheet::Wallpaper) | Some(ActiveSheet::Setup)
        ) {
            let needs_load = entity.read(cx).wallpaper_candidates.is_empty()
                && !entity.read(cx).wallpaper_loading;
            if needs_load {
                entity.update(cx, |m, _| m.wallpaper_loading = true);
                let load_model = entity.clone();
                cx.spawn(async move |cx| {
                    let (candidates, thumbs) = cx
                        .background_executor()
                        .spawn(async {
                            let candidates = crate::backends::wallpaper_candidates_configured();
                            let shown: Vec<std::path::PathBuf> =
                                candidates.iter().take(18).cloned().collect();
                            let thumbs = crate::backends::wallpaper_thumbnails(&shown);
                            (shown, thumbs)
                        })
                        .await;
                    cx.update(|cx| {
                        load_model.update(cx, |m, cx| {
                            m.wallpaper_candidates = candidates;
                            m.wallpaper_thumbs = thumbs;
                            m.wallpaper_loading = false;
                            cx.notify();
                        })
                    });
                })
                .detach();
            }
        }

        // The workspace overview is niri's own live, zoomed-out desktop.
        if target_sheet == Some(ActiveSheet::Atlas) {
            entity.update(cx, |m, _| m.state.close_all_sheets());
            if !preview {
                send_compositor_action(CompAction::ToggleOverview {});
            }
            return Self::sync_sheet_window(entity, cx);
        }

        let Some(sheet) = target_sheet else {
            // The drawer retracts into the frame, then removes its own surface.
            if let Some((_, handle)) = existing {
                let _ = handle.update(cx, |_, _, cx| cx.notify());
            }
            return;
        };

        let size = drawer_window_size(sheet, {
            let dims = sheet_dimensions(sheet);
            (f32::from(dims.width), f32::from(dims.height))
        });
        if let Some((opened_sheet, handle)) = existing {
            if opened_sheet == sheet {
                let _ = handle.update(cx, |_, _, cx| cx.notify());
                return;
            }
            if sheet_edge(opened_sheet) == sheet_edge(sheet) {
                // Reuse the live Wayland layer-shell surface & Vulkan swapchain in place
                // instead of tearing down and recreating the GPU window on sheet switches.
                let resized = handle.update(cx, |view, window, cx| {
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
                SheetHostView::new(view_model, focus_handle, sheet)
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

/// Lucide glyph for an OSD feedback's semantic icon name.
fn osd_icon(name: &str, muted: bool) -> &'static str {
    match name {
        "audio" | "volume" if muted => icons::VOLUME_MUTED,
        "audio" | "volume" | "sound" => icons::VOLUME,
        "mic_muted" | "microphone_muted" => icons::MIC_OFF,
        "mic" | "microphone" => icons::MIC,
        "caps_lock" | "caps" => icons::CAPS_LOCK,
        "keyboard" | "kbd_backlight" => icons::KEYBOARD,
        "brightness" | "display" => icons::SUN,
        "wifi" | "network" => icons::WIFI,
        "bluetooth" => icons::BLUETOOTH,
        "media" | "music" => icons::MUSIC,
        "battery" | "power" => icons::BATTERY,
        "clipboard" => icons::CLIPBOARD,
        "screenshot" | "capture" => icons::CAMERA,
        "dnd" | "focus" => icons::MOON,
        _ => icons::INFO,
    }
}

/// Hoverable round hit target for one top-bar icon.
fn bar_icon_button(theme: &CalderaTheme, glyph: &str, active: bool) -> gpui::Div {
    div()
        .h(px(30.0))
        .min_w(px(30.0))
        .px(px(6.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .bg(color(if active {
            theme.control_hover
        } else {
            RgbaHex::new(0)
        }))
        .hover(|s| s.bg(color(theme.control)))
        .cursor_pointer()
        .child(icon(theme, glyph, 15.0))
}

/// Top bar (`hyprlume-bar`), the top edge of the screen frame. Its modules
/// and their order come from `[preferences.bar]`: by default launcher,
/// workspaces and the focused app on the left, the clock (or a live OSD)
/// centered, indicators and the status cluster on the right.
pub struct BarView {
    pub model: Entity<ShellModel>,
    /// Animated left and right edges of the active-workspace highlight, in
    /// row coordinates.
    ws_edges: Option<(f32, f32)>,
    last_tick: Option<Instant>,
}

/// Width of an empty workspace slot in the bar.
const WS_SLOT: f32 = 24.0;
/// Height of a workspace slot and of its highlight.
const WS_HEIGHT: f32 = 28.0;
/// App icon size inside a workspace slot.
const WS_ICON: f32 = 18.0;
const WS_ICON_GAP: f32 = 4.0;
const WS_PAD: f32 = 6.0;
/// Width of the `+n` overflow label.
const WS_MORE: f32 = 18.0;
/// Gap between workspace slots.
const WS_GAP: f32 = 2.0;

/// Width of a workspace slot holding `apps` icons (plus an overflow label).
/// Kept as the unnamed base case; the bar itself uses
/// [`ws_slot_width_named`].
#[allow(dead_code)]
fn ws_slot_width(apps: usize, more: bool) -> f32 {
    ws_slot_width_named(apps, more, None)
}

/// Slot width including an optional name label (shown on the active slot,
/// #5): bold micro text at roughly 6px per character plus icon/gap room.
fn ws_slot_width_named(apps: usize, more: bool, label: Option<&str>) -> f32 {
    let label_width = label
        .map(|name| {
            let chars = name.chars().count().min(14) as f32;
            let glyph_room = crate::state::workspace_name_glyph(name)
                .map(|_| WS_ICON_GAP + 13.0)
                .unwrap_or(0.0);
            glyph_room + chars * 6.0 + WS_ICON_GAP
        })
        .unwrap_or(0.0);
    if apps == 0 {
        return WS_SLOT.max(label_width + WS_PAD * 2.0);
    }
    let mut width = WS_PAD * 2.0 + apps as f32 * WS_ICON + (apps - 1) as f32 * WS_ICON_GAP;
    if more {
        width += WS_ICON_GAP + WS_MORE;
    }
    width + label_width
}

/// Highlight edges `(left, right)` for slot `active` given every slot width.
fn ws_highlight_target(widths: &[f32], active: usize) -> (f32, f32) {
    let active = active.min(widths.len().saturating_sub(1));
    let left: f32 = widths[..active].iter().sum::<f32>() + active as f32 * WS_GAP;
    (left, left + widths.get(active).copied().unwrap_or(WS_SLOT))
}

/// Focus a window from a workspace icon, updating the local snapshot too.
fn focus_window(model: &Entity<ShellModel>, id: u64, cx: &mut App) {
    let demo = model.update(cx, |m, cx| {
        let comp = &mut m.state.comp;
        let workspace = comp
            .windows
            .iter()
            .find(|w| w.id == id)
            .and_then(|w| w.workspace_id);
        for w in &mut comp.windows {
            w.is_focused = w.id == id;
        }
        if let Some(ws_id) = workspace {
            for ws in &mut comp.workspaces {
                ws.is_active = ws.id == ws_id;
                ws.is_focused = ws.id == ws_id;
            }
        }
        cx.notify();
        m.state.demo
    });
    if !demo {
        send_compositor_action(CompAction::FocusWindow { id });
    }
}

/// App icon for a bar workspace slot: the themed image, else its initial,
/// with an unread-count badge and a Unity progress underline when the app
/// reports them (#3).
fn ws_app_icon(theme: &CalderaTheme, app: &crate::state::BarWorkspaceApp) -> gpui::AnyElement {
    let base = match app.icon.as_deref().and_then(crate::app_icons::resolve) {
        Some(path) => gpui::img(path)
            .size(px(WS_ICON))
            .flex_none()
            .into_any_element(),
        None => div()
            .size(px(WS_ICON))
            .flex_none()
            .rounded(px(5.0))
            .bg(color(theme.control_hover))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(theme.typography.micro))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(color(theme.ink))
            .child(
                app.name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default(),
            )
            .into_any_element(),
    };
    let mut wrap = div().relative().size(px(WS_ICON)).flex_none().child(base);
    if let Some(progress) = app.progress {
        let fill = WS_ICON * progress.clamp(0.0, 1.0);
        wrap = wrap.child(
            div()
                .absolute()
                .bottom(px(-3.0))
                .left(px(0.0))
                .w(px(WS_ICON))
                .h(px(3.0))
                .rounded_full()
                .bg(color(theme.control))
                .child(
                    div()
                        .w(px(fill))
                        .h(px(3.0))
                        .rounded_full()
                        .bg(color(theme.accent)),
                ),
        );
    }
    if app.unread > 0 {
        let label = if app.unread > 99 {
            "99+".to_owned()
        } else {
            app.unread.to_string()
        };
        wrap = wrap.child(
            div()
                .absolute()
                .top(px(-5.0))
                .right(px(-6.0))
                .h(px(14.0))
                .min_w(px(14.0))
                .px(px(4.0))
                .rounded_full()
                .bg(color(theme.accent))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(theme.typography.micro))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(color(theme.on_accent))
                .child(label),
        );
    }
    wrap.into_any_element()
}

/// Tiny area chart of `points` (newest on the right), scaled to `max`.
fn sparkline(points: Vec<f32>, max: f32, stroke: RgbaHex, w: f32, h: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if points.len() < 2 {
                return;
            }
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let step = w / (crate::bar_status::HISTORY as f32 - 1.0);
            let start = w - step * (points.len() as f32 - 1.0);
            let at = |i: usize, v: f32| {
                let y = h - 1.0 - (v / max.max(f32::EPSILON)).clamp(0.0, 1.0) * (h - 2.0);
                gpui::point(px(ox + start + step * i as f32), px(oy + y))
            };
            let mut area = gpui::PathBuilder::fill();
            area.move_to(gpui::point(px(ox + start), px(oy + h)));
            for (i, v) in points.iter().enumerate() {
                area.line_to(at(i, *v));
            }
            area.line_to(gpui::point(px(ox + w), px(oy + h)));
            area.close();
            if let Ok(path) = area.build() {
                window.paint_path(path, fade(stroke, 0.22));
            }
            let mut line = gpui::PathBuilder::stroke(px(1.5));
            line.move_to(at(0, points[0]));
            for (i, v) in points.iter().enumerate().skip(1) {
                line.line_to(at(i, *v));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, color(stroke));
            }
        },
    )
    .w(px(w))
    .h(px(h))
    .flex_none()
    .rounded(px(3.0))
    .bg(fade(stroke, 0.08))
}

/// Rounded pill used by the small indicator modules.
fn bar_pill(theme: &CalderaTheme, active: bool) -> gpui::Div {
    div()
        .h(px(30.0))
        .px(px(10.0))
        .rounded_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.0))
        .bg(color(if active {
            theme.control_hover
        } else {
            RgbaHex::new(0)
        }))
}

impl Render for BarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let dt = self
            .last_tick
            .replace(now)
            .map(|t| (now - t).as_secs_f32().min(1.0 / 30.0))
            .unwrap_or(1.0 / 144.0);
        let state = &self.model.read(cx).state;
        let theme = &state.theme;
        let bar = &state.bar;
        let mut parts: HashMap<BarModule, gpui::AnyElement> = HashMap::new();

        let active_osd = state.active_osd().cloned();
        let sheet = state.active_sheet;
        let (volume_pct, volume_muted) = state
            .audio
            .default_output()
            .map(|d| ((d.volume * 100.0).round() as u8, d.muted))
            .unwrap_or((0, false));

        if bar.shows(BarModule::Launcher) {
            let model_launcher = self.model.clone();
            let launcher = bar_icon_button(theme, icons::GRID, state.launcher.open).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    model_launcher.update(cx, |m, cx| {
                        m.state.toggle_launcher(LauncherMode::Apps);
                        cx.notify();
                    });
                    ShellModel::sync_sheet_window(&model_launcher, cx);
                },
            );
            parts.insert(BarModule::Launcher, launcher.into_any_element());
        }

        // Workspaces: a slot per workspace holding its apps' icons, and an
        // accent highlight whose edges spring to the active slot (the
        // leading edge faster, so it stretches while it travels).
        if bar.shows(BarModule::Workspaces) {
            let slots = state.bar_workspaces();
            let widths: Vec<f32> = slots
                .iter()
                .map(|s| {
                    ws_slot_width_named(
                        s.apps.len(),
                        s.more > 0,
                        s.active.then_some(s.name.as_deref()).flatten(),
                    )
                })
                .collect();
            let active = slots.iter().position(|s| s.active).unwrap_or(0);
            let (tl, tr) = ws_highlight_target(&widths, active);
            let (cl, cr) = self.ws_edges.unwrap_or((tl, tr));
            let (lead, trail) = if theme.reduced_effects {
                (f32::INFINITY, f32::INFINITY)
            } else {
                (24.0, 13.0)
            };
            let nl = frame::spring_step(cl, tl, dt, if tl < cl { lead } else { trail });
            let nr = frame::spring_step(cr, tr, dt, if tr > cr { lead } else { trail });
            self.ws_edges = Some((nl, nr));
            if (nl, nr) != (tl, tr) {
                window.request_animation_frame();
            }

            let mut row = div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(WS_GAP))
                .h(px(30.0))
                .mx(px(4.0))
                .child(
                    div()
                        .absolute()
                        .top(px((30.0 - WS_HEIGHT) / 2.0))
                        .left(px(nl))
                        .w(px((nr - nl).max(0.0)))
                        .h(px(WS_HEIGHT))
                        .rounded_full()
                        .bg(color(theme.accent_tint)),
                );
            for (slot, width) in slots.iter().zip(&widths) {
                let idx = slot.idx;
                let model_ws = self.model.clone();
                let mut cell = div()
                    .w(px(*width))
                    .h(px(WS_HEIGHT))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .gap(px(WS_ICON_GAP))
                    .rounded_full()
                    .cursor_pointer()
                    .when(!slot.active, |d| d.hover(|s| s.bg(color(theme.control))))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        focus_workspace(&model_ws, idx, cx);
                    });
                // Active named slot: name label (plus its keyword glyph)
                // leads the icons, no tooltip needed (#5).
                let active_name = slot.active.then_some(slot.name.as_deref()).flatten();
                if let Some(name) = active_name {
                    if let Some(glyph) = crate::state::workspace_name_glyph(name) {
                        cell = cell.child(icon(theme, glyph, 13.0));
                    }
                    cell = cell.child(
                        div()
                            .max_w(px(92.0))
                            .truncate()
                            .text_size(px(theme.typography.micro))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(color(theme.ink_dim))
                            .child(name.to_owned()),
                    );
                }
                if slot.apps.is_empty() && active_name.is_none() {
                    cell =
                        cell.child(div().size(px(7.0)).rounded_full().bg(color(if slot.active {
                            theme.accent
                        } else {
                            theme.ink_faint
                        })));
                }
                for app in &slot.apps {
                    let id = app.window_id;
                    let model_app = self.model.clone();
                    cell = cell.child(
                        div()
                            .flex_none()
                            .opacity(if slot.active { 1.0 } else { 0.62 })
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                focus_window(&model_app, id, cx);
                            })
                            .child(ws_app_icon(theme, app)),
                    );
                }
                if slot.more > 0 {
                    cell = cell.child(
                        div()
                            .w(px(WS_MORE))
                            .text_size(px(theme.typography.micro))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(color(theme.ink_dim))
                            .child(format!("+{}", slot.more)),
                    );
                }
                row = row.child(cell);
            }
            parts.insert(BarModule::Workspaces, row.into_any_element());
        }

        // Like the macOS menu bar: the focused app's name, not its window
        // title. Click it for the focused window's menu.
        if bar.shows(BarModule::FocusedApp) {
            let focused_app = state
                .comp
                .windows
                .iter()
                .find(|w| w.is_focused)
                .and_then(|w| w.app_id.as_deref())
                .map(|id| state.launcher.app_display_name(id))
                .filter(|name| !name.is_empty());
            if let Some(name) = focused_app {
                let model_windows = self.model.clone();
                let pill = div()
                    .max_w(px(280.0))
                    .h(px(26.0))
                    .px(px(8.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .text_size(px(theme.typography.body))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(color(theme.ink))
                    .bg(color(if sheet == Some(ActiveSheet::WindowMenu) {
                        theme.control_hover
                    } else {
                        RgbaHex::new(0)
                    }))
                    .cursor_pointer()
                    .hover(|s| s.bg(color(theme.control)))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        model_windows.update(cx, |m, cx| {
                            m.state.toggle_sheet(ActiveSheet::WindowMenu);
                            cx.notify();
                        });
                        ShellModel::sync_sheet_window(&model_windows, cx);
                    })
                    .child(div().truncate().child(name));
                parts.insert(BarModule::FocusedApp, pill.into_any_element());
            }
        }

        if bar.shows(BarModule::Clock) {
            let model_clock = self.model.clone();
            let clock = bar_pill(theme, matches!(sheet, Some(ActiveSheet::Dashboard(_))))
                .px(px(14.0))
                .hover(|s| s.bg(color(theme.control)))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    toggle_dashboard(&model_clock, DashboardTab::Dashboard, cx);
                })
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(state.clock_label.replace(" · ", "   ")),
                );
            parts.insert(BarModule::Clock, clock.into_any_element());
        }

        // CPU, memory and network sparklines; click for the System tab.
        if bar.shows(BarModule::SystemGraphs) {
            let status = &state.bar_status;
            let net_peak = status
                .network
                .points
                .iter()
                .copied()
                .fold(64_000.0_f32, f32::max);
            let graph = |label: &'static str,
                         series: &crate::bar_status::Series,
                         max: f32,
                         tint: RgbaHex,
                         value: String,
                         value_w: f32| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .font_family(theme.typography.mono)
                            .text_size(px(theme.typography.micro))
                            .text_color(color(theme.ink_faint))
                            .child(label),
                    )
                    .child(sparkline(
                        series.points.iter().copied().collect(),
                        max,
                        tint,
                        34.0,
                        16.0,
                    ))
                    .child(
                        div()
                            .w(px(value_w))
                            .text_size(px(theme.typography.caption))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(value),
                    )
            };
            let pct = |s: &crate::bar_status::Series| {
                s.last()
                    .map(|v| format!("{v:.0}%"))
                    .unwrap_or_else(|| "–".into())
            };
            let model_graphs = self.model.clone();
            let graphs = bar_pill(
                theme,
                sheet == Some(ActiveSheet::Dashboard(DashboardTab::System)),
            )
            .gap(px(12.0))
            .hover(|s| s.bg(color(theme.control)))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                toggle_dashboard(&model_graphs, DashboardTab::System, cx);
            })
            .child(graph(
                "CPU",
                &status.cpu,
                100.0,
                theme.accent,
                pct(&status.cpu),
                34.0,
            ))
            .child(graph(
                "MEM",
                &status.memory,
                100.0,
                theme.tertiary,
                pct(&status.memory),
                34.0,
            ))
            .child(graph(
                "NET",
                &status.network,
                net_peak,
                theme.mint,
                status
                    .network
                    .last()
                    .map(crate::bar_status::rate_label)
                    .unwrap_or_else(|| "–".into()),
                64.0,
            ));
            parts.insert(BarModule::SystemGraphs, graphs.into_any_element());
        }

        // Privacy: shown only while the mic, camera or screen is in use.
        if bar.shows(BarModule::Privacy) {
            let indicators = [
                (state.bar_status.mic_in_use, icons::MIC, theme.amber),
                (state.bar_status.camera_in_use, icons::VIDEO, theme.mint),
                (
                    state.comp.screen_shared(std::process::id()),
                    icons::SCREEN_SHARE,
                    theme.rose,
                ),
            ];
            if indicators.iter().any(|(on, _, _)| *on) {
                let mut pill = bar_pill(theme, false).bg(color(theme.control));
                for (on, glyph, tint) in indicators {
                    if on {
                        pill = pill.child(
                            div()
                                .text_color(color(tint))
                                .child(icon(theme, glyph, 15.0)),
                        );
                    }
                }
                parts.insert(BarModule::Privacy, pill.into_any_element());
            }
        }

        // Keyboard layout (only with more than one) and Caps Lock.
        if bar.shows(BarModule::KeyboardLayout) {
            let layouts = &state.comp.keyboard_layouts;
            let badge = (layouts.names.len() > 1)
                .then(|| layouts.active_name().map(crate::bar_status::layout_badge))
                .flatten();
            let caps = state.bar_status.caps_lock;
            if badge.is_some() || caps {
                let mut pill = bar_pill(theme, false).gap(px(5.0));
                if caps {
                    pill = pill.child(div().text_color(color(theme.accent)).child(icon(
                        theme,
                        icons::CAPS_LOCK,
                        15.0,
                    )));
                }
                if let Some(badge) = badge {
                    let demo = state.demo;
                    pill = pill
                        .hover(|s| s.bg(color(theme.control)))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, _| {
                            if !demo {
                                send_compositor_action(CompAction::SwitchLayout {
                                    layout: hyprlume_comp_client::LayoutSwitchTarget::Next,
                                });
                            }
                        })
                        .child(
                            div()
                                .font_family(theme.typography.mono)
                                .text_size(px(theme.typography.caption))
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(badge),
                        );
                }
                parts.insert(BarModule::KeyboardLayout, pill.into_any_element());
            }
        }

        // Pending updates; click to upgrade in a terminal.
        if bar.shows(BarModule::Updates) {
            if let Some(count) = state.updates.filter(|c| c.total() > 0) {
                let model_up = self.model.clone();
                let demo = state.demo;
                let pill = bar_pill(theme, false)
                    .gap(px(5.0))
                    .hover(|s| s.bg(color(theme.control)))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let result = if demo {
                            Ok(())
                        } else {
                            crate::backends::run_upgrade_in_terminal()
                        };
                        let (title, detail) = match result {
                            Ok(()) => ("Updates", "Upgrading in a terminal".to_owned()),
                            Err(error) => ("Updates", error),
                        };
                        ShellModel::show_osd(
                            &model_up,
                            OsdFeedback::show(title, &detail, "settings", None),
                            cx,
                        );
                    })
                    .child(icon(theme, icons::PACKAGE, 15.0))
                    .child(
                        div()
                            .text_size(px(theme.typography.body))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(count.total().to_string()),
                    );
                parts.insert(BarModule::Updates, pill.into_any_element());
            }
        }

        // Status cluster: opens the Control Center.
        if bar.shows(BarModule::Status) {
            let battery = state.overlays.power.battery_percent;
            let battery_glyph = if state.overlays.power.charging {
                icons::BATTERY_CHARGING
            } else if battery <= 20 {
                icons::BATTERY_LOW
            } else {
                icons::BATTERY
            };
            let model_qs = self.model.clone();
            let mut status = bar_pill(theme, sheet == Some(ActiveSheet::QuickSettings))
                .px(px(12.0))
                .gap(px(10.0))
                .hover(|s| s.bg(color(theme.control)))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    model_qs.update(cx, |m, cx| {
                        m.state.toggle_sheet(ActiveSheet::QuickSettings);
                        cx.notify();
                    });
                    ShellModel::sync_sheet_window(&model_qs, cx);
                })
                .child(icon(
                    theme,
                    if state.quick_settings.wifi_connected {
                        icons::WIFI
                    } else {
                        icons::WIFI_OFF
                    },
                    15.0,
                ));
            if state.overlays.connections.bluetooth_enabled {
                status = status.child(icon(theme, icons::BLUETOOTH, 15.0));
            }
            status = status
                .child(icon(
                    theme,
                    if volume_muted || volume_pct == 0 {
                        icons::VOLUME_MUTED
                    } else {
                        icons::VOLUME
                    },
                    15.0,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(icon(theme, battery_glyph, 16.0))
                        .child(
                            div()
                                .text_size(px(theme.typography.body))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(format!("{battery}%")),
                        ),
                );
            parts.insert(BarModule::Status, status.into_any_element());
        }

        if bar.shows(BarModule::Notifications) {
            let dnd = state.dnd;
            let model_notif = self.model.clone();
            let mut bell = bar_icon_button(
                theme,
                if dnd { icons::BELL_OFF } else { icons::BELL },
                sheet == Some(ActiveSheet::Notifications),
            )
            .relative()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_notif.update(cx, |m, cx| {
                    m.state.toggle_sheet(ActiveSheet::Notifications);
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model_notif, cx);
            });
            if state.unread_notifications > 0 && !dnd {
                bell = bell.child(
                    div()
                        .absolute()
                        .top(px(4.0))
                        .right(px(4.0))
                        .size(px(7.0))
                        .rounded_full()
                        .bg(color(theme.accent)),
                );
            }
            parts.insert(BarModule::Notifications, bell.into_any_element());
        }

        let mut section = |modules: &[BarModule]| {
            modules
                .iter()
                .filter_map(|m| parts.remove(m))
                .collect::<Vec<_>>()
        };
        let left_parts = section(&bar.left);
        let right_parts = section(&bar.right);
        // The live OSD takes the center while it shows.
        let center_parts = match active_osd {
            Some(osd) => {
                let glyph = osd_icon(&osd.icon, volume_muted);
                let mut row = bar_pill(theme, false)
                    .px(px(14.0))
                    .gap(px(8.0))
                    .text_size(px(theme.typography.caption))
                    .child(icon(theme, glyph, 14.0));
                row = match osd.percent {
                    Some(pct) => row
                        .child(
                            div()
                                .w(px(120.0))
                                .child(progress_bar(theme, pct as f32 / 100.0)),
                        )
                        .child(
                            div()
                                .w(px(34.0))
                                .text_color(color(theme.ink_dim))
                                .child(format!("{pct}%")),
                        ),
                    None => row.child(
                        div()
                            .max_w(px(320.0))
                            .truncate()
                            .child(format!("{}  ·  {}", osd.title, osd.detail)),
                    ),
                };
                vec![row
                    .with_animation(
                        "bar-osd",
                        Animation::new(motion::BASE).with_easing(gpui::ease_out_quint()),
                        |el, delta| el.opacity(delta).mt(px((1.0 - delta) * -4.0)),
                    )
                    .into_any_element()]
            }
            None => section(&bar.center),
        };

        let center = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .children(center_parts);
        let left = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .min_w_0()
            .children(left_parts);
        let right = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .children(right_parts);

        // Flush, opaque top edge of the screen frame.
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(frame::THICKNESS))
            .pr(px(frame::THICKNESS))
            .bg(color(theme.bar))
            .font_family(theme.typography.sans)
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(color(theme.ink))
            .child(center)
            .child(left)
            .child(right)
    }
}

/// The rest of the screen frame (`hyprlume-frame`): left, right and bottom
/// edges plus rounded inner corners, on the bottom layer below windows and
/// click-through. The bar covers its top edge in the same color.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct FrameView {
    model: Entity<ShellModel>,
    surface: RgbaHex,
}

impl Render for FrameView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.model.read(cx).state.theme;
        let surface = color(theme.bar);
        let top = theme.metrics.bar_height;
        gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                if let Some(path) =
                    frame::ring_path(bounds, top, frame::THICKNESS, frame::INNER_RADIUS)
                {
                    window.paint_path(path, surface);
                }
            },
        )
        .size_full()
    }
}

/// Await a tokio primitive from a GPUI task without tokio's coop budget.
///
/// The GPUI event loop runs inside `#[tokio::main]`'s `block_on` and never
/// yields back to tokio, so the budget never refills: after ~128 channel reads
/// every poll returned Pending and woke itself at once, spinning the UI
/// thread at 100% CPU while idle.
fn unbudgeted<F: std::future::Future>(future: F) -> tokio::task::Unconstrained<F> {
    tokio::task::unconstrained(future)
}

/// Send a request to the notification daemon, if one is running.
pub(crate) fn notify_request(model: &Entity<ShellModel>, request: NotifyRequest, cx: &App) {
    if let Some(controller) = model.read(cx).notifications.clone() {
        tokio::spawn(async move {
            if let Err(error) = controller.handle(request).await {
                tracing::debug!(%error, "notification request failed");
            }
        });
    }
}

fn relative_time(created_at: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(created_at);
    match now.saturating_sub(created_at) {
        0..=59 => "now".into(),
        s @ 60..=3599 => format!("{}m ago", s / 60),
        s @ 3600..=86_399 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}

fn notice_item(
    notice: &hyprlume_services::services::notifications::Notice,
) -> crate::overlays::NotificationItem {
    // The plain body is the markup with tags stripped, so fallbacks that
    // render `body` directly never show raw markup.
    let body = if notice.segments.is_empty() {
        notice.body.clone()
    } else {
        notice
            .segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect()
    };
    crate::overlays::NotificationItem {
        id: notice.id,
        revision: notice.revision,
        app: if notice.app_name.is_empty() {
            "Notification".into()
        } else {
            notice.app_name.clone()
        },
        title: notice.summary.clone(),
        body,
        time_label: relative_time(notice.created_at),
        segments: notice.segments.clone(),
        image_path: notice.image_path.clone(),
        image: notice.image.clone(),
        app_icon: notice.app_icon.clone(),
    }
}

thread_local! {
    /// Decoded `image-data` thumbnails by (id, revision): a fresh
    /// `RenderImage` per frame would get a new GPU image every render.
    static NOTIFICATION_IMAGE_CACHE: std::cell::RefCell<
        HashMap<(u32, u64), Arc<gpui::RenderImage>>,
    > = std::cell::RefCell::new(HashMap::new());
}

/// The cached GPU image for a notification's `image-data` pixels, if any.
pub(crate) fn notification_image(
    item: &crate::overlays::NotificationItem,
) -> Option<Arc<gpui::RenderImage>> {
    let image = item.image.as_ref()?;
    let key = (item.id, item.revision);
    NOTIFICATION_IMAGE_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(hit) = cache.get(&key) {
            return Some(hit.clone());
        }
        let buffer = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(
            image.width,
            image.height,
            image.rgba.clone(),
        )?;
        let rendered = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]));
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.insert(key, rendered.clone());
        Some(rendered)
    })
}

/// Thumbnail for a notification: embedded pixels first, then the
/// `image-path` file, then the sender's resolved `app_icon`.
pub(crate) fn notification_thumbnail(
    item: &crate::overlays::NotificationItem,
    size: f32,
) -> Option<gpui::AnyElement> {
    if let Some(image) = notification_image(item) {
        return Some(
            gpui::img(image)
                .size(px(size))
                .rounded(px(6.0))
                .flex_none()
                .into_any_element(),
        );
    }
    let path = item.image_path.as_deref().and_then(|path| {
        let path = std::path::Path::new(path);
        path.is_absolute().then(|| path.to_path_buf())
    });
    let path = path.or_else(|| {
        item.app_icon.as_deref().and_then(|icon| {
            let candidate = std::path::Path::new(icon);
            if candidate.is_absolute() {
                Some(candidate.to_path_buf())
            } else {
                crate::app_icons::resolve(icon)
            }
        })
    })?;
    Some(
        gpui::img(path)
            .size(px(size))
            .rounded(px(6.0))
            .flex_none()
            .into_any_element(),
    )
}

/// Body text with markup styling (bold/italic/underline/links).
///
/// Links are accent-colored and open in the default browser; the parent
/// element supplies size, family and base color. Falls back to plain
/// `body` when the daemon sent no segments.
pub(crate) fn styled_notification_body(
    theme: &CalderaTheme,
    item: &crate::overlays::NotificationItem,
) -> gpui::AnyElement {
    if item.segments.is_empty() {
        return div().child(item.body.clone()).into_any_element();
    }
    let mut plain = String::new();
    let mut highlights: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> = Vec::new();
    let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for segment in &item.segments {
        let range = plain.len()..plain.len() + segment.text.len();
        plain.push_str(&segment.text);
        let is_link = segment.link.is_some();
        if segment.bold || segment.italic || segment.underline || is_link {
            highlights.push((
                range.clone(),
                gpui::HighlightStyle {
                    color: is_link.then(|| gpui::rgb_to_hsla(color(theme.accent))),
                    font_weight: segment.bold.then_some(gpui::FontWeight::BOLD),
                    font_style: segment.italic.then_some(gpui::FontStyle::Italic),
                    underline: (segment.underline || is_link).then(|| gpui::UnderlineStyle {
                        thickness: px(1.0),
                        color: None,
                        wavy: false,
                    }),
                    ..Default::default()
                },
            ));
        }
        if let Some(url) = &segment.link {
            links.push((range, url.clone()));
        }
    }
    let styled = gpui::StyledText::new(plain).with_highlights(highlights);
    if links.is_empty() {
        return styled.into_any_element();
    }
    let ranges: Vec<_> = links.iter().map(|(range, _)| range.clone()).collect();
    let urls: Vec<String> = links.into_iter().map(|(_, url)| url).collect();
    gpui::InteractiveText::new(
        format!("notification-links-{}-{}", item.id, item.revision),
        styled,
    )
    .on_click(ranges, move |index, _window, cx| {
        if let Some(url) = urls.get(index) {
            cx.open_url(url);
        }
    })
    .into_any_element()
}

/// Mirror the daemon's state into the shell: list, unread count, DND, toast.
fn apply_notify_state(model: &Entity<ShellModel>, state: NotifyState, cx: &mut App) {
    model.update(cx, |m, cx| {
        let active: Vec<_> = state.items.iter().filter(|n| n.active).collect();
        m.state.overlays.notifications.items = active.iter().map(|n| notice_item(n)).collect();
        m.state.overlays.notifications.retain_expanded();
        m.state.unread_notifications = state.unread;
        m.state.dnd = state.dnd;
        m.toast = active.iter().find(|n| n.popup).map(|n| notice_item(n));
        cx.notify();
    });
    sync_toast(model, cx);
}

/// Width of a notification toast panel.
const TOAST_WIDTH: f32 = 380.0;

/// Open the toast surface when a popup is pending and the top-right corner is
/// free; an open toast retracts itself once its popup ends.
fn sync_toast(model: &Entity<ShellModel>, cx: &mut App) {
    let (want, window, preview) = {
        let m = model.read(cx);
        let corner_busy = m
            .state
            .active_sheet
            .is_some_and(|sheet| sheet_edge(sheet) == SheetEdge::TopRight);
        (m.toast.is_some() && !corner_busy, m.toast_window, m.preview)
    };
    if let Some(handle) = window {
        let _ = handle.update(cx, |_, _, cx| cx.notify());
        return;
    }
    if !want || preview {
        return;
    }
    let size = drawer_window_size_for(DrawerEdge::TopRight, (TOAST_WIDTH, 96.0));
    let mut options = overlay_window_options(
        LayerNamespaces::POPUP,
        size,
        preview,
        false,
        SheetEdge::TopRight,
        cx,
    );
    options.focus = false;
    let toast_model = model.clone();
    if let Ok(handle) = cx.open_window(options, |_, cx| {
        cx.new(|cx| {
            cx.observe(&toast_model, |_, _, cx| cx.notify()).detach();
            ToastView {
                model: toast_model.clone(),
                shown: None,
                panel_h: 0.0,
                alloc_h: 96.0,
                natural: Default::default(),
                last_tick: None,
            }
        })
    }) {
        model.update(cx, |m, _| m.toast_window = Some(handle));
    }
}

/// A notification toast growing out of the frame's top-right corner.
pub struct ToastView {
    model: Entity<ShellModel>,
    shown: Option<crate::overlays::NotificationItem>,
    panel_h: f32,
    alloc_h: f32,
    natural: Rc<Cell<Option<f32>>>,
    last_tick: Option<Instant>,
}

impl Render for ToastView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let dt = self
            .last_tick
            .replace(now)
            .map(|t| (now - t).as_secs_f32().min(1.0 / 30.0))
            .unwrap_or(1.0 / 144.0);
        let (pending, corner_busy, reduced, surface, theme) = {
            let m = self.model.read(cx);
            let busy = m
                .state
                .active_sheet
                .is_some_and(|sheet| sheet_edge(sheet) == SheetEdge::TopRight);
            (
                m.toast.clone(),
                busy,
                m.state.theme.reduced_effects,
                color(m.state.theme.glass),
                m.state.theme.clone(),
            )
        };
        let closing = pending.is_none() || corner_busy;
        if let Some(item) = pending.filter(|_| !corner_busy) {
            if self.shown.as_ref().map(|s| (s.id, s.revision)) != Some((item.id, item.revision)) {
                self.natural.set(None);
            }
            self.shown = Some(item);
        }
        let Some(item) = self.shown.clone() else {
            window.remove_window();
            self.model.update(cx, |m, _| m.toast_window = None);
            return div().into_any_element();
        };

        let content_h = self.natural.get().unwrap_or(self.alloc_h);
        let target = if closing { 0.0 } else { content_h };
        let stiffness = if reduced {
            f32::INFINITY
        } else if closing {
            26.0
        } else {
            18.0
        };
        self.panel_h = frame::spring_step(self.panel_h, target, dt, stiffness);
        let settled = self.panel_h == target;
        if closing && settled {
            window.remove_window();
            self.model.update(cx, |m, _| m.toast_window = None);
            // A newer popup may have arrived while this one retracted.
            let model = self.model.clone();
            cx.defer(move |cx| sync_toast(&model, cx));
            return div().into_any_element();
        }
        if !settled {
            window.request_animation_frame();
        }
        let alloc = if settled && !closing {
            content_h
        } else {
            self.alloc_h.max(content_h)
        };
        if (alloc - self.alloc_h).abs() > 0.5 {
            self.alloc_h = alloc;
            window.resize(drawer_window_size_for(
                DrawerEdge::TopRight,
                (TOAST_WIDTH, alloc),
            ));
        }

        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let (x0, y0, w, h) = DrawerEdge::TopRight.panel_rect((vw, vh), (TOAST_WIDTH, self.panel_h));
        window.set_input_region(Some(&[gpui::Bounds::new(
            gpui::point(px(x0), px(y0)),
            gpui::size(px(w), px(h.max(1.0))),
        )]));

        let panel_h = self.panel_h;
        let shape = gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                if let Some(path) = frame::drawer_path(
                    bounds,
                    DrawerEdge::TopRight,
                    TOAST_WIDTH,
                    panel_h,
                    frame::SHOULDER,
                ) {
                    window.paint_path(path, surface);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let measured = self.natural.clone();
        let probe = gpui::canvas(
            move |bounds, window, _| {
                let height = f32::from(bounds.size.height).ceil();
                if measured.get().is_none_or(|h| (h - height).abs() > 0.5) {
                    measured.set(Some(height));
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let model_click = self.model.clone();
        let (id, revision) = (item.id, item.revision);
        let body = div()
            .relative()
            .w(px(TOAST_WIDTH))
            .p(px(16.0))
            .flex()
            .gap(px(12.0))
            .font_family(theme.typography.sans)
            .text_color(color(theme.ink))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_click.update(cx, |m, cx| {
                    m.toast = None;
                    cx.notify();
                });
                notify_request(&model_click, NotifyRequest::Dismiss { id, revision }, cx);
                sync_toast(&model_click, cx);
            })
            .child(match notification_thumbnail(&item, 34.0) {
                Some(thumbnail) => thumbnail,
                None => div()
                    .size(px(34.0))
                    .flex_none()
                    .rounded_full()
                    .bg(color(theme.accent_tint))
                    .text_color(color(theme.on_accent_container))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(&theme, icons::MESSAGE, 16.0))
                    .into_any_element(),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(px(theme.typography.micro))
                            .text_color(color(theme.ink_faint))
                            .child(div().truncate().child(item.app.clone()))
                            .child(item.time_label.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(theme.typography.body))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(item.title.clone()),
                    )
                    .when(!item.body.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(theme.typography.caption))
                                .text_color(color(theme.ink_dim))
                                .line_clamp(3)
                                .child(styled_notification_body(&theme, &item)),
                        )
                    }),
            )
            .child(probe);

        let reveal = if content_h > 0.0 {
            (h / content_h).clamp(0.0, 1.0)
        } else {
            1.0
        };
        div()
            .size_full()
            .relative()
            .child(shape)
            .child(
                div()
                    .absolute()
                    .left(px(x0))
                    .top(px(y0))
                    .w(px(w))
                    .h(px(h))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(h - content_h))
                            .opacity(reveal * reveal)
                            .child(body),
                    ),
            )
            .into_any_element()
    }
}

/// Hosts the open sheet as a drawer that grows out of the screen frame.
///
/// The drawer silhouette (panel + concave shoulders) is painted as one path
/// and its size is spring-animated every frame inside a surface that is only
/// resized when the target changes, so the morph never waits on the compositor.
pub struct SheetHostView {
    pub model: Entity<ShellModel>,
    pub focus_handle: FocusHandle,
    /// `HYPRLUME_FRAME_STATS=1`: previous render time, for frame-interval tracing.
    last_render: Option<Instant>,
    /// Sheet being drawn; outlives `active_sheet` while the drawer retracts.
    shown: Option<ActiveSheet>,
    closing: bool,
    /// Natural content height measured during the last prepaint.
    natural: Rc<Cell<Option<f32>>>,
    /// Animated panel size (without shoulders).
    panel: (f32, f32),
    /// Panel size the surface is currently allocated for.
    alloc: (f32, f32),
    last_tick: Option<Instant>,
    input_region: Option<(f32, f32, f32, f32)>,
}

impl SheetHostView {
    fn new(model: Entity<ShellModel>, focus_handle: FocusHandle, sheet: ActiveSheet) -> Self {
        let dims = sheet_dimensions(sheet);
        let (w, h) = (f32::from(dims.width), f32::from(dims.height));
        Self {
            model,
            focus_handle,
            last_render: None,
            shown: Some(sheet),
            closing: false,
            natural: Default::default(),
            panel: (w, 0.0),
            alloc: (w, h),
            last_tick: None,
            input_region: None,
        }
    }
}

/// Surface size for a drawer whose panel is allocated `panel`.
fn drawer_window_size(sheet: ActiveSheet, panel: (f32, f32)) -> gpui::Size<gpui::Pixels> {
    drawer_window_size_for(drawer_edge(sheet), panel)
}

fn drawer_window_size_for(edge: DrawerEdge, panel: (f32, f32)) -> gpui::Size<gpui::Pixels> {
    let (sx, sy) = edge.shoulder_extent(frame::SHOULDER);
    gpui::size(px(panel.0 + sx), px(panel.1 + sy))
}

fn drawer_edge(sheet: ActiveSheet) -> DrawerEdge {
    match sheet_edge(sheet) {
        SheetEdge::Top => DrawerEdge::Top,
        SheetEdge::TopRight => DrawerEdge::TopRight,
        SheetEdge::TopLeft => DrawerEdge::TopLeft,
        SheetEdge::Bottom => DrawerEdge::Bottom,
    }
}

fn frame_stats_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("HYPRLUME_FRAME_STATS").is_some())
}

impl Focusable for SheetHostView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SheetHostView {
    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        // While the quick-notes card is editing, Esc just finishes editing
        // instead of closing the drawer (the save debounce still flushes).
        let notes_editing = matches!(
            self.model.read(cx).state.active_sheet,
            Some(ActiveSheet::Dashboard(_))
        ) && self.model.read(cx).state.notes.editing;
        if key == "escape" && notes_editing {
            let model = self.model.clone();
            self.model.update(cx, |m, cx| {
                m.state.notes.set_editing(false);
                cx.notify();
            });
            gpui_overlays::schedule_notes_save(&model, cx);
            return;
        }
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
                    maybe_refresh_file_search(&self.model, cx);
                }
                "enter" => {
                    let chosen = {
                        let state = &self.model.read(cx).state;
                        state.launcher.selected_item(&state.comp)
                    };
                    if let Some(item) = chosen {
                        activate_launcher_item(&self.model, item, cx);
                    }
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
                                maybe_refresh_file_search(&self.model, cx);
                            }
                        }
                    }
                }
            },
            Some(ActiveSheet::Dashboard(tab)) => {
                if self.model.read(cx).state.notes.editing {
                    // Keys go to the scratchpad, not tab navigation.
                    let model = self.model.clone();
                    let changed = self.model.update(cx, |m, cx| {
                        let notes = &mut m.state.notes;
                        let changed = match key {
                            "backspace" => notes.backspace(),
                            "enter" => {
                                notes.insert_newline();
                                true
                            }
                            _ => {
                                let mods = &event.keystroke.modifiers;
                                match event.keystroke.key_char.as_deref() {
                                    Some(ch)
                                        if !mods.control
                                            && !mods.alt
                                            && !mods.platform
                                            && !ch.is_empty()
                                            && !ch.chars().any(char::is_control) =>
                                    {
                                        notes.push_str(ch);
                                        true
                                    }
                                    _ => false,
                                }
                            }
                        };
                        if changed {
                            cx.notify();
                        }
                        changed
                    });
                    if changed {
                        gpui_overlays::schedule_notes_save(&model, cx);
                    }
                    return;
                }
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
                    "5" => Some(DashboardTab::Weather),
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if frame_stats_enabled() {
            if let Some(last) = self.last_render.replace(now) {
                tracing::info!(target: "hyprlume_shell::perf", dt_ms = (now - last).as_secs_f64() * 1000.0, "sheet frame");
            }
        }
        if let Some(at) = self.model.read(cx).sheet_requested_at {
            tracing::info!(target: "hyprlume_shell::perf", ms = at.elapsed().as_secs_f64() * 1000.0, "sheet first render");
            self.model.update(cx, |m, _| m.sheet_requested_at = None);
        }
        let dt = self
            .last_tick
            .replace(now)
            .map(|t| (now - t).as_secs_f32().min(1.0 / 30.0))
            .unwrap_or(1.0 / 144.0);

        let (active, reduced_effects, surface, bar_height) = {
            let state = &self.model.read(cx).state;
            (
                state.active_sheet,
                state.theme.reduced_effects,
                color(state.theme.glass),
                state.theme.metrics.bar_height,
            )
        };
        match active {
            Some(sheet) => {
                if self.shown != Some(sheet) {
                    self.natural.set(None);
                }
                self.shown = Some(sheet);
                self.closing = false;
            }
            None => self.closing = true,
        }
        let Some(sheet) = self.shown else {
            return div().into_any_element();
        };
        let edge = drawer_edge(sheet);
        let dims = sheet_dimensions(sheet);
        let target_w = f32::from(dims.width);
        let screen_h = window
            .display(cx)
            .map(|d| f32::from(d.bounds().size.height))
            .unwrap_or(1080.0);
        let max_h = screen_h - bar_height - frame::THICKNESS * 2.0 - frame::SHOULDER;
        let content_h = self
            .natural
            .get()
            .unwrap_or(f32::from(dims.height))
            .min(max_h);
        let target_h = if self.closing { 0.0 } else { content_h };

        // Springs: opening eases out over ~200 ms, closing is a little quicker.
        let stiffness = if reduced_effects {
            f32::INFINITY
        } else if self.closing {
            26.0
        } else {
            18.0
        };
        self.panel.0 = frame::spring_step(self.panel.0, target_w, dt, stiffness);
        self.panel.1 = frame::spring_step(self.panel.1, target_h, dt, stiffness);
        let settled = self.panel == (target_w, target_h);

        if self.closing && settled {
            window.remove_window();
            self.model.update(cx, |m, _| {
                if m.state.active_sheet.is_none() {
                    m.sheet_window = None;
                }
            });
            return div().into_any_element();
        }
        let spectrum_live = sheet == ActiveSheet::Dashboard(DashboardTab::Media)
            && self.model.read(cx).visualizer.is_some();
        if !settled || spectrum_live {
            window.request_animation_frame();
        }

        // Grow the surface at once when needed, shrink it only once settled.
        let goal = (target_w, content_h);
        let alloc = if settled {
            goal
        } else {
            (self.alloc.0.max(goal.0), self.alloc.1.max(goal.1))
        };
        if alloc != self.alloc {
            if frame_stats_enabled() {
                tracing::info!(target: "hyprlume_shell::perf", ?sheet, settled, from = ?self.alloc, to = ?alloc, "sheet resize");
            }
            self.alloc = alloc;
            window.resize(drawer_window_size(sheet, alloc));
        }

        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let (x0, y0, w, h) = edge.panel_rect((vw, vh), self.panel);
        let region = (x0, y0, w, h);
        if self.input_region != Some(region) {
            self.input_region = Some(region);
            window.set_input_region(Some(&[gpui::Bounds::new(
                gpui::point(px(x0), px(y0)),
                gpui::size(px(w.max(1.0)), px(h.max(1.0))),
            )]));
        }

        let content = match sheet {
            ActiveSheet::Atlas => div(),
            ActiveSheet::Launcher(_) => render_launcher(&self.model, cx),
            ActiveSheet::QuickSettings => crate::control_center::render(&self.model, cx),
            ActiveSheet::Dashboard(tab) => gpui_overlays::render_dashboard(&self.model, tab, cx),
            ActiveSheet::Sound => gpui_overlays::render_sound(&self.model, cx),
            ActiveSheet::Connections => gpui_overlays::render_connections(&self.model, cx),
            ActiveSheet::Notifications => gpui_overlays::render_notifications(&self.model, cx),
            ActiveSheet::Power => gpui_overlays::render_power(&self.model, cx),
            ActiveSheet::Tools => gpui_overlays::render_tools(&self.model, cx),
            ActiveSheet::Tray => gpui_overlays::render_tray(&self.model, cx),
            ActiveSheet::Settings => gpui_overlays::render_settings(&self.model, cx),
            ActiveSheet::Wallpaper => gpui_overlays::render_wallpaper(&self.model, cx),
            ActiveSheet::Setup => gpui_overlays::render_setup(&self.model, cx),
            ActiveSheet::WindowMenu => gpui_overlays::render_window_menu(&self.model, cx),
        };

        let measured = self.natural.clone();
        let probe = gpui::canvas(
            move |bounds, window, _| {
                let height = f32::from(bounds.size.height).ceil();
                if measured.get().is_none_or(|h| (h - height).abs() > 0.5) {
                    measured.set(Some(height));
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let (panel_w, panel_h) = self.panel;
        let shape = gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                if let Some(path) =
                    frame::drawer_path(bounds, edge, panel_w, panel_h, frame::SHOULDER)
                {
                    window.paint_path(path, surface);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        // Content rides on the panel's moving edge and fades in as it grows.
        let reveal = if content_h > 0.0 {
            (h / content_h).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let content_top = match edge {
            DrawerEdge::Top | DrawerEdge::TopRight | DrawerEdge::TopLeft => h - content_h,
            DrawerEdge::Bottom => 0.0,
        };
        let clip = div()
            .absolute()
            .left(px(x0))
            .top(px(y0))
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(content_top))
                    .w(px(target_w))
                    // Medium is the base weight for every sheet: regular Inter
                    // reads thin on the dark surfaces.
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .opacity(reveal * reveal)
                    .child(content)
                    .child(probe),
            );

        div()
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(shape)
            .child(clip)
            .into_any_element()
    }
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

/// Spotlight-grade Floating Command Lens for Apps & live Windows.
/// Leading visual for a launcher row: the app's themed icon, else a glyph.
fn launcher_row_icon(theme: &CalderaTheme, item: &LauncherItem, active: bool) -> gpui::AnyElement {
    if let LauncherItem::Emoji { glyph, .. } = item {
        // Glyphs need a color emoji face; the UI sans has no color emoji and
        // would fall back to monochrome/missing glyphs.
        return div()
            .size(px(36.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .font_family("Noto Color Emoji")
            .text_size(px(24.0))
            .child(glyph.clone())
            .into_any_element();
    }
    if let LauncherItem::Keybind { keys, .. } = item {
        // Keycap chips for the combo, in place of the row icon.
        let mut chips = div().flex().items_center().gap(px(4.0)).flex_none();
        for label in keys {
            chips = chips.child(
                div()
                    .h(px(22.0))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.0))
                    .bg(color(if active {
                        theme.control_hover
                    } else {
                        theme.control
                    }))
                    .border_1()
                    .border_color(color(theme.divider))
                    .text_size(px(theme.typography.micro))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(color(if active { theme.ink } else { theme.ink_dim }))
                    .child(label.clone()),
            );
        }
        return chips.into_any_element();
    }
    let path = match item {
        LauncherItem::App {
            icon: Some(name), ..
        } => crate::app_icons::resolve(name),
        LauncherItem::AppAction {
            icon: Some(name), ..
        } => crate::app_icons::resolve(name),
        LauncherItem::Command {
            command: LauncherCommand::SetWallpaper(path),
            ..
        } => {
            return gpui::img(path.clone())
                .w(px(44.0))
                .h(px(28.0))
                .rounded(px(6.0))
                .flex_none()
                .into_any_element();
        }
        _ => None,
    };
    match path {
        Some(path) => gpui::img(path)
            .size(px(28.0))
            .flex_none()
            .into_any_element(),
        None => div()
            .size(px(28.0))
            .flex_none()
            .rounded(px(7.0))
            .bg(color(if active {
                RgbaHex::rgb(0xffffff).with_alpha(0x33)
            } else {
                theme.control
            }))
            .text_color(color(theme.ink))
            .child(icon(
                theme,
                match item {
                    LauncherItem::Window { .. } => icons::APP_WINDOW,
                    LauncherItem::Command { glyph, .. } => glyph,
                    LauncherItem::App { .. } => icons::TERMINAL,
                    LauncherItem::AppAction { .. } => icons::ENTER,
                    // Unreachable: handled by the early returns above.
                    LauncherItem::Emoji { .. } => icons::SEARCH,
                    LauncherItem::Keybind { .. } => icons::KEYBOARD,
                },
                15.0,
            ))
            .flex()
            .items_center()
            .justify_center()
            .into_any_element(),
    }
}

fn render_launcher(model: &Entity<ShellModel>, cx: &mut Context<SheetHostView>) -> gpui::Div {
    let state = &model.read(cx).state;
    let theme = &state.theme;
    let items = state.launcher.results(&state.comp);
    let mode = state.launcher.mode;

    let mut list = div().flex().flex_col().gap(px(2.0)).w_full();
    for (idx, item) in items.iter().take(LauncherState::VISIBLE_ROWS).enumerate() {
        let active = idx == state.launcher.selected;
        let model_item = model.clone();
        let chosen = item.clone();
        let mut row = div()
            .h(px(46.0))
            .px(px(10.0))
            .rounded(px(10.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_item.update(cx, |m, _| m.state.launcher.selected = idx);
                activate_launcher_item(&model_item, chosen.clone(), cx);
            })
            .child(launcher_row_icon(theme, item, active))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(theme.typography.body + 1.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color(if active {
                                theme.on_accent_container
                            } else {
                                theme.ink
                            }))
                            .truncate()
                            .child(item.title().to_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(theme.typography.caption))
                            .text_color(if active {
                                fade(theme.on_accent_container, 0.75)
                            } else {
                                color(theme.ink_faint)
                            })
                            .truncate()
                            .child(item.subtitle().to_owned()),
                    ),
            );
        row = if active {
            // Tonal highlight, not the solid accent: a full mint bar shouted
            // and its text was hard to read.
            row.bg(color(theme.accent_tint)).child(
                div()
                    .text_color(color(theme.accent))
                    .child(icon(theme, icons::ENTER, 14.0)),
            )
        } else {
            row.hover(|s| s.bg(color(theme.control)))
        };
        list = list.child(row);
    }
    if items.is_empty() {
        list = list.child(
            div()
                .h(px(92.0))
                .flex()
                .items_center()
                .justify_center()
                .text_color(color(theme.ink_faint))
                .child(if state.launcher.query.is_empty() {
                    "Type to search · : emoji · ? keybindings · > commands · ! run · / files"
                        .to_owned()
                } else {
                    format!("No results for “{}”", state.launcher.query)
                }),
        );
    }

    let model_close = model.clone();
    let query_empty = state.launcher.query.is_empty();
    let mode_tabs = segmented_glass_tabs(
        theme,
        &["Apps", "Windows"],
        usize::from(mode == LauncherMode::Windows),
        {
            let model = model.clone();
            move |index, cx| {
                model.update(cx, |m, cx| {
                    m.state.launcher.open_mode(if index == 0 {
                        LauncherMode::Apps
                    } else {
                        LauncherMode::Windows
                    });
                    cx.notify();
                });
            }
        },
    );

    let search = div()
        .h(px(52.0))
        .px(px(16.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .text_color(color(theme.ink_dim))
                .child(icon(theme, icons::SEARCH, 18.0)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .text_size(px(theme.typography.headline - 2.0))
                .text_color(color(if query_empty {
                    theme.ink_faint
                } else {
                    theme.ink
                }))
                .child(div().truncate().child(if query_empty {
                    match mode {
                        LauncherMode::Apps => "Search apps".to_owned(),
                        LauncherMode::Windows => "Search open windows".to_owned(),
                    }
                } else {
                    state.launcher.query.clone()
                }))
                .child(
                    div()
                        .ml(px(1.0))
                        .w(px(2.0))
                        .h(px(22.0))
                        .rounded_full()
                        .bg(color(theme.accent)),
                ),
        )
        .child(mode_tabs)
        .child(
            icon_button(theme, icons::X).on_mouse_down(MouseButton::Left, move |_, _, cx| {
                model_close.update(cx, |m, cx| {
                    m.state.close_all_sheets();
                    cx.notify();
                });
                ShellModel::sync_sheet_window(&model_close, cx);
            }),
        );

    let hint = |keys: &'static str, label: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(
                div()
                    .px(px(5.0))
                    .h(px(18.0))
                    .flex()
                    .items_center()
                    .rounded(px(5.0))
                    .bg(color(theme.control))
                    .text_color(color(theme.ink_dim))
                    .child(keys),
            )
            .child(label)
    };

    glass_surface(theme)
        .flex()
        .flex_col()
        .child(search)
        .child(section_divider(theme))
        .child(div().p(px(6.0)).child(list))
        .child(section_divider(theme))
        .child(
            div()
                .h(px(34.0))
                .px(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(theme.typography.micro))
                .text_color(color(theme.ink_faint))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .child(hint("↑↓", "Navigate"))
                        .child(hint("Tab", "Apps / Windows"))
                        .child(hint("↵", "Open")),
                )
                .child(div().child(": emoji · ? keys · > commands · ! run · / files"))
                .child(hint("Esc", "Close")),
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
        // Layer-shell surfaces are never "active" in GPUI's sense, and GPUI's
        // default caps inactive windows at ~30 fps: shell animations ran at
        // 27 fps on a 144 Hz panel. Draw at the compositor's full rate.
        inactive_frame_interval: None,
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
                        SheetEdge::TopRight => {
                            gpui::layer_shell::Anchor::TOP | gpui::layer_shell::Anchor::RIGHT
                        }
                        SheetEdge::TopLeft => {
                            gpui::layer_shell::Anchor::TOP | gpui::layer_shell::Anchor::LEFT
                        }
                        SheetEdge::Bottom => gpui::layer_shell::Anchor::BOTTOM,
                    },
                    // Flush against the bar and the frame edges, so the
                    // drawer's shoulders join them seamlessly.
                    margin: Some(match edge {
                        SheetEdge::Top => (px(0.0), px(0.0), px(0.0), px(0.0)),
                        SheetEdge::TopRight => (px(0.0), px(frame::THICKNESS), px(0.0), px(0.0)),
                        SheetEdge::TopLeft => (px(0.0), px(0.0), px(0.0), px(frame::THICKNESS)),
                        SheetEdge::Bottom => (px(0.0), px(0.0), px(frame::THICKNESS), px(0.0)),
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

/// Start an async `/` file search when the query changed and no search for
/// it is already running. Recent files render synchronously meanwhile;
/// stale completions are discarded via the `file_search_for` guard.
fn maybe_refresh_file_search(model: &Entity<ShellModel>, cx: &mut App) {
    let snapshot = model.update(cx, |m, _| {
        if m.state.demo {
            return None;
        }
        let launcher = &mut m.state.launcher;
        let query = launcher.query.clone();
        let stripped = query.strip_prefix('/');
        stripped?;
        let rest = stripped.unwrap().to_owned();
        if launcher.file_search_for == query {
            return None;
        }
        launcher.file_search_for = query.clone();
        Some((query, rest, launcher.recent_files.clone()))
    });
    let Some((query, rest, recent)) = snapshot else {
        return;
    };
    let model = model.clone();
    cx.spawn(async move |cx| {
        let hits = cx
            .background_executor()
            .spawn(async move {
                crate::filesearch::search_files(&rest, &recent, crate::filesearch::SEARCH_LIMIT)
            })
            .await;
        cx.update(|cx| {
            model.update(cx, |m, cx| {
                if m.state.launcher.file_search_for == query {
                    m.state.launcher.file_hits = hits;
                    m.state.launcher.file_hits_for = query;
                    cx.notify();
                }
            });
        });
    })
    .detach();
}

/// Run the chosen launcher row: launch, focus, or a `>` command.
fn activate_launcher_item(model: &Entity<ShellModel>, item: LauncherItem, cx: &mut App) {
    let demo = model.read(cx).state.demo;
    match item {
        // Cheat-sheet rows are informational: keep the sheet open.
        LauncherItem::Keybind { .. } => {
            model.update(cx, |_, cx| {
                cx.notify();
            });
            return;
        }
        LauncherItem::Command {
            command: LauncherCommand::Complete(query),
            ..
        } => {
            model.update(cx, |m, cx| {
                m.state.launcher.set_query(query);
                cx.notify();
            });
            return;
        }
        LauncherItem::Command {
            command: LauncherCommand::Power(action),
            ..
        } => {
            model.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Power);
                m.state.overlays.power.pending_confirm = Some(action);
                cx.notify();
            });
        }
        LauncherItem::Command {
            command: LauncherCommand::WorkspaceName { name, workspace },
            ..
        } => {
            model.update(cx, |m, cx| {
                m.state.close_all_sheets();
                cx.notify();
            });
            if !demo {
                let action = match name {
                    Some(name) => CompAction::SetWorkspaceName { name, workspace },
                    None => CompAction::UnsetWorkspaceName {
                        reference: workspace,
                    },
                };
                send_compositor_action(action);
            }
        }
        LauncherItem::Command {
            command: LauncherCommand::OpenSettings,
            ..
        } => {
            model.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Settings);
                cx.notify();
            });
        }
        LauncherItem::Command {
            command: LauncherCommand::OpenSheet(sheet),
            ..
        } => {
            model.update(cx, |m, cx| {
                m.state.open_sheet(sheet);
                cx.notify();
            });
        }
        LauncherItem::Command {
            command: LauncherCommand::OpenWallpaperPicker,
            ..
        } => {
            model.update(cx, |m, cx| {
                m.state.open_sheet(ActiveSheet::Wallpaper);
                cx.notify();
            });
        }
        other => {
            model.update(cx, |m, cx| {
                m.state.close_all_sheets();
                cx.notify();
            });
            match other {
                _ if demo => {}
                LauncherItem::Window { id, .. } => {
                    send_compositor_action(CompAction::FocusWindow { id });
                }
                LauncherItem::App { id, .. } => {
                    launch_app_by_id(model, &id, cx);
                    record_launch(model, &id, cx);
                }
                LauncherItem::AppAction {
                    app_id, action_id, ..
                } => {
                    launch_app_action_by_id(model, &app_id, &action_id, cx);
                    record_launch(model, &app_id, cx);
                }
                LauncherItem::Emoji { glyph, .. } => {
                    record_emoji(model, &glyph, cx);
                    let shown = glyph.clone();
                    gpui_overlays::spawn_backend(
                        model.clone(),
                        cx,
                        move || crate::backends::write_clipboard(&glyph),
                        move |_, result| {
                            Some(match result {
                                Ok(()) => OsdFeedback::show("Copied", shown, "clip", None),
                                Err(error) => OsdFeedback::show("Copy failed", error, "clip", None),
                            })
                        },
                    );
                }
                LauncherItem::Command {
                    command: LauncherCommand::Copy(text),
                    ..
                } => {
                    let shown = text.clone();
                    gpui_overlays::spawn_backend(
                        model.clone(),
                        cx,
                        move || crate::backends::write_clipboard(&text),
                        move |_, result| {
                            Some(match result {
                                Ok(()) => OsdFeedback::show("Copied", shown, "clip", None),
                                Err(error) => OsdFeedback::show("Copy failed", error, "clip", None),
                            })
                        },
                    );
                }
                LauncherItem::Command {
                    command: LauncherCommand::RunShell(command),
                    ..
                } => {
                    let mut cmd = std::process::Command::new("sh");
                    cmd.arg("-c").arg(&command);
                    if let Err(error) = hyprlume_services::process::spawn_reaped(&mut cmd) {
                        tracing::warn!(%error, %command, "could not run shell command");
                    }
                }
                LauncherItem::Command {
                    command: LauncherCommand::RunShellInTerminal(command),
                    ..
                } => {
                    let terminal = std::env::var("TERMINAL").ok();
                    let argv = hyprlume_services::desktop::terminal_argv(
                        terminal.as_deref(),
                        &["sh".to_owned(), "-c".to_owned(), command.clone()],
                    );
                    if let Some((program, args)) = argv.split_first() {
                        let mut cmd = std::process::Command::new(program);
                        cmd.args(args);
                        if let Err(error) = hyprlume_services::process::spawn_reaped(&mut cmd) {
                            tracing::warn!(%error, %command, "could not run shell command in terminal");
                        }
                    }
                }
                LauncherItem::Command {
                    command: LauncherCommand::OpenUrl(url),
                    ..
                } => {
                    let mut cmd = std::process::Command::new("xdg-open");
                    cmd.arg(&url);
                    if let Err(error) = hyprlume_services::process::spawn_reaped(&mut cmd) {
                        tracing::warn!(%error, %url, "could not open URL");
                    }
                }
                LauncherItem::Command {
                    command: LauncherCommand::OpenFile(path),
                    ..
                } => {
                    let mut cmd = std::process::Command::new("xdg-open");
                    cmd.arg(&path);
                    if let Err(error) = hyprlume_services::process::spawn_reaped(&mut cmd) {
                        tracing::warn!(%error, path = %path.display(), "could not open file");
                    }
                }
                LauncherItem::Command {
                    command: LauncherCommand::PickColour,
                    ..
                } => {
                    let mut cmd = std::process::Command::new("hyprpicker");
                    cmd.arg("-a");
                    if let Err(error) = hyprlume_services::process::spawn_reaped(&mut cmd) {
                        tracing::warn!(%error, "could not start hyprpicker");
                        ShellModel::show_osd(
                            model,
                            OsdFeedback::show(
                                "Colour picker unavailable",
                                "Install hyprpicker to pick colours",
                                "settings",
                                None,
                            ),
                            cx,
                        );
                    }
                }
                LauncherItem::Command {
                    command: LauncherCommand::CopyClipboard(entry),
                    ..
                } => {
                    let shown = entry.title();
                    gpui_overlays::spawn_backend(
                        model.clone(),
                        cx,
                        move || match &entry.text {
                            Some(text) => crate::backends::write_clipboard(text),
                            None => crate::backends::write_clipboard_image(&entry.image_bytes),
                        },
                        move |_, result| {
                            Some(match result {
                                Ok(()) => OsdFeedback::show("Copied", shown, "clip", None),
                                Err(error) => OsdFeedback::show("Copy failed", error, "clip", None),
                            })
                        },
                    );
                }
                LauncherItem::Command {
                    command: LauncherCommand::SetWallpaper(path),
                    ..
                } => set_wallpaper(model, path.display().to_string(), true, cx),
                // Handled by the early return above; kept for exhaustiveness.
                LauncherItem::Keybind { .. } => {}
                LauncherItem::Command { .. } => {}
            }
        }
    }
    ShellModel::sync_sheet_window(model, cx);
}

/// Show `path`, regenerate the color scheme from it and (when `persist`)
/// save it as the configured wallpaper. Decoding runs off the UI thread.
pub(crate) fn set_wallpaper(model: &Entity<ShellModel>, path: String, persist: bool, cx: &mut App) {
    let model = model.clone();
    cx.spawn(async move |cx| {
        let task_path = path.clone();
        let result = cx
            .background_executor()
            .spawn(async move {
                crate::backends::apply_wallpaper(&task_path)?;
                if persist {
                    crate::backends::persist_wallpaper(&task_path)?;
                }
                Ok::<_, String>(hyprlume_ui::palette::seed_from_image(std::path::Path::new(
                    &task_path,
                )))
            })
            .await;
        cx.update(|cx| match result {
            Ok(seed) => {
                if let Some(seed) = seed {
                    hyprlume_ui::palette::set_wallpaper_seed(seed);
                }
                model.update(cx, |m, cx| {
                    m.wallpaper = path;
                    m.wallpaper_rotated_at = Some(Instant::now());
                    m.state.refresh_theme();
                    cx.notify();
                });
                // Regenerate the exported app themes for the new palette.
                let (demo, enabled, theme) = {
                    let m = model.read(cx);
                    (
                        m.state.demo,
                        m.state.export_app_theme,
                        m.state.theme.clone(),
                    )
                };
                if !demo && enabled {
                    cx.spawn(async move |cx| {
                        let result = cx
                            .background_executor()
                            .spawn(async move { crate::theme_export::export_all(&theme) })
                            .await;
                        if let Err(error) = result {
                            tracing::warn!("app theme export: {error}");
                        }
                    })
                    .detach();
                }
            }
            Err(error) => {
                ShellModel::show_osd(
                    &model,
                    OsdFeedback::show("Wallpaper not set", error, "settings", None),
                    cx,
                );
            }
        });
    })
    .detach();
}

/// Launch an indexed app through its parsed `.desktop` Exec line, falling back
/// to `gtk-launch` when the entry vanished from the index.
/// Remember the launch for ranking and persist it off the UI thread.
fn record_launch(model: &Entity<ShellModel>, id: &str, cx: &mut App) {
    let snapshot = model.update(cx, |m, _| {
        m.state
            .launcher
            .history
            .record(id, crate::launch_history::now_secs());
        (!m.state.demo).then(|| m.state.launcher.history.clone())
    });
    if let Some(history) = snapshot {
        cx.background_executor()
            .spawn(async move {
                if let Err(error) = history.save() {
                    tracing::warn!(%error, "could not save launch history");
                }
            })
            .detach();
    }
}

/// Remember a copied emoji for the `:` picker and persist it off the UI thread.
fn record_emoji(model: &Entity<ShellModel>, glyph: &str, cx: &mut App) {
    let snapshot = model.update(cx, |m, _| {
        m.state.launcher.emoji_history.record(glyph);
        (!m.state.demo).then(|| m.state.launcher.emoji_history.clone())
    });
    if let Some(history) = snapshot {
        cx.background_executor()
            .spawn(async move {
                if let Err(error) = history.save() {
                    tracing::warn!(%error, "could not save emoji history");
                }
            })
            .detach();
    }
}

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
            let _ = hyprlume_services::process::spawn_reaped(
                std::process::Command::new("gtk-launch").arg(id),
            );
        }
    }
}

/// Run a `[Desktop Action]`'s Exec (field codes stripped) detached.
fn launch_app_action_by_id(model: &Entity<ShellModel>, app_id: &str, action_id: &str, cx: &App) {
    let action = model
        .read(cx)
        .state
        .launcher
        .apps
        .iter()
        .find(|app| app.id == app_id)
        .and_then(|app| app.actions.iter().find(|a| a.id == action_id).cloned());
    match action {
        Some(action) => {
            if let Err(error) = hyprlume_services::desktop::spawn_desktop_action(&action) {
                tracing::warn!(%error, %app_id, %action_id, "could not run desktop action");
            }
        }
        None => {
            tracing::warn!(%app_id, %action_id, "desktop action vanished from the index");
        }
    }
}

/// Toggle the drop-down quick terminal (#7) from the running shell's
/// compositor snapshot. Demo mode never spawns a real terminal.
fn toggle_quick_terminal(model: &Entity<ShellModel>, cx: &mut App) {
    let (demo, decision) = model.update(cx, |m, cx| {
        let decision = crate::quick_terminal::decide(&m.state.comp);
        cx.notify();
        (m.state.demo, decision)
    });
    if demo {
        return;
    }
    match decision {
        crate::quick_terminal::QuickTermDecision::Spawn => {
            let Some(argv) = crate::quick_terminal::quick_terminal_argv_from_env() else {
                tracing::warn!("no terminal emulator found for the quick terminal");
                return;
            };
            let Some((program, args)) = argv.split_first() else {
                return;
            };
            if let Err(error) = hyprlume_services::process::spawn_reaped(
                std::process::Command::new(program).args(args),
            ) {
                tracing::warn!(%error, %program, "could not spawn quick terminal");
            }
        }
        crate::quick_terminal::QuickTermDecision::Act(actions) => {
            for action in actions {
                send_compositor_action(action);
            }
        }
    }
}

pub(crate) fn send_compositor_action(action: CompAction) {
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
    wallpaper: String,
) -> anyhow::Result<()> {
    let demo = state.demo;
    let bar_height = state.theme.metrics.bar_height;

    // Session restore (#56): relaunch the saved apps once per
    // (app, workspace) pair and remember the placements so each window is
    // moved home as it appears. The session file is tiny; loading it here
    // matches the launch-history load in `ShellState::new`.
    let mut state = state;
    if !demo && !preview && state.session_restore {
        if let Some(saved) = crate::session::load_from(&crate::session::session_path()) {
            let launches = crate::session::plan_launches(&saved.windows, &state.launcher.apps);
            for launch in &launches {
                match state
                    .launcher
                    .apps
                    .iter()
                    .find(|app| app.id == launch.desktop_id)
                {
                    Some(app) => {
                        if let Err(error) = hyprlume_services::desktop::spawn_desktop_app(app) {
                            tracing::warn!(%error, desktop_id = %launch.desktop_id, "session restore launch failed");
                        }
                    }
                    None => {
                        tracing::warn!(desktop_id = %launch.desktop_id, "session restore app vanished from the index")
                    }
                }
            }
            state.session_pending = saved.windows;
        }
    }

    gpui_platform::application().run(move |cx: &mut App| {
        // Register bundled Instrument Serif so editorial sheet headings render crisply.
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(INSTRUMENT_SERIF_TTF),
            Cow::Borrowed(LUCIDE_TTF),
        ]);

        let osd_active = Arc::new(AtomicBool::new(state.osd.is_some()));
        let weather_config = state.weather_config.clone();
        let calendar_sources = state.calendar_sources.clone();
        let (bar_wants, bar_wants_rx) = tokio::sync::watch::channel(state.bar_wants());
        let model = cx.new(|_| ShellModel {
            state,
            preview,
            sheet_window: None,
            osd_active: osd_active.clone(),
            sheet_requested_at: None,
            wallpaper,
            wallpaper_candidates: Vec::new(),
            wallpaper_thumbs: std::collections::BTreeMap::new(),
            wallpaper_loading: false,
            wallpaper_rotated_at: None,
            notifications: None,
            toast: None,
            toast_window: None,
            visualizer: None,
            bar_wants,
            night_light_child: None,
            keep_awake_child: None,
        });

        // Bar modules: fast readings (graphs, privacy, Caps Lock) and the
        // hourly updates check. Both idle while their modules are hidden.
        if !demo && !preview {
            let mut readings = crate::bar_status::spawn_worker(bar_wants_rx.clone());
            let status_model = model.clone();
            cx.spawn(async move |cx| {
                let mut prev_status: Option<crate::bar_status::BarStatus> = None;
                while let Some(status) = unbudgeted(readings.recv()).await {
                    // Hardware-state OSDs (#54): Caps Lock, mic mute and
                    // keyboard backlight transitions flash the center pill.
                    let events = prev_status
                        .as_ref()
                        .map(|prev| crate::bar_status::osd_events(prev, &status))
                        .unwrap_or_default();
                    prev_status = Some(status.clone());
                    cx.update(|cx| {
                        status_model.update(cx, |m, cx| {
                            m.state.bar_status = status;
                            cx.notify();
                        });
                        for event in events {
                            let feedback = match event {
                                crate::bar_status::OsdEvent::CapsLock(on) => OsdFeedback::show(
                                    "Caps Lock",
                                    if on { "On" } else { "Off" },
                                    "caps_lock",
                                    None,
                                ),
                                crate::bar_status::OsdEvent::MicMuted(muted) => OsdFeedback::show(
                                    "Microphone",
                                    if muted { "Muted" } else { "Unmuted" },
                                    if muted { "mic_muted" } else { "mic" },
                                    None,
                                ),
                                crate::bar_status::OsdEvent::KbdBacklight(pct) => {
                                    OsdFeedback::show(
                                        "Keyboard backlight",
                                        format!("{pct}%"),
                                        "kbd_backlight",
                                        Some(pct),
                                    )
                                }
                            };
                            ShellModel::show_osd(&status_model, feedback, cx);
                        }
                    });
                }
            })
            .detach();
            let mut updates = crate::updates::spawn_worker(bar_wants_rx);
            let updates_model = model.clone();
            cx.spawn(async move |cx| {
                while let Some(count) = unbudgeted(updates.recv()).await {
                    cx.update(|cx| {
                        updates_model.update(cx, |m, cx| {
                            m.state.updates = count;
                            cx.notify();
                        })
                    });
                }
            })
            .detach();

            // Weather tab: 30-minute Open-Meteo polls, only when a location
            // is configured. The city (if any) is geocoded once by the worker.
            if weather_config.is_configured() {
                let mut forecasts = crate::weather::spawn_worker(weather_config);
                let weather_model = model.clone();
                cx.spawn(async move |cx| {
                    while let Some(snapshot) = unbudgeted(forecasts.recv()).await {
                        cx.update(|cx| {
                            weather_model.update(cx, |m, cx| {
                                m.state.weather = Some(snapshot);
                                cx.notify();
                            })
                        });
                    }
                })
                .detach();
            }

            // Calendar events under the Dashboard calendar: reload the
            // configured .ics files/URLs every 30 minutes, wake only on change.
            if !calendar_sources.is_empty() {
                let mut loads = crate::calendar::spawn_worker(calendar_sources);
                let calendar_model = model.clone();
                cx.spawn(async move |cx| {
                    while let Some(events) = unbudgeted(loads.recv()).await {
                        cx.update(|cx| {
                            calendar_model.update(cx, |m, cx| {
                                m.state.calendar_events = events;
                                cx.notify();
                            })
                        });
                    }
                })
                .detach();
            }
        } else {
            drop(bar_wants_rx);
        }

        // Top bar (`hyprlume-bar`): flush full-width top edge of the frame;
        // reserves its height so windows tile below it.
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
            // Never focused, so it would be capped at ~30 fps otherwise.
            inactive_frame_interval: None,
            kind: if preview {
                WindowKind::Normal
            } else {
                #[cfg(target_os = "linux")]
                {
                    WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
                        namespace: LayerNamespaces::BAR.to_owned(),
                        layer: gpui::layer_shell::Layer::Top,
                        anchor: gpui::layer_shell::Anchor::LEFT
                            | gpui::layer_shell::Anchor::TOP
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
                BarView {
                    model: observed,
                    ws_edges: None,
                    last_tick: None,
                }
            })
        });

        // Frame edges (`hyprlume-frame`): full screen on the bottom layer,
        // ignoring exclusive zones so it reaches under the bar, click-through.
        #[cfg(target_os = "linux")]
        if !preview {
            let screen = cx
                .primary_display()
                .map(|d| d.bounds().size)
                .unwrap_or(gpui::size(px(1920.0), px(1080.0)));
            let frame_options = WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::centered(
                    None, screen, cx,
                ))),
                linux_window_background: gpui::LinuxWindowBackground::Transparent,
                app_id: Some("hyprlume-shell".to_owned()),
                inactive_frame_interval: None,
                kind: WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
                    namespace: LayerNamespaces::FRAME.to_owned(),
                    layer: gpui::layer_shell::Layer::Bottom,
                    anchor: gpui::layer_shell::Anchor::LEFT
                        | gpui::layer_shell::Anchor::TOP
                        | gpui::layer_shell::Anchor::RIGHT
                        | gpui::layer_shell::Anchor::BOTTOM,
                    exclusive_zone: Some(px(-1.0)),
                    keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::None,
                    ..Default::default()
                }),
                ..Default::default()
            };
            let frame_model = model.clone();
            let _ = cx.open_window(frame_options, |window, cx| {
                window.set_input_region(Some(&[]));
                cx.new(|cx| {
                    // Repaint only when the frame color changes (accent or
                    // wallpaper), not on every clock or OSD tick.
                    cx.observe(&frame_model, |view: &mut FrameView, model, cx| {
                        let surface = model.read(cx).state.theme.bar;
                        if surface != view.surface {
                            view.surface = surface;
                            cx.notify();
                        }
                    })
                    .detach();
                    let surface = frame_model.read(cx).state.theme.bar;
                    FrameView {
                        model: frame_model.clone(),
                        surface,
                    }
                })
            });
        }

        // Notification daemon: owns `org.freedesktop.Notifications` and feeds
        // the list, the unread badge and the toasts.
        if !demo && !preview {
            let controller = NotifyController::new(false);
            // Scheduled Focus (#34): install the user's windows and
            // re-evaluate them every 30 s so boundaries apply on time.
            let (focus_prefs, tz_offset) = {
                let prefs = model.read(cx).state.notification_prefs.clone();
                let offset = model.read(cx).state.tz_offset_secs;
                (prefs, offset)
            };
            let has_focus_windows = !focus_prefs.focus_windows.is_empty();
            controller.set_focus_schedule(focus_prefs, tz_offset);
            if has_focus_windows {
                let refresh_model = model.clone();
                cx.spawn(async move |cx| loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(30))
                        .await;
                    cx.update(|cx| notify_request(&refresh_model, NotifyRequest::RefreshFocus, cx));
                })
                .detach();
            }
            tokio::spawn(controller.clone().run());
            let mut changes = controller.subscribe();
            model.update(cx, |m, _| m.notifications = Some(controller));
            let notify_model = model.clone();
            cx.spawn(async move |cx| {
                while unbudgeted(changes.changed()).await.is_ok() {
                    let state = changes.borrow_and_update().clone();
                    cx.update(|cx| apply_notify_state(&notify_model, state, cx));
                }
            })
            .detach();

            // Unity LauncherEntry badges/progress (#3): apps report counts
            // and progress over the session bus; fold them into the model
            // that `bar_workspaces` reads. No bus -> the worker exits quietly.
            let (entry_tx, mut entry_rx) = tokio::sync::mpsc::unbounded_channel();
            tokio::spawn(crate::launcher_entry::run(entry_tx));
            let entry_model = model.clone();
            cx.spawn(async move |cx| {
                while let Some((key, entry)) = unbudgeted(entry_rx.recv()).await {
                    cx.update(|cx| {
                        entry_model.update(cx, |m, cx| {
                            m.state.launcher_entries.insert(key, entry);
                            cx.notify();
                        })
                    });
                }
            })
            .detach();

            // Follow wallpaper changes made outside the launcher (config edits,
            // the settings app): re-show and recolor within a few seconds.
            // The same tick drives automatic rotation: when the configured
            // interval has elapsed since the last change, advance to the
            // next candidate and persist it, so restarts resume mid-rotation.
            let wall_model = model.clone();
            cx.spawn(async move |cx| loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let (configured, interval) = cx
                    .background_executor()
                    .spawn(async {
                        (
                            crate::backends::configured_wallpaper(),
                            crate::backends::rotation_interval(),
                        )
                    })
                    .await;
                cx.update(|cx| {
                    let (current, last_rotated) = {
                        let m = wall_model.read(cx);
                        (m.wallpaper.clone(), m.wallpaper_rotated_at)
                    };
                    wall_model.update(cx, |m, _| {
                        m.state.wallpaper_rotation_minutes =
                            interval.map(|d| (d.as_secs() / 60) as u32).unwrap_or(0);
                        if m.wallpaper_rotated_at.is_none() {
                            m.wallpaper_rotated_at = Some(Instant::now());
                        }
                    });
                    if current != configured {
                        set_wallpaper(&wall_model, configured.clone(), false, cx);
                        return;
                    }
                    let due =
                        interval.is_some_and(|d| last_rotated.is_some_and(|t| t.elapsed() >= d));
                    if due {
                        let next_model = wall_model.clone();
                        let cur = current.clone();
                        cx.spawn(async move |cx| {
                            let next = cx
                                .background_executor()
                                .spawn(async move { crate::backends::next_wallpaper_after(&cur) })
                                .await;
                            if let Some(next) = next {
                                cx.update(|cx| {
                                    set_wallpaper(&next_model, next.display().to_string(), true, cx)
                                });
                            }
                        })
                        .detach();
                    }
                });
            })
            .detach();
        }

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
                while let Some(command) = unbudgeted(rx.recv()).await {
                    if command == crate::ipc::IpcCommand::ToggleQuickTerminal {
                        cx.update(|cx| toggle_quick_terminal(&ipc_model, cx));
                        continue;
                    }
                    cx.update(|cx| {
                        ipc_model.update(cx, |m, cx| {
                            m.sheet_requested_at = Some(Instant::now());
                            match command {
                                crate::ipc::IpcCommand::Toggle(target) => {
                                    m.state.toggle_sheet(crate::active_sheet_for(target));
                                }
                                crate::ipc::IpcCommand::Open(target) => {
                                    m.state.open_sheet(crate::active_sheet_for(target));
                                }
                                crate::ipc::IpcCommand::Close => m.state.close_all_sheets(),
                                crate::ipc::IpcCommand::ToggleQuickTerminal => {}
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
                    while let Some(snapshot) = unbudgeted(snapshots.recv()).await {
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
                while unbudgeted(osd_rx.recv()).await.is_some() {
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
                while let Some(event) = unbudgeted(rx.recv()).await {
                    // Session restore (#56): placement changes are saved
                    // (off the UI thread below); restored windows are moved
                    // home as they appear.
                    let save_relevant = matches!(
                        event,
                        CompEvent::WindowsChanged { .. }
                            | CompEvent::WindowOpenedOrChanged { .. }
                            | CompEvent::WindowClosed { .. }
                            | CompEvent::WorkspacesChanged { .. }
                    );
                    let applied = cx.update(|cx| {
                        stream_model.update(cx, |m, cx| {
                            m.state.comp.apply_event(event);
                            let mut actions = Vec::new();
                            let mut snapshot = None;
                            if m.state.session_restore {
                                if !m.state.session_pending.is_empty() {
                                    let moves = crate::session::pending_moves(
                                        &m.state.session_pending,
                                        &m.state.comp,
                                        &m.state.session_moved,
                                    );
                                    for (window_id, idx) in moves {
                                        m.state.session_moved.insert(window_id);
                                        actions.push(CompAction::MoveWindowToWorkspace {
                                            window_id: Some(window_id),
                                            reference: WorkspaceReference::Index(idx),
                                            focus: false,
                                        });
                                    }
                                }
                                if save_relevant {
                                    snapshot = Some(m.state.comp.clone());
                                }
                            }
                            cx.notify();
                            (actions, snapshot)
                        })
                    });
                    let (actions, snapshot) = applied;
                    for action in actions {
                        send_compositor_action(action);
                    }
                    if let Some(comp) = snapshot {
                        cx.background_executor()
                            .spawn(async move {
                                let session = crate::session::SessionFile::new(
                                    crate::launch_history::now_secs(),
                                    crate::session::snapshot(&comp),
                                );
                                if let Err(error) = crate::session::save_to(
                                    &crate::session::session_path(),
                                    &session,
                                ) {
                                    tracing::warn!(%error, "could not save session");
                                }
                            })
                            .await;
                    }
                }
            })
            .detach();
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn workspace_highlight_covers_the_active_slot() {
        assert_eq!(ws_slot_width(0, false), WS_SLOT);
        let two = ws_slot_width(2, false);
        assert_eq!(two, WS_PAD * 2.0 + 2.0 * WS_ICON + WS_ICON_GAP);
        assert!(ws_slot_width(3, true) > ws_slot_width(3, false));
        // A named active slot is wider than the same slot unnamed (#5), and
        // an empty named slot still fits its label.
        assert!(ws_slot_width_named(1, false, Some("dev")) > ws_slot_width(1, false));
        assert!(ws_slot_width_named(0, false, Some("research")) > WS_SLOT);
        assert_eq!(ws_slot_width_named(2, false, None), two);

        let widths = [WS_SLOT, two, WS_SLOT];
        assert_eq!(ws_highlight_target(&widths, 0), (0.0, WS_SLOT));
        let (l, r) = ws_highlight_target(&widths, 1);
        assert_eq!(l, WS_SLOT + WS_GAP);
        assert_eq!(r - l, two);
        // An out-of-range index clamps to the last slot instead of panicking.
        assert_eq!(
            ws_highlight_target(&widths, 9).1,
            ws_highlight_target(&widths, 2).1
        );
    }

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
    fn drawer_extrudes_from_the_expected_screen_edges() {
        assert_eq!(
            sheet_edge(ActiveSheet::Dashboard(DashboardTab::Dashboard)),
            SheetEdge::Top
        );
        assert_eq!(sheet_edge(ActiveSheet::QuickSettings), SheetEdge::TopRight);
        assert_eq!(sheet_edge(ActiveSheet::WindowMenu), SheetEdge::TopLeft);
        assert_eq!(
            drawer_edge(ActiveSheet::WindowMenu),
            hyprlume_ui::frame::DrawerEdge::TopLeft
        );
        assert_eq!(
            sheet_namespace(ActiveSheet::WindowMenu),
            LayerNamespaces::SHEET
        );
        assert_eq!(sheet_edge(ActiveSheet::Connections), SheetEdge::TopRight);
        assert_eq!(sheet_edge(ActiveSheet::Notifications), SheetEdge::TopRight);
        assert_eq!(sheet_edge(ActiveSheet::Atlas), SheetEdge::Bottom);
        assert_eq!(
            sheet_edge(ActiveSheet::Launcher(LauncherMode::Apps)),
            SheetEdge::Top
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
