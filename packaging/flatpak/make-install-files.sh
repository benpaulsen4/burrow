#!/bin/sh
# Writes burrow.flatpakref for a repository served at SITE_URL/repo/: a file
# that installs Burrow, adding the repository if needed. It carries the
# public key, so Flatpak can check signatures. The repository's own
# benpaulsen.flatpakrepo belongs to Punchcard's workflow and is not written
# here.
#
# Usage: make-install-files.sh OUT_DIR SITE_URL KEY_FILE
set -eu

out=$1
site=$2
key=$(base64 -w 0 "$3")

mkdir -p "$out"

cat > "$out/burrow.flatpakref" <<EOF2
[Flatpak Ref]
Title=Burrow
Name=tech.benpaulsen.Burrow
Branch=stable
Url=$site/repo/
SuggestRemoteName=benpaulsen
RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo
IsRuntime=false
GPGKey=$key
EOF2
