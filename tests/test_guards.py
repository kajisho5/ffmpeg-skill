#!/usr/bin/env python3
"""Class guards: one test per kind of defect the ledger keeps recording, run over every tool.

docs/defect-guards.json names, for each class of docs/defect-ledger.jsonl with three or more
entries, the test here that catches the class wherever it happens: in the tools that exist and in
one written after the test. A fix of a class whose guard is pending does not pass revert_proof.py,
so a fix of one tool cannot be the end of a class that keeps coming back.
"""
import ast
import importlib.util
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sweep  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent


def chaptered_clip(path: Path, silence_in_the_middle: bool = False) -> None:
    """4 s, 160x90, chapters A 0-2 and B 2-4, Matroska (which keeps a chapter's exact start). With
    `silence_in_the_middle` the sound is a tone, 1.5 s of silence, a tone, for silence.py to cut."""
    work = path.parent
    meta = work / (path.stem + ".ffmeta")
    meta.write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=A\n"
                    "[CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=4000\ntitle=B\n", encoding="utf-8")
    sound = (["-f", "lavfi", "-i", "sine=f=440:d=1:r=48000", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=1.5",
              "-f", "lavfi", "-i", "sine=f=440:d=1.5:r=48000"] if silence_in_the_middle else ["-f", "lavfi", "-i", "sine=f=440:d=4:r=48000"])
    audio = "[1][2][3]concat=n=3:v=0:a=1[a]" if silence_in_the_middle else "[1]anull[a]"
    n_meta = 4 if silence_in_the_middle else 2
    subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=4", *sound,
                    "-f", "ffmetadata", "-i", str(meta), "-filter_complex", audio, "-map", "0:v", "-map", "[a]",
                    "-map_chapters", str(n_meta), "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-shortest", str(path)], check=True)


class TimeGuard(unittest.TestCase):
    """The time class (seven ledger entries by #696: a millisecond read as the next frame, a start
    timecode at the old rate, chapters left at the source's times by pad, fit, reverse, freeze,
    speedramp, cut --segments and silence). The common result writer says chapters_not_retimed
    whenever an output of another length carries chapters and its tool declared no time map
    (emit.source_carry, runner.declare_time_map); this runs every tool on a chaptered clip and
    fails on any tool that says it."""

    def test_a_late_sounds_place_is_the_same_in_every_sound_only_read(self):
        """#787's class on a sound-only read: the demuxer rewrites an MPEG-TS/PS timeline to start
        at the earliest stream it reads, so every read of a file's sound without its picture counted
        from the sound's own first sample. The guard remuxes a take whose sound starts 0.3 s late to
        .ts and fails wherever a tool reads that sound elsewhere than the .mp4 does: the sweep rows
        of the tools that read sound only, and sync.py --replace-audio's written sound."""
        from _fixtures import make_tones_take, sh
        with tempfile.TemporaryDirectory() as tmp:
            mp4 = make_tones_take(Path(tmp) / "late.mp4", start=0.0, audio_late=0.3, dur=7)
            ts = Path(tmp) / "late.ts"
            sh("ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", str(mp4), "-c", "copy", "-f", "mpegts", str(ts))
            differs = {}
            a, b = sweep.facts_for(str(mp4), tmp), sweep.facts_for(str(ts), tmp)
            for tool in ("silence", "scenes", "waveform", "cut", "loop", "caption"):
                if tool not in sweep.TABLE:
                    continue
                rm, rt = sweep.row_for(tool, str(mp4), a, tmp), sweep.row_for(tool, str(ts), b, tmp)
                if {k: v for k, v in rm.items() if k not in ("tool",)} != {k: v for k, v in rt.items() if k not in ("tool",)}:
                    differs[tool] = (rm, rt)
            ref = make_tones_take(Path(tmp) / "ref.mp4", dur=8)
            out = Path(tmp) / "replaced.mp4"
            sh(sys.executable, str(ROOT / "scripts" / "sync.py"), str(ref), str(ts), "--replace-audio", "-o", str(out))
            again = json.loads(sh(sys.executable, str(ROOT / "scripts" / "sync.py"), str(ref), str(out), "--json").stdout)
            if abs(again["offset_seconds"]) > 0.01:
                differs["sync --replace-audio"] = again["offset_seconds"]
            # -copyts is global and -ss preserves timestamps: a .ts reference kept its picture at
            # 1.467 s beside a sound at 0, and a trim of the second's head was padded back
            rstart = json.loads(sh("ffprobe", "-v", "error", "-show_entries", "format=start_time", "-of", "json", str(ts)).stdout)["format"]["start_time"]
            out2 = Path(tmp) / "replaced_ts_ref.mp4"
            sh(sys.executable, str(ROOT / "scripts" / "sync.py"), str(ts), str(Path(tmp) / "late.mp4"), "--replace-audio", "-o", str(out2))
            starts = json.loads(sh("ffprobe", "-v", "error", "-show_entries", "stream=codec_type,start_time", "-of", "json", str(out2)).stdout)["streams"]
            got = {s["codec_type"]: float(s.get("start_time") or 0) for s in starts}
            if got.get("video") != 0.0 or got.get("audio") != 0.0:
                differs["sync --replace-audio (ts reference)"] = (rstart, got)
            late2 = make_tones_take(Path(tmp) / "early.mp4", start=2.0, dur=8)
            out3 = Path(tmp) / "trimmed.mp4"
            sh(sys.executable, str(ROOT / "scripts" / "sync.py"), str(late2), str(Path(tmp) / "late.mp4"), "--replace-audio", "-o", str(out3))
            measured = json.loads(sh(sys.executable, str(ROOT / "scripts" / "sync.py"), str(late2), str(out3), "--json").stdout)
            if abs(measured["offset_seconds"]) > 0.01:
                differs["sync --replace-audio (trimmed head)"] = measured["offset_seconds"]
            self.assertEqual(differs, {}, "these sound-only reads counted the .ts from its sound's first sample")

    def test_a_sound_read_alone_counts_from_the_files_start(self):
        """#787's render half, beside the reads above: a sound-only render of an MPEG-TS/PS (and
        check.py's dropout pass) counted from the sound's own first sample, so a .wav cut, levelled
        or mixed from a .ts lost the sound's lead, and silence.py cut a plan made on the file's
        clock on the sound's. The same content as .ts and .mp4, its sound 0.28 s after its picture:
        every sound-only render puts its first burst, and check.py its dropout, at the same time."""
        def first_burst(path):
            raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:a:0", "-ac", "1", "-ar", "8000",
                                  "-f", "s16le", "-"], capture_output=True).stdout
            return next((i / 8000 for i in range(len(raw) // 2) if abs(int.from_bytes(raw[2 * i:2 * i + 2], "little", signed=True)) > 1600), None)
        with tempfile.TemporaryDirectory() as tmp:
            read = {}
            for ext in ("mp4", "ts"):
                src = Path(tmp) / f"late.{ext}"
                # bursts at 1.0-1.2 and 2.0-2.7 s on the file's clock: the 0.8 s between is a dropout
                subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=4",
                                "-itsoffset", "0.3", "-f", "lavfi", "-i",
                                "aevalsrc='if(between(t+0.3,1,1.2)+between(t+0.3,2,2.7),0.8*sin(2*PI*1000*t),0)':s=48000:d=3.7",
                                "-map", "0:v", "-map", "1:a", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac",
                                str(src)], check=True)
                tool = lambda name, *a: sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{name}.py"), str(src), *a, "--json"])[0] or {}
                dropouts = [c.get("value") for c in tool("check", "--content").get("checks", []) if c.get("check") == "dropouts"]
                got = {"check --content: dropouts": [re.sub(r"\(\d+ ms\)", "", v or "") for v in dropouts]}
                for name, argv in (("cut", ["--start", "0.5", "--end", "3"]), ("loudness", []), ("audio", ["--gain", "0"]), ("silence", [])):
                    out = Path(tmp) / f"{name}_{ext}.wav"
                    tool(name, *argv, "-o", str(out))
                    got[f"{name} -o .wav: first burst"] = round(first_burst(out), 2) if out.exists() else "not written"
                read[ext] = got
            # the fixture's AAC is FFmpeg's default coder: 1.20 s on 6.1 to 9.0, 1.24 s on 9.1's (#659)
            got = read["mp4"]["check --content: dropouts"]
            self.assertEqual(len(got), 1, got)
            self.assertAlmostEqual(float(re.search(r"([\d.]+)s", got[0]).group(1)), 1.2, delta=0.05, msg="the fixture has its dropout")
            differ = {k: (v, read["ts"][k]) for k, v in read["mp4"].items()
                      if json.dumps(v) != json.dumps(read["ts"][k]) and not (isinstance(v, (int, float)) and abs(v - read["ts"][k]) <= 0.01)}
            self.assertEqual(differ, {}, "these rendered or read the sound of a .ts on another clock than the .mp4's (mp4, ts)")

    def test_a_picture_read_alone_counts_from_the_files_start(self):
        """#766, the picture's side of #787: FFmpeg counts a decode of an MPEG-TS/PS's picture
        alone from the picture's own first frame, while a cut counts from the file's start (the
        earlier of the two streams). On a .ts whose sound leads by 21 ms look.py --at 2.5 showed the
        frame after the one cut.py --start 2.5 starts on; with a 0.3 s lead every picture-only read
        was 0.3 s off. The same take as .mp4 (the control), .ts and .mpg, its picture 0.3 s after
        its sound: the frame look.py --at and the review page's still show at T, the time scenes.py
        puts its cut and check.py --levels its worst frame are the frame the file's own clock has
        there (the frame's pts less the file's start_time, where cut.py --start counts)."""
        spec = importlib.util.spec_from_file_location("review_page", ROOT / "scripts" / "_review.py")
        review = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(review)

        def frames(path, extra=()):
            """Every decoded frame (or a picture's one) as RGB bytes, in presentation order."""
            raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:v:0", *extra, "-vf", "scale=160:90,setparams=colorspace=bt709:range=tv",
                                  "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True, check=True).stdout
            return [raw[i:i + 160 * 90 * 3] for i in range(0, len(raw), 160 * 90 * 3)]

        def which(src_frames, picture):
            one = frames(picture)[0]
            return min(range(len(src_frames)), key=lambda k: sum(abs(a - b) for a, b in zip(src_frames[k][::5], one[::5])))

        with tempfile.TemporaryDirectory() as tmp:
            # a black stretch from 2.0 s and one over-white frame at 4.0 s of the picture's own time
            pic = ("testsrc2=s=160x90:r=25:d=6,drawbox=c=black:t=fill:enable='between(t,2,2.39)',"
                   "lutyuv=y=254:enable='between(t,3.99,4.01)'")
            made = {"mp4": ["-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-c:a", "aac"],
                    "ts": ["-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-c:a", "aac", "-f", "mpegts"],
                    "mpg": ["-c:v", "mpeg2video", "-q:v", "2", "-g", "25", "-c:a", "mp2"]}
            said = {}
            for ext, enc in made.items():
                src = Path(tmp) / f"lead.{ext}"
                subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-itsoffset", "0.3", "-f", "lavfi", "-i", pic,
                                "-f", "lavfi", "-i", "sine=f=440:sample_rate=48000:d=6.3", "-map", "0:v", "-map", "1:a",
                                "-pix_fmt", "yuv420p", "-fps_mode", "passthrough", *enc, str(src)], check=True)
                doc = json.loads(subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                                                 "format=start_time:stream=start_time:frame=best_effort_timestamp_time", "-of", "json", str(src)],
                                                capture_output=True, text=True, check=True).stdout)
                origin = float(doc["format"]["start_time"])
                clock = [float(f["best_effort_timestamp_time"]) - origin for f in doc["frames"]]
                self.assertGreater(float(doc["streams"][0]["start_time"]) - origin, 0.25, f"fixture: the {ext} picture starts after its sound")
                src_frames = frames(src)
                at = lambda t: next(k for k, c in enumerate(clock) if c >= t - 0.0005)
                got, want = {}, {}
                for t in (1.5, 3.0):
                    png = Path(tmp) / f"look_{ext}_{t}.png"
                    sweep.run_json([sys.executable, str(ROOT / "scripts" / "look.py"), str(src), "--at", str(t), "--no-timecode", "-o", str(png), "--json"])
                    got[f"look --at {t}"], want[f"look --at {t}"] = which(src_frames, png) if png.exists() else "not written", at(t)
                    (Path(tmp) / review.STILLS).mkdir(exist_ok=True)
                    name = review.still(Path(tmp), f"{ext}_{t}.jpg", str(src), t, review.facts(str(src)).get("format"))
                    got[f"review still {t}"], want[f"review still {t}"] = which(src_frames, Path(tmp) / name) if name else "not written", at(t)
                scenes = sweep.run_json([sys.executable, str(ROOT / "scripts" / "scenes.py"), str(src), "--json"])[0] or {}
                got["scenes: the cut"] = [round(s["start"], 2) for s in scenes.get("scenes") or []][1:2]
                want["scenes: the cut"] = [round(clock[next(k for k, f in enumerate(src_frames) if max(f[::97]) < 40)], 2)]
                levels = sweep.run_json([sys.executable, str(ROOT / "scripts" / "check.py"), str(src), "--levels", "bt709", "--json"])[0] or {}
                worst = ((levels.get("levels") or {}).get("worst_frame") or {}).get("time")
                got["check --levels: worst frame"] = None if worst is None else round(worst, 2)
                want["check --levels: worst frame"] = round(clock[max(range(len(clock)), key=lambda k: sum(src_frames[k][::97]))], 2)
                said.update({f"{ext} {k}": (got[k], want[k]) for k in got if got[k] != want[k]})
            self.assertEqual(said, {}, "these read the picture of a file on another clock than a cut's (got, want)")

    def test_no_tool_leaves_chapters_at_the_source_times(self):
        with tempfile.TemporaryDirectory() as tmp:
            src, sil = Path(tmp) / "chaptered.mkv", Path(tmp) / "chaptered_pause.mkv"
            chaptered_clip(src)
            chaptered_clip(sil, silence_in_the_middle=True)
            said = {}
            for source in (src, sil):
                facts = sweep.facts_for(str(source), tmp)
                # the tools that write a media file: a verdict or a measurement has no chapters to carry
                tools = [t for t, (_, ext) in sweep.TABLE.items() if ext and ext not in (".png", ".jpg")] if source == src else ["silence"]
                for tool in tools:
                    row = sweep.row_for(tool, str(source), facts, tmp)
                    if row.get("status") != "completed":
                        said[tool] = f"did not complete, so it was not checked: {row.get('message')}"
                    elif "chapters_not_retimed" in (row.get("warnings") or []):
                        said[tool] = row
            # the multi-range joins are not in the sweep's table (one minimal call per tool)
            for argv in (["--segments", "0-1,2.5-4"], ["--remove", "1-2.5"], ["--segments", "0-1,2.5-4", "--accurate"]):
                doc, _ = sweep.run_json([sys.executable, str(ROOT / "scripts" / "cut.py"), str(src), *argv,
                                         "-o", str(Path(tmp) / "joined.mkv"), "--overwrite", "--json"])
                codes = [w.get("code") for w in ((doc or {}).get("diagnostics") or {}).get("warnings") or []]
                if "chapters_not_retimed" in codes:
                    said["cut " + " ".join(argv)] = doc.get("diagnostics")
            self.assertEqual(said, {}, "these tools moved the picture in time and left the chapters where the source had them")

    def test_no_tool_leaves_the_choice_of_streams_to_ffmpeg(self):
        """A command with no -map takes a subtitle track along by itself, whatever the tool did to the picture: reverse.py
        without sound kept the cues at their forward times (0.5 s and 3 s of a 6 s clip, both verified), and sync.py
        --trim-second kept them where SECOND had them under a picture it had moved by a second. Every encode a tool of the
        sweep's table plans for a subtitled clip, with and without sound, names its streams (a copy moves its cues with its
        packets), and the two tools write no cue at another moment than its picture."""
        with tempfile.TemporaryDirectory() as tmp:
            cues = Path(tmp) / "c.srt"
            cues.write_text("1\n00:00:00,500 --> 00:00:01,000\na\n\n2\n00:00:03,000 --> 00:00:03,500\nb\n", encoding="utf-8")
            tone = "aevalsrc='0.4*sin(2*PI*(300+200*floor({t}*3))*{t})*gt(mod({t},1.3),0.4)':s=48000:d={d}"

            def clip(name, dur, sound=None):
                path = str(Path(tmp) / name)
                subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=160x90:r=25:d={dur}", "-i", str(cues),
                                *(["-f", "lavfi", "-i", sound] if sound else []), "-map", "0", "-map", "1", *(["-map", "2"] if sound else []),
                                "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-c:s", "srt", path], check=True)
                return path
            silent, sounding = clip("silent.mkv", 5), clip("sounding.mkv", 5, tone.format(t="t", d=5))
            unnamed, planned = {}, set()
            for src in (silent, sounding):
                facts = sweep.facts_for(src, tmp)
                for tool, (args, ext) in sweep.TABLE.items():
                    if ext in (".mp4", ".mkv"):
                        doc, _ = sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{tool.split()[0]}.py"), src, *[a.format(**facts) for a in args],
                                                 "-o", str(Path(tmp) / "dry.mkv"), "--dry-run", "--json"])
                        for cmd in (doc or {}).get("commands") or []:
                            planned.add(tool)
                            if "dry.mkv" in cmd and "-map" not in cmd and " -c copy" not in cmd:
                                unnamed[f"{tool} {Path(src).stem}"] = cmd
            self.assertGreater(len(planned), 20, "the guard saw the tools' commands")
            self.assertEqual(unnamed, {}, "these let ffmpeg choose the streams")
            # SECOND starts one second later, or earlier, than the reference
            late = clip("late.mkv", 4, tone.format(t="(t+1)", d=4))
            for n, (name, argv) in enumerate({"reverse": ["reverse", silent], "reverse --no-audio": ["reverse", sounding, "--no-audio"],
                                              "sync, SECOND late": ["sync", sounding, late, "--trim-second"],
                                              "sync, SECOND early": ["sync", late, sounding, "--trim-second"]}.items()):
                out = str(Path(tmp) / f"moved_{n}.mkv")
                doc, proc = sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], "-o", out, "--json"])
                self.assertEqual((doc or {}).get("status"), "completed", f"{name}: {proc.stderr[-400:]}")
                self.assertNotIn("subtitle", [s.get("codec_type") for s in ffprobe(out)["streams"]], f"{name}: its cues are not where their picture went")


