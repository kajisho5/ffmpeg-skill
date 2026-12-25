#!/usr/bin/env python3
"""Calls nobody would write, by the thousand: does any of them end in a defect of ours?

    python3 tests/odd.py --program target/release/ffmpeg-skill [--count 2000] [--seed 1] [--tool overlay] [--jobs 3]

First every option of every tool by itself, with the values its help names: these run to their end. Then every tool is
killed on its way, and may leave nothing half done under a name somebody asked for. Then each call takes one tool, or
edit, and one to four of its options with values of the right kind, of the wrong kind and at the edges. It may be
refused, with a reason. It may not end in an internal error, hang, say that it wrote a file that is not there, leave a
file of its own behind, or answer --json with something that is no JSON. A call that does is printed and can be run
again: the folder with the files is kept with --keep."""
import argparse
import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXT = ["", " ", "0", "1", "-1", "abc", "16:9", "0-1", "0-0.5,0.6-0.9", "0.5-0.2", "red", "#ff0000", "#zz", "a.mp4", "b.mp4", "s.srt", "l.png", "t.wav", "j.json", "l.json", "none.xyz",
        "😀", "あいう", "10,10", "10:20:30:40", "{}", "[]", '{"a": 1}', "nan", "inf", "1e9", "50%", "720p", "a.mp4@0-0.5", "é'\":;,%\\", "a\nb", ".", "top-left", "1:1", "2x", "0-0.5@0.2", "x" * 300]
WHOLE = ["0", "1", "2", "-1", "7", "16", "50", "100", "1000", "99999999999", "1.5", "abc", ""]
NUMBER = ["0", "1", "0.5", "-1", "-0.001", "2", "10", "100", "1e9", "-1e9", "1e-9", "nan", "inf", "abc", ""]
TIME = ["0", "0.2", "0.5", "1", "1.2", "5", "-1", "0:00.4", "1e9", "500ms", "abc", ""]
# what a tool needs besides its input
BASE = {"join": "a.mp4 b.mp4 -o O.mp4", "grid": "a.mp4 b.mp4 --cols 2 --rows 1 -o O.mp4", "sync": "a.mp4 b.mp4 -o O.mp4", "insert": "a.mp4 --at 0.4 --image l.png --duration 0.3 -o O.mp4",
        "broll": "a.mp4 --cutaway b.mp4@0-0.4@0.3 -o O.mp4", "multicam": "a.mp4 b.mp4 -o O.mp4", "sequence": "seq -o O.mp4", "background": "a.mp4 --bg l.png -o O.mp4", "overlay": "a.mp4 --text Hi -o O.mp4",
        "caption": "a.mp4 --srt s.srt -o O.mp4", "graphics": "a.mp4 --template title --title Hi -o O.mp4", "redact": "a.mp4 --x 4 --y 4 --width 20 --height 20 -o O.mp4", "render": "p.json", "batch": "clips --recipe r.json",
        "report": "a.mp4 -o O.html", "look": "a.mp4 -o O.png", "waveform": "a.mp4 -o O.png", "speedramp": "a.mp4 --speed 2 -o O.mp4", "freeze": "a.mp4 --at 0.4 --hold 0.3 -o O.mp4", "loop": "a.mp4 --times 2 -o O.mp4",
        "cut": "a.mp4 --start 0.2 --end 0.8 -o O.mp4", "probe": "a.mp4", "check": "a.mp4", "scenes": "a.mp4", "cropdetect": "a.mp4", "edit": "a.mp4 -o O.mp4"}
SKIP = {"verify"}  # runs all the others
NOT = {"--timeout", "--progress", "--keep", "--total-timeout", "--watch"}


def tools(program):
    d = json.loads(subprocess.run([program, "tools", "--json"], capture_output=True, text=True, check=True).stdout)
    all_ = {t["name"]: t["options"] for t in d["tools"] if t["name"] not in SKIP}
    said = subprocess.run([program, "edit", "--help"], capture_output=True, text=True).stdout
    all_["edit"] = [{"names": [m[1]], "takes": "text" if m[2] else "nothing", "help": m[3]} for m in re.finditer(r"^  (--[\w-]+)( X)? +(.*)$", said, re.M)]
    return all_


