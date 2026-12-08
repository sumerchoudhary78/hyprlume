use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Toggle,
    Close,
    Dnd {
        enabled: bool,
    },
    /// Re-evaluate the scheduled Focus window against the wall clock.
    RefreshFocus,
    Dismiss {
        id: u32,
        revision: u64,
    },
    Remove {
        id: u32,
        revision: u64,
    },
    Invoke {
        id: u32,
        revision: u64,
        key: String,
    },
    Clear,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub key: String,
    pub label: String,
}

/// One run of body text with its markup styling. `link` is a sanitized
/// `http:`/`https:`/`mailto:` target, or `None` for plain text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSegment {
    pub text: String,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// Packed RGBA8 pixels (no row padding) decoded from the `image-data`
/// hint, bounded by the store so a sender cannot bloat shell state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notice {
    pub id: u32,
    pub revision: u64,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<Action>,
    pub urgency: u8,
    pub created_at: u64,
    pub active: bool,
    pub popup: bool,
    pub read: bool,
    /// Body parsed as markup (`body-markup` capability); empty for plain
    /// or empty bodies. In-process only (never serialized into `State`
    /// JSON): the shell receives it through the watch channel, keeping
    /// the wire form bounded.
    #[serde(default, skip)]
    pub segments: Vec<TextSegment>,
    /// Absolute path from the `image-path` hint, when valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_path: Option<String>,
    /// Pixels from the `image-data` hint, when valid and within bounds.
    /// In-process only, like `segments`.
    #[serde(default, skip)]
    pub image: Option<ImageData>,
    /// The sender's `app_icon` (themed name or absolute path), when valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_icon: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub available: bool,
    pub error: String,
    pub panel_open: bool,
    pub dnd: bool,
    pub unread: usize,
    pub items: Vec<Notice>,
}

/// D-Bus input stays outside the AI protocol and carries no executable command.
#[derive(Default)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) struct Incoming {
    pub app_name: String,
    pub replaces_id: u32,
    pub summary: String,
    pub body: String,
    pub actions: Vec<String>,
    pub urgency: u8,
    pub timeout_ms: i32,
    pub transient: bool,
    pub resident: bool,
    pub image_path: Option<String>,
    pub app_icon: Option<String>,
    pub image_data: Option<RawImage>,
}

/// The `image-data` hint exactly as received: `(width, height, rowstride,
/// has_alpha, bits_per_sample, channels, data)`. The store validates and
/// repacks it into [`ImageData`]; malformed input drops only the image.
#[derive(Debug, Default)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) struct RawImage {
    pub width: i32,
    pub height: i32,
    pub rowstride: i32,
    pub has_alpha: bool,
    pub bits_per_sample: i32,
    pub channels: i32,
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Signal {
    Closed {
        owner: String,
        id: u32,
        reason: u32,
    },
    Action {
        owner: String,
        id: u32,
        key: String,
    },
    /// Play this configured popup sound (name or file path).
    Sound(String),
}
