#!/usr/bin/env python3
"""The READMEs say what the program says.

    python3 tests/readme.py            # write the tables of tools and settings into README.md from src/usage.rs, and
                                       # those of the times into both READMEs from benchmarks/speed.json
    python3 tests/readme.py --check    # and fail when a README names an option, a tool or a file that is not there
        [--program target/debug/ffmpeg-skill]
"""
import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parent.parent
READMES = sorted(ROOT.glob("README*.md"))
# what the program sets for its own steps, and the clock its makers read
NOT_SETTINGS = {"FFMPEG_SKILL_STAGE", "FFMPEG_SKILL_STEPS", "FFMPEG_SKILL_REPLAY_SEQUENCE_FRAMES", "FFMPEG_SKILL_TIMES", "FFMPEG_SKILL_HW_EXPLICIT", "FFMPEG_SKILL_PACING_PLAN_SHA", "FFMPEG_SKILL_HOLDS_QUESTION", "FFMPEG_SKILL_UPDATES_ITSELF"}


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


# the job in benchmarks/speed.json, and what it is called in each README
SPEED = [
    ("wide, then close from 4 s on", "All of the picture, then close from 4 s on", "最初は全体、4秒から寄る"),
    ("cut, vertical, captions and loudness together", "Cut, vertical, captions and loudness together", "カット・縦型・字幕・音量をまとめて"),
    ("loudness set", "The loudness set", "音量をそろえる"),
    ("pauses out", "Pauses taken out", "間を詰める"),
    ("vertical for Shorts", "Vertical for Shorts", "ショート用の縦型にする"),
    ("30 s out of it, to the frame", "30 seconds of it, to the frame", "30秒を1コマ単位で切り出す"),
    ("captions on the picture", "Captions on the picture", "字幕を画面に載せる"),
    ("one picture of its moments", "One picture of its moments", "場面の一覧を1枚に"),
    ("the sound louder, a short clip", "The sound louder, a short clip", "音を大きくする（短い動画）"),
    ("a part of the picture, a short clip", "A part of the picture, a short clip", "切り抜く（短い動画）"),
]


def seconds(v):
    return f"{v:.1f}" if v >= 2 else f"{v:.2f}"


def times(text, ja):
    """The table of times between its marks, as it was measured."""
    rows = {r["job"]: r for r in json.loads((ROOT / "benchmarks" / "speed.json").read_text(encoding="utf-8"))}
    out = ["| | 4.40 | 5.0 | 5.5 | 4.40から |" if ja else "| | 4.40 | 5.0 | 5.5 | since 4.40 |", "|---|---|---|---|---|"]
    for job, en, jp in SPEED:
        s, calls = rows[job]["seconds"], rows[job]["calls"]
        several = max(calls) > 1
        said = [(f"{seconds(v)}秒" if ja else f"{seconds(v)} s") + ((f"（{n}回）" if ja else f" ({n} call{'s' * (n > 1)})") if several else "") for v, n in zip(s, calls)]
        out.append(f"| {jp if ja else en} | {said[0]} | {said[1]} | **{said[2]}** | {s[0] / s[2]:.1f}{'倍' if ja else '×'} |")
    begin, end = "<!-- speed: written by tests/readme.py from benchmarks/speed.json -->", "<!-- /speed -->"
    head, rest = text.split(begin)
    return f"{head}{begin}\n\n" + "\n".join(out) + f"\n\n{end}{rest.split(end)[1]}"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--program", default=str(ROOT / "target" / "debug" / "ffmpeg-skill"))
    args = ap.parse_args()
    path = ROOT / "README.md"
    text = path.read_text(encoding="utf-8")
    new = times(with_tables(text), False)
    other = ROOT / "README.ja.md"
    text_ja = other.read_text(encoding="utf-8")
    if not args.check:
        path.write_text(new, encoding="utf-8")
        other.write_text(times(text_ja, True), encoding="utf-8")
        return 0
    wrong = []
    if times(text_ja, True) != text_ja:
        wrong.append("README.ja.md: the times are not those of benchmarks/speed.json: run python3 tests/readme.py")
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

    # Check documentation outside the READMEs too. Local paths are relative
    # to the referring file, including links that end in a heading fragment.
    docs = list(ROOT.glob("*.md"))
    for directory in ("docs", ".github", "brand", "crates", "extensions", "skills"):
        docs.extend((ROOT / directory).rglob("*.md"))
    for p in docs:
        text = p.read_text(encoding="utf-8")
        for attr, link in re.findall(r'(?:src|href)="([^"]+)"|\]\(([^)\s]+)\)', text):
            url = urlsplit(attr or link)
            if url.path and not (url.scheme or url.netloc) and not (p.parent / unquote(url.path)).exists():
                wrong.append(f"{p.relative_to(ROOT)}: {url.path} is not there")
        for block in re.findall(r"^```json\n(.*?)^```", text, re.M | re.S):
            try:
                json.loads(block)
            except ValueError as error:
                wrong.append(f"{p.relative_to(ROOT)}: invalid JSON example: {error}")

    for p in READMES:
        t = p.read_text(encoding="utf-8")
        wrong += [f"{p.name}: does not name the tool {n}" for n in names if len(READMES) and f"`{n}`" not in t and "<!-- short -->" not in t]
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
                      if not ((Path(d) / f).parent / x).exists()]
    print("\n".join(wrong) or f"{len(READMES)} READMEs and the website agree with the program")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
