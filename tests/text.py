#!/usr/bin/env python3
"""Text in every language: its width, its script and where its lines break are what tests/text.jsonl.gz holds.

    python3 tests/text.py [--program target/debug/examples/text]
    python3 tests/text.py --write     # after a change that is meant: hold what the program says now, and look at the difference first

Sentences in seventeen languages, and random pieces of them put together with emoji, hyphens and marks. The answers were
those of 4.x, in Python, when they were first written down: 6,600 of 6,600 (2026-12-26)."""
import argparse
import gzip
import json
import random
import subprocess
import sys
from pathlib import Path

HELD = Path(__file__).with_name("text.jsonl.gz")
SENTENCES = [
    "We walked down to the water before the sun came up, and nobody else was there.", "state-of-the-art, well-known and half-finished",
    "Hola, ¿cómo estás? Mañana iremos al mar con los niños.", "Où est la bibliothèque ? C'est à côté de l'église.", "Die Straße ist länger, als ich dachte.",
    "人工知能は、映像の作り方を大きく変えています。", "今日は三つの例をいっしょに見ていきましょう。", "データベースのバックアップを「毎日」取ってください！", "それから、東京から大阪まで新幹線で行きました。",
    "这个视频的效果非常好，我们再看一遍字幕和剪辑。", "這個視頻的效果非常好，我們再看一遍字幕。", "안녕하세요, 오늘은 세 가지 예를 함께 보겠습니다.", "สวัสดีครับ วันนี้เราจะดูตัวอย่างสามอย่าง", "नमस्ते, आज हम तीन उदाहरण देखेंगे।",
    "مرحبا، اليوم سننظر إلى ثلاثة أمثلة.", "שלום, היום נראה שלוש דוגמאות.", "Сегодня мы посмотрим на три примера.", "Σήμερα θα δούμε τρία παραδείγματα.", "Hôm nay chúng ta sẽ xem ba ví dụ thực tế.",
    "আজ আমরা তিনটি উদাহরণ দেখব।", "இன்று மூன்று எடுத்துக்காட்டுகளைப் பார்ப்போம்.", "ວັນນີ້ພວກເຮົາຈະເບິ່ງສາມຕົວຢ່າງ", "ថ្ងៃនេះយើងនឹងមើលឧទាហរណ៍បី", "ယနေ့ ဥပမာသုံးခုကို ကြည့်ပါမည်။"]
EMOJI = ["🎉", "👍🏽", "👨‍👩‍👧", "🇯🇵", "❤️", "☎", "1️⃣", "✨", "🏳️‍🌈", "©", "⭐", "✔︎", "🇯", "‼️", "#⃣"]
ODD = ["--", " - ", "‐", "…", "%", "（", "）", "「", "」", "、、", "ーー", "々", "ヶ", "é", "é", "\u200b", "\u3000", "\u00a0", "ｶﾀｶﾅ", "５", "Ⅳ", "ß", "İ", "'", "’", "\t", "a", "I", "0", "\u0e40", "ัั"]


def cases(n, seed):
    r = random.Random(seed)
    for s in SENTENCES + EMOJI + ODD + ["", " ", "\n", "a\n\nb", "x" * 60]:
        for em in (0.5, 6.0, 14.4, 30.0):
            for mode in ("phrase", "measured"):
                yield {"text": s, "em": em, "mode": mode, "lang": None, "slice": em < 10}
    for _ in range(n):
        parts = []
        for _ in range(r.randint(1, 5)):
            k = r.random()
            if k < 0.72:
                s = r.choice(SENTENCES)
                a = r.randrange(len(s))
                parts.append(s[a:a + r.randint(1, 34)])
            elif k < 0.86:
                parts.append(r.choice(EMOJI))
            else:
                parts.append(r.choice(ODD))
            parts.append(r.choice(["", "", " ", "\n"]) if r.random() < 0.5 else "")
        yield {"text": "".join(parts), "em": round(r.uniform(1.0, 26.0), 3), "mode": r.choice(["phrase", "phrase", "measured"]),
               "lang": r.choice([None, None, None, "ja", "zh", "zh-TW", "ko", "en", "fr-CA", "th", "vi"]), "slice": r.random() < 0.5}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--program", default=str(Path(__file__).resolve().parent.parent / "target" / "debug" / "examples" / "text"))
    ap.add_argument("--write", action="store_true")
    args = ap.parse_args()
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    held = [] if args.write else [json.loads(line) for line in gzip.decompress(HELD.read_bytes()).decode("utf-8").splitlines()]
    asked = list(cases(6000, 1)) if args.write else [c for c, _ in held]
    r = subprocess.run([args.program], input="".join(json.dumps(c) + "\n" for c in asked), capture_output=True, text=True, encoding="utf-8")
    if r.returncode:
        print(r.stderr[-2000:])
        return 1
    said = [json.loads(line) for line in r.stdout.split("\n") if line]
    assert len(said) == len(asked), (len(said), len(asked))
    if args.write:
        text = "".join(json.dumps([c, a], ensure_ascii=False, separators=(",", ":")) + "\n" for c, a in zip(asked, said))
        HELD.write_bytes(gzip.compress(text.encode("utf-8"), 9, mtime=0))
        print(f"{len(said)} texts held, {HELD.stat().st_size} bytes")
        return 0
    wrong = 0
    for (c, want), got in zip(held, said):
        bad = [k for k in want if (abs(got[k] - want[k]) > 1e-9 if k == "width" else got[k] != want[k])]
        if bad:
            wrong += 1
            if wrong <= 8:
                print(json.dumps(c, ensure_ascii=False), *(f"\n    {k}: held {want[k]!r}\n         now  {got[k]!r}" for k in bad))
    print(f"{len(held) - wrong} of {len(held)} texts come out alike")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
