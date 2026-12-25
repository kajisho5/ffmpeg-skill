#!/usr/bin/env python3
"""What 5.0 does its own way, run by itself: the new forms, and what an old one is answered with.
docs/changes-5.0.md lists them for a reader, tests/changes.py holds 4.x's answers against them.

    python3 tests/changed.py --program target/release/ffmpeg-skill [--only WORD]
"""
import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

CASES = []


def case(f):
    CASES.append(f)
    return f


class Box:
    """A folder of small clips and the program to run on them."""

    def __init__(self, program: Path, at: Path):
        self.program, self.at = program, at
        clip = "-f lavfi -i testsrc2=s=320x180:r=25:d={d} -f lavfi -i {a} -t {d} -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac"
        for name, d, a in (("a.mp4", 4, "sine=440:d=4"), ("b.mp4", 3, "sine=660:d=3"),
                           ("quiet.mp4", 2, "anullsrc=r=48000:cl=stereo"), ("pause.mp4", 2, "anullsrc=r=48000:cl=stereo")):
            self.make(clip.format(d=d, a=a), name)
        self.make("-i a.mp4 -an -c copy", "mute.mp4")
        self.make("-display_rotation 90 -i a.mp4 -c copy", "phone.mp4")
        self.make("-f lavfi -i color=navy:s=64x64:r=5:d=95 -f lavfi -i sine=d=95 -t 95 -c:v libx264 -preset ultrafast "
                  "-pix_fmt yuv420p -c:a aac", "long.mp4")
        self.make("-f lavfi -i anoisesrc=d=20:a=0.4:s=1,tremolo=f=0.7:d=0.9", "one.wav")
        self.make("-ss 1.5 -i one.wav -t 15", "two.wav")
        self.make("-i a.mp4 -i s.srt -map 0 -map 1 -c copy -c:s srt -metadata:s:s:0 language=eng", "subs.mkv",
                  before=lambda: (at / "s.srt").write_text("1\n00:00:00,500 --> 00:00:01,500\nhello\n"))

    def make(self, args, name, before=lambda: None):
        before()
        subprocess.run(["ffmpeg", "-v", "error", "-y", *shlex.split(args), name], cwd=self.at, check=True)

    def __call__(self, words, fails=0, json_=True, env=None, stdin=""):
        """Run it; the document (or the text), after the exit code is as it should be."""
        argv = shlex.split(words) if isinstance(words, str) else list(words)
        more = (["--json"] if json_ else []) + ([] if "--no-overwrite" in argv else ["--overwrite"])
        p = subprocess.run([str(self.program), *[a for a in argv if a != "--no-overwrite"], *more], cwd=self.at,
                           capture_output=True, text=True, encoding="utf-8", env=dict(os.environ, **(env or {})), input=stdin)
        assert p.returncode == fails, f"{shlex.join(argv)}: exit {p.returncode}, not {fails}\n{p.stdout[-600:]}\n{p.stderr[-600:]}"
        self.said = p.stderr
        return json.loads(p.stdout) if json_ else p.stdout


def rows(doc):
    return {r["id"]: r for r in doc["checks"]}


def replaced(run, words, now):
    """An option taken no more: refused with the call as it is given now, which runs."""
    error = run(words, fails=2)["error"]
    assert error["reason"] == "option_replaced", error
    line = error["hint"].split("try: ffmpeg-skill ")[1]
    assert now in line, line
    run(line)


@case
def a_rectangle_says_which_number_is_which(run):
    replaced(run, "redact a.mp4 -o o.mp4 --rect 10:20:100:50", "--x 10 --y 20 --width 100 --height 50")
    replaced(run, "redact a.mp4 --rect=10,20,100,50 -o o.mp4", "--x 10 --y 20 --width 100 --height 50")
    for bad in ("10:20:100", "a:b:c:d", ""):
        assert "hint" not in run(["redact", "a.mp4", "-o", "o.mp4", "--rect", bad], fails=2)["error"], bad
    assert "hint" not in run("redact a.mp4 -o o.mp4 --rect 1:2:3:4 --x 9", fails=2)["error"]


