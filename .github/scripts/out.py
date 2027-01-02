#!/usr/bin/env python3
"""The version of ffmpeg-skill that is out, to hold this one against (tests/compare.py).

    out.py name            its tag, e.g. v5.2.1: the newest that is not this very commit, nor one of RELEASED, just made
    out.py fetch FOLDER    its program for this system, taken from its release, checked and unpacked there

A release's tag is made last, when its files are there. REFERENCE names another tag."""
import hashlib
import io
import os
import platform
import re
import subprocess
import sys
import tarfile
import time
import urllib.request
import zipfile
from pathlib import Path

FROM = "https://github.com/kajisho5/ffmpeg-skill"


def name():
    if os.environ.get("REFERENCE"):
        return os.environ["REFERENCE"]
    here = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    new = [here, *os.environ.get("RELEASED", "").split()]
    said = subprocess.run(["git", "ls-remote", "--tags", FROM, "v*"], capture_output=True, text=True, check=True).stdout
    tags = [(tuple(map(int, m[2].split("."))), m[2]) for m in re.finditer(r"^(\w+)\trefs/tags/v(\d+\.\d+\.\d+)$", said, re.M) if m[1] not in new]
    return "v" + max(tags)[1]


def get(url):
    for again in range(4):
        try:
            with urllib.request.urlopen(url, timeout=120) as r:
                return r.read()
        except OSError:
            if again == 3:
                raise
            time.sleep(5 * 2 ** again)


def asset(tag, system, machine):
    """The file of a release for this computer. Windows on ARM runs the one for x64, as npm/ffmpeg-skill.js has it."""
    kind = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "x64", "amd64": "x64"}.get(machine.lower())
    if not kind:
        sys.exit(f"no release is built for {machine}")
    if system == "win32":
        return f"ffmpeg-skill-{tag[1:]}-win32-x64.zip"
    return f"ffmpeg-skill-{tag[1:]}-{system}-{kind}.tar.gz"


def fetch(into):
    tag = name()
    system = {"Linux": "linux", "Darwin": "darwin", "Windows": "win32"}[platform.system()]
    file = asset(tag, system, platform.machine())
    held = get(f"{FROM}/releases/download/{tag}/{file}")
    sums = dict(line.split()[::-1] for line in get(f"{FROM}/releases/download/{tag}/SHA256SUMS").decode().splitlines())
    if hashlib.sha256(held).hexdigest() != sums[file]:
        sys.exit(f"{file} is not what SHA256SUMS of {tag} says")
    program = "ffmpeg-skill" + (".exe" if system == "win32" else "")
    if system == "win32":
        data = zipfile.ZipFile(io.BytesIO(held)).read(program)
    else:
        data = tarfile.open(fileobj=io.BytesIO(held)).extractfile(program).read()
    into.mkdir(parents=True, exist_ok=True)
    (into / program).write_bytes(data)
    (into / program).chmod(0o755)
    print(subprocess.run([str((into / program).resolve()), "--version"], capture_output=True, text=True, check=True).stdout.strip())


if __name__ == "__main__":
    if sys.argv[1:] == ["name"]:
        print(name())
    elif sys.argv[1:2] == ["fetch"] and len(sys.argv) == 3:
        fetch(Path(sys.argv[2]))
    else:
        sys.exit(__doc__)
