use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    /// Quick Keys (#12): launcher alias -> shell command or URL.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub quick_keys: BTreeMap<String, String>,
    pub notifications: Notifications,
    pub night_light: NightLight,
    pub control_center: ControlCenter,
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

/// Scheduled Focus (do-not-disturb) windows and the apps allowed to break
/// through them (#34).
///
/// ```toml
/// [preferences.notifications]
/// focus_allow_list = ["Signal", "Calendar"]
/// [[preferences.notifications.focus_windows]]
/// start = "22:00"
/// end = "07:00"
/// days = ["mon", "tue", "wed", "thu", "fri"]
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Notifications {
    /// Local-time windows during which Focus silences popup toasts.
    pub focus_windows: Vec<FocusWindow>,
    /// App names (case-insensitive) whose notifications still pop up
    /// while a Focus window is active.
    pub focus_allow_list: Vec<String>,
    /// Optional popup sound per urgency (#35), off by default. Either a
    /// libcanberra sound-event name (e.g. `"dialog-warning"`, played via
    /// `canberra-gtk-play -i`) or a path to an audio file (played via
    /// `pw-play`). Still requires the player binary to be installed.
    pub sound_low: Option<String>,
    pub sound_normal: Option<String>,
    pub sound_critical: Option<String>,
}

impl Notifications {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.focus_windows.len() <= 16,
            "At most 16 Focus windows may be configured"
        );
        for window in &self.focus_windows {
            let start = parse_hhmm(&window.start)
                .ok_or_else(|| anyhow::anyhow!("Focus start must be HH:MM (24h)"))?;
            let end = parse_hhmm(&window.end)
                .ok_or_else(|| anyhow::anyhow!("Focus end must be HH:MM (24h)"))?;
            ensure!(start != end, "Focus window start and end must differ");
            ensure!(
                window.days.len() <= 7,
                "A Focus window may list each weekday at most once"
            );
            for day in &window.days {
                ensure!(
                    weekday_from_token(day).is_some(),
                    "Unknown weekday {day:?}; use mon..sun"
                );
            }
        }
        ensure!(
            self.focus_allow_list.len() <= 32,
            "The Focus allow-list may hold at most 32 apps"
        );
        for app in &self.focus_allow_list {
            ensure!(
                !app.trim().is_empty() && app.len() <= 64 && !app.chars().any(char::is_control),
                "Focus allow-list entries must be short app names"
            );
        }
        for sound in [&self.sound_low, &self.sound_normal, &self.sound_critical]
            .into_iter()
            .flatten()
        {
            ensure!(
                !sound.trim().is_empty()
                    && sound.len() <= 512
                    && !sound.chars().any(char::is_control),
                "Notification sounds must be sound-event names or file paths"
            );
        }
        Ok(())
    }

    /// Whether local time `weekday` (Monday = 0) at `minute` of day falls
    /// in any configured Focus window.
    pub fn focus_active(&self, weekday: usize, minute: u32) -> bool {
        self.focus_windows
            .iter()
            .any(|window| window.active_at(weekday, minute))
    }

    /// The configured popup sound for `urgency` (0 low, 1 normal,
    /// 2 critical), if any.
    pub fn sound_for(&self, urgency: u8) -> Option<&str> {
        let sound = match urgency {
            0 => &self.sound_low,
            2.. => &self.sound_critical,
            _ => &self.sound_normal,
        };
        sound.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }

    /// Whether `app_name` may pop up while Focus is active.
    pub fn allows(&self, app_name: &str) -> bool {
        let needle = app_name.trim().to_ascii_lowercase();
        self.focus_allow_list
            .iter()
            .any(|app| app.trim().eq_ignore_ascii_case(&needle))
    }
}

/// One daily Focus window in local time. `end <= start` wraps past
/// midnight (the early-morning part belongs to the previous day's
/// `days` list). Empty `days` means every day.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FocusWindow {
    /// `HH:MM` (24h), inclusive.
    pub start: String,
    /// `HH:MM` (24h), exclusive.
    pub end: String,
    /// `mon`..`sun` (full names accepted), empty = every day.
    pub days: Vec<String>,
}

impl Default for FocusWindow {
    fn default() -> Self {
        Self {
            start: "22:00".into(),
            end: "07:00".into(),
            days: Vec::new(),
        }
    }
}

