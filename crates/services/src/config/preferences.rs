use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub appearance: Appearance,
    pub shortcuts: Shortcuts,
    pub services: Services,
    pub idle: Idle,
    pub input: super::Input,
    pub desktop: super::DesktopPreferences,
    pub bar: Bar,
    pub night_light: NightLight,
    pub control_center: ControlCenter,
}

/// One toggle tile of the Control Center (`[preferences.control_center]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CcTile {
    Focus,
    Capture,
    NightLight,
    KeepAwake,
    DarkMode,
}

impl CcTile {
    /// Every tile, in default display order.
    pub const ALL: [Self; 5] = [
        Self::Focus,
        Self::Capture,
        Self::NightLight,
        Self::KeepAwake,
        Self::DarkMode,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::Capture => "Capture",
            Self::NightLight => "Night light",
            Self::KeepAwake => "Keep awake",
            Self::DarkMode => "Dark mode",
        }
    }
}

/// Which Control Center tiles show, top-to-bottom / left-to-right.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControlCenter {
    pub tiles: Vec<CcTile>,
}

impl Default for ControlCenter {
    fn default() -> Self {
        Self {
            tiles: CcTile::ALL.to_vec(),
        }
    }
}

impl ControlCenter {
    pub fn validate(&self) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for tile in &self.tiles {
            ensure!(
                seen.insert(*tile),
                "{} appears more than once in the Control Center",
                tile.label()
            );
        }
        Ok(())
    }

    pub fn shows(&self, tile: CcTile) -> bool {
        self.tiles.contains(&tile)
    }
}

/// Fixed-time warm-colour schedule (`[preferences.night_light]`), applied by
/// `wlsunset`/`gammastep` when the Night Light tile is on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct NightLight {
    /// Evening switch to the warm temperature, `HH:MM` local time.
    pub sunset: String,
    /// Morning return to daylight, `HH:MM` local time.
    pub sunrise: String,
    /// Night colour temperature in Kelvin.
    pub temperature: u16,
}

impl Default for NightLight {
    fn default() -> Self {
        Self {
            sunset: "20:00".into(),
            sunrise: "07:00".into(),
            temperature: 3500,
        }
    }
}

/// Parse an `HH:MM` local time into minutes since midnight.
pub fn parse_hhmm(value: &str) -> Option<u16> {
    let (hour, minute) = value.trim().split_once(':')?;
    let hour: u16 = hour.parse().ok()?;
    let minute: u16 = minute.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

impl NightLight {
    pub fn sunset_minutes(&self) -> Option<u16> {
        parse_hhmm(&self.sunset)
    }

    pub fn sunrise_minutes(&self) -> Option<u16> {
        parse_hhmm(&self.sunrise)
    }

    /// Whether `now_minutes` (since local midnight) falls in the night window
    /// that wraps past midnight from sunset to sunrise. Equal times never
    /// count as night.
    pub fn is_night_at(&self, now_minutes: u16) -> bool {
        let (Some(sunset), Some(sunrise)) = (self.sunset_minutes(), self.sunrise_minutes()) else {
            return false;
        };
        let window = (i32::from(sunrise) - i32::from(sunset)).rem_euclid(1440);
        let elapsed = (i32::from(now_minutes) - i32::from(sunset)).rem_euclid(1440);
        window > 0 && elapsed < window
    }

    /// `20:00–07:00` window label for the tile detail.
    pub fn window_label(&self) -> String {
        format!("{}–{}", self.sunset, self.sunrise)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.sunset_minutes().is_some(),
            "Night light sunset must be HH:MM"
        );
        ensure!(
            self.sunrise_minutes().is_some(),
            "Night light sunrise must be HH:MM"
        );
        ensure!(
            (1000..=6500).contains(&self.temperature),
            "Night light temperature must be 1000–6500 K"
        );
        Ok(())
    }
}

/// A piece of the top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BarModule {
    /// Launcher button.
    Launcher,
    /// Workspace pills with the icons of their open apps.
    Workspaces,
    /// The focused app's name (opens the window menu).
    FocusedApp,
    Clock,
    /// CPU, memory and network sparklines.
    SystemGraphs,
    /// Mic, camera and screen-sharing indicators.
    Privacy,
    KeyboardLayout,
    /// Pending package updates.
    Updates,
    /// Wi-Fi, volume and battery (opens the Control Center).
    Status,
    Notifications,
}

impl BarModule {
    pub const ALL: [BarModule; 10] = [
        BarModule::Launcher,
        BarModule::Workspaces,
        BarModule::FocusedApp,
        BarModule::Clock,
        BarModule::SystemGraphs,
        BarModule::Privacy,
        BarModule::KeyboardLayout,
        BarModule::Updates,
        BarModule::Status,
        BarModule::Notifications,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BarModule::Launcher => "Launcher",
            BarModule::Workspaces => "Workspaces",
            BarModule::FocusedApp => "App name",
            BarModule::Clock => "Clock",
            BarModule::SystemGraphs => "System graphs",
            BarModule::Privacy => "Privacy indicators",
            BarModule::KeyboardLayout => "Keyboard layout",
            BarModule::Updates => "Updates",
            BarModule::Status => "Status",
            BarModule::Notifications => "Notifications",
        }
    }
}

