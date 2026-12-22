#!/usr/bin/env python3
"""Real-world corpus: download public sample videos from many devices/codecs
and run verify.py on them. Files are cached in tests/corpus/ (git-ignored).

Each entry records where it came from, why it is in the corpus, and what
probe.py is expected to say about it, so a regression is a diff, not a vibe.

Usage:
  python3 tests/corpus.py --list
  python3 tests/corpus.py --reference --expect --verify --quick  # offline checkout pilot
  python3 tests/corpus.py --fetch                # download everything (size-capped)
  python3 tests/corpus.py --fetch --only gopro_hero,android_screen
  python3 tests/corpus.py --verify               # verify.py on what is downloaded -> tests/corpus/report.md
  python3 tests/corpus.py --expect --verify --quick --only gopro_hero,android_screen  # require both
  python3 tests/corpus.py --expect               # compare probe output with the expectations in the manifest
  python3 tests/corpus.py --strict --expect --verify --quick  # as the release check: a sample that is not cached fails

--expect and --verify read what is cached. The last line names every selected sample as measured, missing
or failed; a run over part of the manifest passes with some missing, unless --strict or --only asks for them.
"""
import argparse
import hashlib
import json
import re
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEST = ROOT / "tests" / "corpus"
UA = {"User-Agent": "ffmpeg-skill-corpus/0.1 (+https://github.com/kajisho5/ffmpeg-skill)"}

MANIFEST = [
    {"id": "gopro_hero", "url": "https://archive.org/download/grizzly-bear-selfie/GX010743.MP4", "file": "gopro_GX010743.MP4",
     "source": "archive.org grizzly-bear-selfie (user upload)", "why": "GoPro HERO native file: GPMF metadata track, 4:2:0 HEVC/H.264, high bitrate, extra data streams", "max_mb": 260,
     "expect": {"video.codec": ["hevc", "h264"], "audio.channels": 2}},
    {"id": "dji_drone", "url": "https://archive.org/download/dji-0230/DJI_0038.MOV", "file": "dji_DJI_0038.MOV",
     "source": "archive.org dji-0230 (user upload)", "why": "DJI drone .MOV: 4K, D-Log/normal profile, possibly no audio", "max_mb": 200,
     "expect": {"video.codec": ["hevc", "h264"]}},
    {"id": "iphone_mov", "url": "https://archive.org/download/jupiter-canyon/IMG_3179.MOV", "file": "iphone_IMG_3179.MOV",
     "source": "archive.org jupiter-canyon (user upload)", "why": "iPhone .MOV from another device/generation than the local sample", "max_mb": 80,
     "expect": {"video.codec": ["hevc", "h264"]}},
    {"id": "android_screen", "url": "https://archive.org/download/screen-recording-20231223-021623/Screen_Recording_20231223_021623.mp4", "file": "android_screen_1.mp4",
     "source": "archive.org screen-recording-20231223-021623 (local cache only, no declared license)",
     "why": "Android screen recording: variable frame intervals", "max_mb": 20,
     "bytes": 4813176, "sha256": "e1d99ac98aaf859b8db7b4348c0e1a71624b090ed4b6b0eea0022921467f27eb",
     "expect": {"video.codec": "h264", "video.width": 720, "video.height": 1600, "duration": 27.431344},
     "min_frame_gap_spread": 4500},
    {"id": "android_screen2", "url": "https://archive.org/download/screen-recording-20260303-174357-2/Screen_Recording_20260303_174357(2).mp4", "file": "android_screen_2.mp4",
     "source": "archive.org screen-recording-20260303-174357-2", "why": "second Android screen recording", "max_mb": 20, "expect": {}},
    {"id": "hdr10_pattern", "url": "https://archive.org/download/mehanik-hdr10-test-patterns/02.%20White%20%26%20Color%20clipping/02.%20White%20240-1000nits-MaxCLL-1000-MDL-1000.mp4", "file": "hdr10_white_clipping.mp4",
     "source": "archive.org mehanik-hdr10-test-patterns", "why": "HDR10 (PQ, BT.2020) with MaxCLL/MDL metadata: tone-map and tag handling", "max_mb": 60,
     "expect": {"video.hdr": True, "video.color_transfer": "smpte2084"}},
    {"id": "iphone13_4k60", "url": "https://img.photographyblog.com/reviews/apple_iphone_13_pro/sample_images/4K60p.mov", "file": "iphone13pro_4K60p.mov",
     "source": "photographyblog.com iPhone 13 Pro review samples", "why": "iPhone 13 Pro 4K60 .mov (Dolby Vision HLG expected), large frame + high fps", "max_mb": 400,
     "expect": {"video.codec": "hevc", "video.hdr": True}},
    {"id": "blender_tos_720", "url": "https://download.blender.org/demo/movies/ToS/tears_of_steel_720p.mov", "file": "tears_of_steel_720p.mov",
     "source": "Blender Foundation, Tears of Steel (CC-BY 3.0)", "why": "clean H.264 .mov with real dialogue, music and scene cuts for scenes/silence/loudness", "max_mb": 400,
     "expect": {"video.codec": "h264", "audio.channels": 2}},
    {"id": "vp9_hdr", "url": "https://storage.googleapis.com/media.webmproject.org/devsite/vp9/hdr-encoding/strobe_scientist.mkv", "file": "vp9_hdr_strobe_scientist.mkv",
     "source": "webmproject.org VP9 HDR encoding guide", "why": "VP9 10-bit HDR in Matroska: non-HEVC HDR path", "max_mb": 200,
     "expect": {"video.codec": "vp9", "video.hdr": True}},
    {"id": "rtings_24p", "url": "https://www.rtings.com/images/test-materials/2015/305_24p.mp4", "file": "rtings_305_24p.mp4",
     "source": "rtings.com test materials", "why": "24p judder test clip: fps handling", "max_mb": 100, "expect": {"video.fps": 24.0}},
]


