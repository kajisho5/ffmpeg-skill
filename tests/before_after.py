#!/usr/bin/env python3
"""Run every tool as it was before a change and as it is now, and say whose output came out different.

tests/sweep.py compares what the tools said and deletes what they wrote, so a change that moves the
picture or the sound of a tool nobody meant to touch leaves its rows equal. This compares what they
made: each output decoded, frame by frame and block by block, and its streams as ffprobe reads them.

    python3 tests/before_after.py                    # every tool, two and a half minutes on two cores
    python3 tests/before_after.py --expect fit,pad   # these two were meant to change, and nothing else
    python3 tests/before_after.py --expect none      # a refactor: nothing may change
    python3 tests/before_after.py --only fit,crop --clip report.mov
    python3 tests/before_after.py --call 'fit.py {clip} --aspect 9:16 --fit crop --width 540'

"Before" is scripts/ and templates/ where the branch left origin/main (--base REF for another commit);
"now" is the working tree, committed or not. Both get the same inputs, made from the first three
seconds of a clip in demos/footage (--clip FILE: that one, whole). The calls are tests/sweep.py's, one
for each tool that takes one file, and the ones in CALLS here. They go the ways most used, not through
every option: --call (as often as needed) runs the one a change is about, with the same {placeholders}.
A file named in it is copied first, and an output is given by its name alone.

A row is a call whose output, or whose result document, differs. Both outputs are kept, and for a
picture a sheet is written: three frames before, the same three now, and what is not the same in them,
brightened. Open it and look: no row can say which of the two is right. Exit 1 with --expect: a tool
it does not name differs (batch, render and verify run others, and may differ with them), or one it
names does not.
"""
import argparse
import concurrent.futures
import io
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sweep  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
FOOTAGE = ROOT / "demos" / "footage" / "ai_talk_en.mp4"
SECONDS = 3
# Beside sweep.py's one call a tool: the tools it leaves to be run by hand (its BY_HAND: they take several
# files, a project, or none), and the everyday calls of SKILL.md's table that go another way through the code.
CALLS = {
    "background": (["--duration", "1", "--width", "320", "--height", "240", "--gradient", "0x203040:0xc08050"], ".mp4"),
    "batch": (["{folder}", "--recipe", "{recipe}"], None),
    "broll": (["{clip}", "--insert", "{other}", "--at", "0.5", "--end", "{mid}"], ".mp4"),
    "grid": (["{clip}", "{other}", "--cols", "2", "--rows", "1"], ".mp4"),
    "insert": (["{still}", "--duration", "1", "--width", "320", "--height", "240", "--zoom", "in"], ".mp4"),
    "join": (["{clip}", "{other}", "--transition", "fade", "--duration", "0.5"], ".mp4"),
    "multicam": (["{clip}", "{other}", "--switch", "0-1:0,1-2:1"], ".mp4"),
    "render": (["{clip}", "--template", "reels", "--cues", "{cues}"], ".mp4"),
    "report": (["--before", "{clip}", "--after", "{other}", "--platform", "youtube"], ".html"),
    "sequence": (["--dir", "{frames}", "--pattern", "frame_%03d.png", "--start-number", "1", "--fps", "12"], ".mp4"),
    "sync": (["{clip}", "{sound}", "--replace-audio"], ".mp4"),
    "audio --duck": (["{clip}", "--music", "{sound}", "--duck", "--fade-out", "0.5"], ".mp4"),
    "audio --mute": (["{clip}", "--mute"], ".mp4"),
    "caption --karaoke": (["{clip}", "--text", "{cues}", "--animate", "pop", "--karaoke"], ".mp4"),
    "caption --mode mux": (["{clip}", "--text", "{cues}", "--mode", "mux"], ".mp4"),
    "cut --segments": (["{clip}", "--segments", "0-0.8,1.2-2"], ".mp4"),
    "export reels": (["{clip}", "--preset", "reels", "--fit", "crop", "--duration", "2"], ".mp4"),
    "fit --fade-in": (["{clip}", "--fade-in", "0.5", "--fade-out", "0.5"], ".mp4"),
    "fit --fit blur": (["{clip}", "--aspect", "9:16", "--width", "360", "--fit", "blur"], ".mp4"),
    "fit --fit crop": (["{clip}", "--aspect", "9:16", "--width", "360", "--fit", "crop"], ".mp4"),
    "fit --fit pad": (["{clip}", "--aspect", "9:16", "--width", "360", "--fit", "pad"], ".mp4"),
    "graphics lower-third": (["{clip}", "--template", "lower-third", "--name", "Sweep", "--start", "0", "--end", "{mid}"], ".mp4"),
    "overlay --text": (["{clip}", "--text", "Sweep 見本", "--position", "bottom"], ".mp4"),
    "overlay --video": (["{clip}", "--video", "{other}", "--position", "bottom-right", "--scale", "240"], ".mp4"),
}
RUN_OTHERS = {"batch", "render", "verify"}  # a tool meant to change shows in these too
PICTURE = {".mp4", ".mov", ".mkv", ".webm", ".m4a", ".wav", ".png", ".jpg", ".gif"}
# of a stream, what a player or the next tool goes by
FACTS = ("codec_name", "profile", "codec_tag_string", "width", "height", "pix_fmt", "sample_aspect_ratio", "field_order",
         "color_range", "color_space", "color_transfer", "color_primaries", "chroma_location", "avg_frame_rate",
         "start_time", "duration", "nb_frames", "sample_rate", "channels", "channel_layout")
