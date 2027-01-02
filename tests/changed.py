#!/usr/bin/env python3
"""What 5.0 does its own way, run by itself: the new forms, and what an old one is answered with.
docs/changes-5.0.md lists them for a reader.

    python3 tests/changed.py --program target/release/ffmpeg-skill [--only WORD]
"""
import argparse
import contextlib
import hashlib
import itertools
import json
import os
import platform
import queue
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import traceback
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

CASES = []


def case(f):
    CASES.append(f)
    return f


LONGEST = 300  # seconds: no call of a case needs half of that on the slowest of the machines


def started_by(pid):
    """What a program that does not end has started and waits for, one line each."""
    ask = (["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | % { '{0} {1} {2}' -f $_.ProcessId, $_.ParentProcessId, $_.CommandLine }"]
           if os.name == "nt" else ["ps", "-eo", "pid=,ppid=,args="])
    try:
        said = subprocess.run(ask, capture_output=True, text=True, errors="replace", timeout=60).stdout
    except (OSError, subprocess.TimeoutExpired) as e:
        return [f"(nobody could say: {e})"]
    lines = [line.split(None, 2) for line in said.splitlines() if len(line.split(None, 2)) == 3]
    its, found = {str(pid)}, []
    for _ in range(4):
        for of in lines:
            if of[1] in its and of[0] not in its:
                its.add(of[0])
                found.append(" ".join(of)[:400])
    return found


def ended(argv, at, stdin=None, **more):
    """Run it to its end. One that does not end is a case that fails, with what it waited for, and not a job that is stopped an hour later."""
    p = subprocess.Popen(argv, cwd=at, stdin=None if stdin is None else subprocess.PIPE, **more)
    try:
        out, err = p.communicate(stdin, timeout=LONGEST)
    except subprocess.TimeoutExpired:
        waits = started_by(p.pid)
        if os.name == "nt":
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(p.pid)], capture_output=True)
        p.kill()
        raise AssertionError(f"{shlex.join(map(str, argv))[:500]}: not over after {LONGEST} s; exit {p.poll()}; started by it:\n" + "\n".join(waits)) from None
    return subprocess.CompletedProcess(argv, p.returncode, out, err)


def soon(what, holds):
    """Wait for what another program does by itself. A call alone takes seconds where a program is translated while it runs (Rosetta)."""
    end = time.time() + 120
    while not holds():
        assert time.time() < end, f"{what}: not so after two minutes"
        time.sleep(.2)


@contextlib.contextmanager
def page_of(run, film):
    """The review page of `film`, with a way to ask it. A wait for it that has no end is a case that fails, as in ended()."""
    from urllib.request import Request, urlopen
    page = subprocess.Popen([run.program, "review", film, "--no-open"], cwd=run.at, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT)
    why, started = [], []

    def stop(reason):
        why.append(reason)
        started.extend(started_by(page.pid))
        if os.name == "nt":
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(page.pid)], capture_output=True)
        else:  # the clip it makes is a program of its own, and would go on
            for line in started:
                with contextlib.suppress(ValueError, OSError):
                    os.kill(int(line.split()[0]), signal.SIGKILL)
        page.kill()

    late = threading.Timer(LONGEST, stop, [f"not over after {LONGEST} s"])
    late.start()
    try:
        try:
            address = next((m.group() for m in (re.search(r"http://\S+", line) for line in page.stdout) if m), None)
            assert address, f"review {film}: no address"
            yield lambda path, body=None: json.loads(urlopen(Request(address + path, data=body), timeout=60).read())
        except OSError as e:
            if not why:
                stop(f"no answer: {e}")
            raise
        finally:
            page.terminate()
            page.wait()
    finally:
        late.cancel()
        late.join()
        assert not why, f"review {film}: {why[0]}; started by it:\n" + "\n".join(started or ["(nothing)"])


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
        # the other two ways of FFmpeg 9.1 to encode AAC can go on for ever, as at 16 kHz where sound follows a silence
        args = args.replace("-c:a aac", "-c:a aac -aac_coder fast")
        ended(["ffmpeg", "-v", "error", "-y", *shlex.split(args), name], self.at).check_returncode()

    def __call__(self, words, fails=0, json_=True, env=None, stdin=""):
        """Run it; the document (or the text), after the exit code is as it should be."""
        argv = shlex.split(words) if isinstance(words, str) else list(words)
        more = (["--json"] if json_ else []) + ([] if "--no-overwrite" in argv else ["--overwrite"])
        p = ended([str(self.program), *[a for a in argv if a != "--no-overwrite"], *more], self.at, stdin, stdout=subprocess.PIPE,
                  stderr=subprocess.PIPE, text=True, encoding="utf-8", env=dict(os.environ, **(env or {})))
        assert fails is None or p.returncode == fails, f"{shlex.join(argv)}: exit {p.returncode}, not {fails}\n{p.stdout[-600:]}\n{p.stderr[-600:]}"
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
def chapters_go_with_the_sound_of_a_file_whose_picture_starts_late(run):
    # The sound moves by a part of a frame there. A hold at the end left the chapters behind.
    (run.at / "chapters.txt").write_text(";FFMETADATA1\n" + "".join(
        f"[CHAPTER]\nTIMEBASE=1/1000\nSTART={a}\nEND={b}\ntitle={a}\n" for a, b in ((0, 1000), (1000, 3500))))
    run.make("-f lavfi -i testsrc2=s=128x72:r=25:d=3 -c:v libx264", "picture.mp4")
    run.make("-f lavfi -i sine=r=48000:d=3.5 -c:a pcm_s16le", "tone.wav")
    run.make("-itsoffset 0.53 -i picture.mp4 -i tone.wav -i chapters.txt -map 0:v -map 1:a -map_chapters 2 "
             "-c:v copy -c:a aac", "chaptered.mp4")
    for where in ("", "--mode extend", "--at 2"):
        run(f"freeze chaptered.mp4 {where} --hold 1 -o held.mp4")
        found = json.loads(subprocess.check_output(
            ["ffprobe", "-v", "error", "-show_chapters", "-of", "json", "held.mp4"], cwd=run.at))["chapters"]
        assert len(found) == 2 and abs(float(found[1]["start_time"]) - 1.03) < .002, (where, found)


@case
def preserve_early_and_late_audio_across_freeze_and_reverse(run):
    # The only sound is a marker outside the picture's time span.
    import array
    import math
    for early in (True, False):
        inp = "skew.mp4"
        delay = "" if early else "-itsoffset 1 "
        video = "-itsoffset 1 " if early else ""
        at = 0 if early else 2.5
        run.make("-f lavfi -i testsrc2=s=128x72:r=25:d=3 -c:v libx264","picture.mp4")
        run.make("-f lavfi -i sine=r=48000:f=440:d=3 "
                 f"-af volume=eval=frame:volume=between(t\\\\,{at}\\\\,{at+.5}) "
                 "-c:a pcm_s16le", "marker.wav")
        run.make(f"{video}-i picture.mp4 {delay}-i marker.wav -map 0:v -map 1:a -c:v copy -c:a aac",inp)

        def audible(path):
            data = subprocess.check_output(["ffmpeg","-v","error","-i",path,"-map","0:a:0",
                "-af","aresample=async=1:first_pts=0","-ar","48000","-ac","1","-f","f32le","-"],cwd=run.at)
            values = array.array("f",data)
            if sys.byteorder == "big":
                values.byteswap()
            peaks = [i for i,v in enumerate(values) if abs(v)>.04]
            assert peaks, (path,early,"lost the marker")
            return peaks[0]/48000, (peaks[-1]+1)/48000

        # AAC end padding differs between muxers (e.g. 4.008 s in FFmpeg 9.1).
        # Measure the INPUT before editing: the final partial frame must be kept.
        source_length = float(subprocess.check_output(["ffprobe","-v","error","-show_entries",
                              "format=duration","-of","csv=p=0",inp],cwd=run.at))
        assert abs(source_length-4)<.025,source_length
        span = math.ceil(source_length*25)/25
        a,b = audible(inp)
        for kind,opts,shift in [("reverse","",None),("freeze","--at 1.5",0 if early else .4),
                                ("freeze","--at 0",.4),("freeze","--mode extend",0)]:
            flags = opts+" --hold 0.4" if kind=="freeze" else ""
            doc = run(f"{kind} {inp} {flags} -o marker.mp4")
            assert doc["verified"] is True, doc
            actual = audible("marker.mp4")
            wanted = (span-b,span-a) if shift is None else (a+shift,b+shift)
            assert all(abs(x-y)<.03 for x,y in zip(actual,wanted)), (early,kind,opts,actual,wanted)
            streams = json.loads(subprocess.check_output(["ffprobe","-v","error","-show_entries",
                "stream=duration,codec_type","-of","json","marker.mp4"],cwd=run.at))["streams"]
            assert sorted(s["codec_type"] for s in streams)==["audio","video"]
            length = span if shift is None else span+.4
            assert all(abs(float(s["duration"])-length)<.025 for s in streams), (kind,opts,streams)

        # Exported project time includes the held picture, even while speech
        # continues on the original clock. Exercise a word crossing that edge.
        for kind,params in [("REVERSE",{}),("FREEZE",{"hold":.4}),("FREEZE",{"at":1.5,"hold":.4})]:
            name = f"{kind}-{early}-{len(params)}.mp4"
            op = dict(id="take",type=kind,input="a",params=params)
            project = dict(id="demo",sources=[dict(id="a",path=inp)],operations=[op],
                           outputs=[dict(id="film",path=name,operation="take")])
            edge=1 if early else 3
            cue=dict(start=edge-.1,end=edge+.1,text="test")
            request={"schema":"video-editing/request@1","project":project,
                     "timing":{"a":{"words":[cue],"subtitles":[cue]}}}
            output=run(["video-editing/run","-","--no-overwrite"],stdin=json.dumps(request))["result"]["outputs"][0]
            timeline=output["timeline"]
            assert float(timeline["duration"]["seconds"]) == round(span if kind=="REVERSE" else span+.4,6),timeline
            segments=timeline["tracks"][0]["segments"]
            moving=[v for v in segments if v["speed"]!="0/1"]
            assert min(float(v["source_range"]["start"]["seconds"]) for v in moving)==(1 if early else 0),timeline
            assert max(float(v["source_range"]["end"]["seconds"]) for v in moving)==(4 if early else 3),timeline
            expected=span-edge if kind=="REVERSE" else edge+(.4 if not early and "at" in params else 0)
            for key in ("words","subtitles"):
                projected=output["timing"][key]
                assert len(projected)==1 and abs(projected[0]["start"]-(expected-.1))<1e-6,projected
                assert abs(projected[0]["end"]-(expected+.1))<1e-6,projected

    # FFmpeg stores an absolute end in Matroska with a positive origin.
    run.make("-i skew.mp4 -c copy -output_ts_offset 5","positive.mkv")
    for op,length in [("reverse positive.mkv",4),("freeze positive.mkv --hold 0.4",4.4)]:
        run(op+" -o relative.mp4")
        measured=float(subprocess.check_output(["ffprobe","-v","error","-show_entries",
                         "format=duration","-of","csv=p=0","relative.mp4"],cwd=run.at))
        assert abs(measured-length)<.06,(op,measured)

    # Chapters stay in the film, whether they count from the file's clock or from its first moment.
    for name,base in [("clock.mkv",5),("moment.mkv",0)]:
        (run.at/"marks.txt").write_text(";FFMETADATA1\n"+"".join(
            f"[CHAPTER]\nTIMEBASE=1/1\nSTART={base+x}\nEND={base+x+2}\ntitle={t}\n" for x,t in [(0,"A"),(2,"B")]))
        run.make("-i positive.mkv -copyts -i marks.txt -map 0 -map_metadata 1 -map_chapters 1 -c copy",name)
        for op,wanted in [("reverse",[(0,2),(2,4)]),("freeze --at 1 --hold 0.4",[(0,2.4),(2.4,4.4)])]:
            tool,*more=op.split()
            run([tool,name,*more,"-o","marks.mp4"])
            got=json.loads(subprocess.check_output(["ffprobe","-v","error","-show_chapters","-of","json",
                "marks.mp4"],cwd=run.at))["chapters"]
            got=[(float(c["start_time"]),float(c["end_time"])) for c in got]
            assert len(got)==2 and all(abs(x-y)<.06 for g,w in zip(got,wanted) for x,y in zip(g,w)),(name,op,got)


@case
def preserve_every_frame_behind_the_aac_lead(run):
    # AAC's 21 ms are half a frame at 24 fps, and Matroska writes whole milliseconds.
    for rate,delay in (("24",0),("24000/1001",0),("24",.5)):
        run.make(f"-itsoffset {delay} -f lavfi -i testsrc2=s=160x90:r={rate}:d=4 -f lavfi -i sine=r=48000:d=4 "
                 "-c:v libx264 -crf 10 -c:a aac","lead.mkv")
        for op in ("reverse lead.mkv","freeze lead.mkv --at 2 --hold 0.5"):
            run(op+" -o lead.mp4")
            said=subprocess.run(["ffmpeg","-i","lead.mp4","-vf","mpdecimate=hi=192:lo=128:frac=0.05","-an",
                                 "-f","null","-"],cwd=run.at,capture_output=True,text=True,check=True).stderr
            kept=int(re.findall(r"frame=\s*(\d+)",said)[-1])
            assert kept>=95,(rate,op,kept)


@case
def a_cut_that_fails_leaves_the_file_that_was_there(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=4 -f lavfi -i sine=d=4 -c:v libx264 -c:a aac","plain.mp4")
    (run.at/"one.srt").write_text("1\n00:00:01,000 --> 00:00:02,000\nhi\n")
    run.make("-i plain.mp4 -i one.srt -map 0 -map 1 -c copy -c:s mov_text","titled.mp4")
    delivery=run.at/"delivery.mp4"
    delivery.write_bytes((run.at/"plain.mp4").read_bytes())
    before=delivery.read_bytes()
    cut=["-o","delivery.mp4","--overwrite","--cut-params",json.dumps({"keep":[{"start":1,"end":3}]})]
    failed=run(["cut","titled.mp4",*cut],fails=1)
    assert failed["error"]["kind"]=="verification" and "notes" not in failed,failed
    assert delivery.read_bytes()==before,"the file that was there is gone"
    done=run(["cut","plain.mp4",*cut])
    assert done["output"]=="delivery.mp4" and done["probe"]["duration"]==2 and delivery.read_bytes()!=before,done
    assert not list(run.at.glob(".delivery*")),"a file was left beside it"


@case
def the_picture_lasts_as_long_as_the_sound(run):
    def lasts(path):
        return float(subprocess.check_output(["ffprobe","-v","error","-select_streams","v","-show_entries",
                                              "stream=duration","-of","csv=p=0",path],cwd=run.at,text=True))
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=2 -f lavfi -i sine=d=6 -c:v libx264 -c:a aac","tail.mp4")
    run.make("-i tail.mp4 -c copy","tail.mkv") # which does not say how long its picture is
    for name in ("tail.mp4","tail.mkv"):
        assert run(f"edit {name} --title Hi -o tail_out.mp4 --overwrite")["passed"],name
        assert abs(lasts("tail_out.mp4")-6)<.1,(name,lasts("tail_out.mp4"))
        # and in a project that takes a part out: the word after the picture is still in the film
        words=[dict(text=t,start=a,end=a+.3) for t,a in (("one",.1),("late",4.))]
        params=dict(segments=[dict(label="x",start=.52,end=1.)],rules=dict(x="cut"))
        project=dict(id="tail",sources=[dict(id="a",path=name)],
                     operations=[dict(id="o",type="CONDENSE",input="a",params=params)],
                     outputs=[dict(id="film",path="tail_cut.mp4",operation="o")])
        (run.at/"tail_cut.mp4").unlink(missing_ok=True)
        made=run(["video-editing/run","-","--no-overwrite"],
                 stdin=json.dumps({"schema":"video-editing/request@1","project":project,
                                   "timing":dict(a=dict(words=words))}))["result"]["outputs"][0]
        assert abs(lasts("tail_cut.mp4")-5.52)<.1,(name,lasts("tail_cut.mp4"))
        assert "late" in json.dumps(made),(name,made)


@case
def an_edit_from_before_a_late_picture_stays_in_step(run):
    # The picture begins 1.6 s into the file, and a beep and a flash come together at 2 s.
    from array import array
    run.make("-f lavfi -i \"color=black:s=160x90:r=25:d=3,geq=lum='if(gte(T,.399)*lt(T,.6),235,16)':cb=128:cr=128\" "
             "-c:v libx264 -crf 12","flash.mp4")
    run.make("-itsoffset 1.6 -i flash.mp4 -f lavfi -i \"aevalsrc=exprs='if(gte(t,2)*lt(t,2.2),.7*sin(2*PI*1000*t),0)'"
             ":s=48000:d=4.6\" -map 0:v -map 1:a -c:v copy -c:a pcm_s16le","late16.mov")
    for start in (.4,.8,1.2):
        run(f"edit late16.mov --from {start} --to 3 -o step.mp4 --overwrite")
        said=subprocess.check_output(["ffmpeg","-v","error","-i","step.mp4","-map","0:v","-vf",
            "signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-","-f","null","-"],cwd=run.at,text=True)
        lit=[float(t) for t,y in re.findall(r"pts_time:(\S+)\n.*YAVG=(\S+)",said) if float(y)>120]
        data=array("f",subprocess.check_output(["ffmpeg","-v","error","-i","step.mp4","-map","0:a","-af",
            "aresample=48000:async=1:first_pts=0","-ac","1","-f","f32le","-"],cwd=run.at))
        if sys.byteorder=="big":
            data.byteswap()
        beep=next(i for i,v in enumerate(data) if abs(v)>.2)/48000
        assert abs(beep-(2-start))<.03 and abs(lit[0]-(2-start))<.045,(start,beep,lit[0])


@case
def an_edit_keeps_every_frame_behind_the_aac_lead(run):
    # half a frame at 24 fps, as in every Matroska file with AAC: 80 of 120 pictures were left
    run.make("-f lavfi -i testsrc2=s=160x90:r=24:d=5 -f lavfi -i sine=r=48000:d=5 "
             "-c:v libx264 -crf 10 -c:a aac","lead24.mkv")
    run("edit lead24.mkv --frame 1:1 -o lead24.mp4")
    said=subprocess.run(["ffmpeg","-i","lead24.mp4","-vf","mpdecimate=hi=192:lo=128:frac=0.05","-an","-f","null","-"],
                        cwd=run.at,capture_output=True,text=True,check=True).stderr
    kept=int(re.findall(r"frame=\s*(\d+)",said)[-1])
    assert kept>=119,kept


@case
def condensed_ranges_lie_on_the_frames(run):
    # Eleven ranges between two frames each: every part was rounded up, so pictures came twice and the
    # timeline was a third of a second shorter than the film.
    run.make("-f lavfi -i \"color=black:s=160x90:r=25:d=4,geq=lum='25+2*N':cb=128:cr=128\" "
             "-f lavfi -i sine=r=48000:d=4 -c:v libx264 -crf 0 -pix_fmt yuv420p -c:a aac","counted.mp4")
    segments=[{"label":"x","start":round(i*.33+.11,3),"end":round(i*.33+.22,3)} for i in range(11)]
    for rule in ("cut",{"speed":2}):
        project=dict(id="demo",sources=[dict(id="a",path="counted.mp4")],
                     operations=[dict(id="o",type="CONDENSE",input="a",params=dict(segments=segments,rules=dict(x=rule)))],
                     outputs=[dict(id="film",path="condensed.mp4",operation="o")])
        (run.at/"condensed.mp4").unlink(missing_ok=True)
        made=run(["video-editing/run","-","--no-overwrite"],
                 stdin=json.dumps({"schema":"video-editing/request@1","project":project}))["result"]
        shown=measured_frames(run,"condensed.mp4")
        long=float(made["outputs"][0]["timeline"]["duration"]["seconds"])
        assert abs(long-len(shown)/25)<.001,(rule,long,len(shown)/25)
        if rule=="cut":
            assert len(set(shown))==len(shown),("a picture comes twice",shown)
    # a zoom that falls between two frames is not said to be done
    zoom=dict(start=.51,end=.53,scale=1.5,subject=dict(x=20,y=20,width=80,height=45))
    project["operations"]=[dict(id="o",type="PUNCH_IN",input="a",params=zoom)]
    (run.at/"condensed.mp4").unlink()
    refused=run(["video-editing/run","-","--no-overwrite"],fails=2,
                stdin=json.dumps({"schema":"video-editing/request@1","project":project}))
    assert "shorter than one frame" in refused["error"]["message"],refused


@case
def preserve_the_sync_of_an_ordinary_file(run):
    # A flash and a beep each second. AAC's 21 ms before the picture are silence, no gap to fill.
    import array
    for name,delay in (("sync.mkv",0),("sync.ts",0),("late.mkv",.5)):
        run.make(f"-itsoffset {delay} -f lavfi -i \"color=black:s=160x90:r=25:d=4,"
                 "geq=lum='if(gte(T,.96)*lt(mod(T+.001,1),.04),235,16)':cb=128:cr=128\" "
                 "-f lavfi -i \"aevalsrc=exprs='if(gte(t,.9)*lt(mod(t,1),.05),.7*sin(2*PI*1000*t),0)':s=48000:d=4\" "
                 "-c:v libx264 -crf 12 -c:a aac",name)

        def apart(path):
            said=subprocess.check_output(["ffmpeg","-v","error","-copyts","-i",path,"-map","0:v","-vf",
                "signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-","-f","null","-"],cwd=run.at,text=True)
            lit=[float(t) for t,y in re.findall(r"pts_time:(\S+)\n.*YAVG=(\S+)",said) if float(y)>120]
            data=array.array("f",subprocess.check_output(["ffmpeg","-v","error","-copyts","-i",path,"-map","0:a","-af",
                "aresample=48000:async=1:first_pts=0","-ac","1","-f","f32le","-"],cwd=run.at))
            if sys.byteorder=="big":
                data.byteswap()
            loud=[i/48000 for i,v in enumerate(data) if abs(v)>.2]
            beeps=[t for i,t in enumerate(loud) if not i or t-loud[i-1]>.1]
            return min((b-lit[0] for b in beeps),key=abs),len(lit)

        before,flashes=apart(name)
        out="synced"+Path(name).suffix
        # away from the flashes: 2.5 is halfway between two pictures of late.mkv, one of them lit
        run(f"freeze {name} -o {out} --at 2.25 --hold 1")
        after,kept=apart(out)
        assert abs(after-before)<.006 and kept==flashes,(name,before,after,flashes,kept)
    # ... and a project that knows the words says how long such a film is
    for op,params in (("REVERSE",{}),("FREEZE",dict(at=1,hold=1))):
        for name in ("sync.ts","sync.mkv"):
            project=dict(id="ts",sources=[dict(id="a",path=name)],
                         operations=[dict(id="o",type=op,input="a",params=params)],
                         outputs=[dict(id="film",path="timed.mp4",operation="o")])
            (run.at/"timed.mp4").unlink(missing_ok=True)
            made=run(["video-editing/run","-","--no-overwrite"],
                     stdin=json.dumps({"schema":"video-editing/request@1","project":project,
                                       "timing":dict(a=dict(words=[dict(text="one",start=1.2,end=1.5)]))}))["result"]["outputs"][0]
            film=made["probe"]["video"]["nb_frames"]/25
            assert abs(float(made["timeline"]["duration"]["seconds"])-film)<.001,(op,name,film,made["timeline"])
    # a click at the very start of the sound, before a picture that starts between two frames
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=2 -c:v libx264 -bf 0","silent.mp4")
    run.make("-f lavfi -i \"aevalsrc=exprs='if(lt(t,.01),.7*sin(2*PI*1000*t),0)':s=48000:d=3\" "
             "-itsoffset 0.53 -i silent.mp4 -map 1:v -map 0:a -c:v copy -c:a pcm_s16le","click.mkv")
    for op in ("freeze click.mkv --at 1.5 --hold 1","freeze click.mkv --at 0 --hold 1","reverse click.mkv"):
        run(op+" -o clicked.mkv --overwrite")
        heard=array.array("f",subprocess.check_output(["ffmpeg","-v","error","-i","clicked.mkv","-map","0:a","-ac","1",
                          "-ar","48000","-f","f32le","-"],cwd=run.at))
        if sys.byteorder=="big":
            heard.byteswap()
        long=sum(abs(v)>.05 for v in heard)/48
        assert long>8,(op,long)


@case
def preserve_user_files_on_reinstall(run):
    home = run.at/"isolated-install"
    home.mkdir()
    env = {key:str(home) for key in ("USERPROFILE","HOME","APPDATA","LOCALAPPDATA","XDG_CONFIG_HOME",
                                      "XDG_DATA_HOME","CLAUDE_CONFIG_DIR","CODEX_HOME")}
    cmd = "setup --dir isolated-install/skills --no-ffmpeg --no-overwrite"
    assert run(cmd,env=env)["status"] == "completed"
    folder=home/"skills"/"ffmpeg-skill"
    original=(folder/"SKILL.md").read_bytes()
    notes=folder/"studio-notes.md"
    notes.write_bytes(b"notes")
    other=folder/"other"
    other.mkdir()
    extra=other/"record"
    extra.write_bytes(b"project")
    preview=run(cmd+" --dry-run",env=env)
    run(cmd,env=env)
    assert notes.is_file() and notes.read_bytes()==b"notes" and extra.read_bytes()==b"project"
    assert (folder/"SKILL.md").read_bytes()==original
    assert set(preview["skills"][0]["replace"])=={"SKILL.md","LICENSE"}
    backup=folder.parent/"ffmpeg-skill.tmp-123"/"original"
    backup.mkdir(parents=True)
    (folder/"SKILL.md").rename(backup/"SKILL.md")
    blocked=run(cmd,env=env,fails=1)
    assert "ffmpeg-skill.tmp-123" in json.dumps(blocked) and "restore" in json.dumps(blocked).lower(),blocked
    assert (backup/"SKILL.md").read_bytes()==original and notes.read_bytes()==b"notes"
    (backup/"SKILL.md").rename(folder/"SKILL.md")
    shutil.rmtree(backup.parent)
    # A managed path is now a directory, and must never be removed recursively.
    conflict=folder/"LICENSE"
    conflict.unlink()
    conflict.mkdir()
    (conflict/"file").write_bytes(b"keep")
    run(cmd,env=env,fails=1)
    assert (conflict/"file").read_bytes()==b"keep" and notes.read_bytes()==b"notes"
    assert (folder/"SKILL.md").read_bytes()==original
    # Stopped after both files were in place: the next setup goes on.
    shutil.rmtree(conflict)
    run(cmd,env=env)
    done=folder.parent/"ffmpeg-skill.tmp-124"/"original"
    done.mkdir(parents=True)
    (done/"SKILL.md").write_bytes(b"older")
    run(cmd,env=env)
    assert (done/"SKILL.md").read_bytes()==b"older"
    shutil.rmtree(done.parent)
    # What version 4 left is named and stays.
    (folder/"package.json").write_text('{"name":"ffmpeg-skill","version":"4.40.44"}')
    (folder/"scripts").mkdir()
    (folder/"scripts"/"cut.py").write_text("old")
    doc=run(cmd,env=env)
    assert set(doc["skills"][0]["left_from_version_4"])=={"scripts","package.json"},doc
    assert (folder/"scripts"/"cut.py").is_file()
    # A link gives way to a folder, and what it points to is not touched.
    kept=home/"kept"
    folder.rename(kept)
    try:
        folder.symlink_to(kept,target_is_directory=True)
    except OSError:
        return # Windows without the right to make links
    (kept/"SKILL.md").write_bytes(b"---\nname: ffmpeg-skill\n---\nold")
    assert run(cmd+" --dry-run",env=env)["skills"][0]["replaces_link"] is True and folder.is_symlink()
    run(cmd,env=env)
    assert not folder.is_symlink() and (folder/"SKILL.md").read_bytes()==original
    assert (kept/"SKILL.md").read_bytes().endswith(b"old") and (kept/"studio-notes.md").read_bytes()==b"notes"
    # So does a linked file in it, as a dotfiles manager keeps one.
    (folder/"SKILL.md").unlink()
    (folder/"SKILL.md").symlink_to(kept/"SKILL.md")
    run(cmd,env=env)
    assert not (folder/"SKILL.md").is_symlink() and (folder/"SKILL.md").read_bytes()==original
    assert (kept/"SKILL.md").read_bytes().endswith(b"old")
    assert [p.name for p in folder.parent.iterdir()]==["ffmpeg-skill"]


@case
def preserve_explicit_check_requirements(run):
    for args, missing in [("mute.mp4 --lufs -24 --tp -2",["loudness","true_peak"]),
                          ("one.wav --aspect 16:9 --levels bt709",["aspect","legal_levels"]),
                          ("a.mp4 --lufs -24 --tp -2 --no-loudness",["loudness","true_peak"])]:
        doc=run("check "+args,fails=1)
        assert doc["ok"] is False and doc["failed"]>=len(missing),doc
        for key in missing:
            row=rows(doc)[key]
            assert row["status"]=="FAIL" and row["measured"] is None and row["reason"],row
    assert run("check mute.mp4")["ok"] and run("check a.mp4 --no-loudness")["ok"]
    assert rows(run("check a.mp4 --tp 0 --aspect 16:9"))["true_peak"]["status"]=="PASS"


@case
def preserve_distinct_speaker_coverage(run):
    def who(turns):
        request={"words":[{"start":0,"end":1}],"turns":[
            {"start":a,"end":b,"speaker_id":s} for a,b,s in turns]}
        return run(["diarization/assign",json.dumps(request),"--no-overwrite"])["result"]["words"][0]["speaker_id"]
    a,b=(0,.4,"A"),(.25,.99,"B")
    assert who([b,a,(.1,.5,"A")])=="B"
    assert who([a,a,b])=="B"
    assert who([a,(.4,.9,"A"),b])=="A"
    assert who([a,(.1,.5,"A"),(.5,1,"B")]) is None


@case
def review_cut_times_and_chinese_rows(run):
    # The display may split a long sentence. Its number and the word clock stay intact.
    lines = ["今天我們來試試", "先看這段影片", "現在開始我們先把素材整理好再來看看效果",
             "接著把這段放回時間軸看看字幕有沒有對齊", "最後檢查聲音和畫面確認沒有問題就能輸出"]
    cues = [(0,2),(4,6),(8,15),(15,22),(22,27)]
    (run.at / "zh.srt").write_text("".join(
        f"{i}\n00:00:{a:02},000 --> 00:00:{b:02},000\n{line}\n\n"
        for i,((a,b),line) in enumerate(zip(cues,lines),1)),encoding="utf-8")
    run.make("-f lavfi -i color=s=180x320:r=10:d=29 -c:v libx264 -threads 2","talk.mp4")
    doc = run("make short talk.mp4 --language zh --captions zh.srt --cut 2-4,6-8 --keep-pauses "
              "--no-picture --details --page -o review.mp4")
    assert doc["kept"] == [[0,2],[4,6],[8,29]], doc
    assert doc["cut_times"] == [{"source":[0,2],"clip":[0,2]}, {"source":[4,6],"clip":[2,4]},
                                {"source":[8,29],"clip":[4,25]}], doc
    html = (run.at / doc["page"]).read_text(encoding="utf-8")
    data,_ = json.JSONDecoder().raw_decode(html.split("const DATA = ",1)[1])
    about = data["about"]
    assert data["plan"]["cut_times"] == doc["cut_times"]
    assert [i for a,b,i in about["rows"]] == [1,2,3,3,3], about
    assert ["".join(w[0] for w in about["words"][a:b]) for a,b,i in about["rows"]] == lines
    assert len(about["sentences"]) == 3
    assert doc["sentences"] == 3


@case
def review_mandarin_terms_are_choices_on_the_source_clock(run):
    (run.at / "zh.srt").write_text(
        "1\n00:00:00,500 --> 00:00:01,500\n口播素菜\n\n"
        "2\n00:00:02,500 --> 00:00:03,500\n改刀滿意\n", encoding="utf-8")
    terms = run.at / "private-terms.txt"
    terms.write_text("口播素材\n改到滿意\n其他私密詞\n", encoding="utf-8")
    base = "make short a.mp4 --language zh --captions zh.srt --cut 1.5-2.5 --keep-pauses "
    assert "suggestions" not in run(base+"--sentences")
    with_terms = base+"--glossary private-terms.txt "
    hits = run(with_terms+"--sentences")["suggestions"]
    assert [(v["heard"],v["suggested"]) for v in hits] == [("口播素菜","口播素材"),("改刀滿意","改到滿意")], hits
    assert [v["source"] for v in hits] == [[.5,1.5],[2.5,3.5]]
    assert all(v["basis"] == "pinyin" for v in hits)
    (run.at / "private").mkdir(exist_ok=True)
    shutil.copy(run.at/"zh.srt", run.at/"private"/"draft.srt")
    (run.at / "public").mkdir(exist_ok=True)
    doc = run(with_terms.replace("zh.srt","private/draft.srt")+"--page --details --no-picture -o public/before.mp4")
    html = (run.at / doc["page"]).read_text(encoding="utf-8")
    data,_ = json.JSONDecoder().raw_decode(html.split("const DATA = ",1)[1])
    assert "private/draft.srt" not in html
    assert data["about"]["replay"] == ["--captions","<PATH_TO:draft.srt>","--language","zh"]
    assert "其他私密詞" not in html and "private-terms.txt" not in html
    assert doc["suggestions"] == hits == data["about"]["suggestions"]
    edit = data["edit"]
    assert not edit.get("fix")
    edit["fix"] = [pair for v in hits for pair in v["fix"]]
    (run.at / "accepted.json").write_text(json.dumps(edit),encoding="utf-8")
    after = run("make short a.mp4 --language zh --captions zh.srt --edit accepted.json "
                "--details --no-picture -o after.mp4")
    def text(doc):
        return "".join(row[2] for row in doc["captions"]).replace(" ","").replace("\n","")
    assert text(doc) == "口播素菜改刀滿意" and text(after) == "口播素材改到滿意", (doc,after)
    assert doc["cut_times"] == after["cut_times"]
    end=run("make short a.mp4 --language zh --captions zh.srt --only 2.5-3.5 "
            "--keep-pauses --details --no-picture -o end.mp4")
    assert end["captions"][-1][1] == end["cut_times"][-1]["clip"][1],end["captions"]
    assert [c[:2] for c in doc["captions"]] == [c[:2] for c in after["captions"]]
    terms.write_text("改到滿意\n", encoding="utf-8")
    assert run(with_terms+"--sentences")["suggestions"] == hits[1:]
    run(base+"--glossary absent.txt --sentences",fails=1)


@case
def review_replay_preserves_timing_sidecars_and_model_selection(run):
    # No model runs with --captions. These files exercise name resolution only.
    models = run.at/"models"
    local = run.at/"small"
    for directory in [local, models/"whisper-small"]:
        directory.mkdir(parents=True,exist_ok=True)
        for file in ("encoder_model_quantized.onnx","decoder_model_merged_quantized.onnx",
                     "vocab.json","config.json","generation_config.json"):
            (directory/file).touch()
    actual = run.at/"actual.srt"
    actual.write_text("1\n00:00:00,200 --> 00:00:02,000\nword two\n",encoding="utf-8")
    draft = run.at/"alias.srt"
    if os.name != "nt":
        draft.symlink_to(actual.name)
    else:
        shutil.copyfile(actual,draft)
    (run.at/"alias.words.json").write_text(json.dumps({"words":[
        {"word":"word","start":0.3,"end":0.5},{"word":"two","start":1.5,"end":1.75}]}))
    for name, expected in [("small","small"),("./small",os.path.join(".","small"))]:
        doc=run(f"make short a.mp4 --captions alias.srt --language en --model {name} "
                "--no-picture --page --details -o replay.mp4",env={"FFMPEG_SKILL_MODELS":str(models)})
        html=(run.at/doc["page"]).read_text(encoding="utf-8")
        data,_=json.JSONDecoder().raw_decode(html.split("const DATA = ",1)[1])
        about=data["about"]
        assert about["replay"] == ["--captions","alias.srt","--language","en","--model",expected],about["replay"]
        assert [word[:3] for word in about["words"]] == [["word",.3,.5],["two",1.5,1.75]],about["words"]


@case
def review_raw_words_include_mandarin_fillers(run):
    (run.at/"says.py").write_text("""import json
print(json.dumps({"language":"zh","words":[{"word": "呃，", "start":0.2, "end":0.6},
                                        {"word":"口播素材", "start":1.0, "end":2.0}]}))
""",encoding="utf-8")
    env={"FFMPEG_SKILL_LISTENER":f'"{sys.executable}" says.py {{wav}}'}
    words="make short a.mp4 --language zh --sentences"
    first=run(words,env=env)
    assert "raw_words" not in first
    doc=run(words+" --raw-words",env=env)
    # The external listener aligns boundaries to the audio before returning words.
    filler,term=doc["raw_words"]
    assert (filler[0],term[0]) == ("呃，","口播素材"), doc
    assert 0 <= filler[1] < .4 < filler[2] <= term[1] < 1.5 < term[2] <= 4, doc
    assert "呃" not in str(doc["sentences"]) and first["sentences"] == doc["sentences"],doc
    run(words+" --raw-words --captions zh.srt",fails=1)


@case
def review_range_uses_original_transcript_for_saved_corrections(run):
    (run.at/"range.py").write_text("""import json,sys,wave
with wave.open(sys.argv[1]) as w:
    seconds=w.getnframes()/w.getframerate()
with open("lengths.txt","a") as out:
    print(seconds,file=out)
text="口播素菜" if seconds>3 else "另一句"
print(json.dumps({"language":"zh","words":[{"word":text,"start":.2,"end":.7}]}))
""",encoding="utf-8")
    env={"FFMPEG_SKILL_LISTENER":f'"{sys.executable}" range.py {{wav}}'}
    command=["make","short","a.mp4","--no-cache","--language","zh","--edit"]
    edit={"only":[[0,1]],"pauses":True}
    run(command+[json.dumps(edit),"--sentences"],env=env)
    edit.update(full_transcript=True,fix=[[.45,"口播素材"]])
    doc=run(command+[json.dumps(edit),"--details","--no-picture","-o","range.mp4"],env=env)
    short,full=map(float,(run.at/"lengths.txt").read_text().splitlines())
    assert short < 3 < full and abs(full-4)<.05, (short,full)
    assert "".join(row[2] for row in doc["captions"]) == "口播素材",doc["captions"]
    assert doc["captions"][-1][1] <= doc["cut_times"][-1]["clip"][1],doc["captions"]


@case
def review_recovery_hint_round_trips(run):
    names = ["-会議 動画.mp4", "O'Brien’s 声.mp4"]
    for src, name in zip(["a.mp4", "b.mp4"],names):
        shutil.copyfile(run.at / src,run.at / name)
    result = subprocess.run([run.program,"edit","--json","--",*names],cwd=run.at,
                            capture_output=True,text=True,encoding="utf-8")
    assert result.returncode == 2, result
    err = json.loads(result.stdout)["error"]
    args = err["details"]["argv"]
    assert args == ["ffmpeg-skill","edit","-o","OUTPUT","--",*names], err
    if os.name != "nt":
        assert shlex.split(err["hint"]) == args, err
    else:
        assert "PowerShell" in err["hint"] and "'O''Brien’’s 声.mp4'" in err["hint"], err
    args[3]="joined.mp4"
    subprocess.run([run.program,*args[1:]],cwd=run.at,check=True,capture_output=True)
    length = subprocess.check_output(["ffprobe","-v","error","-show_entries","format=duration",
        "-of","csv=p=0","joined.mp4"],cwd=run.at)
    assert abs(float(length)-7)<.1, length


@case
def verified_smpte_fields_cannot_silently_reset_the_cut(run):
    for time in ("0.5:00:01:00", "00:0.5:01:00", "00:00:01.5:00", "00:00:01:0.5",
                 "00:00:01:25", "00:00:60:00", "00:60:01:00", "9"*60 + ":00:00:00"):
        doc = run(f"cut a.mp4 --start {time}@25 --end 2.5 --accurate -o invalid.mp4", fails=1)
        assert doc["error"]["kind"] == "input" and not (run.at / "invalid.mp4").exists(), doc
    def cut(time, name):
        run(f"cut a.mp4 --start {time} --end 2.5 --accurate -o {name}")
        return subprocess.check_output(["ffmpeg", "-v", "error", "-i", name,
                                       "-map", "0:v", "-f", "framemd5", "-"], cwd=run.at)
    control = cut("00:00:01.4", "decimal.mp4")
    assert cut("00:00:01:10@25", "timecode.mp4") == control


@case
def verified_metadata_survives_the_muxer(run):
    def tags(name):
        return json.loads(subprocess.check_output(["ffprobe","-v","error","-show_entries",
            "format_tags","-of","json",name],cwd=run.at))["format"].get("tags",{})
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=1 -c:v mpeg2video -an", "no-tags.mpg")
    old = run.at / "previous.mpg"
    old.write_bytes(b"leave the previous delivery alone")
    cmd = "metadata no-tags.mpg --title T --album A --artist B --genre Talk -o previous.mpg"
    error = run(cmd, fails=1)["error"]
    assert error["reason"] == "metadata_mismatch", error
    assert {m["tag"] for m in error["details"]["mismatches"]} == {"title","album","artist","genre"}, error
    assert old.read_bytes() == b"leave the previous delivery alone"
    assert run(cmd + " --dry-run")["dry_run"] and old.read_bytes() == b"leave the previous delivery alone"
    percent = run.at / "100%.mpg"
    percent.write_bytes(b"unchanged")
    run(cmd.replace("previous.mpg", "100%.mpg"), fails=1)
    assert percent.read_bytes() == b"unchanged"
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=1 -c:v mpeg4 -bf 0", "original.avi")
    doc = run("metadata original.avi --album Demo --title Title -o alias.avi")
    actual = tags("alias.avi")
    if "album" in actual:
        assert actual["album"] == "Demo" and doc["tags"]["album"] == "Demo", doc
    else:
        assert actual["product"] == "Demo" and doc["tag_aliases"] == {"album":"product"}, doc
    for source, ext in [("a.mp4","mp4"), ("one.wav","wav")]:
        doc = run(f"metadata {source} --title Example -o written.{ext}")
        assert tags(f"written.{ext}")["title"] == doc["tags"]["title"] == "Example"
        run(["metadata",f"written.{ext}","--title","","-o",f"deleted.{ext}"])
        assert not tags(f"deleted.{ext}").get("title")


@case
def verified_ogg_comments_follow_every_track(run):
    def titles(name):
        data = json.loads(subprocess.check_output(["ffprobe","-v","error","-show_entries",
            "stream_tags","-of","json",name],cwd=run.at))
        return [next((v for k,v in stream.get("tags",{}).items() if k.lower()=="title"), None)
                for stream in data["streams"]]
    for ext, codec in [("opus","libopus"), ("ogg","libvorbis")]:
        run.make(f"-i one.wav -t 1 -map 0:a -map 0:a -c:a {codec}", f"pair.{ext}")
        assert titles(f"pair.{ext}") == [None,None]
        source = f"pair.{ext}"
        for i, value in enumerate(("First","Second","")):
            output = f"tagged-{i}.{ext}"
            doc = run(["metadata",source,"--title",value,"-o",output])
            assert titles(output) == [value or None]*2, doc
            assert doc["tags"].get("title") == (value or None), doc
            source = output


@case
def verified_probe_timeout_cleans_staged_delivery(run):
    if os.name == "nt":
        return
    fake = run.at / "stall-probe"
    fake.mkdir()
    shim = fake / "ffprobe"
    shim.write_text('#!/bin/sh\nfor arg do case "$arg" in *".stall.ffskill-"*.mp4) exec sleep 20;; esac; done\n'
                    + 'exec ' + shlex.quote(shutil.which("ffprobe")) + ' "$@"\n')
    shim.chmod(0o755)
    old = run.at / "stall.mp4"
    old.write_bytes(b"old delivery")
    doc = run("metadata a.mp4 --title Title -o stall.mp4 --timeout 3", fails=124,
              env={"PATH":str(fake)+os.pathsep+os.environ["PATH"]})
    assert doc["error"]["kind"] == "timeout" and ".stall.ffskill-" not in doc["error"]["message"], doc
    assert old.read_bytes() == b"old delivery" and not list(run.at.glob(".stall.ffskill-*.mp4")), doc


@case
def verified_review_page_distinguishes_full_source_from_short_export(run):
    import base64
    import re

    def review(length, options="", env=None):
        name = f"source-{length}.mp4"
        if not (run.at / name).exists():
            run.make(f"-f lavfi -i color=s=160x90:r=1:d={length} -c:v libx264 -threads 2", name)
        cmd = f"make short {name} --only 0-1 --captions off --keep-pauses --keep-ums --no-picture --page -o handoff.mp4"
        doc = run(cmd + options, env=env)
        page = (run.at / doc["page"]).read_text(encoding="utf-8")
        film = re.search(r'id="film">([^<]*)</script>',page)[1]
        media = doc["page_media"]
        assert media["embedded"] == bool(film) and media["source_seconds"] == length, media
        assert media["finished_clip"] == "handoff.mp4"
        if film:
            assert media["reason"] is None and media["required_source"] is None
            (run.at / "preview.mp4").write_bytes(base64.b64decode(film,validate=True))
            duration = subprocess.check_output(["ffprobe","-v","error","-show_entries","format=duration",
                "-of","csv=p=0","preview.mp4"],cwd=run.at)
            assert abs(float(duration)-length) < .05, duration
        else:
            assert media["required_source"] == name and "needs the original file" in run.said, media
            assert '"source":"' + name + '"' in page
        return media
    assert review(299)["embedded"]
    assert review(300," --details")["embedded"]
    assert review(301)["reason"] == "source_too_long"
    if os.name != "nt":
        # Fail only the page preview. The requested short must still succeed.
        fake = run.at / "fail-preview"
        fake.mkdir()
        shim = fake / "ffmpeg"
        shim.write_text('#!/bin/sh\nfor arg do case "$arg" in */film.mp4) exit 1;; esac; done\n'
                        + 'exec ' + shlex.quote(shutil.which("ffmpeg")) + ' "$@"\n')
        shim.chmod(0o755)
        assert review(299, env={"PATH":str(fake)+os.pathsep+os.environ["PATH"]})["reason"] == "preview_encode_failed"


@case
def uninstall_preserves_custom_model_directories(run):
    home = run.at / "temporary home"
    home.mkdir()
    env = {name: str(home) for name in ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA",
        "XDG_CONFIG_HOME", "XDG_DATA_HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME")}
    custom = home / "shared models"
    custom.mkdir()
    other = custom / "keep.txt"
    other.write_text("belongs to another program")
    env["FFMPEG_SKILL_MODELS"] = str(custom)
    for opts in (" --dry-run", ""):
        doc = run("setup --uninstall" + opts + " --no-overwrite", env=env)
        assert doc["removed"] == [] and other.read_text() == "belongs to another program", doc
    # Test an application-owned model root as a positive control. Each common
    # home resolves inside this fresh fixture, including on Windows and macOS.
    env["FFMPEG_SKILL_MODELS"] = ""
    for root in (home, home / "Library" / "Application Support"):
        (root / "ffmpeg-skill" / "models").mkdir(parents=True)
    preview = run("setup --uninstall --dry-run --no-overwrite", env=env)
    path, = [Path(v) for v in preview["removed"]]
    assert path.is_relative_to(home) and path.name == "models" and path.is_dir(), preview
    doc = run("setup --uninstall --no-overwrite", env=env)
    assert doc["removed"] == preview["removed"] and not path.exists() and other.is_file(), doc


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
    # what no pass could bring down to the peak asked for is there to listen to, and is called a failure
    said = run("loudness a.mp4 -o o.m4a -I -5 --tp -9", fails=1)
    assert said["output"] == "o.m4a" and "true peak" in said["error"]["message"] and not left(), (said, left())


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
def a_verb_that_does_not_say_how_is_refused(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=2 -f lavfi -i sine=d=2 -c:v libx264 -c:a aac","verb.mp4")
    for verb in ("trim","clip","resize","scale","rotate","flip","speed","fade","subtitle","watermark","volume",
                 "letterbox","concat","merge"):
        said=run(f"{verb} verb.mp4 -o verbed.mp4",fails=2)["error"]
        assert "does not say how" in said["message"] and verb in said["hint"],said
        assert not (run.at/"verbed.mp4").exists()
    for call in ("trim verb.mp4@0-1","rotate verb.mp4 --rotate 90","volume verb.mp4 --gain 2","letterbox verb.mp4 --frame 1:1",
                 "concat verb.mp4 verb.mp4","merge verb.mp4@0-1,1.5-2","convert verb.mp4","mute verb.mp4"):
        assert run(call+" -o verbed.mp4")["passed"],call
    # another wish, a second name for one, or what is heard as text: something is made
    for call in ("letterbox verb.mp4 --width 160 --height 160","rotate verb.mp4 --flip h","trim verb.mp4 --speed 2","volume verb.mp4 --clean"):
        assert run(call+" -o verbed.mp4")["passed"],call
    for call in ("-o verbed.srt","--as srt"):
        heard=run("subtitle verb.mp4 "+call,fails=1,env={"FFMPEG_SKILL_MODELS":str(run.at/"no models"),"FFMPEG_SKILL_LISTENER":""})["error"]
        assert "does not say how" not in heard["message"],heard
    # a picture of a moment is something made
    for call in ("resize verb.mp4 --at 1 -o verbed.jpg","resize verb.mp4 --at 1 --as png","resize verb.mp4 --at 1"):
        assert run(call)["passed"],call
    assert "does not say how" in run("trim verb.mp4 --at 1 -o verbed2.mp4",fails=2)["error"]["message"]
    # how the answer is told, or how long it may take, is no wish
    for more in ("--json-brief","--timeout 60"):
        assert "does not say how" in run("resize verb.mp4 -o verbed.mp4 "+more,fails=2)["error"]["message"],more
    assert "speed 8" in run("timelapse verb.mp4 -o verbed.mp4",fails=2)["error"]["hint"]


@case
def an_edit_says_everything_it_did(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=2 -f lavfi -i sine=d=2 -c:v libx264 -c:a aac "
             "-metadata:s:a:0 language=jpn","told.mp4")
    run.make("-f lavfi -i sine=300:d=2","other.wav")
    for wish,words in (("--grayscale","black and white"),("--mute","without sound"),("--flip h","left and right"),
                       ("--flip v","upside down"),("--gain 2","+2 dB"),("--volume 150%","+3.5 dB"),("--lufs -16","-16 LUFS"),
                       ("--audio other.wav","other.wav instead"),("--music other.wav","other.wav under"),
                       ("--fps 24","24 pictures a second from 25")):
        did=run(f"edit told.mp4 {wish} -o told_out.mp4")["did"]
        assert any(words in d for d in did),(wish,did)
    did=run("edit told.mp4 --rotate 180 -o told_out.mp4")["did"]
    assert did==["turned by 180 degrees"],did

    def language(path):
        return subprocess.check_output(["ffprobe","-v","error","-select_streams","a","-show_entries",
                                        "stream_tags=language","-of","csv=p=0",path],cwd=run.at,text=True).strip()
    for wish in ("--gain 2","--cut 0.5-1","--speed 2","--grayscale"):
        run(f"edit told.mp4 {wish} -o told_out.mp4")
        assert language("told_out.mp4")=="jpn",wish
    # another file's sound is not in that language
    assert "language" in " ".join(run("edit told.mp4 --audio other.wav -o told_out.mp4")["notes"])
    assert language("told_out.mp4")!="jpn"


@case
def letters_are_placed_inside_the_picture(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=1 -c:v libx264","place.mp4")
    for where in ("50%,150%","20cm,8cm","400,20","10,90"):
        code=1 if where in ("400,20","10,90") else 2
        assert "--text-at" in run(f"edit place.mp4 --text HI --text-at {where} -o placed.mp4",fails=code)["error"]["message"]
    run.make("-f lavfi -i testsrc2=s=1280x720:r=25:d=0.2 -c:v libx264","aim.mp4")
    want=None
    for where in ("640,360","640x360","640x 360","640px 360px"):
        run(f"edit aim.mp4 --frame 9:16 --focus \"{where}\" -o aimed.mp4")
        got=subprocess.check_output(["ffmpeg","-v","error","-i","aimed.mp4","-f","md5","-"],cwd=run.at)
        want=want or got
        assert got==want,where
    assert "--focus" in run("edit aim.mp4 --frame 9:16 --focus 350pt,360pt -o aimed.mp4",fails=2)["error"]["message"]
    for where in ("50%,80%","0.5,0.8","40,20","20px,20px","20px 20px","40x20","40x 20","40 x 20","bottom-left"):
        assert run(f"edit place.mp4 --text HI --text-at \"{where}\" -o placed.mp4")["passed"],where


@case
def a_shape_is_the_same_however_it_is_written(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=1 -c:v libx264","shape.mp4")
    run.make("-f lavfi -i testsrc2=s=1920x816:r=25:d=0.2 -c:v libx264","wide.mp4")
    run.make("-f lavfi -i testsrc2=s=352x200:r=25:d=0.2 -c:v libx264","near.mp4")
    for shape in ("359:200","1.795:1","16:9"):  # one shape in two ways, and the name of both
        run(f"check near.mp4 --aspect {shape} --no-loudness")
    for shape,code in (("2.35:1",0),("2.353:1",0),("21:9",0),("1.85:1",1)):
        run(f"check wide.mp4 --aspect {shape} --no-loudness",fails=code)
    for shape,code in (("16:9",0),("1920:1080",0),("32:18",0),("1.78:1",0),("4:3,32:18",0),("4:3",1),("9:16",1),("wide",2),("0:9",2)):
        run(f"check shape.mp4 --aspect {shape} --no-loudness",fails=code)


@case
def the_contract_knows_what_takes_sound_alone(run):
    run.make("-f lavfi -i sine=d=2:r=48000","alone.wav")
    run.make("-f lavfi -i sine=d=2:r=48000","alone2.wav")
    calls=dict(audio="--gain 1 -o alone_out.wav",check="",cut="--start 0 --end 1 -o alone_out.wav",join="alone2.wav -o alone_out.wav",
               loudness="",metadata="--title x -o alone_out.wav",probe="",scenes="--audio-peaks",silence="--list",
               sync="alone2.wav",waveform="-o alone_out.mp4")
    known={t["name"] for t in run(["contract","--no-overwrite"])["tools"] if t["audio_only"]}
    assert known==set(calls),known^set(calls)
    for tool,more in calls.items():
        run([tool,"alone.wav",*shlex.split(more)])


@case
def setup_finds_claude_where_it_was_moved_to(run):
    home=run.at/"moved-home"
    (home/".codex").mkdir(parents=True)
    own=run.at/"moved-claude"
    own.mkdir()
    env=dict(HOME=str(home),USERPROFILE=str(home),CLAUDE_CONFIG_DIR=str(own),XDG_CONFIG_HOME=str(home/"config"),
             XDG_DATA_HOME=str(home/"data"),APPDATA=str(home/"app"),LOCALAPPDATA=str(home/"local"))
    found=json.dumps(run("setup --dry-run --no-ffmpeg --no-overwrite",env=env))
    assert "moved-claude" in found and "Codex" in found,found
    own.rmdir()
    assert "moved-claude" not in json.dumps(run("setup --dry-run --no-ffmpeg --no-overwrite",env=env))


@case
def setup_and_doctor_judge_ffmpeg_alike(run):
    if os.name=="nt":
        return  # the stand-ins are shell scripts
    home=run.at/"judged-home"
    home.mkdir()

    def machine(**said):
        at=run.at/("judged-"+"-".join(f"{n}{v}" for n,v in said.items()))
        at.mkdir()
        for name,version in said.items():
            if version=="real":
                (at/name).symlink_to(shutil.which(name))
            else:
                (at/name).write_text(f"#!/bin/sh\necho {name} version {version} Copyright\n")
                (at/name).chmod(0o755)
        env=dict(PATH=str(at),HOME=str(home),XDG_DATA_HOME=str(home/"data"),XDG_CONFIG_HOME=str(home/"config"))
        def ask(words,code):
            return run(words+" --no-overwrite",fails=code,env=env)
        return ask

    old=machine(ffmpeg="5.1.8",ffprobe="5.1.8")
    assert old("setup --no-ffmpeg",1)["ffmpeg"]=="unsupported"
    assert old("doctor",127)["error"]["reason"]=="ffmpeg_unsupported"
    mixed=machine(ffmpeg="5.1",ffprobe="7.1")
    assert mixed("setup --no-ffmpeg",1)["ffmpeg"]=="unsupported"
    assert mixed("doctor",127)["error"]["details"]["version"]=="5.1"
    lone=machine(ffmpeg="5.1.9")
    assert lone("setup --no-ffmpeg",1)["ffmpeg"]=="unsupported"
    assert lone("doctor",127)["error"]["reason"]=="ffmpeg_unsupported"
    half=machine(ffmpeg="real")
    assert half("setup --no-ffmpeg",1)["ffmpeg"]=="missing"
    assert half("doctor",1)["missing"]==["ffprobe"]
    none=machine()
    assert none("doctor",1)["missing"]==["ffmpeg","ffprobe"]
    good=machine(ffmpeg="real",ffprobe="real")
    assert good("setup --no-ffmpeg",0)["ffmpeg"]=="present"
    here=good("doctor",0)
    assert here["ready"] and here["ffmpeg"]==here["ffprobe"],here


@case
def edit_unknown_wishes_report_json_before_parsing(run):
    for words in (
        "edit --json video.mp4 --frme 9:16 -o typo.mp4",
        "edit video.mp4 --frme 9:16 -o typo.mp4 --json-brief",
    ):
        error = json.loads(run(words, fails=2, json_=False))["error"]
        assert error["kind"] == "input", error
        assert "did you mean --frame?" in error["message"], error
        assert "edit --help" in error["hint"], error
        assert "did you mean --frame?" in run.said, run.said
    assert not (run.at / "typo.mp4").exists()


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


@case
def typed_cut_params(run):
    keep = [{"start": {"frames": 60, "fps": "25/1"}, "end": 3.4}, {"start": 0.4, "end": 1.4}]
    args = ["cut", "a.mp4", "-o", "typed.mp4", "--cut-params", json.dumps({"keep": keep})]
    doc = run(args)
    assert doc["probe"]["duration"] == 2, doc
    assert doc["probe"]["audio"], doc
    for more in [["--smart"], ["--start", "1"], ["--segments", "1-2"]]:
        assert run(args + more, fails=1)["error"]["kind"] == "input"
    for params in [{"keep": keep, "precision": "smart"}, {"keep": [{"start": 1, "end": 4.11}]}]:
        assert run(args[:-1] + [json.dumps(params)], fails=1)["error"]["kind"] == "input"


def make_markers(run):
    video = "nullsrc=s=160x90:r=25:d=4,geq=lum='25+2*N':cb=128:cr=128"
    audio = r"aevalsrc=0.6*sin(2*PI*1000*t)*between(mod(t\,1)\,0.7+0.05*floor(t)\,0.78+0.05*floor(t)):s=48000:d=4"
    run.make(f'-f lavfi -i "{video}" -f lavfi -i "{audio}" -c:v libx264 -crf 0 -pix_fmt yuv420p -c:a aac', "markers.mp4")


def measured_frames(run, path):
    def decode(*flags):
        return subprocess.check_output(["ffmpeg", "-v", "error", "-i", path, *flags, "-"], cwd=run.at)

    raw = decode("-vf", "extractplanes=y", "-fps_mode", "passthrough", "-f", "rawvideo")
    frames = [round(sum(raw[i:i+14400]) / 14400) for i in range(0, len(raw), 14400)]
    return [(y - 25) / 2 for y in frames]


def measured_pulses(run, path):
    from array import array
    samples = array("h", subprocess.check_output(
        ["ffmpeg", "-v", "error", "-i", path, "-ac", "1", "-ar", "48000", "-f", "s16le", "-"], cwd=run.at))
    if sys.byteorder != "little":
        samples.byteswap()
    last, pulses = -48000, []
    for i, sample in enumerate(samples):
        if abs(sample) > 6000:
            if i - last > 2400:
                pulses.append(i / 48000)
            last = i
    return pulses


@case
def ripple_uses_the_same_clock_for_frames_sound_words_and_cues(run):
    make_markers(run)
    words = [{"start": v, "end": round(v + 0.08, 3), "text": t}
             for v, t in zip([0.7, 1.1, 1.75, 2.3, 2.8, 3.85], "一消二消三四")]
    job = {"spans": [{"start": 1, "end": 1.4}, {"start": 2, "end": 2.6}],
           "transcript": {"language": "ja", "segments": [{"start": 0.7, "end": 3.93, "words": words}]},
           "subtitles": [{"format": "vtt", "text": "WEBVTT\n\nID\n00:00.700 --> 00:02.800 align:start\nabc\n"}]}
    (run.at / "job.json").write_text(json.dumps(job), encoding="utf-8")
    args = "cut markers.mp4 --ripple job.json -o result.mp4"
    plan = run(args + " --dry-run")["ripple"]
    assert not (run.at / "result.mp4").exists()
    assert run(args + " --remove 1-2", fails=1)["error"]["kind"] == "input"
    doc = run(args)
    assert doc["ripple"] == plan and plan["record"]["frames"] == 75
    segment = plan["transcript"]["document"]["segments"][0]
    assert segment["text"] == "一二三四"
    times = [w["start"] for w in segment["words"]]
    assert times == [0.7, 1.35, 1.8, 2.85]
    assert plan["subtitles"][0]["text"] == "WEBVTT\n\nID\n00:00:00.700 --> 00:00:01.800 align:start\nabc\n"

    frames = measured_frames(run, "result.mp4")
    assert frames == [*range(25), *range(35, 50), *range(65, 100)], frames
    pulses = measured_pulses(run, "result.mp4")
    assert len(pulses) == 4 and all(abs(p - t) < 0.002 for p, t in zip(pulses, times)), pulses

@case
def ripple_and_edit_keep_their_boundary_and_order_rules(run):
    make_markers(run)
    # Both cuts fall between frames. Measuring the duration alone misses the changed join.
    remove = "1.011-1.431,2.021-2.611"
    vtt = "WEBVTT\n\nidentifier\n00:01.750 --> 00:02.800 align:start\nacross\n"
    job = {"spans": [{"start": 1.011, "end": 1.431}, {"start": 2.021, "end": 2.611}],
           "subtitles": [{"format": "vtt", "text": vtt}]}
    (run.at / "source.vtt").write_text(vtt)
    (run.at / "off.json").write_text(json.dumps(job))
    run(f"edit markers.mp4 --cut {remove} --captions source.vtt --captions-to edited.vtt -o edited.mp4")
    plan = run("cut markers.mp4 --ripple off.json -o moved.mp4")["ripple"]
    run(f"cut markers.mp4 --remove {remove} --accurate -o accurate.mp4")
    for path in ("edited.mp4", "moved.mp4", "accurate.mp4"):
        first, second, tone = (26, 66, 1.35) if path == "accurate.mp4" else (25, 65, 1.31)
        assert measured_frames(run, path) == [*range(first), *range(36, 51), *range(second, 100)], path
        pulses = measured_pulses(run, path)
        assert len(pulses) == 4 and abs(pulses[1] - tone) < 0.002, (path, pulses)
    cue = "00:00:01.310 --> 00:00:01.800"
    assert (run.at / "edited.vtt").read_text().strip() == f"WEBVTT\n\n{cue}\nacross"
    assert plan["subtitles"][0]["text"].strip() == f"WEBVTT\n\nidentifier\n{cue} align:start\nacross"

    order = "2.4-3.4,0.4-1.4,0.4-1.4"
    run(f"edit markers.mp4 --only {order} -o once.mp4")
    run(f"cut markers.mp4 --segments {order} --accurate -o twice.mp4")
    keep = [{"start": 2.4, "end": 3.4}] + [{"start": 0.4, "end": 1.4}] * 2
    run(["cut", "markers.mp4", "--cut-params", json.dumps({"keep": keep}), "-o", "params.mp4"])
    once = [*range(60, 85), *range(10, 35)]
    assert measured_frames(run, "once.mp4") == once
    for path in ("twice.mp4", "params.mp4"):
        assert measured_frames(run, path) == once + list(range(10, 35)), path


@case
def short_middle_clip_needs_room_for_two_transitions(run):
    make_markers(run)
    project = {"clips": [{"src": "markers.mp4", "in": a, "out": b}
                         for a, b in [(0, 1), (1.4, 2), (2.6, 4)]], "output": "joined.mp4"}
    path = run.at / "short.json"
    path.write_text(json.dumps(project))
    assert "too short" in run("render short.json", fails=1)["error"]["message"]
    project["transition"] = {"type": "none"}
    path.write_text(json.dumps(project))
    run("render short.json")
    assert measured_frames(run, "joined.mp4") == [*range(25), *range(35, 50), *range(65, 100)]



def portrait(run, graph, duration=5, fps="25", name="moving.mp4"):
    image = Path(__file__).resolve().parents[1] / "brand" / "example-1.jpg"
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
        f"color=0x363636:size=960x540:rate={fps}:duration={duration}", "-i", str(image),
        "-f", "lavfi", "-i", f"sine=frequency=450:sample_rate=48000:duration={duration}",
        "-filter_complex", graph, "-map", "[v]", "-map", "2:a", "-c:a", "aac",
        "-c:v", "libx264", "-crf", "13", "-pix_fmt", "yuv420p", "-threads", "3",
        "-fps_mode", "vfr", name,
    ], cwd=run.at, check=True)


def face_markers(run, name, width=304):
    pixels = subprocess.check_output([
        "ffmpeg", "-v", "error", "-xerror", "-i", name, "-vf", "crop=iw:8:0:132,format=rgb24",
        "-fps_mode", "passthrough", "-f", "rawvideo", "-",
    ], cwd=run.at)
    size = width * 8 * 3
    assert pixels and len(pixels) % size == 0
    return [any(row[i] > 210 and row[i+1] > 210 and row[i+2] > 210 for i in range(0, len(row), 3))
            for row in (pixels[n+12*width:n+15*width] for n in range(0, len(pixels), size))]


@case
def framing_follows_source_timestamps_across_cuts_and_gaps(run):
    face = "[1:v]crop=240:280:840:112,drawbox=x=116:y=0:w=8:h=12:color=white:t=fill[p];"

    def crop():
        report = run("edit moving.mp4 --frame 9:16 -o narrow.mp4")
        assert report["passed"]
        plan, = report["framing_plan"]
        assert plan["output_face_check"] is None
        probe = subprocess.check_output(["ffprobe", "-v", "error", "-show_entries",
            "stream=codec_type,start_time,duration", "-of", "json", "narrow.mp4"], cwd=run.at)
        streams = {s["codec_type"]: s for s in json.loads(probe)["streams"]}
        for key in ("start_time", "duration"):
            assert abs(float(streams["video"][key]) - float(streams["audio"][key])) < 0.05, streams
        return plan, face_markers(run, "narrow.mp4")

    for shift, rate, drop in [(p, "25", "") for p in range(5)] + [
            (2, "30000/1001", ""), (3, "25", ",select='not(eq(mod(n,10),4))'")]:
        portrait(run, face + "[0:v]drawbox=x=0:y=0:w=iw:h=ih:color=0xaaaaaa:t=fill:"
                 f"enable='mod(floor((n+{shift})/5),2)'[back];"
                 f"[back][p]overlay=x='48+620*mod(floor((n-1+{shift})/5),2)':y=130{drop}[v]", 4, rate)
        plan, seen = crop()
        assert plan["selected"] > 0 and all(seen), (shift, rate, drop, len(seen), sum(seen), plan)
        if rate == "25" and not drop:
            assert len(seen) == 100

    for gap, visible in [("", 125), (":enable='not(between(t,2,2.2))'", 119),
                         (":enable='not(between(t,2,3))'", 99)]:
        portrait(run, face + f"[0:v][p]overlay=x='48+124*t':y=130{gap}[v]")
        plan, seen = crop()
        assert sum(seen) == visible and seen == face_markers(run, "moving.mp4", 960), plan
        if visible == 99:
            assert all(seen[-49:])
            assert {"lost", "reacquired"} <= {s["state"] for s in plan["output_frames"]}

    trim = run("edit moving.mp4@0.04-0.12 --frame 9:16 -o short-look.mp4")
    piece, = trim["framing_plan"]
    assert piece["part"] == 1 and piece["samples"] == piece["selected"] == 0, piece
    assert piece["output_frames"] == [{"from":0,"to":2,"state":"fallback"}], piece
    assert face_markers(run, "short-look.mp4") == [True, True]


@case
def interview_clocks_preserve_source_and_output_cues(run):
    for length in (5, 10):
        run.make(f"-f lavfi -i color=c=0x303030:s=320x180:r=25:d={length} -c:v libx264", f"base{length}.mp4")
    (run.at / "joined.srt").write_text(
        "11\n00:00:01,000 --> 00:00:01,800\nOne\n\n22\n00:00:06,000 --> 00:00:06,800\nTwo\n")
    def make(inputs, options=""):
        doc = run(f"edit {inputs} --speed 2 --captions joined.srt --captions-to timed.srt {options} -o timed.mp4")
        return doc["caption_reports"][0], (run.at / "timed.srt").read_text()
    outside, _ = make("base5.mp4")
    assert outside["losses"] == [dict(cue=2,id="22",start=6,end=6.8,action="dropped",reason="outside_source")], outside
    (run.at / "empty-style.srt").write_text(
        "9\n00:00:01,000 --> 00:00:02,000\n<i> </i>\n\n10\n00:00:02,000 --> 00:00:03,000\nvisible\n")
    burn = run("edit base5.mp4 --captions empty-style.srt -o no-empty.mp4")["caption_reports"][0]
    assert burn["output_cues"] == 1 and burn["losses"] == [
        dict(cue=1,id="9",start=1,end=2,action="dropped",reason="empty_text")], burn
    (run.at / "tiny.srt").write_text(
        "11\n00:00:00,000 --> 00:00:02,000\nFirst\n\n12\n00:00:01,900 --> 00:00:01,950\nHidden\n\n"
        "13\n00:00:02,021 --> 00:00:02,045\nSubframe\n\n14\n00:00:03,000 --> 00:00:03,000\nZero\n\n"
        "15\n00:00:03,500 --> 00:00:03,400\nReversed\n")
    for clock, target in [("source", ""), ("output", "--captions-to picture,kept.srt")]:
        doc = run(f"edit base5.mp4 --captions tiny.srt --caption-clock {clock} {target} -o tiny.mp4")
        tiny = doc["caption_reports"][0]
        assert tiny["burned_cues"] == 1 and tiny["output_cues"] == (3 if target else 1), tiny
        assert sorted((r["id"],r["reason"]) for r in tiny["losses"]) == [
            ("12","row_overlap"), ("13","frame_rounding"), ("14","too_short"), ("15","too_short")], tiny
        if target:
            kept = (run.at / "kept.srt").read_text()
            assert "Subframe" in kept and "Hidden" in kept and kept.count("-->") == 3, kept
    (run.at / "many.srt").write_text("".join(
        f"{100+i}\n00:00:01,000 --> 00:00:02,000\nLine {i}\n\n" for i in range(20)))
    for target in ["", "--captions-to picture,all-lines.srt"]:
        many = run(f"edit base5.mp4 --captions many.srt {target} -o many.mp4")["caption_reports"][0]
        n = many["burned_cues"]
        assert 0 < n < 20 and many["output_cues"] == (20 if target else n), many
        assert [r["id"] for r in many["losses"]] == [str(100+i) for i in range(n,20)], many
        assert all(r["target"] == "picture" and r["reason"] == "row_capacity" and
                   r["start"] == 1 and r["end"] == 2 for r in many["losses"]), many
        if target:
            assert (run.at / "all-lines.srt").read_text().count("-->") == 20, many
    both = "base5.mp4 base5.mp4"
    (run.at / "overlap.srt").write_text("5\n00:00:04,500 --> 00:00:05,800\nBoth\n")
    overlap = run(f"edit {both} --crossfade 1 --captions overlap.srt --caption-clock source --captions-to overlap-out.srt -o overlap.mp4")
    assert not overlap["caption_reports"][0]["losses"], overlap
    overlap_text = (run.at / "overlap-out.srt").read_text()
    assert "00:00:04,000 --> 00:00:05,000" in overlap_text, overlap_text
    one, reference = make("base10.mp4")
    assert one["clock"] == "source" and "00:00:00,500" in reference and "00:00:03,000" in reference
    old, legacy = make(both)
    assert old["clock"] == "output" and "Two" not in legacy and old["losses"] == [
        {"cue": 2, "id": "22", "start": 6, "end": 6.8, "action": "dropped", "reason": "outside_output"}]
    assert make("base10.mp4", "--caption-clock output")[1] == legacy
    joined, shifted = make(both, "--caption-clock source")
    # 2.5 s fills 63 frames at 25 fps. The second clip actually starts at
    # 2.52 s, so its cue follows that join (within one frame of the unsplit cut).
    expected = reference.replace("03,000", "03,020").replace("03,400","03,420")
    assert joined["losses"] == [] and shifted == expected, (joined, shifted)
    trimmed, _ = make("base5.mp4@1.4-4 base5.mp4@2-4", "--caption-clock source")
    assert [(i["id"], i["action"], i["reason"]) for i in trimmed["losses"]] == [
        ("11", "truncated", "source_removed"), ("22", "dropped", "source_removed")]
    _, faded = make(both, "--caption-clock source --crossfade 0.4")
    assert "00:00:02,620" in faded, faded
    for target in ("--captions-to track", ""):
        doc = run(f"edit {both} --speed 2 --captions joined.srt --caption-clock source {target} -o timed.mp4")
        assert doc["passed"] and doc["caption_reports"][0]["output_cues"] == 2, doc
        if target:
            sub = subprocess.check_output(["ffmpeg", "-v", "error", "-i", "timed.mp4", "-map", "0:s:0",
                                           "-f", "srt", "-"], cwd=run.at)
            assert b"One" in sub and b"Two" in sub and b"00:00:03,020" in sub, sub
        else:
            for t, visible in [(0.7, True), (1.4, False), (3.2, True)]:
                pixels = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", str(t), "-i", "timed.mp4",
                    "-frames:v", "1", "-pix_fmt", "gray", "-f", "rawvideo", "-"], cwd=run.at)
                assert (max(pixels) > 100) == visible, t


@case
def interview_switches_are_explicit_and_repeatable(run):
    from mcp import Client

    portrait(run, "[1:v]split=2[u][z];[u]crop=240:280:840:112,drawbox=x=116:y=0:w=8:h=12:color=white:t=fill[p];"
             "[z]crop=240:280:420:210,drawbox=x=116:y=0:w=8:h=12:color=yellow:t=fill[q];"
             "[0:v][p]overlay=48:130[d];[d][q]overlay=668:130[v]", name="duo.mp4")
    turns = [dict(speaker_id=s, start=a, end=b) for s, a, b in [("A", 0, 2), ("B", 2, 4), ("A", 4, 5)]]
    plan = dict(clock="source", speakers={"A":"left", "B":"right"}, turns=turns)
    def save(**opts):
        (run.at / "turns.json").write_text(json.dumps(dict(plan, **opts)))
    save()
    cmd = "edit duo.mp4 --frame 9:16 --speaker-plan turns.json -o switch.mp4"
    preview = run(cmd + " --dry-run")["speaker_plan"]
    assert not (run.at / "switch.mp4").exists(), "dry run wrote switch.mp4"
    doc = run(cmd)
    assert doc["passed"] and preview == doc["speaker_plan"], doc
    def check_interview(file):
        # Positive evidence for both sides: white for A, yellow for B. A missing
        # white marker alone cannot prove the right person was in the crop.
        pixels = subprocess.check_output(["ffmpeg", "-v", "error", "-xerror", "-i", file,
            "-vf", "crop=iw:8:0:132,format=rgb24", "-fps_mode", "passthrough", "-f", "rawvideo", "-"], cwd=run.at)
        size = 304 * 8 * 3
        assert len(pixels) == 125 * size, (file, "video bytes", len(pixels))
        for frame in range(125):
            start = frame * size + 4 * 304 * 3
            row = pixels[start:start+304*3]
            marker = [row[i+2] for i in range(0, len(row), 3) if min(row[i],row[i+1]) > 210]
            assert len(marker) >= 4, (file, frame, "marker missing", marker)
            yellow = sum(v < 125 for v in marker)
            white = sum(v > 200 for v in marker)
            assert (yellow >= 4 and not white if 50 <= frame < 100 else white >= 4 and not yellow), (
                file, frame, "marker blue values", marker)

        # Check the presentation interval independently of decoder padding in
        # the last AAC packet, and every mono sample within its five seconds.
        def audio(name):
            stream = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-select_streams", "a",
                "-show_entries", "stream=start_time,duration,sample_rate,channels", "-of", "json", name], cwd=run.at))
            track, = stream["streams"]
            assert track["channels"] == 1 and track["sample_rate"] == "48000", (name, track)
            assert float(track["start_time"]) == 0 and abs(float(track["duration"]) - 5) < .001, (name, track)
            pcm = subprocess.check_output(["ffmpeg", "-v", "error", "-xerror", "-i", name,
                "-map", "0:a", "-f", "s16le", "-"], cwd=run.at)
            end = 5 * 48000 * 2
            assert end <= len(pcm) < end + 2048, (name, len(pcm))
            return pcm[:end]

        before, after = audio("duo.mp4"), audio(file)
        assert before == after, (file, "first changed sample", next(i//2 for i, (a,b) in enumerate(zip(before,after)) if a != b))

    check_interview("switch.mp4")
    exclusive = [[0,2,"A"],[2,4,"B"],[4,5,"A"]]
    def infer(result, operation="diarization/infer", status="completed"):
        (run.at / "voices.json").write_text(json.dumps(dict(operation=operation, status=status, result=result)))
    def suggest(**opts):
        config = dict(clock="source", speakers=plan["speakers"], diarization="voices.json")
        (run.at / "turns.json").write_text(json.dumps(dict(config, **opts)))
    infer(dict(exclusive=exclusive))
    suggest()
    proposed = run(cmd + " --dry-run")["speaker_plan"]
    assert [s["focus"] for s in proposed] == ["left", "right", "left"], proposed
    assert all(s["evidence"] == "exclusive" for s in proposed), proposed
    infer(dict(exclusive=exclusive, regular=[[0,2.2,"A"],[2,4,"B"],[4,5,"A"]]))
    regular = run(cmd + " --dry-run")["speaker_plan"]
    assert [s["focus"] for s in regular] == ["left","wide","right","left"], regular
    assert regular[1]["reason"] == "overlap" and regular[1]["review"], regular
    assert all(s["evidence"] == "regular" for s in regular), regular
    suggest(min_confidence=.5)
    assert run(cmd + " --dry-run")["speaker_plan"][0]["reason"] == "low_confidence"
    suggest(turns=turns)
    run(cmd + " --dry-run", fails=1)
    suggest()
    for job in [dict(result={}, status="failed"),dict(result=dict(exclusive=exclusive), operation="other"),
                dict(result=dict(exclusive=[[0,3,"A"], [2,4,"B"]])),dict(result=dict(exclusive=exclusive,regular=[[0,1,""]]))]:
        infer(**job)
        run(cmd + " --dry-run", fails=1)
    # Exercise a saved inference result through MCP with no engine installed.
    infer(dict(exclusive=exclusive))
    client = Client(run.program, run.at)
    try:
        client.ask("initialize", {"protocolVersion":"2025-11-25", "capabilities":{}, "clientInfo":{"name":"test","version":"1"}})
        client.send("notifications/initialized", note=True)
        args = dict(inputs=["duo.mp4"], output="remote.mp4", wishes=dict(frame="9:16", speaker_plan="turns.json", json=True))
        result = client.ask("tools/call", {"name":"edit", "arguments":args})["result"]
        assert not result["isError"] and json.loads(result["content"][0]["text"])["speaker_plan"] == proposed, result
    finally:
        client.p.stdin.close()
        client.p.wait(timeout=20)
    check_interview("remote.mp4")
    save()
    # A long overlay must not extend the picture or shorten copied audio.
    run.make("-f lavfi -i color=s=80x40:r=25:d=7 -c:v libx264", "long-logo.mp4")
    logo = run(cmd + " --logo long-logo.mp4")
    assert logo["passed"], logo
    check_interview("switch.mp4")
    save(minimum=1, turns=[dict(start=0,end=1,speaker_id="A"),dict(start=1.52,end=5,speaker_id="B")])
    # A pause shorter than the minimum is no shot of its own, and does not put off the next speaker.
    paused = run(cmd + " --dry-run")["speaker_plan"]
    assert [(s["from"],s["focus"],s["reason"]) for s in paused] == [
        (0,"left","mapped"), (1,"left","minimum"), (1.52,"right","mapped")], paused
    delayed = run(cmd + " --focus whole@1-1.52 --dry-run")["speaker_plan"]
    assert [(s["from"],s["focus"]) for s in delayed] == [
        (0,"left"), (1,"whole"), (1.52,"whole"), (2,"right")], delayed
    save(minimum=.5, turns=[dict(start=0,end=2,speaker_id="A"),dict(start=2.12,end=3,speaker_id="A"),
                            dict(start=2.92,end=4,speaker_id="B")])
    brief = run(cmd + " --dry-run")["speaker_plan"]
    assert [(s["from"],s["focus"]) for s in brief] == [
        (0,"left"), (2,"left"), (2.12,"left"), (2.92,"left"), (3,"right"), (4,"wide")], brief
    save(minimum=.5, turns=[dict(start=0,end=.2,speaker_id="A"),dict(start=.2,end=5,speaker_id="A")])
    adjacent = run(cmd + " --dry-run")["speaker_plan"]
    assert [s["focus"] for s in adjacent] == ["left","left"], adjacent
    save()
    fast = run(cmd + " --speed 2 --from 1 --dry-run")
    assert [s["from"] for s in fast["speaker_plan"]] == [0, 0.52, 1.52], fast
    save(turns=turns + [dict(start=1, end=3, speaker_id=None)])
    overlap = run(cmd + " --focus right@1-2 --dry-run")["speaker_plan"]
    assert [s["reason"] for s in overlap] == ["mapped", "manual", "overlap", "mapped", "mapped"], overlap
    assert overlap[2]["focus"] == "wide", overlap
    save(clock="output", min_confidence=.75, turns=[dict(start=0, end=1, speaker_id=None, confidence=1),
         dict(start=1,end=2,speaker_id="A",confidence=.5)])
    unknown = run(cmd + " --dry-run")["speaker_plan"]
    assert [s["reason"] for s in unknown] == ["unknown", "low_confidence", "silence"], unknown
    save(turns=[dict(start=0,end=1,speaker_id="A")], fallback="hold")
    held = run(cmd + " --focus whole@0.5-1 --dry-run")["speaker_plan"]
    assert held[-1]["focus"] == "whole" and held[-1]["reason"] == "silence", held
    save(turns=[dict(start=0,end=2,speaker_id="A"), dict(start=2,end=2.2,speaker_id="B"),
                dict(start=2.2,end=5,speaker_id="A",focus="30%")], minimum=.5)
    quick = run(cmd + " --dry-run")["speaker_plan"]
    assert [(s["reason"], s["focus"]) for s in quick] == [
        ("mapped","left"), ("minimum","left"), ("anchor","30%")], quick
    save(turns=[dict(start=0,end=1,speaker_id="A")], fallback="review")
    run(cmd, fails=1)


@case
def optional_engines_distinguish_input_and_dependency_failures(run):
    env = {"PATH": str(run.at), "FFMPEG_SKILL_WORKERS": str(run.at / "missing")}
    def fail(name, job, kind):
        err = run([name, "-", "--no-overwrite"], stdin=json.dumps(job), fails=2, env=env)["error"]
        assert err["kind"] == kind and err["operation"] == name, err
        return err["message"]

    (run.at / "index.html").write_text("<html></html>")
    fail("detection/ocr", {"input": "missing.png", "lang": "eng"}, "input")
    fail("detection/ocr", {"input": "index.html", "lang": "bad-lang"}, "input")
    assert "tesseract" in fail("detection/ocr", {"input": "index.html", "lang": "eng"}, "dependency")
    assert "worker" in fail("transcription/infer", {"engine_id": "whisper", "request": {}}, "dependency")
    render = dict(project=".", output="clip.mp4", width=320, height=180, fps=25, frames=10, alpha=False, audio=False)
    fail("hyperframes/render", dict(render, width=0), "input")
    assert "node" in fail("hyperframes/render", render, "dependency")
    assert not (run.at / "clip.mp4").exists()
    if os.name == "posix":
        def stub(file, script):
            file.write_text("#!/bin/sh\n" + script + "\n")
            file.chmod(0o700)

        worker = run.at / "transcription"
        env["FFMPEG_SKILL_WORKERS"] = str(run.at)
        job = {"engine_id": "example", "request": {}}
        stub(worker, """echo '{"ok":true,"result":[]}' > "$2" """)
        fail("transcription/infer", job, "verification")
        stub(worker, """echo '{"ok":false,"error":"engine failed"}' > "$2"; exit 1""")
        fail("transcription/infer", job, "execution")

        for code, kind in ((0, "verification"), (1, "execution")):
            stub(worker, """echo '{' > "$2"; exit """ + str(code))
            fail("transcription/infer", job, kind)

        # The browser path is relative to the project, even when invoked elsewhere.
        project = run.at / "project"
        project.mkdir()
        (project / "index.html").write_text("<html></html>")
        (project / "renderer.mjs").write_text("process.exit(1)")
        for tool in ("node", "ffmpeg", "ffprobe"):
            stub(run.at / tool, "exit 1")
        env.update(FFMPEG_SKILL_HYPERFRAMES_CLI=str(project / "renderer.mjs"),
                   HYPERFRAMES_BROWSER_PATH="local-browser")
        render["project"] = "project"
        assert "HYPERFRAMES_BROWSER_PATH" in fail("hyperframes/render", render, "dependency")
        stub(project / "local-browser", "exit 1")
        fail("hyperframes/render", render, "execution")



@case
def native_operations_share_the_same_answers_with_mcp(run):
    from mcp import Client

    examples = Path(__file__).resolve().parents[1] / "extensions" / "examples.json"
    jobs = json.loads(examples.read_text(encoding="utf-8"))
    env = {"FFMPEG_SKILL_EXTENSIONS": str(run.at / "missing"), "PATH": str(run.at)}
    contract = run(["contract", "--no-overwrite"], env=env)
    assert set(contract["providers"]) == {key.split("/")[0] for key in jobs}
    assert {op["name"] for op in contract["native"]} == jobs.keys()
    assert not any(p["located"] for p in contract["providers"].values())
    for tool in ("grid", "multicam", "join", "probe", "verify"):
        schema = next(t for t in contract["tools"] if t["name"] == tool)["input_schema"]["properties"]
        assert schema["paths" if tool == "verify" else "inputs"]["type"] == "array", tool
    failure = run(["provider/thumbnail", "doctor", "--no-overwrite"], fails=2, env=env)
    assert failure["error"]["kind"] == "dependency" and "thumbnail" in failure["error"]["message"]
    client = Client(run.program, run.at, **env)
    answers = {}
    try:
        client.ask("initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}})
        client.send("notifications/initialized", note=True)
        for name, job in jobs.items():
            request = json.dumps(job)
            cli = run([name, "-", "--no-overwrite"], env=env, stdin=request)
            mcp = client.ask("tools/call", {"name": "tool", "arguments": {"name": name, "args": [request, "--json"]}})["result"]
            assert not mcp["isError"] and json.loads(mcp["content"][0]["text"]) == cli, (name, mcp)
            answers.setdefault(name.split("/")[0], cli["result"])
            answers[name] = cli["result"]
        def score(name, job):
            request = json.dumps(job)
            cli = run([name, "-", "--no-overwrite"], env=env, stdin=request)
            remote = client.ask("tools/call", {"name": "tool", "arguments": {"name": name, "args": [request, "--json"]}})["result"]
            assert not remote["isError"] and json.loads(remote["content"][0]["text"]) == cli
            return cli["result"]

        for offset, threshold, matched in [(80, 0, 0), (20, 0, 0), (19, 0, 1), (0, 1, 1)]:
            result = score("detection/score", dict(truth=[[0, 0, 20, 20]], found=[[offset, 0, 20, 20]], threshold=threshold))
            assert result["matched"] == matched and result["precision"] == result["recall"] == matched
        assert score("detection/score", dict(truth=[[0, 0, 20, 20]], found=[[0, 0, 10, 20]], threshold=0.5))["matched"] == 1
        for step in [1, 0.1, 0.01]:
            for hypothesis in [[], [[0, 1, "A"]]]:
                result = score("diarization/score", dict(reference=[], hypothesis=hypothesis, step=step))
                assert result["der"] is None and result["reason"] == "empty_reference"
                assert result["false_alarm"] == len(hypothesis)
        result = score("diarization/score", dict(reference=[[0, 0.004, "A"]], hypothesis=[], step=0.01))
        assert result["der"] is None and result["reason"] == "reference_below_resolution"
        assert answers["diarization/score"]["der"] == 0.5 / 3
        # A phrase can start in one speaker's turn and finish in another.
        segments = [
            {"id": "a", "text": "音響", "speaker_id": "A", "start": 1, "end": 2,
             "words": [{"text": "音響", "start": 1.2, "end": 1.9}]},
            {"id": "b", "text": "設計の話", "speaker_id": "B", "start": 2, "end": 3,
             "words": [{"text": "設計の", "start": 2, "end": 2.4}, {"text": "話", "start": 2.4, "end": 3}]},
            {"id": "c", "text": "次の質問", "start": 3, "end": 4},
        ]
        query = {"phrase": "音響設計", "transcript": {"segments": segments}}
        request = json.dumps(query)
        name = "transcription/find"
        cli = run([name, "-", "--no-overwrite"], env=env, stdin=request)
        mcp = client.ask("tools/call", {"name": "tool", "arguments": {"name": name, "args": [request, "--json"]}})["result"]
        assert not mcp["isError"] and json.loads(mcp["content"][0]["text"]) == cli
        hit, = cli["result"]["hits"]
        assert hit["word_indices"] == [0, 1] and hit["segment_ids"] == ["a", "b"]
        assert hit["speaker_ids"] == ["A", "B"] and hit["speaker_id"] is None
        assert hit["context"]["after"] == "次の質問" and (hit["start"], hit["end"]) == (1.2, 2.4)
        for invalid in (dict(query, transcript="input.json"), dict(query, fuzzy=0.1), dict(query, phrase="。")):
            run([name, "-", "--no-overwrite"], env=env, stdin=json.dumps(invalid), fails=2)
        blocked = client.ask("tools/call", {"name": "tool", "arguments": {"name": "provider/thumbnail", "args": ["contract"]}})
        assert "there is no tool" in str(blocked), blocked
    finally:
        client.p.stdin.close()
        client.p.wait(timeout=20)
    a = answers
    assert a["video-editing"]["record"]["frames"] == 75
    assert a["audio-production"]["eq_file"]["gains_db"] == {"125": 3, "250": -3}
    assert a["color-grading"]["matrix"] == [[0.8, 0, 0, 0], [0, 0.9, 0, 0], [0, 0, 1, 0]]
    assert a["motion-graphics"]["rect"] == [430, 300, 200, 50]
    assert "A &amp; B<br/>次の行" in a["subtitle"]["ttml"]
    assert a["thumbnail"]["crop"] == [840, 0, 1080, 1080]
    assert [(e["source_in"], e["source_out"]) for e in a["nle-bridge"]["ranges"]] == [(20, 25), (50, 55)]
    assert [c["slides"] for c in a["slide-sync"]["chapters"]] == [[1, 2], [1]]
    assert [e["reason"] for e in a["media-analysis"]["evidence"]] == ["speech", "motion"]
    assert a["qc"]["verdict"] == "FAIL" and a["qc"]["lost"] == ["data"]
    assert a["transcription"]["matches"] == [{"from": 0, "to_exclusive": 2, "start": 0.3, "end": 1.2}]
    assert a["ingest"]["changed"] == ["clip.mp4"]
    assert a["voice-enhance"]["verdict"] == "PASS"
    assert a["detection"]["boxes"] == [None, [0, 0, 1920, 1080]]
    assert [w["speaker_id"] for w in a["diarization"]["words"]] == ["A", None]
    assert a["dubbing"]["tempo_factor"] == 1.5 and a["dubbing"]["needs_review"]
    assert a["sound-design"]["mix"][0]["offset"] == 2
    assert a["remotion-ffmpeg"]["sequences"][1] == {"from": 30, "durationInFrames": 30}
    assert a["hyperframes"]["verdict"] == "UNKNOWN" and a["hyperframes"]["missing"] == ["alpha"]
    assert a["audio-production/fillers"]["spans"] == [{"start": 0, "end": 0.5}]
    assert a["dubbing/timing"]["summary"]["unfit"] == 2
    assert a["voice-enhance/blocks"]["blocks"] == [[0, 18000], [14000, 32000]]
    assert "cue-1_x005F__x7A7A_" in a["subtitle/generate"]["text"]
    assert len(a["color-grading/legal_lut"]["text"].splitlines()) == 17**3 + 4
    assert a["qc/cuts"]["missing"] == [2] and a["qc/cuts"]["extra"] == [2.1]
    assert a["qc/word_sync"]["groups"]["1"][0]["position"] == 1
    assert a["qc/word_sync"]["unassigned"][0]["position"] == 2
    assert a["media-analysis/budget"]["effective_timeout"] == 1
    assert a["slide-sync/decide"]["page"] is None and a["slide-sync/decide"]["reason"] == "ambiguous"
    assert a["motion-graphics/lower_thirds"]["elements"][0]["parameters"]["name"] == "甲, 乙"
    assert a["detection/score"]["missed"] == [1]
    assert a["detection/cer"]["distance"] == 1
    assert a["diarization/score"]["missed"] == 0.5
    assert a["nle-bridge/export"]["edl"] == jobs["nle-bridge/import"]["edl"]
    assert a["nle-bridge/import"] == jobs["nle-bridge/export"]
    assert a["nle-bridge/diff"]["changes"][0]["after"]["record_out"] == 1805
    assert a["transcription/select"]["spans"][0]["text"] == "中"
    assert set(contract["single_operation_importers"]) == {
        "video-editing/run", "audio-production/run", "motion-graphics/run",
        "color-grading/run", "subtitle/run", "thumbnail/run",
    }
    assert not jobs.keys() & contract["media"].keys()

    def query(name, doc, fails=0):
        return run([name, "-", "--no-overwrite"], env=env, stdin=json.dumps(doc), fails=fails)

    word = {"start": 0.3747544920633644, "end": 0.38475449206336443, "position": 5}
    assert query("qc/word_sync", {"cues": [], "words": [word]})["result"]["unassigned"] == [word]
    assert query("qc/cuts", dict(jobs["qc/cuts"], detected=None))["result"]["verdict"] == "UNKNOWN"
    edl = jobs["nle-bridge/import"]
    query("nle-bridge/import", dict(edl, edl=edl["edl"].replace("00:01:00;04", "00:01:00;00")), 2)
    query("audio-production/fillers", dict(jobs["audio-production/fillers"], lexicon={}), 2)
    query("motion-graphics/lower_thirds", dict(jobs["motion-graphics/lower_thirds"], text='name\n"not closed'), 2)
    query("subtitle/generate", dict(jobs["subtitle/generate"], cues=jobs["subtitle/generate"]["cues"] * 2), 2)
    query("transcription/select", dict(jobs["transcription/select"], words=[[0, 2]]), 2)

    for name, change in [("dubbing/fit", {"cloned_voice": True}), ("color-grading/matrix", {"target": [[0, 0, 0]] * 4}),
                         ("video-editing/ripple", {"unsupported": True}), ("remotion-ffmpeg/frames", {"fps": [1, 0]})]:
        answer = run([name, "-", "--no-overwrite"], fails=2, env=env, stdin=json.dumps(dict(jobs[name], **change)))
        assert answer["error"]["kind"] == "input", answer
    zero = {"stream_counts": {"data": 0, "subtitle": 0}}
    for before, expected in [(zero, "PASS"), ({}, "UNKNOWN"), (dict(zero, data_streams=1), "UNKNOWN")]:
        job = json.dumps({"input": before, "output": zero})
        assert run(["qc/streams", "-", "--no-overwrite"], stdin=job)["result"]["verdict"] == expected


@case
def ingest_proxy_repeats_the_same_x264_picture_and_audio(run):
    # The mismatch was one chroma level in a B-frame on FFmpeg 7.1.
    run.make("-f lavfi -i testsrc2=s=320x180:r=25:d=3 -f lavfi -i sine=523:r=48000:d=3 "
             "-c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac", "signal.mp4")

    def frames(path):
        return subprocess.check_output(["ffmpeg", "-v", "error", "-xerror", "-i", str(run.at / path),
                                        "-map", "0:v:0", "-map", "0:a:0", "-f", "framemd5", "-"])

    direct = run("proxy signal.mp4 --width 160 -o direct.mp4 --x264-single-thread")
    assert direct["encoder"] == "libx264" and "-threads:v 1" in direct["commands"][0]
    reference = frames("direct.mp4")
    assert sum(row.startswith(b"0,") for row in reference.splitlines()) == 75
    assert any(row.startswith(b"1,") for row in reference.splitlines())
    for i in range(2):
        path = f"ingested-{i}.mp4"
        job = {"input": "signal.mp4", "output": path, "params": {"width": 160}}
        result = run(["ingest/proxy", "-", "--no-overwrite"], stdin=json.dumps(job))["result"]
        assert "-threads:v 1" in result["result"]["commands"][0]
        assert frames(path) == reference
    for options in ("", "--codec hevc --x264-single-thread"):
        plan = run(f"proxy signal.mp4 -o planned.mp4 --dry-run {options}")
        assert "-threads:v 1" not in plan["commands"][0]


@case
def nothing_is_left_behind_the_last_word(run):
    def ask(name, doc):
        return run([name, "-", "--no-overwrite"], stdin=json.dumps(doc))["result"]

    # The words were timed on a length a little under that of the film.
    words = [dict(start=.1, end=.6, text="stays"), dict(start=4.4, end=4.98, text="goes")]
    chosen = ask("transcription/select", dict(mode="remove", words=[[1, 1]], transcript=dict(
        duration=4.98, language="en", segments=[dict(id="a", start=.1, end=4.98, text="stays goes", words=words)])))
    events = ask("video-editing/ripple", dict(rate="25/1", frames=125, job=dict(spans=chosen["spans"])))["events"]
    assert len(events) == 1 and events[0]["source_in"]["frame"] == 0, events


@case
def a_project_keeps_chapters_and_says_what_it_leaves_out(run):
    (run.at / "s.srt").write_text("1\n00:00:00,500 --> 00:00:01,500\nhello\n", encoding="utf-8")
    (run.at / "c.txt").write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=A\n"
                                  "[CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=4000\ntitle=B\n", encoding="utf-8")
    run.make("-f lavfi -i testsrc2=s=320x180:r=25:d=4 -f lavfi -i sine=d=4 -i s.srt -i c.txt -map 0:v -map 1:a -map 2 "
             "-map_metadata 3 -c:v libx264 -c:a aac -c:s mov_text", "carried.mp4")
    zoom = dict(start=1, end=2, scale=1.2, subject=dict(x=20, y=20, width=80, height=45))
    quick = dict(segments=[dict(start=1, end=3, label="c")], rules=dict(c=dict(speed=2)))
    for kind, params, starts in (("PUNCH_IN", zoom, [0, 2]), ("CONDENSE", quick, [0, 1.5])):
        steps = [dict(id="z", type=kind, input="a", params=params), dict(id="s", type="SPEED", input="z", params=dict(factor=2))]
        doc = run(["video-editing/run", "-", "--no-overwrite"], stdin=json.dumps(dict(schema="video-editing/request@1", project=dict(
            id="p", sources=[dict(id="a", path="carried.mp4")], operations=steps,
            outputs=[dict(id="one", operation="z", path=kind + ".mp4"), dict(id="two", operation="s", path=kind + "-2.mp4")]))))["result"]
        for out, part in zip(doc["outputs"], (1, 2)):
            got = [(c["start"], c["title"]) for c in out["probe"]["chapters"]]
            assert len(got) == 2 and all(abs(g[0] - s / part) < .05 for g, s in zip(got, starts)), (kind, got)
            assert got[1][1] == "B" and out["notes"] == ["z (%s) leaves out subtitles of its input" % kind], (got, out.get("notes"))
        assert doc["operations"][0]["source_carry"]["dropped"] == [dict(item="subtitles", reason="not_carried")]
    # of two clips the second one's chapters go, whatever becomes of the first one's
    two = [dict(id="a", path="carried.mp4"), dict(id="b", path="carried.mp4")]
    doc = run(["video-editing/run", "-", "--no-overwrite"], stdin=json.dumps(dict(schema="video-editing/request@1", project=dict(
        id="p", sources=two, operations=[dict(id="j", type="CONCAT", inputs=["a", "b"], params={})],
        outputs=[dict(id="one", operation="j", path="both.mp4")]))))["result"]
    left = [d["item"] for d in doc["operations"][0]["source_carry"]["dropped"]]
    assert len(doc["outputs"][0]["probe"]["chapters"]) < 4 and "chapters" in left, (left, doc["outputs"][0]["probe"]["chapters"])


@case
def specialist_media_round_trip_and_refusals(run):
    def query(name, doc, fails=0):
        return run([name, "-", "--no-overwrite"], stdin=json.dumps(doc), fails=fails)

    dest = run.at / "offloaded.mp4"
    job = {"input": "a.mp4", "output": dest.name}
    assert query("ingest/copy", job)["result"]["verified"]
    assert dest.read_bytes() == (run.at / "a.mp4").read_bytes()
    assert abs(dest.stat().st_mtime - (run.at / "a.mp4").stat().st_mtime) < 2
    query("ingest/copy", job, 2)
    job["params"] = {"resume": True}
    assert query("ingest/copy", job)["result"]["resumed"]
    dest.write_bytes(b"changed after copy")
    query("ingest/copy", job, 2)
    assert dest.read_bytes() == b"changed after copy"
    query("ingest/copy", dict(job, output="a.mp4"), 2)
    card = run.at / "camera_card"
    (card / "CLIP" / "EMPTY").mkdir(parents=True)
    (card / "CLIP" / "one.mp4").write_bytes(b"one")
    os.utime(card / "CLIP" / "one.mp4", (1700000000, 1700000000))
    assert query("ingest/copy", {"input": "camera_card", "output": "safe", "params": {"recursive": True}})["result"]["verified"]
    assert (run.at / "safe" / "CLIP" / "EMPTY").is_dir()
    assert int((run.at / "safe" / "CLIP" / "one.mp4").stat().st_mtime) == 1700000000

    run.make("-f lavfi -i sine=frequency=523:sample_rate=48000:d=3", "loop-source.wav")
    job = {"input": "loop-source.wav", "output": "loop-bed.wav", "params": {"duration": 2, "search": 0}}
    loop = query("sound-design/loop-bed", job)["result"]
    assert loop["seam"]["passed"] and loop["loop"]["frames"] == 96000, loop
    run.make("-f lavfi -i anoisesrc=a=0.3:r=48000:seed=4:d=4", "wind.wav")
    query("sound-design/loop-bed", dict(input="wind.wav", output="wind-bed.wav", params=dict(duration=2, search=0, crossfade=.5)))
    level = [float(line.split("=")[1]) for line in subprocess.check_output(
        ["ffmpeg", "-v", "error", "-i", "wind-bed.wav", "-af", "asetnsamples=4800,astats=metadata=1:reset=1,"
         "ametadata=print:key=lavfi.astats.Overall.RMS_level:file=-", "-f", "null", "-"], cwd=run.at, text=True).splitlines() if "=" in line]
    assert max(level) - min(level) < 1, level
    query("sound-design/loop-bed", dict(job, output="too-long.wav", params={"duration": 10}), 2)
    assert not (run.at / "too-long.wav").exists()
    test = {"input": job["input"], "params": {"seams": [0.1]}}
    assert not query("sound-design/seam-check", test)["result"]["passed"]
    # The jump cancels completely in a mono downmix.
    run.make("-f lavfi -i aevalsrc='0.8*gte(t\\,1.5)|-0.8*gte(t\\,1.5)':s=48000:d=3", "opposed.wav")
    seam = query("sound-design/seam-check", {"input": "opposed.wav", "params": {"seams": [1.5]}})["result"]
    assert not seam["passed"] and len(seam["seams"][0]["channels"]) == 2, seam
    fillers = {"words": [{"start": 1, "end": 1.5, "text": "Ｕｍ…"}], "lexicon": {"presets": ["en"]}}
    answer = query("audio-production/filler_remove", dict(job, output="short.wav", params=fillers))["result"]
    assert answer["plan"]["selection"]["spans"] == [{"start": 1, "end": 1.5}]
    assert abs(answer["probe"]["duration"] - 2.5) < 0.001

    request = {"input": "a.mp4", "output": "media-trim.mp4", "params": {"start": 0.2, "end": 1.2}}
    query("video-editing/trim", dict(request, params=dict(request["params"], extra=0)), 2)
    query("video-editing/trim", dict(request, dry_run=True))
    assert not (run.at / request["output"]).exists()
    answer = query("video-editing/trim", request)["result"]
    assert abs(answer["probe"]["duration"] - 1) < 0.05
    assert answer["probe"]["stream_counts"] == {"audio": 1, "video": 1, "data": 0, "subtitle": 0}
    project = {"id": "demo", "sources": [{"id": "cam", "path": "a.mp4"}],
               "operations": [{"id": "e", "type": "TRIM", "params": request["params"], "input": "cam"}],
               "outputs": [{"id": "clip", "path": "imported.mp4", "operation": "e"}]}
    req = {"schema": "video-editing/request@1", "project": project}
    query("video-editing/run", dict(req, project=dict(project, operations=project["operations"] * 2)), 2)
    assert not (run.at / "imported.mp4").exists()
    answer = query("video-editing/run", req)["result"]
    assert answer["route"] == "video-editing/trim"
    assert (run.at / "imported.mp4").read_bytes() == (run.at / "media-trim.mp4").read_bytes()


@case
def multi_source_graph_and_source_timing(run):
    def query(job, status=0):
        return run(["video-editing/run", "-", "--no-overwrite"], stdin=json.dumps(job), fails=status)

    sequence = dict(id="edit", type="CONCAT", inputs=["b", "take", "b"])
    clip = dict(id="take", type="TRIM", input="a", params=dict(start=1, end=2))
    project = dict(id="demo", sources=[dict(id="a", path="a.mp4"), dict(id="b", path="b.mp4")],
                   operations=[sequence, clip],
                   outputs=[dict(id="film", path="full.mp4", operation="edit"),
                            dict(id="short", path="take.mp4", operation="take")])
    timing = {"a": {"words": [dict(start=.2, end=.3, text="out"), dict(start=1.25, end=1.5, text="in")],
                    "subtitles": [dict(start=.2, end=1.5, text="cross")]},
              "b": {"words": [dict(start=.1, end=.2, text="twice")]}}
    job = {"schema": "video-editing/request@1", "project": project, "timing": timing}
    for bad in [dict(sequence, inputs=["b", "gone"]), dict(sequence, inputs=["edit", "b"]),
                dict(sequence, params={"transition": {"type": "stinger", "stinger": "a"}}),
                dict(sequence, params={"unexpected": True})]:
        query(dict(job, project=dict(project, operations=[clip, bad])), 2)
        assert not any((run.at / name).exists() for name in ("full.mp4", "take.mp4"))
    query(dict(job, timing={"unknown": {}}), 2)
    query(dict(job, project=dict(project, outputs=project["outputs"] * 2)), 2)
    (run.at / "take.mp4").write_bytes(b"keep")
    query(job, 2)
    assert (run.at / "take.mp4").read_bytes() == b"keep" and not (run.at / "full.mp4").exists()
    (run.at / "take.mp4").unlink()
    doc = query(job)["result"]
    assert [op["operation"] for op in doc["operations"]] == ["take", "edit"]
    full, take = doc["outputs"]
    assert full["probe"]["video"]["nb_frames"] == 175
    assert take["probe"]["video"]["nb_frames"] == 25
    assert [v["source"] for v in full["timeline"]["tracks"][0]["segments"]] == ["b", "a", "b"]
    assert [v["start"] for v in full["timing"]["words"]] == [.1, 3.25, 4.1], full["timing"]
    assert full["timing"]["subtitles"] == [dict(start=3, end=3.5, source="a", text="cross")]
    assert take["timing"]["words"][0]["start"] == .25
    query(job, 2)
    assert not list(run.at.glob(".ffskill-*"))


@case
def ducking_repeats_and_multitrack_projects(run):
    run.make("-f lavfi -i sine=frequency=440:sample_rate=48000:d=3", "key.wav")
    run.make("-f lavfi -i sine=frequency=1320:sample_rate=48000:d=3", "bed.wav")
    results = []
    for i in range(3):
        dest = f"duck-{i}.wav"
        doc = run(f"audio key.wav --music bed.wav --music-volume 0 --duck --duck-amount 8 -o {dest}")
        command = doc["commands"][0]
        assert "asetnsamples=n=1024:p=0[mwet]" in command and "asetnsamples=n=1024:p=0[key]" in command
        results.append((run.at / dest).read_bytes())
    assert results[0] == results[1] == results[2]

    run.make("-f lavfi -i anullsrc=r=48000:cl=mono:d=3", "silent-key.wav")

    def pcm(path):
        return subprocess.check_output(["ffmpeg", "-v", "error", "-i", path, "-ar", "48000", "-ac", "1",
                                        "-f", "s16le", "-"], cwd=run.at)

    preview = run("audio key.wav --music bed.wav --duck --duck-amount 0 --dry-run -o preview.wav")
    assert "[mspeech]volume=0[mcut]" in preview["commands"][0], preview
    for voice, amount in [("key", 0), ("silent-key", 8)]:
        mix = f"audio {voice}.wav --music bed.wav --music-volume 0"
        run(mix + " -o plain.wav")
        ref = pcm("plain.wav")
        assert len(ref) == 3 * 48000 * 2 and any(ref)
        for i in range(2):
            run(mix + f" --duck --duck-amount {amount} -o checked.wav")
            samples = pcm("checked.wav")
            assert len(samples) == len(ref) and samples == ref, (voice, len(samples), len(ref))

    # Keep a short replacement's mix boundary even when the output is longer.
    run.make("-f lavfi -i sine=frequency=380:sample_rate=48000:d=1", "short-voice.wav")
    mix = "audio key.wav --replace short-voice.wav --music bed.wav --music-volume 0"
    run(mix + " -o plain.wav")
    run(mix + " --duck --duck-amount 0 -o checked.wav")
    ref = pcm("plain.wav")
    assert len(ref) == 3 * 48000 * 2 and any(ref) and not any(ref[48000 * 2:])
    assert pcm("checked.wav") == ref

    def query(kind, p, fails=0):
        project = dict(project_id="mix", sources=[dict(source_id=x, path=x + ".wav") for x in ("key", "bed")],
                       tracks=[dict(track_id=x, source_id=x) for x in ("key", "bed")],
                       operations=[dict(op_id="main", type=kind, inputs=["track:key", "track:bed"], parameters=p)],
                       outputs=[dict(output_id="one", operation="op:main", format="wav", path=kind + ".wav")])
        job = {"schema": "audio-production/request@1", "project": project}
        return run(["audio-production/run", "-", "--no-overwrite"], stdin=json.dumps(job), fails=fails)
    query("MIX_TRACKS", dict(duck=dict(input=1, amount_db=8)), 2)
    query("MIX_AT", dict(starts=[1, 0]), 2)
    query("MIX", dict(duck=dict(input=1, amount_db=8)))
    assert (run.at / "MIX.wav").read_bytes() == results[0]
    response = query("AUTOMIX", dict(window_ms=24, max_gain_rate_db_per_s=200))
    assert response["result"]["operations"][0]["measurements"]["samples"] == 144000
    response = query("MIX_AT", dict(starts=[0, .5], levels=[{"pan": -1}, {"pan": 1}]))
    assert response["result"]["outputs"][0]["probe"]["audio"]["channels"] == 2
    import wave
    with wave.open(str(run.at / "MIX_AT.wav"), "rb") as wav:
        assert wav.getnframes() == 144000
        quiet, sounding = wav.readframes(24000), wav.readframes(24000)
        assert not any(quiet[2::4]) and not any(quiet[3::4]) and any(sounding[3::4])


@case
def sound_between_project_steps_is_not_cut_off(run):
    # Ten times as loud and back again: the sound between the two steps was sixteen bits and lost its tops.
    from array import array
    run.make("-f lavfi -i sine=frequency=440:sample_rate=48000:duration=1,volume=6 -ac 1", "loud.wav")

    def samples(path):
        raw = subprocess.check_output(["ffmpeg", "-v", "error", "-i", path, "-f", "s16le", "-"], cwd=run.at)
        found = array("h", raw)
        if sys.byteorder != "little":
            found.byteswap()
        return found

    def ask(path, *steps, source="loud.wav"):
        ops = [dict(op_id=f"o{i}", type=kind, inputs=refs, parameters=p) for i, (kind, refs, p) in enumerate(steps)]
        project = dict(project_id="mix", sources=[dict(source_id="a", path=source)],
                       tracks=[dict(track_id="a", source_id="a")], operations=ops,
                       outputs=[dict(output_id="one", operation=f"op:o{len(ops) - 1}", format="wav", path=path)])
        job = {"schema": "audio-production/request@1", "project": project}
        return run(["audio-production/run", "-", "--no-overwrite"], stdin=json.dumps(job))["result"]["outputs"][0]

    loud, back = ("GAIN", ["track:a"], dict(gain_db=20)), dict(gain_db=-20)
    sound = samples("loud.wav")
    for path, steps in [("gain.wav", [loud, ("GAIN", ["op:o0"], back)]),
                        ("mixed.wav", [loud, ("AUTOMIX", ["op:o0", "op:o0"], dict(window_ms=24, max_gain_rate_db_per_s=200)),
                                       ("GAIN", ["op:o1"], dict(gain_db=-23.0103))])]:
        out = ask(path, *steps)
        made = samples(path)
        scale = max(made) / max(sound)
        assert len(made) == len(sound) and "notes" not in out, out
        assert abs(scale - 1) < 0.01, (path, scale)
        assert max(abs(x - y * scale) for x, y in zip(made, sound)) < 3, (path, scale)
        assert out["probe"]["audio"]["codec"] == "pcm_s16le", out
    # Twenty times as loud is above 0 LUFS, more than FFmpeg's loudness filter takes.
    ask("levelled.wav", ("GAIN", ["track:a"], dict(gain_db=26)), ("NORMALIZE", ["op:o0"], dict(target_lufs=-23, true_peak_db=-2)))
    made = samples("levelled.wav")
    scale = max(made) / max(sound)
    assert len(made) == len(sound) and scale > 0.05, (len(made), scale)
    # The filter's change of sample rate reaches the last few samples of the file.
    assert max(abs(x - y * scale) for x, y in zip(made[:-100], sound)) < 3, scale
    # Six channels go through the same steps.
    run.make("-f lavfi -i sine=frequency=440:sample_rate=48000:duration=1 -af pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0 "
             "-c:a pcm_s16le", "six.wav")
    for path, last in [("six_gain.wav", ("GAIN", ["op:o0"], dict(gain_db=-3))),
                       ("six_level.wav", ("NORMALIZE", ["op:o0"], dict(target_lufs=-23, true_peak_db=-2)))]:
        out = ask(path, ("GAIN", ["track:a"], dict(gain_db=-3)), last, source="six.wav")
        assert out["probe"]["audio"]["channels"] == 6, out
    # What is still over full scale at the end is said.
    out = ask("over.wav", ("GAIN", ["track:a"], dict(gain_db=3)), ("GAIN", ["op:o0"], dict(gain_db=3)))
    assert "over full scale" in out["notes"][0], out


@case
def recursive_ingest_rechecks_existing_files(run):
    import xml.etree.ElementTree as ET

    src, out = run.at / "card", run.at / "backup"
    (src / "a & b").mkdir(parents=True)
    (src / "a & b" / "empty.txt").write_bytes(b"")
    (src / "clip").write_bytes(b"test")
    (src / "z.txt").write_bytes(b"last")
    out.mkdir()
    (out / "clip").write_bytes(b"lost")

    def copy(resume, code=0):
        payload = dict(input="card", output="backup", params=dict(recursive=True, resume=resume))
        return run(["ingest/copy", "-", "--no-overwrite"], stdin=json.dumps(payload), fails=code)
    copy(True, 2)
    assert (out / "clip").read_bytes() == b"lost"
    assert not (out / "ingest-manifest.json").exists()
    assert not (out / "ascmhl").exists()
    # The inventory is ordered. Verified files before the conflict remain
    # available for resume. Later files still need to be transferred.
    assert (out / "a & b" / "empty.txt").read_bytes() == b""
    assert not (out / "z.txt").exists()
    (out / "clip").write_bytes(b"test")
    os.utime(src / "clip", (1_500_000_000, 1_500_000_000))
    copy(False, 2)
    report = copy(True)["result"]
    assert report["verified"] and report["files"] == 3 and report["resumed"] == 2, report
    # a file that was there already has the day it was shot as well
    assert int((out / "clip").stat().st_mtime) == 1_500_000_000
    assert (out / "z.txt").read_bytes() == b"last"
    assert (out / "a & b" / "empty.txt").read_bytes() == b""
    ET.parse(out / "ascmhl" / "ascmhl_chain.xml")
    copy(True, 2)


@case
def a_camera_that_loses_frames_or_stops_keeps_the_others_in_time(run):
    """The brightness says what moment is shown: every frame of the film has to show its own."""
    scene = "color=black:s=160x90:r={}:d={},format=yuv420p,geq=lum='16+20*(T+{})':cb=128:cr=128"
    run.make('-f lavfi -i anoisesrc=d=10:c=pink:a=0.4:seed=5:r=48000 -af tremolo=f=0.7:d=0.8', "cams_said.wav")
    coded = "-c:v libx264 -preset ultrafast -crf 1 -c:a aac"
    run.make(f'-f lavfi -i "{scene.format(25, 10, 0)}" -i cams_said.wav {coded}', "cams_first.mp4")
    lost = "select='not(between(n,75,84))'"
    run.make(f'-f lavfi -i "{scene.format(25, 10, 0)}" -i cams_said.wav -vf "{lost}" -fps_mode vfr {coded}', "cams_gap.mp4")
    run.make(f'-f lavfi -i "{scene.format(25, 10, 0)},{lost},setpts=N/25/TB" -i cams_said.wav {coded}', "cams_shorter.mp4")
    run.make("-i cams_first.mp4 -t 5 -c copy", "cams_stops.mp4")
    run.make(f'-f lavfi -i "{scene.format(30, 9, 0.513)}" -ss 0.513 -i cams_said.wav -t 9 {coded}', "cams_later.mp4")

    def film(camera, switch):
        doc = run(f"multicam cams_first.mp4 {camera} -o cams_film.mp4 --switch {switch}")
        text = subprocess.run(["ffmpeg", "-v", "error", "-i", "cams_film.mp4", "-vf", "signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-",
                               "-fps_mode", "passthrough", "-f", "null", "-"], cwd=run.at, capture_output=True, text=True, check=True).stdout
        times = [float(t) for t in re.findall(r"pts_time:([\d.]+)", text)]
        shown = [(float(y) - 16) / 20 for y in re.findall(r"YAVG=([\d.]+)", text)]
        assert len(times) == 250, (camera, switch, len(times))
        return doc, [b - a for a, b in zip(times, shown)]

    # the shot of the camera ends in its gap, begins in it, or holds it
    for switch in ("0-3:1,3-10:0", "0-3.2:0,3.2-6:1,6-10:0", "0-3.1:0,3.1-3.3:1,3.3-10:0", "3", "0.7"):
        _, off = film("cams_gap.mp4", switch)
        assert max(map(abs, off[90:])) < 0.09 and sum(abs(v) > 0.09 for v in off) <= 10, (switch, max(off), min(off))
    # a shot of less than a frame takes none: the three of them put the rest 0.12 s late
    for switch in ("0.7", "1.234", "1-1.01:1,2-2.01:1,3-3.01:1", "0-0.01:1,1-1.01:1,2-2.01:1"):
        _, off = film("cams_later.mp4", switch)
        assert max(map(abs, off)) < 0.09, (switch, max(off), min(off))
    doc, off = film("cams_stops.mp4", "2")
    assert max(map(abs, off)) < 0.09 and [c for *_, c in doc["cuts"]] == [0, 1, 0, 0, 0], (doc["cuts"], max(off))
    assert [f["code"] for f in doc["diagnostics"]["fallbacks"]] == ["camera_ended"], doc["diagnostics"]
    # a rate that is measured a little beside the one that is written: as many frames as the written one has
    run.make('-f lavfi -i anoisesrc=d=200:c=pink:a=0.4:seed=6:r=48000 -af tremolo=f=0.7:d=0.8', "cams_long.wav")
    run.make(f"-f lavfi -i testsrc2=s=64x36:r=25:d=200 -i cams_long.wav {coded}", "cams_even.mp4")
    run.make("-itsscale 1.0007 -i cams_even.mp4 -i cams_long.wav -map 0:v -map 1:a -c:v copy -c:a aac -shortest", "cams_near.mp4")
    run("multicam cams_near.mp4 cams_even.mp4 -o cams_film.mp4 --switch 20")
    streams = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "stream=duration", "-of", "json", "cams_film.mp4"], cwd=run.at))["streams"]
    lengths = [float(s["duration"]) for s in streams]
    assert abs(lengths[0] - lengths[1]) < 0.05, lengths
    # frames that are gone without a trace in the times cannot be put right, but it is said
    doc, _ = film("cams_shorter.mp4", "2")
    assert "cams_shorter.mp4 ends 0.40 s before its sound" in " ".join(doc["notes"]), doc["notes"]


@case
def every_shot_of_a_film_has_its_place_and_its_camera(run):
    coded = "-c:v libx264 -preset ultrafast -crf 5 -c:a aac"
    run.make("-f lavfi -i anoisesrc=d=10:c=pink:a=0.4:seed=5:r=48000 -af tremolo=f=0.7:d=0.8", "shots_said.wav")
    run.make(f"-f lavfi -i color=red:s=160x90:r=25:d=10 -i shots_said.wav {coded}", "shots_red.mp4")
    run.make(f"-f lavfi -i color=red:s=160x90:r=25:d=5 -i shots_said.wav {coded}", "shots_short.mp4")
    run.make(f"-f lavfi -i color=blue:s=160x90:r=25:d=9.9 -ss 0.01 -i shots_said.wav -t 9.9 {coded}", "shots_blue.mp4")

    def film(first, switch, more=""):
        doc = run(f"multicam {first} shots_blue.mp4 -o shots_film.mp4 --switch {switch} {more}")
        text = subprocess.run(["ffmpeg", "-v", "error", "-i", "shots_film.mp4", "-vf", "signalstats,metadata=print:key=lavfi.signalstats.UAVG:file=-",
                               "-f", "null", "-"], cwd=run.at, capture_output=True, text=True, check=True).stdout
        return doc, "".join("b" if float(u) > 150 else "r" for u in re.findall(r"UAVG=([\d.]+)", text))

    # less than a frame before the first shot belongs to nobody: its camera begins there, and not at 0
    doc, shown = film("shots_red.mp4", "0.01-9:1")
    assert shown == "b" * 225 + "r" * 25 and doc["cuts"][0] == [0.01, 9.0, 1], (shown, doc["cuts"])
    # camera 0 has no picture after 5 s: its last one stays, and the shot after it is where it belongs
    doc, shown = film("shots_short.mp4", "2-3:1,6-7:1")
    assert shown == "r" * 50 + "b" * 25 + "r" * 75 + "b" * 25 + "r" * 75, (len(shown), shown)
    stays = re.findall(r"its last picture stays from ([\d.]+) to ([\d.]+)s", " ".join(doc["notes"]))
    assert stays == [("5.00", "6.00"), ("7.00", "10.00")], doc["notes"]
    # and it is the last one too in a film of fewer pictures: this camera is blue for its last second only
    run.make(f"-f lavfi -i color=red:s=160x90:r=25:d=4 -f lavfi -i color=blue:s=160x90:r=25:d=1 -i shots_said.wav "
             f"-filter_complex [0:v][1:v]concat=n=2[v] -map [v] -map 2:a {coded}", "shots_turns.mp4")
    doc, shown = film("shots_turns.mp4", "6-7:1", "--fps 1")
    assert shown == "r" * 4 + "b" * 6, shown


@case
def a_camera_that_began_late_is_shown_from_there(run):
    coded = "-c:v libx264 -preset ultrafast -crf 5 -c:a aac"
    run.make("-f lavfi -i anoisesrc=d=10:c=pink:a=0.4:seed=7:r=48000 -af tremolo=f=0.6:d=0.8", "late_said.wav")
    run.make(f"-f lavfi -i color=red:s=160x90:r=25:d=10 -i late_said.wav {coded}", "late_red.mp4")
    def film(late, switch, sound_first=False, more="", lasts=10):
        # a camera that began that late, or only its picture, and what is shown: b, or r for camera 0
        clip = f"-f lavfi -i color=blue:s=160x90:r=25:d={lasts - late} -ss {0 if sound_first else late} -i late_said.wav"
        run.make(f"-itsoffset {late} {clip} -t 10 -fps_mode passthrough {coded}" if sound_first else f"{clip} -t {10 - late} {coded}", "late_blue.mp4")
        doc = run(f"multicam late_red.mp4 late_blue.mp4 -o late_film.mp4 --overwrite {switch} {more}")
        text = subprocess.run(["ffmpeg", "-v", "error", "-i", "late_film.mp4", "-vf", "signalstats,metadata=print:key=lavfi.signalstats.UAVG:file=-",
                               "-f", "null", "-"], cwd=run.at, capture_output=True, text=True, check=True).stdout
        shown = "".join("b" if float(u) > 150 else "r" for u in re.findall(r"UAVG=([\d.]+)", text))
        told = [(x["start"], x["end"], x["camera"]) for x in doc.get("diagnostics", {}).get("fallbacks", []) if x["code"] == "camera_not_started"]
        return [(k, len(list(g))) for k, g in itertools.groupby(shown)], told

    # less than a picture late: it is there from the start. 2 s late: from 2 s, and not never
    def in_project():
        return sum(c["out"] - c["in"] for c in json.loads((run.at / "late.json").read_text())["clips"])

    assert film(0.01, "--switch 0-7:1", more="--write-project late.json") == ([("b", 175), ("r", 75)], [])
    assert abs(in_project() - 10) < 0.002, in_project()
    assert film(2, "--switch 0-7:1") == ([("r", 50), ("b", 125), ("r", 75)], [(0.0, 2.0, 0)])
    # no flash of camera 0 before it, and none of the late camera at the end of its shot
    assert film(0.1, "--switch 0-7:1", more="--write-project late.json") == ([("b", 175), ("r", 75)], [(0.0, 0.12, 1)])
    assert abs(in_project() - 10) < 0.002, in_project()
    assert film(7.5, "--auto 4") == ([("r", 250)], [(4.0, 8.0, 0)])
    # nor when its picture is over right after it began
    assert film(2, "--switch 0-7:1", lasts=2.2) == ([("r", 250)], [(0.0, 7.0, 0)])
    # the picture alone is late: it does not stand still until it begins
    assert film(3, "--switch 0-7:1", sound_first=True) == ([("r", 75), ("b", 100), ("r", 75)], [(0.0, 3.0, 0)])


@case
def a_pause_in_which_the_screen_changes_can_stay(run):
    # sound but for 2-5, 6.5-9 and 11-14; the pointer moves all the time, a window opens at 7
    run.make("""-f lavfi -i color=0xE8E8E8:s=640x360:r=25:d=16 -f lavfi -i color=0x202020:s=16x16:r=25 -f lavfi -i sine=440:d=16
             -filter_complex "[0][1]overlay=x='100+40*t':y='150+5*sin(3*t)':shortest=1,drawbox=x=300:y=50:w=150:h=120:c=0x3060A0:t=fill:enable='gte(t,7)'[v];
             [2]volume='if(between(t,2,5)+between(t,6.5,9)+between(t,11,14),0,1)':eval=frame[a]" -map [v] -map [a]
             -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac""", "screen.mp4")
    plain, stays = (run("silence screen.mp4 --list" + more) for more in ("", " --keep-moving"))
    assert "kept_moving" not in plain and len(plain["keep"]) == 4, plain["keep"]
    (one,) = stays["kept_moving"]
    assert len(stays["keep"]) == 3 and stays["silences"] == plain["silences"], stays["keep"]
    assert one["start"] < 7 <= one["changes_at"] < 7.4 and one["end"] < 9.1, one
    # the change is in the part of the silence that stays beside the sound: the rest of it stays too
    (late,) = run("silence screen.mp4 --list --keep-moving --margin-tail 1")["kept_moving"]
    assert abs(late["changes_at"] - one["changes_at"]) < 0.01, late
    assert abs(run("silence screen.mp4 --keep-moving -o kept.mp4")["probe"]["duration"] - stays["kept_duration"]) < 0.1

    # the same with somebody talking, in one call of edit
    said = Path(__file__).resolve().parents[1] / "crates/senses/tests/hesitating.s16"
    run.make(f"""-f s16le -ar 16000 -ac 1 -i {shlex.quote(said.as_posix())} -filter_complex "asplit=3[a][b][c];[a]atrim=0:3.2,asetpts=N/SR/TB[x];
             [b]atrim=0:3.2,asetpts=N/SR/TB[y];[c]atrim=0:3.2,asetpts=N/SR/TB[z];aevalsrc=0:d=2.5:s=16000,asplit[g][h];
             [x][g][y][h][z]concat=n=5:v=0:a=1" """, "said.wav")
    run.make("""-f lavfi -i color=0xE8E8E8:s=640x360:r=25:d=14.6 -i said.wav -vf "drawbox=x=300:y=50:w=150:h=120:c=0x3060A0:t=fill:enable='gte(t,4)'"
             -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest""", "shown.mp4")
    plain, stays = (run("edit shown.mp4 --no-pauses -o cut.mp4" + more) for more in ("", " --keep-moving"))
    assert 2 < stays["seconds"] - plain["seconds"] < 3, (plain, stays)
    assert any("a pause in which the picture changes" in d for d in stays["did"]), stays["did"]
    # a window that opens just after the last word, in the part of the silence that stays anyway
    run.make(f"-f s16le -ar 16000 -ac 1 -i {shlex.quote(said.as_posix())} -af atrim=0:3.2,apad=pad_dur=3", "last.wav")
    run.make("""-f lavfi -i color=0xE8E8E8:s=640x360:r=25:d=6.2 -i last.wav -vf "drawbox=x=300:y=50:w=150:h=120:c=0x3060A0:t=fill:enable='gte(t,3.2)'"
             -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac""", "last.mp4")
    long = []
    for more in ("", " --keep-moving"):
        did = run(f"edit last.mp4 --no-pauses{more} -o cut.mp4")["did"]
        long.append(run("probe cut.mp4")["duration"])
    assert any("a pause in which" in d for d in did) and long[1] - long[0] > 2.5, (did, long)
    # a recording that holds a picture only where something changes, and one whose picture ends before its sound
    run.make("-i screen.mp4 -vf select='eq(n\\,0)+eq(n\\,175)+eq(n\\,399)' -fps_mode vfr -c:v libx264 -preset ultrafast -c:a copy", "seldom.mp4")
    run.make("-i seldom.mp4 -i screen.mp4 -map 0:v -map 1:a -c copy -t 16", "seldom.mkv")
    for name in ("seldom.mp4", "seldom.mkv"):
        (one,) = run(f"silence {name} --list --keep-moving")["kept_moving"]
        assert one["start"] < 7 <= one["changes_at"] < 7.4, one
    run.make("-t 4 -i screen.mp4 -i screen.mp4 -map 0:v -map 1:a -c copy", "short.mp4")
    assert run("silence short.mp4 --list --keep-moving")["kept_moving"] == []
    # talk that begins at once leaves a pause too short for a picture of it
    run.make("-ss 0.1 -i shown.mp4 -c:v libx264 -preset ultrafast -c:a aac", "soon.mp4")
    assert any("a pause in which" in d for d in run("edit soon.mp4 --no-pauses --keep-moving -o cut.mp4")["did"])
    # the change is outside of what a first call left: one call would see it, so none is said
    run("edit shown.mp4 --frame 9:16 --focus left -o tall.mp4")
    assert "in none of the pauses" in " ".join(run("edit tall.mp4 --no-pauses --keep-moving -o cut.mp4")["did"])
    assert "one call" not in run.said, run.said
    # it says which pauses stay: without pauses to take out, or without a picture, it says nothing
    run("edit shown.mp4 --keep-moving -o cut.mp4", fails=1)
    run("edit said.wav --no-pauses --keep-moving -o cut.wav", fails=1)
    run.make("-f lavfi -i anullsrc=r=16000:cl=mono -t 2", "nothing.wav")
    run("edit nothing.wav --no-pauses --keep-moving -o cut.wav", fails=1)
    run("silence said.wav --keep-moving -o cut.wav", fails=1)
    run("silence shown.mp4 --filler --words w.json --keep-moving -o cut.mp4", fails=1)


@case
def a_screen_that_hangs_can_stay(run):
    # somebody talks, 2.5 s of silence in which nothing moves, twice over
    said = Path(__file__).resolve().parents[1] / "crates/senses/tests/hesitating.s16"
    run.make(f"""-f s16le -ar 16000 -ac 1 -i {shlex.quote(said.as_posix())} -filter_complex "asplit=3[a][b][c];[a]atrim=0:3.2,asetpts=N/SR/TB[x];
             [b]atrim=0:3.2,asetpts=N/SR/TB[y];[c]atrim=0:3.2,asetpts=N/SR/TB[z];aevalsrc=0:d=2.5:s=16000,asplit[g][h];
             [x][g][y][h][z]concat=n=5:v=0:a=1" """, "said.wav")
    run.make("""-f lavfi -i color=0xE8E8E8:s=640x360:r=25:d=14.6 -i said.wav -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest""", "still.mp4")
    plain = run("edit still.mp4 --no-pauses -o cut.mp4")
    some = run("edit still.mp4 --no-pauses --protect 3.8-5.3 -o cut.mp4")
    assert abs(some["seconds"] - plain["seconds"] - 1.5) < 0.1 and any("3.8 s to 5.3 s" in d for d in some["did"]), (plain, some)
    # both, said once or twice
    both = [run(f"edit still.mp4 --no-pauses {more} -o cut.mp4")["seconds"]
            for more in ("--protect 3.8-5.3,9.6-10.9", "--protect 3.8-5.3 --protect 9.6-10.9")]
    assert abs(both[0] - plain["seconds"] - 2.8) < 0.1 and both[0] == both[1], both
    # a stretch that begins a little after the speech and ends a little before it leaves no jump behind: as good as one over all of it
    near = [run(f"edit still.mp4 --no-pauses --protect {t} -o cut.mp4")["seconds"] for t in ("3.2-6.05", "2.7-6.4")]
    assert abs(near[0] - near[1]) < 0.05 and near[0] - plain["seconds"] > 2, (near, plain)
    # what is named to go goes, and nothing comes back from outside of what is used
    less = run("edit still.mp4 --no-pauses --protect 3.8-5.3 --cut 4-5 -o cut.mp4")
    assert abs(less["seconds"] - plain["seconds"] - 0.5) < 0.1, less
    tight = run("edit still.mp4 --no-pauses --only 0-4.3 --protect 3.8-5.3 -o cut.mp4")
    assert abs(tight["seconds"] - run("edit still.mp4 --no-pauses --only 0-4.3 -o cut.mp4")["seconds"] - 0.5) < 0.12, tight
    # the silence at an end: somebody speaks from 3.4 on
    run.make("-i still.mp4 -vf tpad=start_duration=3:start_mode=clone -af adelay=3000:all=1 -c:v libx264 -preset ultrafast -c:a aac", "late.mp4")
    ends = [run(f"edit late.mp4 --trim {more} -o cut.mp4")["seconds"] for more in ("", "--protect 1-2")]
    assert abs(ends[1] - ends[0] - 2.3) < 0.1, ends
    # whoever asks for the pauses in which something moves is told of the long ones in which nothing does
    told = " ".join(run("edit still.mp4 --no-pauses --keep-moving -o cut.mp4")["did"])
    assert "--protect FROM-TO" in told and re.search(r"taken out: 3\.\d-[56]\.\d, 9\.\d-11\.\d s", told), told
    assert "FROM-TO" not in " ".join(run("edit still.mp4 --no-pauses --keep-moving --protect 3.4-5.8,9.1-11.5 -o cut.mp4")["did"])
    # of a pause that stays in part, the long rest that goes all the same
    told = " ".join(run("edit still.mp4 --no-pauses --keep-moving --protect 3.3-3.6,9.1-11.5 -o cut.mp4")["did"])
    assert re.search(r"taken out: 3\.6-[56]\.\d s", told), told
    for call, why in (("--protect 4-5", "nothing is taken out"), ("--no-pauses --protect 40-50", "nothing of it is used"),
                      ("--no-pauses --only 0-3 --protect 4-5", "nothing of it is used"), ("--no-pauses --protect 4", "not a stretch"),
                      ("still.mp4 --no-pauses --protect 4-5", "one input")):
        assert why in run(f"edit still.mp4 {call} -o cut.mp4", fails=None)["error"]["message"], call

    # the same in a short, where the check of the longest pause knows that it was asked for
    words = [(w, t + i * .4, t + i * .4 + .35) for t in (.2, 5.9, 11.6) for i, w in enumerate("so this is where it hangs.".split())]
    env = listener(run, words)
    plain = run("make short still.mp4 --no-picture -o s.mp4", env=env)
    some = run("make short still.mp4 --no-picture --protect 3.8-5.3 --record -o p.mp4", env=env)
    assert abs(some["seconds"] - plain["seconds"] - 1.5) < 0.15 and some["passed"], (plain, some)
    assert any("left whole, silent or not: 3.8-5.3 s" in d for d in some["did"]), some["did"]
    again = run("make short still.mp4 --from-record p.record.json --title Hello --no-picture -o q.mp4", env=env)
    assert abs(again["seconds"] - some["seconds"]) < 0.05 and again["passed"], again
    # where the stretch is in an edit of before, a sentence that is left out now is not heard all the same
    (run.at / "e.json").write_text(json.dumps({"protect": [[5.5, 7]]}))
    (run.at / "both.json").write_text(json.dumps({"keep": [1, 3], "protect": [[5.5, 7]]}))
    for call, why in (("--edit both.json", "sentence 2 is left out"),
                      ("--protect 40-50", "nothing of it is used"), ("--drop 2 --protect 5.5-7", "sentence 2 is left out"),
                      ("--edit e.json --drop 2", "sentence 2 is left out"), ("--edit e.json --keep 1,3", "sentence 2 is left out"),
                      ("--from-record p.record.json --protect 4-5", "--protect")):
        assert why in run(f"make short still.mp4 {call} -o no.mp4", fails=None, env=env)["error"]["message"], call


@case
def ffmpeg_is_shut_in_where_the_system_can(run):
    """On Linux FFmpeg sees only the files of its run (src/sandbox.rs has the break-in itself): doctor says whether it
    is so, `require` starts none that is not, and what comes out is the same with and without."""
    said = run("doctor --json --no-overwrite")
    able = said["sandbox"]
    assert able in (True, False) and able == (said["no_sandbox_because"] is None), said
    assert able or platform.system() != "Linux" or not os.environ.get("CI"), said  # an older Linux of somebody's own
    out={}
    for how in ("off","on")+("require",)*able:
        run(f"edit b.mp4 --title Hello -o {how}.mp4",env={"FFMPEG_SKILL_SANDBOX":how,"FFMPEG_SKILL_CACHE":"off"})
        out[how]=subprocess.run(["ffmpeg","-v","error","-i",run.at/f"{how}.mp4","-f","md5","-"],capture_output=True,check=True).stdout
    assert len(set(out.values()))==1,out
    if able:
        # a name is no graphics card, and a folder of the output is not open because the output is new
        shutil.copy(run.at/"b.mp4",run.at/"clip_nvenc.mp4")
        run("join clip_nvenc.mp4 b.mp4 -o both_qsv.mp4",env={"FFMPEG_SKILL_SANDBOX":"require"})
    refused=run("edit b.mp4 --title Hello -o no.mp4",fails=1,env={"FFMPEG_SKILL_SANDBOX":"yes"})
    assert "on, off or require" in refused["error"]["message"],refused
    if platform.system()=="Windows":
        return
    # a script of somebody's own starts what nobody knows: it stays open, and says so
    at=run.at/"own"
    at.mkdir()
    for tool in ("ffmpeg","ffprobe"):
        (at/tool).write_text(f'#!/bin/sh\nexec "{shutil.which(tool)}" "$@"\n')
        (at/tool).chmod(0o755)
    path=f"{at}{os.pathsep}{os.environ['PATH']}"
    assert run("doctor --json --no-overwrite",env={"PATH":path})["sandbox"] is False
    run("edit b.mp4 --title Hello -o own.mp4",env={"PATH":path})
    refused=run("edit b.mp4 --title Hello -o no.mp4",fails=1,env={"PATH":path,"FFMPEG_SKILL_SANDBOX":"require"})
    assert "cannot be shut in" in refused["error"]["message"] and not (run.at/"no.mp4").exists(),refused


@case
def every_sound_is_encoded_the_way_that_ends(run):
    # FFmpeg 9.1 encodes AAC in a new way that can go on for ever
    if os.name == "nt":
        return  # no stand-in for ffmpeg there; the ffmpeg of these tests is 9.1 itself
    at = run.at / "newer"
    at.mkdir()
    for said, pinned in (("9.1", True), ("N-120000-gabcdef0123", True), ("7.1", False)):
        (at / "asked.txt").write_text("")
        for name in ("ffmpeg", "ffprobe"):
            own = shlex.quote(shutil.which(name)) + ' "$@"'
            # ffprobe says its version beside what it says of a file as well
            goes = f"exec {own}" if name == "ffmpeg" else (
                f"said=$({own}) || exit\n" + """printf '%s' "$said" | sed 's/"version": "[^"]*"/"version": "VERSION"/'""".replace("VERSION", said))
            (at / name).write_text("\n".join((
                "#!/bin/sh",
                f"""case "$*" in *-version) printf '{name} version {said} Copyright\\nlibavutil 61. 1.100 / 61. 1.100\\n'; exit;; esac""",
                f"""echo {name} "$@" >> {shlex.quote(str(at / "asked.txt"))}""",
                goes, "")))
            (at / name).chmod(0o755)
        env = {**listener(run, [("Hello", .2, .6), ("there.", .7, 1.2)]), "PATH": str(at) + os.pathsep + os.environ["PATH"]}
        run("make short a.mp4 --page -o s.mp4", env=env)
        run("edit a.mp4 --louder 3 -o l.m4a", env=env)
        run("proxy a.mp4 -o p.mp4", env=env)
        sounds = [line for line in (at / "asked.txt").read_text().splitlines() if re.search(r"-(c:a|acodec|codec:a)\S* aac\b", line)]
        assert len(sounds) >= 4 and all(("-aac_coder fast" in line) == pinned for line in sounds), (said, sounds)


@case
def a_short_has_the_words_of_its_script_and_the_last_take(run):
    def say(*lines, language="en", gap=" "):
        words = []
        for at, line in lines:
            for i, w in enumerate(line.split(gap)):
                words.append((w, round(at + i * .33, 2), round(at + i * .33 + .28, 2)))
        on = "+".join(f"between(t,{a},{b})" for _, a, b in words)
        run.make(f"""-f lavfi -i testsrc2=s=320x180:r=25:d=12 -f lavfi -i anoisesrc=c=pink:a=0.4:d=12:s=7
                 -af "volume='if({on},1,0)':eval=frame" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac""", "takes.mp4")
        return listener(run, words, language)

    def short(env, more=""):
        return run(f"make short takes.mp4 --script read.txt --no-picture --details -o t.mp4 {more}", env=env)

    def shown(got):
        return " | ".join(c[2].replace("\n", " ") for c in got["captions"])

    def offered(got, start, end):
        # where a sound ends is measured, and no two versions of ffmpeg make quite the same one
        cuts = [tuple(map(float, c)) for n in got["notes"] for c in re.findall(r"--cut ([\d.]+)-([\d.]+)", n)]
        return any(abs(a - start) < .05 and abs(b - end) < .08 for a, b in cuts)

    (run.at / "read.txt").write_text("Welcome to the show.\nToday we build a small RoboT-arm.\nLet us begin with the base.\n")
    first, line, last = (.3, "Welcome to the show."), "Today we build a small robot arm.", (9.5, "Let us begin with the base.")
    whole = "Welcome to the show | Today we build a small RoboT-arm | Let us begin with the base"
    env = say(first, (2.2, line), (6, line), last)
    got = short(env, "--record")
    assert shown(got) == whole and any("2.2-4.5 s" in d and "said twice" in d for d in got["did"]), (shown(got), got["did"])
    assert not any(a < 4 and 2.3 < b for a, b in got["kept"]), got["kept"]
    record = json.loads((run.at / "t.record.json").read_text())
    assert ["said twice"] == [w for c in record["cut"] if c["from"] < 3 < c["to"] for w in c["why"] if w != "pause"], record["cut"]
    again = run("make short takes.mp4 --from-record t.record.json --fix RoboT-arm=ROBOT --no-picture --details -o u.mp4", env=env)
    assert shown(again) == whole.replace("RoboT-arm", "ROBOT") and again["kept"] == got["kept"], shown(again)
    # the edit alone makes the same clip: the spelling is in it
    (run.at / "e.json").write_text(json.dumps(got["edit"]))
    alone = run("make short takes.mp4 --edit e.json --no-picture --details -o v.mp4", env=env)
    assert shown(alone) == whole and alone["kept"] == got["kept"], shown(alone)
    # the list names the take that goes, and its numbers are those of a list without a script
    listed = run("make short takes.mp4 --script read.txt --sentences", env=env)
    assert listed["said_again_later"] == [2] and len(listed["sentences"]) == 4, listed
    plain = run("make short takes.mp4 --sentences", env=env)["sentences"]
    assert [s[::2] for s in plain] == [s[::2] for s in listed["sentences"]], (plain, listed)
    # somebody likes the first one better, or wants both
    other = short(env, "--drop 3")
    assert shown(other) == whole and any(a < 2.3 and 4.4 < b for a, b in other["kept"]), other
    both = short(env, "--keep 1-4")
    assert shown(both).count("Today we build") == 2 and any("both kept" in d for d in both["did"]), (shown(both), both["did"])
    held = short(env, "--protect 2-4.6")
    assert shown(held).count("Today we build") == 2, shown(held)
    fixed = short(env, "--fix RoboT-arm=ROBOT")
    assert shown(fixed) == whole.replace("RoboT-arm", "ROBOT"), shown(fixed)
    # three takes, one of them broken off: the last stays
    for second in ("Today we build a small", line):
        got = short(say(first, (2, second), (4.4, line), (6.9, line), last))
        assert shown(got) == whole and not any(a < 6.5 and 2.1 < b for a, b in got["kept"]), (second, shown(got), got["kept"])
    # a slip in the first take: it stays, and the result says how it goes
    got = short(say(first, (2.2, "Today we built a tall robot arm."), (6, line), last))
    assert "Today we built" in shown(got) and offered(got, 2.2, 4.48), got
    # broken off in the first take, and in the last: the script does not say what that one is for
    assert shown(short(say(first, (2.2, "Today we build a small"), (6, line), last))) == whole
    got = short(say(first, (2.2, line), (6, "Today we build a small"), last))
    assert offered(got, 6, 7.65) and any(a < 6.05 and 7.55 < b for a, b in got["kept"]), got
    # one sentence in which somebody starts again: no number names the first try, so it goes whoever chose the sentences
    env = say(first, (2.2, "Today we build a small Today we build a small robot arm."), last)
    assert len(run("make short takes.mp4 --sentences", env=env)["sentences"]) == 3
    for more in ("", "--keep 1-3", "--keep 1,2,3 --take-out welcome"):
        got = short(env, more)
        assert shown(got).count("Today we build") == 1 and any("said twice" in d for d in got["did"]), (more, shown(got))
    # the result says how the other one is had
    went = re.search(r"taken out: (\S+) s", " ".join(got["did"])).group(1)
    got = short(env, f"--protect {went}")
    assert shown(got).count("we build a small") == 2, (went, shown(got))
    # a word corrected before the script came keeps that, with what the script writes together with it
    (run.at / "e.json").write_text(json.dumps({"fix": [[3.99, "ROBOT"]]}))
    env = say(first, (2.2, line), last)
    got = short(env, "--edit e.json")
    assert shown(got) == whole.replace("RoboT-arm", "ROBOT arm"), shown(got)
    # a word said twice in a row is no take: it is not written, and nothing is cut in the middle of a sentence
    got = short(say(first, (2.2, "Today we we build a small robot arm."), last))
    assert shown(got) == whole and not any("said twice" in d for d in got["did"]), (shown(got), got["did"])
    # one word of the script for three of the voice is there until all three are said, and so is one that somebody wrote for them
    # (a caption lingers for .3 s: with one word less it would end .03 s before the last one does)
    price = "So for the whole thing it is ninety nine dollars"
    env = say((.4, price), (6, "That is all we have."))
    (run.at / "price.txt").write_text("So for the whole thing it is $99. That is all we have.")
    for more in ("--script price.txt", "--fix 'ninety nine dollars=$99.'"):
        got = run(f"make short takes.mp4 {more} --no-picture --title off --details -o t.mp4", env=env)
        end = next(c[1] for c in got["captions"] if "$99" in c[2])
        assert end > got["captions"][0][0] + 9 * .33 + .28 + .1, (more, got["captions"])
    # words without spaces between them
    (run.at / "read.txt").write_text("こんにちは。\n今日は新しいロボットを作ります。\n", encoding="utf-8")
    line = "今日/は/新しい/ろぼっと/を/作り/ます。"
    got = short(say((.4, "こんにちは。"), (3, line), (7, line), language="ja", gap="/"))
    assert shown(got).replace(" ", "") == "こんにちは|今日は新しいロボットを作ります", shown(got)
    for call, why in (("--script read.txt --captions off", "--captions off"), ("--script nowhere.txt", "does not exist"),
                      ("--from-record t.record.json --script read.txt", "--script")):
        assert why in run(f"make short takes.mp4 {call} -o no.mp4", fails=None, env=env)["error"]["message"], call
    (run.at / "other.txt").write_text("The recipe needs two eggs and a cup of flour. Mix well and bake for an hour.")
    error = run("make short takes.mp4 --script other.txt -o no.mp4", fails=1, env=say(first, (2.2, "Today we build a small robot arm."), last))["error"]
    assert error["reason"] == "script_not_said", error


@case
def match_reference_remeasures_output(run):
    run.make("-f lavfi -i anoisesrc=d=5:c=pink:r=48000:a=0.2:s=221 -ac 2", "reference.wav")
    run.make("-i reference.wav -af lowshelf=f=250:g=-4,highshelf=f=4000:g=4,volume=-6dB", "target.wav")
    sources = ["target", "reference"]
    params = dict(grid="octave", max_band_gain_db=12, loudness_target="reference",
                  true_peak_db=-1, tolerance_lufs=.5)
    project = dict(project_id="mix", sources=[dict(source_id=x, path=x + ".wav") for x in sources],
                   tracks=[dict(track_id=x, source_id=x) for x in sources],
                   operations=[dict(op_id="master", type="MATCH_REFERENCE",
                                    inputs=["track:" + x for x in sources], parameters=params)],
                   outputs=[dict(output_id="one", operation="op:master", format="wav", path="master.wav")])
    job = {"schema": "audio-production/request@1", "project": project}
    doc = run(["audio-production/run", "-", "--no-overwrite"], stdin=json.dumps(job))
    m = doc["result"]["operations"][0]["measurements"]
    measured = run("loudness master.wav --measure-only")["measured"]
    assert m["target_after"]["integrated_lufs"] == measured["lufs"]
    assert abs(m["target_lufs"] - measured["lufs"]) <= .5 and measured["tp"] <= -1
    assert m["bands"] and m["after_db"]


@case
def observed_silences_and_typed_dynamics(run):
    run.make("-f lavfi -i sine=frequency=440:sample_rate=48000:d=3", "observed.wav")
    params = dict(ranges=[dict(start=.2, end=.4), dict(start=1, end=2)],
                  margin=.1, min_duration=.2, threshold_db=-42)
    first = dict(op_id="shorten", type="SILENCE_REMOVE", inputs=["track:a"], parameters=params)
    finish = dict(op_id="finish", type="DYNAMICS", inputs=["op:shorten"],
                  parameters=dict(gate=dict(threshold_db=-39), compressor=dict(ratio=4),
                                  limiter=dict(ceiling_db=-1)))
    project = dict(project_id="test", sources=[dict(source_id="a", path="observed.wav")],
                   tracks=[dict(track_id="a", source_id="a")], operations=[first, finish],
                   outputs=[dict(output_id="out", operation="op:finish", path="speech.wav", format="wav")])

    def query(code):
        payload = {"schema": "audio-production/request@1", "project": project}
        return run(["audio-production/run", "-", "--no-overwrite"], stdin=json.dumps(payload), fails=code)
    params["ranges"].reverse()
    query(2)
    params["ranges"].reverse()
    finish["parameters"]["gate"]["unexpected"] = 1
    query(2)
    assert not (run.at / "speech.wav").exists()
    del finish["parameters"]["gate"]["unexpected"]
    doc = query(0)["result"]
    assert doc["operations"][0]["measurements"]["effective_ranges"] == [{"start": 1.1, "end": 1.9}]
    assert abs(doc["outputs"][0]["probe"]["duration"] - 2.2) < .001


@case
def shape_window_and_even_dimensions(run):
    p = dict(width=65, height=40, color="FF8000", opacity=.6)
    element = dict(id="box", type="shape", start=.4, end=1.6, parameters=p)
    job = {"schema": "motion-graphics/request@1", "video": {"path": "a.mp4"},
           "elements": [element], "output": {"path": "rectangle.mp4"}}

    def query(code):
        return run(["motion-graphics/run", "-", "--no-overwrite"], stdin=json.dumps(job), fails=code)
    query(2)
    p["width"] = 64
    assert query(0)["result"]["outputs"][0]["probe"]["video"]["nb_frames"] == 100


@case
def advanced_color_text_and_interchange(run):
    def ask(name, request, fails=0, env=None):
        return run([name, "-", "--no-overwrite"], fails=fails, env=env, stdin=json.dumps(request))

    ops = run(["contract", "--no-overwrite"])["integrations"]
    assert {"remotion-ffmpeg/render", "hyperframes/render", "detection/ocr"} <= set(ops)
    assert len([k for k in ops if k.endswith("/infer")]) == 6
    for key in ops:
        err = ask(key, {}, 2, {"FFMPEG_SKILL_ROOTS": str(run.at)})
        assert "root restrictions" in err["error"]["message"], err
    err = ask("dubbing/infer", {"engine_id": "unknown", "request": {}}, 2)
    assert "consent" in err["error"]["message"]
    err = ask("sound-design/infer", {"engine_id": "ezaudio", "request": {}}, 2)
    assert "acknowledge_ezaudio_training_data" in err["error"]["message"]
    ask("detection/ocr", {"input": "a.mp4", "analysis_width": 0}, 2)

    examples = Path(__file__).resolve().parents[1] / "extensions" / "examples.json"
    doc = json.loads(examples.read_text(encoding="utf-8"))["nle-bridge/otio"]
    timeline = doc["timeline"]
    timeline.update(rate="30000/1001", drop_frame=True, start_timecode="01:00:00;00")
    timeline["tracks"][0]["items"][0]["source_out"] = 30
    timeline["assets"]["a"]["path"] = "/media/映像 A.mov"
    otio = ask("nle-bridge/otio", doc)["result"]["otio"]
    read = ask("nle-bridge/otio", {"otio": otio})["result"]["timeline"]
    assert read["start_timecode"] == timeline["start_timecode"] and read["drop_frame"]
    assert list(read["assets"].values())[0]["path"] == "/media/映像 A.mov"
    item = timeline["tracks"][0]["items"][0]
    back = read["tracks"][0]["items"][0]
    for k in ["source_in", "source_out", "record_in", "record_out"]:
        assert item[k] == back[k]
    invalid = dict(otio, tracks=dict(otio["tracks"], children=None))
    ask("nle-bridge/otio", {"otio": invalid}, 2)
    timeline["assets"]["a"]["path"] = "camera/A.mov"
    relative = ask("nle-bridge/otio", doc)["result"]["otio"]
    assert "file://camera/A.mov" not in json.dumps(relative)
    legacy = ask("nle-bridge/otio", dict(doc, legacy_file_urls=True))["result"]["otio"]
    assert "file://camera/A.mov" in json.dumps(legacy)
    for wrong in (dict(speed=2), dict(reverse=True)):
        item.update(wrong)
        ask("nle-bridge/otio", doc, 2)
        for k in wrong:
            del item[k]
    timeline["tracks"][0]["enabled"] = False
    off = ask("nle-bridge/otio", doc)["result"]["otio"]
    assert not off["tracks"]["children"][0]["enabled"]
    assert ask("nle-bridge/otio", {"otio": off})["result"]["timeline"]["tracks"][0]["enabled"] is False
    item["source_out"] += 1
    ask("nle-bridge/otio", doc, 2)

    cue = dict(id="a", start=.25, end=1.5, text="東京へ", ruby=[dict(base="東京", text="とうきょう")],
               style=dict(bold=True, vertical=True))
    sub = dict(format="ttml", language="ja", id="example", cues=[cue])
    text = ask("subtitle/generate", sub)["result"]["text"]
    assert 'tts:ruby="text">とうきょう' in text and "writingMode" in text
    assert "東京（とうきょう）" in ask("subtitle/generate", dict(sub, format="ebu-tt-d"))["result"]["text"]
    ask("subtitle/generate", dict(sub, format="srt"), 2)
    del cue["style"]["vertical"]
    ass = ask("subtitle/generate", dict(sub, format="ass", width=1280, height=720))["result"]["text"]
    assert ass.count("Dialogue:") >= 2 and "とうきょう" in ass
    wrapped = dict(sub, format="vtt", max_width=3, cues=[dict(cue, text="あい東京東京")])
    vtt = ask("subtitle/generate", wrapped)["result"]["text"]
    assert "あい\n" in vtt and vtt.index("<ruby>") < vtt.index("東京"), vtt
    escaped = dict(sub, format="srt", cues=[dict(cue, text="<i>&東京")])
    srt = ask("subtitle/generate", escaped)["result"]["text"]
    assert "<\u2060i>&東京" in srt and "&lt;" not in srt and "&amp;" not in srt, srt
    (run.at / "signs.srt").write_text(ask("subtitle/generate", dict(sub, format="srt", cues=[
        dict(id="b", start=0, end=1, text="a<b and c>d, 1 < 2 <3 < b >")]))["result"]["text"], encoding="utf-8")
    shown = subprocess.check_output(["ffmpeg", "-v", "error", "-i", "signs.srt", "-f", "ass", "-"], cwd=run.at).decode()
    assert "a<b and c>d, 1 < 2 <3 < b >" in shown.replace("\u2060", ""), shown
    cue["ruby"][0]["base"] = "不在"
    ask("subtitle/generate", sub, 2)
    del cue["ruby"]
    cue["text"] = "今日は、東京へ。"
    assert "<br/>" in ask("subtitle/generate", dict(sub, max_width=4))["result"]["text"]

    op = dict(type="MATCH_CAMERA", op_id="grade", input="source",
              parameters=dict(reference_path="b.mp4", at=1, reference_at=1, lut_size=17))
    project = dict(project_id="test", source=dict(source_id="a", path="a.mp4"), operations=[op],
                   outputs=[dict(output_id="final", operation="op:grade", path="matched.mp4", format="mp4")])
    job = dict(schema="color-grading/request@1", project=project)
    result = ask("color-grading/run", job)["result"]["operations"][0]["measurements"]
    assert result["delta_e2000"]["after"]["samples"] > 0 and len(result["lut_sha256"]) == 64
    project["outputs"][0]["path"] = "refused.mp4"
    op.update(type="OCIO_TRANSFORM", parameters=dict(source_space="ACEScct", destination_space="ACEScg",
                                                     output_tags="bt709", lut_size=17))
    failure = ask("color-grading/run", job, 2, {"PATH": str(run.at)})
    assert "ociobakelut" in failure["error"]["message"], failure
    assert not (run.at / "refused.mp4").exists()


@case
def native_review_boundaries(run):
    from copy import deepcopy

    def ask(name, request, fails=0):
        doc = run([name, "-", "--no-overwrite"], fails=fails, stdin=json.dumps(request))
        if not fails:
            return doc["result"]

    examples = json.loads((Path(__file__).resolve().parents[1] / "extensions" / "examples.json").read_text(encoding="utf-8"))
    eq = examples["audio-production/match"]
    ask("audio-production/match", dict(eq, max_gain_db=25), 2)
    ask("audio-production/match", dict(eq, target={"123": -10}), 2)
    matched = ask("audio-production/match", dict(eq, max_gain_db=1.006))
    assert max(abs(v) for v in matched["eq_file"]["gains_db"].values()) == 1
    timeout = ask("media-analysis/budget", dict(budget=dict(max_total_seconds=1), elapsed=[.9995]))
    assert 0 < timeout["effective_timeout"] <= .0005, timeout
    dub = dict(cues=[dict(index=0, start=0, end=1, measured=1.251)], max_tempo=1.25, max_overrun=.1)
    assert ask("dubbing/timing", dub)["summary"]["all_fit"]
    overlapping = [dict(start=0, end=2, text="content"), dict(start=.5, end=1, text="um")]
    ask("audio-production/fillers", dict(words=overlapping, duration=2, lexicon=dict(presets=["en"]), pad=0, merge_gap=0), 2)

    name = "nle-bridge/otio"
    doc = examples[name]
    t = doc["timeline"]
    t["rate"] = "30"
    asset = t["assets"]["a"]
    del asset["duration_frames"]
    asset["start_timecode"] = "01:00:00:00"
    otio = ask(name, doc)["otio"]
    back = ask(name, dict(otio=otio))["timeline"]
    assert back["tracks"][0]["items"][0]["source_in"] == 5, back
    track = otio["tracks"]["children"][0]
    clip = track["children"][-1]
    track["children"] = []
    for i in range(24):
        cut = deepcopy(clip)
        cut["metadata"]["nle_bridge"]["id"] = f"edit-{i}"
        cut["source_range"]["duration"].update(rate=24, value=1)
        track["children"].append(cut)
    items = ask(name, dict(otio=otio))["timeline"]["tracks"][0]["items"]
    assert len(items) == 24 and items[-1]["record_out"] == 30, items
    track["children"][-1]["media_references"]["DEFAULT_MEDIA"]["metadata"]["nle_bridge"]["origin_frames"] = 0
    ask(name, dict(otio=otio), 2)

    # Two full 25-frame sources at 24 fps consume 31 + 32 record frames.
    clip["source_range"]["start_time"].update(rate=24, value=0)
    clip["source_range"]["duration"].update(rate=24, value=25)
    ref = clip["media_references"]["DEFAULT_MEDIA"]
    ref["available_range"] = deepcopy(clip["source_range"])
    track["children"] = [clip, deepcopy(clip)]
    known = ask(name, dict(otio=otio))["timeline"]
    first, second = known["tracks"][0]["items"]
    assert first["record_out"] == 31 and second["record_out"] == 63
    assert second["source_out"] <= known["assets"][second["asset"]]["duration_frames"]
    track["children"][-1]["source_range"]["duration"]["value"] = 26
    ask(name, dict(otio=otio), 2)

    def edit(kind, params, path="a.mp4", start=1.25):
        op = dict(id="take", type=kind, input="a", params=params)
        output = dict(id="film", path=f"{kind}-{len(params.get('keep', []))}.mp4", operation="take")
        project = dict(id="demo", sources=[dict(id="a", path=path)], operations=[op], outputs=[output])
        interval = dict(start=start, end=start + .25, text="sample")
        items = [interval]
        if path == "long-audio.mp4":
            items += [dict(start=.9, end=1.05, text="across"), dict(start=1.1, end=1.2, text="inside")]
        timing = dict(a=dict(words=items, subtitles=items))
        return ask("video-editing/run", dict(schema="video-editing/request@1", project=project, timing=timing))["outputs"][0]

    run.make("-f lavfi -i testsrc2=s=160x90:r=30:d=1 -f lavfi -i sine=d=1.6 -c:v libx264 -c:a aac", "long-audio.mp4")
    held = edit("CUT", dict(keep=[dict(start={"frames": 0, "fps": "30/1"}, end={"seconds": "1.5"}),
                                  dict(start={"rational": "0/1"}, end={"frames": 15, "fps": "30/1"})]),
                "long-audio.mp4", .1)
    assert held["probe"]["video"]["nb_frames"] == 60, held
    assert held["timeline"]["tracks"][0]["segments"][1]["speed"] == "0/1"
    for k in ["words", "subtitles"]:
        assert [(v["start"], v["end"]) for v in held["timing"][k]] == [
            (.1, .35), (.9, 1.05), (1.1, 1.2), (1.6, 1.85)], held["timing"]
    repeated = edit("CUT", dict(keep=[dict(start=.01, end=.5)] * 10), "long-audio.mp4", .1)
    assert repeated["probe"]["video"]["nb_frames"] == 140, repeated
    for k in ["words", "subtitles"]:
        assert [v["start"] for v in repeated["timing"][k]] == [
            round((2 + i * 14) / 30, 6) for i in range(10)], repeated["timing"]
    trimmed = edit("TRIM", dict(start=1, end=10))
    assert trimmed["probe"]["video"]["nb_frames"] == 75, trimmed
    frozen = edit("FREEZE", dict(at=1.015, hold=.101))
    assert frozen["probe"]["video"]["nb_frames"] == 103, frozen
    for k in ["words", "subtitles"]:
        assert trimmed["timing"][k][0]["start"] == .25
        assert frozen["timing"][k][0]["start"] == 1.37, frozen["timing"]


@case
def lut_target_converts_pixels_and_accepts_hdr(run):
    # Red in studio-range YUV is about 63 in BT.709 and 74 in BT.2020.
    run.make("-f lavfi -i color=red:s=64x64:d=1 -vf scale=in_color_matrix=bt601:out_color_matrix=bt709 "
             "-colorspace bt709 -color_trc bt709 -color_primaries bt709", "red.mp4")
    cube = "LUT_3D_SIZE 2\n" + "".join(f"{i & 1} {(i >> 1) & 1} {i >> 2}\n" for i in range(8))
    (run.at / "identity.cube").write_text(cube)
    for src, dst, space, target, y in [("red", "pq", "bt2020-pq", "bt2020nc", 74), ("pq", "back", "bt709", "bt709", 63)]:
        run(f"color {src}.mp4 --lut identity.cube --lut-target {space} -o {dst}.mp4")
        probe = run(f"probe {dst}.mp4")
        assert probe["video"]["color_space"] == target, probe
        pixels = subprocess.check_output(["ffmpeg", "-v", "error", "-i", f"{dst}.mp4", "-frames:v", "1",
                                          "-pix_fmt", "yuv420p", "-f", "rawvideo", "-"], cwd=run.at)
        assert len(pixels) == 64 * 64 * 3 // 2 and abs(pixels[0] - y) <= 3, (dst, pixels[:8])


@case
def japanese_caption_tracks_and_visible_frames(run):
    run.make("-f lavfi -i color=black:s=320x180:r=25:d=2.4 -c:v libx264", "jp-black.mp4")
    cues = [dict(id="a", start=.4, end=1., text="東京へ"), dict(id="b", start=1.4, end=2., text="字幕です")]
    request = dict(id="jp", language="ja", format="srt", cues=cues)
    srt = run(["subtitle/generate", "-", "--no-overwrite"], stdin=json.dumps(request))["result"]["text"]
    (run.at / "jp.srt").write_text(srt, encoding="utf-8")
    run("caption jp-black.mp4 --srt jp.srt --language ja --min-duration 0 --mode mux -o jp-track.mp4")
    streams = run("probe jp-track.mp4")
    assert streams["stream_counts"]["subtitle"] == 1, streams
    extracted = subprocess.check_output(["ffmpeg", "-v", "error", "-i", "jp-track.mp4", "-map", "0:s:0",
                                         "-f", "srt", "-"], cwd=run.at).decode("utf-8").replace("\r\n", "\n")
    assert extracted.strip() == srt.strip(), (extracted, srt)
    fonts = run(["contract", "--diagnose", "--no-overwrite"])["fonts"]["scripts"]
    if fonts["ja"]["status"] != "available":
        print("unmeasured Japanese burn-in (no confirmed Japanese font)")
        return
    for tool, args in [("caption", "--srt jp.srt --language ja --min-duration 0"), ("edit", "--captions jp.srt")]:
        name = f"jp-{tool}.mp4"
        run(f"{tool} jp-black.mp4 {args} -o {name}")
        pixels = subprocess.check_output(["ffmpeg", "-v", "error", "-i", name, "-pix_fmt", "gray",
                                          "-f", "rawvideo", "-"], cwd=run.at)
        size = 320 * 180
        assert len(pixels) == 60 * size, (tool, len(pixels))
        frames = [pixels[i:i+size] for i in range(0, len(pixels), size)]
        # edit deliberately fades each caption in at 55% opacity. Its
        # first frame can peak below 128 after scaling and compression.
        # Require a visible area on every frame and full brightness after
        # the entry frame. Check the exact same frame numbers on every CPU.
        visible = [i for i, frame in enumerate(frames) if sum(p > 64 for p in frame) >= 20]
        assert visible == [*range(10, 25), *range(35, 50)], (tool, visible)
        assert all(max(frames[i]) > 128 for i in visible if tool != "edit" or i not in (10, 35))
        assert sum((a > 128) != (b > 128) for a, b in zip(frames[15], frames[40])) > 30, tool


@case
def spoken_takes_keep_words_fades_and_review_every_rendered_join(run):
    from array import array

    def ask(action, code=0, **options):
        reply = run(["video-editing/takes", "-", "--no-overwrite"], fails=code,
                    stdin=json.dumps({"action": action, **options}))
        return reply["error" if code else "result"]

    word = {"type": "word", "speaker_id": "speaker_0", "text": "hello", "start": .2, "end": .45}
    data = {"words": [word, dict(word, text="world", start=.48, end=.72),
                      dict(word, type="audio_event", text="laugh", start=.76, end=.90),
                      dict(word, speaker_id="speaker_1", text="Later", start=2, end=2.4)]}
    (run.at / "take.json").write_text(json.dumps(data), encoding="utf-8")
    job = ask("prepare", sources={"A": "a.mp4", "B": "b.mp4"},
              transcripts={"A": "take.json", "B": "take.json"})
    packed = Path(job["packed"]).read_text(encoding="utf-8")
    assert packed.count("S0 hello world (laugh)") == 2 and "S1 Later" in packed, packed
    image = ask("timeline", input="a.mp4", transcript="take.json", start=0, end=2.8)
    assert Path(image["image"]).read_bytes()[:4] == b"\x89PNG"
    path = Path(job["edl"])
    doc = json.loads(path.read_text(encoding="utf-8"))
    ranges = [{"source": "A", "start": 0, "end": 1},
              # Half a source frame after a presentation timestamp.
              {"source": "B", "start": 1.78, "end": 2.78, "grade": "neutral_punch"},
              {"source": "A", "start": .27, "end": .69}]
    doc.update(ranges=ranges, grade="auto", subtitles="auto")
    def save():
        path.write_text(json.dumps(doc), encoding="utf-8")
    save()
    plan = ask("plan", edl=str(path))
    assert plan["frames"] == 67 and plan["cue_count"] == 3, plan
    assert abs([w for w in plan["words"] if w["type"] == "word"][-1]["start"] - 2.36) < .001, plan
    assert "confirm" in ask("render", 2, edl=str(path), approved=False)["message"]
    assert not list(path.parent.glob("render-*"))
    request = dict(edl=str(path), approved=True, quality="draft", normalize=False, note="Keep the greeting")
    result = ask("render", **request)
    assert result["frames"] == 67 and len(result["cuts"]) == 2, result
    assert abs(result["duration"] - 2.68) < .001 and abs(result["audio_duration"] - 2.68) < .01, result
    assert all(item["status"] == "needs_review" and Path(item["image"]).is_file() for item in result["cuts"])
    assert [item["at"] for item in result["cuts"]] == [1, 2]
    assert "Keep the greeting" in Path(result["project"]).read_text(encoding="utf-8")
    srt = (Path(result["directory"]) / "master.srt").read_text(encoding="utf-8")
    assert srt.count("HELLO WORLD") == 2 and "00:00:01,220" in srt and "00:00:02,080" in srt, srt
    pcm = array("h", subprocess.check_output(["ffmpeg", "-v", "error", "-i", result["output"],
                 "-ar", "48000", "-ac", "1", "-f", "s16le", "-"]))
    for cut in (48000, 96000):
        assert max(map(abs, pcm[cut-96:cut+96])) < max(map(abs, pcm[cut+2400:cut+4800])) * .25
    doc["grade"] = "movie=not-a-grade"
    save()
    assert "unsupported grade" in ask("plan", 2, edl=str(path))["message"]
    doc["grade"] = "none"
    doc["fingerprints"]["A"] = "changed"
    save()
    assert "source changed" in ask("plan", 2, edl=str(path))["message"]


@case
def spoken_takes_suggestions_keep_the_source_words_and_timed_overlays(run):
    def ask(action, code=0, **options):
        reply = run(["video-editing/takes", "-", "--no-overwrite"], fails=code,
                    stdin=json.dumps(dict(action=action, **options)))
        return reply["error" if code else "result"]

    run.make("-f lavfi -i color=black:s=320x240:r=25:d=2 -f lavfi -i sine=440:d=2 -vf setsar=4/3 -c:v libx264 -c:a aac", "talk.mp4")
    run.make("-f lavfi -i color=red:s=1280x720:r=25:d=1 -c:v libx264", "plate.mp4")
    words = [{"text": w, "start": a, "end": b} for w, a, b in
             [("um", .1, .25), ("hello", .4, .8), ("えー", 1., 1.25), ("<again>", 1.4, 1.8)]]
    (run.at / "words-takes.json").write_text(json.dumps({"words": words}), encoding="utf-8")
    source = {"A": "talk.mp4", "B": "plate.mp4"}
    job = ask("prepare", sources=source, transcripts={"A": "words-takes.json"}, suggest=True)
    path = Path(job["edl"])
    edl = json.loads(path.read_text(encoding="utf-8"))
    assert [(r["start"], r["end"]) for r in edl["ranges"]] == [(.4, .8), (1.4, 1.8)], edl
    assert "um" in Path(job["packed"]).read_text(encoding="utf-8")
    # Words with no gap at all, as a listener places them: what is proposed can be planned, with every
    # wanted word in full and less than a frame of the filler beside it.
    close = [{"text": w, "start": a, "end": b} for w, a, b in
             [("one", .1, .313), ("um", .313, .55), ("two", .55, .771), ("uh", .771, 1.03), ("three", 1.03, 1.3)]]
    (run.at / "close.json").write_text(json.dumps({"words": close}), encoding="utf-8")
    tight = ask("prepare", sources={"A": "talk.mp4"}, transcripts={"A": "close.json"}, suggest=True)
    got = ask("plan", edl=tight["edl"])["ranges"]
    assert len(got) == 3, got
    # the filler beside a cut is neither heard in full nor written in the captions
    said = ask("plan", edl=tight["edl"])["words"]
    assert [w["text"] for w in said] == ["one", "two", "three"], said
    for r, w in zip(got, close[::2]):
        a, b = r["start"], r["start"] + r["frames"] / 25
        assert a <= w["start"] + 1e-6 and b >= w["end"] - 1e-6, (r, w)
        assert w is close[0] or w["start"] - a < .04, (r, w)
        assert w is close[4] or b - w["end"] < .04, (r, w)
    # A range that has a clean cut between the words beside it keeps to it.
    near = [{"text": w, "start": a, "end": b} for w, a, b in [("one", .4, .9), ("two", 1.01, 1.4)]]
    (run.at / "near.json").write_text(json.dumps({"words": near}), encoding="utf-8")
    clean = ask("prepare", sources={"A": "talk.mp4"}, transcripts={"A": "near.json"}, suggest=True)
    chosen = json.loads(Path(clean["edl"]).read_text(encoding="utf-8"))
    chosen["ranges"] = [dict(chosen["ranges"][0], start=.4, end=1.01)]
    Path(clean["edl"]).write_text(json.dumps(chosen), encoding="utf-8")
    got = ask("plan", edl=clean["edl"])
    assert got["ranges"][0]["end"] <= 1.01 and [w["text"] for w in got["words"]] == ["one"], got
    assert "audio track" in ask("prepare", 2, sources=source, audio_track=5)["message"]
    edl.update(subtitles="auto", overlays=[{"file": str(run.at / "plate.mp4"), "start_in_output": .56, "duration": .56}])
    path.write_text(json.dumps(edl), encoding="utf-8")
    job = ask("render", edl=str(path), quality="draft", approved=True, normalize=False)
    assert job["frames"] == 28 and len(job["cuts"]) == 1
    size = subprocess.check_output(["ffprobe", "-v", "error", "-select_streams", "v:0",
                                    "-show_entries", "stream=width,height", "-of", "csv=p=0", job["output"]])
    assert size.strip() == b"1280,720", size
    cut = job["cuts"][0]
    assert cut["peak_1ms"] < cut["peak_10ms"] and not cut["check_audio"], cut
    # Check decoded pixels on both sides of the join. The opaque overlay
    # must start on frame 14 and the second white subtitle must be above it.
    raw = subprocess.check_output(["ffmpeg", "-v", "error", "-i", job["output"], "-vf", "scale=320:180",
                                   "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
    size = 320 * 180 * 3
    red = [i for i in range(28) if raw[i * size] > 160]
    assert red == list(range(14, 28)), red
    assert max(raw[19*size+1:20*size:3]) > 130 and max(raw[14*size+1:15*size:3]) < 60


@case
def words_stay_on_tracks_that_start_or_end_apart(run):
    from array import array

    def made(name, late=0, picture=2, sound=2, lag=0):
        run.make(f"-f lavfi -i testsrc2=s=160x90:r=25:d={picture} -c:v libx264", "v.mp4")
        run.make(f"-itsoffset {late} -i v.mp4 -itsoffset {lag} -f lavfi -i sine=r=48000:d={sound} "
                 "-map 0:v -map 1:a -c:v copy -c:a aac", name)

    def frames(name):
        return int(subprocess.check_output(["ffprobe", "-v", "error", "-count_packets", "-select_streams", "v:0",
            "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", name], cwd=run.at).split(b",")[0])

    def film(kind, words, *names, out="film.mp4", **params):
        ids = [chr(97 + i) for i in range(len(names))]
        step = dict(id="x", type=kind, params=params)
        step.update(dict(inputs=ids) if kind == "CONCAT" else dict(input="a"))
        reply = run(["video-editing/run", "-", "--no-overwrite"], stdin=json.dumps(dict(
            schema="video-editing/request@1", timing=dict(a=dict(words=[dict(start=x, end=y, text="w") for x, y in words])),
            project=dict(id="p", sources=[dict(id=i, path=n) for i, n in zip(ids, names)], operations=[step],
                         outputs=[dict(id="o", operation="x", path=out)]))))["result"]["outputs"][0]
        (run.at / out).unlink()
        return [w["start"] for w in reply["timing"]["words"]], float(reply["timeline"]["duration"]["seconds"])

    def near(got, starts, long):
        assert len(got[0]) == len(starts) and all(abs(x - y) < .021 for x, y in zip(got[0], starts)), (got, starts)
        assert abs(got[1] - long) < .021, (got, long)

    made("apart_b.mp4", picture=1, sound=1)
    made("late.mp4", late=.48, sound=2.48)
    word = [(1.48, 1.6)]
    near(film("CONCAT", word, "late.mp4", "apart_b.mp4"), [1], 3)
    near(film("SPEED", word, "late.mp4", factor=2), [.74], 1.24)
    near(film("TRIM", word, "late.mp4", start=.2, end=2.4), [1.28], 2.2)
    near(film("CONDENSE", word, "late.mp4", segments=[dict(start=.8, end=1.2, label="c")], rules=dict(c="cut")), [1.08], 2.08)
    near(film("PUNCH_IN", word, "late.mp4", start=1, end=1.4, scale=1.2, subject=dict(x=20, y=20, width=80, height=45)), [1.48], 2.48)
    # Speech goes on behind the last picture, which is held for it.
    made("tail.mp4", sound=2.4)
    word = [(2.12, 2.32)]
    near(film("CONCAT", word, "tail.mp4", "apart_b.mp4"), [2.12], 3.4)
    near(film("REVERSE", word, "tail.mp4"), [.08], 2.4)
    near(film("PUNCH_IN", word, "tail.mp4", start=1, end=1.4, scale=1.2, subject=dict(x=20, y=20, width=80, height=45)), [2.12], 2.4)
    # Matroska says no length and no count of frames for a stream.
    made("a.mkv")
    near(film("CONCAT", [(1, 1.2)], "a.mkv", "apart_b.mp4"), [1], 3)
    near(film("CONCAT", [(1, 1.2)], "apart_b.mp4", "a.mkv", out="film.mkv"), [], 3)
    near(film("SPEED", [(1, 1.2)], "a.mkv", factor=2, out="film.mkv"), [.5], 1)
    assert run("join a.mkv apart_b.mp4 -o joined.mp4")["clip_frames"] == [50, 25] and frames("joined.mp4") == 75
    # A first part from before the picture brought one picture too many behind the last part.
    run("cut late.mp4 --segments 0.2-1.0,1.4-2.0 --accurate -o parts.mp4")
    assert frames("parts.mp4") == 35, frames("parts.mp4")

    def begins(name):
        heard = array("f", subprocess.check_output(["ffmpeg", "-v", "error", "-i", name, "-af", "aresample=async=1:first_pts=0",
                                                    "-ar", "48000", "-ac", "1", "-f", "f32le", "-"], cwd=run.at))
        if sys.byteorder == "big":
            heard.byteswap()
        return next(i for i, v in enumerate(heard) if abs(v) > .03) / 48000

    # The silence before a sound that starts late is played at the new speed as well.
    made("lag.mp4", lag=.4, sound=1.6)
    run("fit lag.mp4 --duration 1 --method speed -o quick.mp4")
    assert abs(begins("quick.mp4") - .2) < .03, begins("quick.mp4")
    # A seek to before the first picture lands on it, and the sound up to there was not read.
    made("later.mp4", late=1.6, sound=3.6)
    for call in ("cut later.mp4 --start 0.8 --end 2.8 --accurate", "cut later.mp4 --segments 0.8-1.8,2-3 --accurate",
                 "edit later.mp4 --from 0.8 --to 2.8", "fit later.mp4 --duration 2 --method trim --from-center"):
        run(call + " -o early.mp4")
        assert begins("early.mp4") < .02 and frames("early.mp4") >= 28, (call, begins("early.mp4"), frames("early.mp4"))


@case
def spoken_takes_keep_the_colour_of_every_source(run):
    # Every segment is labelled BT.709; the samples of other sources were left as they were.
    wanted = (208, 96, 48)
    if "zscale" not in subprocess.check_output(["ffmpeg", "-v", "error", "-filters"], text=True):
        return
    orange = "-f lavfi -i color=0xD06030:s=320x180:r=25:d=1,format=gbrp"
    # FFmpeg 9 writes no primaries unless the frames have them.
    linear = "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709,zscale=tin=bt709:pin=bt709:min=bt709:rin=tv:t=linear,format=gbrpf32le,zscale=p=bt2020,zscale=t=bt2020-10:m=bt2020nc:r=tv"
    for name, source, change, tags in [
            ("hd", orange, "scale=out_color_matrix=bt709:out_range=tv", "bt709 bt709 bt709 tv"),
            ("sd", orange, "scale=out_color_matrix=bt601:out_range=tv", "smpte170m smpte170m smpte170m tv"),
            ("full", orange, "scale=out_color_matrix=bt709:out_range=pc", "bt709 bt709 bt709 pc"),
            ("wide", "-i hd.mp4", linear, "bt2020nc bt2020 bt2020-10 tv"),
            ("half", "-i wide.mp4", "setparams=color_primaries=unknown:color_trc=unknown", "bt2020nc unknown unknown tv")]:
        space, primaries, transfer, span = tags.split()
        run.make(f"{source} -f lavfi -i sine=r=48000:d=1 -map 0:v -map 1:a -vf {change},format=yuv420p "
                 f"-c:v libx264 -crf 8 -colorspace {space} -color_primaries {primaries} "
                 f"-color_trc {transfer} -color_range {span} -c:a aac", f"{name}.mp4")
        doc = dict(version=1, sources={"A": f"{name}.mp4"}, canvas=[320, 180], grade="none",
                   ranges=[dict(source="A", start=0, end=1)])
        (run.at / "colour.json").write_text(json.dumps(doc), encoding="utf-8")
        job = run(["video-editing/takes", "-", "--no-overwrite"], stdin=json.dumps(dict(
            action="render", edl="colour.json", approved=True, quality="draft", normalize=False)))["result"]
        shown = subprocess.check_output(["ffmpeg", "-v", "error", "-i", job["output"], "-frames:v", "1", "-vf",
                                         "scale=in_color_matrix=bt709:in_range=tv:flags=accurate_rnd+full_chroma_int,format=rgb24", "-f", "rawvideo", "-"], cwd=run.at)
        assert all(abs(x - y) <= 5 for x, y in zip(shown, wanted)), (name, tuple(shown[:3]))

    # A layer in RGB and a coloured caption, back to back over grey: the right colour in every frame of
    # the slot, whatever the frame rate of the layer.
    run.make("-f lavfi -i color=gray:s=320x180:r=30:d=2 -f lavfi -i sine=r=48000:d=2 -c:v libx264 "
             "-colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:a aac", "grey.mp4")
    run.make("-f lavfi -i color=0xD06030:s=320x90:r=25:d=2,format=rgb24 -c:v qtrle", "layer.mov")
    run.make("-f lavfi -i color=0xD06030:s=320x90,format=rgb24 -frames:v 1", "layer.png")
    (run.at / "cue.srt").write_text("1\n00:00:00,000 --> 00:00:02,000\nMM\n", encoding="utf-8")
    doc = dict(version=1, sources={"A": "grey.mp4"}, canvas=[320, 180], grade="none", ranges=[dict(source="A", start=0, end=2)],
               subtitles="cue.srt", captions=dict(color="D06030", size=100, outline=0, margin=5),
               overlays=[dict(file="layer.mov", start_in_output=.2, duration=.8), dict(file="layer.mov", start_in_output=1, duration=.5),
                         dict(file="layer.png", start_in_output=1.5, duration=.3, still=True)])
    (run.at / "colour.json").write_text(json.dumps(doc), encoding="utf-8")
    job = run(["video-editing/takes", "-", "--no-overwrite"], stdin=json.dumps(dict(
        action="render", edl="colour.json", approved=True, quality="final", normalize=False)))["result"]
    raw = subprocess.check_output(["ffmpeg", "-v", "error", "-i", job["output"], "-vf",
                                   "scale=in_color_matrix=bt709:in_range=tv:flags=accurate_rnd+full_chroma_int,format=rgb24", "-f", "rawvideo", "-"], cwd=run.at)
    size = 320 * 180 * 3
    near = lambda p: all(abs(x - y) <= 8 for x, y in zip(p, wanted))
    covered = [near(raw[i + 320 * 20 * 3:][:3]) for i in range(0, len(raw), size)]
    assert covered == [6 <= n < 54 for n in range(60)], [n for n, c in enumerate(covered) if c != (6 <= n < 54)]
    letters = raw[size * 57 + 320 * 95 * 3:size * 58]
    # What stands out from the grey is a letter, whatever its colour, and most of it is not an edge. Which font there is
    # decides how many pixels that are, so they are not counted.
    drawn = [p for p in zip(*[iter(letters)] * 3) if sum(abs(c - 128) for c in p) > 150]
    right = sum(map(near, drawn))
    assert len(drawn) > 100 and right > len(drawn) / 2, (right, len(drawn))

    # A word in braces is burned in, and the last word ends in the sound behind the picture.
    widths = []
    for word in ("{note}", "note"):
        (run.at / "brace.json").write_text(json.dumps({"words": [dict(text=word, start=.1, end=2.2)]}), encoding="utf-8")
        doc = dict(version=1, sources={"A": "grey.mp4"}, transcripts={"A": "brace.json"}, canvas=[320, 180], grade="none",
                   ranges=[dict(source="A", start=0, end=2)], subtitles="auto",
                   captions=dict(case="natural", color="D06030", size=60, outline=0, margin=5))
        (run.at / "colour.json").write_text(json.dumps(doc), encoding="utf-8")
        ask = lambda **job: run(["video-editing/takes", "-", "--no-overwrite"], stdin=json.dumps(dict(edl="colour.json", **job)))["result"]
        text = Path(ask(action="export", envelope=False)["srt"]).read_text(encoding="utf-8")
        assert "\\" not in text and "note" in text, text
        burned = ask(action="render", approved=True, quality="final", normalize=False)["output"]
        raw = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "1", "-i", burned, "-frames:v", "1", "-vf",
                                       "scale=in_color_matrix=bt709:in_range=tv,format=rgb24", "-f", "rawvideo", "-"], cwd=run.at)
        lit = [i // 3 % 320 for i in range(0, len(raw), 3) if near(raw[i:i + 3])]
        widths.append(max(lit) - min(lit) if lit else 0)
    assert widths[0] > widths[1] + 10 > 50, widths


@case
def spoken_takes_folder_word_sync_mix_inspection_and_history(run):
    import wave
    from array import array

    def ask(action, code=0, **options):
        reply = run(["video-editing/takes", "-", "--no-overwrite"], fails=code,
                    stdin=json.dumps(dict(action=action, **options)))
        return reply["error" if code else "result"]

    shoot = run.at / "shoot"
    edit = shoot / "edit"
    (edit / "transcripts").mkdir(parents=True)
    shutil.copyfile(run.at / "quiet.mp4", shoot / "A.MP4")
    shutil.copyfile(run.at / "b.mp4", shoot / "B.mp4")
    shutil.copyfile(run.at / "a.mp4", edit / "old.mp4")
    words = [{"type": "audio_event", "text": "breath", "start": .1, "end": .2},
             {"text": "Here", "start": .6, "end": .9}]
    (edit / "transcripts" / "B.json").write_text(json.dumps({"words": words}), encoding="utf-8")
    # APFS rejects these byte sequences when the fixture is created.
    if sys.platform == "linux":
        for name in (b".hidden-\xff.mp4", b"notes-\xff.txt"):
            with open(os.path.join(os.fsencode(shoot), name), "wb") as f:
                f.write(b"ignore")
    scanned = ask("prepare", directory="shoot")
    assert scanned["sources"]["B"]["entries"] == 0
    prepared = ask("prepare", directory="shoot", reuse_transcripts=True, listen=True)
    assert sorted(prepared["sources"]) == ["A", "B"], prepared
    assert prepared["sources"]["A"]["peak_dbfs"] < -60 and len(prepared["warnings"]) == 1, prepared
    assert prepared["sources"]["B"]["entries"] == 2, prepared
    strip = ask("timeline", input="shoot/B.mp4", transcript="shoot/edit/transcripts/B.json", start=0, end=2, n_frames=11)
    assert strip["n_frames"] == 11 and strip["gaps"] == [[.2, .6], [.9, 2]] and Path(strip["image"]).exists()
    for end, expected in [(.6, [[.2, .6]]), (.599, [])]:
        short = ask("timeline", input="shoot/B.mp4", transcript="shoot/edit/transcripts/B.json", start=0, end=end)
        assert short["gaps"] == expected, short
    run.make("-f lavfi -i color=red:s=320x180:r=25:d=1 -c:v libx264", "shoot/edit/title.mp4")
    run.make("-f lavfi -i anoisesrc=d=1:a=0.01:s=1:r=48000", "shoot/edit/bed.wav")
    with wave.open(str(edit / "click.wav"), "wb") as w:
        w.setparams((2, 2, 48000, 0, "NONE", "NONE"))
        w.writeframes(bytes(4800 * 4) + b"\0\0\xff\x60" + bytes(4800 * 4))
    # Asset paths resolve from the EDL directory.
    doc = dict(version=1, sources={"A": "../A.MP4", "B": "../B.mp4"}, canvas=[320, 180],
               ranges=[dict(source="A", start=0, end=1, beat="intro"),
                       dict(source="B", start=0, end=2, quote="Here", reason="Clearer reading")],
               total_duration_s=3, overlays=[dict(file="title.mp4", land_on_word=0, reveal=.2, duration=.6)],
               mix=dict(music={"file": "bed.wav", "duck_db": 12, "loop": True, "fade_out": .2},
                        effects=[dict(file="click.wav", at=.04), dict(file="click.wav", land_on_word=0)]))
    path = edit / "edl.json"
    def save():
        path.write_text(json.dumps(doc), encoding="utf-8")
    save()
    plan = ask("plan", edl=str(path))
    assert plan["duration_matches"] and abs(plan["overlays"][0]["start_in_output"] - 1.4) < 1e-6
    first, second = plan["mix"]["effects"]
    assert first["attack_samples"] == 4800 and first["trim_samples"] == 2880 and first["delay_samples"] == 0
    assert second["at"] == 1.6 and second["delay_samples"] == 72000, second
    options = dict(edl=str(path), approved=True, quality="draft", normalize=False, previous="shoot/edit/project.md")
    journal = edit / "project.md"
    journal.write_text("First edit\n", encoding="utf-8")
    job = ask("render", inspect=True, note="Review intro", **options)
    review = json.loads(Path(job["evidence"]).read_text(encoding="utf-8"))
    inspection = review["inspection"]
    assert review["status"] == "needs_review" and inspection["true_peak_dbtp"] is not None
    assert inspection["checks"][0]["status"] == "fail", inspection
    assert len(inspection["samples"]) == 5 and all(Path(s["image"]).exists() for s in inspection["samples"])
    intro, speech = inspection["sections"]
    assert intro["rms_dbfs"] < speech["rms_dbfs"] and speech["start"] == 1, inspection
    assert json.loads(Path(job["snapshot"]).read_text(encoding="utf-8")) == doc
    assert journal.read_text(encoding="utf-8") == "First edit\n"
    history = Path(job["project"]).read_text(encoding="utf-8")
    assert history.startswith("First edit\n") and "Clearer reading" in history and "Review intro" in history
    pcm = array("h", subprocess.check_output(["ffmpeg", "-v", "error", "-i", job["output"], "-vn",
                                             "-ar", "48000", "-ac", "2", "-f", "s16le", "-"]))[1::2]
    for sample in (1920, 76800):
        loudest = max(range(sample-1500, sample+1500), key=lambda i: abs(pcm[i]))
        assert abs(loudest - sample) < 8 and abs(pcm[loudest]) > 5000, (sample, loudest, pcm[loudest])
    pixels = subprocess.check_output(["ffmpeg", "-v", "error", "-i", job["output"], "-vf", "scale=1:1",
                                      "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
    assert [i for i, r in enumerate(pixels[::3]) if r > 200] == list(range(35, 50))
    doc["total_duration_s"] = 5
    save()
    assert not ask("plan", edl=str(path))["duration_matches"]
    assert "total_duration_s" in ask("render", 2, **options)["message"]
    assert journal.read_text(encoding="utf-8") == "First edit\n"
    doc["overlays"][0]["land_on_word"] = 1
    save()
    assert "no spoken" in ask("plan", 2, edl=str(path))["message"]
    doc.update(total_duration_s=3, mix={}, subtitles="auto", overlays=[
        dict(graphic=dict(template="lower-third", name="Alex", title="Presenter"),
             land_on_word=0, reveal=.4, duration=1.2),
        dict(file="title.mp4", still=True, start_in_output=.24, duration=.4)])
    save()
    options["previous"] = job["project"]
    another = ask("render", note="Second pass", **options)
    assert another["directory"] != job["directory"] and Path(job["output"]).exists()
    plate = Path(another["directory"]) / "graphic-0.mov"
    alpha = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "0.6", "-i", str(plate),
                                     "-vf", "alphaextract", "-frames:v", "1", "-pix_fmt", "gray", "-f", "rawvideo", "-"])
    assert min(alpha) < 10 and max(alpha) > 190
    assert "00:00:01,600" in (plate.parent / "master.srt").read_text(encoding="utf-8")
    assert Path(job["project"]).read_text(encoding="utf-8") == history
    updated = Path(another["project"]).read_text(encoding="utf-8")
    assert updated.startswith(history) and "Second pass" in updated


@case
def spoken_takes_preserve_music_headroom_until_mastering(run):
    import math
    from array import array
    # Each channel peaks near -1 dBFS. Doubling it exceeds full scale. A
    # clipped intermediate introduces a strong third harmonic after mastering.
    run.make("-f lavfi -i sine=f=1000:r=48000:d=2 -af volume=7.2,pan=stereo|c0=c0|c1=c0 -c:a pcm_s16le", "peak.wav")
    run.make("-f lavfi -i color=black:s=320x180:r=25:d=2 -i peak.wav -c:v libx264 -c:a copy", "peak.mov")
    edl = dict(sources={"A": "peak.mov"}, ranges=[dict(source="A", start=0, end=2)],
               canvas=[320, 180], mix=dict(music=dict(file="peak.wav", gain_db=0)))
    (run.at / "peak.json").write_text(json.dumps(edl), encoding="utf-8")
    request = dict(action="render", edl="peak.json", quality="draft", approved=True)
    job = run(["video-editing/takes", "-", "--no-overwrite"], stdin=json.dumps(request))["result"]
    proof = json.loads(Path(job["evidence"]).read_text(encoding="utf-8"))
    assert proof["pre_master_attenuation_db"] > 8, proof
    samples = array("h", subprocess.check_output(["ffmpeg", "-v", "error", "-i", job["output"],
                    "-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"]))[24000:72000]
    def magnitude(harmonic):
        phase = math.tau * harmonic / 48
        return abs(sum(v * complex(math.cos(i*phase), math.sin(i*phase)) for i, v in enumerate(samples)))
    fundamental, third = magnitude(1), magnitude(3)
    assert fundamental > 0 and third < .01 * fundamental, (fundamental, third)


@case
def spoken_takes_pack_grade_export_and_overlay_checks(run):
    def ask(action, code=0, **options):
        reply = run(["video-editing/takes", "-", "--no-overwrite"], fails=code,
                    stdin=json.dumps(dict(action=action, **options)))
        return reply["error" if code else "result"]

    directory = run.at / "session"
    transcripts = directory / "edit" / "transcripts"
    transcripts.mkdir(parents=True)
    words = [{"text": "hello", "start": .4, "end": .64, "speaker_id": "speaker_1"},
             {"text": "WORLD!", "start": .64, "end": .96, "speaker_id": "speaker_1"}]
    for name in ["B", "A"]:
        (transcripts / f"{name}.json").write_text(json.dumps({"words": words}), encoding="utf-8")
    packed = ask("pack", directory=str(transcripts))
    assert [r["source"] for r in packed["alternatives"][0]["ranges"]] == ["A", "B"]
    assert Path(packed["packed"]).read_text(encoding="utf-8").count("S1 hello WORLD!") == 2
    # The fifth frame of 8 in a 3 s strip starts exactly on the cut.
    run.make("-f lavfi -i color=black:s=320x180:r=25:d=4 -vf drawbox=c=red:t=fill:enable=gte(t\\\\,1.84) -c:v libx264", "switch.mp4")
    strip = ask("timeline", input="switch.mp4", start=.34, end=3.34)
    row = subprocess.check_output(["ffmpeg", "-v", "error", "-i", strip["image"], "-vf", "crop=1440:2:0:40",
                                   "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
    assert row[3*630] < 40 and row[3*810] > 180
    # No source clips were present or needed by pack.
    run.make("-f lavfi -i color=black:s=320x180:r=25:d=2 -f lavfi -i sine=f=660:r=48000:d=2 -c:v libx264 -c:a aac", "session/A.mp4")
    shutil.copyfile(directory / "A.mp4", directory / "B.mp4")
    prepared = ask("prepare", directory="session", reuse_transcripts=True, workers=2)
    assert prepared["alternatives"] == packed["alternatives"]
    assert "workers" in ask("prepare", 2, directory="session", workers=5)["message"]
    strip = ask("timeline", input="session/A.mp4", start=0, end=2, reuse_transcript=True)
    assert Path(strip["transcript"]) == transcripts / "A.json" and strip["gaps"][0] == [0, .4]
    grade = ask("grades", input="session/A.mp4", start=.2, end=1.5)
    assert grade["analysis"]["stats"]["brightness"] < .1 and "gamma=1.100" in grade["analysis"]["filter"]
    assert "curves" in grade["presets"]["warm_cinematic"]
    path = Path(prepared["edl"])
    doc = json.loads(path.read_text(encoding="utf-8"))
    doc.update(canvas=[320, 180], subtitles="auto", captions=dict(case="title", color="FFEEFF"),
               ranges=[dict(source="B", start=0, end=1), dict(source="A", start=0, end=1)],
               max_duration_s=1.5, padding=.04, overlays=[
                   dict(graphic=dict(template="typewriter", text="EDIT"), land_on_word=0, reveal=.37,
                        duration=1, require_alpha=True),
                   dict(graphic=dict(template="sticker", text="NEXT"), start_in_output=1.12, duration=.88, require_alpha=True)])
    def save():
        path.write_text(json.dumps(doc), encoding="utf-8")
    save()
    job = dict(edl=str(path), quality="draft", normalize=False, approved=True, workers=2)
    assert ask("plan", edl=str(path))["over_budget_s"] == .5
    assert "max_duration_s" in ask("render", 2, **job)["message"]
    doc["max_duration_s"] = 2
    save()
    export = ask("export", edl=str(path), envelope=True)
    data = json.loads(Path(export["timing"]).read_text(encoding="utf-8"))
    assert [w["first_frame"] for w in data["words"]] == [10, 16, 35, 41], data
    assert data["words"][-1]["end_frame"] == 49
    assert len(data["voice"]["peak"]) == 50 and min(data["voice"]["peak"]) > 0
    assert Path(export["srt"]).read_text(encoding="utf-8").count("Hello World!") == 2
    output = ask("render", inspect=True, subtitles="none", **job)
    assert not (Path(output["directory"]) / "master.srt").exists()
    assert json.loads(path.read_text(encoding="utf-8"))["subtitles"] == "auto"
    assert json.loads(Path(output["snapshot"]).read_text(encoding="utf-8"))["subtitles"] == "none"
    reviews = json.loads(Path(output["evidence"]).read_text(encoding="utf-8"))["inspection"]["overlays"]
    assert len(reviews) == 2 and all(Path(r["samples"][0]["image"]).is_file() for r in reviews)
    raw = subprocess.check_output(["ffmpeg", "-v", "error", "-i", output["output"], "-pix_fmt", "gray", "-f", "rawvideo", "-"])
    stride = 320*180
    def pixels(frame):
        return [i % 320 for i, value in enumerate(raw[stride*frame:stride*(frame+1)]) if value > 120]
    before, after = pixels(2), pixels(10)
    assert len(pixels(9)) < .95*len(after) and len(pixels(11)) > .95*len(after)
    # The slot [0.03, 1.03) includes frame 25 but not frame 26.
    assert pixels(25) and not pixels(26)
    assert before and len(after) > 2*len(before) and abs(min(before)-min(after)) <= 2
    doc["overlays"] = [dict(file=str(directory / "A.mp4"), start_in_output=0, duration=1, require_alpha=True)]
    save()
    assert "alpha" in ask("render", 2, **job)["message"]
    # The second stream is bigger and transparent. The first is composited.
    run.make("-f lavfi -i color=black:s=160x90:r=25:d=1 -f lavfi -i color=red@0.5:s=320x180:r=25:d=1,format=argb "
             "-map 0:v -map 1:v -c:v:0 libx264 -c:v:1 qtrle -disposition:v:0 0 -disposition:v:1 default", "layers.mov")
    doc["overlays"][0]["file"] = str(run.at / "layers.mov")
    save()
    assert "alpha" in ask("render", 2, **job)["message"]
    assert len(list(path.parent.glob("render-*"))) == 1


@case
def letters_go_from_top_to_bottom(run):
    def written(name, at=1):
        """Left, top, right and bottom of what is magenta."""
        wide, high = 480, 270
        p = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", str(at), "-i", name, "-frames:v", "1", "-vf",
                                     f"scale={wide}:{high}", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"], cwd=run.at)
        on = [i for i in range(wide * high) if p[3*i] > 190 and p[3*i+1] < 90 and p[3*i+2] > 190]
        assert on, f"nothing is written in {name}"
        return min(i % wide for i in on), min(on) // wide, max(i % wide for i in on), max(on) // wide

    portrait(run, "[1:v]crop=240:280:840:112[p];[0:v][p]overlay=x=80:y=120[v]", 2, name="left.mp4")
    portrait(run, "[1:v]crop=240:280:840:112[p];[0:v][p]overlay=x=780:y=120[v]", 2, name="right.mp4")
    ink = " --text-color '#FF00FF' --text-vertical "
    for name, side in (("left", True), ("right", False)):
        did = run(f"edit {name}.mp4 --text 12345{ink}-o down.mp4")["did"]
        assert any("from top to bottom" in d for d in did), did
        a, b, c, d = written("down.mp4")
        assert d - b > 4 * (c - a) and (a > 380 if side else c < 100), (name, a, b, c, d)
    # one that is too long goes on in the next column, above the captions; a word is turned
    (run.at / "low.srt").write_text("1\n00:00:00,000 --> 00:00:02,000\nbelow\n")
    # (white captions; what they alone look like says where they begin)
    white = ["--captions", "low.srt", "--text-size", "8%"]
    run(["edit", "left.mp4", *white, "-o", "low.mp4"])
    seen = [subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "1", "-i", n, "-frames:v", "1", "-vf", "scale=480:270",
                                     "-pix_fmt", "gray", "-f", "rawvideo", "-"], cwd=run.at) for n in ("left.mp4", "low.mp4")]
    band = min(i for i, (x, y) in enumerate(zip(*seen)) if i > 480 * 135 and abs(x - y) > 90) // 480
    many = ["--text", "1 2 3 " * 8, "--text-vertical", "--text-size", "8%"]
    run(["edit", "left.mp4", *many, "--captions", "low.srt", "--text-color", "#FF00FF", "-o", "many.mp4"])
    magenta = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "1", "-i", "many.mp4", "-frames:v", "1", "-vf",
                                       "scale=480:270", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"], cwd=run.at)
    rows_ = [sum(magenta[3*i] > 190 and magenta[3*i+1] < 90 and magenta[3*i+2] > 190 for i in range(480*y, 480*(y+1)))
             for y in range(270)]
    # the columns end, then nothing, then the captions where they are without them
    assert band > 180 and sum(rows_[:band-3]) > 200 and not any(rows_[band-3:band-1]), (band, rows_[band-20:])
    low = [i % 480 for i in range(480 * (band - 3)) if magenta[3*i] > 190 and magenta[3*i+1] < 90 and magenta[3*i+2] > 190]
    assert max(low) - min(low) > 30, (min(low), max(low))
    # at a point low in the picture nothing is cut off: it goes on in the next column
    run(["edit", "left.mp4", "--text", "123456789", *shlex.split(ink), "--text-size", "96", "--text-at", "50%,80%", "-o", "point.mp4"])
    a, b, c, d = written("point.mp4")
    assert d < 268 and c - a > 30, (a, b, c, d)
    run(["edit", "left.mp4", "--text", "Coffee", *shlex.split(ink), "--text-at", "center", "-o", "word.mp4"])
    a, b, c, d = written("word.mp4")
    assert d - b > 2 * (c - a) and abs(a + c - 480) < 12 and abs(b + d - 270) < 12, (a, b, c, d)
    # the title's plate and the text apart: the text is where it is without the title, or beside it
    assert run(f"edit left.mp4 --title 12345 --text 678{ink}-o both.mp4")["passed"]
    a, b, c, d = written("both.mp4")
    run(f"edit left.mp4 --title 12345 --text-vertical -o title.mp4")
    pixels = [subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "1", "-i", n, "-frames:v", "1", "-vf", "scale=480:270",
                                       "-pix_fmt", "gray", "-f", "rawvideo", "-"], cwd=run.at) for n in ("left.mp4", "title.mp4")]
    under = [i for i, (x, y) in enumerate(zip(*pixels)) if abs(x - y) > 60 and a < i % 480 < c and b < i // 480 < d]
    assert len(under) < 5, (a, b, c, d, len(under))
    # the logo stands at the upper right, where columns begin: they make room for it
    run.make("-f lavfi -i color=orange:s=400x200 -frames:v 1", "logo.png")
    run(f"edit left.mp4 --text 1234567890 --text-size 12% --logo logo.png{ink}-o logo.mp4")
    a, b, c, d = written("logo.mp4")
    assert c < 480 - 77 or b > 34, (a, b, c, d)
    assert "there is neither" in run("edit left.mp4 --text-vertical -o none.mp4", fails=1)["error"]["message"]


@case
def review_asks_the_person_and_brings_back_an_edit(run):
    from urllib.error import URLError
    from urllib.request import Request, urlopen
    portrait(run, "[1:v]crop=240:280:840:112[p];[0:v][p]overlay=x=80:y=120[v]", 12, name="film.mp4")
    (run.at / "film.srt").write_text("".join(
        f"{i+1}\n00:00:{3*i:02},100 --> 00:00:{3*i+2:02},000\n{text}\n\n"
        for i, text in enumerate(["Hello and welcome.", "Wait one minute.", "So grind it fresh.", "Goodbye now."])))
    env = {"FFMPEG_SKILL_CACHE": str(run.at / "asked"), "DISPLAY": "", "WAYLAND_DISPLAY": ""}
    said = " --captions film.srt --language en"
    words = run("review film.mp4 --words" + said, env=env)["words"]
    assert words[1] == "4:Wait 5:one 6:minute." and words[2].startswith("7:So "), words
    question = {"opening": [{"title": "One minute", "from": 4, "why": "the point first"}, {"from": 1}], "unsure": [7]}
    def ask(q, more="", **o):
        return run(["review", "film.mp4", "--ask", json.dumps(q), "--no-open", *shlex.split(said + more)], env=env, **o)
    def answer(more="", **o):
        return run("review film.mp4 --answer" + more, env=env, **o)
    def post(address, path, body):
        origin = "/".join(address.split("/")[:3])
        with urlopen(Request(address + path, json.dumps(body).encode(), {"Origin": origin}), timeout=60) as r:
            return json.loads(r.read())
    answer(fails=1)

    # it returns at once, with a picture where no page is open; the page shows what would be made
    (run.at / "film_question.png").write_bytes(b"somebody else's")
    first = ask(question)
    assert first["picture"] == "film_question-2.png" and (run.at / "film_question.png").read_bytes() == b"somebody else's", first
    assert [o["begins"] for o in first["openings"]] == ["Wait one minute.", "Hello and welcome."], first
    assert first["unsure"] == [{"cut": 7, "words": "So", "before": "", "after": "grind it fresh."}], first
    # nobody has said which one: the call it names is refused until somebody has
    assert first["next"].endswith("""--answer '{"opening":N,"cut":[7]}'"""), first
    run(shlex.split(first["next"])[1:], env=env, fails=1)
    assert first["status"] == "asked" and not first["opened"] and first["address"].startswith("http://127.0.0.1:"), first
    assert (run.at / first["picture"]).read_bytes()[:4] == b"\x89PNG", first
    assert answer(" --wait 0")["status"] == "waiting"
    again = ask(question, " --no-overwrite")
    assert again["status"] == "waiting" and all(again[k] == first[k] for k in ("picture", "openings", "next", "address")), again
    assert ask({"unsure": [7]}, " --no-overwrite")["why"].startswith("another question")
    plans = post(first["address"], "plans", {"cut": [0]})["plans"]
    assert len(plans) == 2 and plans[0]["seconds"] < plans[1]["seconds"] and plans[0]["title"]["lines"], plans
    assert post(first["address"], "answer", {"opening": 1, "cut": [0], "wish": " larger captions ", "by": "you"}) == {}
    got = answer()
    assert [got[k] for k in ("status", "opening", "cut", "wish", "by")] == ["answered", 1, [7], "larger captions", "you"], got
    # what was played is what is made
    call = shlex.split(got["next"])[1:]
    made = run([*call, "-o", "made.mp4", "--details", "--no-picture"], env=env)
    assert made["kept"] == plans[0]["kept"] and "So" not in " ".join(c[2] for c in made["captions"]), (made["kept"], plans[0]["kept"])
    assert not any("Hello" in c[2] for c in made["captions"]), made["captions"]

    # a number said in the chat is an answer too, and the page is given up
    second = ask(question)
    got = answer(" 2")
    assert got["opening"] == 2 and "title" not in got["edit"] and got["cut"] == [7], got
    assert answer("='{\"opening\":2,\"cut\":[]}'")["edit"] == {}
    for _ in range(50):
        try:
            post(second["address"], "here", {})
        except (URLError, OSError):
            break
        time.sleep(.1)
    else:
        raise AssertionError("the page of an answered question is still there")

    # only about words: the call it names is one that is taken, and what they wish goes along
    only = ask({"unsure": [7]})
    assert run(shlex.split(only["next"])[1:], env=env)["cut"] == [7], only
    assert answer("""='{"cut":[],"wish":"slower"}'""")["wish"] == "slower"

    # a browser that starts and shows nothing is none; one that asks for the page has it
    if os.name == "posix" and sys.platform != "darwin":
        there = run.at / "bin"
        there.mkdir()
        def browser(does):
            (there / "xdg-open").write_text(f"#!{sys.executable}\n{does}\n")
            (there / "xdg-open").chmod(0o755)
            run_env = dict(env, DISPLAY=":9", PATH=f"{there}{os.pathsep}{os.environ['PATH']}")
            return run(["review", "film.mp4", "--ask", json.dumps(question), *shlex.split(said)], env=run_env)
        assert not browser("raise SystemExit(3)")["opened"]
        doc = browser("import sys, urllib.request\nurllib.request.urlopen(sys.argv[1]).read()")
        assert doc["opened"] and "picture" not in doc and doc["next"].endswith("--answer"), doc

    # nor is one about words whose times are others now, though they changed while the answer was waited for
    late = ask(question)
    (run.at / "film.words.json").write_text(json.dumps({"words": [{"word": "Hello", "start": 1, "end": 2}]}))
    assert "changed after the question" in answer(" 1", fails=1)["error"]["message"]
    (run.at / "film.words.json").unlink()
    waits = subprocess.Popen([run.program, "review", "film.mp4", "--answer", "--wait", "30", "--json"], cwd=run.at,
                             env=dict(os.environ, **env), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    time.sleep(1)
    (run.at / "film.words.json").write_text("{}")
    post(late["address"], "answer", {"opening": 1, "cut": []})
    out = waits.communicate(timeout=60)[0]
    assert waits.returncode and "changed after the question" in out, out
    (run.at / "film.words.json").unlink()

    # an answer about a film that is another one now is not used
    ask(question)
    run.make("-i made.mp4 -c copy", "film.mp4")
    assert "changed after the question" in answer(" 1", fails=1)["error"]["message"]
    ask({"unsure": [7]}, """ --edit '{"keep":"1"}'""", fails=1)
    # it may take a minute; with the doubtful word left in it is longer than that
    ask({"unsure": [1]}, """ --edit '{"max_seconds":1}'""", fails=1)
    for wrong in ({"opening": [{"from": 1}]}, {"opening": [{"from": 1}, {"from": 99}]}, {"unsure": ["so"]}, {}):
        ask(wrong, fails=1)


# 5.7.1: what a check of the whole program found


def seconds(run, name):
    """How long each track is, and when it starts."""
    out = subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,start_time,duration",
                                   "-of", "json", name], cwd=run.at)
    return {s["codec_type"]: (float(s["start_time"]), float(s["duration"])) for s in json.loads(out)["streams"]}


def brightness(run, name, at=0.0):
    """The brightness of every picture from `at` on, as whole numbers."""
    out = subprocess.run(["ffmpeg", "-v", "error", "-ss", str(at), "-i", name, "-an", "-vf",
                          "signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-", "-f", "null", "-"],
                         cwd=run.at, capture_output=True, text=True, check=True).stdout
    return [round(float(line.split("=")[1])) for line in out.splitlines() if "YAVG" in line]


def heard(run, name, hz):
    """When a tone is first and last heard."""
    band = f"aresample=async=1:first_pts=0,pan=mono|c0=c0,bandpass=f={hz}:w=40,bandpass=f={hz}:w=40"
    out = subprocess.run(["ffmpeg", "-hide_banner", "-i", name, "-vn", "-af", f"{band},silencedetect=n=-40dB:d=0.2",
                          "-f", "null", "-"], cwd=run.at, capture_output=True, text=True, check=True).stderr
    silent = [tuple(map(float, s)) for s in re.findall(r"silence_start: (\S+)[^$]*?silence_end: (\S+)", out)]
    first = silent[0][1] if silent and silent[0][0] < 0.1 else 0.0
    later = [a for a, _ in silent if a > first]
    return first, later[0] if later else None


NUMBERED = ("-f lavfi -i \"color=black:s=128x72:r=30:d=8,format=yuv420p,geq=lum='16+N*0.8':cb=128:cr=128\" "
            "-f lavfi -i sine=d=8 -c:v libx264 -crf 4 -c:a aac")


@case
def the_file_that_was_there_is_there_when_a_later_pass_does_not_come_through(run):
    # the copy misses the length asked for and is made again, and FFmpeg is not allowed the time for that
    run.make("-f lavfi -i testsrc2=s=1920x1080:r=30:d=40 -c:v libx264 -preset ultrafast -g 600", "big.mp4")
    (run.at / "kept.mkv").write_bytes(b"what was there")
    run("cut big.mp4 --start 3 --end 38 --timeout 1 --preset veryslow -o kept.mkv", fails=124)
    assert (run.at / "kept.mkv").read_bytes() == b"what was there"
    # where nothing was before, what the first pass wrote does not stay
    run("cut big.mp4 --start 3 --end 38 --timeout 1 --preset veryslow -o fresh.mkv", fails=124)
    left = [p.name for p in run.at.iterdir() if "ffskill" in p.name or p.name == "fresh.mkv"]
    assert not left, left
    run("cut a.mp4 --start 1.02 --end 2 -o kept.mkv")
    assert (run.at / "kept.mkv").stat().st_size > 1000


@case
def the_output_named_in_the_call_goes_before_the_one_in_the_project(run):
    (run.at / "own.json").write_text(json.dumps({"output": "first.mp4", "clips": [{"src": "a.mp4", "in": "0", "out": "1"}]}))
    (run.at / "first.mp4").write_bytes(b"what was there")
    assert Path(run("render own.json -o second.mp4")["output"]).name == "second.mp4"
    assert (run.at / "first.mp4").read_bytes() == b"what was there" and (run.at / "second.mp4").exists()


@case
def half_a_look_is_half_a_look(run):
    (run.at / "invert.cube").write_text("LUT_3D_SIZE 2\n" + "".join(
        f"{1 - r} {1 - g} {1 - b}\n" for b in (0, 1) for g in (0, 1) for r in (0, 1)))
    run.make("-f lavfi -i color=0x303030:s=64x64:r=5:d=1 -c:v libx264 -pix_fmt yuv420p", "dark.mp4")
    light = []
    for strength in ("0", "0.25", "0.9", "1"):
        run(f"color dark.mp4 --lut invert.cube --lut-strength {strength} -o l.mp4")
        light.append(brightness(run, "l.mp4")[0])
    assert light == sorted(light) and light[1] - light[0] < (light[3] - light[0]) / 2 < light[2] - light[0], light


@case
def a_file_that_stops_in_the_middle_does_not_pass_the_look_at_its_content(run):
    run.make("-i a.mp4 -c copy -movflags +faststart", "front.mp4")
    whole = (run.at / "front.mp4").read_bytes()
    (run.at / "short.mp4").write_bytes(whole[:len(whole) * 2 // 3])
    assert rows(run("check short.mp4 --content", fails=1))["whole_file"]["status"] == "FAIL"
    assert "whole_file" not in rows(run("check front.mp4 --content"))


@case
def a_matroska_file_whose_clock_does_not_start_at_0_is_as_long_as_it_plays(run):
    run.make("-i a.mp4 -c copy -output_ts_offset 5", "later.mkv")
    for words, long in (("edit later.mkv --title Hi -o x.mp4", 4), ("fit later.mkv --duration 3.8 --method speed -o x.mp4", 3.8),
                        ("reverse later.mkv -o x.mp4", 4), ("loop later.mkv --count 2 -o x.mp4", 8)):
        run(words)
        got = seconds(run, "x.mp4")
        assert all(abs(got[k][1] - long) < 0.15 for k in ("video", "audio")), (words, got)


@case
def the_sound_goes_on_after_the_last_picture_in_a_short(run):
    run.make("-f lavfi -i testsrc2=s=320x180:r=30:d=3 -f lavfi -i sine=d=5 -c:v libx264 -pix_fmt yuv420p -c:a aac", "talk.mp4")
    run("make short talk.mp4 --frame 16:9 --captions off --keep-pauses --no-picture -o x.mp4")
    got = seconds(run, "x.mp4")
    assert all(abs(got[k][1] - 5) < 0.1 for k in ("video", "audio")), got


@case
def a_copy_shows_nothing_from_before_the_cut(run):
    run.make(NUMBERED, "numbered.mp4")
    encoders = subprocess.check_output(["ffmpeg", "-v", "error", "-encoders"], text=True)
    if "libsvtav1" in encoders:
        run.make("-i numbered.mp4 -c:v libsvtav1 -preset 12 -crf 10 -g 60 -c:a copy", "av1.mp4")
        run("cut av1.mp4 --start 1.3 --end 3 -o x.mp4")
        assert abs(brightness(run, "x.mp4")[0] - (16 + 39 * .8)) < 3, brightness(run, "x.mp4")[:4]
        assert run("cut av1.mp4 --start 2 --end 4 -o x.mp4")["lossless"], "a cut at a keyframe is still a copy"
    # in a transport stream the sound comes a little before the picture, and the first picture is the one asked for
    run.make("-i numbered.mp4 -c copy", "numbered.ts")
    run("cut numbered.ts --start 1.4 --end 3 --smart -o x.mp4")
    assert abs(brightness(run, "x.mp4")[0] - (16 + 42 * .8)) < .7, brightness(run, "x.mp4")[:4]
    # and its sound is where it was in the picture, in one piece and in two
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=5 -f lavfi -i \"sine=2000:r=48000:d=5,volume=0:enable='not(between(t,2,2.4))'\" "
             "-c:v libx264 -preset ultrafast -g 25 -pix_fmt yuv420p -c:a aac", "marked.ts")
    for call, at in (("--start 1.5 --end 4", .5), ("--start 1.5 --end 4 --accurate", .5), ("--segments 0.5-1,1.7-3", .8)):
        run(f"cut marked.ts {call} -o x.mp4")
        first, last = heard(run, "x.mp4", 2000)
        assert abs(first - at) < .08 and abs(last - at - .4) < .08, (call, first, last)
    # what lies before the beginning of such a cut is not played by a loop of it either
    run("cut numbered.mp4 --start 1.4 --end 4 -o piece.mp4")
    run("loop piece.mp4 --count 2 -o x.mp4")
    twice, once = brightness(run, "x.mp4"), brightness(run, "piece.mp4")
    assert len(twice) == 2 * len(once) and twice[5] > twice[0] and abs(twice[len(once)] - once[0]) < 2, (len(once), len(twice))


@case
def what_is_laid_over_a_sound_that_starts_late_is_heard_when_it_was_asked_for(run):
    run.make("-f lavfi -i testsrc2=s=320x180:r=30:d=5 -itsoffset 0.8 -f lavfi -i sine=300:d=4.2 -map 0:v -map 1:a "
             "-c:v libx264 -pix_fmt yuv420p -c:a aac", "late.mp4")
    run.make("-f lavfi -i color=red:s=320x180:r=30:d=2 -f lavfi -i sine=2000:d=2 -c:v libx264 -pix_fmt yuv420p -c:a aac", "red.mp4")
    run.make("-f lavfi -i sine=2000:d=2", "bed.wav")
    run("broll late.mp4 --insert red.mp4 --at 2.5 --duration 1 --audio mix -o x.mp4")
    first, last = heard(run, "x.mp4", 2000)
    assert abs(first - 2.5) < .06 and abs(last - 3.5) < .06, (first, last)
    run("audio late.mp4 --music bed.wav --music-volume 0 -o x.mp4")
    first, last = heard(run, "x.mp4", 2000)
    assert first < .06 and abs(last - 2) < .06, (first, last)


@case
def a_track_out_of_step_is_no_unchanged_one(run):
    run.make("-i a.mp4 -c:v copy -c:a pcm_s16le", "ref.mov")
    for tracks, row in (("-map 0:v -map 1:a", "audio_change_scope"), ("-map 1:v -map 0:a", "change_scope")):
        run.make(f"-i ref.mov -itsoffset 1 -i ref.mov {tracks} -c copy", "moved.mov")
        got = rows(run("check moved.mov --compare ref.mov --expect-changed none --expect-audio-changed none", fails=1))
        assert got[row]["status"] == "FAIL" and "1.00 s into this file" in str(got[row]), got[row]
    # all of the sound was meant to change, said in one piece or in two
    for said in ("0-9", "0-2.5 --expect-audio-changed 2.5-9"):
        run.make("-i ref.mov -itsoffset 1 -i ref.mov -map 0:v -map 1:a -c copy", "moved.mov")
        got = rows(run("check moved.mov --compare ref.mov --expect-changed none --expect-audio-changed " + said))
        assert "into this file" not in str(got["audio_change_scope"]), got["audio_change_scope"]
    run("check ref.mov --compare ref.mov --expect-changed none --expect-audio-changed none")
    # a picture that begins late in both files is over before the files' length has passed once more
    run.make("-itsoffset 1 -i ref.mov -i ref.mov -map 0:v -map 1:a -t 4 -c copy", "from1.mov")
    run.make("-itsoffset 1.48 -i ref.mov -i ref.mov -map 0:v -map 1:a -t 4 -c copy", "from1h.mov")
    for said, all_of_it in (("1-4", True), ("1-2.5", False)):
        got = rows(run(f"check from1h.mov --compare from1.mov --expect-changed {said} --expect-audio-changed none", fails=None))
        assert ("into this file" not in str(got["change_scope"])) == all_of_it, (said, got["change_scope"])
    # what was removed before the pictures begin brings them forward, and it is from there that they are counted
    run.make("-itsoffset 2 -i ref.mov -i ref.mov -map 0:v -map 1:a -t 5 -c copy", "from2.mov")
    for said, all_of_it in (("0.5-4", True), ("0.5-3.5", False)):
        got = rows(run(f"check from1.mov --compare from2.mov --expect-removed 0-1.5 --expect-changed {said}", fails=None))
        assert ("into this file" not in str(got["change_scope"])) == all_of_it, (said, got["change_scope"])
    # nor is a sound that is over in two tenths of a second
    run.make("-i a.mp4 -t 0.2 -map 0:v -map 0:a -c:v libx264 -preset ultrafast -c:a pcm_s16le", "blip.mov")
    run.make("-i a.mp4 -itsoffset 1 -i blip.mov -map 0:v -map 1:a -c:v libx264 -preset ultrafast -c:a copy", "blip-late.mov")
    run.make("-i a.mp4 -i blip.mov -map 0:v -map 1:a -c:v libx264 -preset ultrafast -c:a copy", "blip-ref.mov")
    got = rows(run("check blip-late.mov --compare blip-ref.mov --expect-audio-changed none", fails=1))
    assert "1.00 s into this file" in str(got["audio_change_scope"]), got["audio_change_scope"]


@case
def what_a_track_leaves_empty_counts_in_the_look_at_the_content(run):
    clip = "-f lavfi -i testsrc2=s=320x180:r=30:d={} -f lavfi -i anoisesrc=d={}:a=0.3 -c:v libx264 -pix_fmt yuv420p -c:a aac"
    run.make(clip.format(6, 1.5), "mute-end.mp4")
    run.make(clip.format(2, 6), "still-end.mp4")
    assert "75% silent" in str(rows(run("check mute-end.mp4 --content"))["silence"])
    assert "longest 4.0s" in str(rows(run("check still-end.mp4 --content"))["frozen"])


@case
def the_next_call_that_is_offered_can_be_made(run):
    run("edit a.mp4 --grayscale -o one.mp4")
    run("edit one.mp4 --title Hi -o two.mp4")
    line = next(x for x in run.said.splitlines() if "one call does all of it" in x)
    words = shlex.split(line.split("ffmpeg-skill ")[1])
    p = subprocess.run([run.program, *words], cwd=run.at, capture_output=True, text=True)
    assert p.returncode == 0, p.stderr
    # a short's: with the captions it was asked with
    talk = "".join(f"{i + 1}\n00:00:0{i},000 --> 00:00:0{i},900\nSentence number {i}.\n\n" for i in range(4))
    (run.at / "talk.srt").write_text(talk)
    doc = run("make short a.mp4 --captions talk.srt --max-seconds 1 --no-picture -o x.mp4", fails=3)
    assert "--captions talk.srt" in json.dumps(doc) and "--keep NUMBERS" in json.dumps(doc), doc


@case
def nothing_is_made_where_something_beside_it_may_not_be_replaced(run):
    (run.at / "taken.png").write_bytes(b"what was there")
    run("make short a.mp4 --captions off --keep-pauses -o taken.mp4 --no-overwrite", fails=1)
    assert not (run.at / "taken.mp4").exists() and (run.at / "taken.png").read_bytes() == b"what was there"


@case
def sounds_are_written_as_their_format_can_hold_them(run):
    run.make("-f lavfi -i sine=r=44100:d=4", "cd.wav")
    run.make("-f lavfi -i sine=r=96000:d=4", "fine.wav")
    for src, out in (("cd.wav", "x.opus"), ("cd.wav", "x.mp3"), ("fine.wav", "x.mp3")):
        doc = run(f"loudness {src} -o {out}")
        assert doc["status"] == "completed" and all(v.get("ok") is not False for v in doc["verification"]), doc["verification"]
    run("loudness cd.wav --sample-rate 44100 -o x.opus", fails=1)


@case
def a_rough_batch_is_not_taken_for_a_finished_one(run):
    (run.at / "many").mkdir(exist_ok=True)
    shutil.copy(run.at / "a.mp4", run.at / "many" / "x.mp4")
    (run.at / "steps.json").write_text(json.dumps({"glob": "*.mp4", "steps": [["fit", "{in}", "-o", "{out}", "--width", "160"]]}))
    run("batch many --recipe steps.json --fast --no-overwrite")
    rough = next((run.at / "many" / "out").glob("*.mp4")).read_bytes()
    # another one stands there now, as after a change of the steps
    assert "--overwrite" in json.dumps(run("batch many --recipe steps.json --no-overwrite", fails=1))
    run("batch many --recipe steps.json")
    assert next((run.at / "many" / "out").glob("*.mp4")).read_bytes() != rough


@case
def uninstall_takes_what_setup_wrote(run):
    env = {"HOME": str(run.at / "house"), "USERPROFILE": str(run.at / "house")}
    (run.at / "house").mkdir(exist_ok=True)
    run("setup --dir skills --no-ffmpeg --no-overwrite", env=env)
    folder = run.at / "skills" / "ffmpeg-skill"
    (folder / "notes.md").write_text("mine")
    run("setup --dir skills --uninstall --no-overwrite", env=env)
    assert [p.name for p in folder.iterdir()] == ["notes.md"]
    run("setup --dir skills --uninstall --no-overwrite", env=env)
    # the skill goes back beside what is the user's own, and never over it
    run("setup --dir skills --no-ffmpeg --no-overwrite", env=env)
    assert (folder / "SKILL.md").is_file() and (folder / "notes.md").read_text() == "mine"
    run("setup --dir skills --uninstall --no-overwrite", env=env)
    (folder / "LICENSE").write_text("another program's")
    assert "not this skill" in json.dumps(run("setup --dir skills --no-ffmpeg --no-overwrite", env=env, fails=1))
    (folder / "LICENSE").unlink()
    (folder / "notes.md").unlink()
    run("setup --dir skills --no-ffmpeg --no-overwrite", env=env)
    run("setup --dir skills --uninstall --no-overwrite", env=env)
    assert not folder.exists()


def chip_of(program):
    """What the program was built for, out of its own head: on a Mac with an Apple chip the one for Intel runs too."""
    head = program.read_bytes()[:20]
    if head[:4] == b"\xcf\xfa\xed\xfe":
        return {0x01000007: "x64", 0x0100000c: "arm64"}[int.from_bytes(head[4:8], "little")]
    if head[:4] == b"\x7fELF":
        return {62: "x64", 183: "arm64"}[int.from_bytes(head[18:20], "little")]
    return "x64" # Windows has one


def release(run, folder, program, version, wrong=False):
    """A release as npm/release.py makes one, for this system alone, in a folder that stands for the website."""
    system = {"Linux": "linux", "Darwin": "darwin", "Windows": "win32"}[platform.system()]
    chip = chip_of(run.program)
    name = "ffmpeg-skill.exe" if os.name == "nt" else "ffmpeg-skill"
    at, last = folder / "download" / f"v{version}", folder / "latest/download"
    for d in (at, last):
        d.mkdir(parents=True, exist_ok=True)
    archive = at / f"ffmpeg-skill-{version}-{system}-{chip}{'.zip' if os.name == 'nt' else '.tar.gz'}"
    if os.name == "nt":
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("README.md", "read me")
            z.write(program, name)
    else:
        with tarfile.open(archive, "w:gz") as t:
            t.add(Path(__file__), "README.md")
            t.add(program, name)
    sum_ = hashlib.sha256(archive.read_bytes()).hexdigest()
    (last / "SHA256SUMS").write_text(f"{'0' * 64 if wrong else sum_}  {archive.name}\n")


def newer(program, n):
    """A version after this one that is written with as many letters."""
    return f"9.{n}.0" if len(version_at(program)) == 5 else f"9.1{n}.0"


def says_it_is(run, program, version):
    """The program under test, saying it is another version: the same number of letters in its place."""
    now = version_at(program)
    assert len(now) == len(version)
    other = run.at / f"v{version}" / program.name
    other.parent.mkdir(exist_ok=True)
    other.write_bytes(program.read_bytes().replace(now.encode(), version.encode()))
    other.chmod(0o755)
    if sys.platform == "darwin":
        subprocess.run(["codesign", "--force", "--sign", "-", other], check=True, capture_output=True)
    return other


def a_home_with_it(run, name):
    """(its variables, what it has of the skill): `setup` has run for two agents there."""
    home = run.at / name
    (home / "skills").mkdir(parents=True)
    env = {n: str(home) for n in ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "CLAUDE_CONFIG_DIR")}
    env |= {"CI": "", "FFMPEG_SKILL_ROOTS": "", "FFMPEG_SKILL_RELEASES": (run.at / (name + " site")).as_uri()}
    assert run("setup --claude --cursor --no-ffmpeg --no-overwrite", env=env, fails=None)["status"] == "completed"
    own = next(p for p in (home / "ffmpeg-skill", home / "Library/Application Support/ffmpeg-skill") if p.is_dir())
    here = next(p for p in (own / "bin").iterdir() if p.name.startswith("ffmpeg-skill"))

    def all_of_it():
        files = [here, *(d / "skills/ffmpeg-skill/SKILL.md" for d in (home, home / ".cursor"))]
        return [f.read_bytes() for f in files]
    return env, here, all_of_it, run.at / (name + " site")


def version_at(program):
    return subprocess.run([program, "--version"], capture_output=True, text=True).stdout.split()[-1]


@case
def an_update_is_all_of_it_or_nothing(run):
    env, here, all_of_it, site = a_home_with_it(run, "up dated")
    do = lambda words="", **k: run(f"update {words} --no-overwrite", env=env, **k)
    first, was, v10, v11 = version_at(here), all_of_it(), newer(here, 1), newer(here, 2)
    # no website, the same version, and an older one
    assert "nothing was changed" in do(fails=1)["error"]["hint"]
    for v in (first, "1.0.0"):
        release(run, site, here, v)
        doc = do()
        assert doc["updated"] is False and all_of_it() == was, doc
    later, last = says_it_is(run, run.program, v10), says_it_is(run, run.program, v11)
    # what is not as it was published, what does not run, and what is another version than it is called
    release(run, site, later, v10, wrong=True)
    assert "did not arrive" in do(fails=1)["error"]["message"] and all_of_it() == was
    broken = run.at / "broken"
    broken.write_bytes(b"no program")
    broken.chmod(0o755)
    for program in (broken, last):
        release(run, site, program, v10)
        assert "does not run here" in do(fails=1)["error"]["message"] and all_of_it() == was
    release(run, site, later, v10)
    doc = do("--check")
    assert (doc["newest"], doc["version"], doc["updated"]) == (v10, first, False) and all_of_it() == was, doc
    # a place for the instructions that cannot be written: everything stays, and so does what somebody added to them
    with open(Path(env["HOME"]) / "skills/ffmpeg-skill/SKILL.md", "ab") as f:
        f.write(b"\nAnd always in blue.\n")
    plain, was = was, all_of_it()
    (Path(env["HOME"]) / "skills/ffmpeg-skill/SKILL.md").chmod(0o600)
    other = Path(env["HOME"]) / ".cursor/skills/ffmpeg-skill"
    (other / "LICENSE").unlink()
    (other / "LICENSE").mkdir()
    (other / "LICENSE/mine").write_text("keep")
    assert "cannot be read" in do(fails=1)["error"]["message"] and all_of_it() == was
    assert (other / "LICENSE/mine").read_text() == "keep" and version_at(here) == first
    shutil.rmtree(other / "LICENSE")
    # the second agent fails after the first one has it: an earlier setup was stopped there
    half = other.parent / "ffmpeg-skill.tmp-1"
    (half / "original").mkdir(parents=True)
    (half / "original/SKILL.md").write_text("mine")
    error = do(fails=1)["error"]
    assert "put in place" in error["message"] and "as it was before" in error["hint"], error
    assert all_of_it() == was and version_at(here) == first
    if os.name != "nt":
        assert (Path(env["HOME"]) / "skills/ffmpeg-skill/SKILL.md").stat().st_mode & 0o777 == 0o600
    shutil.rmtree(half)
    was = plain
    # a folder that was given by hand is known too, and so is ~/.claude where CLAUDE_CONFIG_DIR leads elsewhere
    run(["setup", "--dir", "team skills", "--claude", "--no-ffmpeg", "--no-overwrite"], env=env)
    run(["setup", "--dir", str(here.parent.parent / "own"), "--no-ffmpeg", "--no-overwrite"], env=env)
    run(["setup", "--claude", "--no-ffmpeg", "--no-overwrite"], env=dict(env, CLAUDE_CONFIG_DIR=str(Path(env["HOME"]) / ".claude")))
    places = [run.at / "team skills/ffmpeg-skill/SKILL.md", here.parent.parent / "own/ffmpeg-skill/SKILL.md", *(Path(env["HOME"]) / d / "skills/ffmpeg-skill/SKILL.md" for d in ("", ".claude", ".cursor"))]
    for f in places:
        f.write_bytes(b"---\nname: ffmpeg-skill\n---\nold")
    # one that was stopped half way leaves a folder, and another program of the name can be the first on PATH
    stopped = here.parent.parent / "update-4000000000"
    (stopped / "new").mkdir(parents=True)
    os.utime(stopped, (1, 1))
    first_on_path = run.at / "another place"
    first_on_path.mkdir()
    shutil.copy(run.program, first_on_path)
    doc = run("update --no-overwrite", env=dict(env, PATH=f"{first_on_path}{os.pathsep}{os.environ['PATH']}"))
    assert (doc["from"], doc["version"], doc["updated"]) == (first, v10, True) and len(doc["agents"]) == 5, doc
    assert "another place" in doc["warnings"][0], doc
    assert version_at(here) == v10 and {f.read_bytes() for f in places} == {was[1]} == {was[2]}
    # back, and forth again
    assert do("--rollback")["version"] == first and all_of_it() == was
    assert do("--rollback")["version"] == v10 == version_at(here)
    # the power went while the second agent had not got it yet: the program is the newest, the instructions are not
    half, one, other = here.parent.parent / "update-4000000001", places[-1], places[-1].parent
    mine, gone = b"---\nname: ffmpeg-skill\n---\nmine", run.at / "no agent any more/SKILL.md"

    def stopped_half_way():
        (half / "old").mkdir(parents=True)
        shutil.copy(run.program, half / "old" / here.name)
        (half / "old/1-SKILL.md").write_bytes(mine)
        (half / "old/2-SKILL.md").write_bytes(b"x")
        (half / "old/PLACES.txt").write_text(f"1-SKILL.md: {one}\n-: {other / 'LICENSE'}\n2-SKILL.md: {gone}\n")
        os.utime(half, (1, 1))
        # its setup had just taken that agent's file away
        aside = other.parent / "ffmpeg-skill.tmp-4000000002/original"
        aside.mkdir(parents=True)
        (aside / "SKILL.md").write_bytes(mine)
        one.unlink()

    stopped_half_way()
    doc = do("--check")
    assert (doc["version"], doc["updated"], doc["stopped_half_way"]) == (v10, False, True) and (half / "old/1-SKILL.md").is_file(), doc
    doc = do()
    assert (doc["version"], doc["updated"], len(doc["agents"])) == (v10, True, 5) and {f.read_bytes() for f in places} == {was[1]}, doc
    assert not half.exists() and not gone.exists() and not [p for p in other.parent.iterdir() if ".tmp-" in p.name]
    assert do()["updated"] is False and "stopped_half_way" not in do("--check")
    # the program had just been taken away as well, and a setup is at work: nothing is done until that one is over
    stopped_half_way()
    here.unlink()
    if os.name != "nt":
        import fcntl
        with open(here.parent / "setting-up", "w") as lock:
            fcntl.flock(lock, fcntl.LOCK_SH)
            error = do("--rollback", fails=1)["error"]
            assert "setup` is running" in error["message"] and (half / "old/1-SKILL.md").is_file(), error
    assert do()["version"] == v10 == version_at(here) and {f.read_bytes() for f in places} == {was[1]}
    # undone only: each file as it was, the one that was not there gone again
    (other / "LICENSE").write_text("of the new one")
    stopped_half_way()
    doc = do("--rollback")
    assert (doc["from"], doc["version"]) == (v10, first) and version_at(here) == first and one.read_bytes() == mine, doc
    assert not (other / "LICENSE").exists() and not half.exists() and not [p for p in other.parent.iterdir() if ".tmp-" in p.name]
    assert do()["version"] == v10 and {f.read_bytes() for f in places} == {was[1]}
    assert do("--rollback")["version"] == first and do("--rollback")["version"] == v10
    assert not [p.name for p in here.parent.parent.iterdir() if p.name.startswith("update-")]
    if os.name != "nt": # called by a link with a tool's name while it is replaced: still that tool
        import fcntl
        (run.at / "probe").symlink_to(here)
        with open(here.parent / "in-use", "w") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            with subprocess.Popen([run.at / "probe", "a.mp4", "--json"], cwd=run.at, env=dict(os.environ, **env), stdout=subprocess.PIPE) as p:
                time.sleep(.5)
                assert p.poll() is None
                fcntl.flock(lock, fcntl.LOCK_UN)
                assert "duration" in p.stdout.read().decode()
    # nothing of it stays behind
    shutil.rmtree(here.parent.parent / "own")
    (here.parent / "ffmpeg-skill.old-1.exe").write_bytes(b"")
    run("setup --claude --uninstall --no-overwrite", env=dict(env, CLAUDE_CONFIG_DIR=str(Path(env["HOME"]) / ".claude")))
    run("setup --uninstall --no-overwrite", env=env)
    assert not here.parent.parent.exists() or not list(here.parent.parent.rglob("*")), list(here.parent.parent.rglob("*"))
    assert "setup has put no" in do(fails=1)["error"]["message"]


@case
def an_update_by_itself_is_for_those_who_asked(run):
    env, here, all_of_it, site = a_home_with_it(run, "by itself")
    first, v10, v11 = version_at(here), newer(here, 1), newer(here, 2)
    later = says_it_is(run, run.program, v10)
    release(run, site, later, v10)
    notes = here.parent.parent / "update.json"

    def use(**more):
        run("check a.mp4", env=dict(env, **more))
        return run.said

    def becomes(version):
        soon(f"{version} is in place", lambda: f"-> {version} " in notes.read_text())
        assert version_at(here) == version
    use()
    assert not notes.exists() and version_at(here) == first
    assert run("update --auto maybe --no-overwrite", env=env, fails=2)["error"]
    assert run("update --auto on --no-overwrite", env=env)["auto"] is True
    # not in a run of tests, and not where only some folders may be touched
    use(CI="true")
    use(FFMPEG_SKILL_ROOTS=str(run.at))
    assert json.loads(notes.read_text()).get("next") is None
    use()
    becomes(v10)
    # said once, and not looked for again the same day
    said = use()
    assert "updated itself" in said and "--rollback" in said, said
    assert "updated itself" not in use()
    release(run, site, says_it_is(run, run.program, v11), v11)
    use()
    time.sleep(1)
    assert version_at(here) == v10
    # what was rolled back does not come again by itself; the one after it does
    release(run, site, later, v10)
    run("update --rollback --no-overwrite", env=env)
    tomorrow = lambda: notes.write_text(json.dumps(dict(json.loads(notes.read_text()), next=0)))
    tomorrow()
    use()
    soon("it has looked", lambda: json.loads(notes.read_text())["next"] > time.time() + 5000)
    assert version_at(here) == first
    release(run, site, run.at / f"v{v11}" / run.program.name, v11)
    tomorrow()
    use()
    becomes(v11)
    # what went wrong by itself is said, once
    v12 = newer(here, 3)
    release(run, site, later, v12, wrong=True)
    tomorrow()
    use()
    soon(f"{v12} was tried", lambda: v12 in notes.read_text())
    said = use()
    assert "could not be put in place by itself" in said and "did not arrive" in said, said
    assert "by itself" not in use() and version_at(here) == v11 and json.loads(notes.read_text())["next"] > time.time() + 5000
    assert run("update --auto off --no-overwrite", env=env)["auto"] is False


@case
def no_edit_is_changed_under_way_by_an_update(run):
    env, here, all_of_it, site = a_home_with_it(run, "under way")
    v10 = newer(here, 1)
    release(run, site, says_it_is(run, run.program, v10), v10)
    # one that lasts for a minute, in a folder of its own: it is stopped below, and what it may leave is for no other case to find
    at_work = run.at / "an edit at work"
    at_work.mkdir()
    with subprocess.Popen([here, "edit", run.at / "long.mp4", "-o", "slow.mp4", "--size", "7680x4320"],
                          cwd=at_work, env=dict(os.environ, **env), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as edit:
        end = time.time() + 60
        while not any(p.name.startswith(".slow.ffskill-") for p in at_work.iterdir()) and edit.poll() is None and time.time() < end:
            time.sleep(.05)
        assert edit.poll() is None and time.time() < end, "the edit never began, or has ended too early to be of use"
        was = all_of_it()
        doc = run("update --no-overwrite", env=env, fails=1)
        assert "is working on something" in doc["error"]["message"] and all_of_it() == was, doc
        # one that came by itself waits for the edit, and no longer than it is wanted
        run("update --auto on --no-overwrite", env=env)
        run("check a.mp4", env=env)
        another = lambda: "another update" in run("update --no-overwrite", env=env, fails=1)["error"]["message"]
        soon("the update that came by itself waits", another)
        assert all_of_it() == was, "changed while the edit runs"
        run("update --auto off --no-overwrite", env=env)
        soon("it waits no longer", lambda: not another())
        assert edit.poll() is None, "the edit has ended too early to be of use"
        assert all_of_it() == was, "changed while the edit runs"
        edit.terminate()
    for _ in range(50): # on Windows ffmpeg, which it had started, may hold on for a moment
        if run("update --no-overwrite", env=env, fails=None).get("updated"):
            break
    assert version_at(here) == v10, version_at(here)


@case
def titles_and_captions_keep_every_sign(run):
    (run.at / "list.txt").write_text("0:00 C:\\\n0:02 B\n")
    run("metadata a.mp4 --chapters list.txt -o x.mp4")
    found = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_chapters", "-of", "json", "x.mp4"], cwd=run.at))
    assert [c["tags"]["title"] for c in found["chapters"]] == ["C:\\", "B"], found
    (run.at / "e.vtt").write_text("WEBVTT\n\n00:01.000 --> 00:03.000\nTom &amp; Jerry &lt;3\n")
    run("caption a.mp4 --srt e.vtt --mode mux -o x.mkv")
    text = subprocess.check_output(["ffmpeg", "-v", "error", "-i", "x.mkv", "-map", "0:s:0", "-f", "srt", "-"], cwd=run.at, text=True)
    assert "Tom & Jerry <3" in text, text


@case
def a_long_name_is_a_name(run):
    name = "会" * 80 + ".mp4"
    run(["fit", "a.mp4", "--width", "160", "--height", "90", "-o", name])
    assert (run.at / name).exists() and not [p.name for p in run.at.iterdir() if "ffskill" in p.name]
    (run.at / name).unlink()


@case
def a_plan_whose_check_fails_fails(run):
    run("fit a.mp4 --aspect 1:1 --width 64 --plan plan.json -o x.mp4")
    plan = json.loads((run.at / "plan.json").read_text())
    plan["verify"] = [{"tool": "check", "platform": "shorts"}]
    (run.at / "plan.json").write_text(json.dumps(plan))
    doc = run("render plan.json", fails=1)
    assert doc["status"] == "failed" and doc["error"]["kind"] == "verification" and doc["check"], doc


@case
def what_a_project_cannot_do_is_said_before_it_is_tried(run):
    (run.at / "still.json").write_text(json.dumps({"output": "x.mp4", "clips": [{"src": "a.mp4", "in": "0", "out": "1", "speed": 0}]}))
    assert "speed" in run("render still.json", fails=1)["error"]["message"]
    (run.at / "to").mkdir(exist_ok=True)
    run("render --template x,shorts a.mp4 -o to/")
    assert len(list((run.at / "to").iterdir())) >= 2, list((run.at / "to").iterdir())
    doc = run(["prove", "ffmpeg -i a.mp4 -ss 1 -t 2 p.mp4", "--no-overwrite"])
    assert doc["status"] == "ok", doc


@case
def the_page_replaces_nothing_it_did_not_make(run):
    (run.at / "own").mkdir(exist_ok=True)
    shutil.copy(run.at / "a.mp4", run.at / "own" / "film.mp4")
    (run.at / "own" / "film_short.png").write_bytes(b"what was there")
    with page_of(run, "own/film.mp4") as page:
        page("make", b"{}")
        while page("job")["running"]:
            time.sleep(0.3)
    assert (run.at / "own" / "film_short.png").read_bytes() == b"what was there"
    assert (run.at / "own" / "film_short-2.mp4").exists(), list((run.at / "own").iterdir())


def luma(run, name, more=""):
    """How bright every frame is."""
    p = subprocess.run(["ffmpeg", "-v", "error", "-i", name, "-vf", f"{more}signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-",
                        "-f", "null", "-"], cwd=run.at, capture_output=True, text=True, check=True)
    return [float(line.split("=")[1]) for line in p.stdout.splitlines() if "YAVG" in line]


def long_of(run, name, what="v:0"):
    p = subprocess.run(["ffprobe", "-v", "error", "-select_streams", what, "-show_entries", "stream=start_time,duration", "-of", "json",
                        name], cwd=run.at, capture_output=True, text=True, check=True)
    s = json.loads(p.stdout)["streams"][0]
    return float(s["start_time"]), float(s["duration"])


@case
def nothing_hidden_stays_beside_what_was_replaced(run):
    (run.at / "ow").mkdir(exist_ok=True)
    shutil.copy(run.at / "b.mp4", run.at / "ow" / "out.mp4")
    run("edit a.mp4 --from 1 -o ow/out.mp4")
    assert [p.name for p in (run.at / "ow").iterdir()] == ["out.mp4"], list((run.at / "ow").iterdir())


@case
def every_picture_of_a_row_is_shown_whatever_its_size(run):
    (run.at / "row").mkdir(exist_ok=True)
    for i, (colour, size) in enumerate((("black", "320x180"), ("white", "320x180"), ("black", "160x90"), ("white", "320x180"))):
        run.make(f"-f lavfi -i color={colour}:s={size} -frames:v 1", f"row/{i}.png")
    run("sequence --dir row --pattern '*.png' --fps 2 -o row.mp4")
    seen = luma(run, "row.mp4")
    assert len(seen) == 4 and [y > 100 for y in seen] == [False, True, False, True], seen


@case
def an_export_that_is_cut_short_is_as_long_as_asked(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=3,format=yuva444p10le,colorchannelmixer=aa=0.5 -c:v prores_ks -profile:v 4444", "clear.mov")
    run("export a.mp4 --preset gif --duration 1 -o one.gif")
    assert abs(long_of(run, "one.gif")[1] - 1) < 0.1, long_of(run, "one.gif")
    doc = run("export clear.mov --preset key-fill --duration 1 -o kf.mov")
    assert doc["verified"], doc
    assert abs(long_of(run, "kf.mov")[1] - 1) < 0.1 and abs(long_of(run, "kf_key.mov")[1] - 1) < 0.1
    shutil.rmtree(run.at / "seq", ignore_errors=True)
    doc = run("export clear.mov --preset png-sequence --duration 1 -o seq")
    assert len(list((run.at / "seq").glob("*.png"))) == 25, doc


@case
def a_look_shows_what_stands_on_the_screen_then(run):
    run.make("-f lavfi -i color=black:s=160x90:r=25:d=2 -f lavfi -i color=white:s=160x90:r=25:d=2 -filter_complex "
             "'[0][1]concat,select=not(mod(n\\,25))' -fps_mode vfr -c:v libx264 -preset ultrafast", "slides.mp4")
    run("look slides.mp4 --at 1.9 --no-timecode -o dark.png")
    run("look slides.mp4 --at 2.9 --no-timecode -o light.png")
    assert luma(run, "dark.png")[0] < 60 < 180 < luma(run, "light.png")[0], (luma(run, "dark.png"), luma(run, "light.png"))
    doc = run("look a.mp4 --at 1 --at 2 -o two.png")
    assert doc["verified"], doc
    # the steps that only read have no file of their own to find good, and the rest is verified all the same
    quick = ["probe", "cut copy", "cut accurate", "fit 9:16", "caption", "export x"]
    whole = ["probe", "cut copy", "cut accurate", "fit 9:16", "caption", "overlay text", "look sheet", "probe analyze", "export x",
             "loudness measure", "silence list"]
    for more, wanted in (("--quick", quick), ("", whole)):
        doc = run(f"verify a.mp4 {more} --out tried --overwrite")
        names = [s["step"] for s in doc["files"][0]["steps"]]
        assert doc["verified"] and names == wanted, (names, doc)


@case
def two_who_speak_at_once_are_both_read(run):
    (run.at / "both.srt").write_text("1\n00:00:00,200 --> 00:00:01,400\nHello there.\n\n2\n00:00:01,500 --> 00:00:03,500\nToday we talk.\n\n"
                                     "3\n00:00:01,500 --> 00:00:03,500\nYes we do!\n")
    said = json.dumps(run("make short long.mp4 --captions both.srt --only 0-4 -o both.mp4 --details"))
    assert "Today we talk" in said and "Yes we do" in said, said
    doc = run("make short long.mp4 --captions both.srt --only 20-24 -o none.mp4")
    assert abs(long_of(run, "none.mp4")[1] - 4) < 0.2, doc


@case
def a_title_breaks_where_it_is_told_to(run):
    run.make("-f lavfi -i color=black:s=640x360:r=5:d=1 -c:v libx264 -preset ultrafast", "blk.mp4")
    run(["edit", "blk.mp4", "--title", "One\nTwo", "--first", "1", "-o", "lines.mp4"])
    run(["edit", "blk.mp4", "--title", "One Two", "--first", "1", "-o", "line.mp4"])
    rows = "ffmpeg -v error -ss 0.6 -i {} -frames:v 1 -vf format=gray -f rawvideo -"
    pictures = [subprocess.run(rows.format(n).split(), cwd=run.at, capture_output=True, check=True).stdout for n in ("lines.mp4", "line.mp4")]
    tall = [sum(max(p[y * 640:(y + 1) * 640]) > 128 for y in range(360)) for p in pictures]
    assert tall[0] > 1.5 * tall[1], tall


@case
def signs_that_ask_for_colour_get_it(run):
    if not shutil.which("fc-list") or not subprocess.run(["fc-list", ":family=Noto Color Emoji"], capture_output=True, text=True).stdout.strip():
        return
    run.make("-f lavfi -i color=gray:s=640x360:r=5:d=1 -c:v libx264 -preset ultrafast", "grey.mp4")
    run(["edit", "grey.mp4", "--text", "I \u2764\ufe0f you", "-o", "heart.mp4"])
    p = subprocess.run(["ffmpeg", "-v", "error", "-ss", "0.6", "-i", "heart.mp4", "-frames:v", "1", "-vf", "signalstats,metadata=print:key=lavfi.signalstats.SATMAX:file=-",
                        "-f", "null", "-"], cwd=run.at, capture_output=True, text=True, check=True)
    assert float(p.stdout.split("SATMAX=")[1].split()[0]) > 60, p.stdout


@case
def a_late_picture_costs_no_sound(run):
    run.make("-ss 0.4 -i a.mp4 -c:v libx264 -preset ultrafast -c:a aac", "ref.mp4")
    run.make("-itsoffset 1.5 -i one.wav -t 6", "dummy.wav")
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=8 -i one.wav -t 8 -c:v libx264 -preset ultrafast -c:a aac", "s.mp4")
    run.make("-ss 0.4 -i s.mp4 -c:v libx264 -preset ultrafast -c:a aac", "sref.mp4")
    run.make("-itsoffset 2.5 -i s.mp4 -i s.mp4 -map 0:v -map 1:a -c copy", "second.mp4")
    run("sync sref.mp4 second.mp4 --replace-audio -o synced.mp4")
    start, long = long_of(run, "synced.mp4", "a:0")
    assert start < 0.1 and long > 7.3, (start, long)
    doc = run("export second.mp4 --preset copy -o kept.mp4")
    assert not any("decode" in n for n in doc.get("notes", [])) and doc["verified"], doc


@case
def a_ramp_of_a_transport_stream_comes_through(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=30:d=4 -f lavfi -i sine=r=48000:d=4,adelay=300 -c:v libx264 -preset ultrafast -pix_fmt yuv420p "
             "-c:a aac", "w.ts")
    run("speedramp w.ts --speed 2 --start 0 --end 2 -o ramp.mp4")
    assert abs(long_of(run, "ramp.mp4")[1] - 3) < 0.15


@case
def a_zoom_does_not_begin_again_on_its_last_frame(run):
    run.make("-f lavfi -i testsrc2=s=320x180 -frames:v 1", "still.png")
    run("insert still.png --duration 2.5 --fps 25 --zoom in -o z.mp4")
    moved = luma(run, "z.mp4", "tblend=all_mode=difference,")[1:]
    assert max(moved[-3:]) < 3 * max(0.5, sorted(moved)[len(moved) // 2]), moved[-5:]


@case
def there_and_back_at_its_own_speed(run):
    run.make("-f lavfi -i \"color=gray:s=160x90:r=30:d=6,drawbox=c=white:t=fill:enable='between(t,3.9,4.25)',"
             "select='if(lt(t,3),1,not(mod(n,3)))'\" -fps_mode vfr -c:v libx264 -preset ultrafast", "uneven.mp4")
    run("loop uneven.mp4 --times 1 --boomerang -o there.mp4")
    seen, (_, long) = luma(run, "there.mp4"), long_of(run, "there.mp4")
    first = next(i for i, y in enumerate(seen) if y > 180) * long / len(seen)
    assert abs(first - 4) < 0.25, first


@case
def a_sound_above_what_can_be_measured_is_levelled(run):
    run.make("-f lavfi -i anoisesrc=d=8:c=white:a=0.9 -af volume=2,highpass=200", "hot.wav")
    doc = run("loudness hot.wav -I -14 -o level.wav")
    assert doc["verified"], doc


@case
def what_stops_a_run_leaves_the_file_that_was_there(run):
    if os.name == "nt":
        return
    (run.at / "path").mkdir(exist_ok=True)
    count, real = run.at / "path" / "n", shutil.which("ffmpeg")
    (run.at / "path" / "ffmpeg").write_text(
        f"#!/bin/sh\nfor a; do case \"$a\" in *print_format=json*) echo x >> '{count}'; [ $(wc -l < '{count}') -ge 2 ] && "
        f"{{ kill -TERM $PPID; sleep 5; }};; esac; done\nexec '{real}' \"$@\"\n")
    (run.at / "path" / "ffmpeg").chmod(0o755)
    count.unlink(missing_ok=True)
    shutil.copy(run.at / "b.mp4", run.at / "was.mp4")
    before = (run.at / "was.mp4").read_bytes()
    p = subprocess.run([run.program, "loudness", "a.mp4", "-o", "was.mp4", "--overwrite"], cwd=run.at, capture_output=True, text=True,
                       env=dict(os.environ, PATH=f"{run.at / 'path'}{os.pathsep}{os.environ['PATH']}"))
    assert p.returncode == 128 + signal.SIGTERM, (p.returncode, p.stderr[-400:])
    assert (run.at / "was.mp4").read_bytes() == before, p.stderr[-400:]


@case
def a_listener_may_talk_before_it_answers(run):
    (run.at / "lis.py").write_text('import json\nprint("loading {small}")\nprint(json.dumps({"language":"en","words":['
                                   '{"word":"Hi","start":0.3,"end":0.7},{"word":"there.","start":0.8,"end":1.2}]}))\n')
    run("edit a.mp4 --captions auto --captions-to talked.srt -o talked.mp4",
        env={"FFMPEG_SKILL_LISTENER": f"'{sys.executable}' '{run.at / 'lis.py'}' {{wav}}"})
    assert "Hi there" in (run.at / "talked.srt").read_text()


@case
def a_name_with_a_second_line_goes_from_the_table_into_the_picture(run):
    asked = {"text": 'name,title\n"Ann, B.","CEO"\n', "video": "a.mp4", "output": "lt.mp4", "fit_width": 200, "duration": 2}
    doc = run(["motion-graphics/lower_thirds", json.dumps(asked), "--no-overwrite"])
    doc = doc.get("result", doc)
    run(["motion-graphics/run", json.dumps({k: doc[k] for k in ("schema", "video", "output", "elements")}), "--no-overwrite"])
    assert (run.at / "lt.mp4").exists()
    both = {"input": "a.mp4", "output": "both.mp4", "params": {"name": "Ann", "title": "CEO", "subtitle": "Chair"}}
    said = json.dumps(run(["motion-graphics/lower_third", json.dumps(both), "--no-overwrite"], fails=2))
    assert "title and subtitle" in said or "subtitle and title" in said, said
    said = run(["video-editing/trim", json.dumps({"input": "a.mp4", "output": "lt.mp4", "params": {"start": 0, "end": 1}}), "--no-overwrite"],
               fails=2)["error"]["message"]
    assert "--overwrite" not in said and "another output" in said, said


@case
def a_proof_hears_what_the_command_makes(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=30:d=8 -f lavfi -i sine=440:d=8 -c:v libx264 -preset ultrafast -g 30 -c:a aac", "step.mp4")
    (run.at / "l.txt").write_text("file 'step.mp4'\noutpoint 3\nfile 'step.mp4'\ninpoint 5\n")
    text = json.dumps(run(["prove", "ffmpeg -f concat -safe 0 -i l.txt o.mp4", "--no-overwrite"]))
    assert "ahead of" not in text and "no sound" not in text, text[:1500]
    text = json.dumps(run(["prove", "ffmpeg -i a.mp4 -vf setpts=PTS/2 -af atempo=2 o.mp4", "--no-overwrite"]))
    assert "drift apart" not in text, text[:1500]
    for colour in ("red", "blue"):
        run.make(f"-f lavfi -i color={colour}:s=40x40 -frames:v 1", f"{colour}.png")
    text = json.dumps(run(["prove", 'ffmpeg -i a.mp4 -i one.wav -i red.png -i blue.png -filter_complex '
                           '"[0:v][2:v]overlay=10:10[x];[x][3:v]overlay=W-w-10:H-h-10[v]" -map "[v]" -map 1:a -shortest o.mp4', "--no-overwrite"]))
    assert "red.png" in text and "blue.png" in text, text[:1500]


@case
def what_is_lost_is_said(run):
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=1,format=yuva444p10le,colorchannelmixer=aa=0.5 -c:v prores_ks -profile:v 4444", "seen.mov")
    doc = run("cut seen.mov --start 0 --end 0.5 --accurate -o filled.mp4")
    assert any(d["item"] == "alpha" for d in doc["source_carry"]["dropped"]), doc
    run.make("-f lavfi -i testsrc2=s=160x90:r=25:d=2 -c:v libx264 -preset veryslow -crf 45", "tiny.mp4")
    doc = run("edit tiny.mp4 --smaller -o tinier.mp4")
    if (run.at / "tinier.mp4").stat().st_size >= (run.at / "tiny.mp4").stat().st_size:
        assert any("no smaller" in n for n in doc.get("notes", [])), doc


@case
def the_page_saves_beside_an_edit_that_was_there(run):
    (run.at / "sv").mkdir(exist_ok=True)
    shutil.copy(run.at / "a.mp4", run.at / "sv" / "film.mp4")
    (run.at / "sv" / "film.edit.json").write_text("{}")
    with page_of(run, "sv/film.mp4") as page:
        names = [page("save", b"{}")["saved"] for _ in range(2)]
    assert (run.at / "sv" / "film.edit.json").read_text() == "{}"
    assert names[0] == names[1] and names[0].endswith("film.edit-2.json"), names


@case
def a_cut_that_takes_the_only_caption_still_cuts(run):
    (run.at / "music.srt").write_text("1\n00:00:01,000 --> 00:00:03,000\nMusic\n")
    run("make short a.mp4 --captions music.srt --cut 1.5-2.7 -o nomusic.mp4")
    assert abs(long_of(run, "nomusic.mp4")[1] - 2.8) < 0.15, long_of(run, "nomusic.mp4")


@case
def a_listener_may_log_in_json_beside_its_subtitles(run):
    (run.at / "logs.py").write_text("""import pathlib, sys
print('{"event": "load"}'); print('{"event": "done"}')
pathlib.Path(sys.argv[2], "sound.srt").write_text("1\\n00:00:00,200 --> 00:00:02,000\\nHello from beside.\\n")
""")
    env = {"FFMPEG_SKILL_LISTENER": f'"{sys.executable}" logs.py {{wav}} {{folder}}', "FFMPEG_SKILL_CACHE": "off",
           "FFMPEG_SKILL_MODELS": str(run.at / "no models")}
    run("caption a.mp4 --transcribe --write-srt logs.srt -o o.mp4", env=env)
    assert "Hello from" in " ".join((run.at / "logs.srt").read_text().split()), (run.at / "logs.srt").read_text()
    # a log without a transcript is none, and not one in which nobody speaks
    (run.at / "logs.py").write_text("""print('{"event": "load"}'); print('{"event": "done"}')""")
    run("caption a.mp4 --transcribe -o o.mp4", env=env, fails=1)


@case
def an_av1_copy_from_a_late_first_picture_stays_a_copy(run):
    if "libsvtav1" not in subprocess.run(["ffmpeg", "-v", "error", "-encoders"], capture_output=True, text=True).stdout:
        return
    run.make("-itsoffset 0.021 -f lavfi -i testsrc2=s=160x90:r=25:d=4 -f lavfi -i sine=d=4 -c:v libsvtav1 -preset 12 -g 50 -c:a libopus", "av1late.mkv")
    doc = run("cut av1late.mkv --start 0 --end 3 -o av1late.mp4")
    assert doc["lossless"], doc


@case
def the_next_call_has_its_options_before_the_files(run):
    (run.at / "many.srt").write_text("".join(f"{i+1}\n00:00:{i//10:02},{i%10}00 --> 00:00:{i//10:02},{i%10}90\nLine {i+1}.\n\n" for i in range(210)))
    run("make short --no-overwrite --sentences --captions many.srt -- long.mp4", json_=False)
    assert "--captions many.srt long.mp4 --sentences --part 1/4" in run.said, run.said[-600:]
    # an option that was cut short is left out of it as the whole one is
    run("make short --no-overwrite --dry-run --senten --captions many.srt long.mp4", json_=False)
    assert "make short --captions many.srt long.mp4 --sentences --part 1/4" in run.said, run.said[-600:]


@case
def what_another_run_wrote_is_not_taken_away(run):
    if os.name == "nt":
        return
    (run.at / "path2").mkdir(exist_ok=True)
    count, real = run.at / "path2" / "n", shutil.which("ffmpeg")
    # while the first result is measured, somebody else's file takes its place, and the run is stopped
    (run.at / "path2" / "ffmpeg").write_text(
        f"#!/bin/sh\nfor a; do case \"$a\" in *print_format=json*) echo x >> '{count}'; [ $(wc -l < '{count}') -ge 2 ] && "
        f"{{ echo theirs > new.tmp; mv new.tmp theirs.mp4; kill -TERM $PPID; sleep 5; }};; esac; done\nexec '{real}' \"$@\"\n")
    (run.at / "path2" / "ffmpeg").chmod(0o755)
    shutil.copy(run.at / "b.mp4", run.at / "theirs.mp4")
    p = subprocess.run([run.program, "loudness", "a.mp4", "-o", "theirs.mp4", "--overwrite"], cwd=run.at, capture_output=True, text=True,
                       env=dict(os.environ, PATH=f"{run.at / 'path2'}{os.pathsep}{os.environ['PATH']}"))
    assert p.returncode == 128 + signal.SIGTERM, (p.returncode, p.stderr[-400:])
    left, now = [f.name for f in run.at.iterdir() if "ffskill" in f.name], (run.at / "theirs.mp4").read_bytes()
    size = {n: (run.at / n).stat().st_size for n in ("a.mp4", "b.mp4")}
    assert now == b"theirs\n" and not left, (left, len(now), now[:40], size, count.read_text(), p.stderr[-800:])


@case
def what_is_finished_stays_when_a_later_file_is_stopped(run):
    if os.name == "nt":
        return
    names = [run.at / f"long_loudnorm_{t}.mp4" for t in ("streaming", "ebu-r128", "broadcast-jp")]
    # the second one stands under its name and is still being measured: a busy machine can look too late, and then it is done again
    for _ in range(20):
        for n in names:
            n.write_bytes(b"old")
        p = subprocess.Popen([str(run.program), "loudness", "long.mp4", "--versions", "streaming,ebu-r128,broadcast-jp", "--overwrite"],
                             cwd=run.at, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        until = time.time() + 300
        while names[1].read_bytes()[:3] == b"old" and p.poll() is None and time.time() < until:
            time.sleep(0.005)
        assert p.poll() is None and time.time() < until, "it ended, or never came to the second one"
        meter = None
        p.send_signal(signal.SIGSTOP)
        try:
            at_work = subprocess.run(["ps", "-A", "-o", "ppid=,pid=,args="], capture_output=True, text=True, check=True).stdout.splitlines()
            meter = next((int(x.split()[1]) for x in at_work if x.split()[0] == str(p.pid) and names[1].name in x), None)
            if meter:
                # it waits too: done in the meantime, the second one would be a finished one
                os.kill(meter, signal.SIGSTOP)
                state = subprocess.run(["ps", "-o", "stat=", "-p", str(meter)], capture_output=True, text=True).stdout.strip()
                meter = meter if state.startswith("T") else None
            p.send_signal(signal.SIGINT)
        finally:
            p.send_signal(signal.SIGCONT)
            time.sleep(0.3)
            if meter:
                try:
                    os.kill(meter, signal.SIGCONT)
                except ProcessLookupError:
                    pass
            try:
                p.wait(60)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()
        assert p.returncode == 130, p.returncode
        if meter:
            break
    else:
        raise AssertionError("never seen while the second one was being measured")
    assert names[0].stat().st_size > 1000, "the finished one was thrown away"
    assert [n.stat().st_size for n in names[1:]] == [3, 3], "one that was not finished stands in the place of what was there"
    left = [f.name for f in run.at.iterdir() if "ffskill" in f.name]
    assert not left, left


# turning video into RGB the quick way is off by up to two on a PC and by three on ARM, and how far changes with FFmpeg
EXACT = "accurate_rnd+full_chroma_int+bicubic"


def picture(run, name, at, pix="rgba", dec=""):
    """The picture of `name` at `at` seconds, as bytes."""
    return subprocess.run(["ffmpeg", "-v", "error", *dec.split(), "-ss", str(at), "-i", name, "-frames:v", "1", "-f", "rawvideo",
                           "-sws_flags", EXACT, "-pix_fmt", pix, "-"], cwd=run.at, capture_output=True, check=True).stdout


@case
def the_captions_alone_lie_over_the_video_as_if_they_were_drawn_on_it(run):
    (run.at / "two.srt").write_text("1\n00:00:00,500 --> 00:00:01,500\nHello there\n\n"
                                    '2\n00:00:02,000 --> 00:00:03,500\n<font color="#ff3030">Red</font> and white\n')
    run.make("-f lavfi -i color=0x305070:s=320x180:r=30000/1001:d=4 -f lavfi -i sine=d=4 -c:v libx264 -preset ultrafast "
             "-pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv -c:a aac", "plain.mp4")
    run("caption plain.mp4 --srt two.srt -o drawn.mp4")
    for out, dec in (("alone.mov", ""), ("alone.webm", "-c:v libvpx-vp9")):
        got = run(f"caption plain.mp4 --srt two.srt --captions-only -o {out}")
        assert got["captions_only"]["behind"] == "transparent" and got["captions_only"]["frames"] == 120, got
        got = run(f"probe {out}")
        assert (got["video"]["width"], got["video"]["height"]) == (320, 180) and not got["audio"], got
        assert abs(got["duration"] - 120 * 1001 / 30000) < .01, got["duration"]
        # nothing between the captions, and laid over the video they are what caption draws on it
        assert not any(picture(run, out, 1.7, dec=dec)[3::4]), out
        assert any(picture(run, out, 2.5, dec=dec)[3::4]), out
        run.make(f"-i plain.mp4 {dec} -i {out} -filter_complex sws_flags={EXACT};[0:v]format=gbrp[v];[1:v]format=gbrap[c];[v][c]overlay=format=gbrp"
                 " -map 0:a -c:v ffv1", "laid.mkv")
        laid, drawn = picture(run, "laid.mkv", 2.5, "rgb24"), picture(run, "drawn.mp4", 2.5, "rgb24")
        off = [abs(a - b) for a, b in zip(laid, drawn)]
        assert sum(off) / len(off) < .5 and sum(d > 40 for d in off) < len(off) / 500, (out, sum(off) / len(off), max(off))
    run("caption phone.mp4 --srt two.srt --captions-only green -o green.mp4")
    got = run("probe green.mp4")
    assert (got["video"]["width"], got["video"]["height"]) == (180, 320), got["video"]
    r, g, b = picture(run, "green.mp4", 1.7, "rgb24")[:3]
    assert g > 245 and r < 12 and b < 12, (r, g, b)
    assert "captions.mov" in run("caption plain.mp4 --srt two.srt --captions-only --dry-run")["output"]
    # a stream that does not say how long it is makes no clip of one frame
    run.make("-i plain.mp4 -an -c copy", "bare.h264")
    said = run("caption bare.h264 --srt two.srt --captions-only -o bare.mov", fails=None)
    assert said.get("error") or said["captions_only"]["frames"] >= 100, said
    (run.at / "cues.txt").write_text("0-1 Hello\n")
    for call, says in (("--text cues.txt --captions-only green -o x.mp4", "none is given"),
                       ("plain.mp4 --srt two.srt --split 2 --captions-only green", "draw nothing")):
        said = run(f"caption {call}", fails=None)
        assert said["error"] and says in said["error"]["message"], (call, said)
    for call, says in (("--captions-only -o x.mp4", "holds no transparency"), ("--captions-only two.srt", "is a file"),
                       ("--captions-only --codec hevc -o x.mov", "alpha channel"), ("--captions-only --mux", "draws nothing"),
                       ("--captions-only -o x.srt", "holds no transparency")):
        said = run(f"caption plain.mp4 --srt two.srt {call}", fails=None)
        assert said["error"] and says in said["error"]["message"], (call, said)


def listener(run, said, language="en"):
    """What a speech program of one's own says: (word, start, end), ..."""
    words = [{"word": w, "start": a, "end": b} for w, a, b in said]
    (run.at / "reads.py").write_text("import json\nprint(json.dumps(%a))\n" % {"language": language, "words": words})
    return {"FFMPEG_SKILL_LISTENER": f"'{sys.executable}' '{run.at / 'reads.py'}' {{wav}}", "FFMPEG_SKILL_CACHE": "off"}


@case
def a_script_spells_what_the_sound_times(run):
    env = listener(run, [("We", .2, .4), ("met", .4, .6), ("Mona", .7, 1.0), ("lease", 1.0, 1.2), ("a", 1.2, 1.3), ("in", 1.4, 1.5),
                         ("Parris.", 1.5, 2.0), ("It", 2.5, 2.7), ("rained.", 2.7, 3.2)])
    (run.at / "script.txt").write_text("# Scene 1\nWe met Mona Lisa in Paris!\nBuy our new knife set.\nIt rained.\n")
    got = run("caption a.mp4 --script script.txt -o spelled.srt", env=env)
    lines = (run.at / "spelled.srt").read_text()
    assert "We met Mona Lisa in Paris!" in " ".join(lines.split()) and "It rained." in lines, lines
    run("caption a.mp4 --transcribe -o heard.srt", env=env)
    times = [[l.split(" -->")[0] for l in t.splitlines() if "-->" in l] for t in (lines, (run.at / "heard.srt").read_text())]
    assert times[0] == times[1] and len(times[0]) == 2 and "knife" not in lines, times
    script = got["transcription"]["script"]
    assert script["not_said"] == ["# Scene 1", "Buy our new knife set."] and not script["not_in_script"], script
    (run.at / "dash.txt").write_text("We met Mona Lisa -- in Paris! It rained.")
    got = run("caption a.mp4 --script dash.txt --karaoke -o sung.mp4", env=env)
    assert "estimate" not in json.dumps(got), got  # the dash took no word's time away
    said = run("caption a.mp4 --script script.txt --write-srt script.txt -o o.mp4", fails=None, env=env)["error"]
    assert said and (run.at / "script.txt").read_text().startswith("# Scene 1"), said
    # a space the writer left stays one between words that have none
    ja = listener(run, [("新しい", .2, .6), ("iphone", .6, 1.0), ("を", 1.0, 1.1), ("買った", 1.1, 1.6)])
    (run.at / "reads.py").write_text((run.at / "reads.py").read_text().replace("'en'", "'ja'"))
    for space in " \u3000":
        (run.at / "ja.txt").write_text(f"新しい{space}iPhone を買った。", encoding="utf-8")
        run("caption a.mp4 --script ja.txt -o ja.srt", env=ja)
        srt = (run.at / "ja.srt").read_text(encoding="utf-8")
        assert "新しい iPhone を買った" in srt, srt
    env = listener(run, [("We", .2, .4), ("met", .4, .6), ("Mona", .7, 1.0)])
    (run.at / "other.txt").write_text("The recipe needs two eggs and a cup of flour. Mix well and bake for an hour.")
    error = run("caption a.mp4 --script other.txt -o o.srt", fails=1, env=env)["error"]
    assert error["reason"] == "script_not_said", error
    for call in ("--script script.txt --srt s.srt", "--script s.srt", "--script nowhere.txt"):
        assert run(f"caption a.mp4 {call} -o o.mp4", fails=None, env=env)["error"], call


@case
def a_not_the_script_does_not_have_is_never_lost(run):
    def told(words, script, more="", language="en"):
        (run.at / "said.txt").write_text(script, encoding="utf-8")
        got = run(f"caption a.mp4 --script said.txt -o o.srt {more}", env=listener(run, words, language))
        text = re.sub(r"\d+\n\S+ --> \S+\n", "", (run.at / "o.srt").read_text(encoding="utf-8"))
        return " ".join(text.split()), got["transcription"]["script"], " ".join(got.get("notes", []))

    def at(text, short, n, gap=" "):
        """The words one behind the other, word n so short."""
        words, now = [], .2
        for i, w in enumerate(text.split(gap) if gap else text):
            long = short if i == n else .3
            words.append((w, round(now, 3), round(now + long, 3)))
            now += long
        return words
    for long in (.08, .499, .5):
        for more in ("", "--spoken-only"):
            text, facts, notes = told(at("We will not ship on Friday", long, 2), "We will ship on Friday.", more)
            assert text == "We will not ship on Friday.", (long, text)
            assert [(n["text"], n["shown"]) for n in facts["not_in_script"]] == [("not", True)] and '"not"' in notes, (facts, notes)
            text, facts, _ = told(at("\u6211\u4eec\u4e0d\u4f1a\u5728\u5468\u4e94\u53d1\u8d27", long, 2, ""),
                                  "\u6211\u4eec\u4f1a\u5728\u5468\u4e94\u53d1\u8d27\u3002", more, "zh")
            assert "\u4e0d" in text and facts["not_in_script"][0]["text"] == "\u4e0d", (long, text, facts)
    # any other short word is left to the script, and named
    text, facts, notes = told(at("We will just ship on Friday", .2, 2), "We will ship on Friday.")
    assert text == "We will ship on Friday." and [(n["text"], n["shown"]) for n in facts["not_in_script"]] == [("just", False)], (text, facts)
    assert "just" in notes, notes
    # an um and a word said twice are nobody's news
    text, facts, _ = told(at("We will um ship ship on Friday", .2, 2), "We will ship on Friday.")
    assert text == "We will ship on Friday." and not facts["not_in_script"], (text, facts)
    # one word in the place of another one: a "not" that was heard stays heard. One that is in the script, where nearly the
    # same word was heard, is believed. The sentence is named either way
    for said, script, shown in (("We won't ship on Friday", "We will ship on Friday.", "We won't ship on Friday."),
                                ("We can't ship on Friday", "We can ship on Friday.", "We can't ship on Friday."),
                                ("We can ship on Friday", "We can't ship on Friday.", "We can't ship on Friday.")):
        text, facts, notes = told(at(said, .3, 0), script)
        assert text == shown and len(facts["opposite"]) == 1 and facts["opposite"][0]["heard"] == said, (text, facts)
        assert facts["opposite"][0]["captions"] == ("script" if shown == script else "voice"), facts
        assert "opposite" in notes, notes
    text, facts, _ = told(at("We cannot ship on Friday", .3, 0), "We can't ship on Friday.")
    assert "opposite" not in facts and text == "We can't ship on Friday.", facts
    # a "not" that only the script has is not in the captions either: they say what was said
    for more in ("", "--spoken-only"):
        for said, script, want, gone in (("We will ship on Friday", "We will not ship on Friday.", "We will ship on Friday.", "not"),
                                         ("We will", "We will not.", "We will.", "not.")):
            text, facts, notes = told(at(said, .3, 0), script, more)
            assert text == want and facts["not_said"] == [gone], (text, facts)
            assert [(o["script"], o["captions"]) for o in facts["opposite"]] == [(script, "voice")] and "opposite" in notes, facts
        text, facts, _ = told(at("\u6211\u4eec\u4f1a\u5728\u5468\u4e94\u53d1\u8d27", .3, 0, ""),
                              "\u6211\u4eec\u4e0d\u4f1a\u5728\u5468\u4e94\u53d1\u8d27\u3002", more, "zh")
        assert "\u4e0d" not in text and facts["not_said"] == ["\u4e0d"] and facts["opposite"][0]["captions"] == "voice", (text, facts)
    # French leaves its "ne" out when it is spoken
    text, facts, _ = told(at("Je sais pas quand", .3, 0), "Je ne sais pas quand.", "", "fr")
    assert text == "Je ne sais pas quand." and "opposite" not in facts, (text, facts)


@case
def a_word_nobody_said_goes_when_asked(run):
    def told(said, script, more, language="en"):
        (run.at / "said.txt").write_text(script, encoding="utf-8")
        words = [(w, .2 + .3 * i, .5 + .3 * i) for i, w in enumerate(said)]
        got = run(f"caption a.mp4 --script said.txt -o o.srt {more}", env=listener(run, words, language))
        text = re.sub(r"\d+\n\S+ --> \S+\n", "", (run.at / "o.srt").read_text(encoding="utf-8"))
        return " ".join(text.split()), got["transcription"]["script"]
    said, script = "We will ship on Friday".split(), "We will definitely ship on Friday."
    got = told(said, script, "")
    assert got[0] == script, got
    text, facts = told(said, script, "--spoken-only")
    assert text == "We will ship on Friday." and facts["not_said"] == ["definitely"], (text, facts)
    said, script = ["\u4eca\u65e5", "\u306f", "\u30ab\u30e1\u30e9", "\u3092", "\u8a66\u3057", "\u307e\u3059"], "\u4eca\u65e5\u306f\u65b0\u3057\u3044\u30ab\u30e1\u30e9\u3092\u8a66\u3057\u307e\u3059\u3002"
    got = told(said, script, "--spoken-only", "ja")
    assert got[0] == "\u4eca\u65e5\u306f\u30ab\u30e1\u30e9\u3092\u8a66\u3057\u307e\u3059" and got[1]["not_said"] == ["\u65b0\u3057\u3044"], got
    said = run("caption a.mp4 --transcribe --spoken-only -o o.srt", fails=None)["error"]
    assert "add --script" in said["message"], said


@case
def every_word_of_the_voice_and_the_script_is_kept(run):
    every = []

    def told(said, script, language="en", more="", apart=lambda text: text):
        (run.at / "said.txt").write_text(script, encoding="utf-8")
        words = [(w, .2 + .3 * i, .45 + .3 * i) for i, w in enumerate(said)]
        got = run(f"caption a.mp4 --script said.txt --write-words kept.json -o o.srt {more}", env=listener(run, words, language))
        kept = json.loads((run.at / "kept.json").read_text(encoding="utf-8"))
        assert kept["language"] == language and kept["script"] == "said.txt" and got["transcription"]["script"]["words"] == "kept.json", kept
        rows = kept["words"]
        # each word of both is there once, in its order, and the captions are what the rows say
        joined = lambda key: "".join("".join(r[key].split()) for r in rows if r[key])
        assert apart(joined("heard")) == apart("".join(said)) and joined("script") == "".join(script.split()), rows
        text = re.sub(r"\d+\n\S+ --> \S+\n", "", (run.at / "o.srt").read_text(encoding="utf-8"))
        assert joined("caption").rstrip("\u3002") == "".join(text.split()).rstrip("\u3002"), (rows, text)
        assert all(a["start"] <= b["start"] and a["start"] <= a["end"] for a, b in zip(rows, rows[1:])), rows
        assert all(r["start"] <= r["end"] for r in rows), rows
        every.append([(r["heard"] or r["script"], r["caption"], r["why"]) for r in rows])
        return {r["heard"] or r["script"]: (r["caption"], r["why"]) for r in rows}
    got = told("We we um met Mona lease a in Parris not today".split(), "We met Mona Lisa in Paris today!")
    assert got == {"We": ("We", "same"), "we": (None, "said_twice"), "um": (None, "hesitation"), "met": ("met", "same"), "Mona": ("Mona", "same"),
                   "lease a": ("Lisa", "as_written"), "in": ("in", "same"), "Parris": ("Paris", "as_written"), "not": ("not", "not_in_script"),
                   "today": ("today!", "same")}, got
    got = told("And then it costs twenty five dollars for one".split(), "Buy our knives today. And then it costs $25 for one.")
    assert got["twenty five dollars"] == ("$25", "as_written") and got["knives"] == (None, "not_said"), got
    # an um is not the word that was skipped, least of all a "not"
    got = told("The door will um open on Monday".split(), "The door will not open on Monday.")
    assert got["not"] == (None, "not_said") and got["um"] == (None, "hesitation"), got
    told("The door will never never open".split(), "The door will never open.")
    assert sorted(why for word, _, why in every[-1] if word == "never") == ["said_twice", "same"], every[-1]
    assert sum(bool(caption) for word, caption, _ in every[-1] if word == "never") == 1 and ("never", None, "said_twice") in every[-1] and len(every[-1]) == 6, every[-1]
    # an um inside a name that was heard wrongly is there once, also where the script has one of its own
    got = told("um we met Mona lease um a yesterday".split(), "Um we met Mona Lisa yesterday.", apart=sorted)
    assert got["lease a"] == ("Lisa", "as_written") and sum(word == "um" for word, _, _ in every[-1]) == 2, every[-1]
    # a nail is no "cannot"
    got = told(["\uadf8\ub294", "\ub098\uc0ac\ub97c", "\ubc15\uc544\uc694"], "\uadf8\ub294 \ubabb\uc744 \ubc15\uc544\uc694.", "ko")
    assert got["\ub098\uc0ac\ub97c"] == ("\ubabb\uc744", "as_written"), got
    got = told("The red door opens".split(), "The heavy red door opens.")
    assert got["heavy"] == ("heavy", "not_heard"), got
    got = told(["\u4eca\u65e5", "\u306f", "\u3048\u30fc\u3068", "\u30ab\u30e1\u30e9", "\u3092", "\u8a66\u3057", "\u307e\u3059"],
               "\u4eca\u65e5\u306f\u65b0\u3057\u3044\u30ab\u30e1\u30e9\u3092\u8a66\u3057\u307e\u3059\u3002", "ja", "--spoken-only")
    assert got["\u65b0\u3057\u3044"] == (None, "not_said") and got["\u3048\u30fc\u3068"] == (None, "hesitation"), got
    got = told(["\u6211", "\u660e\u5929", "\u4f1a", "\u6765"], "\u6211\u660e\u5929\u4e0d\u4f1a\u6765\u3002", "zh")
    assert got["\u4f1a"] == ("\u4f1a", "as_heard"), got
    # words that came without a length, all at one moment, stay in their order
    (run.at / "said.txt").write_text("The door is open.")
    run("caption a.mp4 --script said.txt --write-words kept.json -o o.srt",
        env=listener(run, [("The", .2, .4), ("door", .5, .9), ("is", 1., 1.), ("not", 1., 1.), ("open", 1., 1.)]))
    assert "The door is not open." in " ".join((run.at / "o.srt").read_text().split()), (run.at / "o.srt").read_text()
    assert [r["heard"] for r in json.loads((run.at / "kept.json").read_text())["words"]] == "The door is not open".split()
    said = run("caption a.mp4 --transcribe --write-words kept.json -o o.srt", fails=None)["error"]
    assert "add --script" in said["message"], said
    said = run("caption a.mp4 --script said.txt --write-words said.txt -o o.srt", fails=None)["error"]
    assert said and (run.at / "said.txt").read_text(encoding="utf-8").startswith("The door"), said
    (run.at / "kept.json").unlink()
    run("caption a.mp4 --script said.txt --write-words kept.json -o o.srt --dry-run", env=listener(run, [("The", .2, .4), ("door", .5, .9)]))
    assert not (run.at / "kept.json").exists()


@case
def every_spoken_line_has_its_picture(run):
    (run.at / "three.srt").write_text("".join(f"{i}\n00:00:0{i - 1},100 --> 00:00:0{i - 1},900\nLine {i} {{x}} <b>bold</b>\n\n" for i in (1, 2, 3)))
    got = run("look a.mp4 --lines three.srt -o lines.png")
    assert [(l["line"], l["at"], l["text"]) for l in got["lines"]] == [(i, i - .5, f"Line {i} {{x}} bold") for i in (1, 2, 3)], got["lines"]
    tall = picture(run, "lines.png", 0, "gray")
    size = subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "stream=width,height", "-of", "csv=p=0", "lines.png"],
                                   cwd=run.at, text=True).strip().split(",")
    wide, high = int(size[0]), int(size[1])
    # the words stand under their pictures, on a dark ground
    under = [tall[y * wide:(y + 1) * wide] for y in range(high - 104, high - 4)]
    for third in range(3):
        part = [max(line[third * wide // 3 + 8:(third + 1) * wide // 3 - 8]) for line in under]
        assert max(part) > 150, (third, max(part))
    got = run("look a.mp4 --lines three.srt --tiles 2x1 -o lines.png")
    assert len(got["lines"]) == 2 and got["lines_left"] == {"count": 1, "from": 2.1}, got
    got = run("look a.mp4 --lines three.srt --from 2.1 -o lines.png")
    assert [l["line"] for l in got["lines"]] == [3], got["lines"]
    got = run("look a.mp4 --lines three.srt --tiles 4x3 --dry-run")
    assert got["commands"][0].count("tile=3x1") == 1, got["commands"]
    # every part has a file of its own
    names = [run(f"look a.mp4 --lines three.srt --dry-run {part}")["output"] for part in ("", "--part 1/2", "--part 2/2", "--from 1 --to 3")]
    assert len(set(names)) == 4 and names[0].endswith("a_lines.png"), names
    # the next sheet goes on where this one ended, though a line is still being said there
    (run.at / "over.srt").write_text("1\n00:00:00,000 --> 00:00:03,000\nLong\n\n2\n00:00:02,000 --> 00:00:03,500\nOther\n\n")
    after = run("look a.mp4 --lines over.srt --tiles 1x1 -o lines.png")["lines_left"]["from"]
    assert [l["line"] for l in run(f"look a.mp4 --lines over.srt --tiles 1x1 --from {after} -o lines.png")["lines"]] == [2]
    assert [l["line"] for l in run("look a.mp4 --lines over.srt --from 2.5 -o lines.png")["lines"]] == [1, 2]
    # what is said when the picture is over is shown by the last one there was
    run.make("-f lavfi -i testsrc2=s=320x180:r=25:d=1 -f lavfi -i sine=d=3 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac", "short-picture.mp4")
    (run.at / "late.srt").write_text("1\n00:00:00,200 --> 00:00:00,800\nOne\n\n2\n00:00:01,500 --> 00:00:02,500\nTwo\n\n")
    got = run("look short-picture.mp4 --lines late.srt -o late.png")
    assert [l["at"] for l in got["lines"]] == [.5, .96], got["lines"]
    (run.at / "many.srt").write_text("".join(f"{i+1}\n00:00:0{i//5},{i%5*2}00 --> 00:00:0{i//5},{i%5*2+1}90\nLine {i+1}\n\n" for i in range(18)))
    got = run("look a.mp4 --lines many.srt --tiles 4x3 -o lines.png")
    assert (len(got["lines"]), got["lines_left"]["count"]) == (12, 6), got
    # a plan of it can be carried out
    run("look a.mp4 --lines three.srt -o planned.png --plan p.json")
    run("render p.json")
    assert (run.at / "planned.png").is_file()
    env = listener(run, [("Hello", .5, .9), ("there.", 1.0, 1.5)])
    got = run("look a.mp4 --lines -o lines.png", env=env)
    assert [l["text"] for l in got["lines"]] == ["Hello there."], got["lines"]
    for call, says in (("mute.mp4 --lines", "no sound"), ("a.mp4 --lines gone.srt", "gone.srt does not exist"),
                       ("a.mp4 --lines three.srt --at 1", "drop --at"), ("a.mp4 --lines three.srt --from 3.5", "no line of")):
        said = run(f"look {call} -o o.png", fails=None, env=env)
        assert said["error"] and says in said["error"]["message"], (call, said)


@case
def faces_are_hidden_wherever_they_go(run):
    # a made-up person, twice: the picture moves, the second one comes in later, and both are gone at the end
    shutil.copy(Path(__file__).parent.parent / "brand/example-1.jpg", run.at / "two.jpg")
    run.make("-loop 1 -framerate 25 -i two.jpg -f lavfi -i sine=d=4 -t 4 -vf scale=1280:-2,crop=960:540:80*t:60,"
             "drawbox=c=gray:t=fill:enable=gte(t\\\\,3) -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac "
             "-metadata title=Somebody", "crowd.mp4")
    off = {"FFMPEG_SKILL_CACHE": "off"}
    found = run("redact crowd.mp4 --list-faces -o faces.png", env=off)["faces"]
    # the second one may be seen for a moment first, on its way in
    assert len(found) in (2, 3) and (run.at / "faces.png").is_file() and found[0]["to"] > 2.8 and found[-1]["to"] > 2.8 and found[1]["from"] > .5, found
    got = run("redact crowd.mp4 --faces -o hidden.mp4", env=off)
    assert got["faces"]["found"] == len(found) and (run.at / got["faces"]["picture"]).is_file(), got["faces"]
    one = run("redact crowd.mp4 --faces --except 1 --mode solid -o one.mp4", env=off)["faces"]
    assert one["stay"] == [1] and [h["face"] for h in one["hidden"]] == [f["face"] for f in found[1:]], one
    assert not json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format_tags=title", "-of", "json",
                                                   "hidden.mp4"], cwd=run.at))["format"].get("tags", {}).get("title")
    size = probe_size(run, "crowd.mp4")

    def over(was, now, x, y):
        """How much of a face with its middle there is other than it was: 40 x 60 points of it."""
        at = [j * size[0] + i for j in range(y - 30, y + 30) for i in range(x - 20, x + 20)]
        return sum(abs(was[n] - now[n]) > 6 for n in at) / len(at)
    for at in (.1, 1.5, 2.8, 3.5):
        was, now, black = (picture(run, n, at, "gray") for n in ("crowd.mp4", "hidden.mp4", "one.mp4"))
        off_by = [abs(a - b) for a, b in zip(was, now)]
        if at > 3.1:
            assert sum(off_by) / len(off_by) < 2, (at, "what is no face stays")
            continue
        # where the two are at 1.5 s, and the picture moves by 80 points a second
        near, far = (round(x - 80 * (at - 1.5)) for x in (452, 903))
        assert over(was, now, near, 250) > .6 and over(was, black, near, 250) < .05, (at, "the first one")
        if at > 1:
            assert over(was, now, far, 190) > .6 and over(was, black, far, 190) > .9, (at, "the second one")
        changed = sum(d > 12 for d in off_by) / len(off_by)
        assert .005 < changed < .12, (at, changed)
        dark = [i for i, (a, b) in enumerate(zip(was, black)) if b < 22 and a > 60]
        if at < .5:  # the second one comes in at 0.8 s
            assert not dark, (at, len(dark))
            continue
        assert len(dark) > 200, (at, len(dark))
        # the black one is round one face, not round both
        wide = [i % size[0] for i in dark]
        assert max(wide) - min(wide) < size[0] / 3, (at, min(wide), max(wide))
    got = run("redact crowd.mp4 --faces --dry-run --no-picture -o no.mp4", env=off)
    assert not (run.at / "no.mp4").exists() and not (run.at / "no_hidden.png").exists() and "picture" not in got["faces"], got
    for call, says in (("a.mp4 --faces", "no face was found"), ("crowd.mp4 --faces --except 9", "--except"),
                       ("crowd.mp4 --faces --except 1-" + str(len(found)), "nobody to hide"), ("crowd.mp4 --faces --mode delogo", "a face moves"),
                       ("crowd.mp4 --faces --x 3", "fixed rectangle"), ("crowd.mp4 --faces --plan p.json", "--plan"),
                       ("crowd.mp4 --except 1", "--faces"), ("crowd.mp4 --thorough --x 0 --y 0 --width 20 --height 20", "--faces")):
        said = run(f"redact {call} -o o.mp4", fails=None, env=off)
        assert said["error"] and says in said["error"]["message"] + said["error"].get("hint", ""), (call, said)


@case
def no_face_slips_through(run):
    shutil.copy(Path(__file__).parent.parent / "brand/example-1.jpg", run.at / "two.jpg")
    off = {"FFMPEG_SKILL_CACHE": "off"}
    still = "scale=1280:-2,crop=480:300:620:200"
    size = "-c:v libx264 -preset ultrafast -pix_fmt yuv420p"

    def bare(name, source, at):
        """How much of the picture is other than in the source: nothing where a face is left as it was."""
        was, now = (picture(run, n, at, "gray") for n in (source, name))
        return sum(abs(a - b) > 12 for a, b in zip(was, now)) / len(was)
    # a picture that is shown for five seconds
    run.make(f"-loop 1 -framerate 5 -t 6 -i two.jpg -vf {still},select=lt(n\\\\,3)+eq(n\\\\,28) -fps_mode vfr {size}", "held.mp4")
    run("redact held.mp4 --faces --fps 5 -o held-hidden.mp4", env=off)
    for at in (.1, 1.5, 3, 5):
        assert bare("held-hidden.mp4", "held.mp4", at) > .01, at
    # somebody who is there for two pictures only
    grey = "drawbox=c=gray:t=fill:enable=not(between(n\\\\,{}\\\\,{}))"
    run.make(f"-loop 1 -framerate 25 -i two.jpg -vf {still},{grey.format(18, 19)} -t 2 {size}", "flash.mp4")
    got = run("redact flash.mp4 --faces -o flash-hidden.mp4", env=off)["faces"]
    assert got["found"] >= 1 and bare("flash-hidden.mp4", "flash.mp4", .74) > .01, got
    # a cut to somebody, at another rate
    run.make(f"-loop 1 -framerate 25 -i two.jpg -vf {still},{grey.format(26, 99)} -t 2 {size}", "cut-to.mp4")
    run("redact cut-to.mp4 --faces --mode solid --fps 10 -o slow.mp4", env=off)
    run.make("-i cut-to.mp4 -vf fps=10 -c:v libx264 -crf 10", "slow-plain.mp4")
    for n in range(20):
        at = max(n / 10 - .01, 0)
        was = picture(run, "slow-plain.mp4", at, "gray")
        if max(was) - min(was) > 60:
            assert bare("slow.mp4", "slow-plain.mp4", at) > .01, n
    # one picture in five seconds, which is one with somebody in it
    run.make(f"-loop 1 -framerate 25 -i two.jpg -vf {still},{grey.format(60, 65)} -t 10 {size}", "seldom.mp4")
    run.make("-i seldom.mp4 -vf fps=0.2 -c:v libx264 -crf 10", "seldom-plain.mp4")
    run("redact seldom.mp4 --faces --mode solid --fps 0.2 -o seldom-hidden.mp4", env=off)
    was, now = (picture(run, n, 0, "gray") for n in ("seldom-plain.mp4", "seldom-hidden.mp4"))
    assert max(was) - min(was) > 60 and sum(a > 60 and b < 22 for a, b in zip(was, now)) > len(was) / 100
    # odd sides, and a cover before the film
    run.make("-loop 1 -framerate 25 -i two.jpg -vf scale=1280:-2,crop=481:301:620:200,format=yuv444p -t 1 -c:v libx264 -crf 12", "odd.mp4")
    for mode in ("blur", "solid", "pixelate"):
        run(f"redact odd.mp4 --faces --mode {mode} -o odd-{mode}.mp4", env=off)
        assert probe_size(run, f"odd-{mode}.mp4") == [480, 300], mode
    run.make("-f lavfi -i color=red:s=64x64 -frames:v 1", "cover.png")
    run.make("-i cover.png -i flash.mp4 -f lavfi -i sine=d=2 -map 0 -map 1:v -map 2 -c copy -c:a aac -disposition:v:0 attached_pic -t 2", "album.mp4")
    run("redact album.mp4 --faces -o album-hidden.mp4", env=off)
    assert probe_size(run, "album-hidden.mp4") == [480, 300]
    env = listener(run, [("Mona", 1.0, 1.4)])
    run("redact album.mp4 --words Mona -o album-quiet.mp4", env=env)
    assert probe_size(run, "album-quiet.mp4") == [480, 300]


def probe_size(run, name):
    return [int(x) for x in subprocess.check_output(["ffprobe", "-v", "error", "-select_streams", "v", "-show_entries",
            "stream=width,height", "-of", "csv=p=0", name], cwd=run.at, text=True).strip().split(",")]


@case
def words_nobody_is_to_hear_are_gone(run):
    env = listener(run, [("Call", .2, .5), ("Mona", 1.0, 1.4), ("Lease's", 1.4, 1.9), ("office", 2.0, 2.4), ("Monarch", 3.0, 3.5)])
    (run.at / "said.srt").write_text("1\n00:00:00,200 --> 00:00:02,400\nCall <i>Mona\nLease</i> at the office\n\n"
                                     "2\n00:00:03,000 --> 00:00:03,500\nMonarch\n")
    got = run('redact a.mp4 --words "mona lease, Bob" --over-words silence --captions said.srt -o quiet-name.mp4', env=env)
    (a, b), = got["words"]["hidden"]
    assert .7 < a <= .92 and 2 <= b < 2.1 and got["words"]["not_heard"] == ["Bob"], got["words"]
    assert got["words"]["heard"] == "Call *** office Monarch" and any("Bob" in n for n in got["notes"]), got
    assert (run.at / "quiet-name.srt").read_text() == (run.at / "said.srt").read_text().replace("Mona\nLease", "***")
    loud = lambda name, a, b: float(re.search(r"max_volume: (\S+)", subprocess.run(
        ["ffmpeg", "-ss", str(a), "-t", str(b - a), "-i", name, "-af", "volumedetect", "-f", "null", "-"],
        cwd=run.at, capture_output=True, text=True).stderr)[1])
    assert loud("quiet-name.mp4", .98, 1.96) < -60 and loud("quiet-name.mp4", .3, .7) > -25 and loud("quiet-name.mp4", 2.1, 3.9) > -25
    copied = [subprocess.check_output(["ffmpeg", "-v", "error", "-i", n, "-map", "0:v", "-c", "copy", "-f", "md5", "-"], cwd=run.at)
              for n in ("a.mp4", "quiet-name.mp4")]
    assert copied[0] == copied[1]
    run("redact quiet.mp4 --words Mona -o beep.mp4", env=env)
    assert loud("beep.mp4", 1.1, 1.3) > -25 and loud("beep.mp4", .2, .7) < -60
    # a word that lasts until after the next one, and a name in what the tracks say of themselves
    run.make("-i quiet.mp4 -c copy -metadata:s:v title=Mona -metadata:s:a title=Mona", "titled.mkv")
    assert b"Mona" in (run.at / "titled.mkv").read_bytes()
    run('redact titled.mkv --words "Mona Lease" -o long.mkv', env=listener(run, [("Mona", .9, 1.8), ("Lease", 1.0, 1.2)]))
    assert loud("long.mkv", 1.45, 1.75) > -25 and loud("long.mkv", .2, .7) < -60 and b"Mona" not in (run.at / "long.mkv").read_bytes()
    # names in a subtitle file, however they are written there
    (run.at / "ways.vtt").write_text("WEBVTT\n\n00:00.200 --> 00:02.000\nJose\u0301&nbsp;Lee --> Mona\n\n00:03.000 --> 00:03.500\nJos&eacute; Lee\n", encoding="utf-8")
    run('redact a.mp4 --words "Mona, Jos\u00e9 Lee" --captions ways.vtt -o ways-hidden.mp4', env=env)
    hidden = (run.at / "ways-hidden.vtt").read_text(encoding="utf-8")
    assert hidden == "WEBVTT\n\n00:00.200 --> 00:02.000\n*** --> ***\n\n00:03.000 --> 00:03.500\n***\n", hidden
    # nobody says anything: the faces are hidden all the same
    silent = listener(run, [])
    shutil.copy(Path(__file__).parent.parent / "brand/example-1.jpg", run.at / "two.jpg")
    run.make("-loop 1 -framerate 25 -i two.jpg -f lavfi -i sine=d=1 -t 1 -vf scale=1280:-2,crop=480:300:620:200 -c:v libx264 "
             "-preset ultrafast -pix_fmt yuv420p -c:a aac", "nobody-speaks.mp4")
    got = run("redact nobody-speaks.mp4 --faces --words Mona -o nobody-hidden.mp4", env=silent)
    assert got["words"]["not_heard"] == ["Mona"] and got["faces"]["hidden"], got
    assert run("redact nobody-speaks.mp4 --words Mona -o o.mp4", fails=None, env=silent)["error"]
    env = listener(run, [("Mona", 1.0, 1.4)])
    for call, says in (("a.mp4 --words Bob", "none of them was heard"), ("mute.mp4 --words Mona", "no sound"),
                       ('a.mp4 --words ", ,"', "no word"), ("a.mp4 --words Mona --mode solid", "--faces"),
                       ("a.mp4 --words Mona --captions a.mp4", ".srt")):
        said = run(f"redact {call} -o o.mp4", fails=None, env=env)
        assert said["error"] and says in said["error"]["message"], (call, said)
    # one rule for the sound and the file, whatever language either is in
    other = listener(run, [("Call", .2, .5), ("090-1234-5678", 1.0, 1.9), ("\u0130stanbul", 2.0, 2.6), ("d'Anna", 3.0, 3.5)])
    (run.at / "ja.vtt").write_text("WEBVTT\n\n00:00.200 --> 00:02.000\n\u62c5\u5f53\u306e\u5c71\u7530\u3067\u3059\n", encoding="utf-8")
    got = run('redact a.mp4 --words "090, istanbul, Anna, \u5c71\u7530" --captions ja.vtt -o numbers.mp4', env=other)
    assert got["words"]["heard"] == "Call *** *** ***" and got["words"]["not_heard"] == ["\u5c71\u7530"], got["words"]
    assert "\u62c5\u5f53\u306e***\u3067\u3059" in (run.at / "numbers.vtt").read_text(encoding="utf-8")
    assert any("none of the words" in n for n in run('redact a.mp4 --words Anna --captions ja.vtt -o n2.mp4', env=other)["notes"])
    # a file that is there is refused before anything is written
    (run.at / "numbers.vtt").unlink()
    run("redact a.mp4 --words Anna --captions ja.vtt -o numbers.mp4 --no-overwrite", fails=None, env=other)
    assert not (run.at / "numbers.vtt").exists()
    run.make("-i a.mp4 -t 2 -c:v libvpx -deadline realtime -c:a libopus", "browser.webm")
    assert run("redact browser.webm --words 090", env=other)["output"].endswith(".mp4")
    run("redact a.mp4 --x 40 --y 40 --width 60 --height 60 --mode solid -o black.mp4")
    frame = picture(run, "black.mp4", 1, "gray")
    assert max(frame[y * 320 + x] for y in range(46, 94) for x in range(46, 94)) < 30


@case
def each_word_in_a_pause_is_corrected_by_itself(run):
    # the times of a caption file are guesses: all of a cue can lie in a pause that is cut, and is written behind it
    said = Path(__file__).resolve().parents[1] / "crates/senses/tests/hesitating.s16"
    run.make(f"""-f s16le -ar 16000 -ac 1 -i {shlex.quote(said.as_posix())} -f lavfi -i testsrc2=s=320x180:r=25:d=11.4 -filter_complex "asplit[a][b];
             [a]atrim=0:3.2,asetpts=N/SR/TB[x];[b]atrim=0:3.2,asetpts=N/SR/TB[y];aevalsrc=0:d=2.5:s=16000,asplit[g][h];[x][g][y][h]concat=n=4:v=0:a=1[s]"
             -map 1:v -map [s] -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest""", "rest.mp4")
    (run.at / "rest.srt").write_text("1\n00:00:00,300 --> 00:00:01,700\nhello there\n\n2\n00:00:03,700 --> 00:00:04,900\none two three four\n\n"
                                     "3\n00:00:06,300 --> 00:00:07,500\ngood night\n\n4\n00:00:09,600 --> 00:00:10,400\nnever seen\n")
    run("make short rest.mp4 --captions rest.srt --record -o r.mp4")
    was = json.loads((run.at / "r.record.json").read_text())
    said = lambda doc: " ".join(c[2].replace("\n", " ") for c in doc["captions"])
    assert any(c["from"] < 3.7 and c["to"] > 4.9 for c in was["cut"]) and said(was) == "hello there one two three four good night", (was["cut"], said(was))
    run("make short rest.mp4 --from-record r.record.json -o again.mp4")
    again = json.loads((run.at / "again.record.json").read_text())["captions"]
    assert again == was["captions"], (again, was["captions"])
    for word in "one two three four".split():
        run(f"make short rest.mp4 --from-record r.record.json --fix {word}=RIGHT -o {word}.mp4")
        now = json.loads((run.at / f"{word}.record.json").read_text())
        assert said(now) == said(was).replace(word, "RIGHT") and now["kept"] == was["kept"], (word, said(now))


@case
def one_word_is_corrected_and_the_rest_stays(run):
    env = listener(run, [("Say", .2, .5), ("nice", .5, .8), ("things", .8, 1.2), ("about", 1.2, 1.6), ("Mona.", 1.6, 2.0),
                         ("Then", 2.9, 3.1), ("go", 3.1, 3.3), ("home.", 3.3, 3.8)])
    run("make short a.mp4 -o plain.mp4", env=env)
    first = run("make short a.mp4 --record -o a_short.mp4", env=env)
    assert first["record"] == "a_short.record.json" and not (run.at / "plain.record.json").exists(), first
    assert (run.at / "plain.mp4").read_bytes() == (run.at / "a_short.mp4").read_bytes()
    read = lambda name: json.loads((run.at / name).read_text(encoding="utf-8"))
    sha = lambda name: hashlib.sha256((run.at / name).read_bytes()).hexdigest()
    was = read("a_short.record.json")
    assert was["source"]["sha256"] == sha("a.mp4") and was["result"]["sha256"] == sha("a_short.mp4") and was["passed"], was
    assert str(run.at) not in json.dumps(was) and run.at.name not in json.dumps(was)
    # nobody listens again: this one would say something else
    other = listener(run, [("Nothing", .2, .9)])
    base = "make short a.mp4 --from-record a_short.record.json"
    run(f"{base} -o same.mp4", env=other)
    assert (run.at / "same.mp4").read_bytes() == (run.at / "plain.mp4").read_bytes()
    run(f"{base} --fix Mona=MMMMMMMMMMM -o wide.mp4", env=other)
    now = read("wide.record.json")
    assert now["corrects"] == {"record": "a_short.record.json", "sha256": sha("a_short.record.json")}, now["corrects"]
    assert all(now[k] == was[k] for k in ("kept", "cut")) and now["result"]["seconds"] == was["result"]["seconds"], now
    # every caption without that word is there as it was
    old = [c for c in was["captions"] if "Mona" not in c[2]]
    assert old and len(old) < len(was["captions"]) and all(c in now["captions"] for c in old), (was["captions"], now["captions"])
    assert "MMMMMMMMMMM" in " ".join(c[2] for c in now["captions"]), now["captions"]
    sound = [subprocess.check_output(["ffmpeg", "-v", "error", "-i", n, "-map", "0:a", "-c", "copy", "-f", "md5", "-"], cwd=run.at)
             for n in ("plain.mp4", "wide.mp4")]
    assert sound[0] == sound[1]
    # two at once each have a record
    with ThreadPoolExecutor(4) as pool:
        clips = list(pool.map(lambda n: run(f"make short a.mp4 --record -o c.{n}", env=env)["record"], ["mp4", "mov", "m4v", "mkv"]))
    its = sorted(Path(c).name for c in clips)
    assert its == ["c.record-2.json", "c.record-3.json", "c.record-4.json", "c.record.json"], clips
    assert all(read(n)["kind"] == "ffmpeg-skill record" for n in its) and not [p for p in run.at.iterdir() if p.name.startswith(".c")]
    # a correction of a correction keeps the first; what is there is not written over
    run("make short a.mp4 --from-record wide.record.json --fix home=back --cut 0-0.5 -o wide.mp4 --overwrite", env=other)
    third = read("wide.record-2.json")
    said = " ".join(c[2].replace("\n", " ") for c in third["captions"])
    assert read("wide.record.json") == now and "MMMMMMMMMMM" in said and "back" in said and "Say" not in said, said
    assert any("asked" in c["why"] for c in third["cut"]), third["cut"]
    assert third["again"]["edit"]["fix"][0][1].startswith("MMM") and len(third["again"]["edit"]["fix"]) == 2, third["again"]["edit"]
    told = run("record wide.record-2.json --no-overwrite", env=other)
    assert told["kind"] == "ffmpeg-skill record" and "again" not in told, told
    text = run("record wide.record-2.json --no-overwrite", env=other, json_=False)
    assert "corrects wide.record.json" in text and "asked" in text and "checks passed" in text, text
    # a clip that fails a check has its record as well
    (run.at / "silent.srt").write_text("1\n00:00:00,300 --> 00:00:01,500\nNobody hears this\n")
    run("make short quiet.mp4 --captions silent.srt --record --no-picture -o silent.mp4", fails=None, env=env)
    silent = read("silent.record.json")
    assert silent["passed"] is False and any(c["result"] == "not measured" for c in silent["conditions"]), silent["conditions"]
    (run.at / "longer.mp4").write_bytes((run.at / "a.mp4").read_bytes() + b"x")
    (run.at / "half.json").write_text(json.dumps({**was, "again": {}}))
    for call, says in ((base.replace("a.mp4", "longer.mp4"), "is not the file this record is about"), (f"{base} --keep 1", "--keep does not go"),
                       (f"{base} --max-seconds 1", "--cut"),
                       (f"{base} --captions a.srt", "--captions FILE"), ("make short a.mp4 --from-record half.json", "is not whole"),
                       ("make short a.mp4 --from-record a.mp4", "not a record")):
        error = run(f"{call} -o never.mp4", fails=None, env=other)["error"]
        assert error and says in error["message"] + error.get("hint", ""), (call, error)
    assert not (run.at / "never.mp4").exists()


@case
def what_a_refusal_says_to_write_can_be_run(run):
    # What agents wrote that is not there. The call in the hint is taken as it stands, with the files put in.
    (run.at / "w.srt").write_text("1\n00:00:00,500 --> 00:00:01,500\nhello\n")
    run.make("-f lavfi -i color=red:s=64x64 -frames:v 1", "logo.png")
    run.make("-stream_loop 1 -i a.mp4 -c copy", "in.mp4")
    put = {"IN": "in.mp4", "CLIP": "a.mp4", "MAIN": "a.mp4", "SMALL": "b.mp4", "OUT": "x.mp4", "OUT.mov": "x.mov",
           "WORDS.srt": "w.srt", "LOGO.png": "logo.png", "PHOTO_OR_VIDEO": "b.mp4", "A": "a.mp4", "B": "b.mp4", "C": "b.mp4",
           "D": "a.mp4", "MUSIC.mp3": "one.wav", "SPEED": "2"}
    wrong = ("edit a.mp4 -o x.mp4 --sample-rate 48000", "edit a.mp4 -o x.mp4 --pixelate 0,0,9,9", "edit a.mp4 -o x.mp4 --pip b.mp4",
             "edit a.mp4 -o x.mp4 --transparent", "edit a.mp4 -o x.mp4 --slowmo 0.5", "edit a.mp4 -o x.mp4 --repeat 3",
             "edit a.mp4 -o x.mp4 --backwards", "edit a.mp4 -o x.mp4 --split-screen b.mp4", "edit a.mp4 -o x.mp4 --info",
             "redact a.mp4 -o x.mp4 --region 0,0,300,80", "redact a.mp4 -o x.mp4 --x 0 --y 0 --width 30 --height 30 --mute",
             "caption a.mp4 -o x.mp4 --srt w.srt --burn", "check a.mp4 --for shorts", "make short a.mp4 --text-vertical",
             "make short a.mp4 --music one.wav", "make short a.mp4 --speed 2",
             "mosaic a.mp4", "slideshow a.mp4")
    for call in wrong:
        hint = run(call, fails=2)["error"]["hint"]
        found = re.search(r"ffmpeg-skill ([^(\n]+)", hint)
        assert found, (call, hint)
        for step in found.group(1).split(" && ffmpeg-skill "):
            words = [put.get(w, w) for w in shlex.split(step)]
            if words[0] == "edit" and "a.jpg@0-3" in words:
                run.make("-i a.mp4 -frames:v 1", "a.jpg")
                run.make("-i b.mp4 -frames:v 1", "b.jpg")
            # a place to go to may say no to this small clip; that is an answer and no refused call
            run(words, fails=None if words[0] == "check" else 0)
            assert "unrecognized" not in run.said and " has no --" not in run.said, (call, words, run.said)
    # what was to be hidden is, also where no sound is wanted
    hint = run("redact a.mp4 -o x.mp4 --x 0 --y 0 --width 30 --height 30 --mute", fails=2)["error"]["hint"]
    assert "redact IN -o HIDDEN.mp4" in hint and "audio HIDDEN.mp4 -o OUT --mute" in hint, hint
    for option, other in (("--music", "--speed"), ("--speed", "--music")):
        hint = run(f"make short a.mp4 {option} 2", fails=2)["error"]["hint"]
        assert option in hint and other not in hint and "LOGO" not in hint, hint
    assert "audio IN -o OUT --sample-rate" in run("edit a.mp4 -o x.mp4 --sample-rate 48000", fails=2)["error"]["hint"]
    for call in ("export a.mp4 -o x.mp4 --preset divx", "overlay a.mp4 -o x.mp4 --text hi --platform divx"):
        assert "--max-mb" not in json.dumps(run(call, fails=2)), call
    for call, says in (("make short a.mp4 --fix a=b --burn", "make short --help"), ("edit a.mp4 -o x.mp4 --fix a=b", 'make short IN -o OUT --fix "HEARD=RIGHT"'),
                       ("short a.mp4", "make short IN"), ("caption a.mp4 -o x.srt --language ja", "--transcribe"),
                       ("edit a.mp4 -o x.mp4 --for line", "--max-mb"), ("check a.mp4 --platform line", "--max-mb"),
                       ("make short a.mp4 --for line", "--max-seconds")):
        hint = run(call, fails=None)["error"]["hint"]
        assert says in hint and "linkedin --" not in hint, (call, hint)


@case
def a_part_to_the_end_a_first_part_and_what_was_left_out(run):
    doc = run("edit a.mp4@3- b.mp4 -o x.mp4")
    assert abs(doc["seconds"] - 4) < .05 and "a.mp4: 3.0 s to 4.0 s of 4.0 s (left out: its first 3.0 s)" in doc["did"], doc
    doc = run("edit a.mp4@-3 b.mp4 -o x.mp4")
    assert abs(doc["seconds"] - 6) < .05 and "a.mp4: 0.0 s to 3.0 s of 4.0 s (left out: its last 1.0 s)" in doc["did"], doc
    assert run("edit a.mp4@3- -o same.mp4")["seconds"] == run("edit a.mp4 --from 3 -o same2.mp4")["seconds"]
    for bad in ("a.mp4@-", "a.mp4@-0", "a.mp4@1-2,3-"):
        run(f"edit {bad} -o x.mp4", fails=1)
    doc = run("edit a.mp4@9- -o x.mp4", fails=1)
    assert "over at" in doc["error"]["message"], doc


@case
def the_logo_has_a_size_of_its_own(run):
    run.make("-f lavfi -i color=red:s=400x100 -frames:v 1", "flat.png")
    run.make("-f lavfi -i color=white:s=640x360:r=25:d=1 -c:v libx264 -pix_fmt yuv420p", "white.mp4")
    # all of it is in the picture, in every corner
    for corner in ("top-left", "top-right", "bottom-left", "bottom-right"):
        run(f"edit white.mp4 -o wide.mp4 --logo flat.png --logo-size 100% --logo-at {corner}")
        frame = picture(run, "wide.mp4", .5, "rgb24")
        red = [x for y in range(360) for x in range(640) if frame[(y * 640 + x) * 3] > 150 and frame[(y * 640 + x) * 3 + 1] < 90]
        assert 8 <= min(red) <= 14 and 625 <= max(red) <= 631, (corner, min(red), max(red))
    # letters that run down stand below a flat one as large as without it
    def letters(name):
        frame = picture(run, name, .5, "rgb24")
        return [(x, y) for y in range(360) for x in range(640) if max(frame[(y * 640 + x) * 3:][:3]) < 90]
    run("edit white.mp4 -o down.mp4 --title \u6771\u4eac --text-vertical")
    run("edit white.mp4 -o both.mp4 --title \u6771\u4eac --text-vertical --logo flat.png --logo-size 30%")
    alone, beside = (letters(n) for n in ("down.mp4", "both.mp4"))
    wide = lambda p: max(x for x, _ in p) - min(x for x, _ in p)
    assert beside and abs(wide(alone) - wide(beside)) <= 4, (wide(alone), wide(beside))
    run.make("-f lavfi -i color=red:s=200x100 -frames:v 1", "logo.png")
    run.make("-f lavfi -i color=blue:s=320x180:r=25:d=1 -c:v libx264 -pix_fmt yuv420p", "blue.mp4")

    def red(call):
        doc = run(f"edit blue.mp4 -o x.mp4 --logo logo.png {call}")
        px = subprocess.check_output(["ffmpeg", "-v", "error", "-i", "x.mp4", "-frames:v", "1", "-f", "rawvideo",
                                      "-pix_fmt", "rgb24", "-"], cwd=run.at)
        w, h = map(int, doc["size"].split("x"))
        return w, max(sum(px[3 * (y * w + x)] > 128 for x in range(w)) for y in range(h)), doc
    for part in (10, 25, 50):
        w, wide, doc = red(f"--logo-size {part}%")
        assert w == 320 and abs(wide - w * part / 100) <= 3, (part, wide)
    w, _, doc = red("--size 50%")
    assert w == 160 and any("--logo-size" in n for n in doc["notes"]) and any("made smaller" in d for d in doc["did"]), doc
    for bad in ("--logo-size 0%", "--logo-size 300", "--logo-size big"):
        run(f"edit blue.mp4 -o x.mp4 --logo logo.png {bad}", fails=2)
    run("edit blue.mp4 -o x.mp4 --logo-size 10%", fails=2)


@case
def a_black_picture_is_never_passed(run):
    run.make("-f lavfi -i color=black:s=320x180:r=25:d=4 -i a.mp4 -map 0:v -map 1:a -c:v libx264 -pix_fmt yuv420p -c:a aac", "dark.mp4")
    row = rows(run("check dark.mp4 --platform youtube", fails=1))["picture"]
    assert row["status"] == "FAIL" and "black" in row["value"], row
    assert rows(run("check dark.mp4"))["picture"]["status"] == "WARN"
    for call in ("edit dark.mp4 -o x.mp4 --normalize", "edit dark.mp4 -o x.mp4 --size 50%"):
        doc = run(call, fails=None)
        assert doc["passed"] is False and any(c["name"] == "picture" for c in doc["not_passed"]), doc
    # one light moment, white letters, a faint picture and letters on nothing are no black picture
    run.make("-i dark.mp4 -vf drawbox=x=150:y=80:w=8:h=8:color=white:t=fill -c:v libx264 -an", "dot.mp4")
    run.make("-i dark.mp4 -vf \"drawbox=c=white:t=fill:enable='between(t,1.9,2.1)'\" -c:v libx264 -an", "blink.mp4")
    run.make("-f lavfi -i color=0x303030:s=320x180:r=25:d=2 -c:v libx264 -pix_fmt yuv420p", "night.mp4")
    run.make("-f lavfi -i color=black@0:s=320x180:r=25:d=2,format=yuva444p10le -c:v prores_ks -profile:v 4", "clear.mov")
    # a moment between those that are looked at first
    run.make("-f lavfi -i color=black:s=320x180:r=10:d=90,drawbox=c=white:t=fill:enable='between(t\\,7\\,7.1)' -c:v libx264 -preset ultrafast", "once.mp4")
    for name in ("a.mp4", "dot.mp4", "blink.mp4", "night.mp4", "clear.mov", "once.mp4"):
        assert "picture" not in rows(run(f"check {name}", fails=None)), name
    # recordings that do not say how long they are, as a browser makes them, and begin in the dark
    for name, how in (("live.webm", "-c:v libvpx -f webm"), ("live.mkv", "-c:v libx264 -pix_fmt yuv420p -f matroska")):
        with open(run.at / name, "wb") as out: # a pipe: nothing can be written at the beginning afterwards
            out.write(subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=2,fade=in:st=0:d=1", *how.split(), "-"],
                                     cwd=run.at, stdout=subprocess.PIPE, check=True).stdout)
        assert "picture" not in rows(run(f"check {name} --platform youtube", fails=None)), name
    with open(run.at / "live.webm", "wb") as out:
        out.write(subprocess.run(shlex.split("ffmpeg -v error -f lavfi -i color=black:s=320x180:r=25:d=2 -c:v libvpx -f webm -"), stdout=subprocess.PIPE, check=True).stdout)
    assert rows(run("check live.webm --platform youtube", fails=1))["picture"]["status"] == "FAIL"
    # sound that goes on after the picture, a GIF, and a black picture in a format that could be seen through
    run.make("-f lavfi -i color=black:s=320x180:r=25:d=2 -f lavfi -i sine=d=6 -c:v libx264 -pix_fmt yuv420p -c:a aac", "long.mkv")
    run.make("-f lavfi -i color=black:s=320x180:r=25:d=2,format=yuva444p10le -c:v prores_ks -profile:v 4", "solid.mov")
    for name in ("long.mkv", "solid.mov"):
        assert "picture" in rows(run(f"check {name} --platform youtube", fails=1)), name
    assert run("edit dark.mp4 -o dark.gif", fails=None)["passed"] is False
    assert run("edit a.mp4 -o light.gif")["passed"] is True
    # words on it are no picture; whoever wants letters on black has them, and is told
    env = listener(run, [("Say", .2, .5), ("nice", .5, .8), ("things.", .8, 1.2), ("Then", 2.9, 3.1), ("go.", 3.1, 3.3)])
    doc = run("make short dark.mp4 -o words.mp4", fails=None, env=env)
    assert doc["passed"] is False and [c["name"] for c in doc["not_passed"]] == ["picture"], doc
    # what was left out of it is not in the clip, however bright
    run.make("-i dark.mp4 -i a.mp4 -filter_complex [0:v][0:a][1:v][1:a]concat=n=2:v=1:a=1 -c:v libx264 -pix_fmt yuv420p -c:a aac", "later.mp4")
    doc = run("make short later.mp4 -o words.mp4 --keep 1", fails=None, env=env)
    assert doc["passed"] is False and [c["name"] for c in doc["not_passed"]] == ["picture"], doc
    doc = run("edit dark.mp4 -o title.mp4 --title Hello")
    assert doc["passed"] is True and any("black all the way" in n for n in doc["notes"]), doc


@case
def the_guides_come_from_the_program(run):
    listed = run("guide --no-overwrite", json_=False)
    for name in ("takes", "agents"):
        assert f"guide {name}" in listed
        text = run(f"guide {name} --no-overwrite", json_=False)
        assert text.startswith("# ") and "ffmpeg-skill " in text and len(text) > 500
    page = (Path(__file__).parent.parent / "skills/ffmpeg-skill/SKILL.md").read_text(encoding="utf-8")
    assert all(f"ffmpeg-skill guide {n}" in page for n in ("takes", "agents"))


@case
def the_result_has_the_call_that_puts_a_word_right(run):
    env = listener(run, [("Say", .2, .5), ("nice", .5, .8), ("things", .8, 1.2), ("about", 1.2, 1.6), ("Mona.", 1.6, 2.0)])
    for more, name in (("", "it's a clip.mp4"), ("--record", "b.mp4")):
        argv = f'make short a.mp4 --for reels --title "On air" {more} -o "{name}"'
        got = run(argv, env=env)
        call = got["to_fix_a_word"]
        assert call.startswith("ffmpeg-skill make short ") and shlex.split(call)[-4:] == ["--fix", "HEARD=RIGHT", "-o", name[:-4] + "-fixed.mp4"], call
        words = shlex.split(call.replace("HEARD=RIGHT", "nice=kind"))
        now = run(shlex.join(words[1:]) + " --details", env=env)
        said = " ".join(c[2].replace("\n", " ") for c in now["captions"])
        assert said == "Say kind things about Mona" and now["output"] == name[:-4] + "-fixed.mp4", (said, now["output"])
        assert abs(now["probe"]["duration"] - got["seconds"]) < .1 and now["edit"]["title"] == "On air", now["edit"]
    assert "to_fix_a_word" not in run("make short a.mp4 --captions off -o none.mp4", env=env)
    # an output written onto its option is left out as well
    for given in ("-oword.mp4", "--output=word.mp4", "--output word.mp4"):
        call = run(f"make short a.mp4 {given}", env=env)["to_fix_a_word"]
        assert call.count("word") == 1 and "word-fixed.mp4" in call, call


@case
def make_short_takes_the_words_edit_has_for_what_it_does_by_itself(run):
    say = listener(run, [("Say", .2, .5), ("um", .5, .8), ("things.", .8, 1.2), ("Then", 2.9, 3.1), ("go.", 3.1, 3.3)])
    (run.at / "other.json").write_text('{"ums": true, "pauses": true, "captions": false}')
    got = [run(f"make short a.mp4 {more} --details -o {n}.mp4", env=say)["edit"] for n, more in enumerate(
        ("", "--edit other.json --no-ums --no-pauses --captions auto"))]
    assert got[0] == got[1], got
    run("make short a.mp4 --record -o kept.mp4 --keep-ums", env=say)
    for more in ("--no-ums", "--no-pauses", "--captions auto"):
        assert more in run(f"make short a.mp4 --from-record kept.record.json {more} -o k2.mp4", fails=1, env=say)["error"]["message"]
    (run.at / "w.srt").write_text("1\n00:00:00,500 --> 00:00:01,500\nhello\n")
    run("make short a.mp4 --captions w.srt --no-pauses --no-ums -o s.mp4 --dry-run")
    error = run("make short a.mp4 --no-pauses --keep-pauses", fails=None)["error"]
    assert "opposite" in error["message"], error


@case
def letters_of_an_upright_video_stand_clear_of_an_apps_buttons(run):
    run.make("-f lavfi -i color=0x204060:size=640x360:rate=10:duration=3 -pix_fmt yuv420p", "wide.mp4")
    (run.at / "low.srt").write_text("1\n00:00:00,000 --> 00:00:03,000\nWords down here\n")

    def under(more):
        """How much of the height is free under the letters."""
        run(f"edit wide.mp4 --captions low.srt {more} -o out.mp4")
        size = subprocess.check_output(["ffprobe", "-v", "error", "-select_streams", "v", "-show_entries",
                                        "stream=width,height", "-of", "csv=p=0", "out.mp4"], cwd=run.at, text=True)
        wide, high = map(int, size.strip().split(","))
        grey = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "1", "-i", "out.mp4", "-frames:v", "1",
                                        "-f", "rawvideo", "-pix_fmt", "gray", "-"], cwd=run.at)
        white = [y for y in range(high) if max(grey[y * wide:(y + 1) * wide]) > 220]
        return 1 - (white[-1] + 1) / high

    assert under("--frame 9:16") >= 0.22

    def block(text):
        """The first and the last row and column of white letters, as parts of an upright picture."""
        run(["edit", "tall.mp4", "--text", text, "--text-size", "12%", "-o", "said.mp4", "--no-overwrite"])
        grey = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", "1", "-i", "said.mp4", "-frames:v", "1",
                                        "-f", "rawvideo", "-pix_fmt", "gray", "-"], cwd=run.at)
        (run.at / "said.mp4").unlink()
        rows = [y for y in range(960) if max(grey[y * 540:(y + 1) * 540]) > 220]
        columns = [x for x in range(540) if max(grey[x::540]) > 220]
        return rows[0] / 960, (rows[-1] + 1) / 960, columns[0] / 540, (columns[-1] + 1) / 540

    run.make("-f lavfi -i color=0x204060:size=540x960:rate=10:duration=3 -pix_fmt yuv420p", "tall.mp4")
    high, low, left, right = block("one\\ntwo\\nthree\\nfour\\nfive\\nsix\\nseven\\neight")
    assert high >= 0.15 and low <= 0.78 and abs(left + right - 1) < 0.03, (high, low, left, right)
    assert under("--frame 9:16 --for tiktok") >= 0.22
    # no app lays its buttons over these
    for shape in ("4:5", "1:1", "16:9"):
        assert 0.05 <= under(f"--frame {shape}") < 0.15, shape


@case
def letters_swell_with_the_beat_of_the_music(run):
    # a click every half second from 0.25 s on
    run.make("-f lavfi -i color=black:s=640x360:r=50:d=8 -f lavfi -i "
             "aevalsrc='sin(2*PI*900*t)*exp(-40*mod(t+0.25\\,0.5))':d=8 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac", "clicks.mp4")
    (run.at / "line.srt").write_text("1\n00:00:01,000 --> 00:00:07,000\nSwell with me\n")

    def wide(name, at):
        """How many columns of the picture have something of the letters."""
        grey = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", str(at), "-i", name, "-frames:v", "1",
                                        "-f", "rawvideo", "-pix_fmt", "gray", "-"], cwd=run.at)
        on = [x for x in range(640) if max(grey[x::640]) > 100]
        return on[-1] - on[0]

    run("caption clicks.mp4 --srt line.srt --animate beat -o beat.mp4")
    run("caption clicks.mp4 --srt line.srt -o plain.mp4")
    still = wide("plain.mp4", 3)
    for beat in (2.25, 3.75, 5.25):
        assert wide("beat.mp4", beat + 0.06) > 1.04 * still, (beat, wide("beat.mp4", beat + 0.06), still)
        assert abs(wide("beat.mp4", beat + 0.4) - still) <= 2, (beat, wide("beat.mp4", beat + 0.4), still)
    for name, why in (("quiet.mp4", "no steady beat"), ("mute.mp4", "no input with sound")):
        error = run(f"caption {name} --srt line.srt --animate beat -o x.mp4", fails=1)["error"]
        assert why in error["message"] and "--animate pop" in error["hint"], error
    error = run("caption clicks.mp4 --srt line.srt --animate beat --karaoke --karaoke-style word -o x.mp4", fails=1)["error"]
    assert "drop --karaoke-style word" in error["hint"], error
    # the beat of the track that was asked for
    run.make("-i quiet.mp4 -i clicks.mp4 -map 1:v -map 0:a -map 1:a -c copy", "both.mkv")
    assert "no steady beat" in run("caption both.mkv --srt line.srt --animate beat -o x.mp4", fails=1)["error"]["message"]
    run("caption both.mkv --srt line.srt --animate beat --audio-stream 1 -o second.mp4")
    assert wide("second.mp4", 3.81) > 1.04 * still, (wide("second.mp4", 3.81), still)
    # a style that is set for all, where this run draws no letters that could move
    (run.at / "brand.json").write_text(json.dumps({"caption": {"animate": "beat"}}))
    run("caption clicks.mp4 --srt line.srt --write-ass own.ass --animate fade -o x.mp4")
    run("caption quiet.mp4 --ass own.ass --brand brand.json -o ready.mp4")


@case
def lyrics_say_what_they_need(run):
    (run.at / "words.txt").write_text("[Verse]\nA line that is sung\nand one more\n")
    none = {"FFMPEG_SKILL_MODELS": str(run.at / "no models")}
    for more in ("", "--dry-run"):
        error = run(f"caption a.mp4 --lyrics words.txt --karaoke -o x.mp4 {more}", fails=None, env=none)["error"]
        assert error["reason"] == "lyrics_model_missing" and "ffmpeg-skill setup lyrics" in error["hint"], error
    error = run("caption a.mp4 --lyrics words.txt --write-words words.txt -o x.mp4", fails=None, env=none)["error"]
    assert "words.txt" in error["message"] and "A line that is sung" in (run.at / "words.txt").read_text(), error
    assert "no audio stream" in run("caption mute.mp4 --lyrics words.txt -o x.mp4", fails=1, env=none)["error"]["message"]
    # a song alone: what it takes to have a picture of its length is said, and can be run
    run.make("-f lavfi -i color=navy:s=320x180 -frames:v 1", "COVER.jpg")
    error = run("caption one.wav --lyrics words.txt -o x.mp4", fails=1, env=none)["error"]
    line = error["hint"].split("ffmpeg-skill ", 1)[1]
    run(line)
    long = float(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", "song.mp4"], cwd=run.at))
    assert abs(long - 20) < 0.2, (line, long)


@case
def an_edit_says_when_an_alpha_channel_is_gone(run):
    run.make("-f lavfi -i color=red@0.5:s=320x180:r=25:d=2,format=yuva444p10le -c:v prores_ks -profile:v 4444", "clear.mov")
    run.make("-f lavfi -i color=red@0.5:s=320x180:r=25:d=2,format=yuva420p -c:v libvpx-vp9 -auto-alt-ref 0 -b:v 200k", "clear.webm")
    def said(words):
        return [n for n in run(words + " --overwrite").get("notes") or [] if "alpha" in n]
    for clip in ("clear.mov", "clear.webm"):
        # twice in it, said once
        assert len(said(f"edit {clip} {clip} --speed 2 -o filled.mp4")) == 1, clip
    # stored with such a channel and opaque all over: that it is transparent is not claimed
    run.make("-f lavfi -i testsrc2=s=320x180:r=25:d=2 -pix_fmt bgra -c:v ffv1", "screen.mkv")
    note = said("edit screen.mkv --speed 2 -o filled.mp4")
    assert len(note) == 1 and "has an alpha channel" in note[0] and "is transparent and" not in note[0], note
    # its picture taken over as it is: nothing is lost, and nothing is said
    assert not said("edit clear.mov --tag title=Clear -o kept.mov") and not said("edit a.mp4 --speed 2 -o filled.mp4")
    assert "yuva" in subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "stream=pix_fmt", "-of", "csv=p=0", "kept.mov"], cwd=run.at, text=True)


@case
def what_somebody_who_asked_for_the_wrong_thing_is_told(run):
    # a picture and a song: the refusal has the call that makes a video as long as the song, and it can be run
    run.make("-f lavfi -i color=navy:s=180x320 -frames:v 1", "my cover.jpg")
    error = run('edit "my cover.jpg" one.wav -o clip.mp4', fails=1)["error"]
    run(error["hint"].split("ffmpeg-skill ", 1)[1])
    def long(name):
        return float(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", name], cwd=run.at))
    assert long("one.wav") <= long("clip.mp4") + .05 <= long("one.wav") + 1.1, error
    # with the song under it a picture stands for 3 seconds all the same, and the whole length is said; not where there is nothing to say
    for more in ("--audio song.wav", "--music song.wav"):
        run.make("-f lavfi -i sine=300:duration=8", "song.wav")
        said = " ".join(run(f'edit "my cover.jpg" {more} -o cover.mp4 --overwrite')["notes"])
        assert "'my cover.jpg'@0-8" in said and abs(long("cover.mp4") - 3) < .1, said
        again = run(f'edit "my cover.jpg@0-8" {more} -o cover.mp4 --overwrite')
        assert abs(long("cover.mp4") - 8) < .1 and "stands for" not in " ".join(again.get("notes") or []), again
    # twice as fast it takes twice the picture
    said = " ".join(run('edit "my cover.jpg" --audio song.wav --speed 2 -o cover.mp4 --overwrite')["notes"])
    assert "'my cover.jpg'@0-16" in said and "stands for 1.5 s" in said and abs(long("cover.mp4") - 1.5) < .1, said
    run('edit "my cover.jpg@0-16" --audio song.wav --speed 2 -o cover.mp4 --overwrite')
    assert abs(long("cover.mp4") - 8) < .1, long("cover.mp4")
    # a sound that begins later ends later, music does not; and what cannot stand beside a named stretch is to go
    later = lambda more: " ".join(run(f'edit "my cover.jpg" --speed 2 --sound-delay 2 {more} -o cover.mp4 --overwrite', fails=None).get("notes") or [])
    assert "'my cover.jpg'@0-20" in later("--audio song.wav"), later("--audio song.wav")
    assert "'my cover.jpg'@0-16" in later("--music song.wav"), later("--music song.wav")
    # one that begins earlier keeps its end: here two seconds of a higher tone
    run.make("-f lavfi -i sine=300:duration=6 -f lavfi -i sine=3000:duration=2 -filter_complex concat=n=2:v=0:a=1", "ends high.wav")
    said = " ".join(run('edit "my cover.jpg" --sound-delay -2 --audio "ends high.wav" -o cover.mp4 --overwrite')["notes"])
    assert "'my cover.jpg'@0-8" in said, said
    run('edit "my cover.jpg@0-8" --sound-delay -2 --audio "ends high.wav" -o cover.mp4 --overwrite')
    high = subprocess.run(["ffmpeg", "-hide_banner", "-i", "cover.mp4", "-af", "atrim=4.2:5.8,highpass=f=1500,highpass=f=1500,volumedetect", "-vn", "-f", "null", "-"],
                          cwd=run.at, capture_output=True, text=True).stderr
    assert float(re.search(r"mean_volume: (\S+)", high)[1]) > -40, high
    said = " ".join(run('edit "my cover.jpg" --from 1 --audio song.wav -o cover.mp4 --overwrite')["notes"])
    assert "'my cover.jpg'@0-8 and leave out --from" in said and "--to" not in said, said
    # two sounds or a video with one: nothing of that kind is meant
    assert "under a video with --audio" in run("edit a.mp4 one.wav -o clip2.mp4", fails=1)["error"]["hint"]
    # an upright video of three minutes at most becomes a Short on YouTube, which has other rules; a wide one does not
    def notes(words):
        return " ".join(run(words, fails=None).get("notes") or [])
    assert "--platform shorts" in notes("check clip.mp4 --platform youtube")
    assert "--platform shorts" not in " ".join(notes(f"check {x}") for x in
                                               ("clip.mp4 --platform shorts", "clip.mp4", "clip.mp4 --platform tiktok", "a.mp4 --platform youtube"))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", type=Path, required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 1, help="cases at the same time (default: one for each processor)")
    args = ap.parse_args()
    program = args.program.resolve()
    if os.name == "nt" and not program.suffix:
        program = program.with_suffix(".exe")
    cases = queue.SimpleQueue()
    stopped = []
    checked = 0
    for f in CASES:
        if args.only in f.__name__.replace("_", " "):
            cases.put(f)
            checked += 1

    def work(_):
        """One folder of its own, so no case sees what one beside it makes."""
        at = Path(tempfile.mkdtemp(prefix="ffskill-changed-"))
        failed = 0
        try:
            run = Box(program, at.resolve())
            while not stopped:
                try:
                    f = cases.get_nowait()
                except queue.Empty:
                    return failed
                name = f.__name__.replace("_", " ")
                try:
                    f(run)
                    print(f"ok    {name}", flush=True)
                except Exception as e:
                    failed += 1
                    line = [t.lineno for t in traceback.extract_tb(e.__traceback__) if t.filename == __file__][-1]
                    said = str(e) if isinstance(e, AssertionError) else f"line {line}: {type(e).__name__}: {e}"
                    print(f"FAIL  {name}\n      " + said[:1500].replace("\n", "\n      "), flush=True)
            return failed
        finally:
            shutil.rmtree(at, ignore_errors=True)

    with ThreadPoolExecutor(max(1, min(args.jobs, checked))) as pool:
        try:
            failed = sum(pool.map(work, range(max(1, min(args.jobs, checked)))))
        except KeyboardInterrupt:
            stopped.append(True)  # no further case: leaving the pool waits for those that run
            raise
    print(f"{checked - failed} of {checked} hold")
    return 1 if failed or not checked else 0


if __name__ == "__main__":
    sys.exit(main())
