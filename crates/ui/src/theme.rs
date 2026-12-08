//! Frame design tokens (wallpaper-tonal), typography, metrics, and layer-shell namespaces.

use crate::palette::{wallpaper_seed, Scheme, Seed};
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
    /// Screen-frame edges and corner fillets.
    pub const FRAME: &'static str = "hyprlume-frame";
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
    /// Display face for sheet titles. Graphite uses the UI sans at a heavier weight.
    pub editorial: &'static str,
    /// Lucide line-icon font, bundled with the shell.
    pub icons: &'static str,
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
            // Labels and numerals use the UI face too; a second family read as noise.
            mono: "Inter",
            editorial: "Inter",
            icons: "lucide",
            // One step larger than before: Inter below 13 px renders thin and
            // soft on dark surfaces with grayscale antialiasing.
            micro: (12.0 * s).round(),
            caption: (13.0 * s).round(),
            body: (14.0 * s).round(),
            label: (16.0 * s).round(),
            title: (18.0 * s).round(),
            headline: (24.0 * s).round(),
            editorial_sheet: (21.0 * s).round(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Total height reserved by the floating top bar: `bar_gap` + `island_height`.
    pub bar_height: f32,
    /// Height of the floating glass top bar itself.
    pub island_height: f32,
    /// Gap between the screen edge and the floating bar (and bar -> sheets).
    pub bar_gap: f32,
    /// Sheet radius. Must match `geometry-corner-radius` of the compositor
    /// layer-rule, or the blur shows past the rounded glass at the corners.
    pub radius_panel: f32,
    /// Inner card radius (`radius_panel - padding` for concentric corners).
    pub radius_card: f32,
    pub radius_tile: f32,
    pub radius_pill: f32,
    /// Legacy vertical rail width, kept for config compatibility.
    pub rail_width: f32,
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
            bar_height: (40.0 * s).round(),
            island_height: (40.0 * s).round(),
            bar_gap: 0.0,
            radius_panel: 22.0,
            radius_card: 14.0,
            radius_tile: 12.0,
            radius_pill: 999.0,
            rail_width: (56.0 * s).round(),
            radius_drawer: 22.0,
            gap: (14.0 * s).round(),
            gap_small: (10.0 * s).round(),
            gap_tight: (6.0 * s).round(),
            margin: (16.0 * s).round(),
        }
    }
}

/// Complete token set for the frame design.
///
/// Every color is generated from one seed (the wallpaper's dominant color, or
/// a fixed accent) by `palette::Scheme`. Surfaces are opaque: drawers morph
/// out of the screen frame, and translucency would show their final rectangle
/// through the compositor blur before the shape has grown into it.
#[derive(Debug, Clone, PartialEq)]
pub struct CalderaTheme {
    pub high_contrast: bool,
    pub reduced_effects: bool,
    /// Dark (`true`, the historical default) or light tonal scheme. The seed
    /// (wallpaper or fixed accent) is identical either way.
    pub dark: bool,
    pub accent_kind: Accent,
    pub scale: f32,

    // Ink
    pub ink: RgbaHex,
    pub ink_dim: RgbaHex,
    pub ink_faint: RgbaHex,
    pub on_accent: RgbaHex,

    // The single accent and semantic colors
    pub accent: RgbaHex,
    pub accent_tint: RgbaHex,
    pub mint: RgbaHex,
    pub amber: RgbaHex,
    pub rose: RgbaHex,

    // Glass surfaces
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

    // Edges
    pub rim: RgbaHex,
    pub rim_specular: RgbaHex,
    pub rim_highlight: RgbaHex,
    pub rim_strong: RgbaHex,
    pub divider: RgbaHex,

    /// Text on `accent_tint` (primary container).
    pub on_accent_container: RgbaHex,
    /// Secondary accent hue, for variety in charts and media.
    pub tertiary: RgbaHex,

    pub typography: Typography,
    pub metrics: Metrics,
}

/// Seed for a fixed (non-wallpaper) accent choice.
fn fixed_seed(accent: Accent) -> Seed {
    let hue = match accent {
        Accent::Dynamic => return wallpaper_seed(),
        Accent::Blue => 255.0,
        Accent::Cyan => 215.0,
        Accent::Violet => 300.0,
        Accent::Mint => 160.0,
    };
    Seed { hue, chroma: 0.12 }
}

