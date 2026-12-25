#!/usr/bin/env python3
"""What docs/brief-5.0.md promises of `doctor` and `make short`, proved on real footage by programs that are not
ffmpeg-skill: OpenCV's cascades look for the face, faster-whisper listens for the words, ffmpeg measures the sound.

    python3 benchmarks/proofs.py --program target/release/ffmpeg-skill --footage ../ffmpeg-skill/demos/footage --out FOLDER [--long TALK]

`pip install "opencv-python-headless<5" faster-whisper` for two of the measurements; what cannot be measured is said to be
"not measured", and counts as not proved. FOLDER keeps the clips, their before-and-after pictures and proofs.json: open the
pictures, no script can say that a clip looks good.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

TALKS = (("veo_talk_en.mp4", "en"), ("ai_talk_en.mp4", "en"), ("veo_pause_en.mp4", "en"), ("veo_talk_ja.mp4", "ja"), ("ai_talk.mp4", "ja"))


def run(argv, **more):
    at = time.time()
    p = subprocess.run([str(a) for a in argv], capture_output=True, text=True, **more)
    return p, round(time.time() - at, 2)


def first_minute(a):
    """`doctor` where there is nothing but ffmpeg: no Python, no Node, a home of its own."""
    with tempfile.TemporaryDirectory() as t:
        t = Path(t)
        (t / "bin").mkdir()
        (t / "home").mkdir()
        env = {"PATH": str(t / "bin"), "HOME": str(t / "home")}
        for n in ("apt-get", "pacman", "apk", "brew", "sudo"):  # what such a machine has to get one with
            if shutil.which(n):
                os.symlink(shutil.which(n), t / "bin" / n)
        bare, _ = run([a.program, "doctor"], env=env)
        for n in ("ffmpeg", "ffprobe"):
            os.symlink(shutil.which(n), t / "bin" / n)
        full, took = run([a.program, "doctor"], env=env)
        edit, _ = run([a.program, "edit", a.footage / "veo_sea.mp4", "-o", t / "o.mp4", "--first", "2", "--frame", "1:1"], env=env)
    yield "without ffmpeg it names the command to run", bare.returncode != 0 and "->" in bare.stdout, bare.stdout.strip().splitlines()[:3]
    yield "with ffmpeg alone it is ready within a second", full.returncode == 0 and took < 1, [took, *full.stdout.splitlines()[:1]]
    yield "an edit runs there", edit.returncode == 0, edit.stdout.strip().splitlines()[:2]


def faces(clip):
    """In how many of five pictures a second another finder sees a face, and whether all of it is in the frame."""
    import cv2
    at = cv2.data.haarcascades
    front = [cv2.CascadeClassifier(f"{at}haarcascade_{n}.xml") for n in ("frontalface_alt2", "frontalface_default")]
    side = cv2.CascadeClassifier(f"{at}haarcascade_profileface.xml")
    video, n, looked, seen = cv2.VideoCapture(str(clip)), 0, 0, 0
    every = max(1, round(video.get(cv2.CAP_PROP_FPS) / 5))
    while True:
        ok, picture = video.read()
        if not ok:
            return looked, seen
        if n % every == 0:
            k = 540 / min(picture.shape[:2])
            grey = cv2.equalizeHist(cv2.cvtColor(cv2.resize(picture, None, fx=k, fy=k), cv2.COLOR_BGR2GRAY))
            tries = [(c, grey) for c in front] + [(side, grey), (side, cv2.flip(grey, 1))]
            looked += 1
            seen += any(len(c.detectMultiScale(g, 1.05, 4, minSize=(65, 65))) for c, g in tries)
        n += 1


def words(clip, lang, model={}):
    from faster_whisper import WhisperModel
    listener = model.setdefault("small", WhisperModel("small", device="cpu", compute_type="int8", cpu_threads=2))
    parts, _ = listener.transcribe(str(clip), language=lang, word_timestamps=True, condition_on_previous_text=False)
    return [(w.start, w.end, w.word) for s in parts for w in s.words]


def rests(clip, least=0.15, below=-32):
    """Where nobody speaks in a clip at -14 LUFS: (from, to), by the level of each twentieth of a second."""
    p, _ = run(["ffmpeg", "-v", "error", "-i", clip, "-af", "aresample=16000,asetnsamples=n=800,astats=metadata=1:reset=1:measure_perchannel=none:"
                "measure_overall=RMS_level,ametadata=mode=print:key=lavfi.astats.Overall.RMS_level:file=-", "-f", "null", "-"])
    quiet = [level == "-inf" or float(level) < below for level in re.findall(r"RMS_level=(-?[\d.]+|-inf)", p.stdout)]
    out, since = [], None
    for i, q in enumerate([*quiet, False]):
        if q and since is None:
            since = i
        elif not q and since is not None:
            if (i - since) * 0.05 >= least:
                out.append((round(since * 0.05, 2), round(i * 0.05, 2)))
            since = None
    return out


def late(captions, heard, quiet):
    """How far each caption's start is from the first of its words, as the other listener timed it. It often lets a word
    begin in the rest before it; a word that a rest runs through begins where the rest ends."""
    plain = lambda t: re.sub(r"[\W_]+", "", t.lower())  # noqa: E731
    begins = lambda s, e: max([s, *(b for a, b in quiet if a >= s - 0.05 and b < e)])  # noqa: E731
    letters = [(begins(s, e), c) for s, e, w in heard for c in plain(w)]
    said, at, out = "".join(c for _, c in letters), 0, []
    for start, _, text in captions:
        found = next((p for n in (8, 5, 3) if (p := said.find(plain(text)[:n], at)) >= 0), None)
        if found is not None:
            out.append(round(start - letters[found][0], 2))
            at = found + 1
    return out


def sound(clip):
    """Loudness, and the longest stretch without a sound in the finished clip."""
    level = run(["ffmpeg", "-hide_banner", "-nostats", "-i", clip, "-af", "ebur128", "-f", "null", "-"])[0].stderr
    return float(re.findall(r"I:\s+(-?[\d.]+) LUFS", level)[-1]), max((round(b - a, 2) for a, b in rests(clip)), default=0.0)


def measured(f, *args):
    try:
        return f(*args)
    except ImportError as e:
        return f"not measured: {e.name} is not installed"


def talks(a):
    """One call for each clip somebody talks in, and its result measured by others."""
    for name, lang in TALKS:
        clip = a.out / name.replace(".mp4", "_short.mp4")
        p, took = run([a.program, "make", "short", a.footage / name, "-o", clip, "--overwrite", "--json", "--details", "--no-cache"])
        if p.returncode:
            yield name, False, p.stderr.strip().splitlines()[-2:]
            continue
        d = json.loads(p.stdout)
        size = f"{d['probe']['video']['width']}x{d['probe']['video']['height']}"
        encodes = sum("libx264" in c for c in d["commands"])
        found, heard = measured(faces, clip), measured(words, clip, lang)
        apart = late(d["captions"], heard, rests(clip)) if isinstance(heard, list) else heard
        lufs, rest = sound(clip)
        ok = (d["passed"] and size == "1080x1920" and encodes == 1 and isinstance(found, tuple) and found[0] == found[1] and isinstance(apart, list)
              and len(apart) >= 0.75 * len(d["captions"]) and all(abs(x) <= 0.15 for x in apart) and abs(lufs + 14) <= 1 and rest <= 0.6)
        yield name, ok, {"seconds": took, "from": d["source_seconds"], "to": d["probe"]["duration"], "size": size, "encodes": encodes,
                         "pictures with a face, of those looked at": found, "captions": len(d["captions"]),
                         "a caption starts this long after its word": apart, "LUFS": lufs, "longest rest": rest}


def again(a):
    """Another title and another colour: what was heard and seen is kept."""
    call = [a.program, "make", "short", a.footage / "ai_talk_en.mp4", "-o", a.out / "again.mp4", "--overwrite"]
    env = dict(os.environ, FFMPEG_SKILL_CACHE=tempfile.mkdtemp())
    def kept():
        """What was heard and seen, each as the file it was written to: one written anew is another file. (Its time tells when it was last used.)"""
        files = [f for f in Path(env["FFMPEG_SKILL_CACHE"]).rglob("*") if f.name.startswith(("heard-", "seen-", "voice-", "words-"))]
        return {f.name: f.stat().st_ino for f in files}
    first, slow = run(call, env=env)
    before = kept()
    second, quick = run([*call, "--title", "Three ideas", "--accent", "orange"], env=env)
    after = kept()
    shutil.rmtree(env["FFMPEG_SKILL_CACHE"], ignore_errors=True)
    yield "the second call listens and looks no more", first.returncode == second.returncode == 0 and before == after and len(before) > 1 and quick < slow, [slow, quick, sorted(n.split("-")[0] for n in before)]


def long_talk(a):
    """A talk of minutes: the first call answers with its sentences, the second names those to keep."""
    if not a.long:
        yield "two calls", None, "not measured: --long names a talk of several minutes"
        return
    listed, one = run([a.program, "make", "short", a.long, "--sentences", "--json"])
    said = json.loads(listed.stdout)["sentences"] if listed.returncode == 0 else []
    keep, seconds = [], 0.0
    for number, long, text in said:  # what an agent would choose: whole sentences, one after the other, under a minute
        if len(text) > 40 and seconds + long < 55:
            keep.append(str(number))
            seconds += long
    clip = a.out / "long_short.mp4"
    made, two = run([a.program, "make", "short", a.long, "-o", clip, "--keep", ",".join(keep), "--overwrite", "--json"])
    d = json.loads(made.stdout) if made.returncode == 0 else {}
    length = 999.0
    if d:  # of the file itself, not of what the answer says of it
        asked, _ = run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", clip])
        length = float(asked.stdout.strip() or 999)
    yield "two calls bring it under a minute", bool(d.get("passed")) and length <= 60, {
        "sentences": len(said), "kept": len(keep), "to": length, "seconds of each call": [one, two], "said": made.stderr.strip().splitlines()[-2:] if not d else None}


PROOFS = {"first": first_minute, "talks": talks, "again": again, "long": long_talk}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", type=Path, required=True)
    ap.add_argument("--footage", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--long", type=Path)
    ap.add_argument("--only", choices=PROOFS, action="append")
    a = ap.parse_args()
    a.program, a.footage = a.program.resolve(), a.footage.resolve()
    a.out.mkdir(parents=True, exist_ok=True)
    kept, failed = {}, 0
    for name in a.only or PROOFS:
        print(PROOFS[name].__doc__.strip().splitlines()[0])
        for what, ok, seen in PROOFS[name](a):
            failed += ok is not True
            print(f"  {'proved' if ok else 'not measured' if ok is None else 'NOT PROVED'}  {what}\n      {json.dumps(seen, ensure_ascii=False)}", flush=True)
            kept.setdefault(name, []).append({"what": what, "proved": ok, "seen": seen})
    (a.out / "proofs.json").write_text(json.dumps(kept, indent=1, ensure_ascii=False), encoding="utf-8")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