# Checked in with the demos: a re-encoded phone recording, not the original camera stream.
# Provenance: demos/footage/README.md. No network or separate copy needed for this subset.
REFERENCE = {"id": "phone_sea", "file": "real_sea.mp4", "bytes": 407759,
             "sha256": "e36142a143db1a1770c72ce7ae1fdb345035e9232f05621ba93859d9509c73c6",
             "expect": {"duration": 4.833333, "video.codec": "hevc", "video.fps": 24.0,
                        "audio.codec": "aac", "audio.channels": 1, "audio.sample_rate": 44100}}


def matches_pin(path: Path, entry: dict) -> bool:
    return "sha256" not in entry or (
        path.stat().st_size == entry["bytes"]
        and hashlib.sha256(path.read_bytes()).hexdigest() == entry["sha256"]
    )


def fetch(entry: dict, force: bool = False) -> Path:
    """Download with a size cap, resume (HTTP Range) and a final length check, so a dropped
    connection never leaves a truncated file that looks complete."""
    DEST.mkdir(parents=True, exist_ok=True)
    out = DEST / entry["file"]
    cap = entry["max_mb"] * 1024 * 1024
    head = urllib.request.urlopen(urllib.request.Request(entry["url"], headers=UA, method="HEAD"), timeout=60)
    total = int(head.headers.get("Content-Length") or 0)
    if total and total > cap:
        raise RuntimeError(f"{entry['id']}: {total / 1e6:.0f} MB exceeds cap {entry['max_mb']} MB")
    if out.exists() and not force and (not total or out.stat().st_size == total):
        if not matches_pin(out, entry):
            raise RuntimeError(f"{entry['id']}: cached file does not match SHA-256; use --force to fetch again")
        return out
    tmp = out.with_suffix(out.suffix + ".part")
    if force and tmp.exists():
        tmp.unlink()
    for attempt in range(5):
        have = tmp.stat().st_size if tmp.exists() else 0
        if total and have >= total:
            break
        headers = dict(UA)
        if have:
            headers["Range"] = f"bytes={have}-"
        try:
            with urllib.request.urlopen(urllib.request.Request(entry["url"], headers=headers), timeout=60) as resp:
                mode = "ab" if have and resp.status == 206 else "wb"
                if mode == "wb":
                    have = 0
                with open(tmp, mode) as fh:
                    while True:
                        chunk = resp.read(1 << 20)
                        if not chunk:
                            break
                        fh.write(chunk)
                        have += len(chunk)
                        if have > cap:
                            raise RuntimeError(f"{entry['id']}: exceeded cap while downloading")
        except (OSError, urllib.error.URLError) as exc:  # noqa: PERF203
            if attempt == 4:
                raise RuntimeError(f"{entry['id']}: download failed after retries: {exc}")
            continue
        if not total:
            break
    size = tmp.stat().st_size if tmp.exists() else 0
    if total and size != total:
        raise RuntimeError(f"{entry['id']}: got {size} of {total} bytes")
    if not matches_pin(tmp, entry):
        raise RuntimeError(f"{entry['id']}: downloaded file does not match the pinned size or SHA-256")
    tmp.replace(out)
    return out


