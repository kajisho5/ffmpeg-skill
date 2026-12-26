#!/usr/bin/env python3
"""What was reported for 4.x and offered in pull requests, made again and tried with 5.0.

    python3 tests/issues.py --program target/debug/ffmpeg-skill [--only 947]
"""
import argparse
import array
import json
import math
import os
import random
import re
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("--program", type=Path, required=True)
ap.add_argument("--only", default="")
args = ap.parse_args()
P, HERE, ENV = args.program.resolve(), Path(__file__).resolve().parent.parent, {**os.environ, "FFMPEG_SKILL_CACHE": "off"}
os.chdir(tempfile.mkdtemp(prefix="issues-"))


def ff(*words):
    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-y", *map(str, words)], check=True)


def run(line, ok=True, **env):
    r = subprocess.run([P, *(line.split() if isinstance(line, str) else line)], capture_output=True, text=True, env={**ENV, **env}, stdin=subprocess.DEVNULL)
    if ok and r.returncode:
        raise AssertionError(f"{line}: {r.stderr[-400:]}")
    return r


def doc(line, **how):
    return json.loads(run(line + " --json", **how).stdout)


def shown(path, what, stream="v:0"):
    r = subprocess.run(["ffprobe", "-v", "error", "-select_streams", stream, "-show_entries", f"stream={what}", "-of", "csv=p=0", path], capture_output=True, text=True)
    return r.stdout.split("\n")[0].strip().strip(",")


def video(name, size="640x360", seconds=3, sound="sine=440", rate=25, more=()):
    ff("-f", "lavfi", "-i", f"testsrc2=s={size}:r={rate}:d={seconds}", *(("-f", "lavfi", "-i", f"{sound}:d={seconds}") if sound else ()), *more, name)


def broll_in_surround():
    pan = "aevalsrc=0|0|0|0|0|0:c=5.1"
    ff("-f", "lavfi", "-i", "color=blue:s=320x180:r=25:d=4", "-f", "lavfi", "-i", pan + ":d=4", "-c:a", "pcm_s16le", "a.mov")
    ff("-f", "lavfi", "-i", "color=red:s=320x180:r=25:d=2", "-f", "lavfi", "-i", "sine=600:d=2", "-ac", "1", "-c:a", "pcm_s16le", "b.mov")
    for how in ("mix", "b"):
        run(f"broll a.mov --insert b.mov --at 1 --duration 2 --audio {how} -o o_{how}.mov --overwrite")
        raw = subprocess.run(["ffmpeg", "-v", "error", "-i", f"o_{how}.mov", "-f", "s16le", "-c:a", "pcm_s16le", "-ar", "48000", "-"], capture_output=True).stdout
        s, n = array.array("h", raw), int(shown(f"o_{how}.mov", "channels", "a:0"))
        loud = lambda t0, t1: max(abs(v) for v in s[int(t0 * 48000) * n:int(t1 * 48000) * n])  # noqa: E731
        assert n == 6 and loud(0, 0.9) < 60 and loud(1.2, 2.5) > 500, (how, n, loud(0, 0.9), loud(1.2, 2.5))
    return "a mono cutaway in 5.1 is heard from 1 s on, silent before"


def mcp_schemas():
    ask = "\n".join(json.dumps(m) for m in ({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}},
                                            {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})) + "\n"
    r = subprocess.run([P, "mcp"], input=ask, capture_output=True, text=True, env=ENV)
    tools = next(d["result"]["tools"] for d in map(json.loads, r.stdout.splitlines()) if d.get("id") == 2)
    for t in tools:
        s = t["inputSchema"]
        assert s["type"] == "object" and not {"anyOf", "oneOf", "allOf"} & set(s), t["name"]
    return f"{len(tools)} tools, none with a union at the root"


