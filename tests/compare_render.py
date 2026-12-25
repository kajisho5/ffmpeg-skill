"""render's cases for tests/compare.py: a project (or a template, or a plan) rendered by both versions
in a folder of its own, and everything they leave compared: the exit code, the result document, every
line on stderr, and the bytes of every file (a media file, an .srt, a timeline, a cached artifact),
the work directory's included when it is kept.

A case is (name, project, argv, options). `project` is written to p.json (None: no file; a str: the
file's text). `argv` is one command, or a list of commands run in turn in the same folder, each
compared. A fixture named anywhere in the project or the commands is copied in. In a command: TOOL:name
runs that tool instead of render, NOJSON leaves --json out, and WRITE:name=text, TOUCH:name=text
(between steps) write a file.
"""
import difflib
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import changes
from words import help_now as now

_X = "-c:v libx264 -preset ultrafast -pix_fmt yuv420p"
RENDER_FIXTURES = [
    ("a.mp4", f"-f lavfi -i testsrc2=s=160x90:r=10:d=2 -f lavfi -i sine=d=2 {_X} -c:a aac -shortest"),
    ("b.mp4", f"-f lavfi -i testsrc2=s=96x72:r=10:d=1.5 -f lavfi -i sine=f=660:d=1.5 -vf hue=h=90 {_X} -c:a aac -shortest"),
    ("mute.mp4", f"-f lavfi -i testsrc2=s=160x90:r=10:d=1 {_X}"),
    ("tall.mp4", f"-f lavfi -i testsrc2=s=90x160:r=10:d=1 -f lavfi -i sine=d=1 {_X} -c:a aac -shortest"),
    ("tc.mov", "-i a.mp4 -c copy -timecode 10:00:00:05"),
    ("ntsc.mov", f"-f lavfi -i testsrc2=s=160x90:r=30000/1001:d=2 {_X} -timecode 01:00:00;02"),
    ("vfr.mp4", f"-f lavfi -i testsrc2=s=160x90:r=10:d=2 -vf \"setpts='if(lt(N,10),N/10,1+(N-10)/5)/TB'\" -fps_mode vfr {_X}"),
    ("rot.mp4", "-display_rotation:v:0 90 -i a.mp4 -c copy"),
    ("subs.mp4", "-i a.mp4 -i s.srt -map 0 -map 1 -c copy -c:s mov_text"),
    ("chap.mp4", "-i a.mp4 -i meta.txt -map_metadata 1 -map_chapters 1 -c copy"),
    ("twoaudio.mp4", "-i a.mp4 -map 0:v -map 0:a -map 0:a -c copy"),
    ("gaps.mp4", f"-f lavfi -i testsrc2=s=160x90:r=10:d=3 -f lavfi -i sine=d=3 -af \"volume=enable='between(t,1,2)':volume=0\" "
                 f"{_X} -c:a aac -shortest"),
    ("fps12.mp4", f"-f lavfi -i testsrc2=s=160x90:r=12.5:d=2 {_X}"),
    ("black.mp4", f"-f lavfi -i color=c=black:s=160x90:r=10:d=2 -f lavfi -i anullsrc=r=48000:cl=mono -t 2 {_X} -c:a aac"),
    ("tone.wav", "-f lavfi -i sine=f=440:d=2 -c:a pcm_s16le"),
    ("bed.m4a", "-f lavfi -i sine=f=220:d=1.2 -c:a aac"),
    ("logo.png", "-f lavfi -i testsrc2=s=40x20:d=1 -frames:v 1"),
    ("cover.png", "-f lavfi -i testsrc2=s=160x90:d=1 -frames:v 1"),
]
# text files a project names: written like a fixture, when it is named
TEXTS = {
    "cues.txt": "0-0.8 Hello there\n1-1.8 Second cue\n",
    "accent.txt": "0-0.8 Caf\u00e9\n",
    "subs.srt": "1\n00:00:00,000 --> 00:00:00,900\nHello <i>there</i>\n\n2\n00:00:01,000 --> 00:00:01,800\nTwo\n",
    "chapters.txt": "0:00 Intro\n0:01 Main\n",
    "brand.json": '{"logo": "logo.png", "logo_scale": 30, "logo_position": "bottom-left", "safe_margin": 6, '
                  '"colors": {"primary": "C03028"}, "caption": {"size": 22}}',
    "colors.json": '{"colors": {"primary": "30C028"}}',
}
_OUT = {"output": "out.mp4"}
_A = [{"src": "a.mp4"}]
_CUT = [{"src": "a.mp4", "in": 0.2, "out": 1.4}]
_CAP = {"text": "cues.txt", "size": 20}
_YT = {"preset": "youtube"}
_X_EX = {"preset": "x"}
_DRY = ["p.json", "--dry-run"]
_RUN = ["p.json"]


def P(clips=None, **more):
    return {**_OUT, "clips": _A if clips is None else clips, **more}


