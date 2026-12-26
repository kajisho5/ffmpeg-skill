#!/usr/bin/env python3
"""Write the website: site/page.html and page.js, in two languages, with the numbers that were measured.

    python3 site/build.py [OUT]        # index.html and ja/index.html into OUT (default: site/_site), and what they show

In page.html `[[English||Japanese]]` is a text in both languages and `{{name}}` is filled in here. Numbers come from
benchmarks/results (the newest file with three ways in it), so the page cannot say what was not measured.
The times against 4.x come from benchmarks/speed.json. media/editor.html is the page `make short` wrote with --page.
The block about Velisa is the one the website has had, word for word; its logo stays where it is, in site/brand of the
main repository.
"""
import html
import json
import re
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
HOME = "https://kajisho5.github.io/ffmpeg-skill/"

# what somebody says (in English, in Japanese), what is added to the call, and the call
WISHES = [
    ("example-1", "Cut the pauses, make it vertical, add captions", "間を詰めて、縦にして、字幕を付けて", "", "ffmpeg-skill make short talk.mp4"),
    ("example-2", "Put her in front of the harbour", "この人を港の前に立たせて", "--behind harbour.mp4", "ffmpeg-skill edit her.mp4 -o out.mp4 --behind harbour.mp4"),
    ("example-3", "It looks grey. Give it some colour", "くすんでいるから、色を出して", "--saturation +120%", "ffmpeg-skill edit grey.mp4 -o out.mp4 --contrast +55% --saturation +120%"),
    ("example-4", "Make one film of these, and call it The boat", "これを1本にまとめて、題は The boat", '--title "The boat"', 'ffmpeg-skill edit 1.mp4 2.mp4 3.mp4 4.mp4 5.mp4 6.mp4 7.mp4 8.mp4 -o out.mp4 --title "The boat"'),
]
SPEED = [  # the job in speed.json, and what it is called
    ("wide, then close from 4 s on", "All of it, then close from 4 s on", "最初は全体、4秒から寄る"),
    ("cut, vertical, captions and loudness together", "Cut, vertical, captions and loudness", "カット・縦型・字幕・音量をまとめて"),
    ("loudness set", "Loudness", "音量をそろえる"),
    ("pauses out", "Pauses out", "間を詰める"),
    ("vertical for Shorts", "Vertical for Shorts", "ショート用の縦型"),
    ("30 s out of it, to the frame", "30 seconds, to the frame", "30秒を1コマ単位で切り出す"),
    ("captions on the picture", "Captions on the picture", "字幕を画面に載せる"),
]


def minutes(s, lang):
    m, s = divmod(round(s), 60)
    return f"{m}:{s:02d}"


def measured():
    """The newest measurement that compares the three ways."""
    for f in sorted((ROOT / "benchmarks" / "results").glob("*.json"), reverse=True):
        d = json.loads(f.read_text(encoding="utf-8"))
        if len(d.get("average", {})) == 3:
            return d
    raise SystemExit("benchmarks/results has no comparison of three ways")


def numbers(lang):
    d = measured()
    ways = [d["average"][k] for k in ("ffmpeg-skill 5.0", "ffmpeg alone", "ffmpeg-skill 4.40")]
    names = ["ffmpeg-skill 5", "FFmpeg alone" if lang == "en" else "FFmpegだけ", "ffmpeg-skill 4.40"]
    asked = 24 * len(next(iter(d["runs"].values())))
    rows = [
        ("right_of_72", str, (f"of {asked}", "came out right") if lang == "en" else (f"/ {asked}件", "正しくできた数")),
        ("tokens_written", "{:,}".format, ("tokens", "is what the agent wrote for all 24") if lang == "en" else ("トークン", "24件でAIが書いた量")),
        ("seconds", lambda v: minutes(v, lang), ("minutes", "is what all 24 took") if lang == "en" else ("（分:秒）", "24件にかかった時間")),
    ]
    out = []
    for key, text, (unit, what) in rows:
        v = [w[key] for w in ways]
        top = asked if key == "right_of_72" else max(v)
        bars = "".join(f'<div class="r{"" if i else " me"}"><span>{names[i]}</span><span>{text(n)}</span><u style="--w:{100 * n / top:.1f}%"></u></div>' for i, n in enumerate(v))
        out.append(f"<div><h3>{text(v[0])}<small>{unit}</small></h3><p>{what}</p>{bars}</div>")
    y, m, day = d["date"].split("-")
    return "\n".join(out), d["date"] if lang == "en" else f"{y}年{int(m)}月{int(day)}日"


