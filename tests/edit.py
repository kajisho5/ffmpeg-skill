#!/usr/bin/env python3
"""`edit`, run as people run it.

    python3 tests/edit.py --program target/release/ffmpeg-skill [--part ordinary,whole,wishes,awkward,colour,moment,guessed,local] [--only NAME]

ordinary  the benchmark's 24 everyday requests, one `edit` call each, graded by the benchmark's own
          checkers (benchmarks/tasks.py), which measure the file and do not read what was said.
whole     the benchmark's eight whole jobs (benchmarks/jobs.py), in three calls at most, graded the same way.
wishes    each wish that changes something a file can be asked about, and the file is asked: which colour is in
          view, how loud a tone is and when it begins, which captions there are, what the tags say.
awkward   clips that trip editors (a late picture, no sound, turned by its metadata, HDR, odd sizes, a
          varying rate, ...), each with fifteen kinds of wish: every run passes its own checks, or ends
          with the answer listed in HONEST.
colour    one colour, written in every way a camera or a program writes it, is the same colour in everything
          that is made of it.
moment    a stretch from the middle, or the whole, is that stretch, frame by frame and in its sound, whatever the file is: with an index,
          without one, with one keyframe in twenty seconds, with a clock that begins at ninety.
guessed   calls as somebody writes them who has not read the help: they work, or say what to write.
local     every file handed to FFmpeg is opened as a local file, and FFMPEG_SKILL_ROOTS holds.
Everything it reads is made here with FFmpeg's own test sources.
"""
import argparse
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "benchmarks"))
import jobs  # noqa: E402
import tasks  # noqa: E402

ORDINARY = {
    "cut": "ramp.mp4 -o out.mp4 --from 0:02 --to 0:06",
    "resize": "clip.mp4 -o out.mp4 --size 1280x720",
    "vertical": "clip.mp4 -o out.mp4 --frame 9:16",
    "mute": "clip.mp4 -o out.mp4 --mute",
    "fade": "clip.mp4 -o out.mp4 --fade 1",
    "join": "a.mp4 b.mp4 -o out.mp4",
    "captions": "flat.mp4 -o out.mp4 --captions subs.srt",
    "loudness": "quiet.mp4 -o out.mp4 --lufs -14",
    "reel": "long.mp4 -o out.mp4 --for reels --first 15",
    "silence": "talk.mp4 -o out.mp4 --no-pauses",
    "speed": "clip.mp4 -o out.mp4 --speed 2",
    "rotate": "halves.mp4 -o out.mp4 --rotate 90",
    "extract_audio": "clip.mp4 -o out.mp3",
    "gif": "clip.mp4 -o out.gif --first 3",
    "thumbnail": "ramp.mp4 -o out.jpg --at 4",
    "last5": "ramp.mp4 -o out.mp4 --last 5",
    "square": "clip.mp4 -o out.mp4 --frame 1:1",
    "louder": "clip.mp4 -o out.mp4 --gain 6",
    "grayscale": "clip.mp4 -o out.mp4 --grayscale",
    "replace_audio": "clip.mp4 -o out.mp4 --audio music.wav",
    "webm": "clip.mp4 -o out.webm",
    "fps24": "clip.mp4 -o out.mp4 --fps 24",
    "letterbox": "tall.mp4 -o out.mp4 --size 1920x1080 --bars",
    "size_limit": "big.mp4 -o out.mp4 --max-mb 2",
}

JOBS = {
    "reel_from_talk": ["edit talk.mp4 -o out.mp4 --for reels --no-pauses --focus 350,360 --captions talk.srt"],
    "phone_clip": ["edit phone.mp4 -o out.mp4 --rotate 90 --clean --lufs -16"],
    "three_platforms": ["edit master.mp4 -o tiktok.mp4 --for tiktok", "edit master.mp4 -o youtube.mp4 --for youtube",
                        "edit master.mp4 -o square.mp4 --frame 1:1 --lufs -14"],
    "podcast_episode": ["edit episode.wav -o episode.mp3 --trim --lufs -16 --title 'Episode 12' --chapters '0:00 Intro, 0:20 Interview, 0:40 Outro'"],
    "short_film": ["edit one.mp4 two.mp4 three.mp4 -o out.mp4 --size 1920x1080 --crossfade 1 --music music.wav --fade-out 1"],
    "two_spans_out": ["edit interview.mp4 -o out.mp4 --cut 0:05-0:08,0:15-0:19 --captions interview.srt --captions-to out.srt"],
    "branded_clip": ["edit plain.mp4 -o out.mp4 --logo logo.png --text ANNA@1-4 --lufs -14 --max-mb 3"],
    "two_cameras": ["multicam cam_a.mp4 cam_b.mp4 -o out.mp4 --switch 4"],
}

_V, _A = ["-f", "lavfi", "-i"], ["-f", "lavfi", "-i"]
_X = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]


def _src(size="640x360", rate="25", d=3, tone="sine=f=440:d={d}:sample_rate=48000"):
    return _V + [f"testsrc2=s={size}:r={rate}:d={d}"] + _A + [tone.format(d=d)]


# name -> ffmpeg's arguments; "@x" is a clip made before
AWKWARD = {
    "plain": _src() + _X,
    "late_picture": ["-i", "@plain", "-itsoffset", "0.7", "-i", "@plain", "-map", "1:v", "-map", "0:a", "-c", "copy"],
    "late_sound": ["-i", "@plain", "-itsoffset", "0.7", "-i", "@plain", "-map", "0:v", "-map", "1:a", "-c", "copy"],
    "short_sound": ["-i", "@plain", "-map", "0:v", "-map", "0:a", "-c:v", "copy", "-c:a", "aac", "-af", "atrim=0:1.5"],
    "no_sound": ["-i", "@plain", "-an", "-c:v", "copy"],
    "silent": _src(tone="anullsrc=r=48000:cl=stereo:d={d}") + _X,
    "surround": _src(tone="sine=f=300:d={d}:sample_rate=48000,pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0") + _X,
    "two_tracks": ["-i", "@plain", "-map", "0:v", "-map", "0:a", "-map", "0:a", "-c", "copy"],
    "odd_size": _src("321x241") + ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv444p", "-c:a", "aac"],
    "tall": _src("360x640") + _X,
    "wide_pixels": _src("360x288") + ["-vf", "setsar=16/11"] + _X,
    "turned": ["-display_rotation", "90", "-i", "@plain", "-c", "copy"],
    "sixty": _src(rate="60") + _X,
    "ntsc": _src(rate="30000/1001") + _X,
    "varying_rate": _src(rate="50") + ["-vf", "select='lt(t,1)+not(mod(n,3))'", "-fps_mode", "vfr"] + _X,
    "hdr": _src() + ["-vf", "format=yuv420p10le,setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc",
                     "-c:v", "libx265", "-preset", "ultrafast", "-x265-params",
                     "log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc", "-tag:v", "hvc1", "-c:a", "aac"],
    "far_clock": ["-i", "@plain", "-c", "copy", "-output_ts_offset", "90", "-f", "mpegts"],
    "uhd": _src("3840x2160", d=1.6) + _X,
}
_EXT = {"far_clock": "ts"}

WISHES = {
    "part": ("mp4", "--from 0.5 --to 1.4"), "tall": ("mp4", "--frame 9:16"), "size": ("mp4", "--size 320x180"),
    "fast": ("mp4", "--speed 1.5 --fade 0.3"), "words": ("mp4", "--captions s.srt --title Hello --logo logo.png"),
    "turn": ("mp4", "--rotate 90 --grayscale"), "webm": ("webm", "--first 1"), "gif": ("gif", "--first 1 --width 200"),
    "jpg": ("jpg", "--at 1"), "mute": ("mp4", "--mute"), "loud": ("mp4", "--lufs -14"), "small": ("mp4", "--max-mb 0.3"),
    "mp3": ("mp3", ""), "fps": ("mp4", "--fps 30"), "join": ("mp4", "@plain"),
    "melt": ("mp4", "@plain --crossfade 0.5 --text HI@0.2-1 --clean"), "seen": ("mp4", "--frame 1:1 --focus right --brightness +10% --saturation -20% --sound-delay 0.1"),
    "track": ("mkv", "--captions s.srt --captions-to track --tag artist=A --chapters 0:00=One,0:01=Two"),
}
# what cannot be done, and the words it is refused or reported with
HONEST = {
    ("no_sound", "mp3"): "no sound", ("silent", "loud"): "silent|not measured",
}

