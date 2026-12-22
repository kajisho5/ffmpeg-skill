#!/usr/bin/env python3
"""Declarative edits: describe the whole edit in one project.json and render it
in one command. Change a number, re-render. Non-destructive: sources are never
touched, intermediates live in a work directory.

Project format (all keys optional except clips):
{
  "output": "final.mp4",
  "frame": {"aspect": "9:16", "width": 1080, "fps": 30},
  "clips": [
    {"src": "a.mp4", "in": "0:05", "out": "0:20"},
    {"src": "b.mp4", "in": 3, "out": 12, "speed": 1.25},
    {"src": "c.mp4"}
  ],
  "transition": {"type": "fade", "duration": 0.5},
  "silence": {"threshold": -38, "min_silence": 0.8},
  "captions": {"text": "cues.txt", "srt": null, "animate": "pop", "karaoke": true, "font": "Noto Sans CJK JP", "size": 28, "position": "bottom"},
  "brand": "brand.json",
  "graphics": [
    {"template": "title", "title": "Episode 12", "subtitle": "The math of video", "start": 0, "end": 4},
    {"template": "lower-third", "name": "Ada Lovelace", "title": "Analyst", "start": 5, "end": 11}
  ],
  "overlays": [
    {"logo": true},
    {"text": "Episode 12", "position": "bottom", "start": 1, "end": 5, "fade": 0.3, "box": true},
    {"video": "webcam.mp4", "position": "bottom-right", "scale": 480, "chromakey": "0x00ff00"}
  ],
  "audio": {"voice": "medium", "music": "bed.mp3", "music_volume": -16, "duck": true, "music_fade_out": 2,
            "effects": "sfx.wav", "stems": {"dialogue": 0, "music": -18, "effects": -22}},
  "loudness": {"lufs": -14, "tp": -1},
  "fit": {"duration": 60},
  "export": {"preset": "reels", "normalize": true},   (default for platform presets; false opts out)
  "check": {"platform": "reels"},     ("content": true adds check.py --content's black/frozen/silence rows)
  "chapters": "chapters.txt"            (or [{"at": "0:00", "title": "Intro"}, ...])
}

Stages run in this order: clips (cut) → join → silence → fit → captions →
graphics → overlays → audio → loudness → export → chapters → check. Missing stages are
skipped. "brand" points caption/graphics/overlay at a brand.json (fonts,
colours, logo, safe margin); {"logo": true} in overlays places the brand logo.
An overlay entry draws one of logo, image, text or video (a picture-in-picture
layer, overlay.py --video; "chromakey", "chromakey_similarity" and
"chromakey_blend" key a colour out of that video and need "video"). "scale"
is that layer's width in px for a logo, image or video; a text entry's size
is "font_size", and "scale" on a text entry is refused.

"check" mirrors check.py's own exit code: a delivery-spec FAIL (or check.py
itself failing to run) exits 1, same as running check.py directly would --
the render is not silently reported as successful just because every stage
up to it completed. The output file is still written and `--json`'s
`check` field still carries the full row-by-row result either way. A check
stage with only "content": true runs check.py --content without a platform.
`verified` is every stage's: a stage that completed unverified (an export that
missed its loudness) leaves the render verified false, its steps and notes in
the result.

Examples:
  python3 render.py --init project.json          # write a commented starter project
  python3 render.py project.json                 # render
  python3 render.py project.json --dry-run       # show every command without rendering
  python3 render.py project.json --fast          # preview quality
  python3 render.py project.json --export-timeline edit.xml  # XMEML for Premiere / Resolve
"""
import argparse
import difflib
import hashlib
import re
import json
import os
import shutil
import sys
import tempfile
import time
from fractions import Fraction
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

from export import PRESETS, PLATFORM_OF
from _platforms import PLATFORMS, TP_TOLERANCE_DB, caption_defaults, resolve as resolve_platform
from loudness import LUFS_TOLERANCE
from _common import AUDIO_CODECS, guard_sidecar, write_sidecar, STATE, add_common, aspect_ratio, display_size, frame_size, brand_caption_style, load_brand, apply_common, child_args, die, emit as _emit, info, option_args, probe, require_tool, run, run_tool, place_output, refuse_output_is_input, refuse_unwritten_output, _check_existing_output, fingerprint, PLAN_VERSION, ffmpeg_version, X264_PRESETS
from _common.runner import refuse_outside_roots, as_file, absent_word, path_denied, ENCODE_ENV, HW_ENV, HW_FORCED_ENV, add_hw_orchestrator_args, child_exit_code, found_exe, kept_clause, kept_deliverables, mark_delivered, owned_identity, read_json, refuse_missing_components_first, remember_written, with_flags, kept_output, unwatch_destination, watch_destination, STAGE_ENV
from _common.emit import absorb_stage, audit, json_text, is_output_shape_flag, record_fallback, record_skip, refuse, stderr_records, warn
from _common.decision import brand_asset_files, rebase_project_paths
from _common.probe import AUDIO_MEDIA_EXT
import subprocess
from _contract import CONTRACT_VERSION
from batch import file_key


def _skill_version() -> str:
    """The shipped version, from package.json -- in the cache key so a stage whose implementation
    changed cannot serve back an artifact the old one wrote."""
    try:
        return str(json.loads((Path(__file__).resolve().parent.parent / "package.json")
                              .read_text(encoding="utf-8")).get("version") or "?")
    except (OSError, ValueError):
        return "?"


SKILL_VERSION = _skill_version()

HERE = Path(__file__).resolve().parent
TEMPLATE_DIR = HERE.parent / "templates"
# The placeholders a delivery template carries; a block whose placeholder has no value
# (no --logo, no --title, no cues) is dropped from the filled project rather than rendered empty.
PLACEHOLDERS = ("$INPUT", "$OUTPUT", "$CUES", "$SRT", "$LOGO", "$TITLE", "$BRAND", "$CHAPTERS", "$IMAGE")
# Intermediates follow the delivery's own media kind: an audio-only project (the podcast
# template) must not carry its stages through .mp4 containers.
AUDIO_EXT = frozenset(AUDIO_CODECS)  # the audio-only outputs the tools write, one list (#517)

TEMPLATE = {
    "output": "final.mp4",
    "frame": {"aspect": "16:9", "width": 1920, "fps": 30},
    "clips": [{"src": "REPLACE_ME.mp4", "in": "0:00", "out": "0:30"}],
    "transition": {"type": "fade", "duration": 0.5},
    "silence": None,
    "brand": None,
    "captions": None,
    "graphics": [],
    "overlays": [],
    "audio": None,
    "loudness": {"lufs": -14, "tp": -1},
    "fit": None,
    "export": {"preset": "youtube", "normalize": True},
    "chapters": None,
    "check": {"platform": "youtube"},
}


# Every key render.py reads, per object. Anything else is a refusal rather than a silent no-op:
# a clip "start"/"end" (the spelling titles, graphics and overlays use) rendered the whole clip
# untrimmed, and a mistyped stage name dropped the stage -- both reported as a success (review 9).
OBJECT_KEYS: Dict[str, frozenset] = {
    "project": frozenset({"output", "frame", "clips", "transition", "silence", "brand", "captions",
                          "graphics", "overlays", "audio", "loudness", "fit", "export", "check", "chapters",
                          "audiogram", "template", "snap"}),
    "clips[]": frozenset({"src", "in", "out", "speed", "snap"}),
    # 1.17: beat snapping, forwarded to cut.py for any clip that has in/out
    "snap": frozenset({"to", "tolerance", "min_confidence", "source"}),
    "frame": frozenset({"aspect", "width", "height", "fps", "fit"}),
    "transition": frozenset({"type", "duration"}),
    "silence": frozenset({"threshold", "min_silence", "margin", "margin_lead", "margin_tail"}),
    # 1.16: the picture an audio-only source gets before the rest of the chain can work on it
    "audiogram": frozenset({"image", "image_fit", "style", "position", "vis_height", "opacity",
                            "platform", "title", "color", "background", "width", "height", "fps"}),
    # 1.17.1: fit_size / min_size / fit_size_scope, so a project can state the fit policy the
    # templates now default to (eval 18 cs1 hit "unknown key 'fit_size'" and hand-ran the stages).
    "captions": frozenset({"text", "srt", "ass", "font", "size", "color", "position", "margin",
                           "animate", "highlight_color", "outline", "karaoke", "bold", "box",
                           "lang", "offset", "max_lines", "min_duration",
                           "fit_size", "min_size", "fit_size_scope"}),
    # the 1.14 social templates (sticker/hook/meme) take their own text and timing, so a
    # graphics[] entry can carry them too -- a template that only works from the CLI is not
    # "usable inside a render.py graphics[] entry" (review 12)
    "graphics[]": frozenset({"template", "name", "title", "subtitle", "start", "end", "position",
                             "from", "scale", "primary", "text_color", "lang",
                             "text", "top", "bottom", "duration", "margin", "platform"}),
    # #326: "video" is a fourth layer kind (overlay.py --video), keyed with the chromakey* keys
    "overlays[]": frozenset({"logo", "image", "text", "position", "start", "end", "fade", "opacity",
                             "scale", "font_size", "font", "font_file", "margin", "box", "platform",
                             "video", "chromakey", "chromakey_similarity", "chromakey_blend"}),
    "audio": frozenset({"music", "replace", "music_volume", "fade_in", "fade_out", "music_fade_out",
                        "gain", "duck_amount", "duck_threshold", "duck_attack", "duck_release",
                        "voice", "denoise", "duck", "music_loop", "stereo", "mono", "downmix",
                        "stereo_widen", "effects", "effects_volume", "stems"}),
    "audio.stems": frozenset({"dialogue", "music", "effects"}),
    "chapters[]": frozenset({"at", "title"}),
    "loudness": frozenset({"lufs", "tp"}),
    "fit": frozenset({"duration", "method", "aspect", "fit", "width", "height", "fps", "smooth"}),
    "export": frozenset({"preset", "fit", "crf", "normalize"}),
    "check": frozenset({"platform", "content"}),
}
# Typos difflib cannot see: a clip is trimmed with in/out, not the start/end that time a title.
NEAR_KEYS: Dict[str, Dict[str, str]] = {"clips[]": {"start": "in", "end": "out", "from": "in", "to": "out"},
                                        "audio.stems": {"voice": "dialogue", "speech": "dialogue", "sfx": "effects", "bed": "music"},
                                        "chapters[]": {"start": "at", "time": "at", "name": "title"}}


def template_names() -> List[str]:
    """Every templates/<name>.json that ships with the skill."""
    return sorted(p.stem for p in TEMPLATE_DIR.glob("*.json"))


def load_template(name: str) -> Dict[str, Any]:
    path = TEMPLATE_DIR / f"{name}.json"
    if not path.is_file():
        die(f"unknown template {name!r}", hint="templates: " + ", ".join(template_names()) + " (or 'all')")
    try:
        return read_json(path)
    except (OSError, ValueError) as exc:
        die(f"cannot read template {path}: {exc}")
    return {}


def fill_template(node: Any, values: Dict[str, Any]) -> "tuple":
    """Substitute the $PLACEHOLDERS a template carries; return (filled, complete).

    complete=False means a placeholder in this node had no value, and the caller drops the
    whole block: a template's overlay entry is `{"image": "$LOGO"}`, so a run without --logo
    must lose the overlay entirely rather than render an overlay of nothing."""
    if isinstance(node, str):
        if node in PLACEHOLDERS:
            value = values.get(node)
            return value, value is not None
        return node, True
    if isinstance(node, list):
        kept = []
        for item in node:
            filled, ok = fill_template(item, values)
            if ok:
                kept.append(filled)
        return kept, True
    if isinstance(node, dict):
        out: Dict[str, Any] = {}
        complete = True
        for key, value in node.items():
            filled, ok = fill_template(value, values)
            if not ok:
                complete = False
                continue
            out[key] = filled
        return out, complete
    return node, True


def brand_states_caption_size(path: Optional[str]) -> bool:
    """True only when a brand file actually names a caption size. `--brand` alone says nothing
    about type size -- brand_caption_style() applies no defaults -- so the presence of the flag
    must not switch caption.py's `--fit-size auto` off (review 17 finding 1)."""
    if not path or not os.path.isfile(path):
        return False
    try:
        stated = load_brand(path).get("_stated") or {}
    except SystemExit:
        raise
    except Exception:
        return False
    # BRAND_DEFAULTS always supplies caption.size, so only what the FILE said can answer this
    # (the same reason brand_states_font() exists).
    return brand_caption_style(stated).get("size") is not None


def template_project(name: str, args) -> Dict[str, Any]:
    """One template plus the run's arguments as a ready-to-render project."""
    tpl = load_template(name)
    dest = str((tpl.get("check") or {}).get("platform") or name)
    if args.srt and isinstance(tpl.get("captions"), dict) and "text" in tpl["captions"]:
        cap = {("srt" if k == "text" else k): ("$SRT" if k == "text" else v) for k, v in tpl["captions"].items()}
        tpl["captions"] = cap
    # The caption block's size and margin are the table's, not a literal restated in the JSON:
    # change a destination's safe zone in scripts/_platforms.py and every template follows.
    if isinstance(tpl.get("captions"), dict) and dest in PLATFORMS and PLATFORMS[dest].get("frame"):
        defaults = caption_defaults(dest)
        tpl["captions"]["size"] = defaults["size"]
        tpl["captions"]["margin"] = defaults["margin"]
        for key in ("position", "animate", "outline"):
            tpl["captions"].setdefault(key, defaults[key])
        # 1.17.1: that size is the table's default, not a size anyone asked for, so it must not
        # switch off caption.py's `--fit-size auto` the way a stated --size does -- eval 18 saw a
        # long cue split across two consecutive cues instead of the type shrinking to fit. A
        # template that states "fit_size" wins, and so does a brand file that STATES a caption
        # size (that size is a statement about the look). A brand of colours or a font alone
        # states no size, so it must not stand the fitter down: review 17 finding 1.
        if not brand_states_caption_size(args.brand):
            tpl["captions"].setdefault("fit_size", "on")
    output = args.output or str(template_output(args.input, name, dest))
    values = {
        "$INPUT": os.path.abspath(args.input),
        "$OUTPUT": os.path.abspath(output),
        "$CUES": os.path.abspath(args.cues) if args.cues else None,
        "$SRT": os.path.abspath(args.srt) if args.srt else None,
        "$LOGO": os.path.abspath(args.logo) if args.logo else None,
        "$BRAND": os.path.abspath(args.brand) if args.brand else None,
        "$CHAPTERS": os.path.abspath(args.chapters) if args.chapters else None,
        "$TITLE": args.title,
        "$IMAGE": os.path.abspath(args.image) if args.image else None,
    }
    for flag, path in (("--cues", args.cues), ("--srt", args.srt), ("--logo", args.logo),
                       ("--brand", args.brand), ("--chapters", args.chapters), ("--image", args.image)):
        if path and not os.path.isfile(path):
            die(f"{flag}: file {absent_word(path)}: {path}")
    audiogram = tpl.get("audiogram")
    if isinstance(audiogram, dict) and "$IMAGE" in audiogram.values() and not args.image and not args.write_project:
        # A89: without --image the whole audiogram block was dropped as an unfilled placeholder,
        # so the dry run planned a render with no picture and the real one failed at the export
        # ("input has no video stream"). --write-project still writes the project to edit.
        die(f"--template {name} draws the sound over a still picture and needs --image FILE "
            "(a local file: nothing is fetched and no cover art is invented)",
            hint='for a plain colour behind the waveform, write the project with --write-project and give it '
                 '"audiogram": {"background": COLOUR}')
    proj, _ = fill_template(tpl, values)
    for ov in (proj.get("overlays") or []) if args.logo else []:
        if ov.get("image") == values["$LOGO"]:
            # as wide as overlay.py --logo draws it: at its own width a 1200 px file covered most of the frame
            ov.setdefault("scale", load_brand(args.brand)["logo_scale"])
    if args.fit:
        proj.setdefault("frame", {})["fit"] = args.fit
    return proj


def template_ext(dest: str) -> str:
    """A destination with no frame delivers audio: the podcast template writes .m4a, not .mp4."""
    return ".mp4" if (PLATFORMS.get(dest) or {}).get("frame") else ".m4a"


def template_output(input_path: str, name: str, dest: str) -> Path:
    """Where a template writes when no -o was given: next to the input, named after it and the
    template. One rule for a single template and for a pack, so `--template tiktok` and
    `--template tiktok,x` put their files in the same place (review 12)."""
    stem = Path(input_path).with_suffix("").name
    return Path(input_path).resolve().parent / f"{stem}_{name}{template_ext(dest)}"


def list_templates() -> None:
    """The templates, the destination each delivers to, and the zones its UI covers: a table, or
    under --json one row per template in `templates` (A102: the table was printed under --json)."""
    rows: List[Dict[str, Any]] = []
    if not STATE.json:
        print("%-15s %-11s %-5s %7s  %-10s %s" % ("template", "frame", "fit", "max", "loudness", "safe zones (fraction of the frame)"))
    for name in template_names():
        tpl = load_template(name)
        dest = str((tpl.get("check") or {}).get("platform") or name)
        plat = PLATFORMS.get(dest) or {}
        frame = plat.get("frame")
        spec = plat.get("spec") or {}
        safe = plat.get("safe") or {}
        dur = spec.get("max_duration")
        zones = ", ".join("%s %.2f" % (edge, safe.get(edge, 0)) for edge in ("top", "bottom", "left", "right") if safe.get(edge))
        size = "%dx%d" % (frame["w"], frame["h"]) if frame else "audio"
        fit = str((tpl.get("frame") or {}).get("fit") or "-")
        loud = ("%g LUFS" % spec["lufs"]) if spec.get("lufs") is not None else "-"
        rows.append({"template": name, "destination": dest, "frame": {"width": frame["w"], "height": frame["h"]} if frame else None,
                     "fit": None if fit == "-" else fit, "max_duration": dur, "lufs": spec.get("lufs"),
                     "safe": {edge: safe.get(edge, 0) for edge in ("top", "bottom", "left", "right")}})
        if not STATE.json:
            print("%-15s %-11s %-5s %7s  %-10s %s" % (name, size, fit, ("%gs" % dur) if dur else "-", loud, zones or "none"))
    if STATE.json:
        emit(None, templates=rows, stages=[], check=None)


# `--template all`: every destination a single edit is normally posted to. The podcast template
# is audio-only and youtube-shorts is an alias of shorts, so neither belongs in a video pack.
PACK_DEFAULT = ["tiktok", "reels", "shorts", "youtube", "x", "linkedin", "facebook"]


def expand_templates(value: str) -> List[str]:
    if value.strip() == "all":
        return list(PACK_DEFAULT)
    names = [n.strip() for n in value.split(",") if n.strip()]
    if not names:
        die("--template needs a name, a comma-separated list, or 'all'")
    known = template_names()
    seen: List[str] = []
    for name in names:
        # the spellings people write resolve to the destination they mean, the same way
        # check.py --platform and export.py --preset take them (scripts/_platforms.py)
        if name not in known:
            name = resolve_platform(name) or name
        if name not in known:
            die(f"unknown template {name!r}", hint="templates: " + ", ".join(known) + " (or 'all')")
        if name not in seen:
            seen.append(name)
    return seen


def md_line(text: Any) -> str:
    """Caller text on one Markdown line: each line break (any str.splitlines() boundary) and other
    control character becomes a space, so a file name cannot start a line of its own (A263)."""
    return "".join(" " if (ch in "\x85\u2028\u2029" or ord(ch) < 32 or ord(ch) == 127) else ch for ch in str(text))


def md_cell(text: Any) -> str:
    """Caller text in one cell of a GFM table row: on one line (md_line()), a backslash doubled
    and a '|' escaped as '\\|', so `a | b.mp4` stays in its column. report.py --pack reads the
    escapes back (A263: the columns shifted and passing destinations were reported failed)."""
    return md_line(text).replace("\\", "\\\\").replace("|", "\\|")


