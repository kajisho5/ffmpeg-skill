#!/usr/bin/env python3
"""The READMEs say what the program says.

    python3 tests/readme.py            # write the tables of tools and settings into README.md from src/usage.rs
    python3 tests/readme.py --check    # and fail when a README names an option, a tool or a file that is not there
        [--program target/debug/ffmpeg-skill]
"""
import argparse
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
READMES = sorted(ROOT.glob("README*.md"))
# what the program sets for its own steps, and the clock its makers read
NOT_SETTINGS = {"FFMPEG_SKILL_STAGE", "FFMPEG_SKILL_STEPS", "FFMPEG_SKILL_REPLAY_SEQUENCE_FRAMES", "FFMPEG_SKILL_TIMES", "FFMPEG_SKILL_HW_EXPLICIT", "FFMPEG_SKILL_PACING_PLAN_SHA"}


def rows_of(name):
    text = (ROOT / "src" / "usage.rs").read_text(encoding="utf-8")
    return re.findall(r'^    \("([a-zA-Z_ ]+)", "((?:[^"\\]|\\.)*)"\),$', text.split(f"pub const {name}")[1].split("];")[0], re.M)


def about():
    rows = rows_of("ABOUT")
    tools = re.findall(r'^    "([a-z]+)" [a-z_]+,$', (ROOT / "src" / "tools" / "mod.rs").read_text(encoding="utf-8"), re.M)
    if len(tools) < 40:
        sys.exit(f"src/tools/mod.rs: only {len(tools)} tools could be read from it")
    said = dict(rows)
    return [(t, said[t]) for t in tools]


def with_tables(text):
    for name, rows in (("tools", about()), ("settings", rows_of("SETTINGS"))):
        begin, end = f"<!-- {name}: written by tests/readme.py from src/usage.rs -->", f"<!-- /{name} -->"
        head, rest = text.split(begin)
        table = "\n".join(["| | |", "|---|---|"] + [f"| `{n}` | {a} |" for n, a in rows])
        text = f"{head}{begin}\n\n{table}\n\n{end}{rest.split(end)[1]}"
    return text


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--program", default=str(ROOT / "target" / "debug" / "ffmpeg-skill"))
    args = ap.parse_args()
    path = ROOT / "README.md"
    text = path.read_text(encoding="utf-8")
    new = with_tables(text)
    if not args.check:
        path.write_text(new, encoding="utf-8")
        return 0
    wrong = []
    if new != text:
        wrong.append("README.md: a table is out of date: run python3 tests/readme.py")
    read = {n for f in (ROOT / "src").rglob("*.rs") for n in re.findall(r"(?<!_)FFMPEG_SKILL_[A-Z_]+[A-Z]", f.read_text(encoding="utf-8"))}
    said = {n for n, _ in rows_of("SETTINGS")}
    wrong += [f"src/usage.rs: SETTINGS does not have {n}" for n in sorted(read - said - NOT_SETTINGS)]
    wrong += [f"src/usage.rs: nothing reads {n}" for n in sorted(said - {n for f in (ROOT / "src").rglob("*.rs") if f.name != "usage.rs"
                                                                         for n in re.findall(r"(?<!_)FFMPEG_SKILL_[A-Z_]+[A-Z]", f.read_text(encoding="utf-8"))})]
    names = [n for n, _ in about()]
    known = {}

    def options(command):
        """The options a command's --help names."""
        if command not in known:
            r = subprocess.run([args.program, *command.split(), "--help"], capture_output=True, text=True)
            known[command] = set(re.findall(r"(?<![\w-])--?[a-z][a-z-]*", r.stdout)) if r.returncode == 0 else None
        return known[command]

    for p in READMES:
        t = p.read_text(encoding="utf-8")
        wrong += [f"{p.name}: does not name the tool {n}" for n in names if len(READMES) and f"`{n}`" not in t and "<!-- short -->" not in t]
        for link in re.findall(r'(?:src|href)="([^"#]+)"|\]\(([^)#]+)\)', t):
            link = link[0] or link[1]
            if not re.match(r"[a-z]+:", link) and not (ROOT / link).exists():
                wrong.append(f"{p.name}: {link} is not there")
        wrong += [f"{p.name}: no link to {q.name}" for q in READMES if q != p and f'href="{q.name}"' not in t]
        # every call in a block or in a line of code
        for block in re.findall(r"```[a-z]*\n(.*?)```", t, re.S) + re.findall(r"`([^`\n]+)`", t):
            for line in block.replace("\\\n", " ").splitlines():
                m = re.match(r"\$? ?ffmpeg-skill (make short|[a-z]+)\b(.*)", line)
                if not m or m[1] in ("setup", "doctor", "tools") or "NAME" in line:
                    continue
                have = options(m[1])
                if have is None:
                    wrong.append(f"{p.name}: `{line}`: there is no {m[1]}")
                    continue
                if m[2].strip() == "--help":
                    continue
                for o in re.findall(r"(?<=\s)--[a-z][a-z-]*", re.sub(r'"[^"]*"', "", m[2])):
                    if o not in have:
                        wrong.append(f"{p.name}: `{line}`: {m[1]} has no {o}")
        # the wishes of edit, named by themselves in the table
        for cell in re.findall(r"^\| (?!`).* \| (`.*) \|$", t, re.M):
            for o in re.findall(r"(?<![\w-])--[a-z][a-z-]*", cell):
                if o not in options("edit"):
                    wrong.append(f"{p.name}: edit has no {o} (in: {cell[:60]})")
    # the website: what it offers to ask for, and that both of its languages can be written
    sys.path.insert(0, str(ROOT / "site"))
    import build
    wrong += [f"site: edit has no {o}" for _, _, _, option, _ in build.WISHES for o in re.findall(r"^--[a-z-]+", option) if o not in options("edit")]
    with tempfile.TemporaryDirectory() as d:
        sys.argv = ["build.py", d]
        build.main()
        for f in ("index.html", "ja/index.html"):
            t = (Path(d) / f).read_text(encoding="utf-8")
            wrong += [f"site: {f} shows {x}, which is not there" for x in re.findall(r'(?:src|href|poster)="((?!https?:|#|data:)[^"]+)"', t)
                      if not ((Path(d) / f).parent / x).exists() and "velisa" not in x]
    print("\n".join(wrong) or f"{len(READMES)} READMEs and the website agree with the program")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