@case
def noise_is_named_by_its_level(run):
    replaced(run, "audio a.mp4 -o o.mp4 --denoise --denoise-strength 40", "--denoise-floor -40")
    replaced(run, "audio a.mp4 -o o.mp4 --denoise --denoise-s 40", "--denoise-floor -40")
    assert "hint" not in run("audio a.mp4 -o o.mp4 --denoise --denoise-strength 90", fails=2)["error"]
    assert any("afftdn=nf=-40" in c for c in run("audio a.mp4 -o o.mp4 --denoise --denoise-floor -40dB")["commands"])
    run("audio a.mp4 -o o.mp4 --denoise --denoise-floor -70", fails=1)


@case
def check_asks_nothing_until_it_is_told_to(run):
    doc = run("check a.mp4")
    r = rows(doc)
    assert doc["platform"] is None and doc["ok"] and not doc["failed"], doc
    assert all(r[k]["status"] == "INFO" and r[k]["limit"] is None for k in ("duration", "aspect", "loudness", "true_peak", "file_size")), r
    assert r["duration"]["measured"] == 4.0 and r["resolution"]["measured"] == 180 and r["video_codec"]["measured"] == "h264"
    assert -30 < r["loudness"]["measured"] < -10 and r["loudness"]["unit"] == "LUFS", r["loudness"]
    assert "name a --platform" in doc["notes"][0]
    assert run("check a.mp4 --platform custom")["platform"] is None


@case
def what_the_caller_states_fails_when_it_is_missed(run):
    for words, row in (("--max-duration 0:02", "duration"), ("--aspect 9:16", "aspect"), ("--lufs -40", "loudness"),
                       ("--tp -40", "true_peak"), ("--max-mb 0.001", "file_size")):
        doc = run(f"check a.mp4 {words}", fails=1)
        assert [r["id"] for r in doc["checks"] if r["status"] == "FAIL"] == [row], (words, doc["checks"])
        assert doc["failed"] == 1 and doc["ok"] is False and doc["error"]["kind"] == "verification"
    assert rows(run("check a.mp4 --max-duration 4 --aspect 16:9"))["duration"]["status"] == "PASS"


@case
def a_place_is_still_checked_as_before(run):
    doc = run("check a.mp4 --platform reels", fails=1)
    r = rows(doc)
    assert r["aspect"]["status"] == "FAIL" and r["resolution"]["status"] == "WARN"
    assert r["aspect"]["limit"] == {"one_of": ["9:16", "4:5", "1:1"]} and r["duration"]["limit"] == {"max": 90.0}
    assert r["subtitles"]["status"] == "INFO", "no subtitle track is nothing to warn about"
    r = rows(run("check long.mp4 --platform reels", fails=1))
    assert r["duration"]["status"] == "WARN" and r["duration"]["basis"] == "guidance"


@case
def a_track_without_a_sound_in_it_is_said(run):
    r = rows(run("check quiet.mp4"))
    assert r["audio"]["status"] == "WARN" and "silent" in r["audio"]["value"]
    assert r["loudness"]["value"] == "silent" and r["loudness"]["measured"] is None
    assert rows(run("check quiet.mp4 --platform youtube", fails=1))["audio"]["status"] == "FAIL"
    assert rows(run("check mute.mp4"))["audio"]["value"] == "none"


@case
def a_long_video_is_not_cut_to_a_place(run):
    for none in ("0", "-1"):
        assert "> 0" in run(f"export a.mp4 --preset reels --duration {none} -o o.mp4", fails=1)["error"]["message"]
    doc = run("export long.mp4 -o o.mp4 --preset reels --no-scale")
    assert abs(doc["probe"]["duration"] - 95) < 0.2, doc["probe"]["duration"]
    over = [w for w in doc["diagnostics"]["warnings"] if w["code"] == "length_over_limit"]
    assert over and over[0]["limit"] == 90 and 4.8 < over[0]["over"] < 5.2, over
    doc = run("export long.mp4 -o o.mp4 --preset reels --no-scale --duration 1:20")
    assert abs(doc["probe"]["duration"] - 80) < 0.2 and "length_over_limit" not in json.dumps(doc)
    run("export long.mp4 -o o.mp4 --preset reels --no-scale --allow-long --duration 2")


