//! System tray (StatusNotifierItem + DBusMenu) state models for `hyprlume-shell`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    pub id: String,
    pub title: String,
    pub icon_name: Option<String>,
    pub has_menu: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayState {
    pub available: bool,
    pub items: Vec<TrayItem>,
}
