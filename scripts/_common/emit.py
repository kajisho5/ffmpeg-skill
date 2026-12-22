"""Result documents: die(), info(), emit(), the brief and 2.0 shapes, and the plan file.

Every script ends in exactly one of these: emit() on success, die() on failure. Both print a
single JSON document when --json is on and record the Context the caller passed.
"""
from __future__ import annotations

import json
import math
import os
import re
import shlex
import stat
import sys
from typing import Any, Dict, List, Optional, Sequence, Tuple
from _common.runner import Context, ERROR_CODE, ERROR_RETRYABLE, STATE, gpu_family, same_file, stream_copy_output


# Characters that never belong in a message a calling agent reads (#400): C0 controls (a line
# break is one), DEL and C1, the Unicode line/paragraph separators and the bidi embedding,
# override and isolate marks. A path or other argument carrying one would otherwise reach
# error.message / a diagnostic verbatim, where a newline can start what reads as a new line of
# instructions and a bidi override can reorder what is shown.
_UNSAFE = frozenset([chr(c) for c in range(0x20) if c not in (0x09, 0x0A)] + [chr(0x7F)]
                    + [chr(c) for c in range(0x80, 0xA0)]
                    + ["\u2028", "\u2029", "\u200e", "\u200f"] + [chr(c) for c in range(0x202A, 0x202F)]
                    + [chr(c) for c in range(0x2066, 0x206A)])
_LINE_BREAKS = frozenset("\n")


def shown(value: Any) -> str:
    """`value` as text with every unsafe character (and any line break) written as an escape
    (\\n, \\x1b, \\u202e). A clean value comes back unchanged, so an ordinary path, a Windows one
    with backslashes included, reads exactly as before."""
    text = str(value)
    if not any(ch in _UNSAFE or ch in _LINE_BREAKS for ch in text):
        return text
    return "".join((ch.encode("unicode_escape").decode("ascii") if (ch in _UNSAFE or ch in _LINE_BREAKS) else ch)
                   for ch in text)


def _argument_forms(arg: str) -> List[str]:
    """The spellings a message may print an argument in: as given, resolved, and its file name;
    for `--opt=value`, the same for the value, which is what a tool prints back."""
    given = [arg] + ([arg.split("=", 1)[1]] if arg.startswith("-") and "=" in arg else [])
    forms = set(given)
    for a in given:
        try:
            forms.update({os.path.abspath(a), os.path.realpath(a), os.path.basename(a)})
        except (OSError, ValueError):
            pass
    return sorted((f for f in forms if f), key=len, reverse=True)


def neutralize(msg: Any) -> Any:
    """A message with caller-supplied text made inert (#400): every command-line argument that
    carries a line break or an unsafe character is replaced by its shown() form wherever it
    appears (as given, resolved or as a file name), then any unsafe character left is escaped.
    Line breaks the tool itself wrote (an ffmpeg stderr tail) stay; one inside an argument does not."""
    if not isinstance(msg, str):
        return msg
    for arg in sys.argv[1:]:
        if isinstance(arg, str) and any(ch in _UNSAFE or ch in _LINE_BREAKS for ch in arg):
            for form in _argument_forms(arg):
                if form in msg and (form != os.path.basename(arg) or any(ch in _UNSAFE or ch in _LINE_BREAKS for ch in form)):
                    msg = msg.replace(form, shown(form))
    if any(ch in _UNSAFE for ch in msg):
        msg = "".join(ch.encode("unicode_escape").decode("ascii") if ch in _UNSAFE else ch for ch in msg)
    return msg


# A message names an option the way the caller typed it: `freeze.py --duration 0` was refused as
# `--hold must be > 0`, a spelling the caller never wrote. die() passes every message and hint
# through this; test_guards.NumericGuard.test_a_refusal_names_an_option_the_way_the_caller_typed_it
def typed_spellings(text: "Optional[str]") -> "Optional[str]":
    argv = {x.split("=")[0] for x in sys.argv[1:]}
    for a in getattr(getattr(STATE, "parser", None), "_actions", ()) if text else ():
        longs = [o for o in a.option_strings if o.startswith("--")]
        for typed in [o for o in longs if o in argv][:1 if len(longs) > 1 else 0]:
            # argparse names an argument by all its spellings (`--angle/--degrees`): that list is the one typed, not
            # `--degrees/--degrees` (straighten.py --degrees nan --json)
            every = "|".join(re.escape(o) for o in sorted(a.option_strings, key=len, reverse=True))
            text = re.sub(rf"(?<![\w-])(?:{every})(?:/(?:{every}))+(?![\w-])", typed, text)
            text = re.sub(r"(?<![\w-])(" + "|".join(re.escape(o) for o in longs if o != typed) + r")(?![\w-])", typed, text)
    return text


def die(msg: str, code: int = 1, kind: str = "input", *, ctx: "Optional[Context]" = None,
        error_extra: "Optional[Dict[str, Any]]" = None, **extra: Any) -> "None":
    """Exit with a message. Under --json also print a machine-readable failure document
    (status: failed) on stdout so callers get the same shape as a success; exit codes are unchanged.

    `extra` fields are added to the failure document: a tool whose *result* failed (check.py's
    platform rows, render.py's check stage, batch.py's per-item results, verify.py's steps) keeps
    reporting that detail while the top-level status says failed. Before 1.4.3 those four printed
    `status: "completed"` next to a non-zero exit code, so a caller keying on the status alone
    read a failed delivery as a success.

    `error_extra` goes inside `error` (refuse() passes `reason` and `details` there); the
    collector's records (warn() and friends) are merged into the document as emit() merges them."""
    if extra.get("hint") is None and kind == "input" and getattr(ctx or STATE, "smpte_hint", None):
        extra["hint"] = (ctx or STATE).smpte_hint  # an hh:mm:ss:ff flag read past a timecoded source's end (#411)
    hint = typed_spellings(neutralize(extra.pop("hint", None)))
    msg = typed_spellings(neutralize(msg))
    ctx = ctx or STATE  # 1.10: the optional per-request Context (2.0 makes it required); STATE is the default instance
    _set_current_ctx(ctx)  # the atexit hook has no argument: it reads the ctx emit()/die() last used
    ctx.plan = None  # a failed run plans nothing (the exit hook must not write a plan for it)
    STATE.plan = None  # the hook falls back to STATE when nothing passed a ctx; a failed run plans nothing there either
    sys.stderr.write(f"error: {msg}\n" + (f"hint: {hint}\n" if hint else ""))
    USAGE["end"] = (kind, (error_extra or {}).get("reason"))  # emit() clears it: a die() caught on the way (verify's probe) did not end the run
    if kind == "ffmpeg" and "hw" not in extra and (ctx.hw or ctx.hw_stages or ctx.hw_env_ignored or ctx.hw_auto):
        # a tool's own ffmpeg failure (cut.py runs run(check=False) and dies itself; render.py
        # re-raises a stage's) carries `encoder` and `hw` as run()'s _fail() does: under --hw /
        # $FFMPEG_SKILL_HW two encoders may have run, and a caller must know whose failure it is
        enc = extra.get("encoder") or _video_encoders(ctx.commands)[0]
        if enc and "encoder" not in extra:
            extra["encoder"] = enc
        extra["hw"] = hw_report(ctx, enc)
    if ctx.json:
        doc: Dict[str, Any] = {
            "status": "failed", "exit_code": code,
            "error": {
                "kind": kind, "message": msg,
                "code": ERROR_CODE.get(kind, "INTERNAL_ERROR"),
                "retryable": ERROR_RETRYABLE,
            },
            "commands": list(ctx.commands),
        }
        if hint:
            doc["error"]["hint"] = hint
        for key, value in (error_extra or {}).items():
            if value is not None:
                doc["error"][key] = value
        doc.update(extra)
        for key in ("verified", "lossless"):
            if key in doc:
                doc[key] = False
        _merge_collector(doc, ctx)
        print_json(doc)
    sys.exit(code)


def internal_error(exc_type: Any, exc: BaseException, tb: Any) -> None:
    """sys.excepthook from add_common(): an exception no tool caught ends the run in die() too, kind
    internal, so a --json caller gets a failure document instead of a traceback and an empty stdout.
    The traceback still goes to stderr, for a report; the files the run left on disk are named."""
    sys.__excepthook__(exc_type, exc, tb)
    if not issubclass(exc_type, Exception):
        return
    from _common.runner import kept_deliverables, written_on_disk
    left = sorted({*written_on_disk(), *kept_deliverables()})
    die(f"internal error (a defect in this tool, its traceback is on stderr): {exc_type.__name__}: {exc}; "
        + (f"written by this run and left on disk: {', '.join(left)}" if left else "nothing was written"), kind="internal")


def _several_sources(output: str, *names: str) -> bool:
    """Two or more inputs of a kind (STATE.video_inputs, STATE.audio_inputs): which one the output
    should be compared with is the tool's own choice. A tool that measures the file it wrote
    (cut.py's length, loop.py's seam) probed it as an input too, and that is not a second source."""
    own = os.path.realpath(output)
    return any(len(set(getattr(STATE, name, None) or ()) - {own}) > 1 for name in names)


def _report_dropped_audio_tracks(output: str, meta: Dict[str, Any], ctx: "Context") -> None:
    """The tools write one audio track: a source with several must say how many did not come
    along (#397, every tool, not only cut.py). Only when the output kept sound at all: a tool told
    to drop it (--no-audio, a picture-only output) left nothing out by surprise."""
    first = getattr(STATE, "first_input", None)
    if not first or first[1] < 2 or not meta:
        return
    if _several_sources(output, "audio_inputs"):
        return
    kept = len(meta.get("audio_streams") or [])
    if not kept or kept >= first[1]:
        return
    if any(w.get("code") == "audio_tracks_dropped" for w in ctx.warnings):
        return  # the tool said it already (cut.py, with its own field)
    # the layouts, because a mono first track beside a stereo one reads as a downmix (#935)
    from .probe import track_layouts
    warn(f"the source has {first[1]} audio tracks ({first[4]}); this output kept {kept} ({track_layouts(meta['audio_streams'])}) "
         f"and left {first[1] - kept} out (the tools write one audio track: the first, or --audio-stream N where a tool takes it)",
         "audio_tracks_dropped", ctx=ctx, source=first[1], kept=kept, dropped=first[1] - kept)
    note_line = ctx.warnings[-1]["message"] if ctx.warnings else None
    if note_line and note_line not in ctx.notes:
        ctx.notes.append(note_line)


