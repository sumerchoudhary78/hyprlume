//! Typed async Unix-socket IPC client for `hyprlume-comp` (with `niri` compatibility).
//!
//! Connects to `HYPRLUME_COMP_SOCKET` (falling back to `NIRI_SOCKET`), sends
//! newline-delimited JSON requests, and streams real-time workspace, window,
//! output, and keyboard-layout events for `hyprlume-shell`.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tokio::time::timeout;

/// Upper bound for one compositor IPC line (JSON event or reply).
const MAX_LINE_BYTES: usize = 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// Event streams are legitimately idle for long stretches; only treat a read as
/// dead after this much silence, then reconnect.
const EVENT_IDLE_TIMEOUT: Duration = Duration::from_secs(300);

/// Read one newline-delimited line, rejecting oversized payloads and stalls.
///
/// Returns `Ok(None)` on a clean EOF.
async fn read_line_limited(
    reader: &mut BufReader<UnixStream>,
    max_bytes: usize,
    wait: Duration,
) -> Result<Option<String>> {
    let mut line = String::new();
    let read = timeout(
        wait,
        (&mut *reader)
            .take(max_bytes as u64 + 1)
            .read_line(&mut line),
    )
    .await
    .context("timed out waiting for compositor IPC line")??;
    if read == 0 {
        return Ok(None);
    }
    if line.len() > max_bytes && !line.ends_with('\n') {
        bail!("compositor sent an oversized IPC line (>{max_bytes} bytes)");
    }
    Ok(Some(line))
}

async fn write_request(stream: &mut UnixStream, request: &CompRequest) -> Result<()> {
    let mut payload = serde_json::to_string(request)?;
    payload.push('\n');
    timeout(IO_TIMEOUT, stream.write_all(payload.as_bytes()))
        .await
        .context("timed out writing compositor request")??;
    timeout(IO_TIMEOUT, stream.flush())
        .await
        .context("timed out flushing compositor request")??;
    Ok(())
}

async fn connect_socket(path: &Path) -> Result<UnixStream> {
    timeout(CONNECT_TIMEOUT, UnixStream::connect(path))
        .await
        .context("timed out connecting to compositor socket")?
        .with_context(|| format!("connect to compositor socket {}", path.display()))
}

/// Resolve the compositor IPC socket path from `HYPRLUME_COMP_SOCKET` or `NIRI_SOCKET`.
pub fn socket_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("HYPRLUME_COMP_SOCKET").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    if let Some(path) = std::env::var_os("NIRI_SOCKET").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    bail!("neither HYPRLUME_COMP_SOCKET nor NIRI_SOCKET is set")
}

/// Workspace snapshot reported by `hyprlume-comp`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: u64,
    pub idx: u8,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub is_focused: bool,
    #[serde(default)]
    pub active_window_id: Option<u64>,
}

impl Workspace {
    pub fn display_label(&self) -> String {
        self.name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("Workspace {}", self.idx))
    }
}

/// Logical geometry of a tiled or floating window inside a workspace strip.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowLayout {
    /// Column and tile position in a scrollable workspace strip, if tiled.
    #[serde(default)]
    pub pos_in_scrolling_layout: Option<(usize, usize)>,
    /// Logical tile size `(width, height)` in pixels.
    #[serde(default)]
    pub tile_size: (f64, f64),
    /// Logical window size `(width, height)` in pixels.
    #[serde(default)]
    pub window_size: (i32, i32),
}

/// Open toplevel window reported by `hyprlume-comp`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub id: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<u64>,
    #[serde(default)]
    pub is_focused: bool,
    #[serde(default)]
    pub is_floating: bool,
    #[serde(default)]
    pub layout: WindowLayout,
}

impl Window {
    pub fn display_title(&self) -> &str {
        self.title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .or(self.app_id.as_deref())
            .unwrap_or("Untitled window")
    }

