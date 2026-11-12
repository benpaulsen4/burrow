#!/bin/sh
# Regenerate po/burrow.pot from the files in po/POTFILES (spec §15).
# Needs xgettext 0.24 or later (its Rust parser). Keywords match
# crates/burrow/src/i18n.rs.
set -eu
cd "$(dirname "$0")/../.."
list=$(mktemp)
grep -v '^#' po/POTFILES | grep . > "$list"
xgettext --language=Rust --from-code=UTF-8 --add-comments=Translators \
  --keyword=gettext --keyword=gettext_f --keyword=ngettext_f:1,2 \
  --package-name=burrow \
  --files-from="$list" --output=po/burrow.pot
rm -f "$list"
echo "po/burrow.pot: $(grep -c '^msgid ' po/burrow.pot) entries (including the header)"
