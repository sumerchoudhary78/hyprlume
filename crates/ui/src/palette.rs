//! Wallpaper-derived tonal color scheme.
//!
//! A seed color (hue + chroma) is taken from the wallpaper's most prominent
//! colorful region, then every surface and accent tone is generated from it in
//! OKLCH, where lightness is perceptual: a tone at L=0.85 reads equally light
//! whatever the hue, so text contrast holds for any wallpaper.

use std::path::Path;
use std::sync::RwLock;

/// Hue (degrees) and chroma (OKLCH) of the scheme's seed color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seed {
    pub hue: f32,
    pub chroma: f32,
}

impl Seed {
    /// Calm blue used when there is no wallpaper or it has no usable color.
    pub const FALLBACK: Seed = Seed {
        hue: 255.0,
        chroma: 0.10,
    };
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// sRGB (0..1) -> OKLab.
fn rgb_to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (r, g, b) = (srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b));
    let l = 0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

/// OKLab -> linear-light sRGB, possibly out of gamut.
fn oklab_to_linear(l: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    (
        4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3,
        -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3,
        -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3,
    )
}

/// OKLCH -> `0xRRGGBB`, reducing chroma until the color fits in sRGB so the
/// hue and lightness are preserved instead of clipping channels.
pub fn oklch(l: f32, c: f32, hue: f32) -> u32 {
    let h = hue.to_radians();
    let mut chroma = c.max(0.0);
    let (mut r, mut g, mut b) = oklab_to_linear(l, chroma * h.cos(), chroma * h.sin());
    for _ in 0..24 {
        let inside = [r, g, b].iter().all(|v| (-0.0005..=1.0005).contains(v));
        if inside {
            break;
        }
        chroma *= 0.9;
        (r, g, b) = oklab_to_linear(l, chroma * h.cos(), chroma * h.sin());
    }
    let to_byte = |v: f32| (linear_to_srgb(v) * 255.0).round() as u32;
    (to_byte(r) << 16) | (to_byte(g) << 8) | to_byte(b)
}

