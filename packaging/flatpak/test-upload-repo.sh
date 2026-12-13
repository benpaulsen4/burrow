#!/bin/sh
# Checks the order and headers of upload-repo.sh's uploads, using a fake
# `aws` that records its arguments instead of contacting a bucket.
set -eu

here=$(dirname "$(realpath "$0")")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; cat "$work/calls" >&2; exit 1; }

mkdir -p "$work/bin" "$work/site/repo/objects" "$work/site/repo/deltas"
# The fake bucket holds one object pruning removed (stale), one still in
# use (keep) and, unless $BUCKET_SUMMARY is unset, the summary, whose
# contents are in $BUCKET_SUMMARY. Downloading it writes those contents.
cat > "$work/bin/aws" <<'EOF'
#!/bin/sh
echo "$*" >> "$AWS_CALLS"
if [ "$2" = ls ]; then
    # AWS_LS_EXIT makes the listing fail with that status, printing nothing.
    [ -z "${AWS_LS_EXIT:-}" ] || exit "$AWS_LS_EXIT"
    # AWS_LS_EXTRA is a key another publish added since the download.
    [ -z "${AWS_LS_EXTRA:-}" ] || echo "2026-10-19 12:00:00 10 $AWS_LS_EXTRA"
    echo "2026-10-19 12:00:00 10 repo/objects/aa/keep.filez"
    echo "2026-10-19 12:00:00 10 repo/objects/bb/stale.filez"
    [ -z "${BUCKET_SUMMARY+x}" ] || echo "2026-10-19 12:00:00 10 repo/summary"
