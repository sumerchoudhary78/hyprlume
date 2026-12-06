//! GPUI Caldera Prism × Liquid Glass primitives (compiled when `--features gpui-backend` is enabled).

use crate::theme::{CalderaTheme, RgbaHex};
use gpui::{
    div, px, relative, rgba, Div, InteractiveElement, IntoElement, ParentElement, Rgba, Styled,
};

pub fn color(hex: RgbaHex) -> Rgba {
    rgba(hex.0)
}

/// Floating Liquid Glass capsule used for the 3-island top bar and Live Activity pill.
pub fn glass_island(theme: &CalderaTheme, active: bool) -> Div {
    div()
        .h(px(theme.metrics.island_height))
        .px(px(12.0))
        .rounded_full()
        .bg(color(if active {
            theme.island_hover
        } else {
            theme.island
        }))
        .border_1()
        .border_color(color(if active {
            theme.rim_strong
        } else {
            theme.rim_highlight
        }))
        .shadow_lg()
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_color(color(theme.ink))
}

/// Sculpted outer Liquid Glass sheet container with top-edge specular sheen and concentric rounding.
pub fn glass_surface(theme: &CalderaTheme) -> Div {
    div()
        .relative()
        .bg(color(theme.glass))
        .border_1()
        .border_color(color(theme.rim_highlight))
        .rounded(px(theme.metrics.radius_panel))
        .shadow_lg()
        .text_color(color(theme.ink))
        .overflow_hidden()
        .child(
            // Subtle top-edge caustic specular highlight mimicking a curved glass bevel
            div()
                .absolute()
                .top_0()
                .left(px(24.0))
                .right(px(24.0))
                .h(px(1.0))
                .bg(color(theme.rim_specular)),
        )
}

/// Recessed smoked-obsidian inner card (concentric radius, never glass-on-glass mud).
pub fn caldera_card(theme: &CalderaTheme, active: bool) -> Div {
    let hover_bg = color(theme.card_hover);
    div()
        .bg(color(if active {
            theme.copper_tint
        } else {
            theme.card
        }))
        .hover(move |s| s.bg(hover_bg))
        .border_1()
        .border_color(color(if active { theme.rim_strong } else { theme.rim }))
        .rounded(px(theme.metrics.radius_tile))
        .text_color(color(theme.ink))
}

/// Editorial Instrument Serif sheet heading.
pub fn editorial_heading(theme: &CalderaTheme, title: impl Into<String>) -> Div {
    div()
        .text_color(color(theme.ink))
        .text_size(px(theme.typography.editorial_sheet))
        .font_family(theme.typography.editorial)
        .child(title.into())
}

/// Tactile Caldera capsule button (molten copper primary or smoked glass secondary).
pub fn caldera_button(theme: &CalderaTheme, label: impl Into<String>, primary: bool) -> Div {
    let hover_bg = color(if primary {
        theme.copper
    } else {
        theme.control_hover
    });
    div()
        .px(px(14.0))
        .py(px(7.0))
        .rounded_full()
        .bg(color(if primary { theme.copper } else { theme.control }))
        .hover(move |s| s.bg(hover_bg))
        .border_1()
        .border_color(color(if primary {
            theme.rim_specular
        } else {
            theme.rim_highlight
        }))
        .text_size(px(theme.typography.caption))
        .text_color(color(if primary { theme.on_accent } else { theme.ink }))
        .cursor_pointer()
        .child(label.into())
}

/// Circular floating glass icon button (e.g., sheet close `×`, slider `-`/`+`).
pub fn icon_button(theme: &CalderaTheme, symbol: impl Into<String>) -> Div {
    let hover_bg = color(theme.control_hover);
    div()
        .w(px(28.0))
        .h(px(28.0))
        .rounded_full()
        .bg(color(theme.control))
        .hover(move |s| s.bg(hover_bg))
        .border_1()
        .border_color(color(theme.rim))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(theme.typography.caption))
        .text_color(color(theme.ink))
        .cursor_pointer()
        .child(symbol.into())
}

