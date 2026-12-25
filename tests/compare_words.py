#!/usr/bin/env python3
"""Drawn text in every language, against 4.x: the caption, overlay, graphics, grid and waveform tools are given the
same words in 24 scripts, mixed scripts and emoji, and everything they leave is compared: the font picked, where each
line is broken, the subtitle file they write, the pictures laid over the emoji, the frames, and every refusal.

    python3 tests/compare_words.py --py /path/to/ffmpeg-skill --rs target/release [--only WORD] [--jobs 3] [--quick]

--quick plans every case and renders none (--dry-run)."""
import argparse
import difflib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import changes
import compare

# a short line and a long one in each script
WORDS = {
    "ja": ("こんにちは世界", "昨日の会議では、新しい製品の発売日を来月の十五日に変更することが決まりました。"),
    "zh": ("你好,世界", "昨天的会议决定把新产品的发布日期改到下个月十五号,请大家提前做好准备工作。"),
    "zh-TW": ("繁體字幕", "昨天的會議決定把新產品的發布日期改到下個月十五號,請大家提前做好準備工作。"),
    "ko": ("안녕하세요", "어제 회의에서 새 제품의 출시일을 다음 달 십오일로 바꾸기로 결정했습니다."),
    "ar": ("مرحبا بالعالم", "قررنا في اجتماع الأمس تأجيل موعد إطلاق المنتج الجديد إلى الخامس عشر من الشهر القادم."),
    "he": ("שלום עולם", "בישיבה אתמול הוחלט לדחות את מועד ההשקה של המוצר החדש לחמישה עשר בחודש הבא."),
    "hi": ("नमस्ते दुनिया", "कल की बैठक में नए उत्पाद की लॉन्च तिथि अगले महीने की पंद्रह तारीख करने का निर्णय लिया गया।"),
    "th": ("สวัสดีชาวโลก", "ที่ประชุมเมื่อวานนี้ตัดสินใจเลื่อนวันวางจำหน่ายผลิตภัณฑ์ใหม่ไปเป็นวันที่สิบห้าของเดือนหน้า"),
    "bn": ("ওহে বিশ্ব", "গতকালের সভায় নতুন পণ্যের প্রকাশের তারিখ আগামী মাসের পনেরো তারিখে নেওয়ার সিদ্ধান্ত হয়েছে।"),
    "ta": ("வணக்கம் உலகம்", "நேற்றைய கூட்டத்தில் புதிய தயாரிப்பின் வெளியீட்டு தேதியை அடுத்த மாதம் பதினைந்தாம் தேதிக்கு மாற்ற முடிவு செய்யப்பட்டது."),
    "lo": ("ສະບາຍດີຊາວໂລກ", "ກອງປະຊຸມມື້ວານນີ້ຕັດສິນໃຈເລື່ອນວັນເປີດຕົວຜະລິດຕະພັນໃໝ່"),
    "km": ("សួស្តីពិភពលោក", "កិច្ចប្រជុំម្សិលមិញបានសម្រេចលើកកាលបរិច្ឆេទចេញផលិតផលថ្មី"),
    "my": ("မင်္ဂလာပါကမ္ဘာ", "မနေ့က အစည်းအဝေးတွင် ထုတ်ကုန်အသစ် ဖြန့်ချိမည့်ရက်ကို ရွှေ့ဆိုင်းရန် ဆုံးဖြတ်ခဲ့သည်"),
    "ru": ("Привет, мир", "На вчерашнем совещании было решено перенести дату выпуска нового продукта на пятнадцатое число следующего месяца."),
    "el": ("Γειά σου Κόσμε", "Στη χθεσινή σύσκεψη αποφασίστηκε να μεταφερθεί η ημερομηνία κυκλοφορίας του νέου προϊόντος."),
    "vi": ("Xin chào thế giới", "Cuộc họp hôm qua đã quyết định dời ngày ra mắt sản phẩm mới sang ngày mười lăm tháng sau."),
    "fr": ("Déjà vu à Noël", "La réunion d'hier a décidé de reporter la date de sortie du nouveau produit au quinze du mois prochain."),
    "de": ("Grüße aus Köln", "In der gestrigen Besprechung wurde beschlossen, die Markteinführung des neuen Produkts zu verschieben."),
    "te": ("హలో ప్రపంచం", "నిన్నటి సమావేశంలో కొత్త ఉత్పత్తి విడుదల తేదీని వచ్చే నెలకు మార్చాలని నిర్ణయించారు."),
    "kn": ("ನಮಸ್ಕಾರ ಪ್ರಪಂಚ", "ನಿನ್ನೆಯ ಸಭೆಯಲ್ಲಿ ಹೊಸ ಉತ್ಪನ್ನದ ಬಿಡುಗಡೆ ದಿನಾಂಕವನ್ನು ಮುಂದೂಡಲು ನಿರ್ಧರಿಸಲಾಯಿತು."),
    "ml": ("നമസ്കാരം ലോകം", "ഇന്നലത്തെ യോഗത്തിൽ പുതിയ ഉൽപ്പന്നത്തിന്റെ റിലീസ് തീയതി മാറ്റാൻ തീരുമാനിച്ചു."),
    "gu": ("નમસ્તે દુનિયા", "ગઈકાલની બેઠકમાં નવા ઉત્પાદનની તારીખ બદલવાનો નિર્ણય લેવાયો."),
    "pa": ("ਸਤ ਸ੍ਰੀ ਅਕਾਲ ਦੁਨੀਆ", "ਕੱਲ੍ਹ ਦੀ ਮੀਟਿੰਗ ਵਿੱਚ ਨਵੇਂ ਉਤਪਾਦ ਦੀ ਤਾਰੀਖ ਬਦਲਣ ਦਾ ਫੈਸਲਾ ਕੀਤਾ ਗਿਆ।"),
    "si": ("ආයුබෝවන් ලෝකය", "ඊයේ රැස්වීමේදී නව නිෂ්පාදනයේ දිනය වෙනස් කිරීමට තීරණය විය."),
}
MIXED = {
    "a Thai word in Japanese": "今日は สวัสดี と言います",
    "Hindi in English": "The word नमस्ते means hello to everybody here",
    "Arabic and numbers": "الفصل 12 من 2026 (الطبعة الأولى)",
    "katakana and Latin": "FFmpegでプレゼンテーションをエクスポートする方法",
    "fullwidth and marks": "「新製品」、いよいよ登場!? (税込¥1,980)",
    "symbols": "20 °C → 68 °F · 50 % ★★☆ ♪",
    "a quote and a percent sign": "それは'50%'です: {中括弧} \\ と;",
    "a long run without spaces": "スーパーカリフラジリスティックエクスピアリドーシャスプレゼンテーション",
    "combining marks": "Cafe\u0301 nai\u0308ve Å\u030a",
}
EMOJI = {
    "one": "Launch day 🎉",
    "several": "🔥 Hot 👍🏽 deals 🇯🇵 today 👨‍👩‍👧",
    "keycaps and hearts": "1️⃣ Love ❤️ it ☺ now",
    "Japanese": "発売日です🎉 お楽しみに✨",
    "Arabic": "مرحبا 🎉 بالعالم 🔥",
    "only emoji": "🎉🔥",
    "two lines": "First 🎉 line\nsecond 🔥 line here",
}
ASSETS = ["1f389", "31-20e3", "2728", "1f525", "1f44d-1f3fd", "emoji_u1f1ef_1f1f5", "2764", "1f468-200d-1f469-200d-1f467"]
V = ["@v.mp4", "-o", "OUT.mp4"]
SMALL = "-f lavfi -i testsrc2=s=640x360:r=10:d=1.2 -f lavfi -i sine=d=1.2 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac"