    pub fn display_app(&self) -> &str {
        self.app_id
            .as_deref()
            .and_then(|id| id.rsplit('.').next())
            .filter(|s| !s.is_empty())
            .unwrap_or("App")
    }
}

/// Physical/logical monitor output reported by `hyprlume-comp`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub name: String,
    #[serde(default)]
    pub make: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub logical_width: u32,
    #[serde(default)]
    pub logical_height: u32,
    #[serde(default = "default_scale")]
    pub scale: f64,
}

fn default_scale() -> f64 {
    1.0
}

/// Keyboard layouts reported by `hyprlume-comp`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardLayouts {
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub current_idx: usize,
}

impl KeyboardLayouts {
    pub fn active_name(&self) -> Option<&str> {
        self.names.get(self.current_idx).map(String::as_str)
    }
}

/// A screencast the compositor is running (screen sharing or recording).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cast {
    pub stream_id: u64,
    /// `PipeWire`, `WlrScreencopy` or `ImageCopyCapture`. The compositor
    /// reports only continuous captures here, never one-off screenshots.
    pub kind: String,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub pid: Option<i32>,
}

impl Cast {
    /// A live screen share or recording by a process other than `own_pid`.
    pub fn is_sharing(&self, own_pid: u32) -> bool {
        self.is_active && self.pid.and_then(|p| u32::try_from(p).ok()) != Some(own_pid)
    }
}

/// Live compositor state aggregated for `hyprlume-shell`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompState {
    pub workspaces: Vec<Workspace>,
    pub windows: Vec<Window>,
    pub outputs: Vec<Output>,
    pub keyboard_layouts: KeyboardLayouts,
    pub overview_open: bool,
    #[serde(default)]
    pub casts: Vec<Cast>,
}

impl CompState {
    /// Whether another process is sharing or recording the screen (or a
    /// window). `own_pid` excludes the caller's own captures.
    pub fn screen_shared(&self, own_pid: u32) -> bool {
        self.casts.iter().any(|cast| cast.is_sharing(own_pid))
    }

    pub fn focused_workspace(&self) -> Option<&Workspace> {
        self.workspaces
            .iter()
            .find(|ws| ws.is_focused)
            .or_else(|| self.workspaces.iter().find(|ws| ws.is_active))
    }

    pub fn windows_on(&self, workspace_id: u64) -> Vec<&Window> {
        self.windows
            .iter()
            .filter(|win| win.workspace_id == Some(workspace_id))
            .collect()
    }

    pub fn apply_event(&mut self, event: CompEvent) {
        match event {
            CompEvent::WorkspacesChanged { workspaces } => {
                self.workspaces = workspaces;
                self.workspaces.sort_by_key(|ws| ws.idx);
            }
            CompEvent::WorkspaceActivated { id, focused } => {
                let target_output = self
                    .workspaces
                    .iter()
                    .find(|ws| ws.id == id)
                    .and_then(|ws| ws.output.clone());
                for ws in &mut self.workspaces {
                    if ws.output == target_output {
                        ws.is_active = ws.id == id;
                    }
                    if focused {
                        ws.is_focused = ws.id == id;
                    }
                }
            }
            CompEvent::WindowsChanged { windows } => {
                self.windows = windows;
            }
            CompEvent::WindowOpenedOrChanged { window } => {
                if window.is_focused {
                    for existing in &mut self.windows {
                        existing.is_focused = false;
                    }
                }
                if let Some(slot) = self.windows.iter_mut().find(|w| w.id == window.id) {
                    *slot = window;
                } else {
                    self.windows.push(window);
                }
            }
            CompEvent::WindowClosed { id } => {
                self.windows.retain(|w| w.id != id);
            }
            CompEvent::WindowFocusChanged { id } => {
                for win in &mut self.windows {
                    win.is_focused = Some(win.id) == id;
                }
            }
            CompEvent::KeyboardLayoutsChanged { keyboard_layouts } => {
                self.keyboard_layouts = keyboard_layouts;
            }
            CompEvent::KeyboardLayoutSwitched { idx } => {
                self.keyboard_layouts.current_idx = idx;
            }
            CompEvent::OverviewOpenedOrClosed { is_open } => {
                self.overview_open = is_open;
            }
            CompEvent::CastsChanged { casts } => {
                self.casts = casts;
            }
            CompEvent::CastStartedOrChanged { cast } => {
                match self
                    .casts
                    .iter_mut()
                    .find(|c| c.stream_id == cast.stream_id)
                {
                    Some(existing) => *existing = cast,
                    None => self.casts.push(cast),
                }
            }
            CompEvent::CastStopped { stream_id } => {
                self.casts.retain(|c| c.stream_id != stream_id);
            }
            CompEvent::Other(_) => {}
        }
    }

