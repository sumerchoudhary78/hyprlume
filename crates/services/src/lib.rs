//! Reusable native Rust desktop services for `hyprlume-shell`.
//!
//! All voice/LLM/HyprPilot dependencies have been removed; services are pure
//! desktop controllers (connectivity, notifications, power, polkit, storage,
//! credentials, clipboard, capture, idle, locking, portals, settings,
//! desktop preferences, XDG applications, audio, and system tray).

// Ported `pub(crate)` controller internals are wired into GPUI views in Phases 2–3.
#![allow(dead_code)]

pub mod audio;
pub mod config;
pub mod desktop;
pub mod process;
pub mod services;
pub mod tray;
