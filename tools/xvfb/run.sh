#!/bin/sh
# Run a Burrow developer mode headless and print its output.
# Usage: tools/xvfb/run.sh [--release] --bench|--nav|--fidelity|--dev-open FILE [opts]
# FILE is relative to the repository root.
. "$(dirname "$0")/common.sh"
if [ "${1:-}" = "--release" ]; then PROFILE=release; CARGO_FLAG="--release"; shift; fi
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec "$C" sh -c "cd /src && $RUN_ENV timeout 300 dbus-run-session -- ./target-container/$PROFILE/burrow $* 2>&1"