# ---- refusals before the first stage, each project error at its place, and what a run reads
VALIDATION_CASES = [
    ("no arguments", None, []),
    ("a missing project", None, ["missing.json"]),
    ("a folder for a project", None, ["."]),
    ("an empty project file", "", _RUN),
    ("JSON: a trailing comma", '{"clips": [1,]}', _RUN),
    ("JSON: a missing colon", '{"clips" []}', _RUN),
    ("JSON: an unclosed string", '{"clips": "a', _RUN),
    ("JSON: a bad escape", '{\n "clips": "\\q"}', _RUN),
    ("JSON: a short \\u escape", '{"clips": "\\u12"}', _RUN),
    ("JSON: a line break in a string", '{"clips": "a\nb"}', _RUN),
    ("JSON: text after the end", '{} x', _RUN),
    ("JSON: a BOM", "\ufeff" + json.dumps(P([])), _RUN),
    ("JSON: nested 70 deep", '{"clips": ' + "[" * 70 + "]" * 70 + "}", _RUN),
    ("JSON: a list", "[1]", _RUN),
    ("JSON: a string without --json", '"x"', _RUN + ["NOJSON"]),
    ("no clips", {}, _RUN),
    ("clips empty", P([]), _RUN),
    ("clips a string", P("a.mp4"), _RUN),
    ("a clip a string", P(["a.mp4"]), _RUN),
    ("a clip without src", P([{"in": 1}]), _RUN),
    ("an unknown project key", P(caption={"text": "x"}), _RUN),
    ("an unknown key with no near one", P(zzzz=1), _RUN),
    ("a clip's start", P([{"src": "a.mp4", "start": 1}]), _RUN),
    ("a clip's trim", P([{"src": "a.mp4", "trim": 1}]), _RUN),
    ("an unknown frame key", P(frame={"aspekt": "1:1"}), _RUN),
    ("stems: voice", P(audio={"stems": {"voice": 1}}), _RUN),
    ("stems not an object", P(audio={"stems": [1]}), _RUN),
    ("stems without music", P(audio={"stems": {"music": -5}}), _DRY),
    ("stems without effects", P(audio={"stems": {"effects": -5}}), _DRY),
    ("export a string", P(export="youtube"), _RUN),
    ("export a string after --stop-after fit", P(export="youtube", fit={"width": 80}), _RUN + ["--stop-after", "fit", "--dry-run"]),
    ("export.preset a list", P(export={"preset": ["x"]}), _RUN),
    ("export.preset unknown", P(export={"preset": "vimeo"}), _DRY),
    ("captions a string", P(captions="cues.txt"), _RUN),
    ("captions with no source", P(captions={"size": 20}), _DRY),
    ("a transition string on one clip", P(transition="none"), _DRY),
    ("a transition string between two", P([{"src": "a.mp4"}, {"src": "b.mp4"}], transition="none"), _RUN),
    ("speed a word", P([{"src": "a.mp4", "speed": "fast"}]), _RUN),
    ("speed negative", P([{"src": "a.mp4", "speed": -1}]), _RUN),
    ("speed a list", P([{"src": "a.mp4", "speed": [2]}]), _RUN),
    ("chapters a number", P(chapters=5), _RUN),
    ("chapters a missing file", P(chapters="nochapters.txt"), _RUN),
    ("chapters: no title", P(chapters=[{"at": 0}]), _RUN),
    ("chapters: a blank title", P(chapters=[{"at": 0, "title": "  "}]), _RUN),
    ("chapters: a line break", P(chapters=[{"at": 0, "title": "a\n0:01 b"}]), _RUN),
    ("chapters: a NUL", P(chapters=[{"at": 0, "title": "a\x00b"}]), _RUN),
    ("chapters: name for title", P(chapters=[{"at": 0, "name": "x"}]), _RUN),
    ("chapters: a string", P(chapters=["Intro"]), _RUN),
    ("graphics an object", P(graphics={"template": "title"}), _RUN),
    ("graphics without a template", P(graphics=[{"title": "x"}]), _DRY),
    ("overlays a string entry", P(overlays=["x"]), _RUN),
    ("an overlay of nothing", P(overlays=[{"start": 0}]), _DRY),
    ("an overlay of a video and a logo", P(overlays=[{"video": "b.mp4", "logo": True}]), _RUN),
    ("chromakey without a video", P(overlays=[{"image": "logo.png", "chromakey": "green"}]), _RUN),
    ("chromakey_blend without chromakey", P(overlays=[{"video": "b.mp4", "chromakey_blend": 0.1}]), _RUN),
    ("a fade on a video layer", P(overlays=[{"video": "b.mp4", "fade": 0.2}]), _RUN),
    ("scale on a text layer", P(overlays=[{"text": "x", "scale": 20}]), _RUN),
    ("an overlay video missing", P(overlays=[{"video": "none.mp4"}]), _RUN),
    ("an overlay video that is the output", P(overlays=[{"video": "b.mp4"}], output="b.mp4"), _RUN + ["--overwrite"]),
    ("snap to bars", P(_CUT, snap={"to": "bars"}), _DRY),
    ("a clip's snap to beat", P([{"src": "a.mp4", "in": 1, "snap": {"to": "beat"}}]), _RUN),
    ("a clip's snap a string", P([{"src": "a.mp4", "in": 1, "snap": "beats"}]), _RUN),
    ("an audiogram of two clips", P([{"src": "a.mp4"}, {"src": "b.mp4"}], audiogram={"background": "black"}), _RUN),
    ("an audiogram of nothing", P([{"src": "tone.wav"}], audiogram={"style": "bars"}), _DRY),
    ("a missing source", P([{"src": "a.mp4"}, {"src": "x.mp4"}, {"src": "TEXT.mp4"}, {"src": "empty.mp4"}, {"src": "."}]),
     _RUN + ["WRITE:TEXT.mp4=not media", "WRITE:empty.mp4="]),
    ("unusable sources, a dry run", P([{"src": "x.mp4"}, {"src": "TEXT.mp4"}]), _DRY + ["WRITE:TEXT.mp4=not media"]),
    ("the output is a clip", P(output="a.mp4"), _RUN + ["--overwrite"]),
    ("the output is a clip, logged", P(output="a.mp4"), _RUN + ["--overwrite", "--audit-log", "log.jsonl"]),
    ("the output is the music", P(audio={"music": "bed.m4a"}, output="bed.m4a"), _RUN + ["--overwrite"]),
    ("the output is the brand's logo", P(brand="brand.json", output="logo.png"), _RUN + ["--overwrite", "WRITE:x=logo.png"]),
    ("the output is the project", P(output="p.json"), _RUN + ["--overwrite"]),
    ("an existing output", P(), _RUN + ["WRITE:out.mp4=x"]),
    ("an existing output under --stop-after clips", P(), _RUN + ["WRITE:out.mp4=x", "--stop-after", "clips", "--dry-run"]),
    ("an existing SRT", P(captions=_CAP), _RUN + ["WRITE:out.srt=x"]),
    ("a cut to .mkv with no export", P(_CUT, output="out.mkv"), _RUN),
    ("a cut to .mov with no export", P(_CUT, output="out.mov"), _RUN),
    ("a cut to .wma", P(_CUT, output="out.wma"), _RUN),
    ("no extension", P(_CUT, output="out"), _RUN),
    ("a clip to .m4a", P(output="out.m4a"), _RUN),
    ("a clip to .webm", P(output="out.webm"), _RUN),
    ("--cues without --template", P(), _RUN + ["--cues", "cues.txt"]),
    ("--write-project without --template", P(), _RUN + ["--write-project", "w.json"]),
    ("--plan", P(), _RUN + ["--stop-after", "nowhere"]),
    ("--from without --cache", P(), _DRY + ["--from", "fit"]),
    ("--from a word", P(), _DRY + ["--from", "edit"]),
    ("--preview --stop-after", P(), _RUN + ["--preview", "--stop-after", "fit"]),
    ("--preview --init", None, ["--preview", "--init", "i.json"]),
    ("--preview of a sound", P([{"src": "tone.wav"}], output="out.wav"), _RUN + ["--preview"]),
    ("--compare-project --init", None, ["--compare-project", "p.json", "--init", "i.json"]),
    ("--compare-project --preview", P(), _RUN + ["--compare-project", "p.json", "--preview"]),
    ("--cache a file", P(), _RUN + ["--cache", "c", "WRITE:c=x"]),
    ("--cache a file, a dry run", P(), _DRY + ["--cache", "c", "WRITE:c=x"]),
    ("--work a file", P(), _RUN + ["--work", "w", "WRITE:w=x"]),
    ("--work empty", P(), _RUN + ["--work", ""]),
    ("--timeout -1", P(), _RUN + ["--timeout", "-1"]),
    ("a frame fps of 0", P(frame={"fps": 0}), _DRY),
    ("a frame aspect of 16/9", P(frame={"aspect": "16/9"}), _DRY),
    ("a fit aspect fit.py refuses", P(fit={"aspect": "2.39:1"}), _DRY),
    ("a caption size of 0", P(captions={"text": "cues.txt", "size": 0}), _DRY),
    ("a caption size a word", P(captions={"text": "cues.txt", "size": "big"}), _DRY),
    ("a cut's in past the end", P([{"src": "a.mp4", "in": 9}]), _RUN),
    ("a cut's in after its out", P([{"src": "a.mp4", "in": 1.5, "out": 0.5}]), _DRY),
    ("a cut's in of -1", P([{"src": "a.mp4", "in": -1}]), _DRY),
    ("a text overlay that looks like an option", P(overlays=[{"text": "--plan=x"}]), _DRY),
]

STARTER_CASES = [
    ("--init", None, ["--init", "i.json"]),
    ("--init without --json", None, ["--init", "i.json", "NOJSON"]),
    ("--init over a file", None, ["--init", "i.json", "WRITE:i.json=x"]),
    ("--init over a file with --overwrite", None, ["--init", "i.json", "WRITE:i.json=x", "--overwrite"]),
    ("--init a dry run", None, ["--init", "i.json", "--dry-run"]),
    ("--init --json-brief", None, ["--init", "i.json", "--json-brief", "NOJSON"]),
    ("--list-templates", None, ["--list-templates"]),
    ("--list-templates as text", None, ["--list-templates", "NOJSON"]),
]

