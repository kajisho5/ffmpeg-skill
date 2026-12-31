"""Measure a short, consented Mandarin clip privately. Output contains the transcript.

python3 benchmarks/mandarin.py PROGRAM MODEL_DIR CLIP REFERENCE.txt 口播素材 改到滿意
Reference is plain UTF-8, without timecodes. Each test term must occur exactly once.
The score uses the uncorrected review transcript. No subtitle file is supplied.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unicodedata


def letters(text):
    # Keep Traditional and Simplified distinct. Ignore spacing, breaks and punctuation.
    return "".join(c for c in unicodedata.normalize("NFC", text)
                   if not c.isspace() and not unicodedata.category(c).startswith("P"))


def distance(ref, got):
    row = list(range(len(got) + 1))
    for i, a in enumerate(ref, 1):
        line = [i]
        for j, b in enumerate(got, 1):
            line.append(min(line[-1] + 1, row[j] + 1, row[j-1] + (a != b)))
        row = line
    return row[-1]


def trial(args, reference, folder, language):
    name = language or "auto"
    cmd = [args.program, "make", "short", args.clip, "--model", args.model,
           "--no-cache", "--page", "--no-picture", "--details", "--json", "--keep-pauses",
           "--keep-ums", "--glossary", "terms.txt", "-o", name+".mp4"]
    if language:
        cmd += ["--language", language]
    env = dict(os.environ, FFMPEG_SKILL_CACHE=str(folder/"cache"))
    env.pop("FFMPEG_SKILL_LISTENER", None)
    doc = json.loads(subprocess.check_output(cmd, cwd=folder, env=env))
    page = (folder / doc["page"]).read_text(encoding="utf-8")
    data, _ = json.JSONDecoder().raw_decode(page.split("const DATA = ", 1)[1])
    about = data["about"]
    if not about["known"] or not about["words"] or data["edit"].get("fix"):
        raise ValueError("Need an unedited model transcript with word timings")
    heard = letters("".join(w[0] for w in about["words"]))
    errors = distance(reference, heard)
    return {"requested": name, "language": about["language"], "from": about["from"],
            "words": about["words"], "character_errors": errors, "characters": len(reference),
            "cer": errors / len(reference),
            "exact_occurrences": {term: heard.count(term) for term in args.terms},
            "suggestions": doc["suggestions"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("program", "model", "clip", "reference"):
        parser.add_argument(name, type=lambda s: Path(s).resolve(strict=True))
    parser.add_argument("terms", nargs="+")
    args = parser.parse_args()
    reference = letters(args.reference.read_text(encoding="utf-8-sig"))
    if not reference or any(not t or t != letters(t) or reference.count(t) != 1 for t in args.terms):
        parser.error("Use terms without punctuation occurring exactly once in the reference")
    if not args.model.is_dir() or not list(args.model.glob("*.onnx")):
        parser.error("Provide a local Whisper ONNX model directory")
    fingerprints = {}
    for path in sorted(args.model.iterdir()):
        if path.is_file() and path.suffix in {".onnx", ".json", ".onnx_data"}:
            digest = hashlib.sha256()
            with path.open("rb") as stream:
                for block in iter(lambda: stream.read(1024*1024), b""):
                    digest.update(block)
            fingerprints[path.name] = digest.hexdigest()
    with tempfile.TemporaryDirectory() as scratch:
        folder = Path(scratch)
        (folder / "terms.txt").write_text("\n".join(args.terms), encoding="utf-8")
        results = [trial(args, reference, folder, language) for language in (None, "zh")]
    print(json.dumps({"version": subprocess.check_output([args.program, "--version"], text=True).strip(),
                      "model": args.model.name, "sha256": fingerprints,
                      "normalization": "NFC, omit whitespace and punctuation, keep script",
                      "word_fields": ["text", "start", "end", "confidence"], "results": results},
                     ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
