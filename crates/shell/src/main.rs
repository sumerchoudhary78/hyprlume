//! `hyprlume-shell` — Pure-Rust GPUI desktop shell for `hyprlume-comp`.

mod atlas;
mod live;
mod overlays;
mod quick_settings;
mod regressions;
mod state;

#[cfg(feature = "gpui-backend")]
mod gpui_app;
#[cfg(feature = "gpui-backend")]
mod gpui_overlays;

use anyhow::Result;
use clap::Parser;
use hyprlume_comp_client::{CompClient, CompState};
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
    let config = match Config::load(None) {
        Ok(config) => config,
        Err(error) => {
            tracing::warn!("could not load config ({error}); using defaults");
            Config::default()
        }
    };
    let appearance = &config.preferences.appearance;
    let theme = CalderaTheme::new(
        appearance.accent,
        appearance.scale,
        cli.high_contrast || appearance.high_contrast,
        cli.reduced_effects || appearance.reduced_effects,
    );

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
    if let Some(sheet) = cli.open.as_deref() {
        use overlays::ActiveSheet;
        match sheet {
            "atlas" => shell_state.open_sheet(ActiveSheet::Atlas),
            "quick-settings" | "qs" => shell_state.open_sheet(ActiveSheet::QuickSettings),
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
            _ => {}
        }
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
        return gpui_app::run(shell_state, cli.preview);
    }

    #[cfg(not(feature = "gpui-backend"))]
    {
        let _ = cli.preview;
        tracing::info!(
            "hyprlume-shell built without `gpui-backend` (workspace={}, apps={}). Rebuild with `--features gpui-backend` on Linux/Wayland or macOS with Xcode Metal.",
            shell_state.active_workspace_label(),
            shell_state.launcher.apps.len()
        );
        Ok(())
    }
}
