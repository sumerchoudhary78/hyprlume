//! Bounded, memory-only notification lifecycle. No timers, I/O or UI code.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
use super::markup;
use super::types::{Action, ImageData, Incoming, Notice, RawImage, Request, Signal, State};
use crate::config::Notifications as FocusConfig;
use anyhow::{bail, Context, Result};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) const MAX_ITEMS: usize = 24;
const MAX_POPUPS: usize = 3;
/// Bounds for the `image-data` hint: thumbnails only, so a sender cannot
/// bloat shell state with a full-frame buffer.
const MAX_IMAGE_DIM: i32 = 256;
const MAX_IMAGE_PIXELS: u32 = 65_536;

struct Record {
    notice: Notice,
    owner: String,
    expires: Option<Instant>,
    transient: bool,
    resident: bool,
}

#[derive(Default)]
pub(super) struct Store {
    records: Vec<Record>,
    next_id: u32,
    revision: u64,
    pub state: State,
    /// The user's manual DND toggle; `state.dnd` is manual OR scheduled.
    manual_dnd: bool,
    focus: FocusConfig,
    /// Local UTC offset in seconds (sampled by the shell at startup;
    /// refreshed on restart, so a DST change applies then).
    tz_offset_secs: i64,
    /// Test-only wall-clock override (epoch seconds).
    wall_override: Option<u64>,
}

fn text(input: &str, max_bytes: usize) -> String {
    let mut output = String::new();
    for ch in input.chars().filter(|ch| !ch.is_control() || *ch == '\n') {
        if output.len() + ch.len_utf8() > max_bytes {
            break;
        }
        output.push(ch);
    }
    output
}

/// An `image-path` hint is a sender-supplied absolute path; only ever used
/// as an image source for rendering, never executed or opened.
fn sanitize_image_path(path: &Option<String>) -> Option<String> {
    let path = path.as_deref()?.trim();
    if path.is_empty()
        || path.len() > 1024
        || !path.starts_with('/')
        || path.chars().any(char::is_control)
    {
        return None;
    }
    Some(path.to_owned())
}

/// `app_icon` is a themed icon name or an absolute path.
fn sanitize_app_icon(icon: &Option<String>) -> Option<String> {
    let icon = icon.as_deref()?.trim();
    if icon.is_empty()
        || icon.len() > 512
        || icon.chars().any(char::is_control)
        || icon.contains("..")
    {
        return None;
    }
    Some(text(icon, 512))
}

/// Validate one `image-data` hint and repack it as packed RGBA8. Returns
/// `None` for anything out of bounds or malformed (the notification itself
/// is still delivered, just without the image).
fn convert_image(raw: RawImage) -> Option<ImageData> {
    if raw.bits_per_sample != 8
        || !(1..=MAX_IMAGE_DIM).contains(&raw.width)
        || !(1..=MAX_IMAGE_DIM).contains(&raw.height)
        || !(3..=4).contains(&raw.channels)
    {
        return None;
    }
    let (width, height) = (raw.width as u32, raw.height as u32);
    if width.saturating_mul(height) > MAX_IMAGE_PIXELS {
        return None;
    }
    let channels = raw.channels as usize;
    let rowstride = raw.rowstride as usize;
    if raw.rowstride < raw.width * raw.channels {
        return None;
    }
    let needed = rowstride
        .checked_mul(height as usize - 1)?
        .checked_add(width as usize * channels)?;
    if raw.data.len() < needed {
        return None;
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        let row = &raw.data[y * rowstride..y * rowstride + width as usize * channels];
        for pixel in row.chunks_exact(channels) {
            rgba.extend_from_slice(&pixel[..3]);
            rgba.push(if channels == 4 { pixel[3] } else { 255 });
        }
    }
    Some(ImageData {
        width,
        height,
        rgba,
    })
}

impl Store {
    pub fn offline(&mut self, message: &str) {
        self.state.available = false;
        self.state.error = message.into();
        for record in &mut self.records {
            record.notice.active = false;
            record.notice.popup = false;
            record.expires = None;
        }
    }

    /// Install the configured Focus schedule and re-evaluate DND now.
    pub fn configure_focus(&mut self, focus: FocusConfig, tz_offset_secs: i64) {
        self.focus = focus;
        self.tz_offset_secs = tz_offset_secs;
        self.refresh_dnd();
    }

    #[cfg(test)]
    pub(super) fn set_wall_for_test(&mut self, epoch_secs: Option<u64>) {
        self.wall_override = epoch_secs;
    }