def awkward_clip(path: Path) -> None:
    """The source the sweep guards run every tool on: 320x180 (16:9), 4 s, 5.1 sound, a
    second, stereo track marked default, two chapters and a mov_text subtitle track, MP4. Each property is one a tool has lost or
    misreported before (#470 5.1 folded, #696 chapters, #539 subtitles, #935 a track left out)."""
    work = path.parent
    meta = work / "awkward.ffmeta"
    meta.write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=A\n"
                    "[CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=4000\ntitle=B\n", encoding="utf-8")
    srt = work / "awkward.srt"
    srt.write_text("1\n00:00:00,500 --> 00:00:01,500\nhello\n", encoding="utf-8")
    subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=4",
                    "-f", "lavfi", "-i", "sine=f=440:d=4:r=48000", "-i", str(srt), "-f", "ffmetadata", "-i", str(meta),
                    "-filter_complex", "[1]pan=5.1|FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0,asplit[a][b];[b]pan=stereo|c0=c0|c1=c1[s]",
                    "-map", "0:v", "-map", "[a]", "-map", "[s]", "-disposition:a:0", "0", "-disposition:a:1", "default", "-map", "2",
                    "-map_chapters", "3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac",
                    "-c:s", "mov_text", "-t", "4", str(path)], check=True)


def ffprobe(path: str) -> dict:
    out = subprocess.run(["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", path],
                         capture_output=True, text=True).stdout
    return json.loads(out or "{}")


class SweepGuards(unittest.TestCase):
    """Every tool of tests/sweep.py's table, and the multi-input tools by hand, run once on the
    awkward clip with stdin an open pipe that is never written or closed (the shape an MCP client
    or an agent's shell gives a child, #664). The outputs are kept for the guards below."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        work = cls.work = Path(cls.tmp.name)
        cls.src = str(work / "awkward.mp4")
        awkward_clip(Path(cls.src))
        facts = sweep.facts_for(cls.src, str(work))
        second = str(work / "second.mp4")
        subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2",
                        "-f", "lavfi", "-i", "sine=f=880:d=2:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
                        "-c:a", "aac", "-shortest", second], check=True)
        calls = {}
        for tool, (args, ext) in sweep.TABLE.items():
            out = str(work / f"g_{tool.replace(' ', '_').replace('-', '')}{ext}") if ext else None
            calls[tool] = ([tool.split()[0], cls.src, *[a.format(**facts) for a in args]], out)
        by_hand = {"join": ["join", cls.src, second, "--transition", "none"],
                   "broll": ["broll", cls.src, "--insert", second, "--at", "1", "--duration", "1", "--audio", "mix"],
                   "insert": ["insert", facts["still"], "--duration", "1"],
                   "sync": ["sync", cls.src, second, "--replace-audio"],
                   # a frame of the other shape: bars (#665) and a crop (#688)
                   "export reels pad": ["export", cls.src, "--preset", "reels", "--no-normalize"],
                   "export reels crop": ["export", cls.src, "--preset", "reels", "--fit", "crop", "--no-normalize"],
                   "fit 9:16 crop": ["fit", cls.src, "--aspect", "9:16", "--fit", "crop"],
                   "fit 9:16 pad": ["fit", cls.src, "--aspect", "9:16"],
                   # no single output: the files are the result's outputs (#935)
                   "loudness versions": ["loudness", cls.src, "--versions", "streaming,ebu-r128"],
                   # a font folder without the asked face: nothing about the face is established (#663)
                   "caption fonts-dir": ["caption", cls.src, "--text", facts["cues"], "--fonts-dir", str(work), "--font", "Nowhere Sans"]}
        for name, argv in by_hand.items():
            calls[name] = (argv, None if "--versions" in argv else str(work / f"g_{name.replace(' ', '_').replace(':', '')}.mp4"))
        cls.runs = {}
        for name, (argv, out) in calls.items():
            cmd = [sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], *(["-o", out] if out else []), "--overwrite", "--json"]
            proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                    encoding="utf-8", errors="replace")
            try:
                stdout, stderr = _wait_with_open_stdin(proc)
            except subprocess.TimeoutExpired:
                proc.kill()
                stdout, stderr = proc.communicate()
                cls.runs[name] = {"hung": True, "out": out, "doc": None, "stderr": stderr}
                continue
            start = stdout.find("{")
            try:
                doc = json.loads(stdout[start:]) if start >= 0 else None
            except ValueError:
                doc = None
            cls.runs[name] = {"hung": False, "out": out, "doc": doc if isinstance(doc, dict) else None, "stderr": stderr}

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    @staticmethod
    def _done(r):
        # probe.py's success document is the measurement itself (no status key); check.py's failed
        # verdict is an answer about the file, not a failure of the tool
        doc = r["doc"] or {}
        return bool(doc) and (doc.get("status") == "completed" or ("status" not in doc and not doc.get("error"))
                              or (not r["out"] and (doc.get("error") or {}).get("kind") == "verification"))

    def completed(self):
        return {n: r for n, r in self.runs.items() if self._done(r)}

    def test_every_tool_completed_so_the_guards_saw_it(self):
        """A guard that skips a tool that failed guards nothing there: the first version of the claim
        guard passed with broll folding 5.1 to stereo, because a fixture cut short by its subtitle
        track made broll refuse, and the refusal was skipped. Every call here completes."""
        failed = {n: ((r["doc"] or {}).get("error") or {}).get("message") or r["stderr"][-200:]
                  for n, r in self.runs.items() if not self._done(r)}
        self.assertEqual(failed, {})

    def test_sweep_mp4_audio_and_video_streams_decode(self):
        """Decode the MP4 outputs in the cross-tool sweep on this FFmpeg build.

        The sweep also writes a PNG and has inspection-only tools; those are not MP4s.
        Pixel-value regressions still need their own tests: a successful decode cannot see them.
        """
        runs = {n: r for n, r in self.runs.items() if r["out"] and Path(r["out"]).suffix.lower() == ".mp4"}
        self.assertTrue(runs, "the sweep produced no MP4 cases")
        for name, run in runs.items():
            with self.subTest(tool=name):
                self.assertTrue(self._done(run), f"{name} did not complete: {run['stderr'][-500:]}")
                proc = subprocess.run(["ffprobe", "-v", "error", "-count_frames", "-show_entries",
                                       "stream=codec_type,nb_read_frames", "-of", "json", run["out"]],
                                      capture_output=True, text=True, timeout=60)
                self.assertEqual(proc.returncode, 0, proc.stderr)
                self.assertFalse(proc.stderr.strip(), proc.stderr)
                media = [s for s in json.loads(proc.stdout)["streams"] if s["codec_type"] in ("video", "audio")]
                self.assertTrue(media, run["out"])
                for stream in media:
                    frames = stream.get("nb_read_frames", "")
                    self.assertTrue(frames.isdigit() and int(frames) > 0, stream)

    def test_every_tool_answers_while_its_stdin_stays_open(self):
        """automation (#664 and the two before it): a tool started with an open, silent stdin --
        an MCP client's pipe, an agent's shell -- ends and answers, with no child left waiting
        on it. The MCP server's own path is test_mcp_answers_a_tool_call_while_the_client_keeps_its_pipe_open."""
        self.assertEqual([n for n, r in self.runs.items() if r["hung"]], [])
        self.assertEqual([n for n, r in self.runs.items() if r["doc"] is None], [], {n: r["stderr"][-300:] for n, r in self.runs.items() if r["doc"] is None})

    def test_what_a_caller_sees_first_is_right_on_every_tool(self):
        """surface (#470 stream order, #558 help text, #620's first line): the picture is the first
        stream of every output that has one, and a result that wrote media starts with status
        and wrote, in its --json-brief form too (the form SKILL.md names, where wrote came after the
        command count). Help text on every option is test_every_option_has_help_text."""
        sys.path.insert(0, str(ROOT / "scripts"))
        from _common.emit import _brief
        wrong = {}
        for name, r in self.completed().items():
            doc, out = r["doc"], r["out"]
            if not out or not os.path.exists(out):
                continue
            kinds = [s.get("codec_type") for s in ffprobe(out).get("streams", [])
                     if not (s.get("disposition") or {}).get("attached_pic")]
            if "video" in kinds and kinds[0] != "video":
                wrong[name] = f"stream order {kinds}"
            if doc.get("probe") and os.path.splitext(out)[1] not in (".png", ".jpg", ".gif") and list(doc)[:2] != ["status", "wrote"]:
                wrong[name] = f"first keys {list(doc)[:3]}"
            elif doc.get("wrote") and list(_brief(dict(doc, hint="x"), doc["probe"]))[:3] != ["status", "wrote", "hint"]:
                wrong[name] = f"first keys of the brief form {list(_brief(doc, doc['probe']))[:3]}"
        self.assertEqual(wrong, {})

    def test_no_record_judges_a_file_it_does_not_name(self):
        """not_measured, the half the dry runs cannot reach: font_used said substituted: false with
        file: null (#663)."""
        found = {n: judged_without_a_file(r["doc"]) for n, r in self.completed().items()}
        self.assertEqual({n: f for n, f in found.items() if f}, {})

    def test_a_result_never_says_less_than_the_output_lost(self):
        """claim (#665 bars, #688 a crop, #470 a 5.1 A-roll folded, #620 a length miss, #935 a second track): every
        output is compared with the awkward clip, and a loss the result does not state fails --
        fewer sound channels, a sound track left out, or a picture whose frame is another shape, with no warning,
        source_carry entry or note that says it. The single-input tools say it through
        source_carry; this is what holds the multi-input ones and any tool written later to it."""
        src = ffprobe(self.src)
        s_ch = max(int(s.get("channels") or 0) for s in src["streams"] if s.get("codec_type") == "audio")
        s_tracks = sum(s.get("codec_type") == "audio" for s in src["streams"])
        self.assertEqual(s_tracks, 2, "fixture")
        s_v = next(s for s in src["streams"] if s.get("codec_type") == "video")
        s_ar = int(s_v["width"]) / int(s_v["height"])
        unsaid = {}
        for name, r in self.completed().items():
            doc = r["doc"]
            out = r["out"] or next(iter(doc.get("outputs") or ()), None)
            if not out or not os.path.exists(out) or os.path.splitext(out)[1] in (".png", ".jpg", ".gif"):
                continue
            o = ffprobe(out)
            said = json.dumps({k: doc.get(k) for k in ("source_carry", "diagnostics", "notes")}).lower()
            a = [int(s.get("channels") or 0) for s in o.get("streams", []) if s.get("codec_type") == "audio"]
            # sync --replace-audio puts the other file's sound in by request: its channels are the point
            if a and max(a) < s_ch and name != "sync" and "audio_channels" not in said and "channel" not in said:
                unsaid[name] = f"{s_ch} channels became {max(a)}"
            # join, broll and sync read a second file with sound: which tracks they carry is their choice
            if a and len(a) < s_tracks and name not in ("join", "broll", "sync") and "audio_tracks_dropped" not in said:
                unsaid[name] = f"{s_tracks} audio tracks became {len(a)}"
            v = [s for s in o.get("streams", []) if s.get("codec_type") == "video" and not (s.get("disposition") or {}).get("attached_pic")]
            # a frame of another shape keeps min(r, 1/r) of the picture (a crop) or fills that much of
            # the frame (a pad); below one half the result names it by its warning code
            r_ = (int(v[0]["width"]) / int(v[0]["height"])) / s_ar if v else 1.0
            if v and min(r_, 1 / r_) < 0.5 and name not in ("crop", "insert") \
                    and not any(k in said for k in ("picture_small_in_frame", "picture_mostly_cropped")):
                unsaid[name] = f"frame {v[0]['width']}x{v[0]['height']} from {s_v['width']}x{s_v['height']}, nothing said"
        self.assertEqual(unsaid, {})

    def test_a_lost_subtitle_track_is_said_whatever_the_number_of_sources(self):
        """claim: source_carry compares a result with its one source, so sync.py, multicam.py, grid.py and a render of
        several clips wrote a file without the source's subtitle track and said nothing. Every run of the sweep, those
        tools by hand, and reverse.py's two paths without sound: an output with a picture and no subtitle track says so."""
        self.assertIn("subtitle", [s["codec_type"] for s in ffprobe(self.src)["streams"]], "fixture")
        second, work = str(self.work / "second.mp4"), self.work
        project = work / "two_clips.json"
        project.write_text(json.dumps({"output": "p_render.mp4", "clips": [{"src": self.src}, {"src": second}]}), encoding="utf-8")
        calls = {"sync --trim-second": ["sync", second, self.src, "--trim-second", "-o"], "multicam": ["multicam", self.src, second, "--auto", "1", "-o"],
                 "grid": ["grid", self.src, second, "--cols", "2", "--rows", "1", "-o"], "reverse --no-audio": ["reverse", self.src, "--no-audio", "-o"],
                 "render": ["render", str(project)]}
        runs = {n: r for n, r in self.completed().items() if n != "insert"}  # insert's source is a still
        for n, argv in calls.items():
            out = str(work / "p_render.mp4") if n == "render" else str(work / f"s_{n.split()[-1].strip('-')}.mp4")
            doc, proc = sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], *([out] if argv[-1] == "-o" else []),
                                        "--overwrite", "--json"])
            self.assertEqual((doc or {}).get("status"), "completed", f"{n}: {proc.stderr[-400:]}")
            runs[n] = {"doc": doc, "out": out}
        unsaid = {}
        for name, r in runs.items():
            kinds = [s.get("codec_type") for s in ffprobe(r["out"]).get("streams", [])] if r["out"] and Path(r["out"]).suffix == ".mp4" else []
            said = json.dumps({k: r["doc"].get(k) for k in ("diagnostics", "notes")})
            if "video" in kinds and "subtitle" not in kinds and "subtitle track" not in said and not r["doc"].get("dropped_non_av_streams"):
                unsaid[name] = kinds
        self.assertEqual(unsaid, {}, "these left the source's subtitle track out and said nothing")


