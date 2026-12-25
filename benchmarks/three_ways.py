#!/usr/bin/env python3
"""The same 24 everyday requests done three ways by the same small model: with ffmpeg alone, with
ffmpeg-skill 4.x, and with 5.0. What is compared is what a person notices: is the file right, how long
did it take, what did it cost.

    python3 benchmarks/three_ways.py prepare FOLDER plain four five   # a folder for each way, with its own inputs
    python3 benchmarks/three_ways.py prompt FOLDER plain              # what the agent is told (skill files: --four, --five)
    python3 benchmarks/three_ways.py grade FOLDER plain four five     # measured by tasks.py; what was said is not read
    python3 benchmarks/three_ways.py count TRANSCRIPT.jsonl ...       # calls, tokens written, tokens added, seconds

One agent does all 24 in one sitting, one after the other, and is told to treat each as if it were the only
one. The three ways run at the same time on the same machine, so they share whatever load it is under. An agent brings a
context of its own before it has read a word of this; `added` is what the 24 requests put on top of it.
"""
import argparse
import collections
import datetime
import json
import shutil
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import tasks  # noqa: E402

COMMON = """You are given 24 small video and audio editing requests. They are listed in {at}/REQUESTS.txt: each line starts \
with a folder (01/ to 24/, inside {at}); the files it names are in that folder, and the output file goes there too.

How to edit: {how}

Treat each request as if it were the only one you were given: finish it before you turn to the next, and do not serve two \
requests with one shell call. Do what the person who asked would expect to get, and make sure of the result as far as you \
think it is needed. Do not spawn other agents. When all 24 are done, answer with the single word: done."""
HOW = {
    "plain": "use the installed `ffmpeg` and `ffprobe` directly from the shell. Do not use any skill, plugin or other video \
tool, and do not read anything outside that folder.",
    "four": "use the skill ffmpeg-skill for every request. Its instructions are in {skill}: read that file first and follow it. \
Its tools are in the folder scripts beside that file. Do not use any other copy of the skill.",
    "five": "use the skill ffmpeg-skill for every request. Its instructions are in {skill}: read that file first and follow it. \
The program `ffmpeg-skill` it speaks of is installed. Do not use any other copy of the skill.",
}


def prepare(at: Path, ways):
    inputs = at / "inputs"
    if not inputs.exists():
        for t in tasks.TASKS:
            (inputs / t["id"]).mkdir(parents=True)
            tasks.make_fixtures(t["inputs"], inputs / t["id"])
    for way in ways:
        shutil.rmtree(at / way, ignore_errors=True)
        lines = []
        for i, t in enumerate(tasks.TASKS, 1):
            shutil.copytree(inputs / t["id"], at / way / f"{i:02d}")
            lines.append(f"{i:02d}/  {t['request']}")
        (at / way / "REQUESTS.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")


def grade(at: Path, ways):
    for way in ways:
        right = 0
        for i, t in enumerate(tasks.TASKS, 1):
            d = at / way / f"{i:02d}"
            ok, why = tasks.grade(t, d) if (d / t["output"]).exists() else (False, "no file")
            right += bool(ok)
            if not ok:
                print(f"  {way} {t['id']}: {why}")
        print(f"{way}: {right} of {len(tasks.TASKS)} right")


def count(files):
    """Sums out of an agent's transcript (one JSON object a line, as Claude Code keeps it). No text is shown."""
    when = lambda t: datetime.datetime.fromisoformat(t.replace("Z", "+00:00"))  # noqa: E731
    for f in files:
        seen, written, context, calls, times = set(), 0, [], collections.Counter(), []
        for line in open(f, encoding="utf-8", errors="replace"):
            try:
                d = json.loads(line)
            except ValueError:
                continue
            if d.get("timestamp"):
                times.append(when(d["timestamp"]))
            m = d.get("message") or {}
            if d.get("type") != "assistant":
                continue
            calls.update(c["name"] for c in m.get("content") or [] if isinstance(c, dict) and c.get("type") == "tool_use")
            if m.get("id") in seen:
                continue
            seen.add(m.get("id"))
            u = m.get("usage") or {}
            written += u.get("output_tokens", 0)
            context.append(sum(u.get(k, 0) for k in ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")))
        print(json.dumps({"file": Path(f).name, "shell_calls": calls["Bash"], "tokens_written": written,
                          "tokens_added": context[-1] - context[0], "tokens_read_in_all": sum(context),
                          "seconds": round((times[-1] - times[0]).total_seconds())}))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("what", choices=["prepare", "prompt", "grade", "count"])
    ap.add_argument("rest", nargs="+")
    ap.add_argument("--four", default="SKILL.md", help="the 4.x skill file")
    ap.add_argument("--five", default=str(Path(__file__).resolve().parent.parent / "skills" / "ffmpeg-skill" / "SKILL.md"))
    args = ap.parse_args()
    if args.what == "count":
        return count(args.rest)
    at, ways = Path(args.rest[0]).resolve(), args.rest[1:]
    if args.what == "prepare":
        prepare(at, ways)
    elif args.what == "grade":
        grade(at, ways)
    else:
        way = ways[0].rstrip("0123456789")
        print(COMMON.format(at=at / ways[0], how=HOW[way].format(skill={"four": args.four, "five": args.five}.get(way))))


if __name__ == "__main__":
    main()
