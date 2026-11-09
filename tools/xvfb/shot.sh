#!/bin/sh
# Open a note in the container and screenshot the window to shots/NAME.png.
# Usage: tools/xvfb/shot.sh NAME [--release] FILE-AND-OPTIONS...
#   e.g. tools/xvfb/shot.sh bold --dev-open tests/fixtures/r1.md --cursor 14:19
. "$(dirname "$0")/common.sh"
NAME=$1; shift
if [ "${1:-}" = "--release" ]; then PROFILE=release; CARGO_FLAG="--release"; shift; fi
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec -d "$C" sh -c "cd /src && $RUN_ENV dbus-run-session -- ./target-container/$PROFILE/burrow $* > /src/shots/$NAME.log 2>&1"
podman exec "$C" sh -c "export DISPLAY=:99
W=\$(timeout 40 xdotool search --sync --onlyvisible --name '^Burrow$' | head -1); [ -n \"\$W\" ] || { echo 'no window' >&2; exit 1; }
timeout 2 tail -f /dev/null || true
if pgrep -x burrow >/dev/null; then timeout 10 import -window \$W /src/shots/$NAME.png; else echo CRASHED >&2; cat /src/shots/$NAME.log >&2; exit 1; fi"
podman exec "$C" sh -c 'pkill -x burrow || true'
echo "shots/$NAME.png"
