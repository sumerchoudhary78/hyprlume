//! Calendar events under the Dashboard calendar, from `.ics` sources listed
//! in `[preferences.calendar]` (local files, including Evolution Data Server
//! calendar files, or http(s) URLs). A tokio worker reloads them every 30
//! minutes off the UI thread and only wakes the UI when the list changes.
//!
//! The parser is deliberately small: `VEVENT` blocks with `DTSTART`,
//! `SUMMARY` and `LOCATION`, RFC 5545 line unfolding and text escaping.
//! Recurrence expansion is out of scope; recurring events appear at their
//! first occurrence, which is where most calendar exports start.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// How often sources are re-read (files are cheap; URLs are the long pole).
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// One parsed `VEVENT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEvent {
    pub title: String,
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// `HH:MM` wall-clock start, or `None` for all-day events.
    pub time_label: Option<String>,
    pub location: Option<String>,
}

impl CalendarEvent {
    /// `(year, month, day)` sort/filter key.
    pub fn date(&self) -> (i32, u32, u32) {
        (self.year, self.month, self.day)
    }

    /// `"09:00"` for timed events, `"All day"` otherwise.
    pub fn when_label(&self) -> &str {
        self.time_label.as_deref().unwrap_or("All day")
    }
}

/// Demo events for the seeded December 2026 calendar.
pub fn sample_events() -> Vec<CalendarEvent> {
    vec![
        CalendarEvent {
            title: "Team standup".into(),
            year: 2026,
            month: 12,
            day: 7,
            time_label: Some("09:00".into()),
            location: Some("Room 3".into()),
        },
        CalendarEvent {
            title: "Design review".into(),
            year: 2026,
            month: 12,
            day: 7,
            time_label: Some("14:30".into()),
            location: None,
        },
        CalendarEvent {
            title: "Ship v2.6".into(),
            year: 2026,
            month: 12,
            day: 9,
            time_label: None,
            location: None,
        },
    ]
}

/// Where one configured source is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventSource {
    Url(String),
    File(PathBuf),
}

/// Classify a config entry: `http(s)://` is a URL, `~`/`~/…` expands against
/// `home`, anything else is a literal path.
pub fn classify_source(source: &str, home: &Path) -> EventSource {
    let source = source.trim();
    if source.starts_with("https://") || source.starts_with("http://") {
        return EventSource::Url(source.to_owned());
    }
    let path = if source == "~" {
        home.to_path_buf()
    } else if let Some(rest) = source.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(source)
    };
    EventSource::File(path)
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Read and parse every source, tolerating missing files and failed fetches
/// (a broken source contributes no events, never an error). Blocking: call
/// off the UI thread.
pub fn load_events(sources: &[String]) -> Vec<CalendarEvent> {
    let home = home_dir();
    let mut events = Vec::new();
    for source in sources {
        let text = match classify_source(source, &home) {
            EventSource::Url(url) => crate::weather::http_get(&url).ok(),
            EventSource::File(path) => std::fs::read_to_string(&path).ok(),
        };
        if let Some(text) = text {
            events.extend(parse_ics(&text));
        }
    }
    dedupe_sorted(events)
}

/// Sort by date/time/title and drop exact duplicates (same title, start and
/// location), as overlapping sources commonly repeat events.
pub fn dedupe_sorted(mut events: Vec<CalendarEvent>) -> Vec<CalendarEvent> {
    events.sort_by(|a, b| {
        a.date()
            .cmp(&b.date())
            .then_with(|| a.when_label().cmp(b.when_label()))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.location.cmp(&b.location))
    });
    events.dedup_by(|a, b| {
        a.title == b.title
            && a.date() == b.date()
            && a.time_label == b.time_label
            && a.location == b.location
    });
    events
}

/// Events starting on one day, in sorted order.
pub fn events_on(events: &[CalendarEvent], date: (i32, u32, u32)) -> Vec<&CalendarEvent> {
    events.iter().filter(|event| event.date() == date).collect()
}

/// The next `limit` events on or after `today`.
pub fn upcoming(
    events: &[CalendarEvent],
    today: (i32, u32, u32),
    limit: usize,
) -> Vec<&CalendarEvent> {
    events
        .iter()
        .filter(|event| event.date() >= today)
        .take(limit)
        .collect()
}

