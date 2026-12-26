#!/usr/bin/env python3
"""`ffmpeg-skill prove` on commands whose outcome is known.

    python3 tests/prove.py --program target/release/ffmpeg-skill [--real]

For each command: what has to be seen (file, from, to, from in the file, to in the file), how long and how large
it is, and what has to be pointed out. With --real every command is also run as it stands, and the length, the
number of pictures and the size are compared with what prove said."""
import argparse
import concurrent.futures as futures
import json
import os
import shlex
import subprocess
import sys
import tempfile

LISTS = {"list.txt": "file 'p1.mp4'\nfile 'p2.mp4'\n", "both.txt": "file 'a.mp4'\nfile 'c.mp4'\n"}
T = "setpts=PTS-STARTPTS"
AT = "asetpts=PTS-STARTPTS"
# command, stretches seen, seconds, size, words the remarks have to hold ("" for no remark at all)
CASES = [
    ("ffmpeg -ss 2 -i a.mp4 -t 5 -crf 20 out.mp4", [("a.mp4", 0, 5, 2, 7)], 5, (640, 360), ""),
    ("ffmpeg -i a.mp4 -ss 2 -to 4.5 out.mp4", [("a.mp4", 0, 2.5, 2, 4.5)], 2.5, (640, 360), ""),
    ("ffmpeg -i a.mp4 -vf trim=4:6 -an out.mp4", None, 6, (640, 360), "setpts=PTS-STARTPTS"),
    # nothing in front of the first picture, where the line above has it held still
    ("ffmpeg -i a.mp4 -vf trim=4:6 -an -fps_mode vfr out.mp4", None, 6, (640, 360), "setpts=PTS-STARTPTS"),
    (f"ffmpeg -i a.mp4 -vf trim=4:6,{T} -af atrim=4:6,{AT} out.mp4", [("a.mp4", 0, 2, 4, 6)], 2, (640, 360), ""),
    (f"ffmpeg -i a.mp4 -vf trim=4:6,{T} out.mp4", [("a.mp4", 0, 2, 4, 6)], 12, (640, 360), "behind the picture"),
    ("ffmpeg -i a.mp4 -vf setpts=PTS/2 -af atempo=2 out.mp4", [("a.mp4", 0, 6, 0, 12)], 6, (640, 360), ""),
    ("ffmpeg -i a.mp4 -vf setpts=2*PTS out.mp4", [("a.mp4", 0, 24, 0, 12)], 24, (640, 360), "drift apart"),
    ("ffmpeg -i a.mp4 -vf reverse -af areverse out.mp4", [("a.mp4", 0, 12, 12, 0)], 12, (640, 360), ""),
    ("ffmpeg -i a.mp4 -i c.mp4 -filter_complex \"[0:v][0:a][1:v][1:a]concat=n=2:v=1:a=1[v][a]\" -map [v] -map [a] "
     "out.mp4", [("a.mp4", 0, 12, 0, 12), ("c.mp4", 12, 18, 0, 6)], 18, (640, 360), ""),
    ("ffmpeg -f concat -safe 0 -i both.txt -c copy out.mp4", [("a.mp4", 0, 12, 0, 12), ("c.mp4", 12, 18, 0, 6)], 18,
     (640, 360), ""),
    ("ffmpeg -ss 1 -i a.mp4 -t 3 p1.mp4 && ffmpeg -ss 3 -i c.mp4 -t 2 p2.mp4 && ffmpeg -f concat -i list.txt out.mp4",
     [("a.mp4", 0, 3, 1, 4), ("c.mp4", 3, 5, 3, 5)], 5, (640, 360), ""),
    ("ffmpeg -ss 3 -i a.mp4 -t 4 -c copy out.mp4", [("a.mp4", 0, 4, 3, 7)], 4, (640, 360), "key picture"),
    ("ffmpeg -i a.mp4 -vf scale=360:640,setsar=1 out.mp4", [("a.mp4", 0, 12, 0, 12)], 12, (360, 640), "squeezed"),
    ("ffmpeg -i a.mp4 -vf scale=360:640 out.mp4", [("a.mp4", 0, 12, 0, 12)], 12, (360, 640), "not square"),
    ("ffmpeg -i a.mp4 -vf crop=ih*9/16:ih,scale=360:640,setsar=1 out.mp4", [("a.mp4", 0, 12, 0, 12)], 12, (360, 640), ""),
    ("ffmpeg -i b.mp4 -vf scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:-1:-1 out.mp4",
     [("b.mp4", 0, 8, 0, 8)], 8, (640, 360), ""),
    ("ffmpeg -i a.mp4 -i b.mp4 -filter_complex \"[1:v]scale=90:160[s];[0:v][s]overlay=W-w-10:10\" out.mp4",
     [("a.mp4", 0, 12, 0, 12)], 12, (640, 360), "the sound of b.mp4 is not in it"),
    ("ffmpeg -i a.mp4 -i logo.png -filter_complex \"[1:v]colorchannelmixer=aa=0.5[l];[0:v][l]overlay=10:10\" out.mp4",
     [("a.mp4", 0, 12, 0, 12)], 12, (640, 360), ""),
    ("ffmpeg -i a.mp4 -i song.mp3 -filter_complex amix=inputs=2:duration=first -c:v copy out.mp4",
     [("a.mp4", 0, 12, 0, 12)], 12, (640, 360), "normalize=0"),
    ("ffmpeg -loop 1 -i logo.png -i a.mp4 -map 0:v -map 1:a out.mp4", None, None, (200, 100), "goes on for ever"),
    ("ffmpeg -i a.mp4 -i c.mp4 -filter_complex \"[0:v][1:v]xfade=duration=1:offset=11;[0:a][1:a]acrossfade=d=1\" out.mp4",
     None, 17, (640, 360), ""),
    ("ffmpeg -i a.mp4 -vf \"fps=10,scale=320:-1,split[x][y];[x]palettegen[p];[y][p]paletteuse\" out.gif",
     [("a.mp4", 0, 12, 0, 12)], 12, (320, 180), ""),
    ("ffmpeg -ss 00:00:03.5 -i a.mp4 -frames:v 1 out.png", [("a.mp4", 0, 0.04, 3.5, 3.5)], None, (640, 360), ""),
    ("ffmpeg -i turned.mp4 out.mp4", [("turned.mp4", 0, 4, 0, 4)], 4, (360, 640), ""),
    ("ffmpeg -i a.mp4 -vf \"select='between(t,1,1.99)+between(t,6,7.99)',setpts=N/FRAME_RATE/TB\" -an out.mp4",
     [("a.mp4", 0, 1, 1, 2), ("a.mp4", 1, 3, 6, 8)], 3, (640, 360), ""),
    ("ffmpeg -ss 20 -i a.mp4 out.mp4", [], 0, None, "nothing comes out"),
]
# commands that cannot be proven, and what has to be said about it
REFUSED = [
    ("ffmpeg -i a.mp4 -vf hflip,nosuch out.mp4", 1, "No such filter: 'nosuch'"),
    ("ffmpeg -i a.mp4 -vf crop=9000:9000 out.mp4", 1, "Invalid too big"),
    ("ffmpeg -i $IN out.mp4", 2, "$IN is not known here"),
    ("ffmpeg -i missing.mp4 out.mp4", 2, "missing.mp4"),
    ("ffmpeg -i a.mp4 -crf 18", 2, "writes nothing"),
    ("ffmpeg -i https://example.com/a.mp4 out.mp4", 2, "only files have doubles"),
    ("ffmpeg -i a.mp4 -vf movie=b.mp4 out.mp4", 2, "give it with -i"),
]

