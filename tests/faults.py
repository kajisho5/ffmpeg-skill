#!/usr/bin/env python3
"""What happens when something goes wrong half-way.

    python3 tests/faults.py --program target/release/ffmpeg-skill [--clip talk.mp4] [--kills 20]

Each call is made again and again with an ffmpeg that fails: the first time it is started, then the second time, and
so on (then ffprobe the same way). A run may end with an error, or say with a warning what is missing, or write
exactly what it writes when nothing fails. What it may not do is write something else and say that all is well.

Then the calls are killed at random moments. Afterwards there is no half file where the output goes, and the same
call works at once."""
import argparse
import array
import hashlib
import json
import math
import os
import random
import shutil
import signal
import subprocess
import sys
import tempfile
import time

CALLS = [
    "edit IN -o out.mp4 --from 1 --to 5",
    "edit IN -o out.mp4 --from 1 --to 5 --frame 9:16 --lufs -14 --title Hello",
    "edit IN IN -o out.mp4 --crossfade 0.5 --music song.mp3",
    "edit IN -o out.mp4 --to 4 --smaller",
    "edit IN -o out.gif --to 3 --width 200",
    "edit IN -o out.jpg --at 2",
    "look IN -o out.png",
    "cut IN -o out.mp4 --start 1 --end 4",
    "silence IN -o out.mp4",
    "loudness IN -o out.mp4",
    "crop IN -o out.mp4 --rect 200x200+10+10",
    "caption IN --srt words.srt -o out.mp4",
    "join IN IN -o out.mp4",
]
TALKED = ["make short IN -o out.mp4", "edit IN -o out.mp4 --no-pauses --captions auto"]
FAKE = """#!/usr/bin/env python3
import fcntl, os, sys
with open({count!r}, "a+") as f:
    fcntl.flock(f, fcntl.LOCK_EX); f.seek(0); n = len(f.read()) + 1; f.write("."); f.flush()
if n == {nth}:
    sys.stderr.write("[error] made to fail by the test\\nError while decoding: Input/output error\\n"); sys.exit(187)
os.execv({real!r}, [{real!r}, *sys.argv[1:]])
"""


