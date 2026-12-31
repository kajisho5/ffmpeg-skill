#!/usr/bin/env python3
"""What .github/workflows/release.yml does, a step at a time, so that each can be tried by hand.

    python3 npm/release.py ask                   version=5.1.0 / go=true: is there something to release?
    python3 npm/release.py notes                 this version's part of CHANGELOG.md
    python3 npm/release.py pack PROGRAMS OUT     OUT/npm, the package, and OUT/release: an archive for each system, SHA256SUMS
    python3 npm/release.py on-npm [--wait]       exit 0: npm has this version; 1: it has not
    python3 npm/release.py listed                exit 0: the MCP registry lists it; 1: it does not
    python3 npm/release.py plugin [--push]       a commit on the branch `plugin` with the tree plugin hosts install

PROGRAMS holds a folder for each system, program-linux-x64 and so on, with the program in it. What cannot be asked (no
network, a server that answers something else) ends with code 2, and is never taken for a no.
"""
import argparse
import hashlib
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

import build
from manifests import HOME, NAME, OWNER, ROOT, files, version


def stop(why):
    print(f"::error::{why}", file=sys.stderr)
    sys.exit(2)


def there(url):
    """Whether an address exists: 404 is a no, and anything but 200 is no answer."""
    ask = urllib.request.Request(url, headers={"Accept": "application/json", "User-Agent": NAME})
    if url.startswith("https://api.github.com/") and os.environ.get("GH_TOKEN"):
        ask.add_header("Authorization", f"Bearer {os.environ['GH_TOKEN']}")
    try:
        with urllib.request.urlopen(ask, timeout=60) as r:
            return r.status == 200 or stop(f"{url} answered {r.status}")
    except urllib.error.HTTPError as e:
        return False if e.code == 404 else stop(f"{url} answered {e.code}")
    except OSError as e:
        return stop(f"{url} could not be asked: {e}")


def notes(v):
    text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8") if (ROOT / "CHANGELOG.md").exists() else ""
    found = re.search(rf"^## {re.escape(v)}\b[^\n]*\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    return found[1].strip() + "\n" if found and found[1].strip() else None


def ask(v):
    go = not v.endswith("-dev") and not there(f"https://api.github.com/repos/{OWNER}/{NAME}/git/ref/tags/v{v}")
    if go and not notes(v):
        stop(f"CHANGELOG.md has no part for {v}")
    print(f"version={v}\ngo={str(go).lower()}\nstable={str('-' not in v).lower()}")


def pack(programs, out, v):
    found = {}
    for kind in build.SYSTEMS:
        path = programs / f"program-{kind}" / ("ffmpeg-skill.exe" if kind.startswith("win32") else "ffmpeg-skill")
        if not path.is_file():
            stop(f"{path} is not there: a release is whole or not at all")
        path.chmod(0o755)
        found[kind] = path
    build.package(out / "npm", found, v)
    (out / "release").mkdir(parents=True)
    sums = []
    for kind, path in found.items():
        beside = [(path, path.name), *((ROOT / name, name) for name in build.BESIDE)]
        if kind.startswith("win32"):
            to = out / "release" / f"{NAME}-{v}-{kind}.zip"
            with zipfile.ZipFile(to, "w", zipfile.ZIP_DEFLATED) as z:
                for a, b in beside:
                    z.write(a, b)
        else:
            to = out / "release" / f"{NAME}-{v}-{kind}.tar.gz"
            with tarfile.open(to, "w:gz") as t:
                for a, b in beside:
                    t.add(a, b)
        sums.append(f"{hashlib.sha256(to.read_bytes()).hexdigest()}  {to.name}\n")
    (out / "release" / "SHA256SUMS").write_text("".join(sums), encoding="utf-8")
    print("".join(sums), end="")


def on_npm(v, wait):
    # npm says "published" minutes before it can be asked for the version
    until = time.monotonic() + (900 if wait else 0)
    while not (yes := there(f"https://registry.npmjs.org/{NAME}/{v}")) and time.monotonic() < until:
        time.sleep(15)
    print(f"npm {'has' if yes else 'does not have'} {NAME}@{v}")
    return yes


def listed(v):
    name = urllib.parse.quote(files(v)["server.json"]["name"], safe="")
    yes = there(f"https://registry.modelcontextprotocol.io/v0/servers/{name}/versions/{v}")
    print(f"the MCP registry {'lists' if yes else 'does not list'} {v}")
    return yes


def plugin(v, push):
    """The branch only ever moves forward, a commit for each release. A plugin host copies the folder in it."""
    def git(*a, **k):
        return subprocess.run(["git", *a], cwd=ROOT, check=True, capture_output=True, text=True, **k).stdout.strip()
    with tempfile.TemporaryDirectory() as t:
        build.plugin(Path(t) / NAME)
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(t) / "index"))
        git(f"--work-tree={t}", "add", "-A", "-f", NAME, env=env)
        tree = git("write-tree", env=env)
    before = subprocess.run(["git", "ls-remote", "--exit-code", "--heads", "origin", "plugin"], cwd=ROOT, capture_output=True)
    if before.returncode not in (0, 2):
        stop("origin could not be asked for the branch plugin")
    parent = []
    if before.returncode == 0:
        git("fetch", "--quiet", "origin", "refs/heads/plugin")
        parent = ["-p", git("rev-parse", "FETCH_HEAD")]
        if git("rev-parse", "FETCH_HEAD^{tree}") == tree:
            return print("the branch plugin holds this already")
    bot = {f"GIT_{who}_{what}": value for who in ("AUTHOR", "COMMITTER") for what, value in (
        ("NAME", "github-actions[bot]"), ("EMAIL", "github-actions[bot]@users.noreply.github.com"))}
    made = git("commit-tree", tree, *parent, "-m", f"plugin: {NAME} {v} (built from {git('rev-parse', '--short', 'HEAD')})", env={**os.environ, **bot})
    print(f"{made} holds {NAME} {v}")
    if push:
        git("push", "origin", f"{made}:refs/heads/plugin")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("step", choices=["ask", "notes", "pack", "on-npm", "listed", "plugin"])
    ap.add_argument("paths", nargs="*", type=Path)
    ap.add_argument("--wait", action="store_true")
    ap.add_argument("--push", action="store_true")
    a = ap.parse_args()
    v = version()
    if a.step == "ask":
        ask(v)
    elif a.step == "notes":
        text = notes(v) or stop(f"CHANGELOG.md has no part for {v}")
        # a release page has no folder that docs/... could be looked up in
        print(re.sub(r"\]\((?!https?:|#)", f"]({HOME}/blob/v{v}/", text), end="")
    elif a.step == "pack":
        if len(a.paths) != 2:
            ap.error("pack PROGRAMS OUT")
        pack(*a.paths, v)
    elif a.step == "plugin":
        plugin(v, a.push)
    else:
        return not (on_npm(v, a.wait) if a.step == "on-npm" else listed(v))
    return 0


if __name__ == "__main__":
    sys.exit(main())
