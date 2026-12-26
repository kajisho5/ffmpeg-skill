#!/usr/bin/env python3
"""An edit of what an edit made may say one call that does it all. That call has to make the same.

    python3 tests/chains.py --program target/release/ffmpeg-skill [--part 1/3] [--jobs 4] [--only WORD]

Every wish is followed by every other, and by itself, as two calls. Where the second says one call, that is run too and
held against what the two made: every frame in blocks, the sound in tenths of a second, the streams, the chapters and the
artist. The clip is made so that a wrong order shows: its first second is red and its second one blue, a grey ramp runs
through both, and its tone gets louder.
"""
import argparse
import array
import json
import math
import os
import re
import shlex
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

W, H, FPS = 160, 90, 12
# each encodes the picture, or nothing would be said about it: a wish about the sound has a rate beside it
SOUND = ["--gain 3", "--gain -6", "--gain -12@0.5-1", "--volume 50%", "--lufs -20", "--audio b.wav", "--music b.wav", "--clean", "--sound-delay 0.3", "--mute"]
PICTURE = [
    "--from 0.5", "--to 1.5", "--first 0.5", "--last 0.5", "--only 1-2", "--only 0.2-0.6,1.2-1.8", "--cut 0-1", "--cut 0.5-0.8", "--speed 2",
    "--frame 9:16", "--frame 1:1 --bars", "--frame 1:1 --center", "--frame 1:1 --focus right", "--frame 9:16 --bars --focus right@1",
    "--size 80x46", "--size 50%", "--width 120", "--rotate 90", "--flip h", "--fps 6", "--fps 24",
    "--grayscale", "--brightness 30%", "--contrast 40%", "--saturation 40%", "--brightness 20% --contrast 20%",
    "--captions c.srt", "--title Hi", "--text ONE", "--text TWO@0.5-1", "--text ONE --text-at top", "--logo l.png",
    "--fade 0.6", "--fade-in 0.3", "--fade-out 0.3", "--for shorts", "--for x", "--crf 24 --grayscale",
    "--tag artist=Ann --grayscale", "--chapters 0:00=One,0:01=Two --grayscale", "--no-tags --grayscale", "--captions c.srt --captions-to track --grayscale",
]
FIRST = PICTURE + [s + " --fps 12" for s in SOUND]
# what the second call makes: a video, or a picture or a gif of it
SECOND = [(p, "mp4") for p in PICTURE + [s + " --crf 19" for s in SOUND]] + [("--at 0.25", "png"), ("--at 0.65", "png"), ("", "png"), ("--grayscale", "png"), ("--from 0.25", "png"), ("", "gif"), ("--width 120", "gif")]


def ff(*args, cwd):
    return subprocess.run(["ffmpeg", "-v", "error", "-y", "-nostdin", *args], cwd=cwd, capture_output=True, check=True).stdout


def clip(d):
    ramp = f"nullsrc=s={W}x{H}:r={FPS}:d=1,format=yuv444p"
    picture = ";".join(f"{ramp},geq=lum='40+170*X/W+20*sin(Y/6)':cb={cb}:cr={cr}[{n}]" for n, cb, cr in (("r", 100, 200), ("b", 200, 100)))
    ff("-filter_complex", f"{picture};[r][b]concat=n=2,format=yuv420p[v];aevalsrc='(0.05+0.1*t)*sin(2*PI*440*t)':d=2:s=48000[a]",
       "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-crf", "8", "-c:a", "aac", "a.mp4", cwd=d)
    ff("-f", "lavfi", "-i", "sine=f=880:r=48000:d=2", "b.wav", cwd=d)
    ff("-f", "lavfi", "-i", "color=yellow:s=30x30", "-frames:v", "1", "l.png", cwd=d)
    (d / "c.srt").write_text("1\n00:00:00,100 --> 00:00:00,700\nFIRST\n\n2\n00:00:01,000 --> 00:00:01,800\nSECOND\n", encoding="utf-8")


def facts(f, d):
    p = json.loads(subprocess.run(["ffprobe", "-v", "error", "-show_streams", "-show_format", "-show_chapters", "-of", "json", f], cwd=d, capture_output=True, check=True).stdout)
    v = next(s for s in p["streams"] if s["codec_type"] == "video")
    kinds = sorted(s["codec_type"] for s in p["streams"] if s["codec_type"] != "data")
    chapters = [(round(float(c["start_time"]), 1), c.get("tags", {}).get("title")) for c in p["chapters"]]
    return (v["width"], v["height"], v["avg_frame_rate"], kinds, chapters, {k.lower(): x for k, x in p["format"].get("tags", {}).items()}.get("artist"))


