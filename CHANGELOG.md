# Changelog

## 2.7.0 — 2026-12-09

- Top bar: each workspace shows its apps' icons (click one to focus that
  window), and the active-workspace highlight stretches between slots.
- New bar indicators: microphone, camera and screen-sharing privacy dots,
  keyboard layout and Caps Lock, pending updates (repo + AUR; click to
  upgrade in a terminal), and optional CPU/memory/network sparklines.
- Customisable bar: switch modules on and off in Settings → Top bar, or set
  their order in `[preferences.bar]` (`left`, `center`, `right`).
- Window menu from the app name: fullscreen, float/tile, maximize or center
  the column, move to a workspace, close.
- Control Center: power profile control and an output-device switcher.
- Launcher: `:` emoji picker, desktop actions (e.g. "New private window")
  and a `?` keybinding cheat sheet.
- Launcher: `!` runs a command (detached or in a terminal), `/` searches
  files (plocate/fd plus recent files), unit and temperature conversion,
  web search when nothing matches, settings pages by name, Quick Keys
  aliases (`[preferences.quick_keys]`), `>pick` colour picker, `>name` to
  rename workspaces, `>clip` clipboard search.
- Control Center: per-app volume mixer, night light (wlsunset/gammastep)
  on a schedule, dark/light mode synced to GTK and portal apps, keep
  awake, Bluetooth device batteries, VPN toggle, battery charge limit
  where the kernel allows it, and reorderable tiles.
- Notifications: grouped per app, body markup and images, scheduled Focus
  with an allow-list, optional sounds, OSDs for Caps Lock, mic mute and
  keyboard backlight.
- Dashboard: Weather tab (Open-Meteo), quick notes, calendar events from
  ICS files or URLs. Tools: text from a screen region (OCR), recording
  with microphone and GIF export, annotate screenshots with satty/swappy.
- Workspaces: drop-down quick terminal (`--toggle quick-terminal`), named
  workspaces, opt-in session restore, unread and progress badges on bar
  app icons.
- Look and setup: wallpaper picker with rotation, opt-in palette export
  to GTK, foot and kitty, first-login setup, larger-text option, settings
  backup and restore, clipboard history with images and retention.
- Fixed slider percentages being unreadable where the fill edge crosses them.

## 2.6.0 — 2026-12-09

- macOS-style touchpad (hyprlume-comp v2.6.0): workspaces sit side by side;
  three-finger swipe left/right switches workspace, up/down opens the
  overview, four-finger pinch in opens the launcher. Two-finger right click,
  tap-drag and adaptive acceleration are on by default.
- Control Center replaces Quick Settings: Wi-Fi/Bluetooth module, Focus and
  Capture tiles, draggable brightness and volume pills, now playing, battery
  and session footer.
- Launcher ranks apps by how often and how recently you open them, and
  matches word starts and initials (`code`, `vsc`).
- The bar shows the focused app's name; clicking it opens the window switcher.
- Sharper, higher-contrast look: neutral graphite surfaces, larger type and
  icons, a taller bar, accent-filled sliders, a tidier Dashboard.
- Fixed zombie processes left by volume, brightness and media controls and by
  apps launched from the shell.
- Shell restarts show the bar in ~110 ms instead of ~500 ms.

## 2.5.0 — 2026-12-08

- New look: the Liquid Glass/Graphite style is replaced by an opaque screen
  frame (flush top bar, click-through edges) with drawers that grow out of the
  frame and spring-animate.
- Shell palette is generated in OKLCH from the wallpaper's dominant color;
  fixed accents remain available in Settings.
- Fixed UI lag: every shell window now renders at full refresh rate instead of
  GPUI's ~30 fps cap for unfocused windows.
- Fixed the shell spinning a CPU core at 100% while idle.
- On hybrid laptops with the display on the integrated GPU, the NVIDIA Vulkan
  driver is skipped (~180 MB less memory, faster start, dGPU stays asleep).
- Launcher: app icons, inline calculator and `>` commands (calc, wall,
  settings, lock, suspend, reboot, shutdown). The shell now owns swaybg.
- Notifications run in the shell: corner toasts, real list, unread badge, DND.
- Media tab spectrum visualizer; redesigned sound panel with a drag volume pill.
- Atlas removed in favour of the compositor's native overview.
- hyprlume-comp v2.5.0 ships the matching screen-frame layout config.

## 2.0.1 — 2026-12-07

- UI polish release: rebuilt the Liquid Glass primitives with top-lit gradients,
  specular hairlines and layered ambient/glow shadows, plus hover/press motion on
  every interactive surface.
- Added a shared motion language (110/180/260 ms) and an edge-aware 260 ms
  quintic sheet entrance with blur, fade and slide.
- Tightened sheet layouts (Quick Settings and the dashboard tabs) so content fills
  the glass instead of floating in empty space, and bumped the type scale.
- Animated the rail workspace capsule and the Command Prism launcher selection.
- Inter and JetBrains Mono are now hard Arch dependencies so the intended
  typography is always present.

## 1.0.1 — 2026-12-06