def render_pack(names: List[str], args) -> int:
    """The social pack: one edit delivered to every named destination, plus a table of what
    was written. Each destination is a full render (its own frame, captions, loudness, export
    and platform check), so the pack reports per-platform results rather than one verdict."""
    stem = Path(args.input).with_suffix("").name
    outdir = Path(args.output).parent if args.output else Path(args.input).resolve().parent
    # the table is a file this run writes itself (#408): an existing one is refused without
    # --overwrite, before the first destination renders
    if outdir.is_dir():  # a missing folder is the destinations' own refusal (and a dry run's plan)
        side = [v for k, v in vars(args).items() if k != "output" and isinstance(v, str) and os.path.isfile(v)]
        guard_sidecar(str(outdir / f"{stem}_pack.md"), args.input, *side)
    dests = {name: str((load_template(name).get("check") or {}).get("platform") or name) for name in names}
    rows: List[Dict[str, Any]] = []
    outputs: List[str] = []
    failed: List[str] = []
    stopped: List[Dict[str, Any]] = []  # destinations a timeout stopped: {kind, exit_code}
    for name in names:
        # the destination decides the container: an audio-only destination in a pack must not be
        # handed a .mp4 name the single-template form would never have written (review 12)
        dest_out = str(outdir / (stem + "_" + name + template_ext(dests[name])))
        argv = [str(HERE / "render.py"), args.input, "--template", name, "-o", dest_out]
        for flag, value in (("--cues", args.cues), ("--srt", args.srt), ("--logo", args.logo),
                            ("--title", args.title), ("--brand", args.brand), ("--fit", args.fit),
                            ("--chapters", args.chapters), ("--image", args.image),
                            ("--intermediate-preset", args.intermediate_preset)):
            if value:
                argv += option_args(flag, value)
        if STATE.audit_log:
            argv += option_args("--audit-log", STATE.audit_log)  # every destination's records, in the one file asked for
        info(f"→ pack: {name}")
        proc = run_tool(argv + child_args() + ["--json"])
        try:
            doc = json.loads(proc.stdout.strip() or "{}")
        except ValueError:
            doc = {}
        # the child ran with --json, so its planned commands come back in the document: the pack
        # is the one path that writes seven files, and --dry-run has to show all of them
        STATE.commands.extend(text for is_command, text in stderr_records(proc.stderr) if is_command)
        STATE.commands.extend(str(c) for c in (doc.get("commands") or []))
        absorb_stage(name, doc)
        out = doc.get("output") or dest_out
        chk = doc.get("check") or {}
        ok = proc.returncode == 0 and doc.get("status") == "completed"
        probe_doc = doc.get("probe") or {}
        if STATE.dry_run:
            # A dry run encoded nothing and verified nothing. Reading a size off a file left over
            # from an earlier real run, or calling an unrun check "pass", reports a verification
            # result for a run that never happened (review 12).
            rows.append({"platform": name, "file": os.path.basename(out), "path": out,
                         "size_bytes": None, "duration": None, "check": "planned", "ok": bool(ok)})
            continue
        size = os.path.getsize(out) if os.path.exists(out) else 0
        rows.append({"platform": name, "file": os.path.basename(out), "path": out,
                     "size_bytes": size, "duration": probe_doc.get("duration"),
                     # a destination whose check did not run is "not checked", not "pass" (the class of A113)
                     "check": ("pass" if chk.get("ok") else ("%d FAIL" % chk["failed"]) if chk.get("failed") else ("not checked" if ok else "failed")),
                     # #485: a destination over the table's upload limit passes its check with a
                     # WARN; the pack keeps which, so the row is not a bare "pass"
                     "guidance": guidance_warns(chk),
                     "ok": bool(ok)})
        outputs.append(out)
        if not ok:
            failed.append(name)
            err = doc.get("error") or {}
            if err.get("kind") in ("timeout", "interrupted"):
                stopped.append({"kind": err["kind"], "exit_code": child_exit_code(doc, proc.returncode)})
    pack = str(outdir / f"{stem}_pack.md")
    lines = [f"# Social pack — {md_line(stem)}", "",
             "| platform | file | size | duration | check |", "|---|---|---|---|---|"]
    for r in rows:
        dur = f"{r['duration']:.2f} s" if r.get("duration") else "-"
        mb = f"{r['size_bytes'] / 1024 / 1024:.1f} MB" if r.get("size_bytes") else "-"
        verdict = r["check"] + (f" (upload-limit guidance: {'; '.join(r['guidance'])})" if r.get("guidance") else "")
        lines.append("| " + " | ".join(md_cell(c) for c in (r["platform"], r["file"], mb, dur, verdict)) + " |")
    lines += ["", f"{len(rows)} destinations from one edit ({md_line(os.path.basename(args.input))}).",
              "Rendered by ffmpeg-skill; `report.py --pack` turns this table into an HTML report."]
    if not STATE.dry_run:
        if not outdir.is_dir():
            die(f"pack: the output folder {outdir} does not exist, so the table was not written", kind="input",
                pack=rows, outputs=outputs)
        write_sidecar(pack, "\n".join(lines) + "\n")
    info(("[dry-run] would write " if STATE.dry_run else "wrote ") + pack)
    if failed:
        # a destination that was stopped makes the pack a stopped run: its kind and exit code (124,
        # 130/143), as a stage's are render.py's (docs/contract.md); otherwise a verification failure
        die(f"pack: {len(failed)} of {len(rows)} destinations failed: {', '.join(failed)}",
            code=stopped[0]["exit_code"] if stopped else 1, kind=stopped[0]["kind"] if stopped else "verification",
            output=pack, dry_run=STATE.dry_run, pack=rows, outputs=outputs)
    emit(pack, pack=rows, outputs=outputs, stages=["pack"],
         # a destination whose check did not run has no check step: "not checked" is not ok: true
         verification=[{"step": "check", "ok": True, "platform": r["platform"]} for r in rows if r["check"] == "pass"])
    return 0


def check_keys(obj: Any, schema: str, label: str) -> None:
    """Refuse an unrecognised key, naming the object, the key and the nearest valid one. A value
    that is not an object is require_object()'s to refuse, and only where the run reads it."""
    if not isinstance(obj, dict):
        return
    valid = OBJECT_KEYS[schema]
    for key in obj:
        if key in valid:
            continue
        near = NEAR_KEYS.get(schema, {}).get(str(key)) or next(iter(difflib.get_close_matches(str(key), sorted(valid), n=1, cutoff=0.6)), None)
        die(f"{label}: unknown key {key!r}" + (f" (did you mean {near!r}?)" if near
            else f" (valid keys: {', '.join(sorted(valid))})"))


def check_overlay(ov: Any, label: str, rendered: bool = True) -> None:
    """#326: a video layer is one kind of overlay, as overlay.py's --image/--text/--logo/--video
    are one mutually exclusive choice, and the chromakey* keys only act on it. A logo, image and
    text in one entry still draw the first of them, as before; only a combination with the new
    "video" key is refused, so no project 2.8.6 rendered is refused now."""
    if not isinstance(ov, dict):
        return
    if ov.get("video"):
        others = [k for k in ("logo", "image", "text") if ov.get(k)]
        if others:
            die(f"{label}: give one of logo, image, text or video per entry, not video and {others[0]} "
                "(add a second overlays[] entry for the other layer)")
    else:
        keyed = [k for k in ("chromakey", "chromakey_similarity", "chromakey_blend") if ov.get(k) is not None]
        if keyed:
            die(f"{label}: {keyed[0]} keys a colour out of a video layer and needs \"video\" (overlay.py --chromakey needs --video)")
    if rendered and ov.get("video") and ov.get("fade"):
        # A171: overlay.py --video has no fade; the layer was composited with a hard edge. Only a
        # run that composites the layer refuses it: an export or a preview that stops before the
        # overlays never read the entry, and completed
        die(f"{label}: fade fades an image, logo or text layer; a video layer is shown from start to end "
            "without one (drop \"fade\" from this entry)", kind="input")
    if ov.get("chromakey") is None:
        tuned = [k for k in ("chromakey_similarity", "chromakey_blend") if ov.get(k) is not None]
        if tuned:
            die(f"{label}: {tuned[0]} tunes \"chromakey\", which this entry does not set")
    # scale is a layer width (overlay.py --scale). A text entry that carries it used to complete
    # with the default font size, because the text branch never reads the flag.
    if ov.get("text") and not any(ov.get(k) for k in ("logo", "image", "video")) and ov.get("scale") is not None:
        die(f"{label}: scale sizes an image, logo or video layer; text size is font_size", kind="input")


def project_input_files(proj: Dict[str, Any], rel: Any) -> List[str]:
    """Every file a project names as an input: clip sources, music/replace/effects, the brand,
    caption files (a --text value that names an existing file), overlay images, videos and fonts, the
    audiogram image, a beat grid's source and the chapters file. Values of the wrong type are left
    to the stage that reads them."""
    found: List[str] = []

    def add(value: Any, must_exist: bool = False) -> None:
        if isinstance(value, str) and value:
            p = rel(value)
            if not must_exist or os.path.isfile(p):
                found.append(p)

    clips = proj.get("clips")
    for c in clips if isinstance(clips, list) else []:  # a wrong type is validate_project()'s to refuse
        if isinstance(c, dict):
            add(c.get("src"))
            if isinstance(c.get("snap"), dict):
                add(c["snap"].get("source"))
    for key in ("audio", "captions", "audiogram", "snap"):
        if not isinstance(proj.get(key), dict):
            continue
        obj = proj[key]
        if key == "audio":
            for k in ("music", "replace", "effects"):
                add(obj.get(k))
        elif key == "captions":
            add(obj.get("srt"))
            add(obj.get("ass"))
            add(obj.get("text"), must_exist=True)  # inline cue text is not a path
        elif key == "audiogram":
            add(obj.get("image"))
        else:
            add(obj.get("source"))
    add(proj.get("brand"))
    brand = proj.get("brand")
    if isinstance(brand, str) and brand:
        # the brand's own logo and font_file are read by the overlay and caption stages, resolved
        # against the brand file as load_brand() resolves them; an unreadable brand is left to them
        try:
            data = read_json(rel(brand))
        except (OSError, ValueError):
            data = None
        if isinstance(data, dict):
            base = Path(rel(brand)).resolve().parent
            for k in ("logo", "font_file"):
                v = data.get(k)
                if isinstance(v, str) and v and "://" not in v:
                    found.append(v if os.path.isabs(v) else str(base / v))
    add(proj.get("chapters"), must_exist=True)
    overlays = proj.get("overlays")
    for ov in (overlays if isinstance(overlays, list) else []):  # any other type is the overlay stage's to refuse
        if isinstance(ov, dict):
            add(ov.get("image"))
            add(ov.get("video"))
            add(ov.get("font_file"))
    return found


def require_object(obj: Any, label: str) -> None:
    """Refuse a value that is not an object where the run reads it with .get(): "export": "reels"
    in a render, a string frame, a clip written as a bare path. 2.2.1 died there with a traceback
    and nothing on stdout under --json. null, false and {} still ask for nothing."""
    if obj and not isinstance(obj, dict):
        die(f"{label}: must be an object {{...}}, got {type(obj).__name__} {obj!r:.60}")


# the stage that first reads each section; --stop-after before it means the run never reads it
READ_AT = {"transition": "join", "silence": "silence", "fit": "fit", "captions": "captions",
           "graphics": "graphics", "overlays": "overlays", "loudness": "loudness", "export": "export",
           "check": "check"}
_READ_ORDER = ["clips", "join", "silence", "fit", "captions", "graphics", "overlays", "audio", "loudness", "export", "check"]


def _reaches(stage: str, stop_after: Optional[str]) -> bool:
    return not stop_after or _READ_ORDER.index(stage) <= _READ_ORDER.index(stop_after)


def validate_project(proj: Dict[str, Any], timeline: bool = False, stop_after: Optional[str] = None) -> None:
    """Every project error the run would hit, before the first ffmpeg call. A value that is not
    an object is refused only where this run reads it (require_object()): a full render reads
    every stage's section, a transition only between two or more clips and a clip's snap only
    on a clip it cuts; --export-timeline (`timeline`) reads the clips, frame, audio and a
    transition between clips, and only names the other sections in not_exported. 2.2.1 rendered
    a single clip with "transition": "none" and exported "captions": "subs.srt", reading neither,
    and a patch release does not refuse them."""
    check_keys(proj, "project", "project")
    clips = proj.get("clips")
    # the join (or the timeline's dissolves) reads the transition; an audiogram render joins nothing
    several = isinstance(clips, list) and len(clips) > 1 and (timeline or not proj.get("audiogram"))
    read = {"frame", "audio"} | ({"transition"} if several else set())
    if not timeline:
        read |= {"silence", "audiogram", "captions", "loudness", "fit", "export", "check", "snap"}
        # --stop-after ends the run before later stages read their sections: 2.2.1 completed a
        # `--stop-after fit` preview of a project with "captions": "subs.srt", never reading it
        read = {n for n in read if n not in READ_AT or _reaches(READ_AT[n], stop_after)}
    for name in ("frame", "transition", "silence", "audiogram", "captions", "audio", "loudness", "fit", "export", "check", "snap"):
        if name in read:
            require_object(proj.get(name), name)
        check_keys(proj.get(name), name, name)
    check_keys((proj.get("audio") or {}).get("stems"), "audio.stems", "audio.stems")
    # the values the run reads with .get() or as a dict key: a list there was a traceback (A13)
    audio = proj.get("audio")
    if "audio" in read and isinstance(audio, dict):
        require_object(audio.get("stems"), "audio.stems")
    export = proj.get("export")
    if "export" in read and isinstance(export, dict) and export.get("preset") and not isinstance(export["preset"], str):
        die(f"export.preset: must be a preset name (a string), got {type(export['preset']).__name__} "
            f"{export['preset']!r:.60}")
    if isinstance(proj.get("chapters"), list):
        # Every other project error is raised here, before the first ffmpeg call; a chapter typo
        # found inside the last stage costs a whole render and leaves an unchaptered file behind.
        for i, item in enumerate(proj["chapters"]):
            if isinstance(item, dict):
                check_keys(item, "chapters[]", f"chapters[{i}]")
            if not isinstance(item, dict) or item.get("at") is None or not str(item.get("title") or "").strip():
                die(f'chapters[{i}]: needs {{"at": TIME, "title": STR}}')
            # the chapters stage writes one `TIME TITLE` line per chapter for metadata.py, which
            # reads a line break as the end of the chapter (a CR too: the file is read as text) and
            # FFmpeg ends a title at NUL: "Intro\n0:01 Evil" was two chapters, verified (A260)
            bad = next((ch for ch in str(item["title"]) if ch in "\n\r\x00"), None)
            if bad is not None:
                die(f"chapters[{i}].title: holds U+{ord(bad):04X} ({'NUL' if bad == chr(0) else 'a line break'}), which "
                    "a chapter title cannot carry -- a title is one line of text; remove it", kind="input")
    for name in ("clips", "graphics", "overlays"):
        items = proj.get(name)
        if name == "clips" or (not timeline and _reaches(READ_AT[name], stop_after)):  # the export reads only the clips
            if items and not isinstance(items, list):
                die(f"{name}: must be a list of objects [{{...}}], got {type(items).__name__} {items!r:.60}")
            for i, item in enumerate(items or []):
                if not isinstance(item, dict):
                    die(f"{name}[{i}]: must be an object {{...}}, got {type(item).__name__} {item!r:.60}")
        for i, item in enumerate(items if isinstance(items, list) else []):
            check_keys(item, f"{name}[]", f"{name}[{i}]")
            if name == "overlays":
                check_overlay(item, f"overlays[{i}]",
                              rendered=not timeline and _reaches(READ_AT["overlays"], stop_after))
            if name != "clips":
                continue
            # every clip stage starts from rel(c["src"]): without one it was a KeyError traceback
            if not item.get("src"):
                die(f"clips[{i}]: no src")
            if item.get("speed") is not None and not timeline:
                # the clips stage reads float(speed): "fast" or [2] was a traceback there (A13)
                try:
                    spd = float(item["speed"])
                except (TypeError, ValueError):
                    spd = float("nan")
                if not (0 <= spd < float("inf")):
                    die(f"clips[{i}]: speed must be a positive number, got {item['speed']!r:.60}")
            if item.get("snap") is not None:
                # the render reads a clip's snap only on a clip it cuts (in/out), the export never
                if not timeline and (item.get("in") is not None or item.get("out") is not None):
                    require_object(item["snap"], f"clips[{i}].snap")
                    # A93: only the project's own snap.to was checked, so a clip's "beat" (or an
                    # unsupported grid) was read as "not beats" and the cut rendered unsnapped
                    check_snap_to(item["snap"], f"clips[{i}].snap")
                check_keys(item["snap"], "snap", f"clips[{i}].snap")
    if not timeline and "audiogram" in read and proj.get("audiogram") and isinstance(clips, list) and len(clips) > 1:
        # A92: the audiogram stage draws the first clip's sound and the render carries on from
        # that one file: every other clip was cut and then left out of the output without a word
        die(f"audiogram: an audiogram is drawn from one audio source, and this project has {len(clips)} clips "
            "(only the first would be in the output); join them first (join.py) and name the joined file as the one clip")
    chapters = proj.get("chapters")
    if chapters and not isinstance(chapters, (str, list)):
        # A94: a number or an object was handed to metadata.py as a file name by the last stage,
        # after the whole render ("chapters file not found: .../5"). false and 0 are "no chapters",
        # as the stage's own `if ch:` reads them, and stay that
        die(f'chapters: must be a chapters file path or a list of {{"at": TIME, "title": STR}}, got '
            f"{type(chapters).__name__} {chapters!r:.60}")


def check_snap_to(snap: Any, label: str) -> None:
    """Refuse a snap grid other than beats, for the project's `snap` and for a clip's own."""
    if isinstance(snap, dict) and str(snap.get("to") or "") not in ("", "none", "beats"):
        die(f'{label}.to: only "beats" (or "none") is a beat grid this skill can measure, got '
            f'{snap.get("to")!r}', kind="input")


_LAST_DOC: Dict[str, Any] = {}   # the JSON document the most recent sh() child printed

# source_carry for a render (A255): the one picture/sound source of a project with one, and what
# each stage that ran said about the start timecode ("kept", "dropped", None: a stage that compared
# nothing, "unknown": a cache hit whose entry did not keep it). main() resets both.
PROJECT_SOURCE: Dict[str, Any] = {"src": None, "timecode": []}


def _timecode_verdict(doc: Any) -> Optional[str]:
    """What a stage's document says about the start timecode: "kept", "dropped", or None when its
    source_carry compared none."""
    carry = doc.get("source_carry") if isinstance(doc, dict) else None
    if not isinstance(carry, dict):
        return None
    return "dropped" if "timecode" in (carry.get("dropped") or []) else "kept" if "timecode" in (carry.get("kept") or []) else None


def project_source(proj: Dict[str, Any], rel) -> Optional[str]:
    """The project's single picture/sound source -- its clips all one file, and no music,
    replacement or effects track, no video layer and no audiogram picture beside it -- or None,
    when the output mixes several (source_carry is then not compared, as for any tool with two
    sources)."""
    srcs = {os.path.realpath(rel(c["src"])) for c in proj.get("clips") or [] if isinstance(c, dict) and isinstance(c.get("src"), str)}
    audio = proj.get("audio") if isinstance(proj.get("audio"), dict) else {}
    others = [audio.get(k) for k in ("music", "replace", "effects") if audio.get(k)]
    overlays = proj.get("overlays") if isinstance(proj.get("overlays"), list) else []
    others += [ov.get("video") for ov in overlays if isinstance(ov, dict) and ov.get("video")]
    if proj.get("audiogram"):
        others.append("audiogram")  # the picture is the waveform over an image, not the clip's
    return next(iter(srcs)) if len(srcs) == 1 and not others else None


def emit(output: Optional[str], **extra: Any) -> None:
    """emit(), with render.py's source_carry: the stages run as children, so this process never
    probed the project's source as an input and its result carried no source_carry at all, even
    for a one-clip render that lost the source's subtitle track (A255). The source is probed here
    (after the stages' intermediates, which are not sources), so emit() compares it with the
    delivered file. A stage that moves the picture's start writes the label of the frame it starts
    on, which is not the source's: the timecode counts as kept when every stage that compared it
    kept it, as dropped when one dropped it, and is compared with the source's own label when no
    stage said (nothing ran, or a cache entry written before stages' source_carry was kept)."""
    src = PROJECT_SOURCE.get("src")
    if src and output and not STATE.dry_run and os.path.isfile(src) and os.path.isfile(output) \
            and os.path.realpath(src) != os.path.realpath(output) and "source_carry" not in extra:
        STATE.first_input, STATE.video_inputs, STATE.audio_inputs = None, set(), set()
        probe(src)
        said = PROJECT_SOURCE["timecode"]
        if "dropped" in said:
            STATE.expected_timecode = ""
        elif "kept" in said and "unknown" not in said:
            STATE.expected_timecode = (probe(output, role="output").get("timecode") or {}).get("value") or ""
        else:
            STATE.expected_timecode = None
    _emit(output, **extra)


def _refuse_uncached_earlier_stage(stage: str) -> None:
    """--from STAGE promises the earlier stages come from the cache. When one does not, say so
    rather than quietly re-encoding the thing the caller asked to skip."""
    target = CACHE.get("from")
    if not target or stage not in STAGE_ORDER or target not in STAGE_ORDER:
        return
    if STAGE_ORDER.index(stage) < STAGE_ORDER.index(target):
        die(f"--from {target}: the {stage} stage is not in {CACHE['dir']} for this project and "
            "these inputs, so there is nothing to start from. Render once without --from to fill "
            "the cache (note that a different ffmpeg build or skill version never reuses one).",
            kind="input")


