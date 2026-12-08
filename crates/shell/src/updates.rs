//! Pending package updates for the bar: official repos via `checkupdates`
//! (pacman-contrib; it syncs to a temporary database, never the system one)
//! and the AUR via `paru -Qua` or `yay -Qua`.

use std::process::{Command, Stdio};
use std::time::Duration;

/// How often to check. A check syncs package databases over the network.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// Delay after start-up, so the check never competes with login.
pub const FIRST_CHECK_DELAY: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateCount {
    pub repo: usize,
    pub aur: usize,
}

impl UpdateCount {
    pub fn total(self) -> usize {
        self.repo + self.aur
    }
}

/// Count package lines (`name old -> new`), ignoring blanks and warnings.
pub fn count_updates(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            let line = line.trim();
            !line.is_empty()
                && !line.starts_with("::")
                && !line.starts_with("==>")
                && !line.to_ascii_lowercase().starts_with("warning")
                && line.contains("->")
        })
        .count()
}

fn has(binary: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()))
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    // checkupdates exits 2 when there is nothing to update.
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The AUR helper to use, if any.
pub fn aur_helper() -> Option<&'static str> {
    ["paru", "yay"].into_iter().find(|h| has(h))
}

/// Check for updates. Blocking and slow (network): run off the UI thread.
/// `None` when this is not an Arch system with pacman-contrib.
pub fn check() -> Option<UpdateCount> {
    if !has("checkupdates") {
        return None;
    }
    let repo = count_updates(&run("checkupdates", &[])?);
    let aur = aur_helper()
        .and_then(|helper| run(helper, &["-Qua"]))
        .map(|text| count_updates(&text))
        .unwrap_or(0);
    Some(UpdateCount { repo, aur })
}

/// Check on a schedule while the bar shows the Updates module. Sends each
/// result; `None` means checking is unsupported here.
pub fn spawn_worker(
    mut wants: tokio::sync::watch::Receiver<crate::bar_status::Wants>,
) -> tokio::sync::mpsc::UnboundedReceiver<Option<UpdateCount>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            if !wants.borrow_and_update().updates {
                if wants.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let Ok(count) = tokio::task::spawn_blocking(check).await else {
                return;
            };
            if tx.send(count).is_err() || count.is_none() {
                return;
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
    rx
}

/// Command that upgrades everything, run in a terminal when the user clicks.
pub fn upgrade_command() -> Vec<String> {
    match aur_helper() {
        Some(helper) => vec![helper.to_owned(), "-Syu".to_owned()],
        None => vec!["sudo".into(), "pacman".into(), "-Syu".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_package_lines() {
        let text = "linux 6.17.1.arch1-1 -> 6.17.2.arch1-1\nmesa 1:25.2.4-1 -> 1:25.2.5-1\n\n:: Synchronizing package databases...\nwarning: something\n";
        assert_eq!(count_updates(text), 2);
        assert_eq!(count_updates(""), 0);
        assert_eq!(UpdateCount { repo: 2, aur: 3 }.total(), 5);
    }
}