/// Pick the seed from RGB pixels: the hue bin with the most colorful weight,
/// ignoring near-black, near-white and grey pixels.
pub fn seed_from_pixels(pixels: impl Iterator<Item = [u8; 3]>) -> Option<Seed> {
    const BINS: usize = 36;
    let mut weight = [0f32; BINS];
    let mut sin_sum = [0f32; BINS];
    let mut cos_sum = [0f32; BINS];
    let mut chroma_sum = [0f32; BINS];
    let mut count = [0u32; BINS];
    for [r, g, b] in pixels {
        let (l, a, bb) = rgb_to_oklab(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let c = (a * a + bb * bb).sqrt();
        if !(0.25..=0.92).contains(&l) || c < 0.04 {
            continue;
        }
        let hue = bb.atan2(a).to_degrees().rem_euclid(360.0);
        let bin = ((hue / 360.0) * BINS as f32) as usize % BINS;
        // Favour vivid pixels: a small saturated area beats a large muddy one.
        let w = c * c;
        weight[bin] += w;
        sin_sum[bin] += w * hue.to_radians().sin();
        cos_sum[bin] += w * hue.to_radians().cos();
        chroma_sum[bin] += c;
        count[bin] += 1;
    }
    // Smooth across neighbours so a hue split over two bins still wins.
    let best = (0..BINS).max_by(|&i, &j| {
        let score = |k: usize| {
            weight[(k + BINS - 1) % BINS] * 0.5 + weight[k] + weight[(k + 1) % BINS] * 0.5
        };
        score(i).total_cmp(&score(j))
    })?;
    if count[best] == 0 {
        return None;
    }
    Some(Seed {
        hue: sin_sum[best]
            .atan2(cos_sum[best])
            .to_degrees()
            .rem_euclid(360.0),
        chroma: chroma_sum[best] / count[best] as f32,
    })
}

/// Decode `path`, shrink it to fit `max_dimension` and re-encode as PNG
/// bytes, for wallpaper-picker thumbnails generated off the UI thread.
/// Returns `None` when the image cannot be decoded or encoded.
pub fn thumbnail_png(path: &Path, max_dimension: u32) -> Option<Vec<u8>> {
    use std::io::Cursor;
    let image = image::open(path).ok()?;
    let small = image.thumbnail(max_dimension.max(1), max_dimension.max(1));
    let mut bytes = Cursor::new(Vec::new());
    small.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

/// Decode `path`, downsample it and extract its seed color.
pub fn seed_from_image(path: &Path) -> Option<Seed> {
    let image = image::open(path).ok()?;
    let small = image.thumbnail(96, 96).to_rgb8();
    seed_from_pixels(small.pixels().map(|p| p.0))
}

static WALLPAPER_SEED: RwLock<Option<Seed>> = RwLock::new(None);

/// Record the wallpaper seed; themes built afterwards use it.
pub fn set_wallpaper_seed(seed: Seed) {
    if let Ok(mut slot) = WALLPAPER_SEED.write() {
        *slot = Some(seed);
    }
}

/// The wallpaper seed, or the fallback when none was set.
pub fn wallpaper_seed() -> Seed {
    WALLPAPER_SEED
        .read()
        .ok()
        .and_then(|slot| *slot)
        .unwrap_or(Seed::FALLBACK)
}

/// Dark tonal scheme generated from one seed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scheme {
    pub surface_lowest: u32,
    pub surface: u32,
    pub container: u32,
    pub container_high: u32,
    pub container_highest: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub primary_container: u32,
    pub on_primary_container: u32,
    pub tertiary: u32,
    pub on_surface: u32,
    pub on_surface_variant: u32,
    pub outline: u32,
    pub outline_variant: u32,
}

impl Scheme {
    pub fn dark(seed: Seed, high_contrast: bool) -> Self {
        let h = seed.hue;
        // Surfaces are near-neutral graphite with only a trace of the hue, so
        // the wallpaper color reads as an accent, not as mud over everything.
        let tint = seed.chroma.clamp(0.0, 0.12) * 0.12;
        let accent = seed.chroma.clamp(0.10, 0.17);
        let lift = if high_contrast { -0.04 } else { 0.0 };
        Self {
            surface_lowest: oklch(0.13 + lift, tint * 0.8, h),
            surface: oklch(0.175 + lift, tint, h),
            // Cards sit clearly above the surface (about 2 steps), controls above cards.
            container: oklch(0.245 + lift, tint * 1.1, h),
            container_high: oklch(0.30 + lift, tint * 1.2, h),
            container_highest: oklch(0.355 + lift, tint * 1.3, h),
            primary: oklch(if high_contrast { 0.86 } else { 0.78 }, accent, h),
            on_primary: oklch(0.20, accent * 0.5, h),
            primary_container: oklch(0.38, accent * 0.8, h),
            on_primary_container: oklch(0.94, accent * 0.35, h),
            tertiary: oklch(0.80, accent * 0.8, h + 70.0),
            on_surface: oklch(if high_contrast { 0.99 } else { 0.965 }, 0.008, h),
            on_surface_variant: oklch(if high_contrast { 0.92 } else { 0.84 }, 0.016, h),
            outline: oklch(if high_contrast { 0.80 } else { 0.70 }, 0.018, h),
            outline_variant: oklch(0.36, 0.015, h),
        }
    }

    /// Light tonal scheme from the same seed: surfaces descend from near-white
    /// so cards still separate from the surface, text darkens, and the accent
    /// deepens enough to carry white `on_primary` text and accent labels.
    pub fn light(seed: Seed, high_contrast: bool) -> Self {
        let h = seed.hue;
        let tint = seed.chroma.clamp(0.0, 0.12) * 0.12;
        let accent = seed.chroma.clamp(0.10, 0.17);
        let press = if high_contrast { -0.05 } else { 0.0 };
        Self {
            surface_lowest: oklch(0.905 + press, tint * 0.8, h),
            surface: oklch(0.97, tint, h),
            container: oklch(0.94, tint * 1.1, h),
            container_high: oklch(0.905 + press, tint * 1.2, h),
            container_highest: oklch(0.865 + press, tint * 1.3, h),
            primary: oklch(if high_contrast { 0.44 } else { 0.52 }, accent, h),
            on_primary: oklch(0.99, 0.008, h),
            primary_container: oklch(0.88, accent * 0.7, h),
            on_primary_container: oklch(0.22, accent * 0.6, h),
            tertiary: oklch(0.60, accent * 0.8, h + 70.0),
            on_surface: oklch(if high_contrast { 0.12 } else { 0.17 }, 0.010, h),
            on_surface_variant: oklch(if high_contrast { 0.26 } else { 0.34 }, 0.016, h),
            outline: oklch(if high_contrast { 0.34 } else { 0.42 }, 0.018, h),
            outline_variant: oklch(0.79, 0.015, h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(rgb: u32) -> f32 {
        let c = |shift: u32| srgb_to_linear(((rgb >> shift) & 0xff) as f32 / 255.0);
        0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0)
    }

    fn contrast(a: u32, b: u32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn oklch_round_trips_grey_and_stays_in_gamut() {
        assert_eq!(oklch(0.0, 0.0, 0.0), 0x000000);
        assert_eq!(oklch(1.0, 0.0, 0.0), 0xffffff);
        // An impossible chroma is reduced, not clipped into another hue.
        let vivid = oklch(0.7, 0.5, 30.0);
        assert!(vivid >> 16 > 0xc0, "red channel dominates: {vivid:06x}");
    }

    #[test]
    fn seed_follows_the_most_colorful_hue() {
        // Mostly dark teal-grey with a vivid orange patch: orange wins.
        let pixels =
            std::iter::repeat_n([20, 40, 45], 900).chain(std::iter::repeat_n([235, 120, 50], 100));
        let seed = seed_from_pixels(pixels).expect("seed");
        assert!(
            (30.0..75.0).contains(&seed.hue),
            "orange hue, got {}",
            seed.hue
        );

        let grey = std::iter::repeat_n([128, 128, 128], 500);
        assert_eq!(seed_from_pixels(grey), None);
    }

    #[test]
    fn thumbnail_png_shrinks_and_rejects_undecodable_images() {
        assert_eq!(
            thumbnail_png(Path::new("/nonexistent/hyprlume.jpg"), 64),
            None
        );
        let dir = std::env::temp_dir().join(format!("hyprlume-thumb-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.png");
        let image = image::RgbaImage::new(64, 48);
        image.save(&path).unwrap();
        let thumb = thumbnail_png(&path, 16).expect("thumbnail");
        let decoded = image::load_from_memory(&thumb).unwrap();
        assert!(decoded.width() <= 16 && decoded.height() <= 16);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_hue_keeps_readable_text_on_every_surface() {
        for hue in (0..360).step_by(15) {
            for chroma in [0.02, 0.1, 0.25] {
                let s = Scheme::dark(
                    Seed {
                        hue: hue as f32,
                        chroma,
                    },
                    false,
                );
                for surface in [s.surface, s.container, s.container_high] {
                    assert!(contrast(s.on_surface, surface) >= 7.0, "hue {hue}");
                    assert!(contrast(s.on_surface_variant, surface) >= 4.5, "hue {hue}");
                    // Captions and hints use `outline`; they must stay readable too.
                    assert!(contrast(s.outline, surface) >= 4.5, "hue {hue}");
                }
                assert!(contrast(s.on_primary, s.primary) >= 4.5, "hue {hue}");
                // Cards must visibly separate from the surface they sit on.
                assert!(contrast(s.container, s.surface) >= 1.15, "hue {hue}");
                assert!(contrast(s.primary, s.surface) >= 4.5, "hue {hue}");
            }
        }
    }

    #[test]
    fn every_hue_keeps_readable_text_on_light_surfaces() {
        for hue in (0..360).step_by(15) {
            for chroma in [0.02, 0.1, 0.25] {
                let s = Scheme::light(
                    Seed {
                        hue: hue as f32,
                        chroma,
                    },
                    false,
                );
                for surface in [
                    s.surface,
                    s.container,
                    s.container_high,
                    s.container_highest,
                ] {
                    assert!(contrast(s.on_surface, surface) >= 7.0, "hue {hue}");
                    assert!(contrast(s.on_surface_variant, surface) >= 4.5, "hue {hue}");
                    assert!(contrast(s.outline, surface) >= 4.5, "hue {hue}");
                }
                assert!(contrast(s.on_primary, s.primary) >= 4.5, "hue {hue}");
                assert!(
                    contrast(s.on_primary_container, s.primary_container) >= 4.5,
                    "hue {hue}"
                );
                assert!(contrast(s.primary, s.surface) >= 4.5, "hue {hue}");
                // Elevation still separates: each step is visibly darker.
                assert!(luminance(s.surface) > luminance(s.container), "hue {hue}");
                assert!(
                    luminance(s.container) > luminance(s.container_high),
                    "hue {hue}"
                );
                assert!(
                    luminance(s.container_high) > luminance(s.container_highest),
                    "hue {hue}"
                );
            }
        }
    }
}
