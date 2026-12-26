#!/usr/bin/env python3
"""The same call once more: is the first answer given again only while every file it was made from is what it was?

    python3 tests/stale.py --program target/release/ffmpeg-skill [--only TEXT] [--jobs 3]

Each call is made, one of the files it reads is changed, and it is made again: what comes out has to be what comes out
with no cache at all. A file is changed as an editor does it, and so that its size and the time it was written stay what
they were. A file that was not there and is there now counts as changed. A call whose files are as they were is not done
twice, and one with --no-cache is."""
import argparse
import concurrent.futures as futures
import json
import os
import shutil
import subprocess
import sys
import tempfile

CUES = "1\n00:00:00,100 --> 00:00:01,900\n{}\n\n2\n00:00:02,000 --> 00:00:02,900\nSecond line\n"
WORDS = '{{"words": [{{"word": "One", "start": 0.1, "end": {}}}, {{"word": "two", "start": {}, "end": 1.9}}]}}'
EDIT = "edit in.mp4 -o out.mp4"
SHORT = "make short in.mp4 -o out.mp4 --no-picture --preset ultrafast"
# the call, the file that changes, what it holds first and then (None: it is not there)
CASES = [
    (f"{EDIT} --captions c.srt", "c.srt", CUES.format("AAAAA"), CUES.format("BBBBB")),
    (f"{EDIT} --captions c.srt --first 2", "c.srt", CUES.format("AAAAA"), CUES.format("BBBBB")),
    (f"{EDIT} --music m.wav", "m.wav", "tone 440", "tone 660"),
    (f"{EDIT} --audio m.wav", "m.wav", "tone 440", "tone 660"),
    (f"{EDIT} --logo l.bmp", "l.bmp", "color red", "color blue"),
    (f"{EDIT} --chapters ch.txt", "ch.txt", "0:00 One\n0:01 Two\n", "0:00 Six\n0:01 Ten\n"),
    ("edit big.avi -o out.mp4 --last 1", "big.avi", "film red", "film blue"),
    ("edit in.mp4 big.avi@0-1 -o out.mp4 --size 320x180", "big.avi", "film red", "film blue"),
    (f"{SHORT} --captions c.srt", "c.srt", CUES.format("AAAAA"), CUES.format("BBBBB")),
    (f"{SHORT} --captions c.srt", "c.words.json", WORDS.format(1.5, 1.5), WORDS.format(0.4, 0.4)),
    (f"{SHORT} --captions c.srt", "c.words.json", None, WORDS.format(0.4, 0.4)),
    (f"{SHORT} --captions c.srt --edit e.json", "e.json", '{"title": "AAAA"}', '{"title": "BBBB"}'),
    ("make short big.avi -o out.mp4 --no-picture --preset ultrafast --captions off", "big.avi", "film red", "film blue"),
]


def run(*words, folder):
    return subprocess.run(words, cwd=folder, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=170)


def ff(folder, *words):
    r = run("ffmpeg", "-nostdin", "-v", "error", "-y", *words, folder=folder)
    if r.returncode:
        raise SystemExit(r.stderr)


def put(folder, name, what):
    """The content a line of CASES speaks of."""
    path = os.path.join(folder, name)
    kind, _, of = (what or "").partition(" ")
    if what is None:
        if os.path.exists(path):
            os.remove(path)
    elif kind == "tone":
        ff(folder, "-f", "lavfi", "-i", f"sine={of}:d=3", "-bitexact", name)
    elif kind == "color":
        ff(folder, "-f", "lavfi", "-i", f"color={of}:s=60x60", "-frames:v", "1", name)
    elif kind == "film":  # not packed, so both are as large, and too large to be known by all that is in it
        ff(folder, "-f", "lavfi", "-i", f"color={of}:s=320x180:r=25:d=3", "-f", "lavfi", "-i", "sine=300:d=3", "-c:v", "rawvideo",
           "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", "-bitexact", name)
    else:
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(what)


def came_out(folder):
    """Every picture, every sample and the chapters."""
    r = run("ffmpeg", "-nostdin", "-v", "error", "-i", "out.mp4", "-map", "0:v?", "-map", "0:a?", "-f", "streamhash", "-hash", "md5", "-",
            folder=folder)
    c = run("ffprobe", "-v", "error", "-show_chapters", "-of", "json", "out.mp4", folder=folder)
    return r.stdout + c.stdout


def case(program, film, one, hidden):
    """What is wrong with it; None where a file cannot be changed that way."""
    line, name, first, then = one
    if hidden and (first is None or name == "big.avi" and os.name == "nt"):  # Windows does not say when a file was touched
        return None
    with tempfile.TemporaryDirectory() as folder:
        shutil.copy(film, os.path.join(folder, "in.mp4"))
        put(folder, "c.srt", CUES.format("One two"))
        put(folder, name, first)
        kept, none = os.path.join(folder, "cache"), os.path.join(folder, "none")

        def call(cache, *more):
            r = subprocess.run([program, *line.split(), "--overwrite", "--json", *more], cwd=folder, capture_output=True, text=True,
                               encoding="utf-8", errors="replace", timeout=170, env=dict(os.environ, FFMPEG_SKILL_CACHE=cache))
            if r.returncode:
                raise SystemExit(f"{line}: {(r.stdout + r.stderr)[-400:]}")
            return json.loads(r.stdout).get("made_before", False), came_out(folder)

        _, before = call(kept)
        again, same = call(kept)
        path = os.path.join(folder, name)
        was = os.stat(path) if first is not None else None
        put(folder, name, then)
        if hidden:
            os.utime(path, ns=(was.st_atime_ns, was.st_mtime_ns))
            if os.stat(path).st_size != was.st_size:
                return None
        reused, after = call(kept)
        _, meant = call("off")
        bad = {
            "the same call with the same files was done twice": not again or same != before,
            "the change makes no difference: the case is no good": meant == before,
            "it is still made from the old file": after != meant,
            "it says that nothing has changed": reused,
        }
        if line.startswith("make") and name == "c.srt" and not hidden:
            fresh = [call(where, "--no-cache")[0] for where in (kept, none, none)]
            bad["--no-cache gave an answer that was kept"] = any(fresh)
        return [b for b, so in bad.items() if so]


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--program", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--jobs", type=int, default=3)
    a = ap.parse_args()
    program = os.path.abspath(a.program)
    with tempfile.TemporaryDirectory() as folder:
        film = os.path.join(folder, "in.mp4")
        ff(folder, "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=3", "-f", "lavfi", "-i", "sine=300:d=3", "-c:v", "libx264", "-preset",
           "ultrafast", film)
        todo = [(one, hidden) for one in CASES if a.only in one[0] + one[1] for hidden in (False, True)]
        with futures.ThreadPoolExecutor(a.jobs) as pool:
            all_ = list(pool.map(lambda t: case(program, film, *t), todo))
    done = wrong = 0
    for ((line, name, first, _), hidden), bad in zip(todo, all_):
        if bad is None:
            continue
        done += 1
        wrong += bool(bad)
        how = "size and time as they were" if hidden else "not there before" if first is None else "changed by an editor"
        for b in bad:
            print(f"{line} ({name}, {how}): {b}")
    print(f"{done - wrong} of {done} right")
    return wrong > 0 or done == 0


if __name__ == "__main__":
    sys.exit(main())
