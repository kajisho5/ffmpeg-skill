#!/usr/bin/env python3
"""Run the whole suite in parallel, in separate processes: test_all.py's group modules and test_contract.

    python3 tests/run_parallel.py            # processes at once = CPU count
    python3 tests/run_parallel.py --jobs 2
    python3 tests/run_parallel.py --part 2/3  # CI: the second of three machines' share
    python3 tests/run_parallel.py --first scripts/audio.py,test_editing   # those modules' tests start first
    python3 tests/run_parallel.py --max-skips 5  # fail when more than 5 tests skip (default: SKIP_SHARE of those run, at least 25)

The tests of `python3 tests/test_all.py` and `python3 -m unittest tests.test_contract`, in the same
modules; only the wall time changes. test_contract used to run only under --part, so a local run
without it reported "all OK" for a suite that had not run its 460 contract tests (#635).
Each module runs in its own interpreter with its own OUT directory (tests/out/<module>), because
the modules share output names (cap_mux.mp4 is written by three tests) and must not overwrite
each other's files. A module's output is printed whole when it finishes, never interleaved, and
the run fails if any module fails. The slowest modules start first so the longest one is not
left running alone at the end. The larger modules run as shards (every n-th test of the module,
each in its own process and OUT directory; SHARDS), so no one module sets the wall time.

`--part I/N` runs one machine's share when the suite is spread over N CI jobs: the shards are
dealt out by their rough cost, longest first, each to the part with the least so far, so the N
parts take about the same time; test_contract's shards are items like any other, so a part needs nothing else.
Every item lands in exactly one part.

`--first ITEM[,ITEM]` starts some modules before the rest (#680). An item is a test module
(`test_audio`), a changed file (`scripts/audio.py`, `tests/test_audio.py`), or `git:REV` for every
file changed between REV and HEAD (CI passes `git:HEAD^1`). A file stands for the test modules that
name it, most references first (covering_modules(), read from the tests on every run, not kept by
hand); a file no test module names (docs, a workflow) stands for none. It only reorders: the split
into parts is the same, and every module of the part still runs.
"""
import argparse
import os
import re
import subprocess
import sys
import time
import unittest
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
from unittest.util import strclass

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import test_all  # noqa: E402

# Seconds each module took on a 4-core GitHub Linux runner, summed over its shards, four at a time
# (CI run 50287120349, 2026-12-18): the order to start them in, and the weights --part balances.
# The 3.0.0 figures had test_contract at 230 s against 1438 s measured, so its part took 32 minutes
# while the other two took 15 and 18.
ROUGH_SECONDS = {"test_picture": 2225, "test_orchestration": 2143, "test_editing": 1857, "test_contract": 1438,
                 "test_delivery": 1370, "test_audio": 1202, "test_analysis": 963, "test_guards": 671,
                 "test_cut_copy": 494, "test_asr": 54, "test_benchmarks": 43, "test_accel": 19}
SHARDS = {"test_picture": 4, "test_orchestration": 3, "test_contract": 3, "test_delivery": 2, "test_analysis": 2,
          "test_editing": 2, "test_cut_copy": 2, "test_audio": 2, "test_guards": 2}


def split_parts(work: "list", n: int) -> "list":
    """Deal the work items into n lists of about equal rough cost (longest first, each to the
    lightest part so far)."""
    parts: "list" = [[] for _ in range(n)]
    load = [0.0] * n
    for job in sorted(work, key=lambda j: -ROUGH_SECONDS.get(j[0], 0) / j[2]):
        i = load.index(min(load))
        parts[i].append(job)
        load[i] += ROUGH_SECONDS.get(job[0], 0) / job[2]
    return parts