WRITES = [f"ffmpeg -i a.mp4 {rest}" for rest in (
    "-i a.mp4 -lavfi psnr=f=w.txt -f null -", "-i a.mp4 -lavfi psnr=w.txt -f null -", "-i a.mp4 -lavfi ssim=w.txt -f null -", "-vf vidstabdetect o.mp4",
    "-vf vidstabdetect=result=w.trf o.mp4", "-vf vmafmotion=w.txt o.mp4", "-vf vmafmotion=stats_file=w.txt o.mp4", "-vf signalstats,metadata=print:file=w.txt o.mp4",
    "-af ametadata=print:file=w.txt o.mp4", "-af firequalizer=dumpfile=w.txt o.mp4", "-vf colormap=save_lut=w.png o.mp4", "-progress w.txt o.mp4",
    "-vstats_file w.txt o.mp4", "-vstats o.mp4", "-report o.mp4", "-print_graphs_file w.txt o.mp4", "-mux_stats w.txt o.mp4",
    "-c:v libx264 -pass 1 -an -f null -", "-x264-params stats=w.log:pass=1 o.mp4", "-f tee 'w.mp4|o.mp4'", "-f segment -segment_list w.txt o_%d.mp4",
    "-f dash w.mpd")]

def make(folder):
    def film(name, long, fps, size, more=(), sound="stereo"):
        out = os.path.join(folder, name)
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                        f"testsrc2=s={size}:r={fps}:d={long}", "-f", "lavfi", "-i",
                        f"sine=300:d={long},aformat=channel_layouts={sound}", "-shortest", "-c:v", "libx264", "-preset",
                        "ultrafast", "-g", "48", "-sc_threshold", "0", "-pix_fmt", "yuv420p", *more, out], check=True)

    film("a.mp4", 12, "24", "640x360")
    film("b.mp4", 8, "30", "360x640")
    film("c.mp4", 6, "24", "640x360")
    film("flat.mp4", 4, "30", "640x360")
    quiet = ["ffmpeg", "-nostdin", "-v", "error", "-y"]
    subprocess.run([*quiet, "-display_rotation", "-90", "-i", "flat.mp4", "-c", "copy", "turned.mp4"], cwd=folder,
                   check=True)
    subprocess.run([*quiet, "-f", "lavfi", "-i", "color=red:s=200x100", "-frames:v", "1", "logo.png"], cwd=folder,
                   check=True)
    subprocess.run([*quiet, "-f", "lavfi", "-i", "sine=500:d=20", "song.mp3"], cwd=folder, check=True)
    for name, text in LISTS.items():
        with open(os.path.join(folder, name), "w") as f:
            f.write(text)