impl CalderaTheme {
    pub fn new(
        accent_kind: Accent,
        scale: f32,
        high_contrast: bool,
        reduced_effects: bool,
    ) -> Self {
        Self::with_mode(accent_kind, scale, high_contrast, reduced_effects, true)
    }

    /// Theme in an explicit dark/light mode (see `Appearance::app_color`).
    pub fn with_mode(
        accent_kind: Accent,
        scale: f32,
        high_contrast: bool,
        reduced_effects: bool,
        dark: bool,
    ) -> Self {
        let seed = fixed_seed(accent_kind);
        let s = if dark {
            Scheme::dark(seed, high_contrast)
        } else {
            Scheme::light(seed, high_contrast)
        };
        let c = RgbaHex::rgb;
        let none = RgbaHex::new(0);
        Self {
            high_contrast,
            reduced_effects,
            dark,
            accent_kind,
            scale,
            ink: c(s.on_surface),
            ink_dim: c(s.on_surface_variant),
            ink_faint: c(s.outline),
            on_accent: c(s.on_primary),
            accent: c(s.primary),
            accent_tint: c(s.primary_container),
            mint: c(0x7fd8a0),
            amber: c(0xf0c060),
            rose: c(0xffb4ab),
            // The frame and everything attached to it share one opaque surface,
            // so drawers read as part of the frame rather than floating cards.
            bar: c(s.surface),
            island: c(s.surface),
            island_hover: c(s.container_high),
            glass_top: c(s.surface),
            glass: c(s.surface),
            glass_deep: none,
            card: c(s.container),
            card_hover: c(s.container_high),
            field: c(s.surface_lowest),
            control: c(s.container_high),
            control_hover: c(s.container_highest),
            scrim: RgbaHex::rgb(0x000000).with_alpha(0x66),
            rim: none,
            rim_specular: none,
            rim_highlight: none,
            rim_strong: c(s.primary),
            divider: c(s.outline_variant),
            on_accent_container: c(s.on_primary_container),
            tertiary: c(s.tertiary),
            typography: Typography::scaled(scale),
            metrics: Metrics::scaled(scale),
        }
    }
}

impl Default for CalderaTheme {
    fn default() -> Self {
        Self::new(Accent::Dynamic, 1.0, false, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_are_opaque_and_accents_follow_the_seed() {
        let blue = CalderaTheme::new(Accent::Blue, 1.0, false, false);
        let violet = CalderaTheme::new(Accent::Violet, 1.0, false, false);
        assert_eq!(blue.glass.a(), 0xff);
        assert_eq!(blue.card.a(), 0xff);
        assert_ne!(blue.accent, violet.accent);
        // Frame and drawers share one surface color.
        assert_eq!(blue.bar, blue.glass);
    }

    #[test]
    fn light_mode_inverts_surfaces_but_keeps_the_seed() {
        let dark = CalderaTheme::new(Accent::Blue, 1.0, false, false);
        let light = CalderaTheme::with_mode(Accent::Blue, 1.0, false, false, false);
        assert!(dark.dark && !light.dark);
        assert_eq!(light.glass.a(), 0xff);
        assert_eq!(light.card.a(), 0xff);
        assert_eq!(light.bar, light.glass);
        let sum = |c: RgbaHex| c.r() as u32 + c.g() as u32 + c.b() as u32;
        assert!(
            sum(light.ink) < sum(dark.ink),
            "light mode ink must be dark"
        );
        assert!(
            sum(light.glass) > sum(dark.glass),
            "light mode surfaces lighten"
        );
        // Same accent seed in both modes: hues stay related, tones differ.
        assert_ne!(light.accent, dark.accent);
        assert!(CalderaTheme::new(Accent::Blue, 1.0, false, false).dark);
    }

    #[test]
    fn high_contrast_brightens_text() {
        let normal = CalderaTheme::new(Accent::Mint, 1.0, false, false);
        let hc = CalderaTheme::new(Accent::Mint, 1.0, true, false);
        let sum = |c: RgbaHex| c.r() as u32 + c.g() as u32 + c.b() as u32;
        assert!(sum(hc.ink) >= sum(normal.ink));
        assert!(sum(hc.ink_dim) > sum(normal.ink_dim));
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
            LayerNamespaces::FRAME,
        ];
        for namespace in namespaces {
            assert!(namespace.starts_with("hyprlume-"), "{namespace}");
        }
        let mut unique = namespaces.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), namespaces.len(), "namespaces must be unique");
    }
}
