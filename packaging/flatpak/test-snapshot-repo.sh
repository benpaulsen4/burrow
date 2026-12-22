#!/bin/sh
# Checks snapshot-repo.sh on a real OSTree repository holding one ref and
# an object no ref reaches, as another publish's in-flight upload leaves.
set -eu

here=$(dirname "$(realpath "$0")")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

repo="$work/site/repo"
mkdir -p "$work/site"
ostree init --repo="$repo" --mode=archive
mkdir -p "$work/one" "$work/two"
echo kept > "$work/one/file"
echo in-flight > "$work/two/file"
first=$(ostree commit --repo="$repo" --branch=app/test/x86_64/stable --tree=dir="$work/one" -s one)
second=$(ostree commit --repo="$repo" --branch=app/test/x86_64/stable --tree=dir="$work/two" -s two)
# Back to the first commit: the second's objects are now unreachable.
ostree reset --repo="$repo" app/test/x86_64/stable "$first"

object_of() { # COMMIT: the repo-relative path of its file's object
    sum=$(ostree ls --repo="$repo" -C "$1" /file | awk '{print $5}')
    echo "repo/objects/$(echo "$sum" | cut -c1-2)/$(echo "$sum" | cut -c3-).filez"
}
kept=$(object_of "$first")
stray=$(object_of "$second")
[ -f "$work/site/$kept" ] && [ -f "$work/site/$stray" ] || fail "the test repository is not as expected"

"$here/snapshot-repo.sh" "$work/site" "$work/list"

grep -qx -- "$kept" "$work/list" || fail "an object of the ref is not in the list"
grep -qx "repo/config" "$work/list" || fail "the config is not in the list"
grep -qx -- "$stray" "$work/list" && fail "an unreachable object is in the list"
[ -f "$work/site/$stray" ] && fail "an unreachable object was not pruned"
ostree fsck --repo="$repo" > /dev/null || fail "the repository is damaged"
[ "$(ostree log --repo="$repo" app/test/x86_64/stable | grep -c '^commit ')" -eq 1 ] || fail "history changed"

echo "== A repository downloaded from object storage has no empty directories"
# The bucket holds no directories, so a fresh copy lacks refs/remotes and
# refs/mirrors (no ref lives there); OSTree can't list refs without them.
rmdir "$repo/refs/remotes" "$repo/refs/mirrors"
"$here/snapshot-repo.sh" "$work/site" "$work/downloaded.list" ||
    fail "a downloaded repository can't be snapshotted"
grep -qx -- "$kept" "$work/downloaded.list" || fail "an object of the ref is not in the list"

echo "== An empty directory gives an empty list"
mkdir "$work/empty"
"$here/snapshot-repo.sh" "$work/empty" "$work/empty.list"
[ ! -s "$work/empty.list" ] || fail "the list of nothing is not empty"

echo "all checks passed"