/// Bento 2-column control tile with glowing icon well and tactile hover elevation.
pub fn quick_tile(
    theme: &CalderaTheme,
    badge: impl Into<String>,
    title: impl Into<String>,
    detail: impl Into<String>,
    highlighted: bool,
) -> Div {
    caldera_card(theme, highlighted)
        .p(px(12.0))
        .flex()
        .items_center()
        .gap(px(11.0))
        .cursor_pointer()
        .child(
            div()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(11.0))
                .bg(color(if highlighted {
                    theme.copper
                } else {
                    theme.glass_deep
                }))
                .border_1()
                .border_color(color(if highlighted {
                    theme.rim_specular
                } else {
                    theme.rim
                }))
                .flex()
                .items_center()
                .justify_center()
                .font_family(theme.typography.mono)
                .text_size(px(theme.typography.micro))
                .text_color(color(if highlighted {
                    theme.on_accent
                } else {
                    theme.ink_dim
                }))
                .child(badge.into()),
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
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(if highlighted {
                            theme.copper
                        } else {
                            theme.ink_dim
                        }))
                        .child(detail.into()),
                ),
        )
}

/// Horizontal hairline divider.
pub fn section_divider(theme: &CalderaTheme) -> Div {
    div().w_full().h(px(1.0)).bg(color(theme.divider))
}

/// Vertical hairline divider used inside floating top-bar islands.
pub fn vertical_divider(theme: &CalderaTheme) -> Div {
    div().w(px(1.0)).h(px(16.0)).bg(color(theme.divider))
}

/// Rounded pill chip for workspace badges, counts, and status labels.
pub fn chip(theme: &CalderaTheme, label: impl Into<String>, highlighted: bool) -> Div {
    let hover_bg = color(if highlighted {
        theme.copper_tint
    } else {
        theme.control_hover
    });
    div()
        .px(px(10.0))
        .py(px(4.0))
        .rounded_full()
        .bg(color(if highlighted {
            theme.copper_tint
        } else {
            theme.control
        }))
        .hover(move |s| s.bg(hover_bg))
        .border_1()
        .border_color(color(if highlighted {
            theme.rim_strong
        } else {
            theme.rim
        }))
        .text_size(px(theme.typography.caption))
        .text_color(color(if highlighted {
            theme.copper
        } else {
            theme.ink
        }))
        .cursor_pointer()
        .child(label.into())
}

/// Scrollable-column indicator pip inside the Left Compass Island.
pub fn column_pip(theme: &CalderaTheme, focused: bool) -> Div {
    div()
        .h(px(6.0))
        .w(px(if focused { 18.0 } else { 6.0 }))
        .rounded_full()
        .bg(color(if focused {
            theme.copper
        } else {
            theme.ink_faint
        }))
}

/// Compact horizontal progress bar (used in Live Activity OSD and mini telemetry).
pub fn progress_bar(theme: &CalderaTheme, fraction: f32) -> impl IntoElement {
    let clamped = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(5.0))
        .rounded_full()
        .bg(color(theme.field))
        .border_1()
        .border_color(color(theme.divider))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(clamped))
                .rounded_full()
                .bg(color(theme.copper)),
        )
}

/// Tactile hardware slider with recessed obsidian track and a luminous Liquid Glass thumb.
pub fn tactile_slider(theme: &CalderaTheme, fraction: f32, use_accent: bool) -> Div {
    let clamped = fraction.clamp(0.04, 0.96);
    let fill_color = if use_accent {
        theme.accent
    } else {
        theme.copper
    };
    div()
        .relative()
        .w_full()
        .h(px(20.0))
        .flex()
        .items_center()
        .child(
            div()
                .w_full()
                .h(px(8.0))
                .rounded_full()
                .bg(color(theme.field))
                .border_1()
                .border_color(color(theme.divider))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(clamped))
                        .rounded_full()
                        .bg(color(fill_color)),
                ),
        )
        .child(
            div()
                .absolute()
                .left(relative(clamped))
                .ml(px(-9.0))
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(color(theme.ink))
                .border_2()
                .border_color(color(fill_color))
                .shadow_md(),
        )
}