    /// Sample session state for `--demo` / `--preview` development mode.
    pub fn sample() -> Self {
        Self {
            workspaces: vec![
                Workspace {
                    id: 1,
                    idx: 1,
                    name: Some("Development".into()),
                    output: Some("eDP-1".into()),
                    is_active: true,
                    is_focused: true,
                    active_window_id: Some(101),
                },
                Workspace {
                    id: 2,
                    idx: 2,
                    name: Some("Research".into()),
                    output: Some("eDP-1".into()),
                    is_active: false,
                    is_focused: false,
                    active_window_id: Some(201),
                },
                Workspace {
                    id: 3,
                    idx: 3,
                    name: Some("Operations".into()),
                    output: Some("eDP-1".into()),
                    is_active: false,
                    is_focused: false,
                    active_window_id: Some(301),
                },
            ],
            windows: vec![
                Window {
                    id: 101,
                    title: Some("hyprlume — crates/shell".into()),
                    app_id: Some("dev.zed.Zed".into()),
                    workspace_id: Some(1),
                    is_focused: true,
                    is_floating: false,
                    layout: WindowLayout {
                        pos_in_scrolling_layout: Some((1, 1)),
                        tile_size: (1180.0, 1000.0),
                        window_size: (1180, 1000),
                    },
                },
                Window {
                    id: 102,
                    title: Some("cargo test --workspace".into()),
                    app_id: Some("com.mitchellh.ghostty".into()),
                    workspace_id: Some(1),
                    is_focused: false,
                    is_floating: false,
                    layout: WindowLayout {
                        pos_in_scrolling_layout: Some((2, 1)),
                        tile_size: (700.0, 1000.0),
                        window_size: (700, 1000),
                    },
                },
                Window {
                    id: 201,
                    title: Some("Wayland Protocol Docs".into()),
                    app_id: Some("org.mozilla.firefox".into()),
                    workspace_id: Some(2),
                    is_focused: false,
                    is_floating: false,
                    layout: WindowLayout {
                        pos_in_scrolling_layout: Some((1, 1)),
                        tile_size: (1240.0, 1000.0),
                        window_size: (1240, 1000),
                    },
                },
                Window {
                    id: 301,
                    title: Some("System Monitor".into()),
                    app_id: Some("org.hyprlume.Monitor".into()),
                    workspace_id: Some(3),
                    is_focused: false,
                    is_floating: false,
                    layout: WindowLayout {
                        pos_in_scrolling_layout: Some((1, 1)),
                        tile_size: (960.0, 1000.0),
                        window_size: (960, 1000),
                    },
                },
            ],
            outputs: vec![Output {
                name: "eDP-1".into(),
                make: "Sample".into(),
                model: "Caldera Display".into(),
                logical_width: 1920,
                logical_height: 1080,
                scale: 1.0,
            }],
            keyboard_layouts: KeyboardLayouts {
                names: vec!["English (US)".into()],
                current_idx: 0,
            },
            overview_open: false,
            casts: Vec::new(),
        }
    }
}

/// Request sent to `hyprlume-comp` over the IPC socket (niri-compatible JSON format).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompRequest {
    Workspaces,
    Windows,
    Outputs,
    EventStream,
    Action(CompAction),
}