# a guessed call -> its exit code, and what the answer has to say
GUESSED = [
    ("edit plain.mp4 --foo 3 -o g1.mp4", 2, "--foo"),
    ("edit plain.mp4 --grayscal -o g2.mp4", 0, "g2.mp4"),
    ("trim plain.mp4 --start 1 --end 2 -o g3.mp4", 0, "g3.mp4"),
    ("thumbnail plain.mp4 --at 1", 0, r"\.jpg"),
    ("gif plain.mp4 --first 1", 0, r"\.gif"),
    ("mute plain.mp4 -o g4.mp4", 0, "g4.mp4"),
    ("compress plain.mp4 -o g5.mp4", 0, "g5.mp4"),
    ("vertical plain.mp4 -o g6.mp4", 0, "202x360"),
    ("frobnicate plain.mp4", 2, "no tool"),
    ("edit plain.mp4 --mute", 0, "plain_edit"),
    ("edit missing.mp4 -o g7.mp4", 1, "not found"),
    ("edit plain.mp4 -o plain.mp4 --overwrite", 1, "same file"),
    ("edit plain.mp4 -o g3.mp4 --mute", 1, "--overwrite"),
    ("", 2, "ffmpeg-skill edit"),
    ("tools", 0, "audio"),
]


def ff(*args, cwd=None):
    subprocess.run(["ffmpeg", "-v", "error", "-y", *args], cwd=cwd, check=True)


def make(folder: Path):
    """The awkward clips, and what is laid on them."""
    at = {}
    for name, args in AWKWARD.items():
        at[name] = folder / f"{name}.{_EXT.get(name, 'mp4')}"
        ff(*[str(at[a[1:]]) if a.startswith("@") else a for a in args], str(at[name]))
    (folder / "s.srt").write_text("1\n00:00:00,200 --> 00:00:01,200\nHELLO WORLD\n", encoding="utf-8")
    ff("-f", "lavfi", "-i", "color=red:s=60x40", "-frames:v", "1", str(folder / "logo.png"))
    return at