def _report_dropped_hdr10_metadata(output: str, meta: Dict[str, Any], ctx: "Context") -> None:
    """A PQ source's mastering-display / content-light metadata that a PQ output came out without
    (#401): measured on the written file, so whatever encoder or FFmpeg version dropped it is said.
    An output that is no longer PQ (color.py --to-sdr, an HLG conversion) was converted on purpose."""
    first = getattr(STATE, "first_input", None)
    src = first[2] if first and len(first) > 2 else None
    v = (meta or {}).get("video") or {}
    if not src or v.get("color_transfer") != "smpte2084":
        return
    if _several_sources(output, "video_inputs"):
        return  # several pictures: the first input's metadata need not be the output's source
    have = v.get("hdr10_static") or {}
    lost = [k for k in ("mastering_display", "content_light") if src.get(k) and not have.get(k)]
    if not lost:
        return
    names = {"mastering_display": "mastering display", "content_light": "content light level"}
    warn("the source's HDR10 " + " and ".join(names[k] for k in lost) + " metadata did not come through to this output "
         "(the encoder or this FFmpeg build did not write it); players may tone-map it differently",
         "hdr10_metadata_dropped", ctx=ctx, dropped=lost, codec=v.get("codec"))
    note_line = ctx.warnings[-1]["message"] if ctx.warnings else None
    if note_line and note_line not in ctx.notes:
        ctx.notes.append(note_line)


def _report_reduced_bit_depth(output: str, meta: Dict[str, Any], ctx: "Context") -> None:
    # A 10-bit (or deeper) picture written as 8-bit (#696, from #558): the reduction is decided
    # (docs/design-decisions.md, "After 3.6.0": an SDR H.264 line is 8-bit), saying so was not.
    # Measured on the written file for every tool; not for several pictures or a still.
    from .probe import MEDIA_EXT, _STILL_EXT
    src, out = (list(getattr(STATE, "first_input", None) or ()) + [None] * 4)[3], ((meta or {}).get("video") or {}).get("bit_depth")
    ext = os.path.splitext(output)[1].lower()
    if src and out and out < src and src > 8 and ext in MEDIA_EXT and ext not in _STILL_EXT and not _several_sources(output, "video_inputs"):
        ctx.notes.append(f"the source picture is {src}-bit and this output is {out}-bit: the encoder writes {out} bits "
                         f"(a ProRes master, --codec prores where the tool offers it, keeps the depth)")


# source_carry: the items compared, in report order. The first group is content a viewer or
# listener notices missing and raises the warning; the second is tags, listed but never warned
# about (every camera file has a creation_time, so a warning for it would fire on every run).
CARRY_CONTENT = ("subtitles", "chapters", "cover_art", "audio_channels", "attachments", "video_streams")
CARRY_TAGS = ("creation_time", "audio_language", "timecode")
_CARRY_NAMES = {"subtitles": "subtitle track", "chapters": "chapters", "cover_art": "cover picture",
                "audio_channels": "audio channels", "attachments": "attached files (a subtitle track's fonts)",
                "video_streams": "video streams"}


def source_carry(output: Optional[str], ctx: "Context", extra: Dict[str, Any]) -> "Optional[Dict[str, List[str]]]":
    """What the first input carried besides its picture and sound, and whether the written file
    still has it (#401): {"kept": [...], "dropped": [...]}, or None when the source had none of
    it or the two files are not comparable. Measured on the written file, so the tool, encoder or
    FFmpeg version that dropped it does not matter. A report, not a check: `verified` is not
    touched. Not compared: two or more picture or sound sources (which one's items the output
    should carry is the tool's choice), an output that is not a media file, and items bound to a
    stream the output does not have at all (a sound-only extract has no subtitle track or
    timecode to lose; a picture-only output has no audio channels). Audio channels are an item
    only for a surround source (more than two)."""
    from .probe import MEDIA_EXT, _STILL_EXT, carry_inventory
    first = getattr(STATE, "first_input", None)
    if not first or not output:
        return None
    if _several_sources(output, "video_inputs", "audio_inputs"):
        return None
    ext = os.path.splitext(output)[1].lower()
    if ext not in MEDIA_EXT or ext in _STILL_EXT:
        return None  # a still, a contact sheet or an animated GIF holds none of these
    src, out = carry_inventory(first[0]), carry_inventory(output)
    if not src or not out or os.path.realpath(first[0]) == os.path.realpath(output):
        return None
    kept: List[str] = []
    dropped: List[str] = []
    for item in CARRY_CONTENT + CARRY_TAGS:
        if not src.get(item):
            continue
        if item == "audio_channels" and src[item] <= 2:
            continue  # mono and stereo are what every tool writes; only a surround layout can be folded down
        if item == "video_streams" and src[item] <= 1:
            continue  # one picture is what every tool writes; only a second one can be left out
        if item in ("subtitles", "timecode", "attachments", "video_streams") and src["has_video"] and not out["has_video"]:
            continue
        if item in ("audio_channels", "audio_language") and not out["has_audio"]:
            continue
        if item == "timecode":
            # the value, not only its presence: a cut from 1 s that wrote the source's 01:00:00:00
            # on frame 30 kept a timecode that lies. A tool that moved the picture's start names
            # the label it wrote (STATE.expected_timecode, "" for none); any other keeps the source's
            want = getattr(STATE, "expected_timecode", None)
            want = src.get("timecode_value") if want is None else want
            (kept if want and out.get("timecode_value") == want else dropped).append(item)
            continue
        (kept if out.get(item, 0) >= src[item] else dropped).append(item)
    if not kept and not dropped:
        return None
    # The class guard for time (docs/defect-guards.json): an output of another length whose
    # chapters were carried by a tool that declared no time map (runner.with_mapped_chapters, or
    # runner.declare_time_map where FFmpeg's own handling is right) kept them at the source's
    # times. Seven ledger entries were one tool each moving time and leaving something behind
    # (#470, #653, #696); this is said for every tool, including one written after this line.
    if ("chapters" in kept and not getattr(STATE, "time_mapped", None)
            and abs((out.get("duration") or 0.0) - (src.get("duration") or 0.0)) > 0.1):
        warn(f"the output is {out.get('duration') or 0:.2f} s against the source's {src.get('duration') or 0:.2f} s, and its chapters "
             f"were carried at the source's times: the tool moved the picture in time without moving them",
             "chapters_not_retimed", source_chapters=src.get("chapter_times"), output_chapters=out.get("chapter_times"))
    said = set()
    if extra.get("dropped_non_av_streams") or any(w.get("code") == "non_av_streams_dropped" for w in ctx.fallbacks):
        said.add("subtitles")  # the tool's own field already says the track went
    loud = [i for i in dropped if i in CARRY_CONTENT and i not in said]
    if loud:
        parts = []
        for i in loud:
            if i in ("audio_channels", "video_streams"):
                parts.append(f"{src[i] - out.get(i, 0)} of its {src[i]} {_CARRY_NAMES[i]}")
            else:
                parts.append("its " + _CARRY_NAMES[i])
        warn("the source carried " + ", ".join(parts) + " that this output does not have "
             "(source_carry lists everything kept and dropped)",
             "source_items_dropped", ctx=ctx, dropped=loud)
        note_line = ctx.warnings[-1]["message"] if ctx.warnings else None
        if note_line and note_line not in ctx.notes:
            ctx.notes.append(note_line)
    return {"kept": kept, "dropped": dropped}


def _report_lost_subtitles(output: str, meta: Dict[str, Any], ctx: "Context", shown: Sequence[str]) -> None:
    """The subtitle track a result with several sources lost, which source_carry does not compare: looked for in `shown`,
    the inputs whose picture the output shows (emit()'s `picture_from`; the first input when the tool names none). sync,
    multicam, grid and a render of several clips left it out without a word."""
    from .probe import MEDIA_EXT, _STILL_EXT, carry_inventory
    ext = os.path.splitext(output)[1].lower()
    if not meta.get("video") or meta.get("subtitle_streams") or ext not in MEDIA_EXT or ext in _STILL_EXT:
        return
    lost = [p for p in dict.fromkeys(shown) if (carry_inventory(p) or {}).get("subtitles")]
    if lost:
        ctx.notes.append(warn(f"the subtitle track of {', '.join(lost)} is not in this output", "source_items_dropped", ctx=ctx,
                              dropped=["subtitles"], paths=lost)["message"])


def refuse(kind: str, reason: str, msg: str, *, hint: Optional[str] = None, code: int = 1,
           ctx: "Optional[Context]" = None, extra: "Optional[Dict[str, Any]]" = None, **details: Any) -> "None":
    """die() for a refusal a caller has to act on: `error.reason` is a stable snake_case code for
    *why* (output_exists, output_is_input, output_locked, plan_inputs_changed, ...), and
    `error.details` holds the facts the message is written from (paths, expected and actual
    values), so a caller never parses the prose. `extra` adds top-level keys as die()'s do."""
    die(msg, code=code, kind=kind, ctx=ctx, hint=hint, error_extra={"reason": reason, "details": json_safe(details)}, **(extra or {}))


def _record(bucket: str, msg: str, code: str, ctx: "Optional[Context]", data: Dict[str, Any], prefix: str) -> Dict[str, Any]:
    ctx = ctx or STATE
    msg = neutralize(msg)
    entry: Dict[str, Any] = {"code": code, "message": msg}
    entry.update(data)
    # once per run: a decision taken for every encode of a job (an AV1 encoder fallback, a CRF
    # clamp) is one record, though its stderr line is printed each time it is taken
    if entry not in getattr(ctx, bucket):
        getattr(ctx, bucket).append(entry)
    sys.stderr.write(f"{prefix}{msg}\n")
    return entry


def warn(msg: str, code: str, *, ctx: "Optional[Context]" = None, **data: Any) -> Dict[str, Any]:
    """Say something went other than asked, on stderr AND in the document
    (`diagnostics.warnings`: {code, message, ...data}). Use it where a bare info("warning: ...")
    would leave the caller of --json nothing to read (a source test refuses that spelling).
    Every code is listed in the contract (`json_output.diagnostic_codes`)."""
    return _record("warnings", msg, code, ctx, data, "warning: ")


def record_fallback(msg: str, code: str, *, ctx: "Optional[Context]" = None, **data: Any) -> Dict[str, Any]:
    """The run took another route than the asked one and went on (`diagnostics.fallbacks`)."""
    return _record("fallbacks", msg, code, ctx, data, "")


