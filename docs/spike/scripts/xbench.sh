#!/bin/sh
# Throwaway: run the spike's --bench mode headless (Xvfb in the container).
# Usage: scripts/xbench.sh [--release] FILE
set -eu
cd "$(dirname "$0")/.."
C=burrow-spike-x
PROFILE=debug; FLAG=""
if [ "${1:-}" = "--release" ]; then PROFILE=release; FLAG="--release"; shift; fi
podman exec $C sh -c "cd /src && cargo build -q $FLAG 2>&1 | grep -E '^error' -A8 || true"
podman exec $C sh -c 'pkill -x burrow-spike || true'
podman exec $C sh -c "cd /src && DISPLAY=:99 GDK_BACKEND=x11 NO_AT_BRIDGE=1 timeout 300 dbus-run-session -- ./target-container/$PROFILE/burrow-spike --bench $1 2>/dev/null" | grep -E '^(==|full|keystroke|undo|cursor|text|checkbox)'