/// Parse all `VEVENT`s in an iCalendar document.
pub fn parse_ics(text: &str) -> Vec<CalendarEvent> {
    let mut events = Vec::new();
    let mut current: Option<RawEvent> = None;
    for line in unfold_lines(text) {
        match line.as_str() {
            "BEGIN:VEVENT" => current = Some(RawEvent::default()),
            "END:VEVENT" => {
                if let Some(event) = current.take().and_then(RawEvent::into_event) {
                    events.push(event);
                }
            }
            _ => {
                let Some(event) = current.as_mut() else {
                    continue;
                };
                let Some((name, value)) = split_property(&line) else {
                    continue;
                };
                match name {
                    "DTSTART" => event.start = parse_dtstart(value),
                    "SUMMARY" => event.summary = Some(unescape_text(value)),
                    "LOCATION" => {
                        let location = unescape_text(value);
                        event.location = (!location.trim().is_empty()).then_some(location);
                    }
                    _ => {}
                }
            }
        }
    }
    events
}

#[derive(Default)]
struct RawEvent {
    start: Option<(i32, u32, u32, Option<String>)>,
    summary: Option<String>,
    location: Option<String>,
}

impl RawEvent {
    fn into_event(self) -> Option<CalendarEvent> {
        let (year, month, day, time_label) = self.start?;
        Some(CalendarEvent {
            title: self
                .summary
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| "Untitled".into()),
            year,
            month,
            day,
            time_label,
            location: self.location,
        })
    }
}

/// Undo RFC 5545 folding: a line starting with space/tab continues the
/// previous one (the marker and the line break are removed).
fn unfold_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(line.to_owned());
    }
    lines
}

/// Split `NAME;PARAM=value:value` into (`NAME`, `value`); the first colon
/// ends the parameter section, so values may contain colons themselves.
fn split_property(line: &str) -> Option<(&str, &str)> {
    let (head, value) = line.split_once(':')?;
    let name = head.split(';').next()?.trim();
    Some((name, value))
}

/// Parse a `DTSTART` value: `YYYYMMDD`, `YYYYMMDDTHHMMSS[Z]`, or the dashed
/// `YYYY-MM-DD[THH:MM[:SS]]` spelling some exporters emit. Timezones are
/// kept as wall time (the label shown is the local wall time the event was
/// written with).
fn parse_dtstart(value: &str) -> Option<(i32, u32, u32, Option<String>)> {
    let value = value.trim();
    let (date, time) = value
        .split_once(['T', ' '])
        .map_or((value, None), |(d, t)| (d, Some(t)));
    let (year, month, day) = if date.contains('-') {
        let mut parts = date.split('-');
        (
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        )
    } else {
        if date.len() < 8 || !date.bytes().take(8).all(|b| b.is_ascii_digit()) {
            return None;
        }
        (
            date[..4].parse().ok()?,
            date[4..6].parse().ok()?,
            date[6..8].parse().ok()?,
        )
    };
    if !(1..=12).contains(&month) || day == 0 || day > crate::live::days_in_month(year, month) {
        return None;
    }
    let time_label = time.and_then(|time| {
        let digits: String = time
            .chars()
            .filter(|c| c.is_ascii_digit())
            .take(4)
            .collect();
        if digits.len() == 4 {
            Some(format!("{}:{}", &digits[..2], &digits[2..]))
        } else {
            None
        }
    });
    Some((year, month, day, time_label))
}

/// Undo iCalendar text escaping (`\,` `\;` `\\` `\n`).
fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(escaped) => out.push(escaped),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

