//! Native desktop services, separate from the AI command planner.
pub mod connectivity;
pub mod notifications;
pub mod power;

pub mod capture;
pub mod clipboard;
pub mod credentials;
pub mod desktop_preferences;
pub mod displays;
pub mod idle;
pub mod locking;
pub mod polkit;
pub mod portals;
pub mod settings;
pub mod storage;
mod tools;

#[cfg(all(test, target_os = "linux"))]
mod test_bus;

/// Bounded exponential backoff for service supervisors (1s, 2s, … capped at 30s).
pub(crate) fn retry_delay(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_secs(1u64 << attempt.min(5)).min(std::time::Duration::from_secs(30))
}

#[cfg(test)]
mod tests {
    use super::retry_delay;
    use std::time::Duration;

    #[test]
    fn retry_delay_is_exponential_and_bounded() {
        assert_eq!(retry_delay(0), Duration::from_secs(1));
        assert_eq!(retry_delay(1), Duration::from_secs(2));
        assert_eq!(retry_delay(3), Duration::from_secs(8));
        assert_eq!(retry_delay(4), Duration::from_secs(16));
        assert_eq!(retry_delay(10), Duration::from_secs(30));
    }
}