def record_skip(msg: str, code: str, *, ctx: "Optional[Context]" = None, **data: Any) -> Dict[str, Any]:
    """A step that was asked for, or would normally run, did not (`diagnostics.skipped`)."""
    return _record("skipped", msg, code, ctx, data, "")


def note(msg: str, ctx: "Optional[Context]" = None) -> None:
    """A plain `notes` line that also goes to stderr, made inert as messages are (#400)."""
    ctx = ctx or STATE
    msg = neutralize(msg)
    if msg not in ctx.notes:
        ctx.notes.append(msg)
    sys.stderr.write(f"{msg}\n")


def _merge_collector(doc: Dict[str, Any], ctx: "Context") -> None:
    """The collector into a result or failure document: ctx.notes join `notes` (once each), and
    the three record lists become `diagnostics`, present only when one of them is not empty
    (`warnings` and `skipped` are not top-level keys: check.py's `warnings` is a count and join.py's
    `skipped` its left-out inputs)."""
    extra_notes = [n for n in ctx.notes if n not in (doc.get("notes") or [])]
    if extra_notes:
        doc["notes"] = list(doc.get("notes") or []) + extra_notes
    if doc.get("notes"):
        # a tool's own notes can quote an input path (join.py's duplicates): made inert as messages are (#400)
        doc["notes"] = [neutralize(n) for n in doc["notes"]]
    diag = {k: list(getattr(ctx, k)) for k in ("warnings", "fallbacks", "skipped") if getattr(ctx, k)}
    if diag:
        merged = dict(doc.get("diagnostics") or {})
        for k, v in diag.items():
            merged[k] = list(merged.get(k) or []) + [e for e in v if e not in (merged.get(k) or [])]
        doc["diagnostics"] = merged


def audit(event: str, details: Dict[str, Any], *, default_path: Optional[str] = None, plan_sha256: Optional[str] = None,
          ctx: "Optional[Context]" = None) -> Dict[str, Any]:
    """Append one JSON line to the audit log: {ts, tool, event, pid, plan_sha256?, details}.
    The log is render.py's --audit-log FILE when given, else the event's own `default_path` (a
    plan's `<plan>.audit.jsonl`, a lock's hidden sibling); neither = nothing to write. Never under
    --dry-run (a dry run writes nothing). A write that fails is a recorded warning, never a
    failure of the run. Returns what happened, for the caller's `details.audit_log`."""
    import datetime
    ctx = ctx or STATE
    path = ctx.audit_log or default_path
    if not path:
        return {"path": None, "written": False, "reason": "no_audit_log"}
    if ctx.dry_run:
        return {"path": path, "written": False, "reason": "dry_run"}
    from _common import runner
    if runner.outside_batch(path):  # beside a plan a recipe step named, outside the batch
        return {"path": path, "written": False, "reason": "outside_batch"}
    rec: Dict[str, Any] = {"ts": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ"),
                           "tool": os.path.splitext(os.path.basename(sys.argv[0] or "?"))[0], "event": event, "pid": os.getpid()}
    if plan_sha256:
        rec["plan_sha256"] = plan_sha256
    rec["details"] = details
    try:
        # a default path is a hidden name in someone's output directory: never appended to through a
        # symlink planted there. A log the caller named (--audit-log) is opened as named.
        flags = os.O_WRONLY | os.O_APPEND | os.O_CREAT | (0 if ctx.audit_log else getattr(os, "O_NOFOLLOW", 0))
        checked = not ctx.audit_log and not hasattr(os, "O_NOFOLLOW")
        if checked and os.path.islink(path):
            raise OSError(f"{path} is a symbolic link")
        fd = os.open(path, flags, 0o666)
        if checked:
            # no O_NOFOLLOW (Windows): a link that appeared between the look above and the open is
            # caught after it -- the descriptor must be the file now at that name, not a link's
            # target -- and nothing is written through it
            try:
                st, at = os.fstat(fd), os.lstat(path)
                # st_nlink: a link swapped for a hard link to its target before the lstat would
                # otherwise pass the identity check; a log this tool created has one name
                if (stat.S_ISLNK(at.st_mode) or (st.st_dev, st.st_ino) != (at.st_dev, at.st_ino)
                        or not stat.S_ISREG(st.st_mode) or st.st_nlink != 1):
                    raise OSError(f"{path} was replaced by a link while it was opened")
            except BaseException:
                os.close(fd)
                raise
        with os.fdopen(fd, "a", encoding="utf-8") as f:
            f.write(json_text(json_safe(rec), sort_keys=True) + "\n")
    except OSError as exc:
        warn(f"could not append the {event} record to the audit log {path} ({exc}); the run is unaffected",
             "audit_log_unwritable", ctx=ctx, path=path, event=event, error=str(exc))
        return {"path": path, "written": False, "reason": "unwritable", "error": str(exc)}
    return {"path": path, "written": True}


USAGE_ENV = "FFMPEG_SKILL_USAGE_LOG"
USAGE: Dict[str, Any] = {}  # this run's usage record while it runs: start time, and how it ended (die() and argparse set `end`)


def usage_log_path() -> Optional[str]:
    """FFMPEG_SKILL_USAGE_LOG (#689): unset, empty or 0 = None (off); 1 = the user's state directory; else the file it names."""
    raw = os.environ.get(USAGE_ENV, "").strip()
    if raw != "1":
        return raw if raw not in ("", "0") else None
    base = os.environ.get("LOCALAPPDATA") if os.name == "nt" else os.environ.get("XDG_STATE_HOME")
    return os.path.join(base or os.path.join(os.path.expanduser("~"), ".local", "state"), "ffmpeg-skill", "usage.jsonl")


def start_usage_record() -> None:
    # add_common(): unset, nothing is registered and nothing is written anywhere. A path the run must not use is known
    # before the run starts, so it is a warning in the document (usage_record_refused) and no exit hook is registered.
    path = usage_log_path()
    if not path or "start" in USAGE or "refused" in USAGE:
        return
    from _common import runner
    real = os.path.normcase(os.path.realpath(path))
    named = {os.path.normcase(os.path.realpath(v)) for a in sys.argv[1:] for v in (a, a.partition("=")[2]) if v and v != "-"}
    why = (("not_absolute", "it is not an absolute path") if not os.path.isabs(path)
           else ("outside_roots", "it is outside the directories FFMPEG_SKILL_ROOTS allows") if runner.outside_roots(path, "output")
           else ("named_on_command_line", "it is a path this command line names") if real in named
           else ("not_a_regular_file", "it is not a regular file") if os.path.exists(real) and not os.path.isfile(real) else None)
    if why:
        USAGE["refused"] = why[0]
        warn(f"{USAGE_ENV} names a file this run does not append to: {why[1]}; no usage record is written, and the run is unaffected",
             "usage_record_refused", why=why[0])
        return
    import atexit
    import time
    USAGE["start"] = time.monotonic()
    atexit.register(_usage_at_exit)


def _usage_at_exit() -> None:
    """One JSON line per run: names and codes the skill defines, never a value, a path or text. start_usage_record()
    refused every path it could judge before the run; what is left here, after the document is printed, is an OS
    error or a file the run itself wrote or read turning out to be the log: one `usage record:` line on stderr, and
    the run's result and exit code stand (docs/design-decisions.md, #689)."""
    import re
    import time
    from _common import runner
    path, ctx = usage_log_path() or "", _CURRENT_CTX or STATE
    code = lambda v: v if isinstance(v, str) and re.fullmatch(r"[a-z0-9_]+", v) else None  # noqa: E731
    try:
        real = os.path.normcase(os.path.realpath(path))
        if real in {os.path.normcase(os.path.realpath(p)) for p in [*ctx.written, *ctx.checked, *ctx.video_inputs, *ctx.audio_inputs]}:
            raise OSError("it is one of this run's inputs or outputs")
        acts = getattr(getattr(ctx, "parser", None) or getattr(STATE, "parser", None), "_option_string_actions", {})
        given = [a.split("=", 1)[0] for a in sys.argv[1:sys.argv.index("--") if "--" in sys.argv else None] if a.startswith("-")]
        long = lambda f: [o for o in acts if f.startswith("--") and len(f) > 2 and o.startswith(f)]  # noqa: E731  argparse's abbreviations
        crashed, end = getattr(sys, "last_value", None) is not None, USAGE.get("end") or (None, None)
        with open(os.path.join(runner._TEMPLATES, os.pardir, "package.json"), encoding="utf-8") as f:
            version = str(json.load(f).get("version"))
        rec = {"tool": code(os.path.splitext(os.path.basename(sys.argv[0] or ""))[0]),
               "version": version if re.fullmatch(r"[0-9A-Za-z.+-]+", version) else None,
               "status": "failed" if crashed or end[0] else "completed", "kind": "internal" if crashed else code(end[0]),
               "reason": None if crashed else code(end[1]), "seconds": round(time.monotonic() - USAGE["start"], 2),
               "flags": sorted({f if f in acts else long(f)[0] for f in given if f in acts or len(long(f)) == 1}),
               "ffmpeg_major": (runner._FFMPEG_VERSION or (0, 0))[0] or None}
        os.makedirs(os.path.dirname(real), mode=0o700, exist_ok=True)
        with os.fdopen(os.open(real, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600), "a", encoding="utf-8") as f:  # the user's own, as its directory
            f.write(json_text(rec, sort_keys=True) + "\n")
    except Exception as exc:  # the record never fails the run it describes
        sys.stderr.write(f"usage record: not appended to {shown(path)} ({shown(exc)}); the run is unaffected\n")


def info(msg: str, ctx: "Optional[Context]" = None) -> None:
    # under --dry-run nothing is written; do not let scripts claim otherwise
    ctx = ctx or STATE
    if msg.startswith("wrote ") and ctx.dry_run:
        # a tool's summary reads the file it wrote; a dry run's is probe()'s unmeasured stub (0 s, 0x0, 0 fps, no
        # codec), which is not printed as if measured: `would write o.mp4 (0.000s, 0x0, None/None, correct)` (#77).
        # Only a group that ends the line or a clause: `clip (None).mp4`, a name, is left as it is
        msg = "[dry-run] would write " + re.sub(r" \(\)(?=,|$)", "", re.sub(r"\(([^()]*)\)(?=,|$)", lambda m: "(" + ", ".join(
            p for p in m[1].split(", ") if not _STUB_READING.fullmatch(p)) + ")", msg[len("wrote "):]))
    sys.stderr.write(f"{msg}\n")


