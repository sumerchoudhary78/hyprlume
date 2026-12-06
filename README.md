<p align="center"><img src="assets/hyprlume.svg" width="88" alt="Hyprlume"></p>

# Hyprlume

[Project website](https://sumerchoudhary78.github.io/hyprlume/) · [Architecture plan](docs/plans/hyprlume-comp-gpui-plan.md) · [AUR](https://aur.archlinux.org/packages/hyprlume)

Hyprlume is a **pure-Rust Wayland desktop environment** built on **GPUI** (`hyprlume-shell`) and a custom scrollable-tiling **niri** compositor fork (`hyprlume-comp`). Every shell surface—the status bar, Workspace Atlas, Quick Settings, App Launcher & Window Switcher, and System Feedback OSD—is rendered natively on the GPU over `wlr-layer-shell` with **Caldera editorial glass** and compositor-owned live-window Liquid Glass blur.

There is no Qt, no QML, no Quickshell, and no voice/LLM runtime.

## Desktop preview

An empty workspace shows a map of your open windows. Click a workspace card in
the Workspace Atlas to switch directly to it, or use the App Launcher & Window
Switcher to launch applications and focus windows.

![Hyprlume workspace atlas with four workspace maps beside a copper and teal relief landscape](docs/design/atlas-desktop.webp)

| Workspace atlas | Quick Settings |
| --- | --- |
| [![Expanded workspace atlas with scaled window layouts and a keyboard window list](docs/design/atlas-open.webp)](docs/design/atlas-open.webp) | [![Quick Settings showing volume, connections and session controls](docs/design/atlas-controls.webp)](docs/design/atlas-controls.webp) |
| Click the workspace pill in the top bar to open the Workspace Atlas, projecting `hyprlume-comp`'s scrollable columns into normalized miniature workspace cards. | Click the volume pill in the top bar for Quick Settings: volume, display brightness, Liquid Glass / Reduced Effects, Do Not Disturb, Connections, and session controls. |

Every shell surface shares the **Caldera editorial glass** design system:
layered warm-petrol frosted surfaces (`#081213` / `#101f20` / `#1b2e2e`), warm
paper ink (`#f5edda`), copper focus highlights (`#f3a56e`), sea-teal accents
(`#82dcd8`), and `Instrument Serif` + `Inter` + `JetBrains Mono` typography.
High-contrast and reduced-effects modes are first-class across every surface.

## Workspace layout (0.9.0-dev)

Hyprlume is organized as a 4-crate Cargo workspace paired with `hyprlume-comp`:

| Crate / Component | Role |
| --- | --- |
| `crates/comp-client` (`hyprlume-comp-client`) | Typed async Unix-socket IPC client (`HYPRLUME_COMP_SOCKET` / `NIRI_SOCKET` fallback) for workspaces, scrollable window geometry, outputs, actions, and real-time `EventStream` updates |
| `crates/services` (`hyprlume-services`) | Pure-Rust desktop services: NetworkManager/BlueZ connectivity, notifications, power/brightness, Polkit agent, UDisks2 storage, Secret Service credentials, clipboard, capture, idle, PAM locking, portals, displays, desktop preferences, XDG `.desktop` indexer, and audio/tray state |
| `crates/ui` (`hyprlume-ui`) | Caldera editorial glass theme tokens (normal, `reduced_effects`, `high_contrast`), layer-shell namespace registry (`hyprlume-bar`, `hyprlume-sheet`, `hyprlume-osd`, `hyprlume-popup`, `hyprlume-auth`), and GPUI primitives |
| `crates/shell` (`hyprlume-shell`) | Pure-Rust GPUI (`gpui-ce 0.3` + `gpui_ce_platform 0.3`) Wayland `wlr-layer-shell` desktop shell with Top Bar, Workspace Atlas, Quick Settings, App Launcher / Window Switcher, and System Feedback OSD |
| `hyprlume-comp` | Custom `niri` fork (GPL-3.0-or-later) with built-in Cairo/Pango UI dialogs stripped, luminance-adaptive Caldera Liquid Glass `postprocess.frag` dual-Kawase live-window blur behind `hyprlume-*` layer-shell namespaces, and starter config (`resources/hyprlume-comp.kdl`) |

## Architecture

```text
hyprlume-shell (Rust + GPUI / wgpu Vulkan, MIT OR Apache-2.0)
  ├─ Top Bar (hyprlume-bar)
  ├─ Workspace Atlas / Quick Settings / App Launcher (hyprlume-sheet)
  ├─ System Feedback OSD (hyprlume-osd)
  ├─ Embedded Rust services (D-Bus, PipeWire, XDG, PAM, UDisks2)
  └─ Async Unix-socket IPC (HYPRLUME_COMP_SOCKET / NIRI_SOCKET)
        ↕
hyprlume-comp (custom niri fork / GLES, GPL-3.0-or-later)
  ├─ Scrollable-tiling Wayland compositor
  └─ Live-window dual-Kawase blur + Caldera Liquid Glass post-processing
```

`hyprlume-comp` and `hyprlume-shell` run as **two isolated OS processes**
(separate crash domains and GLES vs. Vulkan renderer isolation) and ship together
in the single `hyprlume` Arch package.

## Build from source (Arch Linux / Wayland)

Requires Rust 1.95+ (tested on Arch Linux with Rust 1.100.0, Vulkan, Wayland,
`libxkbcommon`, `fontconfig`, `freetype2`, `dbus`, `polkit`, and `glib2`).

```sh
# Build the GPUI Wayland desktop shell
cargo build --release -p hyprlume-shell --features gpui-backend

# Run the interactive sample session on your live Wayland desktop
./target/release/hyprlume-shell --demo

# Or open as a standard preview window instead of wlr-layer-shell
./target/release/hyprlume-shell --demo --preview

# Print resolved config, workspace state, and namespaces
./target/release/hyprlume-shell --demo --check
```

## Development & checks

```sh
cargo test --workspace
cargo build -p hyprlume-shell --features gpui-backend
cargo test -p hyprlume-shell --features gpui-backend
python3 -m unittest tests/site/test_static.py
```

For headless checks on machines without Wayland/Vulkan or Xcode Metal, omit
`--features gpui-backend`:

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p hyprlume-shell -- --demo --check
```

See [engineering plan](docs/plans/hyprlume-comp-gpui-plan.md),
[contributing](CONTRIBUTING.md), [architecture](docs/architecture.md), and
[security](SECURITY.md). `hyprlume-shell` and its workspace crates are licensed
under **MIT OR Apache-2.0**; `hyprlume-comp` is **GPL-3.0-or-later**. See
[NOTICE](NOTICE).