    fn now_secs(&self) -> u64 {
        match self.wall_override {
            Some(secs) => secs,
            None => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        }
    }

    /// `(weekday Monday=0, minute of day)` in local time.
    fn local_parts(&self, epoch_secs: u64) -> (usize, u32) {
        let local = epoch_secs as i64 + self.tz_offset_secs;
        let days = local.div_euclid(86_400);
        let seconds = local.rem_euclid(86_400);
        // 1970-01-01 was a Thursday (Monday-first index 3).
        let weekday = (days + 3).rem_euclid(7) as usize;
        (weekday, (seconds / 60) as u32)
    }

    fn scheduled_active(&self, epoch_secs: u64) -> bool {
        if self.focus.focus_windows.is_empty() {
            return false;
        }
        let (weekday, minute) = self.local_parts(epoch_secs);
        self.focus.focus_active(weekday, minute)
    }

    fn effective_dnd(&self, epoch_secs: u64) -> bool {
        self.manual_dnd || self.scheduled_active(epoch_secs)
    }

    /// Fold manual + scheduled DND into `state.dnd`; when effective,
    /// pending popups are withdrawn (never replayed later).
    fn refresh_dnd(&mut self) {
        self.state.dnd = self.effective_dnd(self.now_secs());
        if self.state.dnd {
            for record in &mut self.records {
                record.notice.popup = false;
            }
        }
    }

    pub fn snapshot(&self) -> State {
        State {
            items: self
                .records
                .iter()
                .map(|record| record.notice.clone())
                .collect(),
            unread: self
                .records
                .iter()
                .filter(|record| !record.notice.read)
                .count(),
            ..self.state.clone()
        }
    }