def _flatten(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from _flatten(item)
        else:
            yield item


SKIP_MARK = "SKIPPED-TEST: "
CLASS_SKIP = ", every test in it: "
CLASS_TESTS = re.compile(re.escape(CLASS_SKIP) + r"(\d+) test")
SKIP_FLOOR = 25
# The share of a run's tests that may be skipped before the run fails. Windows cannot run those that put
# a #!/bin/sh stand-in for ffmpeg on PATH: 65 of the 744 in CI's third part on 2026-12-19
SKIP_SHARE = 0.15 if os.name == "nt" else 0.10


def skipped_tests(skipped: "dict[str, int]") -> int:
    """How many tests a run did not run: a skipped setUpClass marker carries the number of its
    class's tests, because unittest lists the class once rather than each test in it (#696)."""
    total = 0
    for reason, markers in skipped.items():
        found = CLASS_TESTS.search(reason)
        total += markers * (int(found.group(1)) if found else 1)
    return total


def skip_limit(ran: int, asked: "int | None" = None) -> int:
    """How many skipped tests a run may report before it fails: --max-skips when given, else
    SKIP_SHARE of the tests run, never fewer than 25 (#558 item 13)."""
    if asked is not None:
        return asked
    return max(SKIP_FLOOR, int(ran * SKIP_SHARE))


def skip_summary(skipped: "dict[str, int]") -> str:
    """What the run did not test, most frequent reason first: the line a reader of a green job
    looks at to see whether it tested what its name says."""
    if not skipped:
        return "\nskipped: none"
    rows = sorted(skipped.items(), key=lambda kv: (-kv[1], kv[0]))
    # a skipped setUpClass is a whole class, whose tests unittest never lists: counted apart
    classes = sum(n for reason, n in skipped.items() if CLASS_SKIP in reason)
    tests = sum(skipped.values()) - classes
    whole = f", and {classes} whole class(es) whose tests did not run" if classes else ""
    return "\n".join([f"\nskipped: {tests} test(s){whole}, {len(rows)} reason(s)"]
                     + [f"  {count:3d}  {reason}" for reason, count in rows])


def covering_modules() -> "dict[str, list]":
    """Each tool, shared module and the MCP server, as a repository path, to the test modules that name
    it, most references first: a tool by `NAME.py` or an import of it, a shared module by
    `_common.NAME` or `from _common import NAME`. A shared module no test names stands for the
    modules that cover the tools that import it."""
    root = HERE.parent
    texts = {m: (HERE / f"{m}.py").read_text(encoding="utf-8") for m in all_modules()}
    files = sorted(root.glob("scripts/*.py")) + sorted(root.glob("scripts/_common/*.py")) + [root / "mcp" / "server.py"]
    cover = {}
    for path in files:
        s = re.escape(path.stem)
        shared = path.parent.name == "_common"
        pattern = (rf"\b_common[./]{s}\b|^\s*from _common import [^\n]*\b{s}\b" if shared
                   else rf"\b{s}\.py\b|^\s*(?:from|import) {s}\b")
        counts = {m: len(re.findall(pattern, text, re.M)) for m, text in texts.items()}
        cover[path.relative_to(root).as_posix()] = sorted((m for m in counts if counts[m]), key=lambda m: (-counts[m], m))
    for rel, mods in cover.items():
        if not mods and "/_common/" in rel:
            s = re.escape(Path(rel).stem)
            users = [r for r in cover if "/_common/" not in r and re.search(
                rf"^\s*from _common(?:\.{s} import| import [^\n]*\b{s}\b)", (root / r).read_text(encoding="utf-8"), re.M)]
            cover[rel] = sorted({m for r in users for m in cover[r]})
    return cover


def first_modules(spec: str) -> "list":
    """The modules --first names, in the order they start (see the module docstring). ValueError for
    a module name that is not a test module."""
    known, cover, lists = set(all_modules()), None, []
    items = [i.replace("\\", "/") for i in re.split(r"[,\s]+", spec or "") if i]
    for item in items:
        if item.startswith("git:"):
            try:
                diff = subprocess.run(["git", "diff", "--name-only", item[4:], "HEAD"], cwd=str(HERE.parent),
                                      capture_output=True, text=True)
                said = diff.stderr.strip() if diff.returncode else ""
            except OSError as exc:
                diff, said = None, str(exc)
            if diff is None or diff.returncode:
                # the run goes on in the usual order: a failed diff is said, not taken as "nothing changed"
                print(f"--first {item}: git diff failed, so no file of the change starts first: {said}")
            else:
                items += diff.stdout.split()
            continue
        stem = re.fullmatch(r"(?:tests/)?(test_\w+)(\.py)?", item)
        if stem and (stem.group(1) in known or not item.startswith("tests/")):
            if stem.group(1) not in known:
                raise ValueError(f"--first: no test module {item!r}")
            found = [stem.group(1)]
        else:
            cover = cover if cover is not None else covering_modules()
            found = cover.get(item, [])
        lists.append(found)
    # each item's best module before any item's second: a second changed tool's own tests do not
    # wait behind the first tool's incidental ones
    names = []
    for rank in range(max(map(len, lists), default=0)):
        names += [m[rank] for m in lists if rank < len(m) and m[rank] not in names]
    return names


def run_shard(name: str, k: int, n: int) -> int:
    """Child mode: run every n-th test of module `name`, starting at k, in definition order."""
    selected = [t for i, t in enumerate(_flatten(unittest.defaultTestLoader.loadTestsFromName(name))) if i % n == k]
    suite = unittest.TestSuite(selected)
    # how many selected tests each class holds, under the name unittest gives the class in its
    # skip entry ("test_picture.FontsDir545Tests"): a skipped setUpClass is one entry for the class,
    # but its tests are what the parent's skip limit must count (#696)
    class_counts = Counter(strclass(type(t)) for t in selected if isinstance(t, unittest.TestCase))
    result = unittest.TextTestRunner(verbosity=1).run(suite)
    # one line per skipped test, for the parent's summary: a job that skips is still green, so a
    # runner whose ffmpeg lost libass or whose fonts are gone ran less than its tick says (#558)
    if result.skipped:
        print()  # a test's own output may have left the line open; the marker must start one
    for test, reason in result.skipped:
        reason = " ".join(str(reason).split())
        # a skipped setUpClass is one entry for a whole class that did not run: say so, and how
        # many of the class's tests this shard held (review of #635)
        if isinstance(test, unittest.suite._ErrorHolder):
            setup = re.fullmatch(r"setUpClass \((.+)\)", str(test.description))
            count = class_counts.get(setup.group(1)) if setup else None
            whole = f"{test.description}{CLASS_SKIP}" + (f"{count} test(s): " if count else "")
            print(SKIP_MARK + whole + reason)
        else:
            print(SKIP_MARK + reason)
    return 0 if result.wasSuccessful() else 1


def run_job(job: "tuple", out_root: Path) -> "tuple":
    name, k, n = job
    label = name if n == 1 else f"{name}[{k + 1}/{n}]"
    out = out_root / (name.replace("test_", "") + ("" if n == 1 else f"_{k + 1}"))
    out.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, OUT=str(out))
    # always through run_shard(), a whole module as shard 0 of 1: it reports what it skipped
    cmd = [sys.executable, str(Path(__file__).resolve()), "--shard", name, str(k), str(n)]
    t0 = time.time()
    proc = subprocess.run(cmd, cwd=str(HERE), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, encoding="utf-8", errors="replace")
    return label, proc.returncode, time.time() - t0, proc.stdout


