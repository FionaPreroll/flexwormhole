#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Keeps the translations of the app in step with the code.

The texts in the code are English: tr!("...") and tr_noop!("...") in
crates/app/src, @tr("...") in crates/app/ui. Each language has one gettext
file, crates/app/lang/<code>/LC_MESSAGES/flexwormhole-app.po, used both by
Slint (bundled at build time) and by src/i18n.rs.

  scripts/i18n.py check    fail if a text has no translation, or a
                           translation has no text any more (CI runs this)
  scripts/i18n.py update   add new texts with an empty translation and
                           drop the ones the code no longer has

Then fill in the empty msgstr lines of the .po files.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = ROOT / "crates" / "app"
LANG_DIR = APP / "lang"
DOMAIN = "flexwormhole-app"

RUST_CALL = re.compile(r'\btr(?:_noop)?!\(\s*"')
SLINT_CALL = re.compile(r'@tr\(\s*"')


def read_literal(src, start):
    """Reads a Rust or Slint string literal whose opening quote is just
    before `start`; returns its value."""
    out = []
    i = start
    while i < len(src):
        c = src[i]
        if c == '"':
            return "".join(out)
        if c == "\\":
            nxt = src[i + 1]
            if nxt == "\n":  # Rust line continuation
                i += 2
                while i < len(src) and src[i] in " \t\n":
                    i += 1
                continue
            if nxt == "u" and src[i + 2] == "{":
                end = src.index("}", i)
                out.append(chr(int(src[i + 3 : end], 16)))
                i = end + 1
                continue
            out.append({"n": "\n", "t": "\t", "0": "\0"}.get(nxt, nxt))
            i += 2
            continue
        out.append(c)
        i += 1
    raise ValueError("unterminated string")


def extract():
    """The texts of the code, each with the first place it is used."""
    found = {}
    for pattern, files in (
        (RUST_CALL, sorted((APP / "src").rglob("*.rs"))),
        (SLINT_CALL, sorted((APP / "ui").rglob("*.slint"))),
    ):
        for path in files:
            src = path.read_text(encoding="utf-8")
            for m in pattern.finditer(src):
                line_start = src.rfind("\n", 0, m.start()) + 1
                if src[line_start : m.start()].lstrip().startswith("//"):
                    continue  # an example in a comment
                text = read_literal(src, m.end())
                line = src.count("\n", 0, m.start()) + 1
                found.setdefault(text, f"{path.relative_to(ROOT)}:{line}")
    return found


def po_quote(text):
    esc = text.replace("\\", "\\\\").replace('"', '\\"').replace("\t", "\\t")
    lines = esc.split("\n")
    if len(lines) == 1:
        return f'"{esc}"'
    parts = [line + "\\n" for line in lines[:-1]]
    if lines[-1]:
        parts.append(lines[-1])
    return '""\n' + "\n".join(f'"{p}"' for p in parts)


def po_unquote(s):
    s = s.strip()[1:-1]
    out, i = [], 0
    while i < len(s):
        if s[i] == "\\" and i + 1 < len(s):
            out.append({"n": "\n", "t": "\t"}.get(s[i + 1], s[i + 1]))
            i += 2
        else:
            out.append(s[i])
            i += 1
    return "".join(out)


def read_po(path):
    """Header text and entries: (msgid, msgstr, comment lines)."""
    entries, header = [], ""
    comments, msgid, msgstr, part = [], None, None, None

    def flush():
        nonlocal comments, msgid, msgstr
        if msgid is not None:
            if msgid == "":
                nonlocal header
                header = msgstr
            else:
                entries.append((msgid, msgstr or "", comments))
        comments, msgid, msgstr = [], None, None

    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        if line.startswith("#"):
            if msgstr is not None:
                flush()
            if not line.startswith("#:"):
                comments.append(line)
        elif line.startswith("msgid "):
            if msgstr is not None:
                flush()
            msgid, part = po_unquote(line[6:]), "id"
        elif line.startswith("msgstr "):
            msgstr, part = po_unquote(line[7:]), "str"
        elif line.startswith('"'):
            if part == "id":
                msgid += po_unquote(line)
            else:
                msgstr += po_unquote(line)
    flush()
    return header, entries


def write_po(path, header, entries, places):
    out = ['msgid ""', "msgstr " + po_quote(header), ""]
    for msgid, msgstr, comments in entries:
        out.extend(comments)
        out.append(f"#: {places[msgid]}")
        out.append("msgid " + po_quote(msgid))
        out.append("msgstr " + po_quote(msgstr))
        out.append("")
    path.write_text("\n".join(out), encoding="utf-8")


def po_files():
    return sorted(LANG_DIR.glob(f"*/LC_MESSAGES/{DOMAIN}.po"))


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "check"
    texts = extract()
    ok = True
    for path in po_files():
        lang = path.parent.parent.name
        header, entries = read_po(path)
        known = {e[0] for e in entries}
        missing = [t for t in texts if t not in known]
        obsolete = [e[0] for e in entries if e[0] not in texts]
        untranslated = [e[0] for e in entries if e[0] in texts and not e[1]]
        if cmd == "update":
            entries = [e for e in entries if e[0] in texts]
            entries += [(t, "", []) for t in missing]
            entries.sort(key=lambda e: list(texts).index(e[0]))
            write_po(path, header, entries, texts)
            for t in obsolete:
                print(f"{lang}: dropped {t!r}")
            for t in missing:
                print(f"{lang}: new {t!r} ({texts[t]})")
            untranslated += missing
        else:
            for t in missing:
                print(f"{lang}: no entry for {t!r} ({texts[t]})")
            for t in obsolete:
                print(f"{lang}: entry for a text the code no longer has: {t!r}")
            ok = ok and not missing and not obsolete
        for t in untranslated:
            print(f"{lang}: not translated: {t!r}")
        ok = ok and not untranslated
        print(f"{lang}: {len(texts)} texts, {len(texts) - len(untranslated) - len(missing if cmd != 'update' else [])} translated")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
