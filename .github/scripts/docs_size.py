#!/usr/bin/env python3
"""Report documentation bytes against a Git commit, without a blocking limit."""

import argparse
import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATEGORIES = ("maintained", "translations", "generated", "history")
LOCALE_SUFFIX = r"\.[a-z]{2}(?:-[A-Za-z0-9]+)*\.md$"
GENERATED = {
    "docs/benchmark.md",
    "docs/demos.md",
    "skills/ffmpeg-skill/SKILL.md",
}


def category(path):
    if path in GENERATED:
        return "generated"
    if path == "CHANGELOG.md" or (
        path.endswith(".md")
        and (path == "docs/design-decisions.md" or path.startswith(
            ("changelog.d/", "docs/design-decisions.d/", "docs/defect-ledger/")
        ))
    ):
        return "history"
    if path not in {"README.md", "SKILL.md"} and not (
        re.fullmatch("README" + LOCALE_SUFFIX, path) or
        path.startswith(("docs/", "references/")) and path.endswith(".md")
    ):
        return None
    if re.search(LOCALE_SUFFIX, path):
        return "translations"
    return "maintained"


def git_records(root, *args):
    return subprocess.check_output(["git", *args], cwd=root).split(b"\0")[:-1]


def tree_sizes(root, revision):
    commit = subprocess.check_output(
        ["git", "rev-parse", "--verify", "--end-of-options", revision + "^{commit}"],
        cwd=root, text=True,
    ).strip()
    sizes = {}
    for record in git_records(root, "ls-tree", "-rlz", commit):
        info, raw_path = record.split(b"\t", 1)
        mode, _, _, size = info.split()
        path = os.fsdecode(raw_path)
        if mode in {b"100644", b"100755"} and category(path):
            sizes[path] = int(size)
    return commit, sizes


def worktree_sizes(root):
    sizes = {}
    root = root.resolve()
    for record in git_records(root, "ls-files", "--stage", "-z"):
        info, raw_path = record.split(b"\t", 1)
        mode, _, stage = info.split()
        path = os.fsdecode(raw_path)
        if mode not in {b"100644", b"100755"} or stage != b"0" or not category(path):
            continue
        file = root / path
        if file.is_symlink() or not file.resolve().is_relative_to(root) or not file.is_file():
            continue
        sizes[path] = file.stat().st_size
    return sizes


def report(committed, working):
    lines = ["| Category | Before bytes | After bytes | Delta |", "| --- | ---: | ---: | ---: |"]
    for name in CATEGORIES:
        before = sum(size for path, size in committed.items() if category(path) == name)
        after = sum(size for path, size in working.items() if category(path) == name)
        lines.append(f"| {name} | {before:,} | {after:,} | {after - before:+,} |")
    lines += ["", "| Changed file | Category | Before bytes | After bytes | Delta |",
              "| --- | --- | ---: | ---: | ---: |"]
    for path in sorted(committed.keys() | working.keys()):
        before, after = committed.get(path, 0), working.get(path, 0)
        if committed.get(path) != working.get(path):
            lines.append(f"| {path} | {category(path)} | {before:,} | {after:,} | {after - before:+,} |")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="local Git revision to compare")
    parser.add_argument("--head", help="compare committed bytes instead of the tracked worktree")
    args = parser.parse_args()
    try:
        commit, committed = tree_sizes(ROOT, args.base)
        if args.head is None:
            head, working = "tracked worktree", worktree_sizes(ROOT)
        else:
            head, working = tree_sizes(ROOT, args.head)
    except (OSError, subprocess.CalledProcessError) as exc:
        parser.exit(2, f"Cannot measure docs: {exc}\n")
    print(f"Documentation bytes: {commit} -> {head} (report only)\n")
    print(report(committed, working))


if __name__ == "__main__":
    main()
