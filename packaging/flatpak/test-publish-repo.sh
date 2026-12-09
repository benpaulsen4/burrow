#!/bin/sh
# End-to-end check of publish-repo.sh and make-install-files.sh, using a
# throwaway key, a repository served on localhost and a separate Flatpak
# installation. Nothing outside a temporary directory is changed.
#
# Usage: packaging/flatpak/test-publish-repo.sh BUNDLE_OLD BUNDLE_NEW
set -eu

old=$(realpath "$1")
new=$(realpath "$2")
here=$(dirname "$(realpath "$0")")
ref=app/tech.benpaulsen.Burrow/x86_64/stable
port=8735

work=$(mktemp -d)
server=""
cleanup() {
    [ -n "$server" ] && kill "$server" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --passphrase '' --quick-gen-key "Test key <test@example.invalid>" ed25519 sign never 2>/dev/null
key=$(gpg --list-secret-keys --with-colons | awk -F: '/^fpr/{print $10; exit}')
gpg --export "$key" > "$work/key.gpg"

site="$work/site"
export FLATPAK_USER_DIR="$work/installation"

subject_of() { ostree show --repo="$site/repo" "$ref" | sed -n '/^$/{n;s/^ *//;p;q}'; }

echo "== 1. Publish the old bundle to a new repository"
"$here/publish-repo.sh" "$site/repo" 0.1.0 "$key" "$GNUPGHOME" "$old" > "$work/log" 2>&1 || { cat "$work/log"; fail "publish 0.1.0"; }
[ "$(subject_of)" = "Burrow 0.1.0" ] || fail "subject is '$(subject_of)'"

"$here/make-install-files.sh" "$site" "http://127.0.0.1:$port" "$work/key.gpg"
(cd "$site" && exec python3 -m http.server "$port" --bind 127.0.0.1 > /dev/null 2>&1) &
server=$!
sleep 1

# The .flatpakref adds the repository itself, with its key.
flatpak --user install --noninteractive --from "http://127.0.0.1:$port/burrow.flatpakref" > "$work/log" 2>&1 || { cat "$work/log"; fail "installing from the .flatpakref"; }
flatpak --user info tech.benpaulsen.Burrow | grep -q "Subject: Burrow 0.1.0" || fail "installed version is not 0.1.0"

echo "== 2. Publish the new bundle and update"
"$here/publish-repo.sh" "$site/repo" 0.1.1 "$key" "$GNUPGHOME" "$new" > "$work/log" 2>&1 || { cat "$work/log"; fail "publish 0.1.1"; }
[ "$(subject_of)" = "Burrow 0.1.1" ] || fail "subject is '$(subject_of)'"
[ "$(ostree log --repo="$site/repo" "$ref" | grep -c '^commit ')" -eq 2 ] || fail "history is not two linked commits"
[ -n "$(ls "$site/repo/deltas")" ] || fail "no static deltas"
flatpak --user update --noninteractive > "$work/log" 2>&1 || { cat "$work/log"; fail "flatpak update"; }
flatpak --user info tech.benpaulsen.Burrow | grep -q "Subject: Burrow 0.1.1" || fail "update did not install 0.1.1"

echo "== 3. Publishing the same release again changes nothing"
before=$(ostree rev-parse --repo="$site/repo" "$ref")
"$here/publish-repo.sh" "$site/repo" 0.1.1 "$key" "$GNUPGHOME" "$new" > "$work/log" 2>&1 || { cat "$work/log"; fail "republish"; }
[ "$(ostree rev-parse --repo="$site/repo" "$ref")" = "$before" ] || fail "republishing made a new commit"

echo "== 4. A repository restored without empty directories still publishes"
mkdir "$work/restored"
(cd "$site/repo" && find . -type f -not -path './tmp/*' -not -path './state/*' | while read -r f; do
    mkdir -p "$work/restored/$(dirname "$f")" && cp "$f" "$work/restored/$f"
done)
"$here/publish-repo.sh" "$work/restored" 0.1.1 "$key" "$GNUPGHOME" "$new" > "$work/log" 2>&1 || { cat "$work/log"; fail "publish onto a restored repository"; }

echo "== 5. A summary changed after signing is refused"
printf 'x' >> "$site/repo/summary"
rm -f "$site/repo/summary.idx" "$site/repo/summary.idx.sig"
# Flatpak checks the summary as soon as the remote is added, so the refusal
# may come from either command.
if { flatpak --user remote-add --gpg-import="$work/key.gpg" tampered "http://127.0.0.1:$port/repo/" &&
     flatpak --user remote-ls tampered; } > "$work/log" 2>&1; then
    fail "a tampered summary was accepted"
fi
grep -q "BAD signature" "$work/log" || { cat "$work/log"; fail "refused for the wrong reason"; }

echo "all checks passed"
