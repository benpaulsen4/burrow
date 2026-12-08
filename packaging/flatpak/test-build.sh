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

# Permissions.
meta=$build/metadata
perm() { grep -Eq "^$1=.*$2" "$meta" || bad "metadata lacks $1 $2"; }
perm filesystems 'home;'
perm sockets 'wayland;'
perm sockets 'fallback-x11;'
grep -q '^shared=ipc;$' "$meta" || bad "metadata lacks shared=ipc;"
grep -q '^devices=dri;$' "$meta" || bad "metadata lacks devices=dri;"
grep -Eq '^shared=.*network' "$meta" && bad "metadata grants network"

# Linking.
ldd=$(flatpak build "$build" sh -c 'ldd /app/bin/burrow')
echo "$ldd" | grep -q 'not found' && bad "unresolved libraries: $(echo "$ldd" | grep 'not found')"
echo "$ldd" | grep -E 'libspelling-1' | grep -q ' /app/lib/' || bad "libspelling-1 is not from /app/lib"
echo "$ldd" | grep -E 'libgtksourceview-5' | grep -q ' /usr/lib' || bad "libgtksourceview-5 is not from /usr/lib"

# Spell check needs a dictionary.
flatpak build "$build" sh -c 'ls /usr/share/hunspell/en_US.dic' > /dev/null || bad "no en_US hunspell dictionary"

[ $fail -eq 0 ] || exit 1
echo "Flatpak build is as expected"
