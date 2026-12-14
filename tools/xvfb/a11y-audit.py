#!/usr/bin/env python3
"""Burrow's accessibility audit (ED-23), the AT-SPI side.

Runs Burrow (`BURROW_A11Y_AUDIT=1`, command after `--`) with its
accessibility bridge on, inside the container's D-Bus session. For each
screen the app opens it reads `A11Y-KEYS` lines (what Tab can't reach, from
the app itself), then walks the AT-SPI tree of what is showing and reports
every control without an accessible name. It answers each `A11Y-SCREEN`
line on the app's stdin, and the app moves to its next screen.

Each finding is a FAIL unless LIMITS lists it, with the reason it can't be
fixed in Burrow (a GTK or libadwaita internal). The last line is
`A11Y AUDIT: N FAIL / M LIMIT -> PASS|FAIL`.

On the screens named "editor text" it also prints (`A11Y-TEXT`) what the
Text interface gives for the note: its length, any hidden Markdown, and the
line, word and character at the caret next to the buffer's text there.

Usage (tools/xvfb/a11y-audit.sh runs it): a11y-audit.py [--tree] [--debug] -- BURROW...
  --tree   also print every showing node of each screen
  --debug  print an unnamed node's relations, attributes and children
"""
import re
import subprocess
import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

R = Atspi.Role
CONTROLS = {
    R.PUSH_BUTTON, R.TOGGLE_BUTTON, R.CHECK_BOX, R.RADIO_BUTTON,
    R.MENU_ITEM, R.CHECK_MENU_ITEM, R.RADIO_MENU_ITEM, R.ENTRY,
    R.PASSWORD_TEXT, R.COMBO_BOX, R.SPIN_BUTTON, R.SLIDER, R.LINK,
    R.PAGE_TAB, R.LIST_ITEM, R.TREE_ITEM, R.TABLE_CELL,
}
for extra in ("SWITCH", "TOGGLE_SWITCH"):
    if hasattr(R, extra):
        CONTROLS.add(getattr(R, extra))

# Findings that are GTK's or libadwaita's own and can't be named from
# Burrow: (screen pattern, finding pattern, reason[, how many a screen may
# have: a second one is a FAIL]).
LIMITS = [
    (r".", r"^unreached: GtkButton \.image-button\.close action window\.close$",
     "GTK's window controls are never Tab stops; Ctrl+W closes the window"),
    (r".", r"^no name: menu item in a GTK menu",
     "GTK 4.24's GtkModelButton: its label has the presentation role, so "
     "the item's labelled-by name is empty over AT-SPI (every GtkPopoverMenu); "
     "whether Orca reads the label anyway is for Ben's Orca pass"),
    (r"^find$", r"^no name: button in ",
     "GtkSearchBar's own close button has no name; Esc closes the find bar",
     1),
    (r"keyboard shortcuts", r"^no name: list item in dialog “Keyboard Shortcuts”",
     "AdwShortcutsDialog's rows: libadwaita names the row's content, not "
     "the list item around it"),
    (r"keyboard shortcuts|preferences", r"^unreached: GtkButton \.image-button\.close action sheet\.close$",
     "an AdwDialog's own close button (Keyboard Shortcuts, Preferences) "
     "isn't a Tab stop; Esc closes the dialog"),
    (r"preferences", r"^no name: list item in grouping “.*” > combo box “",
     "AdwComboRow's selected-item display: libadwaita's own list item; the "
     "combo box itself is named"),
]


def states(acc):
    return acc.get_state_set()


def showing(acc):
    s = states(acc)
    return s.contains(Atspi.StateType.SHOWING) and s.contains(Atspi.StateType.VISIBLE)


def label(acc):
    try:
        name = acc.get_name() or ""
    except gi.repository.GLib.Error:
        name = ""
    return name.strip()


def role_name(acc):
    try:
        return acc.get_role_name()
    except gi.repository.GLib.Error:
        return "?"


def where(chain):
    """The nearest named ancestors, for a report line."""
    named = [f"{r} “{n}”" for r, n in chain if n][-2:]
    return " in " + " > ".join(named) if named else ""


