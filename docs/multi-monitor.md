# Multi-monitor bars (#51) — blocked on GPUI output targeting

Status: **skipped in the workspaces/windows pass**, deliberately. The brief
allowed this when GPUI cannot target outputs, and gpui-ce 0.3 cannot:

`gpui::layer_shell::LayerShellOptions` exposes only `namespace`, `layer`,
`anchor`, `exclusive_zone`, `exclusive_edge`, `margin`, and
`keyboard_interactivity` — there is no output/display field, and the
underlying `zwlr_layer_surface_v1` output is therefore always the
compositor's choice (effectively the primary output). Nothing in
`hyprlume-shell` can place a second bar on a second output through this
API, and forking gpui-ce is out of scope for this pass.

What already works on multi-monitor setups today:

- The single top bar renders on the compositor's chosen output.
- Workspace slots already span all outputs' workspaces by index; clicking
  a slot focuses that workspace on its own output via compositor IPC.
- `CompState.outputs` (name/make/model/size/scale) is carried in shell
  state for consumers that need monitor identity, e.g. the Displays
  settings service.

Unblocking this needs one of:

1. An `output` field on gpui-ce's `LayerShellOptions` (upstream or patched
   fork), after which `BarView` windows can be opened per
   `CompState.outputs` entry and reconciled on output add/remove events.
2. Compositor-side output assignment for the `hyprlume-bar` layer-shell
   namespace, which is a hyprlume-comp change and out of scope here.

Until then, keep the single-bar behaviour; do not fake per-output bars by
opening untargeted duplicate windows (they would stack on one output).