# how, when and how fast it was made: another command that makes the same thing is not a difference
UNSAID = {"commands", "mtime_ns", "wall_seconds", "item_seconds_total"}


def git(*args, **kw):
    return subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True, check=True, **kw).stdout


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-y", "-v", "error", *map(str, args)], check=True)


def checkout(base, dest):
    """scripts/ and templates/ of a commit, in a folder of their own."""
    with zipfile.ZipFile(io.BytesIO(git("archive", "--format=zip", base, "scripts", "templates", "package.json"))) as tree:
        tree.extractall(dest)
    return dest


def inputs(clip, work):
    """What the calls take, made once for both sides."""
    made = {name: str(work / name) for name in ("clip.mp4", "other.mp4", "sound.wav", "frames", "folder", "recipe.json")}
    made = {name.split(".")[0]: path for name, path in made.items()}
    if clip:
        made["clip"] = str(Path(clip).resolve())
    else:
        ffmpeg("-i", FOOTAGE, "-t", SECONDS, "-c", "copy", made["clip"])
    made.update({k: v for k, v in sweep.facts_for(made["clip"], str(work)).items() if k != "work"})
    # a second camera and a recorder of the same scene: another size, and they started half a second later
    # (a clip without picture or without sound has none to give: those of demos/footage then)
    kinds = " ".join(streams(made["clip"]))
    scene = made["clip"] if "(video)" in kinds and "(audio)" in kinds else FOOTAGE
    ffmpeg("-ss", "0.5", "-i", scene, "-t", SECONDS, "-vf", "scale=640:360,setsar=1", "-c:v", "libx264", "-preset", "veryfast",
           "-pix_fmt", "yuv420p", "-c:a", "aac", made["other"])
    ffmpeg("-ss", "0.5", "-i", scene, "-t", SECONDS, "-vn", made["sound"])
    for folder in ("frames", "folder"):
        os.mkdir(made[folder])
    ffmpeg("-i", made["other"], "-frames:v", "12", made["frames"] + "/frame_%03d.png")
    shutil.copy(made["other"], made["folder"])
    Path(made["recipe"]).write_text(json.dumps({"glob": "*.mp4", "output_dir": "{work}", "steps": [
        ["fit.py", "{in}", "--aspect", "1:1", "--width", "240", "-o", "{out}"]]}), encoding="utf-8")
    return made