def walk(acc, chain, out, depth=0):
    if depth > 80:
        return
    try:
        n = acc.get_child_count()
    except gi.repository.GLib.Error:
        return
    for i in range(n):
        try:
            c = acc.get_child_at_index(i)
        except gi.repository.GLib.Error:
            continue
        if c is None or not showing(c):
            continue
        out.append((c, chain))
        walk(c, chain + [(role_name(c), label(c))], out, depth + 1)


def in_note_text(chain):
    """Directly in the note's text (an image overlay), not in a popover's
    list there (the insert menu's icons are its rows' decoration)."""
    if ("text", "Note Text") not in chain:
        return False
    after = chain[len(chain) - chain[::-1].index(("text", "Note Text")):]
    return all(r in ("panel", "filler") for r, _ in after)


def audit_screen(app, screen, tree):
    app.clear_cache()
    nodes = []
    walk(app, [], nodes)
    findings = []
    checked = 0
    for acc, chain in nodes:
        role = acc.get_role()
        name = label(acc)
        desc = ""
        try:
            desc = (acc.get_description() or "").strip()
        except gi.repository.GLib.Error:
            pass
        if tree:
            print(f"A11Y-TREE {screen}: {'  ' * len(chain)}{role_name(acc)} “{name}”"
                  + (f" ({desc})" if desc else ""))
        # ED-23: an image in the note's text says what it is.
        if role == R.IMAGE and in_note_text(chain):
            checked += 1
            if not name:
                findings.append(f"no name: image in the note's text{where(chain)}")
            continue
        if role == R.TEXT and not states(acc).contains(Atspi.StateType.EDITABLE):
            continue
        if role not in CONTROLS and role != R.TEXT:
            continue
        checked += 1
        if not name and "--debug" in sys.argv:
            try:
                rels = [(r.get_relation_type().value_nick, [label(r.get_target(i)) + "/" + role_name(r.get_target(i)) for i in range(r.get_n_targets())]) for r in acc.get_relation_set()]
            except Exception as e:
                rels = str(e)
            def sub(a, d=0):
                out = []
                for i in range(a.get_child_count()):
                    c = a.get_child_at_index(i)
                    out.append("  " * d + role_name(c) + " “" + label(c) + "” showing=" + str(showing(c)))
                    out += sub(c, d + 1)
                return out
            print(f"A11Y-DEBUG {role_name(acc)} rels={rels} attrs={acc.get_attributes()} children={sub(acc)}")
        if not name:
            extra = f" (description “{desc}”)" if desc else ""
            # A menu's own item (with its label inside), for the GTK limit.
            menu = (" in a GTK menu" if role == R.MENU_ITEM and acc.get_child_count() > 0
                    and any(r == "menu" for r, _ in chain) else "")
            findings.append(f"no name: {role_name(acc)}{menu}{extra}{where(chain)}")
    return checked, findings


BUFFER = []


# Markers the editor hides on screen; none may reach a screen reader. (Raw
# mode hides nothing, so its screen only prints them.)
HIDDEN_MARKERS = ("**", "[[", "]]", "`", "- [", "> [!", "|", "---\n")