@case
def a_batch_has_a_limit_of_its_own(run):
    (run.at / "in").mkdir(exist_ok=True)
    for n in "abc":
        shutil.copy(run.at / "a.mp4", run.at / "in" / f"{n}.mp4")
    (run.at / "r.json").write_text(json.dumps({"glob": "*.mp4", "steps": [["proxy", "{in}", "-o", "{out}"]]}))
    doc = run("batch in --recipe r.json --timeout 60 --jobs 2")
    assert doc["processed"] == 3 and all(r["output"] for r in doc["results"])
    doc = run("batch in --recipe r.json --total-timeout 1ms --force", fails=124)
    assert doc["error"]["kind"] == "timeout" and "--total-timeout" in doc["error"]["message"], doc["error"]
    assert all(r["output"] is None for r in doc["results"]), "a file that was not written is not named"


@case
def a_recipe_reads_what_is_beside_it(run):
    away = run.at / "recipes"
    away.mkdir(exist_ok=True)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "color=red:s=40x40", "-frames:v", "1", "l.png"], cwd=away, check=True)
    (run.at / "in1").mkdir(exist_ok=True)
    shutil.copy(run.at / "a.mp4", run.at / "in1" / "a.mp4")
    steps = [["overlay", "{in}", "--image", "l.png", "-o", "{out}"]]
    (away / "r.json").write_text(json.dumps({"steps": steps}))
    assert run("batch in1 --recipe recipes/r.json")["processed"] == 1
    (away / "l.png").rename(run.at / "l.png")
    said = run("batch in1 --recipe recipes/r.json", fails=1)["error"]
    assert "not beside the recipe" in said["message"] and str(run.at / "l.png") in said["hint"], said


@case
def silence_is_allowed_by_name(run):
    call = "join a.mp4 pause.mp4 b.mp4 quiet.mp4 -o o.mp4 --on-silent fail --transition none "
    doc = run(call + "--allow-silent pause.mp4 --allow-silent quiet.mp4")
    assert [s["path"] for s in doc["silent"]] == ["pause.mp4", "quiet.mp4"] and all(s["intended"] for s in doc["silent"])
    assert [s["index"] for s in run(call + "--allow-silent 1,3")["silent"]] == [1, 3], "counted as in the result"
    said = run(call + "--allow-silent 2", fails=1)["error"]
    assert "b.mp4 is not silent" in said["message"] and "--allow-silent pause.mp4" in said["hint"], said
    run(call + "--allow-silent c.mp4", fails=1)


@case
def every_time_is_written_in_any_way(run):
    for t in ("0.5", "0:00.5", "500ms", "0.5s", ".5 s"):
        assert any("fade=t=in" in c and ":d=0.5" in c for c in run(["fit", "a.mp4", "-o", "o.mp4", "--fade-in", t])["commands"]), t
    for t in ("2", "0:02", "0:00:02.0", "2s", "2000ms", "0m2s"):
        assert abs(run(["export", "a.mp4", "-o", "o.mp4", "--preset", "h265", "--duration", t])["probe"]["duration"] - 2) < 0.1, t
        assert abs(run(["cut", "a.mp4", "-o", "o.mp4", "--end", t, "--accurate"])["probe"]["duration"] - 2) < 0.1, t
    for t in ("x", "1:2:3:4:5", "2 apples", "1s2s"):
        run(["fit", "a.mp4", "-o", "o.mp4", "--fade-in", t, "--dry-run"], fails=2)
    assert "is not a time" in run("fit a.mp4 -o o.mp4 --fade-in abc", fails=2)["error"]["message"]


@case
def nothing_is_made_without_an_end(run):
    for words, says in (("pad a.mp4 -o o.mp4 --start 1e9", "thousand hours"), ("loudness a.mp4 -o o.mp4 --sample-rate 50", "1000..768000"),
                        ("join a.mp4 b.mp4 -o o.mp4 --sample-rate 50", "1000..768000"), ("audio a.mp4 -o o.mp4 --sample-rate 50", "1000..768000")):
        assert says in run(words, fails=1)["error"]["message"], words


@case
def what_is_asked_for_is_done(run):
    size = run("crop a.mp4 -o o.mp4 --rect 100x60+10+20")
    assert (size["probe"]["video"]["width"], size["probe"]["video"]["height"]) == (100, 60) and "crop=100:60:10:20" in str(size["commands"])
    # 4.x wrote 48000 whatever was said, as soon as there was a picture
    assert run("join a.mp4 b.mp4 -o o.mp4 --sample-rate 22050")["probe"]["audio"]["sample_rate"] == 22050
    assert run("fit a.mp4 -o o.mp4 --width 160 --codec H265")["probe"]["video"]["codec"] == "hevc"