# ---- each stage alone, then several together; every dry run is a run's first step too
STAGE_CASES = [
    ("one clip copied", P(), _RUN),
    ("one clip copied, as text", P(), _RUN + ["NOJSON"]),
    ("one clip copied, --json-brief", P(), _RUN + ["NOJSON", "--json-brief"]),
    ("one clip copied over an output", P(), _RUN + ["WRITE:out.mp4=x", "--overwrite"]),
    ("a sound copied", P([{"src": "tone.wav"}], output="out.wav"), _RUN),
    ("a cut", P(_CUT), _RUN),
    ("a cut, a dry run", P(_CUT), _DRY),
    ("a cut, a dry run as text", P(_CUT), _DRY + ["NOJSON"]),
    ("a cut with text times", P([{"src": "a.mp4", "in": "0:00.5", "out": "00:00:01.5"}]), _RUN),
    ("a cut of a timecoded clip", P([{"src": "tc.mov", "in": "00:00:00:05"}], output="out.mov"), _RUN),
    ("a cut of a sound", P([{"src": "tone.wav", "in": 0.5}], output="out.wav"), _RUN),
    ("a clip at speed 2", P([{"src": "a.mp4", "speed": 2}]), _RUN),
    ("a clip at speed 2, a dry run", P([{"src": "a.mp4", "in": 0.5, "speed": 2}]), _DRY),
    ("a clip at speed 0 and 1.0", P([{"src": "a.mp4", "speed": 0}, {"src": "b.mp4", "speed": "1.0"}]), _DRY),
    ("a clip at a speed with an unread cut", P([{"src": "a.mp4", "in": "00:00:00:99", "speed": 2}]), _DRY),
    ("two clips joined", P([{"src": "a.mp4", "out": 1}, {"src": "b.mp4", "in": 0.5}]), _RUN),
    ("two clips, no transition", P([{"src": "a.mp4"}, {"src": "b.mp4"}], transition={"type": "none"}), _RUN),
    ("two clips, a wipe of 0.3", P([{"src": "a.mp4"}, {"src": "b.mp4"}], transition={"type": "wipeleft", "duration": 0.3}), _RUN),
    ("two clips, a frame width", P([{"src": "a.mp4"}, {"src": "b.mp4"}], frame={"width": 100, "fps": 12}), _RUN),
    ("two clips, a frame height as text", P([{"src": "b.mp4"}, {"src": "a.mp4"}], frame={"height": "50"}), _DRY),
    ("two clips, fit width under a frame width", P([{"src": "b.mp4"}, {"src": "a.mp4"}], frame={"width": 100}, fit={"width": 200}), _DRY),
    ("two clips, a crop to 1:1", P([{"src": "a.mp4"}, {"src": "b.mp4"}], frame={"aspect": "1:1", "fit": "crop"}), _RUN),
    ("two clips, fit 1:1 under a 16:9 frame", P([{"src": "a.mp4"}, {"src": "b.mp4"}], frame={"aspect": "16:9", "width": 80}, fit={"aspect": "1:1", "fps": 8}), _RUN),
    ("silence", P([{"src": "gaps.mp4"}], silence={"threshold": -40, "min_silence": 0.4, "margin": 0.1}), _RUN),
    ("fit to a duration", P(fit={"duration": 1.5}), _RUN),
    ("fit to 1:1 with a blur", P(fit={"aspect": "1:1", "fit": "blur"}), _RUN),
    ("fit with null keys under a frame", P(frame={"width": 80, "height": 80, "aspect": "1:1"}, fit={"aspect": "1:1", "width": None}), _RUN),
    ("a frame alone", P(frame={"aspect": "9:16", "fit": "crop", "fps": 8}), _RUN),
    ("a cut then a frame, a dry run", P(_CUT, frame={"aspect": "1:1"}), _DRY),
    ("captions from a cue file", P(captions=_CAP), _RUN),
    ("captions from an SRT", P(captions={"srt": "subs.srt", "color": "FFFF00", "bold": True, "box": True, "position": "top"}), _RUN),
    ("captions of inline text", P(captions={"text": "Hello", "animate": "pop", "karaoke": True, "margin": 10}), _RUN),
    ("captions with a brand", P(captions={"text": "cues.txt"}, brand="brand.json"), _RUN + ["WRITE:x=logo.png"]),
    ("graphics", P(graphics=[{"template": "title", "title": "Hi", "subtitle": "There", "end": 1},
                             {"template": "lower-third", "name": "Ada", "title": "Analyst", "start": 0.5}]), _RUN),
    ("overlays", P(overlays=[{"image": "logo.png", "position": "top-left", "opacity": 0.5, "margin": 4},
                             {"text": "-50%", "font_size": 14, "box": True, "start": 0.2, "end": 1, "fade": 0.2}]), _RUN),
    ("the brand's logo", P(overlays=[{"logo": True}], brand="brand.json"), _RUN + ["WRITE:x=logo.png"]),
    ("a video layer", P(overlays=[{"video": "b.mp4", "scale": 40, "chromakey": "0x00ff00", "chromakey_similarity": 0.2}]), _RUN),
    ("audio: a voice", P(audio={"voice": True, "gain": -3, "fade_in": 0.2, "fade_out": 0.2}), _RUN),
    ("audio: a bed and stems", P(audio={"music": "bed.m4a", "music_loop": True, "stems": {"dialogue": -1, "music": -20}, "voice": "light"}), _RUN),
    ("audio: a replacement, mono", P(audio={"replace": "tone.wav", "mono": True}), _RUN),
    ("loudness", P(loudness={"lufs": -16, "tp": -2}), _RUN),
    ("loudness of a silent clip", P([{"src": "mute.mp4"}], loudness={"lufs": -14}), _RUN),
    ("loudness of a sound", P([{"src": "tone.wav", "in": 0.1}], output="out.m4a", loudness={"lufs": -16}), _RUN),
    ("an audiogram", P([{"src": "tone.wav"}], audiogram={"image": "cover.png", "style": "bars", "width": 160, "height": 90, "fps": 10}), _RUN),
    ("an audiogram with a title", P([{"src": "tone.wav"}], audiogram={"background": "black", "title": "こんにちは", "width": 320, "height": 180, "fps": 10}), _RUN),
    ("an audiogram in a brand's colours", P([{"src": "tone.wav"}], audiogram={"width": 160, "height": 90, "fps": 10}, brand="colors.json"), _RUN),
    ("an audiogram with a title and captions", P([{"src": "tone.wav"}], audiogram={"background": "navy", "title": "Тест", "width": 320, "height": 180, "fps": 10},
                                                 captions=_CAP), _RUN),
    ("captions with an accent", P(captions={"text": "accent.txt"}), _RUN),
    ("a Japanese overlay and an export", P(_CUT, overlays=[{"text": "\u3053\u3093\u306b\u3061\u306f"}], export=_X_EX), _RUN),
    ("a title with a dash and an export", P(graphics=[{"template": "title", "title": "A \u2014 B"}], export=_X_EX), _RUN),
    ("an audiogram on a colour", P([{"src": "tone.wav", "in": 0.5}], audiogram={"background": "navy", "width": 160, "height": 90, "fps": 10}), _DRY),
    ("chapters inline", P(chapters=[{"at": 0, "title": "Intro"}, {"at": "0:01", "title": "Main; part = 2"}]), _RUN),
    ("chapters from a file", P(chapters="chapters.txt"), _RUN),
    ("chapters, a dry run", P(chapters=[{"at": 0, "title": "Intro"}]), _DRY),
    ("chapters past the end", P(chapters=[{"at": 0, "title": "Intro"}, {"at": 9, "title": "Late"}]), _RUN),
    ("a check that fails", P(check={"platform": "reels"}), _RUN),
    ("a check that passes", P(check={"platform": "custom"}), _RUN),
    ("a check, a dry run", P(check={"platform": "reels", "content": True}), _DRY),
    ("a check of nothing", P(check={}), _RUN),
    ("a check of no known platform", P(check={"platform": "vimeo"}), _RUN),
    ("a clip with subtitles, cut", P([{"src": "subs.mp4", "out": 1}]), _RUN),
    ("a clip with chapters, cut", P([{"src": "chap.mp4", "in": 0.5}]), _RUN),
    ("an output in a new folder", P(_CUT, output="new/deep/out.mp4"), _RUN),
    ("--stop-after clips", P(_CUT, export="x"), _RUN + ["--stop-after", "clips"]),
    ("--stop-after join", P([{"src": "a.mp4", "out": 1}, {"src": "b.mp4"}], fit={"width": 80}), _RUN + ["--stop-after", "join"]),
    ("--stop-after fit --work", P(_CUT, fit={"width": 80}, captions=_CAP), _RUN + ["--stop-after", "fit", "--work", "w"]),
    ("--stop-after captions, a dry run", P(captions=_CAP, export=_YT), _DRY + ["--stop-after", "captions"]),
    ("--stop-after overlays", P(graphics=[{"template": "title", "title": "Hi"}], overlays=[{"image": "logo.png"}]), _RUN + ["--stop-after", "overlays", "--work", "w"]),
    ("--stop-after audio", P(audio={"gain": -2}, loudness={"lufs": -14}), _RUN + ["--stop-after", "audio", "--work", "w"]),
    ("--stop-after loudness of nothing", P(), _RUN + ["--stop-after", "loudness"]),
    ("--stop-after export", P(fit={"width": 80}, export={"preset": "h265"}, check={"platform": "x"}, chapters=[{"at": 0, "title": "I"}]),
     _RUN + ["--stop-after", "export", "--dry-run"]),
    ("--keep", P(_CUT), _RUN + ["--keep"]),
    ("--work kept", P(_CUT, fit={"width": 80}), _RUN + ["--work", "w"]),
    ("--work, a dry run", P(_CUT), _DRY + ["--work", "w"]),
    ("--work twice", P(_CUT, fit={"width": 80}), [_RUN + ["--work", "w"], _RUN + ["--work", "w", "--overwrite"]]),
    ("--work twice without --overwrite", P(_CUT, fit={"width": 80}), [_RUN + ["--work", "w", "--stop-after", "fit"]] * 2),
    ("--work holding a caller's file", P(_CUT), [_RUN + ["--work", "w", "--stop-after", "clips"],
                                                 _RUN + ["--work", "w", "--stop-after", "clips", "TOUCH:w/clip00.mp4=mine"]]),
    ("--fast", P(_CUT, fit={"width": 80}), _RUN + ["--fast"]),
    ("a stage that fails", P(captions={"srt": "nocues.srt"}), _RUN),
    ("a stage that refuses a value", P(overlays=[{"text": "Hi", "position": "middle"}]), _RUN),
    ("--no-hw --timeout 600", P(_CUT), _RUN + ["--no-hw", "--timeout", "600"]),
]

