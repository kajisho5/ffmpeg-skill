#!/usr/bin/env python3
"""An emoji stands in its own place in the line. Each call is made twice, once with plain coloured squares for the emoji
and once with pictures nobody can see, and the frame is looked at: no letter lies under a square, the letters beside it
are near, its middle is at the letters' middle, and it is about as large as they are.

    python3 tests/emoji.py --program target/release/ffmpeg-skill [--only WORD] [--jobs 3] [--keep DIR]"""
import argparse
import json
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

W, H = 640, 360
PARTY, FIRE = "🎉", "🔥"
SQUARES = {"1f389": (255, 0, 255), "1f525": (0, 255, 0)}
TEXTS = {
    "en": f"Launch day {PARTY} is here {FIRE} now",
    "ja": f"新製品{PARTY}の発表です{FIRE}よ",
    "ko": f"신제품 {PARTY} 발표 {FIRE} 입니다",
    "ar": f"مرحبا {PARTY} بالعالم {FIRE} الجديد",
    "he": f"שלום {PARTY} עולם {FIRE} חדש",
    "th": f"สวัสดี {PARTY} ครับ {FIRE} วันนี้",
    "ru": f"Привет {PARTY} всем {FIRE} сегодня",
    "first and last": f"{PARTY} between the two {FIRE}",
    "two lines": f"First {PARTY} line\nand the {FIRE} second",
}
CAPTION = {
    "as it is": [], "top left": ["--position", "top-left"], "bottom right, large": ["--position", "bottom-right", "--size", "34"],
    "karaoke": ["--karaoke"], "word by word": ["--karaoke", "--karaoke-style", "word"], "fading": ["--animate", "fade"],
    "sliding": ["--animate", "slide"], "in a box": ["--box"], "larger": ["--emoji-scale", "1.3"], "a serif font": ["--font", "DejaVu Serif"],
}
GRAPHICS = {
    "title": ["--template", "title", "--title"], "chapter": ["--template", "chapter", "--title"], "hook": ["--template", "hook", "--title"],
    "meme": ["--template", "meme", "--bottom"], "lower-third": ["--template", "lower-third", "--name"], "sticker": ["--template", "sticker", "--text"],
}


def calls():
    for t, text in TEXTS.items():
        for how, more in CAPTION.items():
            yield f"caption, {t}, {how}", "caption", text, more
        if "\n" not in text:
            for how, more in GRAPHICS.items():
                yield f"graphics, {t}, {how}", "graphics", text, more


def ffmpeg(*a, **kw):
    return subprocess.run(["ffmpeg", "-v", "error", "-y", *a], capture_output=True, **kw)


def draw(program, tool, text, more, folder, out):
    d = out.parent
    if tool == "caption":
        (d / f"{out.stem}.srt").write_text(f"1\n00:00:00,000 --> 00:00:02,000\n{text}\n", encoding="utf-8")
        cmd = [program, tool, str(d / "plain.mp4"), "--srt", str(d / f"{out.stem}.srt"), *more]
    else:
        cmd = [program, tool, str(d / "plain.mp4"), *more, text]
    r = subprocess.run([*cmd, "--emoji-assets", str(folder), "--emoji", "png", "-o", str(out), "--json", "--overwrite"],
                       capture_output=True, text=True, encoding="utf-8")
    if r.returncode:
        raise RuntimeError(r.stdout[-400:] or r.stderr[-400:])
    return json.loads(r.stdout)