# what a summary prints from the dry-run stub: a duration, size, rate, codec, colour tag or audio format never read
_STUB_READING = re.compile(r"(?:\w+=)?(?:0\.000s|0x0|0(?:\.0+)?fps|None(?:/None)*|audio None 0ch 0Hz|0 chapters)")


# The atexit plan hook takes no arguments, so emit()/die() record the Context they were given
# here; nothing passed a ctx = it stays None and the hook falls back to STATE, as before (1.10).
_CURRENT_CTX: "Optional[Context]" = None


def _set_current_ctx(ctx: "Context") -> None:
    global _CURRENT_CTX
    _CURRENT_CTX = ctx


ENV_HW_NOTE = ("the GPU encoder chosen by FFMPEG_SKILL_HW=1 (machine default; larger files than x264/x265 at matched "
               "quality: ~1.1-3.5x on VideoToolbox); rerun with --no-hw for a final deliverable")
ENV_NOT_FOR_DELIVERY_BASE = ("FFMPEG_SKILL_HW=1 is not applied to export.py's delivery presets (a delivered file is where "
                             "VideoToolbox's larger files cost most)")
ENV_NOT_FOR_DELIVERY_NOTE = ENV_NOT_FOR_DELIVERY_BASE + "; pass --hw to put this export on the GPU"


def env_not_for_delivery_note() -> str:
    """The note for an export the variable left on the CPU: the advice to pass --hw only on a
    machine that can take it (the same advice on a Linux box would send the caller to a flag that
    then reports the CPU encode)."""
    from _common import decision  # the same name the --hw decisions (and their tests) stand the platform in on
    return ENV_NOT_FOR_DELIVERY_NOTE if decision.hw_platform_reason() is None else ENV_NOT_FOR_DELIVERY_BASE


def _video_encoders(commands: Sequence[str]) -> "Tuple[Optional[str], Optional[str]]":
    """(the last video encoder the command lines name, or `copy` for a stream copy; that encoder's
    command line). A later copy (loudness.py after export's encode) keeps the encode before it."""
    import re as _re
    enc, line, copied = None, None, False
    for c in commands:
        for name in _re.findall(r"(?:^|\s)-(?:c:v|vcodec|codec:v)\s+(\S+)", c):
            if name == "copy":
                copied = True
            else:
                enc, line = name, c
        if _re.search(r"(?:^|\s)-(?:c|codec)\s+copy(?:\s|$)", c):
            copied = True
    if enc is None and copied:
        return "copy", None
    return enc, line


def hw_report(ctx: "Context", enc: Optional[str]) -> Dict[str, Any]:
    """The `hw` object for a run whose last video encoder was `enc` (None: this process recorded
    no encode -- batch.py, whose stages are child processes). `requested`: VideoToolbox was asked
    for this run's encodes (by --hw, by $FFMPEG_SKILL_HW where it applies, or for a stage);
    `source`: flag|env; `used`: the encoder that ran last is VideoToolbox; `fallback`: a job
    VideoToolbox refused was re-encoded on the CPU, here or in a stage; `notes`: why. Under
    --dry-run `used` is null and `fallback` false: nothing ran."""
    stages = list(ctx.hw_stages)
    requested = bool(ctx.hw) or any(st.get("requested") for st in stages)
    source = ctx.hw_source if ctx.hw else next((st.get("source") for st in stages if st.get("requested")), None)
    if not requested and ctx.hw_env_ignored:
        source = "env"
    if not requested and ctx.hw_auto:
        source = "auto"  # nobody asked: this build has no libx264/libx265, so VideoToolbox was the only encoder
    # a stage that reported its source without asking (export.py under the variable: requested
    # false, source env) still names where the request came from
    source = source or next((st.get("source") for st in stages if st.get("source")), None)
    vt = gpu_family(enc) is not None
    # `used` is what ran; a dry run ran nothing (the planned encoder is `encoder`), so null --
    # as waveform.py's `silent` is null when nothing was measured
    used = None if enc is None or ctx.dry_run else vt
    notes = list(ctx.hw_notes)
    if vt and source == "env" and not any(n.endswith(ENV_HW_NOTE) for n in notes):
        # the machine default, not this call, chose the GPU: say what it costs and how to opt out
        # (once: a stage that ran on it already said so)
        notes.append(ENV_HW_NOTE)
    if ctx.hw_env_ignored and enc not in (None, "copy") and not vt:
        notes.append(env_not_for_delivery_note())
    return {"requested": requested, "source": source, "used": used,
            "fallback": bool(ctx.hw_fallback) or any(st.get("fallback") for st in stages), "notes": notes}


def hw_quality_note(enc: Optional[str], line: Optional[str], no_cpu_encoder: bool = False) -> Optional[str]:
    """The `notes` line every GPU encode (VideoToolbox, NVENC) carries: its quality is not the CRF encode's.
    `no_cpu_encoder`: the build has no libx264/libx265, so `--no-hw` is no remedy and is not offered."""
    import re as _re
    if not gpu_family(enc):
        return None
    if gpu_family(enc) == "NVENC":
        # #694: -cq is NVENC's own constant-quality scale, set at CRF+1 from one measured clip
        m = _re.search(r"(?:^|\s)-cq\s+(\d+)", line or "")
        return (f"{enc}{' -cq ' + m.group(1) if m else ''} is not CRF-equivalent: --quality (or the preset's CRF) is set as "
                "NVENC's constant quality at CRF+1, so size and detail differ from the x264/x265 encode (one clip in #694: "
                "1.28x the bytes at SSIM 0.990 against 0.988); `verified` covers the output's measured properties, not "
                "quality parity with the CPU encode; --no-hw for the CRF encode")
    if enc == "prores_videotoolbox":
        return ("prores_videotoolbox is not prores_ks: the same 422 HQ profile from a different encoder, so size and detail "
                "differ from the CPU encode; `verified` covers the output's measured properties, not parity with the CPU "
                "encode; --no-hw for prores_ks")
    m = _re.search(r"(?:^|\s)-q:v\s+(\d+)", line or "")
    return (f"{enc}{' -q:v ' + m.group(1) if m else ''} is not CRF-equivalent: --quality (or the preset's CRF) is mapped "
            "to -q:v by an approximate SSIM fit (docs/design-decisions.md), so size and detail differ from the x264/x265 "
            "encode (~1.1-3.5x the bytes at matched SSIM); `verified` covers the output's measured properties, not quality "
            "parity with the CPU encode" + ("" if no_cpu_encoder else "; --no-hw for the CRF encode"))


def encode_record(enc: str, line: Optional[str], ctx: "Context") -> Dict[str, Any]:
    """`encode` (#576): the settings the last video encode ran with, read off its command line, so
    two runs that drifted show it: {codec, crf (null: prores, VideoToolbox), preset (null where the
    encoder has none), hw, policy: {locked, applied: the keys it set, the call not giving them} under $FFMPEG_SKILL_ENCODE, else null}."""
    import re as _re
    crf, preset = (_re.search(rf"(?:^|\s)-{k}(?::v)?\s+(\S+)", line or "") for k in ("crf", "preset"))
    codec = {"libx264": "h264", "libx265": "hevc", "libsvtav1": "av1", "libaom-av1": "av1", "prores_ks": "prores"}.get(enc, enc.split("_")[0])
    policy = ctx.encode_policy
    return {"codec": codec, "crf": int(crf[1]) if crf and crf[1].isdigit() else None, "preset": preset[1] if preset else None,
            "hw": gpu_family(enc) is not None, "policy": {"locked": bool(policy.get("locked")), "applied": list(policy.get("applied") or [])} if policy else None}


def _encoder_report(ctx: "Context") -> Dict[str, Any]:
    """`encoder`: the last video encoder this run's ffmpeg commands name (after any GPU->CPU
    fallback, since run() rewrites the recorded command), `copy` for a stream copy; absent when no
    command encoded video. `hw` (hw_report): present whenever VideoToolbox was asked for (--hw or
    $FFMPEG_SKILL_HW, a stage's, or the variable a delivery preset does not take)."""
    enc, line = _video_encoders(ctx.commands)
    out: Dict[str, Any] = {"encoder": enc} if enc else {}
    if enc and enc != "copy":
        out["encode"] = encode_record(enc, line, ctx)
    if ctx.fast:
        out["preview"] = True  # --fast: a draft's encoder settings, never the final (#576)
    if ctx.hw or ctx.hw_stages or ctx.hw_env_ignored or ctx.hw_auto:
        out["hw"] = hw_report(ctx, enc)
    return out


def _hw_notes_for(ctx: "Context") -> List[str]:
    """Top-level `notes` lines for the GPU encodes this result stands on: this tool's last encode,
    and (render.py) every stage that ran on VideoToolbox."""
    enc, line = _video_encoders(ctx.commands)
    out: List[str] = []
    cpu = {"h264_videotoolbox": "libx264", "hevc_videotoolbox": "libx265"}.get(enc or "")
    for note in [hw_quality_note(enc, line, cpu in ctx.hw_auto)] + [st.get("quality_note") for st in ctx.hw_stages]:
        if note and note not in out:
            out.append(note)
    return out


def absorb_stage_hw(stage: str, doc: Any, ctx: "Optional[Context]" = None) -> None:
    """render.py runs each stage as a child process: carry the stage's `hw` facts (fell back, and
    why; ran on VideoToolbox, with its quality note) into this result, which records only the
    command lines."""
    ctx = ctx or STATE
    hw = doc.get("hw") if isinstance(doc, dict) else None
    if not isinstance(hw, dict):
        return
    for n in hw.get("notes") or []:
        # once: this process may have said it already (waveform.py's own encode), or another stage
        if n not in ctx.hw_notes and not any(existing.endswith(": " + n) for existing in ctx.hw_notes):
            ctx.hw_notes.append(f"{stage}: {n}")
    enc, line = _video_encoders([str(c) for c in (doc.get("commands") or [])])
    quality = hw_quality_note(enc, line, hw.get("source") == "auto") if hw.get("used") else None
    ctx.hw_stages.append({"stage": stage, "requested": bool(hw.get("requested")), "source": hw.get("source"),
                          "used": hw.get("used"), "fallback": bool(hw.get("fallback")), "quality_note": quality})