def hdr_rgb_clip(path: Path) -> None:
    """2 s of flat red as an HDR RGB picture (gbrp10le FFV1, BT.2020 primaries, PQ), with sound: the
    source that reached the two colour defects (#559 made its YUV with BT.601 under a bt709 tag, #711
    left its primaries and transfer in the container under a bt709 stream)."""
    subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                    "color=c=0xC03028:s=320x180:r=25:d=2,format=gbrp10le", "-f", "lavfi", "-i", "sine=f=440:d=2:r=48000",
                    "-c:v", "ffv1", "-color_primaries", "bt2020", "-color_trc", "smpte2084", "-colorspace", "rgb",
                    "-c:a", "flac", "-ac", "2", str(path)], check=True)


_SDR = {"bt709", "smpte170m", "bt470bg"}
_HDR = {"bt2020", "bt2020nc", "bt2020c", "smpte2084", "arib-std-b67"}


def mixed_tags(v: dict):
    """The colour tags of a video stream that say two things at once (a BT.709 matrix over BT.2020/PQ
    primaries or transfer, or the reverse), or None. A player picks one of them."""
    tags = {k: v.get(k) for k in ("color_space", "color_primaries", "color_transfer") if v.get(k) not in (None, "unknown")}
    return tags if set(tags.values()) & _SDR and set(tags.values()) & _HDR else None


class OddFrameGuard(unittest.TestCase):
    """An odd-sized frame: the runner's even-scale retry reached a -vf only, so freeze, graphics, loop, overlay,
    redact, reverse (with sound), silence and speedramp refused a 4:4:4 clip of 97x73 that the -vf tools retry to
    even, and multicam fitted every camera to the odd frame and failed in ffmpeg. A cut of several ranges opens
    the source once per range, and x265 and SVT-AV1 refuse the frame in words of their own."""

    def test_no_tool_refuses_an_odd_frame_a_vf_tool_retries(self):
        import concurrent.futures
        with tempfile.TemporaryDirectory() as tmp:
            src = str(Path(tmp) / "odd.mkv")
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=64x48:r=10:d=2", "-f", "lavfi", "-i", "sine=d=2",
                            "-vf", "scale=97:73", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv444p", "-c:a", "aac", "-shortest", src], check=True)
            facts = sweep.facts_for(src, tmp)
            calls = {t: [t.split()[0], src, *[a.format(**facts) for a in args], *(["-o", str(Path(tmp) / f"o_{n}{ext}")] if ext else [])]
                     for n, (t, (args, ext)) in enumerate(sweep.TABLE.items())}
            calls["multicam"] = ["multicam", src, src, "--switch", "0-1:0,1-2:1", "-o", str(Path(tmp) / "o_mc.mp4")]
            # a cut that opens the source once per range, and the encoders whose refusal is not x264's words
            ranges = ["cut", src, "--segments", "0-0.5,1-1.5", "--accurate"]
            for name, codec in (("cut ranges", []), ("cut ranges hevc", ["--codec", "hevc"]), ("cut ranges av1", ["--codec", "av1"])):
                calls[name] = [*ranges, *codec, "-o", str(Path(tmp) / f"o_{name.replace(' ', '_')}.mp4")]

            def go(argv):
                proc = subprocess.run([sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], "--overwrite", "--json"],
                                      capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
                try:
                    error = json.loads(proc.stdout[proc.stdout.find("{"):]).get("error") or {}
                except ValueError:
                    return proc.stderr[-200:]  # no document at all: a crash
                bad = error.get("kind") in ("ffmpeg", "internal") or "odd dimensions" in str(error.get("message"))
                return str(error.get("message"))[:200] if bad else None
            with concurrent.futures.ThreadPoolExecutor(os.cpu_count() or 2) as pool:
                outs = {t: pool.submit(go, argv) for t, argv in calls.items()}
                refused = {t: f.result() for t, f in outs.items() if f.result()}
        self.maxDiff = None
        self.assertEqual(refused, {})


class ColorGuard(unittest.TestCase):
    """The color class (#559, #711): an output's tags claim a colour its pixels or its other tags do not
    have. Every tool that writes video, and the BT.709 presets and the mixing tools by hand, run on an
    HDR RGB source; an output whose matrix, primaries and transfer mix SDR and HDR names fails. On
    FFmpeg before 9 the #711 form cannot show (the container's tags came from the encoder), so CI's
    FFmpeg 9 jobs are where this bites hardest."""

    def test_no_output_mixes_sdr_and_hdr_colour_tags(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "hdr_rgb.mkv"
            hdr_rgb_clip(src)
            facts = sweep.facts_for(str(src), tmp)
            outs = {}
            for tool, (_, ext) in sweep.TABLE.items():
                if ext in (".mp4", ".mov", ".mkv", ".webm"):
                    row = sweep.row_for(tool, str(src), facts, tmp)
                    if row.get("status") == "completed":
                        outs[tool] = os.path.join(tmp, f"sweep_{tool.replace(' ', '_').replace('-', '')}{ext}")
            for name, argv in {"export youtube": ["export", str(src), "--preset", "youtube"],
                               "export prores": ["export", str(src), "--preset", "prores"],
                               "grid": ["grid", str(src), str(src)], "join": ["join", str(src), str(src), "--transition", "none"]}.items():
                out = os.path.join(tmp, name.replace(" ", "_") + (".mov" if "prores" in name else ".mp4"))
                doc, _ = sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], "-o", out, "--overwrite", "--json"])
                if (doc or {}).get("status") == "completed":
                    outs[name] = out
            self.assertIn("export youtube", outs, "the BT.709 preset ran, so the guard saw the line #711 was found on")
            mixed = {}
            for name, out in outs.items():
                v = next((st for st in ffprobe(out).get("streams", []) if st.get("codec_type") == "video"), {})
                if mixed_tags(v):
                    mixed[name] = mixed_tags(v)
            self.assertEqual(mixed, {}, "these outputs say SDR in one colour tag and HDR in another")


def _wait_with_open_stdin(proc):
    """communicate() closes stdin; the guard keeps it open, so read the pipes until the tool exits."""
    import threading
    out, err = [], []
    t1 = threading.Thread(target=lambda: out.append(proc.stdout.read()))
    t2 = threading.Thread(target=lambda: err.append(proc.stderr.read()))
    t1.start(); t2.start()
    try:
        proc.wait(timeout=sweep.TIMEOUT_S)
    finally:
        proc.stdin.close()
    t1.join(); t2.join()
    proc.stdout.close(); proc.stderr.close()
    return (out[0] if out else ""), (err[0] if err else "")


_DRY_RUNS: "dict" = {}


def dry_runs():
    """tool -> (result document, stderr) of every writing tool of the sweep's table, run once with --dry-run --json on a
    chaptered clip and kept for the guards that read them (NotMeasuredGuard, TextGuard)."""
    if not _DRY_RUNS:
        import atexit
        import shutil
        tmp = tempfile.mkdtemp(prefix="ffskill-guard-dry-")
        atexit.register(shutil.rmtree, tmp, True)
        src = Path(tmp) / "plain.mkv"
        chaptered_clip(src)
        facts = sweep.facts_for(str(src), tmp)
        for tool, (args, ext) in sweep.TABLE.items():
            if ext:
                doc, proc = sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{tool.split()[0]}.py"), str(src), *[a.format(**facts) for a in args],
                                            "-o", str(Path(tmp) / f"dry{ext}"), "--dry-run", "--json"])
                _DRY_RUNS[tool] = (doc, proc.stderr or "")
    return _DRY_RUNS


class NotMeasuredGuard(unittest.TestCase):
    """not_measured (#663 and five before it): a value is reported as measured where nothing was
    measured. Every tool of the sweep's table is run with --dry-run (nothing is written, so
    nothing about the output can be known) and must say so: verified false, no probe, no `wrote`,
    the output measurements null, and a `would write` line on stderr that prints none of the dry-run
    stub's unmeasured readings (`(0.000s, 0x0, None/None, correct)` from color.py, `0 chapters` from
    metadata.py on a chaptered clip). And in every result of the sweep guards' real runs, a record
    that names no file (`file: null`) carries no boolean judgement about that file."""

    STUB = re.compile(r"\b0\.000s|\b0x0\b|\bNone\b|\b0(?:\.0+)?fps\b|\b0ch\b|\b0Hz\b|\b0 chapters\b")

    def test_a_dry_run_reports_nothing_about_an_output_it_did_not_write(self):
        claimed = {}
        for tool, (doc, stderr) in dry_runs().items():
            if not isinstance(doc, dict) or doc.get("status") != "completed":
                claimed[tool] = "did not complete, so it was not checked"
                continue
            wrong = [k for k in ("probe", "wrote", "output_identity") if doc.get(k)]
            wrong += ["verified"] if doc.get("verified") else []
            wrong += [k for k in ("duration", "width", "height", "fps", "size_bytes") if doc.get(k) is not None]
            wrong += [line for line in stderr.splitlines() if "would write" in line and self.STUB.search(line)]
            if wrong:
                claimed[tool] = wrong
        self.assertEqual(claimed, {})


class DryRunCommandTests(unittest.TestCase):
    """export.py --preset png-sequence recorded its dry run's command by hand, without the -protocol_whitelist file
    (and ./-name) rewrites run() applies, so the plan was not the command a real run starts. A command a tool cannot
    hand to run() goes through runner.record_planned(), and no tool appends _cmdline() to the commands itself."""

    def test_a_dry_run_records_the_command_run_would_start(self):
        by_hand = [f"{p.name}:{n}" for p in sorted((ROOT / "scripts").rglob("*.py")) if p.name != "runner.py"
                   for n, line in enumerate(p.read_text(encoding="utf-8").splitlines(), 1) if re.search(r"commands\.append\(_cmdline\(", line)]
        self.assertEqual(by_hand, [])
        with tempfile.TemporaryDirectory() as tmp:
            clip = Path(tmp) / "a.mov"
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=64x48:r=10:d=1,format=rgba,geq=r='r(X,Y)':g='g(X,Y)':"
                            "b='b(X,Y)':a='X*4'", "-c:v", "qtrle", str(clip)], check=True)
            proc = subprocess.run([sys.executable, str(ROOT / "scripts" / "export.py"), str(clip), "--preset", "png-sequence",
                                   "-o", str(Path(tmp) / "seq"), "--dry-run", "--json"], capture_output=True, text=True, timeout=60)
            self.assertIn("-protocol_whitelist file -i", json.loads(proc.stdout)["commands"][0])


