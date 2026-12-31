#!/usr/bin/env python3
"""The graders of the benchmark let through what is right, and nothing that only looks like it from outside.

    python3 tests/graders.py [--only resize]

Every request of benchmarks/tasks.py is answered three ways: as its own reference does it (accepted), with the input as
it was (refused), and with a stand-in of the right length, size and format that shows and plays something else (refused).
"""
import argparse
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks"))
import tasks  # noqa: E402

BLACK, QUIET = "color=black:s={}:r={}:d={}", "anullsrc=r=48000:cl=stereo:d={}"


def av(size, seconds, rate=25, *more):
    return ["-f", "lavfi", "-i", BLACK.format(size, rate, seconds), "-f", "lavfi", "-i", QUIET.format(seconds), "-pix_fmt", "yuv420p", *more]


def alone(size, seconds, *more):
    return ["-f", "lavfi", "-i", BLACK.format(size, 25, seconds), "-pix_fmt", "yuv420p", *more]


# what passed for the work before (#1023), and the right picture with the wrong sound
WRONG = {
    "cut": [["-ss", "2", "-i", "ramp.mp4", "-t", "4", "-af", "volume=0"]],
    "resize": [alone("1280x720", 8), ["-i", "clip.mp4", "-vf", "scale=1280:720", "-an"], ["-i", "clip.mp4", "-vf", "scale=1280:720", "-af", "volume=0"]],
    "vertical": [alone("360x640", 8), av("1080x1920", 8)],
    "mute": [alone("640x360", 8)],
    "fade": [["-f", "lavfi", "-i", "color=gray:s=640x360:r=25:d=8", "-i", "clip.mp4", "-map", "0:v", "-map", "1:a", "-vf", "fade=in:d=1,fade=out:st=7:d=1"]],
    "join": [["-i", "a.mp4", "-i", "b.mp4", "-filter_complex", "[0:v][0:a][1:v][0:a]concat=n=2:v=1:a=1[v][b];[b]apad[a]", "-map", "[v]", "-map", "[a]", "-t", "7"]],
    "captions": [["-i", "flat.mp4", "-vf", "drawbox=x=300:y=300:w=40:h=12:color=white:t=fill:enable='between(t,1,4)'"],
                 ["-i", "flat.mp4", "-vf", "drawbox=x=300:y=300:w=40:h=12:color=white:t=fill:enable='between(t,1,4)+between(t,5,5.5)'"]],
    "loudness": [["-f", "lavfi", "-i", BLACK.format("640x360", 25, 8), "-i", "quiet.mp4", "-map", "0:v", "-map", "1:a", "-af", "loudnorm=I=-14:TP=-1:LRA=11"]],
    "reel": [alone("720x1280", 15), av("1080x1920", 15)],
    "silence": [["-i", "talk.mp4", "-t", "12"], ["-i", "talk.mp4", "-t", "15"]],
    "speed": [av("640x360", 4), ["-i", "clip.mp4", "-t", "4"]],
    "rotate": [["-i", "halves.mp4", "-vf", "transpose=cclock"], ["-i", "halves.mp4", "-vf", "transpose=clock", "-af", "volume=0"]],
    "extract_audio": [["-f", "lavfi", "-i", QUIET.format(8.04), "-c:a", "libmp3lame"]],
    "gif": [alone("320x180", 3)[:-2]],
    "thumbnail": [["-ss", "1", "-i", "ramp.mp4", "-frames:v", "1"]],
    "last5": [["-i", "ramp.mp4", "-t", "5"]],
    "square": [alone("360x360", 8), ["-i", "clip.mp4", "-vf", "crop=360:360:0:0"]],
    "louder": [["-f", "lavfi", "-i", BLACK.format("640x360", 25, 8), "-i", "clip.mp4", "-map", "0:v", "-map", "1:a", "-af", "volume=6dB"]],
    "grayscale": [alone("640x360", 8), av("640x360", 8)],
    "replace_audio": [["-f", "lavfi", "-i", BLACK.format("640x360", 25, 8), "-i", "music.wav"]],
    "webm": [alone("640x360", 8, "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8")],
    "fps24": [av("640x360", 8, 24)],
    "letterbox": [["-i", "tall.mp4", "-vf", "scale=-2:1080,pad=1920:1080:(ow-iw)/2:0:black,setsar=1", "-preset", "ultrafast", "-an"]],
    "size_limit": [av("640x360", 10)],
}


def graded(task, folder, args):
    out = folder / task["output"]
    out.unlink(missing_ok=True)
    subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-y", *args, str(out)], cwd=folder, check=True)
    return tasks.grade(task, folder)


def one(task):
    said = []
    with tempfile.TemporaryDirectory(prefix="graders-") as at:
        at = Path(at)
        tasks.make_fixtures(task["inputs"], at)
        ok, why = graded(task, at, task["reference"])
        if not ok:
            said.append(f"the reference is refused: {why}")
        same = {"mp3": ["-vn"], "gif": ["-t", "8"], "jpg": ["-frames:v", "1"]}.get(task["output"].rsplit(".", 1)[1], [])
        for args in [["-i", task["inputs"][0], *same], *WRONG[task["id"]]]:
            if args[1] == "clip.mp4" and task["id"] in ("extract_audio", "webm"):
                continue  # there the input in another format is the answer
            ok, why = graded(task, at, args)
            if ok:
                said.append(f"accepted: ffmpeg {' '.join(args)}\n      {why}")
    return task["id"], said


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--only", choices=sorted(tasks.BY_ID))
    ap.add_argument("--jobs", type=int, default=3)
    a = ap.parse_args()
    assert set(WRONG) == set(tasks.BY_ID), set(WRONG) ^ set(tasks.BY_ID)
    todo = [t for t in tasks.TASKS if not a.only or a.only == t["id"]]
    with ThreadPoolExecutor(a.jobs) as pool:
        rows = list(pool.map(one, todo))
    for name, said in rows:
        print(f"{'WRONG' if said else 'ok   '} {name}", *said, sep="\n      " if said else "")
    print(f"{sum(not s for _, s in rows)} of {len(rows)} graders tell right from wrong")
    return any(s for _, s in rows)


if __name__ == "__main__":
    sys.exit(main())