def _stage_hw_notes(doc: Dict[str, Any]) -> List[str]:
    """The notes lines a stage's document carries only because of its GPU encode (its `hw.notes`
    and the VideoToolbox quality line): absorb_stage_hw() already reports those, once."""
    hw = doc.get("hw") if isinstance(doc.get("hw"), dict) else {}
    out = [str(n) for n in hw.get("notes") or []]
    enc, line = _video_encoders([str(c) for c in (doc.get("commands") or [])])
    for no_cpu in (False, True):
        q = hw_quality_note(enc, line, no_cpu)
        if q:
            out.append(q)
    return out


# A stage's own artifact checks: a stage that completed passed them (verify_output() fails the
# stage otherwise), and its artifact is an intermediate, so carrying them would only lengthen the list.
_STAGE_ARTIFACT_STEPS = ("probe", "exists")


def absorb_stage(stage: str, doc: Any, ctx: "Optional[Context]" = None) -> Dict[str, Any]:
    """A child tool's --json document into this result: its `hw` facts (absorb_stage_hw), its
    `diagnostics` records and its `notes` (each tagged with the stage it came from), and -- for a
    stage that completed in a real run -- its verification steps beyond the artifact probe, tagged
    with `stage`, which emit() adds to this result's own: the parent's `verified` is then the
    conjunction of every stage's (a stage that said `verified: false` without a failing step adds
    one `{step: verified, stage, ok: false}`). Returns the fields a re-raise of the stage's failure
    carries in its own `error`: the child's `reason` and `details`."""
    ctx = ctx or STATE
    absorb_stage_hw(stage, doc, ctx)
    if not isinstance(doc, dict):
        return {}
    for bucket in ("warnings", "fallbacks", "skipped"):
        for entry in (doc.get("diagnostics") or {}).get(bucket) or []:
            if isinstance(entry, dict):
                tagged = dict(entry, stage=entry.get("stage") or stage)
                if tagged not in getattr(ctx, bucket):
                    getattr(ctx, bucket).append(tagged)
    hw_only = _stage_hw_notes(doc)
    for n in doc.get("notes") or []:
        if not isinstance(n, str) or n in hw_only or n.endswith(ENV_HW_NOTE) or any(n.endswith(": " + h) for h in hw_only):
            continue
        # a nested stage's note (render.py inside a pack) already names its stage
        tagged_note = n if n.startswith(f"{stage}: ") else f"{stage}: {n}"
        if tagged_note not in ctx.notes:
            ctx.notes.append(tagged_note)
    if doc.get("status") == "completed" and not doc.get("dry_run") and not ctx.dry_run:
        carried = [dict(s, stage=s.get("stage") or stage) for s in doc.get("verification") or []
                   if isinstance(s, dict) and (s.get("step") not in _STAGE_ARTIFACT_STEPS or not s.get("ok"))]
        if doc.get("verified") is False and all(s.get("ok") for s in carried):
            carried.append({"step": "verified", "stage": stage, "ok": False})
        for s in carried:
            if s not in ctx.stage_verification:
                ctx.stage_verification.append(s)
    err = doc.get("error") if isinstance(doc.get("error"), dict) else {}
    return {k: err[k] for k in ("reason", "details") if err.get(k) is not None}


def steps_encoder_report(steps: Sequence["Tuple[str, Any]"]) -> Dict[str, Any]:
    """batch.py's per-item `encoder`, `hw` and `notes`, from the --json documents of the steps
    (child processes) that made the item: the last encoder a step ran (a later stream copy keeps
    the encode before it), and their GPU facts as render.py's result carries its stages'."""
    ctx = Context()
    ctx.dry_run = STATE.dry_run
    enc, encode = None, None
    for name, doc in steps:
        step_enc = doc.get("encoder") if isinstance(doc, dict) else None
        if step_enc and (step_enc != "copy" or enc is None):
            enc, encode = step_enc, doc.get("encode")
        absorb_stage_hw(name, doc, ctx)
    out: Dict[str, Any] = {"encoder": enc, **({"encode": encode} if encode else {})} if enc else {}
    if ctx.hw_stages:
        out["hw"] = hw_report(ctx, enc)
        quality = [st["quality_note"] for st in ctx.hw_stages if st.get("quality_note")]
        if quality:
            out["notes"] = list(dict.fromkeys(quality))
    return out


# The properties each writing tool does NOT measure about its output, by tool name: the unverified
# range U that every --json result reports (docs/contract.md "unverified"). A property listed here
# is one a caller might assume was checked; naming it is the difference between "verified" meaning
# "the listed properties were measured" and "everything is fine". Kept beside emit() so a tool
# cannot report verified without this list travelling with it.
UNVERIFIED: Dict[str, List[str]] = {
    "cut": ["picture_content"],
    "join": ["picture_content", "transition_look"],
    "fit": ["subject_framing"],
    "crop": ["subject_framing"],
    "caption": ["rendered_placement", "legibility"],
    "overlay": ["rendered_placement"],
    "graphics": ["rendered_placement"],
    "color": ["grade_look"],
    "export": ["picture_content"],
    "render": ["picture_content", "rendered_placement"],
    "silence": ["removed_span_content"],
    "audio": ["mix_balance"],
    "loudness": ["perceived_loudness"],
    "sync": ["lip_sync"],
    "multicam": ["lip_sync", "shot_choice"],
}


# a picture and its sound may differ in length by this much more than they did in the input
STREAM_LENGTH_TOLERANCE = 0.25
# how many seconds at each end of every kept stream the decode check decodes
DECODE_WINDOW_SECONDS = 1.0
# how much earlier than its window the tail decode starts reading (a seek past the last keyframe)
DECODE_SEEK_MARGIN_SECONDS = 10.0
# how far back the one retry of an empty tail reads (a GOP longer than the margin)
DECODE_LONG_GOP_SECONDS = 60.0


def _expected_count(want: Any) -> int:
    """`expect_streams` values: a count, or True/False for "at least one" / "none"."""
    return int(want) if not isinstance(want, bool) else (1 if want else 0)


def stream_inventory_step(meta: Dict[str, Any], expect: Dict[str, Any]) -> Dict[str, Any]:
    """The output's stream composition checked against what the operation should have produced
    (#367: a cut of an MPEG-TS source lost its whole video stream and still said verified: true,
    because the only properties measured were duration and start skew). `expect` comes from the
    input's own probe and the tool's arguments (provenance "input_premeasurement"): a stream the
    input had and the operation was not told to drop must still be there. A value is a count
    (the cut, join and export writers map one stream of each kind) or a bool for "at least one";
    fewer streams than that is `missing`."""
    counts = meta.get("stream_counts") or {k: int(bool(meta.get(k))) for k in expect}
    want = {k: _expected_count(v) for k, v in expect.items()}
    got = {k: int(counts.get(k) or 0) if meta.get(k) else 0 for k in expect}
    missing = [k for k in expect if got[k] < want[k]]
    step: Dict[str, Any] = {"step": "streams", "property": "stream_inventory",
                            "expected": {k: want[k] > 0 for k in expect}, "measured": {k: got[k] > 0 for k in expect},
                            "expected_count": want, "measured_count": got,
                            "provenance": "input_premeasurement", "ok": not missing}
    if missing:
        step["missing"] = missing
    return step


def _finite(v: Any) -> Optional[float]:
    return float(v) if isinstance(v, (int, float)) and math.isfinite(v) else None


def own_length(s: Optional[Dict[str, Any]]) -> Optional[float]:
    """The length of one probed stream (`meta["video"]`, `meta["audio"]`): its duration, else the
    DURATION tag Matroska/WebM keep, which is where the stream ENDS on the file's clock (the
    muxer's last timestamp plus its packet's duration), not how long it lasts: a sound from 1 s
    to 6 s is tagged 6. The tag less the stream's start (from 0 when the start is a priming
    frame before 0). A value that is not a finite number is no length (a NaN compares false and
    would pass every check)."""
    s = s or {}
    duration = _finite(s.get("duration"))
    if duration is not None and duration > 0:
        return duration
    tagged = _finite(s.get("tagged_duration"))
    if tagged is None:
        return None
    length = tagged - max(_finite(s.get("start_time")) or 0.0, 0.0)
    return length if length > 0 else None


def own_end(s: Optional[Dict[str, Any]]) -> Optional[float]:
    """Where one probed stream ends on the file's own timestamps: its start plus its duration,
    else the Matroska/WebM DURATION tag, which is already that end."""
    s = s or {}
    duration = _finite(s.get("duration"))
    if duration is not None and duration > 0:
        return (_finite(s.get("start_time")) or 0.0) + duration
    if own_length(s) is None:
        return None
    return _finite(s.get("tagged_duration"))


def stream_length(meta: Dict[str, Any], kind: str) -> Optional[float]:
    """One stream's own length (own_length())."""
    return own_length(meta.get(kind))


LENGTH_UNREAD_HINT = ("remux the file so its container states a length (export.py INPUT --preset copy -o remuxed.mkv), "
                      "then run this on the remux")


def input_length(meta: Optional[Dict[str, Any]], path: Optional[str] = None) -> float:
    """An input's length in seconds, for a tool that computes with it (#491). A file that states
    no length (Matroska written to a pipe: ffprobe prints N/A for the container and every stream)
    probes as duration None, and `meta.get("duration") or 0.0` read that as a clip 0 s long: a
    speed factor of 0.00x, "--at 1 is outside the clip (0..0.000)", a reverse of no frames. Unread
    is not zero, so this refuses, as check.py's duration row says "could not measure". A dry run's
    pending input (probe()'s stub, duration 0.0), a stated length of 0 and a still picture (one
    image read by an image demuxer has no length to state) pass through as before."""
    meta = meta or {}
    length = meta.get("duration")
    fmt = meta.get("format") or ""
    still = fmt == "image2" or fmt.endswith("_pipe")  # probe._is_still()'s rule, on the probe document
    if length is None and not meta.get("dry_run") and not still:
        die(f"the length of {path or meta.get('file') or 'the input'} could not be read: neither its container nor "
            "its streams state one, and this operation is computed from the input's length",
            kind="input", hint=LENGTH_UNREAD_HINT)
    return float(length or 0.0)


STILL_AS_CLIP_HINT = ("make a clip of the still first (insert.py STILL --duration SECONDS), "
                      "then run this on that clip")