def blocks(f, d):
    """Every frame as 16 by 9 blocks."""
    raw = ff("-i", f, "-map", "0:v:0", "-vf", "scale=16:9:flags=area,format=rgb24", "-fps_mode", "passthrough", "-f", "rawvideo", "-", cwd=d)
    return [raw[i:i + 432] for i in range(0, len(raw), 432)]


def levels(f, d):
    """How loud each tenth of a second is."""
    a = array.array("h", ff("-i", f, "-map", "0:a:0?", "-ac", "1", "-ar", "8000", "-f", "s16le", "-", cwd=d) if "audio" in facts(f, d)[3] else b"")
    parts = [a[i:i + 800] for i in range(0, len(a) - 799, 800)]
    return [max(-60.0, 20 * math.log10(math.sqrt(sum(x * x for x in p) / 800) / 32768 + 1e-9)) for p in parts]


def differ(one, two, d):
    """What is other in the one call's file; None: nothing."""
    a, b = facts(one, d), facts(two, d)
    if a != b:
        return f"{a} and {b}"
    a, b = blocks(one, d), blocks(two, d)
    if len(a) != len(b):
        return f"{len(a)} and {len(b)} frames"
    for i, (x, y) in enumerate(zip(a, b)):
        far = max(abs(p - q) for p, q in zip(x, y))
        if far > 14:
            return f"frame {i} is {far} of 255 off"
    if one.endswith("mp4"):
        a, b = levels(one, d), levels(two, d)
        if abs(len(a) - len(b)) > 1:
            return f"{len(a)} and {len(b)} tenths of sound"
        for i, (x, y) in enumerate(zip(a, b)):
            if abs(x - y) > 1.5:
                return f"at {i / 10} s it is {x:.1f} and {y:.1f} dB loud"
    return None


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", default="target/release/ffmpeg-skill")
    ap.add_argument("--part", default="1/1", help="2/3: the second third of the pairs")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--only", help="only pairs with this in them")
    ap.add_argument("--list", action="store_true", help="name the pairs for which one call is said")
    args = ap.parse_args()
    program = str(Path(args.program).resolve())
    k, n = map(int, args.part.split("/"))
    with tempfile.TemporaryDirectory(prefix="chains-") as at:
        d = Path(at)
        clip(d)
        env = dict(os.environ, FFMPEG_SKILL_CACHE=str(d / "cache"))

        def edit(*words):
            r = subprocess.run([program, "edit", *words, "--overwrite"], cwd=d, env=env, capture_output=True, text=True, encoding="utf-8")
            return r.returncode, r.stdout + r.stderr

        def first(i):
            return edit("a.mp4", "-o", f"f{i}.mp4", *shlex.split(FIRST[i]))

        def second(job):
            i, (then, ext) = job
            name = f"{FIRST[i]} | {then or 'nothing'} -> {ext}"
            two = f"s{i}_{SECOND.index((then, ext))}.{ext}"
            asked = [f"f{i}.mp4", "-o", two, *shlex.split(then)]
            # what is said is said before anything is made
            code, said = edit(*asked, "--dry-run")
            told = re.search(r"instead of \d+ times: ffmpeg-skill edit (.*)", said)
            if code or not told:
                return name, "refused" if code else "nothing said", ""
            code, said = edit(*asked)
            if code:
                return name, "WRONG", said.strip()[-300:]
            words, one = shlex.split(told[1]), "o" + two
            words[words.index("-o") + 1] = one
            code, said = edit(*words)
            other = f"exit {code}: {said.strip()[-300:]}" if code else differ(one, two, d)
            for f in (one, two):
                (d / f).unlink(missing_ok=True)
            return name, "WRONG" if other else "the same", other or ""

        with ThreadPoolExecutor(args.jobs) as pool:
            made = list(pool.map(first, range(len(FIRST))))
            broken = [f"{FIRST[i]}: {m[1][-300:]}" for i, m in enumerate(made) if m[0]]
            jobs = [(i, s) for i in range(len(FIRST)) for s in SECOND if not args.only or args.only in f"{FIRST[i]} | {s[0]}"][k - 1::n]
            rows = list(pool.map(second, jobs))
    for b in broken:
        print(f"WRONG {b}")
    count = {}
    for name, what, why in rows:
        count[what] = count.get(what, 0) + 1
        if what == "WRONG" or args.list and what == "the same":
            print(f"{what} {name}\n      {why}".rstrip())
    print(f"{len(rows)} pairs: " + ", ".join(f"{v} {k}" for k, v in sorted(count.items())))
    # a rule that says nothing any more is a defect too
    if not args.only and count.get("the same", 0) < 300 / n:
        print("WRONG: hardly any call is said")
        return 1
    return bool(broken or count.get("WRONG"))


if __name__ == "__main__":
    sys.exit(main())
