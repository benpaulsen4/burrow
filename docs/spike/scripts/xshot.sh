#!/bin/sh
# Throwaway: run the spike under Xvfb in a container and screenshot it.
# Usage: scripts/xshot.sh NAME [spike args...]
#   e.g. scripts/xshot.sh cursor-bold --cursor 14:19 samples/home-server.md
# Never touches the host desktop session.
set -eu
cd "$(dirname "$0")/.."
NAME=$1; shift
C=burrow-spike-x
if ! podman container exists $C; then
  podman run -d --name $C -v "$PWD":/src -v "$HOME/.cargo/registry":/root/.cargo/registry \
    -e CARGO_TARGET_DIR=/src/target-container -e TZ="$(timedatectl show -p Timezone --value 2>/dev/null || echo UTC)" \
    burrow-spike-run sleep infinity >/dev/null
  podman exec $C sh -c 'mkdir -p /root/.config/gtk-4.0 && printf "[Settings]\ngtk-decoration-layout=:close\n" > /root/.config/gtk-4.0/settings.ini'
  podman exec -d $C Xvfb :99 -screen 0 1100x1100x24
fi
podman exec $C sh -c 'cd /src && cargo build -q 2>&1 | grep -E "^error" -A8 || true'
podman exec $C sh -c 'pkill -x burrow-spike || true'
podman exec -d $C sh -c "cd /src && DISPLAY=:99 GDK_BACKEND=x11 NO_AT_BRIDGE=1 SPIKE_TRACE=1 dbus-run-session -- ./target-container/debug/burrow-spike $* > /src/shots/$NAME.log 2>&1"
podman exec $C sh -c "export DISPLAY=:99; W=\$(timeout 40 xdotool search --sync --name 'Burrow spike' | head -1); [ -n \"\$W\" ] || { echo 'no window' >&2; exit 1; }; timeout 2 tail -f /dev/null || true; timeout 10 import -window \$W /src/shots/$NAME.png"
echo "shots/$NAME.png"
