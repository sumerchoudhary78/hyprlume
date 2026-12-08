# Drop-down quick terminal (#7)

Press <kbd>Mod</kbd>+<kbd>`</kbd> to toggle one floating terminal that drops
in from the top of the current workspace, and press it again to park it away.

## Setup

Bind the toggle in your compositor config:

```kdl
binds {
    Mod+grave { spawn "hyprlume-shell" "--toggle" "quick-terminal"; }
}
```

Add this window rule so the terminal opens floating, top-centred, at a
dropdown size (adjust offsets to taste):

```kdl
window-rule {
    match app-id="hyprlume-quick-term"
    open-floating true
    default-window-height { proportion 0.45; }
    default-column-width { proportion 0.6; }
    default-floating-position x=0 y=8 relative-to="top"
}
```

## How it works

`hyprlume-shell --toggle quick-terminal` sends one line to the running
shell's control socket (or acts against the compositor directly when no
shell is running). The shell then, from its compositor snapshot:

1. **No quick-terminal window** — spawns `$TERMINAL` (or the first of
   `foot`, `ghostty`, `kitty`, `alacritty` on `PATH`) with the fixed app-id
   `hyprlume-quick-term` (`--app-id=` for foot/kitty, `--class=` for
   ghostty/alacritty).
2. **Terminal on another workspace** — moves it to the focused workspace
   and focuses it (toggling it floating first if the window rule was
   missing).
3. **Terminal here, unfocused** — focuses it.
4. **Terminal here and focused** — parks it on the workspace named
   `__hyprlume_quick_term__` if one exists, else the nearest other
   workspace, else the next-numbered workspace (created on demand).

Hiding is a workspace move, not a close: the shell and its running programs
survive, and the next toggle brings the same window back. There is no
compositor scratchpad, so the parking workspace is an ordinary (named)
workspace you can ignore or visit like any other.

Without the window rule above the terminal still toggles, but it opens
tiled and the shell floats it on first show; size and position are then
whatever the compositor defaults to.
