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
    pub weather: Weather,
    pub calendar: Calendar,
}

/// Calendar event sources shown under the Dashboard calendar.
///
/// Each entry is a local `.ics` path (`~` expands to `$HOME`; Evolution Data
/// Server keeps calendars as plain `.ics` files, so listing one of those
/// works too) or an `http(s)://` URL fetched in the background.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Calendar {
    pub sources: Vec<String>,
}

impl Calendar {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.sources.len() <= 32,
            "At most 32 calendar sources can be listed"
        );
        for source in &self.sources {
            ensure!(
                !source.trim().is_empty()
                    && source.len() <= 512
                    && !source.chars().any(|c| c.is_control() || c == '\0'),
                "Calendar sources must be short, non-empty paths or URLs"
            );
        }
        Ok(())
    }
}

/// Where the Dashboard weather tab gets its forecast (Open-Meteo, no API key).
///
/// Set either coordinates or a city name. A city is geocoded once per session
/// via Open-Meteo's geocoding API; both unset leaves the tab showing how to
/// configure it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Weather {
    pub city: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

impl Weather {
    /// Whether a forecast location is configured at all.
    pub fn is_configured(&self) -> bool {
        self.city
            .as_deref()
            .is_some_and(|city| !city.trim().is_empty())
            || (self.latitude.is_some() && self.longitude.is_some())
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(city) = &self.city {
            ensure!(
                !city.trim().is_empty() && city.len() <= 80 && !city.chars().any(char::is_control),
                "Weather city must be a short, non-empty name"
            );
        }
        ensure!(
            self.latitude.is_some() == self.longitude.is_some(),
            "Weather latitude and longitude must be set together"
        );
        if let Some(latitude) = self.latitude {
            ensure!(
                latitude.is_finite() && (-90.0..=90.0).contains(&latitude),
                "Weather latitude must be between -90 and 90"
            );
        }
        if let Some(longitude) = self.longitude {
            ensure!(
                longitude.is_finite() && (-180.0..=180.0).contains(&longitude),
                "Weather longitude must be between -180 and 180"
            );
        }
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
        self.weather.validate()?;
        self.calendar.validate()?;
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

    #[test]
    fn weather_location_parses_and_validates() {
        use super::Weather;
        let prefs: Preferences =
            toml::from_str("[weather]\ncity = \"Berlin\"\nlatitude = 52.52\nlongitude = 13.41\n")
                .expect("weather prefs");
        assert!(prefs.weather.is_configured());
        assert_eq!(prefs.weather.city.as_deref(), Some("Berlin"));
        assert!(prefs.validate().is_ok());

        // Missing section: unconfigured, still valid (existing configs load).
        let prefs: Preferences = toml::from_str("").expect("empty prefs");
        assert!(!prefs.weather.is_configured());
        assert!(prefs.validate().is_ok());

        // Half a coordinate pair, out-of-range values and blank cities fail.
        for bad in [
            "[weather]\nlatitude = 52.52\n",
            "[weather]\nlatitude = 91.0\nlongitude = 13.41\n",
            "[weather]\nlatitude = 52.52\nlongitude = -181.0\n",
            "[weather]\ncity = \"  \"\n",
        ] {
            let prefs: Preferences = toml::from_str(bad).expect("weather prefs");
            assert!(prefs.validate().is_err(), "{bad}");
        }
        assert_eq!(Weather::default(), Weather::default());
    }

    #[test]
    fn calendar_sources_parse_and_validate() {
        let prefs: Preferences = toml::from_str(
            "[calendar]\nsources = [\"~/work.ics\", \"https://example.com/cal.ics\"]\n",
        )
        .expect("calendar prefs");
        assert_eq!(prefs.calendar.sources.len(), 2);
        assert!(prefs.validate().is_ok());

        let prefs: Preferences = toml::from_str("").expect("empty prefs");
        assert!(prefs.calendar.sources.is_empty());
        assert!(prefs.validate().is_ok());

        for bad in [
            "[calendar]\nsources = [\"\"]\n",
            "[calendar]\nsources = [\"  \"]\n",
        ] {
            let prefs: Preferences = toml::from_str(bad).expect("calendar prefs");
            assert!(prefs.validate().is_err(), "{bad}");
        }
        let many = Preferences {
            calendar: super::super::Calendar {
                sources: (0..33).map(|i| format!("cal{i}.ics")).collect(),
            },
            ..Default::default()
        };
        assert!(many.validate().is_err());
    }
}