elif [ "$2" = cp ] && [ "$3" = s3://test-bucket/repo/summary ]; then
    # From the second download on, the summary may have changed meanwhile.
    n=$(cat "$AWS_CALLS.downloads" 2>/dev/null || echo 0)
    echo $((n + 1)) > "$AWS_CALLS.downloads"
    if [ "$n" -ge 1 ] && [ -n "${BUCKET_SUMMARY_LATER+x}" ]; then
        printf '%s' "$BUCKET_SUMMARY_LATER" > "$4"
    else
        printf '%s' "$BUCKET_SUMMARY" > "$4"
    fi
fi
EOF
chmod +x "$work/bin/aws"
mkdir -p "$work/site/repo/objects/aa"
touch "$work/site/burrow.flatpakref" \
    "$work/site/repo/objects/aa/keep.filez" "$work/site/repo/summary" \
    "$work/site/repo/objects/aa/keep.commitmeta"

# What the workflow records after downloading the repository.
summary_sha=$(printf '%s' "the summary" | sha256sum | cut -d' ' -f1)

# The keys in the bucket when the repository was downloaded.
printf '%s\n' repo/summary repo/objects/aa/keep.filez repo/objects/bb/stale.filez > "$work/downloaded"

upload() { # SUMMARY_SHA; the bucket's summary comes from $BUCKET_SUMMARY
    rm -f "$work/calls.downloads"
    PATH="$work/bin:$PATH" AWS_CALLS="$work/calls" R2_ENDPOINT=https://example.invalid \
        "$here/upload-repo.sh" "$work/site" test-bucket "$1" "$work/downloaded"
}

echo "== 1. The summary is unchanged: the upload goes ahead"
BUCKET_SUMMARY="the summary" upload "$summary_sha" 2> "$work/err" || { cat "$work/err" >&2; fail "refused an unchanged repository"; }

line() { grep -n -- "$1" "$work/calls" | head -n 1 | cut -d: -f1; }

objects=$(line "repo/objects s3://test-bucket/repo/objects")
deltas=$(line "repo/deltas s3://test-bucket/repo/deltas")
metadata=$(line "cp $work/site/repo s3://test-bucket/repo --recursive")
ref_file=$(line "burrow.flatpakref s3://test-bucket/burrow.flatpakref")
deletes=$(line "rm s3://test-bucket/repo/objects/bb/stale.filez")

for name in objects deltas metadata ref_file deletes; do
    eval "[ -n \"\$$name\" ]" || fail "no upload for $name"
done
[ "$objects" -lt "$metadata" ] && [ "$deltas" -lt "$metadata" ] || fail "metadata uploaded before content"
[ "$metadata" -lt "$deletes" ] && [ "$ref_file" -lt "$deletes" ] || fail "deletions not last"

grep -- "repo/objects s3" "$work/calls" | grep -q "immutable" || fail "objects not marked immutable"
grep -- "repo/deltas s3" "$work/calls" | grep -q "immutable" || fail "deltas not marked immutable"
grep -- "--recursive" "$work/calls" | grep -q -- "--cache-control no-cache" || fail "metadata cacheable"
grep -- "--recursive" "$work/calls" | grep -q -- "--exclude objects/\*" || fail "metadata pass re-uploads objects"
grep -- "burrow.flatpakref s3" "$work/calls" | grep -q "application/vnd.flatpak.ref" || fail ".flatpakref content type"
grep -- "burrow.flatpakref s3" "$work/calls" | grep -q "no-cache" || fail ".flatpakref cacheable"
grep -q "benpaulsen.flatpakrepo" "$work/calls" && fail "uploaded Punchcard's .flatpakrepo"
grep -v -- "--exclude tmp/\*" "$work/calls" | grep -q -- " $work/site/repo s3" && fail "a whole-repository pass uploads tmp/"
grep -q -- "rm s3://test-bucket/repo/objects/aa/keep.filez" "$work/calls" && fail "deleted an object still in use"
grep -q -- "rm s3://test-bucket/repo/summary" "$work/calls" && fail "deleted the summary"
grep -q -- "--delete" "$work/calls" && fail "sync --delete can delete and re-upload the summary"
[ "$(wc -l < "$work/calls")" -eq "$(grep -c -- "--endpoint-url https://example.invalid" "$work/calls")" ] || fail "not every call uses R2_ENDPOINT"

# Detached signatures live under objects/ but can change, so they are
# metadata: never in the immutable passes, always in the fresh one.
grep -- "repo/objects s3" "$work/calls" | grep -q -- '--exclude \*.commitmeta\* ' || fail "signatures uploaded as immutable"
grep -- "--recursive" "$work/calls" | grep -q -- '--include objects/\*.commitmeta\* ' || fail "signatures not uploaded afresh"

# The guard: nothing is uploaded unless the bucket's summary is still the
# one that was downloaded. Only the listing and the summary may be read.
refused() { # NAME SUMMARY_SHA; the bucket's state is already set
    : > "$work/calls"
    if upload "$2" > /dev/null 2> "$work/err"; then fail "$1: the upload went ahead"; fi
    grep -q "The repository changed since it was downloaded; run the publish again" "$work/err" || fail "$1: no explanation"
    if grep -v -E ' (ls s3://test-bucket/repo/ --recursive|cp s3://test-bucket/repo/summary )' "$work/calls" | grep -q .; then
        fail "$1: something was uploaded or deleted"
    fi
}

echo "== 2. The summary changed between download and upload"
BUCKET_SUMMARY="another publish's summary" refused "changed summary" "$summary_sha"
echo "== 3. The repository was empty when downloaded, but is not now"
BUCKET_SUMMARY="another publish's summary" refused "appeared summary" ""
echo "== 4. The summary was removed since the download"
(unset BUCKET_SUMMARY; refused "removed summary" "$summary_sha")

echo "== 5. A listing with no results reads as an empty repository; other failures refuse"
: > "$work/calls"
(unset BUCKET_SUMMARY; AWS_LS_EXIT=1 upload "") 2> "$work/err" || { cat "$work/err" >&2; fail "exit 1 was not read as an empty bucket"; }
for code in 2 255; do
    : > "$work/calls"
    if (unset BUCKET_SUMMARY; AWS_LS_EXIT=$code upload "") > /dev/null 2> "$work/err"; then fail "listing exit $code: the upload went ahead"; fi
    grep -q "Could not list the bucket" "$work/err" || fail "listing exit $code: no explanation"
    grep -q -E ' (sync|cp|rm) ' "$work/calls" && fail "listing exit $code: something was uploaded"
done
# An empty listing with a repository that was not empty is a change.
: > "$work/calls"
if (unset BUCKET_SUMMARY; AWS_LS_EXIT=1 upload "$summary_sha") > /dev/null 2> "$work/err"; then fail "a vanished repository was overwritten"; fi

echo "== 6. The summary changes during the content upload: nothing that points at it is uploaded"
: > "$work/calls"
if BUCKET_SUMMARY="the summary" BUCKET_SUMMARY_LATER="another publish's summary" upload "$summary_sha" > /dev/null 2> "$work/err"; then
    fail "the upload went ahead after the summary changed"
fi
grep -q "The repository changed since it was downloaded; run the publish again" "$work/err" || fail "no explanation"
grep -q -E ' (cp s3://test-bucket/repo/summary|ls|sync) ' "$work/calls" || fail "nothing was checked"
grep -q -E " (cp $work/site|rm )" "$work/calls" && fail "step 2 or 3 ran after the summary changed"

echo "== 7. Only keys that were downloaded are deleted"
: > "$work/calls"
BUCKET_SUMMARY="the summary" AWS_LS_EXTRA=repo/objects/cc/new.filez upload "$summary_sha" 2> "$work/err" || { cat "$work/err" >&2; fail "refused"; }
grep -q "rm s3://test-bucket/repo/objects/bb/stale.filez" "$work/calls" || fail "a downloaded, pruned object was not deleted"
grep -q "rm s3://test-bucket/repo/objects/cc/new.filez" "$work/calls" && fail "deleted an object added by another publish"
grep -q "rm s3://test-bucket/repo/objects/aa/keep.filez" "$work/calls" && fail "deleted an object still in use"

echo "== 8. An empty repository is filled"
: > "$work/calls"
(unset BUCKET_SUMMARY; upload "") 2> "$work/err" || { cat "$work/err" >&2; fail "refused an empty repository"; }
grep -q "burrow.flatpakref s3" "$work/calls" || fail "an empty repository got no upload"

echo "all checks passed"
