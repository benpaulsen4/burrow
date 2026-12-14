#!/bin/sh
# Lists every fidelity check, one line per check, sorted:
#   <fixture> <PASS|FAIL|SKIP> <check name>
# Reads LOGDIR/fidelity-<fixture>.log (what `make ci-fidelity` writes). The
# check name is the text after the status word, up to the first ':'. Repeated
# names are kept, so a lost repeat shows in a diff.
set -eu

if [ $# -ne 1 ] || [ ! -d "$1" ]; then
    echo "usage: $0 LOGDIR" >&2
    exit 2
fi

for log in "$1"/fidelity-*.log; do
    [ -f "$log" ] || continue
    fixture=${log##*/fidelity-}
    fixture=${fixture%.log}
    grep -E '^(PASS|FAIL|SKIP)( |$)' "$log" |
        sed -E -e 's/:.*$//' -e 's/[[:space:]]+$//' -e "s/^/$fixture /" || true
done | LC_ALL=C sort