impl FocusWindow {
    pub fn active_at(&self, weekday: usize, minute: u32) -> bool {
        let (Some(start), Some(end)) = (parse_hhmm(&self.start), parse_hhmm(&self.end)) else {
            return false;
        };
        let day_listed = |day: usize| {
            self.days.is_empty()
                || self
                    .days
                    .iter()
                    .filter_map(|token| weekday_from_token(token))
                    .any(|listed| listed == day)
        };
        if start < end {
            day_listed(weekday) && (start..end).contains(&minute)
        } else {
            // Wraps midnight: evening part today, morning part is
            // yesterday's window still running.
            (day_listed(weekday) && minute >= start)
                || (day_listed(yesterday(weekday)) && minute < end)
        }
    }
}

fn yesterday(weekday: usize) -> usize {
    weekday.checked_add(6).map(|day| day % 7).unwrap_or(0)
}

/// Parse `HH:MM` (24h) into minutes since midnight.
pub fn parse_hhmm(value: &str) -> Option<u32> {
    let (hours, minutes) = value.trim().split_once(':')?;
    if hours.len() > 2 || minutes.len() != 2 {
        return None;
    }
    let hours: u32 = hours.parse().ok()?;
    let minutes: u32 = minutes.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Weekday token to Monday-first index (`mon` = 0 … `sun` = 6).
pub fn weekday_from_token(token: &str) -> Option<usize> {
    Some(match token.trim().to_ascii_lowercase().as_str() {
        "mon" | "monday" => 0,
        "tue" | "tues" | "tuesday" => 1,
        "wed" | "wednesday" => 2,
        "thu" | "thur" | "thurs" | "thursday" => 3,
        "fri" | "friday" => 4,
        "sat" | "saturday" => 5,
        "sun" | "sunday" => 6,
        _ => return None,
    })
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

impl NightLight {
    pub fn sunset_minutes(&self) -> Option<u16> {
        parse_hhmm(&self.sunset).and_then(|m| u16::try_from(m).ok())
    }

    pub fn sunrise_minutes(&self) -> Option<u16> {
        parse_hhmm(&self.sunrise).and_then(|m| u16::try_from(m).ok())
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
    pub clipboard_retention: ClipboardRetention,
    pub notifications_dnd: bool,
}
/// Aliases that would shadow built-in launcher commands.
pub const RESERVED_QUICK_KEYS: [&str; 9] = [
    "calc", "wall", "keys", "settings", "lock", "suspend", "reboot", "shutdown", "pick",
];

/// Validate `[preferences.quick_keys]`: short lowercase aliases mapping to a
/// shell command or an `http(s)://` URL.
pub fn validate_quick_keys(keys: &BTreeMap<String, String>) -> Result<()> {
    ensure!(keys.len() <= 64, "Quick Keys are limited to 64 entries");
    for (alias, target) in keys {
        if alias.is_empty()
            || alias.len() > 32
            || !alias
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
            || !alias
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            bail!("quick key alias `{alias}` must be 1-32 lowercase letters, digits, '-' or '_'");
        }
        ensure!(
            !RESERVED_QUICK_KEYS.contains(&alias.as_str()),
            "quick key alias `{alias}` is reserved by a built-in launcher command"
        );
        let target = target.trim();
        ensure!(
            !target.is_empty()
                && target.len() <= 512
                && !target.chars().any(|c| c == '\0' || c.is_control()),
            "quick key `{alias}` needs a command or URL of at most 512 characters"
        );
        if let Some(rest) = target
            .strip_prefix("https://")
            .or_else(|| target.strip_prefix("http://"))
        {
            ensure!(
                !rest.is_empty() && !target.contains(char::is_whitespace),
                "quick key `{alias}` URL must not contain whitespace"
            );
        }
    }
    Ok(())
}

/// How long clipboard history entries are kept before pruning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardRetention {
    ThirtyMinutes,
    #[default]
    EightHours,
    SevenDays,
}

impl ClipboardRetention {
    /// Every choice, in settings-chip order.
    pub const ALL: [Self; 3] = [Self::ThirtyMinutes, Self::EightHours, Self::SevenDays];

    pub fn label(self) -> &'static str {
        match self {
            Self::ThirtyMinutes => "30 min",
            Self::EightHours => "8 hours",
            Self::SevenDays => "7 days",
        }
    }

    /// Retention window in seconds.
    pub const fn secs(self) -> u64 {
        match self {
            Self::ThirtyMinutes => 30 * 60,
            Self::EightHours => 8 * 60 * 60,
            Self::SevenDays => 7 * 24 * 60 * 60,
        }
    }
}
impl Preferences {
    pub fn validate(&self) -> Result<()> {
        validate_quick_keys(&self.quick_keys)?;
        self.idle.validate()?;
        self.input.validate()?;
        self.desktop.validate()?;
        self.bar.validate()?;
        self.weather.validate()?;
        self.calendar.validate()?;
        self.control_center.validate()?;
        self.night_light.validate()?;
        self.notifications.validate()?;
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
    use super::{Bar, BarModule, FocusWindow, Notifications, Preferences};

    #[test]
    fn focus_windows_wrap_midnight_and_honour_days_and_allow_list() {
        let notifications: Notifications = toml::from_str(
            "focus_allow_list = [\"Signal\"]\n\
             [[focus_windows]]\nstart = \"22:00\"\nend = \"07:00\"\ndays = [\"mon\", \"tue\"]\n",
        )
        .expect("focus prefs");
        assert!(notifications.validate().is_ok());
        // Monday(0) 21:59 no, 22:00 yes; Tuesday 06:59 still Monday's
        // window; Wednesday 06:59 no (Tuesday listed? Tue window runs
        // Tue 22:00..Wed 07:00, so Wed 06:59 IS active).
        assert!(!notifications.focus_active(0, 21 * 60 + 59));
        assert!(notifications.focus_active(0, 22 * 60));
        assert!(notifications.focus_active(1, 6 * 60 + 59));
        assert!(notifications.focus_active(2, 6 * 60 + 59));
        assert!(!notifications.focus_active(3, 6 * 60 + 59));
        assert!(!notifications.focus_active(2, 22 * 60));
        assert!(notifications.allows("signal"));
        assert!(notifications.allows(" SIGNAL "));
        assert!(!notifications.allows("Mail"));
    }

    #[test]
    fn focus_config_rejects_malformed_windows() {
        for toml in [
            "[[notifications.focus_windows]]\nstart = \"25:00\"\nend = \"07:00\"\n",
            "[[notifications.focus_windows]]\nstart = \"22:00\"\nend = \"22:00\"\n",
            "[[notifications.focus_windows]]\nstart = \"22:00\"\nend = \"07:00\"\ndays = [\"funday\"]\n",
        ] {
            let prefs: Preferences =
                toml::from_str(toml).unwrap_or_else(|error| panic!("parse {toml}: {error}"));
            assert!(prefs.validate().is_err(), "{toml}");
        }
        // Same-day window and empty days (every day) are fine.
        let window = FocusWindow {
            start: "09:00".into(),
            end: "17:00".into(),
            days: Vec::new(),
        };
        assert!(window.active_at(6, 12 * 60));
        assert!(!window.active_at(6, 17 * 60));
    }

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
    fn quick_keys_parse_validate_and_roundtrip() {
        use super::validate_quick_keys;
        use std::collections::BTreeMap;
        let prefs: Preferences = toml::from_str(
            "[quick_keys]\ngh = \"https://github.com\"\nss = \"grim -g 'slurp' ~/shot.png\"\n",
        )
        .expect("quick keys prefs");
        assert_eq!(prefs.quick_keys["gh"], "https://github.com");
        assert!(prefs.validate().is_ok());

        let map = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert!(validate_quick_keys(&map(&[("gh", "https://github.com")])).is_ok());
        assert!(validate_quick_keys(&map(&[("ss", "grim ~/shot.png")])).is_ok());
        assert!(validate_quick_keys(&map(&[("", "echo hi")])).is_err());
        assert!(validate_quick_keys(&map(&[("GH", "https://github.com")])).is_err());
        assert!(validate_quick_keys(&map(&[("g h", "echo hi")])).is_err());
        assert!(validate_quick_keys(&map(&[("gh", "  ")])).is_err());
        assert!(validate_quick_keys(&map(&[("gh", "https://")])).is_err());
        assert!(validate_quick_keys(&map(&[("gh", "https://a b")])).is_err());
        assert!(validate_quick_keys(&map(&[("calc", "echo hi")])).is_err());
        assert!(validate_quick_keys(&map(&[("_gh", "echo hi")])).is_err());
        assert!(validate_quick_keys(&map(&[(&"a".repeat(33), "echo hi")])).is_err());
        assert!(validate_quick_keys(&BTreeMap::new()).is_ok());
        // Serialize round-trip keeps aliases and omits nothing when present.
        let text = toml::to_string(&prefs).unwrap();
        let back: Preferences = toml::from_str(&text).unwrap();
        assert_eq!(back.quick_keys, prefs.quick_keys);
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
