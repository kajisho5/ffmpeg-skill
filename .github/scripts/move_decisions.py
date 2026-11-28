#!/usr/bin/env python3
"""Move the `## ` sections a branch added at the end of docs/design-decisions.md into
docs/design-decisions.d/, one file each, and take their lines out of the file's contents list.

For a branch opened before decisions became one file each: run it on the branch, commit, then
merge main. The file then differs from the merge base only where the branch edited a section
that was already there, so the merge does not conflict at the file's end or in its list.

    python3 .github/scripts/move_decisions.py [--base origin/main] [--date YYYY-MM-DD] [--dry-run]

A branch that does not have this script yet runs main's copy:

    git show origin/main:.github/scripts/move_decisions.py > /tmp/move_decisions.py
    python3 /tmp/move_decisions.py

It reads the working tree of the repository it is run in and the file at the merge base of HEAD
and --base. Only the new sections after the base's last section move; a new heading anywhere
else is reported and left where it is, and when the base's last section was renamed or removed
nothing is written. It needs
only Python and git, so the script does not import the index the branch may not have.
"""
import argparse
import datetime
import re
import subprocess
import sys
from pathlib import Path

FILE = "docs/design-decisions.md"
DIR = "docs/design-decisions.d"


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True, encoding="utf-8").stdout


def sections(text: str) -> "tuple[str, list[tuple[str, str]]]":
    """(text before the first `## `, [(heading, section text up to the next `## `)])."""
    starts = [m.start() for m in re.finditer(r"^## ", text, re.M)]
    if not starts:
        return text, []
    out = []
    for i, s in enumerate(starts):
        chunk = text[s:starts[i + 1] if i + 1 < len(starts) else len(text)]
        out.append((chunk.split("\n", 1)[0][3:].strip(), chunk))
    return text[:starts[0]], out


def file_name(heading: str, date: str, taken: set) -> str:
    topic = heading.split(" — ", 1)[-1].lower()
    issues = re.findall(r"#(\d+)", topic)
    words = re.sub(r"[^a-z0-9]+", " ", re.sub(r"['’`]", "", re.sub(r"\(#[^)]*\)|#\d+", " ", topic))).split()
    slug = ""
    for w in issues + words:
        if len(slug) + len(w) + 1 > 50 and slug:
            break
        slug = f"{slug}-{w}" if slug else w
    name, n = f"{date}-{slug or 'decision'}.md", 2
    while name in taken:
        name, n = f"{date}-{slug or 'decision'}-{n}.md", n + 1
    taken.add(name)
    return name


def move(base_text: str, head_text: str, date: str, taken: set) -> "tuple[str, list[tuple[str, str]], list[str]]":
    """(the file without the moved sections, [(file name, section)], problems)."""
    preamble, head = sections(head_text)
    base_headings = [h for h, _ in sections(base_text)[1]]
    known = set(base_headings)
    n = len(head)
    while n and head[n - 1][0] not in known:
        n -= 1
    moved, kept = head[n:], head[:n]
    stray = [h for h, _ in kept if h not in known]
    problems = []
    if stray:
        print("move_decisions: left where they are, new headings that are not at the end (a rename, or a "
              "decision added mid-file: move that by hand): " + "; ".join(f"`## {h}`" for h in stray), file=sys.stderr)
    if moved and (not kept or kept[-1][0] != base_headings[-1]):
        problems.append(f"the section before the new ones is not the base's last (`## {base_headings[-1]}`), "
                        "so the last one was renamed or removed: move the new sections by hand")
    if problems or not moved:
        return head_text, [], problems
    text = (preamble + "".join(c for _, c in kept)).rstrip("\n") + "\n"
    for h, _ in moved:
        text = text.replace(f"\n- [{h}](", "\n\0", 1)
    text = re.sub(r"\n\0[^\n]*", "", text)
    return text, [(file_name(h, date, taken), c.rstrip("\n") + "\n") for h, c in moved], problems


def main(argv: "list[str]") -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--base", default="origin/main")
    ap.add_argument("--date", default=datetime.date.today().isoformat(), help="the files' date prefix (default today)")
    ap.add_argument("--dry-run", action="store_true", help="say what would move; write nothing")
    args = ap.parse_args(argv)
    top = Path(git("rev-parse", "--show-toplevel").strip())
    merge_base = git("merge-base", "HEAD", args.base).strip()
    base_text = git("show", f"{merge_base}:{FILE}")
    head_text = (top / FILE).read_text(encoding="utf-8")
    directory = top / DIR
    taken = {p.name for p in directory.glob("*.md")} if directory.is_dir() else set()
    text, files, problems = move(base_text, head_text, args.date, taken)
    for p in problems:
        print(f"move_decisions: {p}", file=sys.stderr)
    if not files:
        print("move_decisions: no section added at the end of " + FILE + (": nothing moved" if not problems else ""))
        return 1 if problems else 0
    for name, body in files:
        print(f"{FILE} -> {DIR}/{name}: {body.splitlines()[0]}")
        if not args.dry_run:
            directory.mkdir(exist_ok=True)
            (directory / name).write_text(body, encoding="utf-8")
    if not args.dry_run:
        (top / FILE).write_text(text, encoding="utf-8")
        print(f"move_decisions: {len(files)} moved; commit them, then merge {args.base}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