    pub fn receive(
        &mut self,
        owner: &str,
        input: Incoming,
        now: Instant,
    ) -> Result<(u32, Vec<Signal>)> {
        anyhow::ensure!(
            input.summary.len() <= 8192
                && input.body.len() <= 32768
                && input.app_name.len() <= 1024,
            "Notification text exceeds input limits"
        );
        anyhow::ensure!(
            input.actions.len() <= 32 && input.actions.len().is_multiple_of(2),
            "Notification actions must be key/label pairs"
        );
        anyhow::ensure!(input.timeout_ms >= -1, "Invalid notification timeout");
        let actions = input
            .actions
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| {
                !pair[0].is_empty() && pair[0].len() <= 64 && !pair[0].chars().any(char::is_control)
            })
            .take(3)
            .map(|pair| Action {
                key: pair[0].clone(),
                label: text(&pair[1], 48),
            })
            .collect();
        let replace = self.records.iter().position(|record| {
            record.notice.id == input.replaces_id && record.notice.active && record.owner == owner
        });
        let id = if let Some(index) = replace {
            self.records.remove(index).notice.id
        } else {
            loop {
                self.next_id = self.next_id.wrapping_add(1).max(1);
                if !self
                    .records
                    .iter()
                    .any(|record| record.notice.id == self.next_id)
                {
                    break self.next_id;
                }
            }
        };
        self.revision = self.revision.wrapping_add(1);
        let timeout_ms = if input.urgency >= 2 || input.resident || input.timeout_ms == 0 {
            None
        } else if input.timeout_ms == -1 {
            Some(7000)
        } else {
            Some(input.timeout_ms as u64)
        };
        let now_secs = self.now_secs();
        let scheduled = self.scheduled_active(now_secs);
        self.state.dnd = self.manual_dnd || scheduled;
        // The allow-list breaks through scheduled Focus only; the manual
        // toggle is an immediate hard silence.
        let allowed = scheduled && self.focus.allows(&input.app_name);
        let popup = !self.manual_dnd && (!scheduled || allowed) && !self.state.panel_open;
        let body = text(&input.body, 512);
        let segments = markup::parse(&body);
        let image_path = sanitize_image_path(&input.image_path);
        let app_icon = sanitize_app_icon(&input.app_icon);
        let image = input.image_data.and_then(convert_image);
        self.records.insert(
            0,
            Record {
                notice: Notice {
                    id,
                    revision: self.revision,
                    app_name: text(&input.app_name, 64),
                    summary: text(&input.summary, 128),
                    body,
                    actions,
                    urgency: input.urgency.min(2),
                    created_at: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64,
                    active: true,
                    popup,
                    read: self.state.panel_open,
                    segments,
                    image_path,
                    image,
                    app_icon,
                },
                owner: owner.into(),
                expires: timeout_ms.map(|ms| now + Duration::from_millis(ms)),
                transient: input.transient,
                resident: input.resident,
            },
        );
        // Older popups remain in the centre rather than producing an unbounded stack.
        let mut visible = 0;
        for record in &mut self.records {
            if record.notice.popup {
                visible += 1;
                if visible > MAX_POPUPS {
                    record.notice.popup = false;
                }
            }
        }
        let mut signals = Vec::new();
        if popup {
            if let Some(sound) = self.focus.sound_for(input.urgency.min(2)) {
                signals.push(Signal::Sound(sound.to_owned()));
            }
        }
        if self.records.len() > MAX_ITEMS {
            let removed = self.records.pop().unwrap();
            if removed.notice.active {
                signals.push(Signal::Closed {
                    owner: removed.owner,
                    id: removed.notice.id,
                    reason: 4,
                });
            }
        }
        Ok((id, signals))
    }

    fn finish(&mut self, index: usize, reason: u32, remove: bool) -> Vec<Signal> {
        let record = &mut self.records[index];
        let signals = if record.notice.active {
            vec![Signal::Closed {
                owner: record.owner.clone(),
                id: record.notice.id,
                reason,
            }]
        } else {
            Vec::new()
        };
        record.notice.active = false;
        record.notice.popup = false;
        record.expires = None;
        if reason == 2 {
            record.notice.read = true;
        }
        if remove || record.transient {
            self.records.remove(index);
        }
        signals
    }

    pub fn close_from_client(&mut self, owner: &str, id: u32) -> Result<Vec<Signal>> {
        let index = self
            .records
            .iter()
            .position(|record| {
                record.notice.active && record.notice.id == id && record.owner == owner
            })
            .context("No active notification belongs to this sender")?;
        Ok(self.finish(index, 3, true))
    }

    pub fn request(&mut self, request: Request) -> Result<Vec<Signal>> {
        match request {
            Request::Toggle => {
                self.state.panel_open = !self.state.panel_open;
                if self.state.panel_open {
                    for record in &mut self.records {
                        record.notice.read = true;
                        record.notice.popup = false;
                    }
                }
            }
            Request::Close => self.state.panel_open = false,
            Request::Dnd { enabled } => {
                self.manual_dnd = enabled;
                self.refresh_dnd();
            }
            // Periodic re-evaluation so a window starting/stopping is
            // reflected in the UI even when nothing arrives.
            Request::RefreshFocus => self.refresh_dnd(),
            Request::Clear => {
                let mut signals = Vec::new();
                while !self.records.is_empty() {
                    signals.extend(self.finish(0, 2, true));
                }
                return Ok(signals);
            }
            request => {
                let (id, revision) = match &request {
                    Request::Dismiss { id, revision }
                    | Request::Remove { id, revision }
                    | Request::Invoke { id, revision, .. } => (*id, *revision),
                    _ => unreachable!(),
                };
                let index = self
                    .records
                    .iter()
                    .position(|record| record.notice.id == id && record.notice.revision == revision)
                    .context("Notification was replaced or removed")?;
                match request {
                    Request::Dismiss { .. } => return Ok(self.finish(index, 2, false)),
                    Request::Remove { .. } => return Ok(self.finish(index, 2, true)),
                    Request::Invoke { key, .. } => {
                        let record = &mut self.records[index];
                        anyhow::ensure!(
                            record.notice.active
                                && record.notice.actions.iter().any(|action| action.key == key),
                            "Notification action is no longer available"
                        );
                        record.notice.read = true;
                        let mut signals = vec![Signal::Action {
                            owner: record.owner.clone(),
                            id,
                            key,
                        }];
                        if !record.resident {
                            signals.extend(self.finish(index, 2, false));
                        }
                        return Ok(signals);
                    }
                    _ => bail!("Invalid notification request"),
                }
            }
        }
        Ok(Vec::new())
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.records
            .iter()
            .filter_map(|record| record.expires)
            .min()
    }

    pub fn expire(&mut self, now: Instant) -> Vec<Signal> {
        let mut signals = Vec::new();
        for index in (0..self.records.len()).rev() {
            if self.records[index]
                .expires
                .is_some_and(|deadline| deadline <= now)
            {
                signals.extend(self.finish(index, 1, false));
            }
        }
        signals
    }
}
