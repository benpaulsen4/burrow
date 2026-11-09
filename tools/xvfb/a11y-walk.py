#!/usr/bin/env python3
"""Walk Burrow's AT-SPI tree with gdbus (no python-gobject needed) and print
what a screen reader gets from the editor: its text, and whether the hidden
Markdown markers are in it (spec ED-23, §18). Runs inside the container's
D-Bus session, next to a running Burrow."""
import re
import subprocess
import sys
import time


def gdbus(*args):
    r = subprocess.run(["gdbus", "call", *args], capture_output=True, text=True)
    if r.returncode != 0:
        raise subprocess.CalledProcessError(r.returncode, args, r.stdout, r.stderr)
    return r.stdout


def main():
    addr = re.search(r"'([^']+)'", gdbus("--session", "--dest", "org.a11y.Bus",
                                         "--object-path", "/org/a11y/bus",
                                         "--method", "org.a11y.Bus.GetAddress")).group(1)

    def call(dest, path, method, *args):
        return gdbus("--address", addr, "--dest", dest, "--object-path", path,
                     "--method", method, *args)

    def children(dest, path):
        out = call(dest, path, "org.a11y.atspi.Accessible.GetChildren")
        return re.findall(r"\('([^']+)', (?:objectpath )?'([^']+)'\)", out)

    def role(dest, path):
        return re.search(r"'([^']*)'", call(dest, path, "org.a11y.atspi.Accessible.GetRoleName")).group(1)

    for _ in range(40):
        apps = children("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root")
        if apps:
            break
        time.sleep(0.5)
    found = []
    stack = list(apps)
    while stack and len(found) < 50:
        dest, path = stack.pop()
        try:
            r = role(dest, path)
        except subprocess.CalledProcessError:
            continue
        if "-v" in sys.argv:
            print(f"a11y role {r} {dest} {path}")
        if r in ("text", "text box", "entry", "paragraph", "document text"):
            found.append((r, dest, path))
        stack.extend(children(dest, path))
    for r, dest, path in found:
        try:
            out = call(dest, path, "org.a11y.atspi.Text.GetText", "int32 0", "int32 -1")
        except subprocess.CalledProcessError as e:
            print(f"a11y {r} {path}: no Text interface ({e.stderr.strip()[:120]})")
            continue
        text = out.strip()[2:-3].encode().decode("unicode_escape")
        try:  # unicode_escape reads UTF-8 bytes as Latin-1; undo that
            text = text.encode("latin-1").decode("utf-8")
        except UnicodeError:
            pass
        print(f"a11y {r} {path}: {len(text)} characters")
        print(f"a11y   starts: {text[:160]!r}")
        for marker in ("**", "[[", "]]", "- [", "> [!", "```", "---\nstatus"):
            print(f"a11y   contains {marker!r}: {marker in text}")


if __name__ == "__main__":
    sys.exit(main())
