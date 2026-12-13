#!/bin/sh
# Installs into a temporary directory and fails, with a diff, unless exactly
# the expected files land there. Run from anywhere; it works from the
# repository root.
set -eu
cd "$(dirname "$0")/.."

app_id=tech.benpaulsen.Burrow
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

make install PREFIX=/usr DESTDIR="$tmp"

expected=$tmp.expected
actual=$tmp.actual
trap 'rm -rf "$tmp" "$expected" "$actual"' EXIT

packaging/installed-files.sh | sed 's|^|usr/|' | LC_ALL=C sort > "$expected"
(cd "$tmp" && find . -type f | sed 's|^\./||' | LC_ALL=C sort) > "$actual"

if ! diff -u "$expected" "$actual"; then
    echo "The installed files differ from the expected list (expected -, actual +)" >&2
    exit 1
fi

# The locale directory is baked in from PREFIX. Rust strings have no NUL
# terminator, so the linker packs this one against its neighbours and
# `strings` never prints it alone: match inside the line, not the whole line.
if ! strings "$tmp/usr/bin/burrow" | grep -qF /usr/share/locale; then
    echo "The binary does not contain /usr/share/locale" >&2
    exit 1
fi

# Release builds leave the dev harness out.
if strings "$tmp/usr/bin/burrow" | grep -qF -- '--fidelity'; then
    echo "The installed binary contains the dev harness" >&2
    exit 1
fi

# `--version` is GApplication's, answered before any window is made, so it
# needs no display.
cargo_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
if ! "$tmp/usr/bin/burrow" --version | grep -qF "$cargo_version"; then
    echo "burrow --version does not report $cargo_version" >&2
    exit 1
fi

glib-compile-schemas --strict --dry-run "$tmp/usr/share/glib-2.0/schemas"
echo "Install tree is as expected"
