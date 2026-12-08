//! Lucide line icons (ISC, bundled as `assets/fonts/lucide/lucide.ttf`).
//!
//! Each constant is the glyph's private-use codepoint in the bundled font;
//! render it with the `icons` font family (see `gpui_components::icon`).

pub const X: &str = "\u{e1b2}";
pub const CHEVRON_LEFT: &str = "\u{e06e}";
pub const CHEVRON_RIGHT: &str = "\u{e06f}";
pub const CHEVRON_DOWN: &str = "\u{e06d}";
pub const MINUS: &str = "\u{e11c}";
pub const PLUS: &str = "\u{e13d}";
pub const SKIP_BACK: &str = "\u{e15f}";
pub const SKIP_FORWARD: &str = "\u{e160}";
pub const PLAY: &str = "\u{e13c}";
pub const PAUSE: &str = "\u{e12e}";
pub const WIFI: &str = "\u{e1ae}";
pub const WIFI_OFF: &str = "\u{e1af}";
pub const BLUETOOTH: &str = "\u{e05c}";
pub const BLUETOOTH_OFF: &str = "\u{e1b9}";
pub const MOON: &str = "\u{e11e}";
/// Lucide `sun-moon`: scheduled warm light (Night Light).
pub const SUN_MOON: &str = "\u{e2b2}";
/// Lucide `contrast`: half-filled circle for the dark/light toggle.
pub const CONTRAST: &str = "\u{e09d}";
/// Lucide `coffee`: staying awake (Keep Awake tile).
pub const COFFEE: &str = "\u{e096}";
pub const POWER: &str = "\u{e140}";
pub const VOLUME: &str = "\u{e1ab}";
pub const VOLUME_MUTED: &str = "\u{e1ac}";
pub const BATTERY: &str = "\u{e053}";
pub const BATTERY_CHARGING: &str = "\u{e054}";
pub const BATTERY_LOW: &str = "\u{e056}";
pub const BELL: &str = "\u{e059}";
pub const BELL_OFF: &str = "\u{e05a}";
pub const GRID: &str = "\u{e0ff}";
pub const SEARCH: &str = "\u{e151}";
pub const CHECK: &str = "\u{e06c}";
pub const SUN: &str = "\u{e178}";
pub const MONITOR: &str = "\u{e11d}";
pub const CPU: &str = "\u{e0a9}";
pub const MEMORY: &str = "\u{e445}";
pub const DISK: &str = "\u{e0ed}";
pub const THERMOMETER: &str = "\u{e186}";
pub const SETTINGS: &str = "\u{e154}";
pub const LOCK: &str = "\u{e10b}";
pub const LOG_OUT: &str = "\u{e10e}";
pub const RESTART: &str = "\u{e148}";
pub const CLIPBOARD: &str = "\u{e085}";
pub const CAMERA: &str = "\u{e064}";
pub const APP_WINDOW: &str = "\u{e426}";
pub const FULLSCREEN: &str = "\u{e534}";
/// Lucide `picture-in-picture-2`: a small window floating over content.
pub const FLOAT: &str = "\u{e3af}";
/// Lucide `columns-2`.
pub const COLUMNS: &str = "\u{e098}";
/// Lucide `align-center-horizontal`.
pub const ALIGN_CENTER_HORIZONTAL: &str = "\u{e26c}";
/// Lucide `arrow-right-to-line`.
pub const ARROW_RIGHT_TO_LINE: &str = "\u{e459}";
pub const LAYERS: &str = "\u{e529}";
pub const SPARKLES: &str = "\u{e412}";
pub const MUSIC: &str = "\u{e122}";
pub const ZAP: &str = "\u{e1b4}";
pub const GAUGE: &str = "\u{e1bf}";
pub const LEAF: &str = "\u{e2de}";
pub const MIC: &str = "\u{e118}";
pub const MIC_OFF: &str = "\u{e119}";
pub const HEADPHONES: &str = "\u{e0f1}";
pub const ELLIPSIS: &str = "\u{e0b6}";
pub const TRASH: &str = "\u{e18e}";
pub const REFRESH: &str = "\u{e145}";
pub const KEYBOARD: &str = "\u{e284}";
pub const CALENDAR: &str = "\u{e063}";
pub const TERMINAL: &str = "\u{e20a}";
pub const ENTER: &str = "\u{e0a1}";
pub const COMMAND: &str = "\u{e09a}";
pub const SLIDERS: &str = "\u{e29a}";
pub const PANEL_TOP: &str = "\u{e435}";
pub const INFO: &str = "\u{e0f9}";
pub const CALCULATOR: &str = "\u{e1bc}";
pub const IMAGE: &str = "\u{e0f6}";
pub const MESSAGE: &str = "\u{e117}";

