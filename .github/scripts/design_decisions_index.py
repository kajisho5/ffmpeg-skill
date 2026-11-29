"""The contents list at the top of docs/design-decisions.md, built from its `## ` headings, and
the checks on docs/design-decisions.d/, where every decision after that file's last section lives.

The file is 170 KB of decisions added release by release, so a reader looking for "what was
decided about colour" or "what changed in 2.10.9" needs the list, and a hand-kept list drifts.
`tests/test_contract.py` fails when the list in the file is not what this builds; run

    python3 .github/scripts/design_decisions_index.py --write

to regenerate it. release.yml also calls `release_headings()` so a section written as
`## Unreleased — ...` is renamed to the version that shipped it, the way CHANGELOG.md's
`## Unreleased` section is.

Every PR used to append its section to that file and its line to the list, so each merge made
every other open PR conflict there. A new decision is now one file,
`docs/design-decisions.d/<date>-<slug>.md`, that starts with its own `## ` heading; the file's
sections end at `LAST_SECTION`. Nothing lists the directory by hand: on GitHub its listing is the
contents, and the site's page for it (`page()`, called by build_pages.py) is generated.
`.github/scripts/move_decisions.py` moves the sections a branch opened before this added to the
end of the file into the directory.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PATH = ROOT / "docs" / "design-decisions.md"
DIR = ROOT / "docs" / "design-decisions.d"
README = "README.md"
START, END = "<!-- contents:start -->", "<!-- contents:end -->"
# Topic sections come first in the file; from the first of these on, sections are dated.
FIRST_DATED = "Decided for 2.0"
# The file's last section. A decision after it is a file in DIR, so no PR appends here.
LAST_SECTION = "After 4.17.0 — when a word is said: scenes.py --find (#692)"
ENTRY_NAME = re.compile(r"^\d{4}-\d{2}-\d{2}-[a-z0-9][a-z0-9-]*\.md$")
HEADING = re.compile(r"^## (.+)$", re.M)


def slug(heading: str, seen: dict) -> str:
    """GitHub's anchor for a heading: lower-cased, punctuation dropped, spaces to hyphens,
    and -1, -2 ... on a repeat."""
    s = re.sub(r"[^\w\- ]", "", heading.strip().lower()).replace(" ", "-")
    n = seen.get(s, 0)
    seen[s] = n + 1
    return s if n == 0 else f"{s}-{n}"


def build(text: str) -> str:
    headings = HEADING.findall(text)
    seen: dict = {}
    topic, dated, in_dated = [], [], False
    for h in headings:
        in_dated = in_dated or h.startswith(FIRST_DATED)
        (dated if in_dated else topic).append(f"- [{h}](#{slug(h, seen)})")
    return (f"{START}\n**By topic:**\n\n" + "\n".join(topic)
            + "\n\n**By release, review or plan** (in the order they were added):\n\n" + "\n".join(dated)
            + "\n\n**After these:** one file per decision in [design-decisions.d/](design-decisions.d/),"
            " named by the date it was added." + f"\n{END}")


def apply(text: str) -> str:
    block = build(text)
    if START in text:
        return re.sub(re.escape(START) + r".*?" + re.escape(END), lambda _: block, text, flags=re.S)
    first = re.search(r"^## ", text, re.M)
    return text[:first.start()] + block + "\n\n" + text[first.start():]


def release_headings(text: str, version: str) -> str:
    """`## Unreleased — topic` becomes `## <version> — topic`, and the contents list follows."""
    return apply(re.sub(r"^## Unreleased — ", f"## {version} — ", text, flags=re.M))


def entries(directory: "Path | str" = DIR) -> "list[tuple[str, str]]":
    """(file name, text) of every decision in the directory, in name (date) order."""
    return [(p.name, p.read_text(encoding="utf-8"))
            for p in sorted(Path(directory).glob("*.md")) if p.name != README]


def problems(text: str, found: "list[tuple[str, str]]") -> "list[str]":
    """What is wrong with the file and the directory's entries, one sentence each."""
    out = []
    headings = HEADING.findall(text)
    if not headings or headings[-1] != LAST_SECTION:
        out.append(f"docs/design-decisions.md: its last section is `## {LAST_SECTION}` "
                   f"(found `## {headings[-1] if headings else ''}`); a new decision is a file in "
                   "docs/design-decisions.d/ (python3 .github/scripts/move_decisions.py moves it there)")
    seen = {h: "docs/design-decisions.md" for h in headings}
    for name, body in found:
        own = HEADING.findall(body)
        if not ENTRY_NAME.match(name):
            out.append(f"{name}: name it <yyyy-mm-dd>-<slug>.md, lower case")
        if not body.startswith("## ") or len(own) != 1:
            out.append(f"{name}: starts with its one `## ` heading and has no other "
                       f"({len(own)} found); use `### ` inside it")
        if START in body or END in body:
            out.append(f"{name}: carries no contents list; the directory is the list")
        for h in own:
            if h.startswith("Unreleased"):
                out.append(f"{name}: `## {h}`: name the version it comes after (`## After X.Y.Z — ...`)")
            if h in seen:
                out.append(f"{name}: `## {h}` is already a heading in {seen[h]}")
            seen.setdefault(h, name)
    return out


def page(found: "list[tuple[str, str]]") -> str:
    """The directory as one document, for the site: a contents list, then every entry."""
    seen: dict = {}
    lines, bodies = [], []
    for _, body in found:
        for h in HEADING.findall(body):
            lines.append(f"- [{h}](#{slug(h, seen)})")
        bodies.append(body.strip())
    return ("**Contents** (in the order they were added):\n\n" + ("\n".join(lines) or "(none yet)")
            + "".join(f"\n\n{b}" for b in bodies) + "\n")


if __name__ == "__main__":
    text = PATH.read_text(encoding="utf-8")
    new = apply(text)
    found = problems(new, entries())
    if "--write" in sys.argv:
        PATH.write_text(new, encoding="utf-8")
    elif new != text:
        sys.exit("docs/design-decisions.md: the contents list is stale; run with --write")
    if found:
        sys.exit("\n".join(found))
