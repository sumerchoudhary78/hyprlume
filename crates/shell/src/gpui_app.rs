//! GPUI Wayland layer-shell host for `hyprlume-shell` (`--features gpui-backend`).
//!
//! Renders the Phase 1 + Phase 2 Caldera Editorial Glass surfaces:
//! - `hyprlume-bar`: per-output top bar (workspace pill, Apps, clock, Quick Settings)
//! - `hyprlume-sheet`: Workspace Atlas, Quick Settings, and App Launcher / Window Switcher
//! - `hyprlume-osd`: floating System Feedback OSD pill

use crate::state::{LauncherMode, ShellState};
use gpui::{
    div, px, relative, App, Context, IntoElement, ParentElement, Render, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};
use hyprlume_ui::gpui_components::{
    caldera_button, caldera_card, chip, color, editorial_heading, glass_surface, progress_bar,
    quick_tile, section_divider,
};
use hyprlume_ui::LayerNamespaces;

pub struct TopBarView {
    pub state: ShellState,
}

impl Render for TopBarView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.state.theme;
        let ws_label = self.state.active_workspace_label();
        let volume_label = self
            .state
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
                    .child(chip(theme, ws_label, true))
                    .child(chip(theme, "Apps", self.state.launcher.open)),
            )
            .child(
                div()
                    .text_size(px(theme.typography.body))
                    .font_family(theme.typography.mono)
                    .child(self.state.clock_label.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(chip(
                        theme,
                        format!("Vol {volume_label}"),
                        self.state.quick_settings.open,
                    ))
                    .child(chip(
                        theme,
                        if self.state.dnd {
                            "DND".to_owned()
                        } else {
                            format!("{} alerts", self.state.unread_notifications)
                        },
                        self.state.unread_notifications > 0 && !self.state.dnd,
                    )),
            )
    }
}

/// Phase 2 GPUI Quick Settings sheet (`hyprlume-sheet`).
pub struct QuickSettingsView {
    pub state: ShellState,
}

impl Render for QuickSettingsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.state.theme;
        let volume = self
            .state
            .audio
            .default_output()
            .map(|d| if d.muted { 0.0 } else { d.volume })
            .unwrap_or(0.0);
        let volume_pct = (volume * 100.0).round() as u8;
        let brightness = self.state.quick_settings.brightness_percent as f32 / 100.0;
        let tiles = self.state.quick_settings.tiles(
            &self.state.audio,
            self.state.dnd,
            theme.reduced_effects,
            0,
        );

        let mut grid = div().flex().flex_wrap().gap(px(8.0)).w_full();
        for tile in tiles {
            grid = grid.child(
                quick_tile(theme, tile.badge, tile.title, tile.detail, tile.highlighted)
                    .w(px(180.0)),
            );
        }

        glass_surface(theme)
            .w(px(408.0))
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(13.0))
            .child(editorial_heading(theme, "Quick settings"))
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
                            .child(format!("{}%", self.state.quick_settings.brightness_percent)),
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
}

/// Phase 2 GPUI Workspace Atlas overlay (`hyprlume-sheet`), projecting
/// `hyprlume-comp`'s scrollable columns into miniature workspace maps.
pub struct WorkspaceAtlasView {
    pub state: ShellState,
}

impl Render for WorkspaceAtlasView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.state.theme;
        let cards = self.state.atlas.cards(&self.state.comp);

        let mut strip = div().flex().gap(px(12.0)).w_full();
        for card in cards {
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

            strip = strip.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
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

        glass_surface(theme)
            .w(px(780.0))
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(editorial_heading(theme, "Workspace atlas"))
            .child(strip)
    }
}

pub struct LauncherView {
    pub state: ShellState,
}

impl Render for LauncherView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.state.theme;
        let items = self.state.launcher.results(&self.state.comp);
        let heading = match self.state.launcher.mode {
            LauncherMode::Apps => "Applications",
            LauncherMode::Windows => "Windows",
        };

        let mut list = div().flex().flex_col().gap(px(6.0)).w_full();
        for (idx, item) in items.iter().take(8).enumerate() {
            let active = idx == self.state.launcher.selected;
            list = list.child(
                caldera_card(theme, active)
                    .px(px(12.0))
                    .py(px(9.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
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

        glass_surface(theme)
            .w(px(580.0))
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(editorial_heading(theme, heading))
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
                    .child(if self.state.launcher.query.is_empty() {
                        "Search applications or windows…".to_owned()
                    } else {
                        self.state.launcher.query.clone()
                    }),
            )
            .child(list)
    }
}

pub struct OsdView {
    pub state: ShellState,
}

impl Render for OsdView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.state.theme;
        let (title, detail, percent) = match self.state.active_osd() {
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

pub fn run(state: ShellState, preview: bool) -> anyhow::Result<()> {
    gpui::Application::new().run(move |cx: &mut App| {
        let bar_state = state.clone();
        let bar_options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::centered(
                None,
                gpui::size(px(1280.0), px(bar_state.theme.metrics.bar_height)),
                cx,
            ))),
            window_background: WindowBackgroundAppearance::Transparent,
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
                        exclusive_zone: Some(px(bar_state.theme.metrics.bar_height)),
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

        let _ = cx.open_window(bar_options, |_, cx| {
            cx.new(|_| TopBarView { state: bar_state })
        });
    });
    Ok(())
}
