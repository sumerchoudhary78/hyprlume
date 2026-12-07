//! GPUI Caldera Prism × Liquid Glass primitives (compiled when `--features gpui-backend` is enabled).

use crate::motion;
use crate::theme::{CalderaTheme, RgbaHex};
use gpui::{
    div, linear_color_stop, linear_gradient, px, relative, rgba, Background, BoxShadow, Div,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Rgba, StatefulInteractiveElement,
    Styled,
};

pub fn color(hex: RgbaHex) -> Rgba {
    rgba(hex.0)
}

/// The same color with a new alpha, for gradient stops and glows.
fn fade(hex: RgbaHex, alpha: f32) -> Rgba {
    color(hex.with_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8))
}

/// Vertical top-lit glass: brighter where the light catches the bevel, deeper
/// toward the bottom, matching how macOS Liquid Glass reads on a dark backdrop.
fn glass_gradient(top: RgbaHex, bottom: RgbaHex) -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(color(top), 0.0),
        linear_color_stop(color(bottom), 1.0),
    )
}

/// Soft ambient drop shadow shared by floating glass surfaces.
fn ambient_shadow() -> BoxShadow {
    BoxShadow::new(px(0.0), px(10.0), rgba(0x0000_0000))
        .blur_radius(px(28.0))
        .spread_radius(px(-4.0))
}

/// Colored halo that makes an active glass element feel lit from within.
fn glow_shadow(tint: RgbaHex, blur: f32) -> BoxShadow {
    BoxShadow::new(px(0.0), px(2.0), color(tint))
        .blur_radius(px(blur))
        .spread_radius(px(0.0))
}

/// One-pixel specular line pinned to the top edge of a glass surface.
fn specular_top(theme: &CalderaTheme, inset: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .left(px(inset))
        .right(px(inset))
        .h(px(1.0))
        .bg(linear_gradient(
            90.0,
            linear_color_stop(fade(theme.rim, 0.0), 0.0),
            linear_color_stop(color(theme.rim_specular), 0.5),
        ))
}

/// Floating Liquid Glass capsule used for the 3-island top bar and Live Activity pill.
pub fn glass_island(theme: &CalderaTheme, active: bool) -> Div {
    div()
        .h(px(theme.metrics.island_height))
        .px(px(12.0))
        .rounded_full()
        .bg(glass_gradient(
            theme.island_hover,
            if active {
                theme.island_hover
            } else {
                theme.island
            },
        ))
        .border_1()
        .border_color(color(if active {
            theme.rim_strong
        } else {
            theme.rim_highlight
        }))
        .shadow(vec![ambient_shadow()])
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_color(color(theme.ink))
}

/// Sculpted outer Liquid Glass sheet container with top-edge specular sheen and concentric rounding.
pub fn glass_surface(theme: &CalderaTheme) -> Div {
    div()
        .relative()
        .w_full()
        .h_full()
        .bg(glass_gradient(theme.glass_top, theme.glass))
        .border_1()
        .border_color(color(theme.rim_highlight))
        .rounded(px(theme.metrics.radius_panel))
        .shadow(vec![ambient_shadow()])
        .text_color(color(theme.ink))
        .overflow_hidden()
        .child(specular_top(theme, 24.0))
}

/// Recessed smoked-obsidian inner card (concentric radius, never glass-on-glass mud).
pub fn caldera_card(theme: &CalderaTheme, active: bool) -> Div {
    let hover_bg = glass_gradient(theme.card_hover, theme.card);
    let idle_bg = glass_gradient(theme.card, theme.glass_deep);
    let active_bg = glass_gradient(theme.copper_tint, theme.card);
    div()
        .bg(if active { active_bg } else { idle_bg })
        .hover(move |s| s.bg(hover_bg.clone()))
        .transitions(|t| {
            t.bg(motion::FAST)
                .border_color(motion::FAST)
                .text_color(motion::FAST)
        })
        .border_1()
        .border_color(color(if active { theme.rim_strong } else { theme.rim }))
        .rounded(px(theme.metrics.radius_tile))
        .text_color(color(theme.ink))
        .shadow(if active {
            vec![glow_shadow(theme.copper_tint, 14.0)]
        } else {
            Vec::new()
        })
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
    let idle = if primary {
        linear_gradient(
            180.0,
            linear_color_stop(color(theme.copper), 0.0),
            linear_color_stop(fade(theme.copper, 0.85), 1.0),
        )
    } else {
        glass_gradient(theme.control_hover, theme.control)
    };
    let hover = if primary {
        linear_gradient(
            180.0,
            linear_color_stop(color(theme.copper), 0.0),
            linear_color_stop(fade(theme.copper, 0.92), 1.0),
        )
    } else {
        glass_gradient(theme.control_hover, theme.control_hover)
    };
    div()
        .px(px(14.0))
        .py(px(7.0))
        .rounded_full()
        .bg(idle)
        .hover(move |s| s.bg(hover.clone()))
        .transitions(|t| t.bg(motion::FAST).border_color(motion::FAST))
        .border_1()
        .border_color(color(if primary {
            theme.rim_specular
        } else {
            theme.rim_highlight
        }))
        .shadow(vec![glow_shadow(
            if primary {
                theme.copper_tint
            } else {
                theme.divider
            },
            10.0,
        )])
        .text_size(px(theme.typography.caption))
        .text_color(color(if primary { theme.on_accent } else { theme.ink }))
        .cursor_pointer()
        .child(label.into())
}

