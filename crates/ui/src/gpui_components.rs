//! GPUI Graphite glass primitives (compiled with `--features gpui-backend`).
//!
//! Visual rules:
//! - Shell surfaces are translucent graphite over the compositor's live blur,
//!   with a 1px white hairline and a brighter top edge. No in-surface drop
//!   shadows: a layer surface is exactly the panel's size, so shadows would be
//!   clipped; the compositor draws them instead.
//! - Inner cards and controls are white overlays at low alpha, so they look
//!   right on any wallpaper.
//! - One accent color. Selected and on states use it solidly, with white ink.

use crate::icons;
use crate::theme::{CalderaTheme, RgbaHex};
use gpui::{
    div, px, relative, rgba, BoxShadow, Div, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Rgba, Styled,
};

pub fn color(hex: RgbaHex) -> Rgba {
    rgba(hex.0)
}

/// The same color with a new alpha.
pub fn fade(hex: RgbaHex, alpha: f32) -> Rgba {
    color(hex.with_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8))
}

/// Small, tight shadow for elements floating inside a surface (slider thumbs,
/// selected segments). Never used on whole surfaces.
fn lift_shadow() -> BoxShadow {
    BoxShadow::new(px(0.0), px(1.0), rgba(0x0000_0059))
        .blur_radius(px(3.0))
        .spread_radius(px(0.0))
}

/// A Lucide line icon. Legacy placeholder glyphs (`×`, `−`, `WF`, ...) are
/// translated; any other text renders unchanged in the UI font.
pub fn icon(theme: &CalderaTheme, symbol: &str, size: f32) -> Div {
    // Lucide's 2 px strokes look faint below ~16 px; draw every icon about one
    // step larger, snapped to whole pixels so strokes land on the pixel grid.
    let size = (size * 1.15).round().max(14.0);
    let el = div()
        .flex()
        .items_center()
        .justify_center()
        .line_height(px(size))
        .text_size(px(size));
    match icons::resolve(symbol) {
        Some(glyph) => el
            .font_family(theme.typography.icons)
            .child(glyph.to_owned()),
        None => el.child(symbol.to_owned()),
    }
}

/// Floating glass capsule (top bar, OSD pill).
pub fn glass_island(theme: &CalderaTheme, active: bool) -> Div {
    div()
        .relative()
        .h(px(theme.metrics.island_height))
        .px(px(12.0))
        .rounded_full()
        .bg(color(if active {
            theme.island_hover
        } else {
            theme.island
        }))
        .border_1()
        .border_color(color(theme.rim))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_color(color(theme.ink))
}

/// Sheet content container. Transparent: the drawer host paints the frame
/// silhouette behind it. Sizes to its content; the host fits the surface to it.
pub fn glass_surface(theme: &CalderaTheme) -> Div {
    div()
        .relative()
        .w_full()
        .text_color(color(theme.ink))
        .text_size(px(theme.typography.body))
        .font_family(theme.typography.sans)
}

/// Grouped content card inside a sheet.
pub fn caldera_card(theme: &CalderaTheme, active: bool) -> Div {
    let hover = color(if active {
        theme.accent_tint
    } else {
        theme.card_hover
    });
    div()
        .bg(color(if active {
            theme.accent_tint
        } else {
            theme.card
        }))
        .hover(move |s| s.bg(hover))
        .border_1()
        .border_color(color(if active {
            theme.rim_strong
        } else {
            theme.glass_deep
        }))
        .rounded(px(theme.metrics.radius_card))
        .text_color(color(theme.ink))
}

/// Sheet title.
pub fn editorial_heading(theme: &CalderaTheme, title: impl Into<String>) -> Div {
    div()
        .text_color(color(theme.ink))
        .text_size(px(theme.typography.editorial_sheet))
        .font_family(theme.typography.sans)
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.into())
}

