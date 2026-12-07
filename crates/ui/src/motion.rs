//! Shared motion language for the Liquid Glass shell.
//!
//! Motion is reserved for state changes (hover, press, tab morph, sheet
//! entrance) so an idle desktop keeps its zero-wakeup budget. Durations are
//! short enough to feel immediate and always use an ease-out curve.

use std::time::Duration;

/// Hover, press and color feedback.
pub const FAST: Duration = Duration::from_millis(110);
/// Standard state changes: selection, toggles, tab morphs.
pub const BASE: Duration = Duration::from_millis(180);
/// Spatial moves: sheet entrance and drawer growth.
pub const SLOW: Duration = Duration::from_millis(260);
