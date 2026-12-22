#!/bin/sh
# The sidebar's behaviour (NAV-01, NAV-02, NAV-03, NOTE-06, WIN-01, WIN-05),
# driven the way a person does it: real clicks, keys and drags through
# app.sh on copies of the sample vault tools/xvfb/vaults/Notes, in a
# 1000 x 760 window. Prints one PASS or FAIL line per check and a total;
# what a check reads (window titles, state.json, the vault's files) is in
# shots/sidebar-*.out. The menus, the tag filter and the empty vault are
# also screenshots (shots/sidebar-*.png) for a person to look at: D1, D2,
# D5, the Menu key's and Shift+F10's menus, and E5.
# Usage: tools/xvfb/sidebar-check.sh
. "$(dirname "$0")/common.sh"
VAULT=tools/xvfb/vaults/Notes
PASS=0
FAIL=0

# run NAME ACTIONS [VAULT]: one app run, its output in shots/sidebar-NAME.out.
run() {
  if ! tools/xvfb/app.sh "sidebar-$1" "size 1000,760; wait 1; $2" "${3:-$VAULT}" \
    > "shots/sidebar-$1.out" 2>&1; then
    echo "FAIL sidebar-$1: the run failed (shots/sidebar-$1.out)"
    FAIL=$((FAIL + 1))
  fi
}

# at NAME MARK: what run NAME printed after "sh echo @MARK", up to the next mark.
at() { awk -v m="@$2" '$0 == m { on = 1; next } /^@/ || /^log: / { on = 0 } on' "shots/sidebar-$1.out"; }

# titles: the window titles in a `list`'s output, one per line, sorted.
titles() { sed -n 's/^window [0-9]*: \(.*\) Window [0-9]*  .*/\1/p' | sort; }

# check LABEL WANT GOT
check() {
  if [ "$2" = "$3" ]; then
    echo "PASS $1"
    PASS=$((PASS + 1))
  else
    echo "FAIL $1: want [$2], got [$3]" | tr '\n' ' '
    echo
    FAIL=$((FAIL + 1))
  fi
}

# has TEXT: 1 if stdin has a line that is TEXT (spaces trimmed), else 0.
has() { sed 's/^ *//; s/ *$//' | grep -qxF -- "$1" && echo 1 || echo 0; }

# open NAME: 1 if a `state`'s output lists the folder NAME (its "expanded"),
# else 0.
open() { sed 's/^ *//' | grep -qxE -- "\"$1\",?" && echo 1 || echo 0; }

# Rows (window coordinates) at the start, with Homelab open: Homelab 75,
# Home server setup 113, NAS 151, Network notes 189, Journal 227, Recipes
# 265, Work 303, Book recommendations 341, Gift ideas 379, Shopping list
# 417; the empty strip above the Tags heading at 450, the first tag at 512.
# A click on a note, and Enter on one, move the focus to the note; two
# clicks on Homelab (it closes and opens again) give it back to the tree,
# on Homelab's row.
REFOCUS="click 90,75; wait 1; click 90,75; wait 1"

# Clicks (NAV-01, WIN-01): a click opens a note and opens or closes a
# folder; a double click opens a folder once and a note once; a middle
# click and Ctrl+click open the note in a new window.
run clicks "click 100,151; wait 1; sh echo @click; list;
  dclick 90,227; wait 1; dclick 120,265; wait 1; sh echo @dclick; list;
  mclick 120,303; wait 2; sh echo @mclick; list; win 2; key ctrl+w; wait 1; win 1;
  ctrlclick 120,189; wait 2; sh echo @ctrlclick; list; win 2; key ctrl+w; wait 1; win 1;
  click 90,227; wait 1; click 100,265; wait 1; sh echo @click-folder; list"
check "a click opens a note" "NAS" "$(at clicks click | titles)"
# Journal opened once: its first note is the next row.
check "a double click opens a folder, and one on a note opens it" \
  "2026-W44 review" "$(at clicks dclick | titles)"
check "a middle click opens the note in a new window" \
  "$(printf '2026-W44 review\n2026-W45 review')" "$(at clicks mclick | titles)"
check "Ctrl+click opens the note in a new window" \
  "$(printf '2026-W44 review\nNetwork notes')" "$(at clicks ctrlclick | titles)"
# Journal closed: Recipes is the next row, and a click on a folder opens nothing.
check "a click closes an open folder" "2026-W44 review" "$(at clicks click-folder | titles)"