/// Circular floating glass icon button (e.g., sheet close `×`, slider `-`/`+`).
pub fn icon_button(theme: &CalderaTheme, symbol: impl Into<String>) -> Div {
    div()
        .w(px(28.0))
        .h(px(28.0))
        .rounded_full()
        .bg(glass_gradient(theme.control_hover, theme.control))
        .hover(|s| s.bg(glass_gradient(theme.control_hover, theme.control_hover)))
        .transitions(|t| t.bg(motion::FAST).border_color(motion::FAST))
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
                .bg(if highlighted {
                    linear_gradient(
                        180.0,
                        linear_color_stop(color(theme.copper), 0.0),
                        linear_color_stop(fade(theme.copper, 0.8), 1.0),
                    )
                } else {
                    glass_gradient(theme.rim_highlight, theme.glass_deep)
                })
                .border_1()
                .border_color(color(if highlighted {
                    theme.rim_specular
                } else {
                    theme.rim
                }))
                .shadow(vec![glow_shadow(
                    if highlighted {
                        theme.copper_tint
                    } else {
                        theme.divider
                    },
                    8.0,
                )])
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
    div().w_full().h(px(1.0)).bg(linear_gradient(
        90.0,
        linear_color_stop(fade(theme.divider, 0.0), 0.0),
        linear_color_stop(color(theme.divider), 0.5),
    ))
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
        .transitions(|t| t.bg(motion::FAST).border_color(motion::FAST))
        .border_1()
        .border_color(color(if highlighted {
            theme.rim_strong
        } else {
            theme.rim
        }))
        .text_size(px(theme.typography.caption))
        .text_color(color(if highlighted { theme.copper } else { theme.ink }))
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
        .transitions(|t| t.w(motion::BASE))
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
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(color(theme.copper), 0.0),
                    linear_color_stop(color(theme.accent), 1.0),
                )),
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
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(fade(fill_color, 0.66), 0.0),
                            linear_color_stop(color(fill_color), 1.0),
                        )),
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
                .shadow(vec![glow_shadow(fill_color.with_alpha(0x66), 12.0)]),
        )
}

/// Vertical pure-glass rail: `rail_width` wide, full height, centered column
/// content and a hairline specular edge on its right side.
pub fn liquid_glass_rail(theme: &CalderaTheme) -> Div {
    div()
        .w(px(theme.metrics.rail_width))
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme.metrics.gap_small))
        .py(px(theme.metrics.margin))
        .bg(glass_gradient(theme.glass_top, theme.glass))
        .border_r_1()
        .border_color(color(theme.rim_specular))
        .text_color(color(theme.ink))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(px(12.0))
                .bottom(px(12.0))
                .right_0()
                .w(px(1.0))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(color(theme.rim_specular), 0.0),
                    linear_color_stop(fade(theme.rim, 0.0), 0.6),
                )),
        )
}

/// Optical glass drawer surface with a `radius_drawer` bottom radius, hairline
/// luminous rim and a subtle 1px top specular sheen.
pub fn liquid_glass_drawer(theme: &CalderaTheme) -> Div {
    div()
        .relative()
        .h_full()
        .bg(glass_gradient(theme.glass_top, theme.glass))
        .border_1()
        .border_color(color(theme.rim))
        .rounded_b(px(theme.metrics.radius_drawer))
        .shadow(vec![ambient_shadow()])
        .text_color(color(theme.ink))
        .overflow_hidden()
        .child(specular_top(theme, 24.0))
}

/// Frosted pill tab bar. The active segment is tinted warm amber-copper; each
/// segment reports its index through `on_select`.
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
        .items_center()
        .gap(px(theme.metrics.gap_tight))
        .p(px(4.0))
        .rounded_full()
        .bg(color(theme.glass_deep))
        .border_1()
        .border_color(color(theme.rim))
        .text_size(px(theme.typography.caption));

    for (index, label) in labels.iter().enumerate() {
        let active = index == active_idx;
        let select = on_select.clone();
        bar = bar.child(
            div()
                .id(("segment", index))
                .px(px(12.0))
                .py(px(5.0))
                .rounded_full()
                .bg(if active {
                    linear_gradient(
                        180.0,
                        linear_color_stop(color(theme.copper_tint), 0.0),
                        linear_color_stop(fade(theme.copper, 0.22), 1.0),
                    )
                } else {
                    color(theme.control).into()
                })
                .hover(move |s| s.bg(color(theme.control_hover)))
                .active(|s| s.bg(color(theme.copper_tint)))
                .transitions(|t| {
                    t.bg(motion::BASE)
                        .border_color(motion::BASE)
                        .text_color(motion::BASE)
                })
                .border_1()
                .border_color(color(if active { theme.rim_strong } else { theme.rim }))
                .text_color(color(if active {
                    theme.copper
                } else {
                    theme.ink_faint
                }))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_event, _window, cx| {
                    select(index, cx);
                })
                .child(*label),
        );
    }

    bar
}

