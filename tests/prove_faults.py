#!/usr/bin/env python3
"""Mistakes people make with ffmpeg, and the same thing done right: does `prove` point out the first and leave the
second alone?

    python3 tests/prove_faults.py --program target/release/ffmpeg-skill [--list]

A mistake counts as found when one of the remarks says what is wrong with it, as missed when none does; what is done
right and is remarked on all the same is a false alarm. The clips: a.mp4, 12 s at 30 pictures a second, silent from
4 to 7 s, a key picture every 2 s; vfr.mp4, the same with every third picture gone from 3 to 5 s; late.mkv, its
sound starts 0.4 s late; b.mp4, upright; two.mp4, 25 pictures a second."""
import argparse
import concurrent.futures as futures
import json
import os
import re
import subprocess
import sys
import tempfile

T, A = "setpts=PTS-STARTPTS", "asetpts=PTS-STARTPTS"


def joined(*parts):
    """Stretches of a.mp4 one after the other: (picture from, to, sound from, to)."""
    g, tail = "", ""
    for i, (a, b, c, d) in enumerate(parts):
        g += f"[0:v]trim={a}:{b},{T}[v{i}];[0:a]atrim={c}:{d},{A}[a{i}];"
        tail += f"[v{i}][a{i}]"
    return f'ffmpeg -i a.mp4 -filter_complex "{g}{tail}concat=n={len(parts)}:v=1:a=1[v][a]" -map [v] -map [a] out.mp4'


APART = "behind the picture|ahead of the picture|they are apart|drift apart"
# name, command, what a remark has to say
FAULTS = [
    ("sound cut without asetpts", f"ffmpeg -i a.mp4 -vf trim=4:6,{T} -af atrim=4:6 out.mp4", "after the last picture|" + APART),
    ("picture cut without setpts", f"ffmpeg -i a.mp4 -vf trim=4:6 -af atrim=4:6,{A} out.mp4", "setpts=PTS-STARTPTS"),
    ("only the picture cut", f"ffmpeg -i a.mp4 -vf trim=4:6,{T} out.mp4", APART),
    ("only the sound cut", f"ffmpeg -i a.mp4 -af atrim=4:6,{A} -c:v copy out.mp4", APART),
    ("sound 40 ms late", "ffmpeg -i a.mp4 -af adelay=40:all=1 -c:v copy out.mp4", APART),
    ("sound 60 ms late", "ffmpeg -i a.mp4 -af adelay=60:all=1 -c:v copy out.mp4", APART),
    ("sound 80 ms late", "ffmpeg -i a.mp4 -af adelay=80:all=1 -c:v copy out.mp4", APART),
    ("sound 150 ms late", "ffmpeg -i a.mp4 -af adelay=150:all=1 -c:v copy out.mp4", APART),
    ("last of three stretches 0.5 s off", joined((0, 3, 0, 3), (4, 7, 4, 7), (8, 9.5, 8.5, 10)), APART),
    ("first of three stretches 0.2 s off", joined((0.5, 2, 0.3, 1.8), (4, 7, 4, 7), (8, 11, 8, 11)), APART),
    ("one stretch two pictures off", joined((0, 3, 0, 3), (4, 7, 4.067, 7.067)), APART),
    ("silence out of the sound alone", "ffmpeg -i a.mp4 -af silenceremove=stop_periods=-1:stop_duration=0.5:stop_threshold=-40dB "
     "-c:v copy out.mp4", APART),
    ("doubled pictures out, counted anew", "ffmpeg -i a.mp4 -vf mpdecimate,setpts=N/FRAME_RATE/TB out.mp4", APART),
    ("still scenes out, counted anew", "ffmpeg -i a.mp4 -vf \"select='gt(scene,0.01)',setpts=N/30/TB\" out.mp4", APART),
    ("picture twice as fast, sound not", "ffmpeg -i a.mp4 -vf setpts=PTS/2 out.mp4", APART),
    ("speeds that differ a little", "ffmpeg -i a.mp4 -vf setpts=PTS/1.25 -af atempo=1.2 out.mp4", APART),
    ("uneven pictures counted by number", "ffmpeg -i vfr.mp4 -vf \"select='between(n,60,150)',setpts=N/30/TB\" "
     f"-af \"atrim=2:5,{A}\" out.mp4", APART),
    ("late sound pulled to the start", f"ffmpeg -i late.mkv -vf {T} -af {A} out.mp4", APART),
    ("copy from between key pictures", "ffmpeg -ss 3.3 -i a.mp4 -t 3 -c copy out.mp4", "key picture"),
    ("upright film squeezed", "ffmpeg -i b.mp4 -vf scale=640:360,setsar=1 out.mp4", "squeezed"),
    ("music makes the voice quieter", "ffmpeg -i a.mp4 -i song.mp3 -filter_complex amix=inputs=2:duration=first -c:v copy out.mp4",
     "normalize=0"),
    ("music in place of the voice", "ffmpeg -i a.mp4 -i song.mp3 -map 0:v -map 1:a -c:v copy -shortest out.mp4", "sound of a.mp4 is not in it"),
    ("a still that never ends", "ffmpeg -loop 1 -i logo.png -i a.mp4 -map 0:v -map 1:a out.mp4", "for ever"),
    ("second film forgotten", "ffmpeg -i a.mp4 -i b.mp4 -c:v libx264 out.mp4", "b.mp4 is not in it"),
    ("start behind the end", "ffmpeg -ss 20 -i a.mp4 out.mp4", "nothing comes out"),
]
# done right: no remark at all
RIGHT = [
    ("both cut", f"ffmpeg -i a.mp4 -vf trim=4:6,{T} -af atrim=4:6,{A} out.mp4"),
    ("cut in front", "ffmpeg -ss 3.3 -i a.mp4 -t 3 out.mp4"),
    ("three stretches", joined((0, 3, 0, 3), (4, 7, 4, 7), (8, 9.5, 8, 9.5))),
    ("stretches between pictures", joined((0.51, 2.02, 0.51, 2.02), (4.015, 7.017, 4.015, 7.017))),
    ("both faster", "ffmpeg -i a.mp4 -vf setpts=PTS/1.25 -af atempo=1.25 out.mp4"),
    ("both slower", "ffmpeg -i a.mp4 -vf setpts=2*PTS -af atempo=0.5 out.mp4"),
    ("another number of pictures", "ffmpeg -i a.mp4 -r 25 out.mp4"),
    ("60 pictures a second", "ffmpeg -i a.mp4 -r 60 out.mp4"),
    ("uneven pictures cut by time", f"ffmpeg -i vfr.mp4 -vf trim=2:6,{T} -af atrim=2:6,{A} out.mp4"),
    ("late sound left as it is", "ffmpeg -i late.mkv -c copy out.mkv"),
    ("doubled pictures out, times kept", "ffmpeg -i a.mp4 -vf mpdecimate -fps_mode vfr out.mp4"),
    ("sound encoded again", "ffmpeg -i two.mp4 -c:v copy -c:a aac out.mp4"),
    ("backwards", "ffmpeg -i a.mp4 -vf reverse -af areverse out.mp4"),
]


