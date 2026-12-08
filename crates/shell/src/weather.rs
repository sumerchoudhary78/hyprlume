//! Dashboard weather: current conditions and a 7-day forecast from Open-Meteo
//! (no API key), fetched off the UI thread every 30 minutes.
//!
//! The location comes from `[preferences.weather]`: explicit lat/lon, or a
//! city geocoded once per session via Open-Meteo's geocoding API. There is no
//! HTTP crate in the workspace lockfile, so the fetch shells out to `curl`
//! with fixed arguments, following the `updates` worker pattern: a tokio task
//! that only wakes the UI when a fresh snapshot arrives. JSON parsing and the
//! WMO weather-code mapping are pure functions covered by sample-JSON tests.

use std::process::{Command, Stdio};
use std::time::Duration;

use hyprlume_services::config::Weather as WeatherConfig;
use hyprlume_ui::icons;
use serde::Deserialize;

/// How often a fresh forecast is fetched (Open-Meteo updates hourly).
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);
/// `curl` budget for one request; a hung network must never stall the worker.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// One day of the forecast (`YYYY-MM-DD` from Open-Meteo).
#[derive(Debug, Clone, PartialEq)]
pub struct DayForecast {
    pub date: String,
    pub weather_code: u32,
    pub temp_max_c: f64,
    pub temp_min_c: f64,
}

/// Current conditions plus the week ahead, for one resolved location.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherSnapshot {
    /// Display label: geocoded `Name, Country`, the configured city, or coords.
    pub location: String,
    pub temp_c: f64,
    pub feels_like_c: f64,
    pub humidity_percent: u32,
    pub wind_kph: f64,
    pub weather_code: u32,
    pub is_day: bool,
    pub daily: Vec<DayForecast>,
}

impl WeatherSnapshot {
    pub fn condition_label(&self) -> &'static str {
        condition_label(self.weather_code, self.is_day)
    }

    pub fn condition_icon(&self) -> &'static str {
        condition_icon(self.weather_code, self.is_day)
    }
}

/// Plausible readings for `--demo`.
pub fn sample_snapshot() -> WeatherSnapshot {
    WeatherSnapshot {
        location: "Berlin, Germany".into(),
        temp_c: 6.0,
        feels_like_c: 4.0,
        humidity_percent: 81,
        wind_kph: 14.0,
        weather_code: 61,
        is_day: true,
        daily: (0..7)
            .map(|offset| DayForecast {
                date: format!("2026-12-{:02}", 7 + offset),
                weather_code: [61, 3, 2, 0, 80, 71, 95][offset as usize],
                temp_max_c: 8.0 - offset as f64 * 0.5,
                temp_min_c: 2.0 + (offset % 3) as f64,
            })
            .collect(),
    }
}

/// WMO weather code (Open-Meteo) to a plain condition label.
pub fn condition_label(code: u32, is_day: bool) -> &'static str {
    match code {
        0 => {
            if is_day {
                "Clear sky"
            } else {
                "Clear night"
            }
        }
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51 | 53 | 55 => "Drizzle",
        56 | 57 => "Freezing drizzle",
        61 | 63 | 65 => "Rain",
        66 | 67 => "Freezing rain",
        71 | 73 | 75 | 77 => "Snow",
        80..=82 => "Rain showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        _ => "Unknown",
    }
}

/// WMO weather code to the Lucide glyph drawn beside it.
pub fn condition_icon(code: u32, is_day: bool) -> &'static str {
    match code {
        0 => {
            if is_day {
                icons::SUN
            } else {
                icons::MOON
            }
        }
        1 | 2 => {
            if is_day {
                icons::CLOUD_SUN
            } else {
                icons::CLOUD_MOON
            }
        }
        3 => icons::CLOUD,
        45 | 48 => icons::CLOUD_FOG,
        51 | 53 | 55 | 56 | 57 => icons::CLOUD_DRIZZLE,
        61 | 63 | 65..=67 | 80..=82 => icons::CLOUD_RAIN,
        71 | 73 | 75 | 77 | 85 | 86 => icons::CLOUD_SNOW,
        95 | 96 | 99 => icons::CLOUD_LIGHTNING,
        _ => icons::CLOUD,
    }
}

/// Short weekday (`Sun`..`Sat`) for an Open-Meteo `YYYY-MM-DD` date.
pub fn weekday_label(date: &str) -> &'static str {
    const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let Some(days) = parse_iso_date(date).map(|(y, m, d)| crate::live::days_from_civil(y, m, d))
    else {
        return "";
    };
    // 1970-01-01 (day 0) was a Thursday; Sunday-first index matches the
    // calendar grid in `live`.
    WEEKDAYS[(days + 4).rem_euclid(7) as usize]
}