# Keys (NAV-03): Up and Down move, Enter opens a folder or a note,
# Shift+Enter opens a note in a new window, F2 renames a folder in place
# and a note through its title, Delete trashes.
# With Journal and Work open: Homelab 0, its notes 1-3, Journal 4, its notes
# 5-6, Recipes 7, Work 8, Clients 9, Planning 10, Wide table 11, Book
# recommendations 12, Gift ideas 13, Shopping list 14.
run keys "click 90,227; wait 1; key Down Down Down Down; key Return; wait 1;
  key Down Down; key Return; wait 1; sh echo @enter; list;
  $REFOCUS; key Down Down Down Down Down Down Down Down Down Down Down; key shift+Return; wait 2;
  sh echo @shift-enter; list; win 2; key ctrl+w; wait 1; win 1;
  $REFOCUS; key Down Down Down Down Down Down Down Down Down; key F2; wait 1; key ctrl+a; type Customers; key Return; wait 2;
  sh echo @f2-folder; sh ls Work;
  $REFOCUS; key Down Down Down Down Down Down Down Down Down Down; key F2; wait 1; key ctrl+a; type Plan B; key Return; wait 2;
  sh echo @f2-note; sh ls Work; list;
  $REFOCUS; key Down Down Down Down Down Down Down Down Down Down Down Down Down; key Delete; wait 8;
  sh echo @delete; sh ls; wshot sidebar-keys"
check "Enter opens a folder, and a note" "Planning" "$(at keys enter | titles)"
check "Shift+Enter opens the note in a new window" \
  "$(printf 'Planning\nWide table')" "$(at keys shift-enter | titles)"
check "F2 on a folder renames it in place" \
  "$(printf 'Customers\nPlanning.md\nWide table.md')" "$(at keys f2-folder)"
check "F2 on a note renames it through its title" \
  "$(printf 'Customers\nPlan B.md\nWide table.md')" "$(at keys f2-note | grep -v '^window')"
check "Delete trashes the selected note" \
  "$(printf 'Book recommendations.md\nHomelab\nJournal\nRecipes\nShopping list.md\nWork')" \
  "$(at keys delete)"

# The Tags section (NAV-01, NAV-06): Down from the tree's last row, and Tab
# in the tree, reach the first tag; Enter on a tag opens its filter
# (screenshots: #homelab's filter, then #recipes').
run tags "$REFOCUS; key Down Down Down Down Down Down Down Down Down Down; key Return; wait 1;
  wshot sidebar-tag-down; key Escape; wait 1;
  $REFOCUS; key Tab; key Down; key Return; wait 1; wshot sidebar-tag-tab"

# Drag and drop (NOTE-06), each from the start: onto a folder, onto the
# empty space (the vault root), a folder onto a folder, onto a note (its
# folder), and a folder onto its own note (refused).
run drag-folder "drag 100,379 90,227; wait 2; sh echo @ls; sh ls Journal"
check "a note dropped on a folder moves into it" \
  "$(printf '2026-W44 review.md\n2026-W45 review.md\nGift ideas.md')" "$(at drag-folder ls)"
run drag-root "drag 120,151 140,450; wait 2; sh echo @ls; sh ls"
check "a note dropped on the empty space moves to the root" 1 "$(at drag-root ls | has 'NAS.md')"
run drag-folder-folder "drag 90,265 80,303; wait 2; sh echo @ls; sh ls Work"
check "a folder dropped on a folder moves into it" 1 "$(at drag-folder-folder ls | has 'Recipes')"
run drag-note "drag 120,113 120,341; wait 2; sh echo @ls; sh ls"
check "a note dropped on a note moves into its folder" 1 "$(at drag-note ls | has 'Home server setup.md')"
run drag-refused "drag 90,75 120,151; wait 2; sh echo @ls; sh ls; sh ls Homelab"
check "a folder dropped on its own note stays" \
  "$(printf 'Book recommendations.md\nGift ideas.md\nHomelab\nJournal\nRecipes\nShopping list.md\nWork\nHome server setup.md\nNAS.md\nNetwork notes.md')" \
  "$(at drag-refused ls)"

# Context menus (NAV-02): a note's (D1), the root's (D5) and a folder's
# (D2), by right click; the Menu key and Shift+F10 open the selected row's
# (screenshots). Menu items are clicked: the root's menu opens with its
# first item lit, so Down would skip it.
run menus "rclick 100,151; wait 1; shot sidebar-d1; key Escape; wait 1;
  rclick 140,450; wait 1; shot sidebar-d5; click 166,518; wait 1; type RootMade; key Return; wait 2;
  sh echo @root; sh ls;
  rclick 90,227; wait 1; shot sidebar-d2; click 117,312; wait 1; type Made; key Return; wait 2;
  sh echo @folder; sh ls Journal;
  $REFOCUS; key Down Down; key Menu; wait 1; shot sidebar-menu-key; key Escape; wait 1;
  key shift+F10; wait 1; shot sidebar-shift-f10; key Escape"
check "the root's menu makes a folder at the root" 1 "$(at menus root | has 'RootMade')"
check "a folder's menu makes a folder in it" 1 "$(at menus folder | has 'Made')"

# The empty vault (WIN-05, E5).
mkdir -p shots/sidebar-empty-vault
run empty "wshot sidebar-e5" shots/sidebar-empty-vault

echo "SIDEBAR $PASS PASS, $FAIL FAIL"
[ "$FAIL" -eq 0 ]
