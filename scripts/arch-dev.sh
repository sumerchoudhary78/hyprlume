#!/usr/bin/env bash
# Incremental dev loop against a real Arch box, instead of rebuilding the AUR package.
#
#   scripts/arch-dev.sh shell      # sync, build hyprlume-shell (devfast), install, hot-restart it
#   scripts/arch-dev.sh comp       # sync, build hyprlume-comp (devfast), install to ~/.local/bin
#   scripts/arch-dev.sh sync       # rsync sources only
#   scripts/arch-dev.sh restart    # restart the installed dev shell without rebuilding
#   scripts/arch-dev.sh log        # tail the dev shell log
#   scripts/arch-dev.sh shot NAME  # grim screenshot into ./output/NAME.png
#   scripts/arch-dev.sh sheets     # screenshot every sheet into ./output/s-*.png
#
# Env: HYPRLUME_FRAME_STATS=1 logs per-frame sheet render intervals into the shell log.
#      HL_HOST (required, e.g. user@192.168.1.20), HL_DIR (default ~/hyprlume-phase2-test),
#      HL_PROFILE (default devfast; use `release` for packaging-identical builds),
#      HL_SUDO_PASS (optional; enables the system install described at install_shell).
#
# Binaries land in ~/.local/bin on the box (no sudo needed). The compositor is
# pointed at them by ~/.config/hyprlume/hyprlume-comp.kdl, generated from the
# repo's config with absolute paths; `hyprlume-session` prefers that file.
set -euo pipefail

HOST="${HL_HOST:?set HL_HOST=user@host for the Arch test machine}"
DIR="${HL_DIR:-hyprlume-phase2-test}"
PROFILE="${HL_PROFILE:-devfast}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

sync_src() {
    rsync -az --delete \
        --exclude '/target/' --exclude '/hyprlume-comp/target/' \
        --exclude '.git/' --exclude '/output/' --exclude '/dist/' \
        --exclude 'node_modules/' --exclude '__pycache__/' \
        --exclude '/packaging/aur/src/' --exclude '/packaging/aur/pkg/' \
        "$ROOT/" "$HOST:$DIR/"
}

# Install the built shell + compositor config on the box.
# With HL_SUDO_PASS set: shell -> /usr/local/bin (ahead of /usr/bin in PATH, so
# hotkeys and autostart use it) and the repo's KDL -> /usr/share/hyprlume, which
# the running compositor watches and live-reloads. Without it: ~/.local/bin plus
# a user config that takes effect at next login.
install_shell() {
    ssh "$HOST" "DIR=$DIR PROFILE=$PROFILE bash -s" <<REMOTE
set -euo pipefail
cd "\$HOME/\$DIR"
if [ -n "${HL_SUDO_PASS:-}" ]; then
    printf '%s\n' "${HL_SUDO_PASS:-}" | sudo -S -p '' install -m755 "target/\$PROFILE/hyprlume-shell" /usr/local/bin/hyprlume-shell
    printf '%s\n' "${HL_SUDO_PASS:-}" | sudo -S -p '' install -m644 hyprlume-comp/resources/hyprlume-comp.kdl /usr/share/hyprlume/hyprlume-comp.kdl
    rm -f ~/.config/hyprlume/hyprlume-comp.kdl ~/.local/bin/hyprlume-shell
else
    mkdir -p ~/.config/hyprlume ~/.local/bin
    install -m755 "target/\$PROFILE/hyprlume-shell" ~/.local/bin/hyprlume-shell
    sed -e "s#\"hyprlume-shell\"#\"\$HOME/.local/bin/hyprlume-shell\"#g" \
        hyprlume-comp/resources/hyprlume-comp.kdl > ~/.config/hyprlume/hyprlume-comp.kdl
fi
REMOTE
}