- Phase 3 desktop service parity & complete Caldera Prism × Liquid Glass overlays:
  - Added PipeWire (`wpctl`) volume/mute & MPRIS transport controls in `crates/services/src/audio.rs`
    and `StatusNotifierWatcher` D-Bus discovery in `crates/services/src/tray.rs`.
  - Built and wired all 7 interactive GPUI overlays (`Sound & Media`, `Connections`,
    `Notifications`, `Power & Session` with two-step confirmation, `Desktop Tools & Storage`,
    `App Tray`, and `Settings`) through a unified `ActiveSheet` router and `--open <sheet>` CLI.
  - Embedded `InstrumentSerif-Regular.ttf` in GPUI's font loader for crisp editorial sheet headings.

## 1.0.0 — 2026-12-06

- Complete pure-Rust architecture rewrite: removed Qt/QML/Quickshell, Hyprland,
  HyprPilot, and voice/sherpa-onnx dependencies.
- Introduced `hyprlume-shell` built on GPUI (`gpui-ce 0.3` + `gpui_ce_platform 0.3`,
  `wgpu` Vulkan, native `wlr-layer-shell`) with the **Caldera Prism × Liquid Glass**
  design system: floating 3-island top bar with morphing Center Live Activity OSD,
  Bento Quick Settings deck with tactile hardware sliders, Cinematic Workspace Atlas,
  and Spotlight Command Lens.
- Paired with custom `hyprlume-comp` compositor fork (based on `niri`), stripping
  built-in Cairo/Pango UI dialogs and adding SDF bevel Snell refraction, subtle
  Cauchy RGB chromatic dispersion, and Schlick Fresnel specular highlights.
- Unified Arch AUR package shipping both isolated binaries (`hyprlume-comp` and
  `hyprlume-shell`), starter config (`hyprlume-comp.kdl`), and Wayland session entry.

## 0.8.0 — 2026-12-06

- Unify the Quickshell desktop shell around the **Caldera editorial glass**
  design system across 51 QML files: layered warm-petrol frosted surfaces with a
  top-edge specular sheen, warm paper ink, sage-mist secondary ink, copper
  highlights, and Instrument Serif editorial panel headings.
- Upgrade `GlassSurface`, `GlassButton`, `GlassSlider`, `IconTile`, `ActionRow`,
  `GlassCheckBox`, `Chip`, `PanelHeader`, `SystemFeedback`, and `Gauge` with
  Caldera tokens, copper focus rings, gradient slider tracks, and Caldera-tuned
  liquid-glass shader reflections while preserving high-contrast and
  reduced-effects modes.
- Elevate primary surfaces (`topbar`, Workspace Atlas, Quick Settings recessed
  volume card and icon-badge tiles, `SystemPanel` precision metric cards,
  Command palette, and App Launcher) and migrate all overlay modules
  (`connectivity`, `power`, `audio`, `notifications`, `settings`, `tray`,
  `tools`, `storage`, and `polkit`) away from legacy hardcoded colors.
- Update the project website (`site/`) and `README.md` to match the Caldera
  editorial glass palette and design standard.

## 0.7.0 — 2026-11-21

- Empty workspaces show an atlas of open windows over the new Caldera wallpaper.
  Click a window's shape to focus it. The maps follow window moves, resizes and closures.
- Open the atlas over an app with the workspace name in the bar or `Super+W`
  in the starter session. Navigate with the arrow keys or choose a window by title.
- Quick Settings groups audio, connection and session controls. The bar keeps
  active microphone and recording stop controls within reach.
- Include the Instrument Serif heading font and its license in the Arch package.

## 0.6.0 — 2026-11-20

- Redesign Home around inline command previews, workspace switching and
  expandable system details. Introduce the Tidal Eclipse wallpaper.
- Reflow the status bar at narrow widths and reserve the rendered height.
  Keep the recording stop control visible while recording.
- Give command review its own view and keep the explicit Run plan action.
- Use antialiased vector icons and charts, publish a lossless 4K preview and
  verify native rendering at integer and fractional scale.
- Add short panel transitions, respect reduced effects and high contrast,
  and load wallpaper and hidden system details with bounded rendering work.
- Drop Qt Quick 3D from the desktop runtime requirements.

## 0.5.1 — 2026-11-19

- Register Polkit from the managed UWSM service against the verified local Wayland login.
- Check Swaylock's protocol version and readiness option before launching, and
  stop retrying permanent lock startup failures.
- Keep the Wi-Fi and Bluetooth button visible on scaled displays.
- Provide starter application, window and workspace shortcuts for the selectable session.
- Dismiss the Capture sheet without a compositor fade before taking a screenshot.

## 0.5.0 — 2026-11-18

- Add a collapsed application tray with native StatusNotifier icons, themed
  DBusMenu submenus/check/radio states, activation and keyboard navigation.
- Exercise real tray/menu protocols on private fixture applications and retain
  root menu ownership while browsing submenus.
- Add a glass Power & session panel with a liquid battery vessel, native UPower
  state, verified kernel brightness, power profiles and session controls.
- Bind logout/power actions to a verified graphical login, use separate expiring
  confirmations, respect inhibitors, and keep hidden-panel polling stopped.
