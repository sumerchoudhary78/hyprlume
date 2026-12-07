//! Caldera editorial glass design system for `hyprlume-shell`.
//!
//! `theme` holds platform-independent tokens, metrics, and Wayland layer-shell
//! namespaces shared with `hyprlume-comp`. `gpui_components` provides the GPUI
//! element builders when built with `--features gpui-backend`.

pub mod motion;
pub mod theme;

#[cfg(feature = "gpui-backend")]
pub mod gpui_components;

pub use theme::{CalderaTheme, LayerNamespaces, Metrics, Typography};
