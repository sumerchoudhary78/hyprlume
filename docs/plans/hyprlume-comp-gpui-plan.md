# Hyprlume Next-Gen Architecture Plan: `hyprlume-comp` + `hyprlume-shell`

> **Status**: Planning / Approved Direction  
> **Date**: 2026-12-06  
> **Target Stack**: Pure Rust + Wayland (`hyprlume-comp`, custom `niri` fork) + GPUI (`hyprlume-shell`)  
> **Repositories**:
> - Shell & Desktop Services: `git@github.com:sumerchoudhary78/hyprlume.git`
> - Custom Compositor (`niri` fork): `git@github.com:sumerchoudhary78/hyprlume-comp.git`

This document is the authoritative handoff and engineering reference for migrating Hyprlume from a Hyprland + Quickshell/Qt + local voice companion into a **pure-Rust, zero-Qt, zero-voice desktop environment** with macOS-grade **Liquid Glass** compositing and **GPUI** interfaces. Any human developer or AI coding agent should be able to execute phases directly from this file.

---

## 1. Core Architectural Decisions

1. **Pure Desktop Environment (Remove Voice & HyprPilot)**:
   - Remove all voice, speech, wake-word, TTS, and LLM planner functionality (`src/voice/`, `src/planner/`, `sherpa-onnx`, `hyprlume-models`).
   - Remove `hyprpilot-core` and Hyprland-specific dispatch/config integration (`src/desktop/hyprland.rs`).
   - Remove the entire Qt/Quickshell QML tree (`shell/`, `scripts/check-qml.py`, Qt `.qsb` shader pipeline).

2. **One AUR Package, Two Processes (Crash & Renderer Isolation)**:
   - Ship **`hyprlume-comp`** and **`hyprlume-shell`** together in a single `hyprlume` Arch/AUR package (`yay -S hyprlume`), pinned to matching release tags.
   - Keep them as **two separate OS processes** (never fused into one binary):
     - **`hyprlume-comp` (GPL-3.0-or-later)**: Owns DRM/KMS, `libinput`, window/workspace management, display configuration, spring animations, the **Liquid Glass backdrop render pass**, and a native JSON event/command IPC socket.
     - **`hyprlume-shell` (MIT OR Apache-2.0)**: Single Rust + GPUI binary embedding all desktop services and rendering all `wlr-layer-shell` surfaces.
   - **Why separate processes**:
     - **Crash isolation**: A UI panic in `hyprlume-shell` never kills open windows; `systemd --user` (`Restart=on-failure`) restarts the shell in < 200 ms.
     - **GPU API isolation**: `hyprlume-comp` (`niri`/Smithay) uses OpenGL ES (`GlesRenderer`); `hyprlume-shell` (GPUI) uses Vulkan (`Blade`). Communicating over Wayland (`wlr-layer-shell`) + Unix socket avoids cross-API context sharing.
     - **License clarity**: `hyprlume-comp` retains `niri`'s `GPL-3.0-or-later`; `hyprlume-shell` and shared crates remain `MIT OR Apache-2.0`. `PKGBUILD` declares `license=('GPL-3.0-or-later' 'MIT' 'Apache-2.0')`.

3. **Compositor-Owned Liquid Glass (macOS-Style Live Backdrop)**:
   - On Wayland, external clients cannot read other windows' pixels. Therefore, **`hyprlume-comp` owns the optical glass effect**:
     - `hyprlume-shell` renders transparent rounded surfaces on `wlr-layer-shell` with deterministic namespaces:
       - `hyprlume-bar` (per-output top bar)
       - `hyprlume-sheet` (Quick Settings, Workspace Atlas, Command/Launcher, Connections, Power, Audio, Notifications, Settings, Tools, Storage, Tray)
       - `hyprlume-osd` (volume/brightness/media feedback pill)
       - `hyprlume-popup` (notification popups)
       - `hyprlume-auth` (Polkit authentication modal)
     - `hyprlume-comp` intercepts these namespaces via a `glass` layer-rule and runs a **dual-pass Kawase blur + SDF rounded-rect refractive edge bevel + specular top-rim highlight** over the live scene framebuffer behind each surface (including moving windows and video).
     - Optional luminance sampling adapts surface tint contrast dynamically based on the content behind the panel.
     - `reduced_effects` disables backdrop refraction/blur and spring motion in both `hyprlume-comp` and `hyprlume-shell`.

