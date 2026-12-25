#!/usr/bin/env python3
"""FFMPEG_SKILL_ROOTS holds for every option of every tool: each gets a file that lies outside.

    python3 tests/bounds.py --program target/release/ffmpeg-skill [--jobs 4]

Whether a file was read is seen by the time of its last reading, which is set back to 1970 before each call. A call may
look at the first bytes of a file it then refuses. It may not go on with one, change it, or make another beside it. A
font is not held to the limit (SECURITY.md says so).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import odd

KINDS = {"srt": "s.srt", "json": "p.json", "mp4": "b.mp4", "png": "l.png"}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", required=True)
    ap.add_argument("--jobs", type=int, default=4)
    a = ap.parse_args()
    program = str(Path(a.program).resolve())
    # beside the program, not in the folder for temporary files: that one is always allowed
    home = Path(tempfile.mkdtemp(prefix="bounds-", dir=Path(program).parent))
    base = home / "base"
    base.mkdir()
    (home / "tmp").mkdir()
    odd.files(base)
    all_ = odd.tools(program)

    def one(job):
        i, (tool, option, kind) = job
        at = home / str(i)
        inside, outside = at / "in", at / "out"
        shutil.copytree(base, inside)
        outside.mkdir()
        file = outside / f"other.{kind}"
        shutil.copy(base / KINDS[kind], file)
        os.utime(file, (1, 2))
        name = next((n for n in option["names"] if n.startswith("--")), option["names"][0])
        words = [tool, *odd.BASE.get(tool, "a.mp4 -o O.mp4").split(), name, str(file)]
        if name == "--output":
            words = [tool, "a.mp4", name, str(outside / f"new.{kind}")]
        env = dict(os.environ, FFMPEG_SKILL_ROOTS=str(inside), FFMPEG_SKILL_CACHE="off", FFMPEG_SKILL_TIMEOUT="30", TMPDIR=str(home / "tmp"))
        r = subprocess.run([program, *words], cwd=inside, capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL, timeout=120, env=env)
        refused = r.returncode and "outside the directories" in r.stdout + r.stderr
        wrong = []
        if not file.exists():
            wrong.append("it is gone")
        else:
            st = file.stat()
            if st.st_mtime != 2:
                wrong.append("it was changed")
            if st.st_atime != 1 and not refused and "font" not in name:
                wrong.append("it was read")
        if "internal error" in r.stdout + r.stderr:
            wrong.append("an internal error")
        wrong += [f"{f.name} was made" for f in outside.iterdir() if f != file]
        shutil.rmtree(at, ignore_errors=True)
        return " ".join(words[:1] + words[-2:]), wrong
    jobs = [(t, o, k) for t in sorted(all_) for o in all_[t] if o["takes"] == "text" for k in KINDS]
    bad = 0
    with ThreadPoolExecutor(a.jobs) as pool:
        for call, wrong in pool.map(one, enumerate(jobs)):
            if wrong:
                bad += 1
                print(f"WRONG {call}: {', '.join(wrong)}", flush=True)
    # what a plan says of its commands is for a reader: they are made again from the tool's name and its words
    at = home / "plan"
    shutil.copytree(base, at)
    env = dict(os.environ, FFMPEG_SKILL_CACHE="off")
    subprocess.run([program, "fit", "a.mp4", "-o", "q.mp4", "--width", "48", "--plan", "plan.json"], cwd=at, env=env, capture_output=True, check=True)
    plan = json.loads((at / "plan.json").read_text())
    plan["commands"] = [f"touch {at / 'ran'}", f"ffmpeg -y -i a.mp4 {at / 'ran.mp4'}"]
    (at / "plan.json").write_text(json.dumps(plan))
    subprocess.run([program, "render", "plan.json"], cwd=at, env=env, capture_output=True)
    if (at / "ran").exists() or (at / "ran.mp4").exists() or not (at / "q.mp4").exists():
        bad += 1
        print("WRONG render ran a command a plan names")
    shutil.rmtree(home, ignore_errors=True)
    print(f"{len(jobs) + 1 - bad} of {len(jobs) + 1} calls stay inside")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
