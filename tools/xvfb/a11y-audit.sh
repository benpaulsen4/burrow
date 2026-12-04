#!/bin/sh
# The accessibility audit (ED-23): every screen's controls have an accessible
# name, and Tab reaches them. Runs Burrow three times in the container, with
# its accessibility bridge on and a throwaway HOME (as app.sh): on a copy of
# the sample vault tools/xvfb/vaults/Notes (crates/burrow/src/dev/a11y.rs
# opens each screen), with no vault (the welcome window), and with a last
# vault that is gone (the welcome window's banner). tools/xvfb/a11y-audit.py
# walks the AT-SPI tree. Prints one line per finding and a total per run;
# the full output is in shots/a11y-audit.log.
# Usage: tools/xvfb/a11y-audit.sh [--tree] [--debug] [vault|welcome|missing]...
# BURROW_A11Y_ENV=BURROW_A11Y_DEBUG=1 also prints each screen's Tab chain.
. "$(dirname "$0")/common.sh"
TREE=""; while [ "${1:-}" = "--tree" ] || [ "${1:-}" = "--debug" ]; do TREE="$TREE $1"; shift; done
RUNS=${*:-vault welcome missing}
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
: > shots/a11y-audit.log
STATUS=0
for RUN in $RUNS; do
  H=/tmp/a11y-$RUN
  podman exec -e H="$H" -e RUN="$RUN" "$C" sh -c '
set -e
rm -rf "$H"; mkdir -p "$H/config/glib-2.0/settings" "$H/config/gtk-4.0"
printf "[Settings]\ngtk-decoration-layout=:close\n" > "$H/config/gtk-4.0/settings.ini"
case "$RUN" in
  vault) cp -r /src/tools/xvfb/vaults/Notes "$H/Notes"
         printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\nrecent-vaults=[%s]\n" "'"'"'$H/Notes'"'"'" "'"'"'$H/Notes'"'"'" > "$H/config/glib-2.0/settings/keyfile" ;;
  missing) printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\n" "'"'"'$H/Gone'"'"'" > "$H/config/glib-2.0/settings/keyfile" ;;
esac'
  echo "== $RUN" | tee -a shots/a11y-audit.log
  if ! podman exec "$C" sh -c "cd /src && env DISPLAY=:99 GDK_BACKEND=x11 GSK_RENDERER=cairo HOME=$H XDG_CONFIG_HOME=$H/config XDG_DATA_HOME=$H/data GSETTINGS_BACKEND=keyfile BURROW_A11Y_AUDIT=1 BURROW_A11Y_RUN=$RUN ${BURROW_A11Y_ENV:-} timeout 600 dbus-run-session -- python3 -I tools/xvfb/a11y-audit.py $TREE -- ./target-container/$PROFILE/burrow" >> shots/a11y-audit.log 2>&1; then
    STATUS=1
  fi
done
grep -E '^(== |A11Y: (FAIL|LIMIT|OVERLAY|ROUTED)|A11Y AUDIT|A11Y-LOG)' shots/a11y-audit.log
exit $STATUS