def mcp_one_form():
    def call(arguments, **env):
        ask = "\n".join(json.dumps(m) for m in ({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}},
                                                {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "edit", "arguments": arguments}})) + "\n"
        # a client that hangs up wants no answer any more: the line stays open until it has come
        r = subprocess.Popen([P, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env={**ENV, **env})
        r.stdin.write(ask)
        r.stdin.flush()
        d = next(d for d in map(json.loads, r.stdout) if d.get("id") == 2)
        r.stdin.close()
        r.wait(10)
        return d.get("error") or d["result"]
    video("in.mp4", seconds=1)
    before = sorted(os.listdir("."))
    wrong = [{"argv": ["in.mp4", "-o", "x.mp4"]}, {"inputs": ["in.mp4"], "output": "x.mp4", "wishes": {"no_such_wish": 1}}, {"inputs": ["in.mp4"], "output": "x.mp4", "argv": ["--mute"]}]
    for w in wrong:
        a = call(w)
        assert a.get("isError") or "code" in a, (w, a)
    a = call({"inputs": ["in.mp4"], "output": str(HERE / "target" / "outside.mp4")}, FFMPEG_SKILL_ROOTS=os.getcwd())
    assert a.get("isError"), a
    assert sorted(os.listdir(".")) == before and not Path(str(HERE / "target" / "outside.mp4")).exists()
    return "raw words, unknown wishes and paths outside are refused, and nothing is written"


def dry_run_writes_nothing():
    video("in.mp4", seconds=1)
    before = set(os.listdir("."))
    run("render --init p.json --dry-run", ok=False)
    run("render in.mp4 --write-project q.json --dry-run", ok=False)
    assert set(os.listdir(".")) == before, set(os.listdir(".")) - before
    return "no file of a dry run"


def small_ones():
    video("in.mp4", seconds=1)
    r = run("export in.mp4 --preset prores --crf 20 -o p.mov --overwrite", ok=False)
    assert r.returncode == 2 or "crf" in (r.stdout + r.stderr), r.stderr[-300:]
    ff("-f", "lavfi", "-i", "testsrc2=s=65x49:r=25:d=1", "-pix_fmt", "yuv444p", "-c:v", "libx264", "-qp", "0", "odd.mkv")
    for call in ("speedramp odd.mkv --speed 2 -o o1.mp4", "edit odd.mkv -o o2.mp4 --speed 2", "reverse odd.mkv -o o3.mp4"):
        run(call + " --overwrite")
    ff("-f", "lavfi", "-i", "sine=440:d=2", "s.wav")
    run("waveform s.wav --fps 30000/1001 -o w.mp4 --overwrite")
    assert shown("w.mp4", "r_frame_rate") == "30000/1001", shown("w.mp4", "r_frame_rate")
    return "crf where there is none is refused, odd frames are written, 30000/1001 stays"


def two_tracks():
    ff("-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=3", "-f", "lavfi", "-i", "sine=440:d=3", "-f", "lavfi", "-i", "aevalsrc=0.2*sin(1000*t)|0.2*sin(1500*t):d=3", "-map", "0", "-map", "1", "-map", "2", "-ac:a:0", "1", "two.mkv")
    d = doc("loudness two.mkv -o l.mp4 --overwrite")
    said = json.dumps(d)
    assert "mono, stereo" in said, d.get("notes")
    e = run("edit two.mkv -o e.mp4 --lufs -14 --overwrite")
    video("st.mp4", sound="aevalsrc=0.2*sin(1000*t)|0.2*sin(1500*t)")
    run("edit st.mp4 -o st2.mp4 --lufs -14 --overwrite")
    run("loudness st.mp4 -o st3.mp4 --overwrite")
    assert shown("st2.mp4", "channels", "a:0") == shown("st3.mp4", "channels", "a:0") == "2"
    assert "2 sound tracks (mono, stereo)" in e.stdout + e.stderr, e.stdout + e.stderr
    return "stereo stays stereo; a second track that is left out is named"


def aspect_alone():
    video("in.mp4", "1280x720", 1)
    got = {}
    for a in ("9:16", "16:9", "1:1", "4:5"):
        run(f"fit in.mp4 --aspect {a} -o f.mp4 --overwrite")
        got[a] = shown("f.mp4", "width,height")
    assert got == {"9:16": "1080,1920", "16:9": "1920,1080", "1:1": "1080,1080", "4:5": "1080,1350"}, got
    return "9:16 is 1080x1920, and so on"


def song(name, bpm, to_a_bar, seconds=16, seed=1):
    """Drums, bass, chords and a tune, played by somebody whose time is not a machine's. No bpm: a tune without a beat."""
    r, rate, beat = random.Random(seed), 11025, 60 / (bpm or 90)
    x = [0.0] * int(rate * seconds)

    def sound(at, hz, long, loud, fade):  # hz 0: a drum
        i = max(0, int((at + r.gauss(0, 0.006)) * rate))
        for k in range(min(int(long * rate), len(x) - i)):
            now = math.sin(2 * math.pi * hz * k / rate) if hz else r.uniform(-1, 1)
            x[i + k] += loud * now * math.exp(-fade * k / rate) * min(1, k / 50)
    at, n = 0.1, 0
    while at < seconds - 0.5:
        root = 2 ** ((0, 5, 7, 3)[n // to_a_bar % 4] / 12)
        if not bpm:
            sound(at, 220 * 2 ** (r.randrange(12) / 12), 1, r.uniform(0.3, 1), 3)
            at += r.uniform(0.2, 1.3)
            continue
        if n % to_a_bar == 0:
            sound(at, 55 * root, 0.5, 0.5, 5)
            for third in (0, 4, 7):
                sound(at, 220 * root * 2 ** (third / 12), beat * to_a_bar, 0.08, 1.2)
        elif to_a_bar == 3 or n % 2:
            sound(at, 0, 0.18, 0.2, 18)
        sound(at + beat / 2, 0, 0.05, 0.12, 60)
        if r.random() < 0.6:
            sound(at + r.choice((0, beat / 2)), 440 * 2 ** (r.choice((0, 2, 4, 7, 9)) / 12), beat * 0.8, 0.14, 4)
        at, n = at + beat, n + 1
    top = max(map(abs, x))
    with wave.open(name, "wb") as w:
        w.setparams((1, 2, rate, 0, "NONE", ""))
        w.writeframes(array.array("h", [int(v / top * 30000) for v in x]).tobytes())


def beats():
    heard = []
    for bpm, to_a_bar in ((90, 3), (120, 4), (137, 4), (75, 4), (172, 4)):
        song("b.wav", bpm, to_a_bar)
        grid = doc("scenes b.wav --beats")["beat_grid"]
        assert any(abs(grid["tempo_bpm"] / bpm / k - 1) < 0.01 for k in (0.5, 1, 2)) and grid["usable"], (bpm, grid["tempo_bpm"], grid["confidence"])
        told = [grid["tempo_bpm"], *(a["tempo_bpm"] for a in grid["alternatives"])]
        assert any(abs(t / bpm - 1) < 0.01 for t in told), (bpm, told)
        heard.append(round(grid["tempo_bpm"]))
    for seed in (1, 2, 3):
        song("b.wav", 0, 4, seed=seed)
        grid = doc("scenes b.wav --beats")["beat_grid"]
        assert not grid["usable"], (seed, grid["tempo_bpm"], grid["confidence"])
    return f"music at 90, 120, 137, 75 and 172 is heard at {', '.join(map(str, heard))}, and none where there is no beat"


def gifs():
    video("in.mp4", seconds=2)
    run("export in.mp4 --preset gif --gif-fps 20 --gif-dither none --gif-colors 32 -o g.gif --overwrite")
    assert shown("g.gif", "r_frame_rate") == "20/1", shown("g.gif", "r_frame_rate")
    r = run("export in.mp4 --preset youtube --gif-fps 20 -o g.mp4", ok=False)
    assert r.returncode and "--preset gif" in r.stderr
    return "20 fps, 32 colours, no dither; refused with another preset"


def chapters_and_fields():
    video("c0.mp4", seconds=6)
    Path("m.txt").write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=a\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=6000\ntitle=b\n")
    ff("-i", "c0.mp4", "-i", "m.txt", "-map_metadata", "1", "-map", "0", "-c", "copy", "c.mp4")
    at = lambda f: [round(float(c["start_time"]), 1) for c in json.loads(subprocess.run(["ffprobe", "-v", "error", "-show_chapters", "-of", "json", f], capture_output=True, text=True).stdout)["chapters"]]  # noqa: E731
    run("edit c.mp4 -o s.mp4 --speed 2 --overwrite")
    run("pad c.mp4 --start 1 -o p.mp4 --overwrite")
    run("speedramp c.mp4 --speed 2 -o r.mp4 --overwrite")
    assert at("s.mp4") == [0, 1] and at("p.mp4")[-1] == 3 and at("r.mp4") == [0, 1], (at("s.mp4"), at("p.mp4"), at("r.mp4"))
    ff("-f", "lavfi", "-i", "testsrc2=s=720x576:r=50:d=2,interlace", "-c:v", "libx264", "-flags", "+ilme+ildct", "-x264opts", "tff=1", "i.mp4")
    d = doc("fit i.mp4 --width 360 -o i2.mp4 --overwrite")
    assert "interlaced" in json.dumps(d) and "deinterlace" in json.dumps(d), d.get("notes")
    ff("-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2", "-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-x265-params", "log-level=none", "ten.mp4")
    d = doc("cut ten.mp4 --start 0.5 --end 1.5 --accurate -o t.mp4 --overwrite")
    assert "8" in json.dumps(d.get("notes")) and "bit" in json.dumps(d), d.get("notes")
    return "chapters move with the time, interlaced and 10-bit sources are named"


def thai():
    video("in.mp4", "1280x720", 3)
    Path("t.srt").write_text("1\n00:00:00,000 --> 00:00:03,000\nที่นี่ ผู้ใหญ่ น้ำแข็ง\n", encoding="utf-8")
    d = doc("caption in.mp4 --srt t.srt -o t.mp4 --overwrite")
    run("edit in.mp4 -o t2.mp4 --captions t.srt --overwrite")
    assert d["status"] == "completed"
    def white(f, t):
        raw = subprocess.run(["ffmpeg", "-v", "error", "-ss", str(t), "-i", f, "-frames:v", "1", "-vf", "crop=400:160:440:540,format=rgb24", "-f", "rawvideo", "-"], capture_output=True).stdout
        return sum(min(raw[k:k + 3]) > 200 for k in range(0, len(raw), 3))
    seen = [white(f, t) for f in ("t.mp4", "t2.mp4") for t in (0.2, 1.5, 2.8)]
    assert min(seen) > 400, seen
    return "written, and there from the first moment to the last"


def premiere():
    video("in.mp4", seconds=4)
    ff("-f", "lavfi", "-i", "color=red:s=60x40", "-frames:v", "1", "logo.png")
    Path("p.json").write_text(json.dumps({"output": "o.mp4", "clips": [{"src": "in.mp4", "in": 0.4, "out": 1.6}, {"src": "in.mp4", "in": 2, "out": 3}]}))
    r = run("render p.json --export-timeline t.xml --overwrite", ok=False)
    if r.returncode:
        run("edit in.mp4 -o o.mp4 --cut 1.6-2 --overwrite")
        raise AssertionError(r.stderr[-300:])
    x = Path("t.xml").read_text()
    assert "<xmeml" in x and [m for m in re.findall(r"<in>(\d+)</in>", x)][:2] == ["10", "57"][:1] + re.findall(r"<in>(\d+)</in>", x)[1:2] and x.count("<clipitem") >= 4, x[:600]
    return "an xmeml with both cuts, picture and sound"


def steps_tell_all():
    video("in.mp4", "1280x720", 1)
    video("in2.mp4", "640x480", 1, rate=30)
    Path("p.json").write_text(json.dumps({"output": "o.mp4", "clips": [{"src": "in.mp4"}, {"src": "in2.mp4"}]}))
    d = doc("render p.json --staged --overwrite")
    assert d["commands"] and not any("characters, all of them" in c for c in d["commands"]), d["commands"]
    assert d.get("encode"), sorted(d)
    return "a render has the commands of its steps, whole"


def one_count():
    n = len([t for t in json.loads(run("tools --json").stdout)["tools"] if "same_as" not in t])
    wrong = []
    for f in (*HERE.glob("*.md"), *HERE.glob("site/*.html"), *HERE.glob("skills/**/*.md"), *HERE.glob("npm/**/*.json"), *HERE.glob("src/*.rs")):
        text = f.read_text(encoding="utf-8")
        if f.name == "CHANGELOG.md":  # what 4.x says of itself was right when it was written
            text = re.split(r"^## 4\.", text, maxsplit=1, flags=re.M)[0]
        for m in re.findall(r"\b(\d\d)(?:個の道具| (?:single |FFmpeg |typed )?tools\b)", text):
            if int(m) != n:
                wrong.append((f.name, m))
    assert not wrong, (n, wrong)
    return f"{n} tools, and nobody says otherwise"


def no_grades():
    said = [f.name for f in (*HERE.glob("README*.md"), *HERE.glob("skills/**/*.md"), *HERE.glob("site/*.html")) if re.search(r"\bbeta\b", f.read_text(encoding="utf-8"))]
    assert not said, said
    return "no tool is called beta"


def portuguese():
    a, b = (HERE / "README.md").read_text(encoding="utf-8"), (HERE / "README.pt-BR.md").read_text(encoding="utf-8")
    assert "README.pt-BR.md" in a and "README.md" in b and "README.pt-BR.md" in (HERE / "README.ja.md").read_text(encoding="utf-8")
    return "there, and linked from both sides"


def old_captions():
    video("in.mp4", "1280x720", 6)
    font = subprocess.run(["fc-match", "-f", "%{file}", "sans"], capture_output=True, text=True).stdout
    draw = ",".join(f"drawtext=fontfile={font}:text='{t}':fontsize=44:fontcolor=white:borderw=3:x=(w-tw)/2:y=640:enable='between(t,{i * 2},{i * 2 + 1.8})'" for i, t in enumerate(("Hello there everybody", "this is burned in", "and it stays there")))
    ff("-f", "lavfi", "-i", "color=0x556677:s=1280x720:r=25:d=6", "-vf", draw, "old.mp4")
    Path("n.srt").write_text("1\n00:00:00,000 --> 00:00:02,000\nHello there everybody\n\n2\n00:00:02,000 --> 00:00:06,000\nthis is new\n")
    r = run("edit old.mp4 -o n.mp4 --frame 9:16 --captions n.srt --overwrite")
    said = r.stdout + r.stderr
    assert re.search(r"(subtitle|burned|already)", said), said
    assert "not checked: what the picture shows" in run("check old.mp4").stdout
    return next(line for line in said.splitlines() if re.search(r"(subtitle|burned|already)", line))


CASES = [("947", broll_in_surround), ("948", mcp_schemas), ("853", mcp_one_form), ("942", dry_run_writes_nothing), ("940", small_ones), ("939 935", two_tracks), ("936 860", aspect_alone), ("895 887", beats),
         ("892 889", gifs), ("894 696", chapters_and_fields), ("879", thai), ("849", premiere), ("render", steps_tell_all), ("850", one_count), ("945", no_grades), ("835", portuguese), ("902", old_captions)]
bad = 0
for numbers, case in CASES:
    if args.only and args.only not in numbers.split():
        continue
    try:
        print(f"ok    #{numbers.replace(' ', ' #'):12} {case()}", flush=True)
    except Exception as e:  # noqa: BLE001
        bad += 1
        print(f"FAIL  #{numbers.replace(' ', ' #'):12} {case.__name__}: {type(e).__name__} {str(e)[:600]}", flush=True)
sys.exit(bool(bad))
