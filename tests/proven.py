#!/usr/bin/env python3
"""Wishes thrown together at random, each edit proven on doubles against what the wishes say.

    python3 tests/proven.py --program target/release/ffmpeg-skill [--count 40] [--seed 1] [--only 17]

`prove` runs the call on films whose pictures say which picture they are, and tells which second of which file
is seen and heard when. Here the same is worked out from the wishes alone; both have to agree to a picture and
a half. A set that fails is made smaller until nothing can be left out."""
import argparse
import concurrent.futures as futures
import json
import os
import random
import subprocess
import sys
import tempfile

# name: seconds, pictures a second, size, sound, what else ffmpeg is told
SOURCES = {
    "a.mp4": (12, "24", "640x360", "stereo", []),
    "b.mp4": (8, "30", "360x640", "mono", []),
    "c.mov": (10, "30000/1001", "480x480", "stereo", []),
    "d.mkv": (6, "25", "640x480", None, []),
    "e.mp4": (9, "60", "426x240", "mono", ["-ar", "44100"]),
}


def make(folder):
    for name, (long, fps, size, sound, more) in SOURCES.items():
        cmd = ["ffmpeg", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", f"testsrc2=s={size}:r={fps}:d={long}"]
        if sound:
            cmd += ["-f", "lavfi", "-i", f"sine=300:d={long},aformat=channel_layouts={sound}", "-shortest"]
        subprocess.run([*cmd, "-c:v", "libx264", "-preset", "ultrafast", "-g", "48", "-pix_fmt", "yuv420p", *more,
                        os.path.join(folder, name)], check=True)


def wishes(rnd):
    """A list of (kind, words, what is meant)."""
    names = rnd.sample(sorted(SOURCES), rnd.choice([1, 1, 1, 2, 2, 3]))
    out = []
    for n in names:
        long = SOURCES[n][0]
        if len(names) > 1 and rnd.random() < 0.5:
            a = round(rnd.uniform(0, long - 2.5), 1)
            b = round(rnd.uniform(a + 1.2, long), 1)
            out.append(("input", [f"{n}@{a:g}-{b:g}"], (n, a, b)))
        else:
            out.append(("input", [n], (n, 0, long)))
    long = SOURCES[names[0]][0]
    if len(names) == 1:
        how = rnd.choice(["none", "from-to", "only", "cut", "first", "last"])
        a = round(rnd.uniform(0.5, long / 2), 1)
        b = round(rnd.uniform(a + 1, long - 0.5), 1)
        if how == "from-to":
            out.append(("time", ["--from", f"{a:g}", "--to", f"{b:g}"], [(a, b)]))
        elif how == "only":
            c = round(rnd.uniform(0.2, long - 2), 1)
            out.append(("time", ["--only", f"{a:g}-{b:g},{c:g}-{c + 1.5:g}"], [(a, b), (c, c + 1.5)]))
        elif how == "cut":
            out.append(("time", ["--cut", f"{a:g}-{b:g}"], [(0, a), (b, long)]))
        elif how == "first":
            out.append(("time", ["--first", f"{b:g}"], [(0, b)]))
        elif how == "last":
            out.append(("time", ["--last", f"{b:g}"], [(long - b, long)]))
    if rnd.random() < 0.4:
        v = rnd.choice([2, 0.5, 1.25, 1.5, 4])
        out.append(("speed", ["--speed", f"{v:g}"], v))
    if rnd.random() < 0.5:
        shape = rnd.choice(["9:16", "1:1", "16:9", "4:5"])
        out.append(("frame", ["--frame", shape, rnd.choice(["--center", "--bars", "--fit=stretch"])], shape))
    if rnd.random() < 0.25:
        out.append(("fps", ["--fps", rnd.choice(["24", "30", "25"])], None))
    if rnd.random() < 0.2:
        out.append(("flip", ["--flip", rnd.choice("hv")], None))
    if rnd.random() < 0.2:
        out.append(("rotate", ["--rotate", rnd.choice(["90", "180", "270"])], None))
    if rnd.random() < 0.1:
        out.append(("mute", ["--mute"], None))
    if rnd.random() < 0.2:
        out.append(("looks", ["--contrast", "+10%", "--saturation", "-20%"], None))
    return out


def meant(ws):
    """(file, from, to) one after the other, and how fast."""
    kinds = {}
    for kind, _, what in ws:
        kinds.setdefault(kind, []).append(what)
    pieces = [list(p) for p in kinds.get("input", [])]
    if "time" in kinds:
        pieces = [[pieces[0][0], a, b] for a, b in kinds["time"][0]]
    # what begins inside the one before it, or right behind it, goes on with it
    joined = []
    for p in pieces:
        if joined and joined[-1][0] == p[0] and joined[-1][1] <= p[1] < joined[-1][2] + 0.02:
            joined[-1][2] = max(joined[-1][2], p[2])
        else:
            joined.append(p)
    return joined, kinds.get("speed", [1])[0], "mute" in kinds


def call(program, folder, ws):
    words = [w for kind, ws_, _ in ws for w in ws_ if kind == "input"]
    words += ["-o", "out.mp4"] + [w for kind, ws_, _ in ws for w in ws_ if kind != "input"]
    cmd = " ".join(["ffmpeg-skill", "edit", *words, "--preset", "ultrafast"])
    r = subprocess.run([program, "prove", "--json", cmd], cwd=folder, capture_output=True, text=True, timeout=300)
    try:
        return cmd, json.loads(r.stdout)["outputs"][0]
    except (ValueError, KeyError, IndexError):
        return cmd, {"error": (r.stdout + r.stderr)[-300:]}


def wrong(ws, said):
    if "error" in said:
        return [f"refused: {said['error']}"]
    pieces, speed, mute = meant(ws)
    out, at = [], 0.0
    seen = [s for s in said["seen"] if "file" in s]
    if len(seen) != len(said["seen"]):
        out.append("something is seen that is no source")
    if len(seen) != len(pieces):
        out.append(f"{len(seen)} stretches are seen, {len(pieces)} are meant")
    slack = max(1.6 / 24, 1.6 / 24 * speed)
    for i, (name, a, b) in enumerate(pieces):
        long = (b - a) / speed
        for what, all_ in (("seen", seen), ("heard", None)):
            if what == "heard":
                if mute or not SOURCES[name][3]:
                    continue
                near = [h for h in said["heard"] or [] if h.get("file") == name and abs(h["from"] - at) < 0.3]
                got = near[0] if near else None
            else:
                got = all_[i] if i < len(all_) else None
            if not got:
                out.append(f"{name} {a:g}-{b:g} is not {what}")
                continue
            # the ends of a sound are heard to a tenth of a second
            edge = slack + 0.1 * (max(speed, 1) if what == "heard" else 1)
            want = {"from": (at, 0.09), "to": (at + long, 0.16), "file_from": (a, edge), "file_to": (b, edge)}
            if got.get("file") != name:
                out.append(f"{what}: {got.get('file')} instead of {name}")
            for k, (v, near) in want.items():
                if abs(got[k] - v) > near:
                    out.append(f"{what} {name}: {k} is {got[k]:.2f}, meant is {v:.2f}")
        at += long
    late = said.get("sound_behind_picture")
    # half as fast, a picture stands twice as long, and so far may the sound be off
    if late is not None and abs(late) > 0.03 + 0.05 / min(speed, 1):
        out.append(f"the sound is {late:.3f} s behind")
    return out


def smaller(program, folder, ws):
    """Leave out what is not needed for it to fail."""
    i = 0
    while i < len(ws):
        fewer = ws[:i] + ws[i + 1:]
        if any(w[0] == "input" for w in fewer) and not (ws[i][0] == "input" and any(w[0] == "time" for w in ws)):
            _, said = call(program, folder, fewer)
            if wrong(fewer, said):
                ws = fewer
                continue
        i += 1
    return ws


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--program", required=True)
    ap.add_argument("--count", type=int, default=40)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--only", type=int, help="this one set again, with everything it says")
    ap.add_argument("--jobs", type=int, default=2)
    a = ap.parse_args()
    program = os.path.abspath(a.program)
    with tempfile.TemporaryDirectory() as folder:
        make(folder)
        seeds = [a.only] if a.only is not None else range(a.seed, a.seed + a.count)
        sets = {s: wishes(random.Random(s)) for s in seeds}

        def one(s):
            cmd, said = call(program, folder, sets[s])
            return s, cmd, said, wrong(sets[s], said)

        bad = 0
        with futures.ThreadPoolExecutor(a.jobs) as pool:
            for s, cmd, said, why in pool.map(one, sets):
                if a.only is not None:
                    print(json.dumps(said, indent=1))
                if why:
                    bad += 1
                    least = smaller(program, folder, sets[s])
                    cmd, said = call(program, folder, least)
                    print(f"{s}: {cmd}\n   " + "\n   ".join(wrong(least, said)), flush=True)
        print(f"{len(sets) - bad} of {len(sets)} sets of wishes come out as they are meant")
        return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