---

## 2. Codebase Inventory: Keep, Cut, Replace

### Cut Completely (from `hyprlume`)
- `src/voice/` (wake word, ASR, Piper TTS, audio capture worker)
- `src/planner/` (local LLM HTTP client, action planner)
- `scripts/hyprlume-models`
- `Cargo.toml` deps: `sherpa-onnx`, `hyprpilot-core`, `reqwest` (if unused outside LLM)
- `src/desktop/hyprland.rs`
- `shell/` (all 109 QML files, fixtures, Qt shaders)
- `scripts/check-qml.py`, `scripts/build-shaders.py`

### Keep & Reuse Directly (Port into `crates/services/`)
All 14 working Rust desktop service modules currently in `src/services/` and `src/desktop/`:
- `src/services/connectivity/` — NetworkManager + BlueZ over D-Bus (`nmrs`, `bluer`, `zbus`)
- `src/services/notifications/` — freedesktop D-Bus notification server + bounded history + DND
- `src/services/power/` — UPower battery/UPS, kernel backlights, `power-profiles-daemon`, `logind` session confirmation
- `src/services/polkit/` — `polkit-agent-rs` + GLib native authorization agent
- `src/services/storage/` — UDisks2 removable drive mount/unlock/eject
- `src/services/credentials/` — Secret Service / login keyring status
- `src/services/clipboard/` — opt-in volatile `wl-clipboard` text history
- `src/services/capture/` — `grim`/`slurp`/`wf-recorder` screenshots and silent recording
- `src/services/idle/` — idle/sleep policy and presentation/recording inhibition
- `src/services/locking/` — `ext-session-lock` / PAM lock supervision
- `src/services/portals/` — XDG desktop portal diagnostics and appearance hints
- `src/services/settings/` — persisted TOML preferences and live reload
- `src/services/desktop_preferences.rs` — GIO app defaults, wallpaper, GTK/Qt/locale/accessibility
- `src/desktop/applications.rs` — XDG `.desktop` indexing and ranked search

