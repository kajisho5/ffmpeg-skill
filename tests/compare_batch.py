"""batch's part of tests/compare.py: folders of short clips and the recipes run on them, each case run
by both versions in a folder of its own and everything compared: the document or the text, every line
on stderr, and every file the run leaves, the cache among them. The temp directory is a folder of the
case, so nothing outside the batch's own directories is allowed by being under /tmp; a case also
fails when either version leaves a new file in `outside/`, KNOWN_OUTSIDE excepted."""
import difflib
import hashlib
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import changes
from words import help_now as now

_AV = "-map 0:v -map 1:a -c:v libx264 -preset ultrafast -pix_fmt yuv420p -g 5 -c:a aac -shortest"
FIXTURES = [
    ("a.mp4", f"-f lavfi -i testsrc2=s=160x90:r=25:d=1 -f lavfi -i sine=f=440:r=48000:d=1 {_AV}"),
    ("b.mov", f"-f lavfi -i testsrc=s=160x90:r=25:d=1 -f lavfi -i sine=f=300:r=48000:d=1 {_AV}"),
    ("mute.mkv", "-f lavfi -i testsrc2=s=160x90:r=25:d=1 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -fflags +bitexact"),
    ("w.webm", "-f lavfi -i testsrc2=s=160x90:r=25:d=0.6 -c:v libvpx -b:v 100k -deadline realtime"),
    ("tone.wav", "-f lavfi -i sine=f=440:r=48000:d=1 -ac 2"),
    ("long.mp4", f"-f lavfi -i testsrc2=s=1280x720:r=30:d=60 -f lavfi -i sine=f=440:r=48000:d=60 {_AV}"),
    ("alpha.mov", "-f lavfi -i testsrc2=s=160x90:r=25:d=0.4 -vf format=rgba,colorchannelmixer=aa=0.5 -c:v qtrle"),
    ("logo.png", "-f lavfi -i color=c=red:s=20x20 -frames:v 1"),
]
TEXTS = {
    "bad.mp4": "not a video",
    "cues.txt": "0-0.4 Hello\n0.5-0.9 There\n",
    "subs.srt": "1\n00:00:00,000 --> 00:00:00,900\nHi\n\n",
    "ch.txt": "0:00 Intro\n",
}

# the folder every step works in, and a recipe's: "<d>" is the case's folder
_IN = ["in/a.mp4"]
_TWO = ["in/a.mp4", "in/b.mov"]
_PROXY = ["proxy.py", "{in}", "-o", "{out}", "--height", "72"]
_COPY = ["cut.py", "{in}", "--start", "0", "--end", "0.6", "-o", "{out}"]
_CUT = ["cut.py", "{in}", "--start", "0.1", "--end", "0.7", "--accurate", "-o", "{out}"]
_CHECK = ["check.py", "{in}", "--platform", "youtube"]
_PROBE = ["probe.py", "{in}"]
_RUN = ["in", "--recipe", "r.json"]
_DRY = _RUN + ["--dry-run"]


def R(*steps, **more):
    return {"r.json": {**({"steps": list(steps)} if steps else {}), **more}}


def V(value):
    """A recipe given as it is."""
    return {"r.json": value}


VALIDATION_CASES = [
    ("no arguments", {}, [], []),
    ("no recipe option", {}, _IN, ["in"]),
    ("an unknown option", R(_PROXY), _IN, _RUN + ["--job", "2"]),
    ("a folder that is not there", R(_PROXY), [], ["nowhere", "--recipe", "r.json"]),
    ("a folder that is a file", R(_PROXY), _IN, ["in/a.mp4", "--recipe", "r.json"]),
    ("a recipe that is not there", {}, _IN, _RUN),
    ("a recipe that is not JSON", V("{"), _IN, _RUN),
    ("a recipe that is a list", V("[]"), _IN, _RUN),
    ("a recipe nested too deep", V("[" * 70 + "]" * 70), _IN, _RUN),
    ("a misspelled key", R(_PROXY, ouput_dir="o"), _IN, _RUN),
    ("an unknown key", R(_PROXY, zzz=1), _IN, _RUN),
    *[(f"{k} of the wrong type", R(_PROXY, **{k: v}), _IN, _RUN)
      for k, v in (("glob", 3), ("project", ["p"]), ("output_dir", {"a": 1}), ("suffix", 1.5), ("ext", True))],
    ("a suffix with a slash", R(_PROXY, suffix="/../x"), _IN, _RUN),
    ("an ext with a backslash", R(_PROXY, ext="a\\b"), _IN, _RUN),
    ("an absolute glob", R(_PROXY, glob="/etc/*"), _IN, _RUN),
    ("a glob led by a backslash", R(_PROXY, glob="\\x"), _IN, _RUN),
    *[(f"clip_key {json.dumps(k)}", R(_PROXY, clip_key=k), _IN, _DRY) for k in (-1, True, 1.5, "1", "x", [1], None, " 0 ")],
    ("no steps", R(), _IN, _RUN),
    ("empty steps", V({"steps": []}), _IN, _RUN),
    ("steps that is a string", V({"steps": "proxy.py"}), _IN, _RUN),
    ("a step that is a string", V({"steps": ["proxy.py {in}"]}), _IN, _RUN),
    ("a step that is empty", V({"steps": [_PROXY, []]}), _IN, _RUN),
    ("a step that is an object", V({"steps": [{"a": 1}]}), _IN, _RUN),
    *[(f"a step running {s!r}", V({"steps": [[s, "{in}", "-o", "{out}"]]}), _IN, _RUN)
      for s in ("/bin/sh", "../x.py", "_contract.py", 3, None, "", "scripts/proxy.py")],
    ("the input folder as output_dir", R(_PROXY, output_dir="."), _IN, _RUN),
    ("the input folder by another name", R(_PROXY, output_dir="sub/.."), _IN + ["in/sub/a.mp4"], _RUN),
    ("the input folder through a link", R(_PROXY, output_dir="<d>/link"), _IN + ["link->in"], _RUN),
    *[(f"--jobs {j}", R(_PROXY), _IN, _DRY + ["--jobs", j]) for j in ("0", "-2", "x", "1.5", "auto", "AUTO", "1", "99", "")],
    ("--timeout below its range", R(_PROXY), _IN, _RUN + ["--timeout", "-1"]),
    ("--timeout 0", R(_PROXY), _IN, _DRY + ["--timeout", "0"]),
    ("--watch nan", R(_PROXY), _IN, _RUN + ["--watch", "nan"]),
    ("--watch 0", R(_PROXY), _IN, _DRY + ["--watch", "0"]),
    ("--no-hw", R(_PROXY), _IN, _DRY + ["--no-hw"]),
    ("two sources, one output", R(_PROXY, ext="mp4"), _IN + ["in/a.mov=b.mov"], _RUN),
    ("two sources, one output but for case", R(_PROXY, ext="mp4"), _IN + ["in/A.MOV=b.mov"], _RUN),
    ("two sources, one output, nothing written", R(_PROBE, ext="mp4"), _IN + ["in/a.mov=b.mov"], _DRY),
    ("an output that is an input", R(_PROXY, output_dir="sub", suffix="", glob="*.mp4"),
     ["in/sub/a.mp4", "in/a.mp4->sub/a.mp4"], _RUN),
    ("a work directory that is a file", R(_PROXY), _IN + ["f=cues.txt"], _RUN + ["--work", "f"]),
    ("an output_dir that is a file", R(_PROXY, output_dir="<d>/f"), _IN + ["f=cues.txt"], _RUN),
]

_MANY = ["in/a.mp4", "in/B.MOV=b.mov", "in/sub/c.mp4=a.mp4", "in/sub/deep/d.mp4=a.mp4", "in/.hid.mp4=a.mp4", "in/logo.png",
         "in/cues.txt", "in/[x].mp4=a.mp4", "e.mp4=a.mp4", "in/lnk.mp4->a.mp4", "in/gone.mp4->none.mp4", "in/dir.mp4/f.mp4=a.mp4",
         "in/slink->sub", "in/out/old.mp4=a.mp4"]
