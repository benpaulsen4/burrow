#!/bin/sh
# Recreates the empty directories an OSTree repository needs. Object storage
# keeps no empty directories, so a repository downloaded from the bucket
# lacks them, and OSTree can't list refs or commit without them.
#
# Usage: repo-dirs.sh REPO_DIR
set -eu
repo=$1
mkdir -p "$repo/tmp" "$repo/state" "$repo/extensions" "$repo/objects" \
    "$repo/refs/heads" "$repo/refs/remotes" "$repo/refs/mirrors"
