#!/bin/sh
# Run the real app (no arguments, so no developer flag) in the container, drive
# it with xdotool, and screenshot it. Everything it touches is throwaway: a
# fresh HOME and XDG_CONFIG_HOME under /tmp in the container, GSettings on the
# keyfile backend there, and a copy of the vault you name. Never Ben's.
#
# Usage: tools/xvfb/app.sh NAME "ACTION; ACTION; ..." [VAULT-DIR [OTHER-VAULT-DIR...]]
#   VAULT-DIR  a folder in the repository checkout to copy as the vault (its
#              .burrow/state.json, if any, is restored). Without it there is
#              no last vault, so the welcome window shows (VLT-03).
#   OTHER-VAULT-DIR  more folders, copied the same way and listed after it in
#              the recent vaults (the vault switcher, VLT-05).
# Actions (as drive.sh, plus several windows):
#   click X,Y | dclick X,Y | ctrlclick X,Y | rclick X,Y | mclick X,Y | move X,Y | key KEYS... | type TEXT | wait SECONDS
#   down X,Y | up  press and release button 1 (with move: a drag)
#   drag X,Y X2,Y2  press at X,Y, move to X2,Y2 in steps, release
#   act NAME [STRING]  activate the current window's action (win.NAME with a
#                 string parameter if given, e.g. act new-folder Journal;
#                 act new-folder "" for the vault root), over the app's own
#                 session bus
#   wmove X,Y     move the current window (there is no window manager)
#   size W,H      resize the current window
#   win N         make window N (1 = oldest) the current one; the others keep
#                 running. Keys and clicks go to the current window.
#   list          print the visible windows (id, title, geometry)
#   shot NAME     whole screen to shots/NAME.png
#   wshot NAME    the current window to shots/NAME.png
#   state         print the vault's .burrow/state.json
#   sh COMMAND    run a shell command in the vault's folder (no ";" in it)
#   mtime FILE    print FILE's (vault-relative) modification time in ns
#   alive         print how many burrow processes are running
# BURROW_APP_UID=65534 runs the app as that user instead of root, which the
# failed-save checks need: root writes into a chmod 0555 folder regardless.
# BURROW_APP_SETTINGS="spell-language='de_DE'" adds lines to the app's
# GSettings keyfile (one key=value per line; give a vault too).
# BURROW_APP_ENV="A=1 B=2" adds environment variables for the app
# (BURROW_TRACE_OPEN=1 prints open timings, BURROW_LEAK_PROBE=N the leak probe).
# The app's own output goes to shots/NAME.log. The app keeps running unless
# the actions quit it (key ctrl+q); it is stopped at the end.
. "$(dirname "$0")/common.sh"
NAME=$1; ACTIONS=$2; SRC=${3:-}; if [ $# -ge 3 ]; then shift 3; else shift $#; fi; OTHERS="$*"
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
H=/tmp/app-$NAME
podman exec -e H="$H" -e SRC="$SRC" -e OTHERS="$OTHERS" -e U="${BURROW_APP_UID:-}" -e KF="${BURROW_APP_SETTINGS:-}" "$C" sh -c '
set -e
rm -rf "$H"; mkdir -p "$H/config/glib-2.0/settings" "$H/config/gtk-4.0"
printf "[Settings]\ngtk-decoration-layout=:close\n" > "$H/config/gtk-4.0/settings.ini"
if [ -n "$SRC" ]; then
  # The vault keeps its folder name: it is the name on screen.
  V="$H/$(basename "$SRC")"
  cp -r "/src/$SRC" "$V"
  RECENT="'"'"'$V'"'"'"
  for o in $OTHERS; do cp -r "/src/$o" "$H/$(basename "$o")"; RECENT="$RECENT, '"'"'$H/$(basename "$o")'"'"'"; done
  printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\nrecent-vaults=[%s]\n" "'"'"'$V'"'"'" "$RECENT" > "$H/config/glib-2.0/settings/keyfile"
  [ -z "$KF" ] || printf "%s\n" "$KF" >> "$H/config/glib-2.0/settings/keyfile"
fi
[ -z "$U" ] || chown -R "$U:$U" "$H"'
RUNAS=""; [ -z "${BURROW_APP_UID:-}" ] || RUNAS="setpriv --reuid=$BURROW_APP_UID --regid=$BURROW_APP_UID --clear-groups"
podman exec -d "$C" sh -c "cd /src && $RUNAS env $RUN_ENV ${BURROW_APP_ENV:-} HOME=$H XDG_CONFIG_HOME=$H/config XDG_DATA_HOME=$H/data GSETTINGS_BACKEND=keyfile dbus-run-session -- sh -c 'echo \$DBUS_SESSION_BUS_ADDRESS > $H/bus; exec ./target-container/$PROFILE/burrow' > /src/shots/$NAME.log 2>&1"
podman exec -e ACTIONS="$ACTIONS" -e NAME="$NAME" -e H="$H" -e SRC="$SRC" "$C" sh -c '
export DISPLAY=:99
V="$H/$(basename "$SRC")"
timeout 40 sh -c "until xdotool search --onlyvisible --pid \$(pgrep -xo burrow) >/dev/null 2>&1; do sleep 0.2; done" || { echo "no window" >&2; cat /src/shots/$NAME.log >&2; exit 1; }
timeout 1.5 tail -f /dev/null || true
wins() { xdotool search --onlyvisible --pid "$(pgrep -xo burrow)" 2>/dev/null | sort -n; }
W=$(wins | head -1)
echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
  case "$verb" in
    click) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 1 ;;
    dclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click --repeat 2 --delay 80 1 ;;
    ctrlclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" keydown ctrl click 1 keyup ctrl ;;
    rclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 3 ;;
    mclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 2 ;;
    move) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" ;;
    type) xdotool windowfocus --sync "$W"; xdotool type --delay 40 "$rest" ;;
    key) xdotool windowfocus --sync "$W"; xdotool key --delay 40 $rest ;;
    down) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" mousedown 1 ;;
    up) xdotool mouseup 1 ;;
    drag)
      set -- $rest
      x1=${1%,*}; y1=${1#*,}; x2=${2%,*}; y2=${2#*,}
      xdotool mousemove --window "$W" "$x1" "$y1" mousedown 1
      for i in 1 2 3 4 5 6 7 8; do
        xdotool mousemove --window "$W" $((x1 + (x2 - x1) * i / 8)) $((y1 + (y2 - y1) * i / 8))
        timeout 0.1 tail -f /dev/null || true
      done
      xdotool mouseup 1 ;;
    act)
      # The window number in the application is its position among the windows
      # (1 = oldest): GtkApplication numbers them from 1.
      set -- $rest
      N=$(wins | grep -n "^$W\$" | cut -d: -f1)
      ARG=${2:-}
      [ "${ARG}" = "\"\"" ] && ARG=
      PARAM="[<\"$ARG\">]"; [ $# -ge 2 ] || PARAM="[]"
      DBUS_SESSION_BUS_ADDRESS=$(cat "$H/bus") gdbus call --session -d tech.benpaulsen.Burrow \
        -o "/tech/benpaulsen/Burrow/window/$N" -m org.gtk.Actions.Activate "$1" "$PARAM" "{}" >/dev/null ;;
    wmove) xdotool windowmove "$W" "${rest%,*}" "${rest#*,}" ;;
    size) xdotool windowsize "$W" "${rest%,*}" "${rest#*,}" ;;
    win) W=$(wins | sed -n "${rest}p"); [ -n "$W" ] || { echo "no window $rest" >&2; exit 1; } ;;
    list) for w in $(wins); do echo "window $w: $(xdotool getwindowname $w) $(xdotool getwindowgeometry $w | tr "\n" " ")"; done ;;
    shot) timeout 10 import -window root "/src/shots/$rest.png" ;;
    wshot) timeout 10 import -window "$W" "/src/shots/$rest.png" ;;
    state) cat "$H"/*/.burrow/state.json ;;
    sh) ( cd "$V" && sh -c "$rest" ) ;;
    mtime) stat -c "%y %n" "$V/$rest" ;;
    alive) echo "burrow processes: $(pgrep -xc burrow || true)" ;;
    wait) timeout "$rest" tail -f /dev/null || true ;;
    "") ;;
    *) echo "unknown action $verb" >&2; exit 1 ;;
  esac
  timeout 0.5 tail -f /dev/null || true
done'
podman exec "$C" sh -c 'pkill -x burrow || true'
echo "log: shots/$NAME.log"