/// Jewel-like circular glass toggle with a glowing active halo, centered glyph
/// and a micro label underneath. Presentational: attach clicks to the returned
/// element.
pub fn spherical_glass_toggle(
    theme: &CalderaTheme,
    glyph: impl Into<String>,
    label: impl Into<String>,
    active: bool,
    accent_color: RgbaHex,
) -> Div {
    let accent = color(accent_color);
    let mut jewel = div()
        .w(px(44.0))
        .h(px(44.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(if active {
            glass_gradient(theme.island_hover, theme.glass_deep)
        } else {
            glass_gradient(theme.glass_deep, theme.field)
        })
        .border_1()
        .border_color(if active { accent } else { color(theme.rim) })
        .text_size(px(theme.typography.label))
        .text_color(if active { accent } else { color(theme.ink_dim) })
        .child(glyph.into());
    if active {
        jewel = jewel.shadow(vec![glow_shadow(accent_color.with_alpha(0x55), 16.0)]);
    }

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .w(px(52.0))
                .h(px(52.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color(accent_color.with_alpha(if active {
                    0x33
                } else {
                    0x00
                })))
                .transitions(|t| t.bg(motion::BASE))
                .child(jewel),
        )
        .child(
            div()
                .text_size(px(theme.typography.micro))
                .text_color(if active {
                    accent
                } else {
                    color(theme.ink_faint)
                })
                .child(label.into()),
        )
}

/// Vertical glowing capsule pill for the left rail. Active pills are warm
/// amber-illuminated, focused pills catch the specular rim, and a tiny dot
/// appears when the workspace holds windows.
pub fn workspace_rail_pill(
    theme: &CalderaTheme,
    index: u8,
    active: bool,
    focused: bool,
    window_count: usize,
) -> Div {
    let mut pill = div()
        .w(px(theme.metrics.rail_width - 20.0))
        .h(px(38.0))
        .rounded_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .bg(if active {
            linear_gradient(
                180.0,
                linear_color_stop(color(theme.copper_tint), 0.0),
                linear_color_stop(fade(theme.copper, 0.14), 1.0),
            )
        } else {
            color(theme.control).into()
        })
        .hover(move |s| s.bg(color(theme.control_hover)))
        .transitions(|t| {
            t.bg(motion::BASE)
                .border_color(motion::BASE)
                .text_color(motion::BASE)
        })
        .border_1()
        .border_color(color(if focused {
            theme.rim_specular
        } else if active {
            theme.rim_strong
        } else {
            theme.rim
        }))
        .text_size(px(theme.typography.caption))
        .text_color(color(if active { theme.copper } else { theme.ink_dim }))
        .child(index.to_string());
    if active {
        pill = pill.shadow(vec![glow_shadow(theme.copper_tint, 14.0)]);
    }
    if window_count > 0 {
        pill = pill.child(
            div()
                .w(px(5.0))
                .h(px(5.0))
                .rounded_full()
                .bg(color(if active {
                    theme.copper
                } else {
                    theme.ink_faint
                }))
                .transitions(|t| t.bg(motion::BASE)),
        );
    }
    pill
}

/// Glowing translucent capsule slider with an accent fill (glacial cyan or warm
/// copper) and a bright specular thumb.
pub fn luminous_slider(theme: &CalderaTheme, value: f32, is_cyan: bool) -> Div {
    let clamped = value.clamp(0.0, 1.0);
    let accent = if is_cyan { theme.accent } else { theme.copper };
    div()
        .relative()
        .w_full()
        .h(px(22.0))
        .flex()
        .items_center()
        .child(
            div()
                .w_full()
                .h(px(10.0))
                .rounded_full()
                .bg(color(theme.glass_deep))
                .border_1()
                .border_color(fade(accent, 0.4))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(clamped))
                        .rounded_full()
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(fade(accent, 0.6), 0.0),
                            linear_color_stop(color(accent), 1.0),
                        )),
                ),
        )
        .child(
            div()
                .absolute()
                .left(relative(clamped))
                .ml(px(-8.0))
                .w(px(16.0))
                .h(px(16.0))
                .rounded_full()
                .bg(color(theme.ink))
                .border_2()
                .border_color(color(accent))
                .shadow(vec![glow_shadow(accent.with_alpha(0x66), 10.0)]),
        )
}
