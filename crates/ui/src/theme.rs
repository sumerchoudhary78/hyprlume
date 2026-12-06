//! Caldera Prism × Liquid Glass design tokens, typography, metrics, and layer-shell namespaces.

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
            body: (13.5 * s).round(),
            label: (15.0 * s).round(),
            title: (18.0 * s).round(),
            headline: (22.0 * s).round(),
            editorial_sheet: (30.0 * s).round(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Total reserved height for the floating 3-island top bar (`10px` top gap + `38px` capsules + `4px` bottom breathing room).
    pub bar_height: f32,
    /// Height of each floating glass island capsule in the top bar.
    pub island_height: f32,
    /// Outer Liquid Glass sheet radius (concentric with `radius_card` + `padding`).
    pub radius_panel: f32,
    /// Recessed inner card radius (`radius_panel - 12px`).
    pub radius_card: f32,
    /// Bento tile / row radius.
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
            bar_height: (52.0 * s).round(),
            island_height: (38.0 * s).round(),
            radius_panel: (26.0 * s).round(),
            radius_card: (16.0 * s).round(),
            radius_tile: (14.0 * s).round(),
            radius_pill: 999.0,
            gap: (16.0 * s).round(),
            gap_small: (10.0 * s).round(),
            gap_tight: (6.0 * s).round(),
            margin: (18.0 * s).round(),
        }
    }
}