def speed(lang):
    rows = {r["job"]: r for r in json.loads((ROOT / "benchmarks" / "speed.json").read_text(encoding="utf-8"))}
    out = []
    for job, en, ja in SPEED:
        (four, five, now), calls = rows[job]["seconds"], rows[job]["calls"]
        s, x = (" s", "×") if lang == "en" else ("秒", "倍")
        more = ["" if n == 1 else f"<small>{n} calls</small>" if lang == "en" else f"<small>{n}回</small>" for n in calls]
        out.append(f'<tr><th scope="row">{en if lang == "en" else ja}</th><td>{four:.1f}{s}{more[0]}</td><td>{five:.1f}{s}{more[1]}</td><td class="me">{now:.1f}{s}{more[2]}</td><td>{four / now:.1f}{x}</td></tr>')
    return "".join(out)


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "_site"
    out.mkdir(parents=True, exist_ok=True)
    page, script = (HERE / "page.html").read_text(encoding="utf-8"), (HERE / "page.js").read_text(encoding="utf-8").strip()
    editor = HERE / "media" / "editor.html"
    for lang in ("en", "ja"):
        root, (three, date) = "" if lang == "en" else "../", numbers(lang)
        said = [en if lang == "en" else ja for _, en, ja, _, _ in WISHES]
        asks = "".join(f'<button type="button" aria-pressed="{str(i == 1).lower()}" data-call="{html.escape(w[4])}">{said[i]}</button>' for i, w in enumerate(WISHES))
        on, hidden = ' class="on"', ' aria-hidden="true"'
        shots = "".join(f'<img src="{root}media/{w[0]}.jpg" width="1200" height="675" alt="{html.escape(said[i])}"{on if i == 1 else hidden}>' for i, w in enumerate(WISHES))
        fill = {"home": HOME, "root": root, "other": "ja/" if lang == "en" else "../", "asks": asks, "shots": shots, "first": html.escape(WISHES[1][4]), "three": three,
                "speed": speed(lang), "date": date, "editor_mb": f"{editor.stat().st_size / 1e6:.1f}", "script": script}
        text = re.sub(r"\[\[(.*?)\|\|(.*?)\]\]", lambda m: m[1 if lang == "en" else 2], page, flags=re.S)
        text = re.sub(r"\{\{(\w+)\}\}", lambda m: fill[m[1]], text)
        to = out / ("index.html" if lang == "en" else "ja/index.html")
        to.parent.mkdir(exist_ok=True)
        to.write_text(text, encoding="utf-8")
    if out != HERE:
        for d in ("fonts", "media", "brand"):
            shutil.copytree(HERE / d, out / d, dirs_exist_ok=True)
        for w in WISHES:
            shutil.copy(ROOT / "brand" / f"{w[0]}.jpg", out / "media")
        shutil.copy(ROOT / "brand" / "social-preview.jpg", out / "brand" / "social-preview.jpg")
        # the pages 4.x had beside this one are files of the repository now
        (out / "404.html").write_text('<!doctype html><meta charset="utf-8"><title>ffmpeg-skill</title><meta http-equiv="refresh" content="0;url=' + HOME + '">'
                                      f'<p><a href="{HOME}">ffmpeg-skill</a> · <a href="https://github.com/kajisho5/ffmpeg-skill">GitHub</a></p>\n', encoding="utf-8")


if __name__ == "__main__":
    main()
