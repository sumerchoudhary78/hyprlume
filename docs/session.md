# Hyprlume session

The package provides a **Hyprlume** entry in your Wayland login menu. Select it
before signing in. From a local TTY, use `exec hyprlume-session`.

## How the session starts

`hyprlume-session` exports the desktop identity (`XDG_CURRENT_DESKTOP`,
`XDG_SESSION_TYPE` and `XDG_SESSION_DESKTOP` set to `Hyprlume`) and execs
`hyprlume-comp --session`. The compositor configuration is chosen in this order:

1. `$XDG_CONFIG_HOME/hyprlume/hyprlume-comp.kdl` (normally
   `~/.config/hyprlume/hyprlume-comp.kdl`) when it exists,
2. `/usr/share/hyprlume/hyprlume-comp.kdl` when it exists,
3. otherwise the compositor's built-in defaults.

No `--config` argument is passed when neither file exists. `--session` makes the
compositor import the Wayland environment into systemd and D-Bus activation,
register the session, and start its portal, display configuration,
accessibility and power-key services.

`hyprlume-session.target` is bound to `graphical-session.target` and starts
`hyprlume-shell.service`, which supervises the GPUI shell
(`Restart=on-failure`). The shell provides the native desktop services
(notifications, tray, audio, connectivity, power/Polkit, storage and capture).

Run `hyprlume-session --dry-run` to print the exact compositor command line.

## Configuration and portals

Compositor settings and keybindings live in the KDL configuration described in
the `hyprlume-comp` documentation. File dialogs and screen sharing use the
[packaged portal profile](portals.md) when the relevant backends are installed.
Secret Service activation uses the session's configured provider; see
[credential storage](credentials.md) for password-based keyring unlock.
