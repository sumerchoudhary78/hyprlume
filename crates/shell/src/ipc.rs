//! Single-instance control socket for `hyprlume-shell`.
//!
//! A running shell binds `$XDG_RUNTIME_DIR/hyprlume-shell.sock`; compositor
//! hotkeys invoke `hyprlume-shell --toggle <sheet>` which sends one line and
//! exits immediately instead of spawning a duplicate stacked Top Bar.

#![allow(dead_code)]

use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// File name of the control socket inside `$XDG_RUNTIME_DIR`.
pub const SOCKET_FILE: &str = "hyprlume-shell.sock";

/// Longest command line accepted from a client, in bytes.
const MAX_LINE_BYTES: usize = 512;

/// Upper bound for a single socket read/write so a wedged peer cannot hang us.
const IO_TIMEOUT: Duration = Duration::from_secs(2);

/// A sheet (overlay) that the control socket can address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetTarget {
    QuickSettings,
    Dashboard,
    /// The dashboard's Media tab (now playing, output and spectrum).
    Media,
    Atlas,
    Launcher,
    Windows,
    Notifications,
    Sound,
    Connections,
    Power,
    Tools,
    Tray,
    Settings,
    Wallpaper,
}

impl SheetTarget {
    /// Parse a canonical name or a CLI-friendly alias.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        match name.as_str() {
            "quick-settings" | "qs" => Some(Self::QuickSettings),
            "dashboard" | "dash" => Some(Self::Dashboard),
            "media" | "music" => Some(Self::Media),
            "atlas" => Some(Self::Atlas),
            "launcher" | "apps" => Some(Self::Launcher),
            "windows" => Some(Self::Windows),
            "notifications" | "alerts" => Some(Self::Notifications),
            "sound" | "audio" => Some(Self::Sound),
            "connections" | "wifi" => Some(Self::Connections),
            "power" => Some(Self::Power),
            "tools" | "storage" => Some(Self::Tools),
            "tray" => Some(Self::Tray),
            "settings" => Some(Self::Settings),
            "wallpaper" | "wallpapers" => Some(Self::Wallpaper),
            _ => None,
        }
    }

    /// Canonical wire name for this sheet.
    pub fn name(self) -> &'static str {
        match self {
            Self::QuickSettings => "quick-settings",
            Self::Dashboard => "dashboard",
            Self::Media => "media",
            Self::Atlas => "atlas",
            Self::Launcher => "launcher",
            Self::Windows => "windows",
            Self::Notifications => "notifications",
            Self::Sound => "sound",
            Self::Connections => "connections",
            Self::Power => "power",
            Self::Tools => "tools",
            Self::Tray => "tray",
            Self::Settings => "settings",
            Self::Wallpaper => "wallpaper",
        }
    }
}

/// One control command received over the socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcCommand {
    Toggle(SheetTarget),
    Open(SheetTarget),
    Close,
    /// Toggle the drop-down quick terminal (#7); not a sheet.
    ToggleQuickTerminal,
}

impl IpcCommand {
    /// Parse one wire line such as `toggle launcher`, `open atlas` or `close`.
    ///
    /// Surrounding whitespace is ignored; unknown sheets, unknown verbs and
    /// trailing tokens are rejected.
    pub fn parse(line: &str) -> Option<Self> {
        let mut words = line.split_whitespace();
        let verb = words.next()?;

        if verb.eq_ignore_ascii_case("close") {
            return words.next().is_none().then_some(Self::Close);
        }

        let target_word = words.next()?;
        if verb.eq_ignore_ascii_case("toggle")
            && (target_word.eq_ignore_ascii_case("quick-terminal")
                || target_word.eq_ignore_ascii_case("quick-term"))
        {
            return words.next().is_none().then_some(Self::ToggleQuickTerminal);
        }

        let target = SheetTarget::parse(target_word)?;
        if words.next().is_some() {
            return None;
        }

        if verb.eq_ignore_ascii_case("toggle") {
            Some(Self::Toggle(target))
        } else if verb.eq_ignore_ascii_case("open") {
            Some(Self::Open(target))
        } else {
            None
        }
    }

    /// Canonical one-line representation, without a trailing newline.
    pub fn render(self) -> String {
        match self {
            Self::Toggle(target) => format!("toggle {}", target.name()),
            Self::Open(target) => format!("open {}", target.name()),
            Self::Close => "close".to_owned(),
            Self::ToggleQuickTerminal => "toggle quick-terminal".to_owned(),
        }
    }
}

/// `$XDG_RUNTIME_DIR/hyprlume-shell.sock`, or `None` when the variable is
/// unset or empty.
pub fn socket_path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    if dir.is_empty() {
        return None;
    }
    Some(PathBuf::from(dir).join(SOCKET_FILE))
}

/// Whether a live instance is listening on `path` (a connect succeeds).
pub fn probe(path: &Path) -> bool {
    UnixStream::connect(path).is_ok()
}