def wrong(case, said):
    _, seen, seconds, size, words = case
    out = []
    if seen is not None:
        got = [s for s in said["seen"] if "file" in s]
        if len(got) != len(seen):
            out.append(f"{len(got)} stretches, meant are {len(seen)}")
        for g, w in zip(got, seen):
            at = (g["file"], g["from"], g["to"], g.get("file_from", 0), g.get("file_to", 0))
            if at[0] != w[0] or any(abs(x - y) > 0.13 for x, y in zip(at[1:], w[1:])):
                out.append(f"seen is {at}, meant is {w}")
    if seconds is not None and abs(said["seconds"] - seconds) > 0.13:
        out.append(f"{said['seconds']} s, meant are {seconds}")
    if size and (said["width"], said["height"]) != size:
        out.append(f"{said['width']}x{said['height']}, meant is {size}")
    mind = " | ".join(said["mind"])
    if words == "" and mind or words and words not in mind:
        out.append(f"pointed out is {mind!r}, meant is {words!r}")
    return out


def real(folder, n, line, said):
    """The command as it stands, in a folder of its own."""
    own = tempfile.mkdtemp(dir=folder)
    for name in os.listdir(folder):
        if os.path.isfile(os.path.join(folder, name)):
            os.symlink(os.path.join(folder, name), os.path.join(own, name))
    if not said["ends"] or not said["pictures"]:
        return []
    line = line.replace("ffmpeg ", "ffmpeg -nostdin -v error -y ")
    r = subprocess.run(["bash", "-c", line], cwd=own, capture_output=True, text=True, timeout=120)
    if r.returncode:
        return [f"for real it fails: {r.stderr[-200:]}"]
    out = os.path.join(own, shlex.split(line)[-1])
    ask = ["ffprobe", "-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries",
           "stream=nb_read_frames,width,height:format=duration", "-of", "json", out]
    d = json.loads(subprocess.run(ask, capture_output=True, text=True).stdout)
    s = d["streams"][0]
    bad = []
    if abs(int(s["nb_read_frames"]) - said["pictures"]) > 1:
        bad.append(f"for real there are {s['nb_read_frames']} pictures, prove said {said['pictures']}")
    if (s["width"], s["height"]) != (said["width"], said["height"]) and "turned" not in line:
        bad.append(f"for real it is {s['width']}x{s['height']}")
    if "duration" in d["format"] and abs(float(d["format"]["duration"]) - said["seconds"]) > 0.12:
        bad.append(f"for real it is {d['format']['duration']} s, prove said {said['seconds']}")
    return bad


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--program", required=True)
    ap.add_argument("--real", action="store_true", help="run every command as it stands as well")
    ap.add_argument("--jobs", type=int, default=2)
    a = ap.parse_args()
    program = os.path.abspath(a.program)

    def prove(folder, line, *more):
        return subprocess.run([program, "prove", *more, line], cwd=folder, capture_output=True, text=True, timeout=120)

    with tempfile.TemporaryDirectory() as folder:
        make(folder)

        def one(i):
            line = CASES[i][0]
            r = prove(folder, line, "--json")
            try:
                said = json.loads(r.stdout)["outputs"][-1]
                bad = [said["error"]] if "error" in said else wrong(CASES[i], said)
                return bad + (real(folder, i, line, said) if a.real and "error" not in said else [])
            except (ValueError, KeyError, IndexError) as e:
                return [f"{e!r}: {(r.stdout + r.stderr)[-300:]}"]

        bad = 0
        with futures.ThreadPoolExecutor(a.jobs) as pool:
            for i, why in enumerate(pool.map(one, range(len(CASES)))):
                if why:
                    bad += 1
                    print(CASES[i][0] + "\n   " + "\n   ".join(why), flush=True)
        for line, code, words in REFUSED:
            r = prove(folder, line)
            if r.returncode != code or words not in r.stdout + r.stderr:
                bad += 1
                print(f"{line}\n   exit {r.returncode}, meant is {code} with {words!r}: {(r.stdout + r.stderr)[:300]}")
        # every way FFmpeg has to write a file beside its output: a proof uses none of them
        before = sorted(os.listdir(folder))
        for line in WRITES:
            prove(folder, line)
            made = sorted(set(os.listdir(folder)) - set(before))
            if made:
                bad += 1
                print(f"{line}\n   wrote {', '.join(made)}")
                for f in made:
                    os.remove(os.path.join(folder, f))
        left = [n for n in os.listdir(folder) if n.startswith(("out", "p1", "p2"))]
        if left:
            bad += 1
            print(f"prove left files behind: {left}")
        n = len(CASES) + len(REFUSED) + len(WRITES)
        print(f"{n - bad} of {n} commands are told as they are" + (", also against the real run" if a.real else ""))
        return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