@case
def a_file_has_its_name_only_when_it_is_whole(run):
    left = lambda: sorted(f.name for f in run.at.iterdir() if "ffskill" in f.name)  # noqa: E731
    for profile, out in (("sns-short", "o.mkv"), ("podcast-natural", "o.mp4")):  # these have steps of their own that name no -y
        run(f"silence a.mp4 -o {out} --profile {profile}")
        assert run(f"probe {out}")["duration"] > 0.1
    # a first pass that a second had to put right, which failed: what the first wrote does not stay
    for f in run.at.glob("o.m4a"):
        f.unlink()
    run("loudness a.mp4 -o o.m4a -I -5 --tp -9", fails=1)
    assert not (run.at / "o.m4a").exists() and not left(), left()


@case
def a_number_may_have_its_unit(run):
    for words in ("audio a.mp4 -o o.mp4 --gain -3dB", "fit a.mp4 -o o.mp4 --width 160px", "speedramp a.mp4 -o o.mp4 --speed 2x",
                  "loudness a.mp4 -o o.mp4 --lufs -16LUFS", "fit a.mp4 -o o.mp4 --fps 25fps"):
        run(words)
    assert "try:" not in run("fit a.mp4 -o o.mp4 --fade-in 3dB", fails=2)["error"].get("hint", "")
    run("audio a.mp4 -o o.mp4 --gain 3px", fails=2)


@case
def probe_has_one_shape(run):
    one = run("probe a.mp4")
    assert one["status"] == "completed" and one["stream_counts"] == {"video": 1, "audio": 1, "subtitle": 0, "data": 0}, one
    assert one["subtitle_streams"] == [] and "hdr_signal" not in one["video"] and "data_streams" not in one
    two = run("probe a.mp4 mute.mp4")
    assert [f["file"] for f in two["files"]] == ["a.mp4", "mute.mp4"] and two["files"][1]["audio_streams"] == []
    v = run("probe phone.mp4")["video"]
    assert (v["width"], v["height"]) == (320, 180) and (v["display_width"], v["display_height"], v["display_aspect"]) == (180, 320, "9:16"), v
    assert "180x320" in run("probe phone.mp4 --compact", json_=False)
    assert run("probe subs.mkv")["subtitle_streams"][0]["language"] == "eng"


@case
def loudness_is_numbers(run):
    doc = run("loudness a.mp4 -o o.mp4")
    assert abs(doc["result"]["lufs"] + 14) < 0.5 and doc["measured"]["silent"] is False, doc["result"]
    assert set(doc["measured"]) == {"lufs", "tp", "lra", "silent"}
    quiet = run("loudness quiet.mp4 --measure-only")["measured"]
    assert quiet == {"lufs": None, "tp": None, "lra": None, "silent": True}, quiet
    assert json.loads(run("loudness a.mp4 --measure-only", json_=False))["lufs"] < -10


@case
def what_is_lost_is_said_once(run):
    doc = run("proxy subs.mkv -o o.mp4")
    assert "dropped_non_av_streams" not in doc and "subtitles" in doc["source_carry"]["kept"], doc.get("source_carry")
    doc = run("export subs.mkv -o o.gif --preset gif")
    lost = [d for d in doc.get("source_carry", {}).get("dropped", []) if d["item"] == "subtitles"]
    assert lost and lost[0]["reason"] == "container" and lost[0]["streams"][0]["language"] == "eng", doc.get("source_carry")


@case
def a_cut_says_each_thing_once(run):
    doc = run("cut a.mp4 -o o.mp4 --start 1 --end 3 --accurate")
    for k in ("duration_error_ms", "requested_duration", "output_duration", "keyframe_snapped", "least_exact_precision"):
        assert k not in doc, k
    assert doc["expected_duration"] == 2.0 and abs(doc["duration_delta_seconds"]) < 0.05


