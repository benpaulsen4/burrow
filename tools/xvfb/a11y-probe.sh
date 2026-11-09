#!/bin/sh
# What does a screen reader get from the editor? (ED-23, spec §18)
# Runs Burrow with its accessibility bridge on, then walks the AT-SPI tree
# over D-Bus and prints the editor's accessible text.
# Usage: tools/xvfb/a11y-probe.sh FILE
. "$(dirname "$0")/common.sh"
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec "$C" sh -c "cd /src && DISPLAY=:99 GDK_BACKEND=x11 GSK_RENDERER=cairo timeout 120 dbus-run-session -- sh -c '
  ./target-container/debug/burrow --dev-open $1 >/dev/null 2>&1 &
  sleep 3
  python3 tools/xvfb/a11y-walk.py
  kill %1' 2>&1" | grep '^a11y'
