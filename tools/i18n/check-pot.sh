#!/bin/sh
# Fails if po/burrow.pot doesn't hold exactly the strings the source marks
# for translation (spec §15): a string xgettext can't see (inside a macro
# body, say) would never reach translators. Compares the msgids only, so
# moved lines don't matter. Needs xgettext 0.24 or later (its Rust parser).
set -eu
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
grep -v '^#' po/POTFILES | grep . > "$tmp/list"
xgettext --language=Rust --from-code=UTF-8 --add-comments=Translators \
  --keyword=gettext --keyword=gettext_f --keyword=ngettext_f:1,2 \
  --package-name=burrow --files-from="$tmp/list" --output="$tmp/fresh.pot"
grep '^msgid' po/burrow.pot | sort -u > "$tmp/committed"
grep '^msgid' "$tmp/fresh.pot" | sort -u > "$tmp/fresh"
if ! diff -u "$tmp/committed" "$tmp/fresh" > "$tmp/diff"; then
  echo "po/burrow.pot is out of date (- committed, + in the source); run tools/i18n/update-pot.sh:" >&2
  cat "$tmp/diff" >&2
  exit 1
fi