def editor_text(app):
    """ED-23: what AT-SPI's Text interface gives for the note's text: is
    hidden Markdown in it, and do its offsets agree with the caret? Returns
    the markers found in get_text(0, -1) off the caret's line, with their
    counts, or None when there is no note text to read. The caret-offset
    mismatch is only printed (§20)."""
    app.clear_cache()
    nodes = []
    walk(app, [], nodes)
    views = [a for a, _ in nodes if a.get_role() == R.TEXT and label(a) == "Note Text"]
    if not views:
        print("A11Y-TEXT no note text found")
        return None
    t = views[0]
    n = Atspi.Text.get_character_count(t)
    text = Atspi.Text.get_text(t, 0, n)
    caret = Atspi.Text.get_caret_offset(t)
    print(f"A11Y-TEXT AT-SPI: {n} characters, caret at {caret}")
    for marker in ("**", "[[", "]]", "- [", "> [!", "```", "|", "---", "#homelab", "\ufffc"):
        print(f"A11Y-TEXT   contains {marker!r}: {text.count(marker)}")
    whole = Atspi.Text.get_text(t, 0, -1)
    print(f"A11Y-TEXT   get_text(0, count) gives {len(text)} characters; "
          f"get_text(0, -1) gives {len(whole)}")
    buf = BUFFER[1] if BUFFER else ""
    print(f"A11Y-TEXT   hidden Markdown in get_text(0, -1): "
          + ", ".join(f"{m!r} {whole.count(m)}" for m in HIDDEN_MARKERS))
    for gran in (Atspi.TextGranularity.LINE, Atspi.TextGranularity.WORD,
                 Atspi.TextGranularity.CHAR):
        r = Atspi.Text.get_string_at_offset(t, caret, gran)
        same = buf[r.start_offset:r.end_offset]
        print(f"A11Y-TEXT   {gran.value_nick} at caret: {r.content!r} [{r.start_offset}, {r.end_offset}); "
              f"buffer there: {same!r}")
    # Say All: line after line from the start, as a screen reader reads on.
    end = max(n, len(buf))
    off, lines = 0, []
    while off < end and len(lines) < 400:
        r = Atspi.Text.get_string_at_offset(t, off, Atspi.TextGranularity.LINE)
        if not lines or lines[-1][:2] != (r.start_offset, r.end_offset):
            lines.append((r.start_offset, r.end_offset, r.content))
        off = max(r.end_offset, off + 1)
    print(f"A11Y-TEXT   line by line from 0: {len(lines)} lines, last ends at {off} "
          f"(buffer {len(buf)} characters, count {n})")
    for a, b, c in lines:
        print(f"A11Y-TEXT     [{a}, {b}) {c!r}")
    # The caret's line shows the markers of the element it is in (ED-03), so
    # they are visible, not hidden. The offsets disagree with the buffer's
    # (the LIMIT above), so that line is found by its text, not its offsets.
    line = Atspi.Text.get_string_at_offset(t, caret, Atspi.TextGranularity.LINE).content
    rest = whole.replace(line, "", 1) if line else whole
    return {m: rest.count(m) for m in HIDDEN_MARKERS if rest.count(m)}


LIMIT_COUNTS = {}


def limit_for(screen, finding):
    for i, (s, f, reason, *most) in enumerate(LIMITS):
        if re.search(s, screen) and re.search(f, finding):
            n = LIMIT_COUNTS.get((i, screen), 0) + 1
            LIMIT_COUNTS[(i, screen)] = n
            if most and n > most[0]:
                return None
            return reason
    return None


def find_app(pid):
    desktop = Atspi.get_desktop(0)
    for _ in range(100):
        for i in range(desktop.get_child_count()):
            a = desktop.get_child_at_index(i)
            if a is not None and a.get_process_id() == pid:
                return a
        subprocess.run(["sleep", "0.2"])
    return None