EXPORT_CASES = [
    ("fused: export alone", P(export=_X_EX), _RUN),
    ("fused: export alone, a dry run", P(export=_X_EX), _DRY),
    ("fused: export alone, as text", P(export=_X_EX), _RUN + ["NOJSON"]),
    ("fused: a frame", P(frame={"aspect": "16:9"}, export=_X_EX), _RUN),
    ("fused: a fit to 9:16 crop", P(fit={"aspect": "9:16", "fit": "crop"}, export={"preset": "reels", "normalize": False}), _RUN),
    ("fused: captions", P(captions=_CAP, export=_X_EX), _RUN),
    ("fused: fit, captions, loudness", P(frame={"aspect": "1:1", "fit": "blur"}, captions={"srt": "subs.srt"}, loudness={"lufs": -14, "tp": -1},
                                          export={"preset": "linkedin"}), _RUN),
    ("fused: loudness of a silent clip", P([{"src": "mute.mp4"}], loudness={"lufs": -14}, export=_X_EX), _RUN),
    ("fused: a logo", P(overlays=[{"image": "logo.png", "position": "top-left"}], export=_X_EX), _RUN),
    ("fused: a caption, a title, a text and a logo", P(captions=_CAP, graphics=[{"template": "title", "title": "Hi", "end": 1}],
                                                       overlays=[{"text": "Now", "fade": 0.2, "end": 1}, {"image": "logo.png"}, {"text": "x", "position": "top"}],
                                                       fit={"aspect": "1:1"}, export={"preset": "linkedin", "normalize": False}), _RUN),
    ("fused: the same, a dry run", P(captions=_CAP, graphics=[{"template": "title", "title": "Hi", "end": 1}],
                                     overlays=[{"text": "Now", "fade": 0.2, "end": 1}, {"image": "logo.png"}],
                                     fit={"aspect": "1:1"}, export={"preset": "linkedin"}, loudness={"lufs": -14}), _DRY),
    ("fused: a check and chapters", P(export=_X_EX, check={"platform": "x"}, chapters=[{"at": 0, "title": "One"}]), _RUN),
    ("fused: an alias preset", P(export={"preset": "youtube-shorts", "fit": "crop"}, frame={"aspect": "9:16"}), _DRY),
    ("--staged: the same stages", P(frame={"aspect": "1:1", "fit": "blur"}, captions=_CAP, loudness={"lufs": -14, "tp": -1},
                                    export={"preset": "linkedin"}), _RUN + ["--staged"]),
    ("--staged: layers", P(overlays=[{"image": "logo.png"}], graphics=[{"template": "title", "title": "Hi"}], export=_X_EX), _RUN + ["--staged"]),
    ("staged: a cut", P(_CUT, export=_X_EX), _RUN),
    ("staged: fit to a duration", P(fit={"duration": 1.5}, export=_X_EX), _DRY),
    ("staged: fit changes the rate", P(fit={"fps": 5}, export=_X_EX), _DRY),
    ("staged: fit refuses", P(fit={"aspect": "16/9"}, export=_X_EX), _DRY),
    ("staged: a caption stage that fails", P(captions={"srt": "nocues.srt"}, export=_X_EX), _RUN),
    ("staged: h265", P(export={"preset": "prores"}, output="out.mov"), _RUN),
    ("staged: copy", P(export={"preset": "copy"}, output="out.mkv"), _RUN),
    ("staged: gif", P([{"src": "tall.mp4"}], export={"preset": "gif"}, output="out.gif"), _RUN),
    ("staged: a silence cut", P([{"src": "gaps.mp4"}], silence={"min_silence": 0.4}, export=_X_EX), _DRY),
    ("staged: audio", P(audio={"gain": -2}, export=_X_EX), _DRY),
    ("staged: a video layer", P(overlays=[{"video": "b.mp4"}], export=_X_EX), _DRY),
    ("staged: a VFR source", P([{"src": "vfr.mp4"}], export=_X_EX), _RUN),
    ("staged: a rotated source", P([{"src": "rot.mp4"}], export=_X_EX), _DRY),
    ("staged: subtitles in the source", P([{"src": "subs.mp4"}], export=_X_EX), _RUN),
    ("staged: two audio tracks", P([{"src": "twoaudio.mp4"}], export=_X_EX), _DRY),
    ("staged: two clips", P([{"src": "a.mp4", "out": 1}, {"src": "b.mp4", "out": 1}], frame={"aspect": "16:9"}, export=_X_EX), _RUN),
    ("--intermediate-preset medium", P(_CUT, fit={"width": 80}, export=_X_EX), _DRY + ["--intermediate-preset", "medium"]),
    ("--intermediate-preset ultrafast on a join", P([{"src": "a.mp4", "out": 1}, {"src": "b.mp4", "out": 1}]), _DRY + ["--intermediate-preset", "ultrafast"]),
    ("normalize false and crf", P(export={"preset": "x", "normalize": False, "crf": 30}), _RUN),
    ("crf a word", P(export={"preset": "x", "crf": "low"}), _RUN),
    ("--preview", P(captions=_CAP, export=_X_EX, check={"platform": "x"}), _RUN + ["--preview"]),
    ("--preview of a cut with a frame, a dry run", P(_CUT, frame={"aspect": "1:1", "width": 1200}), _DRY + ["--preview"]),
    ("--preview with nothing to do", P(), _RUN + ["--preview"]),
]