def call(tree, folder, tool, args, ext, facts, typed=False):
    """One call in a folder of its own, where alone it may write: its result document and the files it left there.
    None when this side has no such tool. `typed`: a --call, whose files are the person's: the tool gets copies."""
    script = tree / "scripts" / f"{tool}.py"
    if not script.exists():
        return None
    folder.mkdir(parents=True)
    recipe, copied = folder.with_suffix(".json"), {}

    def filled(m):
        if m[1] == "recipe":  # (the folder batch.py writes to is named in it)
            recipe.write_text(Path(facts["recipe"]).read_text(encoding="utf-8").replace("{work}", folder.as_posix()), encoding="utf-8")
            return str(recipe)
        return str(folder) if m[1] == "work" else str(facts.get(m[1], m[0]))

    def own(arg):
        flag, eq, value = arg.partition("=") if arg[:2] == "--" else ("", "", arg)
        if not value or not Path(value).is_file():
            return arg
        name = Path(value).name if Path(value).name not in copied else f"{len(copied)}_{Path(value).name}"
        shutil.copy(value, folder / name)
        copied[name] = Path(value).read_bytes()
        return flag + eq + name
    given = [re.sub(r"\{(\w+)\}", filled, own(a) if typed else a) for a in args]
    if ext and not any(a.split("=")[0] in ("-o", "--output") for a in given):
        given += ["-o", str(folder / f"out{ext}")]
    # (what batch.py tells its steps: an output anywhere else is refused)
    env = {**os.environ, "_FFMPEG_SKILL_WRITE_ROOTS": json.dumps([[str(folder)]])}
    doc, proc = sweep.run_json([sys.executable, str(script), *given, "--overwrite", "--json"], cwd=folder, env=env)
    if doc is None:
        doc = {"status": "no document", "exit": proc.returncode, "error": {"message": (proc.stderr or proc.stdout).strip()[-300:]}}
    places = {str(folder): "<out>", folder.as_posix(): "<out>", recipe.name: "<recipe>",
              **{str(tree / part): f"<{part}>" for part in ("scripts", "templates")}}
    files = {p.relative_to(folder).as_posix(): p for p in sorted(folder.rglob("*"))
             if p.is_file() and not p.name.startswith(".") and p.read_bytes() != copied.get(p.name)}  # (a dot file is batch.py's cache)
    return {"doc": plain(doc, places), "files": files, "places": places}


def plain(value, places):
    """A document without the names of this side's folders."""
    if isinstance(value, dict):
        # (`seconds` beside `ok` is how long a step of verify.py or batch.py ran; elsewhere it is a measurement)
        return {k: plain(v, places) for k, v in value.items() if k not in UNSAID and not (k == "seconds" and "ok" in value)}
    if isinstance(value, list):
        return [plain(v, places) for v in value]
    if isinstance(value, str):
        for path, name in places.items():
            value = value.replace(path, name)
    return value


def differing(a, b, at=""):
    """The leaves two documents do not share: ["key.key: before -> now"]."""
    if isinstance(a, dict) and isinstance(b, dict):
        return [d for k in dict.fromkeys([*a, *b]) for d in differing(a.get(k, "(no such key)"), b.get(k, "(no such key)"), f"{at}.{k}" if at else str(k))]
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        return [d for i, (x, y) in enumerate(zip(a, b)) for d in differing(x, y, f"{at}[{i}]")]
    return [] if a == b else [f"{at}: {json.dumps(a)[:70]} -> {json.dumps(b)[:70]}"]


def streams(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_streams", "-show_chapters", "-show_format", "-of", "json", str(path)],
                         capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
    doc = json.loads(out or "{}")
    found = {"format": {"tags": (doc.get("format") or {}).get("tags")}, "chapters": doc.get("chapters")}
    for s in doc.get("streams") or []:
        found[f"stream {s.get('index')} ({s.get('codec_type')})"] = {
            **{k: s.get(k) for k in FACTS}, "tags": s.get("tags"), "disposition": s.get("disposition"),
            "side_data": s.get("side_data_list")}
    return found


def blocks(path):
    """({stream: [(seconds, hash)]}, why ffmpeg could not decode it or ""): every decoded frame of picture and block of
    sound, and every packet of subtitles."""
    proc = subprocess.run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:v?", "-map", "0:a?", "-map", "0:s?", "-c:s", "copy",
                           "-fps_mode", "passthrough", "-f", "framemd5", "-"],
                          capture_output=True, text=True, encoding="utf-8", errors="replace")
    base, kind, rows, seen = {}, {}, {}, {}
    for line in proc.stdout.splitlines():
        head, _, rest = line.partition(": ")
        if head.startswith("#tb "):
            base[head[4:]] = int(rest.split("/")[0]) / int(rest.split("/")[1])
        elif head.startswith("#media_type "):
            seen[rest] = seen.get(rest, 0) + 1
            kind[head[12:]] = {"video": "picture", "audio": "sound"}.get(rest, rest) + (f" {seen[rest]}" if seen[rest] > 1 else "")
        elif line and line[0] != "#":
            cells = [c.strip() for c in line.split(",")]
            rows.setdefault(kind.get(cells[0], cells[0]), []).append((round(int(cells[2]) * base.get(cells[0], 1), 4), cells[-1]))
    return rows, (proc.stderr.strip().splitlines() or [f"exit {proc.returncode}"])[-1] if proc.returncode else ""