class DryRunWritesNothingGuard(unittest.TestCase):
    """dry_run: a dry run that writes. render.py --init and --write-project said "[dry-run] would write" and wrote
    the file, because each caller of write_sidecar() has to ask for itself (a dry run may need a scratch side file).
    Every option that names a file a tool writes beside its output runs here with --dry-run, and the folder must
    hold what it held. --plan is not here: the plan is what a dry run is for."""

    CASES = {
        "caption --write-srt": ["{c}", "--text", "{cues}", "--write-srt", "{o}/w.srt", "-o", "{o}/w.mp4"],
        "cut --audition": ["{c}", "--segments", "0-1,2-3", "--audition", "{o}", "-o", "{o}/w.mp4"],
        "graphics --write-ass": ["{c}", "--template", "title", "--title", "T", "--write-ass", "{o}/w.ass", "-o", "{o}/w.mp4"],
        "metadata --chapters-out": ["{c}", "--auto-chapters", "--chapters-out", "{o}/w.txt", "-o", "{o}/w.mp4"],
        "metadata --description-out": ["{c}", "--auto-chapters", "--description-out", "{o}/w.txt", "-o", "{o}/w.mp4"],
        "multicam --edl": ["{c}", "{c}", "--switch", "0-1:0,1-2:1", "--edl", "{o}/w.edl", "-o", "{o}/w.mp4"],
        "multicam --write-project": ["{c}", "{c}", "--switch", "0-1:0,1-2:1", "--write-project", "{o}/w.json", "-o", "{o}/w.mp4"],
        "render --export-timeline": ["{p}", "--export-timeline", "{o}/w.fcpxml"],
        "render --init": ["--init", "{o}/w.json"],
        "render --write-project": ["{c}", "--template", "reels", "--write-project", "{o}/w.json"],
        "report -o": ["--after", "{c}", "-o", "{o}/w.html"],
        "scenes --edl": ["{c}", "--highlights", "1", "--edl", "{o}/w.edl"],
        "silence --audition": ["{c}", "--audition", "{o}", "-o", "{o}/w.mp4"],
        "silence --edl": ["{c}", "--edl", "{o}/w.edl", "-o", "{o}/w.mp4"],
        "silence --timemap": ["{c}", "--timemap", "{o}/w.json", "-o", "{o}/w.mp4"],
    }

    def test_a_dry_run_leaves_the_folder_of_every_side_file_as_it_was(self):
        import concurrent.futures
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            clip, cues, project = work / "c.mp4", work / "cues.txt", work / "p.json"
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=10:d=3", "-f", "lavfi", "-i",
                            "aevalsrc='0.3*sin(880*PI*t)*(lt(t,1)+gt(t,2))':d=3", "-pix_fmt", "yuv420p", "-shortest", str(clip)], check=True)
            cues.write_text("0:00-0:01 Hello\n", encoding="utf-8")
            project.write_text(json.dumps({"output": "r.mp4", "clips": [{"src": "c.mp4"}]}), encoding="utf-8")

            def go(n, label, args):
                out = work / f"o{n}"
                out.mkdir()
                proc = subprocess.run([sys.executable, str(ROOT / "scripts" / f"{label.split()[0]}.py"),
                                       *[a.format(c=clip, cues=cues, p=project, o=out) for a in args], "--dry-run", "--json"],
                                      capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
                if proc.returncode:
                    return f"did not complete, so it was not checked: {(proc.stdout + proc.stderr)[-300:]}"
                return sorted(str(p.relative_to(out)) for p in out.rglob("*")) or None
            with concurrent.futures.ThreadPoolExecutor(os.cpu_count() or 2) as pool:
                runs = {label: pool.submit(go, n, label, args) for n, (label, args) in enumerate(self.CASES.items())}
                wrote = {label: f.result() for label, f in runs.items() if f.result()}
        self.maxDiff = None
        self.assertEqual(wrote, {})


class TextGuard(unittest.TestCase):
    """text_presentation: a value written in a form nobody would type. A negative zero in a planned
    command (color.py's `gm=-0` for no tint, sync.py's `-itsoffset -0.000000` for a reference that
    starts at 0, audio.py's `volume=-0` for --duck-amount 0) is the same number as 0 to ffmpeg and
    reads as a sign error to a person checking the plan. Every writing tool of the sweep's table, and
    the two hand-swept calls that reached one, plan no option value of -0 (decision.number writes
    them); `PTS-0.000000` is a subtraction, not a value, and is left."""

    NEGATIVE_ZERO = re.compile(r"(?:^|(?<=[=\s:',]))-0(?:\.0+)?(?=$|[\s,'\[\]]|:(?!\d))")  # not `-map -0:2`, a stream left out

    def test_no_command_plans_a_value_of_negative_zero(self):
        found = {tool: hits for tool, (doc, _) in dry_runs().items()
                 if (hits := [m for c in (doc or {}).get("commands", []) for m in self.NEGATIVE_ZERO.findall(c)])}
        self.assertGreater(len(dry_runs()), 20)
        with tempfile.TemporaryDirectory() as tmp:
            mkv, clip, late = Path(tmp) / "plain.mkv", Path(tmp) / "plain.mp4", Path(tmp) / "late.ts"
            chaptered_clip(mkv)  # its sound starts at -0.021 s; the .mp4 copy's at 0, the reference sync.py met
            for out in (clip, late):
                subprocess.run(["ffmpeg", "-y", "-v", "error", "-i", str(mkv), "-map", "0:v", "-map", "0:a", "-c", "copy", str(out)], check=True)
            self.assertEqual(sweep.run_json([sys.executable, str(ROOT / "scripts" / "probe.py"), str(clip), "--field", "start_time"])[1].stdout.strip(), "0.0")
            for name, cmd in (("sync --replace-audio", ["sync.py", str(clip), str(late), "--replace-audio"]),
                              ("audio --duck-amount 0", ["audio.py", str(clip), "--music", str(late), "--duck", "--duck-amount", "0"])):
                doc, proc = sweep.run_json([sys.executable, str(ROOT / "scripts" / cmd[0]), *cmd[1:], "-o", str(Path(tmp) / "o.mp4"), "--dry-run", "--json"])
                self.assertEqual((doc or {}).get("status"), "completed", proc.stderr[-300:])
                hits = [m for c in doc["commands"] for m in self.NEGATIVE_ZERO.findall(c)]
                if hits:
                    found[name] = hits
        self.assertEqual(found, {})


def judged_without_a_file(node, path=""):
    """Every place in a result where a record has file: null and a true/false about it."""
    found = []
    if isinstance(node, dict):
        if "file" in node and node["file"] is None:
            found += [f"{path}.{k}" for k, v in node.items() if isinstance(v, bool) and k in ("substituted", "embedded", "exists", "matched")]
        for k, v in node.items():
            found += judged_without_a_file(v, f"{path}.{k}")
    elif isinstance(node, list):
        for i, v in enumerate(node):
            found += judged_without_a_file(v, f"{path}[{i}]")
    return found


# the containers a tool's -o can name: one extension per muxer the skill meets (.m2ts and .ts are one
# muxer, but a camera's .m2ts is its own name)
GUARD_CONTAINERS = (".mp4", ".mov", ".mkv", ".webm", ".mxf", ".avi", ".wmv", ".flv", ".nut", ".ts", ".m2ts", ".mpg")


def planned_codecs(cmd: str):
    """(video, sound) encoder names the last -c:v/-c:a (or -c) of a planned ffmpeg command gives."""
    import re
    import shlex
    v = a = None
    tokens = shlex.split(cmd)
    for i, t in enumerate(tokens[:-1]):
        m = re.match(r"^-(?:c|codec)(?::([va]))?(?::\d+)?$|^-(v|a)codec$", t)
        if m:
            kind = m.group(1) or m.group(2)
            v = tokens[i + 1] if kind in (None, "v") else v
            a = tokens[i + 1] if kind in (None, "a") else a
    return v, a


def decoded(path: str, *seek: str, sel: str = "0:V:0") -> int:
    out = subprocess.run(["ffmpeg", "-nostdin", "-v", "error", *seek, "-i", path, "-map", sel, "-f", "framecrc", "-"],
                         capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120).stdout
    return sum(1 for ln in out.splitlines() if ln and not ln.startswith("#"))


class CapabilityGuard(unittest.TestCase):
    """capability (#736, #754, #762): a container that cannot hold what the tools write was written
    to anyway, and the run either failed after the encode started or said verified: true for a file
    a reader that seeks cannot open, or whose lengths the skill reads wrong. Every tool of the sweep's
    table that writes video is run as a dry run into every container: it is refused before ffmpeg
    runs (output_container_codecs), or it completes. Every container and encoder pair a completed
    run plans is then written from a B-frame H.264/AAC clip and read back: as many pictures and
    sound frames after `ffmpeg -ss 0` as from the start (a priming frame stored before 0 aside), and
    each stream's length, as the skill's probe reads it, within 0.05 s of the clip's 2 s. A stream
    copy the muxer refuses writes nothing and fails kind ffmpeg, which is decided
    (docs/design-decisions.md, #754) and passes."""

    def test_every_output_container_is_refused_or_reads_back_after_a_seek(self):
        from concurrent.futures import ThreadPoolExecutor
        sys.path.insert(0, str(ROOT / "scripts"))
        from _common.emit import own_length
        with tempfile.TemporaryDirectory() as tmp:
            src = os.path.join(tmp, "bframes.mp4")
            subprocess.run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=2",
                            "-f", "lavfi", "-i", "sine=r=48000:d=2", "-c:v", "libx264", "-bf", "3", "-pix_fmt", "yuv420p",
                            "-c:a", "aac", src], check=True)
            facts = sweep.facts_for(src, tmp)
            tools = [t for t, (_, ext) in sweep.TABLE.items() if ext == ".mp4"]

            def plan(job):
                tool, ext = job
                out = os.path.join(tmp, f"dry_{tool.replace(' ', '_').replace('-', '')}{ext}")
                doc, _ = sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{tool.split()[0]}.py"), src,
                                         *[a.format(**facts) for a in sweep.TABLE[tool][0]], "-o", out, "--dry-run", "--json"])
                return tool, ext, out, doc or {}
            with ThreadPoolExecutor(max_workers=4) as pool:
                plans = list(pool.map(plan, [(t, e) for e in GUARD_CONTAINERS for t in tools]))
            wrong, pairs = {}, {}
            for tool, ext, out, doc in plans:
                if doc.get("status") != "completed":
                    reason = (doc.get("error") or {}).get("reason")
                    if reason != "output_container_codecs":
                        wrong[f"{tool} {ext}"] = f"dry run neither completed nor refused the container: {(doc.get('error') or {}).get('message')}"
                    continue
                for cmd in doc.get("commands") or []:
                    if cmd.rstrip().endswith(out) or cmd.rstrip().endswith(f"'{out}'"):
                        pairs.setdefault((ext,) + planned_codecs(cmd), tool)
            self.assertTrue(any(k[0] == ".mp4" for k in pairs), "the guard saw what the tools plan for an .mp4")
            for (ext, v, a), tool in sorted(pairs.items(), key=str):
                name = f"{tool}: {v}/{a} into {ext}"
                path = os.path.join(tmp, f"read_{v}_{a}{ext}")
                cmd = ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", src, "-map", "0:V:0", "-map", "0:a:0"]
                cmd += ["-c:v", v or "copy", "-c:a", a or "copy", path]
                proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
                if proc.returncode != 0:
                    if "copy" not in (v, a):
                        wrong[name] = f"planned, and the muxer refused it after the start: {proc.stderr.strip()[-200:]}"
                    continue
                for sel in ("0:V:0", "0:a:0"):
                    whole, seeking = decoded(path, sel=sel), decoded(path, "-ss", "0", sel=sel)
                    # a seek to 0 leaves out a priming frame stored before 0 (Matroska's AAC): one, not more
                    if not whole or whole - seeking > 1:
                        wrong[f"{name} {sel}"] = f"{seeking} of {whole} frames decode after -ss 0"
                meta, _ = sweep.run_json([sys.executable, str(ROOT / "scripts" / "probe.py"), path, "--json"])
                meta = (meta[0] if isinstance(meta, list) else meta) or {}
                for kind in ("video", "audio"):
                    length = own_length(meta.get(kind))
                    if length is None or abs(length - 2.0) > 0.05:
                        wrong[f"{name} {kind}"] = f"the skill reads its length as {length} for 2 s"
            self.assertEqual(wrong, {}, "these containers took what the tools write and gave back a file a reader cannot use")