def main():
    argv = sys.argv[1:]
    tree = "--tree" in argv
    cmd = argv[argv.index("--") + 1:]
    proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stderr=subprocess.PIPE,
                            stdout=subprocess.DEVNULL, text=True, bufsize=1)
    app = None
    seen = {}
    fails, limits = [], []
    expected, walked, ended = None, 0, False
    for line in proc.stderr:
        line = line.rstrip("\n")
        if "panicked" in line:
            fails.append(line)
            print(f"A11Y: FAIL the app panicked: {line}")
        if ended:
            continue
        if line.startswith("A11Y-SCREENS "):
            expected = int(line.split()[1])
        elif line.startswith("A11Y-KEYS "):
            m = re.match(r"A11Y-KEYS (.*?) (UNREACHED|CLICK-ONLY|OVERLAY|ROUTED|checked) (.*)", line)
            if not m:
                continue
            screen, kind, what = m.groups()
            if kind == "checked":
                print(f"A11Y: {screen}: keyboard: checked {what}")
                continue
            finding = f"{kind.lower()}: {what}"
            report(screen, finding, seen, fails, limits)
        elif line.startswith("A11Y-SCREEN "):
            screen = line[len("A11Y-SCREEN "):]
            walked += 1
            if app is None:
                app = find_app(proc.pid)
            if app is None:
                fails.append(f"[{screen}] no AT-SPI application")
                print(f"A11Y: FAIL [{screen}] no AT-SPI application")
            else:
                if screen.startswith("editor text"):
                    print(f"A11Y-TEXT == {screen}")
                    leaked = editor_text(app)
                    if leaked is None:
                        fails.append(f"[{screen}] no note text found")
                        print(f"A11Y: FAIL [{screen}] no note text found")
                    elif leaked and not screen.endswith("raw"):
                        why = ", ".join(f"{m!r} x{n}" for m, n in leaked.items())
                        fails.append(f"[{screen}] hidden Markdown in get_text(0, -1): {why}")
                        print(f"A11Y: FAIL [{screen}] hidden Markdown in get_text(0, -1): {why}")
                checked, findings = audit_screen(app, screen, tree)
                print(f"A11Y: {screen}: names: checked {checked} controls")
                for f in findings:
                    report(screen, f, seen, fails, limits)
            proc.stdin.write("next\n")
            proc.stdin.flush()
        elif line.startswith("A11Y-TEXT "):
            print(line)
        elif line.startswith("A11Y-BUFFER "):
            _, cur, hx = line.split(" ", 2)
            BUFFER[:] = [int(cur), bytes.fromhex(hx).decode("utf-8")]
        elif line == "A11Y-END":
            # Read on to the end: a panic while closing still counts.
            ended = True
        elif "CRITICAL" in line or line.startswith("DEBUG"):
            print(f"A11Y-LOG {line}")
        elif line.strip():
            # The app's own output, for the log (the summary greps A11Y).
            print(f"APP {line}")
    try:
        code = proc.wait(timeout=20)
    except subprocess.TimeoutExpired:
        proc.kill()
        code = "killed (no exit in 20 s)"
    # A run that stopped early must not pass on the screens it did check.
    for bad, why in [
        (expected is None, "the app never said how many screens it has"),
        (expected is not None and walked != expected,
         f"{walked} of {expected} screens were walked"),
        (not ended, "the app never finished (no A11Y-END)"),
        (code != 0, f"the app exited with {code}"),
    ]:
        if bad:
            fails.append(why)
            print(f"A11Y: FAIL {why}")
    also_on(seen, limits)
    verdict = "PASS" if not fails else "FAIL"
    print(f"A11Y AUDIT: {len(fails)} FAIL / {len(limits)} LIMIT -> {verdict}")
    return 0 if not fails else 1


def report(screen, finding, seen, fails, limits):
    """Print a finding once; a LIMIT seen again on other screens is listed
    at the end (`also on`). Every occurrence is counted against its limit's
    cap, so a second unnamed button where one is allowed fails."""
    if finding.startswith(("overlay: ", "routed: ")):
        if finding not in seen:
            seen[finding] = [screen]
            kind, what = finding.split(": ", 1)
            print(f"A11Y: {kind.upper()} [{screen}] {what}")
        return
    reason = limit_for(screen, finding)
    if reason:
        if finding in seen:
            if screen not in seen[finding]:
                seen[finding].append(screen)
            return
        seen[finding] = [screen]
        limits.append(finding)
        print(f"A11Y: LIMIT [{screen}] {finding} ({reason})")
        return
    key = ("fail", finding)
    if key in seen:
        return
    seen[key] = [screen]
    fails.append(finding)
    print(f"A11Y: FAIL [{screen}] {finding}")


def also_on(seen, limits):
    for finding in limits:
        screens = seen.get(finding, [])
        if len(screens) > 1:
            print(f"A11Y: LIMIT also on {', '.join(screens[1:])}: {finding}")


if __name__ == "__main__":
    sys.exit(main())