@case
def an_offset_has_one_shape(run):
    doc = run("sync one.wav two.wav")
    assert doc["reference"] == "one.wav" and "offset_seconds" not in doc
    s = doc["sources"][0]
    assert abs(s["offset_seconds"] - 1.5) < 0.01 and "later" in s["meaning"] and "drift" not in s, s
    s = run("sync one.wav two.wav --fix-drift --drift-window 0:30")["sources"][0]
    assert s["drift"] is None and s["unmeasured"] == {"drift": "too_short"}, s


@case
def commands_are_a_list_and_their_number_is_a_number(run):
    doc = run("proxy a.mp4 -o o.mp4 --json-brief")
    assert doc["command_count"] == 1 and "commands" not in doc


@case
def no_sound_is_not_silence(run):
    scene = run("scenes mute.mp4")["scenes"][0]
    assert scene["audio_rms"] is None and scene["audio_peak"] is None
    assert run("scenes quiet.mp4")["scenes"][0]["audio_rms"] == 0.0


@case
def a_plan_of_another_time_is_refused(run):
    run("proxy a.mp4 -o o.mp4 --plan p.json")
    plan = json.loads((run.at / "p.json").read_text())
    assert plan["plan_version"] == 2 and plan["made_by"].startswith("5."), plan
    run("render p.json")
    (run.at / "old.json").write_text(json.dumps(dict(plan, plan_version=1)))
    said = run("render old.json", fails=1)["error"]
    assert "make a new plan" in said["message"] and "ffmpeg-skill proxy a.mp4" in said["hint"], said


@case
def a_project_says_once_where_it_goes(run):
    def render(name, project, **more):
        (run.at / name).write_text(json.dumps(project))
        return run(f"render {name}", **more)
    clip = [{"src": "a.mp4"}]
    doc = render("p1.json", {"output": "p1.mp4", "platform": "x", "clips": clip})
    assert "export" in doc["stages"] and doc["check"]["platform"] == "x" and doc["check"]["ok"], doc.get("check")
    assert doc["probe"]["video"]["width"] == 1280
    # what 4.x wrote
    old = render("p2.json", {"template": "x", "output": "p2.mp4", "clips": clip, "export": {"preset": "x"}, "check": {"platform": "x"}})
    assert old["check"]["platform"] == "x"
    for project, word in ((dict(platform="yutube"), "youtube"), (dict(export={"crf": 20}), "platform"),
                          (dict(captions={"text": "a.txt", "srt": "s.srt"}), "one file"),
                          (dict(overlays=[{"text": "x", "logo": "l.png"}]), "one of"),
                          (dict(frame={"aspect": "1:1"}, fit={"aspect": "9:16"}), "frame.aspect")):
        said = render("bad.json", dict(output="o.mp4", clips=clip, **project), fails=1)["error"]["message"]
        assert word in said, (project, said)
    render("p3.json", {"output": "p3.mp4", "clips": clip, "fit": {"aspect": "1:1", "fit": "crop"}})
    assert "preview" not in run("render p3.json --overwrite") and run("render p3.json --overwrite --fast")["preview"] is True


@case
def options_that_do_nothing_are_taken_and_not_shown(run):
    run("cut a.mp4 -o o.mp4 --end 2 --keep-hevc --edit-list")
    run("export a.mp4 -o o.mp4 --preset h265 --allow-long --normalize", fails=1)  # --normalize still needs a place
    for tool, words in (("cut", ("--keep-hevc", "--edit-list")), ("export", ("--allow-long", "--normalize,")), ("redact", ("--rect",)),
                        ("audio", ("--denoise-strength", "--fast")), ("freeze", ("--mode",)), ("caption", ("--wrap",))):
        shown = subprocess.run([str(run.program), tool, "--help"], capture_output=True, text=True, encoding="utf-8").stdout
        for w in words:
            assert w not in shown, (tool, w)
    assert "preview" not in run("audio a.mp4 -o o.mp4 --gain -3 --fast")
    assert run("fit a.mp4 -o o.mp4 --width 160 --fast")["preview"] is True


@case
def a_logo_is_named_as_in_edit(run):
    """`--logo` alone is the brand's, and a picture after it is the one to use."""
    run.make("-f lavfi -i color=red:s=40x20 -frames:v 1", "logo.png")
    for words in ("--logo logo.png", "--logo=logo.png"):
        d = run(f"overlay a.mp4 {words} -o o.mp4")
        assert any("logo.png" in c for c in d["commands"]), d["commands"]
    assert "brand.json" in run("overlay a.mp4 --logo -o o.mp4", fails=1)["error"]["message"]


