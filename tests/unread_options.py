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
READ_AT_RUN = {}


def value(spec):
    """One value away from the default, or None where the probe has none to give."""
    d, kind = spec.get("default"), spec["type"]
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


def _run(cmd):
    proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
    try:
        doc = json.loads(proc.stdout)
    except ValueError:
        return proc.returncode, None
    return proc.returncode, json.dumps({k: v for k, v in doc.items() if k not in VOLATILE}, sort_keys=True)


def unchanged(clip, only=None):
    """The (tool, flag, value) calls that ran and planned what the minimal invocation plans."""
    doc = json.loads(subprocess.run([sys.executable, str(ROOT / "scripts" / "_contract.py"), "--json", "--static"],
                                    capture_output=True, text=True, encoding="utf-8", check=True).stdout)
    props = {t["name"]: t["input_schema"]["properties"] for t in doc["tools"]}
    with tempfile.TemporaryDirectory() as work:
        facts, jobs = sweep.facts_for(clip, work), []
        for entry, (base, ext) in sweep.TABLE.items():
            tool = entry.split()[0]
            if " " in entry or (only and tool not in only):
                continue
            base = [a.format(**facts) for a in base]
            head = [sys.executable, str(ROOT / "scripts" / f"{tool}.py"), clip, *base]
            tail = [*(["-o", str(Path(work) / f"{tool}{ext}")] if ext else []), "--dry-run", "--json", "--overwrite"]
            for name, spec in props[tool].items():
                v = None if spec.get("common") or spec.get("cli") == "positional" or name in SKIP else value(spec)
                if v is not None and spec["cli"][0] not in base:
                    flag = spec["cli"][0]
                    jobs.append((tool, flag, v, head + ([flag] if v is True else [f"{flag}={v}"]) + tail, tuple(head + tail)))
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            plain = {b: pool.submit(_run, list(b)) for b in {j[4] for j in jobs}}
            runs = [(j, pool.submit(_run, j[3])) for j in jobs]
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