GLOB_CASES = [(f"glob {json.dumps(p)}", R(_PROBE, **({} if p is None else {"glob": p})), _MANY, _DRY)
              for p in (None, "", "*", "*.mp4", "*.MP4", "*.mov", "[ab].*", "[!a]*.mp4", "[[]x[]].mp4", "[!]x", "[x].mp4", "[]a].mp4", "?.mp4",
                        "sub/*.mp4", "./sub//c.mp4", "sub/", "**", "**/*.mp4", "**/deep/*", "*/**/*.mp4", "s*/c.mp4", "../*.mp4", "a**", "sub/**/",
                        ".", "nomatch*", "a.mp4", "A.mp4", "[a-c].mp4", "[c-a].mp4", "*[4v]", "out/*.mp4")]

_NAMES = [("suffix", ""), ("suffix", None), ("suffix", ".x y"), ("ext", "mkv"), ("ext", ".mp4"), ("ext", ""), ("output_dir", "o/p"),
          ("output_dir", "<d>/elsewhere"), ("output_dir", "../beside")]
RUN_CASES = [
    ("one step", R(_PROXY), _IN, _RUN),
    ("one step, text", R(_PROXY), _TWO, _RUN + ["NOJSON"]),
    ("one step, brief", R(_PROXY), _IN, _RUN + ["--json-brief", "NOJSON"]),
    ("one step, a dry run", R(_PROXY), _TWO, _DRY),
    ("one step, a dry run in text", R(_PROXY), _TWO, _DRY + ["NOJSON"]),
    ("two steps", R(_CUT, _PROXY), _TWO, _RUN),
    ("two steps, a dry run", R(_CUT, _PROXY), _TWO, _DRY),
    ("two steps, --jobs 2", R(_CUT, _PROXY), _TWO + ["in/c.mp4=a.mp4"], _RUN + ["--jobs", "2"]),
    ("two steps, --fast", R(_CUT, _PROXY), _IN, _RUN + ["--fast"]),
    ("three steps, a check last", R(_CUT, _PROXY, _CHECK), _IN, _RUN),
    ("a check last, the output there", R(_PROXY, _PROBE), _IN + ["in/out/a_out.mp4=a.mp4"], _RUN),
    ("a check last, the output there, a dry run", R(_PROXY, _PROBE), _IN + ["in/out/a_out.mp4=a.mp4"], _DRY),
    ("a check last, the output there, --overwrite", R(_PROXY, _PROBE), _IN + ["in/out/a_out.mp4=a.mp4"], _RUN + ["--overwrite"]),
    ("a check last on a webm", R(_PROXY, _PROBE), ["in/w.webm"], _RUN),
    ("a check first", R(_PROBE, _PROXY), _IN, _RUN),
    ("checks only", R(_PROBE, _CHECK), _TWO, _RUN),
    ("checks only, text", R(_CHECK), _TWO, _RUN + ["NOJSON"]),
    ("checks only, --jobs 2", R(_PROBE), _TWO, _RUN + ["--jobs", "2"]),
    ("checks only, on a file that is no video", R(_PROBE), _IN + ["in/bad.mp4"], _RUN),
    ("copied cuts", R(_COPY), _TWO, _RUN),
    ("copied and re-encoded cuts", R(_COPY, _CUT), _TWO, _RUN),
    ("cuts, a dry run", R(_COPY, _CUT), _IN, _DRY),
    ("cuts of several segments", R(["cut.py", "{in}", "--segments", "0-0.3,0.5-0.8", "-o", "{out}"]), _IN, _RUN),
    ("audio files", R(["loudness.py", "{in}", "-o", "{out}"], ["audio.py", "{in}", "--gain", "-3", "-o", "{out}"]), ["in/tone.wav"], _RUN),
    ("a source with no sound", R(_PROXY, ["loudness.py", "{in}", "-o", "{out}"]), ["in/mute.mkv"], _RUN),
    ("a webm source", R(_PROXY), ["in/w.webm"], _RUN),
    ("a webm source kept webm", R(_PROXY, ext="webm"), ["in/w.webm"], _RUN),
    ("a gif in the folder", R(_PROXY), ["in/a.gif=a.mp4"], _DRY),
    ("a name with spaces and quotes", R(_PROXY), ["in/it's a \"b\" ü.mp4=a.mp4"], _RUN),
    ("a name led by a dash", R(_PROXY), ["in/-x.mp4=a.mp4"], _RUN),
    ("an empty folder", R(_PROXY), ["in/cues.txt"], _RUN),
    ("an empty folder, text", R(_PROXY), ["in/cues.txt"], _RUN + ["NOJSON"]),
    ("a file that is no video", R(_PROXY), _TWO + ["in/bad.mp4"], _RUN),
    ("a file that is no video, text", R(_PROXY), _TWO + ["in/bad.mp4"], _RUN + ["NOJSON"]),
    ("a file that is no video, --jobs 2", R(_CUT, _PROXY), _TWO + ["in/bad.mp4"], _RUN + ["--jobs", "2"]),
    ("a step with a bad option", R(["proxy.py", "{in}", "-o", "{out}", "--nope"]), _TWO, _RUN),
    ("a step with a bad value", R(_PROXY, ["fit.py", "{in}", "--width", "-5", "-o", "{out}"]), _IN, _RUN),
    ("a step whose second tool fails", R(_PROXY, ["cut.py", "{in}", "--start", "50", "--end", "60", "-o", "{out}"]), _IN, _RUN),
    ("an output that is there", R(_PROXY), _TWO + ["in/out/a_out.mp4=a.mp4"], _RUN),
    ("an output that is there, --overwrite", R(_PROXY), _TWO + ["in/out/a_out.mp4=a.mp4"], _RUN + ["--overwrite"]),
    ("a step with --json of its own", R([*_PROXY, "--json"]), _IN, _RUN),
    ("a step with a bare --", R(["proxy.py", "-o", "{out}", "--height", "72", "--", "{in}"]), _IN, _RUN),
    ("a step with numbers", R(["proxy.py", "{in}", "-o", "{out}", "--height", 72]), _IN, _RUN),
    ("captions beside an intermediate", R(["caption.py", "{in}", "--text", "<d>/cues.txt", "-o", "{out}"], _PROXY), _IN, _RUN),
    ("captions beside the output", R(["caption.py", "{in}", "--text", "<d>/cues.txt", "-o", "{out}"]), _IN, _RUN),
    ("a sheet placed beside the source", R(["scenes.py", "{in}", "--sheet", "{in}.png"], _PROXY), _IN, _RUN),
    ("a step that names no {out}", R(["metadata.py", "{in}", "--title", "x"], _PROXY), _TWO, _RUN),
    ("a step that names no {out}, text", R(["metadata.py", "{in}", "--title", "x"]), _TWO, _RUN + ["NOJSON"]),
    ("a step that names no {out}, a dry run", R(["metadata.py", "{in}", "--title", "x"]), _TWO, _DRY),
    ("a step that names no {out}, --jobs 2", R(["metadata.py", "{in}", "--title", "x"]), _TWO + ["in/c.mp4=a.mp4"], _RUN + ["--jobs", "2"]),
    ("an export", R(["export.py", "{in}", "--preset", "youtube", "-o", "{out}"]), _IN, _RUN),
    *[(f"{k} {json.dumps(v)}", R(_PROXY, **{k: v}), _TWO, _RUN) for k, v in _NAMES],
    ("--work", R(_CUT, _PROXY), _IN, _RUN + ["--work", "w/x"]),
    ("--work absolute", R(_CUT, _PROXY), _IN, _RUN + ["--work", "<d>/w"]),
    ("--timeout that runs out", R(["proxy.py", "{in}", "-o", "{out}", "--height", "1080", "--quality", "1"]),
     ["in/long.mp4", "in/z.mp4=a.mp4", "in/zz.mp4=a.mp4"], _RUN + ["--timeout", "1"]),
    ("a recipe elsewhere", {"sub/r.json": R(_PROXY)["r.json"]}, _IN, ["in", "--recipe", "sub/r.json"]),
    ("the folder is .", {"in/r.json": R(_PROXY)["r.json"]}, _IN, ["CD:in", ".", "--recipe", "r.json"]),
    ("a render step", {"r.json": {"steps": [["render.py", "<d>/p.json"]]}, "p.json": {"output": "x.mp4", "clips": [{"src": "in/a.mp4"}]}},
     _IN, _RUN),
]

