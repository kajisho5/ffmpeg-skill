#!/usr/bin/env python3
"""Give every option of every tool one value away from its default, and list the calls it changed nothing in.

An option one mode of a tool reads and another ignores is taken and dropped (fit.py --crop-x without
--fit crop, graphics.py --subtitle on a template that has none). docs/design-decisions.md (3.8.5)
says such an option is refused; this finds where it is not:

    python3 tests/unread_options.py                    # every tool in tests/sweep.py's table
    python3 tests/unread_options.py --only fit,scenes  # some of them

Each call is the tool's minimal invocation from tests/sweep.py plus one option at one value, run with
--dry-run --json. A call that exits 0 with the same document as the minimal invocation's is printed:
the option did not reach the plan. That is a defect unless the option is read where a dry run does
not look -- on measured data, or on what the input holds -- which READ_AT_RUN lists with the reason.
"""
import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sweep  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
SKIP = {"output", "json", "json_brief", "plan", "dry_run"}  # what the probe itself passes or what writes no plan
VOLATILE = {"output", "diagnostics", "placed"}

# (tool, flag): why this call reads the option although its dry-run document does not change.
READ_AT_RUN = {
    ("caption", "--auto-seconds"): "times a cue written without its own times; the probe's cue has them",
    ("caption", "--gap"): "spaces cues written without their own times; the probe's cue has them",
    ("caption", "--fps"): "reads a frame timecode in the cue text; the probe's cue is in seconds",
    ("caption", "--min-duration"): "lengthens a cue shorter than it; the probe's cue is longer",
    ("caption", "--max-lines"): "breaks a cue too wide for one line; the probe's cue fits",
    ("caption", "--language"): "picks the font and the line breaks by script; the probe's cue is ASCII",
    ("caption", "--srt"): "--text supplies the cues beside it, as test_caption_karaoke_text_keeps_its_own_word_timing_source pins",
    ("caption", "--write-ass"): "names the ASS the libass route writes, which the cue text can choose; a dry run writes none",
    ("caption", "--emoji"): "draws the emoji in the cue text; the probe's cue has none",
    ("caption", "--emoji-assets"): "as --emoji", ("caption", "--emoji-max"): "as --emoji", ("caption", "--emoji-scale"): "as --emoji",
    ("overlay", "--drop-alpha"): "drops the input's alpha plane; the probe's clip has none",
    ("color", "--drop-alpha"): "as overlay --drop-alpha",
    ("color", "--force"): "corrects an HDR or BT.2020 input anyway; the probe's clip is SDR BT.709",
    ("cropdetect", "--limit"): "measured: the probe's full-frame clip gives the same rectangle",
    ("cropdetect", "--round"): "measured: a picture that reaches every edge is reported whole, unrounded",
    ("cropdetect", "--duration"): "measured: a shorter sample gives the same rectangle",
    ("scenes", "--threshold"): "measured by scdet: the probe's clip gives the same cuts",
    ("scenes", "--ratio"): "as --threshold", ("scenes", "--min-scene"): "as --threshold",
    ("cut", "--edit-list"): "the 3.0.0 default, kept so a 2.x command line runs (docs/design-decisions.md)",
    ("cut", "--keep-hevc"): "as --edit-list",
    ("cut", "--no-keep-hevc"): "read where the cut re-encodes, which a copy that fails or lands past --tolerance does at run time",
    ("cut", "--preset"): "as --no-keep-hevc",
    ("export", "--normalize"): "restates the platform presets' default (4.0.0); refused on a preset without a loudness spec",
    ("fit", "--max-speed"): "a limit on the factor the clip's length gives; the probe's factor is inside both values",
    ("fit", "--smooth"): "read where the retime slows the clip down; the probe's speeds it up",
    ("look", "--ink"): "measures the written PNG, which a dry run does not write",
    ("silence", "--edl"): "written after the measurement; a dry run writes nothing and the probe's clip has no silence to cut",
    ("silence", "--max-cuts"): "a limit on the measured cuts; the probe's clip has none",
    ("silence", "--min-keep"): "drops a measured piece shorter than it; the probe's clip has none",
    ("waveform", "--on-silent"): "compares the measured peak with --silence-threshold in a real run",
    ("waveform", "--silence-threshold"): "as --on-silent",
}