class IgnoredFlagGuard(unittest.TestCase):
    """ignored_flag (waveform.py --at's video flags, freeze.py --time read as --timeout, #749): a
    flag is taken and does nothing. This catches the part of the class that the parser and the code
    show by themselves, on every tool and on one written after this test: an option declared and
    never read, unless contract --json `deprecated` lists it, which says it goes. A flag that one
    mode of a tool ignores while another reads it is not seen here."""

    # A dest nothing reads by name, kept on purpose: `--keep-hevc` is the 3.0.0 default, accepted so
    # a 2.x command line runs unchanged (docs/design-decisions.md), and argparse refuses it beside
    # `--no-keep-hevc`.
    UNREAD_BY_DESIGN = {("cut", "keep_hevc")}

    def test_every_declared_option_of_every_tool_is_read(self):
        """#749: overlay.py declared --emoji-assets, --emoji-scale and --emoji-max and never read
        them, so a caller's value was accepted and did nothing. Every dest of every tool's parser is
        read: as `<name>.<dest>` or a "<dest>" string in the tool, or as `args.<dest>` /
        `getattr(args, "<dest>")` in the shared modules the tools hand their args to. An option
        `_contract.DEPRECATED` lists ("<tool>.py --flag", where cli) is known: it still has to go."""
        import argparse
        import re
        scripts = ROOT / "scripts"
        sys.path.insert(0, str(scripts))
        import _contract
        shared = "\n".join(p.read_text(encoding="utf-8") for p in sorted(scripts.glob("_*.py")) + sorted((scripts / "_common").glob("*.py"))
                           if p.name != "_contract.py")
        deprecated = {d["what"] for d in _contract.DEPRECATED if d["where"] == "cli"}
        unread = []
        for tool in sorted(scripts.glob("[!_]*.py")):
            src = tool.read_text(encoding="utf-8")
            if tool.stem in _contract.ALIASES:  # an alias hands its args to the tool it names (crop.py -> fit.crop_rect)
                src += (scripts / f"{_contract.ALIASES[tool.stem]}.py").read_text(encoding="utf-8")
            for action in _contract._capture_parser(tool)._actions:
                if isinstance(action, argparse._HelpAction) or (tool.stem, action.dest) in self.UNREAD_BY_DESIGN \
                        or any(f"{tool.name} {o}" in deprecated for o in action.option_strings):
                    continue
                d = re.escape(action.dest)
                if not (re.search(rf"\b\w+\.{d}\b|[\"']{d}[\"']", src)
                        or re.search(rf"\bargs\.{d}\b|getattr\(\s*args\s*,\s*[\"']{d}[\"']", shared)):
                    unread.append(f"{tool.stem}: {'/'.join(action.option_strings) or action.dest}")
        self.assertEqual(unread, [], "options declared and never read")

    def test_no_tool_takes_an_option_this_call_does_not_read(self):
        """The rest of the class: an option one mode reads and another drops (fit.py --crop-x without
        --fit crop, graphics.py --subtitle on a template with no subtitle). Every option of every tool
        in the sweep's table is given one value away from its default in a dry run; one that is
        taken and leaves the plan as it was fails, unless tests/unread_options.py READ_AT_RUN says
        where it is read instead (on measured data, or on what the input holds). The fix is
        runner.refuse_unread with the condition the tool reads it under."""
        import unread_options
        unread = [f"{t} {f}={v}" for t, f, v in unread_options.unchanged(str(ROOT / "demos" / "footage" / "veo_sea.mp4"))
                  if (t, f) not in unread_options.READ_AT_RUN]
        self.assertEqual(unread, [], "options taken and not read: refuse them with runner.refuse_unread")

    def test_no_tool_reads_a_value_typed_at_its_default_as_left_out(self):
        """overlay.py read --position top-right, --opacity 1, --margin 24 and --font "DejaVu Sans" as not given,
        because each equals its default, and drew the brand's value instead: the one value of an option a
        caller could not ask for. What was typed is runner.given_options(); no source decides it by
        comparing an argument with its parser default for equality."""
        import ast
        found = []
        for path in sorted((ROOT / "scripts").rglob("*.py")):
            for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
                if isinstance(node, ast.Compare) and any(isinstance(op, ast.Eq) for op in node.ops) \
                        and any(isinstance(x, ast.Call) and getattr(x.func, "attr", "") == "get_default" for x in [node.left, *node.comparators]):
                    found.append(f"{path.name}:{node.lineno}")
        self.assertEqual(found, [])
        clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
        with tempfile.TemporaryDirectory() as tmp:
            brand = Path(tmp) / "brand.json"
            brand.write_text(json.dumps({"logo": clip.replace("veo_sea.mp4", "none.png"), "safe_margin": 60, "font": "DejaVu Serif"}), encoding="utf-8")
            plan = lambda *typed: json.loads(subprocess.run(
                [sys.executable, str(ROOT / "scripts" / "overlay.py"), clip, "--text", "Hi", "--brand", str(brand), *typed, "-o", str(Path(tmp) / "o.mp4"),
                 "--dry-run", "--json"], capture_output=True, text=True, encoding="utf-8", timeout=120).stdout)["commands"]
            for typed in (("--margin", "24"), ("--font", "DejaVu Sans")):
                self.assertNotEqual(plan(), plan(*typed), typed)

    def test_an_option_with_a_stated_range_is_tried_inside_it(self):
        """color.py --lut-strength (0..1) without --lut was ignored, and the guard above missed it: its
        value (the default times 1.5) was outside the range and refused first. A ranged option is
        tried inside its range, never at 0 (unchanged on many) or at its default."""
        import unread_options
        for spec, want in (({"type": "number", "default": 1.0, "description": "blend, 0..1 (default 1)"}, "0.5"),
                           ({"type": "number", "description": "exposure in stops, -3..3 (default 0)"}, "-1.5"),
                           ({"type": "integer", "default": 20, "description": "block size, 2..64"}, "33")):
            self.assertEqual(unread_options.value(spec), want, spec)
        proc = subprocess.run([sys.executable, str(ROOT / "scripts" / "color.py"), str(ROOT / "demos" / "footage" / "veo_sea.mp4"),
                               "--correct", "--lut-strength", "0.5", "--dry-run", "--json"], capture_output=True, text=True,
                              encoding="utf-8", errors="replace", timeout=120)
        self.assertEqual(json.loads(proc.stdout)["error"]["kind"], "input", proc.stdout[-300:])
        self.assertIn("only read with --lut", proc.stdout)

    def test_export_reads_crf_on_every_preset_or_refuses_it(self):
        """--crf was dropped by every preset whose line has no CRF (prores, dnxhr, qtrle, copy, gif, ...), its 52..63
        refused for vp9-alpha and youtube-av1 whose encoders count to 63, and youtube-hdr's line lost x265's HDR +2
        to the raw value. One table decides now: every preset either writes the value (its encoder's scale, the HDR
        offset kept) and refuses one past the scale's top, or refuses --crf by name."""
        import concurrent.futures
        sys.path.insert(0, str(ROOT / "scripts"))
        import export
        with tempfile.TemporaryDirectory() as tmp:
            clips = {"plain": ("testsrc2=s=64x48:r=10:d=1", ["-c:v", "libx264", "-pix_fmt", "yuv420p"], "mp4"),
                     "alpha": ("testsrc2=s=64x48:r=10:d=1,format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='X*4'", ["-c:v", "qtrle"], "mov"),
                     "hdr": ("testsrc2=s=64x48:r=10:d=1", ["-c:v", "libx265", "-pix_fmt", "yuv420p10le", "-color_primaries", "bt2020",
                                                           "-color_trc", "smpte2084", "-colorspace", "bt2020nc", "-x265-params",
                                                           "log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc"], "mp4")}
            for name, (src, enc, ext) in clips.items():
                subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", src, *enc, str(Path(tmp) / f"{name}.{ext}")], check=True)

            def dry(preset, crf):
                p = export.PRESETS[preset]
                clip = "hdr.mp4" if p.get("hdr_only") else "alpha.mov" if p.get("alpha") else "plain.mp4"
                out = str(Path(tmp) / (f"o_{preset}_{crf}" + ("" if p.get("sequence") else f".{p['ext'] or 'mp4'}")))
                proc = subprocess.run([sys.executable, str(ROOT / "scripts" / "export.py"), str(Path(tmp) / clip), "--preset", preset,
                                       "--crf", str(crf), "-o", out, "--dry-run", "--json"], capture_output=True, text=True, timeout=120)
                return proc.returncode, proc.stdout + proc.stderr
            wrong = []
            with concurrent.futures.ThreadPoolExecutor(os.cpu_count() or 2) as pool:
                runs = {(n, c): pool.submit(dry, n, c) for n in export.PRESETS for c in (40, 51, 52, 63, 64)}
                for n, p in export.PRESETS.items():
                    top = 63 if p.get("codec") == "av1" or "libvpx-vp9" in p["video"] else 51
                    takes = bool(p.get("codec")) or "-crf" in p["video"]
                    for c in (40, 51, 52, 63, 64):
                        code, text = runs[(n, c)].result()
                        if '"missing_tool"' in text or "MISSING_TOOL" in text:
                            continue
                        if not takes:
                            ok = code != 0 and "--crf was given, and it is only read with a preset" in text
                        elif c > top:
                            ok = code != 0 and f"--crf must be between 0 and {top} " in text
                        else:
                            ok = code == 0 and f"-crf {min(51, c + 2) if p.get('hdr_only') else c} " in text
                        if not ok:
                            wrong.append(f"{n} --crf {c}: {text.strip().splitlines()[-1][:120] if text.strip() else code}")
        self.assertEqual(wrong, [])

    def test_grid_refuses_label_options_without_a_label(self):
        """grid.py --label none took --font, --font-size and --font-color and drew nothing with them, and still looked
        the font up (fc-match) for a label it never drew."""
        with tempfile.TemporaryDirectory() as tmp:
            clip = Path(tmp) / "c.mp4"
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=64x48:r=10:d=1", "-pix_fmt", "yuv420p", str(clip)], check=True)
            for flag in ("--font=Foo", "--font-size=20", "--font-color=red"):
                proc = subprocess.run([sys.executable, str(ROOT / "scripts" / "grid.py"), str(clip), str(clip), "--cols", "2", "--rows", "1",
                                       "--label", "none", flag, "-o", str(Path(tmp) / "g.mp4"), "--dry-run"], capture_output=True, text=True, timeout=60)
                self.assertNotEqual(proc.returncode, 0, flag)
                self.assertIn("only read with --label auto", proc.stderr, flag)