_P = {"clips": [{"src": "x"}], "output": "ignored.mp4"}


def PJ(project, **more):
    return {"r.json": {"project": "p.json", **more}, "p.json": project}


PROJECT_CASES = [
    ("a project", PJ({**_P, "clips": [{"src": "x", "in": 0.1, "out": 0.7}]}), _TWO, _RUN),
    ("a project, a dry run", PJ(_P), _TWO, _DRY),
    ("a project with no clips", PJ({"fit": {"width": 80, "height": 80}}), _IN, _RUN),
    ("a project with cues and music beside it", PJ({**_P, "captions": {"text": "cues.txt", "size": 14}, "audio": {"music": "tone.wav"}}),
     _IN + ["cues.txt", "tone.wav"], _RUN),
    ("a project's second clip", PJ({"clips": [{"src": "in2/b.mov"}, {"speed": 2}]}, clip_key=1), _IN + ["in2/b.mov"], _RUN),
    ("a project past its clips", PJ({"clips": [{"src": "in2/b.mov"}]}, clip_key="2"), _IN + ["in2/b.mov"], _RUN),
    ("a project that is not there", {"r.json": {"project": "no.json"}}, _TWO, _RUN),
    ("a project that is not JSON", PJ("{"), _IN, _RUN),
    ("a project that is a list", PJ("[]"), _IN, _RUN),
    ("a project whose clips are null", PJ({"clips": None}), _IN, _RUN),
    ("a project whose clips are a number", PJ({"clips": 3}), _IN, _RUN),
    *[(f"a project whose clip is {json.dumps(c)}", PJ({"clips": [c]}), _IN, _RUN) for c in ("x", None, 3, [1])],
    ("a project render refuses", PJ({**_P, "zzz": 1}), _TWO, _RUN + ["--jobs", "2"]),
    ("a project whose output is there", PJ(_P), _IN + ["in/out/a_out.mp4=a.mp4"], _RUN),
    ("a project, then edited", PJ({**_P, "captions": {"text": "cues.txt", "size": 14}}), _IN + ["cues.txt"],
     [_RUN, _RUN, ["WRITE:cues.txt=0-0.9 New\n"] + _RUN + ["--overwrite"]]),
    ("a project with a brand, then without its logo", PJ({**_P, "brand": "brand.json"}), _IN + ["brand.json={\"logo\": \"logo.png\"}", "logo.png"],
     [_RUN, _RUN, ["WRITE:brand.json={\"logo\": null}"] + _RUN + ["--overwrite"]]),
]

_CAP = ["caption.py", "{in}", "--srt", "<d>/subs.srt", "-o", "{out}"]
CACHE_CASES = [
    ("served from the cache", R(_PROXY), _TWO, [_RUN, _RUN]),
    ("served from the cache, text", R(_PROXY), _TWO, [_RUN, _RUN + ["NOJSON"]]),
    ("served from the cache, a dry run", R(_CUT), _TWO, [_RUN, _DRY]),
    ("one served, one planned", R(_COPY), _IN, [_RUN, ["WRITE:in/b.mov"] + _DRY]),
    ("two steps served from the cache", R(_CUT, _PROXY), _TWO, [_RUN, _RUN]),
    ("--force", R(_PROXY), _IN, [_RUN, _RUN + ["--force"], _RUN + ["--force", "--overwrite"]]),
    ("the output changed", R(_PROXY), _TWO, [_RUN, ["DAMAGE:in/out/a_out.mp4"] + _RUN, _RUN + ["--overwrite"], _RUN]),
    ("the output gone", R(_PROXY), _TWO, [_RUN, ["RM:in/out/a_out.mp4"] + _RUN, _RUN]),
    ("another recipe onto the same outputs", R(_PROXY), _IN,
     [_RUN, ["WRITE:r.json=" + json.dumps(R(_CUT)["r.json"])] + _RUN + ["--overwrite"], ["WRITE:r.json=" + json.dumps(R(_PROXY)["r.json"])] + _RUN]),
    ("a new file", R(_PROXY), _IN, [_RUN, ["WRITE:in/b.mov"] + _RUN]),
    ("an edited source", R(_PROXY), _IN, [_RUN, ["WRITE:in/a.mp4=b.mov"] + _RUN + ["--overwrite"]]),
    ("an edited side input", R(_CAP), _IN + ["subs.srt"],
     [_RUN, _RUN, ["WRITE:subs.srt=1\n00:00:00,000 --> 00:00:00,500\nNew\n\n"] + _RUN + ["--overwrite"]]),
    ("a side input with a language", R([*_CAP[:3], "<d>/subs.srt:en", *_CAP[4:]]), _IN + ["subs.srt"], [_RUN, _RUN]),
    ("a side input named through {in}", R(["overlay.py", "{in}", "--image", "{in}.png", "-o", "{out}"]), _IN + ["in/a.mp4.png=logo.png"],
     [_RUN, _RUN, ["RM:in/a.mp4.png"] + _RUN + ["--overwrite"]]),
    ("a side input of a later step", R(_PROXY, ["probe.py", "{in}.x"]), _IN, [_RUN, _RUN]),
    ("a brand's logo", R(["caption.py", "{in}", "--text", "<d>/cues.txt", "--brand", "<d>/brand.json", "-o", "{out}"]),
     _IN + ["brand.json={\"logo\": \"logo.png\"}", "logo.png", "cues.txt"], [_RUN, _RUN, ["RM:logo.png"] + _RUN + ["--overwrite"]]),
    ("a non-ASCII recipe", R(_PROXY, suffix="_é\u3042\U0001f600\x7f"), _IN, [_RUN, _RUN]),
    ("checks from the cache", R(_CHECK), _TWO, [_RUN, _RUN]),
    ("a check last from the cache", R(_PROXY, _PROBE), _IN, [_RUN, _RUN]),
    ("cuts from the cache", R(_COPY, _CUT), _TWO, [_RUN, _RUN]),
    ("--jobs 2 from the cache", R(_PROXY), _TWO, [_RUN + ["--jobs", "2"], _RUN + ["--jobs", "2"]]),
    ("a cache that is not JSON", R(_PROXY), _IN + ["in/out/.ffskill_cache.json={"], _RUN),
    ("a cache that is a list", R(_PROXY), _IN + ["in/out/.ffskill_cache.json=[]"], _RUN),
    ("a cache that is empty", R(_PROXY), _IN + ["in/out/.ffskill_cache.json="], _DRY),
    ("a cache with a BOM", R(_PROXY), _IN + ["in/out/.ffskill_cache.json=\ufeff{}"], _RUN + ["NOJSON"]),
    ("a failed item is not stored", R(_PROXY), ["in/bad.mp4"], [_RUN, _RUN]),
    ("an entry with no identity", R(_PROXY), _IN, [_RUN, ["SED:in/out/.ffskill_cache.json=output_identity=was"] + _RUN]),
    ("an entry stored before outputs were checked", R(_PROXY, _PROBE), _IN,
     [_RUN, ["SED:in/out/.ffskill_cache.json=output_checked=was"] + _RUN]),
]

# ---- where a step may write --------------------------------------------------------------------
_OUT = "<d>/outside"


def _side(tool, *args, step2=False):
    s = [tool, "{in}", *args]
    return R(_PROXY, s) if step2 else R(s)


