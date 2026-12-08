//! `hyprlume-shell` — Pure-Rust GPUI desktop shell for `hyprlume-comp`.

#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
mod app_icons;
mod backends;
// Bar data workers are driven from the GPUI app; parsers stay testable headless.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
mod bar_status;
mod calc;
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
mod calendar;
mod clipboard_store;
mod emoji;
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
mod filesearch;
#[cfg(all(feature = "gpui-backend", target_os = "linux"))]
mod gpu_select;
mod ipc;
mod keybindings;
mod launch_history;
mod launcher_entry;
mod live;
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
mod notes;
mod overlays;
mod quick_settings;
mod quick_terminal;
mod regressions;
mod session;
mod state;
mod telemetry;
mod theme_export;
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
mod updates;
#[cfg(feature = "gpui-backend")]
mod visualizer;
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
mod weather;

#[cfg(feature = "gpui-backend")]
mod control_center;
#[cfg(feature = "gpui-backend")]
mod controls;
#[cfg(feature = "gpui-backend")]
mod frame_bench;
#[cfg(feature = "gpui-backend")]
mod gpui_app;
#[cfg(feature = "gpui-backend")]
mod gpui_overlays;

use anyhow::Result;
use clap::Parser;
use hyprlume_comp_client::{CompClient, CompRequest, CompState};
use hyprlume_services::{
    config::Config,
    desktop::{sample_apps, scan_xdg_applications},
};
use hyprlume_ui::{CalderaTheme, LayerNamespaces};
use state::ShellState;

#[derive(Debug, Parser)]
#[command(
    name = "hyprlume-shell",
    version,
    about = "Pure-Rust GPUI desktop shell for hyprlume-comp"
)]
struct Cli {
    /// Run with synthetic sample workspaces, apps, and devices.
    #[arg(long)]
    demo: bool,

    /// Open as ordinary desktop windows instead of Wayland layer-shell surfaces.
    #[arg(long)]
    preview: bool,

    /// Disable compositor Liquid Glass refraction and spring transitions.
    #[arg(long)]
    reduced_effects: bool,

    /// Use high-contrast Caldera surfaces and focus rims.
    #[arg(long)]
    high_contrast: bool,

    /// Print resolved config, compositor state, and indexed apps, then exit.
    #[arg(long)]
    check: bool,

    /// Immediately open a sheet on startup (`atlas`, `quick-settings`, or `launcher`).
    #[arg(long)]
    open: Option<String>,

    /// Toggle a sheet in the running shell (`launcher`, `atlas`, `quick-settings`, ...).
    #[arg(long, value_name = "SHEET")]
    toggle: Option<String>,

    /// Open a sheet in the running shell (`launcher`, `atlas`, `quick-settings`, ...).
    #[arg(long, value_name = "SHEET")]
    show: Option<String>,

    /// Close every sheet in the running shell.
    #[arg(long)]
    close: bool,

    /// Animate a blurred drawer-sized surface for N seconds and print frame pacing.
    #[arg(long, value_name = "SECS")]
    frame_bench: Option<f32>,
}

/// Map a control-socket target onto the in-process sheet router.
pub(crate) fn active_sheet_for(target: ipc::SheetTarget) -> overlays::ActiveSheet {
    use ipc::SheetTarget;
    use overlays::ActiveSheet;
    match target {
        SheetTarget::Atlas => ActiveSheet::Atlas,
        SheetTarget::Launcher => ActiveSheet::Launcher(state::LauncherMode::Apps),
        SheetTarget::Windows => ActiveSheet::Launcher(state::LauncherMode::Windows),
        SheetTarget::QuickSettings => ActiveSheet::QuickSettings,
        SheetTarget::Dashboard => ActiveSheet::Dashboard(overlays::DashboardTab::Dashboard),
        SheetTarget::Media => ActiveSheet::Dashboard(overlays::DashboardTab::Media),
        SheetTarget::Notifications => ActiveSheet::Notifications,
        SheetTarget::Sound => ActiveSheet::Sound,
        SheetTarget::Connections => ActiveSheet::Connections,
        SheetTarget::Power => ActiveSheet::Power,
        SheetTarget::Tools => ActiveSheet::Tools,
        SheetTarget::Tray => ActiveSheet::Tray,
        SheetTarget::Settings => ActiveSheet::Settings,
        SheetTarget::Wallpaper => ActiveSheet::Wallpaper,
    }
}