class NumericGuard(unittest.TestCase):
    """numeric (#749, #645, #630): a number an option cannot take was taken and read as another
    one. Every numeric option of every tool in the sweep's table is given, in a dry run, the value
    just past each end of the range its help states (a..b, or 0 for "> 0") and 1000000000; each
    must be refused before anything is planned: by the shared step, which names the option, or by
    argparse where the option has choices."""

    def test_no_tool_takes_a_number_outside_the_range_its_help_states(self):
        import edge_values
        clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
        taken = {}
        with tempfile.TemporaryDirectory() as tmp:
            facts = sweep.facts_for(clip, tmp)
            by_tool = edge_values.options()
            for entry, (base, ext) in sweep.TABLE.items():
                tool = entry.split()[0]
                if " " in entry:
                    continue
                out = ["-o", str(Path(tmp) / f"edge{ext}")] if ext else []
                for flag, text in by_tool.get(tool, {}).items():
                    span = re.search(r"(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?)|> 0\b", text)
                    values = ([] if flag == "--length-samples" else ["1000000000"]) + (
                        ["0"] if span and span[0] == "> 0" else [f"{float(span[1]) - 1:g}", f"{float(span[2]) + 1:g}"] if span else [])
                    for value in values:
                        proc = subprocess.run([sys.executable, str(ROOT / "scripts" / f"{tool}.py"), clip, *[a.format(**facts) for a in base],
                                               f"{flag}={value}", *out, "--dry-run", "--overwrite"], capture_output=True, text=True,
                                              encoding="utf-8", errors="replace", timeout=60)
                        if proc.returncode == 0 or not (f"{flag} {float(value):g} is outside what this option takes" in proc.stderr or "invalid choice" in proc.stderr):
                            taken[f"{tool} {flag}={value}"] = next((l for l in proc.stderr.splitlines() if l.startswith("error:")), "ran")[:160]
        self.assertEqual(taken, {})

    def test_a_rational_fps_reaches_every_filter_exactly(self):
        """#840 made rate_text() the one writer of a rate, and waveform.py (showwaves rate=, showspectrum fps=, the
        colour plate's r=, the still's -framerate), fit.py's minterpolate and multicam.py's fps= still wrote --fps
        30000/1001 with :g, as 29.97, which lavfi reads back as 2997/100. No tool formats --fps with :g outside a
        message, and the three write the rational."""
        msg = re.compile(r"\b(info|note|warn|die|refuse|record_\w+|notes\.append|ValueError)\(")
        found = [f"{p.name}:{n}" for p in sorted((ROOT / "scripts").glob("*.py"))
                 for n, line in enumerate(p.read_text(encoding="utf-8").splitlines(), 1)
                 if re.search(r"\{(rate|args\.fps|fps)\b[^{}]*:g\}", line) and "args.fps" in line and not msg.search(line)]
        self.assertEqual(found, [], "a --fps written with :g: use rate_text()")
        with tempfile.TemporaryDirectory() as tmp:
            clip = Path(tmp) / "c.mp4"
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=64x48:r=10:d=1", "-f", "lavfi", "-i", "sine=d=1",
                            "-pix_fmt", "yuv420p", "-shortest", str(clip)], check=True)
            still = Path(tmp) / "s.png"
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=64x48", "-frames:v", "1", str(still)], check=True)
            for argv in (["waveform", clip], ["waveform", clip, "--style", "spectrum"], ["waveform", clip, "--image", still],
                         ["fit", clip, "--duration", "2", "--method", "speed", "--smooth", "interpolate"], ["multicam", clip, clip, "--switch", "0-0.5:0,0.5-1:1"]):
                proc = self._dry(*argv, "--fps", "30000/1001", "-o", Path(tmp) / "o.mp4", "--json")
                cmds = " ".join(json.loads(proc.stdout)["commands"])
                self.assertNotIn("29.97", cmds, argv[1:])
                self.assertIn("30000/1001", cmds, argv[1:])

    def _dry(self, tool, *args):
        return subprocess.run([sys.executable, str(ROOT / "scripts" / f"{tool}.py"), *map(str, args), "--dry-run", "--overwrite"],
                              capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=180)

    def test_no_tool_reads_an_empty_value_as_not_given(self):
        """`speedramp --end ""` ran to the clip's end, `multicam --switch ""` fell through to
        --auto and `caption --srt ""` burnt nothing: a value typed with nothing in it (an unset
        shell variable) was read as the option left out, on 70 options of 21 tools. Every string
        option of every tool in the sweep's table is given "" in a dry run, and the shared step
        refuses it unless the option's help says what empty means (metadata's tags clear)."""
        clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
        doc = json.loads(subprocess.run([sys.executable, str(ROOT / "scripts" / "_contract.py"), "--json", "--static"],
                                        capture_output=True, text=True, encoding="utf-8", check=True).stdout)
        strings = {t["name"]: {s["cli"][0]: s.get("description", "") for s in t["input_schema"]["properties"].values()
                               if isinstance(s.get("cli"), list) and not s.get("common") and "enum" not in s and s["cli"][0] not in ("-o", "--output")
                               and "string" in (s.get("type"), (s.get("items") or {}).get("type"))} for t in doc["tools"]}
        taken, tried = {}, 0
        with tempfile.TemporaryDirectory() as tmp:
            facts = sweep.facts_for(clip, tmp)
            calls = [(entry.split()[0], [a.format(**facts) for a in base], ext) for entry, (base, ext) in sweep.TABLE.items() if " " not in entry]
            calls += [("multicam", [clip, "--auto", "1"], ".mp4"), ("speedramp", ["--speed", "2"], ".mp4")]
            for tool, base, ext in calls:
                for flag, text in strings[tool].items():
                    if "empty" in text or (tool == "speedramp" and flag == "--segment"):
                        continue
                    args = [a for i, a in enumerate(base) if flag not in (a, base[i - 1] if i else None)]
                    proc = self._dry(tool, clip, *args, f"{flag}=", *(["-o", Path(tmp) / f"empty{ext}"] if ext else []))
                    tried += 1
                    if proc.returncode == 0 or f"{flag} is empty" not in proc.stderr and "error: argument" not in proc.stderr:
                        taken[f"{tool} {flag}=''"] = (proc.stderr.strip().splitlines() or ["ran"])[-1][:160]
        self.assertGreater(tried, 100)
        self.assertEqual(taken, {})

    def test_no_tool_takes_a_negative_time(self):
        """`look --at -1` wrote a frame stamped -1:59:59.000 as <stem>_-1.000s.png, and
        `graphics --start -1`, `overlay --start/--end -1` and `look --compare-at -1` were planned:
        the time grammar takes a sign, and only some tools checked it themselves. time_arg() refuses
        it for every flag read through it (an offset that may be negative reads its sign first,
        signed_time_arg). Each such flag, found in the scripts' source, is given -1 on every tool of
        the sweep's table that reads it; `cut --remove` may still start a range before 0."""
        clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
        read = re.compile(r'(?:time_arg|\b_t)\((?:args\.\w+(?:\[i\])?(?: or "0")?|t|comparison|per\([^()]*\)), *(?:[\w\[\]"\.() ]+, *)?"(--[a-z-]+)"')
        flags = {p.stem: sorted(set(read.findall(p.read_text(encoding="utf-8")))) for p in (ROOT / "scripts").glob("*.py")}
        self.assertTrue({"--at", "--compare-at"} <= set(flags["look"]) and {"--start", "--end"} <= set(flags["overlay"]), flags)
        needs = {("look", "--compare-at"): ["--compare", clip], ("loudness", "--start"): ["--measure-only", "--stereo-width"],
                 ("loudness", "--end"): ["--measure-only", "--stereo-width"]}
        instead = {("cut", "--duration"): "--end", ("loop", "--duration"): "--times"}  # the base's option this one replaces
        taken = {}
        with tempfile.TemporaryDirectory() as tmp:
            facts = sweep.facts_for(clip, tmp)
            for tool, (base, ext) in sweep.TABLE.items():
                for flag in flags.get(tool, ()):
                    args = ["--speed", "2"] if tool == "speedramp" else [a.format(**facts) for a in base]
                    gone = {flag, instead.get((tool, flag), flag)}
                    args = [a for i, a in enumerate(args) if not gone & {a, args[i - 1] if i else None}] + needs.get((tool, flag), [])
                    proc = self._dry(tool, clip, *args, f"{flag}=-1", *(["-o", Path(tmp) / f"neg{ext}"] if ext else []))
                    if f"{flag} '-1' is negative" not in proc.stderr:
                        taken[f"{tool} {flag}=-1"] = (proc.stderr.strip().splitlines() or ["ran"])[-1][:160]
            proc = self._dry("cut", clip, "--remove=-1-1", "-o", Path(tmp) / "remove.mp4")
            self.assertEqual(proc.returncode, 0, proc.stderr[-300:])
        self.assertEqual(taken, {})

    def test_no_command_rounds_the_sources_own_rate(self):
        """probe()'s `fps` is 29.97 for a 30000/1001 source, and a filter or -r written from it with :g is read back as
        2997/100: speedramp.py, deinterlace.py --mode field, fit.py --smooth and multicam.py wrote files at another rate than
        their source, which join.py --copy refuses beside it. Every tool of the sweep's table, those paths and the tools that
        take several inputs plan a command for such a clip, and none holds the rounded rate or its double."""
        with tempfile.TemporaryDirectory() as tmp:
            clip = str(Path(tmp) / "ntsc.mp4")
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30000/1001:d=3", "-f", "lavfi", "-i", "sine=d=3",
                            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", clip], check=True)
            facts = sweep.facts_for(clip, tmp)
            calls = {tool: ([tool.split()[0], clip, *[a.format(**facts) for a in args]], ext) for tool, (args, ext) in sweep.TABLE.items() if ext}
            for argv in (["deinterlace", clip, "--mode", "field"], ["fit", clip, "--duration", "5", "--method", "speed", "--smooth", "blend"],
                         ["fit", clip, "--duration", "5", "--method", "speed", "--smooth", "interpolate"], ["multicam", clip, clip, "--auto", "1"],
                         ["broll", clip, "--insert", clip, "--at", "1", "--duration", "1"], ["join", clip, clip], ["grid", clip, clip, "--cols", "2", "--rows", "1"]):
                calls[" ".join(a for a in argv if a != clip)] = (argv, ".mp4")
            wrong = {}
            for name, (argv, ext) in calls.items():
                doc, proc = sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], "-o", str(Path(tmp) / f"o{ext}"), "--dry-run", "--json"])
                self.assertEqual((doc or {}).get("status"), "completed", f"{name}: {proc.stderr[-300:]}")
                if re.search(r"(?<![\d.])(29\.97|59\.94)(?!\d)", " ".join(doc["commands"])):
                    wrong[name] = doc["commands"]
            self.assertEqual(wrong, {}, "write the source's rate with decision.source_rate()")
            for n, (argv, rate) in enumerate(((["deinterlace", clip, "--mode", "field"], "60000/1001"), (["speedramp", clip, "--segment", f"0-{facts['dur']}:2"], "30000/1001"))):
                out = str(Path(tmp) / f"real_{n}.mp4")
                sweep.run_json([sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], "-o", out, "--json"])
                self.assertEqual(ffprobe(out)["streams"][0]["r_frame_rate"], rate, argv[0])

    def test_the_tools_swept_by_hand_take_no_number_outside_their_help(self):
        """The guard above covers the sweep's table; the tools that need a second file were never
        given an edge value, and read 0 as the option left out: `insert --width 0` sized the frame
        from the still, `join --width/--height/--sample-rate 0` took the first clip's, `multicam
        --auto 0` answered "give --switch or --auto", and `multicam --max-offset 0` reported an
        offset it never searched for (sync refused it, A190). Each numeric option of each of them is
        given the value past each end of its help's range, 0 for "> 0", and 1000000000."""
        clip, still = ROOT / "demos" / "footage" / "veo_sea.mp4", ROOT / "demos" / "footage" / "slide_en_1.png"
        calls = {"join": [clip, clip], "grid": [clip, clip, "--cols", "2", "--rows", "1"],
                 "broll": [clip, "--insert", clip, "--at", "1", "--duration", "1"],
                 "background": ["--width", "320", "--height", "240", "--duration", "1"], "insert": [still, "--duration", "1"],
                 "multicam": [clip, clip, "--auto", "1"], "sync": [clip, clip]}
        doc = json.loads(subprocess.run([sys.executable, str(ROOT / "scripts" / "_contract.py"), "--json", "--static"],
                                        capture_output=True, text=True, encoding="utf-8", check=True).stdout)
        taken, tried = {}, set()
        with tempfile.TemporaryDirectory() as tmp:
            for t in (t for t in doc["tools"] if t["name"] in calls):
                for s in t["input_schema"]["properties"].values():
                    if s.get("type") not in ("integer", "number") or s.get("common") or not isinstance(s.get("cli"), list) or s["cli"][0] in ("--quality", "--crf"):
                        continue
                    flag, text = s["cli"][0], s.get("description", "")
                    span = re.search(r"(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?)|> 0\b", text)
                    base = [a for i, a in enumerate(calls[t["name"]]) if flag not in (a, calls[t["name"]][i - 1] if i else None)]
                    for value in ["1000000000"] + (["0"] if span and span[0] == "> 0" else [f"{float(span[1]) - 1:g}", f"{float(span[2]) + 1:g}"] if span else []):
                        proc = self._dry(t["name"], *base, f"{flag}={value}", *([] if t["name"] == "sync" else ["-o", Path(tmp) / "edge.mp4"]))
                        tried.add(f"{t['name']} {flag}={value}")
                        if f"{flag} {float(value):g} is outside what this option takes" not in proc.stderr and "invalid choice" not in proc.stderr:
                            taken[f"{t['name']} {flag}={value}"] = (proc.stderr.strip().splitlines() or ["ran"])[-1][:160]
        self.assertLessEqual({"insert --width=0", "join --sample-rate=0", "multicam --auto=0", "multicam --max-offset=0"}, tried)
        self.assertEqual(taken, {})

    def test_a_value_read_as_another_is_refused(self):
        """Python's own number syntax and a name that stood for "not given": `look --tiles 1_0x1`
        was a 10x1 sheet, `fit --aspect 0:9 --width 200` a 200x200 frame (not "no aspect"),
        `+16:9` an aspect, `overlay --position 1_0,10` a position, `check --expect-changed
        0-1@0,0,1_0,10` a rectangle; `fit --rect ... --duration crop` passed because any option
        holding the word crop counted as unset; and `speedramp --end 0.00001` rebuilt its span
        as `0.0-1e-05:2`, which the segment grammar then could not read."""
        clip = ROOT / "demos" / "footage" / "veo_sea.mp4"
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "v.mp4"
            for tool, args, said in (("look", ["--tiles", "1_0x1", "-o", Path(tmp) / "s.png"], "--tiles must look like 4x3"),
                                     ("look", ["--tiles", "+2x2", "-o", Path(tmp) / "s.png"], "--tiles must look like 4x3"),
                                     ("fit", ["--aspect", "0:9", "--width", "200", "-o", out], "bad aspect '0:9'"),
                                     ("fit", ["--aspect", "+16:9", "-o", out], "bad aspect '+16:9'"),
                                     ("overlay", ["--text", "x", "--position", "1_0,10", "-o", out], "bad --position '1_0,10'"),
                                     ("check", ["--compare", clip, "--expect-changed", "0-1@0,0,1_0,10"], "the rectangle is X,Y,W,H"),
                                     ("fit", ["--rect", "100:100", "--duration", "crop", "-o", out], "run --duration as a second fit.py step"),
                                     ("speedramp", ["--speed", "2", "--end", "0.00001", "-o", out], "holds no frame")):
                with self.subTest(tool=tool, args=args):
                    proc = self._dry(tool, clip, *args)
                    self.assertNotEqual(proc.returncode, 0, proc.stderr[-300:])
                    self.assertIn(said, proc.stderr)
            for tool, args in (("look", ["--tiles", "2x2", "-o", Path(tmp) / "s.png"]), ("fit", ["--aspect", "16:9", "-o", out]),
                               ("overlay", ["--text", "x", "--position", "10,-20", "-o", out]), ("fit", ["--rect", "100:100", "--fit", "crop", "-o", out])):
                self.assertEqual(self._dry(tool, clip, *args).returncode, 0, (tool, args))

    def test_a_range_a_shared_type_states_is_refused_on_every_tool_that_takes_it(self):
        """A frame rate is one type (decision.fps_value) in sixteen tools; fourteen refused 0 by hand and
        caption.py read it as unset. The type states its range (`fps_value.range`) and runner's
        range step reads it, so --fps 0 is refused with kind input wherever --fps is taken, and a
        0 that means nothing elsewhere (--auto-seconds, --max-speed) is refused before it is used."""
        clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
        sys.path.insert(0, str(ROOT / "scripts"))
        import _contract
        from _common import decision
        taken = {}
        with tempfile.TemporaryDirectory() as tmp:
            facts = sweep.facts_for(clip, tmp)
            # under whatever name the tool gives it: --fps, and export.py's --gif-fps
            calls = [(tool, base, ext, a.option_strings[-1]) for tool, (base, ext) in sweep.TABLE.items() if " " not in tool
                     for a in _contract._capture_parser(ROOT / "scripts" / f"{tool}.py")._actions if a.type is decision.fps_value]
            self.assertIn(("export", "--gif-fps"), [(tool, flag) for tool, _base, _ext, flag in calls])
            calls += [("caption", sweep.TABLE["caption"][0], ".mp4", "--auto-seconds"), ("fit", sweep.TABLE["fit"][0], ".mp4", "--max-speed")]
            self.assertGreater(len(calls), 5)
            for tool, base, ext, flag in calls:
                out = ["-o", str(Path(tmp) / f"zero{ext}")] if ext else []
                proc = subprocess.run([sys.executable, str(ROOT / "scripts" / f"{tool}.py"), clip, *[a.format(**facts) for a in base],
                                       f"{flag}=0", *out, "--dry-run", "--json", "--overwrite"], capture_output=True, text=True,
                                      encoding="utf-8", errors="replace", timeout=120)
                err = (json.loads(proc.stdout or "{}").get("error") or {}) if proc.stdout.strip().startswith("{") else {}
                if proc.returncode == 0 or err.get("kind") != "input" or f"{flag} 0 is outside what this option takes" not in err.get("message", ""):
                    taken[f"{tool} {flag}=0"] = err.get("message") or proc.stderr[-160:]
        self.assertEqual(taken, {})

    def test_no_tool_checks_a_bound_the_shared_step_has_already_refused(self):
        """Two dozen of the tools' own range checks could never be true: the shared step refuses
        the same values first (denoise.py's `>= 0`, redact.py's `--x/--y must be >= 0`, audio.py's
        fades and --duck-amount, metadata.py's --max-chapters ...), so each kept a message no caller
        saw and a second reading of the option to keep in step. Every comparison of a parsed
        numeric option with a constant, in every tool, is read against runner.taken_range(): one
        that only refuses values the shared step refuses is dead. An option the tool assigns
        itself (crop.py's --x from --rect) is skipped. A range the tool needs is written in the
        help, where the shared step reads it (stabilize.py's 1..10)."""
        sys.path.insert(0, str(ROOT / "scripts"))
        import _contract
        from _common.runner import taken_range

        def const(node):
            if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
                return None if const(node.operand) is None else -const(node.operand)
            return node.value if isinstance(node, ast.Constant) and type(node.value) in (int, float) else None

        def refused(op, c, side):
            """the values `option op c` (side 'left') or `c op option` (side 'right') is true for, as (below, above):
            below = refuses everything under c (inclusive?), above = everything over c."""
            flip = {ast.Lt: ast.Gt, ast.LtE: ast.GtE, ast.Gt: ast.Lt, ast.GtE: ast.LtE}
            op = flip.get(type(op), type(op)) if side == "right" else type(op)
            return {ast.Lt: ("below", c, False), ast.LtE: ("below", c, True), ast.Gt: ("above", c, False), ast.GtE: ("above", c, True)}.get(op)

        dead, read = [], 0
        for path in sorted((ROOT / "scripts").glob("[a-z]*.py")):
            try:
                actions = {a.dest: a for a in _contract._capture_parser(path)._actions
                           if a.dest not in ("timeout", "length_samples") and (a.type in (int, float) or getattr(a.type, "json_type", None) == "number")}
            except Exception:  # noqa: BLE001 -- a module with no parser (render's helpers) has no option to read
                continue
            tree = ast.parse(path.read_text(encoding="utf-8"))
            assigned = {t.attr for n in ast.walk(tree) if isinstance(n, (ast.Assign, ast.AugAssign, ast.AnnAssign))
                        for t in (n.targets if isinstance(n, ast.Assign) else [n.target]) for t in ([t] if not isinstance(t, ast.Tuple) else t.elts)
                        if isinstance(t, ast.Attribute) and isinstance(t.value, ast.Name) and t.value.id == "args"}
            for node in ast.walk(tree):
                if not isinstance(node, ast.Compare):
                    continue
                terms, verdicts = [node.left, *node.comparators], []
                for i, op in enumerate(node.ops):
                    left, right = terms[i], terms[i + 1]
                    opt, other, side = (left, right, "left") if isinstance(left, ast.Attribute) else (right, left, "right")
                    if not (isinstance(opt, ast.Attribute) and isinstance(opt.value, ast.Name) and opt.value.id == "args"
                            and opt.attr in actions and opt.attr not in assigned and const(other) is not None and refused(op, const(other), side)):
                        verdicts.append(False)  # a bound the step cannot know (len(streams)) keeps the check alive
                        continue
                    read += 1
                    low, high, stated = taken_range(actions[opt.attr])
                    kind, c, inclusive = refused(op, const(other), side)
                    if len(node.ops) > 1:  # `lo <= v <= hi` is read as `not (...)`: each bound refuses the other side
                        kind, inclusive = ("above" if kind == "below" else "below"), not inclusive
                    if kind == "below":   # true for v < c (or <=): never, when the step refuses every value under low
                        verdicts.append(c < low or (c == low and (not inclusive or stated == "> 0")))
                    else:                 # true for v > c (or >=): never past high
                        verdicts.append(c > high or (c == high and not inclusive))
                if verdicts and all(verdicts):
                    dead.append(f"{path.name}:{node.lineno} {ast.unparse(node)} (the shared step takes {stated or f'{low:g}..{high:g}'})")
        self.assertGreater(read, 20)
        self.assertEqual(dead, [])

    def test_a_refusal_names_an_option_the_way_the_caller_typed_it(self):
        """`freeze.py --duration 0` was refused as `--hold must be > 0`, a spelling the caller never
        wrote. Every numeric option with two long spellings, on every tool in the sweep's table, is
        given 0 and -1 under each spelling, and a float one nan under --json (argparse's refusal,
        which names the argument by all its spellings); a refusal names that spelling, once, and no
        other (emit.typed_spellings, run by die() on every message and hint): straighten.py --degrees
        nan --json said `--degrees/--degrees`."""
        clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
        sys.path.insert(0, str(ROOT / "scripts"))
        import _contract
        named, tried = {}, 0
        with tempfile.TemporaryDirectory() as tmp:
            facts = sweep.facts_for(clip, tmp)
            for tool, (base, ext) in sweep.TABLE.items():
                if " " in tool or tool == "verify":  # verify.py has no dry run
                    continue
                for a in _contract._capture_parser(ROOT / "scripts" / f"{tool}.py")._actions:
                    longs = [o for o in a.option_strings if o.startswith("--")]
                    if len(longs) < 2 or a.type not in (int, float):
                        continue
                    given = [i for i, x in enumerate(base) if x in longs]  # the base gives it (straighten's --degrees): this run does
                    rest = [x for i, x in enumerate(base) if not given or i not in (given[0], given[0] + 1)]
                    for spelling in longs:
                        for value in ("0", "-1", "nan") if a.type is float else ("0", "-1"):
                            out = ["-o", str(Path(tmp) / f"alias{ext}")] if ext else []
                            proc = subprocess.run([sys.executable, str(ROOT / "scripts" / f"{tool}.py"), clip, *[x.format(**facts) for x in rest],
                                                   f"{spelling}={value}", *out, "--dry-run", "--overwrite", *(["--json"] if value == "nan" else [])],
                                                  capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
                            tried += 1
                            said = "\n".join(l for l in proc.stderr.splitlines() if l.startswith(("error:", "hint:")))
                            others = [o for o in longs if o != spelling and re.search(rf"(?<![\w-]){re.escape(o)}(?![\w-])", said)]
                            others += [f"{spelling}/{spelling}"] if f"{spelling}/{spelling}" in said else []
                            if proc.returncode and others:
                                named[f"{tool} {spelling}={value}"] = said[:160]
        self.assertGreater(tried, 10)
        self.assertEqual(named, {})

    def test_no_tool_ends_in_a_traceback_on_an_edge_value(self):
        """A value past what a tool computed with ended in a Python traceback and no document: loop
        --crossfade 1e308 (an infinite frame count), caption --fps 0.0001 (a modulo by zero), an empty
        caption --offset, fit --fps 0.0001 (a TimelineError). Every option that takes a value, number
        or time, of every tool in the sweep's table is given 1e308, 0.0001, an empty string and '²' (a
        digit int() cannot read) in a dry run under --json. Any traceback fails, and so does the
        document runner's excepthook prints for it (kind internal): each value is refused or taken."""
        import concurrent.futures
        sys.path.insert(0, str(ROOT / "scripts"))
        import _contract
        clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
        crashed, calls = {}, []
        with tempfile.TemporaryDirectory() as tmp:
            facts = sweep.facts_for(clip, tmp)
            for tool, (base, ext) in sweep.TABLE.items():
                if " " in tool or tool == "verify":  # verify.py has no dry run
                    continue
                for a in _contract._capture_parser(ROOT / "scripts" / f"{tool}.py")._actions:
                    flag = next((o for o in a.option_strings if o.startswith("--")), None)
                    if flag and a.nargs != 0 and not a.choices and flag not in ("--output", "--plan", "--timeout") and flag not in base:
                        calls += [(tool, base, ext, flag, value) for value in ("1e308", "0.0001", "", "\u00b2")]

            def call(n, tool, base, ext, flag, value):
                out = ["-o", str(Path(tmp) / f"tb{n}{ext}")] if ext else []
                proc = subprocess.run([sys.executable, str(ROOT / "scripts" / f"{tool}.py"), clip, *[x.format(**facts) for x in base],
                                       f"{flag}={value}", *out, "--dry-run", "--json", "--overwrite"], capture_output=True, text=True,
                                      encoding="utf-8", errors="replace", timeout=120, stdin=subprocess.DEVNULL)
                if "Traceback (most recent call last)" in proc.stderr or '"kind": "internal"' in proc.stdout:
                    crashed[f"{tool} {flag}={value!r}"] = proc.stderr.strip().splitlines()[-1][:160]

            self.assertGreater(len(calls), 400)
            with concurrent.futures.ThreadPoolExecutor(4) as pool:
                list(pool.map(lambda job: call(*job), [(n, *c) for n, c in enumerate(calls)]))
        self.assertEqual(crashed, {})


_OUTPUT_FLAGS = {"-o", "--output", "--out", "--output-dir", "--out-dir", "--outdir"}
_WRITE_METHODS = {"write_text", "write_bytes", "mkdir", "touch", "symlink_to", "hardlink_to"}
_COPIES = {"copy", "copy2", "copyfile", "copytree", "move"}

# A test that writes a fixed name into a shared directory and is still right to: none today. An entry
# is "file.py:function: the name", with the reason the collision cannot happen.
SHARED_WRITE_BY_DESIGN: "dict[str, str]" = {}


def _call_name(node):
    f = node.func if isinstance(node, ast.Call) else node
    return f.attr if isinstance(f, ast.Attribute) else f.id if isinstance(f, ast.Name) else ""


def _is_text(node):
    return isinstance(node, ast.JoinedStr) or (isinstance(node, ast.Constant) and isinstance(node.value, str))


class _SharedPaths:
    """Which expressions of one test module name a directory every test, run and module shares:
    _fixtures.SHARED_OUT, tests/out spelled out, $OUT read by hand, tempfile.gettempdir(), and a
    module-level name bound to one of them -- or to OUT itself, which outside a test method (at import)
    is SHARED_OUT, so `DIR = OUT / "cut_copy"` is #685's old form and `DIR = OUT.sub("cut_copy")` is not."""

    def __init__(self, tree):
        self.proxies = {"OUT"}   # names that are the per-test proxy inside a test method
        self.shared = {"SHARED_OUT"}
        for node in tree.body + [n for c in tree.body if isinstance(c, ast.ClassDef) for n in c.body]:
            if isinstance(node, ast.Assign) and all(isinstance(t, ast.Name) for t in node.targets):
                names = {t.id for t in node.targets}
                v = node.value
                if isinstance(v, ast.Call) and _call_name(v) == "sub" and self.is_proxy(v.func.value):
                    self.proxies |= names
                elif self.is_proxy(v):
                    self.proxies |= names
                elif self.is_dir(v, at_import=True):
                    self.shared |= names
                    self.proxies -= names

    def is_proxy(self, node):
        return (isinstance(node, ast.Name) and node.id in self.proxies) or (isinstance(node, ast.Attribute) and node.attr == "OUT")

    def is_dir(self, node, at_import=False, local=()):
        if isinstance(node, ast.Name):
            return node.id in self.shared or node.id in local or (at_import and node.id in self.proxies)
        if isinstance(node, ast.Attribute):
            return node.attr == "SHARED_OUT" or (at_import and self.is_proxy(node))
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            return "tests/out" in node.value.replace("\\", "/")
        if isinstance(node, ast.BinOp) and isinstance(node.op, ast.Div):
            if isinstance(node.right, ast.Constant) and node.right.value == "out" and isinstance(node.left, ast.BinOp) \
                    and isinstance(node.left.right, ast.Constant) and node.left.right.value == "tests":
                return True
            return self.is_dir(node.left, at_import, local)
        if isinstance(node, ast.Call):
            name = _call_name(node)
            if name == "gettempdir":
                return True
            if name in ("get", "getenv") and node.args and isinstance(node.args[0], ast.Constant) and node.args[0].value == "OUT":
                return True
            if name in ("Path", "PurePath", "str", "fspath", "resolve", "_path"):
                inner = node.args[0] if node.args else (node.func.value if isinstance(node.func, ast.Attribute) else None)
                return inner is not None and self.is_dir(inner, at_import, local)
            if name == "join" and node.args:
                return self.is_dir(node.args[0], at_import, local)
        if isinstance(node, ast.Subscript) and isinstance(node.slice, ast.Constant) and node.slice.value == "OUT":
            return True
        return False

    def is_named_file(self, node, local_dirs, local_files):
        """A path into a shared directory with a name the test wrote down."""
        if isinstance(node, ast.Name):
            return node.id in local_files
        if isinstance(node, ast.BinOp) and isinstance(node.op, ast.Div):
            return _is_text(node.right) and self.is_dir(node.left, local=local_dirs)
        if isinstance(node, ast.Call) and node.args:
            name = _call_name(node)
            if name == "join" and len(node.args) > 1:
                return self.is_dir(node.args[0], local=local_dirs) and any(_is_text(a) for a in node.args[1:])
            if name == "joinpath" and isinstance(node.func, ast.Attribute):
                return self.is_dir(node.func.value, local=local_dirs) and any(_is_text(a) for a in node.args)
            if name in ("Path", "str", "fspath"):
                return self.is_named_file(node.args[0], local_dirs, local_files)
        return False


def shared_writes(path: Path) -> "list[str]":
    """Every place a test method (or setUp) of `path` writes a fixed name into a shared directory:
    the path's write_text/write_bytes/mkdir/touch, open() for writing, shutil's destination, the
    value after -o/--output, or the last argument of an ffmpeg-style call (one with "-i"). Reads of
    a shared fixture, and setUpClass, which builds the shared fixtures, are not writes here."""
    tree = ast.parse(path.read_text(encoding="utf-8"))
    sp = _SharedPaths(tree)
    found = []
    for fn in ast.walk(tree):
        if not isinstance(fn, (ast.FunctionDef, ast.AsyncFunctionDef)) or not (fn.name.startswith("test") or fn.name == "setUp"):
            continue
        dirs, files = set(), set()
        for _ in range(2):  # an alias of an alias
            for node in ast.walk(fn):
                if isinstance(node, (ast.Assign, ast.AnnAssign, ast.NamedExpr)):
                    targets = node.targets if isinstance(node, ast.Assign) else [node.target]
                    names = {t.id for t in targets if isinstance(t, ast.Name)}
                    if node.value is None:
                        continue
                    if sp.is_named_file(node.value, dirs, files):
                        files |= names
                    elif sp.is_dir(node.value, local=dirs):
                        dirs |= names
        hit = lambda n: sp.is_named_file(n, dirs, files)  # noqa: E731
        for node in ast.walk(fn):
            written = []
            if isinstance(node, ast.Call):
                name = _call_name(node)
                if isinstance(node.func, ast.Attribute) and hit(node.func.value) and (
                        name in _WRITE_METHODS or (name == "open" and any(_is_text(a) and set(a.value) & set("wax+") for a in node.args
                                                                          if isinstance(a, ast.Constant)))):
                    written.append(node.func.value)
                if name == "open" and isinstance(node.func, ast.Name) and node.args:
                    mode = node.args[1] if len(node.args) > 1 else next((k.value for k in node.keywords if k.arg == "mode"), None)
                    if isinstance(mode, ast.Constant) and isinstance(mode.value, str) and set(mode.value) & set("wax+"):
                        written.append(node.args[0])
                if name in _COPIES and len(node.args) > 1:
                    written.append(node.args[1])
                if any(isinstance(a, ast.Constant) and a.value == "-i" for a in node.args) and node.args:
                    written.append(node.args[-1])
            if isinstance(node, (ast.Call, ast.List, ast.Tuple)):
                seq = node.args if isinstance(node, ast.Call) else node.elts
                written += [b for a, b in zip(seq, seq[1:]) if isinstance(a, ast.Constant) and a.value in _OUTPUT_FLAGS]
            for w in written:
                if hit(w):
                    found.append(f"{path.name}:{fn.name}: {ast.unparse(w)} (line {w.lineno})")
    return sorted(set(found))


def _slot_negatives(slot: str) -> "tuple[list[str], list[str]]":
    """(texts that call nothing the slot names, texts that call it), for each alternative of a slot.
    A negative holds the alternative's stem inside a longer word or file, as prose, as another file
    of the same stem, in another case, or as a longer flag; a positive is the call itself, so a
    negative that passes is not passing because the matcher fills nothing."""
    neg, pos = [], []
    for alt in (a.strip() for a in slot.split("|")):
        if not alt:
            continue
        if alt.startswith("-"):
            neg += [f"$ python3 scripts/x.py {alt}-presets a", f"$ python3 scripts/x.py {alt}x a", f"$ python3 scripts/x.py {alt}_b a",
                    f"$ python3 scripts/x.py x{alt} a"]
            pos += [f"$ python3 scripts/x.py {alt} a"]
            continue
        stem = alt[:-3] if alt.endswith(".py") else alt
        neg += [f"I will {stem} the clip", f"execute pre{stem} and {stem}s", f"$ python3 scripts/auto_{stem}.py a",
                f"$ python3 scripts/short{stem}.py a", f"$ python3 scripts/pre-{stem}.py a", f"$ python3 scripts/{stem}_x.py a",
                f"$ python3 scripts/x.{stem}.py a", f"$ ls {stem}.pyc {stem}.py.bak {stem}.mp4", f"$ python3 scripts/{stem.capitalize()}.py a"
                if stem.capitalize() != stem else f"$ python3 scripts/{stem.upper()}.py a", f"mcp__ffmpeg-skill__{stem}_x", f"mcp__ffmpeg-skill__x{stem}"]
        pos += [f"$ python3 scripts/{stem}.py in.mp4 --json"] + ([f"mcp__ffmpeg-skill__{stem}"] if not alt.endswith(".py") else [])
    return neg, pos


def _hand_rolled_slot_tests(tree) -> "list[int]":
    """Lines where a grader tests an alternative of a slot (a name bound by iterating x.split("|"))
    with `in`: a substring of the text or a member of a word set, the form #786's second entry was."""
    lines = []
    for node in ast.walk(tree):
        gens = node.generators if isinstance(node, (ast.ListComp, ast.GeneratorExp, ast.SetComp)) else \
            [node] if isinstance(node, (ast.For, ast.comprehension)) else []
        for g in gens:
            it = g.iter
            if isinstance(it, ast.Call) and _call_name(it) == "split" and it.args and isinstance(it.args[0], ast.Constant) \
                    and it.args[0].value == "|" and isinstance(g.target, ast.Name):
                for n in ast.walk(node):
                    if isinstance(n, ast.Compare) and any(isinstance(o, (ast.In, ast.NotIn)) for o in n.ops) \
                            and any(isinstance(s, ast.Name) and s.id == g.target.id for s in ast.walk(n.left)):
                        lines.append(n.lineno)
    return sorted(set(lines))


class DocumentGuard(unittest.TestCase):
    """surface: under --json a run prints one document on stdout, whatever it does. Every option
    argparse refuses ended with an empty stdout, and export.py --list and caption.py without a
    video printed plain text."""

    def test_every_tool_answers_a_usage_error_with_a_document_under_json(self):
        wrong = {}
        for path in sorted((ROOT / "scripts").glob("[a-z]*.py")):
            for flag in ("--json", "--json-brief"):
                proc = subprocess.run([sys.executable, str(path), "in.mp4", "--no-such-option", flag], capture_output=True, text=True,
                                      encoding="utf-8", errors="replace", timeout=120)
                try:
                    doc = json.loads(proc.stdout)
                    got = (proc.returncode, doc["status"], doc["exit_code"], doc["error"]["kind"], "--no-such-option" in doc["error"].get("hint", ""),
                           "usage:" in proc.stderr, "--no-such-option is not an option" in proc.stderr)
                except (ValueError, KeyError) as exc:
                    got = f"{type(exc).__name__}: {proc.stdout[:80]!r}"
                if got != (2, "failed", 2, "input", True, True, True):
                    wrong[f"{path.stem} {flag}"] = got
        self.assertEqual(wrong, {})
        plain = subprocess.run([sys.executable, str(ROOT / "scripts" / "cut.py"), "in.mp4", "--no-such-option"], capture_output=True, text=True)
        self.assertEqual((plain.returncode, plain.stdout), (2, ""), "without --json it is argparse's usage error alone")

    def test_no_tool_prints_its_own_text_under_json(self):
        """The calls that end before a file is made or a measurement taken: each prints a document."""
        with tempfile.TemporaryDirectory() as tmp:
            cues = Path(tmp) / "c.txt"
            cues.write_text("0:00-0:01 Hi\n", encoding="utf-8")
            clip = str(ROOT / "demos" / "footage" / "veo_sea.mp4")
            calls = (["export", "--list"], ["render", "--list-templates"], ["render", "--init", str(Path(tmp) / "p.json")],
                     ["caption", "--text", str(cues), "--write-srt", str(Path(tmp) / "c.srt")], ["silence", clip, "--list"],
                     ["loudness", clip, "--measure-only"], ["scenes", clip], ["cropdetect", clip], ["check", clip, "--platform", "youtube"])
            for argv in calls:
                for flag in ("--json", "--json-brief"):
                    with self.subTest(call=argv[:2], flag=flag):
                        proc = subprocess.run([sys.executable, str(ROOT / "scripts" / f"{argv[0]}.py"), *argv[1:], flag, "--overwrite"],
                                              capture_output=True, text=True, encoding="utf-8", timeout=300)
                        self.assertIsInstance(json.loads(proc.stdout), dict)


class EscapingGuard(unittest.TestCase):
    """escaping (#558's still and filter paths, the review page, and this): caller text quoted back
    in another form than the caller gave it. The result document printed a Japanese file name as
    typed while multicam.py --write-project, render.py --write-project, silence.py --timemap,
    export.py's manifest, loudness.py --measure-only and doctor --json wrote `\\u30af`. Every JSON a
    script writes goes through emit.json_text(); a json.dumps whose text is printed, written or
    kept in a name to be written later fails here, in every file under scripts/."""

    WRITERS = {"print", "write", "write_text", "write_sidecar"}

    def test_every_json_a_tool_writes_goes_through_json_text(self):
        found, seen = [], 0
        for path in sorted((ROOT / "scripts").rglob("*.py")):
            tree = ast.parse(path.read_text(encoding="utf-8"))
            for stmt in ast.walk(tree):
                if not isinstance(stmt, (ast.Expr, ast.Assign, ast.Return, ast.With)) or isinstance(stmt, ast.With):
                    continue
                dumps = [n for n in ast.walk(stmt) if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute)
                         and n.func.attr == "dumps" and getattr(n.func.value, "id", "") == "json"]
                seen += len(dumps)
                written = any(isinstance(n, ast.Call) and _call_name(n) in self.WRITERS for n in ast.walk(stmt))
                top = stmt.value if isinstance(stmt, ast.Assign) else None
                while isinstance(top, ast.BinOp):  # `text = json.dumps(...) + "\n"`, written a few lines on
                    top = top.left
                kept = top in dumps and all(isinstance(t, ast.Name) for t in stmt.targets)
                if dumps and (written or kept) and path.name != "emit.py":
                    found.append(f"{path.relative_to(ROOT)}:{stmt.lineno}")
        self.assertGreater(seen, 5)  # the hashes, environment values and the helper itself are still read
        self.assertEqual(found, [])
        sys.path.insert(0, str(ROOT / "scripts"))
        from _common.emit import json_text
        self.assertEqual(json_text({"src": "\u30af \u30ea\u30c3\u30d7.mp4"}), '{"src": "\u30af \u30ea\u30c3\u30d7.mp4"}')
        lone = "caf\udce9.mp4"  # a POSIX name that is not UTF-8: escaped, so it encodes and reads back as the same name
        self.assertEqual(json.loads(json_text({"src": lone}).encode("utf-8")), {"src": lone})