_WRITERS = [  # each tool that writes a file, told to write it outside the batch
    ("an output", _side("proxy.py", "-o", f"{_OUT}/x.mp4")),
    ("an output, then the batch's own", R(["proxy.py", "{in}", "-o", f"{_OUT}/x.mp4"], _PROXY)),
    ("an output of a later step", _side("proxy.py", "-o", f"{_OUT}/x.mp4", step2=True)),
    ("an output through ..", _side("proxy.py", "-o", "{in}/../../outside/x.mp4")),
    ("an output through .. from {out}", _side("proxy.py", "-o", "{out}/../../../outside/x.mp4")),
    ("an output relative to the working directory", _side("proxy.py", "-o", "outside/x.mp4")),
    ("an output through a link to a folder", _side("proxy.py", "-o", "<d>/in/away/x.mp4")),
    ("an output that is a link to a file", _side("proxy.py", "-o", "<d>/in/away.mp4", "--overwrite")),
    ("an output that is a link to nothing", _side("proxy.py", "-o", "<d>/in/none.mp4")),
    ("an output that is a link into the batch", _side("proxy.py", "-o", f"{_OUT}/back.mp4", "--overwrite")),
    ("an output through a link and ..", _side("proxy.py", "-o", "<d>/in/away/../x.mp4")),
    ("an output through a folder that is not there and ..", _side("proxy.py", "-o", f"{_OUT}/none/../../in/x.mp4")),
    ("a cut", _side("cut.py", "--start", "0", "--end", "0.5", "-o", f"{_OUT}/x.mp4")),
    ("captions' SRT", _side("caption.py", "--text", "<d>/cues.txt", "-o", f"{_OUT}/x.mp4")),
    ("captions' ASS", _side("caption.py", "--text", "<d>/cues.txt", "--animate", "pop", "-o", "{out}", "--write-ass", f"{_OUT}/x.ass")),
    ("captions' named SRT", _side("caption.py", "--text", "<d>/cues.txt", "-o", "{out}", "--write-srt", f"{_OUT}/x.srt")),
    ("multicam's EDL", _side("multicam.py", "{in}", "--auto", "1", "--edl", f"{_OUT}/x.edl")),
    ("graphics' ASS", _side("graphics.py", "--template", "title", "--title", "Hi", "--text-render", "ass", "--write-ass", f"{_OUT}/x.ass", "-o", "{out}")),
    ("chapters", _side("metadata.py", "--auto-chapters", "--chapters-out", f"{_OUT}/c.txt")),
    ("a description", _side("metadata.py", "--auto-chapters", "--description-out", f"{_OUT}/c.txt")),
    ("scenes' EDL", _side("scenes.py", "--highlights", "1", "--edl", f"{_OUT}/x.edl")),
    ("scenes' sheet", _side("scenes.py", "--sheet", f"{_OUT}/x.png")),
    ("a picture", _side("look.py", "--at", "0.2", "-o", f"{_OUT}/x.png")),
    ("silence's time map", _side("silence.py", "--timemap", f"{_OUT}/x.json", "-o", "{out}")),
    ("silence's EDL", _side("silence.py", "--edl", f"{_OUT}/x.edl")),
    ("a fill and a key", R(["export.py", "<d>/alpha.mov", "--preset", "key-fill", "-o", f"{_OUT}/x.mov"])),
    ("a picture sequence", R(["export.py", "<d>/alpha.mov", "--preset", "png-sequence", "-o", f"{_OUT}/x"])),
    ("an export", _side("export.py", "--preset", "youtube", "-o", f"{_OUT}/x.mp4")),
    ("a join", _side("join.py", "{in}", "-o", f"{_OUT}/x.mp4")),
    ("a multicam's project", _side("multicam.py", "{in}", "--auto", "1", "--write-project", f"{_OUT}/x.json")),
    ("a report", R(["report.py", "--after", "{in}", "-o", f"{_OUT}/x.html"])),
    ("stills of a waveform", _side("waveform.py", "--at", "0.2", "-o", f"{_OUT}/x.png")),
    ("a render's starter", R(["render.py", "--init", f"{_OUT}/p.json"])),
    ("a render's output", R(["render.py", "<d>/p.json"])),
    ("a render's work directory", R(["render.py", "<d>/q.json", "--work", f"{_OUT}/w"])),
    ("a render's cache", R(["render.py", "<d>/q.json", "--cache", f"{_OUT}/c"])),
    ("a render's audit log", R(["render.py", "<d>/q.json", "--audit-log", f"{_OUT}/log"])),
    ("a render's timeline", R(["render.py", "<d>/q.json", "--export-timeline", f"{_OUT}/t.otio"])),
    ("a render's filled project", R(["render.py", "{in}", "--template", "x", "--write-project", f"{_OUT}/t.json"])),
    ("a pack of templates", R(["render.py", "{in}", "--template", "x,youtube", "-o", f"{_OUT}/pack.mp4"])),
    ("a nested batch's output_dir", R(["batch.py", "<d>/in2", "--recipe", "<d>/n.json"])),
    ("a nested batch's own folder", R(["batch.py", "<d>/in2", "--recipe", "<d>/m.json"])),
    ("a nested batch's work directory", R(["batch.py", "<d>/in", "--recipe", "<d>/m.json", "--work", f"{_OUT}/w"])),
    ("a verification's report", _side("verify.py", "--report", f"{_OUT}/v.md")),
]
_OUTSIDE_FILES = {"p.json": {"output": f"{_OUT}/x.mp4", "clips": [{"src": "in/a.mp4"}]},
                  "q.json": {"output": "in/q.mp4", "clips": [{"src": "in/a.mp4"}]},
                  "n.json": {"output_dir": _OUT, "steps": [_PROXY]}, "m.json": {"steps": [_PROXY]}}
_OUTSIDE_TREE = _IN + ["outside/keep.mp4=a.mp4", "in/away->../outside", "in/away.mp4->../outside/keep.mp4", "in/none.mp4->../outside/new.mp4",
                       "outside/back.mp4->../in/a.mp4", "in2/z.mp4=a.mp4", "cues.txt", "alpha.mov"]
_OV = _RUN + ["--overwrite"]
_VERIFY = "outside: a verification's folder"
# Left outside by the reference, and by the port with it: verify.py makes its --out folder without the check. On a file it
# can read it also writes its cue file there.
KNOWN_OUTSIDE = {_VERIFY}
OUTSIDE_CASES = [
    *[(f"outside: {n}", {**r, **_OUTSIDE_FILES}, _OUTSIDE_TREE, _RUN) for n, r in _WRITERS],
    *[(f"outside, --overwrite: {n}", {**r, **_OUTSIDE_FILES}, _OUTSIDE_TREE, _OV) for n, r in _WRITERS if "link" in n],
    *[(f"outside, a dry run: {n}", {**r, **_OUTSIDE_FILES}, _OUTSIDE_TREE, _DRY) for n, r in _WRITERS[:12:3]],
    ("outside: a source outside the folder, a file beside it", R(["scenes.py", "{in}", "--sheet", "{in}.png"], glob="../outside/*.mp4"),
     _OUTSIDE_TREE, _RUN),
    (_VERIFY, _side("verify.py", "--out", f"{_OUT}/v"), ["in/bad.mp4", "outside/keep.mp4=a.mp4"], _RUN),
    ("outside: an --output=PATH", _side("proxy.py", f"--output={_OUT}/x.mp4"), _OUTSIDE_TREE, _RUN),
    ("inside: two items, one side file", _side("caption.py", "--text", "<d>/cues.txt", "-o", "{out}", "--write-srt", "<d>/in/same.srt"),
     _TWO + ["cues.txt"], _RUN),
    ("outside: two items side by side", {**_WRITERS[0][1]}, _OUTSIDE_TREE + ["in/b.mov"], _RUN + ["--jobs", "2"]),
    ("inside: beside the source", R(["scenes.py", "{in}", "--sheet", "{in}.png"], glob="a.mp4"), _OUTSIDE_TREE, _RUN),
    ("inside: the output_dir elsewhere", R(["scenes.py", "{in}", "--sheet", "<d>/beyond/s.png"], output_dir="<d>/beyond", glob="a.mp4"),
     _IN, _RUN),
    ("inside: the temp directory", R(["scenes.py", "{in}", "--sheet", "<d>/tmp/s.png"], glob="a.mp4"), _IN, _RUN),
    ("inside: the work directory elsewhere", R(["scenes.py", "{in}", "--sheet", "<d>/w/s.png"], glob="a.mp4"), _IN, _RUN + ["--work", "w"]),
]


_NEST = ["batch.py", "<d>/in/sub", "--recipe", "<d>/n.json"]


def N(inner, *steps, **more):
    return {**R(*(steps or [_NEST]), **{"glob": "a.mp4", **more}), "n.json": inner}