def files(d):
    def ff(*a):
        subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-y", *a], cwd=d, check=True)
    enc = "-c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac".split()
    ff("-f", "lavfi", "-i", "testsrc2=s=96x54:r=10:d=1.2", "-f", "lavfi", "-i", "sine=d=1.2", *enc, "a.mp4")
    ff("-f", "lavfi", "-i", "testsrc=s=64x64:r=12:d=1", "-f", "lavfi", "-i", "sine=f=300:d=1", *enc, "b.mp4")
    ff("-f", "lavfi", "-i", "sine=f=600:d=1", "t.wav")
    ff("-f", "lavfi", "-i", "color=red:s=20x10", "-frames:v", "1", "l.png")
    (d / "seq").mkdir()
    ff("-f", "lavfi", "-i", "testsrc=s=64x36:r=5:d=1", "seq/i%03d.png")
    (d / "clips").mkdir()
    for f in ("a.mp4", "b.mp4"):
        shutil.copy(d / f, d / "clips" / f)
    (d / "s.srt").write_text("1\n00:00:00,100 --> 00:00:00,900\nHello\n", encoding="utf-8")
    (d / "j.json").write_text('{"a": 1}')
    (d / "l.json").write_text("[1, 2]")
    (d / "p.json").write_text(json.dumps({"output": "O.mp4", "clips": [{"src": "a.mp4", "start": 0, "end": 1}]}))
    (d / "r.json").write_text(json.dumps({"steps": [["fit", "{in}", "-o", "{out}", "--width", "32"]]}))


def shown(o):
    """The values an option's own help names: after e.g., in quotes, or in a list (sns-short, youtube-talk)."""
    told = re.findall(r"e\.g\. '?([^\s,;')]+)|[\"']([^\"']{1,40})[\"']", o["help"])
    return [a or b for a, b in told] + re.findall(r"(?<![\w-])[a-z0-9]+(?:-[a-z0-9]+)+(?![\w-])", o["help"])


def one_by_one(all_, names):
    """Every option of every tool alone, with the values that ought to be right: these go all the way through."""
    for tool in names:
        for o in all_[tool]:
            name = next((n for n in o["names"] if n.startswith("--")), o["names"][0])
            if name in NOT or name in ("--help", "--dry-run", "--output", "--json", "--json-brief", "--plan"):
                continue
            right = {"whole number": ["2"], "number": ["0.5", "2"], "time": ["0.5"]}.get(o["takes"], [])
            values = [None] if o["takes"] == "nothing" else (o.get("choices") or list(dict.fromkeys(shown(o)))[:5] + right or ["a.mp4"])
            for v in values:
                yield [tool, *BASE.get(tool, "a.mp4 -o O.mp4").split(), name] + ([] if v is None else [str(v)]) + ["--json"]


def value(rnd, o):
    if o["takes"] == "nothing":
        return None
    if o["takes"] == "one of":
        return rnd.choice(o.get("choices") or TEXT) if rnd.random() < 0.95 else "abc"
    if rnd.random() < 0.08:
        return rnd.choice(TEXT)
    told = shown(o)
    # a value the help itself shows, now and then: that is what gets past the first look
    if told and rnd.random() < 0.4:
        return rnd.choice(told)
    pool = {"whole number": WHOLE, "number": NUMBER, "time": TIME}.get(o["takes"], TEXT)
    if o.get("default") not in (None, "") and rnd.random() < 0.2:
        return str(o["default"])
    return rnd.choice(pool)


def call(rnd, all_, tool):
    words = [tool, *BASE.get(tool, "a.mp4 -o O.mp4").split()]
    for o in rnd.sample(all_[tool], min(len(all_[tool]), rnd.randint(1, 4))):
        name = max(o["names"], key=len)
        if name in NOT or name in ("--output", "-o", "--json", "--json-brief", "--dry-run", "--overwrite", "--plan"):
            continue
        v = value(rnd, o)
        if (tool, name, v) == ("loop", "--times", "1000"):
            v = "30"  # a quarter of an hour of video, and as long to make as it should be
        words += [name] if v is None else [f"{name}={v}"] if v.startswith("-") else [name, v]
    if rnd.random() < 0.7:
        words.append("--dry-run")
    if rnd.random() < 0.7:
        words.append("--json")
    return words


def wrong(program, words, base, at, env):
    shutil.copytree(base, at)
    try:
        r = subprocess.run([program, *words], cwd=at, capture_output=True, text=True, encoding="utf-8", errors="replace", stdin=subprocess.DEVNULL, timeout=120, env=env)
        said = r.stdout + r.stderr
        if r.returncode < 0 or "internal error" in said or "INTERNAL_ERROR" in said or "panicked at" in said:
            return "a defect: " + (re.search(r"panicked at [^\n]*\n[^\n]*|internal error[^\n]*", said) or [f"signal {-r.returncode}"])[0]
        if r.returncode == 124:
            return f"{words[0]} runs on: more than half a minute for a second of video"
        if "--json" in words and r.returncode != 2:
            try:
                doc = json.loads(r.stdout)
            except ValueError:
                return "--json gives no JSON: " + r.stdout[:200]
            out = doc.get("output") if isinstance(doc, dict) else None
            if r.returncode == 0 and not ({"--dry-run", "--plan"} & set(words)) and isinstance(out, str) and out and not (at / out).exists():
                return f"it says it wrote {out}, which is not there"
            if r.returncode == 0 and isinstance(doc, dict) and doc.get("status") == "failed":
                return "failed, and exit 0"
        if own := re.search(r"[^\s'\"]*ffskill[^\s'\"]*: (Invalid data|No such file)[^\n]*", said):
            return "it could not read a file of its own: " + own[0]
        if left := [f.name for f in at.rglob("*ffskill*") if not f.name.startswith((".ffskill-audit", ".ffskill_cache"))]:
            return f"it leaves {', '.join(left)} behind"
        if r.returncode and "--dry-run" not in words:
            stays = [f.name for f in at.glob("O.*") if f.name not in said]
            if stays:
                return f"it failed, and {', '.join(stays)} is there without a word"
        if r.returncode and not said.strip():
            return f"exit {r.returncode} without a word"
        return None
    except subprocess.TimeoutExpired:
        return "still running after two minutes"
    finally:
        shutil.rmtree(at, ignore_errors=True)


