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

/// Like [`spawn_reaped`], but also returns the child PID so a long-lived
/// process (the screen recorder) can later be signalled by the caller.
/// The child is still owned and reaped by the background thread.
pub fn spawn_reaped_pid(command: &mut Command) -> io::Result<u32> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let pid = child.id();
    std::thread::Builder::new()
        .name("reap-child".into())
        .spawn(move || {
            let _ = child.wait();
        })?;
    Ok(pid)
}

/// Send `SIGINT` to `pid` (the graceful-stop signal `wf-recorder` finalizes
/// its output file on). Returns false when there is no such process.
pub fn signal_int(pid: u32) -> bool {
    let Some(pid) = rustix::process::Pid::from_raw(pid as i32) else {
        return false;
    };
    rustix::process::kill_process(pid, rustix::process::Signal::INT).is_ok()
}

/// Whether a process with `pid` currently exists. Linux checks `/proc`;
/// other targets fall back to a harmless `SIGCONT` probe (records never
/// run there, so the answer only matters to tests and local tooling).
pub fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        match rustix::process::Pid::from_raw(pid as i32) {
            Some(pid) => rustix::process::kill_process(pid, rustix::process::Signal::CONT).is_ok(),
            None => false,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn starts_existing_programs_and_reports_missing_ones() {
        assert!(spawn_reaped(&mut Command::new("true")).is_ok());
        assert!(spawn_reaped(&mut Command::new("hyprlume-no-such-program")).is_err());
    }

    #[test]
    fn spawn_reaped_pid_returns_a_pid_for_started_programs() {
        let pid = spawn_reaped_pid(&mut Command::new("true")).expect("true spawns");
        assert!(pid > 0);
        assert!(spawn_reaped_pid(&mut Command::new("hyprlume-no-such-program")).is_err());
    }

    #[test]
    fn signals_and_liveness_agree_on_real_and_bogus_pids() {
        assert!(process_alive(std::process::id()));
        assert!(!process_alive(0));
        assert!(!process_alive(999_999_999));
        assert!(!signal_int(0));
        assert!(!signal_int(999_999_999));
    }
}