/// Day of month (`"07"` -> `"7"`) for an ISO date, or the raw tail.
pub fn day_of_month(date: &str) -> String {
    match date.rsplit_once('-').map(|(_, day)| day) {
        Some(day) => day.trim_start_matches('0').to_owned(),
        None => date.to_owned(),
    }
}

fn parse_iso_date(date: &str) -> Option<(i32, u32, u32)> {
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

/// One geocoding hit from Open-Meteo's search API.
#[derive(Debug, Clone, PartialEq)]
pub struct GeocodedPlace {
    pub name: String,
    pub country: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
}

impl GeocodedPlace {
    pub fn label(&self) -> String {
        match &self.country {
            Some(country) if !country.is_empty() => format!("{}, {country}", self.name),
            _ => self.name.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct GeocodeResponse {
    results: Option<Vec<GeocodeHit>>,
}

#[derive(Debug, Deserialize)]
struct GeocodeHit {
    name: String,
    country: Option<String>,
    latitude: f64,
    longitude: f64,
}

/// First geocoding result, or `None` when the city matched nothing.
pub fn parse_geocode(json: &str) -> Result<Option<GeocodedPlace>, String> {
    let response: GeocodeResponse =
        serde_json::from_str(json).map_err(|error| format!("parse geocoding response: {error}"))?;
    Ok(response.results.and_then(|mut hits| {
        if hits.is_empty() {
            None
        } else {
            let hit = hits.remove(0);
            Some(GeocodedPlace {
                name: hit.name,
                country: hit.country,
                latitude: hit.latitude,
                longitude: hit.longitude,
            })
        }
    }))
}

#[derive(Debug, Deserialize)]
struct ForecastResponse {
    current: CurrentRaw,
    daily: DailyRaw,
}

#[derive(Debug, Deserialize)]
struct CurrentRaw {
    temperature_2m: f64,
    apparent_temperature: Option<f64>,
    #[serde(default)]
    relative_humidity_2m: Option<u32>,
    weather_code: u32,
    #[serde(default)]
    is_day: Option<u32>,
    #[serde(default)]
    wind_speed_10m: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct DailyRaw {
    time: Vec<String>,
    weather_code: Vec<u32>,
    temperature_2m_max: Vec<f64>,
    temperature_2m_min: Vec<f64>,
}

/// Parse an Open-Meteo forecast response into a snapshot for `location`.
pub fn parse_forecast(json: &str, location: String) -> Result<WeatherSnapshot, String> {
    let response: ForecastResponse =
        serde_json::from_str(json).map_err(|error| format!("parse forecast: {error}"))?;
    let days = response
        .daily
        .time
        .len()
        .min(response.daily.weather_code.len())
        .min(response.daily.temperature_2m_max.len())
        .min(response.daily.temperature_2m_min.len())
        .min(7);
    let daily = (0..days)
        .map(|i| DayForecast {
            date: response.daily.time[i].clone(),
            weather_code: response.daily.weather_code[i],
            temp_max_c: response.daily.temperature_2m_max[i],
            temp_min_c: response.daily.temperature_2m_min[i],
        })
        .collect();
    Ok(WeatherSnapshot {
        location,
        temp_c: response.current.temperature_2m,
        feels_like_c: response
            .current
            .apparent_temperature
            .unwrap_or(response.current.temperature_2m),
        humidity_percent: response.current.relative_humidity_2m.unwrap_or(0),
        wind_kph: response.current.wind_speed_10m.unwrap_or(0.0),
        weather_code: response.current.weather_code,
        is_day: response.current.is_day.unwrap_or(1) != 0,
        daily,
    })
}

/// Percent-encode a query value (UTF-8 bytes outside the unreserved set).
pub fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn geocode_url(city: &str) -> String {
    format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=en&format=json",
        percent_encode(city.trim())
    )
}

pub fn forecast_url(latitude: f64, longitude: f64) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={latitude}&longitude={longitude}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,is_day,wind_speed_10m\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7"
    )
}

/// GET a URL with `curl` as a fixed-argument subprocess. Blocking.
/// Shared by the calendar-source loader.
pub(crate) fn http_get(url: &str) -> Result<String, String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            &REQUEST_TIMEOUT.as_secs().to_string(),
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("launch curl: {error}"))?;
    if !out.status.success() {
        return Err(format!("curl exited with {}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Resolved coordinates plus their display label.
type ResolvedLocation = (f64, f64, String);

/// Resolve configured coordinates, geocoding a configured city only when no
/// coordinates are set. Blocking: call off the UI thread.
fn resolve_location(config: &WeatherConfig) -> Result<ResolvedLocation, String> {
    if let (Some(latitude), Some(longitude)) = (config.latitude, config.longitude) {
        let label = config
            .city
            .as_deref()
            .map(str::trim)
            .filter(|city| !city.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("{latitude:.2}, {longitude:.2}"));
        return Ok((latitude, longitude, label));
    }
    let city = config
        .city
        .as_deref()
        .map(str::trim)
        .filter(|city| !city.is_empty())
        .ok_or_else(|| "no weather location configured".to_owned())?;
    let json = http_get(&geocode_url(city))?;
    let place = parse_geocode(&json)?.ok_or_else(|| format!("city not found: {city}"))?;
    Ok((place.latitude, place.longitude, place.label()))
}

/// Fetch one snapshot, reusing `resolved` coordinates when already known.
/// Blocking: call off the UI thread.
fn fetch_snapshot(
    config: &WeatherConfig,
    resolved: Option<ResolvedLocation>,
) -> Result<(WeatherSnapshot, ResolvedLocation), String> {
    let resolved = match resolved {
        Some(resolved) => resolved,
        None => resolve_location(config)?,
    };
    let json = http_get(&forecast_url(resolved.0, resolved.1))?;
    let snapshot = parse_forecast(&json, resolved.2.clone())?;
    Ok((snapshot, resolved))
}

/// Fetch forecasts on a 30-minute schedule while the shell runs, like the
/// updates worker. Only fresh snapshots are sent; a failed fetch keeps the
/// last shown forecast and retries next round. The city (if any) is geocoded
/// once and the coordinates reused for every later fetch.
pub fn spawn_worker(
    config: WeatherConfig,
) -> tokio::sync::mpsc::UnboundedReceiver<WeatherSnapshot> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut resolved: Option<ResolvedLocation> = None;
        loop {
            let config_for_fetch = config.clone();
            let resolved_for_fetch = resolved.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                fetch_snapshot(&config_for_fetch, resolved_for_fetch)
            })
            .await;
            match outcome {
                Ok(Ok((snapshot, fresh))) => {
                    resolved = Some(fresh);
                    if tx.send(snapshot).is_err() {
                        return;
                    }
                }
                Ok(Err(error)) => tracing::warn!(%error, "weather fetch failed"),
                Err(error) => {
                    tracing::warn!(%error, "weather fetch task failed");
                    return;
                }
            }
            tokio::time::sleep(REFRESH_INTERVAL).await;
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_FORECAST: &str = r#"{
        "latitude": 52.52, "longitude": 13.41, "timezone": "Europe/Berlin",
        "current": {
            "time": "2026-12-07T14:15", "interval": 900,
            "temperature_2m": 6.4, "apparent_temperature": 3.9,
            "relative_humidity_2m": 81, "weather_code": 61,
            "is_day": 1, "wind_speed_10m": 14.2
        },
        "daily": {
            "time": ["2026-12-07", "2026-12-08", "2026-12-09", "2026-12-10", "2026-12-11", "2026-12-12", "2026-12-13"],
            "weather_code": [61, 3, 2, 0, 80, 71, 95],
            "temperature_2m_max": [8.1, 7.0, 9.3, 10.2, 6.6, 1.2, 4.4],
            "temperature_2m_min": [2.2, 1.8, 3.1, 4.0, 2.9, -3.5, 0.7]
        }
    }"#;

    #[test]
    fn parses_current_conditions_and_seven_days() {
        let snapshot = parse_forecast(SAMPLE_FORECAST, "Berlin, Germany".into()).unwrap();
        assert_eq!(snapshot.location, "Berlin, Germany");
        assert!((snapshot.temp_c - 6.4).abs() < f64::EPSILON);
        assert!((snapshot.feels_like_c - 3.9).abs() < f64::EPSILON);
        assert_eq!(snapshot.humidity_percent, 81);
        assert!((snapshot.wind_kph - 14.2).abs() < f64::EPSILON);
        assert_eq!(snapshot.weather_code, 61);
        assert!(snapshot.is_day);
        assert_eq!(snapshot.condition_label(), "Rain");
        assert_eq!(snapshot.daily.len(), 7);
        assert_eq!(snapshot.daily[0].date, "2026-12-07");
        assert_eq!(snapshot.daily[5].weather_code, 71);
        assert!((snapshot.daily[5].temp_min_c + 3.5).abs() < f64::EPSILON);
        assert!(parse_forecast("not json", "x".into()).is_err());
        assert!(parse_forecast("{}", "x".into()).is_err());
    }

    #[test]
    fn truncated_daily_arrays_zip_to_the_shortest() {
        let json = r#"{
            "current": {"temperature_2m": 1.0, "weather_code": 0, "is_day": 0},
            "daily": {"time": ["2026-12-07", "2026-12-08"], "weather_code": [0],
                      "temperature_2m_max": [3.0, 4.0], "temperature_2m_min": [1.0, 2.0]}
        }"#;
        let snapshot = parse_forecast(json, "x".into()).unwrap();
        assert_eq!(snapshot.daily.len(), 1);
        assert!(!snapshot.is_day);
        assert_eq!(
            snapshot.feels_like_c, 1.0,
            "missing feels-like falls back to temp"
        );
        assert_eq!(snapshot.humidity_percent, 0);
    }

    #[test]
    fn geocoding_takes_the_first_hit_and_tolerates_no_match() {
        let json = r#"{"results": [
            {"name": "Berlin", "latitude": 52.52437, "longitude": 13.41053, "country": "Germany"},
            {"name": "Berlín", "latitude": 0.0, "longitude": 0.0}
        ]}"#;
        let place = parse_geocode(json).unwrap().unwrap();
        assert_eq!(place.name, "Berlin");
        assert_eq!(place.label(), "Berlin, Germany");
        assert!((place.latitude - 52.52437).abs() < 1e-9);

        assert_eq!(parse_geocode(r#"{"results": []}"#).unwrap(), None);
        assert_eq!(parse_geocode(r#"{}"#).unwrap(), None);
        assert!(parse_geocode("nope").is_err());
    }

    #[test]
    fn weather_codes_map_to_labels_and_real_glyphs() {
        assert_eq!(condition_label(0, true), "Clear sky");
        assert_eq!(condition_label(0, false), "Clear night");
        assert_eq!(condition_label(3, true), "Overcast");
        assert_eq!(condition_label(45, true), "Fog");
        assert_eq!(condition_label(71, true), "Snow");
        assert_eq!(condition_label(95, false), "Thunderstorm");
        assert_eq!(condition_label(96, true), "Thunderstorm with hail");
        assert_eq!(condition_label(1234, true), "Unknown");
        assert_eq!(condition_icon(0, true), icons::SUN);
        assert_eq!(condition_icon(0, false), icons::MOON);
        assert_eq!(condition_icon(61, true), icons::CLOUD_RAIN);
        assert_eq!(condition_icon(71, true), icons::CLOUD_SNOW);
        assert_eq!(condition_icon(95, true), icons::CLOUD_LIGHTNING);
        assert_eq!(condition_icon(2, false), icons::CLOUD_MOON);
        for code in [0, 1, 2, 3, 45, 51, 61, 71, 80, 95] {
            assert!(icons::is_icon(condition_icon(code, true)), "code {code}");
            assert!(icons::is_icon(condition_icon(code, false)), "code {code}");
        }
    }

    #[test]
    fn urls_encode_cities_and_carry_the_forecast_params() {
        assert_eq!(percent_encode("New York"), "New%20York");
        assert_eq!(percent_encode("A-B_c.d~e"), "A-B_c.d~e");
        // UTF-8 bytes are encoded per byte (ü = 0xC3 0xBC).
        assert_eq!(percent_encode("München"), "M%C3%BCnchen");
        let geocode = geocode_url(" New York ");
        assert!(
            geocode.starts_with("https://geocoding-api.open-meteo.com/v1/search?name=New%20York&"),
            "{geocode}"
        );
        let forecast = forecast_url(52.52, 13.41);
        assert!(forecast.contains("latitude=52.52"), "{forecast}");
        assert!(forecast.contains("forecast_days=7"), "{forecast}");
        assert!(forecast.contains("temperature_2m_max"), "{forecast}");
    }

    #[test]
    fn weekday_and_day_labels_come_from_iso_dates() {
        // 2026-12-07 is a Monday; 2026-12-01 a Tuesday; 1970-01-01 a Thursday.
        assert_eq!(weekday_label("2026-12-07"), "Mon");
        assert_eq!(weekday_label("2026-12-01"), "Tue");
        assert_eq!(weekday_label("1970-01-01"), "Thu");
        assert_eq!(weekday_label("2024-02-29"), "Thu");
        assert_eq!(weekday_label("garbage"), "");
        assert_eq!(weekday_label("2026-13-40"), "");
        assert_eq!(day_of_month("2026-12-07"), "7");
        assert_eq!(day_of_month("2026-12-25"), "25");
        assert_eq!(day_of_month("nope"), "nope");
    }

    #[test]
    fn sample_snapshot_is_a_valid_week() {
        let sample = sample_snapshot();
        assert_eq!(sample.daily.len(), 7);
        assert_eq!(weekday_label(&sample.daily[0].date), "Mon");
        assert!(icons::is_icon(sample.condition_icon()));
    }
}
