#!/bin/sh
# Open a note in the container, drive it with xdotool, then screenshot.
# Usage: tools/xvfb/drive.sh NAME "ACTION; ACTION; ..." FILE-AND-OPTIONS...
# Actions: click X,Y | rclick X,Y | down X,Y | move X,Y | up | type TEXT
#          | key KEYS...
#          | size W,H (resize the window; no window manager, so xdotool does it)
#          | geom (print the window's geometry)
#          | wait SECONDS
#          | shot NAME (an extra screenshot of the whole screen, popovers
#            included, to shots/NAME.png, mid-run)
#   e.g. tools/xvfb/drive.sh title "click 300,110; type XYZ; key Tab; type QQ" \
#          --dev-open docs/spike/home-server.md
# Keys arrive only because the window is given X input focus first
# (`xdotool windowfocus`); there is no window manager in the container.
. "$(dirname "$0")/common.sh"
NAME=$1; ACTIONS=$2; shift 2
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec -d "$C" sh -c "cd /src && $RUN_ENV BURROW_TRACE=1 dbus-run-session -- ./target-container/debug/burrow $* > /src/shots/$NAME.log 2>&1"
podman exec -e ACTIONS="$ACTIONS" -e NAME="$NAME" "$C" sh -c '
export DISPLAY=:99
W=$(timeout 40 xdotool search --sync --onlyvisible --name "^Burrow\$" | head -1); [ -n "$W" ] || exit 1
xdotool windowfocus --sync "$W"
timeout 1.5 tail -f /dev/null || true
echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
  case "$verb" in
    click) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 1 ;;
    rclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 3 ;;
    down) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" mousedown 1 ;;
    move) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" ;;
    up) xdotool mouseup 1 ;;
    shot) timeout 10 import -window root "/src/shots/$rest.png" ;;  # root: popovers are windows of their own
    type) xdotool type --delay 40 "$rest" ;;
    key) xdotool key --delay 40 $rest ;;
    size) xdotool windowsize "$W" "${rest%,*}" "${rest#*,}" ;;
    geom) xdotool getwindowgeometry "$W" | tr "\n" " "; echo ;;
    wait) timeout "$rest" tail -f /dev/null || true ;;
    "") ;;
    *) echo "unknown action $verb" >&2; exit 1 ;;
  esac
  timeout 0.4 tail -f /dev/null || true
done
timeout 1 tail -f /dev/null || true
if pgrep -x burrow >/dev/null; then timeout 10 import -window "$W" "/src/shots/$NAME.png"
else echo CRASHED >&2; cat "/src/shots/$NAME.log" >&2; exit 1; fi'
podman exec "$C" sh -c 'pkill -x burrow || true'
echo "shots/$NAME.png"
