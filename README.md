<p align="center"><img src="assets/hyprlume.svg" width="96" alt="Hyprlume logo"></p>

<h1 align="center">Hyprlume</h1>

<p align="center">A pure-Rust Wayland desktop environment with scrollable tiling and a morphing screen frame.</p>

<p align="center">
  <a href="https://sumerchoudhary78.github.io/hyprlume/">Website</a> ·
  <a href="https://aur.archlinux.org/packages/hyprlume">AUR Package</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="docs/plans/v2-caelestia-liquid-glass.md">v2 Design Plan</a>
</p>

<p align="center"><img src="docs/screenshots/dashboard.jpg" alt="Hyprlume desktop: the dashboard drawer grows out of the top bar over two tiled windows"></p>

Hyprlume is a pure-Rust Wayland desktop environment pairing a custom scrollable-tiling `niri` fork (`hyprlume-comp`) with a GPUI Vulkan shell (`hyprlume-shell`). The shell draws a thin frame around the screen; every panel grows out of that frame and is colored from your wallpaper. Zero Qt, zero QML, zero X11, zero voice or LLM runtime.

## Screenshots

| | |
| --- | --- |
| ![Desktop with two tiled windows inside the screen frame](docs/screenshots/desktop.jpg) | ![Overview of every workspace with live windows](docs/screenshots/overview.jpg) |
| **Desktop** — the bar and frame wrap the tiled windows | **Overview** (`Mod`+`W`) — live, zoomed-out workspaces |
| ![Launcher listing its > commands](docs/screenshots/launcher.jpg) | ![A notification toast growing out of the top-right corner](docs/screenshots/toast.jpg) |
| **Launcher** — apps, windows, inline math and `>` commands | **Notifications** — toasts grow out of the frame corner |

## Install (Arch Linux)

```sh
yay -S hyprlume
```

Start it from your display manager by choosing **Hyprlume**, or run `hyprlume-session` from a TTY.

## What's Inside

- **Screen frame** — a flush top bar (launcher, workspaces, focused window, clock, status, notifications) joined to thin left, right and bottom edges with rounded inner corners. Windows tile inside it.
- **Drawers that grow out of the frame** — the dashboard, launcher, quick settings, notifications and power panels extrude from the bar or the top-right corner with curved shoulders, spring-animated at the display's full refresh rate (144 Hz tested).
- **Wallpaper colors** — the whole palette is generated in OKLCH from the wallpaper's dominant color, with readable contrast for any hue. Pick fixed Blue, Cyan, Violet or Mint in Settings instead.
- **Launcher** — fuzzy app and window search with app icons, inline arithmetic (`(12+3)*7` → Enter copies the result), and `>` commands: `>calc`, `>wall` (wallpaper picker that recolors the shell), `>settings`, `>lock`, `>suspend`, `>reboot`, `>shutdown`.
- **Notifications** — the shell is the session's `org.freedesktop.Notifications` server: toasts, an unread badge, Do not disturb and a history list.
- **Media** — now playing, output switching and a live spectrum of what the speakers play (`parec` + FFT, captured only while the tab is open).
- **Native overview and switcher** — `Mod`+`W` opens niri's live overview; `Mod`+`Tab` / `Alt`+`Tab` cycle recent windows.
- **Single-instance `--toggle` IPC** (`$XDG_RUNTIME_DIR/hyprlume-shell.sock`) — hotkeys toggle panels in the running shell instead of spawning duplicates.
- **Real Linux backends off the UI thread** — `wpctl`, `playerctl`, `nmcli`, `bluetoothctl`, `powerprofilesctl`, `brightnessctl`, `wl-clipboard`, `grim`/`slurp`, `udisks2`, `swaybg`, with settings persisted to `~/.config/hyprlume/config.toml`.

## Default Keybindings

`Mod` is **Super**. These mirror [`hyprlume-comp.kdl`](hyprlume-comp/resources/hyprlume-comp.kdl).

| Keys | Action |
| --- | --- |
| `Mod`+`Return` | Terminal (`$TERMINAL`, else ghostty → foot → kitty → alacritty → xterm) |
| `Mod`+`Space`, `Mod`+`D` | Launcher |
| `Mod`+`W`, `Mod`+`O` | Overview |
| `Mod`+`Tab`, `Alt`+`Tab` (`+Shift` reverses) | Recent windows |
| `Mod`+`S`, `Mod`+`A` | Dashboard drawer |
| `Mod`+`Shift`+`M` | Media |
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
  └─ Overview, recent-windows switcher, struts for the shell frame
        ↕  Unix socket (typed IPC + event stream)
hyprlume-shell (GPUI / wgpu Vulkan, MIT OR Apache-2.0)
  ├─ Top bar (hyprlume-bar) + frame edges (hyprlume-frame, click-through)
  ├─ Drawers grown from the frame (hyprlume-drawer-top / hyprlume-sheet)
  ├─ Notification toasts (hyprlume-popup)
  └─ Rust services: D-Bus, PipeWire, XDG, PAM, UDisks2, NetworkManager, BlueZ
```

| Crate / Component | Role |
| --- | --- |
| `crates/comp-client` (`hyprlume-comp-client`) | Typed async Unix-socket IPC client for workspaces, window geometry, outputs, actions, and live `EventStream` updates |
| `crates/services` (`hyprlume-services`) | Pure-Rust desktop services: connectivity, notifications, power/brightness, Polkit, UDisks2, credentials, clipboard, capture, idle, PAM locking, portals, displays, preferences, and XDG app indexing |
| `crates/ui` (`hyprlume-ui`) | Wallpaper-tonal theme (OKLCH palette; reduced-motion and high-contrast variants), frame and drawer geometry, Lucide icons, layer-shell namespaces, and GPUI primitives |
| `crates/shell` (`hyprlume-shell`) | GPUI Wayland shell binary: bar, frame, drawers, launcher, toasts, OSD, and real async backends |
| `hyprlume-comp` | Custom `niri` fork (GPL-3.0-or-later): scrollable-tiling compositor and the starter KDL config |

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

`hyprlume-shell` and the workspace crates are **MIT OR Apache-2.0**; `hyprlume-comp` is **GPL-3.0-or-later**. Icons are [Lucide](https://lucide.dev) (ISC). The frame-and-drawer look is inspired by [Caelestia](https://github.com/caelestia-dots/shell); no code is shared. See [NOTICE](NOTICE) for details.
