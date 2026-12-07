# Hyprlume v2 — Caelestia Morphing Frame × Pure macOS Liquid Glass

> **Vision**: Combine **[caelestia-dots/shell](https://github.com/caelestia-dots/shell)**'s cohesive vertical rail + concave morphing drawer ergonomics with **pure macOS Tahoe Liquid Glass** optics (crystal translucency, hairline luminous specular rims, subtle prismatic bevel dispersion, zero opaque dark slabs), built natively in Rust + GPUI + `hyprlume-comp`.

> **Environment Note**: The Arch test host (`Nebulon` / `192.168.31.69`) is currently **offline**. Implement and verify everything cleanly locally (`cargo fmt --all --check`, `cargo test --workspace`, `python3 -m unittest tests/packaging/test_packaging.py tests/site/test_static.py`) without blocking on SSH.

---

## Pillar 1 — Pure Optical Liquid Glass Design System (`crates/ui/`)
**Targets**: `crates/ui/src/theme.rs`, `crates/ui/src/gpui_components.rs`, `crates/ui/src/lib.rs`

- **Optical Liquid Glass Tokens**:
  - Shift glass surfaces from heavy opaque dark fills to crystal-clear frosted translucency so the wallpaper and live windows glow through:
    - Primary optical glass fill: ultra-translucent dark crystal (`rgba(14, 24, 30, 0.42)` normal; opaque dark `#070d0f` in `high_contrast` and `#0e1a1c` in `reduced_effects`).
    - Hairline luminous specular border: `1px` bright frosted rim (`rgba(255, 255, 255, 0.28)` normal, `rgba(255, 255, 255, 0.48)` active specular catch).
    - Inner recessed glass wells: `rgba(8, 16, 20, 0.34)` with subtle `rgba(255, 255, 255, 0.14)` hairline border.
    - Signature accents: warm molten amber-copper (`#f3a56e`) for active focus/volume/workspace pill, glacial cyan (`#82dcd8`) for brightness/secondary telemetry, phosphor mint (`#72e5b2`) for connected states.
- **New GPUI Primitives (`crates/ui/src/gpui_components.rs`)**:
  - `liquid_glass_rail(theme)` — sleek vertical pure-glass rail container (`56px` wide) with hairline right specular edge.
  - `liquid_glass_drawer(theme)` — top/bottom extruding optical glass drawer with smooth `24px` bottom/top radius, hairline luminous rim, and subtle top specular sheen.
  - `segmented_glass_tabs(theme, labels, active_idx)` — frosted pill tab bar (`Dashboard` · `Media` · `Performance` · `System`).
  - `spherical_glass_toggle(theme, glyph, label, active, accent_color)` — jewel-like circular optical glass toggles (`Wi-Fi`, `Bluetooth`, `Focus`, `Power`) with glowing active halo.
  - `workspace_rail_pill(theme, index, active, focused, window_count)` — vertical glowing capsule pill (`1–5`) for the left rail.
  - `luminous_slider(theme, value, is_cyan)` — glowing translucent capsule slider with bright specular thumb.
- **Namespaces (`crates/ui/src/lib.rs`)**:
  - Add `LayerNamespaces::RAIL` (`"hyprlume-rail"`), `LayerNamespaces::DRAWER_TOP` (`"hyprlume-drawer-top"`), `LayerNamespaces::DRAWER_BOTTOM` (`"hyprlume-drawer-bottom"`), keeping `BAR`, `SHEET`, `OSD`, `POPUP`, `AUTH` intact for compatibility.

---

## Pillar 2 — Left Vertical Liquid Glass Rail (`crates/shell/src/gpui_app.rs`)
- Replace the legacy top horizontal bar with a **Left Vertical Liquid Glass Rail** (`LayerNamespaces::RAIL`, anchored `LEFT | TOP | BOTTOM`, `width: 56px`, `exclusive_zone: 56px`):
  - **Top**: Geometric Hyprlume diamond prism mark (`◇`) — clicking toggles the Top-Center Morphing Dashboard Drawer.
  - **Upper-middle**: Vertical glowing capsule workspace pills (`1`..`N`, minimum 5 pills or actual compositor workspaces; active pill illuminated in warm amber-white). Clicking a pill focuses that workspace (`CompAction::FocusWorkspace`); a subtle atlas button below toggles the Workspace Atlas filmstrip.
  - **Lower-middle**: Compact live OSD indicator dot / vertical tabular clock (`HH\nMM`).
  - **Bottom**: Stacked monochrome status/control icons (`Wi-Fi`, `Bluetooth`, `Audio`, `Battery`, `Notifications` badge) — clicking opens the Dashboard Drawer directly on the relevant tab!

---

## Pillar 3 — Top-Center Morphing Liquid Glass Dashboard Drawer
**Targets**: `crates/shell/src/overlays.rs`, `crates/shell/src/gpui_overlays.rs`, `crates/shell/src/gpui_app.rs`

- Add `DashboardTab` enum (`Dashboard`, `Media`, `Performance`, `System`) and `ActiveSheet::Dashboard(DashboardTab)` (with CLI/IPC `--toggle dashboard` alias alongside existing `--toggle quick-settings`, `launcher`, `atlas`, `sound`, `connections`, `notifications`, `power`, `tools`, `tray`, `settings`).
- Reuse the single `SheetHostView` window in place (`window.resize(...)` + 160ms quintic ease-out animation, zero Vulkan swapchain teardown!).
- **Tab 1 — `Dashboard` (Hero Caelestia × Liquid Glass View)**:
  - Segmented pill header: `Dashboard` | `Media` | `Performance` | `System` + close `×`.
  - **Top Bento Row**:
    - Left: Frosted **Clock & Environment Glass Tile** (large crisp tabular time, weekday/date, active workspace & compositor status).
    - Right: Pure-Rust **Mini Monthly Calendar** (7-column `S M T W T F S` grid for the current month with today's date highlighted in a glowing frosted circle).
  - **Middle Media Card**: Frosted **Now Playing** card showing active MPRIS player, title, artist, Prev / Play-Pause / Next controls, and sleek progress bar.
  - **Spherical Glass Toggles Row**: 4 circular jewel-like Liquid Glass toggles (`Wi-Fi`, `Bluetooth`, `Focus`, `Power`) wired directly to the existing real async backends (`nmcli`, `bluetoothctl`, DND, Power confirmation).
  - **Luminous Sliders**: Full-width **Volume** (warm copper) and **Brightness** (glacial cyan) capsule sliders with `-`/`+` buttons and live PipeWire/`brightnessctl` writes.
- **Tab 2 — `Media`**: Full PipeWire output sink selector (`wpctl set-default`), Master Volume + Mute, and expanded MPRIS player card.
- **Tab 3 — `Performance`**: Live bare-metal metrics from `/proc/meminfo`, `/proc/loadavg`, `/proc/uptime`, battery %, `hyprlume-comp · Vulkan` stack status, plus `Power saver` / `Balanced` / `Performance` profile switcher (`powerprofilesctl`).
- **Tab 4 — `System`**: Unified access to Wi-Fi networks (`nmcli`), Bluetooth devices (`bluetoothctl`), Notifications, Desktop Tools (Screenshot, Clipboard, Removable Drives), and Appearance Settings (Accent, Liquid Glass / Reduced Effects, High Contrast, UI Scale — persisted to `~/.config/hyprlume/config.toml`).

---

## Pillar 4 — Bottom-Center Morphing Command Launcher & Workspace Filmstrip
**Targets**: `crates/shell/src/gpui_app.rs`

- Anchor `ActiveSheet::Launcher(_)` and `ActiveSheet::Atlas` cleanly as a crystalline Liquid Glass **Command Prism + Workspace Filmstrip**:
  - Command Prism search bar (`Search apps, windows, or commands…` + `⌘K` keycap), instant fuzzy filtering, direct `.desktop` `Exec=` launch, `Apps` / `Windows` toggle, full keyboard nav (`Esc`, `Up`/`Down`, `Tab`, `Enter`, live typing).
  - Workspace Atlas filmstrip showing live proportional window layouts inside miniature glass workspace cards with warm amber active frame.

---

## Pillar 5 — Pure-Rust Calendar & `/proc` System Telemetry (`crates/shell/src/live.rs`, `telemetry.rs`)
- Implement a zero-dependency pure-Rust calendar month grid builder (`build_month_calendar(year, month, today)`) using Howard Hinnant's civil-from-days / weekday algorithm, returning month name, leading blanks, and day cells.
- Implement pure-Rust Linux telemetry parsers in `crates/shell/src/live.rs`:
  - `parse_proc_meminfo(raw)` -> `(used_mib, total_mib, percent)`
  - `parse_proc_uptime(raw)` -> formatted uptime string (e.g. `2h 14m`)
  - `parse_proc_loadavg(raw)` -> 1-minute load string
- Include them in `LiveTelemetrySnapshot` (background Tokio worker, zero UI-thread blocking).
- Add comprehensive unit tests for calendar edge cases (leap year Feb 29, non-leap Feb 28, weekday alignment, Jan/Dec) and `/proc` parsers (valid, malformed, zero-total).

---

## Pillar 6 — Compositor Liquid Glass Config & Local Verification
- Update `hyprlume-comp/resources/hyprlume-comp.kdl`:
  - Match `^hyprlume-(rail|drawer-top|drawer-bottom|bar|sheet|osd|popup|auth)$` with crystal-clear Liquid Glass blur (`passes 5`, `offset 3.5`, `noise 0.008`, `saturation 1.25`).
  - Bind `Mod+S` / `Mod+A` -> `hyprlume-shell --toggle dashboard`, keeping `Mod+Space`/`Mod+D` -> `launcher`, `Mod+Tab`/`Mod+W` -> `atlas`, `Mod+N` -> `notifications`.
- Verify locally (do NOT SSH to offline Arch host):
  1. `PATH="/opt/homebrew/bin:$PATH" cargo fmt --all --check`
  2. `PATH="/opt/homebrew/bin:$PATH" cargo test --workspace` (if offline cache allows, otherwise `cargo test --offline --workspace` or syntax/test check)
  3. `python3 -m unittest tests/packaging/test_packaging.py tests/site/test_static.py`
- Summarize all implemented components, new tests, and verification results clearly.