def sh(script: str, *argv: Any, extra: List[str] = None, stage: str = None, env: Optional[Dict[str, str]] = None) -> str:
    """Run a sibling script, forwarding --fast / --dry-run, returning its printed output path.

    With --cache and a named `stage`, an identical stage that ran before is served from the
    cache instead of re-encoded. `stages_done` is unchanged either way: a cached stage is still
    a stage that happened.
    """
    if (INTERMEDIATE["preset"] and script in _X264_STAGES and (INTERMEDIATE["scope"] == "all" or stage == "clips")
            and "--preset" not in [str(a) for a in argv] + (extra or [])):
        extra = (extra or []) + ["--preset", INTERMEDIATE["preset"]]
        if not INTERMEDIATE["applied"]:
            info(f"intermediate stages: preset {INTERMEDIATE['preset']} (the {'export' if INTERMEDIATE['scope'] == 'all' else 'join'} "
                 "re-encodes them; --intermediate-preset medium for the stages' own default)")
        INTERMEDIATE["applied"] = True
    full = [str(a) for a in argv] + (extra or [])
    dest = full[full.index("-o") + 1] if "-o" in full[:-1] else None
    key = None
    if stage and CACHE.get("dir") and dest:
        inputs = [a for a in full if os.path.exists(a) and a != dest]
        # The destination is where this stage's answer goes, not part of the question: hashing it
        # would make a second run with the first run's output already on disk miss every time.
        key_args = ["<out>" if a == dest else a for a in full]
        key_files = {a for a in key_args if os.path.exists(a)}  # the files the key hashes, again at the store
        key = cache_key(stage, script, key_args, inputs, dest, key_files)
        _LAST_DOC.clear()
        if cache_lookup(stage, key, dest, Path(script).stem):
            CACHE["hits"].append(stage)
            info(f"→ {script} {stage}: served from --cache")
            # No child ran; the sidecar carries only the recorded fields we can replay.
            _LAST_DOC["cached"] = True
            if not STATE.dry_run:
                remember_written(dest)  # placed by this run, as a stage's own write would be (#415)
                _record_own_stage_file(dest)
            return dest
        CACHE["misses"].append(stage)
        _refuse_uncached_earlier_stage(stage)
    elif stage and CACHE.get("dir"):
        CACHE["misses"].append(stage)
        _cache_miss(stage, "no_output_path")  # nothing names where the artifact goes, so there is nothing to keep
    started = time.time()
    # an earlier render's own stage file in this --work (A98): replaced as this run's own would be.
    # After the cache key, which this does not change.
    own = ["--overwrite"] if not STATE.overwrite and _earlier_own_stage_file(dest) else []
    if own:
        info(f"    {os.path.basename(str(dest))} is an earlier render's own stage file in {_OWN_STAGES['dir']}, unchanged since: replaced")
    cmd = [str(HERE / script)] + [str(a) for a in argv] + (extra or []) + own + child_args() + ["--json"]
    info("→ " + " ".join(os.path.basename(c) if i < 1 else c for i, c in enumerate(cmd[:-1])))
    # a stage that writes outside the work directory (the export writes the delivery itself): what
    # is there now, so a stop while it runs reports a file the stage wrote as kept, not "nothing
    # was written", and never claims the caller's own file (#510)
    # the delivery itself is watched wherever --work is (a --work that holds the output's folder
    # made the export look like an intermediate, #510 review)
    outside = bool(dest) and (not _in_work(dest) or _is_delivery(dest))
    if outside:
        watch_destination(dest)
    proc = run_tool(cmd, env={**os.environ, **env} if env else None)
    for is_command, line in stderr_records(proc.stderr):
        if is_command:
            STATE.commands.append(line)
        elif line.strip():
            info("    " + line)
    try:
        doc = json.loads(proc.stdout.strip() or "{}")
    except ValueError:
        doc = {}
    if proc.returncode != 0:
        # Re-raise the stage's own failure: its kind, exit code and hint are what the caller
        # needs (a timeout inside audio.py is a timeout, not an "input" error of render.py).
        err = doc.get("error") or {}
        extra_fields = {"hint": err["hint"]} if err.get("hint") else {}
        error_extra = absorb_stage(Path(script).stem, doc)  # the stage's reason/details and records ride along
        extra_fields.update(_stage_failure_hw(doc))
        why = err.get('message') or (proc.stderr.strip().splitlines() or ['?'])[-1][:300]
        if kept_deliverables() and err.get("kind") in ("timeout", "interrupted"):
            # a stage after the delivery (chapters, check): the stage's own "nothing was written"
            # is about its own file, while the delivery is on disk (#415)
            why = why.replace("; nothing was written", "") + f" ({kept_clause()})"
            extra_fields.setdefault("output", kept_output())
        elif err.get("kind") in ("timeout", "interrupted") and doc.get("output") and os.path.isfile(str(doc["output"])):
            # the stage was stopped after writing its own deliverable and kept it (export.py's
            # --normalize pass): its message says so, and the file is this run's output too
            extra_fields.setdefault("output", str(doc["output"]))
        die(f"{script} failed: {why}",
            code=int(doc.get("exit_code") or 1), kind=err.get("kind") or "input", stage=script, error_extra=error_extra, **extra_fields)
    _LAST_DOC.clear()
    _LAST_DOC.update(doc if isinstance(doc, dict) else {})
    PROJECT_SOURCE["timecode"].append(_timecode_verdict(doc))
    absorb_stage(Path(script).stem, doc)  # a stage's GPU facts (ran on VideoToolbox, fell back and why) and its diagnostics reach this result
    out_path = str(doc.get("output") or "")
    if not STATE.dry_run:
        # A file a stage of this run wrote is this run's, not someone else's: the chapters stage
        # places its tagged copy over the export's delivery, which the output guard would
        # otherwise refuse as an existing file without --overwrite (#415).
        remember_written(out_path, dest)
        _record_own_stage_file(dest)
    if outside:
        unwatch_destination(dest)
    if key and not STATE.dry_run:
        # the key was made before the child ran: an input, a --brand file's logo or font edited
        # while it ran made an artifact the key does not describe, and putting the old file back
        # (a copy that keeps its mtime) would have served it (#540, as batch's store() does since #537)
        if cache_key(stage, script, key_args, inputs, dest, key_files) != key:
            record_skip(f"cache: the {stage} stage's inputs changed while it ran, so its artifact is not stored "
                        "(the next run makes it again)", "cache_inputs_changed", stage=stage)
        else:
            cache_store(stage, key, out_path or (dest or ""), time.time() - started, doc)
    return out_path


WORK_DIR: Dict[str, Optional[str]] = {"path": None}
DELIVERY: Dict[str, Optional[str]] = {"path": None}  # the render's output path, set in main()


def _is_delivery(path: str) -> bool:
    return bool(DELIVERY["path"]) and os.path.realpath(path) == os.path.realpath(str(DELIVERY["path"]))


def _in_work(path: str) -> bool:
    """Whether `path` is inside this render's work directory."""
    work = WORK_DIR["path"]
    if not work:
        return False
    return os.path.realpath(path).startswith(os.path.realpath(work) + os.sep)


SRT_TRIM_TOLERANCE = 0.25  # seconds the delivery may be shorter than the captioned stage before its SRT is called off-timeline


def deliver_caption_srt(target: Optional[str], made: Optional[Dict[str, Any]], output: str) -> Optional[str]:
    """Put the captions stage's generated SRT at `target` (<output>.srt, guarded before the first
    stage) and return the path, or None with a skip record when it is not delivered: the stage was
    served from the cache (the cache keeps the video only), or a later stage changed the timeline
    (the export trimmed the delivery to a platform's maximum), where the SRT's times are no longer
    the delivery's (#510). Under --dry-run the planned path."""
    if not target or not made:
        return None
    if STATE.dry_run:
        info(f"[dry-run] would deliver the captions' SRT as {target}")
        return target
    if made.get("cached") or not os.path.isfile(made["srt"]):
        record_skip(f"the captions stage's SRT is not delivered: the stage was served from --cache, which keeps its video only",
                    "caption_srt_not_delivered", reason="cached", path=target)
        return None
    trimmed = _LAST_DOC.get("trimmed") if _LAST_DOC.get("trimmed") else None
    if not trimmed:
        before = (probe(made["video"], role="output").get("duration") if os.path.isfile(made["video"]) else None) or 0.0
        after = probe(output, role="output").get("duration") or 0.0
        if before and after and before - after > SRT_TRIM_TOLERANCE:
            trimmed = {"from": round(before, 3), "to": round(after, 3)}
    if trimmed:
        record_skip(f"the captions stage's SRT is not delivered: a later stage changed the timeline (the delivery was trimmed: "
                    f"{trimmed}), so its cue times are not the delivery's", "caption_srt_not_delivered",
                    reason="timeline_changed", path=target, trimmed=trimmed)
        return None
    place_output(made["srt"], target)
    mark_delivered(target, side=True)  # kept after a stop, but not the run's `output` (#510 review)
    info(f"delivered the captions' SRT as {target}")
    return target


def _stage_failure_hw(doc: Any) -> Dict[str, Any]:
    """A failed stage's `encoder` -- the command that failed -- for render's own failure document
    (absorb_stage() has already joined the stage's `hw` to the earlier stages'; a fallback before
    the failure is not lost). die() then adds `hw` for a kind: ffmpeg failure, as a tool's own
    run() failure carries it."""
    if not isinstance(doc, dict):
        return {}
    return {"encoder": doc["encoder"]} if doc.get("encoder") else {}


# ------------------------------------------------------------------ the stage cache (1.17)
#
# Opt-in only: --cache DIR. There is no default directory -- a cache that appears on someone's
# disk without being asked for is a surprise, and this tool's posture is that a plan leaves
# nothing behind.

STAGE_ORDER = ("clips", "audiogram", "join", "silence", "fit", "captions", "graphics",
               "overlays", "audio", "loudness", "export", "chapters")

def _fresh_cache() -> "Dict[str, Any]":
    return {"dir": None, "ffmpeg": None, "hits": [], "misses": [], "miss_reasons": [], "saved_seconds": 0.0,
            "entries": 0, "would_hit": [], "from": None}


# Module-level so sh() can reach it without threading a parameter through every stage. main()
# resets it on entry, so two renders in one process (a test session, an embedding caller) do not
# inherit each other's hit/miss lists.
CACHE: Dict[str, Any] = _fresh_cache()

# The stages whose x264 encode (x265 on the HDR path, which takes the same --preset) is an
# intermediate when an encoding export follows: export.py
# re-encodes their output, so their own `medium` pass bought nothing the delivery keeps. Measured
# on a 30 s 1080p reels render (4 cores): fit 18 s and captions 27 s of a 70 s run at `medium`;
# `veryfast` at the same CRF encodes in about half the time (SSIM 0.997 against `medium`) and
# the export, still `medium`, sets the delivered quality. 2.16: `superfast` (the default since): on
# FFmpeg 8.0.1 the same render took 30 s instead of 33 s with veryfast, SSIM against a lossless
# reference 0.9868 vs 0.9863 (the export decides what is kept); on 6.1 the two took the same time.
# `ultrafast` was faster still (26 s) but measurably worse (0.9814). `--intermediate-preset medium`
# restores the stages' own default.
_X264_STAGES = frozenset({"cut.py", "fit.py", "join.py", "silence.py", "caption.py", "graphics.py", "overlay.py", "waveform.py"})
INTERMEDIATE: Dict[str, Any] = {"preset": None, "applied": False, "scope": "all"}


def _intermediate_used() -> Optional[str]:
    """The preset `intermediate_preset` reports: only once a stage actually received it (a project
    whose only encode is the export reports null)."""
    return INTERMEDIATE["preset"] if INTERMEDIATE["applied"] else None


# Small files this run writes itself and hands to a stage (the inline chapters list's chapters.txt):
# keyed by their whole content, not by file_key()'s mtime, since a new run writes them anew and
# their stage could never hit the cache (A100).
CONTENT_KEYED: set = set()


def _content_hash(path: str) -> str:
    """The same cheap content fingerprint batch.py caches on: name, size, mtime, first and last
    MB. Reused rather than reinvented so one file has one identity across the skill. A file that
    cannot be read keys as "missing" -- recorded (cache_input_unreadable), since two unreadable
    files then share that part of the key. A file in CONTENT_KEYED is keyed by its bytes."""
    try:
        if os.path.abspath(path) in CONTENT_KEYED:
            return "content:" + hashlib.sha1(Path(path).read_bytes(), usedforsecurity=False).hexdigest()
        return file_key(Path(path))
    except (OSError, ValueError) as exc:
        entry = {"code": "cache_input_unreadable", "path": str(path)}
        if not any(all(w.get(k) == v for k, v in entry.items()) for w in STATE.warnings):
            warn(f"cache: could not fingerprint {path} ({exc}); it is keyed as \"missing\"", "cache_input_unreadable",
                 path=str(path), error=str(exc))
        return "missing"


def ffmpeg_banner() -> str:
    """The whole `ffprobe -version` first line, not just major.minor.

    Two 7.1.x builds with different libx264 produce different bytes from the same command, and
    the cache exists to hand back bytes. major.minor cannot tell them apart, so the banner --
    which carries the build string and the configuration's version suffix -- is what goes in the
    key. Unreadable falls back to the parsed pair, which still separates the major releases.
    """
    try:
        out = subprocess.run([found_exe("ffprobe"), "-version"], stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL, text=True, encoding="utf-8", errors="replace", timeout=20).stdout
        first = (out or "").strip().splitlines()
        if first:
            return first[0].strip()
        why = "ffprobe -version printed nothing"
    except (OSError, subprocess.SubprocessError) as exc:
        why = str(exc)
    pair = ".".join(str(n) for n in ffmpeg_version())
    # two builds of one major.minor now share cache entries: say so
    record_fallback(f"cache: the ffmpeg build banner could not be read ({why}); keying on ffmpeg {pair} instead, so builds "
                    "of the same major.minor share entries", "cache_ffmpeg_banner_unreadable", used=pair, error=why)
    return pair


def cache_key(stage: str, script: str, argv: "Sequence[Any]", inputs: "Sequence[str]",
              dest: "Optional[str]" = None, files: "Optional[set]" = None) -> str:
    """sha1 of a canonical description of exactly what this stage is about to do.

    The ffmpeg build banner and the skill version are IN the key, deliberately: a different build
    simply misses rather than being asked to trust an artifact it did not write, and a stage whose
    implementation changed must not serve an old one back.

    `child_args()` is in the key too, and that is not a detail. render.py appends it to every
    stage command AFTER the arguments the stage itself built, and it carries `--fast` -- which
    rewrites the child's preset to veryfast. Without it in the key, `render --cache C --fast`
    stored a draft and the next `render --cache C` served that draft back as the delivery, with
    `cache.hits` presenting it as a legitimate reuse.

    The output's extension is in the key as well (#15): the artifact is stored as `<key><ext>`
    while the sidecar is `<key>.json`, so two runs differing only in container would otherwise
    share one sidecar and invalidate each other on every run.

    `files`: the arguments hashed as files (default: those that exist now). sh() passes the set it
    keyed before the stage ran when it makes the key again after, so a file the stage itself wrote
    beside its output does not change the key (#540).
    """
    payload = {
        "stage": stage, "tool": script,
        "args": [_content_hash(str(a)) if (str(a) in files if files is not None else os.path.exists(str(a))) else str(a)
                 for a in argv],
        "inputs": [{"hash": _content_hash(p)} for p in inputs],
        "child": [a for a in child_args() if a != "--dry-run"],
        "codec": STATE.codec, "ext": Path(dest).suffix if dest else None,
        # what a stage's encoder resolves from: $FFMPEG_SKILL_HW (inherited) and whether the outer
        # command made it explicit (--hw/--no-hw, which reaches export.py too). A GPU encode is not
        # the CPU's bytes, so a --hw artifact is never served to a CPU run or the other way round.
        "hw": [os.environ.get(HW_ENV, "").strip().lower() in ("1", "true", "yes", "on"), os.environ.get(HW_FORCED_ENV) == "1"],
        "ffmpeg": CACHE.get("ffmpeg"), "skill": SKILL_VERSION, "contract": CONTRACT_VERSION,
    }
    if os.environ.get(ENCODE_ENV, "").strip():
        payload["encode_policy"] = os.environ[ENCODE_ENV].strip()  # the house settings a stage's flags default to (#576)
    named = _brand_files_key(argv)
    if named:
        payload["brand_files"] = named  # only with --brand: every other stage's key is unchanged
    return hashlib.sha1(json.dumps(payload, sort_keys=True, ensure_ascii=False).encode(), usedforsecurity=False).hexdigest()


def _brand_files_key(argv: "Sequence[Any]") -> List[Any]:
    """The files a stage's --brand file names (its logo and font_file, resolved as load_brand()
    resolves them): the key hashes the brand file's own bytes, so a font or a logo replaced under
    the same name was served from the cache with the old one drawn (#510's sweep)."""
    out: List[Any] = []
    args = [str(a) for a in argv]
    for i, a in enumerate(args[:-1]):
        if a != "--brand" or not os.path.isfile(args[i + 1]):
            continue
        for key, path in brand_asset_files(args[i + 1]):
            out.append([key, _content_hash(path) if os.path.isfile(path) else None])
    return out


def _cache_miss(stage: str, reason: str, **facts: Any) -> bool:
    """Record why `stage` was not served from the cache (`cache.miss_reasons`); a damaged entry
    (unreadable sidecar, artifact of the wrong size) is also a warning and an audit line in the
    cache directory, because something rewrote or truncated a file this tool wrote."""
    CACHE["miss_reasons"].append(dict({"stage": stage, "reason": reason}, **facts))
    if reason in ("sidecar_corrupt", "artifact_truncated"):
        msg = f"cache: the {stage} entry is damaged ({reason.replace('_', ' ')}); the stage runs again"
        warn(msg, "cache_entry_damaged", stage=stage, reason=reason, **facts)
        audit("cache_entry_damaged", dict({"stage": stage, "reason": reason}, **facts),
              default_path=str(Path(CACHE["dir"]) / ".ffskill-audit.jsonl"))
    return False


def cache_lookup(stage: str, key: str, dest: str, tool: Optional[str] = None) -> bool:
    """Put the cached artifact for `key` at `dest` and return True, or return False on any
    mismatch. A miss is not an error, it is work to do, but it is not silent either: why each
    stage missed is in `cache.miss_reasons` (not_cached, sidecar_missing, artifact_missing,
    sidecar_corrupt, artifact_truncated). A hit replays the stage's recorded result (its
    verification, notes and diagnostics) into this run, as a stage that ran would have."""
    cdir = CACHE.get("dir")
    if not cdir:
        return False
    side = Path(cdir) / f"{key}.json"
    art = Path(cdir) / f"{key}{Path(dest).suffix or '.bin'}"
    if not side.exists() and not art.exists():
        return _cache_miss(stage, "not_cached", key=key)
    if not side.exists():
        return _cache_miss(stage, "sidecar_missing", key=key, artifact=str(art))
    if not art.exists():
        return _cache_miss(stage, "artifact_missing", key=key, sidecar=str(side))
    try:
        meta = json.loads(side.read_text(encoding="utf-8"))
        if not isinstance(meta, dict):
            raise ValueError("not a JSON object")
        expected = int(meta.get("size") or -1)
    except (OSError, ValueError, TypeError) as exc:
        return _cache_miss(stage, "sidecar_corrupt", key=key, sidecar=str(side), error=str(exc))
    actual = art.stat().st_size
    if expected != actual:
        return _cache_miss(stage, "artifact_truncated", key=key, artifact=str(art), expected_size=expected, actual_size=actual)
    if STATE.dry_run:
        CACHE["would_hit"].append(stage)
        return True
    if Path(dest).exists() and not STATE.overwrite and not _earlier_own_stage_file(dest):
        # a file in --work that is not this render's own (the caller's, or one they edited): a hit
        # would unlink it without --overwrite. Run the stage instead, which refuses it by its rule
        return _cache_miss(stage, "destination_not_owned", key=key, destination=str(dest))
    Path(dest).parent.mkdir(parents=True, exist_ok=True)
    try:
        if Path(dest).exists():
            Path(dest).unlink()
        os.link(art, dest)          # a hardlink where the filesystem allows it ...
    except OSError:
        shutil.copy2(art, dest)     # ... and a copy where it does not. Never a move: the cache
    CACHE["saved_seconds"] += float(meta.get("seconds") or 0.0)
    result = meta.get("result")
    # what the stage said about the start timecode, for render's source_carry; an entry written
    # before its source_carry was kept does not say
    PROJECT_SOURCE["timecode"].append(_timecode_verdict(result) if isinstance(result, dict) and "source_carry" in result
                                      else "unknown")
    if isinstance(result, dict):
        _LAST_DOC.update({k: result[k] for k in ("picture", "crop", "placed", "timing") if isinstance(result.get(k), dict)})
        absorb_stage(tool or stage, dict(result, status="completed", dry_run=False))  # tagged as the stage's tool, as a live run is
    else:
        # an entry written before the stage's result was kept: what the stage verified is unknown
        record_skip(f"cache: the {stage} entry predates recorded results, so what that stage verified is not "
                    "known; rerun without --cache to see it", "cache_result_unrecorded", stage=stage)
    return True


def _stage_result(doc: Any) -> Dict[str, Any]:
    """What a cache entry keeps of the stage's own --json document, replayed on a hit."""
    if not isinstance(doc, dict):
        return {}
    kept = {k: doc[k] for k in ("verified", "verification", "notes", "diagnostics", "picture", "crop", "placed", "timing") if k in doc}
    kept["source_carry"] = doc.get("source_carry")  # None too: the stage compared nothing (render's source_carry)
    return kept


