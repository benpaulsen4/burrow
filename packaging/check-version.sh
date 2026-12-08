#!/bin/sh
# Fails unless the version in Cargo.toml, the newest release in the metainfo
# and (when one is given) the tag all agree.
#
# Usage: packaging/check-version.sh [TAG]
set -eu

cargo_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
# Releases are listed newest first, so the first match is the newest.
metainfo_version=$(sed -n 's/.*<release version="\([^"]*\)".*/\1/p' \
    data/tech.benpaulsen.Burrow.metainfo.xml | head -n 1)
tag=${1:-}

status=0
if [ "$cargo_version" != "$metainfo_version" ]; then
    echo "Cargo.toml is $cargo_version but the newest metainfo release is $metainfo_version" >&2
    status=1
fi
if [ -n "$tag" ] && [ "$tag" != "v$cargo_version" ]; then
    echo "The tag is $tag but Cargo.toml is $cargo_version (expected v$cargo_version)" >&2
    status=1
fi
if [ "$status" -eq 0 ]; then
    echo "Version $cargo_version is consistent"
fi
exit "$status"
