#!/bin/sh
# Adds a release's Flatpak bundles to a repository as new signed commits,
# then regenerates the signed summary, static deltas and AppStream data.
# Works only on local directories.
#
# Usage: publish-repo.sh REPO_DIR VERSION GPG_KEY_ID GPG_HOMEDIR BUNDLE...
set -eu

APP_ID=tech.benpaulsen.Burrow
BRANCH=stable
# Versions kept besides the newest, for rolling back.
KEEP_OLDER=3

repo=$1
version=$2
key=$3
homedir=$4
shift 4

if [ ! -f "$repo/config" ]; then
    mkdir -p "$repo"
    ostree init --repo="$repo" --mode=archive
fi
# Object storage keeps no empty directories, but OSTree expects these.
mkdir -p "$repo/tmp" "$repo/state" "$repo/extensions" "$repo/objects" \
    "$repo/refs/heads" "$repo/refs/remotes" "$repo/refs/mirrors"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

for bundle in "$@"; do
    rm -rf "$scratch/repo"
    ostree init --repo="$scratch/repo" --mode=archive
    flatpak build-import-bundle --no-update-summary "$scratch/repo" "$bundle"
    src_ref=$(ostree refs --repo="$scratch/repo" | grep "^app/$APP_ID/")
    arch=$(echo "$src_ref" | cut -d/ -f3)
    # The new commit's parent is whatever the ref points at now. Content
    # identical to that commit is reported as "no change" and not committed.
    flatpak build-commit-from --src-repo="$scratch/repo" --src-ref="$src_ref" \
        --subject="Burrow $version" \
        --gpg-sign="$key" --gpg-homedir="$homedir" --no-update-summary \
        "$repo" "app/$APP_ID/$arch/$BRANCH"
done

flatpak build-update-repo --title="Ben Paulsen's apps" \
    --gpg-sign="$key" --gpg-homedir="$homedir" \
    --generate-static-deltas --prune --prune-depth="$KEEP_OLDER" \
    "$repo"