def cache_store(stage: str, key: str, produced: str, seconds: float, doc: Any = None) -> None:
    """Keep `produced` for the next run. Never under --dry-run: a plan writes nothing. A store
    that fails is a warning (cache_store_failed), never a failure of the run."""
    cdir = CACHE.get("dir")
    if not cdir or STATE.dry_run or not produced or not os.path.exists(produced):
        return
    art = Path(cdir) / f"{key}{Path(produced).suffix or '.bin'}"
    try:
        shutil.copy2(produced, art)
        Path(cdir, f"{key}.json").write_text(json_text({
            "stage": stage, "ffmpeg": CACHE.get("ffmpeg"), "skill": SKILL_VERSION,
            "created": time.time(), "size": art.stat().st_size, "seconds": round(seconds, 2),
            "artifact": art.name, "result": _stage_result(doc)}, indent=2), encoding="utf-8")
        CACHE["entries"] += 1
    except OSError as exc:
        warn(f"cache: could not store the {stage} artifact ({exc}); the run is unaffected", "cache_store_failed",
             stage=stage, error=str(exc))


def _utc_now() -> str:
    import datetime
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _plan_sha256(path: str) -> Optional[str]:
    try:
        return hashlib.sha256(Path(path).read_bytes()).hexdigest()
    except OSError:
        return None


def _reject_plan(path: str, plan_sha256: Optional[str], reason: str, msg: str, *, hint: Optional[str] = None,
                 **details: Any) -> None:
    """Refuse a plan: one audit record (the plan's `<plan>.audit.jsonl`, or --audit-log), then
    the failure document with `error.reason` and `error.details` -- the plan, its sha256, when it
    was checked, the facts below, and where the audit record went."""
    details = dict({"plan": path, "plan_sha256": plan_sha256, "checked_at": _utc_now()}, **details)
    details["audit_log"] = audit("plan_rejected", dict(details, reason=reason), default_path=path + ".audit.jsonl",
                                 plan_sha256=plan_sha256)
    refuse("input", reason, msg, hint=hint, extra={"plan": path}, **details)


def plan_input_status(inputs: Sequence[Any]) -> List[Dict[str, Any]]:
    """Each fingerprinted plan input against the file as it is now: {path, status: unchanged |
    changed | missing, expected: {size, sha256_head_tail[, sha256_full]}, actual: the same keys
    or "missing"}."""
    rows: List[Dict[str, Any]] = []
    for inp in inputs:
        inp = inp if isinstance(inp, dict) else {"path": inp}
        p = inp.get("path")
        expected = {"size": inp.get("size"), "sha256_head_tail": inp.get("sha256_head_tail")}
        if "sha256_full" in inp:
            expected["sha256_full"] = inp["sha256_full"]
        if not p or not os.path.isfile(str(p)):
            rows.append({"path": p, "status": "missing", "expected": expected, "actual": "missing"})
            continue
        try:
            now = fingerprint(str(p), complete=True) if "sha256_full" in expected else fingerprint(str(p))
        except OSError:
            rows.append({"path": p, "status": "missing", "expected": expected, "actual": "missing"})
            continue
        actual = {key: now[key] for key in expected}
        rows.append({"path": p, "status": "unchanged" if actual == expected else "changed", "expected": expected, "actual": actual})
    return rows


def run_check(output: str, platform: Optional[str], content: bool, extra: Sequence[str] = ()) -> Dict[str, Any]:
    """check.py on `output` for a project's "check" stage or a plan's check step: `platform`
    (or none: check.py's youtube assumption, judgement rows WARN) and `content` (--content).
    Returns check.py's own document; when check.py printed none that parses, a failure document
    in its shape -- status failed, error {kind, reason: check_output_unparsed, message,
    exit_code, stderr_tail} -- so a caller never reads a bare string."""
    cp = run_tool([str(HERE / "check.py"), output] + (["--platform", str(platform)] if platform else [])
                  + (["--content"] if content else []) + list(extra) + ["--json"] + child_args())
    try:
        doc = json.loads(cp.stdout)
    except ValueError:
        doc = None
    if isinstance(doc, dict):
        return doc
    tail = cp.stderr.strip()[-300:]
    msg = "check.py printed no JSON document" + (f": {tail.splitlines()[-1]}" if tail else "")
    warn(f"check: {msg}", "check_output_unparsed", exit_code=cp.returncode)
    return {"status": "failed", "platform": platform, "ok": False,
            "error": {"kind": "timeout" if cp.returncode == 124 else "verification", "reason": "check_output_unparsed",
                      "message": msg, "exit_code": cp.returncode, "stderr_tail": tail}}


def _from_plan_cwd(output: Any) -> Any:
    """A plan's output as an absolute path. execute_plan() has moved into the plan's cwd, so a
    relative one named a file there, and the result reported it to a caller in another directory
    as if it were in theirs (A96)."""
    return os.path.abspath(str(output)) if isinstance(output, str) and output else output


def check_not_run(check_result: Optional[Dict[str, Any]]) -> Optional[str]:
    """Why check.py graded nothing, or None when it did: a document with no FAIL count that is
    failed or carries an error is a check that could not run (an unparsed document, check.py's own
    refusal), not a check the delivery failed (#403: both were reported as "check failed")."""
    if not check_result or check_result.get("failed"):
        return None
    err = check_result.get("error")
    if not err and check_result.get("status") != "failed":
        return None
    return str((err.get("message") if isinstance(err, dict) else err) or "check.py reported status failed with no rows")


def execute_plan(plan: Dict[str, Any], path: str) -> int:
    """Run a plan written by `<tool> --plan FILE`: refuse if any fingerprinted input changed since
    the plan was made (the plan's commands would then describe a different edit), run the tool
    with the planned argv, then the plan's verify steps. --dry-run prints the planned commands.

    Every refusal is `kind: input` with `error.reason` and `error.details` and appends one audit
    record (docs/design-decisions.md, "Nothing happens silently")."""
    digest = _plan_sha256(path)
    audit_path = os.path.abspath(path)
    if plan.get("plan_version") != PLAN_VERSION:
        _reject_plan(path, digest, "plan_version_unsupported",
                     f"{path}: plan_version {plan.get('plan_version')!r} is not {PLAN_VERSION}",
                     plan_version=plan.get("plan_version"), supported=[PLAN_VERSION])
    # the fields below are walked as lists of objects or strings: a wrong type was a traceback
    # with no audit record (A14), and is refused like every other plan error
    for field, want, item in (("inputs", list, None), ("unbound_inputs", list, None), ("verify", list, dict),
                              ("commands", list, str), ("cwd", str, None)):
        value = plan.get(field)
        if value is None:
            continue
        bad = not isinstance(value, want) or (item is not None and not all(isinstance(v, item) for v in value))
        if bad:
            shape = {"inputs": "a list", "unbound_inputs": "a list", "verify": "a list of objects",
                     "commands": "a list of strings", "cwd": "a string"}[field]
            _reject_plan(path, digest, "plan_field_invalid", f"{path}: {field} must be {shape}, got {type(value).__name__}",
                         field=field, field_type=type(value).__name__)
    tool = str(plan.get("tool") or "")
    script = HERE / f"{tool}.py"
    if not re.fullmatch(r"[a-z][a-z0-9_]*", tool) or not script.exists() or tool == "render":
        _reject_plan(path, digest, "plan_unknown_tool", f"{path}: unknown tool {tool!r}", tool=tool)
    unbound = [str(u) for u in (plan.get("unbound_inputs") or [])]
    rows = plan_input_status(plan.get("inputs") or [])
    bad = [r for r in rows if r["status"] != "unchanged"]
    if bad:
        lines = [f"{r['path']}: missing" if r["status"] == "missing" else f"{r['path']}: content changed since the plan was made"
                 for r in bad]
        _reject_plan(path, digest, "plan_inputs_changed",
                     "plan inputs differ from what was planned; re-run the tool with --plan to make a new plan:\n  " + "\n  ".join(lines),
                     hint="plans are bound to the exact input files they were made from",
                     inputs=rows, unbound_inputs=unbound)
    if unbound:
        warn(f"{len(unbound)} plan input(s) did not exist when the plan was made, so nothing checks that they are the files "
             "it was made for: " + ", ".join(unbound), "plan_unbound_inputs", paths=unbound)
    if plan.get("cwd"):
        if not os.path.isdir(plan["cwd"]):
            _reject_plan(path, digest, "plan_cwd_missing",
                         f"plan cwd {plan['cwd']} no longer exists; relative paths in the plan would resolve elsewhere -- re-plan",
                         cwd=plan["cwd"])
        os.chdir(plan["cwd"])
    if not isinstance(plan.get("argv"), list):
        _reject_plan(path, digest, "plan_argv_invalid", f"{path}: argv must be a list", argv_type=type(plan.get("argv")).__name__)
    # a plan an earlier version recorded with --json-brief (A181): the tool is run for its full
    # document, as every plan written now asks for
    argv = [str(a) for a in plan["argv"] if not is_output_shape_flag(str(a))]
    expected_frames = plan.get("sequence_frames_sha256")
    replay_env = None
    if tool == "silence" and "cut_plan" in plan:
        from _common.pacing_edit import plan_digest
        replay_env = dict(os.environ, FFMPEG_SKILL_PACING_PLAN_SHA256=plan_digest(plan["cut_plan"]))
    if tool == "sequence" and expected_frames is None:
        warn("this older sequence plan does not bind the ordered frame list; make a new plan to check it",
             "plan_sequence_unbound")
    elif tool == "sequence":
        if not isinstance(expected_frames, str) or not re.fullmatch(r"[0-9a-f]{64}", expected_frames):
            _reject_plan(audit_path, digest, "plan_field_invalid",
                         "sequence_frames_sha256 must be a SHA-256 digest", field="sequence_frames_sha256")
        from sequence import SEQUENCE_PLAN_ENV, replay_frame_digest
        if STATE.dry_run:
            actual_frames = replay_frame_digest(argv)
            if actual_frames != expected_frames:
                _reject_plan(audit_path, digest, "plan_inputs_changed",
                             "the ordered sequence frames differ from what was planned; make a new plan",
                             expected_frame_digest=expected_frames, actual_frame_digest=actual_frames)
        else:
            replay_env = dict(os.environ, **{SEQUENCE_PLAN_ENV: expected_frames})
    if STATE.dry_run:
        for c in plan.get("commands") or []:
            STATE.commands.append(c)
            info("[dry-run] " + c)
        for step in plan.get("verify") or []:
            if step.get("tool") == "check" and (step.get("platform") or step.get("content") is True):
                record_skip("[dry-run] the plan's check step is not run: there is no output to check yet",
                            "check_dry_run", platform=step.get("platform"), content=step.get("content") is True)
        emit(_from_plan_cwd(plan.get("output")), plan=path, plan_sha256=digest, tool=tool, stages=[tool], check=None,
             unbound_inputs=unbound)
        return 0
    info(f"executing plan {path}: {tool} " + " ".join(argv))
    proc = run_tool([str(script)] + with_flags(argv, child_args() + ["--json"]),
                    env=replay_env)  # before a `--` in the plan's argv
    for is_command, line in stderr_records(proc.stderr):
        if is_command and not line.startswith("[dry-run]"):
            STATE.commands.append(line)
        elif line.strip():
            info("    " + line)
    try:
        doc = json.loads(proc.stdout.strip() or "{}")
    except ValueError:
        doc = {}
    if proc.returncode != 0 or doc.get("status") != "completed":
        err = doc.get("error") or {}
        if replay_env is not None and err.get("reason") == "plan_inputs_changed":
            _reject_plan(audit_path, digest, "plan_inputs_changed", err["message"],
                         **(err.get("details") or {}))
        error_extra = absorb_stage(tool, doc)  # the tool's reason/details and records ride along
        # the tool's exit code is the plan's (124 timeout, 130/143 interrupted), as sh() passes a stage's on
        die(f"{tool} failed while executing the plan: {err.get('message') or proc.stderr.strip()[-300:]}",
            code=child_exit_code(doc, proc.returncode), kind=err.get("kind", "ffmpeg"), plan=path, tool=tool,
            error_extra=error_extra, **_stage_failure_hw(doc))
    absorb_stage(tool, doc)  # the tool's GPU facts (fell back and why, ran on VideoToolbox) and diagnostics reach this result
    output = _from_plan_cwd(doc.get("output") or plan.get("output"))
    check_result = None
    exit_code = 0
    for step in plan.get("verify") or []:
        # a check step names a platform, asks for check.py --content's black/frozen/silence rows
        # ("content": true), or both -- the same keys a project's "check" stage takes
        if step.get("tool") == "check" and (step.get("platform") or step.get("content") is True) and output:
            check_result = run_check(output, step.get("platform"), step.get("content") is True)
            if check_result.get("failed") or check_result.get("status") == "failed" or check_result.get("error"):
                exit_code = 1
        elif step.get("tool") == "check" and not output:
            record_skip("the plan's check step is not run: the tool reported no output", "check_no_output",
                        platform=step.get("platform"))
    # a failed platform check is reported the way the direct path reports it: the tool completed,
    # verified is false, the rows say what to fix (review 6: a plan must not fail harder than the
    # same command run by hand)
    if exit_code:
        failed_rows = [r["check"] for r in (check_result or {}).get("checks", []) if r.get("status") == "FAIL"]
        unrun = check_not_run(check_result)
        info(f"plan done: {output}, but the {check_result.get('platform') or 'content'} check "
             + (f"could not run, so nothing was checked: {unrun}" if unrun else "failed" + (f": {', '.join(failed_rows)}" if failed_rows else "")))
    else:
        advised = guidance_warns(check_result)
        info(f"plan done: {output}" + (" — upload-limit guidance, the uploader checks the current limit: "
                                       + "; ".join(advised) if advised else ""))
    # the tool's own steps (export's loudness, ...) come in through absorb_stage() above, tagged
    # with `stage`, so `verified` is theirs and the check's together
    emit(output, plan=path, plan_sha256=digest, unbound_inputs=unbound, tool=tool, stages=[tool] + (["check"] if check_result else []), check=check_result, tool_result=doc,
         verification=([dict({"step": "check", "ok": not exit_code, "platform": check_result.get("platform")},
                             **({"reason": "not_measured: " + check_not_run(check_result)} if check_not_run(check_result) else {}))]
                       if check_result else []))
    return 0


def frame_from_preset(frame: Dict[str, Any], export: Dict[str, Any]) -> None:
    """Fill frame.width/height from the export preset when the project gave only an aspect.
    Eval 7 (j08 twice, e01 by hand): "frame": {"aspect": "9:16"} with a reels export fitted a
    1280x720 source to 406x720, captions were burned at that size, and export.py upscaled them
    soft. A preset that names a delivery frame of the same aspect is that frame.
    The match is 2.2.1's, looser than aspect_ratio(): `16/9` and `1.78:1` still take a 16:9
    preset's size. A render that hands such a frame.aspect to fit.py fails there, as in 2.2.1;
    one whose own fit.aspect replaces it, or that stops before fit, is sized by this match, and
    a patch release does not change a render 2.2.1 completed."""
    if not frame.get("aspect") or frame.get("width") or frame.get("height"):
        return
    preset = PRESETS.get(str(export.get("preset") or ""), {})
    if not (preset.get("w") and preset.get("h")):
        return
    m = re.fullmatch(r"\s*(\d+(?:\.\d+)?)\s*[:/]\s*(\d+(?:\.\d+)?)\s*", str(frame["aspect"]))
    if not m or float(m.group(2)) == 0:
        return
    if abs(float(m.group(1)) / float(m.group(2)) - preset["w"] / preset["h"]) > 0.01:
        return
    frame["width"], frame["height"] = preset["w"], preset["h"]
    warn(f"frame: {preset['w']}x{preset['h']} from the {export['preset']} export preset (captions and overlays are sized for delivery)",
         "frame_from_export_preset", preset=export["preset"], width=preset["w"], height=preset["h"])


def export_timeline(proj: Dict[str, Any], rel, dest: str, project_path: str) -> int:
    """--export-timeline: the project's cut as an editor timeline, nothing rendered (_common.timeline)."""
    from _common import timeline as tlmod
    fmt = tlmod.FORMATS.get(Path(dest).suffix.lower())
    if not fmt:
        die(f"--export-timeline {dest}: unknown timeline format", kind="input",
            hint="name the file .fcpxml, .xml, .edl or .otio")
    paths = [rel(c["src"]) for c in proj.get("clips") or [] if c.get("src")]
    if (proj.get("audio") or {}).get("music"):
        paths.append(rel(proj["audio"]["music"]))
    brand = None
    guarded: List[str] = []
    if fmt == "xmeml" and proj.get("overlays"):
        overlays = proj["overlays"]
        if not isinstance(overlays, list):
            die(f"overlays: must be a list of objects [{{...}}], got {type(overlays).__name__} {overlays!r:.60}", kind="input")
        if any(isinstance(ov, dict) and (ov.get("logo") or ov.get("image") or ov.get("video")) for ov in overlays) and proj.get("brand"):
            if not isinstance(proj["brand"], str):
                die(f"brand: must be a file path, got {type(proj['brand']).__name__}", kind="input")
            brand_path = rel(proj["brand"])
            brand = load_brand(brand_path)
            guarded.append(brand_path)
        for i, ov in enumerate(overlays):
            if not isinstance(ov, dict):
                die(f"overlays[{i}]: must be an object {{...}}, got {type(ov).__name__} {ov!r:.60}", kind="input")
            if ov.get("logo"):
                if not brand or not brand.get("logo"):
                    die(f"--export-timeline: overlays[{i}]: logo needs a brand.json with a 'logo' entry", kind="input")
                paths.append(brand["logo"])
            elif ov.get("image"):
                if not isinstance(ov["image"], str):
                    die(f"--export-timeline: overlays[{i}].image: must be a file path", kind="input")
                paths.append(rel(ov["image"]))
            elif ov.get("video"):
                if not isinstance(ov["video"], str):
                    die(f"--export-timeline: overlays[{i}].video: must be a file path", kind="input")
                paths.append(rel(ov["video"]))
    probes: Dict[str, Dict[str, Any]] = {}
    for path in paths:
        if path in probes:
            continue  # one ffprobe per file: ten clips of one recording are one probe (A267)
        if not os.path.exists(path):
            die(f"timeline source {absent_word(path)}: {path}")
        probes[path] = probe(path)  # a timeline needs real durations and rates, dry run or not
    # the sequence frame is the one the render would deliver: an aspect-only frame takes its size
    # from the export preset exactly as the render's own frame does. An export that is not an
    # object names no preset here: 2.2.1's export never read it, and validate_project() refuses
    # it only in the render, which reads it.
    frame = dict(proj.get("frame") or {})
    export = proj.get("export")
    frame_from_preset(frame, export if isinstance(export, dict) else {})
    fit = proj.get("fit")
    if isinstance(fit, dict):
        # the render's fit stage reframes the picture with the fit object's aspect, mode, sides
        # and rate, the frame's only where the fit object has none (the render's setdefault), so
        # the sequence takes them by the same rule (#506: frame 16:9 with fit 1:1 rendered a
        # square and exported 1920x1080). One rule for any number of clips (#526): several clips
        # are joined and then fitted by that same fit.py call, and their sequence was the frame's
        # (frame 16:9 with fit 1:1 over two 160x120 clips rendered 120x120 and exported 160x90)
        if fit.get("aspect") and aspect_ratio(str(fit["aspect"])) is None:
            die(f"--export-timeline: fit.aspect {fit['aspect']!r}: use W:H with whole numbers, like 16:9 "
                "(fit.py refuses it too)", kind="input")
        if fit.get("fit") is not None and fit["fit"] not in ("pad", "crop", "blur"):
            die(f"--export-timeline: fit.fit {fit['fit']!r}: use pad, crop or blur (fit.py's --fit)", kind="input")
        frame.update({k: fit[k] for k in ("aspect", "fit", "width", "height", "fps") if fit.get(k) is not None})
    try:
        tl = tlmod.build(dict(proj, frame=frame), probes, rel, brand=brand)
        if isinstance(fit, dict) and fit.get("fps") is not None:
            tl["rate_source"] = "fit.fps"
        text = tlmod.WRITERS[fmt](tl)  # a writer refuses what its format cannot hold (EDL: 999 events, 24 h)
    except tlmod.TimelineError as exc:
        die(f"--export-timeline: {exc}", kind="input")
    report = tlmod.summary(tl, fmt)
    chapter_file = rel(proj["chapters"]) if isinstance(proj.get("chapters"), str) else ""
    guard_sidecar(dest, project_path, chapter_file, *paths, *guarded)
    verification: List[Dict[str, Any]] = []
    if not STATE.dry_run:
        try:
            write_sidecar(dest, text)
        except OSError as exc:
            die(f"cannot write {dest}: {exc}", kind="output")
        verification.append({"step": "parse", "ok": tlmod.parses(dest, fmt)})
    for line in report["not_exported"]:
        info(f"not exported: {line}")
    info(("[dry-run] would write " if STATE.dry_run else "wrote ") +
         f"{dest} ({fmt}, {report['clips']} clips, {report['duration']}s at {report['rate']} fps)")
    emit(dest, timeline=report, verification=verification)
    return 0


def _has_sound(current: str, proj: Dict[str, Any], rel: Any) -> bool:
    """Whether the render carries sound at this point: measured on the intermediate when it
    exists, otherwise (a dry run) from the sources: a clip with an audio stream, music or a
    replacement track."""
    if os.path.exists(current) and not STATE.dry_run:   # a dry run may find an earlier render's file there
        return bool((probe(current).get("audio") or {}).get("codec"))
    au = proj.get("audio") or {}
    if au.get("music") or au.get("replace"):
        return True
    for c in proj.get("clips") or []:
        src = rel(c["src"]) if isinstance(c, dict) and c.get("src") else None
        if not src or not os.path.exists(src) or (probe(src).get("audio") or {}).get("codec"):
            return True
    return False


