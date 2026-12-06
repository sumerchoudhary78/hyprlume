//! Caldera editorial glass palette, typography, metrics, and layer-shell namespaces.

use hyprlume_services::config::Accent;
use serde::{Deserialize, Serialize};

/// Canonical `wlr-layer-shell` namespaces recognized by `hyprlume-comp`'s
/// Liquid Glass backdrop pass.
pub struct LayerNamespaces;

impl LayerNamespaces {
    pub const BAR: &'static str = "hyprlume-bar";
    pub const SHEET: &'static str = "hyprlume-sheet";
    pub const OSD: &'static str = "hyprlume-osd";
    pub const POPUP: &'static str = "hyprlume-popup";
    pub const AUTH: &'static str = "hyprlume-auth";
}

/// sRGB + alpha color stored as `0xRRGGBBAA` for zero-cost conversion into GPUI `Rgba`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbaHex(pub u32);

impl RgbaHex {
    pub const fn new(rrggbbaa: u32) -> Self {
        Self(rrggbbaa)
    }

    pub const fn rgb(rrggbb: u32) -> Self {
        Self((rrggbb << 8) | 0xff)
    }

    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self((self.0 & 0xffff_ff00) | (alpha as u32))
    }

    pub const fn r(self) -> u8 {
        ((self.0 >> 24) & 0xff) as u8
    }

    pub const fn g(self) -> u8 {
        ((self.0 >> 16) & 0xff) as u8
    }

    pub const fn b(self) -> u8 {
        ((self.0 >> 8) & 0xff) as u8
    }

    pub const fn a(self) -> u8 {
        (self.0 & 0xff) as u8
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Typography {
    pub sans: &'static str,
    pub mono: &'static str,
    pub editorial: &'static str,
    pub micro: f32,
    pub caption: f32,
    pub body: f32,
    pub label: f32,
    pub title: f32,
    pub headline: f32,
    pub editorial_sheet: f32,
}

impl Typography {
    pub fn scaled(scale: f32) -> Self {
        let s = scale.clamp(0.85, 1.20);
        Self {
            sans: "Inter",
            mono: "JetBrains Mono",
            editorial: "Instrument Serif",
            micro: (10.0 * s).round(),
            caption: (12.0 * s).round(),
            body: (14.0 * s).round(),
            label: (15.0 * s).round(),
            title: (18.0 * s).round(),
            headline: (22.0 * s).round(),
            editorial_sheet: (32.0 * s).round(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub bar_height: f32,
    pub radius_panel: f32,
    pub radius_card: f32,
    pub radius_tile: f32,
    pub radius_pill: f32,
    pub gap: f32,
    pub gap_small: f32,
    pub gap_tight: f32,
    pub margin: f32,
}

impl Metrics {
    pub fn scaled(scale: f32) -> Self {
        let s = scale.clamp(0.85, 1.20);
        Self {
            bar_height: (40.0 * s).round(),
            radius_panel: (20.0 * s).round(),
            radius_card: (16.0 * s).round(),
            radius_tile: (11.0 * s).round(),
            radius_pill: 999.0,
            gap: (16.0 * s).round(),
            gap_small: (10.0 * s).round(),
            gap_tight: (6.0 * s).round(),
            margin: (20.0 * s).round(),
        }
    }
}

/// Complete Caldera editorial glass token set.
#[derive(Debug, Clone, PartialEq)]
pub struct CalderaTheme {
    pub high_contrast: bool,
    pub reduced_effects: bool,
    pub accent_kind: Accent,
    pub scale: f32,

    // Ink
    pub ink: RgbaHex,
    pub ink_dim: RgbaHex,
    pub ink_faint: RgbaHex,
    pub on_accent: RgbaHex,

    // Accents & semantics
    pub copper: RgbaHex,
    pub copper_tint: RgbaHex,
    pub accent: RgbaHex,
    pub mint: RgbaHex,
    pub amber: RgbaHex,
    pub rose: RgbaHex,

    // Surfaces (translucent when compositor Liquid Glass is active, opaque in reduced/high-contrast)
    pub bar: RgbaHex,
    pub glass_top: RgbaHex,
    pub glass: RgbaHex,
    pub glass_deep: RgbaHex,
    pub card: RgbaHex,
    pub card_hover: RgbaHex,
    pub field: RgbaHex,
    pub control: RgbaHex,
    pub control_hover: RgbaHex,
    pub scrim: RgbaHex,

    // Hairline rims & dividers
    pub rim: RgbaHex,
    pub rim_highlight: RgbaHex,
    pub rim_strong: RgbaHex,
    pub divider: RgbaHex,

    pub typography: Typography,
    pub metrics: Metrics,
}

impl CalderaTheme {
    pub fn new(
        accent_kind: Accent,
        scale: f32,
        high_contrast: bool,
        reduced_effects: bool,
    ) -> Self {
        let accent = match accent_kind {
            Accent::Cyan => RgbaHex::rgb(0x82dcd8),
            Accent::Violet => RgbaHex::rgb(0xbba6ff),
            Accent::Mint => RgbaHex::rgb(0x94eab9),
        };
        let copper = if high_contrast {
            RgbaHex::rgb(0xffd19e)
        } else {
            RgbaHex::rgb(0xf3a56e)
        };
        // Over compositor Liquid Glass we keep sheet alpha lower so live-window blur breathes through;
        // reduced_effects and high_contrast use near-opaque petrol surfaces.
        let glass_alpha = if high_contrast {
            0xff
        } else if reduced_effects {
            0xf2
        } else {
            0xd8
        };

        Self {
            high_contrast,
            reduced_effects,
            accent_kind,
            scale,
            ink: if high_contrast {
                RgbaHex::rgb(0xffffff)
            } else {
                RgbaHex::rgb(0xf5edda)
            },
            ink_dim: if high_contrast {
                RgbaHex::rgb(0xedf5f4)
            } else {
                RgbaHex::rgb(0xb8c7c2)
            },
            ink_faint: if high_contrast {
                RgbaHex::rgb(0xd8e9e6)
            } else {
                RgbaHex::rgb(0x839691)
            },
            on_accent: RgbaHex::rgb(0x0b1617),
            copper,
            copper_tint: copper.with_alpha(if high_contrast { 0x48 } else { 0x2b }),
            accent,
            mint: RgbaHex::rgb(0x72e5b2),
            amber: RgbaHex::rgb(0xf2bf7c),
            rose: RgbaHex::rgb(0xf28b96),
            bar: if high_contrast {
                RgbaHex::rgb(0x080f11)
            } else {
                RgbaHex::rgb(0x0e1a1b).with_alpha(if reduced_effects { 0xf5 } else { 0xdc })
            },
            glass_top: if high_contrast {
                RgbaHex::rgb(0x0b1214)
            } else {
                RgbaHex::rgb(0x1b2e2e).with_alpha(glass_alpha)
            },
            glass: if high_contrast {
                RgbaHex::rgb(0x070d0f)
            } else {
                RgbaHex::rgb(0x101f20).with_alpha(glass_alpha)
            },
            glass_deep: if high_contrast {
                RgbaHex::rgb(0x060b0d)
            } else {
                RgbaHex::rgb(0x0b1617).with_alpha(0xf0)
            },
            card: if high_contrast {
                RgbaHex::rgb(0x101c1f)
            } else {
                RgbaHex::rgb(0x172a2b).with_alpha(0x80)
            },
            card_hover: if high_contrast {
                RgbaHex::rgb(0x18282c)
            } else {
                RgbaHex::rgb(0x213838).with_alpha(0xa8)
            },
            field: if high_contrast {
                RgbaHex::rgb(0x060c0e)
            } else {
                RgbaHex::rgb(0x0c1718).with_alpha(0xd0)
            },
            control: if high_contrast {
                RgbaHex::rgb(0x152326)
            } else {
                RgbaHex::rgb(0x1c2e2f).with_alpha(0xb0)
            },
            control_hover: if high_contrast {
                RgbaHex::rgb(0x1f3236)
            } else {
                RgbaHex::rgb(0x253b3c).with_alpha(0xd4)
            },
            scrim: RgbaHex::rgb(0x071113).with_alpha(if high_contrast { 0xcc } else { 0x80 }),
            rim: RgbaHex::rgb(0xf5edda).with_alpha(if high_contrast { 0xd8 } else { 0x2c }),
            rim_highlight: RgbaHex::rgb(0xf5edda).with_alpha(if high_contrast {
                0xf2
            } else {
                0x4d
            }),
            rim_strong: copper.with_alpha(if high_contrast { 0xf5 } else { 0x94 }),
            divider: RgbaHex::rgb(0xc2d6cc).with_alpha(if high_contrast { 0x8a } else { 0x24 }),
            typography: Typography::scaled(scale),
            metrics: Metrics::scaled(scale),
        }
    }
}

impl Default for CalderaTheme {
    fn default() -> Self {
        Self::new(Accent::Cyan, 1.0, false, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caldera_theme_respects_contrast_and_reduced_effects() {
        let normal = CalderaTheme::default();
        assert_eq!(normal.ink, RgbaHex::rgb(0xf5edda));
        assert_eq!(normal.copper, RgbaHex::rgb(0xf3a56e));
        assert!(normal.glass.a() < 0xf0);

        let reduced = CalderaTheme::new(Accent::Cyan, 1.0, false, true);
        assert!(reduced.glass.a() > normal.glass.a());

        let hc = CalderaTheme::new(Accent::Mint, 1.1, true, false);
        assert_eq!(hc.ink, RgbaHex::rgb(0xffffff));
        assert_eq!(hc.glass.a(), 0xff);
        assert_eq!(hc.accent, RgbaHex::rgb(0x94eab9));
    }
}