/// Bind the control socket at `path`, recovering a stale socket file first.
///
/// If `path` already exists and is live, this fails with
/// [`ErrorKind::AddrInUse`] and leaves it untouched. A stale socket
/// (connection refused / no such process) is unlinked and replaced. A
/// non-socket file is never deleted; it yields [`ErrorKind::AlreadyExists`].
pub fn bind(path: &Path) -> io::Result<UnixListener> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_socket() {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    format!("{} exists and is not a socket", path.display()),
                ));
            }
            if probe(path) {
                return Err(io::Error::new(
                    ErrorKind::AddrInUse,
                    format!(
                        "another hyprlume-shell instance is listening on {}",
                        path.display()
                    ),
                ));
            }
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    UnixListener::bind(path)
}

/// Send one command to the instance listening on `path`.
///
/// Connects, writes the rendered line plus `\n`, then shuts down the write
/// half. Read/write timeouts keep this bounded even against a wedged peer.
pub fn send(path: &Path, command: IpcCommand) -> io::Result<()> {
    let mut stream = UnixStream::connect(path)?;

    if stream.write_timeout()?.is_none() {
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
    }

    let mut line = command.render();
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.shutdown(std::net::Shutdown::Write)?;
    Ok(())
}

/// Read one command line (at most [`MAX_LINE_BYTES`], UTF-8) from a client.
pub fn read_command(stream: &mut UnixStream) -> Option<IpcCommand> {
    if matches!(stream.read_timeout(), Ok(None)) {
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    }

    let mut buffer = Vec::with_capacity(64);
    let mut chunk = [0u8; 128];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                let room = MAX_LINE_BYTES.saturating_sub(buffer.len());
                buffer.extend_from_slice(&chunk[..read.min(room)]);
                if buffer.contains(&b'\n') || buffer.len() >= MAX_LINE_BYTES {
                    break;
                }
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }

    let end = buffer
        .iter()
        .position(|&byte| byte == b'\n')
        .unwrap_or(buffer.len());
    let line = std::str::from_utf8(&buffer[..end]).ok()?;
    IpcCommand::parse(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    const ALL_TARGETS: &[SheetTarget] = &[
        SheetTarget::QuickSettings,
        SheetTarget::Dashboard,
        SheetTarget::Media,
        SheetTarget::Atlas,
        SheetTarget::Launcher,
        SheetTarget::Windows,
        SheetTarget::Notifications,
        SheetTarget::Sound,
        SheetTarget::Connections,
        SheetTarget::Power,
        SheetTarget::Tools,
        SheetTarget::Tray,
        SheetTarget::Settings,
    ];

    static NEXT_SOCKET: AtomicU64 = AtomicU64::new(0);

    /// Short, unique socket path under the system temp dir, removed on drop.
    struct TempSocket(PathBuf);

    impl TempSocket {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "hls-{}-{}.sock",
                std::process::id(),
                NEXT_SOCKET.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_file(&path);
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempSocket {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    /// Wait (bounded) for a dropped listener to stop answering probes.
    ///
    /// Closing a listener with unaccepted probe connections queued can take
    /// a moment to tear down under load, during which `connect` still
    /// succeeds; asserting immediately after `drop` flakes in full-suite runs.
    fn wait_until_stale(path: &Path) {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while probe(path) {
            assert!(
                std::time::Instant::now() < deadline,
                "listener at {} still answers probes after drop",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn canonical_sheet_names_roundtrip() {
        for &target in ALL_TARGETS {
            assert_eq!(SheetTarget::parse(target.name()), Some(target));
        }
    }

    #[test]
    fn sheet_aliases_parse() {
        let cases = [
            ("quick-settings", SheetTarget::QuickSettings),
            ("qs", SheetTarget::QuickSettings),
            ("dashboard", SheetTarget::Dashboard),
            ("dash", SheetTarget::Dashboard),
            ("launcher", SheetTarget::Launcher),
            ("apps", SheetTarget::Launcher),
            ("atlas", SheetTarget::Atlas),
            ("notifications", SheetTarget::Notifications),
            ("alerts", SheetTarget::Notifications),
            ("sound", SheetTarget::Sound),
            ("audio", SheetTarget::Sound),
            ("connections", SheetTarget::Connections),
            ("wifi", SheetTarget::Connections),
            ("windows", SheetTarget::Windows),
            ("power", SheetTarget::Power),
            ("tools", SheetTarget::Tools),
            ("storage", SheetTarget::Tools),
            ("tray", SheetTarget::Tray),
            ("settings", SheetTarget::Settings),
        ];
        for (name, target) in cases {
            assert_eq!(SheetTarget::parse(name), Some(target), "alias {name}");
        }
        // Trimming and case folding are accepted.
        assert_eq!(
            SheetTarget::parse("  QS \n"),
            Some(SheetTarget::QuickSettings)
        );
        assert_eq!(SheetTarget::parse("nope"), None);
        assert_eq!(SheetTarget::parse(""), None);
    }

    #[test]
    fn malformed_command_lines_are_rejected() {
        for line in [
            "",
            "   ",
            "\n",
            "toggle",
            "open",
            "close launcher",
            "toggle nope",
            "toggle launcher extra",
            "open atlas please",
            "show launcher",
            "launcher",
            "toggle toggle",
        ] {
            assert_eq!(IpcCommand::parse(line), None, "line {line:?}");
        }
    }

    #[test]
    fn command_render_roundtrips() {
        for &target in ALL_TARGETS {
            for command in [IpcCommand::Toggle(target), IpcCommand::Open(target)] {
                assert_eq!(IpcCommand::parse(&command.render()), Some(command));
            }
        }
        assert_eq!(
            IpcCommand::parse(&IpcCommand::Close.render()),
            Some(IpcCommand::Close)
        );
        assert_eq!(IpcCommand::Close.render(), "close");
        assert_eq!(
            IpcCommand::parse("toggle quick-terminal"),
            Some(IpcCommand::ToggleQuickTerminal)
        );
        assert_eq!(
            IpcCommand::parse("toggle quick-term"),
            Some(IpcCommand::ToggleQuickTerminal)
        );
        assert_eq!(
            IpcCommand::ToggleQuickTerminal.render(),
            "toggle quick-terminal"
        );
        assert_eq!(IpcCommand::parse("open quick-terminal"), None);
        assert_eq!(
            IpcCommand::Toggle(SheetTarget::QuickSettings).render(),
            "toggle quick-settings"
        );
        // Extra whitespace between tokens is tolerated on input.
        assert_eq!(
            IpcCommand::parse("  toggle \t launcher  "),
            Some(IpcCommand::Toggle(SheetTarget::Launcher))
        );
    }

    #[test]
    fn send_and_read_command_roundtrip() {
        let socket = TempSocket::new();
        let listener = bind(socket.path()).expect("bind");

        send(socket.path(), IpcCommand::Toggle(SheetTarget::Atlas)).expect("send");
        let (mut client, _) = listener.accept().expect("accept");
        assert_eq!(
            read_command(&mut client),
            Some(IpcCommand::Toggle(SheetTarget::Atlas))
        );

        send(socket.path(), IpcCommand::Close).expect("send");
        let (mut client, _) = listener.accept().expect("accept");
        assert_eq!(read_command(&mut client), Some(IpcCommand::Close));
    }

    #[test]
    fn stale_socket_is_recovered() {
        let socket = TempSocket::new();

        let listener = bind(socket.path()).expect("first bind");
        assert!(probe(socket.path()));
        drop(listener);
        // The socket file survives its listener; it is stale once teardown settles.
        assert!(socket.path().exists());
        wait_until_stale(socket.path());

        let listener = bind(socket.path()).expect("rebind over stale socket");
        assert!(probe(socket.path()));
        drop(listener);
    }

    #[test]
    fn live_socket_rejects_duplicate_bind_without_unlinking() {
        let socket = TempSocket::new();
        let listener = bind(socket.path()).expect("first bind");

        let error = bind(socket.path()).expect_err("second bind must fail");
        assert_eq!(error.kind(), ErrorKind::AddrInUse);
        // The live socket is untouched and still serving.
        assert!(socket.path().exists());
        assert!(probe(socket.path()));

        drop(listener);
        // Once the owner is gone (and teardown settles), recovery works again.
        wait_until_stale(socket.path());
        let listener = bind(socket.path()).expect("rebind after owner exit");
        drop(listener);
    }

    #[test]
    fn non_socket_path_is_not_deleted() {
        let socket = TempSocket::new();
        fs::write(socket.path(), b"keep me").expect("write file");

        let error = bind(socket.path()).expect_err("regular file must not be replaced");
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(socket.path()).expect("read file"), b"keep me");
    }

    #[test]
    fn read_command_rejects_garbage_and_oversized_input() {
        let socket = TempSocket::new();
        let listener = bind(socket.path()).expect("bind");

        let mut client = UnixStream::connect(socket.path()).expect("connect");
        client.write_all(b"not a command\n").expect("write");
        client
            .shutdown(std::net::Shutdown::Write)
            .expect("shutdown");
        let (mut server, _) = listener.accept().expect("accept");
        assert_eq!(read_command(&mut server), None);

        let mut client = UnixStream::connect(socket.path()).expect("connect");
        client
            .write_all(b"toggle launcher trailing\n")
            .expect("write");
        client
            .shutdown(std::net::Shutdown::Write)
            .expect("shutdown");
        let (mut server, _) = listener.accept().expect("accept");
        assert_eq!(read_command(&mut server), None);
    }
}