_SUB = _IN + ["in/sub/c.mp4=a.mp4", "outside/keep.mp4=a.mp4", "in/sub/away->../../outside"]
NESTED_CASES = [
    ("nested: a batch", N({"steps": [_PROXY]}), _SUB, _RUN),
    ("nested: a batch, a dry run", N({"steps": [_PROXY]}), _SUB, _DRY),
    ("nested: a batch, then a step", N({"steps": [_PROXY]}, _NEST, _PROXY), _SUB, [_RUN, _RUN]),
    ("nested: a batch of nothing it may write", N({"steps": [["proxy.py", "{in}", "-o", f"{_OUT}/x.mp4"]]}), _SUB, _RUN),
    ("nested: inside the outer, outside the inner", N({"steps": [["proxy.py", "{in}", "-o", "<d>/in/x.mp4"]]}), _SUB, _RUN),
    ("nested: inside the inner, outside the outer", N({"output_dir": _OUT, "steps": [_PROXY]}), _SUB, _RUN),
    ("nested: a link out of the inner", N({"steps": [["proxy.py", "{in}", "-o", "<d>/in/sub/away/x.mp4"]]}), _SUB, _RUN),
    ("nested: a render", N({"project": "<d>/p.json"}) | {"p.json": {"clips": [{}], "output": "x.mp4"}}, _SUB, _RUN),
    ("nested: three deep", N({"steps": [["batch.py", "<d>/in/sub", "--recipe", "<d>/k.json"]]})
     | {"k.json": {"suffix": "_k", "steps": [["proxy.py", "{in}", "-o", f"{_OUT}/x.mp4"]]}}, _SUB, _RUN),
    ("nested: three deep, inside", N({"steps": [["batch.py", "<d>/in/sub", "--recipe", "<d>/k.json"]]})
     | {"k.json": {"suffix": "_k", "steps": [_PROXY]}}, _SUB, _RUN),
    ("nested: a failing batch", N({"steps": [["cut.py", "{in}", "--start", "9", "--end", "10", "-o", "{out}"]]}), _SUB, _RUN),
]

_ENV = "ENV:FFMPEG_SKILL_ROOTS="
ROOTS_CASES = [
    ("roots: all inside", R(_PROXY), _IN, [_ENV + "<d>/in"] + _RUN[:1] + ["--recipe", "in/r.json"]),
    ("roots: the recipe outside", R(_PROXY), _IN, [_ENV + "<d>/in"] + _RUN),
    ("roots: the folder outside", R(_PROXY), _IN, [_ENV + "<d>/r.json"] + _RUN),
    ("roots: the output_dir outside", R(_PROXY, output_dir=_OUT), _IN, [_ENV + "<d>/in:<d>/r.json"] + _RUN),
    ("roots: the output_dir outside, a dry run", R(_PROXY, output_dir=_OUT), _IN, [_ENV + "<d>/in:<d>/r.json"] + _DRY),
    ("roots: the work directory outside", R(_PROXY), _IN, [_ENV + "<d>/in:<d>/r.json"] + _RUN + ["--work", "outside/w"]),
    ("roots: the work directory outside through ..", R(_PROXY), _IN, [_ENV + "<d>/in:<d>/r.json"] + _RUN + ["--work", "outside/../in/w"]),
    ("roots: a relative entry", R(_PROXY), _IN, [_ENV + "in:<d>/r.json"] + _RUN),
    ("roots: only blanks", R(_PROXY), _IN, [_ENV + "  "] + _RUN),
    ("roots: only separators", R(_PROXY), _IN, [_ENV + ":"] + _RUN),
    ("roots: a source that is a link out", R(_PROXY), ["outside/keep.mp4=a.mp4", "in/l.mp4->../outside/keep.mp4"],
     [_ENV + "<d>/in:<d>/r.json"] + _RUN),
    ("roots: a side input outside", R(["caption.py", "{in}", "--srt", f"{_OUT}/subs.srt", "-o", "{out}"]), _IN + ["outside/subs.srt=subs.srt"],
     [_ENV + "<d>/in:<d>/r.json"] + _RUN),
    ("roots: an output outside both", R(["proxy.py", "{in}", "-o", f"{_OUT}/x.mp4"]), _IN + ["outside/keep.mp4=a.mp4"],
     [_ENV + "<d>/in:<d>/r.json"] + _RUN),
    ("roots: an output inside the roots, outside the batch", R(["proxy.py", "{in}", "-o", f"{_OUT}/x.mp4"]), _IN + ["outside/keep.mp4=a.mp4"],
     [_ENV + "<d>"] + _RUN),
    ("roots: a project outside", {"r.json": {"project": f"{_OUT}/p.json"}, "outside/p.json": _P}, _TWO, [_ENV + "<d>/in:<d>/r.json"] + _RUN),
    ("roots: a project outside, --jobs 2", {"r.json": {"project": f"{_OUT}/p.json"}, "outside/p.json": _P}, _TWO,
     [_ENV + "<d>/in:<d>/r.json"] + _RUN + ["--jobs", "2", "NOJSON"]),
    ("roots: a project's brand outside", {"r.json": {"project": "p.json"}, "p.json": {**_P, "brand": f"{_OUT}/b.json"}, "outside/b.json": {}}, _IN,
     [_ENV + "<d>/in:<d>/r.json:<d>/p.json"] + _RUN),
    ("roots: nested", N({"output_dir": _OUT, "steps": [_PROXY]}), _SUB, [_ENV + "<d>/in:<d>/r.json:<d>/n.json"] + _RUN),
]

# ---- the same two bounds in every tool a step can name: (its arguments, "I" the input and "O" the output)
_EVERY = {
    "audio": "I -o O.mp4 --voice light", "background": "-o O.mp4 --width 160 --height 90 --duration 0.4", "broll": "I --insert <d>/in/b.mov -o O.mp4 --at 0.2 --duration 0.3",
    "caption": "I --text <d>/in/cues.txt -o O.mp4", "check": "I --platform youtube", "color": "I --correct --contrast 1.1 -o O.mp4",
    "crop": "I --x 0 --y 0 --width 80 --height 40 -o O.mp4", "cropdetect": "I", "cut": "I --start 0.2 --end 0.6 -o O.mp4",
    "cut --accurate": "I --start 0.2 --end 0.6 --accurate -o O.mp4", "cut --segments": "I --segments 0-0.3,0.5-0.8 -o O.mp4", "deinterlace": "I -o O.mp4",
    "denoise": "I -o O.mp4", "export": "I --preset youtube -o O.mp4", "export copy": "I --preset copy -o O.mp4", "export key-fill": "<d>/in/alpha.mov --preset key-fill -o O.mov",
    "export png-sequence": "<d>/in/alpha.mov --preset png-sequence -o O", "fit": "I --duration 0.5 --method speed -o O.mp4", "freeze": "I --at 0.5 --hold 0.2 -o O.mp4",
    "graphics": "I --template title --title Hi -o O.mp4", "graphics ass": "I --template title --title Hi --text-render ass -o O.mp4",
    "grid": "I <d>/in/b.mov --cols 2 --rows 1 -o O.mp4", "insert": "<d>/in/logo.png --duration 0.2 -o O.mp4", "join": "I <d>/in/b.mov -o O.mp4",
    "join --list": "--list <d>/in/list.txt -o O.mp4", "look": "I --at 0.2 -o O.png", "loop": "I --times 2 -o O.mp4", "loudness": "I -o O.mp4",
    "metadata": "I --title x -o O.mp4", "metadata chapters": "I --chapters <d>/in/ch.txt -o O.mp4", "multicam": "I <d>/in/b.mov --auto 1 -o O.mp4",
    "overlay": "I --image <d>/in/logo.png -o O.mp4", "overlay text": "I --text Hi -o O.mp4", "pad": "I --end 0.2 -o O.mp4", "probe": "I",
    "proxy": "I -o O.mp4", "redact": "I --x 0 --y 0 --width 20 --height 20 -o O.mp4", "report": "--after I -o O.html", "reverse": "I -o O.mp4", "scenes": "I --sheet O.png",
    "scenes edl": "I --highlights 1 --edl O.edl", "sequence": "--dir <d>/in/frames --pattern *.png -o O.mp4", "silence": "I -o O.mp4", "silence edl": "I --edl O.edl",
    "speedramp": "I --speed 2 --start 0.2 --end 0.5 -o O.mp4", "sphere": "I -o O.mp4", "stabilize": "I -o O.mp4", "straighten": "I --angle 2 -o O.mp4",
    "sync": "I <d>/in/b.mov --trim-second -o O.mp4", "waveform": "I -o O.mp4", "waveform stills": "I --at 0.2 -o O.png",
}
_EVERY_TREE = ["in/a.mp4", "in/b.mov", "in/cues.txt", "in/ch.txt", "in/logo.png", "in/alpha.mov", "in/frames/f0.png=logo.png", "in/list.txt=<d>/in/a.mp4\n<d>/in/b.mov\n",
               "outside/keep.mp4=a.mp4", "in/l.mp4->../outside/keep.mp4", "in/away->../outside"]


