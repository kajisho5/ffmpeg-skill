#!/usr/bin/env python3
"""Count shipped code and say how much a change adds: reported, not enforced (2026-12-18).

    python3 .github/scripts/code_size.py              # the working tree's count
    python3 .github/scripts/code_size.py --base REF   # and the change against REF, as one summary line

Counted as the retired ceiling counted it: non-blank lines that are not a comment, in scripts/ and
mcp/ Python. The ceiling (.github/code-budget.json) was raised 77 times in a month (33187 -> 38137)
and so did not bound growth; the number is now printed in the CI job summary for the reviewer.
"""
import argparse
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def count(text: str) -> int:
    return sum(1 for line in text.splitlines() if line.strip() and not line.strip().startswith("#"))


def tree_count(ref: "str | None") -> int:
    if ref is None:
        return sum(count(p.read_text(encoding="utf-8")) for d in ("scripts", "mcp") for p in sorted((ROOT / d).rglob("*.py")))
    names = subprocess.run(["git", "ls-tree", "-r", "--name-only", ref, "--", "scripts", "mcp"], cwd=ROOT,
                           capture_output=True, text=True, check=True).stdout.split()
    return sum(count(subprocess.run(["git", "show", f"{ref}:{n}"], cwd=ROOT, capture_output=True, text=True,
                                    encoding="utf-8", errors="replace", check=True).stdout) for n in names if n.endswith(".py"))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", help="git ref to compare against (a pull request's base)")
    args = ap.parse_args()
    head = tree_count(None)
    if not args.base:
        print(head)
        return 0
    base = tree_count(args.base)
    print(f"Shipped code (scripts/, mcp/ Python, non-blank non-comment lines): {base} -> {head} ({head - base:+d})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
