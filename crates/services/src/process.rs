//! Fire-and-forget child processes that never become zombies.
//!
//! The shell does not ignore `SIGCHLD`, so a dropped [`std::process::Child`]
//! stays a zombie until the shell exits. Every volume step, brightness step and
//! launched app used to leave one behind.

use std::io;
use std::process::{Command, Stdio};

/// Spawn `command` with null stdio and reap it on a background thread once it
/// exits. Returns as soon as the process has started.
pub fn spawn_reaped(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::Builder::new()
        .name("reap-child".into())
        .spawn(move || {
            let _ = child.wait();
        })?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn starts_existing_programs_and_reports_missing_ones() {
        assert!(spawn_reaped(&mut Command::new("true")).is_ok());
        assert!(spawn_reaped(&mut Command::new("hyprlume-no-such-program")).is_err());
    }
}
