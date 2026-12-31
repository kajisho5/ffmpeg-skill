#!/usr/bin/env python3
"""The licences of what is built into the program: THIRD_PARTY_NOTICES.txt, which goes out with every package.

    python3 npm/notices.py            # write it, from Cargo.lock, the sources Cargo has, and the licences beside the assets
    python3 npm/notices.py --check    # fail when it is not what would be written
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD_PARTY_NOTICES.txt"
# what is released, and the planner that a browser loads with the review page
TARGETS = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "aarch64-apple-darwin", "x86_64-apple-darwin",
           "x86_64-pc-windows-msvc", "wasm32-unknown-unknown")
ASSETS = (
    ("YuNet, finds faces", "crates/senses/assets/faces/LICENSE"),
    ("Silero VAD, finds speech", "crates/senses/assets/voice/LICENSE"),
    ("The listener for hesitations", "crates/senses/assets/hesitation/LICENSE"),
    ("Inter, the letters of captions and titles", "crates/senses/assets/fonts/Inter-LICENSE.txt"),
    ("BudouX, the line breaks of Japanese, Chinese and Thai", "crates/editing/assets/breaks/LICENSE"),
)
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation
files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy,
modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES
OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
BESIDE = (
    ("The Rust standard library (Apache-2.0 OR MIT)",
     "Copyright (c) The Rust Project Developers (see https://thanks.rust-lang.org)\n\n" + MIT),
    ("musl, in the programs for Linux (MIT)", "Copyright (c) 2005-2020 Rich Felker, et al.\n\n" + MIT),
)


def crates():
    """What is linked in, for any of the systems: not what only builds or tests it."""
    found = {}
    for target in TARGETS:
        said = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
                              cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True).stdout
        doc = json.loads(said)
        named = {p["id"]: p for p in doc["packages"]}
        needs = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])] for n in doc["resolve"]["nodes"]}
        todo, seen = list(doc["workspace_members"]), set()
        while todo:
            one = todo.pop()
            if one not in seen:
                seen.add(one)
                todo += needs[one]
        found.update({(named[i]["name"], named[i]["version"]): named[i] for i in seen if named[i]["source"]})
    return [found[k] for k in sorted(found)]


def licence(p, apache):
    """The texts that hold for a crate: of several to choose from, the shortest that is there."""
    at = Path(p["manifest_path"]).parent
    named = re.compile(r"(?i)(licen[sc]e|copying|copyright|notice|unlicense)")
    files = sorted(f for f in at.iterdir() if named.match(f.name))
    # a library in another language that the crate brings along has a licence of its own, further down
    brought = {f.read_text(encoding="utf-8").strip(): f for f in sorted(at.rglob("*")) if p["links"] and f.parent != at and f.is_file() and named.match(f.name)}
    declared = p["license"].replace("/", " OR ")
    if "MIT" in re.split(r"[ ()]+", declared) and " OR " in declared:
        mit = [f for f in files if re.search(r"(?i)-mit", f.name)]
        if mit:
            files = mit + [f for f in files if re.search(r"(?i)unicode|copyright|notice", f.name)]
    elif " OR " in declared:
        files = [f for f in files if re.search(r"(?i)-apache", f.name)]
    files += brought.values()
    if files:
        return "\n\n".join(f.read_text(encoding="utf-8").strip() for f in files)
    if "Apache-2.0" in declared:
        return apache
    if declared == "MIT":
        return f"Its package names no holder of the copyright: see {p['repository']}\n\n{MIT}"
    raise SystemExit(f"{p['name']} {p['version']} ({declared}) has no licence beside it: say in npm/notices.py what holds for it")


def text():
    all_of = crates()
    apache = next(f for p in all_of if p["name"] == "unicode-linebreak" for f in Path(p["manifest_path"]).parent.glob("LICENSE*")).read_text(encoding="utf-8").strip()
    alike = {}  # the same words are written once, under every name they hold for
    for p in all_of:
        same = "\n".join(line.rstrip() for line in licence(p, apache).replace("\r\n", "\n").splitlines())
        alike.setdefault(same, []).append(f"{p['name']} {p['version']} ({p['license']})")
    parts = [(title, (ROOT / f).read_text(encoding="utf-8").strip()) for title, f in ASSETS]
    parts += list(BESIDE) + [("\n".join(names), words) for words, names in alike.items()]
    rule = "=" * 80
    head = "ffmpeg-skill is under the MIT licence in LICENSE. These are the licences of what is built into it.\nWritten by npm/notices.py."
    return head + "\n" + "".join(f"\n{rule}\n{title}\n{rule}\n\n{words}\n" for title, words in parts)


if __name__ == "__main__":
    said = text()
    if "--check" not in sys.argv:
        OUT.write_text(said, encoding="utf-8", newline="\n")
        print(f"{OUT.name}: {len(said) // 1000} KB")
    elif not OUT.is_file() or OUT.read_text(encoding="utf-8") != said:
        sys.exit(f"{OUT.name} is not what is built in: run python3 npm/notices.py")