/// True when `s` is a single glyph from the bundled icon font.
pub fn is_icon(s: &str) -> bool {
    let mut chars = s.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if ('\u{e000}'..='\u{f8ff}').contains(&c))
}

/// Translate the pre-Graphite placeholder glyphs and two-letter badges that
/// sheet code still passes around into real icons.
pub fn from_legacy(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
        "×" | "x" => X,
        "‹" => CHEVRON_LEFT,
        "›" => CHEVRON_RIGHT,
        "−" | "-" => MINUS,
        "+" => PLUS,
        "⏮" => SKIP_BACK,
        "⏭" => SKIP_FORWARD,
        "⏯" | "▶" => PLAY,
        "⏸" => PAUSE,
        "⌁" | "≋" | "WF" => WIFI,
        "ᛒ" | "BT" => BLUETOOTH,
        "◉" | "DN" => MOON,
        "⏻" => POWER,
        "♪" | "AU" => VOLUME,
        "▮" => BATTERY,
        "✳" => BELL,
        "▦" | "▤" => GRID,
        "⌕" => SEARCH,
        "↵" => ENTER,
        "◔" => GAUGE,
        "LG" => SPARKLES,
        "DT" => CLIPBOARD,
        "TR" => LAYERS,
        _ => return None,
    })
}

/// The icon glyph for `symbol`, if it already is one or is a known legacy glyph.
pub fn resolve(symbol: &str) -> Option<&str> {
    if is_icon(symbol) {
        Some(symbol)
    } else {
        from_legacy(symbol)
    }
}

/// Lucide `screen-share`.
pub const SCREEN_SHARE: &str = "\u{e14f}";
/// Lucide `arrow-big-up-dash`: Caps Lock.
pub const CAPS_LOCK: &str = "\u{e420}";
/// Lucide `package`.
pub const PACKAGE: &str = "\u{e129}";
/// Lucide `activity`.
pub const ACTIVITY: &str = "\u{e038}";
/// Lucide `video`: webcam.
pub const VIDEO: &str = "\u{e1a5}";
/// Lucide `cloud`.
pub const CLOUD: &str = "\u{e088}";
/// Lucide `cloud-sun`.
pub const CLOUD_SUN: &str = "\u{e216}";
/// Lucide `cloud-moon`.
pub const CLOUD_MOON: &str = "\u{e215}";
/// Lucide `cloud-rain`.
pub const CLOUD_RAIN: &str = "\u{e08e}";
/// Lucide `cloud-drizzle`.
pub const CLOUD_DRIZZLE: &str = "\u{e08a}";
/// Lucide `cloud-snow`.
pub const CLOUD_SNOW: &str = "\u{e090}";
/// Lucide `snowflake`.
pub const SNOWFLAKE: &str = "\u{e165}";
/// Lucide `cloud-lightning`.
pub const CLOUD_LIGHTNING: &str = "\u{e08c}";
/// Lucide `cloud-fog`.
pub const CLOUD_FOG: &str = "\u{e214}";
/// Lucide `wind`.
pub const WIND: &str = "\u{e1b0}";
/// Lucide `droplets`.
pub const DROPLETS: &str = "\u{e0b5}";
/// Lucide `sticky-note`.
pub const STICKY_NOTE: &str = "\u{e303}";
/// Lucide `scan-text`.
pub const SCAN_TEXT: &str = "\u{e538}";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_glyphs_resolve_to_private_use_icons() {
        for legacy in [
            "×", "−", "+", "⏮", "⏭", "⌁", "ᛒ", "◉", "⏻", "WF", "AU", "LG",
        ] {
            let icon = resolve(legacy).unwrap_or_else(|| panic!("{legacy} unresolved"));
            assert!(is_icon(icon), "{legacy}");
        }
        assert_eq!(resolve(X), Some(X));
        assert_eq!(resolve(LEAF), Some(LEAF));
        assert_eq!(resolve("Apps"), None);
    }
}
