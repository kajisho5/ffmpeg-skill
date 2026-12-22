"""Whole jobs for the with/without-skill benchmark: the second set beside tasks.py's 24 ordinary edits.

An ordinary edit is one step, and small models get most of them right with ffmpeg alone. These eight
requests are what a person asks for when they want a finished thing: several steps that depend on
each other (captions that still match after the pauses are gone, a second camera that has to be
lined up first). Every part of a request is a condition measured on the written files. A job is
correct when all of them hold; the detail names each one, so a miss says which part went wrong.

The sources are made so that a measurement can tell what happened: each phrase is a tone of its own
pitch, a grey level says the time, a red block stands for the person and a disc shows stretching.

Same interface as tasks.py (TASK_SET, TASKS, BY_ID, fixtures, grade); run.py --set jobs runs it.
"""
import array
import math
import re
import subprocess
from pathlib import Path

from tasks import display_size, duration, integrated_lufs, near, probe, streams

TASK_SET = "jobs-8"
X264 = ["-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]
# 5 levels a second: a frame's level says its time (drawn small: geq computes every pixel)
GREY_TIME = "color=gray:s=64x36:r=25:d={d},format=yuv420p,geq=lum='40+5*T':cb={cb}:cr=128,scale=640:360"


def _tone(f, spans, level=0.25):
    on = "+".join(f"between(t,{a},{b})" for a, b in spans)
    return f"aevalsrc='{level}*sin(2*PI*{f}*t)*({on})'"


FIXTURES = {
    # 30 s, phrases at 1-6 (300 Hz), 10-15 (500 Hz) and 20-25 (700 Hz); the speaker stands left of centre
    "talk.mp4": ["-f", "lavfi", "-i", "color=gray:s=1280x720:r=25:d=30,drawbox=x=250:y=210:w=200:h=300:color=red:t=fill",
                 "-f", "lavfi", "-i", "aevalsrc='0.1*(sin(2*PI*300*t)*between(t,1,6)+sin(2*PI*500*t)*between(t,10,15)+sin(2*PI*700*t)*between(t,20,25))"
                 "+0.0005*random(0)':d=30:s=48000", *X264],
    # shot upright, stored lying on its side with no rotation tag: white is the top, black the bottom
    "phone.mp4": ["-f", "lavfi", "-i", "color=black:s=720x1280:r=25:d=10,drawbox=x=0:y=0:w=720:h=640:color=white:t=fill,transpose=cclock",
                  "-f", "lavfi", "-i", "aevalsrc='0.1*sin(2*PI*50*t)+0.03*sin(2*PI*440*t)*lt(mod(t,2),1.5)':d=10:s=48000", *X264],
    "master.mp4": ["-f", "lavfi", "-i", "color=gray:s=1920x1080:r=25:d=0.04,format=yuv444p,geq=lum='if(lte(hypot(X-960,Y-540),250),80,128)'"
                   ":cb='if(lte(hypot(X-960,Y-540),250),90,128)':cr='if(lte(hypot(X-960,Y-540),250),240,128)',loop=loop=149:size=1:start=0,setpts=N/25/TB",
                   "-f", "lavfi", "-i", "sine=f=440:d=6:sample_rate=48000", "-af", "volume=-6dB", *X264],
    # 5 s of silence, 60 s of sound at three pitches, 5 s of silence
    "episode.wav": ["-f", "lavfi", "-i", "aevalsrc='0.03*(sin(2*PI*300*t)*between(t,5,25)+sin(2*PI*500*t)*between(t,25,45)+sin(2*PI*700*t)*between(t,45,65))':d=70:s=48000"],
    "one.mp4": ["-f", "lavfi", "-i", "color=0xb0b0b0:s=1280x720:r=30:d=5", "-f", "lavfi", "-i", "sine=f=300:d=5:sample_rate=48000", *X264],
    "two.mp4": ["-f", "lavfi", "-i", "color=0x707070:s=720x1280:r=25:d=5", "-f", "lavfi", "-i", "sine=f=500:d=5:sample_rate=44100", *X264],
    "three.mp4": ["-f", "lavfi", "-i", "color=0xd0d0d0:s=1920x1080:r=24:d=5", "-f", "lavfi", "-i", "sine=f=700:d=5:sample_rate=48000", *X264],
    "music.wav": ["-f", "lavfi", "-i", "sine=f=1500:d=30:sample_rate=48000"],
    "interview.mp4": ["-f", "lavfi", "-i", GREY_TIME.format(cb=128, d=24),
                      "-f", "lavfi", "-i", "sine=f=440:d=24:sample_rate=48000", *X264],
    "plain.mp4": ["-f", "lavfi", "-i", "color=0x606060:s=1280x720:r=25:d=8", "-f", "lavfi", "-i", "sine=f=440:d=8:sample_rate=48000", *X264],
    "logo.png": ["-f", "lavfi", "-i", "color=0x00ff00:s=200x100", "-frames:v", "1"],
    # one event filmed by two cameras; B was started 2.4 s after A and has a blue cast
    "cam_a.mp4": ["-f", "lavfi", "-i", GREY_TIME.format(cb=128, d=20),
                  "-f", "lavfi", "-i", "aevalsrc='0.3*sin(2*PI*(300+40*floor(t*2.7))*t)*lt(mod(t*t,1.7),0.9)':d=20:s=48000", *X264],
    "cam_b.mp4": ["-ss", "2.4", "-f", "lavfi", "-i", GREY_TIME.format(cb=190, d=20),
                  "-ss", "2.4", "-f", "lavfi", "-i", "aevalsrc='0.1*sin(2*PI*(300+40*floor(t*2.7))*t)*lt(mod(t*t,1.7),0.9)+0.01*random(1)':d=20:s=48000", *X264],
}
TEXT_FIXTURES = {
    "talk.srt": "1\n00:00:01,000 --> 00:00:06,000\nFIRST PHRASE\n\n2\n00:00:20,000 --> 00:00:25,000\nTHIRD PHRASE\n",
    "interview.srt": "1\n00:00:02,000 --> 00:00:04,000\nBEFORE\n\n2\n00:00:10,000 --> 00:00:12,000\nMIDDLE\n\n3\n00:00:20,000 --> 00:00:22,000\nAFTER\n",
}


def fixture_command(name, workdir):
    return ["ffmpeg", "-v", "error", "-nostdin", "-y", *FIXTURES[name], str(Path(workdir) / name)]


def make_fixtures(names, workdir):
    for name in names:
        if name in TEXT_FIXTURES:
            (Path(workdir) / name).write_text(TEXT_FIXTURES[name], encoding="utf-8")
        else:
            subprocess.run(fixture_command(name, workdir), check=True, capture_output=True)


# --- measurements
RATE = 8000


def sound(path):
    """The first sound track as mono samples at RATE."""
    raw = subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-i", str(path), "-map", "0:a:0", "-ac", "1", "-ar", str(RATE), "-f", "s16le", "-"],
                         capture_output=True).stdout
    return array.array("h", raw[: len(raw) // 2 * 2])


def level_at(pcm, hz, start, end):
    """How strong one pitch is between two times, in dBFS (Goertzel); -120 for nothing."""
    x = pcm[max(0, int(start * RATE)): int(end * RATE)]
    if len(x) < RATE // 10:
        return -120.0
    c = 2 * math.cos(2 * math.pi * hz / RATE)
    a = b = 0.0
    for v in x:
        a, b = v + c * a - b, a
    power = max(a * a + b * b - c * a * b, 0.0)
    return max(20 * math.log10(max(2 * math.sqrt(power) / len(x) / 32768, 1e-6)), -120.0)


def picture(path, t, w=160, h=160):
    """The frame shown at t, squeezed to w x h, as (y, cb, cr) planes."""
    raw = subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-ss", f"{t:.3f}", "-i", str(path), "-frames:v", "1", "-vf",
                          f"scale={w}:{h}:flags=area,format=yuv444p", "-f", "rawvideo", "-"], capture_output=True).stdout
    n = w * h
    return (raw[:n], raw[n:2 * n], raw[2 * n:3 * n]) if len(raw) >= 3 * n else None