class Run:
    def __init__(self, args, work: Path):
        self.program, self.work, self.only, self.jobs = str(Path(args.program).resolve()), work, args.only, args.jobs
        self.env = dict(os.environ, FFMPEG_SKILL_CACHE=str(work / "cache"))

    def call(self, words, cwd, env=None):
        try:
            r = subprocess.run([self.program, *words], cwd=cwd, capture_output=True, text=True, encoding="utf-8",
                               env=env or self.env, timeout=20 if words[:1] == ["review"] else 300)
        except subprocess.TimeoutExpired:
            return -1, "still running"
        return r.returncode, (r.stdout + r.stderr).strip()

    def wanted(self, *names):
        return not self.only or any(o in names for o in self.only)

    def ordinary(self):
        def one(t):
            d = self.work / "ordinary" / t["id"]
            d.mkdir(parents=True)
            tasks.make_fixtures(t["inputs"], d)
            code, said = self.call(["edit", *shlex.split(ORDINARY[t["id"]])], d)
            ok, why = tasks.grade(t, d) if code == 0 else (False, f"exit {code}")
            return t["id"], ok, f"{why}\n{said}"
        return self.each(one, [t for t in tasks.TASKS if self.wanted(t["id"])])

    def whole(self):
        def one(t):
            d = self.work / "whole" / t["id"]
            d.mkdir(parents=True)
            jobs.make_fixtures(t["inputs"], d)
            said = [self.call(shlex.split(c), d) for c in JOBS[t["id"]]]
            ok, why = jobs.grade(t, d)
            return t["id"], ok, "\n".join([why, *(f"exit {c}: {s}" for c, s in said)])
        return self.each(one, [t for t in jobs.TASKS if self.wanted(t["id"])])

    def wishes(self):
        d = self.work / "wishes"
        d.mkdir()
        x = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]
        third = "color=red:s=426x360:r=25:d=2[a];color=lime:s=428x360:r=25:d=2[b];color=blue:s=426x360:r=25:d=2[c];[a][b][c]hstack=3,scale=1280:360"
        ff("-filter_complex", third, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", str(d / "rgb.mp4"))
        for name, shape in (("hd", "1280x720"), ("up", "720x1280")):
            ff(*_V, f"testsrc2=s={shape}:r=25:d=1", *_A, "sine=f=440:d=1:sample_rate=48000", *x, str(d / f"{name}.mp4"))
        for name, grey, hz in (("light", "0xb0b0b0", 300), ("dark", "0x707070", 500)):
            ff(*_V, f"color={grey}:s=320x180:r=25:d=3", *_A, f"sine=f={hz}:d=3:sample_rate=48000", *x, str(d / f"{name}.mp4"))
        # the brightness says the time, ten levels a second; a tone from 2 s to 5 s of 7, and a hum
        ff(*_V, "color=gray:s=320x180:r=25:d=7,format=yuv420p,geq=lum='40+10*T':cb=128:cr=128", *_A,
           "aevalsrc='0.2*sin(2*PI*440*t)*between(t,2,5)':d=7:s=48000", *x, str(d / "ramp.mp4"))
        ff(*_A, "aevalsrc='0.1*sin(2*PI*440*t)*lt(mod(t,2),1.4)+0.1*sin(2*PI*60*t)+0.05*sin(2*PI*180*t)+0.004*(random(0)-0.5)':d=8:s=48000", str(d / "hum.wav"))
        (d / "in.srt").write_text("1\n00:00:01,000 --> 00:00:02,000\n<i>ONE</i>\n\n2\n00:00:05,500 --> 00:00:06,500\nTWO\nLINES\n", encoding="utf-8")
        (d / "about.txt").write_text(";FFMETADATA1\ntitle=The Title\nartist=Anna\n[CHAPTER]\nTIMEBASE=1/1\nSTART=0\nEND=3\ntitle=A\n"
                                     "[CHAPTER]\nTIMEBASE=1/1\nSTART=3\nEND=5\ntitle=B\n[CHAPTER]\nTIMEBASE=1/1\nSTART=5\nEND=7\ntitle=C\n", encoding="utf-8")
        ff("-i", str(d / "ramp.mp4"), "-i", str(d / "about.txt"), "-map_metadata", "1", "-map_chapters", "1", "-c", "copy", str(d / "told.mp4"))
        ff(*_V, "color=black:s=256x64:r=25:d=1,format=yuv420p,geq=lum='16+219*X/255':cb=128:cr=128", "-c:v", "libx264", "-crf", "4", str(d / "steps.mp4"))
        ff("-i", str(d / "told.mp4"), "-vn", "-c:a", "libmp3lame", str(d / "told.mp3"))

        def planes(name, t):
            return jobs.picture(d / name, t)

        def colour(name, t=0.5):
            y, cb, cr = (p[160 * 80 + 80] for p in planes(name, t))
            return "red" if cr > 180 else "blue" if cb > 180 else "green" if y > 100 else "none"

        def grey(name, t):
            return jobs.mean(planes(name, t)[0], (0.4, 0.6), (0.4, 0.6))

        def tone(name, hz, a, b):
            return jobs.level_at(jobs.sound(d / name), hz, a, b)

        def near(a, b, by):
            return abs(a - b) <= by

        def long(name):
            return tasks.duration(tasks.probe(d / name))

        def raw(name):
            r = subprocess.run(["ffprobe", "-v", "error", "-show_format", "-show_streams", "-show_chapters", "-of", "json", str(d / name)], capture_output=True, text=True)
            return json.loads(r.stdout)

        def tags(name):
            return {k.lower(): v for k, v in raw(name)["format"].get("tags", {}).items()}

        def chapters(name):
            return [(round(float(c["start_time"]), 1), round(float(c["end_time"]), 1), c.get("tags", {}).get("title")) for c in raw(name)["chapters"]]

        def lit(name, t, rows, cols):
            """White letters in this part of the picture."""
            y = planes(name, t)[0]
            return max(y[r * 160 + c] for r in range(int(rows[0] * 160), int(rows[1] * 160)) for c in range(int(cols[0] * 160), int(cols[1] * 160))) > 215
        def size(name):
            v = next(s for s in raw(name)["streams"] if s["codec_type"] == "video")
            return v["width"], v["height"]
        whole = (0.0, 1.0)
        # what to call, and what the file then has to show
        all_ = [
            ("rgb.mp4 -o focus1.mp4 --frame 9:16 --focus left", lambda f: colour(f) == "red"),
            ("rgb.mp4 -o focus2.mp4 --frame 9:16 --focus right", lambda f: colour(f) == "blue"),
            ("rgb.mp4 -o focus3.mp4 --frame 9:16 --focus 1100,50", lambda f: colour(f) == "blue"),
            ("rgb.mp4 -o focus4.mp4 --frame 9:16 --focus 15%", lambda f: colour(f) == "red"),
            ("rgb.mp4 -o focus5.mp4 --frame 9:16", lambda f: colour(f) == "green"),
            # what is seen changes on the way, on its very frame, and the sound goes on
            ("rgb.mp4 -o view1.mp4 --frame 9:16 --focus left --focus right@1", lambda f: colour(f, 0.96) == "red" and colour(f, 1.0) == "blue" and near(long(f), long("rgb.mp4"), 0.05)),
            ("rgb.mp4 -o view2.mp4 --frame 9:16 --focus left@0.4-0.8 --focus 1100,50@0.8-1.2", lambda f:
             [colour(f, t) for t in (0.36, 0.4, 0.76, 0.8, 1.16, 1.2)] == ["green", "red", "red", "blue", "blue", "green"]),
            ("rgb.mp4 -o view3.mp4 --frame 9:16 --focus left --focus all@0.5-1", lambda f: [colour(f, t) for t in (0.4, 0.6, 1.1)] == ["red", "green", "red"]
             and grey(f, 0.4) == grey(f, 1.1) and planes(f, 0.6)[0][160 * 5 + 80] < 20 < planes(f, 0.4)[0][160 * 5 + 80]),
            ("rgb.mp4 -o view4.mp4 --frame 9:16 --bars --speed 2 --focus right@0.5", lambda f: (colour(f, 0.4), colour(f, 0.6)) == ("green", "blue")),
            ("rgb.mp4 rgb.mp4 -o view5.mp4 --frame 9:16 --focus left --focus right@1.5-2.5 --crossfade 0.2", lambda f:
             [colour(f, t) for t in (1.4, 1.6, 2.4, 2.6)] == ["red", "blue", "blue", "red"]),
            # 720p is big enough for the size every place wants, and an upright video stays one wherever it goes
            ("hd.mp4 -o size1.mp4 --frame 9:16", lambda f: size(f) == (1080, 1920)),
            ("rgb.mp4 -o size7.mp4 --frame 1:1", lambda f: size(f) == (360, 360)),
            ("up.mp4 -o size2.mp4 --for x", lambda f: size(f) == (720, 1280)),
            ("up.mp4 -o size3.mp4 --for youtube", lambda f: size(f) == (720, 1280)),
            ("up.mp4 -o size4.mp4 --for reels", lambda f: size(f) == (1080, 1920)),
            ("up.mp4 -o size5.mp4 --for x --frame 1:1", lambda f: size(f) == (1080, 1080)),
            ("hd.mp4 -o size6.mp4 --for x", lambda f: size(f) == (1080, 1080)),
            ("light.mp4 dark.mp4 -o melt1.mp4 --crossfade 1", lambda f: near(long(f), 5, 0.08) and near(grey(f, 1.8), 167, 3) and near(grey(f, 2.5), 139, 4)
             and near(grey(f, 3.2), 112, 3) and near(tone(f, 300, 2.4, 2.6), tone(f, 300, 1, 2) - 3, 1.2) and tone(f, 500, 1, 1.9) < -60),
            ("ramp.mp4@0-2,4-6 -o melt2.mp4 --crossfade 0.5", lambda f: near(long(f), 3.5, 0.08) and near(grey(f, 1.0), 50, 2) and near(grey(f, 2.5), 90, 2)),
            ("ramp.mp4 -o trim.mp4 --trim", lambda f: near(long(f), 3.35, 0.12) and near(grey(f, 0.1), 60, 2) and tone(f, 440, 0.2, 3) > -20),
            ("ramp.mp4 -o words1.mp4 --cut 3-5 --captions in.srt --captions-to words1.srt,words1.vtt", lambda f:
             (d / "words1.srt").read_text() == "1\n00:00:01,000 --> 00:00:02,000\n<i>ONE</i>\n\n2\n00:00:03,500 --> 00:00:04,500\nTWO\nLINES\n\n"
             and "00:00:03.500 --> 00:00:04.500" in (d / "words1.vtt").read_text() and not lit(f, 1.5, whole, whole)),
            ("ramp.mp4 -o words6.mp4 --only 0-3,5-7 --crossfade 0.4 --captions in.srt --captions-to words6.srt", lambda f:
             re.findall(r"[\d:,]+ --> [\d:,]+", (d / "words6.srt").read_text()) == ["00:00:01,000 --> 00:00:02,000", "00:00:03,100 --> 00:00:04,100"]),
            ("ramp.mp4 -o words2.mp4 --captions in.srt --captions-to track", lambda f: [s["codec_name"] for s in raw(f)["streams"]] == ["h264", "aac", "mov_text"]
             and raw(f)["streams"][0]["nb_frames"] == "175" and not lit(f, 1.5, whole, whole)),
            ("ramp.mp4 -o words3.mp4 --captions in.srt", lambda f: lit(f, 1.5, (0.75, 1), whole) and not lit(f, 3, whole, whole)),
            ("ramp.mp4 -o words4.vtt --captions in.srt --speed 2", lambda f: "00:00:02.750 --> 00:00:03.250\nTWO" in (d / f).read_text()),
            ("ramp.mp4 -o words5.txt --captions in.srt", lambda f: (d / f).read_text().split() == ["ONE", "TWO", "LINES"]),
            ("ramp.mp4 -o text1.mp4 --text ANNA@1-2 --text-at top-left", lambda f: lit(f, 1.5, (0, 0.3), (0, 0.4)) and not lit(f, 1.5, whole, (0.6, 1)) and not lit(f, 0.5, whole, whole) and not lit(f, 2.5, whole, whole)),
            ("ramp.mp4 -o text2.mp4 --text ANNA@1-2 --text BELLA@3 --captions in.srt", lambda f: lit(f, 1.5, (0, 0.3), whole) and lit(f, 6.8, whole, whole) and not lit(f, 2.5, whole, whole)),
            ("ramp.mp4 -o text3.jpg --at 1 --text ANNA --text-at center", lambda f: lit(f, 0, (0.4, 0.6), (0.3, 0.7))),
            ("hum.wav -o clean.wav --clean", lambda f: near(tone(f, 440, 2.2, 3.2), tone("hum.wav", 440, 2.2, 3.2), 0.5) and tone(f, 60, 1, 7) < -70 and tone(f, 180, 1, 7) < -65),
            ("hum.wav -o one.wav --from 1 --to 3", lambda f: raw(f)["streams"][0]["channels"] == 1 and near(tone(f, 440, 1.1, 2), tone("hum.wav", 440, 2.1, 3), 0.3)),
            ("ramp.mp4 hum.wav@0-2 -o none.mp3", lambda f: raw(f)["streams"][0]["channels"] == 1 and near(long(f), 9, 0.1)),
            ("ramp.mp4 -o later.mp4 --sound-delay 0.5", lambda f: tone(f, 440, 2.0, 2.45) < -60 and tone(f, 440, 2.55, 5.4) > -20 and raw(f)["streams"][0]["nb_frames"] == "175"),
            ("ramp.mp4 -o earlier.mp4 --sound-delay -500ms", lambda f: tone(f, 440, 1.0, 1.45) < -60 and tone(f, 440, 1.55, 4.4) > -20),
            ("told.mp4 -o kept1.mp4 --cut 2-4", lambda f: chapters(f) == [(0.0, 2.0, "A"), (2.0, 3.0, "B"), (3.0, 5.0, "C")] and tags(f).get("title") == "The Title"),
            ("told.mp4 -o kept2.mp4 --from 5.5", lambda f: chapters(f) == [(0.0, 1.5, "C")]),
            ("told.mp3 -o kept3.mp3 --to 4 --tag album=One", lambda f: (tags(f).get("title"), tags(f).get("artist"), tags(f).get("album")) == ("The Title", "Anna", "One")),
            ("told.mp4 -o bare.mp4 --no-tags", lambda f: chapters(f) == [] and not {"title", "artist", "creation_time"} & set(tags(f))),
            ("told.mp4 -o named.mp4 --chapters 0:00=First,0:04=Second --tag title=New", lambda f: [c[0::2] for c in chapters(f)] == [(0.0, "First"), (4.0, "Second")] and tags(f)["title"] == "New"),
            ("dark.mp4 -o bright.mp4 --brightness +10%", lambda f: near(grey(f, 1), 112 + 22, 6)),
            ("dark.mp4 -o darker.mp4 --brightness -10%", lambda f: near(grey(f, 1), 112 - 22, 6)),
            ("steps.mp4 -o strong.mp4 --contrast +50% --brightness +10%", lambda f: near(planes(f, 0.5)[0][80 * 160 + 1], 16, 4) and near(planes(f, 0.5)[0][80 * 160 + 158], 235, 4)
             and planes(f, 0.5)[0][80 * 160 + 110] > planes("steps.mp4", 0.5)[0][80 * 160 + 110] + 25),
            ("rgb.mp4 -o pale.mp4 --saturation -100%", lambda f: colour(f) in ("none", "green") and near(planes(f, 0.5)[1][80], 128, 3)),
        ]

        def one(job):
            words, shows = job
            name = re.search(r"-o (\S+)", words)[1]
            code, said = self.call(["edit", *shlex.split(words), "--json"], d)
            ok = code == 0 and '"passed":true' in said
            try:
                ok = ok and bool(shows(name))
            except (IndexError, KeyError, TypeError, OSError) as e:
                ok, said = False, f"{type(e).__name__}: {e}\n{said}"
            return words, ok, said
        return self.each(one, [j for j in all_ if self.wanted(re.search(r"-o ([a-z]+)", j[0])[1])])

    def awkward(self):
        d = self.work / "awkward"
        d.mkdir()
        at = make(d)

        def one(job):
            clip, wish = job
            ext, words = WISHES[wish]
            more = [str(at[w[1:]]) if w.startswith("@") else w for w in words.split()]
            code, said = self.call(["edit", str(at[clip]), *more, "-o", f"out_{clip}_{wish}.{ext}", "--json"], d)
            fair = HONEST.get(job)
            if fair:
                return f"{clip} {wish}", bool(re.search(fair, said)), said
            passed = False
            for line in said.splitlines():
                if line.startswith("{") and line.endswith("}"):
                    passed = json.loads(line).get("passed") is True
            return f"{clip} {wish}", code == 0 and passed, said
        return self.each(one, [(c, w) for c in AWKWARD for w in WISHES if self.wanted(c, w, f"{c} {w}")])

    def colour(self):
        d = self.work / "colour"
        d.mkdir()
        want = (200, 60, 40)

        def shown(path, matrix):
            """The colour in the middle of the first picture, as a player shows it."""
            r = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:V:0", "-frames:v", "1", "-vf",
                                f"scale=in_color_matrix={matrix}:flags=accurate_rnd+full_chroma_int+full_chroma_inp,format=rgb24,"
                                "crop=8:8,scale=1:1:flags=area", "-f", "rawvideo", "-"], capture_output=True)
            return tuple(r.stdout[:3])

        def one(job):
            size, tag, wish, ext = job
            name = f"{size}_{tag}"
            matrix, rng, pix = {"none": ("bt709", "tv", "yuv420p"), "bt709": ("bt709", "tv", "yuv420p"),
                                "smpte170m": ("bt601", "tv", "yuv420p"), "full": ("bt709", "pc", "yuvj420p")}[tag]
            out = d / f"{name}_{wish.replace(' ', '').replace(':', '')}.{ext}"
            code, said = self.call(["edit", f"{name}.mp4", "-o", out.name, "--crf", "4", *wish.split()], d)
            space = "bt601" if ext == "jpg" else "bt709"
            got = shown(out, space) if code == 0 else ()
            worst = max([abs(a - b) for a, b in zip(got, want)] or [999])
            return f"{name} {wish} {ext}", worst <= (9 if ext == "gif" else 4), f"{got} for {want}\n{said}"
        for size in ("640x360", "1280x720"):
            for tag, how in (("none", "bt709:out_range=tv,format=yuv420p"), ("bt709", "bt709:out_range=tv,format=yuv420p"),
                             ("smpte170m", "bt601:out_range=tv,format=yuv420p"), ("full", "bt709:out_range=pc,format=yuvj420p")):
                tagged = [] if tag == "none" else ["-colorspace", "smpte170m" if tag == "smpte170m" else "bt709"]
                ff("-f", "lavfi", "-i", f"color=0x{want[0]:02x}{want[1]:02x}{want[2]:02x}:s={size}:r=25:d=1,format=rgb24,scale=out_color_matrix={how}",
                   *tagged, "-c:v", "libx264", "-crf", "4", "-preset", "ultrafast", str(d / f"{size}_{tag}.mp4"))
        kinds = [("--frame 1:1", "mp4"), ("--frame 9:16 --fit blur", "mp4"), ("--grayscale --size 320x180", "mp4"), ("", "webm"), ("--at 0.4", "jpg"), ("--at 0.4", "png"), ("", "gif")]
        jobs = [(s, t, w, e) for s in ("640x360", "1280x720") for t in ("none", "bt709", "smpte170m", "full") for w, e in kinds if "gray" not in w]
        return self.each(one, [j for j in jobs if self.wanted(*j)])

    def moment(self):
        d = self.work / "moment"
        d.mkdir()
        # the brightness says the time (10 levels a second), and a tone begins at 13.0
        ff("-f", "lavfi", "-i", "color=gray:s=320x180:r=25:d=20,format=yuv420p,geq=lum='16+10*T':cb=128:cr=128", "-f", "lavfi", "-i",
           "aevalsrc='0.5*sin(2*PI*440*t)*gte(t,13)':d=20:s=48000", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "6", "-g", "500",
           "-colorspace", "bt709", "-c:a", "aac", str(d / "m.mp4"))
        ff("-i", str(d / "m.mp4"), "-c", "copy", str(d / "m.mkv"))
        ff("-i", str(d / "m.mp4"), "-c", "copy", "-output_ts_offset", "90", str(d / "m.ts"))
        ff("-i", str(d / "m.mp4"), "-c:v", "mpeg2video", "-q:v", "2", "-c:a", "mp2", str(d / "m.mpg"))

        def levels(file):
            r = subprocess.run(["ffmpeg", "-v", "error", "-i", str(file), "-map", "0:v", "-vf", "signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-",
                                "-f", "null", "-"], capture_output=True, text=True).stdout
            return [float(x) for x in re.findall(r"YAVG=([\d.]+)", r)]
        # as each clip holds it: x264 releases differ by a level or two on so slow a change
        made = {k: levels(d / f"m.{k}") for k in ("mp4", "mkv", "ts", "mpg")}

        def one(job):
            name, words, starts = job
            out = d / f"{name}_{abs(hash(words))}.mp4"
            code, said = self.call(["edit", *words.replace("IN", f"m.{name}").split(), "-o", out.name, "--crf", "6"], d)
            if code:
                return f"{name} {words}", False, said
            got = levels(out)
            want = [made[name][round(a * 25) + i] for a, b in starts for i in range(round((b - a) * 25))]
            # where the sound begins a little before the picture, the whole file is that much longer: its first picture
            # stands, or its last where FFmpeg (9.1) counts from the picture
            late = len(got) - len(want) == 1 and starts == [(0, 20)]
            # one picture early or late is 0.4 of a level in every picture of a stretch; what an encoder makes of a
            # slow change goes up in one and down in the next
            def shift(at):
                far, n = 0, at
                for a, b in starts:
                    long = round((b - a) * 25)
                    apart = [x - y for x, y in zip(got[n:n + long], want[n - at:n - at + long])]
                    far = max(far, abs(sum(apart) / len(apart)) if apart else 999, 0 if max(map(abs, apart or [999])) < 4 else 999)
                    n += long
                return round(far, 2)
            off = min(shift(at) for at in {0, int(late)})
            # a copy into Matroska or MPEG-TS begins its picture 21 ms after its sound, half a picture that has to go to
            # one side; everywhere else it is to the picture
            far = 0.5 if name in ("mkv", "ts") or "m.ts" in words else 0.3
            tone = subprocess.run(["ffmpeg", "-v", "info", "-i", str(out), "-af", "silencedetect=n=-40dB:d=0.2", "-f", "null", "-"],
                                  capture_output=True, text=True).stderr
            first = re.search(r"silence_end: ([\d.]+)", tone)
            at = 13 - starts[0][0]  # where the tone has to begin in what was made
            heard = first is not None and abs(float(first[1]) - at) < 0.05
            return f"{name} {words}", len(got) - late == len(want) and off < far and heard, f"{len(got)} frames for {len(want)}, off by {off:.2f}, tone at {first and first[1]} for {at}"
        jobs = [(n, w, s) for n in ("mp4", "mkv", "ts", "mpg") for w, s in (
            ("IN --from 12 --to 14", [(12, 14)]), ("IN --only 12-14,16-17", [(12, 14), (16, 17)]), ("IN@12-14 m.ts@16-17", [(12, 14), (16, 17)]),
            ("IN --size 160x90", [(0, 20)]))]
        return self.each(one, [j for j in jobs if self.wanted(j[0])])

    def old(self):
        """Subtitles that are in the picture already. The old ones are magenta, the new ones are not."""
        d = self.work / "old"
        d.mkdir()
        ff("-f", "lavfi", "-i", "gradients=s=640x360:r=25:d=13:n=4:speed=0.05:seed=7:c0=0x305060:c1=0x506030:c2=0x604030:c3=0x203040,format=yuv420p",
           "-f", "lavfi", "-i", "sine=f=440:d=13:sample_rate=48000", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-c:a", "aac", str(d / "scene.mp4"))
        ff("-i", str(d / "scene.mp4"), "-vf", "crop=202:360,scale=360:640", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-c:a", "copy", str(d / "upright.mp4"))
        lines = ["We walked down to the sea", "before the sun came up", "Nobody else was there", "It took us an hour", "Then the light changed", "and everything was gold"]
        said = [f"{t}@{0.3 + 2 * i:.1f}-{2.1 + 2 * i:.1f}" for i, t in enumerate(lines)]
        (d / "new.srt").write_text("".join(f"{i + 1}\n00:00:{2 * i:02d},300 --> 00:00:{2 * i + 1:02d},900\nnew {i}\n\n" for i in range(6)))
        for name, clip, texts, at in (("low", "scene", said, "bottom"), ("high", "scene", said, "top"), ("tall", "upright", said, "50%,68%"),
                                      ("once", "scene", ["Anna Martin, designer@2-6"], "bottom"), ("always", "scene", ["The Morning Show"], "bottom")):
            code, out = self.call(["edit", f"{clip}.mp4", "-o", f"{name}.mp4", *(x for t in texts for x in ("--text", t)), "--text-color", "#FF00FF",
                                   "--text-at", at, *(("--text-size", "20") if name == "tall" else ()), "--crf", "12", "--overwrite"], d)
            if code:
                return [(name, False, out)]

        def magenta(f):
            """How many of six moments show any of it."""
            seen = 0
            for i in range(6):
                _, cb, cr = jobs.picture(d / f, 1.2 + 2 * i, 320, 320)
                seen += sum(b > 165 and r > 165 for b, r in zip(cb, cr)) > 25
            return seen

        # the call, what is said (or not, with "-"), and how many of the six old lines are still there
        rows = [("low.mp4 -o a.mp4 --frame 9:16 --captions new.srt", r"left the old subtitles out \(the lowest \d+%\)", 0),
                ("high.mp4 -o b.mp4 --frame 9:16 --captions new.srt", r"left the old subtitles out \(the upper \d+%\)", 0),
                ("low.mp4 -o c.mp4 --frame 9:16 --captions new.srt --old-captions keep", "-old subtitles", 6),
                ("low.mp4 -o d.mp4 --captions new.srt", r"now it has both: --old-captions cut", 6),
                ("low.mp4 -o e.mp4 --captions new.srt --old-captions cut", r"left the old subtitles out", 0),
                ("low.mp4 -o f.mp4 --frame 1:1", r"may cut them off at its sides: --bars", 6),
                ("low.mp4 -o g.mp4 --frame 9:16 --center --captions new.srt", r"left the old subtitles out", 0),
                ("low.mp4 -o h.mp4 --frame 9:16 --bars --captions new.srt", r"now it has both", 6),
                ("tall.mp4 -o i.mp4 --captions new.srt", r"now it has both", 6),
                ("tall.mp4 -o j.mp4 --captions new.srt --old-captions cut", r"would lose too much of the picture", 6),
                ("once.mp4 -o k.mp4 --frame 1:1 --captions new.srt", "-subtitles", None),
                ("always.mp4 -o l.mp4 --frame 1:1 --captions new.srt", "-subtitles", None),
                ("scene.mp4 -o m.mp4 --frame 9:16 --captions new.srt", "-subtitles", 0),
                ("scene.mp4 -o n.mp4 --captions new.srt --old-captions cut", r"no subtitles were found in the picture", 0)]

        def one(row):
            words, says, left = row
            code, out = self.call(["edit", *words.split(), "--overwrite"], d)
            name = re.search(r"-o (\S+)", words)[1]
            heard = says[1:] not in out if says[0] == "-" else re.search(says, out) is not None
            got = magenta(name) if code == 0 else None
            return words, code == 0 and heard and left in (None, got), f"exit {code}, {got} old lines are there\n{out}"

        return self.each(one, [r for r in rows if self.wanted(r[0], re.search(r"-o (\w+)", r[0])[1])])

    def guessed(self):
        d = self.work / "guessed"
        d.mkdir()
        ff(*AWKWARD["plain"], str(d / "plain.mp4"))
        out = []
        for call, code, says in GUESSED:  # in order: one reads what another wrote
            got, said = self.call(call.split(), d)
            out.append((call or "(nothing)", got == code and re.search(says, said) is not None, f"exit {got}\n{said}"))
        # what is missing is said before anything is made, and in a dry run too
        bare = dict(self.env, FFMPEG_SKILL_MODELS=str(d / "bare"), XDG_DATA_HOME=str(d / "bare"), HOME=str(d / "bare"), APPDATA=str(d / "bare"), LOCALAPPDATA=str(d / "bare"))
        ff("-i", str(d / "plain.mp4"), "-an", "-c", "copy", str(d / "mute.mp4"))
        for call, says in (("edit plain.mp4 -o g8.mp4 --captions auto --dry-run", "speech model"), ("edit plain.mp4 plain.mp4 -o g8.mp4 --captions auto", "speech model"),
                           ("edit mute.mp4 -o g8.mp4 --captions auto --dry-run", "no sound")):
            got, said = self.call(call.split(), d, bare)
            out.append((call, got == 1 and says in said and not (d / "g8.mp4").exists(), f"exit {got}\n{said}"))
        return out

    def twice(self):
        """A wish said twice: it adds up, or somebody is asked. The first one is never gone without a word."""
        d = self.work / "twice"
        d.mkdir()
        ff(*AWKWARD["plain"], str(d / "a.mp4"))
        for name, line in (("en", "Hello"), ("ja", "こんにちは"), ("talk.fr", "Bonjour")):
            (d / f"{name}.srt").write_text(f"1\n00:00:00,500 --> 00:00:02,000\n{line}\n", encoding="utf-8")

        def level(name, a, b):
            return jobs.level_at(jobs.sound(d / name), 440, a, b)

        def tracks(name):
            r = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "s", "-show_entries", "stream_tags=language", "-of", "csv=p=0", str(d / name)], capture_output=True, text=True)
            return r.stdout.split()

        def long(name):
            return tasks.duration(tasks.probe(d / name))
        whole = "a.mp4 -o {} --gain -12@1-2 --gain 0@0-0.5 --volume 0@2.5-9"
        rows = [("a.mp4 -o {} --cut 0-0.5 --cut 2-2.5", "took out 1.0 s", lambda f: abs(long(f) - 2.0) < 0.1),
                ("a.mp4 -o {} --only 0-0.5 --only 2-2.5", "", lambda f: abs(long(f) - 1.0) < 0.1),
                ("a.mp4 -o {} --captions en.srt --captions ja.srt --captions talk.fr.srt --captions-to track", r"as a track \(ja\)", lambda f: tracks(f) == ["eng", "jpn", "fra"] or tracks(f) == ["eng", "jpn", "fre"]),
                (whole, "-12 dB from 1 to 2 s", lambda f: abs(level(f, 1.1, 1.9) - level(f, 0.5, 0.9) + 12) < 0.5 and abs(level(f, 2.1, 2.4) - level(f, 0.5, 0.9)) < 0.5 and level(f, 2.6, 2.95) < -80),
                ("a.mp4 -o {} --title A --title A", "", lambda f: True)]
        out = []
        for i, (words, says, holds) in enumerate(rows):
            f = f"t{i}.mp4"
            code, said = self.call(["edit", *words.format(f).split()], d)
            out.append((words, code == 0 and re.search(says, said) is not None and holds(f), f"exit {code}\n{said}"))
        for words, says in (("edit a.mp4 -o no.mp4 --title A --title B", r"--title is said 2 times: A \| B"), ("edit a.mp4 -o no.mp4 --from 1 --start 2", "--from is said 2 times"),
                            ("edit a.mp4 -o no.mp4 --captions en.srt --captions ja.srt", "--captions-to track"), ("edit a.mp4 -o no.mp4 --gain 3 --volume 2", "how loud is said twice"),
                            ("edit a.mp4 -o no.mp4 --size 720p --width 100", "both say the same"), ("edit a.mp4 -o no.mp4 --gain 3@7-9", "over at 3"),
                            ("make short a.mp4 -o no.mp4 --title A --title B", "--title is said 2 times"),
                            ("edit a.mp4 -o no.mp4 --split-screen", "ffmpeg-skill grid"), ("edit a.mp4 -o no.mp4 --audio-track 2", "audio IN -o OUT --audio-stream 1"),
                            ("slideshow a.mp4", "edit a.jpg@0-3")):
            code, said = self.call(words.split(), d)
            out.append((words, code not in (0, -1) and re.search(says, said) is not None and not (d / "no.mp4").exists(), f"exit {code}\n{said}"))
        code, said = self.call("cut a.mp4 -o last.mp4 --segments 0-1 --segments 1-1.5".split(), d)
        out.append(("a tool says that only the last counts", code == 0 and "--segments was given 2 times: only the last counts, 1-1.5" in said, said))
        return out

    def chained(self):
        """An edit of what an edit made: the one call that does it all is said, and it makes the same."""
        d = self.work / "chained"
        d.mkdir()
        # a picture whose sides differ, with a tone that is not the same all along
        ff(*_src(d=4, tone="aevalsrc=0.3*sin(2*PI*440*t)*(0.4+0.2*t):s=48000:d={d}"), *_X, str(d / "a.mp4"))
        (d / "s.srt").write_text("1\n00:00:00,200 --> 00:00:01,200\nHELLO\n", encoding="utf-8")

        def alike(one, other):
            a, b = tasks.probe(d / one), tasks.probe(d / other)
            sides = [[(s.get("width"), s.get("height")) for s in p["streams"] if s["codec_type"] == "video"] for p in (a, b)]
            r = subprocess.run(["ffmpeg", "-v", "info", "-i", one, "-i", other, "-lavfi", "psnr", "-f", "null", "-"], cwd=d, capture_output=True, text=True)
            near = re.search(r"min:(\S+)", r.stderr)
            return sides[0] == sides[1] and abs(tasks.duration(a) - tasks.duration(b)) < 0.06 and near is not None and float(near[1]) > 25

        out = []
        for i, steps in enumerate((["--cut 1-2", "--frame 9:16 --bars", "--title Hi --fade 0.5"], ["--frame 1:1", "--from 1 --to 3"],
                                   ["--size 320x180", "--captions s.srt --lufs=-16"], ["--grayscale", "--speed 2"], ["--text 'IT IS'", "--mute --crf 20"])):
            before, said = "a.mp4", ""
            for n, step in enumerate(steps):
                now = f"c{i}_{n}.mp4"
                code, said = self.call(["edit", before, "-o", now, *shlex.split(step)], d)
                before = now
            told = re.search(rf"once instead of {len(steps)} times: ffmpeg-skill (edit a\.mp4 .*)", said)
            ok = False
            if code == 0 and told:
                words = shlex.split(told[1])
                words[words.index("-o") + 1] = "one.mp4"
                code, more = self.call([*words, "--overwrite"], d)
                ok, said = code == 0 and "instead of" not in more and alike(before, "one.mp4"), said + "\n" + more
            out.append((" | ".join(steps), ok, said))
        # where the order counts, and where the first file is another one by now
        for name, first, then in (("a title and then a crop", "--title Hi", "--frame 9:16"), ("a cut and then captions", "--cut 1-2", "--captions s.srt"), ("two cuts", "--cut 1-2", "--cut 0-1"), ("another strength", "--crf 30", "--title Hi")):
            self.call(["edit", "a.mp4", "-o", "n1.mp4", "--overwrite", *first.split()], d)
            code, said = self.call(["edit", "n1.mp4", "-o", "n2.mp4", "--overwrite", *then.split()], d)
            out.append((name, code == 0 and "instead of" not in said, said))
        self.call(["edit", "a.mp4", "-o", "n3.mp4", "--grayscale"], d)
        ff("-f", "lavfi", "-i", "testsrc=s=320x240:r=25:d=2", "-pix_fmt", "yuv420p", str(d / "a.mp4"))
        code, said = self.call(["edit", "n3.mp4", "-o", "n4.mp4", "--title", "Hi"], d)
        out.append(("the first file has changed", code == 0 and "instead of" not in said, said))
        return out

    def kept(self):
        """What was there stays: the files a call reads, the stretch it names, the subtitles of the input, and no wish is passed over in silence."""
        d = self.work / "kept"
        d.mkdir()
        ff(*_src("160x90", "12", 2), *_X, str(d / "a.mp4"))
        ff(*_V, "color=red:s=160x90:r=12:d=1", *_V, "color=blue:s=160x90:r=12:d=1", "-filter_complex", "concat=n=2", "-c:v", "libx264", str(d / "two.mp4"))
        cues = "1\n00:00:00,100 --> 00:00:00,700\nFIRST\n\n2\n00:00:01,000 --> 00:00:01,800\nSECOND\n"
        (d / "c.srt").write_text(cues, encoding="utf-8")
        ff("-i", "a.mp4", "-i", "c.srt", "-map", "0", "-map", "1", "-map", "1", "-c", "copy", "-c:s", "mov_text", "-metadata:s:s:0", "language=jpn", "-metadata:s:s:1", "language=eng", "subs.mp4", cwd=d)
        out = []

        def run(*words, env=None):
            code, said = self.call(["edit", *words], d, env)
            return code, said

        def seen(f):
            """R or B for each picture."""
            raw = subprocess.run(["ffmpeg", "-v", "error", "-i", f, "-vf", "scale=1:1,format=rgb24", "-f", "rawvideo", "-"], cwd=d, capture_output=True).stdout
            return "".join("R" if raw[i] > raw[i + 2] else "B" for i in range(0, len(raw), 3))

        # a file that is read is never written, whatever may be replaced
        for i, words in enumerate(("--chapters ch.txt --captions c.srt --captions-to ch.txt", "--captions c.srt --captions-to c.srt")):
            (d / "ch.txt").write_text("0:00 Intro\n0:01 Details\n", encoding="utf-8")
            code, said = run("a.mp4", "-o", f"k{i}.mp4", "--overwrite", *words.split())
            same = (d / "ch.txt").read_text(encoding="utf-8") == "0:00 Intro\n0:01 Details\n" and (d / "c.srt").read_text(encoding="utf-8") == cues
            out.append((words, code != 0 and same and "same file" in said and not (d / f"k{i}.mp4").exists(), f"exit {code}, kept: {same}\n{said}"))
        # the red second and the blue one: what is shown lies in what was asked for
        for i, (words, want) in enumerate((("two.mp4 --only 1-2 --first 0.5", "B" * 6), ("two.mp4@1-2 --first 0.5", "B" * 6), ("two.mp4 --only 1-2 --duration 0.5", "B" * 6),
                                           ("two.mp4 --only 0-1 --last 0.5", "R" * 6), ("two.mp4 --only 0.5-1.5 --first 0.75", "R" * 6 + "B" * 3), ("two.mp4 --only 1-1.5,0-0.5 --last 0.75", "B" * 3 + "R" * 6),
                                           ("two.mp4 --only 1-9 --last 0.5", "B" * 6))):
            f = f"s{i}.mp4"
            code, said = run(*words.split(), "-o", f)
            got = seen(f) if code == 0 else ""
            out.append((words, got == want, f"exit {code}: {got}, not {want}\n{said}"))
        for i, (words, want) in enumerate((("two.mp4 --only 0-0.5", "R"), ("two.mp4 --last 0.5", "B"), ("two.mp4 --to 0.9", "R"), ("two.mp4 --first 0.8", "R"), ("two.mp4 --cut 0-1", "B"),
                                           ("two.mp4@0-0.5", "R"), ("two.mp4 --from 1.5", "B"), ("two.mp4 --from 0.2 --cut 0-1", "B"), ("two.mp4 --at 0.25", "R"), ("two.mp4", "B"))):
            f = f"p{i}.png"
            code, said = run(*words.split(), "-o", f)
            got = seen(f) if code == 0 else ""
            out.append((words + " -> png", got == want, f"exit {code}: {got}, not {want}\n{said}"))
        for words, says in (("two.mp4 --only 1-2 --from 0.25 -o n.mp4", "stretches"), ("two.mp4@1-2 --to 0.5 -o n.mp4", "stretches"), ("two.mp4 --from 1 --at 0.25 -o n.png", "--at .*--from"),
                            ("two.mp4 --only 0-1 --at 0.25 -o n.png", "--at .*stretch"), ("two.mp4 --cut 0-1 --at 0.25 -o n.png", "--at .*--cut"),
                            ("a.mp4 --mute -o n.mp3", "--mute"), ("a.mp4 --captions c.srt --captions-to track -o n.gif", "no tracks"), ("a.mp4 --captions c.srt --captions-to track -o n.wav", "no tracks"),
                            ("a.mp4 --captions c.srt --captions-to track -o n.png", "no tracks"), ("a.mp4 --tag artist=A -o n.png", "keeps no tags"), ("a.mp4 --chapters 0:00=A,0:01=B -o n.wav", "keeps no chapters")):
            code, said = run(*words.split())
            out.append((words, code not in (0, -1) and re.search(says, said) is not None and not list(d.glob("n.*")), f"exit {code}\n{said}"))
        # what has nothing to change is said, and a title on a sound is its tag
        for words, says in (("a.mp4 --gain -6 -o w0.png", "--gain"), ("a.mp4 --fade 1 --speed 2 -o w1.jpg", "--speed, --fade"), ("a.mp4 --lufs -14 -o w2.gif", "--lufs"), ("a.mp4 --frame 9:16 --grayscale -o w3.wav", "--frame, --grayscale"),
                            ("a.mp4 --at 1 -o w4.mp4", "--at")):
            code, said = run(*words.split(), "--json")
            notes = " ".join(json.loads(said.splitlines()[0] if said.startswith("{") else next(x for x in said.splitlines() if x.startswith("{"))).get("notes", [])) if code == 0 else ""
            out.append((words, says in notes and "nothing in a" in notes, f"exit {code}\n{said}"))
        code, said = run("a.mp4", "-o", "w5.wav", "--title", "Hi")
        title = tasks.probe(d / "w5.wav")["format"].get("tags", {}).get("title") if code == 0 else None
        out.append(("--title on a sound", title == "Hi" and "its title" in said, f"exit {code}, {title}\n{said}"))

        def subtitles(f):
            p = json.loads(subprocess.run(["ffprobe", "-v", "error", "-select_streams", "s", "-show_streams", "-of", "json", f], cwd=d, capture_output=True).stdout or "{}")
            text = subprocess.run(["ffmpeg", "-v", "error", "-i", f, "-map", "0:s:0?", "-f", "srt", "-"], cwd=d, capture_output=True, text=True, encoding="utf-8").stdout
            return [(s.get("tags", {}).get("language"), s["disposition"]["default"]) for s in p.get("streams", [])], text.count("-->"), "FIRST" in text
        want = subtitles("subs.mp4")
        for i, words in enumerate(("--tag artist=A", "--frame 9:16", "--mute", "--gain 3", "--no-tags --grayscale", "--title Hi", "--max-mb 1")):
            code, said = run("subs.mp4", "-o", f"t{i}.mp4", *words.split())
            got = subtitles(f"t{i}.mp4") if code == 0 else None
            out.append((f"subtitles, {words}", got == want and "subtitle" not in said, f"exit {code}: {got}, not {want}\n{said}"))
        for i, ext in enumerate(("mkv", "webm", "mov")):
            code, said = run("subs.mp4", "-o", f"u{i}.{ext}", "--grayscale")
            got = subtitles(f"u{i}.{ext}") if code == 0 else None
            out.append((f"subtitles in a .{ext}", got is not None and [x[0] for x in got[0]] == ["jpn", "eng"] and got[1:] == want[1:], f"exit {code}: {got}\n{said}"))
        for i, words in enumerate(("--cut 0-0.5", "--speed 2", "--captions c.srt --captions-to track")):
            code, said = run("subs.mp4", "-o", f"v{i}.mp4", *words.split())
            n = len(subtitles(f"v{i}.mp4")[0]) if code == 0 else -1
            out.append((f"subtitles that go, {words}", n == (1 if "track" in words else 0) and "2 subtitle tracks" in said, f"exit {code}, {n}\n{said}"))
        # another program that listens, changed where it lies: what it said before is not what it says now
        script = 'import json\nprint(json.dumps({"language": "en", "words": [{"word": w, "start": a, "end": b} for w, a, b in [("Hello", 0.2, 0.6), ("there.", 0.7, 1.1)]]}))\n'
        env = dict(self.env, FFMPEG_SKILL_LISTENER=f"{Path(sys.executable).as_posix()} ear.py {{wav}}")
        for words, name in ((["edit", "a.mp4", "-o"], "e"), (["caption", "a.mp4", "--transcribe", "--write-srt"], "f")):
            heard = []
            for said_word in ("Hello", "World", "World"):
                (d / "ear.py").write_text(script.replace("Hello", said_word), encoding="utf-8")
                self.call([*words, f"{name}.srt", "--overwrite", *(["-o", "f.mp4"] if name == "f" else [])], d, env)
                heard.append((d / f"{name}.srt").read_text(encoding="utf-8").split()[-2:] if (d / f"{name}.srt").exists() else [])
            out.append((f"a listener that was changed, {words[0]}", [h[:1] for h in heard] == [["Hello"], ["World"], ["World"]], str(heard)))
        return out

    def clock(self):
        """Every picture carries its number in twelve dark or bright fields: which come out, and when?"""
        d = self.work / "clock"
        d.mkdir()
        w, h = 192, 108
        out = []

        def numbers(name):
            raw = subprocess.run(["ffmpeg", "-v", "error", "-i", str(d / name), "-map", "0:v:0", "-vf", f"scale={w}:{h}", "-fps_mode", "passthrough",
                                  "-pix_fmt", "gray", "-f", "rawvideo", "-"], capture_output=True).stdout
            at = [int((b // 6 + 0.5) * h / 2) * w + int((b % 6 + 0.5) * w / 6) for b in range(12)]
            return [sum((raw[i + a] > 128) << b for b, a in enumerate(at)) for i in range(0, len(raw) - w * h + 1, w * h)]

        def times(name):
            r = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0", str(d / name)],
                               capture_output=True, text=True).stdout
            return sorted(float(x.strip(",")) for x in r.split())
        for rate in ("30000/1001", "60000/1001", "24/1"):
            a, b = map(int, rate.split("/"))
            f = f"n{a}.mp4"
            ff("-f", "lavfi", "-i", f"color=black:s=384x216:r={rate}:d=3,format=yuv420p,geq=lum='if(mod(floor(N/pow(2,floor(X/64)+6*floor(Y/108))),2),235,16)':cb=128:cr=128",
               "-f", "lavfi", "-i", "sine=d=3:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "8", "-g", "30", "-colorspace", "bt709", "-c:a", "aac", str(d / f))
            every = list(range(len(times(f))))
            one, two = round(a / b), round(2 * a / b)
            for words, want in ((f"{f} --size 192x108", every), (f"{f} --grayscale --cut 1-2", every[:one] + every[two:]), (f"{f} {f} --grayscale", every * 2),
                                (f"{f} --from 1 --to 2 --grayscale", every[one:two])):
                code, said = self.call(["edit", *words.split(), "-o", "o.mp4", "--overwrite"], d)
                got, when = (numbers("o.mp4"), times("o.mp4")) if code == 0 else ([], [])
                late = [i for i, t in enumerate(when) if abs(t - when[0] - i * b / a) > 0.002]
                out.append((f"{rate} {words}", got == want and not late, f"{len(got)} pictures for {len(want)}, {len(late)} at another time\n{said}"))
            code, said = self.call(["edit", f, "-o", "o.png", "--at", "1", "--overwrite"], d)
            got = numbers("o.png") if code == 0 else []
            out.append((f"{rate} --at 1", got == [one], f"{got} for {one}\n{said}"))
        return out

    def local(self):
        """FFmpeg and ffprobe are stood in for by scripts that write down how they are called."""
        if os.name == "nt":
            return []
        d = self.work / "local"
        (d / "in").mkdir(parents=True)
        (d / "away").mkdir()
        (d / "bin").mkdir()
        ff(*AWKWARD["plain"], str(d / "in" / "a.mp4"))
        shutil.copy(d / "in" / "a.mp4", d / "away" / "b.mp4")
        ff("-f", "lavfi", "-i", "sine=d=2", str(d / "away" / "m.wav"))
        ff("-f", "lavfi", "-i", "color=red:s=60x40", "-frames:v", "1", str(d / "away" / "l.png"))
        (d / "away" / "s.srt").write_text("1\n00:00:00,200 --> 00:00:01,200\nHI\n", encoding="utf-8")
        log = d / "log"
        for tool in ("ffmpeg", "ffprobe"):
            real = shutil.which(tool)
            (d / "bin" / tool).write_text(f'#!/bin/sh\n{{ printf "{tool}"; printf "\\001%s" "$@"; printf "\\002"; }} >> "{log}"\n'
                                          f'exec "{real}" "$@"\n')
            (d / "bin" / tool).chmod(0o755)
        env = dict(self.env, PATH=f"{d / 'bin'}{os.pathsep}{os.environ['PATH']}")
        out = []
        for words in ("edit in/a.mp4 away/b.mp4 -o in/x1.mp4 --captions away/s.srt --logo away/l.png --music away/m.wav --frame 9:16 --lufs -14",
                      "edit in/a.mp4 -o in/x2.gif --first 1", "edit in/a.mp4 -o in/x3.mp4 --max-mb 0.05 --audio away/m.wav",
                      "make short in/a.mp4 -o in/x4.mp4 --captions off --page", "look in/a.mp4 -o in/x5.png"):
            log.write_text("")
            code, said = self.call(words.split(), d, env)
            free, n = [], 0
            for call in log.read_text(encoding="utf-8", errors="replace").split("\x02")[:-1]:
                a = call.split("\x01")
                ins = [i for i, x in enumerate(a) if x == "-i"]
                if a[0] == "ffprobe" and not ins and len(a) > 2:
                    ins = [len(a) - 1]
                since = 0
                for i in ins:
                    n += 1
                    if "-protocol_whitelist" not in a[since:i]:
                        free.append(" ".join(a)[:160])
                    since = i
            out.append((words.split(" -o")[0], code == 0 and n > 1 and not free, f"exit {code}, {n} inputs\n" + "\n".join(free) + said))
        # a page that may be sent to somebody does not say where on this machine its files lie
        code, said = self.call(["make", "short", str(d / "in" / "a.mp4"), "-o", str(d / "out.mp4"), "--captions", "off", "--page"], d)
        page = (d / "out.html").read_text(encoding="utf-8") if (d / "out.html").exists() else str(d)
        out.append(("the page of make short", code == 0 and str(d) not in page and '"path":"in/a.mp4"' in page, f"exit {code}\n{said}"))
        env = dict(self.env, FFMPEG_SKILL_ROOTS=str(d / "in"), TMPDIR=str(d / "tmp"))
        (d / "tmp").mkdir()
        (d / "away" / "e.json").write_text("{}")
        for words in ("edit away/b.mp4 -o in/y.mp4", "edit in/a.mp4 -o away/y.mp4", "edit in/a.mp4 away/b.mp4 -o in/y.mp4",
                      "edit in/a.mp4 -o in/y.mp4 --captions away/s.srt", "edit in/a.mp4 -o in/y.mp4 --logo away/l.png",
                      "edit in/a.mp4 -o in/y.mp4 --music away/m.wav", "edit in/a.mp4 -o in/y.mp4 --audio away/m.wav",
                      "make short away/b.mp4 -o in/y.mp4", "make short in/a.mp4 -o away/y.mp4",
                      "make short in/a.mp4 -o in/y.mp4 --captions away/s.srt", "make short in/a.mp4 -o in/y.mp4 --edit away/e.json",
                      "review away/b.mp4 --no-open", "review in/a.mp4 --no-open --edit away/e.json"):
            code, said = self.call(words.split(), d, env)
            out.append((words, code != 0 and "FFMPEG_SKILL_ROOTS" in said and not (d / "in" / "y.mp4").exists(), f"exit {code}\n{said}"))
        return out

    def each(self, one, jobs):
        with ThreadPoolExecutor(self.jobs) as pool:
            return list(pool.map(one, jobs))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", default=str(ROOT / "target" / "release" / "ffmpeg-skill"))
    ap.add_argument("--part", default="ordinary,whole,wishes,awkward,colour,moment,old,guessed,twice,chained,kept,clock,local")
    ap.add_argument("--only", action="append", help="one request, clip or wish, by name")
    ap.add_argument("--jobs", type=int, default=2)
    ap.add_argument("--keep", help="work in this folder, and leave it")
    args = ap.parse_args()
    work = Path(args.keep or tempfile.mkdtemp(prefix="edit-"))
    work.mkdir(parents=True, exist_ok=True)
    wrong = 0
    try:
        for part in args.part.split(","):
            rows = getattr(Run(args, work), part)()
            for name, ok, more in rows:
                if not ok:
                    wrong += 1
                    print(f"WRONG {part}: {name}\n      " + more.strip().replace("\n", "\n      ")[:1200], flush=True)
            print(f"{part}: {sum(ok for _, ok, _ in rows)} of {len(rows)} right", flush=True)
    finally:
        if not args.keep:
            shutil.rmtree(work, ignore_errors=True)
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