def frame(path, at=1.0):
    raw = ffmpeg("-ss", str(at), "-i", str(path), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-").stdout
    assert len(raw) == W * H * 3, f"no frame in {path}"
    return raw


def mask(raw, low, high):
    """1 for each point whose three parts lie between `low` and `high`, 0 for the others."""
    all_ = None
    for c in range(3):
        table = bytes(low[c] <= v <= high[c] for v in range(256))
        part = int.from_bytes(raw[c::3].translate(table), "big")
        all_ = part if all_ is None else all_ & part
    return all_.to_bytes(W * H, "big")


def box(points):
    """The smallest box around the points, rows of a stray point or two left out."""
    rows = [(y, points[y * W:(y + 1) * W]) for y in range(H)]
    rows = [(y, r) for y, r in rows if r.count(1) > 2]
    return (min(r.find(1) for _, r in rows), rows[0][0], max(r.rfind(1) for _, r in rows) + 1, rows[-1][0] + 1) if rows else None


def letters(raw, x0, y0, x1, y1):
    """The points that differ from what the emoji stands on: the letters, on a box or on the bare picture."""
    middle = []
    for c in range(3):
        part = sorted(b"".join(raw[(y * W + x0) * 3 + c:(y * W + x1) * 3 + c:3] for y in range(y0, y1)))
        middle.append(part[len(part) // 2])
    alike = mask(raw, [max(0, m - 75) for m in middle], [min(255, m + 75) for m in middle])
    outside = mask(raw, (0x50,) * 3, (0x70,) * 3)  # the bare picture, past the end of a box
    return bytes(1 - (v | o) for v, o in zip(alike, outside))


def look(shown, hidden):
    """What is wrong with the pictures' places. `shown` has squares for the emoji, `hidden` nothing."""
    wrong = []
    where = {name: box(mask(shown, [max(0, v - 60) for v in c], [min(255, v + 60) for v in c])) for name, c in SQUARES.items()}
    for name, found in where.items():
        if found is None:
            wrong.append(f"{name} is not there")
            continue
        x0, y0, x1, y1 = found
        side = max(x1 - x0, y1 - y0)
        ink = letters(hidden, x0, y0, x1, y1)
        part = lambda y, a, b, ink=ink: ink[y * W + max(0, a):y * W + min(W, b)]
        # one in the next line may be drawn over the edge of this one
        met = any(o and o != found and o[0] <= x1 and x0 <= o[2] and o[1] <= y1 and y0 <= o[3] for o in where.values())
        if min(x1 - x0, y1 - y0) < side * 0.85 - 2 and not met:
            wrong.append(f"{name} is cut off: {found}")
        under = sum(part(y, x0 + 2, x1 - 2).count(1) for y in range(y0 + 2, y1 - 2))
        if under > side * side * 0.015:
            wrong.append(f"{under} points of letters lie under {name}")
        # the letters beside it, as far as four times its size
        rows = range(max(0, y0), min(H, y1))
        lefts = [max(0, x0 - 4 * side) + part(y, x0 - 4 * side, x0).rfind(1) for y in rows if 1 in part(y, x0 - 4 * side, x0)]
        rights = [part(y, x1, x1 + 4 * side).find(1) for y in rows if 1 in part(y, x1, x1 + 4 * side)]
        beside = ([x0 - 1 - max(lefts)] if lefts else []) + ([min(rights)] if rights else [])
        if not beside or min(beside) > side * 0.6:
            wrong.append(f"no letter is near {name}: {beside} px away")
        if len(beside) == 2 and max(beside) > side * 1.3:
            wrong.append(f"{name} is off its gap: {beside[0]} px on one side, {beside[1]} on the other")
        # the middle and the height of the letters around it: the rows with ink from its middle on, no upright bar
        # and no edge of a box
        near = range(max(0, y0 - side // 2), min(H, y1 + side // 2))
        columns = [x for x in (*range(max(0, x0 - 2 * side), x0), *range(x1, min(W, x1 + 2 * side))) if sum(ink[y * W + x] for y in near) < side * 1.5]
        inked = {y for y in near if sum(ink[y * W + x] for x in columns) > 1}
        run = [y for y in range((y0 + y1) // 2, near.stop)]
        run = run[:next((i for i, y in enumerate(run) if y not in inked and y > y0 + side * 0.65), len(run))]
        up = list(range((y0 + y1) // 2, near.start - 1, -1))
        up = up[:next((i for i, y in enumerate(up) if y not in inked and y < y0 + side * 0.35), len(up))]
        run = sorted(inked.intersection(run + up))
        if run:
            tall, off = run[-1] + 1 - run[0], (run[0] + run[-1] + 1 - y0 - y1) / 2
            if abs(off) > side * 0.38:
                wrong.append(f"{name} stands {off:+.0f} px off the middle of its line ({side} px large)")
            if not 0.7 < side / tall < 2.6:  # beside small letters only
                wrong.append(f"{name} is {side} px beside letters {tall} px high")
    return wrong


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--jobs", type=int, default=3)
    ap.add_argument("--keep")
    args = ap.parse_args()
    program = str(Path(args.program).resolve())
    d = Path(args.keep or tempfile.mkdtemp(prefix="ffskill-emoji-"))
    d.mkdir(parents=True, exist_ok=True)
    ffmpeg("-f", "lavfi", "-i", f"color=c=0x606060:s={W}x{H}:r=5:d=2", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p", str(d / "plain.mp4"))
    for folder, alpha in (("squares", "FF"), ("unseen", "00")):
        (d / folder).mkdir(exist_ok=True)
        for name, (r, g, b) in SQUARES.items():
            ffmpeg("-f", "lavfi", "-i", f"color=c=0x{r:02x}{g:02x}{b:02x}{alpha}:s=72x72,format=rgba", "-frames:v", "1", str(d / folder / f"{name}.png"))
    todo = [c for c in calls() if args.only in c[0]]

    def one(numbered):
        i, (name, tool, text, more) = numbered
        try:
            shown, hidden = d / f"{i}_shown.mp4", d / f"{i}_hidden.mp4"
            doc = draw(program, tool, text, more, d / "squares", shown)
            draw(program, tool, text, more, d / "unseen", hidden)
            wrong = look(frame(shown), frame(hidden))
            if doc["emoji"]["overlays"] != 2:
                wrong.append(f"{doc['emoji']['overlays']} pictures for two emoji")
        except Exception as e:  # noqa: BLE001: what a run ended in is the finding
            wrong = [f"{type(e).__name__}: {str(e)[:300]}"]
        return name, wrong

    bad = 0
    with ThreadPoolExecutor(args.jobs) as pool:
        for name, wrong in pool.map(one, enumerate(todo)):
            if wrong:
                bad += 1
                print(f"WRONG {name}: {'; '.join(wrong)}")
    print(f"{len(todo) - bad} of {len(todo)} pictures are right")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