/// Text button: solid accent (primary) or a quiet glass control (secondary).
pub fn caldera_button(theme: &CalderaTheme, label: impl Into<String>, primary: bool) -> Div {
    let idle = if primary { theme.accent } else { theme.control };
    let hover = if primary {
        theme.accent.with_alpha(0xd9)
    } else {
        theme.control_hover
    };
    div()
        .h(px(28.0))
        .px(px(14.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .bg(color(idle))
        .hover(move |s| s.bg(color(hover)))
        .text_size(px(theme.typography.caption))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color(if primary { theme.on_accent } else { theme.ink }))
        .cursor_pointer()
        .child(label.into())
}

/// Round icon button (close, -/+, media transport).
pub fn icon_button(theme: &CalderaTheme, symbol: impl Into<String>) -> Div {
    let symbol = symbol.into();
    div()
        .size(px(28.0))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(color(theme.control))
        .hover(|s| s.bg(color(theme.control_hover)))
        .text_color(color(theme.ink))
        .cursor_pointer()
        .child(icon(theme, &symbol, 14.0))
}

/// Control Center module: round icon well, title and one line of detail.
pub fn quick_tile(
    theme: &CalderaTheme,
    badge: impl Into<String>,
    title: impl Into<String>,
    detail: impl Into<String>,
    highlighted: bool,
) -> Div {
    let badge = badge.into();
    caldera_card(theme, false)
        .p(px(10.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_w_0()
        .overflow_hidden()
        .cursor_pointer()
        .child(
            div()
                .size(px(32.0))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color(if highlighted {
                    theme.accent
                } else {
                    theme.control
                }))
                .text_color(color(if highlighted {
                    theme.on_accent
                } else {
                    theme.ink
                }))
                .child(icon(theme, &badge, 15.0)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .overflow_hidden()
                .child(
                    div()
                        .text_size(px(theme.typography.body))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color(theme.ink))
                        .truncate()
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(theme.typography.caption))
                        .text_color(color(theme.ink_dim))
                        .truncate()
                        .child(detail.into()),
                ),
        )
}

/// Horizontal hairline.
pub fn section_divider(theme: &CalderaTheme) -> Div {
    div()
        .w_full()
        .h(px(1.0))
        .flex_none()
        .bg(color(theme.divider))
}

/// Vertical hairline.
pub fn vertical_divider(theme: &CalderaTheme) -> Div {
    div()
        .w(px(1.0))
        .h(px(16.0))
        .flex_none()
        .bg(color(theme.divider))
}

/// Small pill label/filter.
pub fn chip(theme: &CalderaTheme, label: impl Into<String>, highlighted: bool) -> Div {
    let hover = color(if highlighted {
        theme.accent_tint
    } else {
        theme.control_hover
    });
    div()
        .h(px(22.0))
        .px(px(9.0))
        .flex()
        .flex_none()
        .items_center()
        .rounded_full()
        .bg(color(if highlighted {
            theme.accent_tint
        } else {
            theme.control
        }))
        .hover(move |s| s.bg(hover))
        .text_size(px(theme.typography.micro))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color(if highlighted {
            theme.ink
        } else {
            theme.ink_dim
        }))
        .cursor_pointer()
        .child(label.into())
}

/// Scrollable-column indicator pip.
pub fn column_pip(theme: &CalderaTheme, focused: bool) -> Div {
    div()
        .h(px(4.0))
        .w(px(if focused { 14.0 } else { 4.0 }))
        .rounded_full()
        .bg(color(if focused { theme.ink } else { theme.ink_faint }))
}

/// Thin read-only meter.
pub fn progress_bar(theme: &CalderaTheme, fraction: f32) -> impl IntoElement {
    let clamped = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(4.0))
        .rounded_full()
        .bg(color(theme.control))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(clamped))
                .rounded_full()
                .bg(color(theme.accent)),
        )
}

