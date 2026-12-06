//! GPUI Caldera editorial glass primitives (compiled when `--features gpui-backend` is enabled).

use crate::theme::{CalderaTheme, RgbaHex};
use gpui::{div, px, rgba, Div, IntoElement, ParentElement, Rgba, Styled};

pub fn color(hex: RgbaHex) -> Rgba {
    rgba(hex.0)
}

/// Frosted Caldera glass container (paired with `hyprlume-comp`'s Liquid Glass pass).
pub fn glass_surface(theme: &CalderaTheme) -> Div {
    div()
        .bg(color(theme.glass))
        .border_1()
        .border_color(color(theme.rim))
        .rounded(px(theme.metrics.radius_panel))
        .text_color(color(theme.ink))
}

/// Recessed Caldera card used for volume strips, metric readouts, and list items.
pub fn caldera_card(theme: &CalderaTheme, active: bool) -> Div {
    div()
        .bg(color(if active {
            theme.copper_tint
        } else {
            theme.card
        }))
        .border_1()
        .border_color(color(if active { theme.rim_strong } else { theme.rim }))
        .rounded(px(theme.metrics.radius_tile))
        .text_color(color(theme.ink))
}

/// Editorial Instrument Serif sheet heading row.
pub fn editorial_heading(theme: &CalderaTheme, title: impl Into<String>) -> Div {
    div()
        .text_color(color(theme.ink))
        .text_size(px(theme.typography.editorial_sheet))
        .font_family(theme.typography.editorial)
        .child(title.into())
}

/// Rounded pill chip for workspace badges, counts, and status labels.
pub fn chip(theme: &CalderaTheme, label: impl Into<String>, highlighted: bool) -> Div {
    div()
        .px(px(10.0))
        .py(px(3.0))
        .rounded(px(theme.metrics.radius_pill))
        .bg(color(if highlighted {
            theme.copper_tint
        } else {
            theme.card
        }))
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
            theme.ink_dim
        }))
        .child(label.into())
}

/// Horizontal progress bar used in OSD feedback and metric cards.
pub fn progress_bar(theme: &CalderaTheme, fraction: f32) -> impl IntoElement {
    let clamped = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(4.0))
        .rounded(px(2.0))
        .bg(color(theme.field))
        .border_1()
        .border_color(color(theme.divider))
        .child(
            div()
                .h_full()
                .w(gpui::relative(clamped))
                .rounded(px(2.0))
                .bg(color(theme.copper)),
        )
}