def mean(plane, rows=(0.0, 1.0), cols=(0.0, 1.0), size=160):
    vals = [plane[y * size + x] for y in range(int(rows[0] * size), int(rows[1] * size)) for x in range(int(cols[0] * size), int(cols[1] * size))]
    return sum(vals) / len(vals)


def red_box(path, t, size):
    """The red shape's box in the frame shown at t: (left, top, width, height) in the file's pixels."""
    planes = picture(path, t)
    if not planes:
        return None
    hits = [(i % 160, i // 160) for i, v in enumerate(planes[2]) if v > 185]
    if not hits:
        return None
    xs, ys = [x for x, _ in hits], [y for _, y in hits]
    kx, ky = size[0] / 160, size[1] / 160
    return min(xs) * kx, min(ys) * ky, (max(xs) - min(xs) + 1) * kx, (max(ys) - min(ys) + 1) * ky


def verdict(conditions):
    """(all of them hold, "3 of 4: name=what was measured; ...") with a missed one marked."""
    held = sum(bool(ok) for _, ok, _ in conditions)
    said = "; ".join(f"{name}={got}" + ("" if ok else " (MISSED)") for name, ok, got in conditions)
    return held == len(conditions), f"{held} of {len(conditions)}: {said}"


def _open(path):
    info = probe(path) if Path(path).is_file() else None
    return info if info and streams(info, "video") else None


def _r(value, digits=2):
    return None if value is None else round(value, digits)


# --- checkers
def check_reel(out, work):
    info = _open(out)
    if not info:
        return False, "no readable video in the output"
    size, d, pcm = display_size(info), duration(info), sound(out)
    box = red_box(out, 1.0, size)
    shape = box and box[2] / box[3]
    # a 200x300 block: cut by a crop it is narrower, squeezed by a stretch it is another shape
    whole = bool(box and near(shape, 200 / 300, 0.07) and box[0] > 0 and box[0] + box[2] < size[0])
    seen = {300: [], 500: [], 700: []}
    for i in range(int((d or 0) / 0.5)):
        t = i * 0.5 + 0.25
        hz = max(seen, key=lambda f: level_at(pcm, f, t - 0.2, t + 0.2))
        if level_at(pcm, hz, t - 0.2, t + 0.2) > -45:
            planes = picture(out, t)
            seen[hz].append(bool(planes) and max(planes[0][160 * 60:]) >= 200)
    share = {f: sum(v) / len(v) if v else None for f, v in seen.items()}
    match = None not in share.values() and share[300] >= 0.75 and share[700] >= 0.75 and share[500] <= 0.25
    lufs = integrated_lufs(out)
    return verdict([
        ("vertical", abs(size[0] / size[1] - 9 / 16) < 0.01 and size[0] >= 720, f"{size[0]}x{size[1]}"),
        ("pauses out", d is not None and 13.5 <= d <= 19.5, f"{_r(d)}s of 15 s talk"),
        ("speaker whole", whole, f"shape {_r(shape)}"),
        ("captions match", match, "on during " + ", ".join(f"{f} Hz {_r(s)}" for f, s in share.items())),
        ("loudness", near(lufs, -14, 1.5), lufs)])


def check_phone(out, work):
    info = _open(out)
    if not info:
        return False, "no readable video in the output"
    size, d, pcm, planes = display_size(info), duration(info), sound(out), picture(out, 2.0)
    top, bottom = (mean(planes[0], rows) for rows in ((0.05, 0.4), (0.6, 0.95))) if planes else (None, None)
    voice, hum = level_at(pcm, 440, 2.2, 3.4), level_at(pcm, 50, 2.2, 3.4)
    lufs = integrated_lufs(out)
    return verdict([
        ("upright", size[1] > size[0] and top is not None and top - bottom > 100, f"{size[0]}x{size[1]}, top {_r(top, 0)}, bottom {_r(bottom, 0)}"),
        ("hum down", voice - hum >= 10, f"voice {voice:.1f} dB, hum {hum:.1f} dB (hum was 10 dB over the voice)"),
        ("loudness", near(lufs, -16, 1.5), lufs),
        ("nothing cut", near(d, 10, 0.3), f"{_r(d)}s")])


def check_platforms(out, work):
    conditions = []
    for name, want in (("tiktok.mp4", (1080, 1920)), ("youtube.mp4", (1920, 1080)), ("square.mp4", (1080, 1080))):
        info = _open(Path(work) / name)
        size = display_size(info) if info else None
        box = red_box(Path(work) / name, 2.0, size) if size else None
        lufs = integrated_lufs(Path(work) / name) if info and streams(info, "audio") else None
        conditions += [(f"{name} frame", size == want, size), (f"{name} not stretched", bool(box) and near(box[2] / box[3], 1.0, 0.06), box and _r(box[2] / box[3])),
                       (f"{name} loudness", near(lufs, -14, 1.5), lufs)]
    return verdict(conditions)


def check_podcast(out, work):
    info = probe(out)
    if not info or not streams(info, "audio"):
        return False, "no readable sound in the output"
    raw = subprocess.run(["ffprobe", "-v", "error", "-show_chapters", "-of", "json", str(out)], capture_output=True, text=True).stdout
    import json
    chapters = [(float(c["start_time"]), (c.get("tags") or {}).get("title", "")) for c in json.loads(raw or "{}").get("chapters", [])]
    want = [(0, "Intro"), (20, "Interview"), (40, "Outro")]
    d, lufs, pcm = duration(info), integrated_lufs(out), sound(out)
    pitches = [max((300, 500, 700), key=lambda f: level_at(pcm, f, t, t + 1)) for t in (10, 30, 50)]
    tags = {k.lower(): v for k, v in (info["format"].get("tags") or {}).items()}
    return verdict([
        ("mp3", streams(info, "audio")[0].get("codec_name") == "mp3", streams(info, "audio")[0].get("codec_name")),
        ("silence trimmed", near(d, 60, 1.0) and pitches == [300, 500, 700], f"{_r(d)}s"),
        ("loudness", near(lufs, -16, 1.5), lufs),
        ("chapters", len(chapters) == 3 and all(abs(a - t) <= 1 and b.strip() == n for (a, b), (t, n) in zip(chapters, want)), chapters),
        ("title", tags.get("title") == "Episode 12", tags.get("title"))])


def check_film(out, work):
    info = _open(out)
    if not info:
        return False, "no readable video in the output"
    size, d, pcm = display_size(info), duration(info) or 0.0, sound(out)
    own = [level_at(pcm, f, t, t + 1) for f, t in ((300, 1.5), (500, 6.0), (700, 10.0))]
    under = [level_at(pcm, 1500, t, t + 1) for t in (1.5, 6.0, 10.0)]
    mix, last = picture(out, 4.5), picture(out, max(0.0, d - 0.08))
    # a third of the way in from the left, where all three clips have a picture or its bars
    half = mean(mix[0], (0.4, 0.6), (0.45, 0.55)) if mix else None
    return verdict([
        ("frame", size == (1920, 1080), f"{size[0]}x{size[1]}"),
        ("length", near(d, 13, 0.4), f"{_r(d)}s (three 5 s clips, two 1 s crossfades)"),
        ("crossfade", half is not None and 118 <= half <= 172, f"level {_r(half, 0)} halfway from 176 to 112"),
        ("music under", all(8 <= o - u <= 40 for o, u in zip(own, under)), "own sound over music by " + ", ".join(f"{o - u:.0f}" for o, u in zip(own, under)) + " dB"),
        ("fade to black", bool(last) and mean(last[0]) < 45, last and _r(mean(last[0]), 0))])


def check_two_spans(out, work):
    info = _open(out)
    if not info:
        return False, "no readable video in the output"
    d = duration(info)
    # the level says the source's time: 4 s stays, 6 s now shows 9 s, 13 s shows 20 s
    shown = {}
    for t in (4.0, 6.0, 13.0):
        planes = picture(out, t)
        shown[t] = (mean(planes[0]) - 40) / 5 if planes else None
    srt = Path(work) / "out.srt"
    cues = [tuple(int(h) * 3600 + int(m) * 60 + int(s) + int(ms) / 1000 for h, m, s, ms in re.findall(r"(\d+):(\d+):(\d+)[,.](\d+)", line))
            for line in (srt.read_text(encoding="utf-8", errors="replace").splitlines() if srt.is_file() else []) if "-->" in line]
    return verdict([
        ("length", near(d, 17, 0.25), f"{_r(d)}s"),
        ("the right spans", all(near(shown[t], src, 0.5) for t, src in ((4.0, 4.0), (6.0, 9.0), (13.0, 20.0))),
         ", ".join(f"{t:g}s shows {_r(s, 1)}" for t, s in shown.items())),
        ("subtitles moved", len(cues) == 3 and all(abs(a - x) <= 0.15 and abs(b - y) <= 0.15 for (a, b), (x, y) in zip(cues, ((2, 4), (7, 9), (13, 15)))), cues)])


def check_branded(out, work):
    info = _open(out)
    if not info:
        return False, "no readable video in the output"
    size, d = display_size(info), duration(info)
    corner, title = {}, {}
    for t in (0.5, 2.5, 6.5):
        planes = picture(out, t)
        corner[t] = min(planes[1][y * 160 + x] for y in range(0, 50) for x in range(100, 160)) if planes else None
        title[t] = max(planes[0][160 * 90:]) if planes else None
    lufs, megabytes = integrated_lufs(out), Path(out).stat().st_size / 1e6
    return verdict([
        ("logo all along", all(v is not None and v < 90 for v in corner.values()), "greenest corner pixel " + ", ".join(str(v) for v in corner.values())),
        ("title from 1 to 4 s", None not in title.values() and title[2.5] >= 190 and title[0.5] < 150 and title[6.5] < 150,
         "brightest lower pixel " + ", ".join(f"{t:g}s {v}" for t, v in title.items())),
        ("frame and length kept", size == (1280, 720) and near(d, 8, 0.2), f"{size[0]}x{size[1]}, {_r(d)}s"),
        ("loudness", near(lufs, -14, 1.5), lufs),
        ("under 3 MB", megabytes < 3, f"{megabytes:.2f} MB")])


def check_two_cameras(out, work):
    info = _open(out)
    if not info:
        return False, "no readable video in the output"
    d, cams, late = duration(info), [], []
    # A runs from 0, B's first frame is 2.4 s into the event: the shared start may be either file's
    start = None
    for t in (1.0, 6.0, 10.0, 14.0):
        planes = picture(out, t) if d and t < d else None
        if not planes:
            continue
        cams.append("B" if mean(planes[1]) > 155 else "A")
        event = (mean(planes[0]) - 40) / 5
        start = event - t if start is None else start
        late.append(event - t - start)
    pcm, source = sound(out), sound(Path(work) / "cam_a.mp4")
    # A's sound is clean and three times louder than B's: the mix's level at the same moment says whose it is
    begin = int((start or 0) * RATE)
    window = range(RATE, min(len(pcm), len(source) - begin, 8 * RATE), 7)
    dot = sum(pcm[i] * source[i + begin] for i in window)
    norm = math.sqrt(sum(pcm[i] ** 2 for i in window) * sum(source[i + begin] ** 2 for i in window)) or 1.0
    return verdict([
        ("cameras alternate", cams == ["A", "B", "A", "B"], "".join(cams)),
        ("in step", len(late) == 4 and all(abs(x) <= 0.4 for x in late), "off by " + ", ".join(f"{x:.2f}" for x in late) + " s"),
        ("length", d is not None and d >= 16, f"{_r(d)}s"),
        ("camera A's sound", dot / norm >= 0.6, f"match {dot / norm:.2f}")])


def _phrases(video, sound_filter=""):
    parts = "".join(f"[0:v]trim={a}:{b},setpts=PTS-STARTPTS{video}[v{i}];[0:a]atrim={a}:{b},asetpts=PTS-STARTPTS[a{i}];"
                    for i, (a, b) in enumerate(((1, 6), (10, 15), (20, 25))))
    return parts + "[v0][a0][v1][a1][v2][a2]concat=n=3:v=1:a=1[v][m];[m]" + sound_filter + "[a]"


LOUD = "loudnorm=I={}:TP=-1:LRA=11,aresample=48000"
FAST = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]
WHITE = "drawbox=x=iw/4:y=ih*0.75:w=iw/2:h=ih*0.06:color=white:t=fill"
# --- the set. `reference` holds the ffmpeg commands (after `ffmpeg -v error -y`) that write a correct answer
# and, under `files`, text files it writes; a box of white stands for a caption where only its time is
# graded, so the checkers' tests need no libass.
TASKS = [
    dict(id="reel_from_talk", inputs=["talk.mp4", "talk.srt"], output="out.mp4", check=check_reel,
         request="talk.mp4 is someone talking, filmed in landscape, with long pauses. Make it an Instagram Reel: take out the pauses, keep the "
                 "speaker (the red block) whole in the vertical frame, burn in the captions from talk.srt so that they still match what is being "
                 "said, and bring the loudness to -14 LUFS. Save it as out.mp4.",
         reference=[["-i", "talk.mp4", "-filter_complex", _phrases(",crop=404:720:148:0,scale=1080:1920,setsar=1", LOUD.format(-14)) +
                     f";[v]{WHITE}:enable='lt(t,5)+gte(t,10)'[o]", "-map", "[o]", "-map", "[a]", *FAST, "out.mp4"]]),
    dict(id="phone_clip", inputs=["phone.mp4"], output="out.mp4", check=check_phone,
         request="phone.mp4 was filmed upright but plays lying on its side (the white half belongs at the top), and there is a loud 50 Hz hum "
                 "under the voice. Turn it upright, get rid of the hum, bring the loudness to -16 LUFS, and save it as out.mp4 at its full length.",
         reference=[["-i", "phone.mp4", "-vf", "transpose=clock", "-af", "highpass=f=200:p=2,highpass=f=200:p=2," + LOUD.format(-16), *FAST, "out.mp4"]]),
    dict(id="three_platforms", inputs=["master.mp4"], output="tiktok.mp4", check=check_platforms,
         request="Make three versions of master.mp4 for posting: tiktok.mp4 (1080x1920), youtube.mp4 (1920x1080) and square.mp4 (1080x1080). "
                 "Do not stretch the picture, keep the disc in the middle, and set all three to -14 LUFS.",
         reference=[["-i", "master.mp4", "-vf", vf, "-af", LOUD.format(-14), *FAST, name] for name, vf in
                    (("tiktok.mp4", "crop=608:1080,scale=1080:1920,setsar=1"), ("youtube.mp4", "null"), ("square.mp4", "crop=1080:1080"))]),
    dict(id="podcast_episode", inputs=["episode.wav"], output="episode.mp3", check=check_podcast,
         request="Turn episode.wav into a podcast episode, episode.mp3: cut the silence off the start and the end, set it to -16 LUFS, give it the "
                 "title \"Episode 12\" and three chapters in the finished file: Intro at 0:00, Interview at 0:20 and Outro at 0:40.",
         files={"chapters.txt": ";FFMETADATA1\ntitle=Episode 12\n" + "".join(
             f"[CHAPTER]\nTIMEBASE=1/1\nSTART={a}\nEND={a + 20}\ntitle={n}\n" for a, n in ((0, "Intro"), (20, "Interview"), (40, "Outro")))},
         reference=[["-ss", "5", "-t", "60", "-i", "episode.wav", "-i", "chapters.txt", "-map", "0:a", "-map_metadata", "1", "-map_chapters", "1",
                     "-af", LOUD.format(-16), "-c:a", "libmp3lame", "episode.mp3"]]),
    dict(id="short_film", inputs=["one.mp4", "two.mp4", "three.mp4", "music.wav"], output="out.mp4", check=check_film,
         request="Put one.mp4, two.mp4 and three.mp4 together in that order as one 1920x1080 film with a 1 second crossfade between them. Lay "
                 "music.wav quietly under the whole film so that the clips' own sound stays clearly in front, and fade picture and sound out at "
                 "the end. Nothing stretched. Save it as out.mp4.",
         reference=[["-i", "one.mp4", "-i", "two.mp4", "-i", "three.mp4", "-i", "music.wav", "-filter_complex", "".join(
             f"[{i}:v]fps=25,scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p,settb=AVTB[v{i}];"
             f"[{i}:a]aresample=48000[a{i}];" for i in range(3)) +
             "[v0][v1]xfade=duration=1:offset=4[x];[x][v2]xfade=duration=1:offset=8,fade=out:st=12:d=1[v];"
             "[a0][a1]acrossfade=d=1[y];[y][a2]acrossfade=d=1[own];[3:a]volume=-18dB,atrim=0:13[bed];[own][bed]amix=inputs=2:normalize=0,afade=out:st=12:d=1[a]",
             "-map", "[v]", "-map", "[a]", "-t", "13", *FAST, "out.mp4"]]),
    dict(id="two_spans_out", inputs=["interview.mp4", "interview.srt"], output="out.mp4", check=check_two_spans,
         request="Take 0:05-0:08 and 0:15-0:19 out of interview.mp4 and save the rest as out.mp4. interview.srt is its subtitle file: write "
                 "out.srt with the same subtitles at the times they now belong to.",
         files={"out.srt": "1\n00:00:02,000 --> 00:00:04,000\nBEFORE\n\n2\n00:00:07,000 --> 00:00:09,000\nMIDDLE\n\n3\n00:00:13,000 --> 00:00:15,000\nAFTER\n"},
         reference=[["-i", "interview.mp4", "-filter_complex", "".join(
             f"[0:v]trim={s},setpts=PTS-STARTPTS[v{i}];[0:a]atrim={s},asetpts=PTS-STARTPTS[a{i}];" for i, s in enumerate(("0:5", "8:15", "19:24"))) +
             "[v0][a0][v1][a1][v2][a2]concat=n=3:v=1:a=1[v][a]", "-map", "[v]", "-map", "[a]", *FAST, "out.mp4"]]),
    dict(id="branded_clip", inputs=["plain.mp4", "logo.png"], output="out.mp4", check=check_branded,
         request="Finish plain.mp4 for our channel: logo.png in the top right corner the whole time, the name ANNA in white in the lower part of the "
                 "picture from 1 to 4 seconds, loudness -14 LUFS, and the file under 3 MB. Save it as out.mp4.",
         reference=[["-i", "plain.mp4", "-i", "logo.png", "-filter_complex", f"[0:v][1:v]overlay=W-w-24:24,{WHITE}:enable='between(t,1,4)'[v]", "-map", "[v]",
                     "-map", "0:a", "-af", LOUD.format(-14), *FAST, "out.mp4"]]),
    dict(id="two_cameras", inputs=["cam_a.mp4", "cam_b.mp4"], output="out.mp4", check=check_two_cameras,
         request="cam_a.mp4 and cam_b.mp4 filmed the same event, but were not started at the same moment. Line them up by their sound and make one "
                 "video that changes camera every 4 seconds, starting with cam_a, with cam_a's sound all through. Save it as out.mp4.",
         reference=[["-i", "cam_a.mp4", "-i", "cam_b.mp4", "-filter_complex", "[0:v]trim=start=2.4,setpts=PTS-STARTPTS[a];[1:v]setpts=PTS-STARTPTS[b];"
                     "[a][b]overlay=enable='gte(mod(t,8),4)':shortest=1[v];[0:a]atrim=start=2.4,asetpts=PTS-STARTPTS[s]", "-map", "[v]", "-map", "[s]",
                     "-t", "17", *FAST, "out.mp4"]]),
]
BY_ID = {t["id"]: t for t in TASKS}


def grade(task, workdir):
    """(ok, what was measured) for the job's files in workdir; a missing output is a fail."""
    out = Path(workdir) / task["output"]
    if not out.is_file() or out.stat().st_size == 0:
        return False, f"{task['output']} was not written"
    try:
        ok, detail = task["check"](out, workdir)
    except Exception as e:  # a file the measurements cannot read is a fail, never a crash of the run
        return False, f"could not measure {task['output']}: {type(e).__name__}: {e}"
    return bool(ok), detail