def killed(program, tool, base, at, env):
    """The tool's plain call, killed at five moments: what is there under its name afterwards is whole, or is not there."""
    words = [program, tool, *BASE.get(tool, "a.mp4 -o O.mp4").split()]

    def start(where):
        shutil.copytree(base, where)
        return subprocess.Popen(words, cwd=where, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
    made = lambda where: {f.name: f for f in where.rglob("*") if f.is_file() and "ffskill" not in str(f.relative_to(where)) and not (base / f.relative_to(where)).exists()}  # noqa: E731
    begun = time.monotonic()
    if start(at / "whole").wait(120):
        return None  # refused as it stands: nothing to stop
    took = time.monotonic() - begun
    whole = {n: f.stat().st_size for n, f in made(at / "whole").items()}
    for i, part in enumerate((0.3, 0.5, 0.7, 0.85, 0.95)):
        p = start(at / str(i))
        time.sleep(took * part)
        p.kill()
        p.wait()
        time.sleep(0.2)  # its ffmpeg goes as well
        for n, f in made(at / str(i)).items():
            if n in whole and f.stat().st_size < 0.9 * whole[n]:  # encoded twice, a file may differ by a little
                return f"killed at {part:.0%}: {n} is there with {f.stat().st_size} of {whole[n]} bytes"
    return None


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", default=str(ROOT / "target" / "release" / "ffmpeg-skill"))
    ap.add_argument("--count", type=int, default=2000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--tool")
    ap.add_argument("--odd-only", action="store_true", help="leave out the first part: each option by itself, with a right value")
    ap.add_argument("--jobs", type=int, default=3)
    ap.add_argument("--keep", help="write the files the calls use into this folder, and leave it")
    a = ap.parse_args()
    program = str(Path(a.program).resolve())
    all_ = tools(program)
    names = [a.tool] if a.tool else sorted(all_)
    # where somebody's clips are, which is not the folder for temporary files
    work = Path(tempfile.mkdtemp(prefix="odd-", dir=Path(program).parent))
    base = Path(a.keep) if a.keep else work / "base"
    base.mkdir(parents=True, exist_ok=True)
    files(base)
    env = dict(os.environ, FFMPEG_SKILL_CACHE="off", FFMPEG_SKILL_TIMEOUT="30")  # it stops its own ffmpeg then
    rnd = random.Random(a.seed)
    calls = [] if a.odd_only else list(one_by_one(all_, names))
    calls += [call(rnd, all_, names[i % len(names)]) for i in range(a.count)]
    seen, bad = {}, 0
    if os.name == "posix" and not a.odd_only:
        with ThreadPoolExecutor(a.jobs) as pool:
            for tool, why in zip(names, pool.map(lambda t: killed(program, t, base, work / f"kill_{t}", env), names)):
                if why:
                    bad += 1
                    print(f"WRONG {tool}: {why}", flush=True)
        print(f"{len(names)} tools were killed at five moments each", flush=True)
    bad_calls = -bad
    with ThreadPoolExecutor(a.jobs) as pool:
        for words, why in zip(calls, pool.map(lambda n: wrong(program, n[1], base, work / str(n[0]), env), enumerate(calls))):
            if why:
                bad += 1
                kind = words[0] + re.sub(r"\d+", "N", why)[:120]
                seen[kind] = seen.get(kind, 0) + 1
                if seen[kind] <= 2:
                    print(f"WRONG {json.dumps(words, ensure_ascii=False)[:600]}\n      {why[:400]}", flush=True)
    shutil.rmtree(work, ignore_errors=True)
    bad_calls += bad
    print(f"{len(calls) - bad_calls} of {len(calls)} calls end as they may")
    return bool(bad)


if __name__ == "__main__":
    sys.exit(main())
