# Shared by the tools/xvfb scripts. Sourced, not run.
# Everything GUI runs inside the container $C on display :99, never on the
# host session (AGENTS.md: launching and killing a GUI there crashed it).
set -eu
cd "$(dirname "$0")/../.."
C=${BURROW_XVFB_CONTAINER:-burrow-xvfb}
IMAGE=${BURROW_XVFB_IMAGE:-localhost/burrow-spike-run}
PROFILE=debug
CARGO_FLAG=""
mkdir -p shots

up() {
  if ! podman container exists "$C"; then
    podman run -d --name "$C" -v "$PWD":/src -v "$HOME/.cargo/registry":/root/.cargo/registry \
      -e CARGO_TARGET_DIR=/src/target-container \
      -e TZ="$(timedatectl show -p Timezone --value 2>/dev/null || echo UTC)" \
      "$IMAGE" sleep infinity >/dev/null
    podman exec "$C" sh -c 'mkdir -p /root/.config/gtk-4.0 && printf "[Settings]\ngtk-decoration-layout=:close\n" > /root/.config/gtk-4.0/settings.ini'
  fi
  if [ "$(podman inspect -f '{{.State.Running}}' "$C")" != true ]; then
    podman start "$C" >/dev/null
  fi
  podman exec "$C" sh -c 'pgrep -x Xvfb >/dev/null || (Xvfb :99 -screen 0 1100x1100x24 >/dev/null 2>&1 &)'
}

build() {
  podman exec "$C" sh -c "cd /src && cargo build -q -p burrow $CARGO_FLAG 2>&1 | grep -E '^error' -A12 || true"
}

# The environment every Burrow run in the container gets.
RUN_ENV="DISPLAY=:99 GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo"
