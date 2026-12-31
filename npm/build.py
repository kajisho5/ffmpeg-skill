#!/usr/bin/env python3
"""The npm package: a small starter, and the program for every system, packed.

    python3 npm/build.py OUT linux-x64=target/x86_64-unknown-linux-musl/dist/ffmpeg-skill darwin-arm64=... [--version V]
    python3 npm/build.py --try target/release/ffmpeg-skill      # pack it for this machine, install it, run it
    python3 npm/build.py --plugin OUT                           # the small tree a plugin host installs, without the program

OUT is then ready for `npm publish`. One package and not one for each system: nothing has to be set up on npm for it,
and a release is there whole or not at all. The price is a download of about 6 MB for each system instead of one.
"""
import argparse
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from manifests import ABOUT, HOME, KEYWORDS, NAME, OWNER, PAGE, files, version

ROOT = Path(__file__).resolve().parent.parent
SYSTEMS = ("linux-x64", "linux-arm64", "darwin-arm64", "darwin-x64", "win32-x64")  # as Node names them
BESIDE = ("LICENSE", "THIRD_PARTY_NOTICES.txt")  # goes out wherever the program does
PACK = ("const z=require('zlib'),f=require('fs'),[,i,o]=process.argv;const b=f.readFileSync(i);"
        "f.writeFileSync(o,z.brotliCompressSync(b,{params:{[z.constants.BROTLI_PARAM_QUALITY]:11,[z.constants.BROTLI_PARAM_LGWIN]:24,"
        "[z.constants.BROTLI_PARAM_SIZE_HINT]:b.length}}))")