def refuse_still(meta: Optional[Dict[str, Any]], path: Optional[str], why: str) -> None:
    """Refuse a still picture given where a clip with a length is needed (#531), kind input, naming
    the input and insert.py. input_length() lets a still through as 0 s (grid.py and broll.py show
    one for as long as the clip beside it), and a tool that then computed with that 0 refused with
    a length of 0.000 or a speed of 0.00x, or wrote nothing and failed as kind output. `why` says
    what the tool needed the length for. A dry run's pending input is not a still."""
    meta = meta or {}
    fmt = str(meta.get("format") or "")
    if meta.get("dry_run") or not (fmt == "image2" or fmt.endswith("_pipe")):  # probe._is_still()'s rule
        return
    die(f"{path or meta.get('file') or 'the input'} is a still picture (one image, no length of its own): {why}",
        kind="input", hint=STILL_AS_CLIP_HINT)


def stream_end(meta: Dict[str, Any], kind: str) -> Optional[float]:
    """Where one stream ends on the file's timeline (own_end())."""
    return own_end(meta.get(kind))


def file_origin(meta: Dict[str, Any]) -> float:
    """Where the file's timeline starts: the container's start time, else its earliest stream's.
    A -ss, a cut's --start and a window are counted from here, while stream starts and ends are
    on the file's own timestamps."""
    if isinstance(meta.get("start_time"), (int, float)):
        return float(meta["start_time"])
    starts = [(meta.get(k) or {}).get("start_time") for k in ("video", "audio")]
    return min([s for s in starts if isinstance(s, (int, float))] or [0.0])


def stream_lengths_step(meta: Dict[str, Any], references: Sequence[Dict[str, Any]],
                        tolerance: float = STREAM_LENGTH_TOLERANCE,
                        windows: Optional[Sequence[Tuple[float, float]]] = None) -> Dict[str, Any]:
    """Where the picture and the sound of the output end, against each other, allowing the gap
    the inputs already had. A filename with a space was reported to have lost 40 s of sound with
    no error: the container's length is the longest stream's, so a duration check passes while
    one stream stops early. `short` names a stream that ends more than `tolerance` (plus the
    inputs' own shortfall, summed over the inputs) before the other one. Ends, not lengths: a
    stream that only starts late is the start-skew check's (cut.py reports it in a note). A length
    that cannot be read is not a pass (`not_measured`). `windows` (cut.py's requested ranges, on
    the input's own timeline) count only the gap the input has inside them: a source whose video
    runs 5 s past its sound allows nothing to a cut from its middle."""
    kinds = ("video", "audio")
    lengths = {k: stream_length(meta, k) for k in kinds}
    step: Dict[str, Any] = {"step": "stream_lengths", "property": "stream_end", "measured": lengths,
                            "tolerance": tolerance, "provenance": "input_premeasurement"}
    unknown = [k for k in kinds if lengths[k] is None]
    if unknown:
        return dict(step, ok=False, reason="not_measured: no length for the %s stream" % " and ".join(unknown))
    allowed: Dict[str, float] = {k: 0.0 for k in kinds}
    unread_input = False
    for ref in references:
        if not all(ref.get(k) for k in kinds):
            continue  # an input with one stream (join's silent clip) brings no gap of its own
        ref_ends = {k: stream_end(ref, k) for k in kinds}
        if None in ref_ends.values():
            unread_input = True  # its gap is unknown, not zero
            continue
        rel = {k: ref_ends[k] - file_origin(ref) for k in kinds}  # the clock cut's ranges are on
        for s, e in (windows or [(0.0, max(rel.values()))]):
            inside = {k: max(s, min(e, rel[k])) for k in kinds}
            top = max(inside.values())
            for k in kinds:
                allowed[k] += top - inside[k]
    ends = {k: stream_end(meta, k) for k in kinds}
    last = max(ends.values())
    raw = {k: last - ends[k] for k in kinds}
    short = [k for k in kinds if raw[k] > allowed[k] + tolerance]
    step.update(ends={k: round(v, 3) for k, v in ends.items()}, shortfall={k: round(v, 3) for k, v in raw.items()},
                input_shortfall={k: round(v, 3) for k, v in allowed.items()}, ok=not short)
    if short and unread_input:
        # a gap the output has may be one an input already had: neither a pass nor a "short"
        step["input_shortfall"] = None
        step["reason"] = ("not_measured: an input's stream length cannot be read, so whether the %s gap "
                          "was already in the input is unknown" % " and ".join(short))
    elif short:
        step["short"] = short
    return step


def decode_step(path: str, meta: Dict[str, Any], kinds: Sequence[str], window: float = DECODE_WINDOW_SECONDS) -> Dict[str, Any]:
    """Decode the first `window` seconds of every kept stream and the last `window` before that
    stream's own end, and count the frames. A stream ffprobe lists from the container header can
    still hold nothing a decoder accepts; the inventory and length checks read the header, this
    one reads the payload. The tail read starts DECODE_SEEK_MARGIN_SECONDS earlier, so a seek that
    lands past the last keyframe (MPEG-TS seeks by timestamp, not to a keyframe) still decodes,
    but only frames in the last `window` count, and the read stops a second past the end. A
    stream whose own end cannot be read is not decoded at its end: its tail is `not_measured`,
    not undecodable (the container's end is the longest stream's, not this one's)."""
    from _common.runner import require_tool, run_analysis
    ffmpeg = require_tool("ffmpeg")
    frames: Dict[str, Dict[str, int]] = {}
    unmeasured: List[str] = []
    for kind in kinds:
        # 0:V is the motion picture only: an attached cover picture would be 0:v:0
        sel = ["-map", "0:%s:0" % ("V" if kind == "video" else "a"), "-f", "framecrc", "-"]
        base = [ffmpeg, "-hide_banner", "-nostdin", "-v", "error"]
        origin = file_origin(meta)
        # the head is the stream's own first window: sound that starts 2 s in has none in the file's
        head_from = max(0.0, ((meta.get(kind) or {}).get("start_time") or origin) - origin)
        head = run_analysis(base + ["-ss", "%.3f" % head_from, "-i", path, "-t", "%g" % window] + sel, check=False)
        frames[kind] = {"head": _framecrc_frames(head) if head.returncode == 0 else 0}
        # the stream's own end only: the container's is the longest stream's, and a shorter stream
        # read there would decode nothing and be called undecodable when it is only unmeasured
        end = stream_end(meta, kind)
        if end is None:
            frames[kind]["tail"] = 0
            unmeasured.append(kind)
            continue
        tail_from = max(0.0, end - origin - window - DECODE_SEEK_MARGIN_SECONDS)  # -ss counts from the origin
        # -copyts keeps the file's own timestamps, the timeline `end` is measured on
        def tail_frames(start: float) -> int:
            proc = run_analysis(base + ["-copyts", "-ss", "%.3f" % start, "-t", "%g" % (end - origin - start + 1.0), "-i", path]
                                + sel, check=False)
            return _framecrc_frames(proc, since=end - window) if proc.returncode == 0 else 0
        frames[kind]["tail"] = tail_frames(tail_from)
        if not frames[kind]["tail"] and tail_from > 0:
            # a GOP longer than the margin (long-GOP MPEG-TS) has no keyframe after tail_from: read
            # once more from up to DECODE_LONG_GOP_SECONDS earlier before calling it undecodable
            # (bounded, so a failing hour-long stream is not decoded whole)
            frames[kind]["tail"] = tail_frames(max(0.0, end - origin - window - DECODE_LONG_GOP_SECONDS))
    bad = [k for k in kinds if not all(frames[k].values())]
    # no provenance: it says where an expected value came from, and this step has none (#403: it
    # said "measurement", which is not one of the contract's values)
    step: Dict[str, Any] = {"step": "decode", "property": "decodable", "frames": frames, "window": window,
                            "ok": not bad}
    if bad:
        step["undecodable"] = [k for k in bad if k not in unmeasured]
    if unmeasured:
        step["reason"] = "not_measured: no end time for the %s stream" % " and ".join(unmeasured)
    return step


def _framecrc_frames(proc: Any, since: Optional[float] = None) -> int:
    """Frames in ffmpeg's framecrc output; with `since`, only those still on screen after that time
    (pts plus duration past it: a last frame held for 2 s starts before the window and still
    counts, one that ends exactly at it does not). Rows
    are `stream, dts, pts, duration, size, crc`, timestamps in the `#tb N: num/den` time base."""
    tb: Dict[str, float] = {}
    n = 0
    for line in (proc.stdout or "").splitlines():
        if line.startswith("#tb "):
            idx, frac = line[4:].split(":", 1)
            num, den = frac.strip().split("/")
            tb[idx.strip()] = float(num) / float(den)
        elif line and not line.startswith("#"):
            cols = [c.strip() for c in line.split(",")]
            if since is None:
                n += 1
            elif len(cols) > 3 and cols[0] in tb and (float(cols[2]) + float(cols[3])) * tb[cols[0]] > since + 1e-6:
                n += 1
    return n


def file_identity(path: str) -> "Optional[Dict[str, int]]":
    """{size, mtime_ns} of a file this run wrote or measured (2.24): what ties a later check.py
    --expect-identity to this file rather than to whatever sits at the path then. None when the
    path is not a regular file."""
    try:
        st = os.stat(path)
    except OSError:
        return None
    return {"size": st.st_size, "mtime_ns": st.st_mtime_ns} if os.path.isfile(path) else None


_RESULT_FIELDS = frozenset({"status", "dry_run", "commands", "probe", "output_identity", "verified", "lossless"})
_OUTPUT_MEASUREMENTS = frozenset({
    "duration", "width", "height", "resolution", "fps", "size_bytes",
    "output_duration", "output_width", "output_height", "output_resolution", "output_fps", "output_size_bytes",
})


def _verified_artifact(path: str) -> bool:
    identity = file_identity(path)
    if not identity or not identity["size"]:
        return False
    if os.path.splitext(path)[1].lower() not in MEDIA_EXT:
        return True
    meta = probe(path, role="output", required=False)
    return bool(meta.get("video") or meta.get("audio"))


