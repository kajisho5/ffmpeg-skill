#!/usr/bin/env python3
"""How long the same job takes with ffmpeg-skill 4.x, with 5.0 and now, on the same files and the same machine.

    python3 benchmarks/speed.py --four CHECKOUT_OF_4x --five PROGRAM_5.0 --now PROGRAM --clip talk.mp4 --srt subs.srt
        [--rounds 3] [--only WORD] [--json benchmarks/speed.json]

The three take turns, and the middle of the rounds counts. Nothing is kept between runs (FFMPEG_SKILL_CACHE=off).
Where a version needs several calls the time is all of them together. The size of each result is written beside its time:
a quicker encode that makes a larger file is not hidden. The time an agent takes to write the calls is not in it.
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

# name, calls of 4.x, of 5.0, and of this version where they are others; IN, SRT, OUT and STEPn are filled in. WIDE is
# 8 s of the clip at 2560x1440, SMALL 5 s of it at 640x360: what a call costs beside the encoding shows on a short clip.
CLOSE = "--size 540x960"
JOBS = [
    ("wide, then close from 4 s on",
     ["fit WIDE --width 540 --height 960 --fit pad -o STEP1.mp4", "fit WIDE --width 540 --height 960 --fit crop --crop-x 1 -o STEP2.mp4",
      "cut STEP1.mp4 --start 0 --end 4 --accurate -o STEP3.mp4", "cut STEP2.mp4 --start 4 --end 8 --accurate -o STEP4.mp4", "join STEP3.mp4 STEP4.mp4 -o OUT.mp4"],
     [f"edit WIDE -o STEP1.mp4 {CLOSE} --bars --to 4", f"edit WIDE -o STEP2.mp4 {CLOSE} --focus right --from 4", "join STEP1.mp4 STEP2.mp4 -o OUT.mp4"],
     [f"edit WIDE -o OUT.mp4 {CLOSE} --bars --focus right@4"]),
    ("the sound louder, a short clip", ["audio SMALL --gain 3 -o OUT.mp4"], ["audio SMALL --gain 3 -o OUT.mp4"], None),
    ("a part of the picture, a short clip", ["crop SMALL --rect 320:180:0:0 -o OUT.mp4"], ["crop SMALL --rect 320:180:0:0 -o OUT.mp4"], None),
    ("size and length of a file", ["probe IN"], ["probe IN"], None),
    ("measured without writing anything", ["check IN"], ["check IN"], None),
    ("one picture of its moments", ["look IN -o OUT.jpg"], ["look IN -o OUT.jpg"], None),
    ("30 s out of it, to the frame", ["cut IN --start 10 --end 40 --accurate -o OUT.mp4"], ["edit IN -o OUT.mp4 --from 10 --to 40"], None),
    ("vertical for Shorts", ["export IN --preset shorts --fit crop -o OUT.mp4"], ["edit IN -o OUT.mp4 --for shorts"], None),
    ("captions on the picture", ["caption IN --srt SRT -o OUT.mp4"], ["edit IN -o OUT.mp4 --captions SRT"], None),
    ("loudness set", ["loudness IN -I -14 -o OUT.mp4"], ["edit IN -o OUT.mp4 --lufs -14"], None),
    ("pauses out", ["silence IN -o OUT.mp4"], ["edit IN -o OUT.mp4 --no-pauses"], None),
    ("cut, vertical, captions and loudness together",
     ["cut IN --start 10 --end 40 --accurate -o STEP1.mp4", "caption STEP1.mp4 --srt SRT -o STEP2.mp4",
      "export STEP2.mp4 --preset shorts --fit crop -o OUT.mp4"],
     ["edit IN -o OUT.mp4 --from 10 --to 40 --for shorts --captions SRT"], None),
]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--four", required=True)
    ap.add_argument("--five", required=True)
    ap.add_argument("--now", required=True)
    ap.add_argument("--clip", required=True)
    ap.add_argument("--srt", required=True)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--only", default="")
    ap.add_argument("--json")
    a = ap.parse_args()
    env = {**os.environ, "FFMPEG_SKILL_CACHE": "off"}
    table = []
    with tempfile.TemporaryDirectory() as at:
        files = {"IN": str(Path(a.clip).resolve()), "SRT": str(Path(a.srt).resolve())}
        for name, long, size in (("WIDE", "8", "2560:1440"), ("SMALL", "5", "640:360")):
            files[name] = str(Path(at) / f"made_{name}.mp4")
            subprocess.run(["ffmpeg", "-v", "error", "-i", a.clip, "-t", long, "-vf", f"scale={size}", "-c:v", "libx264", "-crf", "16", "-c:a", "aac", files[name]], check=True)
        programs = {"five": a.five, "now": a.now}

        def run(side, calls):
            out = Path(at) / side
            took = 0.0
            for f in Path(at).glob(f"{side}*"):
                f.unlink()
            for call in calls:
                words = [w.replace("STEP", f"{out}_s") if w.startswith("STEP") else w for w in call.split()]
                words = [files.get(w, w.replace("OUT", str(out))) for w in words]
                cmd = [sys.executable, f"{a.four}/scripts/{words[0]}.py", *words[1:]] if side == "four" else [programs[side], *words]
                began = time.monotonic()
                r = subprocess.run(cmd, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True)
                took += time.monotonic() - began
                if r.returncode:
                    sys.exit(f"{side}: {' '.join(cmd)}\n{r.stderr[-900:]}")
            made = [f for f in Path(at).glob(f"{side}.*")]
            return took, made[0].stat().st_size if made else 0
        for name, four, five, now in JOBS:
            if a.only not in name:
                continue
            ways = (("four", four), ("five", five), ("now", now or five))
            rounds = [[run(*w) for w in ways] for _ in range(a.rounds)]
            took = [round(statistics.median(r[i][0] for r in rounds), 2) for i in range(3)]
            sizes = [round(rounds[0][i][1] / 1e6, 1) for i in range(3)]
            table.append({"job": name, "calls": [len(w[1]) for w in ways], "seconds": took, "mb": sizes})
            print(f"{name:48} {took[0]:7.2f} s, {took[1]:6.2f} s, {took[2]:6.2f} s  {took[0] / took[2]:5.1f} x   {sizes} MB", flush=True)
    if a.json:
        Path(a.json).write_text(json.dumps(table, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