def package(out: Path, programs: dict, v: str):
    (out / "bin").mkdir(parents=True)
    (out / "programs").mkdir()
    (out / "package.json").write_text(json.dumps({
        "name": NAME, "version": v, "mcpName": f"io.github.{OWNER}/{NAME}",
        "description": f"{ABOUT} Agent Skill for Claude Code, Cursor, Codex, Gemini CLI, GitHub Copilot, OpenCode and Muse Code, and an MCP server.",
        "keywords": KEYWORDS, "license": "MIT", "author": OWNER, "homepage": PAGE,
        "repository": {"type": "git", "url": f"git+{HOME}.git"}, "bugs": f"{HOME}/issues", "funding": f"https://github.com/sponsors/{OWNER}",
        "bin": {NAME: "bin/ffmpeg-skill.js"}, "files": ["bin/", "programs/*.br", "skills/", "THIRD_PARTY_NOTICES.txt"], "engines": {"node": ">=18"},
    }, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    shutil.copy(ROOT / "npm" / "ffmpeg-skill.js", out / "bin")
    (out / "bin" / "ffmpeg-skill.js").chmod(0o755)
    for name in BESIDE:
        shutil.copy(ROOT / name, out)
    shutil.copytree(ROOT / "skills", out / "skills")
    for kind, program in programs.items():
        subprocess.run([shutil.which("node"), "-e", PACK, str(program), str(out / "programs" / f"{kind}.br")], check=True)
    # npm shows the README without the repository's files beside it
    text = (ROOT / "README.md").read_text(encoding="utf-8")
    raw, page = f"https://raw.githubusercontent.com/{OWNER}/{NAME}/main/", f"{HOME}/blob/main/"
    text = re.sub(r'(src=")(?!https?:)', rf"\1{raw}", text)
    text = re.sub(r'(href=")(?!https?:|#)', rf"\1{page}", text)
    text = re.sub(r"(\]\()(?!https?:|#)", rf"\1{page}", text)
    (out / "README.md").write_text(text, encoding="utf-8")


PLUGIN_README = f"""# ffmpeg-skill, as a plugin

The skill in `skills/{NAME}/SKILL.md`, by which an agent edits video and sound on your machine. The program is not in here:
the skill starts the version it was written for with `npx`, which needs Node.js 18 or newer and fetches it from npm
once; from then on it works without a network. It also needs
[FFmpeg](https://ffmpeg.org/download.html); `npx -y {NAME} setup` gets that too, and puts the program on PATH.

Every release writes this branch anew. The source, the changelog and the documentation: {HOME}
"""


def plugin(out: Path):
    """What a plugin host installs with git alone: the page the agent reads, and what the host asks for."""
    for name, holds in files(version()).items():
        if name in (".claude-plugin/plugin.json", ".codex-plugin/plugin.json"):
            (out / name).parent.mkdir(parents=True)
            (out / name).write_text(json.dumps(holds, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    shutil.copytree(ROOT / "skills", out / "skills")
    # The very version this page was written for, fetched once. By its name alone npm asks its registry on every
    # call: a second each time, and more than a minute where there is no network.
    page = out / "skills" / NAME / "SKILL.md"
    text = page.read_text(encoding="utf-8")
    call = f"`npx -y {NAME}`"
    if text.count(call) != 1:
        raise SystemExit(f"{page.name} names {call} {text.count(call)} times, not once")
    page.write_text(text.replace(call, f"`npx -y --prefer-offline {NAME}@{version()}`"), encoding="utf-8")
    (out / "assets").mkdir()
    for to in ("assets", ".claude-plugin"):  # the second is where Claude's plugin directory looks
        shutil.copy(ROOT / "assets" / "icon.png", out / to)
    for name in ("LICENSE", "PRIVACY.md"):
        shutil.copy(ROOT / name, out)
    (out / "README.md").write_text(PLUGIN_README, encoding="utf-8")


def here():
    system = {"Linux": "linux", "Darwin": "darwin", "Windows": "win32"}[platform.system()]
    return f"{system}-{'arm64' if system != 'win32' and platform.machine().lower() in ('arm64', 'aarch64') else 'x64'}"


def archives(t: Path):
    """A release packed from stand-ins: every archive has the program and the licences, and nothing else."""
    import release
    for kind in SYSTEMS:
        one = t / "stand-ins" / f"program-{kind}" / ("ffmpeg-skill.exe" if kind.startswith("win32") else "ffmpeg-skill")
        one.parent.mkdir(parents=True)
        one.write_bytes(kind.encode())
    release.pack(t / "stand-ins", t / "packed", version())
    right = True
    for kind in SYSTEMS:
        windows = kind.startswith("win32")
        file = t / "packed" / "release" / f"{NAME}-{version()}-{kind}{'.zip' if windows else '.tar.gz'}"
        shutil.unpack_archive(file, t / "unpacked" / kind, **({} if windows else {"filter": "data"}))
        had = {p.name: p.read_bytes() for p in (t / "unpacked" / kind).iterdir()}
        right &= had == {**{n: (ROOT / n).read_bytes() for n in BESIDE}, NAME + (".exe" if windows else ""): kind.encode()}
    return right


def attempt(program: Path):
    """Pack, install from the packed file alone, and start it by its name."""
    if os.name == "nt" and not program.exists():
        program = program.with_name(program.name + ".exe")
    subprocess.run(["node", str(ROOT / "npm" / "test-cache.js")], check=True)
    npm, npx = shutil.which("npm"), shutil.which("npx")
    with tempfile.TemporaryDirectory() as t:
        t = Path(t)
        package(t / "out", {here(): program}, version())
        file = subprocess.run([npm, "pack", "--silent", "--pack-destination", str(t), str(t / "out")], check=True, capture_output=True, text=True).stdout.strip()
        app, home = t / "app", t / "home"
        app.mkdir()
        home.mkdir()
        (app / "package.json").write_text("{}")
        subprocess.run([npm, "install", "--silent", "--no-audit", "--no-fund", str(t / file)], cwd=app, check=True)
        env = dict(os.environ, HOME=str(home), USERPROFILE=str(home), LOCALAPPDATA=str(home), XDG_DATA_HOME=str(home / "data"), XDG_CACHE_HOME=str(home / "cache"))
        run = lambda *a: subprocess.run([npx, "--no-install", "ffmpeg-skill", *a], cwd=app, capture_output=True, text=True, env=env)  # noqa: E731
        begun = [subprocess.Popen([npx, "--no-install", "ffmpeg-skill", "--version"], cwd=app, stdout=subprocess.PIPE, text=True, env=env) for _ in range(4)]
        ok = [("four first starts at once", all(p.communicate()[0].strip() == f"ffmpeg-skill {version()}" for p in begun))]
        before = time.monotonic()
        subprocess.run([shutil.which("node"), str(app / "node_modules" / "ffmpeg-skill" / "bin" / "ffmpeg-skill.js"), "--version"], env=env, capture_output=True)
        later = time.monotonic() - before
        ok.append(("alone, it sets up", "would put the skill for Claude Code" in run("--claude", "--dry-run").stdout))
        r = run("setup", "--no-ffmpeg")
        ok.append(("setup", (home / ".claude" / "skills" / "ffmpeg-skill" / "SKILL.md").is_file() and "ffmpeg-skill" in r.stdout))
        ok.append(("an exit code comes through", run("edit", "nothing.mp4", "-o", "x.mp4").returncode == 1))
        there = app / "node_modules" / "ffmpeg-skill"
        ok.append(("the licences are in the package", all((there / n).read_bytes() == (ROOT / n).read_bytes() for n in BESIDE)))
        ok.append(("and in what GitHub offers", archives(t)))
        size = (t / file).stat().st_size / 1e6
    for what, right in ok:
        print(f"{'ok   ' if right else 'WRONG'} {what}")
    print(f"{size:.1f} MB with one system's program; the starter takes {later * 1000:.0f} ms")
    return not all(right for _, right in ok)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out", nargs="?", type=Path)
    ap.add_argument("programs", nargs="*", help="SYSTEM=PROGRAM")
    ap.add_argument("--version", default=version())
    ap.add_argument("--try", dest="attempt", type=Path, metavar="PROGRAM")
    ap.add_argument("--plugin", type=Path, metavar="OUT")
    a = ap.parse_args()
    if a.plugin:
        return plugin(a.plugin)
    if a.attempt:
        return attempt(a.attempt.resolve())
    programs = dict(p.split("=", 1) for p in a.programs)
    if not a.out or not programs or not set(programs) <= set(SYSTEMS):
        ap.error(f"OUT and one or more of {', '.join(SYSTEMS)}")
    if a.out.exists():
        ap.error(f"{a.out} is there already")
    package(a.out, {k: Path(p) for k, p in programs.items()}, a.version)
    print(a.out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