def cues(*lines):
    """--text's own list, one cue after another."""
    step = 1.2 / len(lines)
    return "WRITE:c.txt=" + "\n".join(f"{i * step:g}-{(i + 1) * step:g} {t}" for i, t in enumerate(lines))


def srt(*texts):
    step = 1.2 / len(texts)
    stamp = lambda s: f"00:00:{int(s):02d},{round(s % 1 * 1000):03d}"
    return "WRITE:s.srt=" + "\n".join(f"{i + 1}\n{stamp(i * step)} --> {stamp((i + 1) * step)}\n{t}\n" for i, t in enumerate(texts))


def cases():
    """(tool, name, words of the call)"""
    for code, (short, long) in WORDS.items():
        yield "caption", f"{code}: cues", V + [cues(short, long), "--text", "c.txt"]
        yield "caption", f"{code}: an SRT, --lang", V + [srt(short, long), "--srt", "s.srt", "--lang", code]
        yield "caption", f"{code}: --animate pop, large", V + [cues(long), "--text", "c.txt", "--animate", "pop", "--size", "40"]
        yield "caption", f"{code}: --karaoke", V + [cues(short, long), "--text", "c.txt", "--karaoke"]
        yield "caption", f"{code}: --karaoke-style word", V + [cues(long), "--text", "c.txt", "--karaoke", "--karaoke-style", "word"]
        yield "caption", f"{code}: --fit-size, one line", V + [cues(short, long), "--text", "c.txt", "--fit-size", "--max-lines", "1"]
        yield "caption", f"{code}: a font asked for", V + [cues(short), "--text", "c.txt", "--font", "DejaVu Sans", "--bold"]
        yield "overlay", f"{code}: a short text", V + ["--text", short, "--font-size", "30"]
        yield "overlay", f"{code}: a long text", V + ["--text", long, "--position", "top", "--box"]
        yield "overlay", f"{code}: a font asked for", V + ["--text", short, "--font", "Liberation Sans"]
        yield "graphics", f"{code}: lower-third", V + ["--template", "lower-third", "--name", short, "--title", long]
        yield "graphics", f"{code}: title", V + ["--template", "title", "--title", long, "--subtitle", short, "--lang", code]
        yield "graphics", f"{code}: hook through libass", V + ["--template", "hook", "--title", short, "--text-render", "ass"]
        yield "graphics", f"{code}: meme", V + ["--template", "meme", "--top", short, "--bottom", long]
        yield "graphics", f"{code}: drawtext asked for", V + ["--template", "bug", "--title", short, "--text-render", "drawtext"]
        yield "grid", f"{code}: labels", [f"@{short.replace('/', '')}.mp4", "@v.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"]
        yield "waveform", f"{code}: a title", ["@tone.wav", "-o", "OUT.mp4", "--title", short, "--width", "640", "--height", "360"]
    for name, text in MIXED.items():
        yield "caption", f"mixed: {name}", V + [cues(text), "--text", "c.txt"]
        yield "caption", f"mixed: {name}, --animate slide", V + [srt(text), "--srt", "s.srt", "--animate", "slide"]
        yield "overlay", f"mixed: {name}", V + ["--text", text]
        yield "graphics", f"mixed: {name}", V + ["--template", "sticker", "--text", text]
        yield "graphics", f"mixed: {name}, wrapped as measured", V + ["--template", "title", "--title", text, "--wrap", "measured"]
    dirs = ["COPY:emoji"]
    for name, text in EMOJI.items():
        # without a folder 5.0 draws them from the machine's own colour face, and 4.x does not: not compared
        for how in ("auto", "png", "mono", "none"):
            with_dir = dirs + ["--emoji-assets", "emoji"]
            asked = [] if how == "auto" else ["--emoji", how]
            yield "caption", f"emoji {name}: {how}, with pictures", V + [srt(text), "--srt", "s.srt"] + with_dir + asked
            yield "graphics", f"emoji {name}: {how}, with pictures", V + ["--template", "title", "--title", text] + with_dir + asked
            yield "overlay", f"emoji {name}: {how}", V + ["--text", text] + asked
        pictures = dirs + ["--emoji-assets", "emoji"]
        yield "caption", f"emoji {name}: --animate fade", V + [srt(text, text), "--srt", "s.srt", "--animate", "fade"] + pictures
        yield "caption", f"emoji {name}: --karaoke", V + [srt(text), "--srt", "s.srt", "--karaoke"] + pictures
        yield "caption", f"emoji {name}: --karaoke-style word, top left", V + [srt(text), "--srt", "s.srt", "--karaoke", "--karaoke-style", "word",
                                                                              "--position", "top-left"] + pictures
        yield "caption", f"emoji {name}: bottom right, larger", V + [srt(text), "--srt", "s.srt", "--position", "bottom-right", "--emoji-scale", "1.6"] + pictures
        yield "caption", f"emoji {name}: no picture allowed", V + [srt(text), "--srt", "s.srt", "--emoji-max", "0"] + pictures
        yield "graphics", f"emoji {name}: lower-third", V + ["--template", "lower-third", "--name", text, "--title", text] + pictures
        yield "graphics", f"emoji {name}: hook", V + ["--template", "hook", "--title", text, "--emoji-scale", "0.8"] + pictures
        yield "graphics", f"emoji {name}: bug, drawtext asked for", V + ["--template", "bug", "--title", text, "--text-render", "drawtext"] + pictures
        yield "graphics", f"emoji {name}: sticker, one allowed", V + ["--template", "sticker", "--text", text, "--emoji-max", "1"] + pictures
        yield "grid", f"emoji {name}: labels", [f"@{text.splitlines()[0]}.mp4", "@v.mp4", "--cols", "2", "--rows", "1", "-o", "OUT.mp4"]