TEMPLATE_CASES = [
    ("--template a missing input", None, ["none.mp4", "--template", "x"]),
    ("--template unknown", None, ["a.mp4", "--template", "vimeo"]),
    ("--template ,", None, ["a.mp4", "--template", ","]),
    ("--template x a missing logo", None, ["a.mp4", "--template", "x", "--logo", "none.png"]),
    ("--template audiogram without --image", None, ["tone.wav", "--template", "audiogram"]),
    ("--template x", None, ["a.mp4", "--template", "x"]),
    ("--template x with everything, a dry run", None, ["a.mp4", "--template", "twitter", "--cues", "cues.txt", "--logo", "logo.png", "--title", "Hi",
                                                       "--brand", "colors.json", "--fit", "blur", "-o", "o/x.mp4", "--dry-run"]),
    ("--template reels --srt, a dry run", None, ["tall.mp4", "--template", "reels", "--srt", "subs.srt", "--title", "Hi", "--dry-run"]),
    ("--template podcast", None, ["gaps.mp4", "--template", "podcast", "--chapters", "chapters.txt"]),
    ("--template linkedin --stop-after fit", None, ["a.mp4", "--template", "linkedin", "--stop-after", "fit"]),
    ("--template x --write-project", None, ["a.mp4", "--template", "x", "--cues", "cues.txt", "--brand", "brand.json", "--write-project", "w.json", "WRITE:x=logo.png"]),
    ("--template tiktok --write-project", None, ["a.mp4", "--template", "tiktok", "--srt", "subs.srt", "--write-project", "w.json", "NOJSON"]),
    ("--template audiogram --write-project", None, ["tone.wav", "--template", "audiogram", "--write-project", "w.json"]),
    ("--write-project over the input", None, ["a.mp4", "--template", "x", "--write-project", "a.mp4", "--overwrite"]),
    ("--write-project over the cues", None, ["a.mp4", "--template", "x", "--cues", "cues.txt", "--write-project", "cues.txt", "--overwrite"]),
    ("--write-project then render it", None, [["a.mp4", "--template", "x", "--write-project", "w.json"], ["w.json", "--dry-run"]]),
    ("a pack, a dry run", None, ["a.mp4", "--template", "x,youtube-shorts,podcast", "--title", "a | b", "--dry-run"]),
    ("a pack", None, ["a.mp4", "--template", "x,podcast", "-o", "o/pack.mp4", "WRITE:o/keep=x"]),
    ("a pack as text", None, ["black.mp4", "--template", "podcast,x", "NOJSON"]),
    ("--template all, a dry run", None, ["a.mp4", "--template", "all", "--dry-run", "NOJSON"]),
    ("a pack --stop-after", None, ["a.mp4", "--template", "all", "--stop-after", "fit"]),
    ("a pack --keep", None, ["a.mp4", "--template", "x,reels", "--keep"]),
    ("a pack --write-project", None, ["a.mp4", "--template", "x,reels", "--write-project", "w.json"]),
    ("a pack over its table", None, ["a.mp4", "--template", "x,reels", "WRITE:a_pack.md=x"]),
    ("a pack into a missing folder", None, ["a.mp4", "--template", "podcast,x", "-o", "none/x.mp4", "--dry-run"]),
]

_TWO = [{"src": "a.mp4", "in": 0.2, "out": 1.8}, {"src": "b.mp4", "speed": 1.5}]
_FMT = ("fcpxml", "xml", "edl", "otio")


def _tl(name, project, formats=_FMT, more=()):
    return [(f"timeline {f}: {name}", project, ["p.json", "--export-timeline", f"t.{f}", *more]) for f in formats]


TIMELINE_CASES = [
    *_tl("two clips, music, chapters", P(_TWO, audio={"music": "bed.m4a", "duck": True, "gain": -2}, frame={"aspect": "16:9", "fps": 25},
                                         chapters=[{"at": 0, "title": "A & \"B\""}, {"at": 1.2, "title": "<C>"}], export=_YT, captions="subs.srt")),
    *_tl("one timecoded clip", P([{"src": "tc.mov", "in": 0.5}])),
    *_tl("a drop-frame clip and a tall one", P([{"src": "ntsc.mov", "in": "00:00:00:10", "out": 1.5}, {"src": "tall.mp4"}],
                                               frame={"aspect": "9:16", "fit": "crop"}, transition={"type": "wipeleft", "duration": 0.4})),
    *_tl("blur, no transition, a mute clip", P([{"src": "mute.mp4"}, {"src": "a.mp4"}], frame={"aspect": "1:1", "fit": "blur"},
                                               transition={"type": "none"}, fit={"aspect": "1:1", "fps": 24}), ("fcpxml", "xml")),
    *_tl("a mute clip dissolved", P([{"src": "mute.mp4"}, {"src": "a.mp4"}, {"src": "tone.wav"}]), ("fcpxml", "xml", "edl")),
    *_tl("a sound first", P([{"src": "tone.wav"}, {"src": "a.mp4"}]), ("otio",)),
    *_tl("a sound first with a rate", P([{"src": "tone.wav", "in": 0.5}, {"src": "a.mp4"}], frame={"fps": 29.97}, audio={"music": "tone.wav", "music_loop": True}), ("xml", "fcpxml")),
    *_tl("a rate XMEML cannot state", P([{"src": "fps12.mp4"}])),
    *_tl("a speed of 200", P([{"src": "a.mp4", "speed": 200}, {"src": "b.mp4"}], transition={"type": "none"}), ("xml",)),
    *_tl("a speed grid", P([{"src": "a.mp4", "in": 0.3, "speed": 1.7}, {"src": "b.mp4", "in": 0.1, "speed": 0.6}], frame={"fps": 24}), ("xml", "edl", "fcpxml")),
    *_tl("overlays", P(overlays=[{"image": "logo.png", "start": 0.35, "end": 1.2, "opacity": 0.5, "fade": 0.1}, {"text": "Hi"},
                                 {"video": "b.mp4", "scale": 40, "position": "-10,5", "chromakey": "green"},
                                 {"logo": True}, {"image": "cover.png", "platform": "reels", "end": 9}], brand="brand.json"),
         ("xml", "otio"), ("WRITE:x=logo.png",)),
    *_tl("a logo without a brand", P(overlays=[{"logo": True}]), ("xml", "edl")),
    *_tl("an overlay's bad position", P(overlays=[{"image": "logo.png", "position": "middle"}]), ("xml",)),
    *_tl("an overlay after the end", P(overlays=[{"image": "logo.png", "start": 5}]), ("xml",)),
    *_tl("an overlay's opacity of 2", P(overlays=[{"image": "logo.png", "opacity": 2}]), ("xml",)),
    *_tl("an overlay a video named image", P(overlays=[{"image": "b.mp4"}]), ("xml",)),
    *_tl("an overlay of no frames", P(overlays=[{"video": "b.mp4", "start": 1.8}]), ("xml",)),
    *_tl("in past the end", P([{"src": "a.mp4", "in": 5}]), ("edl",)),
    *_tl("out past the end", P([{"src": "a.mp4", "out": 5}]), ("edl",)),
    *_tl("an in that is no time", P([{"src": "a.mp4", "in": "abc"}]), ("edl",)),
    *_tl("a clip shorter than its transition", P([{"src": "a.mp4", "out": 0.3}, {"src": "b.mp4"}], transition={"duration": 1}), ("edl",)),
    *_tl("a transition of a word", P(_TWO, transition={"duration": "long"}), ("edl",)),
    *_tl("a speed of a word", P([{"src": "a.mp4", "speed": "fast"}]), ("edl",)),
    *_tl("a frame of 0", P(frame={"width": 0}), ("edl",)),
    *_tl("a frame aspect of 16/9", P(frame={"aspect": "16/9"}), ("edl",)),
    *_tl("a frame fit of zoom", P(frame={"fit": "zoom"}), ("edl",)),
    *_tl("a fit aspect of 16/9", P(fit={"aspect": "16/9"}), ("edl",)),
    *_tl("a fit fit of zoom", P(fit={"fit": "zoom"}), ("edl",)),
    *_tl("no rate", P([{"src": "tone.wav"}]), ("edl",)),
    *_tl("chapters out of order", P(chapters=[{"at": 1, "title": "a"}, {"at": 0.5, "title": "b"}]), ("edl",)),
    *_tl("a chapter past the end", P(chapters=[{"at": 3, "title": "a"}]), ("edl",)),
    *_tl("a chapter file", P(chapters="chapters.txt"), ("edl",)),
    *_tl("a missing clip", P([{"src": "x.mp4"}]), ("edl",)),
    *_tl("no clips", P([]), ("edl",)),
    *_tl("an unknown format", P(), ("mov",)),
    *_tl("a dry run", P(_TWO), ("otio",), ("--dry-run",)),
    *_tl("as text", P(_TWO), ("edl",), ("NOJSON",)),
    ("timeline over a clip", P(), ["p.json", "--export-timeline", "a.edl", "WRITE:a.edl=x"]),
    ("timeline over the chapters", P(chapters="chapters.edl"), ["p.json", "--export-timeline", "chapters.edl", "WRITE:chapters.edl=0:00 A", "--overwrite"]),
    ("timeline: overlays a string", P(overlays="x"), ["p.json", "--export-timeline", "t.xml"]),
]