/// Reload sources every [`REFRESH_INTERVAL`], sending the event list only
/// when it changed. Stops when the receiver is dropped.
pub fn spawn_worker(
    sources: Vec<String>,
) -> tokio::sync::mpsc::UnboundedReceiver<Vec<CalendarEvent>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut last: Option<Vec<CalendarEvent>> = None;
        loop {
            let sources_for_load = sources.clone();
            let outcome = tokio::task::spawn_blocking(move || load_events(&sources_for_load)).await;
            match outcome {
                Ok(events) => {
                    if last.as_ref() != Some(&events) {
                        last = Some(events.clone());
                        if tx.send(events).is_err() {
                            return;
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "calendar source load failed");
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

    // Raw string so the folded SUMMARY keeps its single-space continuation
    // marker (Rust `\` continuations would strip it).
    const SAMPLE_ICS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:1@example.com\r\nDTSTART;TZID=Europe/Berlin:20261207T090000\r\nSUMMARY:Team standup\\, planning\r\nLOCATION:Room 3\\; Building A\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261209\r\nSUMMARY:Ship v2.6\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nDTSTART:20261207T143000Z\r\nSUMMARY:Design review with a very long title that was folded acr\r\n oss two lines\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nSUMMARY:No start, must be skipped\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn parses_tzid_date_and_zulu_events_with_folding_and_escapes() {
        let events = parse_ics(SAMPLE_ICS);
        assert_eq!(events.len(), 3);

        let standup = &events[0];
        assert_eq!(standup.title, "Team standup, planning");
        assert_eq!(standup.date(), (2026, 12, 7));
        assert_eq!(standup.time_label.as_deref(), Some("09:00"));
        assert_eq!(standup.location.as_deref(), Some("Room 3; Building A"));

        let ship = &events[1];
        assert_eq!(ship.title, "Ship v2.6");
        assert_eq!(ship.date(), (2026, 12, 9));
        assert_eq!(ship.time_label, None);
        assert_eq!(ship.when_label(), "All day");

        let review = &events[2];
        assert_eq!(review.time_label.as_deref(), Some("14:30"));
        assert!(
            review.title.ends_with("across two lines"),
            "folded line rejoined: {}",
            review.title
        );
    }

    #[test]
    fn events_without_valid_starts_are_skipped_and_missing_titles_default() {
        let ics = "BEGIN:VEVENT\nDTSTART:20261340T090000\nSUMMARY:Bad month\nEND:VEVENT\n\
                   BEGIN:VEVENT\nDTSTART:20261208\nEND:VEVENT\n\
                   BEGIN:VEVENT\nDTSTART:2026-12-10T18:45:00\nSUMMARY:Dashed form\nEND:VEVENT\n";
        let events = parse_ics(ics);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].title, "Untitled");
        assert_eq!(events[1].title, "Dashed form");
        assert_eq!(events[1].time_label.as_deref(), Some("18:45"));
        assert_eq!(parse_ics(""), Vec::<CalendarEvent>::new());
        assert_eq!(
            parse_ics("not icalendar at all"),
            Vec::<CalendarEvent>::new()
        );
    }

    #[test]
    fn dedupe_sorts_and_drops_exact_duplicates() {
        let later = CalendarEvent {
            title: "B".into(),
            year: 2026,
            month: 12,
            day: 9,
            time_label: None,
            location: None,
        };
        let earlier = CalendarEvent {
            title: "A".into(),
            year: 2026,
            month: 12,
            day: 7,
            time_label: Some("09:00".into()),
            location: None,
        };
        let sorted = dedupe_sorted(vec![later.clone(), earlier.clone(), earlier.clone()]);
        assert_eq!(sorted, vec![earlier, later]);
    }

    #[test]
    fn today_and_upcoming_filters_respect_the_boundary() {
        let events = dedupe_sorted(sample_events());
        let today = events_on(&events, (2026, 12, 7));
        assert_eq!(today.len(), 2);
        assert_eq!(today[0].title, "Team standup");
        assert!(events_on(&events, (2026, 12, 8)).is_empty());

        let next = upcoming(&events, (2026, 12, 8), 5);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].title, "Ship v2.6");
        assert_eq!(upcoming(&events, (2026, 12, 1), 2).len(), 2);
        assert!(upcoming(&events, (2027, 1, 1), 5).is_empty());
    }

    #[test]
    fn sources_classify_urls_and_expand_home() {
        let home = Path::new("/home/tester");
        assert_eq!(
            classify_source("https://example.com/cal.ics", home),
            EventSource::Url("https://example.com/cal.ics".into())
        );
        assert_eq!(
            classify_source(" http://example.com/a.ics ", home),
            EventSource::Url("http://example.com/a.ics".into())
        );
        assert_eq!(
            classify_source("~/work.ics", home),
            EventSource::File(PathBuf::from("/home/tester/work.ics"))
        );
        assert_eq!(
            classify_source("/abs/path.ics", home),
            EventSource::File(PathBuf::from("/abs/path.ics"))
        );
        assert_eq!(
            classify_source("relative.ics", home),
            EventSource::File(PathBuf::from("relative.ics"))
        );
    }

    #[test]
    fn load_events_reads_files_and_tolerates_missing_sources() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cal.ics");
        std::fs::write(&path, SAMPLE_ICS).unwrap();
        let sources = vec![
            path.to_string_lossy().into_owned(),
            dir.path()
                .join("missing.ics")
                .to_string_lossy()
                .into_owned(),
        ];
        let events = load_events(&sources);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].date(), (2026, 12, 7));
        assert!(load_events(&[]).is_empty());
    }

    #[test]
    fn sample_events_land_on_the_demo_today() {
        let events = sample_events();
        assert_eq!(events_on(&events, (2026, 12, 7)).len(), 2);
    }
}
