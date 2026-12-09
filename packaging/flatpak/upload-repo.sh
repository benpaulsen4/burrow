#!/bin/sh
# Uploads a site (repo/ plus burrow.flatpakref) to an R2 bucket, in an
# order that keeps the live repository consistent: new content first, then
# the summary, refs and install files that point at it, deletions last. At
# no moment does the published summary name an object that is missing.
#
# Several apps share this bucket and their publish workflows can overlap.
# Two protections keep one from damaging another:
#  - SUMMARY_SHA is the sha256 of repo/summary as it was downloaded (empty
#    if the bucket had none). The bucket's summary must still have that hash
#    before anything is uploaded, and again just before the summary and refs
#    are replaced. Otherwise the script exits 1.
#  - DOWNLOADED_LIST is the sorted list of repo/ keys that existed when the
#    repository was downloaded (snapshot-repo.sh). Only those can be
#    deleted, so objects that another publish is adding right now are never
#    removed. The snapshot leaves out objects no ref reaches, so an object
#    another publish uploaded before its refs, and that the download caught,
#    is not counted as ours either.
# The worst case left is two publishes replacing each other's summary at the
# same moment: one app's ref can roll back to its previous commit. A publish
# by an app without these protections (Punchcard's upload has none yet) is
# safe from this script's deletions, but not from the roll-back.
#
# Usage: upload-repo.sh SITE_DIR BUCKET SUMMARY_SHA DOWNLOADED_LIST
# Needs R2_ENDPOINT, AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY.
set -eu

site=$1
bucket=$2
expected=$3
downloaded=$4

export AWS_DEFAULT_REGION=auto
# Newer versions of the AWS tool add checksum headers that R2 rejects.
export AWS_REQUEST_CHECKSUM_CALCULATION=when_required
export AWS_RESPONSE_CHECKSUM_VALIDATION=when_required

s3() { aws s3 "$@" --endpoint-url "$R2_ENDPOINT"; }

immutable="public, max-age=31536000, immutable"

# 0. The guard. List first, so that a missing summary (the repository was
# empty) is told apart from a failed download. The AWS tool exits 1 for a
# listing with no results; any other failure, here or in the download,
# stops the script.
guard=$(mktemp -d)
trap 'rm -rf "$guard"' EXIT
# Fails the script unless the bucket's summary is the one that was downloaded.
check_summary() {
    status=0
    s3 ls "s3://$bucket/repo/" --recursive > "$guard/listing" || status=$?
    if [ "$status" -ne 0 ] && { [ "$status" -ne 1 ] || [ -s "$guard/listing" ]; }; then
        echo "Could not list the bucket" >&2
        exit 1
    fi
    if awk '$4 == "repo/summary" { found = 1 } END { exit !found }' "$guard/listing"; then
        s3 cp "s3://$bucket/repo/summary" "$guard/summary"
        current=$(sha256sum "$guard/summary" | cut -d' ' -f1)
    else
        current=""
    fi
    if [ "$current" != "$expected" ]; then
        echo "The repository changed since it was downloaded; run the publish again" >&2
        exit 1
    fi
}
check_summary

# 1. Content, which never changes once written: objects are named by the
# hash of their contents. Not detached signatures (.commitmeta), which can
# change, so they go with the metadata below.
s3 sync "$site/repo/objects" "s3://$bucket/repo/objects" --size-only \
    --exclude "*.commitmeta*" --cache-control "$immutable"
s3 sync "$site/repo/deltas" "s3://$bucket/repo/deltas" --size-only --cache-control "$immutable"

# 2. Everything that points at the content, always uploaded afresh. First
# check again: step 1 can take minutes, long enough for another publish to
# have replaced the summary.
check_summary
# Later filters win, so the signatures are put back after objects/ is
# left out.
s3 cp "$site/repo" "s3://$bucket/repo" --recursive \
    --exclude "objects/*" --include "objects/*.commitmeta*" \
    --exclude "deltas/*" --exclude "tmp/*" --exclude "state/*" \
    --cache-control no-cache
s3 cp "$site/burrow.flatpakref" "s3://$bucket/burrow.flatpakref" \
    --content-type application/vnd.flatpak.ref --cache-control no-cache

# 3. Whatever pruning removed: keys that were in the bucket when it was
# downloaded and have no local file. Keys added since are another publish's
# new content, not ours to delete. Not
# `sync --delete`, which compares sorted listings and can mis-order
# `summaries/` against `summary`, then deletes and re-uploads the summary,
# leaving a moment with none.
listing=$guard
s3 ls "s3://$bucket/repo/" --recursive | awk '{print $4}' | LC_ALL=C sort > "$listing/remote"
(cd "$site" && find repo -type f -not -path 'repo/tmp/*' -not -path 'repo/state/*') |
    LC_ALL=C sort > "$listing/local"
LC_ALL=C sort "$downloaded" > "$listing/downloaded"
comm -12 "$listing/remote" "$listing/downloaded" | comm -23 - "$listing/local" | while read -r key; do
    s3 rm "s3://$bucket/$key"
done