def probe(path: Path) -> dict:
    proc = subprocess.run([sys.executable, str(ROOT / "scripts" / "probe.py"), str(path)], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    return json.loads(proc.stdout) if proc.returncode == 0 else {"error": proc.stderr.strip()[-200:]}


def frame_gap_spread(path: Path) -> int:
    # Use decoded frame PTS in stream time-base ticks, not the two nominal rate fields.
    proc = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_frames",
         "-show_entries", "frame=best_effort_timestamp", "-of", "json", str(path)],
        capture_output=True, text=True, check=True, timeout=60,
    )
    if proc.stderr:
        raise ValueError(proc.stderr.strip())
    timestamps = [int(frame["best_effort_timestamp"]) for frame in json.loads(proc.stdout)["frames"]]
    gaps = [end - start for start, end in zip(timestamps, timestamps[1:])]
    if not gaps or min(gaps) <= 0:
        raise ValueError("not enough strictly increasing video timestamps")
    return max(gaps) - min(gaps)


def failed_files(report: str) -> set:
    """The files of a verify.py report (`## PATH`, then one table row per step) with a failed step."""
    failed, current = set(), None
    for line in report.splitlines():
        if line.startswith("## "):
            current = line[3:].strip()
        elif current and re.match(r"\|[^|]*\|\s*FAIL\s*\|", line):
            failed.add(current)
    return failed


def coverage(entries: list, measured: list, missing: list, failed: set) -> str:
    """The line a release is judged by: every selected sample, by ID, with what became of it."""
    parts = []
    for what, ids in (("selected", [e["id"] for e in entries]), ("measured", measured), ("missing", missing),
                      ("failed", [e["id"] for e in entries if e["id"] in failed])):
        parts.append(f"{what} {len(ids)}" + (f" ({', '.join(ids)})" if ids else ""))
    return "samples: " + "; ".join(parts)