def all_modules() -> "list":
    """Every test module a run covers, with or without --part."""
    return [m.__name__ for m in test_all.MODULES] + ["test_contract"]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--jobs", type=int, default=0, help="processes run at once (default: CPU count)")
    ap.add_argument("--part", metavar="I/N", help="run only part I of N (1-based); for CI jobs")
    ap.add_argument("--first", metavar="ITEM[,ITEM]", default="",
                    help="start these modules first: test modules, changed files, or git:REV (only reorders)")
    ap.add_argument("--max-skips", type=int, default=None, metavar="N",
                    help=f"fail the run when more than N tests are skipped (default: {SKIP_SHARE:.0%} of the tests run, at least {SKIP_FLOOR})".replace("%", "%%"))
    ap.add_argument("--shard", nargs=3, metavar=("MODULE", "K", "N"), help=argparse.SUPPRESS)
    args = ap.parse_args()
    if args.max_skips is not None and args.max_skips < 0:
        ap.error("--max-skips must be 0 or more")
    if args.shard:
        return run_shard(args.shard[0], int(args.shard[1]), int(args.shard[2]))
    names = all_modules()
    work = sorted(((n, k, SHARDS.get(n, 1)) for n in names for k in range(SHARDS.get(n, 1))),
                  key=lambda j: -ROUGH_SECONDS.get(j[0], 0) / j[2])
    if args.part:
        m = re.fullmatch(r"(\d+)/(\d+)", args.part)
        if not m or not 1 <= int(m.group(1)) <= int(m.group(2)) <= len(work):
            ap.error(f"--part must be I/N with 1 <= I <= N <= {len(work)}, got {args.part!r}")
        work = split_parts(work, int(m.group(2)))[int(m.group(1)) - 1]
        names = sorted({j[0] for j in work})
    try:
        first = first_modules(args.first)
    except ValueError as exc:
        ap.error(str(exc))
    if first:
        # a stable sort: the named modules lead in the order given, each group keeps longest first
        rank = {n: i for i, n in enumerate(first)}
        work = sorted(work, key=lambda j: rank.get(j[0], len(rank)))
        print("first: " + (", ".join(n for n in first if n in names) or "none of them is in this part"))
    jobs = args.jobs or min(os.cpu_count() or 1, len(work))
    # absolute: the children run with cwd=tests/, so a relative OUT would mean a different place there
    out_root = Path(os.environ.get("OUT", HERE / "out")).resolve()
    t0 = time.time()
    failed, ran = [], 0
    skipped: "dict[str, int]" = {}
    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        # printed as each module finishes, not in the order they were started: a job that is
        # cancelled or runs out of time still shows every module that got to its end (#514)
        for done in as_completed([pool.submit(run_job, j, out_root) for j in work]):
            name, code, secs, output = done.result()
            shown = [line for line in output.strip().splitlines() if not line.startswith(SKIP_MARK)]
            last = shown[-1] if shown else ""
            ran += sum(int(m) for m in re.findall(r"^Ran (\d+) tests?", output, flags=re.M))
            for reason in re.findall("^" + re.escape(SKIP_MARK) + "(.*)$", output, flags=re.M):
                skipped[reason] = skipped.get(reason, 0) + 1
            print(f"\n===== {name}: {'OK' if code == 0 else 'FAILED'} in {secs:.0f}s ({last}) =====")
            if code != 0:
                failed.append(name)
                print(output)
            else:
                print("\n".join(shown[-3:]))
            sys.stdout.flush()
    print(skip_summary(skipped))
    skipped_n = skipped_tests(skipped)
    limit = skip_limit(ran, args.max_skips)
    over = skipped_n > limit
    if over:
        print(f"FAILED: {skipped_n} skipped test(s) exceed the limit of {limit} "
              f"({'--max-skips' if args.max_skips is not None else f'{SKIP_SHARE:.0%} of the tests run, at least {SKIP_FLOOR}'})")
    print(f"\n{ran} tests, {len(names)} modules in {len(work)} processes, {jobs} at a time, {time.time() - t0:.0f}s wall; "
          + ("FAILED: " + ", ".join(failed) if failed else "FAILED: too many skipped tests" if over else "all OK"))
    return 1 if failed or over else 0


if __name__ == "__main__":
    sys.exit(main())
