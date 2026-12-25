#!/usr/bin/env python3
"""How long the same job takes with ffmpeg-skill 4.x and with 5.0, on the same file and the same machine.

    python3 benchmarks/speed.py --four CHECKOUT_OF_4x --five PROGRAM --clip talk.mp4 --srt subs.srt [--rounds 3] [--only WORD]

The two take turns, and the middle of the rounds counts. Nothing is kept between runs (FFMPEG_SKILL_CACHE=off).
Where 4.x needs several calls the time is all of them together. The size of each result is written beside its time: a
quicker encode that makes a larger file is not hidden. The time an agent takes to write the calls is not in it.
"""
import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

# name, calls of 4.x, call of 5.0; IN, OUT, SRT and STEPn are filled in
JOBS = [
    ("size and length of a file", ["probe IN"], "probe IN"),
    ("measured without writing anything", ["check IN"], "check IN"),
    ("one picture of its moments", ["look IN -o OUT.jpg"], "look IN -o OUT.jpg"),
    ("30 s out of it, to the frame", ["cut IN --start 10 --end 40 --accurate -o OUT.mp4"], "edit IN -o OUT.mp4 --from 10 --to 40"),
    ("vertical for Shorts", ["export IN --preset shorts --fit crop -o OUT.mp4"], "edit IN -o OUT.mp4 --for shorts"),
    ("captions on the picture", ["caption IN --srt SRT -o OUT.mp4"], "edit IN -o OUT.mp4 --captions SRT"),
    ("loudness set", ["loudness IN -I -14 -o OUT.mp4"], "edit IN -o OUT.mp4 --lufs -14"),
    ("pauses out", ["silence IN -o OUT.mp4"], "edit IN -o OUT.mp4 --no-pauses"),
    ("cut, vertical, captions and loudness together",
     ["cut IN --start 10 --end 40 --accurate -o STEP1.mp4", "caption STEP1.mp4 --srt SRT -o STEP2.mp4",
      "export STEP2.mp4 --preset shorts --fit crop -o OUT.mp4"],
     "edit IN -o OUT.mp4 --from 10 --to 40 --for shorts --captions SRT"),
]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--four", required=True)
    ap.add_argument("--five", required=True)
    ap.add_argument("--clip", required=True)
    ap.add_argument("--srt", required=True)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--only", default="")
    ap.add_argument("--json")
    a = ap.parse_args()
    env = {**os.environ, "FFMPEG_SKILL_CACHE": "off"}
    table = []
    with tempfile.TemporaryDirectory() as at:
        def run(side, calls):
            out = Path(at) / side
            took = 0.0
            for f in Path(at).glob(f"{side}*"):
                f.unlink()
            for call in calls:
                words = [w.replace("STEP", f"{out}_s") if w.startswith("STEP") else w for w in call.split()]
                words = [{"IN": str(Path(a.clip).resolve()), "SRT": str(Path(a.srt).resolve())}.get(w, w.replace("OUT", str(out))) for w in words]
                cmd = [sys.executable, f"{a.four}/scripts/{words[0]}.py", *words[1:]] if side == "four" else [a.five, *words]
                began = time.monotonic()
                r = subprocess.run(cmd, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True)
                took += time.monotonic() - began
                if r.returncode:
                    sys.exit(f"{side}: {' '.join(cmd)}\n{r.stderr[-900:]}")
            made = [f for f in Path(at).glob(f"{side}.*")]
            return took, made[0].stat().st_size if made else 0
        for name, four, five in JOBS:
            if a.only not in name:
                continue
            rounds = [(run("four", four), run("five", [five])) for _ in range(a.rounds)]
            f, v = (statistics.median(r[i][0] for r in rounds) for i in (0, 1))
            sizes = [round(rounds[0][i][1] / 1e6, 1) for i in (0, 1)]
            table.append({"job": name, "calls": [len(four), 1], "seconds": [round(f, 2), round(v, 2)], "mb": sizes})
            print(f"{name:48} {f:7.2f} s -> {v:6.2f} s  {f / v:5.1f} x   {sizes[0]} -> {sizes[1]} MB", flush=True)
    if a.json:
        Path(a.json).write_text(json.dumps(table, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