def _every(line, i, o):
    return [i if a == "I" else a.replace("O", o, 1) if a in ("O", "O.mp4", "O.mov", "O.png", "O.html", "O.edl") else a for a in line.split()]


def _calls(name, line):
    tool, roots, batch = "TOOL:" + name.split()[0], _ENV + "nowhere:<d>/in", 'ENV:_FFMPEG_SKILL_WRITE_ROOTS=[["<d>"], ["<d>/in"]]'
    a, out, away = "<d>/in/a.mp4", "<d>/outside/x", "<d>/in/away/x"
    return [[roots, tool] + _every(line, "<d>/in/l.mp4", "<d>/in/x"), [roots, tool] + _every(line, a, out), [roots, tool] + _every(line, a, out) + ["--dry-run"],
            [batch, tool] + _every(line, a, out), [batch, tool] + _every(line, a, away), [batch, tool] + _every(line, a, "<d>/in/y")]


EVERY_CASES = [(f"every tool: {n}", {}, _EVERY_TREE, _calls(n, line)) for n, line in _EVERY.items()]

# ---- --watch and a stop: (a pattern on stderr, then what is done) in turn
_LONG = ["proxy.py", "{in}", "-o", "{out}", "--height", "1080", "--quality", "1"]
_EARLY = "AGE:in/*"  # last written a minute ago: settled at the first poll
_W = [_EARLY] + _RUN + ["--watch", "1"]
_THREE = ["in/a.mp4", "in/long.mp4", "in/z.mp4=a.mp4"]
WATCH_CASES = [
    ("watch, stopped", R(_PROXY), _IN, {"argv": _W, "do": [("watching", "INT")]}),
    ("watch, stopped by SIGTERM, text", R(_PROXY), _IN, {"argv": _W + ["NOJSON"], "do": [("watching", "TERM")]}),
    ("watch, a new file", R(_PROXY), _IN, {"argv": _W, "do": [("watching", "WRITE:in/b.mov"), (r"=== b\.mov", ""), ("skip .cached. b", "INT")]}),
    ("watch, a file still being written", R(_PROXY), _IN + ["in/b.mov"],
     {"argv": [_EARLY, "NOW:in/b.mov"] + _W[1:-1] + ["3"], "do": [("watching", ""), ("=== b", ""), ("skip .cached. b", "INT")]}),
    ("watch, an edited source", R(["caption.py", "{in}", "--text", "<d>/cues.txt", "-o", "{out}"]), _IN + ["cues.txt"],
     {"argv": _W, "do": [("watching", "WRITE:in/a.mp4=b.mov"), ("=== a", ""), ("skip .cached. a", "INT")]}),
    ("watch, an edited source, a check last", R(_PROXY, _PROBE), _IN,
     {"argv": _W, "do": [("watching", "WRITE:in/a.mp4=b.mov"), ("=== a", ""), ("skip .cached. a", "INT")]}),
    ("watch, an edited source and an edited output", R(_PROXY), _IN,
     {"argv": _W, "do": [("watching", "DAMAGE:in/out/a_out.mp4"), ("=== a", ""), ("=== a", "INT")]}),
    ("watch, an export measured and normalized", R(["export.py", "{in}", "--preset", "youtube", "-o", "{out}"]), _IN,
     {"argv": _W, "do": [("watching", "WRITE:in/a.mp4=b.mov"), ("=== a", ""), ("(?:→|->) ", ""),
                                 ("skip .cached. a|(?:→|->) ", "INT")]}),
    ("watch, a recipe that writes with no {out}", R(["metadata.py", "{in}", "--title", "x"]), _IN, {"argv": _W, "do": []}),
    ("watch, a negative interval", R(_PROXY), _IN, {"argv": _RUN + ["--watch", "-1"], "do": []}),
    ("stopped while a step runs", R(_LONG), _THREE, {"argv": _RUN, "do": [(r"→ proxy(\.py)? .*long", "WAIT:2.5"), ("", "INT")]}),
    ("stopped by SIGTERM while a step runs, text", R(_LONG), _THREE,
     {"argv": _RUN + ["NOJSON"], "do": [(r"→ proxy(\.py)? .*long", "WAIT:2.5"), ("", "TERM")]}),
    ("stopped in a project's render", PJ({**_P, "export": {"preset": "youtube"}}), ["in/long.mp4", "in/z.mp4=a.mp4"],
     {"argv": _RUN, "do": [(r"→ render(\.py)?", "WAIT:3.5"), ("", "INT")]}),
    ("stopped in a nested batch", N({"steps": [_LONG]}), _IN + ["in/sub/long.mp4"], {"argv": _RUN, "do": [(r"→ batch(\.py)?", "WAIT:3.5"), ("", "INT")]}),
    *[(f"stopped: {n}", {"p.json": {"clips": [{"src": "in/long.mp4", "speed": 1.5}], "output": "in/x.mp4", "export": {"preset": "youtube"}}}, ["in/long.mp4"],
       {"argv": ["TOOL:" + n.split()[0], *line.split()], "do": [("ffmpeg -h|→ cut", "WAIT:2.5"), ("", sig)]})
      for n, line, sig in (("proxy", "in/long.mp4 -o in/x.mp4 --height 1080 --quality 1", "INT"),
                           ("proxy onto a file", "in/long.mp4 -o in/long2.mp4 --height 1080 --quality 1 --overwrite", "TERM"),
                           ("export as text", "in/long.mp4 --preset youtube -o in/x.mp4 NOJSON", "INT"),
                           ("render", "p.json", "TERM"))],
    ("stopped with --jobs 2", R(_LONG), ["in/long.mp4", "in/m.mp4=long.mp4", "in/z.mp4=a.mp4"],
     {"argv": _RUN + ["--jobs", "2"], "do": [("FILE:in/out/long_out.mp4", ""), ("FILE:in/out/m_out.mp4", "WAIT:0.5"), ("", "INT")]}),
]

# ---- a plan of batch, run by render
_PLAN = _RUN + ["--plan", "plan.json"]
_DO = ["TOOL:render", "plan.json"]
PLAN_CASES = [
    ("a plan", R(_CUT, _PROXY), _TWO, [_PLAN, _DO]),
    ("a plan, text", R(_PROXY), _TWO, [_PLAN, _DO + ["NOJSON"]]),
    ("a plan, a dry run", R(_PROXY), _TWO, [_PLAN, _DO + ["--dry-run"]]),
    ("a plan run twice", R(_PROXY), _IN, [_PLAN, _DO, _DO]),
    ("a plan whose recipe changed", R(_PROXY), _IN, [_PLAN, ["WRITE:r.json={}"] + _DO]),
    ("a plan of a failing batch", R(_PROXY), _TWO + ["in/bad.mp4"], [_PLAN, _DO]),
    ("a plan of checks", R(_CHECK), _IN, [_PLAN, _DO]),
    ("a plan of a project", PJ(_P), _IN, [_PLAN, _DO]),
    ("a plan of a nested batch", N({"steps": [_PROXY]}), _SUB, [_PLAN, _DO]),
    ("a plan of a batch that writes outside", R(["proxy.py", "{in}", "-o", "outside/x.mp4"]), _IN + ["outside/keep.mp4=a.mp4"], [_PLAN, _DO]),
]

LATER_CASES = [  # what the port refused for a while
    ("--hw", R(_PROXY), _IN, _RUN + ["--hw"]),
    ("--plan", R(_PROXY), _IN, _RUN + ["--plan", "plan.json"]),
    ("a cut snapped to beats", R(["cut.py", "{in}", "--start", "0", "--end", "0.5", "--snap", "beats", "-o", "{out}"]), _IN, _RUN),
    ("a step with --hw", R(_PROXY, ["proxy.py", "{in}", "--hw", "-o", "{out}"]), _TWO, _RUN),
    ("a step with --hw, --jobs 2", R(_PROXY, ["proxy.py", "{in}", "--hw", "-o", "{out}"]), _TWO, _RUN + ["--jobs", "2"]),
    ("a project with a Japanese text", PJ({**_P, "overlays": [{"text": "\u3053"}]}), _IN, _RUN),
    ("a nested batch with --hw", N({"steps": [["proxy.py", "{in}", "--hw", "-o", "{out}"]]}), _SUB, _RUN),
    ("a step that is no number", V('{"steps": [["proxy.py", NaN]]}'), _IN, _RUN),
    ("a project whose clips are a word", PJ({"clips": "abc"}), _IN, _RUN),
]