def value(spec):
    """One value away from the default and inside the range its help states (a value outside it is
    refused before anything could ignore it), or None where the probe has none to give."""
    d, kind = spec.get("default"), spec["type"]
    span = re.search(r"(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?)", spec.get("description", ""))
    if span and kind in ("integer", "number"):
        lo, hi = float(span[1]), float(span[2])
        pick = next((v for v in ((lo + hi) / 2, (3 * lo + hi) / 4, hi) if v not in (d, 0)), None)  # 0 is "unchanged" on many
        return None if pick is None else str(int(pick)) if kind == "integer" else f"{pick:g}"
    if "enum" in spec:
        other = [e for e in spec["enum"] if e != d]
        return str(other[-1]) if other else None
    if kind == "boolean":
        return True
    if kind == "integer":
        return str(d + 1 if isinstance(d, int) and d else 2)
    if kind == "number":
        return f"{d * 1.5 if d else 1.5:g}"
    return "X" if kind == "string" and d is None else None


def _run(cmd, cwd):
    try:  # a dry run that measures (stabilize, scenes) is slow on a small runner; no answer is not a finding
        proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600)
    except subprocess.TimeoutExpired:
        return None, None
    try:
        doc = json.loads(proc.stdout)
    except ValueError:
        doc = None
    if not isinstance(doc, dict):
        return proc.returncode, None
    return proc.returncode, json.dumps({k: v for k, v in doc.items() if k not in VOLATILE}, sort_keys=True)


def unchanged(clip, only=None):
    """The (tool, flag, value) calls that ran and planned what the minimal invocation plans."""
    doc = json.loads(subprocess.run([sys.executable, str(ROOT / "scripts" / "_contract.py"), "--json", "--static"],
                                    capture_output=True, text=True, encoding="utf-8", check=True).stdout)
    # a tool without a dry run (verify.py) runs for real: what it reads shows in its output, not a plan
    props = {t["name"]: t["input_schema"]["properties"] for t in doc["tools"] if t.get("supports_dry_run", True)}
    with tempfile.TemporaryDirectory() as work:
        facts, jobs = sweep.facts_for(clip, work), []
        for entry, (base, ext) in sweep.TABLE.items():
            tool = entry.split()[0]
            if " " in entry or (only and tool not in only) or tool not in props:
                continue
            base = [a.format(**facts) for a in base]
            head = [sys.executable, str(ROOT / "scripts" / f"{tool}.py"), clip, *base]
            tail = [*(["-o", str(Path(work) / f"{tool}{ext}")] if ext else []), "--dry-run", "--json", "--overwrite"]
            for name, spec in props[tool].items():
                v = None if spec.get("common") or spec.get("cli") == "positional" or name in SKIP else value(spec)
                if v is not None and spec["cli"][0] not in base:
                    flag = spec["cli"][0]
                    jobs.append((tool, flag, v, head + ([flag] if v is True else [f"{flag}={v}"]) + tail, tuple(head + tail)))
        with concurrent.futures.ThreadPoolExecutor(os.cpu_count() or 2) as pool:
            plain = {b: pool.submit(_run, list(b), work) for b in {j[4] for j in jobs}}
            runs = [(j, pool.submit(_run, j[3], work)) for j in jobs]  # in the temp folder: nothing a call writes lands in the checkout
            return [(tool, flag, v) for (tool, flag, v, _, b), f in runs
                    if f.result()[0] == 0 and f.result()[1] is not None and f.result()[1] == plain[b].result()[1]]


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--clip", default=str(ROOT / "demos" / "footage" / "veo_sea.mp4"))
    ap.add_argument("--only", help="comma-separated tool names")
    args = ap.parse_args()
    rows = unchanged(args.clip, set(args.only.split(",")) if args.only else None)
    for tool, flag, v in rows:
        why = READ_AT_RUN.get((tool, flag))
        print(f"{'read at run' if why else 'UNREAD':11} {tool} {flag}={v}" + (f"  | {why}" if why else ""))
    print(f"{sum(1 for t, f, _ in rows if (t, f) not in READ_AT_RUN)} unread")
    return 0


if __name__ == "__main__":
    sys.exit(main())