_C1 = ["p.json", "--cache", "c", "--overwrite"]
_CACHED = P(_CUT, fit={"width": 80}, captions=_CAP, chapters=[{"at": 0, "title": "One"}])
CACHE_CASES = [
    ("--cache twice", _CACHED, [_C1, _C1]),
    ("--cache a branded caption, its logo replaced", P(_CUT, overlays=[{"logo": True}], brand="brand.json"),
     [_C1 + ["WRITE:x=logo.png"], _C1, _C1 + ["TOUCH:logo.png=cover.png"]]),
    ("--cache then a dry run", _CACHED, [_C1, _C1 + ["--dry-run"]]),
    ("--cache, one stage changed", _CACHED, [_C1, _C1 + ["TOUCH:cues.txt=0-0.5 Other\n"]]),
    ("--cache --fast after a full render", P(_CUT), [_C1, _C1 + ["--fast"], _C1 + ["--no-hw"]]),
    ("--cache --from fit", _CACHED, [_C1, _C1 + ["--from", "fit"]]),
    ("--from with nothing cached", _CACHED, _C1 + ["--from", "fit"]),
    ("--cache with an export", P(export=_X_EX, loudness={"lufs": -14}), [_C1, _C1]),
    ("--cache with a missing artifact", P(_CUT), [_C1, _C1 + ["RM:c/*.mp4"]]),
    ("--cache with a damaged sidecar", P(_CUT), [_C1, _C1 + ["DAMAGE:c/*.json"]]),
    ("--cache with a truncated artifact", P(_CUT), [_C1, _C1 + ["DAMAGE:c/*.mp4"]]),
    ("--cache without --json", _CACHED, [_C1 + ["NOJSON"], _C1 + ["NOJSON"]]),
]


def _then(old, new, more=(), first=()):
    return [["old.json", "--staged", *first], ["p.json", "--compare-project", "old.json", "--staged", *more]], {"old.json": old, "p.json": new}


def _diff(name, change, more=(), base=None):
    old = {"output": "old.mp4", "clips": _A, **(base or {})}
    steps, files = _then(old, {**old, "output": "out.mp4", **change}, more)
    return (f"compare-project: {name}", files, steps)


_LAYER = {"text": "One", "start": 0.5, "end": 1, "font_size": 14}
COMPARE_CASES = [
    _diff("the same edit", {}),
    _diff("a layer moved", {"overlays": [{**_LAYER, "text": "Two"}]}, base={"overlays": [_LAYER]}),
    _diff("a layer added, a dry run", {"overlays": [_LAYER]}, ["--dry-run"]),
    _diff("a cue changed", {"captions": {**_CAP, "text": "cues2.txt"}}, ["WRITE:cues2.txt=0-0.8 Hello there\n1-1.8 Other words\n"], {"captions": _CAP}),
    _diff("a caption restyled, a dry run", {"captions": {**_CAP, "size": 30}}, ["--dry-run"], {"captions": _CAP}),
    _diff("an SRT for a cue file, a dry run", {"captions": {"srt": "subs.srt", "size": 20}}, ["--dry-run"], {"captions": _CAP}),
    _diff("inline text, a dry run", {"captions": {"text": "Hello"}}, ["--dry-run"], {"captions": _CAP}),
    _diff("a trim at the head", {"clips": [{"src": "a.mp4", "in": 0.5}]}),
    _diff("a trim at both ends with a layer, a dry run", {"clips": [{"src": "a.mp4", "in": 0.5, "out": 1.5}], "overlays": [_LAYER, {"text": "all"}]},
          ["--dry-run"], {"overlays": [_LAYER, {"text": "all"}], "loudness": {"lufs": -14}}),
    _diff("a gain", {"audio": {"gain": -6}}),
    _diff("the export's preset, a dry run", {"export": _X_EX}, ["--dry-run"], {"export": {"preset": "x", "normalize": False}}),
    _diff("a head put back", {"clips": _A}, base={"clips": [{"src": "a.mp4", "in": 0.5}]}),
    _diff("a clip added", {"clips": [{"src": "a.mp4"}, {"src": "b.mp4"}]}),
    _diff("a frame", {"frame": {"width": 80}, "fit": {"width": 80}}),
    _diff("a speed", {"clips": [{"src": "a.mp4", "in": 0.5, "speed": 2}]}),
    _diff("a layer at no time", {"overlays": [{"text": "x", "start": "abc"}]}),
    ("compare-project: a missing old project", P(), ["p.json", "--compare-project", "none.json"]),
    ("compare-project: an old project never rendered", {"p.json": P(), "old.json": {"output": "old.mp4", "clips": _A}}, ["p.json", "--compare-project", "old.json"]),
    ("compare-project: a plan", {"p.json": P(), "old.json": {"plan_version": 1}}, ["p.json", "--compare-project", "old.json"]),
]

