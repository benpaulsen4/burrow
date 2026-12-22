#!/bin/sh
# Takes the snapshot of a downloaded repository that upload-repo.sh may
# later delete from: first prunes everything unreachable from a ref, then
# writes the sorted list of the keys that remain.
#
# Another app's publish uploads its new objects well before the summary and
# refs that point at them. If our download caught some, they are in the
# local copy but reachable from no ref, and publish-repo.sh's own pruning
# would drop them locally, after which they would look like ours to delete.
# Pruning first keeps them out of the list (at worst they stay in the
# bucket, unused). Only unreachable objects go: all history is kept.
#
# Usage: snapshot-repo.sh SITE_DIR OUT_LIST
set -eu

site=$1
out=$2

if [ -f "$site/repo/config" ]; then
    "$(dirname "$0")/repo-dirs.sh" "$site/repo"
    ostree prune --repo="$site/repo" --refs-only
fi
(cd "$site" && find repo -type f -not -path 'repo/tmp/*' -not -path 'repo/state/*' 2>/dev/null |
    LC_ALL=C sort) > "$out"