class TestClassGuard(unittest.TestCase):
    """The test class (#685 fixed names in a shared output directory, the evals slot that a word
    containing its stem filled, #659 an outcome asserted without the fixture's condition): a verdict
    that rests on something the test does not state. Two of its forms are mechanical and are
    checked here over every test module and every grader. The third, #659's, is not: whether a
    test asserts the condition its fixture's outcome rests on (an alignment of 0 s, a loudness range
    clear of 0) is a fact about FFmpeg and the fixture, not about the code's shape, so no scan finds
    it; #786 stays open for it, and each such test states its condition (test_multicam_switch_energy_
    picks_the_loudest_camera, test_loudness_keeps_each_sound_where_its_picture_is)."""

    def test_no_test_writes_a_fixed_name_into_a_shared_directory(self):
        """#685: every tests/test_*.py, parsed. A test method or setUp that writes a name it wrote
        down into SHARED_OUT, tests/out, $OUT, the system temp directory or a module-level directory
        made from one of them (or from OUT at import) fails: a -k run across modules, a repeated run
        or another test sees that file. OUT, OUT.sub(...), out_path(), out_dir() and tempfile's own
        directories are per test and pass."""
        found = [h for p in sorted((ROOT / "tests").glob("test_*.py")) for h in shared_writes(p)]
        self.assertEqual([h for h in found if h.split(" (line")[0] not in SHARED_WRITE_BY_DESIGN], [],
                         "write these through OUT / out_path() (one directory per test) or a TemporaryDirectory")
        stale = [k for k in SHARED_WRITE_BY_DESIGN if not any(h.startswith(k) for h in found)]
        self.assertEqual(stale, [], "allowed shared writes that no test makes any more")

    def test_the_shared_write_scan_sees_the_685_forms(self):
        """The scan's own control: #685's two forms, the old module-level DIR = OUT / "cut_copy"
        and the old module's own OUT = Path(os.environ.get("OUT", ROOT / "tests" / "out")), and the
        cache form SHARED_OUT / name, are found; the per-test forms are not."""
        old = ('import os\nfrom pathlib import Path\nfrom _fixtures import OUT, SHARED_OUT\nROOT = Path(".")\n'
               'MINE = Path(os.environ.get("OUT", ROOT / "tests" / "out"))\nDIR = OUT / "cut_copy"\nNEW = OUT.sub("cut_copy")\n'
               'class T:\n    def test_a(self):\n        out = DIR / "copy_4.3.mp4"\n        cut_json(self.src, "-o", out)\n'
               '        (MINE / "c_identity.cube").write_text("x")\n        s = SHARED_OUT / "c_source601.mp4"\n'
               '        ffmpeg("-i", self.src, "-c:v", "libx264", s)\n        t = Path(tempfile.gettempdir()) / f"{self.id()}.json"\n'
               '        t.write_text("{}")\n'
               '    def test_b(self):\n        cut_json(self.src, "-o", NEW / "a.mp4")\n        (OUT / "b.txt").write_text("x")\n'
               '        (SHARED_OUT / "source.mp4").exists()\n        ffmpeg("-i", SHARED_OUT / "source.mp4", OUT / "c.mp4")\n')
        with tempfile.TemporaryDirectory() as tmp:
            f = Path(tmp) / "test_old.py"
            f.write_text(old, encoding="utf-8")
            found = shared_writes(f)
        self.assertEqual([h.split(" (line")[0] for h in found],
                         ["test_old.py:test_a: MINE / 'c_identity.cube'", "test_old.py:test_a: out",
                          "test_old.py:test_a: s", "test_old.py:test_a: t"], found)

    def test_no_grader_fills_a_slot_with_a_word_that_contains_its_stem(self):
        """The evals slot form: evals/run.py filled `cut` from "execute". Every grader in evals/
        that reads a prompt's `expect` decides each slot with run._slot_hit and tests no alternative
        with `in` by hand; and for every slot of every corpus, _slot_hit, run.score and
        grade_runs_25.grade leave it unfilled by its stem in prose, in a longer word, in another
        file of the same stem, in another case or as a longer flag, and fill it with the call."""
        sys.path.insert(0, str(ROOT / "evals"))
        try:
            run = importlib.import_module("run")
            g25 = importlib.import_module("grade_runs_25")
        finally:
            sys.path.remove(str(ROOT / "evals"))
        bypass = {}
        for p in sorted((ROOT / "evals").rglob("*.py")):
            src = p.read_text(encoding="utf-8")
            tree = ast.parse(src)
            reads_expect = any(isinstance(n, ast.Constant) and n.value == "expect" for n in ast.walk(tree))
            if reads_expect and p.name != "run.py" and "_slot_hit" not in src:
                bypass[p.name] = "reads expect without run._slot_hit"
            if _hand_rolled_slot_tests(tree):
                bypass[p.name] = f"tests a slot alternative with `in` at lines {_hand_rolled_slot_tests(tree)}"
        self.assertEqual(bypass, {}, "a grader with its own slot matcher")
        slots = set()
        for f in sorted((ROOT / "evals").glob("*.json")):
            raw = json.loads(f.read_text(encoding="utf-8"))
            items = raw.get("tasks", []) if isinstance(raw, dict) else raw
            slots |= {e for t in items if isinstance(t, dict) for e in (t.get("expect") or []) if isinstance(e, str)}
        self.assertGreater(len(slots), 40, "the corpora's slots were read")
        filled, missed = {}, {}
        with tempfile.TemporaryDirectory() as tmp:
            for i, slot in enumerate(sorted(slots)):
                neg, pos = _slot_negatives(slot)
                for text in neg:
                    d = Path(tmp) / f"n{i}"
                    d.mkdir(exist_ok=True)
                    (d / "transcript.txt").write_text(text + "\n\n## Report\nDone: out.mp4\n", encoding="utf-8")
                    verdicts = {"_slot_hit": run._slot_hit(slot, text), "score": run.score(text, {"expect": [slot]})[0],
                                "grade_runs_25": g25.grade({"id": "n", "expect": [slot]}, d)["verdict"] == "pass"}
                    if any(verdicts.values()):
                        filled.setdefault(slot, []).append((text, [k for k, v in verdicts.items() if v]))
                for text in pos:
                    d = Path(tmp) / f"p{i}"
                    d.mkdir(exist_ok=True)
                    (d / "transcript.txt").write_text(text + "\n\n## Report\nDone: out.mp4\n", encoding="utf-8")
                    # grade_runs_25 reads commands only (`$ ` lines); an MCP tool name is not one there
                    if not run._slot_hit(slot, text) or (text.startswith("$ ") and g25.grade({"id": "p", "expect": [slot]}, d)["verdict"] != "pass"):
                        missed.setdefault(slot, []).append(text)
        self.assertEqual(filled, {}, "slots a text that calls none of their scripts fills")
        self.assertEqual(missed, {}, "slots the call itself does not fill (the negatives above would prove nothing)")