@case
def a_wrong_call_says_what_is_wrong_and_what_to_write(run):
    """Every command the same way; the single tools answered as argparse does, `usage: cut [-h] ...` first."""
    for words, said, hint in (
            ("cut --no-overwrite", "cut needs a file", "ffmpeg-skill cut INPUT -o OUTPUT"),
            ("sync a.mp4 --no-overwrite", "sync needs a second file", "ffmpeg-skill sync REFERENCE SECOND"),
            ("cut a.mp4 --strat 1 -o o.mp4", "cut has no --strat; did you mean --start?", "try: ffmpeg-skill cut a.mp4 --start 1 -o o.mp4"),
            ("cut a.mp4 --nonsense 3 -o o.mp4", "cut has no --nonsense", "ffmpeg-skill cut --help lists what it takes"),
            ("cut a.mp4 b.mp4 --start 1 -o o.mp4", "cut does not take b.mp4", "ffmpeg-skill cut --help"),
            ("tools --nonsense --no-overwrite", "tools has no --nonsense", "--json"),
            ("mcp --nonsense --no-overwrite", "mcp has no --nonsense", "--tools"),
            ("ctu a.mp4", 'there is no tool "ctu"; did you mean cut?', "ffmpeg-skill alone"),
            ("make long a.mp4", 'make has no job "long"', "make short"),
            ("setup speach --no-overwrite", 'setup does not know "speach"', "setup speech")):
        e = run(words, fails=2)["error"]
        assert e["message"] == said and hint in e["hint"], (words, e)
        assert run.said.splitlines()[0] == f"error: {said}" and "usage:" not in run.said, run.said


@case
def words_need_a_model_and_a_dry_run_says_so_too(run):
    """4.x's dry run promised captions that the real run then could not write."""
    none = {"FFMPEG_SKILL_MODELS": str(run.at / "no models")}
    for words in ("caption a.mp4 --transcribe -o o.mp4", "edit a.mp4 --captions auto -o o.mp4"):
        for dry in ("", " --dry-run"):
            assert "setup speech" in run(words + dry, fails=1, env=none)["error"]["hint"], words + dry


@case
def another_program_can_do_the_listening(run):
    """Whatever it is, its transcript is read and the rest is the same; nothing is fetched for it."""
    (run.at / "hears.py").write_text("""import json, sys, wave
w = wave.open(sys.argv[1]); assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (16000, 1, 2)
said = [("Hello", 0.2, 0.6), ("there,", 0.7, 1.1), ("um,", 1.3, 1.8), ("friends.", 2.0, 2.6)]
doc = {"language": sys.argv[2] if sys.argv[2] != "auto" else "english", "words": [{"word": t, "start": a, "end": b} for t, a, b in said]}
print("loading ...")
print(json.dumps(doc))
""")
    line = f'"{sys.executable}" hears.py {{wav}} {{language:auto}}'
    env = {"FFMPEG_SKILL_LISTENER": line, "FFMPEG_SKILL_MODELS": str(run.at / "no models"), "FFMPEG_SKILL_CACHE": "off"}
    run("caption a.mp4 --transcribe --write-srt heard.srt -o o.mp4", env=env)
    assert "Hello there" in " ".join((run.at / "heard.srt").read_text().split()), (run.at / "heard.srt").read_text()
    said = run("edit a.mp4 --captions auto -o o.mp4", env=env)
    assert "hears" in json.dumps(said), said
    for wrong, why in (("no-such-listener {wav}", "is not on this machine"), (f'"{sys.executable}" hears.py', "where the sound goes")):
        for dry in ("", " --dry-run"):
            e = run("edit a.mp4 --captions auto -o o.mp4" + dry, fails=1, env=dict(env, FFMPEG_SKILL_LISTENER=wrong))["error"]
            assert why in e["message"], e
    e = run("edit a.mp4 --captions auto -o o.mp4", fails=1, env=dict(env, FFMPEG_SKILL_LISTENER=f'"{sys.executable}" -c "raise SystemExit(3)" {{wav}}'))["error"]
    assert "ended with 3" in e["message"], e