### Add New in Rust
- `crates/comp-client/`: Async typed client for `hyprlume-comp`'s Unix IPC socket (subscribing to workspace/column/window events, monitor layout, keyboard layout, and dispatching focus/switch/move/display/input commands).
- `crates/services/src/audio/`: Native Rust PipeWire + MPRIS (`zbus`) controller (replaces Quickshell's `NativeAudio.qml`).
- `crates/services/src/tray/`: Native Rust `StatusNotifierWatcher` + `DBusMenu` client over `zbus` (replaces Quickshell's tray adapter).

---

## 3. Target Repository & Workspace Layout

### `hyprlume` Repository (`git@github.com:sumerchoudhary78/hyprlume.git`)
```text
hyprlume/
├── Cargo.toml                      # Workspace root
├── crates/
│   ├── comp-client/                # Typed async IPC client for hyprlume-comp
│   ├── services/                   # Reused Rust services + new audio (PipeWire/MPRIS) + tray (SNI/DBusMenu)
│   ├── ui/                         # Caldera GPUI design system (tokens, typography, GlassCard, Button, Slider, Tile, Toggle)
│   └── shell/                      # `hyprlume-shell` binary: GPUI app, layer-shell surfaces, views
├── assets/
│   ├── backgrounds/                # Caldera wallpaper + lock background
│   └── fonts/                      # Instrument Serif, Inter, JetBrains Mono
├── packaging/
│   ├── aur/
│   │   ├── PKGBUILD                # Pulls hyprlume + hyprlume-comp pinned tags; builds both binaries
│   │   └── .SRCINFO
│   ├── session/
│   │   ├── hyprlume-session        # UWSM / systemd session launcher starting `hyprlume-comp`
│   │   └── hyprlume.desktop        # Wayland session entry
│   └── systemd/
│       ├── hyprlume-session.target
│       ├── hyprlume-shell.service  # `Restart=on-failure`, depends on graphical-session.target
│       ├── hyprlume-polkit.service
│       └── hyprlume-portal-settings.service
└── docs/
    └── plans/hyprlume-comp-gpui-plan.md
```

### `hyprlume-comp` Repository (`git@github.com:sumerchoudhary78/hyprlume-comp.git`)
Fork of `niri`, kept in its own repo so upstream Smithay/DRM/KMS driver fixes can be cleanly rebased or cherry-picked.

Key customizations in `hyprlume-comp`:
1. **Branding & cleanup**: Binary named `hyprlume-comp`, socket env `HYPRLUME_COMP_SOCKET`, default config path `~/.config/hyprlume/compositor.kdl` (with sensible Caldera defaults baked in). Remove unneeded built-in UI chrome that `hyprlume-shell` owns.
2. **Liquid Glass layer-shell pass**:
   - Extend layer-rule configuration with a `glass` block (`radius`, `blur-passes`, `blur-radius`, `refraction`, `specular`, `tint`, `reduced-effects`).
   - Implement an offscreen dual-Kawase blur + SDF rounded-rect refractive bevel + top-edge specular sheen GLES shader in Smithay's render pass applied behind matching `wlr-layer-shell` surfaces.
3. **Spring physics**:
   - Unify interruptible spring presets (stiffness, damping ratio) for workspace transitions, column scrolling, window open/close, and layer-shell sheet entrances.
4. **IPC event stream**:
   - Ensure the event stream publishes workspace list, column/window rectangles, active window, active output, keyboard layout, and overview state with low latency for `crates/comp-client`.

---

## 4. Caldera Editorial Glass Design System (`crates/ui/`)

Preserve the exact Caldera visual identity established in Hyprlume 0.8.0:

| Token | Normal | High Contrast | Usage |
| --- | --- | --- | --- |
| `bg_deep` / `glass_deep` | `#0b1617` | `#060b0d` | Deepest backdrop & recessed wells |
| `glass` | `#101f20` (translucent over compositor blur) | `#070d0f` | Primary sheet surface |
| `glass_top` | `#1b2e2e` | `#0b1214` | Upper frosted glass gradient stop |
| `card` / `card_hover` | `#172a2b` / `#213838` | `#101c1f` / `#18282c` | Nested control cards & rows |
| `field` | `#0c1718` | `#060c0e` | Text inputs & slider tracks |
| `ink` / `atlas_paper` | `#f5edda` | `#ffffff` | Primary text & editorial headings |
| `ink_dim` / `ink_faint` | `#b8c7c2` / `#839691` | `#edf5f4` / `#d8e9e6` | Secondary text & metadata |
| `copper` (`atlas_copper`) | `#f3a56e` | `#ffd19e` | Signature editorial accent, active workspace, focus ring |
| `cyan` (configurable) | `#82dcd8` (`violet`: `#bba6ff`, `mint`: `#94eab9`) | same | Secondary accent & portal accent color |
| `mint` / `amber` / `rose` | `#72e5b2` / `#f2bf7c` / `#f28b96` | same | Connected / warning / destructive states |

- **Typography**: `Instrument Serif` (editorial sheet & atlas headings), `Inter` (UI controls/body), `JetBrains Mono` (metrics, clocks, key hints, percentages).
- **Accessibility & Performance**: Maintain `high_contrast` and `reduced_effects` flags across both `hyprlume-comp` and `hyprlume-shell`, full keyboard navigation (`Tab`, arrows, `Enter`, `Esc`), and zero idle repaint loops.

---

## 5. Phased Execution Checklist

### Phase 1 — Workspace Reset & Core GPUI Boot (Week 1)
- [ ] Create branch `next/gpui-shell` in `hyprlume`.
- [ ] Remove `src/voice/`, `src/planner/`, `shell/`, `sherpa-onnx`, and `hyprpilot-core`.
- [ ] Convert `hyprlume` into a Cargo workspace with `crates/{comp-client,services,ui,shell}`.
- [ ] Move existing `src/services/*` and `src/desktop/applications.rs` into `crates/services/` with all existing unit tests passing (`cargo test --workspace`).
- [ ] Implement `crates/comp-client/` against `hyprlume-comp`'s JSON IPC socket.
- [ ] Build `crates/ui/` Caldera tokens and core GPUI primitives (`GlassCard`, `Button`, `Slider`, `IconTile`, `QuickTile`, `TextInput`, `Toggle`, `Chip`).
- [ ] Boot `hyprlume-shell` with 3 initial `wlr-layer-shell` surfaces:
  - Per-output **Top Bar** (workspace pill, Apps, clock/notifications, active recording indicator, Quick Settings trigger)
  - **App Launcher & Window Switcher** (keyboard-first, instant filter)
  - **System Feedback OSD** (volume/brightness/media pill)

### Phase 2 — `hyprlume-comp` Liquid Glass & Core Overlays (Weeks 2–3)
- [ ] Clean and rebrand `sumerchoudhary78/hyprlume-comp` (`hyprlume-comp` binary, config defaults, stripped unused chrome).
- [ ] Implement the **Liquid Glass render pass** in `hyprlume-comp` (dual-Kawase blur + SDF rounded-rect refraction + specular top rim for `hyprlume-*` layer-shell namespaces).
- [ ] Test nested (Winit) first, then bare-metal on Arch Linux at 60Hz/120Hz.
- [ ] Build GPUI **Quick Settings** (recessed volume + brightness strips, Wi-Fi/Sound/DND/Tools/Tray tiles, Settings/Lock/Power footer).
- [ ] Build GPUI **Workspace Atlas** adapted to `hyprlume-comp`'s scrollable workspace/column layout (click window tile to focus, keyboard arrow navigation, compact & high-contrast modes).

### Phase 3 — Full Desktop Service Parity (Weeks 4–5)
- [ ] Add `crates/services/src/audio/` (PipeWire + MPRIS) and build GPUI **Sound & Media** overlay.
- [ ] Add `crates/services/src/tray/` (`StatusNotifierWatcher` + `DBusMenu`) and build GPUI **Tray** overlay.
- [ ] Build GPUI overlays for all remaining existing Rust services:
  - **Notifications** (non-focusing popups + notification centre)
  - **Connections** (Wi-Fi + Bluetooth + modal pairing prompt)
  - **Power & Session** (battery, backlights, profiles, timed confirmation modal)
  - **Tools & Storage** (Clipboard history, Screenshot/Recording controls, UDisks2 removable drives)
  - **Polkit** (Wayland authorization dialog)
  - **Settings** (Appearance/Glass/Reduced Effects, Shortcuts, Idle, Portals, Input, Credentials, Desktop, Displays)

### Phase 4 — Unified Packaging & Release (Week 6)
- [ ] Update `packaging/session/` and `packaging/systemd/` to start `hyprlume-comp` and supervise `hyprlume-shell.service`.
- [ ] Update `packaging/aur/PKGBUILD` to pull both `hyprlume` and `hyprlume-comp` (pinned to matching release tags), build both binaries, and drop `quickshell`, `qt6-declarative`, `qt6-wayland`, `qt6-shadertools`, and `sherpa-onnx` from dependencies.
- [ ] Run bare-metal Arch qualification (multi-monitor, fractional scaling, suspend/lock, screen sharing, idle CPU/RAM measurements) and cut the first pure-Rust + GPUI release.

---

## 6. Verification Gates for Any Contributor / AI Agent

Before merging any phase into the integration branch:
1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace`
4. Nested compositor smoke test (`hyprlume-comp` Winit backend + `hyprlume-shell`) verifying bar, launcher, quick settings, glass blur pass, and reduced-effects toggle.
5. Idle check: confirm `hyprlume-shell` triggers zero repaints when no overlay is animating and measures idle RSS/CPU cleanly.