restart_shell() {
    ssh "$HOST" "HYPRLUME_FRAME_STATS='${HYPRLUME_FRAME_STATS:-}' RUST_LOG='${RUST_LOG:-}' bash -s" <<'REMOTE'
set -euo pipefail
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
comp_pid="$(pgrep -u "$USER" -x hyprlume-comp | head -1 || true)"
[ -n "$comp_pid" ] || { echo "no hyprlume-comp session running; skipping restart"; exit 0; }
export WAYLAND_DISPLAY="$(ls "$XDG_RUNTIME_DIR" | grep -E '^wayland-[0-9]+$' | head -1)"
export NIRI_SOCKET="$(ls "$XDG_RUNTIME_DIR"/niri.*.sock 2>/dev/null | head -1)"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
pkill -u "$USER" -x hyprlume-shell || true
for _ in $(seq 20); do pgrep -u "$USER" -x hyprlume-shell >/dev/null || break; sleep 0.1; done
rm -f "$XDG_RUNTIME_DIR/hyprlume-shell.sock"
log=~/.local/state/hyprlume/shell-dev.log
HYPRLUME_FRAME_STATS="${HYPRLUME_FRAME_STATS:-}" bin=/usr/local/bin/hyprlume-shell
[ -x ~/.local/bin/hyprlume-shell ] && bin=~/.local/bin/hyprlume-shell
mkdir -p ~/.local/state/hyprlume
RUST_LOG="${RUST_LOG:-hyprlume_shell=info}" setsid -f "$bin" >"$log" 2>&1 </dev/null
sleep 0.6
pgrep -a -u "$USER" -x hyprlume-shell || { echo "shell failed to start:"; tail -40 "$log"; exit 1; }
REMOTE
}

build_shell() {
    ssh "$HOST" "cd $DIR && cargo build --profile $PROFILE -p hyprlume-shell --features gpui-backend 2>&1 | grep -vE '^\s+(Compiling|Checking)' | tail -40"
}

build_comp() {
    ssh "$HOST" "cd $DIR/hyprlume-comp && cargo build --profile $PROFILE 2>&1 | grep -vE '^\s+(Compiling|Checking)' | tail -40 && install -m755 target/$PROFILE/niri ~/.local/bin/hyprlume-comp 2>/dev/null || install -m755 target/$PROFILE/hyprlume-comp ~/.local/bin/hyprlume-comp"
    echo "hyprlume-comp installed to ~/.local/bin. The session runs /usr/bin/hyprlume-comp;"
    echo "to use the dev build: sudo install -m755 ~/.local/bin/hyprlume-comp /usr/bin/ && re-login."
}

case "${1:-shell}" in
    sync) sync_src ;;
    shell) sync_src; build_shell; install_shell; restart_shell ;;
    comp) sync_src; build_comp ;;
    restart) restart_shell ;;
    log) ssh "$HOST" 'tail -n 80 -f ~/.local/state/hyprlume/shell-dev.log' ;;
    shot)
        mkdir -p "$ROOT/output"
        ssh "$HOST" "XDG_RUNTIME_DIR=/run/user/\$(id -u) WAYLAND_DISPLAY=wayland-1 grim /tmp/hl-shot.png"
        scp -q "$HOST:/tmp/hl-shot.png" "$ROOT/output/${2:-shot}.png"
        echo "$ROOT/output/${2:-shot}.png"
        ;;
    sheets)
        # Screenshot every sheet into ./output/s-<sheet>.png
        mkdir -p "$ROOT/output"
        ssh "$HOST" 'bash -s' <<'REMOTE'
export XDG_RUNTIME_DIR="/run/user/$(id -u)" WAYLAND_DISPLAY=wayland-1
mkdir -p /tmp/hl && cd /tmp/hl && rm -f s-*.png
hyprlume-shell --close
for s in dashboard quick-settings launcher atlas notifications sound connections power tools tray settings; do
    hyprlume-shell --show "$s"; sleep 0.6; grim "s-$s.png"; hyprlume-shell --close; sleep 0.3
done
REMOTE
        scp -q "$HOST:/tmp/hl/s-*.png" "$ROOT/output/"
        ls "$ROOT"/output/s-*.png
        ;;
    *) sed -n '2,13p' "$0"; exit 2 ;;
esac