/// First-login setup opens only when no config file existed at startup and
/// the user did not ask for a specific sheet on the command line.
fn first_run_setup_needed(config_missing: bool, explicit_sheet: bool) -> bool {
    config_missing && !explicit_sheet
}

fn parse_sheet_arg(flag: &str, value: &str) -> anyhow::Result<ipc::SheetTarget> {
    ipc::SheetTarget::parse(value).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown sheet `{value}` for --{flag} (try launcher, atlas, dashboard, quick-settings, \
             notifications, sound, connections, power, tools, tray, settings, wallpaper or windows)"
        )
    })
}

/// One-shot quick-terminal toggle for when no shell instance is running:
/// reads the compositor snapshot, then spawns or moves the terminal.
async fn run_quick_terminal_toggle() -> Result<()> {
    let mut comp = CompState::default();
    let client = CompClient::from_env().ok();
    if let Some(client) = &client {
        if let Ok(value) = client.send(&CompRequest::Workspaces).await {
            if let Some(list) = value.get("Workspaces") {
                if let Ok(workspaces) = serde_json::from_value(list.clone()) {
                    comp.workspaces = workspaces;
                }
            }
        }
        if let Ok(value) = client.send(&CompRequest::Windows).await {
            if let Some(list) = value.get("Windows") {
                if let Ok(windows) = serde_json::from_value(list.clone()) {
                    comp.windows = windows;
                }
            }
        }
    }
    match quick_terminal::decide(&comp) {
        quick_terminal::QuickTermDecision::Spawn => {
            let Some(argv) = quick_terminal::quick_terminal_argv_from_env() else {
                tracing::warn!("no terminal emulator found for the quick terminal");
                return Ok(());
            };
            let Some((program, args)) = argv.split_first() else {
                return Ok(());
            };
            if let Err(error) = hyprlume_services::process::spawn_reaped(
                std::process::Command::new(program).args(args),
            ) {
                tracing::warn!(%error, %program, "could not spawn quick terminal");
            }
        }
        quick_terminal::QuickTermDecision::Act(actions) => {
            if let Some(client) = &client {
                for action in actions {
                    if let Err(error) = client.action(action).await {
                        tracing::warn!(%error, "compositor action failed");
                    }
                }
            }
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "hyprlume_shell=info".into()),
        )
        .init();

    let cli = Cli::parse();

    // Resolve the control-socket request before any expensive startup work so
    // `hyprlume-shell --toggle ...` returns in well under 10 ms.
    let requested = if let Some(sheet) = cli.toggle.as_deref() {
        if sheet.eq_ignore_ascii_case("quick-terminal") || sheet.eq_ignore_ascii_case("quick-term")
        {
            Some(ipc::IpcCommand::ToggleQuickTerminal)
        } else {
            Some(ipc::IpcCommand::Toggle(parse_sheet_arg("toggle", sheet)?))
        }
    } else if let Some(sheet) = cli.show.as_deref() {
        Some(ipc::IpcCommand::Open(parse_sheet_arg("show", sheet)?))
    } else if cli.close {
        Some(ipc::IpcCommand::Close)
    } else {
        None
    };

    #[cfg(feature = "gpui-backend")]
    if let Some(seconds) = cli.frame_bench {
        let appearance = Config::load(None)
            .unwrap_or_default()
            .preferences
            .appearance;
        let theme = CalderaTheme::new(appearance.accent, appearance.scale, false, false);
        #[cfg(target_os = "linux")]
        gpu_select::skip_unused_nvidia_driver();
        return frame_bench::run(theme, seconds);
    }

    let live_mode = !cli.demo && !cli.preview && !cli.check;
    let mut startup_command = requested;
    let mut ipc_listener = None;
    if live_mode {
        if let Some(path) = ipc::socket_path() {
            if let Some(command) = requested {
                match ipc::send(&path, command) {
                    Ok(()) => return Ok(()),
                    Err(error) if command == ipc::IpcCommand::ToggleQuickTerminal => {
                        // No running shell: toggle against the compositor
                        // directly instead of starting a bar just for this.
                        tracing::debug!(%error, "no running hyprlume-shell; toggling quick terminal directly");
                        return run_quick_terminal_toggle().await;
                    }
                    Err(error) => {
                        tracing::debug!(%error, "no running hyprlume-shell; starting one");
                        // `--close` has nothing to act on and must not spawn a bar.
                        if command == ipc::IpcCommand::Close {
                            return Ok(());
                        }
                        startup_command = Some(command);
                    }
                }
            } else if ipc::probe(&path) {
                tracing::info!(socket = %path.display(), "hyprlume-shell is already running; exiting");
                return Ok(());
            }
            match ipc::bind(&path) {
                Ok(listener) => ipc_listener = Some(listener),
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                    tracing::info!("hyprlume-shell is already running; exiting");
                    return Ok(());
                }
                Err(error) => tracing::warn!(%error, "could not bind control socket"),
            }
        } else if requested == Some(ipc::IpcCommand::ToggleQuickTerminal) {
            return run_quick_terminal_toggle().await;
        } else {
            tracing::warn!("XDG_RUNTIME_DIR is unset; single-instance control socket disabled");
        }
    }

    // First login: no config file yet (live sessions only; demo/preview
    // never write one, so they must not trigger the setup sheet either).
    let first_run = !cli.demo && !cli.preview && !hyprlume_services::config::config_path().exists();

    let config = match Config::load(None) {
        Ok(config) => config,
        Err(error) => {
            tracing::warn!("could not load config ({error}); using defaults");
            Config::default()
        }
    };
    let appearance = &config.preferences.appearance;
    // Tonal scheme seed: the configured wallpaper, else the session default.
    let wallpaper = Some(config.preferences.desktop.wallpaper.clone())
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| backends::DEFAULT_WALLPAPER.to_owned());
    // The shell owns the wallpaper process, so the configured image and the
    // color scheme seeded from it always agree.
    if live_mode && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Err(error) = backends::apply_wallpaper(&wallpaper) {
            tracing::warn!("{error}");
        }
    }
    if let Some(seed) = hyprlume_ui::palette::seed_from_image(std::path::Path::new(&wallpaper)) {
        tracing::info!(
            hue = seed.hue,
            chroma = seed.chroma,
            wallpaper = %wallpaper,
            "wallpaper seed"
        );
        hyprlume_ui::palette::set_wallpaper_seed(seed);
    }
    let theme = CalderaTheme::with_mode(
        appearance.accent,
        appearance.scale,
        cli.high_contrast || appearance.high_contrast,
        cli.reduced_effects || appearance.reduced_effects,
        appearance.app_color != hyprlume_services::config::AppColor::Light,
    );
    // Keep exported app themes in step with the seeded palette (no-op
    // unless the user opted in). Runs before the UI exists, off-thread.
    if !cli.demo {
        if let Err(error) = theme_export::export_all(&theme) {
            tracing::warn!("app theme export: {error}");
        }
    }

    let (comp, apps) = if cli.demo {
        (CompState::sample(), sample_apps())
    } else {
        let comp = match CompClient::from_env() {
            Ok(client) => {
                tracing::info!("resolved compositor socket {}", client.socket().display());
                CompState::default()
            }
            Err(err) => {
                tracing::warn!("{err}; falling back to empty compositor snapshot");
                CompState::default()
            }
        };
        (comp, scan_xdg_applications())
    };

    let mut shell_state = ShellState::new(cli.demo, theme, comp, apps);
    shell_state.bar = config.preferences.bar.clone();
    shell_state.session_restore = config.preferences.desktop.session_restore;
    shell_state.weather_config = config.preferences.weather.clone();
    shell_state.calendar_sources = config.preferences.calendar.sources.clone();
    shell_state.launcher.quick_keys = config.preferences.quick_keys.clone();
    shell_state.notification_prefs = config.preferences.notifications.clone();
    shell_state.tz_offset_secs = live::local_utc_offset_secs();
    shell_state.cc_tiles = config.preferences.control_center.tiles.clone();
    shell_state.night_light = config.preferences.night_light.clone();
    if !cli.demo {
        shell_state.quick_settings.night_light_available = backends::night_light_tool().is_some();
    }
    shell_state.wallpaper_rotation_minutes = config.preferences.desktop.wallpaper_rotation_minutes;
    shell_state.export_app_theme = config.preferences.desktop.export_app_theme;
    shell_state.input = config.preferences.input.clone();
    shell_state.clipboard_enabled = config.preferences.services.clipboard_history;
    shell_state.clipboard_retention = config.preferences.services.clipboard_retention;
    if !cli.demo && shell_state.prune_clipboard(crate::launch_history::now_secs()) {
        if let Err(error) = clipboard_store::save(&shell_state.overlays.tools.clipboard) {
            tracing::warn!("clipboard history prune save: {error}");
        }
        shell_state.launcher.clipboard = shell_state.overlays.tools.clipboard.clone();
    }
    if let Some(command) = startup_command {
        match command {
            ipc::IpcCommand::Toggle(target) | ipc::IpcCommand::Open(target) => {
                shell_state.open_sheet(active_sheet_for(target))
            }
            ipc::IpcCommand::Close => shell_state.close_all_sheets(),
            // Live mode returns earlier via the one-shot path; demo/preview
            // startups have no terminal to toggle.
            ipc::IpcCommand::ToggleQuickTerminal => {}
        }
    }
    if let Some(sheet) = cli.open.as_deref() {
        use overlays::ActiveSheet;
        match sheet {
            "atlas" => shell_state.open_sheet(ActiveSheet::Atlas),
            "quick-settings" | "qs" => shell_state.open_sheet(ActiveSheet::QuickSettings),
            "dashboard" | "dash" => {
                shell_state.open_sheet(ActiveSheet::Dashboard(overlays::DashboardTab::Dashboard))
            }
            "launcher" | "apps" => {
                shell_state.open_sheet(ActiveSheet::Launcher(state::LauncherMode::Apps))
            }
            "windows" => {
                shell_state.open_sheet(ActiveSheet::Launcher(state::LauncherMode::Windows))
            }
            "sound" | "audio" => shell_state.open_sheet(ActiveSheet::Sound),
            "connections" | "wifi" => shell_state.open_sheet(ActiveSheet::Connections),
            "notifications" | "alerts" => shell_state.open_sheet(ActiveSheet::Notifications),
            "power" => shell_state.open_sheet(ActiveSheet::Power),
            "tools" | "storage" => shell_state.open_sheet(ActiveSheet::Tools),
            "tray" => shell_state.open_sheet(ActiveSheet::Tray),
            "settings" => shell_state.open_sheet(ActiveSheet::Settings),
            "wallpaper" | "wallpapers" => shell_state.open_sheet(ActiveSheet::Wallpaper),
            _ => {}
        }
    }
    if first_run_setup_needed(first_run, startup_command.is_some() || cli.open.is_some()) {
        shell_state.open_sheet(overlays::ActiveSheet::Setup);
    }

    if cli.check {
        println!(
            "hyprlume-shell {} | mode={} | workspace={} | apps={} | namespaces=[{}, {}, {}]",
            env!("CARGO_PKG_VERSION"),
            if cli.demo { "demo" } else { "live" },
            shell_state.active_workspace_label(),
            shell_state.launcher.apps.len(),
            LayerNamespaces::BAR,
            LayerNamespaces::SHEET,
            LayerNamespaces::OSD,
        );
        return Ok(());
    }

    #[cfg(feature = "gpui-backend")]
    {
        #[cfg(target_os = "linux")]
        gpu_select::skip_unused_nvidia_driver();
        return gpui_app::run(shell_state, cli.preview, ipc_listener, wallpaper);
    }

    #[cfg(not(feature = "gpui-backend"))]
    {
        let _ = (cli.preview, ipc_listener);
        tracing::info!(
            "hyprlume-shell built without `gpui-backend` (workspace={}, apps={}). Rebuild with `--features gpui-backend` on Linux/Wayland or macOS with Xcode Metal.",
            shell_state.active_workspace_label(),
            shell_state.launcher.apps.len()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_flags_parse_and_reject_unknown_sheets() {
        let cli = Cli::try_parse_from(["hyprlume-shell", "--toggle", "launcher"]).unwrap();
        assert_eq!(cli.toggle.as_deref(), Some("launcher"));
        assert!(cli.show.is_none());
        assert!(!cli.close);

        let cli = Cli::try_parse_from(["hyprlume-shell", "--show", "atlas"]).unwrap();
        assert_eq!(cli.show.as_deref(), Some("atlas"));

        let cli = Cli::try_parse_from(["hyprlume-shell", "--close"]).unwrap();
        assert!(cli.close);

        // `--toggle quick-terminal` is a dedicated command, not a sheet.
        let cli = Cli::try_parse_from(["hyprlume-shell", "--toggle", "quick-terminal"]).unwrap();
        assert_eq!(cli.toggle.as_deref(), Some("quick-terminal"));
        assert_eq!(
            ipc::IpcCommand::parse(&format!("toggle {}", cli.toggle.unwrap())),
            Some(ipc::IpcCommand::ToggleQuickTerminal)
        );

        assert_eq!(
            parse_sheet_arg("toggle", "qs").unwrap(),
            ipc::SheetTarget::QuickSettings
        );
        assert_eq!(
            parse_sheet_arg("toggle", "dashboard").unwrap(),
            ipc::SheetTarget::Dashboard
        );
        assert!(parse_sheet_arg("toggle", "not-a-sheet").is_err());
    }

    #[test]
    fn first_run_setup_opens_only_without_config_or_explicit_sheet() {
        assert!(first_run_setup_needed(true, false));
        assert!(
            !first_run_setup_needed(true, true),
            "--open wins over setup"
        );
        assert!(
            !first_run_setup_needed(false, false),
            "existing config: never"
        );
        assert!(!first_run_setup_needed(false, true));
    }

    #[test]
    fn every_sheet_target_maps_onto_the_in_process_router() {
        for name in [
            "quick-settings",
            "dashboard",
            "atlas",
            "launcher",
            "windows",
            "notifications",
            "sound",
            "connections",
            "power",
            "tools",
            "tray",
            "settings",
            "wallpaper",
        ] {
            let target = ipc::SheetTarget::parse(name).unwrap();
            let sheet = active_sheet_for(target);
            let roundtrip = match sheet {
                overlays::ActiveSheet::Launcher(_) => "launcher",
                overlays::ActiveSheet::Atlas => "atlas",
                overlays::ActiveSheet::QuickSettings => "quick-settings",
                overlays::ActiveSheet::Dashboard(_) => "dashboard",
                overlays::ActiveSheet::Notifications => "notifications",
                overlays::ActiveSheet::Sound => "sound",
                overlays::ActiveSheet::Connections => "connections",
                overlays::ActiveSheet::Power => "power",
                overlays::ActiveSheet::Tools => "tools",
                overlays::ActiveSheet::Tray => "tray",
                overlays::ActiveSheet::Settings => "settings",
                overlays::ActiveSheet::Wallpaper => "wallpaper",
                overlays::ActiveSheet::Setup => "setup",
                overlays::ActiveSheet::WindowMenu => "window-menu",
            };
            let expected = if name == "windows" { "launcher" } else { name };
            assert_eq!(roundtrip, expected, "sheet {name}");
        }
    }
}