GROUPS = {"VALIDATION": VALIDATION_CASES, "GLOB": GLOB_CASES, "RUN": RUN_CASES, "PROJECT": PROJECT_CASES, "CACHE": CACHE_CASES,
          "OUTSIDE": OUTSIDE_CASES, "NESTED": NESTED_CASES, "ROOTS": ROOTS_CASES, "WATCH": WATCH_CASES, "PLAN": PLAN_CASES, "EVERY": EVERY_CASES, "LATER": LATER_CASES}
CASES = sum(GROUPS.values(), [])

_TMP = r"[A-Za-z0-9_]{8}"
_MASKS = [(re.compile(p), r) for p, r in (
    (rf"([/\\])(\d+)-{_TMP}(?=[/\\]|\b)", r"\1\2-<tmp>"),
    (rf"_work_\d+_{_TMP}", "_work_<tmp>"),
    (rf"\.ffskill-{_TMP}(?=[/\\])", ".ffskill-<tmp>"),
    (r"ffskill-(\w+-)?\d+(-\d+)?", r"ffskill-\1<pid>"),
    (r"\.normalize-\d+\.", ".normalize-<pid>."),
    (rf"(ffmpeg-skill-(?:text|measure|sequence)-)[A-Za-z0-9_]+(?=/|\b)", r"\1<tmp>"),
    (rf"(ffmpeg-skill-vidstab-|ffskill_[a-z0-9_]*_|ffskill-chapters-){_TMP}", r"\1<tmp>"),
    (rf"/tmp{_TMP}\.txt", "/tmp<tmp>.txt"),
    (r"chapters-\d+-", "chapters-<pid>-"),
    (r"@ (0x)?[0-9a-fA-F]+\]", "@ ADDR]"),
    (r'(^|[\s"])[^\s"]*/ffmpeg(?= )', r"\1ffmpeg"),
    (r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z", "<now>"),
    (r'"(seconds|pid|mtime_ns|ino|dev|elapsed_seconds)": [0-9.]+', r'"\1": 0'),
    # a file that holds the case's own folder: a plan, a recipe
    (r'"(plan_sha256|sha256_head_tail)": "[0-9a-f]{64}"', r'"\1": "<sha>"'),
)]
_ZERO = ("mtime_ns", "ino", "dev", "pid", "seconds", "wall_seconds", "item_seconds_total", "saved_seconds")


def _refused(stdout: str, d: Path):
    """What a refused call printed: under --json the failure document, else the text (nothing)."""
    try:
        return _mask(json.loads(stdout), d)
    except ValueError:
        return _mask(stdout, d)


def _without(text: str, d: Path) -> str:
    """The case's own folder as `<d>`. Windows also gives a path in small letters, by its long name in
    place of the short one (RUNNER~1), with its backslashes doubled, and in a filter as C\\:/Users."""
    if os.name != "nt":
        return text.replace(str(d), "<d>")
    for name in {str(d), str(d.resolve())}:
        for form in (name.replace("\\", "\\\\"), name):
            text = re.sub(re.escape(form), "<d>", text, flags=re.IGNORECASE)
        drive, _, rest = name.replace("\\", "/").partition(":")
        text = re.sub(re.escape(drive) + r"\\*:" + re.escape(rest), "<d>", text, flags=re.IGNORECASE)
    return text


def _mask(value, d: Path):
    if isinstance(value, dict):
        value = {k: "<sha>" if k == "plan_sha256" and v else v for k, v in value.items()}
        return {_mask(k, d): (0 if k in _ZERO and isinstance(v, (int, float)) else _mask(v, d)) for k, v in value.items()}
    if isinstance(value, list):
        return [_mask(v, d) for v in value]
    if isinstance(value, str):
        value = _without(value, d)
        for pattern, to in _MASKS:
            value = pattern.sub(to, value)
        value = now(value)
    return value


def _cache(text: str, d: Path):
    """The cache as its entries: a key holds the source's mtime, so it is compared by being served
    (the cases "... the reference's cache") and here only by its shape."""
    try:
        doc = json.loads(text)
    except ValueError:
        return text
    if not isinstance(doc, dict):
        return doc
    entries = [[":".join("x" * len(p) for p in k.split(":")), _mask(v, d)] for k, v in doc.items()]
    return sorted(entries, key=lambda e: json.dumps(e, sort_keys=True))  # --jobs stores them as they finish


def _files(d: Path):
    out = {}
    for p in sorted(d.rglob("*")):
        name = _mask(str(p.relative_to(d)), d)
        if p.is_symlink():
            out[name] = "-> " + os.readlink(p)
        elif p.is_dir():
            out[name] = "dir"
        elif p.name == ".ffskill_cache.json":
            out[name] = _cache(p.read_text(encoding="utf-8"), d)
        elif p.suffix in (".json", ".jsonl", ".md", ".srt", ".ass", ".txt", ".edl", ".otio", ".html"):
            out[name] = _mask(p.read_text(encoding="utf-8", errors="replace"), d)
        elif p.suffix == ".mkv":  # FFmpeg writes a random SegmentUID: the packets instead
            out[name] = subprocess.run(["ffmpeg", "-v", "error", "-i", str(p), "-map", "0", "-c", "copy", "-f", "framemd5", "-"],
                                       capture_output=True, text=True).stdout
        else:
            out[name] = hashlib.sha256(p.read_bytes()).hexdigest()
    return out


def _said(stderr: str, d: Path):
    """Every line on stderr, but a step's argparse usage, which the ports print shorter."""
    out, trace = [], False
    for line in stderr.splitlines():
        trace = line.startswith("Traceback") or (trace and line.startswith("  "))
        if trace:  # where in the reference it was raised; its last line is compared
            continue
        if re.match(r"\s*(usage: |\[-|\s{8,}\S)", line):
            continue
        out.append(_mask(line, d))
    return out


def _here(text: str, d: Path, name=""):
    """`<d>` as this case's folder; in JSON a Windows path's backslashes are doubled."""
    return text.replace("<d>", json.dumps(str(d))[1:-1] if name.endswith(".json") else str(d))


def _put(d: Path, fx: Path, spec: str):
    """`path` (the fixture of its name), `path=fixture`, `path=text`, `path->target` (a link)."""
    if "->" in spec and "=" not in spec:
        name, _, target = spec.partition("->")
        (d / name).parent.mkdir(parents=True, exist_ok=True)
        os.symlink(target.replace("<d>", str(d)), d / name)
        return
    name, _, text = spec.partition("=")
    if os.name == "nt":  # no file is called that there: the rest of the name stays as awkward as it is
        name = name.replace('"', "`")
    to = d / name
    to.parent.mkdir(parents=True, exist_ok=True)
    source = text or ("" if spec.endswith("=") else Path(name).name)
    if source and "\n" not in source and len(source) < 100 and "/" not in source and (fx / source).is_file():
        shutil.copy2(fx / source, to)
    else:
        to.write_text(_here(text, d, name), encoding="utf-8")


def _act(d: Path, fx: Path, what: str) -> bool:
    kind, _, spec = what.partition(":")
    if kind == "WRITE":
        _put(d, fx, spec)
    elif kind == "RM":
        for p in d.glob(spec):
            p.unlink()
    elif kind == "DAMAGE":
        for p in d.glob(spec):
            p.write_bytes(p.read_bytes()[:-20])
    elif kind == "SED":
        name, a, b = spec.split("=")
        (d / name).write_text((d / name).read_text(encoding="utf-8").replace(a, b), encoding="utf-8")
    elif kind in ("AGE", "NOW"):
        for p in d.glob(spec):
            t = time.time() - (60 if kind == "AGE" else 0)
            os.utime(p, (t, t)) if p.is_file() else None
    elif kind == "WAIT":
        time.sleep(float(spec))
    else:
        return False
    return True


def _run(cmd, cwd, env, script, d: Path, fx: Path):
    if script is None:
        p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env, stdin=subprocess.DEVNULL)
        return p.returncode, p.stdout, p.stderr
    p = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", env=env,
                         stdin=subprocess.DEVNULL)
    err, out = [], []
    readers = [threading.Thread(target=lambda: [err.append(x) for x in p.stderr]), threading.Thread(target=lambda: out.append(p.stdout.read()))]
    for r in readers:
        r.start()
    at, until = 0, time.time() + 90
    try:
        for pattern, what in script:
            while time.time() < until and p.poll() is None:
                lines = err[at:]
                if not pattern or (pattern.startswith("FILE:") and being_written(d / pattern[5:])):
                    break
                hit = next((i for i, x in enumerate(lines) if re.search(pattern, x)), None)
                if hit is not None:
                    at += hit + 1
                    break
                time.sleep(0.02)
            if what in ("INT", "TERM"):
                # Windows knows neither signal: there a program that waits is ended from outside
                p.terminate() if os.name == "nt" else p.send_signal(getattr(signal, "SIG" + what))
            elif what:
                _act(d, fx, what)
    except BaseException:  # nobody else would end a program that watches a folder
        p.kill()
        raise
    try:
        p.wait(timeout=60)
    except subprocess.TimeoutExpired:
        p.kill()
        err.append("KILLED: did not end\n")
    for r in readers:
        r.join()
    return p.returncode, "".join(out), "".join(err)


