<p align="center"><img src="assets/hyprlume.svg" width="96" alt="Hyprlume logo"></p>

<h1 align="center">Hyprlume</h1>

<p align="center">A pure-Rust Wayland desktop environment with scrollable tiling and Liquid Glass.</p>

<p align="center">
  <a href="https://sumerchoudhary78.github.io/hyprlume/">Website</a> ·
  <a href="https://aur.archlinux.org/packages/hyprlume">AUR Package</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="docs/plans/v2-caelestia-liquid-glass.md">v2 Design Plan</a>
</p>

Hyprlume is a pure-Rust Wayland desktop environment pairing a custom scrollable-tiling `niri` fork (`hyprlume-comp`) with a GPUI Vulkan shell (`hyprlume-shell`) in Caelestia Morphing Frame × Pure Liquid Glass. Zero Qt, zero QML, zero X11, zero voice or LLM runtime.

## Install (Arch Linux)

```sh
yay -S hyprlume
```

Start it from your display manager by choosing **Hyprlume**, or run `hyprlume-session` from a TTY.

## What's Inside (v2.0.0)

- **Left Vertical Liquid Glass Rail** (`56px`) — prism mark, glowing workspace capsules, Atlas lens, live clock/OSD, and status controls for network, Bluetooth, audio, battery, and notifications.
- **Top-Center Morphing Dashboard Drawer** — one shared surface with four tabs: `Dashboard` | `Media` | `Performance` | `System`.
- **Command Prism Launcher & Workspace Atlas** — fuzzy app/window search with full keyboard navigation, plus a filmstrip of live proportional workspace cards.
- **Single-instance `--toggle` IPC** (`hyprlume-shell.sock`) — ~4 ms round trip on `$XDG_RUNTIME_DIR/hyprlume-shell.sock`; hotkeys toggle sheets in the running shell instead of spawning duplicates.
- **In-place Vulkan surface reuse** — the sheet host resizes its existing window instead of tearing down the swapchain, animated with a 160 ms quintic ease-out glide.
- **Real Linux backends off the UI thread** — `wpctl`, `playerctl`, `nmcli`, `bluetoothctl`, `powerprofilesctl`, `brightnessctl`, `wl-clipboard`, `grim`/`slurp`, `udisks2`, `swaybg`, and appearance persisted to `~/.config/hyprlume/config.toml`.

## Default Keybindings

`Mod` is **Super**. These mirror [`hyprlume-comp.kdl`](hyprlume-comp/resources/hyprlume-comp.kdl).

| Keys | Action |
| --- | --- |
| `Mod`+`Return` | Terminal (`$TERMINAL`, else ghostty → foot → kitty → alacritty → xterm) |
| `Mod`+`Space`, `Mod`+`D` | Command Prism launcher |
| `Mod`+`Tab`, `Mod`+`W` | Workspace Atlas |
| `Mod`+`S`, `Mod`+`A` | Dashboard drawer |
| `Mod`+`N` | Notifications |
| `Mod`+`Shift`+`/` | Hotkey overlay |
| `Mod`+`Q` | Close window |
| `Mod`+`F` | Maximize column |
| `Mod`+`Shift`+`F` | Fullscreen window |
| `Mod`+`V` | Toggle floating |
| `Mod`+`Shift`+`V` | Switch focus between floating and tiling |
| `Mod`+`M` | Maximize window to edges |
| `Mod`+`←`/`H`, `Mod`+`→` | Focus column left / right |
| `Mod`+`↑`/`K`, `Mod`+`↓`/`J` | Focus window up / down |
| `Mod`+`Shift`+`←`/`H`, `Mod`+`Shift`+`→`/`L` | Move column left / right |
| `Mod`+`Shift`+`↑`/`K`, `Mod`+`Shift`+`↓`/`J` | Move window up / down |
| `Mod`+`1`…`9` | Focus workspace |
| `Mod`+`Shift`+`1`…`9` | Move column to workspace |
| `Mod`+`U` / `Mod`+`I` | Previous / next workspace |
| `Mod`+`Ctrl`+`U` / `Mod`+`Ctrl`+`I` | Move column to previous / next workspace |
| `Mod`+`-` / `Mod`+`=` | Column width −10% / +10% |
| `Mod`+`R` / `Mod`+`Shift`+`R` | Cycle preset column width forward / back |
| `Mod`+`[` / `Mod`+`]` | Consume or expel window left / right |
| `Mod`+`,` / `Mod`+`.` | Consume window into column / expel from column |
| `Mod`+`Home` / `Mod`+`End` | Focus first / last column |
| `Mod`+`O` | Overview |
| `Mod`+wheel | Scroll workspaces; `Ctrl` moves the column |
| `Mod`+wheel ←/→ | Focus columns; `Ctrl` moves the column |
| `Print` / `Shift`+`Print` / `Alt`+`Print` | Screenshot region / screen / window |
| `XF86AudioRaiseVolume` / `LowerVolume` / `Mute` / `MicMute` | Volume ±5%, mute output, mute mic |
| `XF86AudioPlay` / `Pause` / `Stop` / `Prev` / `Next` | Media transport (`playerctl`) |
| `XF86MonBrightnessUp` / `Down` | Brightness ±5% (`brightnessctl`) |
| `XF86TouchpadToggle` | Toggle touchpad |
| `Mod`+`L` | Lock session (`swaylock`) |
| `Mod`+`Shift`+`E`, `Ctrl`+`Alt`+`Delete` | Quit the compositor |
| `Mod`+`Shift`+`P` | Power off monitors |
| `Mod`+`Escape` | Toggle keyboard-shortcuts inhibit |