def dig(d: dict, dotted: str):
    cur = d
    for k in dotted.split("."):
        cur = cur.get(k) if isinstance(cur, dict) else None
    return cur


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--fetch", action="store_true")
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--only", help="comma-separated manifest IDs; validation requires every named sample")
    ap.add_argument("--verify", action="store_true")
    ap.add_argument("--expect", action="store_true")
    ap.add_argument("--quick", action="store_true", help="verify --quick")
    ap.add_argument("--strict", action="store_true", help="a selected sample that is not cached fails the run (the release check's rule; --only has it already)")
    reference = ap.add_mutually_exclusive_group()
    reference.add_argument("--reference", action="store_true", help="check the pinned phone clip in the checkout, offline")
    reference.add_argument("--reference-vfr", action="store_true", help="check the cached Android clip offline")
    args = ap.parse_args()
    reference_mode = args.reference or args.reference_vfr
    if reference_mode and (args.fetch or args.force or args.only is not None or args.list or not (args.expect or args.verify)):
        ap.error("reference checks require --expect or --verify and cannot fetch or select other samples")
    source_dir = ROOT / "demos" / "footage" if args.reference else DEST
    if args.reference:
        entries = [REFERENCE]
    elif args.reference_vfr:
        entries = [e for e in MANIFEST if e["id"] == "android_screen"]
    else:
        entries = MANIFEST
    if args.only is not None:
        selected = {part.strip() for part in args.only.split(",")}
        if "" in selected:
            ap.error("--only requires nonempty sample IDs")
        unknown = selected.difference(e["id"] for e in MANIFEST)
        if unknown:
            ap.error("unknown sample IDs: " + ", ".join(sorted(unknown)) + "; see --list")
        entries = [e for e in MANIFEST if e["id"] in selected]
    if args.list or not (args.fetch or args.verify or args.expect):
        for e in entries:
            have = (DEST / e["file"]).exists()
            print(f"{'have' if have else '    '} {e['id']:16s} {e['why'][:70]}\n      {e['source']}")
        return 0
    rc = 0
    if args.fetch:
        for e in entries:
            try:
                p = fetch(e, args.force)
                print(f"ok   {e['id']:16s} {p.stat().st_size / 1e6:6.1f} MB  {p.name}")
            except Exception as exc:  # noqa: BLE001
                print(f"FAIL {e['id']:16s} {exc}")
                rc = 1
    if args.expect or args.verify:
        present = [e for e in entries if (source_dir / e["file"]).is_file()]
        missing = [e["id"] for e in entries if e not in present]
        print(f"cached {len(present)}/{len(entries)} selected samples; missing: {', '.join(missing) or 'none'}")
        if missing and (args.only is not None or args.strict):
            rc = 1
        if not present:
            print(coverage(entries, [], missing, set()))
            if args.reference:
                print("missing reference in checkout")
            elif args.reference_vfr:
                print("missing cached Android reference; run --fetch --only android_screen first")
            else:
                print("no selected sample to measure; check --only and run --fetch first")
            return 1
        usable = []
        failed: set = set()
        unread: set = set()  # failed before anything was measured on it
        for entry in present:
            if "sha256" in entry:
                path = source_dir / entry["file"]
                if not matches_pin(path, entry):
                    print(f"FAIL {entry['id']}: reference size or SHA-256 mismatch")
                    failed.add(entry["id"])
                    rc = 1
                    continue
                print(f"reference {entry['id']}: SHA-256 {entry['sha256']} verified")
            usable.append(entry)
        present = usable
        if not present:
            print(coverage(entries, [], missing, failed))
            return 1
    if args.expect:
        for e in present:
            p = source_dir / e["file"]
            m = probe(p)
            if "error" in m:
                print(f"FAIL {e['id']}: probe failed: {m['error']}")
                failed.add(e["id"])
                unread.add(e["id"])
                rc = 1
                continue
            v = m.get("video") or {}
            a = m.get("audio") or {}
            line = f"{e['id']:16s} {v.get('codec')} {v.get('width')}x{v.get('height')} @{v.get('fps')} {v.get('pix_fmt')} {v.get('hdr_format') or 'SDR'}{' VFR?' if v.get('variable_frame_rate_suspected') else ''} rot={v.get('rotation')} | audio {a.get('codec')} {a.get('channels')}ch | {m.get('duration')}s"
            bad = []
            for key, want in e.get("expect", {}).items():
                got = dig(m, key)
                ok = got in want if isinstance(want, list) else (abs(got - want) < 0.05 if isinstance(want, float) and isinstance(got, (int, float)) else got == want)
                if not ok:
                    bad.append(f"{key}: expected {want}, got {got}")
            minimum_spread = e.get("min_frame_gap_spread")
            if minimum_spread is not None:
                try:
                    spread = frame_gap_spread(p)
                    line += f" | frame interval spread {spread} ticks"
                    if spread < minimum_spread:
                        bad.append(f"frame interval spread: expected at least {minimum_spread} ticks, got {spread}")
                except (OSError, subprocess.SubprocessError, KeyError, TypeError, ValueError) as exc:
                    bad.append(f"could not measure frame intervals: {exc}")
            print(("ok   " if not bad else "DIFF ") + line + (("\n      " + "; ".join(bad)) if bad else ""))
            if bad:
                failed.add(e["id"])
                rc = 1
    if args.verify:
        files = [str(source_dir / e["file"]) for e in present]
        cmd = [sys.executable, str(ROOT / "scripts" / "verify.py")] + files
        if not reference_mode:
            cmd.extend(["--report", str(DEST / "report.md"), "--out", str(DEST / "out"), "--keep"])
        if args.quick:
            cmd.append("--quick")
        proc = subprocess.run(cmd)
        rc |= proc.returncode
        if reference_mode:
            print(f"verify {entries[0]['id']}: {'FAIL' if proc.returncode else 'PASS'}")
        if not reference_mode:
            print(f"report: {DEST / 'report.md'}")
        if proc.returncode:
            report = DEST / "report.md"
            named = failed_files(report.read_text(encoding="utf-8")) if not reference_mode and report.is_file() else set()
            failed.update(e["id"] for e in present if str(source_dir / e["file"]) in named or not named)
    if args.expect or args.verify:
        print(coverage(entries, [e["id"] for e in present if e["id"] not in unread], missing, failed))
        if missing and rc:
            print(f"fetch the missing ones with --fetch --only {','.join(missing)}, or name the samples to check with --only")
    return rc


if __name__ == "__main__":
    sys.exit(main())