def being_written(at: Path):
    """Whether a file is there, or on its way: 5.0 writes it under a hidden name and names it when it is whole."""
    return at.is_file() or any(at.parent.glob(f".{at.stem}.ffskill-*{at.suffix}"))


def run_case(base, new, files, tree, argv, d: Path, fx: Path):
    """`new`: this side is 5.0; None: both are 4.x, and nothing is brought to another form."""
    d.mkdir()
    (d / "tmp").mkdir()
    (d / "in").mkdir()
    for spec in tree:
        _put(d, fx, spec)
    for name, body in files.items():
        text = body if isinstance(body, str) else json.dumps(body, ensure_ascii=False)
        (d / name).parent.mkdir(parents=True, exist_ok=True)
        (d / name).write_text(_here(text, d, name), encoding="utf-8")
    runs = argv if isinstance(argv, list) and argv and isinstance(argv[0], list) else [argv]
    seen, had = [], {str(p.relative_to(d)) for p in (d / "outside").rglob("*")}
    for run in runs:
        script = None
        if isinstance(run, dict):
            run, script = run["argv"], run["do"]
        env = {k: v for k, v in os.environ.items() if not k.startswith(("FFMPEG_SKILL_", "_FFMPEG_SKILL_"))}
        env.update(OMP_NUM_THREADS="1", TMPDIR=str(d / "tmp"))
        cmd, cwd, as_json = list(base), d, "NOJSON" not in run
        for a in run:
            a = _here(a, d, ".json" if "=[" in a else "")
            if a.startswith("ENV:"):
                k, _, v = a[4:].partition("=")
                env[k] = v
                if k == "FFMPEG_SKILL_ROOTS" and "in/r.json" in run:
                    shutil.move(d / "r.json", d / "in" / "r.json")
            elif a.startswith("TOOL:"):
                tool = Path(cmd[len(base) - 1])
                cmd[len(base) - 1] = str(tool.with_name(a[5:] + tool.suffix))
            elif a.startswith("CD:"):
                cwd = d / a[3:]
            elif a != "NOJSON" and not _act(d, fx, a):
                cmd.append(a)
        if as_json:
            cmd.append("--json")
        code, stdout, stderr = _run(cmd, cwd, env, script, d, fx)
        changes.listen(cmd, stdout, stderr)
        o = {"exit": code}
        if code == 2:  # a call that was not understood: no document in either contract
            o["stdout"] = _refused(stdout, d)
        else:
            try:
                o["doc"] = _mask(json.loads(stdout), d)
            except ValueError:
                o["stdout"] = _mask(stdout, d)
            o["said"] = _said(stderr, d)
            if "--jobs" in run:  # what the items say while they run comes as they finish
                n = next((i for i, x in enumerate(o["said"]) if x.startswith("=== ")), 0)
                o["said"][:n] = sorted(o["said"][:n])
        o["files"] = _files(d)
        if sys.platform == "darwin" and "--hw" in run + json.dumps(files).split('"'):
            # the encoder of a Mac's chip writes the same pictures into other bytes each time
            o["files"] = {n: "a video" if n.endswith((".mp4", ".mov")) and "out/" in n else f for n, f in o["files"].items()}
        if os.name == "nt" and script:
            # ended from outside, a run leaves its mark on the file it was at (the next run takes it away),
            # and its folder in the temporary place if it was at work just then
            o["files"] = {n: f for n, f in o["files"].items() if not n.endswith(".ffskill-lock") and not re.match(r"tmp[\\/]", n)}
        o["outside"] = sorted(n for n in o["files"] if n.startswith("outside/") and n not in had)
        tool = next((a[5:] for a in run if a.startswith("TOOL:")), "batch")
        seen.append(o if new is None else changes.batched(o, new, tool))
    return seen


def compare(py_tool: Path, rs_tool: Path, work: Path, py_twice: bool, only: str = "", cases=None, may_vary: bool = False,
            second: list | None = None, every: int = 1):
    fx = work / "batch_fixtures"
    fx.mkdir()
    for name, spec in FIXTURES:
        subprocess.run(["ffmpeg", "-y", "-v", "error", *shlex.split(spec), name], cwd=fx, check=True)
    for name, text in TEXTS.items():
        (fx / name).write_text(text, encoding="utf-8")
    py_base, rs_base = [sys.executable, str(py_tool)], [str(rs_tool)]
    cases = [c for c in (CASES if cases is None else cases) if only in c[0] and (py_twice or not changes.OWN_BATCHES.search(c[0]))]
    if os.name == "nt":  # a program there is not asked to stop, so it cannot tidy up what it was writing
        asked = [c for c in cases if c[0].startswith("stopped")]
        cases = [c for c in cases if c not in asked]
        print(f"  batch: {len(asked)} cases of a run that is asked to stop have no counterpart on Windows")
    cases = cases[::every]
    failures = 0
    for i, (name, files, tree, argv) in enumerate(cases):
        def side(who):
            d = work / f"batch_{i:03d}_{who[0]}"
            try:
                return run_case(who[1], None if py_twice else who[0] == "rs", files, tree, argv, d, fx)
            finally:
                shutil.rmtree(d, ignore_errors=True)
        with ThreadPoolExecutor(2) as pool:
            got = dict(zip(("py", "rs"), pool.map(side, (("py", py_base), ("rs", py_base if py_twice else rs_base)))))
        same = got["py"] == got["rs"]
        if not same and may_vary and not py_twice:  # an encoder that varies: see REFERENCE_MAY_VARY in compare.py
            of_py, of_rs = [got["py"]], [got["rs"]]
            for _ in range(4):
                of_py.append(side(("py", py_base)))
                of_rs.append(side(("rs", rs_base)))
                if same := any(a == b for a in of_py for b in of_rs):
                    break
            if same and second is not None:
                second.append(f"batch {name}")
        escaped = sorted({n for who in got.values() for o in who for n in o["outside"]})
        wrong = bool(escaped) and name not in KNOWN_OUTSIDE
        failures += not same or wrong
        ends = ",".join(str(o["exit"]) for o in got["py"])
        print(f"{'DIFF' if not same else 'ESCAPED' if wrong else 'same'}  batch {name} (exit {ends}){' LEFT OUTSIDE: ' + ', '.join(escaped) if escaped else ''}", flush=True)
        if not same:
            a = json.dumps(got["py"], indent=1, sort_keys=True, ensure_ascii=False).splitlines()
            b = json.dumps(got["rs"], indent=1, sort_keys=True, ensure_ascii=False).splitlines()
            for line in list(difflib.unified_diff(a, b, "py", "rs", lineterm=""))[2:60]:
                print("      " + line[:400])
    return len(cases), failures