@case
def what_was_seen_is_kept_for_its_owner_or_not_at_all(run):
    kept, call = run.at / "kept", "edit a.mp4 --frame 9:16 -o o.mp4"
    run(call, env={"FFMPEG_SKILL_CACHE": str(kept)})
    assert list(kept.iterdir()) and (os.name == "nt" or not kept.stat().st_mode & 0o077)
    run(call, env={"FFMPEG_SKILL_CACHE": "off"})
    assert not (run.at / "off").exists()


@case
def what_is_recorded_is_counted(run):
    """Off unless asked for; the counts name no folder."""
    off = run("doctor --usage --no-overwrite")
    assert off["enabled"] is False and off["records"] == 0 and "FFMPEG_SKILL_USAGE_LOG" in off["how"], off
    on = {"FFMPEG_SKILL_USAGE_LOG": str(run.at / "used.jsonl")}
    run("cut a.mp4 --start 1 -o o.mp4", env=on)
    run("cut nothing.mp4 --start 1 -o o.mp4", fails=1, env=on)
    d = run("doctor --usage --no-overwrite", env=on)
    assert d["runs"]["cut"] == {"completed": 1, "failed": 1} and d["failures"] == {"cut input -": 1}, d
    assert str(run.at) not in json.dumps(d) and "used.jsonl" in run.said


@case
def a_value_below_zero_is_a_value(run):
    """To 4.x's parser -30dB and -10,-20 were options nobody knows; they need no equals sign now."""
    run("silence a.mp4 --threshold -30dB -o o.mp4 --dry-run")
    placed = run("overlay a.mp4 --text Hi --position -10,-20 -o o.mp4 --dry-run")["commands"][0]
    assert "main_w-text_w-10" in placed and "main_h-text_h-20" in placed, placed
    for words, said in (("silence a.mp4 -o o.mp4 --threshold -1e7", "--threshold -1e+07 is outside"),
                        ("loudness a.mp4 --versions -100/-1", "LUFS must be -70..-5"),
                        ("look a.mp4 -o o.png --tiles -1x3", "--tiles must look like 4x3")):
        assert said in run(words, fails=1)["error"]["message"], words


@case
def a_colour_is_a_name_or_its_digits(run):
    """Everywhere letters are drawn, and in brand files; 4.x took six digits there."""
    (run.at / "c.txt").write_text("0-1 Hello\n")
    for colour, digits in (("yellow", "0AD6FF"), ("#fd2", "22DDFF"), ("0xFFD200", "00D2FF"), ("navy", "800000")):
        c = run(f"caption a.mp4 --text c.txt --color {colour} -o o.mp4 --dry-run")["commands"][0]
        assert f"&H00{digits}" in c, c
    run("graphics a.mp4 --template title --title Hi --primary orange --text-color 'dark blue' -o o.mp4 --dry-run")
    (run.at / "b.json").write_text('{"caption": {"color": "gold"}}')
    run("caption a.mp4 --text c.txt --brand b.json --write-ass x.ass -o o.mp4")
    assert "&H0000D7FF" in (run.at / "x.ass").read_text()
    (run.at / "b.json").write_text('{"safe_margin": "abc"}')  # 4.x: a traceback
    assert "must be a number" in run("graphics a.mp4 --template title --title Hi --brand b.json -o o.mp4", fails=1)["error"]["message"]
    assert "did you mean yellow?" in run("caption a.mp4 --text c.txt --color yelow -o o.mp4", fails=1)["error"]["message"]
    assert "such as gray" in run("overlay a.mp4 --text Hi --font-color grey -o o.mp4", fails=1)["error"]["message"]


@case
def a_size_is_said_once_and_as_shown(run):
    """Pixels that are not square, and a phone clip's turn: the size a player shows, with the stored one."""
    run.make("-f lavfi -i testsrc2=s=352x240:r=25:d=1 -vf setsar=10/11 -c:v libx264 -preset ultrafast -pix_fmt yuv420p", "wide.mp4")
    d = run("pad wide.mp4 -o o.mp4 --end 0.2")
    assert "320x240 (stored 352x240)" in d["wrote"], d["wrote"]
    assert "320x240 (stored 352x240)" in run.said, run.said
    assert "stored" not in run("pad a.mp4 -o o.mp4 --end 0.2")["wrote"]


