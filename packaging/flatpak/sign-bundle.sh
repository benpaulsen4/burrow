#!/bin/sh
# Signs a bundle's commit with the repository key and re-bundles it so that
# installing it also adds the repository, with its key, as the source of
# updates. Flatpak refuses a bundle that names a key but is not signed by it.
#
# Usage: sign-bundle.sh BUNDLE_IN BUNDLE_OUT GPG_KEY_ID GPG_HOMEDIR PUBLIC_KEY_FILE REPO_URL
set -eu

in=$1
out=$2
key=$3
homedir=$4
public_key=$5
url=$6

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

ostree init --repo="$scratch/repo" --mode=archive
flatpak build-import-bundle --no-update-summary "$scratch/repo" "$in"
ref=$(ostree refs --repo="$scratch/repo" | grep '^app/')
id=$(echo "$ref" | cut -d/ -f2)
arch=$(echo "$ref" | cut -d/ -f3)
branch=$(echo "$ref" | cut -d/ -f4)

flatpak build-sign --arch="$arch" --gpg-sign="$key" --gpg-homedir="$homedir" \
    "$scratch/repo" "$id" "$branch"
flatpak build-bundle --arch="$arch" \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
    --repo-url="$url" --gpg-keys="$public_key" \
    "$scratch/repo" "$out" "$id" "$branch"