class GuardRegistryTests(unittest.TestCase):
    def test_every_class_with_three_entries_has_a_guard_or_a_pending_issue(self):
        """A class the ledger records three times is registered in docs/defect-guards.json, with
        the test that guards it or the issue where the guard is still to be written; a registered
        test exists. A new class that reaches three fails this until it is registered."""
        guards = json.loads((ROOT / "docs" / "defect-guards.json").read_text(encoding="utf-8"))
        spec = importlib.util.spec_from_file_location("defect_ledger", ROOT / ".github" / "scripts" / "defect_ledger.py")
        ledger = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(ledger)
        rows = ledger.rows(ROOT)
        counts = {}
        for r in rows:
            counts[r["class"]] = counts.get(r["class"], 0) + 1
        due = sorted(c for c, n in counts.items() if n >= guards["threshold"])
        self.assertEqual([c for c in due if c not in guards["classes"]], [], "classes recorded often enough to need a guard")
        sources = "\n".join(p.read_text(encoding="utf-8") for p in (ROOT / "tests").glob("test_*.py"))
        for name, entry in guards["classes"].items():
            self.assertTrue(entry.get("test") or entry.get("pending"), name)
            if entry.get("test"):
                module, cls, method = entry["test"].split(".")
                self.assertIn(f"def {method}(", (ROOT / "tests" / f"{module}.py").read_text(encoding="utf-8"), entry["test"])
                self.assertIn(f"class {cls}(", sources, entry["test"])


if __name__ == "__main__":
    unittest.main()