def cache_report(cache_dir: Optional[str]) -> Optional[Dict[str, Any]]:
    """The result's `cache` object (None without --cache), with its stderr summary line."""
    if not cache_dir:
        return None
    report = {"dir": CACHE["dir"], "ffmpeg": CACHE["ffmpeg"],
              "hits": CACHE["hits"], "misses": CACHE["misses"], "miss_reasons": CACHE["miss_reasons"],
              "saved_seconds": round(CACHE["saved_seconds"], 1),
              "entries": CACHE["entries"]}
    if STATE.dry_run:
        report["would_hit"] = CACHE["would_hit"]
    info(f"cache: {len(CACHE['hits'])} hit(s) ({', '.join(CACHE['hits']) or '-'}), "
         f"{len(CACHE['misses'])} miss(es) ({', '.join(CACHE['misses']) or '-'})")
    return report


# One container family: a copy of an MP4 file named .mov (or .m4v, .m4a, .3gp) is the bytes that
# name says. Every other pair of extensions names two different containers.
ISO_BMFF_EXT = frozenset({".mp4", ".mov", ".m4v", ".m4a", ".3gp"})


def refuse_copied_container(have: str, output: str) -> None:
    """Refuse delivering a file of container `have` (an extension) by copying it to `output`
    under another container's name: with no export stage nothing converts it (A84)."""
    want = Path(output).suffix.lower()
    if have == want or (have in ISO_BMFF_EXT and want in ISO_BMFF_EXT):
        return
    die(f"output {output}: this project has no \"export\" stage, so the delivery is the last stage's "
        f"{have or 'extension-less'} file copied as it is, which the name {want or '(no extension)'} would mislabel -- "
        f"name the output {have or 'with that extension'}, or add an \"export\" stage, which writes the container "
        "its preset names", kind="input", hint=f"\"output\": \"{Path(output).with_suffix(have).name}\"" if have else None)


# A98: the stage files a render with an explicit --work wrote there, {real path: owned_identity()},
# kept in <work>/.ffskill-render-stages.json. A later run with the same --work replaces one of them
# without --overwrite while it is still that file (the overwrite rule's "this run's own file",
# extended to an earlier render of the same work directory); one edited, replaced or never
# written by render is refused as before.
_OWN_STAGES: Dict[str, Any] = {"dir": None, "files": {}, "manifest": None}


