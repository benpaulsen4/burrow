"""Builds every v1 board for the Burrow mockup canvas.

Run: python3 -I gen/boards.py <project dir>
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
import components as C  # noqa: E402
from components import ic  # noqa: E402

OUT = sys.argv[1]
BOARDS = []  # (file, title, page, x, y, w, h)


def emit(name, title, page, x, y, w, h, root):
    with open(os.path.join(OUT, name), "w") as f:
        f.write(C.doc(title, w, h, root))
    BOARDS.append((name, title, page, x, y, w, h))


def tree_with(**kw):
    extra = kw.pop("extra_root", None)
    if extra:
        orig = C.TREE
        C.TREE = orig[:6] + [("note", extra)] + orig[6:]
        out = C.tree(**kw)
        C.TREE = orig
        return out
    return C.tree(**kw)


DW, DH = 1200, 880
NW, NH = 360, 720
GAP_X = DW + 80


def row_y(i):
    # 300 px for the row title above each row, 120 between rows
    return i * (DH + 120 + 300)


# ------------------------------------------------------------------ popovers

ADD_POP = (
    '<div class="pop" style="top: calc(100% + 10px); left: -6px; width: 300px;">'
    '<div style="padding: 6px 6px 8px;"><label class="entry focus">'
    '<input type="text" value="Priority" aria-label="Property name"></label></div>'
    '<div class="ph">Type</div>'
    f'<button class="mi">{ic("text")}Text</button>'
    f'<button class="mi">{ic("listb")}List</button>'
    f'<button class="mi on">{ic("number")}Number<span class="acc">{ic("check", 16, 1.8)}</span></button>'
    f'<button class="mi">{ic("checksq")}Checkbox</button>'
    f'<button class="mi">{ic("calendar")}Date</button>'
    f'<button class="mi">{ic("clock")}Date &amp; Time</button>'
    '<div class="sep"></div>'
    '<div style="display: flex; justify-content: flex-end; padding: 4px 6px 6px;"><button class="btn sugg">Add</button></div>'
    '</div>')


def cal_pop():
    weeks = [[(26, 1), (27, 1), (28, 1), (29, 1), (30, 1), (31, 1), (1, 0)]]
    d = 2
    for _ in range(4):
        weeks.append([(d + i, 0) for i in range(7)])
        d += 7
    weeks.append([(30, 0), (1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1)])
    rows = []
    for wk in weeks:
        cells = []
        for day, other in wk:
            cls = "o" if other else ("pick" if day == 14 else ("today" if day == 7 else ""))
            cells.append(f'<td class="{cls}"><span>{day}</span></td>')
        rows.append("<tr>" + "".join(cells) + "</tr>")
    head = "".join(f"<th>{d}</th>" for d in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"])
    return ('<div class="pop" style="top: calc(100% + 10px); left: -14px; width: 300px; padding: 10px;">'
            f'<div style="display: flex; align-items: center;"><button class="ib" aria-label="Previous month">{ic("chevl", 16, 1.8)}</button>'
            '<b style="flex: 1; text-align: center; font-size: 15px;">November 2026</b>'
            f'<button class="ib" aria-label="Next month">{ic("chevr", 16, 1.8)}</button></div>'
            f'<table class="cal"><thead><tr>{head}</tr></thead><tbody>{"".join(rows)}</tbody></table>'
            '<div style="display: flex; justify-content: space-between; padding: 8px 2px 0;">'
            '<button class="btn flat">Clear</button><button class="btn">Today</button></div></div>')


WIKI_POP = (
    '<div class="pop" style="top: 30px; left: -24px; width: 330px;">'
    '<a class="res sel" href="#"><b><span class="m">Net</span>work notes</b><span>Homelab</span></a>'
    '<a class="res" href="#"><b><span class="m">Net</span>work printer</b><span>Work</span></a>'
    '<a class="res" href="#"><b><span class="m">Net</span>flix watchlist</b><span>Notes</span></a>'
    '<div class="sep"></div>'
    f'<button class="mi">{ic("plus", 16, 1.8)}Create note “Net”</button>'
    '<div style="display: flex; gap: 14px; padding: 8px 10px 4px; font-size: 12.5px;" class="dim">'
    '<span><span class="kbd">↑↓</span> Choose</span><span><span class="kbd">Enter</span> Link</span><span><span class="kbd">|</span> Add alias</span></div>'
    '</div>')

WIKI_TYPING = ('<div class="p">Restic needs the SFTP key described in <span class="syn">[[</span>Net'
               f'<span class="anch"><span class="caret"></span>{WIKI_POP}</span><span class="syn">]]</span></div>')


def ctx_menu(items):
    out = ['<div class="pop" style="top: calc(100% + 6px); left: 60px; width: max-content; min-width: 240px; --ax: 30px;">']
    for it in items:
        if it == "-":
            out.append('<div class="sep"></div>')
        else:
            label, acc = it if isinstance(it, tuple) else (it, "")
            out.append(f'<button class="mi">{label}<span class="acc">{acc}</span></button>')
    out.append("</div>")
    return "".join(out)


NOTE_MENU = ctx_menu([("Open in New Window", "Shift+Enter"), "Copy Link", "-", ("Rename…", "F2"), "Move To…",
                      "Show in Files", "-", ("Move to Trash", "Delete")])
FOLDER_MENU = ctx_menu(["New Note", "New Folder", "-", ("Rename…", "F2"), "Move To…", "Show in Files", "-",
                        ("Move to Trash", "Delete")])

VAULT_POP = (
    '<div class="pop" style="top: calc(100% + 10px); left: 0; width: 310px; --ax: 110px;">'
    '<div class="ph">Vaults</div>'
    f'<button class="mi" style="height: 50px;"><span style="flex: 1;"><b style="display: block; font-weight: 600;">Notes</b><span class="dim" style="font-size: 13px;">~/Documents/Notes</span></span>{ic("check", 16, 1.8)}</button>'
    '<button class="mi" style="height: 50px;"><span><b style="display: block; font-weight: 600;">Work wiki</b><span class="dim" style="font-size: 13px;">~/Work/wiki</span></span></button>'
    '<button class="mi" style="height: 50px;"><span><b style="display: block; font-weight: 600;">Personal</b><span class="dim" style="font-size: 13px;">~/Obsidian/Personal</span></span></button>'
    '<div class="sep"></div>'
    '<button class="mi">Open Folder as Vault…</button>'
    '<button class="mi">New Vault…</button>'
    '<div class="sep"></div>'
    '<button class="mi">Show in Files</button>'
    '</div>')


def std_main(theme="light", body=None, header=None, extra="", banner=""):
    body = body if body is not None else C.note_body()
    header = header if header is not None else C.editor_header()
    return C.main_col(header, C.article(body), extra=extra, banner=banner)


def board_desktop(name, title, page, col, row, theme="light", sidebar=None, main=None, extra=""):
    sb = sidebar if sidebar is not None else C.sidebar(C.tree())
    mn = main if main is not None else std_main(theme)
    emit(name, title, page, col * GAP_X, row_y(row), DW, DH, C.desktop(theme, sb, mn, extra))


# ================================================================== A. main window
board_desktop("A1-Main-light.dc.html", "A1 Main window · light", "v1", 0, 0,
              main=std_main(body=C.note_body(cursor_bold=True)))
board_desktop("A2-Main-dark.dc.html", "A2 Main window · dark", "v1", 1, 0, theme="dark",
              main=std_main(body=C.note_body(cursor_bold=True)))

new_note_body = (
    '<h1 class="ttl auto">Groceries for Saturday</h1>'
    '<p>Groceries for Saturday</p>'
    '<ul class="bul"><li>Oat milk</li><li>Coffee beans</li><li>Picture hooks<span class="caret" style="margin-left: 1px;"></span></li></ul>')
board_desktop("A3-New-note.dc.html", "A3 New note · title follows first line", "v1", 2, 0,
              sidebar=C.sidebar(tree_with(selected="Groceries for Saturday", extra_root="Groceries for Saturday")),
              main=C.main_col(C.editor_header(folder="Notes", backlinks=None), C.article(new_note_body)))

# ================================================================== B. editing
board_desktop("B1-Add-property.dc.html", "B1 Properties · add a property", "v1", 0, 1,
              main=std_main(body=C.note_body(props=C.props_block(add_on=True, add_pop=ADD_POP))))
board_desktop("B2-Date-picker.dc.html", "B2 Properties · date picker", "v1", 1, 1,
              main=std_main(body=C.note_body(props=C.props_block(due_on=True, due_pop=cal_pop()))))
board_desktop("B3-Wikilink-autocomplete.dc.html", "B3 Wikilink autocomplete", "v1", 2, 1,
              main=std_main(body=C.note_body(wikilink_typing=WIKI_TYPING)))
board_desktop("B4-Backlinks.dc.html", "B4 Backlinks popover", "v1", 3, 1,
              main=std_main(header=C.editor_header(bl_on=True, bl_pop=C.backlinks_pop())))

def slash_item(icon, label, hint="", on=False):
    return f'<button class="mi{" on" if on else ""}">{ic(icon)}{label}<span class="acc">{hint}</span></button>'


SLASH_POP = (
    '<div class="pop" style="top: 30px; left: -14px; width: 300px;">'
    '<div class="ph">Text</div>'
    + slash_item("heading", "Heading", "#")
    + slash_item("listb", "Bulleted List", "-")
    + slash_item("number", "Numbered List", "1.")
    + slash_item("checksq", "Task List", "[ ]")
    + slash_item("quote", "Quote", "&gt;")
    + '<div class="sep"></div><div class="ph">Blocks</div>'
    + slash_item("table", "Table", "", on=True)
    + slash_item("warn", "Callout")
    + slash_item("code", "Code Block", "```")
    + slash_item("divider", "Divider", "---")
    + slash_item("image", "Image…")
    + '<div style="display: flex; gap: 14px; padding: 8px 10px 4px; font-size: 12.5px;" class="dim">'
    '<span><span class="kbd">↑↓</span> Choose</span><span><span class="kbd">Enter</span> Insert</span><span>Type to filter</span></div>'
    '</div>')
SLASH_LINE = f'<div class="p"><span class="anch">/<span class="caret" style="margin-left: 1px;"></span>{SLASH_POP}</span></div>'
board_desktop("B5-Insert-menu.dc.html", "B5 Insert menu (type / on an empty line)", "v1", 4, 1,
              main=std_main(body=C.note_body(wikilink_typing=SLASH_LINE)))

NB = "&nbsp;"
TABLE_RAW = (
    '<div class="anch" style="display: block; margin: 0 0 14px;">'
    '<div class="mono" style="line-height: 1.75; color: var(--fg);">'
    f'| <span style="background: var(--sel-text); border-radius: 2px;">Column 1</span><span class="caret"></span> | Column 2 | Column 3 |<br>'
    f'|{"-" * 10}|{"-" * 10}|{"-" * 10}|<br>'
    f'|{NB * 10}|{NB * 10}|{NB * 10}|</div>'
    '<div class="pop" style="top: calc(100% + 8px); left: -6px; padding: 8px 12px; --ax: 30px;">'
    '<div style="display: flex; gap: 14px; font-size: 12.5px; white-space: nowrap;" class="dim">'
    '<span><span class="kbd">Tab</span> Next cell</span><span><span class="kbd">Shift+Tab</span> Previous</span>'
    '<span><span class="kbd">Enter</span> New row</span><span><span class="kbd">Ctrl+Shift+Enter</span> New column</span>'
    '<span><span class="kbd">Esc</span> Done</span></div></div></div>')
board_desktop("B6-New-table.dc.html", "B6 New table · editing with keyboard helpers", "v1", 5, 1,
              main=std_main(body=C.note_body(wikilink_typing=TABLE_RAW)))

def ctype(icon, label, var, on=False, desc=""):
    return (f'<button class="mi{" on" if on else ""}" style="height: 44px;">{ic(icon, 16, 1.6, f"var({var})")}'
            f'<span><b style="display: block; font-weight: 500;">{label}</b></span><span class="acc">{desc}</span></button>')


CTYPE_POP = (
    '<div class="pop" style="top: calc(100% + 10px); left: -12px; width: max-content; min-width: 300px;">'
    '<div class="ph">Callout Type</div>'
    + ctype("info", "Note", "--c-note-fg", on=True, desc="also info")
    + ctype("bulb", "Tip", "--c-tip-fg", desc="also success")
    + ctype("warn", "Warning", "--c-warn-fg")
    + ctype("danger", "Danger", "--c-danger-fg", desc="also error")
    + '<div style="display: flex; gap: 14px; padding: 8px 10px 4px; font-size: 12.5px; white-space: nowrap;" class="dim">'
    '<span><span class="kbd">↑↓</span> Choose</span><span><span class="kbd">Enter</span> Apply</span><span><span class="kbd">Esc</span> Keep Note</span></div>'
    '</div>')
NEW_CALLOUT = (
    '<div class="callout note"><div class="ch"><span class="syn">&gt; [!note]&nbsp;</span>'
    f'<span class="anch"><span style="background: var(--sel-text); border-radius: 2px;">Note</span><span class="caret"></span>{CTYPE_POP}</span></div>'
    '<p><span class="syn">&gt;&nbsp;</span></p></div>')
board_desktop("B7-New-callout.dc.html", "B7 New callout · choose a type", "v1", 6, 1,
              main=std_main(body=C.note_body(wikilink_typing=NEW_CALLOUT)))

# ================================================================== C. finding notes
qs = (
    '<div class="backdrop"></div>'
    '<div class="dialog" role="dialog" aria-label="Go to note" style="left: 320px; top: 96px; width: 560px;">'
    '<div style="padding: 12px;">'
    f'<label class="entry focus" style="height: 42px;">{ic("search", 16, 1.6)}<input type="text" value="hom" aria-label="Note name"></label></div>'
    '<div style="padding: 0 8px 8px;">'
    '<a class="res sel" href="#"><b><span class="m">Hom</span>e server setup</b><span>Homelab</span></a>'
    '<a class="res" href="#"><b><span class="m">Hom</span>e insurance renewal</b><span>Notes</span></a>'
    '<a class="res" href="#"><b><span class="m">Hom</span>emade pasta</b><span>Recipes</span></a>'
    '<a class="res" href="#"><b><span class="m">Hom</span>elab budget</b><span>Homelab</span></a>'
    '<div class="sep"></div>'
    f'<button class="mi">{ic("plus", 16, 1.8)}Create note “hom”<span class="acc">Ctrl+Enter</span></button></div>'
    '<div style="display: flex; gap: 18px; padding: 10px 18px; border-top: 1px solid var(--border); font-size: 12.5px;" class="dim">'
    '<span><span class="kbd">↑↓</span> Choose</span><span><span class="kbd">Enter</span> Open</span>'
    '<span><span class="kbd">Shift+Enter</span> Open in new window</span><span><span class="kbd">Esc</span> Close</span></div>'
    '</div>')
board_desktop("C1-Quick-switcher.dc.html", "C1 Quick switcher (Ctrl+O)", "v1", 0, 2, extra=qs)


def search_side(term="restic", results=True, narrow=False):
    hdr = C.sidebar_header(search_on=True, narrow=narrow)
    entry = (f'<div style="padding: 4px 10px 8px;"><label class="entry focus">{ic("search", 15, 1.6)}'
             f'<input type="search" value="{term}" aria-label="Search notes">'
             f'<button class="ib" style="width: 24px; height: 24px;" aria-label="Clear search">{ic("close", 12, 2)}</button></label></div>')
    if not results:
        body = (f'<div class="status" style="padding-top: 80px;">{ic("search", 56, 1.2, "var(--faint)")}'
                f'<h2 style="font-size: 20px;">No Results</h2><p>No notes contain “{term}”.</p></div>')
        return C.sidebar(entry + body, width=NW if narrow else 272, header=hdr)
    hit = lambda t: t.replace("restic", '<mark class="hit">restic</mark>')
    body = ('<div class="dim" style="font-size: 13px; padding: 2px 18px 6px;">4 results in 2 notes</div>'
            '<div style="padding: 0 8px;">'
            f'<div style="display: flex; align-items: center; gap: 8px; padding: 8px 10px 2px; font-weight: 700; font-size: 14px;">{ic("doc")}Home server setup<span class="dim" style="font-weight: 400; font-size: 12.5px; margin-left: auto;">Homelab</span></div>'
            f'<a class="res sel" href="#" style="padding-left: 34px;"><span style="margin: 0;">{hit("Configure restic backups #todo")}</span></a>'
            f'<a class="res" href="#" style="padding-left: 34px;"><span style="margin: 0;">{hit("Nightly restic snapshots go to the NAS over SFTP.")}</span></a>'
            f'<a class="res" href="#" style="padding-left: 34px;"><span style="margin: 0;" class="mono">{hit("restic -r sftp:nas:/backups/…")}</span></a>'
            f'<div style="display: flex; align-items: center; gap: 8px; padding: 12px 10px 2px; font-weight: 700; font-size: 14px;">{ic("doc")}NAS<span class="dim" style="font-weight: 400; font-size: 12.5px; margin-left: auto;">Homelab</span></div>'
            f'<a class="res" href="#" style="padding-left: 34px;"><span style="margin: 0;">{hit("Nightly restic target for Home server setup.")}</span></a>'
            '</div>')
    return C.sidebar(entry + body, width=NW if narrow else 272, header=hdr)


board_desktop("C2-Search.dc.html", "C2 Search (Ctrl+Shift+F)", "v1", 1, 2, sidebar=search_side(),
              main=std_main(body=C.note_body(search="restic")))

tag_side = C.sidebar(
    f'<div style="display: flex; align-items: center; gap: 4px; padding: 2px 8px 6px;"><button class="ib" aria-label="Back to all notes">{ic("back", 16, 1.6)}</button>'
    '<span class="tag" style="font-size: 15px;">#todo</span><span class="dim" style="margin-left: auto; font-size: 13px; padding-right: 8px;">5 notes</span></div>'
    '<div style="padding: 0 8px; display: flex; flex-direction: column; gap: 2px;">'
    '<a class="res sel" href="#"><b>Home server setup</b><span>Configure restic backups <span class="tag" style="font-size: 12.5px; line-height: 20px;">#todo</span></span></a>'
    '<a class="res" href="#"><b>Gift ideas</b><span>Order the boots before the 20th <span class="tag" style="font-size: 12.5px; line-height: 20px;">#todo</span></span></a>'
    '<a class="res" href="#"><b>2026-W44 review</b><span>Book the dentist <span class="tag" style="font-size: 12.5px; line-height: 20px;">#todo</span></span></a>'
    '<a class="res" href="#"><b>Network notes</b><span>Give the printer a static IP <span class="tag" style="font-size: 12.5px; line-height: 20px;">#todo</span></span></a>'
    '<a class="res" href="#"><b>Shopping list</b><span>Bin bags <span class="tag" style="font-size: 12.5px; line-height: 20px;">#todo</span></span></a>'
    '</div>')
board_desktop("C3-Tag-filter.dc.html", "C3 Tag filter (click a tag)", "v1", 2, 2, sidebar=tag_side)
board_desktop("C4-No-results.dc.html", "C4 Search · no results", "v1", 3, 2,
              sidebar=search_side("kubernetes", results=False))

# ================================================================== D. organising
board_desktop("D1-Note-menu.dc.html", "D1 Note context menu", "v1", 0, 3,
              sidebar=C.sidebar(C.tree(ctx="Gift ideas", ctx_pop=NOTE_MENU)))
board_desktop("D2-Folder-menu.dc.html", "D2 Folder context menu", "v1", 1, 3,
              sidebar=C.sidebar(C.tree(ctx="Recipes", ctx_pop=FOLDER_MENU)))
board_desktop("D3-Vault-switcher.dc.html", "D3 Vault switcher", "v1", 2, 3,
              sidebar=C.sidebar(C.tree(), header=C.sidebar_header(vault_on=True, vault_pop=VAULT_POP)))
board_desktop("D4-Main-menu.dc.html", "D4 Main menu", "v1", 3, 3,
              main=std_main(header=C.editor_header(menu_on=True, menu_pop=C.MAIN_MENU)))

ROOT_MENU = ('<div class="pop" style="top: 34px; left: 70px; width: max-content; min-width: 220px;">'
             '<button class="mi">New Note<span class="acc">Ctrl+N</span></button>'
             '<button class="mi">New Folder</button>'
             '<div class="sep"></div><button class="mi">Show in Files</button></div>')
board_desktop("D5-Sidebar-menu.dc.html", "D5 Sidebar background menu (vault root)", "v1", 4, 3,
              sidebar=C.sidebar(C.tree() + f'<div style="position: relative; flex: 1;">{ROOT_MENU}</div>'))

# ================================================================== E. feedback and states
banner = ('<div class="banner error" role="alert"><span>This note was changed by another app while you were editing it.</span>'
          '<button class="btn flat">Keep Mine</button><button class="btn destr-fill">Reload</button></div>')
board_desktop("E1-Changed-on-disk.dc.html", "E1 Changed on disk", "v1", 0, 4,
              main=std_main(banner=banner))

renamed_body = C.note_body(title='Home server build<span class="caret" style="margin-left: 2px; height: 32px; vertical-align: -5px;"></span>')
toast_rename = ('<div class="toast" role="status">Updated links in 3 notes<button class="tb">Undo</button>'
                f'<button class="tx" aria-label="Dismiss">{ic("close", 12, 2)}</button></div>')
orig_tree = C.TREE
C.TREE = [("folder", "Homelab", True, ["Home server build", "NAS", "Network notes"])] + orig_tree[1:]
renamed_side = C.sidebar(C.tree(selected="Home server build"))
C.TREE = orig_tree
board_desktop("E2-Rename-toast.dc.html", "E2 Rename · links updated", "v1", 1, 4, sidebar=renamed_side,
              main=std_main(body=renamed_body, extra=toast_rename))

toast_trash = ('<div class="toast" role="status">“Gift ideas” moved to trash<button class="tb">Undo</button>'
               f'<button class="tx" aria-label="Dismiss">{ic("close", 12, 2)}</button></div>')
board_desktop("E3-Trash-toast.dc.html", "E3 Note moved to trash", "v1", 2, 4,
              sidebar=C.sidebar(C.tree(hide=("Gift ideas",))), main=std_main(extra=toast_trash))

alert = ('<div class="backdrop"></div>'
         '<div class="dialog" role="alertdialog" aria-label="Move Recipes to trash" style="left: 400px; top: 300px; width: 400px; padding: 28px 24px 24px; text-align: center;">'
         '<h2 style="margin: 0 0 10px; font-size: 20px; font-weight: 800;">Move “Recipes” to Trash?</h2>'
         '<p class="dim" style="margin: 0 0 24px; line-height: 1.5;">The folder and the 12 notes in it will be moved to the trash. You can restore them from Files.</p>'
         '<div style="display: flex; gap: 12px;"><button class="btn" style="flex: 1; height: 40px;">Cancel</button>'
         '<button class="btn destr" style="flex: 1; height: 40px;">Move to Trash</button></div></div>')
board_desktop("E4-Delete-folder.dc.html", "E4 Delete a folder with notes", "v1", 3, 4,
              sidebar=C.sidebar(C.tree(ctx="Recipes")), extra=alert)

empty_side = C.sidebar('<div class="dim" style="padding: 24px 18px; font-size: 14px; text-align: center;">No notes yet</div>')
empty_main = C.main_col(C.editor_header(folder="Notes", backlinks=None),
                        f'<div class="status" style="flex: 1;">{ic("page", 88, 1, "var(--faint)")}'
                        '<h2>No Notes Yet</h2><p>Notes are plain Markdown files in <span class="mono">~/Documents/Notes</span>.</p>'
                        '<button class="btn sugg big">New Note</button>'
                        '<p style="margin-top: 14px; font-size: 13.5px;">or press <span class="kbd">Ctrl</span> + <span class="kbd">N</span></p></div>')
board_desktop("E5-Empty-vault.dc.html", "E5 Empty vault", "v1", 4, 4, sidebar=empty_side, main=empty_main)

# ================================================================== F. settings and first run


def prefs(page):
    def sw(on):
        return f'<button class="sw{" on" if on else ""}" role="switch" aria-checked="{"true" if on else "false"}"><span></span></button>'

    def arow(title, sub, right, dimmed=False):
        st = ' style="opacity: .5;"' if dimmed else ""
        s = f"<span>{sub}</span>" if sub else ""
        return f'<div class="arow"{st}><div class="t"><b>{title}</b>{s}</div>{right}</div>'

    if page == "editor":
        groups = [
            ("Font", [arow("Use System Font", "Adwaita Sans 12", sw(True)),
                      arow("Editor Font", None, f'<span class="combo">Adwaita Sans 12 {ic("chevr", 14, 1.8)}</span>', dimmed=True)]),
            ("Layout", [arow("Line Width", "How wide the text column can grow", f'<span class="combo">Medium {ic("chevd", 14, 1.8)}</span>')]),
            ("Writing", [arow("Spell Check", None, sw(True)),
                         arow("Show Markdown Syntax", "Always show formatting marks such as ** and [[ ]]", sw(False))]),
        ]
    else:
        groups = [
            ("Location", [arow("~/Documents/Notes", "The folder this vault lives in", '<button class="btn">Show in Files</button>')]),
            ("New Notes", [arow("Create New Notes In", None, f'<span class="combo">Current Folder {ic("chevd", 14, 1.8)}</span>')]),
            ("Attachments", [arow("Attachment Folder", "Pasted and dropped files are saved here", f'<span class="combo mono">attachments {ic("chevr", 14, 1.8)}</span>')]),
            ("Compatibility", [arow("Use Obsidian Property Types", "Read and save property types in .obsidian/types.json", sw(True))]),
        ]
    body = "".join(f'<div class="grp"><h3>{t}</h3><div class="boxed">{"".join(rows)}</div></div>' for t, rows in groups)
    tabs = (f'<div class="vs"><button class="{"on" if page == "editor" else ""}">{ic("editor")}Editor</button>'
            f'<button class="{"on" if page == "vault" else ""}">{ic("vaulticon")}Vault</button></div>')
    return ('<div class="backdrop"></div>'
            '<div class="dialog" role="dialog" aria-label="Preferences" style="left: 270px; top: 80px; width: 660px; height: 700px; display: flex; flex-direction: column;">'
            f'<div class="hb" style="background: transparent; justify-content: center; position: relative;">{tabs}'
            f'<button class="close" style="position: absolute; right: 8px;" aria-label="Close">{C.ic("close", 12, 2.2)}</button></div>'
            f'<div style="padding: 18px 36px; overflow: hidden;">{body}</div></div>')


board_desktop("F1-Prefs-editor.dc.html", "F1 Preferences · Editor", "v1", 0, 5, extra=prefs("editor"))
board_desktop("F2-Prefs-vault.dc.html", "F2 Preferences · Vault", "v1", 1, 5, extra=prefs("vault"))

icon_svg = open(os.path.join(os.path.dirname(__file__), "..", "burrow-icon-interim.svg")).read()
icon_inner = icon_svg[icon_svg.index("<defs>"):icon_svg.rindex("</svg>")].replace('<rect width="128" height="128" fill="#fafafb"/>\n', "")
import re  # noqa: E402
icon_inner = re.sub(r"<(\w+)([^<>]*?)/>", r"<\1\2></\1>", icon_inner).replace('id="fur"', 'id="fr-fur"').replace('id="pink"', 'id="fr-pink"').replace("url(#fur)", "url(#fr-fur)").replace("url(#pink)", "url(#fr-pink)")
first = C.window("light", 720, 560,
                 '<div class="col" style="flex: 1; background: var(--win);">'
                 f'<div class="hb" style="background: transparent;"><span style="flex: 1;"></span><button class="close" aria-label="Close window">{ic("close", 12, 2.2)}</button></div>'
                 '<div class="status" style="flex: 1; padding-bottom: 48px;">'
                 f'<svg width="128" height="128" viewBox="0 0 128 128" role="img" aria-label="Burrow icon">{icon_inner}</svg>'
                 '<h2 style="font-size: 30px; margin-top: 14px;">Welcome to Burrow</h2>'
                 '<p style="font-size: 16px; max-width: 470px;">Plain Markdown notes in a folder you own. Start a new vault, or open an existing one, even from Obsidian.</p>'
                 '<div style="display: flex; flex-direction: column; gap: 12px;"><button class="btn sugg big">Create a Vault</button>'
                 '<button class="btn big">Open Existing Folder…</button></div></div></div>')
emit("F3-First-run.dc.html", "F3 First run", "v1", 2 * GAP_X, row_y(5), 720, 560, first)

# ================================================================== G. narrow
ny = row_y(6)


def narrow_note(theme):
    hdr = C.editor_header(narrow=True, center="Homelab")
    body = C.note_body(props=C.props_block(compact=True), narrow=True)
    return C.window(theme, NW, NH, C.main_col(hdr, C.article(body, narrow=True)))


emit("G1-Narrow-note-light.dc.html", "G1 Narrow · note", "v1", 0, ny, NW, NH, narrow_note("light"))
emit("G2-Narrow-note-dark.dc.html", "G2 Narrow · note · dark", "v1", 440, ny, NW, NH, narrow_note("dark"))
emit("G3-Narrow-sidebar.dc.html", "G3 Narrow · sidebar", "v1", 880, ny, NW, NH,
     C.window("light", NW, NH, C.sidebar(C.tree(), width=NW, header=C.sidebar_header(narrow=True))))
emit("G4-Narrow-search.dc.html", "G4 Narrow · search", "v1", 1320, ny, NW, NH,
     C.window("light", NW, NH, search_side(narrow=True)))
sheet = ('<div class="backdrop"></div><div class="sheet" role="dialog" aria-label="Backlinks"><div class="handle"></div>'
         '<div class="ph" style="padding: 8px 18px 6px; font-size: 14px;">Linked from 3 notes</div><div style="padding: 0 8px 20px;">'
         '<a class="bl" href="#"><b>NAS</b><span>Nightly restic target for <mark>Home server setup</mark>.</span><em>Homelab</em></a>'
         '<a class="bl" href="#"><b>Network notes</b><span>The <mark>Home server setup</mark> box lives on VLAN 20.</span><em>Homelab</em></a>'
         '<a class="bl" href="#"><b>2026-W44 review</b><span>Finish the <mark>Home server setup</mark> before December.</span><em>Journal</em></a>'
         '</div></div>')
emit("G5-Narrow-backlinks.dc.html", "G5 Narrow · backlinks sheet", "v1", 1760, ny, NW, NH,
     C.window("light", NW, NH, C.main_col(C.editor_header(narrow=True, center="Homelab", bl_on=True),
                                          C.article(C.note_body(props=C.props_block(compact=True), narrow=True, short=True), narrow=True)), sheet))

# ================================================================== R. editor reference
CARET = '<span class="caret"></span>'


def ref_rows():
    S = lambda t: f'<span class="syn">{t}</span>'
    return [
        ("Headings", "Only the heading under the cursor shows its #s.",
         '<h1 style="margin-top: 0;">Heading 1</h1><h2>Heading 2</h2><h3>Heading 3</h3>',
         f'<h2 style="margin-top: 0;">{S("## ")}Heading 2{CARET}</h2>'),
        ("Inline styles", "Bold, italic, strikethrough, ==highlight== and `code`. Only the span under the cursor reveals.",
         '<p>Some <b>bold</b>, <i>italic</i>, <span class="strike">struck</span>, <span class="hlt">highlighted</span> and <span class="ic">inline code</span>.</p>',
         f'<p>Some {S("**")}<b>bo{CARET}ld</b>{S("**")}, <i>italic</i>, <span class="strike">struck</span>, <span class="hlt">highlighted</span> and <span class="ic">inline code</span>.</p>'),
        ("Links", "Wikilink, wikilink with alias, unresolved wikilink (dimmed, dashed; clicking creates the note), web link.",
         '<p><a class="wl" href="#">Network notes</a> · <a class="wl" href="#">the network notes</a> · <a class="wl unres" href="#">Router manual</a> · <a class="lk" href="#">Podman docs</a></p>',
         f'<p>{S("[[Network notes|")}<a class="wl" href="#">the netw{CARET}ork notes</a>{S("]]")}</p><p>{S("[")}<a class="lk" href="#">Podman docs</a>{S("](https://docs.podman.io)")}</p>'),
        ("Tags", "No hidden syntax: tags stay pills with the cursor inside.",
         '<p><span class="tag">#homelab</span> <span class="tag">#todo/later</span></p>',
         f'<p><span class="tag">#home{CARET}lab</span> <span class="tag">#todo/later</span></p>'),
        ("Lists", "Bullets and numbers are drawn; the raw marker shows while the cursor is next to it.",
         '<ul class="bul" style="margin: 0;"><li>Router</li><li>Server</li></ul><ul class="bul sub"><li>Jellyfin</li><li>Syncthing</li></ul><ol class="num" style="margin-top: 10px;"><li>Back up</li><li>Update</li></ol>',
         f'<div style="display: flex; gap: 10px; min-height: 28px;">{S("-")}<span>{CARET}Router</span></div><ul class="bul"><li>Server</li></ul>'),
        ("Tasks", "The checkbox becomes the raw [ ] while the cursor is next to the marker.",
         f'<ul class="tasks"><li>{C.checkbox("Done task", True)}<span class="done">Set up Tailscale</span></li><li>{C.checkbox("Open task", False)}<span>Move Jellyfin to Podman</span></li></ul>',
         f'<div style="min-height: 30px; display: flex; align-items: center;">{S("- [x]&nbsp;")}<span class="done">{CARET}Set up Tailscale</span></div><ul class="tasks"><li>{C.checkbox("Open task", False)}<span>Move Jellyfin to Podman</span></li></ul>'),
        ("Quote", "A plain blockquote.",
         '<div class="quote">The best time to make a backup was yesterday.</div>',
         f'<div class="quote">{S("&gt; ")}The best time to make a backup was yesterday.{CARET}</div>'),
        ("Callouts", "Obsidian syntax. Type sets the colour: note/info, tip/success, warning, danger/error. Other types map to the nearest one.",
         C.callout("note", "Note", "Jellyfin runs as a rootless container.", "info")
         + C.callout("tip", "Tip", "Use a long passphrase for the restic repository.", "bulb")
         + C.callout("warn", "Warning", "The router forgets DHCP reservations after updates.", "warn")
         + C.callout("danger", "Danger", "Never prune without a fresh snapshot.", "danger"),
         f'<div class="callout tip"><div class="ch">{S("&gt; [!tip]&nbsp;")}Tip{CARET}</div><p>{S("&gt; ")}Use a long passphrase for the restic repository.</p></div>'),
        ("Code block", "Fence lines collapse; the language shows top right.",
         '<pre class="code"><span class="lang">bash</span><span class="k">restic</span> snapshots --latest 3</pre>',
         f'<pre class="code">{S("```bash")}\n<span class="k">restic</span> snapshots{CARET} --latest 3\n{S("```")}</pre>'),
        ("Table", "A grid over the source. With the cursor inside, the raw table shows in monospace so columns line up.",
         '<div class="tblw"><table><thead><tr><th>Service</th><th>Port</th></tr></thead><tbody><tr><td>Jellyfin</td><td class="mono">8096</td></tr><tr><td>Pi-hole</td><td class="mono">53</td></tr></tbody></table></div>',
         f'<pre class="mono" style="margin: 0; line-height: 1.75; white-space: pre; color: var(--fg);">| Service  | Port |\n|----------|------|\n| Jellyfin | 8096{CARET} |\n| Pi-hole  | 53   |</pre>'),
        ("Image", "Natural size, capped at the text width. Obsidian size hints are honoured (![alt|300](…), ![[image.png|300]]), and image embeds ![[image.png]] render too. The source shows above while the cursor is on it.",
         C.network_svg(380),
         f'<p style="margin: 0 0 8px;">{S("![Network diagram|380](attachments/network.png)")}{CARET}</p>' + C.network_svg(380)),
        ("Horizontal rule", "",
         '<div class="hr"></div>',
         f'<p>{S("---")}{CARET}</p>'),
        ("Front matter", "Never revealed by the cursor. It's edited in the properties block, or as raw YAML when Show Markdown Syntax is on.",
         C.props_block().replace('<span class="anch"><button class="add">', '<span class="anch" style="display: none;"><button class="add">'),
         '<pre class="mono" style="margin: 0; line-height: 1.7; color: var(--syn);">---\nstatus: In progress\ntags: [homelab, linux]\ndue: 2026-11-14\nordered parts: true\n---</pre>'),
        ("Selection", "Every element a selection touches reveals its syntax, so copying gives raw Markdown.",
         '<p>Backups go to the <a class="wl" href="#">NAS</a> every night.</p>',
         f'<p>Backups go <span style="background: var(--sel-text); border-radius: 2px;">to the {S("[[")}NAS{S("]]")} every</span> night.</p>'),
    ]


def hard_lines(html):
    """The canvas runtime collapses newlines and space runs in text, even
    inside <pre>, so spell them out as <br> and &nbsp;."""
    import re as _re
    def fix(m):
        body = m.group(2).replace("\n", "<br>")
        body = _re.sub(r"(?<=>)([^<]*)", lambda t: _re.sub(r" {2,}", lambda sp: "&nbsp;" * len(sp.group(0)), t.group(1)), ">" + body)[1:]
        return m.group(1) + body + "</pre>"
    return _re.sub(r"(<pre[^>]*>)(.*?)</pre>", fix, html, flags=_re.S)


def reference(theme):
    rows = []
    for name, note, rendered, revealed in ref_rows():
        rendered, revealed = hard_lines(rendered), hard_lines(revealed)
        rows.append(
            '<div style="display: grid; grid-template-columns: 210px minmax(0, 1fr) minmax(0, 1fr); gap: 40px; padding: 26px 0; border-top: 1px solid var(--border);">'
            f'<div><b style="font-size: 16px;">{name}</b><p class="dim" style="margin: 6px 0 0; font-size: 13.5px; line-height: 1.5;">{note}</p></div>'
            f'<div class="md">{rendered}</div><div class="md">{revealed}</div></div>')
    head = ('<div style="display: grid; grid-template-columns: 210px minmax(0, 1fr) minmax(0, 1fr); gap: 40px; padding-bottom: 12px;">'
            '<span class="lbl">Element</span><span class="lbl">Rendered</span><span class="lbl">Cursor inside</span></div>')
    label = "light" if theme == "light" else "dark"
    return (f'<div class="t-{theme}" style="width: 1200px; height: 2800px; box-sizing: border-box; padding: 56px 64px; background: var(--view); color: var(--fg); font-family: Inter, sans-serif; overflow: hidden;">'
            f'<h1 style="margin: 0 0 6px; font-size: 32px; font-weight: 800;">Editor reference · {label}</h1>'
            '<p class="dim" style="margin: 0 0 36px; font-size: 15px;">Every element Burrow renders in v1, at rest and with the cursor inside. Syntax markers use the dim monospace style; the blue bar is the cursor.</p>'
            f'{head}{"".join(rows)}</div>')


emit("R1-Reference-light.dc.html", "R1 Editor reference · light", "ref", 0, 0, 1200, 2800, reference("light"))
emit("R2-Reference-dark.dc.html", "R2 Editor reference · dark", "ref", 1280, 0, 1200, 2800, reference("dark"))

# ================================================================== canvas index
idx_path = os.path.join(OUT, "canvas.json")
c = json.load(open(idx_path))
for k, b in c["boards"].items():
    b["page"] = "explore"
for n in c["notes"].values():
    n["page"] = "explore"
for name, title, page, x, y, w, h in BOARDS:
    c["boards"][name] = {"x": x, "y": y, "w": w, "h": h, "title": title, "page": page}
v1_order = [b[0] for b in BOARDS]
c["order"] = [o for o in c["order"] if o not in v1_order] + v1_order
c["pages"] = [{"id": "v1", "name": "v1 screens"}, {"id": "ref", "name": "Editor reference"}, {"id": "explore", "name": "Exploration"}]
c["launch"] = {"view": "canvas", "page": "v1"}
row_titles = ["Main window", "Editing", "Finding notes", "Organising", "Feedback and states", "Settings and first run", "Narrow windows"]
for i, t in enumerate(row_titles):
    c["notes"][f"v1row{i}"] = {"x": 0, "y": row_y(i) - 300, "text": t, "kind": "title1", "maxW": 6320, "page": "v1"}
json.dump(c, open(idx_path, "w"), indent=2)
print(len(BOARDS), "boards written")
