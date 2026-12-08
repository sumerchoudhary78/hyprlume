//! Keep the shell off a sleeping discrete NVIDIA GPU on hybrid laptops.
//!
//! The Vulkan loader opens every installed driver while GPUI enumerates
//! adapters. On a hybrid laptop whose display runs on the integrated GPU,
//! loading NVIDIA's driver wakes the discrete GPU on every shell start, maps
//! ~140 MB of driver libraries and adds ~110 ms to startup, only for GPUI to
//! pick the integrated GPU anyway. When the display GPU is not NVIDIA and the
//! user has not chosen drivers themselves, hide NVIDIA's Vulkan driver.

use std::path::Path;

const USER_OVERRIDES: &[&str] = &[
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVERS_DISABLE",
];

/// Kernel driver of each DRM card, and whether a connector on it is connected.
fn drm_cards(root: &Path) -> Vec<(String, bool)> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names
        .iter()
        .filter(|n| n.starts_with("card") && !n.contains('-'))
        .filter_map(|card| {
            let driver = std::fs::read_link(root.join(card).join("device/driver")).ok()?;
            let driver = driver.file_name()?.to_string_lossy().into_owned();
            let prefix = format!("{card}-");
            let connected = names.iter().filter(|n| n.starts_with(&prefix)).any(|c| {
                std::fs::read_to_string(root.join(c).join("status"))
                    .is_ok_and(|status| status.trim() == "connected")
            });
            Some((driver, connected))
        })
        .collect()
}

/// True when NVIDIA is present but no display is connected to it.
fn should_hide_nvidia(cards: &[(String, bool)]) -> bool {
    let is_nvidia = |driver: &str| driver == "nvidia" || driver == "nouveau";
    let has_nvidia = cards.iter().any(|(d, _)| is_nvidia(d));
    let display_on_other = cards
        .iter()
        .any(|(d, connected)| *connected && !is_nvidia(d));
    let display_on_nvidia = cards
        .iter()
        .any(|(d, connected)| *connected && is_nvidia(d));
    has_nvidia && display_on_other && !display_on_nvidia
}

pub fn skip_unused_nvidia_driver() {
    if USER_OVERRIDES
        .iter()
        .any(|var| std::env::var_os(var).is_some())
    {
        return;
    }
    if should_hide_nvidia(&drm_cards(Path::new("/sys/class/drm"))) {
        tracing::info!("display runs on the integrated GPU; hiding the NVIDIA Vulkan driver");
        // Runs before GPUI or any Vulkan code reads the environment.
        std::env::set_var("VK_LOADER_DRIVERS_DISABLE", "*nvidia*");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter().map(|(d, c)| (d.to_string(), *c)).collect()
    }

    #[test]
    fn hides_nvidia_only_when_the_display_is_elsewhere() {
        assert!(should_hide_nvidia(&cards(&[
            ("nvidia", false),
            ("amdgpu", true)
        ])));
        assert!(should_hide_nvidia(&cards(&[
            ("i915", true),
            ("nvidia", false)
        ])));
        // External monitor wired to the dGPU: it must stay usable.
        assert!(!should_hide_nvidia(&cards(&[
            ("nvidia", true),
            ("amdgpu", true)
        ])));
        // NVIDIA-only desktop.
        assert!(!should_hide_nvidia(&cards(&[("nvidia", true)])));
        // No NVIDIA at all: nothing to do.
        assert!(!should_hide_nvidia(&cards(&[("amdgpu", true)])));
    }
}