# 5.0 asks libass where an emoji's gap is and sizes the picture by the letters' own em (tests/emoji.py looks at the
# frames); 4.x reckons both. So the place and the size are left out here, and with them what they move.
_PLACED = [(re.compile(a), b) for a, b in (
    (r"(\[\d+:v\]format=rgba,scale=)\d+:\d+", r"\1S:S"),
    (r"(\[e\d+_\d+\]overlay=)x=.*?:y=.*?(:enable=)", r"\1x=X:y=Y\2"),
    # and the gap itself, which leaves the box of a boxed line whole
    (r"\{\\(?:alpha|1a)&HFF&\\fsp[\d.]+\}\u200b\{[^}]*\\fsp0\}", "<gap>"),
)]


def without_places(value):
    if isinstance(value, dict):
        return {k: without_places(v) for k, v in value.items() if k not in ("placement", "av")}
    if isinstance(value, list):
        return [without_places(v) for v in value]
    if isinstance(value, str):
        for a, b in _PLACED:
            value = a.sub(b, value)
    return value


def fixtures(into: Path, wanted) -> None:
    into.mkdir()
    run = lambda *a: subprocess.run(["ffmpeg", "-v", "error", "-y", *a], check=True, cwd=into)
    run(*SMALL.split(), "v.mp4")
    run("-f", "lavfi", "-i", "sine=d=1.2", "tone.wav")
    for _, _, argv in wanted:
        for a in argv:
            if a.startswith("@") and not (into / a[1:]).exists():
                shutil.copy(into / "v.mp4", into / a[1:])
    (into / "emoji").mkdir()
    for i, name in enumerate(ASSETS):
        run("-f", "lavfi", "-i", f"color=c=0x{(i * 40 + 30) % 256:02x}{(i * 90) % 256:02x}{255 - i * 35:02x}:s=72x72,format=rgba", "-frames:v", "1", f"emoji/{name}.png")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--py", required=True)
    ap.add_argument("--rs", required=True)
    ap.add_argument("--tool")
    ap.add_argument("--only", default="")
    ap.add_argument("--jobs", type=int, default=3)
    ap.add_argument("--quick", action="store_true")
    args = ap.parse_args()
    sys.stdout.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
    scripts = Path(args.py).resolve() / "scripts"
    wanted = [c for c in cases() if args.only in c[1] and args.tool in (None, c[0])]
    if args.quick:
        wanted = [(t, n, a + ["--dry-run"]) for t, n, a in wanted]
    work = Path(tempfile.mkdtemp(prefix="ffskill-words-")).resolve()  # as the tools say it: no RUNNER~1
    fixtures(work / "fx", wanted)
    tools = compare.named_tools(Path(args.rs).resolve(), work / "tools")

    def one(numbered):
        i, (tool, name, argv) = numbered
        pictures = "COPY:emoji" in argv
        sides = ([sys.executable, str(scripts / f"{tool}.py")], [str(tools / (tool + compare.EXE))])
        got = []
        for side, base in zip("pr", sides):
            d = work / f"{i:04d}{side}"
            o = compare.run_write_case(base, argv, d, work / "fx")
            got.append(compare._mask_sizes(without_places(o)) if pictures else o)
            shutil.rmtree(d, ignore_errors=True)
        if got[1]["exit"] == 1 and "nothing but emoji, and" in json.dumps(got[1]):
            return got[1], got[1]  # 4.x wrote the video again without a letter on it, or blamed the machine
        return [changes.outcome(tool, o, new=i == 1) for i, o in enumerate(got)]

    differ = 0
    with ThreadPoolExecutor(args.jobs) as pool:
        for (tool, name, _), (py, rs) in zip(wanted, pool.map(one, enumerate(wanted))):
            if py == rs:
                continue
            differ += 1
            print(f"DIFF  {tool} {name}")
            a, b = (json.dumps(o, indent=1, sort_keys=True, ensure_ascii=False).splitlines() for o in (py, rs))
            for line in list(difflib.unified_diff(a, b, "4.x", "5.0", lineterm="", n=1))[2:40]:
                print("      " + line[:400])
    shutil.rmtree(work, ignore_errors=True)
    print(f"{len(wanted) - differ} of {len(wanted)} calls come out alike")
    return 1 if differ else 0


if __name__ == "__main__":
    sys.exit(main())
