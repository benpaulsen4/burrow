#!/bin/sh
# Checks a finished Flatpak build directory (build/flatpak/app after
# `make flatpak`). Builds nothing and launches nothing: `flatpak build` only
# runs sh in the build sandbox.
set -eu
[ $# -eq 1 ] || { echo "usage: $0 BUILD_DIR" >&2; exit 2; }
build=$1
cd "$(dirname "$0")/../.."
app_id=tech.benpaulsen.Burrow
fail=0
bad() { echo "FAIL: $*" >&2; fail=1; }

[ -d "$build/files" ] || { echo "FAIL: $build/files does not exist; run make flatpak" >&2; exit 1; }

# Everything `make install` installs, plus what the build adds.
for f in $(packaging/installed-files.sh); do
    [ -f "$build/files/$f" ] || bad "missing files/$f"
done
ls "$build"/files/lib/libspelling-1.so.* > /dev/null 2>&1 || bad "missing files/lib/libspelling-1.so.*"
[ -f "$build/files/share/glib-2.0/schemas/gschemas.compiled" ] || bad "missing compiled schemas"

# Exports: only files named after the app ID.
exp=$build/export/share
for f in applications/$app_id.desktop metainfo/$app_id.metainfo.xml \
        icons/hicolor/scalable/apps/$app_id.svg \
        icons/hicolor/symbolic/apps/$app_id-symbolic.svg; do
    [ -f "$exp/$f" ] || bad "not exported: $f"
done
[ -e "$exp/icons/hicolor/scalable/actions" ] && bad "actions icons must not be exported"

# Permissions: exactly these and nothing else. METADATA_FILE lets the
# mutation checks point at an edited copy.
meta=${METADATA_FILE:-$build/metadata}
context=$(sed -n '/^\[Context\]$/,/^\[/p' "$meta" | sed -e '/^\[/d' -e '/^$/d')
for line in 'shared=ipc;' 'devices=dri;' 'filesystems=home;'; do
    echo "$context" | grep -qxF "$line" || bad "metadata lacks exactly $line"
done
sockets=$(echo "$context" | sed -n 's/^sockets=//p' | tr ';' '\n' | sed '/^$/d' | LC_ALL=C sort | tr '\n' ' ')
# Older flatpak-builder versions write x11 beside fallback-x11 as a
# compatibility encoding for old Flatpaks; current Flatpak drops it at run
# time when fallback-x11 and a Wayland socket are present. Tolerate exactly
# that; a bare x11 without fallback-x11 still fails.
case "$sockets" in
    "fallback-x11 wayland " | "fallback-x11 wayland x11 ") ;;
    *) bad "metadata lacks exactly sockets wayland and fallback-x11 (got: $sockets)" ;;
esac
[ "$(echo "$context" | wc -l)" -eq 4 ] || bad "unexpected [Context] entries: $context"
grep -Eq '^\[(Session|System) Bus Policy\]' "$meta" && bad "metadata has a bus policy section"
[ $fail -eq 0 ] || { echo "[Context] in $meta:" >&2; echo "$context" >&2; }

# Linking.
ldd=$(flatpak build "$build" sh -c 'ldd /app/bin/burrow') || { bad "ldd failed in the sandbox"; ldd=; }
echo "$ldd" | grep -q 'not found' && bad "unresolved libraries: $(echo "$ldd" | grep 'not found')"
echo "$ldd" | grep -E 'libspelling-1' | grep -q ' /app/lib/' || bad "libspelling-1 is not from /app/lib"
echo "$ldd" | grep -E 'libgtksourceview-5' | grep -q ' /usr/lib' || bad "libgtksourceview-5 is not from /usr/lib"

# Spell check needs a dictionary.
flatpak build "$build" sh -c 'ls /usr/share/hunspell/en_US.dic' > /dev/null || bad "no en_US hunspell dictionary"

[ $fail -eq 0 ] || exit 1
echo "Flatpak build is as expected"
