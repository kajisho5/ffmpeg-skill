#!/usr/bin/env python3
"""The files by which plugin hosts, the MCP registry and npm know ffmpeg-skill, written from what stands here once.

    python3 npm/manifests.py                  # write them, with the version of Cargo.toml
    python3 npm/manifests.py --version 5.1.0  # another version: Cargo.toml and Cargo.lock too
    python3 npm/manifests.py --check          # fail when one of them says something else
"""
import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NAME, OWNER = "ffmpeg-skill", "kajisho5"
HOME, PAGE = f"https://github.com/{OWNER}/{NAME}", f"https://{OWNER}.github.io/{NAME}/"
ABOUT = ("Video editing for your AI agent. Say what should change: one command cuts, frames, captions and levels the video on your "
         "machine and checks the file it wrote.")
KEYWORDS = ["ffmpeg", "video", "video-editing", "captions", "subtitles", "shorts", "transcription", "audio", "loudness", "agent-skill",
            "agent-skills", "claude-code", "claude-skill", "cursor", "codex", "ai-agents", "mcp", "mcp-server", "skill"]


def version():
    return re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]


def files(v):
    """{path: what it holds}"""
    plugin = {"name": NAME, "version": v, "description": f"{ABOUT} No cloud, no account, no API key.", "homepage": HOME, "repository": HOME,
              "license": "MIT", "keywords": KEYWORDS}
    author = {"name": OWNER, "url": f"https://github.com/{OWNER}"}
    # the branch `plugin` holds the small tree an installed plugin is: npm/build.py --plugin
    source = {"source": "git-subdir", "url": f"{HOME}.git", "path": NAME, "ref": "plugin"}
    more = {"documentationUrl": PAGE, "supportUrl": f"{HOME}/issues", "privacyPolicyUrl": f"{HOME}/blob/main/PRIVACY.md"}
    return {
        ".claude-plugin/plugin.json": {"name": NAME, "displayName": "FFmpeg Skill", **plugin, "author": author, **more},
        ".claude-plugin/marketplace.json": {"name": NAME, "description": ABOUT, "owner": author,
                                            "plugins": [{"name": NAME, "source": source, "description": plugin["description"]}]},
        ".cursor-plugin/plugin.json": {"name": NAME, "displayName": NAME, **plugin, "author": {"name": OWNER}, "logo": "assets/icon.png"},
        ".codex-plugin/plugin.json": {**plugin, "author": author, "skills": "./skills/", "interface": {
            "displayName": "FFmpeg Skill", "shortDescription": "Edits video and sound on your machine, and checks the result.",
            "longDescription": "Say what should be different and one command does it: cut, join, resize, a vertical frame that follows whoever "
                               "speaks, captions from a file or from the speech, titles, music, clean sound, loudness, a size limit. A talk "
                               "becomes a finished short. Every file is checked before it is called done. It needs FFmpeg and nothing else; "
                               "footage never leaves the machine. The plugin starts the program with npx, which needs Node.js.",
            "category": "Coding", "developerName": OWNER, "websiteUrl": PAGE, "privacyPolicyUrl": more["privacyPolicyUrl"],
            "termsOfServiceUrl": f"{HOME}/blob/main/LICENSE", "logo": "./assets/icon.png",
            "defaultPrompt": ["Make a vertical clip for Reels out of this talk, with captions.",
                              "Take the pauses out of this recording and bring it to -14 LUFS.",
                              "Cut this video to 0:10-0:40 and make it smaller than 10 MB."]}},
        ".agents/plugins/marketplace.json": {"name": NAME, "plugins": [{
            "name": NAME, "source": source, "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"}, "category": "Coding",
            "description": plugin["description"]}]},
        "gemini-extension.json": {"name": NAME, "version": v, "description": plugin["description"]},
        "server.json": {
            "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json", "name": f"io.github.{OWNER}/{NAME}",
            "title": NAME, "description": "Edits video and sound on this machine with FFmpeg, and checks the file. Nothing is uploaded.",
            "repository": {"url": HOME, "source": "github", "id": "1356077516"}, "version": v, "websiteUrl": PAGE,
            "packages": [{"registryType": "npm", "identifier": NAME, "version": v, "transport": {"type": "stdio"},
                          "packageArguments": [{"type": "positional", "value": "mcp"}],
                          "environmentVariables": [{"name": "FFMPEG_SKILL_ROOTS", "isRequired": False,
                                                    "description": "Folders it may read and write in, with : between them (; on Windows)"}]}]},
    }


def set_version(v):
    old = version()
    for name, before, after in (("Cargo.toml", f'\nversion = "{old}"\n', f'\nversion = "{v}"\n'),
                                ("Cargo.lock", f'name = "ffmpeg-skill-rs"\nversion = "{old}"\n', f'name = "ffmpeg-skill-rs"\nversion = "{v}"\n')):
        text = (ROOT / name).read_text(encoding="utf-8")
        if text.count(before) != 1:
            sys.exit(f"{name}: {before.strip()!r} stands there {text.count(before)} times")
        (ROOT / name).write_text(text.replace(before, after), encoding="utf-8")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--version")
    ap.add_argument("--check", action="store_true")
    a = ap.parse_args()
    if a.version:
        if not re.fullmatch(r"\d+\.\d+\.\d+(-(dev|rc\.\d+))?", a.version):
            ap.error("--version is X.Y.Z, X.Y.Z-rc.N or X.Y.Z-dev")
        set_version(a.version)
    old = []
    for name, holds in files(version()).items():
        path, text = ROOT / name, json.dumps(holds, indent=2, ensure_ascii=False) + "\n"
        if name == "server.json" and len(holds["description"]) > 100:
            sys.exit("server.json: the MCP registry takes 100 characters of description")
        if a.check:
            old += [name] if not path.is_file() or path.read_text(encoding="utf-8") != text else []
            continue
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    if old:
        sys.exit(f"{', '.join(old)}: run python3 npm/manifests.py")
    print(version())


if __name__ == "__main__":
    main()
