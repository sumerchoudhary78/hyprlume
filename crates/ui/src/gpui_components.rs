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

/// Tactile Caldera button (copper primary or frosted petrol secondary).
pub fn caldera_button(theme: &CalderaTheme, label: impl Into<String>, primary: bool) -> Div {
    div()
        .px(px(14.0))
        .py(px(8.0))
        .rounded(px(9.0))
        .bg(color(if primary { theme.copper } else { theme.control }))
        .border_1()
        .border_color(color(if primary {
            theme.rim_highlight
        } else {
            theme.rim
        }))
        .text_size(px(theme.typography.caption))
        .text_color(color(if primary { theme.on_accent } else { theme.ink }))
        .child(label.into())
}

/// Quick Settings 2-column control tile with leading status badge.
pub fn quick_tile(
    theme: &CalderaTheme,
    badge: impl Into<String>,
    title: impl Into<String>,
    detail: impl Into<String>,
    highlighted: bool,
) -> Div {
    caldera_card(theme, highlighted)
        .p(px(11.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .w(px(34.0))
                .h(px(34.0))
                .rounded(px(9.0))
                .bg(color(if highlighted {
                    theme.copper
                } else {
                    theme.glass_deep
                }))
                .border_1()
                .border_color(color(if highlighted {
                    theme.copper
                } else {
                    theme.divider
                }))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(theme.typography.caption))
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

/// Horizontal progress/slider bar used in OSD feedback, Quick Settings, and metric cards.
pub fn progress_bar(theme: &CalderaTheme, fraction: f32) -> impl IntoElement {
    let clamped = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(5.0))
        .rounded(px(3.0))
        .bg(color(theme.field))
        .border_1()
        .border_color(color(theme.divider))
        .child(
            div()
                .h_full()
                .w(gpui::relative(clamped))
                .rounded(px(3.0))
                .bg(color(theme.copper)),
        )
}
