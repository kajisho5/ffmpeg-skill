#!/usr/bin/env python3
"""Several agents at the same time: what has to be so when many of them use `caption --split`, `--part` and
`--merge` on one video, run the same `batch`, or look at a part each. Needs the speech model (FFMPEG_SKILL_MODELS) and a video in which somebody talks for a
few minutes, with captions of its own for the checks that need no listening.

    python3 tests/parts.py --program target/release/ffmpeg-skill --talk TALK.mp4 [--language en] [--quick]
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("--program", type=Path, required=True)
ap.add_argument("--talk", type=Path, required=True)
ap.add_argument("--language", default="en")
ap.add_argument("--quick", action="store_true", help="leave out what listens to the video more than once")
args = ap.parse_args()
PROGRAM, TALK = args.program.resolve(), args.talk.resolve()

failed = []


def say(what, good, more=""):
    print(("ok    " if good else "FAIL  ") + what + (f"  ({more})" if more else ""), flush=True)
    if not good:
        failed.append(what)


class Desk:
    """A folder with the talk in it and a cache of its own."""

    def __init__(self, cache=None):
        self.at = Path(tempfile.mkdtemp(prefix="parts-"))
        os.link(TALK, self.at / "talk.mp4") if TALK.stat().st_dev == self.at.stat().st_dev else shutil.copy(TALK, self.at / "talk.mp4")
        self.env = dict(os.environ, FFMPEG_SKILL_CACHE=str(cache or self.at / "cache"))

    def start(self, *words, tool="caption", video="talk.mp4"):
        return subprocess.Popen([PROGRAM, tool, video, *words, "--json"], cwd=self.at, env=self.env, text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def end(self, run):
        out, err = run.communicate(timeout=600)
        try:
            doc = json.loads(out)
        except ValueError:
            doc = {"status": "no document", "stdout": out[-500:], "stderr": err[-500:]}
        return run.returncode, doc

    def call(self, *words, **how):
        return self.end(self.start(*words, **how))

    def files(self, folder="talk.parts"):
        return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted((self.at / folder).iterdir())}

    def part(self, k, folder="talk.parts"):
        return self.at / folder / f"part-{k:03}.srt"

    def drop(self):
        shutil.rmtree(self.at)


def cues(path):
    out = []
    for block in re.split(r"\n\s*\n", Path(path).read_text(encoding="utf-8").strip()):
        lines = block.split("\n")
        at = [sum(float(x) * f for x, f in zip(re.split("[:,]", t.strip()), (3600, 60, 1, .001))) for t in lines[1].split("-->")]
        out.append((at[0], at[1], " ".join(lines[2:])))
    return out


def words(all_cues):
    return re.sub(r"[^\w' ]", "", " ".join(c[2] for c in all_cues).lower()).split()


def error(doc):
    e = doc.get("error") or {}
    return e.get("reason"), (e.get("message") or ""), (e.get("details") or {})


# --- with captions that are there already: nothing listens, so this takes seconds
def without_listening():
    d = Desk()
    seconds = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", d.at / "talk.mp4"],
                                   capture_output=True, text=True).stdout)
    n = int(seconds // 5)
    stamp = lambda t: f"{int(t // 3600):02}:{int(t // 60 % 60):02}:{int(t % 60):02},{round(t * 1000) % 1000:03}"  # noqa: E731
    (d.at / "own.srt").write_text("".join(f"{i + 1}\n{stamp(i * 5 + .5)} --> {stamp(i * 5 + 4.5)}\nLine {i + 1} about ffmpeg.\n\n" for i in range(n)))
    rc, doc = d.call("--srt", "own.srt", "--split", "4")
    table = json.loads((d.at / "talk.parts/parts.json").read_text())
    p = table["parts"]
    say("the parts lie from the beginning to the end without a gap", rc == 0 and len(p) == 4 and p[0]["start"] == 0
        and abs(p[-1]["end"] - seconds) < .002 and all(a["end"] == b["start"] for a, b in zip(p, p[1:])), [q["end"] for q in p])
    say("no cue is divided or lost", sum((cues(d.part(k)) for k in range(1, 5)), []) == cues(d.at / "own.srt"))
    before = d.files()
    rc, doc = d.call("--srt", "own.srt", "--split", "4")
    say("a second --split changes nothing", rc == 0 and d.files() == before and all(q.get("kept") for q in doc["parts"]))
    e = Desk()
    shutil.copy(d.at / "own.srt", e.at)
    e.call("--srt", "own.srt", "--split", "4")
    say("the same video and the same call give the same table", e.files() == before)
    e.drop()

    # what stops a merge, and that it names the part
    good = {k: d.part(k).read_text() for k in range(1, 5)}

    def broken(what, k, text, *must):
        if text is None:
            d.part(k).unlink()
        else:
            d.part(k).write_text(text)
        rc, doc = d.call("--merge", "-o", "out.srt")
        reason, message, details = error(doc)
        fine = rc != 0 and reason == "parts_not_ready" and details.get("parts") == [k] and all(m in message for m in must)
        say(f"{what} stops the merge and names part {k}", fine and not (d.at / "out.srt").exists(), message[:150])
        d.part(k).write_text(good[k])

    broken("a missing file", 3, None, "not there")
    broken("a caption outside its part", 2, good[2] + f"99\n{stamp(p[1]['end'] - 1)} --> {stamp(p[1]['end'] + 3)}\nToo long.\n\n", "after this part does")
    blocks = good[4].strip().split("\n\n")
    broken("two captions at the same time", 4, "\n\n".join([blocks[0], blocks[1], blocks[1], *blocks[2:]]) + "\n", "begins before caption")
    broken("a line without its time", 1, good[1].replace("\nLine 2", "\n\nLine 2"), "has no time")
    broken("a time nobody can read", 1, good[1].replace(" --> ", " --> x", 1), "cannot be read")
    rc, doc = d.call("--merge", "-o", "out.srt")
    say("as they should be, they are put together", rc == 0 and cues(d.at / "out.srt") == cues(d.at / "own.srt"), doc.get("error"))

    # the glossary
    (d.at / "names.txt").write_text("FFmpeg\n")
    d.part(2).write_text(good[2].replace("ffmpeg", "FFmpeg"))
    rc, doc = d.call("--merge", "--glossary", "names.txt", "-o", "names.srt")
    reason, message, details = error(doc)
    say("a name written two ways is found in the parts that have it wrong", details.get("parts") == [1, 3, 4] and "FFmpeg" in message, message[:120])

    # one part again
    d.part(2).write_text("broken")
    others = {k: v for k, v in d.files().items() if k != "part-002.srt"}
    rc, doc = d.call("--srt", "own.srt", "--part", "2")
    say("a part that is there is not written over by itself", rc != 0 and error(doc)[0] == "output_exists" and d.part(2).read_text() == "broken")
    rc, doc = d.call("--srt", "own.srt", "--part", "2", "--overwrite")
    say("one part is made again and the others stay as they are", rc == 0 and d.part(2).read_text() == good[2]
        and {k: v for k, v in d.files().items() if k != "part-002.srt"} == others)
    rc, doc = d.call("--srt", "own.srt", "--split", "3")
    say("another division does not take the place of this one", rc != 0 and error(doc)[0] == "other_parts" and d.part(2).read_text() == good[2])
    d.drop()


def at_the_same_time():
    d = Desk()
    language = ["--language", args.language]
    began = time.time()
    runs = [d.start("--split", "4", "--part", str(k), *language) for k in range(1, 5)]
    done = [d.end(r) for r in runs]
    took = time.time() - began
    say("four agents make their parts at the same time", all(rc == 0 for rc, _ in done) and len(d.files()) == 5, f"{took:.1f} s")
    four = d.files()

    # what one agent does leaves the files of the others alone, byte for byte
    d.part(1).write_text("nothing")
    d.end(d.start("--part", "1", "--overwrite", *language))
    say("the parts of the others are the same to the byte", {k: v for k, v in d.files().items() if k != "part-001.srt"} == {k: v for k, v in four.items() if k != "part-001.srt"})

    if args.quick:
        return d.drop()
    e = Desk()
    began = time.time()
    rc, doc = e.call("--split", "4", *language)
    alone = time.time() - began
    say("one call for all four writes the same files", rc == 0 and e.files() == four, f"{alone:.1f} s")
    rc, doc = e.call("--merge", "-o", "talk.srt")
    say("what was heard can be put together as it is", rc == 0, error(doc)[1][:200])
    whole = Desk(cache=e.at / "cache")
    rc, doc = whole.call("--transcribe", "-o", "talk.srt", *language)
    a, b = words(cues(e.at / "talk.srt")), words(cues(whole.at / "talk.srt"))
    say("no word is lost or there twice where the video was divided", a == b, f"{len(a)} words in parts, {len(b)} in one")
    e.drop()
    whole.drop()
    d.drop()


def one_batch():
    d = Desk()
    (d.at / "in").mkdir()
    for i in range(6):
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-ss", str(i), "-t", "2", "-i", TALK, "-vf", "scale=320:-2", "-c:v", "libx264",
                        "-preset", "ultrafast", "-c:a", "aac", d.at / f"in/c{i}.mp4"], check=True)
    (d.at / "r.json").write_text(json.dumps({"output_dir": str(d.at / "out"), "steps": [["proxy", "{in}", "-o", "{out}"]]}))
    for jobs in ("1", "3"):
        shutil.rmtree(d.at / "out", ignore_errors=True)
        done = [d.end(r) for r in [d.start("--recipe", "r.json", "--jobs", jobs, tool="batch", video="in") for _ in range(4)]]
        rows = [doc.get("items") or doc.get("results") or [] for _, doc in done]
        made = [sum(1 for r in rows for x in r if x["file"].endswith(f"c{i}.mp4") and not x.get("cached")) for i in range(6)]
        kept = json.loads((d.at / "out/.ffskill_cache.json").read_text())
        say(f"four runs of one batch, {jobs} at a time, make every file once and report all of them",
            made == [1] * 6 and all(rc == 0 and len(r) == 6 and all(x["ok"] for x in r) for (rc, _), r in zip(done, rows)) and len(kept) == 6, made)
    d.drop()


def parts_of_a_picture():
    d = Desk()
    done = [d.end(r) for r in [d.start("--part", f"{k}/4", "--tiles", "2x2", tool="look") for k in range(1, 5)]]
    say("four agents look at a quarter each, in pictures of their own", all(rc == 0 for rc, _ in done)
        and len({doc["output"] for _, doc in done}) == 4, [doc.get("output") for _, doc in done])
    d.drop()


without_listening()
one_batch()
parts_of_a_picture()
if os.environ.get("FFMPEG_SKILL_MODELS"):
    at_the_same_time()
print(f"{len(failed)} failed" if failed else "all as it has to be")
sys.exit(1 if failed else 0)
