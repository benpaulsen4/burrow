#!/usr/bin/env bash
# Writes a small, realistic Obsidian-style vault for hand testing (Ben's
# milestone checklists): folders, aliases, headings, block refs, every link
# form, web and PDF links, local, missing, remote and wide images, front
# matter, tags (in the text, nested, and in front matter only), and links
# inside code that must stay plain. The vault is a git repo
# with one commit, so `git diff` shows exactly what a rename rewrote.
#
# Usage: tools/sample-vault.sh DIR   (DIR must not exist yet; needs ImageMagick)
set -euo pipefail

dir=${1:?usage: tools/sample-vault.sh DIR}
if [[ -e $dir ]]; then
    echo "$dir already exists; pick a new folder or remove it first" >&2
    exit 1
fi
mkdir -p "$dir"/{Projects,Recipes,Travel,Journal,attachments}
cd "$dir"

# Images and a PDF.
magick -size 640x360 gradient:'#2ec27e-#1c71d8' -gravity center -pointsize 40 \
    -fill white -annotate 0 'Garden beds' attachments/garden.png
magick -size 480x480 plasma:wheat-sienna -gravity center -pointsize 36 \
    -fill white -annotate 0 'Sourdough' attachments/sourdough.jpg
magick -size 3000x400 gradient:'#e66100-#813d9c' -gravity center -pointsize 60 \
    -fill white -annotate 0 'A panorama much wider than the column' attachments/panorama.png
magick -size 595x842 xc:white -gravity north -pointsize 28 -fill black \
    -annotate +0+80 'Router manual (sample PDF)' attachments/router-manual.pdf

cat > Home.md <<'EOF'
# Home

Start here. This vault exercises Burrow's links.