def compared(a, b):
    """(what differs between two files, [frames of the picture that do and are in both])."""
    if a.read_bytes() == b.read_bytes():
        return [], []
    (before, lost), (now, gone), frames = blocks(a), blocks(b), []
    said = [f"ffmpeg cannot decode it {side}: {why[:160]}" for side, why in (("before", lost), ("now", gone)) if why]
    for name in dict.fromkeys([*before, *now]):
        x, y = before.get(name, []), now.get(name, [])
        longer, shorter = max(len(x), len(y)), min(len(x), len(y))
        off = [i for i in range(longer) if i >= shorter or x[i] != y[i]]
        if off:
            said.append(f"{name} differs from {(x if off[0] < len(x) else y)[off[0]][0]:.2f} s, {len(off)} of {longer}"
                        + (f" ({len(x)} before, {len(y)} now)" if len(x) != len(y) else ""))
            if name == "picture" and shorter:
                frames = [i for i in off if i < shorter] or [shorter - 1]
    said += differing(streams(a), streams(b))
    return said or ["the file differs, what it plays and its streams do not"], frames


def sheet(a, b, frames, dest):
    """Three frames of the file before, the same of the file now, and the difference of the two, brightened."""
    picks = sorted({frames[0], frames[len(frames) // 2], frames[-1]})
    cell = "scale=480:270:force_original_aspect_ratio=decrease,pad=480:270:(ow-iw)/2:(oh-ih)/2:color=0x505050,setsar=1,format=gbrp"
    row = f"select='{'+'.join(f'eq(n,{n})' for n in picks)}',setpts=N,{cell},tile={len(picks)}x1:padding=6:color=white"
    ffmpeg("-i", a, "-i", b, "-filter_complex",
           f"[0:v:0]{row},split[a][a2];[1:v:0]{row},split[b][b2];[a2][b2]blend=all_mode=difference,lutrgb=r=val*6:g=val*6:b=val*6[d];"
           "[a]pad=iw:ih+6:0:0:color=white[a1];[b]pad=iw:ih+6:0:0:color=white[b1];[a1][b1][d]vstack=inputs=3", "-frames:v", "1", "-update", "1", dest)
    return dest


def judge(label, before, now, writes, out):
    """The row of one call: (label, what differs or [], why nothing was compared or "")."""
    if before is None or now is None:
        return label, [f"there is no such tool {'before' if now else 'now'}"], ""
    said = [f"says {d}" for d in differing(before["doc"], now["doc"])]
    made = []
    for name in dict.fromkeys([*before["files"], *now["files"]]):
        a, b = before["files"].get(name), now["files"].get(name)
        if not a or not b:
            made.append(f"{name}: written only {'before' if a else 'now'}")
            continue
        if a.suffix.lower() in PICTURE:
            what, frames = compared(a, b)
        else:
            text = [plain(p.read_text(encoding="utf-8", errors="replace"), side["places"]) for p, side in ((a, before), (b, now))]
            what, frames = ["the text differs"] if text[0] != text[1] else [], []
        if what:
            kept = [out / f"{re.sub(r'[^A-Za-z0-9]+', '_', label)}_{a.stem}_{side}{a.suffix}" for side in ("before", "now")]
            for path, copy in zip((a, b), kept):
                shutil.copy(path, copy)
            made += [f"{name}: {w}" for w in what] + [f"kept: {kept[0]} and {kept[1].name}"]
            if frames:
                made.append(f"look: {sheet(*kept, frames, kept[0].with_name(kept[0].stem.removesuffix('_before') + '_sheet.png'))}")
    note = ""
    if writes and not now["files"] and not made + said:
        why = ((now["doc"].get("error") or {}).get("message") or "no message").strip().splitlines()[-1]
        note = f"writes nothing on either side: {why[:200]}"
    return label, made + said, note


def one_core(cores=iter(range(1 << 30))):
    """Keep this thread, and all it starts, on one core: x264 on several threads gave multicam.py's picture
    other bytes in 6 of 30 runs of the same code, on one in none, and two calls at a time take no longer."""
    if hasattr(os, "sched_setaffinity"):  # (Linux)
        mine = sorted(os.sched_getaffinity(0))
        os.sched_setaffinity(0, {mine[next(cores) % len(mine)]})


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--base", help="the commit to compare with (default: where this branch left origin/main)")
    ap.add_argument("--expect", metavar="TOOLS", help="the tools meant to change, with commas between, or none")
    ap.add_argument("--only", metavar="TOOLS", help="run these tools' calls alone")
    ap.add_argument("--call", action="append", default=[], metavar="'TOOL.py ARGS'", help="run this call (alone, without --only)")
    ap.add_argument("--clip", help="the clip to use, whole (default: three seconds of demos/footage/ai_talk_en.mp4)")
    ap.add_argument("--out", help="folder for the sheets and the outputs that differ (default: a new one in the temporary folder)")
    args = ap.parse_args(argv)
    calls = {t: (t.split()[0], ["{clip}", *a], ext) for t, (a, ext) in sweep.TABLE.items()}
    calls.update({t: (t.split()[0], a, ext) for t, (a, ext) in CALLS.items()})
    if args.only or args.call:
        wanted = {t.strip().removesuffix(".py") for t in (args.only or "").split(",") if t.strip()}
        unknown = wanted - {c[0] for c in calls.values()}
        if unknown:
            sys.exit(f"no call for {', '.join(sorted(unknown))}; there is one for: {', '.join(sorted({c[0] for c in calls.values()}))}")
        calls = {t: c for t, c in calls.items() if c[0] in wanted}
    for text in args.call:
        name, *rest = shlex.split(text)
        tool = Path(name).stem
        if not (ROOT / "scripts" / f"{tool}.py").exists():
            sys.exit(f"--call: there is no scripts/{tool}.py")
        for value in (a.split("=", 1)[-1] for a in rest):
            if Path(value).is_absolute() and not Path(value).exists():
                sys.exit(f"--call: {value} is not there. An output is given by its name alone: each side writes in a folder of its own")
        calls[text] = (tool, rest, (sweep.TABLE.get(tool) or CALLS.get(tool) or ([], ".mp4"))[1])
    try:
        base = args.base or git("merge-base", "origin/main", "HEAD", text=True).strip()
        git("rev-parse", "--verify", f"{base}^{{commit}}")
    except subprocess.CalledProcessError:
        sys.exit("cannot find the commit to compare with: `git fetch --unshallow origin main`, or name one with --base")
    out = Path(args.out or tempfile.mkdtemp(prefix="ffskill-before-after-")).resolve()
    out.mkdir(parents=True, exist_ok=True)
    rows = []
    with tempfile.TemporaryDirectory(prefix="ffskill-ba-") as tmp:
        work = Path(tmp).resolve()
        trees = {"before": checkout(base, work / "tree"), "now": ROOT}
        mine, sweep.SCRIPTS = sweep.SCRIPTS, trees["before"] / "scripts"  # (the inputs do not depend on the change)
        try:
            facts = inputs(args.clip, work)
        finally:
            sweep.SCRIPTS = mine

        def both(item):
            n, (label, (tool, rest, ext)) = item
            sides = [call(tree, work / side / f"{n:02d}", tool, rest, ext, facts, label in args.call) for side, tree in trees.items()]
            row = judge(label, *sides, bool(ext), out)
            for side in trees:
                shutil.rmtree(work / side / f"{n:02d}", ignore_errors=True)
            return row
        with concurrent.futures.ThreadPoolExecutor(os.cpu_count() or 2, initializer=one_core) as pool:
            for row in pool.map(both, enumerate(calls.items())):
                rows.append(row)
                if row[1] or row[2]:
                    print(f"{row[0]}\n" + "\n".join(f"    {w}" for w in [*row[1][:8], *([f"... and {len(row[1]) - 8} more"] if len(row[1]) > 8 else []),
                                                                         *([row[2]] if row[2] else [])]), flush=True)
    changed = {calls[r[0]][0] for r in rows if r[1]}
    print(f"{len(rows)} calls against {base[:9]}: {sum(not r[1] and not r[2] for r in rows)} the same, "
          f"{sum(bool(r[1]) for r in rows)} differ, {sum(bool(r[2]) for r in rows)} not compared")
    if args.expect is None:
        return 0
    meant = {t.strip().removesuffix(".py") for t in args.expect.split(",") if t.strip()} - {"none"}
    unmeant = changed - meant - (RUN_OTHERS if meant & changed else set())
    for tool in sorted(unmeant):
        print(f"NOT MEANT TO CHANGE: {tool}")
    for tool in sorted(meant - changed):
        print(f"meant to change and did not: {tool} (the calls here may not reach the change: give the one that does with --call)")
    return 1 if unmeant or meant - changed else 0


if __name__ == "__main__":
    sys.exit(main())