## Architecture

`hyprlume-comp` and `hyprlume-shell` run as **two isolated OS processes** with separate crash domains and renderer isolation (GLES compositor vs. Vulkan shell). They talk over the compositor's Unix socket (`HYPRLUME_COMP_SOCKET`, with `NIRI_SOCKET` fallback) and ship together in the single `hyprlume` Arch package.

```text
hyprlume-comp  (niri fork, GLES, GPL-3.0-or-later)
  ├─ Wayland compositor: input, scrollable-tiling layout, outputs
  └─ Dual-Kawase live-window blur + Liquid Glass post-processing
        ↕  Unix socket (typed IPC + event stream)
hyprlume-shell (GPUI / wgpu Vulkan, MIT OR Apache-2.0)
  ├─ Left Vertical Rail (hyprlume-rail)
  ├─ Morphing Dashboard Drawer (hyprlume-drawer-top / -bottom)
  ├─ Command Prism launcher + Workspace Atlas (hyprlume-sheet)
  ├─ OSD, popups, auth prompts (hyprlume-osd / -popup / -auth)
  └─ Rust services: D-Bus, PipeWire, XDG, PAM, UDisks2, NetworkManager, BlueZ
```

| Crate / Component | Role |
| --- | --- |
| `crates/comp-client` (`hyprlume-comp-client`) | Typed async Unix-socket IPC client for workspaces, window geometry, outputs, actions, and live `EventStream` updates |
| `crates/services` (`hyprlume-services`) | Pure-Rust desktop services: connectivity, notifications, power/brightness, Polkit, UDisks2, credentials, clipboard, capture, idle, PAM locking, portals, displays, preferences, and XDG app indexing |
| `crates/ui` (`hyprlume-ui`) | Liquid Glass theme tokens (normal, reduced effects, high contrast), layer-shell namespace registry, and GPUI primitives |
| `crates/shell` (`hyprlume-shell`) | GPUI Wayland shell binary: rail, dashboard drawer, launcher, atlas, OSD, and real async backends |
| `hyprlume-comp` | Custom `niri` fork (GPL-3.0-or-later): scrollable-tiling compositor with Liquid Glass post-processing and the starter KDL config |

## Build from Source & Checks

Requires Rust 1.95+, Vulkan, Wayland, `libxkbcommon`, `fontconfig`, `freetype2`, `dbus`, `polkit`, and `glib2`.

```sh
# Build the GPUI Wayland shell
cargo build --release -p hyprlume-shell --features gpui-backend

# Run the interactive sample session on your live Wayland desktop
./target/release/hyprlume-shell --demo

# Open as an ordinary preview window instead of wlr-layer-shell
./target/release/hyprlume-shell --demo --preview

# Print resolved config, workspace state, and namespaces
./target/release/hyprlume-shell --demo --check
```

Checks:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 -m unittest tests/packaging/test_packaging.py tests/site/test_static.py
```

On machines without Wayland/Vulkan, omit `--features gpui-backend` for headless checks.

## License

`hyprlume-shell` and the workspace crates are **MIT OR Apache-2.0**; `hyprlume-comp` is **GPL-3.0-or-later**. See [NOTICE](NOTICE) for details.