## Projects
- [[Garden plan]]: the veg patch (also reachable by its aliases: [[GP]] and [[Veg patch|the patch]])
- [[Projects/Home server]] and its [[Home server#Backups|backup section]]
- [[Weekly review]] is linked from eight notes; rename it to test rewriting.

## Recipes
- [[Sourdough#Feeding the starter]] scrolls to a heading.
- [[Sourdough#^starter-ratio]] is a block reference: plain text in v1, but renaming Sourdough still updates it.
- [Pancakes](Recipes/Pancakes.md) is a Markdown link.
- [Pizza dough](<Recipes/Pizza dough.md>) uses angle brackets.

## Not written yet
- [[Someday maybe]] doesn't exist: click it to create it.
- [[Travel/Ideas/Hokkaido]] creates the folders too.

## Outside Burrow
- Web: https://gnome.org and [the GNOME website](https://www.gnome.org/)
- PDF: [router manual](attachments/router-manual.pdf)

Links in code stay plain: `[[Not a link]]`

```
[[Also not a link]]
```
EOF

cat > "Projects/Garden plan.md" <<'EOF'
---
aliases: [GP, Veg patch]
tags: [garden, outdoors]
related: "[[Weekly review]]"
---
# Garden plan

Beds go along the north fence. See [[Images]] for the photo.

## Spring
Sow peas and broad beans. Ask about compost in [[Journal/2026-11-16]]. #todo/garden

## Summer
Tomatoes, basil, zucchini. Water every morning.

Back to [[Home]].
EOF

cat > "Projects/Home server.md" <<'EOF'
# Home server

Runs on the old ThinkPad. Manual: [PDF](../attachments/router-manual.pdf).

## Services
- Jellyfin, Syncthing, a Burrow vault backup. #homelab

## Backups
Nightly snapshots, weekly offsite. Reviewed in [[Weekly review]].

- [ ] Configure restic backups #todo

## Network
See [[Home]] and the [[Garden plan#Summer|summer plan]] for the sprinkler timer.
EOF

cat > "Weekly review.md" <<'EOF'
# Weekly review

- Check [[Garden plan]] #todo
- Check [[Home server#Backups]]
- Plan meals from [[Sourdough]] and [[Pancakes]]
EOF

cat > Recipes/Sourdough.md <<'EOF'
# Sourdough

## Feeding the starter
One part starter, one part flour, one part water. ^starter-ratio

Feed it twice a day at room temperature.

## Bake day
Mix, stretch and fold, shape, cold proof overnight, bake at 250 °C.

![[sourdough.jpg]]

Part of the [[Weekly review]]. #recipes #baking
EOF

cat > Recipes/Pancakes.md <<'EOF'
# Pancakes

Flour, milk, eggs, a pinch of salt. Leftover starter from [[Sourdough]] works too.

On the menu in [[Weekly review]].

#recipes
EOF

cat > "Recipes/Pizza dough.md" <<'EOF'
# Pizza dough

Uses the [[Sourdough#Feeding the starter|starter]]. Friday nights, see [[Journal/2026-11-17]].
EOF

cat > "Travel/Packing list.md" <<'EOF'
# Packing list

- Passport, chargers, [[Japan 2027|itinerary]]
- Snacks from [[Recipes/Pancakes]]
- [ ] Buy a rail pass #todo #travel
EOF

cat > "Travel/Japan 2027.md" <<'EOF'
# Japan 2027

Tokyo, Kyoto, maybe [[Travel/Ideas/Hokkaido]]. Pack with the [[Packing list]].

Flagged in the [[Weekly review]]. #travel
EOF

cat > Journal/2026-11-16.md <<'EOF'
# 2026-11-16

Turned the compost for the [[Garden plan|garden]]. Fed the [[Sourdough|starter]].
Did the [[Weekly review]].
EOF

cat > Journal/2026-11-17.md <<'EOF'
# 2026-11-17

Pizza night: [[Pizza dough]]. Server rebooted, see [[Home server]].
Back to the [[Weekly review]] tomorrow.
EOF

cat > Images.md <<'EOF'
# Images

A local image:

![Garden beds](attachments/garden.png)

An embed by name:

![[sourdough.jpg]]

A wide image (narrow the window):

![Panorama](attachments/panorama.png)

A missing image:

![Old photo](attachments/missing.png)

A remote image:

![Cat](https://example.com/cat.png)

A note embed (shows the missing placeholder in v1):

![[Home]]
EOF

# Every property type, a value that doesn't fit its stored type, values Burrow
# can't edit, and comments that must survive edits (PROP-01 to PROP-06).
mkdir -p .burrow
cat > .burrow/types.json <<'EOF'
{"types": {"reviewed": "date", "owner": "text", "starts": "date", "call": "datetime"}}
EOF

cat > Properties.md <<'EOF'
---
# Comments in front matter stay where they are.
status: In progress
tags: [homelab, linux]
aliases:
  - Property tour
  - Every type
rating: 4.5
due: 2026-11-14
meeting: 2026-11-14T09:30
ordered parts: true
shipped: false
parts: [SSD, RAM, "Power supply"] # a trailing comment
reviewed: next week
owner: 42
notes:
empty list: []
address:
  street: 1 Hall Cupboard
  city: Burrowville
summary: |
  Two lines
  of text
a long value: This value is long enough that it has to wrap onto a second line instead of widening the note header past its column.
related: "[[Weekly review]]"
see:
  - "[[Missing note]]"
  - "[[Garden plan|the garden]]"
starts:
call: 2026-11-14T16:45:30
---
# Properties

Every property type, as the block shows it. **Reviewed** doesn't match its
stored type, and **Address** and **Summary** are read-only. **Related** and
**See** hold links: [[Missing note]] doesn't exist yet. **Starts** is an empty
date, and **Call** is a date-time with seconds.
EOF

cat > "Broken properties.md" <<'EOF'
---
status: [in progress
tags: homelab
---
# Broken properties

This front matter isn't valid YAML, so it stays visible as text.
EOF

if command -v git > /dev/null; then
    git init -q
    git add -A
    git -c user.name=Burrow -c user.email=burrow@localhost commit -qm "Sample vault"
fi
echo "Wrote the sample vault to $dir"
