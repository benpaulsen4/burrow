#!/bin/sh
# Remove the Xvfb container (the next script run recreates it).
. "$(dirname "$0")/common.sh"
podman rm -f "$C" >/dev/null 2>&1 || true
