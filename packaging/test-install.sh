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

{
    echo usr/bin/burrow
    echo "usr/share/applications/$app_id.desktop"
    echo "usr/share/metainfo/$app_id.metainfo.xml"
    echo "usr/share/glib-2.0/schemas/$app_id.gschema.xml"
    echo "usr/share/icons/hicolor/scalable/apps/$app_id.svg"
    echo "usr/share/icons/hicolor/symbolic/apps/$app_id-symbolic.svg"
    for f in data/icons/hicolor/scalable/actions/*.svg; do
        echo "usr/share/icons/hicolor/scalable/actions/$(basename "$f")"
    done
    sed -e '/^#/d' -e '/^[[:space:]]*$/d' po/LINGUAS | while read -r lang; do
        echo "usr/share/locale/$lang/LC_MESSAGES/burrow.mo"
    done
} | LC_ALL=C sort > "$expected"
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

glib-compile-schemas --strict --dry-run "$tmp/usr/share/glib-2.0/schemas"
echo "Install tree is as expected"