- Test power adapters on private D-Bus services and temporary backlights, plus
  native full/compact/unavailable/inhibited UI and confirmation interactions.
- Add the glass Sound & media panel using native Quickshell PipeWire/MPRIS
  adapters, default-device selection, input/output/stream volume and mute,
  player selection and capability-aware playback controls.
- Validate audio adapters against a private software-only PipeWire server and
  fake MPRIS player, plus real pointer/keyboard and unavailable-state previews.
- Add a Rust freedesktop notification server, glass popups and notification
  centre with actions, history, unread state and Do Not Disturb.
- Respect existing notification-server ownership, direct signals to the owning
  client, reject stale actions after replacement and bound in-memory history.
- Add private-bus integration tests, lifecycle regressions and native QML input
  and rendering checks; keep development previews isolated from the live session.

## 0.4.1 — 2026-11-17

- Make the command shortcut bring a pending preview forward in one press when
  it arrives behind Connections. Preserve its confirmation token while closing
  the wireless overlay, with a real-socket regression test.

## 0.4.0 — 2026-11-17

- Add a liquid-glass Connections overlay with responsive Wi-Fi/Bluetooth panes,
  password entry, adapter selection, explicit pairing prompts and target-bound
  forget confirmations. Share the existing theme and reduced-effects profile.
- Add Rust NetworkManager/BlueZ adapters with event-driven snapshots, bounded
  requests, one operation at a time, timed discovery and cancellable pairing.
  Keep credentials and service requests separate from AI plans and transcripts.
- Add opt-in connectivity subscriptions and read-only CLI status without
  changing the existing agent subscription topic.
- Exercise synthetic wireless actions, credential redaction, stale targets,
  prompt expiry/replay, cancellation and protocol isolation; render compact,
  absent-adapter and pairing states with the actual QML components.

- Separate application workflows, socket transport, command parsing, local
  model requests, concrete desktop adapters and native speech modules.
- Replace nested command/voice handlers with named workflow functions while
  preserving the public Rust API and newline-delimited JSON protocol.
- Extract command entry and plan review into presentation components and share
  derived busy/review state across the dashboard and command panel.
- Add regressions for voice/command isolation, PCM conversion, invalid/oversized
  frames and opt-in subscriptions. Exercise core tests without the voice feature.

## 0.3.0 — 2026-11-16

- Add optical liquid glass with a curved refractive bevel, soft local blur,
  subtle colour dispersion, Fresnel rim and pointer-responsive reflection.
- Replace system arcs with liquid CPU/RAM/GPU vessels. Water area follows real
  readings, two waves ease between values, and unavailable metrics stay dry.
- Share one bounded motion clock, pause it when hidden or reduced, and cache
  glass separately from the foreground. Polish button wells and focus rims.
- Bake portable shaders offline, verify source/binary hashes, and add native
  pixel-area and hidden/reduced/resume/settle tests to CI.

## 0.2.0 — 2026-11-16

- Rebuild the desktop around the supplied observatory reference: cached room
  art, layered glass with directional edge lighting, a floating assistant,
  central live console and perspective action deck.
- Add real Qt Quick 3D globe/city geometry, attributed Natural Earth coastlines,
  a compact layout and a reduced-effects profile.
- Keep wallpaper visible behind apps; stop metrics sampling when the dashboard
  is hidden, align the clock to minute boundaries, and bound NVIDIA queries.
- Consolidate command UI and replace tests of a separate old palette with
  native pointer/keyboard tests of the actual dashboard and command component.
- Add Lua-mode Rust dispatch support with mode detection, bound address
  validation and classic/Lua regression tests.

- Add a Hyprland-native desktop shell: a bar on every monitor, a bottom-layer
  dashboard that maps only on an empty workspace, and the existing command panel
  as an overlay. The dashboard covers quick actions, live workspace flow, a
  daemon-fed command stage, the agent panel, system and container cards, a
  workspace rail, and an action ring.
- Ship the whole `shell/` module tree from the AUR package instead of a fixed
  file list.
- Switch workspaces with the dispatcher form Hyprland actually runs: classic
  `.conf` strings or Lua expressions on Hyprland 0.55+, including named and
  special workspaces.
- Add `scripts/check-qml.py` and run it in CI before the Qt test suite.

## 0.1.2 — 2026-11-16

- Fix the graphical-session autostart ordering cycle in the user units.
- Launch apps through separate systemd user units, preserving their lifetime
  across assistant restarts and checking that process execution succeeded.
- Remove unused runtime TLS from the loopback-only model client.

## 0.1.1 — 2026-11-16

- Fix clean Arch package builds by disabling makepkg's GCC LTO for native Cargo
  dependencies. The Rust release profile retains thin LTO.
- Fetch only the build platform's dependencies and explicitly use the stable
  Rust toolchain and package-local target directory.

## 0.1.0 — 2026-11-16

- Initial source preview: Quickshell glass palette/status pill, Rust daemon and
  CLI, typed HyprPilot actions, local English wake/ASR/Piper pipeline, optional
  local model planner, reviewed plans, documentation, and automated tests.
