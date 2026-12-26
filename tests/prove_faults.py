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
# What people really ran, and what they then asked on stackoverflow.com (so...) or superuser.com (su...): /q/NUMBER.
# Times and names are those of the clips here. The remark has to say what they complain about.
REAL = [
    ("so75455442", "ffmpeg -ss 1 -i a.mp4 -t 2 -c copy p1.mp4 && ffmpeg -ss 5 -i a.mp4 -t 2 -c copy p2.mp4 && ffmpeg -f concat "
     "-safe 0 -i cuts.txt -c copy out.mp4",
     APART + "|key picture"),
    ("su1001299", "ffmpeg -i a.mp4 -ss 3 -c copy -t 6 out.mp4",
     APART + "|nothing is shown"),
    ("su1287650", "ffmpeg -ss 3 -i a.mp4 -c copy -t 6 out.mp4",
     "key picture"),
    ("so74612693", "ffmpeg -i vfr.mp4 -filter_complex "
     "\"[0:v]select='between(t,2,9)',setpts=N/FR/TB;[0:a]aselect='between(t,2,9)',asetpts=N/SR/TB\" out.mp4",
     APART),
    ("su1719365", "ffmpeg -i a.mp4 -filter_complex \"[0:v]select='between(t,1,3)+between(t,6,9)',setpts='N/FRAME_RATE/TB'\" "
     "out.mp4",
     APART + "|after the last picture"),
    ("su1497049", "ffmpeg -i a.mp4 -itsoffset 3 -ss 2 -t 4 -i two.mp4 -filter_complex "
     "\"[1:v]scale=156:86[s];[0:v][s]overlay=33:156:shortest=1:enable='between(t,3,7)'[o];[1:a]adelay=3000|3000[d];"
     '[0:a][d]amix=inputs=2[a]" -map [o] -map [a] out.mp4',
     APART + "|sound of two.mp4 comes"),
    ("su1134648", "ffmpeg -i a.mp4 -i c.mp4 -filter_complex "
     '"[0:v]setpts=PTS-STARTPTS[b1];[1:v]setpts=PTS-STARTPTS+2/TB,scale=200:-2[b2];[b1][b2]overlay=x=320:y=120:eof'
     '_action=pass[v];[1:a]adelay=2|2[a]" -map [v] -map [a] out.mp4',
     APART + "|sound of c.mp4 comes"),
    ("su1702149", "ffmpeg -i b.mp4 -c:v libx264 -s 1920x1080 -r 30 out.mp4",
     "squeezed|not square"),
    ("so41587757", "ffmpeg -ss 5 -i a.mp4 -frames:v 1 -s 200x100 out.jpg",
     "squeezed|not square"),
    ("su1879064", "ffmpeg -f concat -safe 0 -i shapes.txt -vf scale=720:1280:force_original_aspect_ratio=increase,setsar=1 "
     "out.mp4",
     "squeezed|not square"),
    ("so55716641", "ffmpeg -r 60 -to 5 -i a.mp4 out.mp4",
     APART),
    ("su1249118", "ffmpeg -ss 3 -i a.mp4 -copyts -to 8 -c:v libx264 -c:a copy out.mkv",
     "nothing is shown"),
    ("su743600", 'ffmpeg -i "concat:a.mp4|c.mp4" -c:v libx264 out.mp4',
     "only the first"),
    ("su983056", "ffmpeg -i a.mp4 -vf \"zoompan=z='min(zoom+0.0015,10)':d=150\" -t 5 -s 640x360 out.mp4",
     "zoompan|slow|drift apart|0.0"),
    ("su1283713", "ffmpeg -loop 1 -t 1 -i s1.png -loop 1 -t 1 -i s2.png -loop 1 -t 4 -i s3.png -i song.mp3 -c:v libx264 "
     "-pix_fmt yuv420p out.mp4",
     "s[12].png"),
    ("su1041816", "ffmpeg -i logo.png -i song.mp3 -c:a copy out.mkv",
     "one single picture"),
    ("so62024584", "ffmpeg -f concat -safe 0 -i rates.txt -c copy out.mp4",
     APART + "|samples a second"),
    ("su1557957", "ffmpeg -f concat -safe 0 -i scale.txt -c copy out.mp4",
     "are counted in"),
    ("su1804901", "ffmpeg -i a.mp4 -i m.m4a -filter_complex "
     '"[0:a]volume=1[a1];[1:a]volume=1[a2];[a1]adelay=5000|5000[a3];[a3][a2]amix=inputs=2[a]" -map 0:v -map [a] '
     "-c:v copy out.mp4",
     APART),
    ("so74953461", "ffmpeg -i a.mp4 -i c.mp4 -filter_complex "
     '"[1]fps=30,settb=1/15360[c];[0]settb=1/15360[a];[a][c]xfade=transition=dissolve:duration=2:offset=2" out.mp4',
     "a.mp4.*(left out|not in it|cut)|c.mp4 is not|sound"),
    ("so52446539", "ffmpeg -itsoffset 4 -i song.mp3 out.mp3",
     "itsoffset"),
    ("so35509147", "ffmpeg -i a.mp4 -i m.m4a -filter_complex amix=inputs=2 -c:v copy out.mp4",
     "normalize=0"),
    ("so25381086", "ffmpeg -loop 1 -i logo.png -i song.mp3 -c:a copy -c:v libx264 out.mkv",
     "for ever"),
    ("su708125", "ffmpeg -i a.mp4 -itsoffset 4 -i m.m4a -map 0:0 -map 1:0 out.mp4",
     "a.mp4"),
    ("so67696840", "ffmpeg -i a.mp4 -i c.mp4 -filter_complex "
     '"[0:v]fps=30,settb=1/30[x];[1:v]fps=30,settb=1/30[y];[x][y]xfade=duration=1:offset=11[v]" -map [v] -map 0:a '
     "out.mp4",
     "sound of c.mp4 is not in it"),
    ("so56584984", "ffmpeg -i m.m4a -i song.mp3 -filter_complex concat=n=1:v=0:a=1 fin.mp3",
     "song.mp3 is not in it"),
    ("so62372308", "ffmpeg -i mute.mp4 -stream_loop -1 -fflags +shortest -i m.m4a out.mp4",
     "for ever"),
    ("so55492772", "ffmpeg -itsoffset 3 -i c.mp4 -itsoffset 0 -i two.mp4 -filter_complex hstack=inputs=2 -c:v libx264 out.mp4",
     "stands still"),
    ("so69359432", 'ffmpeg -i a.mp4 -i c.mp4 -filter_complex "[0:v][1:v]overlay=0:0" out.mp4',
     "sound of c.mp4 is not in it"),
    ("so49830073", "ffmpeg -i a.mp4 -r 60 -ss 4 -filter:v setpts=PTS/60.0 -an out.mp4",
     "nothing comes out"),
    ("so7177782", "ffmpeg -i f%03d.png -r 5 out.mp4",
     "-framerate"),
    ("so7447138", "ffmpeg -ss 3 -i mute.mp4 -c:v copy out.mp4",
     "key picture"),
    ("so12368151", "ffmpeg -shortest -i song.mp3 -i mute.mp4 -c:v copy out.mov",
     "after the last picture"),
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
    ("cut and encoded", "ffmpeg -i a.mp4 -ss 3 -t 6 out.mp4"),
    ("small picture and its sound both later", "ffmpeg -i a.mp4 -i c.mp4 -filter_complex "
     '"[1:v]setpts=PTS-STARTPTS+2/TB,scale=200:-2[b2];[0:v][b2]overlay=x=320:y=120:eof_action=pass[v];[1:a'
     ']adelay=2000|2000[d];[0:a][d]amix=inputs=2:normalize=0[a]" -map [v] -map [a] out.mp4'),
    ("upright film with bars", "ffmpeg -i b.mp4 -vf "
     "scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:-1:-1,setsar=1 out.mp4"),
    ("thumbnail cut to shape", "ffmpeg -ss 5 -i a.mp4 -frames:v 1 -vf "
     "scale=200:100:force_original_aspect_ratio=increase,crop=200:100 out.jpg"),
    ("cut without -copyts", "ffmpeg -ss 3 -i a.mp4 -to 5 out.mkv"),
    ("zoompan for a video", "ffmpeg -i a.mp4 -vf \"zoompan=z='min(zoom+0.0015,10)':d=1:s=640x360:fps=30\" out.mp4"),
    ("still under a song", "ffmpeg -loop 1 -i logo.png -i song.mp3 -c:v libx264 -tune stillimage -shortest out.mp4"),
    ("cover of a song", "ffmpeg -i song.mp3 -i logo.png -map 0:a -map 1:v -c copy -disposition:v attached_pic out.mp3"),
    ("sound put in later", "ffmpeg -i a.mp4 -i m.m4a -filter_complex "
     '"[1:a]adelay=5000|5000[d];[0:a][d]amix=inputs=2:normalize=0:duration=first[a]" -map 0:v -map [a] '
     "-c:v copy out.mp4"),
    ("silence in front of a song", "ffmpeg -i song.mp3 -af adelay=4000:all=1 out.mp3"),
    ("two films into each other", "ffmpeg -i a.mp4 -i c.mp4 -filter_complex "
     '"[0:v]fps=30,settb=1/30[x];[1:v]fps=30,settb=1/30[y];[x][y]xfade=duration=1:offset=11[v];[0:a][1:a]a'
     'crossfade=d=1[a]" -map [v] -map [a] out.mp4'),
    ("a list of the same kind", "ffmpeg -f concat -safe 0 -i same.txt -c copy out.mp4"),
    ("into a stream", "ffmpeg -i a.mp4 -c copy out.ts"),
    ("into webm", "ffmpeg -i a.mp4 out.webm"),
    ("late sound encoded", "ffmpeg -i late.mkv -c:v libx264 out.mp4"),
    ("copied with its times", "ffmpeg -i a.mp4 -c copy -copyts out.mkv"),
    ("small film with its sound", "ffmpeg -i a.mp4 -i two.mp4 -filter_complex "
     '"[1:v]scale=160:-2[p];[0:v][p]overlay=10:10[v];[0:a][1:a]amix=normalize=0[a]" -map [v] -map [a] '
     "out.mp4"),
    ("numbered pictures", "ffmpeg -framerate 5 -i f%03d.png out.mp4"),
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
    # for what people really ran
    x264 = ("-c:v", "libx264", "-preset", "ultrafast")
    run("-ss", "4", "-t", "6", "-i", "two.mp4", *x264, "-c:a", "aac", "c.mp4")
    run("-t", "5", "-i", "a.mp4", *x264, "-c:a", "aac", "-ar", "22050", "low.mp4")
    run("-t", "5", "-i", "a.mp4", *x264, "-video_track_timescale", "90000", "clip.mp4")
    run("-t", "5", "-i", "a.mp4", *x264, "-video_track_timescale", "15360", "intro.mp4")
    run("-i", "two.mp4", "-an", "-c", "copy", "mute.mp4")
    run("-i", "song.mp3", "-t", "5", "m.m4a")
    for i in (1, 2, 3):
        run("-f", "lavfi", "-i", f"color=blue:s=320x{180 + 20 * i}", "-frames:v", "1", f"s{i}.png")
    run("-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=1.6", "f%03d.png")
    for name, files in (("cuts", "p1 p2"), ("rates", "a low"), ("scale", "intro clip"), ("shapes", "a b"), ("same", "a a")):
        with open(os.path.join(folder, f"{name}.txt"), "w", encoding="utf-8") as f:
            f.write("".join(f"file '{one}.mp4'\n" for one in files.split()))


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
                return {"error": r.stderr[-300:].strip()}

        with futures.ThreadPoolExecutor(a.jobs) as pool:
            faults, right = (list(pool.map(ask, [c[1] for c in x])) for x in (FAULTS + REAL, RIGHT))
    found = alarms = 0
    for (name, _, words), said in zip(FAULTS + REAL, faults):
        # what cannot be proven has to say why
        mind = said.get("mind") or [said[k] for k in ("error",) if k in said]
        ok = any(re.search(words, m) for m in mind)
        found += ok
        if not ok or a.list:
            print(f"{'found ' if ok else 'MISSED'}  {name}: {' | '.join(mind) or 'nothing is said'}")
    for (name, _), said in zip(RIGHT, right):
        bad = bool(said.get("mind")) or "error" in said
        alarms += bad
        if bad or a.list:
            print(f"{'ALARM ' if bad else 'silent'}  {name}: {' | '.join(said.get('mind', [])) or said.get('error', '')} {said.get('would_notice') or ''}")
    print(f"{found} of {len(FAULTS + REAL)} mistakes found, {alarms} false alarms in {len(RIGHT)} commands that are right")
    return found < len(FAULTS + REAL) or alarms > 0


if __name__ == "__main__":
    sys.exit(main())
