# Shared by the tools/xvfb scripts. Sourced, not run.
# Everything GUI runs inside the container $C on display :99, never on the
# host session (AGENTS.md: launching and killing a GUI there crashed it).
set -eu
cd "$(dirname "$0")/../.."
C=${BURROW_XVFB_CONTAINER:-burrow-xvfb}
IMAGE=${BURROW_XVFB_IMAGE:-localhost/burrow-spike-run}
PROFILE=debug
CARGO_FLAG=""
# BURROW_PROFILE=release runs the release build (timings, PERF-03).
if [ "${BURROW_PROFILE:-}" = release ]; then PROFILE=release; CARGO_FLAG="--release"; fi
mkdir -p shots

up() {
  if ! podman container exists "$C"; then
    podman run -d --name "$C" -v "$PWD":/src -v "$HOME/.cargo/registry":/root/.cargo/registry \
      -e CARGO_TARGET_DIR=/src/target-container \
      -e TZ="$(timedatectl show -p Timezone --value 2>/dev/null || echo UTC)" \
      "$IMAGE" sleep infinity >/dev/null
    podman exec "$C" sh -c 'mkdir -p /root/.config/gtk-4.0 && printf "[Settings]\ngtk-decoration-layout=:close\n" > /root/.config/gtk-4.0/settings.ini'
  fi
  # The container keeps the checkout it was created from: in another
  # worktree it would build and run that checkout's code, not this one's.
  src=$(podman inspect -f '{{range .Mounts}}{{if eq .Destination "/src"}}{{.Source}}{{end}}{{end}}' "$C")
  if [ "$src" != "$PWD" ]; then
    echo "burrow: container $C runs $src, not $PWD; set BURROW_XVFB_CONTAINER to a name of its own" >&2
    exit 1
  fi
  if [ "$(podman inspect -f '{{.State.Running}}' "$C")" != true ]; then
    podman start "$C" >/dev/null
  fi
  podman exec "$C" sh -c 'pgrep -x Xvfb >/dev/null || (Xvfb :99 -screen 0 1100x1100x24 >/dev/null 2>&1 &)'
  # Wait up to ~5 s for the display to accept connections.
  podman exec "$C" sh -c 'for i in $(seq 1 25); do DISPLAY=:99 xdotool getdisplaygeometry >/dev/null 2>&1 && exit 0; sleep 0.2; done; echo "burrow: Xvfb :99 did not come up" >&2; exit 1' || exit 1
}

build() {
  # A failed build must fail the script, not run a stale binary.
  if ! podman exec "$C" sh -c "cd /src && cargo build -q -p burrow $CARGO_FLAG > /tmp/build.log 2>&1 || { tail -n 40 /tmp/build.log >&2; exit 1; }"; then
    echo "burrow: build failed" >&2
    exit 1
  fi
}

# The environment every Burrow run in the container gets.
RUN_ENV="DISPLAY=:99 GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo"