_MAKE = ["TOOL:fit", "a.mp4", "-o", "out.mp4", "--width", "80", "--plan", "plan.json"]
PLAN_CASES = [
    ("a plan of fit", None, [_MAKE, ["plan.json"]]),
    ("a plan of fit, a dry run", None, [_MAKE, ["plan.json", "--dry-run"]]),
    ("a plan of fit, as text", None, [_MAKE, ["plan.json", "NOJSON"]]),
    ("a plan whose input changed", None, [_MAKE, ["plan.json", "TOUCH:a.mp4=b.mp4"]]),
    ("a plan whose input is gone", None, [_MAKE, ["plan.json", "RM:a.mp4"]]),
    ("a plan of export with a check", None, [["TOOL:export", "a.mp4", "-o", "out.mp4", "--preset", "x", "--plan", "plan.json"], ["plan.json"]]),
    ("a plan of a tool that fails", None, [["TOOL:cut", "a.mp4", "-o", "out.mp4", "--start", "0.5", "--plan", "plan.json"], ["plan.json", "WRITE:out.mp4=x"]]),
    ("a plan --compare-project", {"plan_version": 1}, _RUN + ["--compare-project", "x.json"]),
    ("a plan --preview", {"plan_version": 1}, _RUN + ["--preview"]),
    ("a plan of version 2", {"plan_version": 2, "tool": "fit"}, _RUN),
    ("a plan of version '1', logged", {"plan_version": "1"}, _RUN + ["--audit-log", "log.jsonl"]),
    ("a plan of no tool", {"plan_version": 1}, _RUN),
    ("a plan of render", {"plan_version": 1, "tool": "render"}, _RUN),
    ("a plan of an unknown tool, a dry run", {"plan_version": 1, "tool": "../fit"}, _DRY),
    ("a plan with a bad verify", {"plan_version": 1, "tool": "fit", "verify": ["x"]}, _RUN),
    ("a plan with a bad cwd", {"plan_version": 1, "tool": "fit", "cwd": 3}, _RUN),
    ("a plan whose cwd is gone", {"plan_version": 1, "tool": "fit", "cwd": "/nonexistent/dir"}, _RUN),
    ("a plan of batch on no folder", {"plan_version": 1, "tool": "batch", "argv": ["nowhere", "--recipe", "r.json"]}, _RUN),
    ("a plan without argv", {"plan_version": 1, "tool": "fit"}, _RUN),
    ("a plan of a check that reports", {"plan_version": 1, "tool": "check", "argv": ["a.mp4", "--platform", "youtube", "--json-brief"], "verify": [{"tool": "check", "content": True}],
                                        "unbound_inputs": ["a.mp4"]}, _RUN),
]

# what the port refused for a while
RENDER_LATER = [
    ("--hw", P(_CUT), _RUN + ["--hw"]),
    ("--no-hw", P(_CUT), _RUN + ["--no-hw"]),
    ("--hw with an export", P(_CUT, export={"preset": "x"}), _RUN + ["--hw"]),
    ("--plan", P(_CUT), _RUN + ["--plan", "plan.json"]),
    ("a cut snapped to beats", P(_CUT, snap={"to": "beats"}), _RUN),
    ("a speed that is no number", '{"clips": [{"src": "a.mp4", "speed": NaN}]}', _RUN),
    ("a speed past any number", '{"clips": [{"src": "a.mp4", "speed": 123456789012345678901234}]}', _RUN),
    ("half a character", '{"clips": [{"src": "\\ud83d"}]}', _RUN),
    ("a plan of a sequence that changed", {"plan_version": 1, "tool": "sequence", "argv": [], "sequence_frames_sha256": "0" * 64}, _RUN),
    ("a plan that names --hw", {"plan_version": 1, "tool": "fit", "argv": ["a.mp4", "-o", "out.mp4", "--hw"]}, _RUN),
]

RENDER_CASES = (VALIDATION_CASES + STARTER_CASES + STAGE_CASES + EXPORT_CASES + TEMPLATE_CASES + TIMELINE_CASES + CACHE_CASES
                + COMPARE_CASES + PLAN_CASES + RENDER_LATER)


def make_fixtures(fx: Path) -> None:
    fx.mkdir()
    (fx / "meta.txt").write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\ntitle=One\n"
                                 "[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=2000\ntitle=Two\n", encoding="utf-8")
    (fx / "s.srt").write_text("1\n00:00:00,000 --> 00:00:01,000\nhi\n", encoding="utf-8")
    from compare import make_media
    make_media(RENDER_FIXTURES, fx)
    for name, text in TEXTS.items():
        (fx / name).write_text(text, encoding="utf-8")