/// Compositor actions dispatched by `hyprlume-shell`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompAction {
    FocusWorkspace {
        reference: WorkspaceReference,
    },
    FocusWindow {
        id: u64,
    },
    CloseWindow {
        id: Option<u64>,
    },
    /// Fullscreen the given window (`id: None` = the focused window).
    FullscreenWindow {
        id: Option<u64>,
    },
    /// Toggle the given window between floating and tiled (`id: None` = focused).
    ToggleWindowFloating {
        id: Option<u64>,
    },
    /// Struct variant: niri's IPC expects `{"MaximizeColumn":{}}`.
    MaximizeColumn {},
    /// Struct variant: niri's IPC expects `{"CenterColumn":{}}`.
    CenterColumn {},
    /// Move a window (`window_id: None` = focused) to a workspace reference.
    MoveWindowToWorkspace {
        window_id: Option<u64>,
        reference: WorkspaceReference,
        focus: bool,
    },
    /// Struct variant: niri's IPC expects `{"ToggleOverview":{}}`, not a bare string.
    ToggleOverview {},
    SwitchLayout {
        layout: LayoutSwitchTarget,
    },
    /// Name a workspace (`workspace: None` = the focused workspace).
    SetWorkspaceName {
        name: String,
        workspace: Option<WorkspaceReference>,
    },
    /// Clear a workspace's name (`reference: None` = the focused workspace).
    UnsetWorkspaceName {
        reference: Option<WorkspaceReference>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceReference {
    Id(u64),
    Index(u8),
    Name(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutSwitchTarget {
    Next,
    Prev,
    Index(u8),
}

/// Event streamed from `hyprlume-comp`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CompEvent {
    WorkspacesChanged {
        workspaces: Vec<Workspace>,
    },
    WorkspaceActivated {
        id: u64,
        focused: bool,
    },
    WindowsChanged {
        windows: Vec<Window>,
    },
    WindowOpenedOrChanged {
        window: Window,
    },
    WindowClosed {
        id: u64,
    },
    WindowFocusChanged {
        id: Option<u64>,
    },
    KeyboardLayoutsChanged {
        keyboard_layouts: KeyboardLayouts,
    },
    KeyboardLayoutSwitched {
        idx: usize,
    },
    OverviewOpenedOrClosed {
        is_open: bool,
    },
    CastsChanged {
        casts: Vec<Cast>,
    },
    CastStartedOrChanged {
        cast: Cast,
    },
    CastStopped {
        stream_id: u64,
    },
    #[serde(untagged)]
    Other(serde_json::Value),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
enum Reply {
    Ok(serde_json::Value),
    Err(String),
}

/// Async IPC client for `hyprlume-comp`.
#[derive(Debug, Clone)]
pub struct CompClient {
    socket: PathBuf,
}

impl CompClient {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            socket: socket_path()?,
        })
    }

    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
        }
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Send a single request and await the compositor's JSON reply.
    pub async fn send(&self, request: &CompRequest) -> Result<serde_json::Value> {
        let stream = connect_socket(&self.socket).await?;
        Self::send_on_stream(stream, request).await
    }

    /// Send a single request over an already-connected Unix stream.
    pub async fn send_on_stream(
        stream: UnixStream,
        request: &CompRequest,
    ) -> Result<serde_json::Value> {
        Self::send_on_stream_with_timeout(stream, request, IO_TIMEOUT, MAX_LINE_BYTES).await
    }

    async fn send_on_stream_with_timeout(
        mut stream: UnixStream,
        request: &CompRequest,
        wait: Duration,
        max_line: usize,
    ) -> Result<serde_json::Value> {
        write_request(&mut stream, request).await?;
        let mut reader = BufReader::new(stream);
        let line = read_line_limited(&mut reader, max_line, wait)
            .await?
            .context("compositor closed IPC connection without reply")?;
        match serde_json::from_str::<Reply>(line.trim())
            .with_context(|| format!("parse compositor reply: {}", line.trim()))?
        {
            Reply::Ok(value) => Ok(value),
            Reply::Err(message) => bail!("compositor error: {message}"),
        }
    }

    pub async fn action(&self, action: CompAction) -> Result<()> {
        self.send(&CompRequest::Action(action)).await?;
        Ok(())
    }

    pub async fn focus_workspace(&self, id: u64) -> Result<()> {
        self.action(CompAction::FocusWorkspace {
            reference: WorkspaceReference::Id(id),
        })
        .await
    }

    pub async fn focus_window(&self, id: u64) -> Result<()> {
        self.action(CompAction::FocusWindow { id }).await
    }

    /// Name a workspace by reference (`None` = the focused workspace).
    pub async fn set_workspace_name(
        &self,
        name: impl Into<String>,
        workspace: Option<WorkspaceReference>,
    ) -> Result<()> {
        self.action(CompAction::SetWorkspaceName {
            name: name.into(),
            workspace,
        })
        .await
    }

    /// Clear a workspace's name (`None` = the focused workspace).
    pub async fn unset_workspace_name(&self, reference: Option<WorkspaceReference>) -> Result<()> {
        self.action(CompAction::UnsetWorkspaceName { reference })
            .await
    }

    /// Subscribe to the live `EventStream` from `hyprlume-comp`.
    pub async fn subscribe(&self) -> Result<mpsc::Receiver<CompEvent>> {
        let stream = connect_socket(&self.socket).await?;
        Self::subscribe_on_stream(stream).await
    }

    /// Subscribe to the live `EventStream` over an already-connected Unix stream.
    pub async fn subscribe_on_stream(mut stream: UnixStream) -> Result<mpsc::Receiver<CompEvent>> {
        write_request(&mut stream, &CompRequest::EventStream).await?;

        let mut reader = BufReader::new(stream);
        let first_line = read_line_limited(&mut reader, MAX_LINE_BYTES, IO_TIMEOUT)
            .await?
            .context("compositor closed event stream immediately")?;
        match serde_json::from_str::<Reply>(first_line.trim())? {
            Reply::Ok(_) => {}
            Reply::Err(message) => bail!("compositor refused EventStream: {message}"),
        }

        let (tx, rx) = mpsc::channel(64);
        tokio::spawn(async move {
            loop {
                match read_line_limited(&mut reader, MAX_LINE_BYTES, EVENT_IDLE_TIMEOUT).await {
                    Ok(None) => break,
                    Ok(Some(line)) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<CompEvent>(trimmed) {
                            Ok(event) => {
                                if tx.send(event).await.is_err() {
                                    break;
                                }
                            }
                            Err(err) => {
                                tracing::debug!("ignored unknown compositor event: {err}");
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!("compositor event stream read error: {err}");
                        break;
                    }
                }
            }
        });
        Ok(rx)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn screencast_events_track_active_shares() {
        let mut state = CompState::default();
        let event: CompEvent = serde_json::from_str(
            r#"{"CastStartedOrChanged":{"cast":{"stream_id":4,"session_id":1,"kind":"PipeWire","target":{"Output":{"name":"eDP-1"}},"is_dynamic_target":false,"is_active":true,"pid":77,"pw_node_id":52}}}"#,
        )
        .expect("cast event");
        state.apply_event(event);
        assert!(state.screen_shared(1));
        // Our own capture does not count.
        assert!(!state.screen_shared(77));

        // A recorder (wf-recorder) is sharing too; a paused cast is not.
        state.apply_event(
            serde_json::from_str(
                r#"{"CastsChanged":{"casts":[{"stream_id":9,"session_id":2,"kind":"WlrScreencopy","target":{"Nothing":{}},"is_dynamic_target":false,"is_active":true,"pid":null,"pw_node_id":null},{"stream_id":10,"session_id":3,"kind":"PipeWire","target":{"Nothing":{}},"is_dynamic_target":false,"is_active":false,"pid":5,"pw_node_id":null}]}}"#,
            )
            .expect("casts event"),
        );
        assert!(state.screen_shared(1));
        state.apply_event(CompEvent::CastStopped { stream_id: 9 });
        assert!(!state.screen_shared(1));

        state.apply_event(CompEvent::CastStopped { stream_id: 10 });
        assert!(state.casts.is_empty());
    }

    use super::*;

    #[test]
    fn state_applies_workspace_and_window_events() {
        let mut state = CompState::default();
        state.apply_event(CompEvent::WorkspacesChanged {
            workspaces: vec![
                Workspace {
                    id: 2,
                    idx: 2,
                    name: Some("Research".into()),
                    output: Some("eDP-1".into()),
                    is_active: false,
                    is_focused: false,
                    active_window_id: None,
                },
                Workspace {
                    id: 1,
                    idx: 1,
                    name: None,
                    output: Some("eDP-1".into()),
                    is_active: true,
                    is_focused: true,
                    active_window_id: None,
                },
            ],
        });
        assert_eq!(state.workspaces[0].idx, 1);
        assert_eq!(state.workspaces[0].display_label(), "Workspace 1");
        assert_eq!(state.focused_workspace().unwrap().id, 1);

        state.apply_event(CompEvent::WorkspaceActivated {
            id: 2,
            focused: true,
        });
        assert_eq!(state.focused_workspace().unwrap().id, 2);
        assert!(!state.workspaces[0].is_active);
        assert!(state.workspaces[1].is_active);

        state.apply_event(CompEvent::WindowOpenedOrChanged {
            window: Window {
                id: 42,
                title: Some("Terminal".into()),
                app_id: Some("com.mitchellh.ghostty".into()),
                workspace_id: Some(2),
                is_focused: true,
                is_floating: false,
                layout: WindowLayout::default(),
            },
        });
        assert_eq!(state.windows_on(2).len(), 1);
        assert_eq!(state.windows_on(2)[0].display_app(), "ghostty");

        state.apply_event(CompEvent::WindowClosed { id: 42 });
        assert!(state.windows_on(2).is_empty());
    }

    #[tokio::test]
    async fn client_sends_actions_and_reads_event_stream_over_unix_socket() {
        // 1. FocusWindow action over paired Unix stream
        let (client_stream, server_stream) = UnixStream::pair().unwrap();
        let server = tokio::spawn(async move {
            let (r, mut w) = server_stream.into_split();
            let mut reader = BufReader::new(r);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let req: CompRequest = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(req, CompRequest::Action(CompAction::FocusWindow { id: 99 }));
            w.write_all(b"{\"Ok\":\"Handled\"}\n").await.unwrap();
        });
        CompClient::send_on_stream(
            client_stream,
            &CompRequest::Action(CompAction::FocusWindow { id: 99 }),
        )
        .await
        .unwrap();
        server.await.unwrap();

        // 2. EventStream subscription over paired Unix stream
        let (client_stream, server_stream) = UnixStream::pair().unwrap();
        let server = tokio::spawn(async move {
            let (r, mut w) = server_stream.into_split();
            let mut reader = BufReader::new(r);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let req: CompRequest = serde_json::from_str(line.trim()).unwrap();
            assert_eq!(req, CompRequest::EventStream);
            w.write_all(b"{\"Ok\":\"Handled\"}\n").await.unwrap();
            let ev = serde_json::to_string(&CompEvent::OverviewOpenedOrClosed { is_open: true })
                .unwrap();
            w.write_all(format!("{ev}\n").as_bytes()).await.unwrap();
        });
        let mut rx = CompClient::subscribe_on_stream(client_stream)
            .await
            .unwrap();
        let event = rx.recv().await.unwrap();
        assert_eq!(event, CompEvent::OverviewOpenedOrClosed { is_open: true });
        server.await.unwrap();
    }

    #[tokio::test]
    async fn stalled_server_times_out_instead_of_hanging() {
        let (client_stream, server_stream) = UnixStream::pair().unwrap();
        let _server = server_stream; // Held open, but never replies.
        let started = std::time::Instant::now();
        let error = CompClient::send_on_stream_with_timeout(
            client_stream,
            &CompRequest::Workspaces,
            Duration::from_millis(50),
            MAX_LINE_BYTES,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn oversized_reply_line_is_rejected() {
        let (client_stream, server_stream) = UnixStream::pair().unwrap();
        let server = tokio::spawn(async move {
            let (r, mut w) = server_stream.into_split();
            let mut reader = BufReader::new(r);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            // No newline: one byte past the test cap.
            w.write_all(&[b'x'; 65]).await.unwrap();
            w.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
        });
        let error = CompClient::send_on_stream_with_timeout(
            client_stream,
            &CompRequest::Workspaces,
            Duration::from_secs(2),
            64,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("oversized"), "{error}");
        server.await.unwrap();
    }

    #[test]
    fn toggle_overview_serializes_like_niri_ipc() {
        let json = serde_json::to_string(&CompRequest::Action(CompAction::ToggleOverview {}))
            .expect("serialize");
        assert_eq!(json, r#"{"Action":{"ToggleOverview":{}}}"#);
    }

    #[test]
    fn workspace_name_actions_serialize_like_niri_ipc() {
        let cases = [
            (
                CompAction::SetWorkspaceName {
                    name: "dev".into(),
                    workspace: None,
                },
                r#"{"Action":{"SetWorkspaceName":{"name":"dev","workspace":null}}}"#,
            ),
            (
                CompAction::SetWorkspaceName {
                    name: "research".into(),
                    workspace: Some(WorkspaceReference::Index(2)),
                },
                r#"{"Action":{"SetWorkspaceName":{"name":"research","workspace":{"Index":2}}}}"#,
            ),
            (
                CompAction::UnsetWorkspaceName { reference: None },
                r#"{"Action":{"UnsetWorkspaceName":{"reference":null}}}"#,
            ),
            (
                CompAction::UnsetWorkspaceName {
                    reference: Some(WorkspaceReference::Name("dev".into())),
                },
                r#"{"Action":{"UnsetWorkspaceName":{"reference":{"Name":"dev"}}}}"#,
            ),
        ];
        for (action, expected) in cases {
            let json =
                serde_json::to_string(&CompRequest::Action(action)).expect("serialize action");
            assert_eq!(json, expected);
        }
    }

    #[test]
    fn window_menu_actions_serialize_like_niri_ipc() {
        let cases = [
            (
                CompAction::FullscreenWindow { id: None },
                r#"{"Action":{"FullscreenWindow":{"id":null}}}"#,
            ),
            (
                CompAction::FullscreenWindow { id: Some(7) },
                r#"{"Action":{"FullscreenWindow":{"id":7}}}"#,
            ),
            (
                CompAction::ToggleWindowFloating { id: None },
                r#"{"Action":{"ToggleWindowFloating":{"id":null}}}"#,
            ),
            (
                CompAction::MaximizeColumn {},
                r#"{"Action":{"MaximizeColumn":{}}}"#,
            ),
            (
                CompAction::CenterColumn {},
                r#"{"Action":{"CenterColumn":{}}}"#,
            ),
            (
                CompAction::MoveWindowToWorkspace {
                    window_id: None,
                    reference: WorkspaceReference::Index(2),
                    focus: true,
                },
                r#"{"Action":{"MoveWindowToWorkspace":{"window_id":null,"reference":{"Index":2},"focus":true}}}"#,
            ),
            (
                CompAction::MoveWindowToWorkspace {
                    window_id: Some(9),
                    reference: WorkspaceReference::Index(3),
                    focus: false,
                },
                r#"{"Action":{"MoveWindowToWorkspace":{"window_id":9,"reference":{"Index":3},"focus":false}}}"#,
            ),
        ];
        for (action, expected) in cases {
            let json =
                serde_json::to_string(&CompRequest::Action(action)).expect("serialize action");
            assert_eq!(json, expected);
        }
    }
}