/// Which modules the top bar shows, left to right in each section.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bar {
    pub left: Vec<BarModule>,
    pub center: Vec<BarModule>,
    pub right: Vec<BarModule>,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            left: vec![
                BarModule::Launcher,
                BarModule::Workspaces,
                BarModule::FocusedApp,
            ],
            center: vec![BarModule::Clock],
            right: vec![
                BarModule::Privacy,
                BarModule::KeyboardLayout,
                BarModule::Updates,
                BarModule::Status,
                BarModule::Notifications,
            ],
        }
    }
}

impl Bar {
    pub fn validate(&self) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for module in self.left.iter().chain(&self.center).chain(&self.right) {
            ensure!(
                seen.insert(*module),
                "{} appears more than once in the bar",
                module.label()
            );
        }
        Ok(())
    }

    /// Whether `module` is shown anywhere.
    pub fn shows(&self, module: BarModule) -> bool {
        self.left
            .iter()
            .chain(&self.center)
            .chain(&self.right)
            .any(|m| *m == module)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Idle {
    pub enabled: bool,
    pub dim_after_seconds: u32,
    pub lock_after_seconds: u32,
    pub screen_off_after_seconds: u32,
    pub suspend_after_seconds: u32,
    pub dim_percent: u8,
}
impl Default for Idle {
    fn default() -> Self {
        Self {
            enabled: false,
            dim_after_seconds: 180,
            lock_after_seconds: 300,
            screen_off_after_seconds: 360,
            suspend_after_seconds: 0,
            dim_percent: 20,
        }
    }
}
impl Idle {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (5..=80).contains(&self.dim_percent),
            "Idle brightness must be between 5 and 80%"
        );
        let mut previous = 0;
        for seconds in [
            self.dim_after_seconds,
            self.lock_after_seconds,
            self.screen_off_after_seconds,
            self.suspend_after_seconds,
        ] {
            if seconds == 0 {
                continue;
            }
            ensure!(
                (5..=86400).contains(&seconds),
                "Idle timeouts must be 0 (disabled) or 5–86400 seconds"
            );
            ensure!(
                seconds > previous,
                "Enabled idle stages must be ordered: dim, lock, screen off, suspend"
            );
            previous = seconds;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub reduced_effects: bool,
    pub accent: Accent,
    pub scale: f32,
    pub refraction: f32,
    pub metrics: bool,
    pub high_contrast: bool,
    pub app_color: super::AppColor,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            reduced_effects: false,
            accent: Accent::Dynamic,
            scale: 1.0,
            refraction: 16.0,
            metrics: true,
            high_contrast: false,
            app_color: super::AppColor::Dark,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    /// Seeded from the wallpaper's dominant color.
    #[default]
    Dynamic,
    Blue,
    Cyan,
    Violet,
    Mint,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    pub launcher: String,
    pub windows: String,
    pub tools: String,
    pub lock: String,
}
impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            launcher: "SUPER+SPACE".into(),
            windows: "SUPER+TAB".into(),
            tools: "SUPER+V".into(),
            lock: "SUPER+L".into(),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Services {
    pub clipboard_history: bool,
    pub notifications_dnd: bool,
}
impl Preferences {
    pub fn validate(&self) -> Result<()> {
        self.idle.validate()?;
        self.input.validate()?;
        self.desktop.validate()?;
        self.bar.validate()?;
        self.control_center.validate()?;
        self.night_light.validate()?;
        ensure!(
            self.appearance.scale.is_finite() && (0.85..=1.2).contains(&self.appearance.scale),
            "UI scale must be between 0.85 and 1.2"
        );
        ensure!(
            self.appearance.refraction.is_finite()
                && (0.0..=24.0).contains(&self.appearance.refraction),
            "Glass refraction must be between 0 and 24"
        );
        let mut unique = std::collections::BTreeSet::new();
        for key in [
            &self.shortcuts.launcher,
            &self.shortcuts.windows,
            &self.shortcuts.tools,
            &self.shortcuts.lock,
        ] {
            validate_shortcut(key)?;
            let mut pieces: Vec<_> = key.split('+').collect();
            let key = pieces.pop().unwrap();
            pieces.sort_unstable();
            let normalized = format!("{}+{key}", pieces.join("+"));
            ensure!(
                unique.insert(normalized),
                "Shortcut combinations must be distinct"
            );
        }
        Ok(())
    }
}
pub fn validate_shortcut(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty() && value.len() <= 48,
        "A shortcut must contain modifiers and a key"
    );
    let parts: Vec<_> = value.split('+').collect();
    ensure!(
        (2..=5).contains(&parts.len()),
        "Use shortcuts such as SUPER+SPACE or SUPER+SHIFT+L"
    );
    let mut modifiers = std::collections::BTreeSet::new();
    for modifier in &parts[..parts.len() - 1] {
        ensure!(
            ["SUPER", "CTRL", "ALT", "SHIFT"].contains(modifier) && modifiers.insert(*modifier),
            "Shortcut modifiers must be unique SUPER, CTRL, ALT or SHIFT"
        );
    }
    let key = parts[parts.len() - 1];
    ensure!(
        (key.len() == 1
            && key
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
            || ["SPACE", "TAB", "RETURN", "ESCAPE", "HOME", "END", "UP", "DOWN", "LEFT", "RIGHT"]
                .contains(&key)
            || key
                .strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=24).contains(&n) && key == format!("F{n}")),
        "Unsupported shortcut key"
    );
    Ok(())
}