def make(folder):
    def run(*words):
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-y", *words], cwd=folder, check=True)

    def film(name, size, rate, *more):
        run("-f", "lavfi", "-i", f"testsrc2=s={size}:r={rate}:d=12", "-f", "lavfi", "-i", "sine=440:d=12", "-c:v", "libx264", "-preset",
            "ultrafast", "-g", "60", "-sc_threshold", "0", "-pix_fmt", "yuv420p", *more, name)

    film("a.mp4", "640x360", 30, "-af", "volume=0:enable='between(t,4,7)'")
    film("b.mp4", "360x640", 30)
    film("two.mp4", "640x360", 25)
    run("-i", "a.mp4", "-vf", "select='not(between(t,3,5)*mod(n,3))'", "-fps_mode", "vfr", "-c:a", "copy", "vfr.mp4")
    run("-i", "a.mp4", "-itsoffset", "0.4", "-i", "a.mp4", "-map", "0:v", "-map", "1:a", "-c", "copy", "late.mkv")
    run("-f", "lavfi", "-i", "color=red:s=200x100", "-frames:v", "1", "logo.png")
    run("-f", "lavfi", "-i", "sine=500:d=20", "song.mp3")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--program", required=True)
    ap.add_argument("--list", action="store_true", help="every remark, also where all is well")
    ap.add_argument("--jobs", type=int, default=2)
    a = ap.parse_args()
    program = os.path.abspath(a.program)
    with tempfile.TemporaryDirectory() as folder:
        make(folder)

        def ask(line):
            r = subprocess.run([program, "prove", "--json", line], cwd=folder, capture_output=True, text=True, timeout=120)
            try:
                return json.loads(r.stdout)["outputs"][-1]
            except (ValueError, KeyError, IndexError):
                return {"error": (r.stdout + r.stderr)[-200:]}

        with futures.ThreadPoolExecutor(a.jobs) as pool:
            faults, right = (list(pool.map(ask, [c[1] for c in x])) for x in (FAULTS, RIGHT))
    found = alarms = broken = 0
    for (name, _, words), said in zip(FAULTS, faults):
        mind = said.get("mind", [])
        ok = any(re.search(words, m) for m in mind)
        found += ok
        broken += "error" in said
        if not ok or a.list:
            print(f"{'found ' if ok else 'MISSED'}  {name}: {' | '.join(mind) or said.get('error', 'nothing is said')}")
    for (name, _), said in zip(RIGHT, right):
        bad = bool(said.get("mind")) or "error" in said
        alarms += bad
        if bad or a.list:
            print(f"{'ALARM ' if bad else 'silent'}  {name}: {' | '.join(said.get('mind', [])) or said.get('error', '')} {said.get('would_notice') or ''}")
    print(f"{found} of {len(FAULTS)} mistakes found, {alarms} false alarms in {len(RIGHT)} commands that are right")
    return found < len(FAULTS) or alarms > 0


if __name__ == "__main__":
    sys.exit(main())
