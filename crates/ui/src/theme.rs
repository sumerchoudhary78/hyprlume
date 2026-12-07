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
    pub const RAIL: &'static str = "hyprlume-rail";
    pub const DRAWER_TOP: &'static str = "hyprlume-drawer-top";
    pub const DRAWER_BOTTOM: &'static str = "hyprlume-drawer-bottom";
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
    /// Width of the left vertical Liquid Glass navigation rail.
    pub rail_width: f32,
    /// Bottom radius of the morphing dashboard drawer.
    pub radius_drawer: f32,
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
            rail_width: (56.0 * s).round(),
            radius_drawer: (24.0 * s).round(),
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
            Accent::Cyan => RgbaHex::rgb(0x82dcd8),
            Accent::Violet => RgbaHex::rgb(0xc0abff),
            Accent::Mint => RgbaHex::rgb(0x72e5b2),
        };
        let copper = if high_contrast {
            RgbaHex::rgb(0xffd4a3)
        } else {
            RgbaHex::rgb(0xf3a56e)
        };

        // Pure optical Liquid Glass: one crystal-clear fill (`rgba(14, 24, 30, 0.42)`)
        // floating over the live refracted backdrop. High contrast and reduced effects
        // intentionally fall back to opaque, legible surfaces.
        let glass = if high_contrast {
            RgbaHex::rgb(0x070d0f)
        } else if reduced_effects {
            RgbaHex::rgb(0x0e1a1c)
        } else {
            RgbaHex::rgb(0x0e181e).with_alpha(0x6b)
        };
        let glass_top = if high_contrast {
            RgbaHex::rgb(0x0c1417)
        } else if reduced_effects {
            RgbaHex::rgb(0x132225)
        } else {
            RgbaHex::rgb(0x1a2b31).with_alpha(0x5a)
        };
        // Recessed inner wells: `rgba(8, 16, 20, 0.34)`.
        let glass_deep = if high_contrast {
            RgbaHex::rgb(0x050a0c)
        } else if reduced_effects {
            RgbaHex::rgb(0x081014).with_alpha(0xf2)
        } else {
            RgbaHex::rgb(0x081014).with_alpha(0x57)
        };
        let island = if high_contrast {
            RgbaHex::rgb(0x070e10)
        } else if reduced_effects {
            RgbaHex::rgb(0x101c22).with_alpha(0xf4)
        } else {
            RgbaHex::rgb(0x101c22).with_alpha(0x8c)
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
            mint: RgbaHex::rgb(0x72e5b2),
            amber: RgbaHex::rgb(0xf5c378),
            rose: RgbaHex::rgb(0xf48b99),
            // Transparent bar canvas so floating glass islands breathe over wallpaper/windows
            bar: RgbaHex::new(0x0000_0000),
            island,
            island_hover: if high_contrast {
                RgbaHex::rgb(0x111f23)
            } else {
                RgbaHex::rgb(0x1a2c33).with_alpha(if reduced_effects { 0xfa } else { 0xb8 })
            },
            glass_top,
            glass,
            glass_deep,
            card: if high_contrast {
                RgbaHex::rgb(0x101d20)
            } else {
                RgbaHex::rgb(0x101c22).with_alpha(if reduced_effects { 0xec } else { 0x66 })
            },
            card_hover: if high_contrast {
                RgbaHex::rgb(0x192c30)
            } else {
                RgbaHex::rgb(0x1a2c33).with_alpha(if reduced_effects { 0xf5 } else { 0x8e })
            },
            field: if high_contrast {
                RgbaHex::rgb(0x060c0e)
            } else if reduced_effects {
                RgbaHex::rgb(0x081014).with_alpha(0xf2)
            } else {
                RgbaHex::rgb(0x081014).with_alpha(0x57)
            },
            control: if high_contrast {
                RgbaHex::rgb(0x152528)
            } else {
                RgbaHex::rgb(0x16262c).with_alpha(if reduced_effects { 0xef } else { 0x80 })
            },
            control_hover: if high_contrast {
                RgbaHex::rgb(0x20363b)
            } else {
                RgbaHex::rgb(0x20363d).with_alpha(if reduced_effects { 0xf8 } else { 0xa8 })
            },
            scrim: RgbaHex::rgb(0x060e10).with_alpha(if high_contrast { 0xd0 } else { 0x6e }),
            // Hairline luminous specular rim: 1px white at 28%, 48% where light catches.
            rim: RgbaHex::rgb(0xffffff).with_alpha(if high_contrast { 0xdc } else { 0x47 }),
            rim_specular: RgbaHex::rgb(0xffffff).with_alpha(if high_contrast {
                0xf5
            } else {
                0x7a
            }),
            rim_highlight: RgbaHex::rgb(0xf7f1e3).with_alpha(if high_contrast {
                0xf5
            } else {
                0x3c
            }),
            rim_strong: copper.with_alpha(if high_contrast { 0xf5 } else { 0xb4 }),
            // Subtle 14% white hairline used around recessed glass wells.
            divider: RgbaHex::rgb(0xffffff).with_alpha(if high_contrast { 0x8e } else { 0x24 }),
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
        assert_eq!(normal.copper, RgbaHex::rgb(0xf3a56e));
        assert!(normal.glass.a() < 0xb0);

        let reduced = CalderaTheme::new(Accent::Cyan, 1.0, false, true);
        assert!(reduced.glass.a() > normal.glass.a());

        let hc = CalderaTheme::new(Accent::Mint, 1.1, true, false);
        assert_eq!(hc.ink, RgbaHex::rgb(0xffffff));
        assert_eq!(hc.glass.a(), 0xff);
        assert_eq!(hc.accent, RgbaHex::rgb(0x72e5b2));
    }

    #[test]
    fn liquid_glass_tokens_match_optical_spec() {
        let normal = CalderaTheme::default();
        // Primary optical glass: rgba(14, 24, 30, 0.42) -> alpha 107.
        assert_eq!(normal.glass, RgbaHex::rgb(0x0e181e).with_alpha(107));
        assert_eq!(normal.glass.a(), (0.42_f32 * 255.0).round() as u8);
        // Hairline specular rim 28%, active catch 48%.
        assert_eq!(normal.rim, RgbaHex::rgb(0xffffff).with_alpha(71));
        assert_eq!(normal.rim_specular, RgbaHex::rgb(0xffffff).with_alpha(122));
        // Recessed wells rgba(8, 16, 20, 0.34) with a 14% white hairline.
        assert_eq!(normal.glass_deep, RgbaHex::rgb(0x081014).with_alpha(87));
        assert_eq!(normal.field, RgbaHex::rgb(0x081014).with_alpha(87));
        assert_eq!(normal.divider, RgbaHex::rgb(0xffffff).with_alpha(36));
        // Signature accents.
        assert_eq!(normal.copper, RgbaHex::rgb(0xf3a56e));
        assert_eq!(normal.mint, RgbaHex::rgb(0x72e5b2));
        assert_eq!(normal.accent, RgbaHex::rgb(0x82dcd8));

        let hc = CalderaTheme::new(Accent::Cyan, 1.0, true, false);
        assert_eq!(hc.glass, RgbaHex::rgb(0x070d0f));
        assert_eq!(hc.glass.a(), 0xff, "high contrast glass must be opaque");

        let reduced = CalderaTheme::new(Accent::Cyan, 1.0, false, true);
        assert_eq!(reduced.glass, RgbaHex::rgb(0x0e1a1c));
        assert!(
            reduced.glass.a() > normal.glass.a(),
            "reduced effects glass must be more opaque than normal glass"
        );
    }

    #[test]
    fn layer_namespaces_are_unique_and_prefixed() {
        let namespaces = [
            LayerNamespaces::BAR,
            LayerNamespaces::SHEET,
            LayerNamespaces::OSD,
            LayerNamespaces::POPUP,
            LayerNamespaces::AUTH,
            LayerNamespaces::RAIL,
            LayerNamespaces::DRAWER_TOP,
            LayerNamespaces::DRAWER_BOTTOM,
        ];
        assert_eq!(LayerNamespaces::RAIL, "hyprlume-rail");
        assert_eq!(LayerNamespaces::DRAWER_TOP, "hyprlume-drawer-top");
        assert_eq!(LayerNamespaces::DRAWER_BOTTOM, "hyprlume-drawer-bottom");
        for namespace in namespaces {
            assert!(
                namespace.starts_with("hyprlume-"),
                "{namespace} must be hyprlume-prefixed"
            );
        }
        let mut unique = namespaces.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), namespaces.len(), "namespaces must be unique");
    }

    #[test]
    fn rail_and_drawer_metrics_scale_from_baseline() {
        let metrics = Metrics::scaled(1.0);
        assert_eq!(metrics.rail_width, 56.0);
        assert_eq!(metrics.radius_drawer, 24.0);

        let large = Metrics::scaled(1.2);
        assert_eq!(large.rail_width, 67.0);
        assert_eq!(large.radius_drawer, 29.0);
    }
}