#[cfg(test)]
mod bar_tests {
    use super::{Bar, BarModule, Preferences};

    #[test]
    fn default_bar_is_valid_and_shows_the_core_modules() {
        let bar = Bar::default();
        assert!(bar.validate().is_ok());
        for module in [BarModule::Launcher, BarModule::Clock, BarModule::Status] {
            assert!(bar.shows(module), "{module:?}");
        }
        assert!(!bar.shows(BarModule::SystemGraphs));
    }

    #[test]
    fn a_module_can_appear_only_once() {
        let bar = Bar {
            left: vec![BarModule::Clock],
            center: vec![BarModule::Clock],
            right: Vec::new(),
        };
        assert!(bar.validate().is_err());
    }

    #[test]
    fn night_light_schedule_validates_and_wraps_past_midnight() {
        use super::NightLight;
        let night = NightLight::default();
        assert!(night.validate().is_ok());
        assert_eq!(night.window_label(), "20:00–07:00");
        // 20:00–07:00 window: evening and early morning are night, midday is not.
        assert!(night.is_night_at(20 * 60));
        assert!(night.is_night_at(23 * 60));
        assert!(night.is_night_at(0));
        assert!(night.is_night_at(6 * 60 + 59));
        assert!(!night.is_night_at(7 * 60));
        assert!(!night.is_night_at(12 * 60));
        assert!(!night.is_night_at(19 * 60 + 59));

        let mut bad = NightLight {
            sunset: "8pm".into(),
            ..NightLight::default()
        };
        assert!(bad.validate().is_err());
        bad.sunset = "24:00".into();
        assert!(bad.validate().is_err());
        bad.sunset = "20:00".into();
        bad.temperature = 900;
        assert!(bad.validate().is_err());
        bad.temperature = 3500;
        bad.sunrise = bad.sunset.clone();
        assert!(!bad.is_night_at(21 * 60), "equal times are never night");

        let prefs: Preferences = toml::from_str(
            "[night_light]\nsunset = \"21:30\"\nsunrise = \"06:45\"\ntemperature = 3000\n",
        )
        .expect("night light prefs");
        assert_eq!(prefs.night_light.temperature, 3000);
        assert!(prefs.night_light.is_night_at(22 * 60));
    }

    #[test]
    fn control_center_tiles_parse_validate_and_dedupe() {
        use super::{CcTile, ControlCenter};
        let cc = ControlCenter::default();
        assert!(cc.validate().is_ok());
        assert_eq!(cc.tiles, CcTile::ALL.to_vec());
        for tile in CcTile::ALL {
            assert!(cc.shows(tile), "{tile:?}");
            assert!(!tile.label().is_empty());
        }

        let dup = ControlCenter {
            tiles: vec![CcTile::Focus, CcTile::Focus],
        };
        assert!(dup.validate().is_err());

        let prefs: Preferences =
            toml::from_str("[control_center]\ntiles = [\"dark_mode\", \"focus\"]\n")
                .expect("control center prefs");
        assert_eq!(
            prefs.control_center.tiles,
            [CcTile::DarkMode, CcTile::Focus]
        );
        assert!(toml::from_str::<Preferences>("[control_center]\ntiles = [\"dock\"]\n").is_err());
    }

    #[test]
    fn bar_section_parses_from_toml() {
        let prefs: Preferences = toml::from_str(
            "[bar]\nleft = [\"workspaces\"]\ncenter = []\nright = [\"system_graphs\", \"clock\"]\n",
        )
        .expect("bar prefs");
        assert_eq!(prefs.bar.left, vec![BarModule::Workspaces]);
        assert_eq!(
            prefs.bar.right,
            vec![BarModule::SystemGraphs, BarModule::Clock]
        );
        assert!(toml::from_str::<Preferences>("[bar]\nleft = [\"dock\"]\n").is_err());
    }
}