def print_of(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest() if os.path.isfile(path) else None


def seen_and_heard(path):
    """The file as small grey pictures and as its loudness ten times a second."""
    quiet = ["ffmpeg", "-nostdin", "-v", "error", "-i", path]
    look = [*quiet, "-map", "0:v:0?", "-fps_mode", "passthrough", "-vf", "scale=32:18:flags=area,format=gray", "-f", "rawvideo", "-"]
    hear = [*quiet, "-map", "0:a:0?", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"]
    pictures = subprocess.run(look, capture_output=True).stdout
    sound = array.array("h", subprocess.run(hear, capture_output=True).stdout)
    loud = [math.sqrt(sum(v * v for v in sound[i:i + 800:4]) / 200) for i in range(0, len(sound) - 800, 800)]
    return pictures, loud


def alike(a, b):
    """Made another way, and still the same to look at and to listen to."""
    if not os.path.isfile(a) or not os.path.isfile(b):
        return False
    (p, s), (q, t) = seen_and_heard(a), seen_and_heard(b)
    if abs(len(p) - len(q)) > 2 * 576 or abs(len(s) - len(t)) > 2:
        return False
    n = min(len(p), len(q))
    off = sum(abs(x - y) for x, y in zip(p[:n:7], q[:n:7])) / max(1, n // 7)
    return off < 4 and all(abs(x - y) < 300 + 0.15 * max(x, y) for x, y in zip(s, t))


def run(program, folder, call, env=None, **k):
    for n in os.listdir(folder):
        if n.startswith("out"):
            os.remove(os.path.join(folder, n))
    own = dict(os.environ, FFMPEG_SKILL_CACHE=os.path.join(folder, "cache"), **(env or {}))
    return subprocess.run([program, *call.split()], cwd=folder, env=own, capture_output=True, text=True, timeout=600, **k)


def failing(program, folder, call, which, out):
    """The call with the program `which` failing on its first, second, ... start. What it said wrongly."""
    shutil.rmtree(os.path.join(folder, "cache"), ignore_errors=True)
    r = run(program, folder, call)
    if r.returncode:
        return [f"it fails when nothing is wrong: {r.stderr[-300:]}"], 0
    right = print_of(os.path.join(folder, out))
    kept = os.path.join(folder, "right_" + out)
    shutil.copy(os.path.join(folder, out), kept)
    bad, n, fakes = [], 0, os.path.join(folder, "fake")
    while True:
        n += 1
        shutil.rmtree(fakes, ignore_errors=True)
        shutil.rmtree(os.path.join(folder, "cache"), ignore_errors=True)
        os.mkdir(fakes)
        count = os.path.join(fakes, "count")
        with open(os.path.join(fakes, which), "w") as f:
            f.write(FAKE.format(count=count, nth=n, real=shutil.which(which)))
        os.chmod(os.path.join(fakes, which), 0o755)
        r = run(program, folder, call, {"PATH": fakes + os.pathsep + os.environ["PATH"]})
        starts = os.path.getsize(count) if os.path.exists(count) else 0
        if starts < n:
            return bad, n - 1
        said = (r.stdout + r.stderr).lower()
        there = os.path.isfile(os.path.join(folder, out))
        if r.returncode == 0:
            told = "warning" in said or "\n!" in said or "note:" in said
            same = print_of(os.path.join(folder, out)) == right
            if not told and not same and not alike(os.path.join(folder, out), kept):
                bad.append(f"{which} fails at start {n}: exit 0, another result and not a word: {r.stdout[:200]!r}")
        elif there and "was written before this went wrong" not in said:
            bad.append(f"{which} fails at start {n}: exit {r.returncode}, and {out} is there")
        elif "panicked" in said:
            bad.append(f"{which} fails at start {n}: {r.stderr[-300:]}")
        # what failed must not be kept: the same call with everything in order is right again
        if n <= 6:
            r = run(program, folder, call)
            if r.returncode or print_of(os.path.join(folder, out)) != right:
                bad.append(f"after {which} failed at start {n} the same call is not right again: exit {r.returncode}")


def killed(program, folder, call, out, times, rnd):
    r = run(program, folder, call)
    right, bad = print_of(os.path.join(folder, out)), []
    # how long it takes with nothing kept from before: what was killed has kept nothing either
    shutil.rmtree(os.path.join(folder, "cache"), ignore_errors=True)
    os.remove(os.path.join(folder, out))
    began = time.monotonic()
    run(program, folder, call)
    long = time.monotonic() - began
    for _ in range(times):
        shutil.rmtree(os.path.join(folder, "cache"), ignore_errors=True)
        for n in os.listdir(folder):
            if n.startswith("out"):
                os.remove(os.path.join(folder, n))
        env = dict(os.environ, FFMPEG_SKILL_CACHE=os.path.join(folder, "cache"))
        p = subprocess.Popen([program, *call.split()], cwd=folder, env=env, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL, start_new_session=True)
        after = rnd.uniform(0.02, max(long, 0.3))
        time.sleep(after)
        how = rnd.choice([signal.SIGKILL, signal.SIGTERM, signal.SIGINT])
        try:
            # the program alone, as a shell's time limit does it
            os.kill(p.pid, how)
        except ProcessLookupError:
            pass
        p.wait()
        here = os.path.join(folder, out)
        if os.path.exists(here) and print_of(here) != right:
            bad.append(f"{how.name} after {after:.2f} s left a file that is not the whole one")
        began = time.monotonic()
        r = run(program, folder, call)
        if r.returncode or print_of(here) != right:
            bad.append(f"{how.name} after {after:.2f} s: the same call then ends with {r.returncode}: {r.stderr[-200:]}")
        elif left := [n for n in os.listdir(folder) if ".ffskill-" in n]:
            bad.append(f"{how.name} after {after:.2f} s: the same call then leaves {left}")
        elif time.monotonic() - began > 3 * long + 5:
            bad.append(f"{how.name} after {after:.2f} s: the same call then takes {time.monotonic() - began:.0f} s")
    return bad


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--program", required=True)
    ap.add_argument("--clip", help="somebody who talks and is seen: tries what listens and looks as well")
    ap.add_argument("--kills", type=int, default=12, help="times every third call is killed")
    ap.add_argument("--only", help="calls that hold this")
    a = ap.parse_args()
    program, bad, starts = os.path.abspath(a.program), [], 0
    rnd = random.Random(5)
    calls = [c for c in CALLS + (TALKED if a.clip else []) if not a.only or a.only in c]
    with tempfile.TemporaryDirectory() as folder:
        quiet = ["ffmpeg", "-nostdin", "-v", "error", "-y"]
        clip = os.path.join(folder, "in.mp4")
        if a.clip:
            shutil.copy(a.clip, clip)
        else:
            subprocess.run([*quiet, "-f", "lavfi", "-i", "testsrc2=s=480x270:r=24:d=6", "-f", "lavfi", "-i",
                            "sine=400:d=6,volume='if(between(t,2,3),0,0.5)':eval=frame", "-shortest", "-c:v", "libx264",
                            "-preset", "ultrafast", "-pix_fmt", "yuv420p", clip], check=True)
        subprocess.run([*quiet, "-f", "lavfi", "-i", "sine=700:d=9", os.path.join(folder, "song.mp3")], check=True)
        with open(os.path.join(folder, "words.srt"), "w") as f:
            f.write("1\n00:00:00,500 --> 00:00:02,000\nHello\n")
        for i, c in enumerate(calls):
            c = c.replace("IN", "in.mp4")
            out = c.split(" -o ")[1].split()[0]
            found, note = [], []
            for which in ("ffmpeg", "ffprobe"):
                b, n = failing(program, folder, c, which, out)
                found += b
                starts += n
                note.append(f"{n} {which}")
            if (i % 3 == 1 or a.only) and a.kills:
                found += killed(program, folder, c, out, a.kills, rnd)
                note.append(f"{a.kills} kills")
            print(f"{'ok ' if not found else 'BAD'} {c}  ({', '.join(note)})", flush=True)
            for f in found:
                print("    " + f, flush=True)
            bad += found
    print(json.dumps({"calls": len(calls), "failures_tried": starts, "wrong": len(bad)}))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