/// Shared slider look: thin track, accent fill, white thumb.
fn slider(theme: &CalderaTheme, fraction: f32, fill: RgbaHex) -> Div {
    let clamped = fraction.clamp(0.0, 1.0);
    div()
        .relative()
        .w_full()
        .h(px(20.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(
            div()
                .w_full()
                .h(px(6.0))
                .rounded_full()
                .bg(color(theme.control))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(clamped))
                        .rounded_full()
                        .bg(color(fill)),
                ),
        )
        .child(
            // Thumb travel is inset by its radius so it never overshoots the track.
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(8.0))
                .right(px(8.0))
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(relative(clamped))
                        .ml(px(-8.0))
                        .size(px(16.0))
                        .rounded_full()
                        .bg(color(RgbaHex::rgb(0xffffff)))
                        .shadow(vec![lift_shadow()]),
                ),
        )
}

pub fn tactile_slider(theme: &CalderaTheme, fraction: f32, _use_accent: bool) -> Div {
    slider(theme, fraction, theme.accent)
}

pub fn luminous_slider(theme: &CalderaTheme, value: f32, _is_cyan: bool) -> Div {
    slider(theme, value, theme.accent)
}

/// Legacy vertical rail container.
pub fn liquid_glass_rail(theme: &CalderaTheme) -> Div {
    div()
        .w(px(theme.metrics.rail_width))
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.metrics.gap_small))
        .py(px(theme.metrics.margin))
        .bg(color(theme.glass))
        .border_r_1()
        .border_color(color(theme.rim))
        .text_color(color(theme.ink))
}

/// Dashboard drawer surface: identical to every other sheet.
pub fn liquid_glass_drawer(theme: &CalderaTheme) -> Div {
    glass_surface(theme)
}

/// macOS-style segmented control. `on_select` receives the segment index.
pub fn segmented_glass_tabs<F>(
    theme: &CalderaTheme,
    labels: &[&'static str],
    active_idx: usize,
    on_select: F,
) -> Div
where
    F: Fn(usize, &mut gpui::App) + Clone + 'static,
{
    let mut bar = div()
        .flex()
        .flex_none()
        .items_center()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(9.0))
        .bg(color(theme.field))
        .text_size(px(theme.typography.caption))
        .font_weight(FontWeight::MEDIUM);

    for (index, label) in labels.iter().enumerate() {
        let active = index == active_idx;
        let select = on_select.clone();
        let segment = div()
            .id(("segment", index))
            .h(px(24.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .rounded(px(7.0))
            .text_color(color(if active { theme.ink } else { theme.ink_dim }))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_event, _window, cx| {
                select(index, cx);
            })
            .child(*label);
        bar = bar.child(if active {
            segment
                .bg(color(theme.control_hover))
                .shadow(vec![lift_shadow()])
        } else {
            segment.hover(|s| s.bg(color(theme.control)))
        });
    }
    bar
}

/// Round toggle with a caption. On: solid accent with white icon.
pub fn spherical_glass_toggle(
    theme: &CalderaTheme,
    glyph: impl Into<String>,
    label: impl Into<String>,
    active: bool,
    _accent_color: RgbaHex,
) -> Div {
    let glyph = glyph.into();
    let hover = color(if active {
        theme.accent
    } else {
        theme.control_hover
    });
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .child(
            div()
                .size(px(44.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color(if active { theme.accent } else { theme.control }))
                .hover(move |s| s.bg(hover))
                .text_color(color(if active { theme.on_accent } else { theme.ink }))
                .child(icon(theme, &glyph, 18.0)),
        )
        .child(
            div()
                .text_size(px(theme.typography.micro))
                .text_color(color(theme.ink_dim))
                .child(label.into()),
        )
}

/// Workspace indicator for the top bar: the active one stretches into a pill.
pub fn workspace_rail_pill(
    theme: &CalderaTheme,
    _index: u8,
    active: bool,
    _focused: bool,
    window_count: usize,
) -> Div {
    div()
        .flex_none()
        .h(px(8.0))
        .w(px(if active { 22.0 } else { 8.0 }))
        .rounded_full()
        .bg(color(if active {
            theme.ink
        } else if window_count > 0 {
            theme.ink_dim
        } else {
            theme.control_hover
        }))
}