def emit(output: Optional[str], *, ctx: "Optional[Context]" = None,
         verification_paths: Sequence[str] = (), **extra: Any) -> None:
    """Final stdout line: the output path, or a JSON document with --json.

    `ctx` is the optional per-request Context added in 1.10 (2.0 makes it required, issue #189 B);
    omitted, every read falls back to the process-global STATE as before. A tool with no
    single output can name the files its verification steps concern in verification_paths."""
    ctx = ctx or STATE
    _set_current_ctx(ctx)  # so the atexit hook writes (or skips) this ctx's plan, not STATE's
    USAGE.pop("end", None)
    meta: Dict[str, Any] = {}
    shown = extra.pop("picture_from", None) or [first[0] for first in (STATE.first_input,) if first]
    if output and not ctx.dry_run:
        meta = verify_output(output)  # dies (status: failed, kind: output) if the artifact is unusable
    # what the source had and the file lost is said for every tool. One that writes a file per target
    # has no single output (loudness.py --versions): its first file is compared, all are made alike
    compared = output or next((p for p in extra.get("outputs") or () if os.path.splitext(p)[1].lower() in MEDIA_EXT), None)
    if compared and not ctx.dry_run:
        found = meta or probe(compared, role="output", required=False)
        _report_dropped_audio_tracks(compared, found, ctx)
        _report_dropped_hdr10_metadata(compared, found, ctx)
        _report_reduced_bit_depth(compared, found, ctx)
        carry = source_carry(compared, ctx, extra)
        if carry and "source_carry" not in extra:
            extra["source_carry"] = carry
        if not carry and "dropped_non_av_streams" not in extra:
            _report_lost_subtitles(compared, found, ctx, shown)
    if ctx.json:
        for key in _RESULT_FIELDS.intersection(extra):
            del extra[key]
        if output and ctx.dry_run:
            for key in _OUTPUT_MEASUREMENTS.intersection(extra):
                extra[key] = None
        doc: Dict[str, Any] = {"status": "completed", "output": output, "dry_run": ctx.dry_run, "commands": list(ctx.commands)}
        probed = bool(meta and not meta.get("dry_run"))
        if probed and meta.get("duration") is not None:
            # the first thing a caller reads: what the file is, and where its length misses what
            # was asked (a 120 ms miss of a stream copy sat in duration_error_ms under verified: true)
            v, got, want = meta.get("video") or {}, float(meta["duration"]), extra.get("expected_duration")
            miss = f" (ASKED {want:.3f} s: {abs(got - want):.3f} s {'longer' if got > want else 'shorter'})" if isinstance(want, (int, float)) and abs(got - want) > 0.04 else ""
            shape = f", {v.get('width')}x{v.get('height')}, {v.get('fps')} fps" if v else ""
            doc = {"status": "completed", "wrote": f"{got:.3f} s{miss}{shape}, " + ("picture and sound" if v and meta.get("audio") else "picture only" if v else "sound only"), **doc}
        # a hint is what the caller does next (silence.py's --threshold when nothing was removed), so
        # it is read with the first line, not after the commands and the probe (#684)
        doc = {**{k: doc[k] for k in ("status", "wrote") if k in doc}, **({"hint": extra["hint"]} if extra.get("hint") else {}), **doc}
        if probed:
            doc["probe"] = meta
        identity = file_identity(output) if output and not ctx.dry_run else None
        if identity:
            doc["output_identity"] = identity
        # What this tool itself verified about its artifact (issue #189 C, "verify as part of the
        # contract"): the probe every writing tool runs, plus the measurements a tool adds
        # (`verification` extra: loudness after the write, a platform check). `verified` is true
        # only when the file was written, probed, and every self-check met its target; a dry run
        # verified nothing. Spec failures the tool cannot fix on its own (export's loudness gap)
        # keep status completed and say verified: false, so a caller keys on one field.
        expect_streams = extra.pop("expect_streams", None)
        stream_reference = extra.pop("stream_reference", None)
        stream_windows = extra.pop("stream_windows", None)
        own_steps = extra.pop("verification", None) or []
        steps: List[Dict[str, Any]] = ([{"step": "probe", "ok": True}] if probed else [])
        steps.extend(s for s in own_steps if s.get("step") != "probe")
        if probed and expect_streams:
            steps.append(stream_inventory_step(meta, expect_streams))
            kept = [k for k in ("video", "audio") if _expected_count(expect_streams.get(k, 0))]
            if stream_reference is not None and len(kept) == 2:
                steps.append(stream_lengths_step(meta, stream_reference, windows=stream_windows))
            present = [k for k in kept if meta.get(k)]
            if present:
                steps.append(decode_step(output, meta, present))
        # a tool that ran others (render.py) verified what its stages verified too (absorb_stage())
        steps += [s for s in ctx.stage_verification if s not in steps]
        non_media = bool(output and not ctx.dry_run and os.path.splitext(output)[1].lower() not in MEDIA_EXT)
        if non_media:
            steps.insert(0, {"step": "exists", "ok": True})
        if ctx.dry_run:
            steps = []
        passed = bool(steps) and all(s.get("ok") is True for s in steps)
        evidence = probed or non_media
        if passed and not evidence and verification_paths:
            evidence = all(_verified_artifact(path) for path in dict.fromkeys(verification_paths))
        doc["verified"] = bool(passed and evidence)
        doc["lossless"] = bool(probed and output and stream_copy_output(ctx, output))
        # a failed check asserts that something in artifact, reference, instrument or the expected
        # value's provenance is wrong; until a tool knows which, it says it does not know
        steps = [dict(s, attribution=s.get("attribution") or "unresolved") if s.get("ok") is False else s for s in steps]
        doc["verification"] = steps
        tool = os.path.splitext(os.path.basename(sys.argv[0] or ""))[0]
        if output and not ctx.dry_run and tool in UNVERIFIED and "unverified" not in extra:
            measured = (extra.get("placement") or {}).get("measured")  # #547: the box of what was drawn
            doc["unverified"] = [p for p in UNVERIFIED[tool] if not (measured and p == "rendered_placement")]
            if tool in ("export", "render") and (extra.get("picture") or extra.get("stage_pictures")):
                doc["unverified"].append("subject_framing")
        doc.update(_encoder_report(ctx))
        doc.update(extra)
        hw_notes = [n for n in _hw_notes_for(ctx) if n not in (doc.get("notes") or [])]
        if hw_notes:
            doc["notes"] = list(doc.get("notes") or []) + hw_notes
        _merge_collector(doc, ctx)
        if ctx.plan:
            doc["plan"] = write_plan(ctx.plan, output, extra, ctx=ctx)
        print_json(_brief(doc, meta if probed else {}) if ctx.json_brief else doc)
    elif ctx.plan:
        print(write_plan(ctx.plan, output, extra, ctx=ctx))
    elif output:
        print(output)


# Keys the brief document replaces or drops: the full probe (summarised), the command lines
# (counted) and the per-step verification list (its verdict stays as `verified`; a step that
# did not pass is kept, #682).
_BRIEF_DROP = ("probe", "commands", "verification")


def _brief_summary(meta: Dict[str, Any], extra: Dict[str, Any]) -> Dict[str, Any]:
    """The handful of output facts a caller reports or branches on, from the probe this tool
    already ran -- plus the measured loudness when the tool measured one. Keys whose value is
    unknown are left out rather than emitted as null."""
    video = (meta or {}).get("video") or {}
    audio = (meta or {}).get("audio") or {}
    summary: Dict[str, Any] = {}
    duration = (meta or {}).get("duration")
    if duration is not None:
        summary["duration_s"] = round(float(duration), 3)
    for key, value in (("width", video.get("width")), ("height", video.get("height")), ("fps", video.get("fps")),
                       ("vcodec", video.get("codec")), ("acodec", audio.get("codec")), ("channels", audio.get("channels"))):
        if value is not None:
            summary[key] = value
    lufs = None
    for source, key in ((extra.get("result"), "input_i"), (extra.get("measured"), "input_i")):
        if lufs is None and isinstance(source, dict):
            lufs = _to_float(source.get(key))
    for step in extra.get("verification") or []:
        if lufs is None and isinstance(step, dict):
            lufs = _to_float(step.get("lufs"))
    # a silent file measures -inf, which json.dumps writes as the non-standard -Infinity: the
    # brief document stays valid JSON by leaving the key out instead (the full document's own
    # `measured`/`result` still carries whatever the tool reported).
    if lufs is not None and math.isfinite(lufs):
        summary["lufs"] = round(lufs, 2)
    return summary


def _brief(doc: Dict[str, Any], meta: Dict[str, Any]) -> Dict[str, Any]:
    """--json-brief: the same success document with the bulky parts replaced by what a caller
    acts on. Same keys, same meanings -- `commands` becomes the count of the command lines,
    `probe` becomes `summary` -- plus every tool-specific key the tool itself passed to emit().
    Failures are untouched: die() prints the full failure document either way."""
    # the full document's first lines in its order: what the file is, then what to do next
    brief: Dict[str, Any] = {k: doc[k] for k in ("status", "wrote", "hint") if doc.get(k)}
    brief.update({"output": doc["output"], "dry_run": doc["dry_run"], "verified": doc.get("verified", False)})
    summary = _brief_summary(meta, doc)
    if summary:
        brief["summary"] = summary
    brief["commands"] = len(doc.get("commands") or [])
    for key, value in doc.items():
        if key not in brief and key not in _BRIEF_DROP:
            brief[key] = value
    # #682: a passing list is dropped (`verified` is its verdict); a step that did not pass is why
    # `verified` is false, so it stays: the caller of the brief form reports it without a re-run
    if failed := [s for s in doc.get("verification") or [] if s.get("ok") is not True]:
        brief["verification"] = failed
    # the emoji report is a full inventory in the long document; brief keeps the two fields a
    # caller branches on (did colour happen, and how many)
    if isinstance(brief.get("emoji"), dict):
        brief["emoji"] = {k: v for k, v in brief["emoji"].items() if k in ("mode", "count")}
    return brief


PLAN_VERSION = 1


_PLAN_STRIP = ("--plan", "--dry-run", "--json", "--json-brief")


def is_output_shape_flag(token: str) -> bool:
    """`--json-brief`, or an abbreviation argparse reads as it (`--json-b`): the flag that changes
    the shape of the document a tool prints. A plan's argv and a plan's execution leave it out
    (A181): render.py runs the planned tool with --json and reads its full document, whose
    `commands` the brief form replaces with a count, and executing a plan recorded with it crashed
    on that count."""
    return token.startswith("--json-") and "--json-brief".startswith(token)


def _command_complete(line: str) -> bool:
    """Whether a `$ CMD` / `[dry-run] $ CMD` stderr line holds the whole command: run() prints it
    shell-quoted, so a quote still open at the end of the line is an argument with a line break in
    it (a `-metadata title=` with two lines), continued on the next stderr line."""
    body = line[2:] if line.startswith("$ ") else line[len("[dry-run] $ "):]
    try:
        shlex.split(body)
    except ValueError:
        return False
    return True