/// Complete Caldera Prism × Liquid Glass token set.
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
    pub accent_tint: RgbaHex,
    pub mint: RgbaHex,
    pub amber: RgbaHex,
    pub rose: RgbaHex,

    // Translucent Liquid Glass & recessed smoked-obsidian surfaces
    pub bar: RgbaHex,
    pub island: RgbaHex,
    pub island_hover: RgbaHex,
    pub glass_top: RgbaHex,
    pub glass: RgbaHex,
    pub glass_deep: RgbaHex,
    pub card: RgbaHex,
    pub card_hover: RgbaHex,
    pub field: RgbaHex,
    pub control: RgbaHex,
    pub control_hover: RgbaHex,
    pub scrim: RgbaHex,

    // Optical specular rims & dividers
    pub rim: RgbaHex,
    pub rim_specular: RgbaHex,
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
            Accent::Cyan => RgbaHex::rgb(0x7ce8e0),
            Accent::Violet => RgbaHex::rgb(0xc0abff),
            Accent::Mint => RgbaHex::rgb(0x8ff0b8),
        };
        let copper = if high_contrast {
            RgbaHex::rgb(0xffd4a3)
        } else {
            RgbaHex::rgb(0xf59e6c)
        };

        // True Liquid Glass: keep outer shell alpha airy (~58% over live refracted blur)
        // while reduced_effects and high_contrast step up to near-opaque/solid petrol.
        let glass_alpha = if high_contrast {
            0xff
        } else if reduced_effects {
            0xf2
        } else {
            0x96
        };
        let island_alpha = if high_contrast {
            0xff
        } else if reduced_effects {
            0xf4
        } else {
            0xa4
        };

        Self {
            high_contrast,
            reduced_effects,
            accent_kind,
            scale,
            ink: if high_contrast {
                RgbaHex::rgb(0xffffff)
            } else {
                RgbaHex::rgb(0xf7f1e3)
            },
            ink_dim: if high_contrast {
                RgbaHex::rgb(0xedf6f5)
            } else {
                RgbaHex::rgb(0xb4c7c3)
            },
            ink_faint: if high_contrast {
                RgbaHex::rgb(0xd8eae7)
            } else {
                RgbaHex::rgb(0x7e9490)
            },
            on_accent: RgbaHex::rgb(0x091315),
            copper,
            copper_tint: copper.with_alpha(if high_contrast { 0x52 } else { 0x2e }),
            accent,
            accent_tint: accent.with_alpha(if high_contrast { 0x48 } else { 0x26 }),
            mint: RgbaHex::rgb(0x6ee7b7),
            amber: RgbaHex::rgb(0xf5c378),
            rose: RgbaHex::rgb(0xf48b99),
            // Transparent bar canvas so floating glass islands breathe over wallpaper/windows
            bar: RgbaHex::new(0x0000_0000),
            island: if high_contrast {
                RgbaHex::rgb(0x070e10)
            } else {
                RgbaHex::rgb(0x0b1618).with_alpha(island_alpha)
            },
            island_hover: if high_contrast {
                RgbaHex::rgb(0x111f23)
            } else {
                RgbaHex::rgb(0x142629).with_alpha(if reduced_effects { 0xfa } else { 0xc6 })
            },
            glass_top: if high_contrast {
                RgbaHex::rgb(0x0c1417)
            } else {
                RgbaHex::rgb(0x172b2d).with_alpha(glass_alpha)
            },
            glass: if high_contrast {
                RgbaHex::rgb(0x070d0f)
            } else {
                RgbaHex::rgb(0x0a1416).with_alpha(glass_alpha)
            },
            glass_deep: if high_contrast {
                RgbaHex::rgb(0x050a0c)
            } else {
                RgbaHex::rgb(0x071012).with_alpha(if reduced_effects { 0xf4 } else { 0xc4 })
            },
            card: if high_contrast {
                RgbaHex::rgb(0x101d20)
            } else {
                RgbaHex::rgb(0x132426).with_alpha(if reduced_effects { 0xec } else { 0x82 })
            },
            card_hover: if high_contrast {
                RgbaHex::rgb(0x192c30)
            } else {
                RgbaHex::rgb(0x1c3437).with_alpha(if reduced_effects { 0xf5 } else { 0xad })
            },
            field: if high_contrast {
                RgbaHex::rgb(0x060c0e)
            } else {
                RgbaHex::rgb(0x081113).with_alpha(if reduced_effects { 0xf2 } else { 0xb8 })
            },
            control: if high_contrast {
                RgbaHex::rgb(0x152528)
            } else {
                RgbaHex::rgb(0x182b2d).with_alpha(if reduced_effects { 0xef } else { 0x9c })
            },
            control_hover: if high_contrast {
                RgbaHex::rgb(0x20363b)
            } else {
                RgbaHex::rgb(0x233d40).with_alpha(if reduced_effects { 0xf8 } else { 0xc8 })
            },
            scrim: RgbaHex::rgb(0x060e10).with_alpha(if high_contrast { 0xd0 } else { 0x6e }),
            rim: RgbaHex::rgb(0xdff0ec).with_alpha(if high_contrast { 0xdc } else { 0x28 }),
            rim_specular: RgbaHex::rgb(0xffffff).with_alpha(if high_contrast {
                0xf5
            } else {
                0x56
            }),
            rim_highlight: RgbaHex::rgb(0xf7f1e3).with_alpha(if high_contrast {
                0xf5
            } else {
                0x46
            }),
            rim_strong: copper.with_alpha(if high_contrast { 0xf5 } else { 0xb4 }),
            divider: RgbaHex::rgb(0xc8dcd6).with_alpha(if high_contrast { 0x8e } else { 0x22 }),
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
        assert_eq!(normal.ink, RgbaHex::rgb(0xf7f1e3));
        assert_eq!(normal.copper, RgbaHex::rgb(0xf59e6c));
        assert!(normal.glass.a() < 0xb0);

        let reduced = CalderaTheme::new(Accent::Cyan, 1.0, false, true);
        assert!(reduced.glass.a() > normal.glass.a());

        let hc = CalderaTheme::new(Accent::Mint, 1.1, true, false);
        assert_eq!(hc.ink, RgbaHex::rgb(0xffffff));
        assert_eq!(hc.glass.a(), 0xff);
        assert_eq!(hc.accent, RgbaHex::rgb(0x8ff0b8));
    }
}
