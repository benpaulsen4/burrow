#!/bin/sh
# Prints the files `make install` puts under PREFIX, relative to it, one per
# line. test-install.sh and the Flatpak's test-build.sh both check against it.
set -eu
cd "$(dirname "$0")/.."

app_id=tech.benpaulsen.Burrow
{
    echo bin/burrow
    echo "share/applications/$app_id.desktop"
    echo "share/metainfo/$app_id.metainfo.xml"
    echo "share/glib-2.0/schemas/$app_id.gschema.xml"
    echo "share/icons/hicolor/scalable/apps/$app_id.svg"
    echo "share/icons/hicolor/symbolic/apps/$app_id-symbolic.svg"
    for f in data/icons/hicolor/scalable/actions/*.svg; do
        echo "share/icons/hicolor/scalable/actions/$(basename "$f")"
    done
    sed -e '/^#/d' -e '/^[[:space:]]*$/d' po/LINGUAS | while read -r lang; do
        echo "share/locale/$lang/LC_MESSAGES/burrow.mo"
    done
}