def own_stage_files(work: Path, load: bool) -> None:
    """Start this run's record of its stage files in `work`, reading an earlier render's when
    `load` (an explicit --work; the default directory is new every run)."""
    _OWN_STAGES.update(dir=os.path.realpath(str(work)), files={}, manifest=str(work / ".ffskill-render-stages.json") if load else None)
    if load:
        try:
            doc = json.loads(Path(_OWN_STAGES["manifest"]).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            doc = {}
        files = doc.get("files") if isinstance(doc, dict) else None
        if isinstance(files, dict):
            _OWN_STAGES["files"] = {k: v for k, v in files.items() if isinstance(k, str) and isinstance(v, dict)}


def _earlier_own_stage_file(dest: Optional[str]) -> bool:
    """Whether `dest`, a stage's output in the work directory, is a file an earlier render with
    this --work wrote there and nothing has changed since."""
    if not dest or not _OWN_STAGES["manifest"] or not os.path.isfile(dest):
        return False
    real = os.path.realpath(dest)
    if os.path.dirname(real) != _OWN_STAGES["dir"]:
        return False
    expected = _OWN_STAGES["files"].get(real)
    return isinstance(expected, dict) and owned_identity(real) == expected


def _record_own_stage_file(dest: Optional[str]) -> None:
    """Remember a stage file this run put in the --work directory, as it is now. A manifest that
    cannot be written only means the next run refuses that file as before."""
    if STATE.dry_run or not dest or not _OWN_STAGES["manifest"] or not os.path.isfile(dest):
        return
    real = os.path.realpath(dest)
    if os.path.dirname(real) != _OWN_STAGES["dir"]:
        return
    ident = owned_identity(real)
    if ident:
        _OWN_STAGES["files"][real] = ident
        try:
            Path(_OWN_STAGES["manifest"]).write_text(json_text({"files": _OWN_STAGES["files"]}, indent=1), encoding="utf-8")
        except OSError:
            pass


def guidance_warns(check_doc: Optional[Dict[str, Any]]) -> List[str]:
    """The rows of a check result that are over the platform table's upload limit (#485): WARN,
    `basis: guidance`. The check passes with them, so each place that says a check passed names
    them, with the limit, for whoever uploads to compare with the platform's current one."""
    return [f"{r['check']}={r['value']} (expected {r['expected']})" for r in (check_doc or {}).get("checks", [])
            if r.get("basis") == "guidance" and r.get("status") == "WARN"]


def planned_clip_length(clip: Dict[str, Any], src: str, index: int) -> float:
    """A dry run's length of clip `index` before its speed stage: the source's measured length,
    or its in..out range of it (the cut a real run measures does not exist yet). Only when neither
    can be read is the speed planned on a stand-in 10 s, and that is recorded (A97): a plan that
    gave no sign its fit.py --duration came from an invented number read as a measured one."""
    from _common.decision import parse_time
    length = fps = None
    if os.path.isfile(src):
        meta = probe(src)
        length = meta.get("duration") or None
        # hh:mm:ss:ff needs the source's rate, which the real cut reads from the same place
        fps = (meta.get("video") or {}).get("fps") or None
    try:
        start = parse_time(str(clip["in"]), fps) if clip.get("in") is not None else 0.0
        end = parse_time(str(clip["out"]), fps) if clip.get("out") is not None else length
    except ValueError:
        start, end = 0.0, None
    if end is not None and end - start > 0:
        return end - start
    record_skip(f"[dry-run] clip {index}: its length could not be read before the cut exists, so the speed stage is "
                "planned on a stand-in 10 s; a real run measures the cut", "speed_length_placeholder",
                stage="clips", clip=index, path=src, placeholder_seconds=10.0)
    return 10.0


# --compare-project (#442 phase 4): where the new render may differ from the previous one, read
# from the two projects. A key moves frames (TIMELINE), changes the whole picture or sound, or
# changes one layer's or cue's own window; output, check and chapters change no frame or sample.
TIMELINE = ("clips", "transition", "silence", "fit", "frame", "audiogram", "snap")
WHOLE = {"brand": ("picture",), "template": ("picture",), "audio": ("sound",), "loudness": ("sound",),
         "export": ("picture", "sound"), "output": (), "check": (), "chapters": ()}


def _fp(value: Any) -> Any:
    """A project value with each file it names (absolute after the rebase) as that file's
    fingerprint, so a file replaced under the same name is a difference too."""
    if isinstance(value, dict):
        return {k: _fp(v) for k, v in value.items()}
    if isinstance(value, list):
        return [_fp(v) for v in value]
    return file_key(Path(value)) if isinstance(value, str) and os.path.isabs(value) and os.path.isfile(value) else value


def _secs(value: Any, default: Optional[float]) -> Optional[float]:
    from _common.decision import parse_time
    return default if value is None else parse_time(str(value))


def _cues(cap: Any) -> Optional[List[Any]]:
    """The cues a captions block burns, [start, end, text] in the delivered file's time, as
    caption.py times them (auto-timed lines 3 s apart, --offset, --min-duration's lengthening at
    most); None when only caption.py's own run could time them (an ASS file, inline text)."""
    if not isinstance(cap, dict):
        return []
    try:
        if cap.get("srt"):
            from _common import parse_srt
            raw = parse_srt(cap["srt"])
        elif isinstance(cap.get("text"), str) and os.path.isfile(cap["text"]):
            from caption import cue_times_match, _cue_time
            raw, cursor = [], 0.0
            for line in (x for x in Path(cap["text"]).read_text(encoding="utf-8").split("\n") if x.strip()):
                m = cue_times_match(line)
                raw.append((_cue_time(m["a"], None), _cue_time(m["b"], None), m["text"].strip()) if m else (cursor, cursor + 3.0, line.strip()))
                cursor = raw[-1][1]
        else:
            return None
        off, least = float(cap.get("offset") or 0), float(cap.get("min_duration", 1.0))
    except (OSError, ValueError, TypeError):
        return None
    return [[round(s + off, 6), round(max(e, s + least) + off, 6), t] for s, e, t in raw]


def _trim(old: Dict[str, Any], new: Dict[str, Any], end: float) -> "Tuple[List[List[float]], float, Optional[str]]":
    """The spans of the previous render that a later "in" on the first clip and an earlier "out" on
    the last cut out and how far the start moved, or the reason any other timeline change is not."""
    oc, nc = old.get("clips") or [], new.get("clips") or []
    others = [k for k in TIMELINE if k != "clips" and _fp(old.get(k)) != _fp(new.get(k))]
    if others or len(oc) != len(nc):
        return [], 0.0, (", ".join(others) or "clips: a clip added or removed") + " moves frames by more than a declared cut"
    if new.get("silence") or new.get("audiogram") or new.get("snap") or (new.get("fit") or {}).get("duration") is not None:
        return [], 0.0, "clips: a trim under a silence cut, an audiogram, a beat snap or a fit duration moves frames by what that stage measures"
    for i, (a, b) in enumerate(zip(oc, nc)):
        moved = sorted(k for k in set(a) | set(b) if _fp(a.get(k)) != _fp(b.get(k)))
        bad = [k for k in moved if k not in ({"in"} if i == 0 else set()) | ({"out"} if i == len(oc) - 1 else set())]
        if bad:
            return [], 0.0, f"clips[{i}]: {', '.join(bad)} changed; only a later in on the first clip and an earlier out on the last map to a cut"
    try:
        i0, i1, o0, o1 = (_secs(oc[0].get("in"), 0.0), _secs(nc[0].get("in"), 0.0), _secs(oc[-1].get("out"), None), _secs(nc[-1].get("out"), None))
    except ValueError:
        return [], 0.0, "clips: an in or out that is not in seconds or H:MM:SS"
    o0 = probe(oc[-1]["src"]).get("duration") if o0 is None and o1 is not None else o0
    if i1 < i0 or (o1 is None) != (o0 is None) or (o1 is not None and o1 > o0):
        return [], 0.0, "clips: the new cut has frames the previous render does not have, so nothing to compare them with"
    speeds = [float(c.get("speed") or 1) or 1.0 for c in (oc[0], oc[-1])]
    head, removed = (i1 - i0) / speeds[0], []
    if head > 0:
        removed.append([0.0, round(head, 6)])
    if o1 is not None and o1 < o0:
        removed.append([round((o1 - i0) / speeds[0] if len(oc) == 1 else end - (o0 - o1) / speeds[1], 6), end])
    return removed, head, None


def derive_scope(old: Dict[str, Any], new: Dict[str, Any], end: float) -> Dict[str, Any]:
    """check.py's declaration for the change from `old` to `new`: picture and sound spans in the new
    render's time (`end`, the previous render's length, closes an open one), removed spans in the
    previous render's, and `not_derivable`, each difference no span states."""
    diffs: List[Dict[str, Any]] = []
    why: List[str] = []
    removed, shift = [], 0.0
    if any(_fp(old.get(k)) != _fp(new.get(k)) for k in TIMELINE):
        removed, shift, reason = _trim(old, new, end)
        (why.append(reason) if reason else diffs.append({"key": "clips", "removed": removed}))
    spans: Dict[str, List[List[float]]] = {"picture": [], "sound": []}

    def whole(key: str, sides: Sequence[str]) -> None:
        for side in sides:
            spans[side].append([0.0, end])
        diffs.append({"key": key, **{side: "whole" for side in sides}})

    ex = new.get("export") or {}
    normalizes = new.get("loudness") or (ex.get("normalize") if ex.get("normalize") is not None
                                         else resolve_platform(str(ex.get("preset") or "")) in PLATFORM_OF)
    if removed and (new.get("audio") or normalizes):
        whole("clips", ("sound",))  # a bed, a fade or a level measured over the whole file moves with the cut
    for key in sorted(set(old) | set(new)):
        a, b = old.get(key), new.get(key)
        if key in TIMELINE or key in ("captions", "graphics", "overlays"):
            continue
        if key == "brand":
            a, b = ([a, *brand_asset_files(a)] if a else a), ([b, *brand_asset_files(b)] if b else b)
        if _fp(a) == _fp(b):
            continue
        if key not in WHOLE:
            why.append(f"{key}: no rule maps it to a span")
        elif WHOLE[key] or (key == "check" and (old.get("template") or new.get("template"))):
            whole(key, WHOLE[key] or ("picture",))  # a template's captions and layers are placed for its check.platform

    def changed(key: str, windows: List[Any]) -> None:
        got = [list(w) for w in sorted({(max(0.0, w[0]), end if w[1] is None else w[1]) for w in windows if w and (w[1] is None or w[1] >= 0)})]
        spans["picture"].extend(got)
        if got:  # a cue or layer the cut took out whole changes nothing left (an end is a frame it is drawn on)
            diffs.append({"key": key, "picture": got})

    ca, cb = old.get("captions"), new.get("captions")
    if _fp(ca) != _fp(cb) or (removed and cb):
        qa, qb = _cues(ca), _cues(cb)
        if qa is None or qb is None:
            whole("captions", ("picture",))
        else:
            qa = [[round(s - shift, 6), round(e - shift, 6), t] for s, e, t in qa]
            restyled = ca and cb and _fp({k: v for k, v in ca.items() if k not in ("text", "srt")}) != _fp({k: v for k, v in cb.items() if k not in ("text", "srt")})
            moved = [c for c in qa if restyled or c[0] < 0 or c not in qb] + [c for c in qb if restyled or c not in qa]
            if moved:
                changed("captions", [c[:2] for c in moved])
    for kind in ("graphics", "overlays"):
        la, lb = old.get(kind) or [], new.get(kind) or []
        for i in range(max(len(la), len(lb))):
            a, b = (la[i] if i < len(la) else None), (lb[i] if i < len(lb) else None)
            try:
                wa = a and [round(_secs(a.get("start"), 0.0) - shift, 6), None if a.get("end") is None else round(_secs(a["end"], 0.0) - shift, 6)]
                wb = b and [round(_secs(b.get("start"), 0.0), 6), None if b.get("end") is None else round(_secs(b["end"], 0.0), 6)]
            except ValueError:
                why.append(f"{kind}[{i}]: a start or end that is not in seconds or H:MM:SS")
                continue
            same = bool(a and b) and _fp({k: v for k, v in a.items() if k not in ("start", "end")}) == _fp({k: v for k, v in b.items() if k not in ("start", "end")})
            # under a cut a layer is the same over the same frames only when it does not run on its own
            # clock (a video layer's frames, a graphic that fills to the clip's end, a fade or slide
            # that the cut starts part way through); a whole-clip overlay that does not fade is
            if same and all(x.get("start") is None and x.get("end") is None for x in (a, b)):
                same = not removed or (kind == "overlays" and not b.get("video") and not b.get("fade"))
            elif same:
                same = wa == wb and (not removed or (not b.get("video") and b.get("end") is not None and wa[0] >= 0))
            if not same:
                changed(f"{kind}[{i}]", [wa, wb])
    return {"differences": diffs, "not_derivable": why, "removed": removed,
            **{side: [list(w) for w in sorted({tuple(w) for w in spans[side]})] for side in spans}}


def compare_plan(path: str, new: Dict[str, Any]) -> Dict[str, Any]:
    """--compare-project OLD: the previous render (OLD's output) and the derived declaration, or a
    refusal before the first stage (--dry-run too): an edit no span states is not checked on a guess."""
    try:
        old = read_json(path)
    except (OSError, ValueError) as exc:
        die(f"--compare-project: cannot read {path}: {exc}", kind="input")
    if not isinstance(old, dict) or "plan_version" in old:
        die(f"--compare-project {path}: not a render.py project", kind="input")
    validate_project(old)
    base = Path(path).resolve().parent
    old = rebase_project_paths(old, base)
    ref = str(old.get("output") or base / "final.mp4")  # the rebase made a relative output absolute
    if not os.path.isfile(ref):
        die(f"--compare-project: the previous render {absent_word(ref)}: {ref}; render {path} first, or name the project that wrote it",
            kind="input")
    meta = probe(ref)
    if not meta.get("duration") or not (meta.get("video") or meta.get("audio")):
        die(f"--compare-project: the previous render {ref} has no picture or sound of a length ffprobe can read", kind="input")
    scope = derive_scope(old, new, round(float(meta.get("duration") or 0.0), 3))
    if scope["not_derivable"]:
        refuse("input", "project_diff_not_derivable",
               f"--compare-project {path}: the change cannot be stated as spans: " + "; ".join(scope["not_derivable"]),
               hint="render without --compare-project, or make the edit one a span states (a layer, a cue, a trim at either end)",
               project=path, reference=ref, not_derivable=scope["not_derivable"], differences=scope["differences"])
    flag = lambda spans: [f"{s:.3f}-{e:.3f}" for s, e in spans] or ["none"]
    return {"project": os.path.abspath(path), "reference": ref, "differences": scope["differences"],
            "expect_changed": flag(scope["picture"]) if meta.get("video") else None,
            "expect_audio_changed": flag(scope["sound"]) if meta.get("audio") else None,
            "expect_removed": flag(scope["removed"])[:len(scope["removed"])], "check": None, "ok": None}


PREVIEW_LINES = 540  # --preview: the delivered frame's short side, never enlarged


def preview_width(current: str, fit: Dict[str, Any], first: str) -> int:
    """proxy.py's --width for --preview: the frame's short side at PREVIEW_LINES. The frame is the
    written file's in a real run; a dry run's pending file has none, so it is the fit stage's frame
    of the first clip's picture (frame_size), or that picture where nothing sizes it."""
    w, h = display_size((probe(current) if os.path.isfile(current) else {}).get("video") or {})
    if not (w and h):
        w, h = display_size(probe(first).get("video") or {})
        ratio = aspect_ratio(str(fit["aspect"])) if fit.get("aspect") else None
        side = lambda k: int(fit[k]) if str(fit.get(k) or "").isdecimal() else None  # noqa: E731
        if w and h and (ratio or side("width") or side("height")):
            w, h = frame_size(ratio, side("width"), side("height"), w, h)  # the fit stage's own sizing rule
    return 2 * round(w * min(1.0, PREVIEW_LINES / min(w, h)) / 2) if w and h else PREVIEW_LINES


# ------------------------------------------------------------------ the one-pass render (#357)
#
# fit, captions and loudness are planned by their own tools (each stops at its encode and prints
# that command: STAGE_ENV's recipe), against the frame the stage before declares; the export then
# reads the source through their filters, so the picture and the sound are encoded once.
def caption_argv(cap: Dict[str, Any], rel: Any) -> List[Any]:
    """caption.py's arguments for a "captions" block, after its input and -o."""
    for key, flag in (("text", "--text"), ("srt", "--srt"), ("ass", "--ass")):
        if cap.get(key):
            argv: List[Any] = [flag, rel(cap[key])]
            break
    else:
        die("captions needs text, srt or ass")
    for k, flag in (("font", "--font"), ("size", "--size"), ("color", "--color"), ("position", "--position"), ("margin", "--margin"), ("animate", "--animate"), ("highlight_color", "--highlight-color"), ("outline", "--outline"), ("lang", "--lang"), ("offset", "--offset"), ("max_lines", "--max-lines"), ("min_duration", "--min-duration"),
                    ("fit_size", "--fit-size"), ("min_size", "--min-size"), ("fit_size_scope", "--fit-size-scope")):
        if cap.get(k) is not None:
            argv += option_args(flag, cap[k])
    return argv + [flag for k, flag in (("karaoke", "--karaoke"), ("bold", "--bold"), ("box", "--box")) if cap.get(k)]


def export_options(ex: Dict[str, Any], proj: Dict[str, Any], output: str, loudness_stage: bool) -> List[Any]:
    """export.py's arguments for an "export" block, after its input."""
    argv: List[Any] = ["--preset", ex["preset"], "-o", output]
    if ex.get("fit"):
        argv += option_args("--fit", ex["fit"])
    if ex.get("crf") is not None:
        argv += option_args("--crf", ex["crf"])
    normalize = ex.get("normalize")
    if normalize is None and resolve_platform(ex["preset"]) in PLATFORM_OF and not loudness_stage:
        # eval 8: a reels project without the key rendered fully, failed the loudness check and
        # was rendered again; a platform preset with no loudness stage of its own gets the
        # one-export behaviour by default ("normalize": false opts out)
        normalize = True
        warn(f"export: --normalize on by default for the {ex['preset']} preset (set \"normalize\": false to skip)",
             "normalize_on_by_default", preset=ex["preset"])
    if normalize:
        return argv + ["--normalize"]  # one export that meets the platform's loudness (export.py --normalize)
    # export.py normalises a platform preset by default since 4.0.0 (#579): an opt-out, or a
    # loudness stage of the project's own, has to say so or its level is overwritten
    return argv + (["--no-normalize"] if resolve_platform(ex["preset"]) in PLATFORM_OF else [])  # an alias (youtube-shorts) too


def overlay_argv(ov: Dict[str, Any], i: int, rel: Any, brand_args: List[str], platform_args: List[str]) -> List[str]:
    """overlay.py's arguments for overlays[i], after its input and -o: one builder for the staged
    stage and the one-pass render's plan of it."""
    argv: List[str] = []
    if ov.get("logo"):
        argv.append("--logo")
    elif ov.get("image"):
        argv += ["--image", rel(ov["image"])]
    elif ov.get("text"):
        argv += option_args("--text", ov["text"])
    elif ov.get("video"):
        # #326: sized and placed here, after fit, against the frame that ships
        argv += ["--video", rel(ov["video"])]
    else:
        die(f"overlays[{i}] needs logo, image, text or video")
    for k, flag in (("position", "--position"), ("start", "--start"), ("end", "--end"), ("fade", "--fade"), ("opacity", "--opacity"), ("scale", "--scale"), ("font_size", "--font-size"), ("font", "--font"), ("font_file", "--font-file"), ("margin", "--margin"), ("platform", "--platform"),
                    ("chromakey", "--chromakey"), ("chromakey_similarity", "--chromakey-similarity"), ("chromakey_blend", "--chromakey-blend")):
        if ov.get(k) is not None:
            # font_file is a path: the same one project_input_files() guards
            argv += option_args(flag, rel(ov[k]) if k == "font_file" and ov[k] else ov[k])
    if ov.get("box"):
        argv.append("--box")
    # review 12: the overlay stage was the one stage that never heard which destination this
    # is, so a template's top-left logo landed 24 px in -- under TikTok's own status bar.
    return argv + brand_args + ([] if ov.get("platform") else platform_args)


def graphics_argv(g: Dict[str, Any], i: int, brand_args: List[Any], platform_args: List[Any]) -> List[Any]:
    """graphics.py's arguments for graphics[i], after its input and -o; the staged loop and the
    one-pass plan build them here, so the two paths cannot drift apart."""
    if not isinstance(g, dict) or not g.get("template"):
        die(f"graphics[{i}] needs a template")
    argv: List[Any] = option_args("--template", g["template"])
    for k, flag in (("name", "--name"), ("title", "--title"), ("subtitle", "--subtitle"), ("start", "--start"), ("end", "--end"), ("position", "--position"), ("from", "--from"), ("scale", "--scale"), ("primary", "--primary"), ("text_color", "--text-color"), ("lang", "--lang"),
                    ("text", "--text"), ("top", "--top"), ("bottom", "--bottom"), ("duration", "--duration"), ("margin", "--margin"), ("platform", "--platform")):
        if g.get(k) is not None:
            argv += option_args(flag, g[k])
    # the entry's own "platform" is the more specific statement than the template's destination
    return argv + brand_args + ([] if g.get("platform") else platform_args)


def fuse_blocker(proj: Dict[str, Any], args: Any, src: Optional[str], preset: str) -> Optional[str]:
    """Why this project renders stage by stage; None when it renders in one pass."""
    clip = (proj.get("clips") or [None])[0] if len(proj.get("clips") or []) == 1 else None
    meta = probe(src) if src and isinstance(clip, dict) and os.path.isfile(src) else {}
    video = meta.get("video") or {}
    for reason, blocked in (("staged_requested", args.staged), ("cache", args.cache), ("stop_after", args.stop_after),
                            ("preview", args.preview),  # a preview never writes the final, which the one-pass export does
                            ("export_not_a_platform_preset", resolve_platform(preset) not in PLATFORM_OF),
                            ("clips_cut_or_joined", not meta or any(clip.get(k) is not None for k in ("in", "out", "speed"))),
                            *((f"{k}_stage", bool(proj.get(k))) for k in ("audiogram", "silence", "audio")),
                            # a still or text layer reads into the one graph (#357); a moving or keyed one is its own stage
                            ("overlays_stage", any(not isinstance(o, dict) or o.get("video") or o.get("chromakey") for o in proj.get("overlays") or [])),
                            ("source_variable_frame_rate", video.get("variable_frame_rate_suspected")),
                            ("source_rotated_or_anamorphic", video.get("rotation") or video.get("sample_aspect_ratio") not in (None, "1:1")),
                            ("source_hdr", video.get("bt2020_or_hdr")),
                            ("source_subtitle_or_data_streams", meta.get("subtitle_streams") or meta.get("data_streams")),
                            ("source_several_audio_tracks", len(meta.get("audio_streams") or []) > 1)):
        if blocked:
            return reason
    return None


def stage_recipe(script: str, argv: List[Any], **spec: Any) -> Optional[Dict[str, Any]]:
    """The stage's own planned encode, run as the stage would run but stopped before ffmpeg; None
    when the stage refused or failed (the staged path then runs it and reports why)."""
    cmd = [str(HERE / script)] + [str(a) for a in argv] + child_args() + ["--json"]
    info("→ " + " ".join([script] + cmd[1:-1]) + " (planned for the one-pass render)")
    proc = run_tool(cmd, env={**os.environ, STAGE_ENV: json.dumps(dict(spec, recipe=True))})
    for is_command, line in stderr_records(proc.stderr):
        if not is_command and line.strip():
            info("    " + line)
    try:
        doc = json.loads(proc.stdout.strip() or "{}")
    except ValueError:
        doc = {}
    if proc.returncode or doc.get("status") != "recipe":
        return None
    absorb_stage(Path(script).stem, doc)
    return doc


def _option(cmd: List[str], flag: str) -> Optional[str]:
    return cmd[cmd.index(flag) + 1] if flag in cmd[:-1] else None


def _graph_stage(cmd: List[str], src: str, n: str, cur: str, extra_inputs: int) -> "Optional[Tuple[List[List[str]], str, str]]":
    """A stage's planned graph read into the one-pass render's: (its extra inputs' arguments, its
    graph with the main picture read from [cur] and its other inputs numbered after the
    `extra_inputs` already taken, its output label), or None when it is not one graph over `src`
    and stills. Labels are prefixed per stage so two stages' [ov] or [out] do not meet."""
    at = [i for i, a in enumerate(cmd[:-1]) if a == "-i"]
    fc, outs = _option(cmd, "-filter_complex"), [cmd[i + 1] for i, a in enumerate(cmd[:-1]) if a == "-map" and cmd[i + 1].startswith("[")]
    if not at or not fc or len(outs) != 1 or "-af" in cmd or os.path.abspath(cmd[at[0] + 1]) != os.path.abspath(src):
        return None
    inputs = [cmd[at[k - 1] + 2:i] + ["-i", cmd[i + 1]] for k, i in enumerate(at) if k]
    # a looped still never ends: the stage bounds its output with -t (the main input's length), and
    # in the one graph that bound goes on the still itself, or the export would run forever
    bound = _option(cmd[at[-1] + 2:], "-t")
    inputs = [a if "-loop" not in a or "-t" in a[:-2] or not bound else a[:-2] + ["-t", bound] + a[-2:] for a in inputs]

    def label(m: "re.Match[str]") -> str:
        name = m.group(1)
        k = re.fullmatch(r"(\d+):v", name)
        if k:
            return f"[{cur}]" if k.group(1) == "0" else f"[{int(k.group(1)) + extra_inputs}:v]"
        if re.fullmatch(r"\d+(:.*)?", name):
            raise ValueError(name)  # the stage reads a stream other than a picture
        return f"[s{n}_{name}]"
    try:
        graph = re.sub(r"\[([^\]]+)\]", label, fc)
    except ValueError:
        return None
    return inputs, graph, f"s{n}_{outs[0][1:-1]}"


def render_fused(src: str, work: Path, mid: str, fit: Dict[str, Any], fit_argv: List[Any], cap_argv: Optional[List[Any]],
                 ld: Optional[Dict[str, Any]], export_argv: List[Any], output: str,
                 overlay_argvs: "Optional[List[List[Any]]]" = None,
                 graphics_argvs: "Optional[List[List[Any]]]" = None) -> "Tuple[Optional[str], Dict[str, Any]]":
    """(None, the caption stage's report) after the one encode, or (the reason, {}) before any when
    a stage's plan cannot be read into it."""
    meta = probe(src)
    chains: List[str] = []
    planned: Optional[Dict[str, Any]] = None
    if fit_argv:
        doc = stage_recipe("fit.py", [src, "-o", str(work / f"fit{mid}")] + fit_argv, input=src, output=str(work / f"fit{mid}"))
        cmd = (doc or {}).get("command") or []
        if not doc:
            return "fit_not_planned", {}  # fit refused or failed: the staged path runs it and says why
        if any(f in cmd for f in ("-af", "-t", "-ss", "-filter_complex")) or cmd.count("-i") != 1:
            return "fit_not_one_picture_chain", {}  # a retime, a trim, a fade or a graph of its own
        if fit.get("fps") and abs(float(fit["fps"]) - float(meta["video"].get("fps") or 0)) > 1e-3:
            return "fit_changes_frame_rate", {}
        chain = _option(cmd, "-vf") or "null"
        if _option(cmd, "-sws_flags"):  # the enlargement's Lanczos, on fit's own scale filters only
            chain = re.sub(r"scale=([^,;\[]*)", lambda m: m.group(0) if "flags=" in m.group(1) else f"{m.group(0)}:flags={_option(cmd, '-sws_flags')}", chain)
        chains.append(chain)
        src_w, src_h = display_size(meta["video"])
        aspect = aspect_ratio(str(fit["aspect"])) if fit.get("aspect") else None
        w, h = (frame_size(aspect, *(int(fit[k]) if fit.get(k) else None for k in ("width", "height")), src_w, src_h)
                if fit.get("aspect") or fit.get("width") or fit.get("height") else (src_w, src_h))
        planned = {"width": w, "height": h, "sample_aspect_ratio": "1:1", "display_aspect": str(Fraction(w, h)).replace("/", ":"),
                   **{key: _option(cmd, flag) for key, flag in (("pix_fmt", "-pix_fmt"), ("color_space", "-colorspace"),
                                                                ("color_primaries", "-color_primaries"), ("color_transfer", "-color_trc"))
                      if _option(cmd, flag)}}
    # a stage's plan is one more chain, or (captions with emoji drawn as PNGs, a still layer: #357)
    # extra inputs and a graph; from the first graph on, the picture runs through named pads ([IN]
    # is the export's own picture)
    graph: List[str] = []
    extra: List[List[str]] = []
    cur = "IN"

    def take(cmd: List[str], n: str) -> bool:
        nonlocal cur, chains
        if "-filter_complex" not in cmd:
            if "-af" in cmd or cmd.count("-i") != 1:
                return False
            chains.append(_option(cmd, "-vf") or "null")
            return True
        if chains or not graph:
            graph.append(f"[{cur}]{','.join(chains) or 'null'}[g{len(graph)}]")
            cur, chains = f"g{len(graph) - 1}", []
        read = _graph_stage(cmd, src, n, cur, len(extra))
        if read is None:
            return False
        extra.extend(read[0])
        graph.append(read[1])
        cur = read[2]
        return True

    report: Dict[str, Any] = {}
    if cap_argv:
        out = str(work / f"captioned{mid}")
        doc = stage_recipe("caption.py", [src, "-o", out] + cap_argv, input=src, output=out, meta=planned)
        if not doc:
            return "captions_not_planned", {}
        if not take(doc.get("command") or [], "c"):
            return "captions_not_one_picture_chain", {}  # a sound filter, or a graph over another stream
        report = doc.get("caption") or {}
    # in the staged order: captions, graphics, overlays; each plan refused or failed, or reading
    # another stream, sends the render to the staged path, which runs it and says why
    for i, g_argv in enumerate(graphics_argvs or []):
        out = str(work / f"graphics{i:02d}{mid}")
        doc = stage_recipe("graphics.py", [src, "-o", out] + g_argv, input=src, output=out, meta=planned)
        if not doc or not take(doc.get("command") or [], f"g{i}"):
            return "graphics_stage", {}
    for i, ov_argv in enumerate(overlay_argvs or []):
        out = str(work / f"overlay{i:02d}{mid}")
        doc = stage_recipe("overlay.py", [src, "-o", out] + ov_argv, input=src, output=out, meta=planned)
        if not doc or not take(doc.get("command") or [], f"o{i}"):
            return "overlays_stage", {}
    if graph and chains:
        graph.append(f"[{cur}]{','.join(chains)}[g{len(graph)}]")
        cur, chains = f"g{len(graph) - 1}", []
    af = None
    if ld and (meta.get("audio") or {}).get("codec"):
        out = str(work / f"loudnorm{mid}")
        argv = [src, "-o", out] + [a for k in ("lufs", "tp") if ld.get(k) is not None for a in option_args(f"--{k}", ld[k])]
        af = _option((stage_recipe("loudness.py", argv, input=src, output=out) or {}).get("command") or [], "-af")
        if not af:
            return "loudness_not_planned", {}
    sh("export.py", src, *export_argv, stage="export",
       env={STAGE_ENV: json.dumps({"input": src, "output": output, "meta": planned, "vf": ",".join(chains) or None, "af": af,
                                   **({"graph": ";".join(graph), "graph_out": cur, "inputs": extra} if graph else {})})})
    if ld and af and isinstance(_LAST_DOC.get("loudness"), dict) and not STATE.dry_run:
        # loudness.py's own check, on the delivery the export measured: the stage wrote no file of its own
        m, want = _LAST_DOC["loudness"], {k: float(default if ld.get(key) is None else ld[key]) for k, key, default in (("lufs", "lufs", -14.0), ("tp_max", "tp", -1.0))}
        absorb_stage("loudness", {"status": "completed", "verification": [{
            "step": "loudness", "property": "loudness", "stage": "loudness", "provenance": "user_specified", "measured_on": "delivery",
            "ok": abs(m["lufs"] - want["lufs"]) <= LUFS_TOLERANCE and m["tp"] <= want["tp_max"] + TP_TOLERANCE_DB, "expected": want,
            "measured": {"lufs": m["lufs"], "tp": m["tp"]}, "tolerance": {"lufs": LUFS_TOLERANCE, "tp": TP_TOLERANCE_DB}}]})
    return None, report


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("project", nargs="?", help="project.json, or a plan.json written by <tool> --plan")
    ap.add_argument("--init", metavar="FILE", help="write a starter project file and exit")
    ap.add_argument("--work", help="work directory for intermediates (default: <output>_work)")
    ap.add_argument("--keep", action="store_true", help="keep intermediates (default: kept only when --work is given)")
    ap.add_argument("--cache", metavar="DIR",
                    help="reuse the artifacts of identical stages from a previous run. Opt-in: "
                         "there is no default directory. The ffmpeg version and the skill version "
                         "are part of every key, so a cache never crosses either.")
    ap.add_argument("--from", dest="from_stage", metavar="STAGE",
                    choices=list(STAGE_ORDER),
                    help="start at this stage, taking every earlier one from --cache; refuses if "
                         "one of them is not there")
    ap.add_argument("--export-timeline", metavar="FILE",
                    help="export an editor timeline (.fcpxml, .xml, .edl or .otio) without rendering media. "
                         "The result lists the project elements omitted by the format.")
    ap.add_argument("--audit-log", metavar="FILE",
                    help="append the audit records of this run (a refused plan, a lock taken over, ...) to FILE as JSON lines; "
                         "default for a refused plan: <plan>.audit.jsonl next to it. A record that cannot be written is a "
                         "warning, never a failure")
    ap.add_argument("--intermediate-preset", default="superfast", choices=X264_PRESETS,
                    help="x264/x265 preset of the stages before an encoding export, and of the clip cuts before a join of 2+ clips "
                         "(default superfast: a later stage re-encodes them); medium = the stages' own default. "
                         "Not used with --stop-after before that stage, with --fast, or for a copy export")
    ap.add_argument("--compare-project", metavar="OLD.json",
                    help="the project of the previous render (its output is the reference): the change the two projects "
                         "differ by becomes check.py's --expect-changed/--expect-audio-changed/--expect-removed, checked "
                         "after the render; an edit no span states is refused before the first stage")
    ap.add_argument("--staged", action="store_true",
                    help="one file per stage; else one uncut clip with only fit, captions and loudness before a platform export is encoded once (render_path)")
    ap.add_argument("--preview", action="store_true",
                    help="render the whole project as the final is laid out, then a small fast encode of it, the short side at "
                         f"{PREVIEW_LINES} px to <output>_preview.mp4; the final output is not written, the check stage not run")
    ap.add_argument("--stop-after", choices=["clips", "join", "silence", "fit", "captions", "graphics", "overlays", "audio", "loudness", "export"], help="stop after this stage (for iterating)")
    tpl = ap.add_argument_group("delivery templates (one command per destination)")
    tpl.add_argument("--template", metavar="NAME", help="render INPUT with a shipped template: " + ", ".join(template_names())
                                                        + ", a comma-separated list, or 'all' (the social pack)")
    tpl.add_argument("--list-templates", action="store_true", help="print the templates with their frames, limits and safe zones, and exit")
    tpl.add_argument("--cues", help="cue file for the template's captions (caption.py --text format)")
    tpl.add_argument("--srt", help="SRT file for the template's captions instead of --cues")
    tpl.add_argument("--logo", help="logo image the template overlays")
    tpl.add_argument("--title", help="title text for the template's opening card / lower third")
    tpl.add_argument("--brand", help="brand.json the template's captions, graphics and overlays use")
    tpl.add_argument("--chapters", help="chapter file (podcast template)")
    tpl.add_argument("--image", help="still image behind the visualisation (audiogram template); a local file, nothing is fetched")
    tpl.add_argument("--fit", choices=["crop", "pad", "blur"], help="override how the template reaches its aspect")
    tpl.add_argument("-o", "--output", help="output file (default: next to the input, <input>_<template>.mp4, "
                                            "or .m4a for an audio-only destination); for a list of templates "
                                            "or 'all' its directory is where the pack is written")
    tpl.add_argument("--write-project", metavar="FILE", help="write the filled project.json for editing and stop (no render)")
    add_common(ap)
    add_hw_orchestrator_args(ap)
    args = ap.parse_args()
    apply_common(args)
    PROJECT_SOURCE.update(src=None, timecode=[])
    WORK_DIR["path"] = None
    DELIVERY["path"] = None
    STATE.audit_log = as_file(args.audit_log) if args.audit_log else None
    for written in (args.work, args.cache, args.audit_log):  # written by this process itself (#572)
        if written:  # by its absolute name: "pipe:x" and "-" are a directory or a file here, not a stream
            refuse_outside_roots(as_file(written), "output")

    if args.compare_project and (args.stop_after or args.export_timeline or args.write_project or args.init or args.list_templates):
        die("--compare-project checks a delivered render against the previous one: it does not combine with --stop-after, "
            "--export-timeline, --write-project, --init or --list-templates, which deliver none")
    for flag, value in (("--stop-after", args.stop_after), ("--export-timeline", args.export_timeline),
                        ("--write-project", args.write_project), ("--init", args.init), ("--list-templates", args.list_templates),
                        ("--compare-project", args.compare_project)):
        if args.preview and value:  # a preview is small and unchecked: no full-size render for --compare-project's check
            die(f"--preview renders the whole project small; {flag} " + ("checks a full-size delivered render, and a preview "
                "is a small one no check runs on" if flag == "--compare-project" else "makes no such render"), kind="input")
    if args.list_templates:
        list_templates()
        return 0
    if args.init:
        guard_sidecar(args.init)
        if not STATE.dry_run:
            write_sidecar(args.init, json_text(TEMPLATE, indent=2) + "\n")
        info(f"wrote {args.init}; edit clips/src and run: render.py {args.init}")
        # the path alone, or under --json the document every other mode prints (A102)
        emit(args.init, stages=[], check=None)
        return 0
    if not args.project:
        die("give a project.json (or --init FILE, or --template NAME INPUT)")
    if STATE.plan:
        die("render.py has no --plan: the project file is the plan (use --dry-run to preview it)")
    if args.template:
        # `render.py --template tiktok talk.mp4 ...`: the positional is the footage, not a project.
        args.input = args.project
        if not os.path.isfile(args.input):
            die(f"input {absent_word(args.input)}: {args.input}")
        names = expand_templates(args.template)
        if len(names) > 1:
            if args.write_project:
                die("--write-project writes one project; name a single template")
            # A85: a pack runs one full render per destination and handed none of these to them,
            # so --stop-after did not stop, --cache was not read and --work/--keep kept nothing
            for flag, value in (("--stop-after", args.stop_after), ("--cache", args.cache), ("--from", args.from_stage),
                                ("--work", args.work), ("--keep", args.keep), ("--export-timeline", args.export_timeline),
                                ("--compare-project", args.compare_project),
                                ("--preview", args.preview)):
                if value:
                    die(f"{flag} applies to one render, and --template {args.template} is a pack of {len(names)} "
                        f"({', '.join(names)}), each a full render of its own: name a single template to use {flag}")
            return render_pack(names, args)
        proj: Dict[str, Any] = template_project(names[0], args)
        base = Path.cwd()
    else:
        for flag, value in (("--cues", args.cues), ("--srt", args.srt), ("--logo", args.logo),
                            ("--title", args.title), ("--brand", args.brand), ("--chapters", args.chapters),
                            ("--image", args.image), ("--fit", args.fit), ("--write-project", args.write_project)):
            if value:
                die(f"{flag} belongs to --template NAME INPUT; a project.json states it in the project itself")
        try:
            # read_json(): nesting too deep is a ValueError too, refused here, not a RecursionError
            proj = read_json(args.project)
        except (OSError, ValueError) as exc:
            die(f"cannot read project: {exc}", kind="input")
        if not isinstance(proj, dict):
            die(f"{args.project}: not a project or plan object (top level is {type(proj).__name__})")
        if "plan_version" in proj:
            if args.compare_project:
                die("--compare-project compares two render.py projects; a plan runs one tool")
            if args.preview:
                die("--preview renders a project; a saved plan runs its own commands as written", kind="input")
            return execute_plan(proj, os.path.abspath(args.project))
        base = Path(args.project).resolve().parent
    validate_project(proj, timeline=bool(args.export_timeline), stop_after=args.stop_after)
    if args.write_project:
        # Only the filled project: the point is to edit it before rendering, so nothing runs.
        # the project file and every clip it names are inputs the JSON must not replace
        where = Path(args.project).resolve().parent if args.project else Path.cwd()
        srcs = [c["src"] for c in proj.get("clips") or [] if isinstance(c, dict) and isinstance(c.get("src"), str)]
        # every file the project reads, not only its clips: a template's brand, its font_file and
        # logo, the cue or SRT file, the chapters (review of #534's sweep: --write-project naming
        # the brand's font or logo replaced it with the JSON)
        guard_sidecar(args.write_project, args.project, *[str(where / s) for s in srcs],
                      *project_input_files(proj, lambda p: p if os.path.isabs(str(p)) else str(where / str(p))))
        try:
            if not STATE.dry_run:
                write_sidecar(args.write_project, json_text(proj, indent=2) + "\n")
        except OSError as exc:
            die(f"cannot write {args.write_project}: {exc}", kind="output")
        info(f"wrote {args.write_project}; edit it and run: render.py {args.write_project}")
        emit(args.write_project, template=args.template, stages=[], check=None)
        return 0

    # every file the project names is read against the project file's directory (a template's,
    # the working directory): the same keys batch.py and multicam.py rebase on a copy they write
    # elsewhere, including the two rel() below never saw (audiogram.image, overlays[].font_file
    # were read against the working directory)
    proj = rebase_project_paths(proj, base)

    def rel(p: Any) -> str:
        p = str(p)
        return p if os.path.isabs(p) else str(base / p)

    if isinstance(proj.get("chapters"), str) and not os.path.exists(rel(proj["chapters"])):
        die(f"chapters file {absent_word(rel(proj['chapters']))}: {rel(proj['chapters'])}")

    if args.export_timeline:
        return export_timeline(proj, rel, args.export_timeline, args.project)

    clips = proj.get("clips") or []
    if not clips:
        die("project.clips is empty")
    output = rel(proj.get("output") or "final.mp4")
    compared = compare_plan(args.compare_project, proj) if args.compare_project else None
    side = [os.path.abspath(args.compare_project), compared["reference"]] if compared else []
    if args.preview:
        if Path(output).suffix.lower() in AUDIO_EXT:
            die(f"--preview makes a small picture, and {output} delivers sound only", kind="input")
        # the final is laid out at its own frame by every stage (veryfast), then made small: never the final's name
        final, output, STATE.fast = output, str(Path(output).with_name(Path(output).stem + "_preview.mp4")), True
    # the final stage is a copy from the work dir, so run()'s own guard never sees the sources
    # (review 5): every file the project names is passed here, not only the clips, or --overwrite
    # replaced a music bed or a brand file named as the output
    if not args.stop_after or args.stop_after == "export":
        # only a run that ends in the final copy writes `output`; a --stop-after preview writes
        # its stage file inside the work directory and leaves `output` alone
        refuse_output_is_input(output, *([os.path.abspath(args.project)] if args.project else []), *side, *project_input_files(proj, rel))
    if _reaches("overlays", args.stop_after):
        # #326: an overlay video is the caller's file, never an earlier stage's output, so a
        # missing one is refused here, under --dry-run too, not after every stage before it ran
        for i, ov in enumerate(proj.get("overlays") or []):
            if ov.get("video"):
                layer = rel(ov["video"])
                refuse_output_is_input(output, layer)
                if not os.path.isfile(layer):
                    die(f"overlays[{i}].video: file {absent_word(layer)}: {layer}", kind="input")
    # 2.0 refuses an existing output without --overwrite; the final place_output() would, but
    # only after every stage had run -- say so before the first one instead
    _check_existing_output(["ffmpeg", output])
    # The default work dir name comes only from the output path, with no PID or timestamp --
    # two concurrent render.py runs targeting the same output (a batch.py "project" recipe
    # processing several files in parallel, or simply running render.py twice by mistake) shared
    # the same work directory and clobbered each other's same-named intermediates (clip00.mp4,
    # fit.mp4, ...) mid-run. An explicit --work is left as given (the caller asked for that exact,
    # shared path, e.g. to inspect intermediates across runs); only the auto-derived default is
    # made unique per process, since it's the one that's also auto-deleted at the end.
    # Intermediates keep the delivery's media kind: a .mp4 project is unchanged (every stage file
    # is still clipNN.mp4 / fit.mp4 / loudnorm.mp4), while an audio-only delivery (the podcast
    # template) carries its stages through the audio container instead of a video one.
    mid = Path(output).suffix.lower() if Path(output).suffix.lower() in AUDIO_EXT else ".mp4"
    ex_cfg = proj.get("export")
    # .wma, before the copied-container rule below names .mp4 for it (#517). Only a run that reaches
    # the delivery: a --stop-after preview writes no file under the name. A single uncut clip is
    # left to the stages (each refuses its own encode into .wma) and to the copy at the end, which
    # checks what the source really is -- a WMA source no stage touches is delivered as it was.
    c_only = clips[0] if len(clips) == 1 and isinstance(clips[0], dict) else None
    if (not args.stop_after or args.stop_after == "export") and not (
            c_only is not None and c_only.get("in") is None and c_only.get("out") is None):
        refuse_unwritten_output(output)
    if (not args.stop_after or args.stop_after == "export") and not (isinstance(ex_cfg, dict) and ex_cfg.get("preset")):
        # A84: with no export stage the delivery is the last stage's file copied as it is, so a
        # .webm/.mkv name was MP4 bytes, completed and verified. Refused before the first stage
        # when the last file is certainly an intermediate; a single uncut clip that no stage
        # touches is the source itself, and the copy below checks what it really is.
        c0 = clips[0] if len(clips) == 1 and isinstance(clips[0], dict) else None
        passthrough = c0 is not None and c0.get("in") is None and c0.get("out") is None
        if not passthrough:
            refuse_copied_container(mid, output)
    # #510: a filter or an encoder this build lacks is found by the stage that needs it; the dry run
    # finds it before anything is encoded, so a real render runs its own dry run first
    refuse_missing_components_first(str(HERE / "render.py"), "stage's filters and encoders")
    # A77: the default work directory is new for every run (mkdtemp), not named by the PID alone and
    # reused with exist_ok -- a later run that got the same PID deleted an earlier run's kept preview.
    # An explicit --work is the caller's: created when missing, never emptied.
    created_work = bool(args.work) and not Path(args.work).exists()
    try:
        if args.work:
            work = Path(args.work)
            work.mkdir(parents=True, exist_ok=True)
        else:
            Path(output).parent.mkdir(parents=True, exist_ok=True)
            work = Path(tempfile.mkdtemp(prefix=f"{Path(output).with_suffix('').name}_work_{os.getpid()}_",
                                         dir=str(Path(output).parent)))
            created_work = True
    except OSError as e:
        die(f"cannot create the work directory {args.work or Path(output).parent}: {e}")
    own_stage_files(work, load=bool(args.work))
    # --stop-after before the export reports a stage file inside the work directory as its output:
    # removing the directory at exit deleted the file the result named (and its output_identity)
    previewing = bool(args.stop_after) and args.stop_after != "export" and not STATE.dry_run
    if previewing and not args.keep and not args.work:
        info(f"--stop-after {args.stop_after}: keeping the work directory {work}, since the result's output is in it")
    if (not args.keep and not args.work and not previewing) or (STATE.dry_run and created_work):
        # a failed or dry run used to leave <output>_work_<pid>/ behind (sweep F15): the
        # auto-named directory is ours alone, so remove it on every exit path; a dry run removes
        # a --work directory it created too, --keep or not (A99: a plan leaves nothing behind)
        import atexit
        atexit.register(lambda: shutil.rmtree(work, ignore_errors=True))
        STATE.temp_dirs.append(str(work))  # removed at exit: a stop does not call its files kept (#510)
    WORK_DIR["path"] = str(work)
    DELIVERY["path"] = output
    # #510: the captions stage's generated SRT is delivered beside the output, so its guards are
    # the output's, once the output's folder exists (created above, as for the output) and
    # before the first stage: an existing one, an input, the output itself
    caption_srt = None
    cap_cfg = proj.get("captions")
    if (isinstance(cap_cfg, dict) and cap_cfg.get("text") and _reaches("captions", args.stop_after)
            and (not args.stop_after or args.stop_after == "export")):
        caption_srt = os.path.splitext(output)[0] + ".srt"
        guard_sidecar(caption_srt, *([os.path.abspath(args.project)] if args.project else []), *side, *project_input_files(proj, rel),
                      siblings=(output,))
    frame = dict(proj.get("frame") or {})
    trans = proj.get("transition") or {}
    frame_from_preset(frame, proj.get("export") or {})
    brand_args: List[str] = ["--brand", rel(proj["brand"])] if proj.get("brand") else []
    # A project written from a delivery template names its destination, so the caption and
    # graphics stages are told which zones that app's UI covers; the template's own explicit
    # margin/size still win inside those tools. A hand-written project (no "template" key) is
    # unchanged -- it never gets a --platform it did not ask for.
    dest = str(((proj.get("check") or {}).get("platform") or "")) if proj.get("template") else ""
    platform_args: List[str] = ["--platform", dest] if dest in PLATFORMS and PLATFORMS[dest].get("frame") else []
    # a malformed "export" is refused by the export stage with its own message; here it only means
    # "no encoding export", never a traceback before that refusal
    ex_preset = str(ex_cfg.get("preset") or "") if isinstance(ex_cfg, dict) else ""
    # a house preset ($FFMPEG_SKILL_ENCODE) is every stage's (#576). Without an encoding export, two or
    # more clips still meet join.py, which re-encodes every one (render never joins with --copy): their
    # cuts are intermediates too, and only they take the preset then (scope "clips")
    export_re = bool(ex_preset) and "copy" not in PRESETS.get(ex_preset, {}).get("video", []) and args.stop_after in (None, "export")
    if (export_re or len(clips) > 1 and not proj.get("audiogram") and args.stop_after != "clips") and args.intermediate_preset != "medium" and not STATE.fast and "preset" not in STATE.encode_policy:
        INTERMEDIATE.update(preset=args.intermediate_preset, scope="all" if export_re else "clips")
    stages_done: List[str] = []
    captioned_srt: Optional[Dict[str, Any]] = None
    # what the caption stage reported (wrapped/split counts and the fit-size keys), so a caller
    # reading render.py's JSON can see whether the type was shrunk to fit or a cue was split.
    caption_report: Optional[Dict[str, Any]] = None
    stage_pictures: Dict[str, Any] = {}
    # each clip's decisions as data (#581): its speed stage's factor, and the window the fit stage frames it with
    plan_clips: List[Dict[str, Any]] = []
    picture_fields: Dict[str, Any] = {"clips": plan_clips}

    CACHE.clear()
    CACHE.update(_fresh_cache())
    CONTENT_KEYED.clear()
    PROJECT_SOURCE.update(src=project_source(proj, rel), timecode=[])
    if args.cache:
        cdir = Path(args.cache)
        try:
            if STATE.dry_run:
                if (cdir.exists() or cdir.is_symlink()) and not cdir.is_dir():
                    raise NotADirectoryError(cdir)
            else:
                cdir.mkdir(parents=True, exist_ok=True)
                with tempfile.NamedTemporaryFile(prefix=".ffskill-cache-", dir=cdir):
                    pass
        except OSError as exc:
            die(f"--cache {args.cache}: not a writable directory ({exc})", kind="output")
        CACHE["dir"] = str(cdir)
        CACHE["ffmpeg"] = ffmpeg_banner()
        CACHE["entries"] = len(list(cdir.glob("*.json")))
    CACHE["from"] = args.from_stage
    if args.from_stage and not args.cache:
        die(f"--from {args.from_stage} needs --cache DIR with a previous run's stages: without a "
            "cache there is no earlier artifact to start from, so every stage would run anyway.",
            kind="input")

    # A project may ask for its clip boundaries to land on the music's beat. The measurement and
    # the refusal both live in cut.py -- render forwards the request and reports what came back,
    # so a project that does not name "snap" builds the command line 1.16 built.
    snap_spec = proj.get("snap") or {}
    snap_reports: List[Dict[str, Any]] = []
    check_snap_to(snap_spec, "snap")

    # ---- clips
    # 2.2.1: every clip source is checked before the first one is cut, and every problem is named
    # in one refusal -- before, clip 7's missing file surfaced after clips 0-6 had been cut, and
    # only the first of several missing sources was reported per run.
    problems: List[Dict[str, Any]] = []
    for i, c in enumerate(clips):
        src = rel(c["src"])
        if path_denied(src) or not os.path.exists(src):  # under --dry-run too: a plan for a missing file is no plan
            problems.append({"index": i, "path": src, "reason": "permission denied" if path_denied(src) else "missing"})
        elif os.path.isdir(src):
            problems.append({"index": i, "path": src, "reason": "a directory, not a file"})
        elif os.path.getsize(src) == 0:
            problems.append({"index": i, "path": src, "reason": "empty (0 bytes)"})
        elif not STATE.dry_run:
            # 2.2.4: readable, too -- one ffprobe per source, nothing decoded, the same test
            # join.py's preflight makes. Before, a real run probed the sources one by one and
            # stopped at the first unreadable file; the dry run already named every one via join.
            proc = run([require_tool("ffprobe"), "-v", "error", "-show_entries", "stream=codec_type",
                        "-of", "csv=p=0", src], quiet=True, check=False)
            kinds = {line.strip() for line in (proc.stdout or "").splitlines() if line.strip()}
            if proc.returncode != 0 or not kinds & {"audio", "video"}:
                first = ((proc.stderr or "").strip().splitlines() or ["no audio or video stream"])[-1]
                problems.append({"index": i, "path": src, "reason": f"unreadable: {first}"})
    if problems:
        die(f"{len(problems)} of {len(clips)} clip sources unusable: "
            + "; ".join(f"clip {p['index']}: {p['reason']}: {p['path']}" for p in problems),
            kind="input", problems=problems,
            hint="fix or remove these clips in the project; nothing was cut")

    parts: List[str] = []
    for i, c in enumerate(clips):
        src = rel(c["src"])
        needs_cut = c.get("in") is not None or c.get("out") is not None
        part = str(work / f"clip{i:02d}{mid}")
        plan_clips.append({"clip": i, "src": src, "speed_factor": 1.0, "crop": None, "placed": None})
        if needs_cut:
            argv: List[Any] = [src, "-o", part, "--accurate"]
            if c.get("in") is not None:
                argv += option_args("--start", c["in"])
            if c.get("out") is not None:
                argv += option_args("--end", c["out"])
            clip_snap = dict(snap_spec)
            clip_snap.update(c.get("snap") or {})
            if str(clip_snap.get("to") or "none") == "beats":
                argv += ["--snap", "beats"]
                if clip_snap.get("tolerance") is not None:
                    argv += option_args("--snap-tolerance", clip_snap["tolerance"])
                if clip_snap.get("min_confidence") is not None:
                    argv += option_args("--min-confidence", clip_snap["min_confidence"])
                if clip_snap.get("source"):
                    argv += ["--snap-source", rel(clip_snap["source"])]
            sh("cut.py", *argv, stage="clips")
            if _LAST_DOC.get("snap"):
                snap_reports.append({"clip": i, **_LAST_DOC["snap"]})
            elif _LAST_DOC.get("cached") and str(clip_snap.get("to") or "none") == "beats":
                # The cut is the one the cache holds, so it WAS snapped -- the moves are simply
                # not re-measured. Saying `snap: null` here would report the opposite.
                snap_reports.append({"clip": i, "mode": "beats", "source": "cache",
                                     "note": "this clip came from --cache; it was snapped when "
                                             "it was first rendered and the moves are in that "
                                             "run's result"})
        else:
            part = src
        if c.get("speed") is not None:
            spd = float(c["speed"])
            if not (0 <= spd < float("inf")):
                die(f"clip {i}: speed must be a positive number, got {c['speed']!r}")
            if spd and abs(spd - 1.0) > 1e-6:  # speed 0 means no speed change; 1.0 used to cost a full re-encode for nothing
                dur = (probe(part).get("duration") or 0.0) if not STATE.dry_run else planned_clip_length(c, src, i)
                fitted = str(work / f"clip{i:02d}_speed{mid}")
                sh("fit.py", part, "--duration", f"{dur / spd:.3f}", "--method", "speed", "-o", fitted, stage="clips")
                # the stage's own factor; a dry run's pending cut has none, and the planned length is what it is built from
                plan_clips[-1]["speed_factor"] = ((_LAST_DOC.get("timing") or {}).get("speed_factor")
                                                  or round(dur / float(f"{dur / spd:.3f}"), 6))
                part = fitted
        parts.append(part)
    stages_done.append("clips")
    current = parts[0]

    # ---- audiogram: the picture an audio-only source needs before anything else can work on it
    ag = proj.get("audiogram")
    if ag:
        if not ag.get("image") and not ag.get("background"):
            die('audiogram: give an "image" (a local file) or a "background" colour -- this skill '
                "never fetches a picture and never invents cover art", kind="input")
        nxt = str(work / f"audiogram{mid}")
        argv = [current, "-o", nxt]
        for key, flag in (("image", "--image"), ("image_fit", "--image-fit"), ("style", "--style"),
                          ("position", "--position"), ("vis_height", "--vis-height"),
                          ("opacity", "--opacity"), ("platform", "--platform"), ("title", "--title"),
                          ("color", "--color"), ("background", "--background"),
                          ("width", "--width"), ("height", "--height"), ("fps", "--fps")):
            if ag.get(key) is not None:
                value = ag[key]
                if key == "image" and isinstance(value, str) and "://" not in value:
                    # against the project file, as every other path here and as the output guard
                    # checks it; it used to reach waveform.py as written, against the cwd
                    value = rel(value)
                argv += option_args(flag, value)
        argv += brand_args
        sh("waveform.py", *argv, stage="audiogram")
        current = nxt
        parts = [current]
        stages_done.append("audiogram")

    if args.stop_after == "clips":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- join
    join_crop_size = None
    if len(parts) > 1:
        current = str(work / f"joined{mid}")
        # the project's transition is fade unless it says otherwise; join.py's own default is none (#681)
        t_type = str(trans.get("type", "fade"))
        argv = list(parts) + ["-o", current, "--transition", t_type] + (["--duration", str(trans.get("duration", 0.5))] if t_type != "none" else [])
        own_fit = proj.get("fit") if isinstance(proj.get("fit"), dict) else {}
        geometry = {**frame, **{k: v for k, v in own_fit.items() if v is not None}}
        jw, jh = frame.get("width"), frame.get("height")
        if geometry.get("fit") == "crop":
            # Crop each source into the delivery frame before it can acquire bars in the join.
            # Size it from the same source and effective frame as the exported timeline.
            aspect = geometry.get("aspect")
            ratio = aspect_ratio(str(aspect)) if aspect else None
            width, height = geometry.get("width"), geometry.get("height")
            if (not aspect or ratio is not None) and all(
                    side is None or (str(side).isdecimal() and int(side) > 0) for side in (width, height)):
                fw, fh = display_size(probe(rel(clips[0]["src"])).get("video") or {})
                if fw and fh:
                    size = frame_size(ratio, int(width) if width else None, int(height) if height else None, fw, fh)
                    if min(size) > 0:
                        join_crop_size = jw, jh = size
                        argv += ["--fit", "crop"]
        if join_crop_size is None and bool(jw) != bool(jh):
            # the fit object's own value for that side wins (#526), so the join is sized from it:
            # frame {width 100} with fit {width 200} joined at 100x76 and was then fitted to
            # 200x152 (from the rounded canvas) against a 200x150 sequence (from the clip)
            if jw and own_fit.get("width") is not None and own_fit.get("height") is None:
                jw = own_fit["width"]
            elif jh and own_fit.get("height") is not None and own_fit.get("width") is None:
                jh = own_fit["height"]
        side = jw or jh
        if bool(jw) != bool(jh) and str(side).isdigit():
            # one side: the other follows the first clip's displayed aspect, rounded to even as
            # fit.py and the exported sequence round it (frame_size()). join.py rounds it down,
            # so {width 100} over 4:3 clips joined at 100x74 against a 100x76 sequence (#526).
            # A side join.py's argparse refuses is handed to it as written, to be refused there.
            fw, fh = display_size(probe(rel(clips[0]["src"])).get("video") or {})
            if fw and fh:
                jw, jh = frame_size(None, int(jw) if jw else None, int(jh) if jh else None, fw, fh)
        if jw:
            argv += option_args("--width", jw)
        if jh:
            argv += option_args("--height", jh)
        # the rate the render delivers: the fit object's where it gives one (#526). Joined at the
        # frame's and conformed again by fit.py, each clip was rounded twice: two 0.7 s clips
        # under frame 25 fps with fit 24 fps rendered 35 frames against a 34-frame sequence,
        # which rounds each clip once, at the delivered rate
        join_fps = own_fit.get("fps") or frame.get("fps")
        if join_fps:
            argv += option_args("--fps", join_fps)
        sh("join.py", *argv, stage="join")
        stages_done.append("join")
    if args.stop_after == "join":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- silence
    sil = proj.get("silence")
    if sil:
        nxt = str(work / f"tight{mid}")
        argv = [current, "-o", nxt]
        for k, flag in (("threshold", "--threshold"), ("min_silence", "--min-silence"), ("margin", "--margin"),
                        ("margin_lead", "--margin-lead"), ("margin_tail", "--margin-tail")):
            if sil.get(k) is not None:
                argv += option_args(flag, sil[k])
        sh("silence.py", *argv, stage="silence")
        current = nxt
        stages_done.append("silence")
    if args.stop_after == "silence":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- fit (duration and/or frame)
    # a key the fit object gives as null is a key it does not give, as --export-timeline reads it:
    # frame 320x180 with fit {aspect 1:1, width null} rendered 180x180 against a 320x180 sequence
    fit = {k: v for k, v in (proj.get("fit") or {}).items() if v is not None}
    if frame.get("aspect"):
        fit.setdefault("aspect", frame["aspect"])
    if frame.get("fit"):
        fit.setdefault("fit", frame["fit"])
    # The fit object wins, for any number of clips (#526): fit.py gets its aspect, mode, sides and
    # rate, and the frame's only where it has none, so the delivered size is the one
    # --export-timeline states. Several clips were fitted inside the join, which join.py sizes
    # from the frame first, with the frame's sides only when the fit object gave no side or
    # aspect of its own: frame 16:9 with fit 1:1 over two 160x120 clips rendered 120x120 against
    # a 160x90 sequence, and fit {width 36} under a 72x128 frame rendered 36x64 where one clip
    # renders 36x128.
    # A join with no fit stage of its own already has the frame's sides and rate, and is not
    # re-encoded to state them again.
    if fit or len(parts) == 1:
        for key in ("width", "height"):
            if frame.get(key):
                fit.setdefault(key, frame[key])
    if frame.get("fps") and len(parts) == 1:  # several clips: join.py has conformed them to it
        fit.setdefault("fps", frame["fps"])
    if join_crop_size is not None:
        # Reuse the rounded canvas instead of deriving its second side from the joined file.
        fit["width"], fit["height"] = join_crop_size
    fit_argv = [a for k, flag in (("duration", "--duration"), ("method", "--method"), ("aspect", "--aspect"), ("fit", "--fit"), ("width", "--width"), ("height", "--height"), ("fps", "--fps"), ("smooth", "--smooth"))
                if fit.get(k) is not None for a in option_args(flag, fit[k])]
    cap, ld, ex = proj.get("captions"), proj.get("loudness"), proj.get("export")
    # a "captions" that is not an object is refused where the run reads it (a --stop-after before it does not)
    cap_argv = caption_argv(cap, rel) + brand_args + platform_args if isinstance(cap, dict) and cap else None
    # #357: one encode where every stage's plan reads into it; `render_path` says which path ran, and why
    render_path = {"render_path": "staged", "render_path_reason": "no_encoding_export"}
    if ex_preset and "copy" not in PRESETS.get(resolve_platform(ex_preset), {}).get("video", ["copy"]):
        render_path["render_path_reason"] = fuse_blocker(proj, args, rel(clips[0]["src"]) if isinstance(clips[0], dict) else None, ex_preset)
    if render_path["render_path_reason"] is None:
        if ld and not _has_sound(current, proj, rel):
            record_skip("the loudness stage is not run: the video has no audio", "loudness_no_audio", stage="loudness")
            ld = None
        why, fused_caption = render_fused(current, work, mid, fit, fit_argv, cap_argv, ld, export_options(ex, proj, output, bool(ld)), output,
                                          [overlay_argv(ov, i, rel, brand_args, platform_args) for i, ov in enumerate(proj.get("overlays") or [])],
                                          [graphics_argv(g, i, brand_args, platform_args) for i, g in enumerate(proj.get("graphics") or [])])
        render_path.update(render_path="fused" if why is None else "staged", render_path_reason=why)
    fused = render_path["render_path"] == "fused"
    info(f"render path: {render_path['render_path']}" + (f" ({render_path['render_path_reason']})" if not fused else ""))
    if fused:
        stages_done += [st for st, on in (("fit", fit), ("captions", cap), ("graphics", proj.get("graphics")), ("overlays", proj.get("overlays")), ("loudness", ld), ("export", True)) if on]
        caption_report = fused_caption or None
        if cap and cap.get("text"):
            captioned_srt = {"srt": str(work / "captioned.srt"), "video": str(work / f"captioned{mid}"), "cached": False}
        if isinstance(_LAST_DOC.get("picture"), dict):
            stage_pictures["export"] = _LAST_DOC["picture"]
            picture_fields.update(picture=stage_pictures["export"], stage_pictures=stage_pictures)
    if fit and not fused:
        nxt = str(work / f"fit{mid}")
        sh("fit.py", current, "-o", nxt, *fit_argv, stage="fit")
        framed = dict(_LAST_DOC)
        shape = [a for k, flag in (("aspect", "--aspect"), ("fit", "--fit"), ("width", "--width"), ("height", "--height"))
                 if fit.get(k) is not None for a in option_args(flag, fit[k])]
        if STATE.dry_run and len(clips) == 1 and not ag and shape and not os.path.exists(current):
            # the fit stage's input is a cut not written yet; the cut and the speed stage keep the
            # clip's picture, so fit.py's own dry run of that picture states the same window
            proc = run_tool([str(HERE / "fit.py"), rel(clips[0]["src"]), *shape, "-o", nxt, "--overwrite", *child_args(), "--json"])
            framed = json.loads(proc.stdout or "{}") if proc.returncode == 0 else framed
        if len(clips) == 1 and not ag:  # several clips are framed by join.py, whose window is not stated
            plan_clips[0].update(crop=framed.get("crop"), placed=framed.get("placed"))
        if _LAST_DOC.get("timing"):
            picture_fields["timing"] = _LAST_DOC["timing"]
        if isinstance(_LAST_DOC.get("picture"), dict):
            stage_pictures["fit"] = _LAST_DOC["picture"]
            picture_fields.update(picture=stage_pictures["fit"], stage_pictures=stage_pictures)
        current = nxt
        stages_done.append("fit")
    if args.stop_after == "fit":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- captions
    if cap and not fused:
        nxt = str(work / f"captioned{mid}")
        sh("caption.py", current, "-o", nxt, *cap_argv, stage="captions")
        # the SRT caption.py generated from the cue file, beside its intermediate (#510); a cache hit
        # places the video only, so there is none then
        captioned_srt = {"srt": os.path.splitext(nxt)[0] + ".srt", "video": nxt, "cached": bool(_LAST_DOC.get("cached"))}
        if isinstance(_LAST_DOC.get("caption"), dict):
            caption_report = dict(_LAST_DOC["caption"])
        current = nxt
        stages_done.append("captions")
    if args.stop_after == "captions":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- graphics
    for i, g in enumerate([] if fused else proj.get("graphics") or []):
        nxt = str(work / f"graphics{i:02d}{mid}")
        sh("graphics.py", current, "-o", nxt, *graphics_argv(g, i, brand_args, platform_args), stage="graphics")
        current = nxt
        if "graphics" not in stages_done:
            stages_done.append("graphics")
    if args.stop_after == "graphics":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- overlays
    for i, ov in enumerate([] if fused else proj.get("overlays") or []):
        nxt = str(work / f"overlay{i:02d}{mid}")
        sh("overlay.py", current, "-o", nxt, *overlay_argv(ov, i, rel, brand_args, platform_args), stage="overlays")
        current = nxt
        if "overlays" not in stages_done:
            stages_done.append("overlays")
    if args.stop_after == "overlays":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- audio
    au = dict(proj.get("audio") or {})
    if au:
        # "stems": one level per element of the mix, the way a mixing desk names them. Each maps
        # to the flag that already exists (dialogue = the main track's gain, music = the bed's
        # level, effects = the third file's level), so a stems block is a vocabulary, not a
        # second code path -- and an explicit flag next to it wins, since it is the more specific
        # statement of the same thing.
        stems = au.pop("stems", None) or {}
        if stems.get("effects") is not None and not au.get("effects"):
            die('audio.stems.effects sets the level of "audio": {"effects": "sfx.wav"}, which this project does not have')
        if stems.get("music") is not None and not au.get("music"):
            die('audio.stems.music sets the level of "audio": {"music": "bed.mp3"}, which this project does not have')
        for stem, key in (("dialogue", "gain"), ("music", "music_volume"), ("effects", "effects_volume")):
            if stems.get(stem) is not None:
                au.setdefault(key, stems[stem])
        nxt = str(work / f"audio{mid}")
        argv = [current, "-o", nxt]
        for k, flag in (("music", "--music"), ("replace", "--replace"), ("effects", "--effects")):
            if au.get(k):
                argv += [flag, rel(au[k])]
        for k, flag in (("music_volume", "--music-volume"), ("effects_volume", "--effects-volume"), ("fade_in", "--fade-in"), ("fade_out", "--fade-out"), ("music_fade_out", "--music-fade-out"), ("gain", "--gain"), ("duck_amount", "--duck-amount"), ("duck_threshold", "--duck-threshold"), ("duck_attack", "--duck-attack"), ("duck_release", "--duck-release"), ("stereo_widen", "--stereo-widen")):
            if au.get(k) is not None:
                argv += option_args(flag, au[k])
        # "voice": true is the medium chain; "voice": "light"|"medium"|"strong" names one
        if au.get("voice") is not None and au.get("voice") is not False:
            argv += ["--voice"] if au["voice"] is True else option_args("--voice", au["voice"])
        for k, flag in (("denoise", "--denoise"), ("duck", "--duck"), ("music_loop", "--music-loop"), ("stereo", "--stereo"), ("mono", "--mono"), ("downmix", "--downmix")):
            if au.get(k):
                argv.append(flag)
        sh("audio.py", *argv, stage="audio")
        current = nxt
        stages_done.append("audio")
    if args.stop_after == "audio":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- loudness
    if ld and not fused and not _has_sound(current, proj, rel):
        # a template's loudness stage on a silent source (screen recording, timelapse, drone) used
        # to fail the render after the picture stages had run, while the dry run said it would work
        record_skip("the loudness stage is not run: the video has no audio", "loudness_no_audio", stage="loudness")
        ld = None
    if ld and not fused:
        nxt = str(work / f"loudnorm{mid}")
        argv = [current, "-o", nxt]
        if ld.get("lufs") is not None:
            argv += option_args("--lufs", ld["lufs"])
        if ld.get("tp") is not None:
            argv += option_args("--tp", ld["tp"])
        sh("loudness.py", *argv, stage="loudness")
        current = nxt
        stages_done.append("loudness")
    if args.stop_after == "loudness":
        emit(current, stages=stages_done, intermediate_preset=_intermediate_used(), **picture_fields)
        return 0

    # ---- export
    if fused:
        pass
    elif ex and ex.get("preset"):
        exported = str(work / ("exported" + Path(final).suffix)) if args.preview else output
        sh("export.py", current, *export_options(ex, proj, exported, bool(proj.get("loudness"))), stage="export")
        preset = PRESETS.get(ex["preset"]) or PRESETS[resolve_platform(ex["preset"])]
        if preset["w"]:
            # An older cached export (or a width-only preset) can resize without a report.
            # Keep the fit-stage report, but never claim it measures that delivery.
            picture_fields.pop("picture", None)
            if isinstance(_LAST_DOC.get("picture"), dict):
                stage_pictures["export"] = _LAST_DOC["picture"]
                picture_fields.update(picture=stage_pictures["export"], stage_pictures=stage_pictures)
        stages_done.append("export")
        current = exported
    elif not args.preview:
        if stages_done != ["clips"]:
            refuse_unwritten_output(output)  # a stage's file, not the WMA source itself (#517)
        # A container match alone lets an MPEG-4 picture be delivered under a .m4a name.
        # In a dry run only an original input is evidence of what the copy will contain.
        out_ext = Path(output).suffix.lower()
        is_original = c_only is not None and current == rel(c_only["src"])
        if out_ext in AUDIO_MEDIA_EXT and (is_original or not STATE.dry_run):
            video = probe(current).get("video")
            if video:
                refuse("input", "output_extension_audio_only",
                       f"output {output!r}: {out_ext} holds sound only, and this render would copy "
                       f"the picture ({video.get('codec')}) from {current}",
                       hint="name a video file of the source's container, or extract the sound with cut.py or audio.py",
                       output=output, extension=out_ext, encoders=[])
        refuse_copied_container(Path(current).suffix.lower(), output)  # what the copy really is (A84)
        if not STATE.dry_run:
            place_output(current, output)
        info(("[dry-run] would copy" if STATE.dry_run else "copied") + f" final stage to {output}")
    if args.preview:
        # the delivery as laid out, made small: proxy.py, the shared small fast encode (veryfast, quality 30)
        sh("proxy.py", current, "--width", str(preview_width(current, fit, rel(clips[0]["src"]))), "-o", output)
        picture_fields.pop("picture", None)  # the frame the stages sized, not this file's
        stages_done.append("preview")
    current = output
    if not STATE.dry_run:
        mark_delivered(output)  # the chapters and check stages run on it: a stop from here keeps it, and says so (#415)
    caption_srt = deliver_caption_srt(caption_srt, captioned_srt, output)
    if args.stop_after == "export":
        # A87: the chapters and check stages ran after "--stop-after export", and a "check" this
        # run never reads (validate_project() skips it) was then read with .get(): a traceback
        if not args.keep and not args.work:
            shutil.rmtree(work, ignore_errors=True)
        emit(output, stages=stages_done, check=None, cache=cache_report(args.cache),
             intermediate_preset=_intermediate_used(), caption_srt=caption_srt, **render_path, **picture_fields)
        return 0

    # ---- chapters (metadata.py on the delivered file: streams copied, markers written)
    ch = proj.get("chapters")
    if ch:
        # Planned exactly like the audio stage: the metadata.py command names the export's output,
        # which a dry run has not written either. The plan is the run, so --dry-run shows the
        # command and lists the stage (the child's own --dry-run prints rather than writes).
        if isinstance(ch, list):
            # a dry run writes nothing into the work directory (A99): its metadata.py --dry-run
            # still reads the list, from a temporary directory removed at exit
            if STATE.dry_run:
                import atexit
                tmp_dir = tempfile.mkdtemp(prefix="ffskill_render_chapters_")
                atexit.register(lambda: shutil.rmtree(tmp_dir, ignore_errors=True))
                chapter_file = os.path.join(tmp_dir, "chapters.txt")
            else:
                chapter_file = str(work / "chapters.txt")
            lines = [f"{entry['at']} {entry['title']}" for entry in ch]
            Path(chapter_file).write_text("\n".join(lines) + "\n", encoding="utf-8")
            CONTENT_KEYED.add(os.path.abspath(chapter_file))  # rewritten every run: keyed by what it says (A100)
        else:
            chapter_file = rel(ch)
        tagged = str(work / ("chapters" + Path(output).suffix))
        sh("metadata.py", output, "--chapters", chapter_file, "-o", tagged, stage="chapters")
        if not STATE.dry_run:
            place_output(tagged, output)
        stages_done.append("chapters")

    # ---- check
    ck = proj.get("check")
    check_result = None
    exit_code = 0
    # a platform, --content's rows, or both: the same rule a plan's check step follows (a
    # {"content": true} stage without a platform used to be skipped without a word)
    wants_check = bool(ck) and (bool(ck.get("platform")) or ck.get("content") is True)
    check_label = ck.get("platform") if ck and ck.get("platform") else "content"
    if wants_check and args.preview:
        record_skip("the check stage is not run: a preview is not the delivery", "check_preview", platform=ck.get("platform"))
    elif wants_check and STATE.dry_run:
        record_skip("[dry-run] the check stage is not run: a dry run writes no output to check",
                    "check_dry_run", platform=ck.get("platform"), content=ck.get("content") is True)
    elif wants_check:
        check_result = run_check(output, ck.get("platform"), ck.get("content") is True)
        if check_result.get("failed"):
            info(f"check: {check_result['failed']} FAIL — " + "; ".join(f"{r['check']}={r['value']} ({r['fix']})" for r in check_result["checks"] if r["status"] == "FAIL"))
            exit_code = 1
        elif check_result.get("error") or check_result.get("status") == "failed":
            err = check_result.get("error")
            if isinstance(err, dict) and err.get("kind") in ("timeout", "interrupted"):
                # stopped, not failed: the run exits with check.py's own code (124, 130/143), as a
                # stage that stopped does, and says the delivery it had written is kept (#415)
                why = str(err.get("message") or "").replace("; nothing was written", "")
                die(f"check.py failed: {why} ({kept_clause()})",
                    code=int(check_result.get("exit_code") or err.get("exit_code") or 1), kind=err["kind"],
                    stage="check.py", output=output, stages=stages_done)
            info(f"check: could not run check.py — {err.get('message') if isinstance(err, dict) else err}")
            exit_code = 1
        else:
            # #485: over the table's upload limit is a WARN the check passes with; say it here too
            advised = guidance_warns(check_result)
            info(f"check: OK for {check_label}" + (" — upload-limit guidance, the uploader checks the current limit: "
                                                   + "; ".join(advised) if advised else ""))
        stages_done.append("check")
    elif "check" in proj:
        record_skip('the check stage names neither "platform" nor "content": true, so nothing was checked',
                    "check_nothing_to_check", keys=sorted(ck or {}))
    check_failed = bool(exit_code)
    scope_rows: List[Dict[str, Any]] = []
    if compared and STATE.dry_run:
        record_skip("[dry-run] the --compare-project check is not run: a dry run writes no output to compare",
                    "check_dry_run", compare_project=compared["project"])
    elif compared:
        argv = ["--compare", compared["reference"], "--no-loudness"] + [
            f"{flag}={v}" for flag, key in (("--expect-changed", "expect_changed"), ("--expect-audio-changed", "expect_audio_changed"),
                                            ("--expect-removed", "expect_removed")) for v in compared[key] or []]
        compared["check"] = run_check(output, None, False, argv)
        err = compared["check"].get("error")
        if isinstance(err, dict) and err.get("kind") in ("timeout", "interrupted"):  # stopped, not failed, as the check stage
            die(f"check.py --compare failed: {err.get('message')} ({kept_clause()})", code=int(err.get("exit_code") or 1),
                kind=err["kind"], stage="check.py", output=output, stages=stages_done)
        # graded by its own two rows: the format rows of a check with no platform are not this question
        scope_rows = [r for r in compared["check"].get("checks") or [] if r.get("check") in ("change_scope", "audio_change_scope")]
        compared["ok"] = bool(scope_rows) and all(r.get("status") != "FAIL" for r in scope_rows)
        info(f"compare-project: {'OK' if compared['ok'] else 'FAIL'} against {compared['reference']}")
        exit_code = exit_code or int(not compared["ok"])

    if not args.keep and not args.work:
        # Also clean up on --dry-run: a dry run still creates this directory (and some steps,
        # e.g. caption.py's .ass sidecar, write into it even under --dry-run), and now that the
        # default name carries this process's PID, nothing else will ever reuse -- and so
        # implicitly clean up -- a leftover dry-run directory the way a same-named real run used
        # to before the PID suffix was added.
        shutil.rmtree(work, ignore_errors=True)
    if exit_code:
        # The deliverable is written and verified, but it does not meet the requested platform
        # spec (or the check itself could not run): a failed delivery, reported as one.
        failed_rows = [r["check"] for r in (check_result or {}).get("checks", []) if r.get("status") == "FAIL"]
        unrun = check_not_run(check_result)
        why = [f"the {check_label} check " + (f"could not run, so nothing was checked: {unrun}" if unrun else "failed"
                                               + (f": {', '.join(failed_rows)}" if failed_rows else ""))] if check_failed else []
        if compared and not compared["ok"]:
            why.append(f"the check against {compared['reference']} failed: " + ("; ".join(f"{r['check']}: {r['value']}" for r in scope_rows if r.get("status") == "FAIL")
                                                                                  or "check.py graded no change_scope row"))
        die(f"rendered {output} but " + " and ".join(why),
            kind="verification", output=output, dry_run=STATE.dry_run, stages=stages_done, check=check_result,
            compare_project=compared, probe=probe(output, role="output"), **render_path)
    info(f"rendered {output} via {' → '.join(stages_done)}")
    # One entry per snapped clip, `clip` naming which. A single-clip project keeps the shape a
    # caller reads today by also carrying the first entry's keys at the top level.
    snap_report: Optional[Dict[str, Any]] = None
    if snap_reports:
        snap_report = dict(snap_reports[0])
        snap_report["clips"] = snap_reports
    emit(output, stages=stages_done, check=check_result, snap=snap_report, cache=cache_report(args.cache), preview=args.preview or None,
         caption=caption_report, intermediate_preset=_intermediate_used(), caption_srt=caption_srt,
         verification=([{"step": "check", "ok": True, "platform": ck.get("platform")}] if check_result else [])
         + ([{"step": "compare_project", "ok": True}] if compared and compared["ok"] else []),
         compare_project=compared, **render_path, **picture_fields)
    return 0


if __name__ == "__main__":
    sys.exit(main())
