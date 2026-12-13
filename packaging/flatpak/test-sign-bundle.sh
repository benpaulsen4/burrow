#!/bin/sh
# Checks import-key.sh and sign-bundle.sh with a throwaway key: the right key
# imports and a wrong one is refused; a signed bundle installs and sets up
# its update source; an unsigned bundle carrying the key will not install.
# Nothing outside a temporary directory is changed.
#
# Usage: packaging/flatpak/test-sign-bundle.sh BUNDLE
set -eu

bundle=$(realpath "$1")
here=$(dirname "$(realpath "$0")")
url=https://example.invalid/repo/

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

new_key() { # HOMEDIR NAME
    mkdir -m 700 "$1"
    GNUPGHOME="$1" gpg --batch --passphrase '' --quick-gen-key "$2 <test@example.invalid>" ed25519 sign never 2>/dev/null
}
new_key "$work/maker" "Test key"
new_key "$work/other" "Other key"
GNUPGHOME="$work/maker" gpg --export > "$work/public.gpg"
GNUPGHOME="$work/other" gpg --export > "$work/other.gpg"
private=$(GNUPGHOME="$work/maker" gpg --export-secret-keys --armor)

echo "== 1. The matching key imports"
key=$(PRIVATE_KEY="$private" GNUPGHOME="$work/ci" "$here/import-key.sh" "$work/public.gpg") || fail "import"
expected=$(GNUPGHOME="$work/maker" gpg --list-keys --with-colons | awk -F: '/^fpr/{print $10; exit}')
[ "$key" = "$expected" ] || fail "printed '$key', expected '$expected'"

echo "== 2. A key that does not match the committed one is refused"
if PRIVATE_KEY="$private" GNUPGHOME="$work/ci2" "$here/import-key.sh" "$work/other.gpg" > /dev/null 2>&1; then
    fail "a mismatched key was accepted"
fi

echo "== 3. A signed bundle installs and names the repository"
"$here/sign-bundle.sh" "$bundle" "$work/signed.flatpak" "$key" "$work/ci" "$work/public.gpg" "$url" > "$work/log" 2>&1 || { cat "$work/log"; fail "signing"; }
FLATPAK_USER_DIR="$work/installation" flatpak --user install --noninteractive "$work/signed.flatpak" > "$work/log" 2>&1 || { cat "$work/log"; fail "installing the signed bundle"; }
FLATPAK_USER_DIR="$work/installation" flatpak --user remotes --columns=name,url | grep -q "^burrow-origin.$url$" || fail "the bundle's remote does not point at $url"

echo "== 4. An unsigned bundle carrying the key does not install"
ostree init --repo="$work/plain" --mode=archive
flatpak build-import-bundle --no-update-summary "$work/plain" "$bundle" > /dev/null
arch=$(ostree refs --repo="$work/plain" | grep '^app/' | cut -d/ -f3)
flatpak build-bundle --arch="$arch" --repo-url="$url" --gpg-keys="$work/public.gpg" \
    "$work/plain" "$work/unsigned.flatpak" tech.benpaulsen.Burrow stable
if FLATPAK_USER_DIR="$work/installation2" flatpak --user install --noninteractive "$work/unsigned.flatpak" > "$work/log" 2>&1; then
    fail "an unsigned bundle installed"
fi
grep -q "no signatures found" "$work/log" || { cat "$work/log"; fail "refused for the wrong reason"; }

echo "all checks passed"