_TMP = r"[A-Za-z0-9_]{8}"
_MASKS = [(re.compile(p), r) for p, r in (
    (rf"_work_\d+_{_TMP}", "_work_<tmp>"),
    (r"ffskill-(\w+-)?\d+", r"ffskill-\1<pid>"),
    (r"\.normalize-\d+\.", ".normalize-<pid>."),
    (rf"(ffmpeg-skill-(?:text|measure|sequence)-)[A-Za-z0-9_]+(?=[/\\]|\b)", r"\1<tmp>"),
    (rf"(ffskill_(?:render_chapters|meta|join|silence|levels|cut|2pass|verify|compare)_|ffskill-chapters-){_TMP}", r"\1<tmp>"),
    (rf"([/\\])tmp{_TMP}\.txt", r"\1tmp<tmp>.txt"),
    (r"chapters-\d+-", "chapters-<pid>-"),
    (r"@ (0x)?[0-9a-fA-F]+\]", "@ ADDR]"),
    (r'(^|[\s"])[^\s"]*/ffmpeg(?= )', r"\1ffmpeg"),
    # an offset into a cache sidecar, past the number of seconds its stage took
    (r"(line \d{2,} column \d+) \(char \d+\)", r"\1"),
    # a time a record was made at, and how long a cached stage took
    (r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z", "<now>"),
    (r'"(created|seconds|pid|mtime_ns|ino)": [0-9.]+', r'"\1": 0'),
)]


def _refused(stdout: str, d: Path):
    """What a refused call printed: under --json the failure document, else the text (nothing)."""
    try:
        return _mask(json.loads(stdout), d)
    except ValueError:
        return _mask(stdout, d)


def _mask(value, d: Path):
    if isinstance(value, dict):
        # a table names the tool that reads it, and 5.0's name for it is longer
        if str(value.get("output", "")).endswith(".md") and isinstance(value.get("output_identity"), dict):
            value = dict(value, output_identity=dict(value["output_identity"], size=0))
        # a check that printed usage: its last line, the ports' usage being shorter
        value = {k: (v.splitlines()[-1] if k == "stderr_tail" and v else v) for k, v in value.items()}
        return {k: (0 if k in ("mtime_ns", "ino", "pid", "saved_seconds") and isinstance(v, (int, float)) else _mask(v, d))
                for k, v in value.items()}
    if isinstance(value, list):
        return [_mask(v, d) for v in value]
    if isinstance(value, str):
        value = value.replace(str(d), "<dir>").replace(d.name, "<case>")
        for pattern, to in _MASKS:
            value = pattern.sub(to, value)
        value = now(value)
        if "invalid choice" in value:  # cut off at 300 characters, "export.py" and all
            value = value[:240]
    return value


def _names(d: Path):
    """The hashes a run's folder makes its own: a plan's digest (it holds the folder's path and the
    time), and a stage's cache key (it holds its input's mtime and the version that ran it), named by
    the stage it is of."""
    names = {}
    for plan in (d / "plan.json", d / "p.json"):
        if plan.is_file():
            names[hashlib.sha256(plan.read_bytes()).hexdigest()] = f"<{plan.name}'s digest>"
    entries = []
    for side in (d / "c").glob("*.json") if (d / "c").is_dir() else []:
        try:
            doc = json.loads(side.read_text(encoding="utf-8"))
        except ValueError:
            continue
        entries.append((doc["created"], doc["stage"], side.stem))
    for _, stage, key in sorted(entries):
        n = sum(v.startswith(f"<{stage} key") for v in names.values())
        names[key] = f"<{stage} key {n}>"
    return names


def _named(value, names):
    text = json.dumps(value, ensure_ascii=False)
    for digest, name in names.items():
        text = text.replace(digest, name.replace('"', ""))
    # a key no entry was stored under: the stage it is of is beside it
    return json.loads(re.sub(r'"key": "[0-9a-f]{40}"', '"key": "<key>"', text))


def _files(d: Path):
    out = {}
    for p in sorted(d.rglob("*")):
        name = _mask(str(p.relative_to(d)), d)
        if p.is_dir():
            out[name] = "dir"
        elif p.suffix in (".json", ".jsonl", ".md", ".srt", ".ass", ".txt", ".edl", ".fcpxml", ".xml", ".otio"):
            out[name] = _mask(p.read_text(encoding="utf-8", errors="replace"), d)
        elif p.suffix == ".mkv":  # FFmpeg writes a random SegmentUID: the packets instead
            out[name] = subprocess.run(["ffmpeg", "-v", "error", "-i", str(p), "-map", "0", "-c", "copy", "-f", "framemd5", "-"],
                                       capture_output=True, text=True).stdout
        else:
            out[name] = hashlib.sha256(p.read_bytes()).hexdigest()
    return out


def _said(stderr: str, d: Path):
    """Every line on stderr, but a stage's argparse usage, which the ports print shorter."""
    out, usage = [], False
    for line in stderr.splitlines():
        usage = line.startswith("    usage: ") or (usage and ": error: " not in line)
        if not usage:
            out.append(_mask(line, d))
    return out


def _write(d: Path, fx: Path, spec: str):
    name, _, text = spec.partition("=")
    (d / name).parent.mkdir(parents=True, exist_ok=True)
    if (fx / text).is_file() and text:
        shutil.copy2(fx / text, d / name)
    elif name != "x":
        (d / name).write_text(text, encoding="utf-8")


def run_case(base, new, project, argv, d: Path, fx: Path):
    """`new`: this side is 5.0; None: both are 4.x, and nothing is brought to another form."""
    d.mkdir()
    steps = argv if argv and isinstance(argv[0], list) else [argv]
    if isinstance(project, dict) and "p.json" in project:
        files = project
    else:
        files = {} if project is None else {"p.json": project}
    named = json.dumps([files, steps])
    if "brand.json" in named:
        named += "logo.png"
    for name in [n for n, _ in RENDER_FIXTURES] + list(TEXTS):
        if re.search(r"(?<![\w.])" + re.escape(name), named):
            shutil.copy2(fx / name, d / name)
    for name, body in files.items():
        body = body if isinstance(body, str) else json.dumps(body, ensure_ascii=False)
        (d / name).write_text(changes.plan(body) if new else body, encoding="utf-8")
    env = dict(os.environ, OMP_NUM_THREADS="1")
    env.pop("FFMPEG_SKILL_TIMEOUT", None)
    seen = []
    for step in steps:
        cmd = list(base)
        as_json = "NOJSON" not in step
        for a in step:
            if a == "NOJSON":
                continue
            if a.startswith("TOOL:"):
                own = Path(base[-1])
                cmd = [*base[:-1], str(own.with_name(a[5:] + own.suffix))]
            elif a.startswith("WRITE:") or a.startswith("TOUCH:"):
                _write(d, fx, a[6:])
            elif a.startswith("RM:"):
                for p in d.glob(a[3:]):
                    p.unlink()
            elif a.startswith("DAMAGE:"):
                for p in d.glob(a[7:]):
                    # a sidecar's own time has more or fewer digits, which would move the error's offset
                    whole = re.sub(rb'"(created|seconds)": [0-9.]+', rb'"\1": 1.5', p.read_bytes()) if p.suffix == ".json" else p.read_bytes()
                    p.write_bytes(whole[:-20])
            else:
                cmd.append(a)
        if as_json:
            cmd.append("--json")
        proc = subprocess.run(cmd, cwd=d, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
        changes.listen(cmd, proc.stdout, proc.stderr)
        o = {"exit": proc.returncode}
        if proc.returncode == 2:
            # argparse's refusal, or one of the port's own: no document in either contract
            o["stdout"] = _refused(proc.stdout, d)
        else:
            try:
                o["doc"] = _mask(json.loads(proc.stdout), d)
            except ValueError:
                o["stdout"] = _mask(proc.stdout, d)
            o["said"] = _said(proc.stderr, d)
        o["files"] = _files(d)
        o = _named(o, _names(d))
        seen.append(o if new is None else changes.rendered(o, new))
    return seen


def compare(py_tool: Path, rs_tool: Path, work: Path, py_twice: bool, only: str = "", every: int = 1,
            may_vary: bool = False, second: list | None = None):
    fx = work / "render_fixtures"
    make_fixtures(fx)
    if not py_twice:
        py_tool = changes.reference(py_tool.parent.parent, work / "reference") / "scripts" / py_tool.name
    py_base, rs_base = [sys.executable, str(py_tool)], [str(rs_tool)]
    cases = [c for c in RENDER_CASES if only in c[0]]
    if not py_twice:  # tests/changed.py has those
        cases = [c for c in cases if not any(map(changes.two_answers, (c[1], *(c[1].values() if isinstance(c[1], dict) else ()))))]
    cases = cases[::every]
    failures = 0
    for i, (name, project, argv) in enumerate(cases):
        def side(side_base, again=""):
            d = work / f"render_{i:03d}_{side_base[0]}{again}"
            try:
                return run_case(side_base[1], None if py_twice else side_base[0] == "rs", project, argv, d, fx)
            finally:
                shutil.rmtree(d, ignore_errors=True)
        # the two sides at once, each in its own folder: a render is a dozen processes in turn
        with ThreadPoolExecutor(2) as pool:
            got = dict(zip(("py", "rs"), pool.map(side, (("py", py_base), ("rs", py_base if py_twice else rs_base)))))
        def flat(o):  # as text: a NaN in a project is not equal to itself
            return json.dumps(o, indent=1, sort_keys=True, ensure_ascii=False)
        same = flat(got["py"]) == flat(got["rs"])
        if not same and may_vary and not py_twice:
            # as the other tools' second run: one exact pair of runs is enough, since a port that
            # does something else differs on every run
            of_py, of_rs = [flat(got["py"])], [flat(got["rs"])]
            for n in "2345":
                of_py.append(flat(side(("py", py_base), n)))
                of_rs.append(flat(side(("rs", rs_base), n)))
                if same := bool(set(of_py) & set(of_rs)):
                    break
            if same and second is not None:
                second.append(f"render {name}")
        failures += not same
        ends = ",".join(str(o["exit"]) for o in got["py"])
        print(f"{'same' if same else 'DIFF'}  render {name} (exit {ends})", flush=True)
        if not same:
            for line in list(difflib.unified_diff(flat(got["py"]).splitlines(), flat(got["rs"]).splitlines(), "py", "rs", lineterm=""))[2:60]:
                print("      " + line[:400])
    return len(cases), failures
