#!/bin/sh
# Throwaway: launch the spike, click at window coordinates, screenshot.
# Usage: scripts/xclick.sh NAME "X,Y X,Y ..." [spike args...]
set -eu
cd "$(dirname "$0")/.."
NAME=$1; CLICKS=$2; shift 2
C=burrow-spike-x
podman exec $C sh -c 'cd /src && cargo build -q 2>&1 | grep -E "^error" -A8 || true'
podman exec $C sh -c 'pkill -x burrow-spike || true'
podman exec -d $C sh -c "cd /src && DISPLAY=:99 GDK_BACKEND=x11 NO_AT_BRIDGE=1 SPIKE_TRACE=1 dbus-run-session -- ./target-container/debug/burrow-spike $* > /src/shots/$NAME.log 2>&1"
podman exec $C sh -c "export DISPLAY=:99; W=\$(timeout 40 xdotool search --sync --name 'Burrow spike' | head -1); [ -n \"\$W\" ] || exit 1; timeout 2 tail -f /dev/null || true
for xy in $CLICKS; do x=\${xy%,*}; y=\${xy#*,}; xdotool mousemove --window \$W \$x \$y click 1; timeout 0.6 tail -f /dev/null || true; done
timeout 1 tail -f /dev/null || true
if pgrep -x burrow-spike >/dev/null; then timeout 10 import -window \$W /src/shots/$NAME.png; else echo CRASHED >&2; fi"
echo "shots/$NAME.png"