@case
def every_tool_can_be_read_by_a_program(run):
    d = json.loads(subprocess.run([str(run.program), "tools", "--json"], capture_output=True, text=True, encoding="utf-8").stdout)
    tools = {t["name"]: t for t in d["tools"]}
    assert len(tools) == 42 and all(t["about"] and t["call"].startswith(f"ffmpeg-skill {n} ") for n, t in tools.items()), list(tools)
    of = {o["names"][0]: o for o in tools["cut"]["options"]}
    assert of["--start"]["takes"] == "time" and of["--accurate"]["takes"] == "nothing" and "--keep-hevc" not in of, of["--start"]
    assert all(o["help"] for t in tools.values() for o in t["options"] if o["names"][0] not in ("--help",)), \
        [(n, o["names"]) for n, t in tools.items() for o in t["options"] if not o["help"]]


@case
def a_batch_answers_what_it_cannot_do(run):
    """4.x met these with a traceback; and a batch in a hurry says which files are rough."""
    (run.at / "bin1").mkdir()
    shutil.copy(run.at / "b.mp4", run.at / "bin1" / "b.mp4")
    (run.at / "taken").write_text("x")
    recipe = lambda **r: (run.at / "r1.json").write_text(json.dumps(r))  # noqa: E731
    step = ["fit.py", "{in}", "-o", "{out}", "--width", "160"]
    recipe(steps=[step])
    assert "a file has that name" in run("batch bin1 --recipe r1.json --work taken", fails=1)["error"]["message"]
    recipe(steps=[step], glob=".")
    assert "names no file" in run("batch bin1 --recipe r1.json", fails=1)["error"]["message"]
    for clips in (None, 3, "abc", ["x"], [None]):
        (run.at / "p1.json").write_text(json.dumps({"clips": clips, "output": "x.mp4"}))
        recipe(project="p1.json")
        d = run("batch bin1 --recipe r1.json", fails=1)
        assert "clips" in json.dumps(d) and "INTERNAL" not in json.dumps(d), (clips, d)
    (run.at / "r1.json").write_text('{"steps": [["fit.py", "{in}", "-o", "{out}", NaN]]}')  # Python reads that, JSON has no such word
    assert "no JSON value" in run("batch bin1 --recipe r1.json", fails=1)["error"]["message"]
    (run.at / "away").mkdir()
    (run.at / "away" / "p1.json").write_text('{"clips": [{}], "output": "x.mp4"}')
    recipe(project=str(run.at / "away" / "p1.json"))
    (run.at / "tmp").mkdir()  # the folder for temporary files may always be read
    roots = {"FFMPEG_SKILL_ROOTS": os.pathsep.join(map(str, (run.at / "bin1", run.at / "r1.json"))), "TMPDIR": str(run.at / "tmp")}
    d = run("batch bin1 --recipe r1.json", fails=1, env=roots)  # one document, and it says why
    assert "outside the directories" in d["results"][0]["error"]["message"], d["results"]
    recipe(steps=[step])
    d = run("batch bin1 --recipe r1.json --fast")
    assert d["preview"] is True and d["results"][0]["preview"] is True, d
    assert "preview" not in run("batch bin1 --recipe r1.json")
    # a file of the processor is not served to a call that asks for the graphics chip, nor one house's to another
    assert run("batch bin1 --recipe r1.json")["results"][0].get("cached") is True
    d = run("batch bin1 --recipe r1.json --hw")
    assert not d["results"][0].get("cached") and d["hw"]["requested"] is True and "hw" in d["results"][0], d
    assert not run("batch bin1 --recipe r1.json", env={"FFMPEG_SKILL_ENCODE": "quality=30"})["results"][0].get("cached")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", type=Path, required=True)
    ap.add_argument("--only", default="")
    args = ap.parse_args()
    at = Path(tempfile.mkdtemp(prefix="ffskill-changed-"))
    failed = 0
    run = Box(args.program.resolve(), at.resolve())
    for f in CASES:
        name = f.__name__.replace("_", " ")
        if args.only not in name:
            continue
        try:
            f(run)
            print(f"ok    {name}")
        except AssertionError as e:
            failed += 1
            print(f"FAIL  {name}\n      " + str(e)[:1500].replace("\n", "\n      "))
    shutil.rmtree(at, ignore_errors=True)
    print(f"{len(CASES) - failed} of {len(CASES)} hold")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