def stderr_records(stderr: str) -> "List[Tuple[bool, str]]":
    """A sibling tool's stderr as (is_command, text) records, in order, for a tool that ran it
    (render.py's stages and plans): `$ CMD` is the command CMD, a `[dry-run]` line is kept whole as
    a command record (what render.py has always listed for a dry run), anything else is a line to
    pass on. A command whose quoted argument holds a line break spans several stderr lines; they
    are one record again, joined with the break they had (A4: one ffmpeg command became two
    records, the second passed on as prose). A quote that never closes leaves the lines as they
    were."""
    lines = stderr.splitlines(keepends=True)
    out: "List[Tuple[bool, str]]" = []
    i = 0
    while i < len(lines):
        line = lines[i].rstrip("\r\n")
        i += 1
        if not (line.startswith("$ ") or line.startswith("[dry-run]")):
            out.append((False, line))
            continue
        if line.startswith("$ ") or line.startswith("[dry-run] $ "):
            text, j = line, i
            while not _command_complete(text) and j < len(lines):
                text = text + lines[j - 1][len(lines[j - 1].rstrip("\r\n")):] + lines[j].rstrip("\r\n")
                j += 1
            if _command_complete(text):
                line, i = text, j
        out.append((True, line[2:] if line.startswith("$ ") else line))
    return out


def _plan_at_exit() -> None:
    ctx = _CURRENT_CTX or STATE
    if ctx.plan and not ctx.plan_written:
        try:
            write_plan(ctx.plan, None, {}, ctx=ctx)
        except SystemExit:
            pass


def _plan_inputs(commands: Sequence[str], argv: Sequence[str] = (), ctx: "Optional[Context]" = None) -> List[str]:
    """Every existing file the plan depends on: the `-i` inputs of the planned commands, any
    existing file named in argv, and files registered by the input readers or by
    escape_filter_path(). Registered paths come from parsed inputs and may start with a dash."""
    import shlex
    seen: Dict[str, None] = {}
    candidates = [a for a in argv if a and not a.startswith("-")] + (ctx or STATE).plan_inputs
    for a in candidates:
        if a and a not in seen and os.path.isfile(a):
            seen[a] = None
    for line in commands:
        try:
            toks = shlex.split(line.split("] ", 1)[1] if line.startswith("[dry-run] ") else line)
        except ValueError:
            continue
        for i, tok in enumerate(toks[:-1]):
            if tok == "-i" and os.path.isfile(toks[i + 1]) and toks[i + 1] not in seen:
                seen[toks[i + 1]] = None
    return list(seen)


def _planned_outputs(commands: Sequence[str]) -> List[str]:
    """The file each planned command writes: its last argument, unless that is stdout, a pipe or
    an option (a measurement's `-f null -`)."""
    import shlex
    out: List[str] = []
    for line in commands:
        try:
            toks = shlex.split(line.split("] ", 1)[1] if line.startswith("[dry-run] ") else line)
        except ValueError:
            continue
        if len(toks) > 1 and toks[-1] != "-" and not toks[-1].startswith(("pipe:", "-")):
            out.append(toks[-1])
    return out


def _plan_unbound_inputs(commands: Sequence[str], ctx: "Optional[Context]" = None) -> List[str]:
    """The inputs _plan_inputs() could not fingerprint because they did not exist when the plan
    was made: a planned command's `-i` file (or a side input registered through
    escape_filter_path) that is not on disk and is not written by an earlier planned command (the
    tool's own intermediates are bound by the command that makes them). render.py reports them on
    execution: nothing checks that their content is what the plan was made for."""
    import shlex
    ctx = ctx or STATE
    produced: List[str] = []
    out: List[str] = []

    def consider(p: str) -> None:
        if (not p or p == "-" or p.startswith("pipe:") or p in ctx.plan_generated_inputs or os.path.exists(p)
                or os.path.abspath(p) in produced or os.path.abspath(p) in out):
            return
        out.append(os.path.abspath(p))
    for p in ctx.plan_inputs:
        consider(p)
    for line in commands:
        try:
            toks = shlex.split(line.split("] ", 1)[1] if line.startswith("[dry-run] ") else line)
        except ValueError:
            continue
        fmt = None  # an input's -f (lavfi's "inputs" are filter graphs, not files)
        for i, tok in enumerate(toks[:-1]):
            if tok == "-f":
                fmt = toks[i + 1]
            elif tok == "-i":
                if fmt != "lavfi":
                    consider(toks[i + 1])
                fmt = None
        if toks:
            produced.append(os.path.abspath(toks[-1]))
    return out


def write_plan(path: str, output: Optional[str], extra: Dict[str, Any], ctx: "Optional[Context]" = None) -> str:
    """The dry run as an artifact: what will run, on which exact inputs, producing what, checked
    how. `render.py PLAN` executes it after re-fingerprinting the inputs (issue #189 C).

    `ctx` is the Context whose commands and inputs the plan describes (emit()/die() pass the one
    they were given); omitted, it is the process-global STATE as before."""
    import datetime
    ctx = ctx or STATE
    argv = [a for a in sys.argv[1:]]
    cleaned: List[str] = []
    skip = False
    for a in argv:
        if skip:
            skip = False
            continue
        if a in _PLAN_STRIP or is_output_shape_flag(a):
            skip = a == "--plan"
            continue
        if a.startswith("--plan="):
            continue
        cleaned.append(a)
    tool = os.path.splitext(os.path.basename(sys.argv[0]))[0]
    verify: List[Dict[str, Any]] = [{"tool": "probe"}] if output else []
    platform = None
    if "--platform" in cleaned:
        platform = cleaned[cleaned.index("--platform") + 1]
    elif tool == "export" and "--preset" in cleaned:
        platform = {"youtube": "youtube", "youtube4k": "youtube", "reels": "reels", "x": "x"}.get(cleaned[cleaned.index("--preset") + 1])
    if platform and output and tool != "check":
        verify.append({"tool": "check", "platform": platform})
    plan_inputs = _plan_inputs(ctx.commands, cleaned, ctx)
    # every file the plan names (#413 review): its inputs, side inputs included (an SRT, a still),
    # and the output it promises, a default name too, which apply_common could not know
    for named in plan_inputs + ([output] if output else []):
        if same_file(named, path):
            refuse("input", "output_is_input" if named != output else "output_path_taken",
                   f"--plan {path!r} is also {'the output' if named == output else 'an input'} of this run "
                   f"({named!r}); give the plan its own path", output=path, other=named)
    # and every file a planned command writes (its last argument): a tool with several outputs
    # (loudness.py --versions, whose `output` is null; export.py's key file) names them only there,
    # and a plan written over one of them is refused as an existing output when it is executed
    for written in _planned_outputs(ctx.commands):
        if same_file(written, path):
            refuse("input", "output_path_taken", f"--plan {path!r} is also a file this run writes ({written!r}); "
                   "give the plan its own path", output=path, other=written)
    try:
        fingerprints = [fingerprint(p, complete=True)
                        if "sha256_full" in ctx.measured_plan_inputs.get(os.path.abspath(p), {})
                        else fingerprint(p) for p in plan_inputs]
    except OSError as exc:
        die(f"cannot fingerprint a plan input: {exc}", kind="input", ctx=ctx)
    by_path = {entry["path"]: entry for entry in fingerprints}
    for source, expected in ctx.measured_plan_inputs.items():
        if by_path.get(source) != expected:
            die(f"plan input {source!r} changed since measurement; make a new plan", kind="input", ctx=ctx)
    doc = {
        "plan_version": PLAN_VERSION,
        "created": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "tool": tool,
        "argv": cleaned,
        "cwd": os.getcwd(),
        "inputs": fingerprints,
        # inputs that did not exist yet, so carry no fingerprint (render.py reports them on execution)
        "unbound_inputs": _plan_unbound_inputs(ctx.commands, ctx),
        "commands": list(ctx.commands),
        "output": os.path.abspath(output) if output else None,
        "verify": verify,
        "notes": list(extra.get("notes") or []),
    }
    if ctx.sequence_frames_sha256 is not None:
        doc["sequence_frames_sha256"] = ctx.sequence_frames_sha256
    if tool == "silence" and "cut_plan" in extra:
        doc["cut_plan"] = extra["cut_plan"]
    if tool == "fit" and "timing" in extra:
        doc["timing"] = extra["timing"]
    from _common.runner import write_sidecar  # here: runner imports this module
    try:  # the caller's path, rechecked and written as every side file is (#743's sweep)
        write_sidecar(path, json_text(doc, indent=2) + "\n")
    except OSError as exc:
        die(f"cannot write plan {path}: {exc}", kind="output")
    ctx.plan_written = True
    info(f"plan written: {path} ({len(doc['commands'])} command(s), {len(doc['inputs'])} input(s)); run it with render.py {path}", ctx)
    return path


def json_safe(obj: Any) -> Any:
    """Replace non-finite floats with the strings loudness.py already reports ("-inf" / "inf")
    and NaN with null: json.dumps would otherwise write -Infinity / NaN, which no strict JSON
    parser accepts (a silent file measures -inf LUFS)."""
    if isinstance(obj, float) and not math.isfinite(obj):
        return None if obj != obj else ("inf" if obj > 0 else "-inf")
    if isinstance(obj, dict):
        return {k: json_safe(v) for k, v in obj.items()}
    if isinstance(obj, (list, tuple)):
        return [json_safe(v) for v in obj]
    return obj


def json_text(obj: Any, **how: Any) -> str:
    """JSON as every file and line this skill writes it: a Japanese file name reads as written, as in the result
    document, not as \\u escapes (multicam.py --write-project wrote `\\u30af` where the result had the letter). A lone
    surrogate (a POSIX name that is not UTF-8) is still escaped, so the text encodes and reads back as the same name.
    test_guards.EscapingGuard fails on a json.dumps that is written anywhere else."""
    return re.sub("[\ud800-\udfff]", lambda m: f"\\u{ord(m[0]):04x}", json.dumps(obj, ensure_ascii=False, **how))


def print_json(obj: Any) -> None:
    sys.stdout.write(json_text(json_safe(obj), indent=2, allow_nan=False) + "\n")


# Deferred for the same reason as runner's import of this module: probe needs die() from here, and
# emit() needs verify_output() from there, but only ever at call time.
from _common.probe import MEDIA_EXT, _to_float, fingerprint, probe, verify_output  # noqa: E402
