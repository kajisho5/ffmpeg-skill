"""Process execution for ffmpeg-skill: locating the tools, running them under a wall-clock
ceiling, signal handling, output locking and staging, and the drawtext text-file spool.

Nothing here decides *what* to encode -- that is decision.py -- and nothing here formats a result
document -- that is emit.py. Imported through the `_common` facade by every script.
"""
from __future__ import annotations

import json
import os
import platform
import argparse
import contextlib
import io
import re
import shutil
import subprocess
import sys
from typing import Any, Callable, Dict, List, NamedTuple, Optional, Sequence, Tuple


INSTALL_HINTS = {
    "Darwin": ("  brew install ffmpeg-full; export PATH=\"$(brew --prefix ffmpeg-full)/bin:$PATH\""
               "   # keg-only, so installing it does not put it on PATH: keep the export in your shell profile;"
               " the plain ffmpeg formula lacks subtitles/drawtext/zscale"),
    "Linux": (
        "  Debian/Ubuntu: sudo apt install ffmpeg\n"
        "  Fedora:        sudo dnf install ffmpeg\n"
        "  Arch:          sudo pacman -S ffmpeg"
    ),
    "Windows": (
        "  winget install Gyan.FFmpeg\n"
        "  or: choco install ffmpeg\n"
        "  or download a build from https://ffmpeg.org/download.html and add it to PATH"
    ),
}

MCP_PROGRESS_ENV = "FFMPEG_SKILL_MCP_PROGRESS"
# render.py's one-pass render (#357) to its own children, as MCP_PROGRESS_ENV is: no flag, so not in
# the contract. {input, output, meta, recipe, vf, af}: probe(input) reads as `meta` says (the frame
# an earlier stage plans), and the ffmpeg command that writes `output` is printed instead of run
# (`recipe`) or reads `input` through the earlier stages' filters (`vf`, `af`)
STAGE_ENV = "FFMPEG_SKILL_STAGE"


def stage_spec() -> Dict[str, Any]:
    try:
        spec = json.loads(os.environ.get(STAGE_ENV) or "{}")
    except ValueError:
        return {}
    return spec if isinstance(spec, dict) else {}


def planned_input(path: str, meta: Dict[str, Any]) -> Dict[str, Any]:
    spec = stage_spec()
    if spec.get("meta") and os.path.abspath(path) == os.path.abspath(spec.get("input") or "") and meta.get("video"):
        return dict(meta, video=dict(meta["video"], **spec["meta"]))
    return meta


def _joined(pre: str, own: Optional[str]) -> str:
    """`pre` then the tool's own chain; a trailing rate filter goes first when `pre` is a graph,
    where it would lose the last frame (chain_with_rate())."""
    head, _, last = (own or "").rpartition(",")
    if ";" in pre and last.startswith("fps="):
        return ",".join(x for x in (last, pre, head) if x)
    return ",".join(x for x in (pre, own) if x)


def _graph_command(cmd: List[str], spec: Dict[str, Any]) -> List[str]:
    """The export's command reading its picture through the one-pass render's graph (#357, a still
    layer): the graph's extra inputs after the main one, the graph from the export's own picture
    ([IN]) to [graph_out], then the export's own -vf, mapped from one -filter_complex."""
    at = cmd.index("-i") + 2
    vmap = next((i for i in range(len(cmd) - 1) if cmd[i] == "-map" and re.match(r"0:[vV]", cmd[i + 1])), None)
    if "-filter_complex" in cmd or vmap is None:
        raise RuntimeError("one-pass render: the export's command has a graph of its own or no picture map")
    own = _option_value(cmd, "-vf")
    head, _, last = (own or "").rpartition(",")
    rate = last if last.startswith("fps=") else ""  # a trailing rate filter goes first, as _joined() puts it
    own = head if rate else own
    graph = spec["graph"].replace("[IN]", f"[{cmd[vmap + 1]}]" + (f"{rate}," if rate else ""), 1)
    graph += f";[{spec['graph_out']}]{own or 'null'}[_vx]"
    out = [a for i, a in enumerate(cmd) if not (a == "-vf" or i > 0 and cmd[i - 1] == "-vf")]
    vmap = next(i for i in range(len(out) - 1) if out[i] == "-map" and re.match(r"0:[vV]", out[i + 1]))
    out[vmap + 1] = "[_vx]"
    out[vmap:vmap] = ["-filter_complex", graph]
    at = out.index("-i") + 2
    out[at:at] = [a for args in spec.get("inputs") or [] for a in args]
    return out


def _option_value(cmd: List[str], flag: str) -> Optional[str]:
    return cmd[cmd.index(flag) + 1] if flag in cmd[:-1] else None


def _stage_command(cmd: List[str], ctx: "Context") -> List[str]:
    spec = stage_spec()
    if not spec or len(cmd) < 2 or os.path.abspath(cmd[-1]) != os.path.abspath(spec.get("output") or "-"):
        return cmd
    if spec.get("recipe"):
        if not ctx.dry_run:
            flush_drawtext_textfiles(cmd)  # the one-pass export reads them (in render's work directory)
        sys.stdout.write(json_text({"status": "recipe", "command": list(cmd), "notes": ctx.notes, "diagnostics": {
            "warnings": ctx.warnings, "fallbacks": ctx.fallbacks, "skipped": ctx.skipped}, **ctx.recipe_extra}) + "\n")
        sys.exit(0)
    cmd = list(cmd)
    if spec.get("graph"):
        cmd = _graph_command(cmd, spec)
    for flag in ("-vf", "-af"):
        if spec.get(flag[1:]) and flag in cmd:
            cmd[cmd.index(flag) + 1] = _joined(spec[flag[1:]], cmd[cmd.index(flag) + 1])
        elif spec.get(flag[1:]):
            cmd[-1:-1] = [flag, spec[flag[1:]]]
    return cmd
_PROGRESS_PREFIX = "[ffmpeg-skill progress] "

# For an FFmpeg that is on PATH but older than MIN_FFMPEG (#467 A226): reinstalling the
# distribution's package gives the same old version back (Ubuntu 22.04's is 4.4, Debian 12's 5.1),
# so the hint names a newer build instead.
UPGRADE_HINTS = {
    "Darwin": "  brew upgrade ffmpeg-full   # or ffmpeg, whichever formula is installed",
    "Linux": (
        "  Your distribution's own package may be older than that (Ubuntu 22.04 ships 4.4, Debian 12 ships 5.1).\n"
        "  Use a release whose package is new enough (Ubuntu 24.04, Debian 13), or a static build\n"
        "  from https://ffmpeg.org/download.html put ahead of the old one on PATH"
    ),
    "Windows": (
        "  winget upgrade Gyan.FFmpeg\n"
        "  or download a newer build from https://ffmpeg.org/download.html and put it ahead of the old one on PATH"
    ),
}


# `kind` (below) is the machine-readable failure axis: input / missing_tool / ffmpeg / output
# since 0.1, plus timeout (1.3), verification (1.4.3) and interrupted (1.4.10). `ERROR_CODE` is an
# additive, purely informational refinement layered on top for agents that want a stable enum to
# switch on instead of pattern-matching `kind` strings -- a static 1:1 relabelling of the same
# buckets, not a new taxonomy. It intentionally does NOT introduce categories this codebase cannot actually
# distinguish today (e.g. a separate ffprobe-vs-ffmpeg code, or an environment-vs-content-cause
# split of ffmpeg failures): every ffmpeg subprocess failure is currently one undifferentiated
# bucket regardless of whether ffmpeg rejected a bad filter argument or died from a full disk,
# and every "kind": "input" failure covers both a missing file and a bad flag value alike. Adding
# codes for distinctions the code can't actually make would be guessing, not reporting -- if a
# future call site can genuinely tell capability-missing apart from bad-argument (see doctor()'s
# available/missing/unknown states, which already model this for detection but aren't wired into
# any die() call), split ERROR_CODE then, with evidence, not speculatively now.
ERROR_CODE = {
    "input": "INPUT_INVALID",
    "missing_tool": "DEPENDENCY_MISSING",
    "ffmpeg": "FFMPEG_EXECUTION_FAILED",
    "output": "OUTPUT_INVALID",
    "timeout": "TIMEOUT",
    "verification": "VERIFICATION_FAILED",
    "interrupted": "INTERRUPTED",
    "internal": "INTERNAL_ERROR",
}


# Wall-clock ceiling for one ffmpeg/ffprobe invocation, in seconds. A hung ffmpeg (a build
# that deadlocks on a filter combination, a stalled network mount, an input that never ends)
# used to hang the calling agent with it, with no error document and no way out short of
# killing the process by hand. The ceiling is generous on purpose: it exists to turn a hang
# into a reported failure, not to police slow encodes. --timeout and FFMPEG_SKILL_TIMEOUT
# override it; 0 disables it.
DEFAULT_TIMEOUT = 1800.0


PROBE_TIMEOUT = 120.0

# The largest per-call limit a run accepts (A8). subprocess's communicate() waits in poll(), whose
# timeout is a C int of milliseconds: past 2147483.647 s (24.8 days) it raised OverflowError after
# the child had started, so the tool died with a traceback while its ffmpeg ran on (measured on
# Linux with Python 3.11: `--timeout 1e8` and `1e300` both did). The outer ceiling a run_tool()
# child gets is 4x the per-call limit plus 60 s (child_limit()), so the per-call limit stops well
# below a quarter of that: 500000 s, about 5.8 days. 0 is "no limit" and is what a longer job passes.
MAX_TIMEOUT = 500000.0


def _env_timeout() -> float:
    return _read_env_timeout()[0]


def _read_env_timeout() -> "Tuple[float, Optional[str]]":
    """(the per-call limit FFMPEG_SKILL_TIMEOUT sets, why its value was not taken as written or
    None). Unset or blank is the default with nothing to say. A value that is not a number (or is
    NaN) is the default, and a negative one is 0 (no limit) as it always was; both used to pass
    without a word, and apply_common() now records them (`timeout_env_invalid`)."""
    raw = os.environ.get("FFMPEG_SKILL_TIMEOUT")
    if raw is None or not raw.strip():
        return DEFAULT_TIMEOUT, None
    try:
        value = float(raw)
        if value != value:
            raise ValueError("NaN")
    except ValueError:
        return DEFAULT_TIMEOUT, f"FFMPEG_SKILL_TIMEOUT={raw!r} is not a number of seconds; using the default {DEFAULT_TIMEOUT:g} s"
    if value < 0:
        return 0.0, f"FFMPEG_SKILL_TIMEOUT={raw!r} is negative; read as 0, which means no time limit"
    if value > MAX_TIMEOUT:
        # inf, 1e300: longer than a wait can be on this platform, which was an OverflowError
        # traceback once the first child had started
        return 0.0, (f"FFMPEG_SKILL_TIMEOUT={raw!r} is longer than a run can wait for here ({MAX_TIMEOUT:.0f} s); "
                     "read as 0, which means no time limit")
    return value, None


# None of the four kinds above are retryable in practice: an "input"/"missing_tool" failure is
# always deterministic (the same bad path or absent binary fails identically every time), and a
# "ffmpeg"/"output" failure -- while it COULD in principle be caused by a transient environment
# condition (full disk, OOM) rather than a bad command -- is never distinguishable from a
# deterministic content-cause failure without exit-code/stderr sniffing this codebase does not do.
# Reporting retryable=True for a code we can't actually back up would invite an agent into a blind
# retry loop against a command that will fail the same way every time; false-for-everything is the
# honest answer until real sniffing exists to justify anything else.
ERROR_RETRYABLE = False


_FFMPEG_VERSION: "Optional[Tuple[int, int]]" = None
_FFMPEG_VERSION_IS_RELEASE = False   # ffmpeg_version() read a release number, not the libavutil major


def _probe_limit() -> float:
    """The ceiling for a short read-only ffprobe/ffmpeg query run outside run(): PROBE_TIMEOUT, or
    the caller's --timeout when that is lower (#415). Never unlimited: a version or stream-list read
    that hangs is a stall, whatever --timeout 0 asks of the encodes."""
    return min(PROBE_TIMEOUT, STATE.timeout) if STATE.timeout else PROBE_TIMEOUT


def _ffprobe(*args: str) -> "subprocess.CompletedProcess[str]":
    # every short ffprobe question this module asks: text out, stderr dropped, the probe time limit
    return subprocess.run(guard_input_protocols([found_exe("ffprobe"), *args]), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
                          encoding="utf-8", errors="replace", timeout=_probe_limit())


def ffmpeg_version() -> "Tuple[int, int]":
    """(major, minor) of the FFmpeg build on PATH, parsed once from `ffprobe -version`; (0, 0)
    when it cannot be read. ffprobe rather than ffmpeg because --dry-run promises never to run
    ffmpeg (docs/contract.md: ffmpeg_execution "none") while ffprobe always may, and the two
    ship from the same build. Used only to pick between two spellings of an option where FFmpeg
    changed behaviour between releases (the tools otherwise never branch on the version: doctor's
    capability listing is the source of truth for what a build can do)."""
    global _FFMPEG_VERSION, _FFMPEG_VERSION_IS_RELEASE
    if _FFMPEG_VERSION is None:
        _FFMPEG_VERSION = (0, 0)
        try:
            out = _ffprobe("-version").stdout
            m = re.search(r"ffprobe version\s+n?(\d+)\.(\d+)", out)
            if m:
                _FFMPEG_VERSION = (int(m.group(1)), int(m.group(2)))
                _FFMPEG_VERSION_IS_RELEASE = True
            else:
                # git / vendor builds print "N-115000-g..." or a date, never major.minor; the
                # libavutil major is still there and maps one-to-one onto the FFmpeg major
                # (56=4, 57=5, 58=6, 59=7, 60=8). Without this every version branch took the
                # oldest spelling on such builds: on 7.1 that skipped bt709_tag_args()'s
                # workaround and an untagged source got a real matrix conversion.
                m = re.search(r"^libavutil\s+(\d+)\.", out, re.M)
                if m:
                    major = int(m.group(1)) - 52
                    if major >= 4:
                        _FFMPEG_VERSION = (major, 0)
        except (OSError, subprocess.TimeoutExpired):
            # (0, 0) = unknown: every version branch then takes the older, universally accepted
            # spelling, the same "unknown is not missing" stance doctor takes.
            pass
    return _FFMPEG_VERSION


_FFMPEG_RELEASE: "Optional[Tuple[int, int, int]]" = None
_FFMPEG_RELEASE_READ = False


def ffmpeg_release() -> "Optional[Tuple[int, int, int]]":
    """(major, minor, patch) of a tagged FFmpeg release on PATH ("8.0.1-3ubuntu2", "n8.1" ->
    (8, 1, 0)), or None for a git/vendor build or an unreadable one. ffmpeg_version()'s
    major.minor is the right test for an option spelling; this is for a bug that one point
    release introduced and the next one fixed, which major.minor cannot tell apart. Read from
    ffprobe for the same dry-run reason; cached per process."""
    global _FFMPEG_RELEASE, _FFMPEG_RELEASE_READ
    if not _FFMPEG_RELEASE_READ:
        _FFMPEG_RELEASE_READ = True
        try:
            out = _ffprobe("-version").stdout
            m = re.search(r"ffprobe version\s+n?(\d+)\.(\d+)(?:\.(\d+))?", out)
            if m:
                _FFMPEG_RELEASE = (int(m.group(1)), int(m.group(2)), int(m.group(3) or 0))
        except (OSError, subprocess.TimeoutExpired):
            pass
    return _FFMPEG_RELEASE


def _homebrew_full_build(path: str, name: str) -> str:
    """On macOS, the keg-only `ffmpeg-full` binary that should replace `path`, or "".

    Homebrew splits FFmpeg in two: the `ffmpeg` formula is lean (no freetype, libass, fontconfig,
    harfbuzz, so no drawtext/subtitles/ass) and the keg-only `ffmpeg-full` is not linked onto
    PATH. `brew install ffmpeg-full` therefore changes nothing for a user whose PATH still reaches
    the lean one (#317). The swap happens only when `path` resolves into THIS Homebrew prefix's
    Cellar as `ffmpeg` / `ffmpeg@N` and the same prefix has `opt/ffmpeg-full/bin/<name>`; a tap
    build, MacPorts, a static download or a custom prefix is left exactly as the user put it."""
    if platform.system() != "Darwin":
        return ""
    real = os.path.realpath(path)
    prefix, sep, rest = real.partition("/Cellar/")
    if not sep:
        return ""
    formula = rest.split("/", 1)[0]
    if formula != "ffmpeg" and not re.fullmatch(r"ffmpeg@\d+", formula):
        return ""
    full = os.path.join(prefix, "opt", "ffmpeg-full", "bin", name)
    return full if os.path.isfile(full) and os.access(full, os.X_OK) else ""


def _real_dir(path: str) -> str:
    """`path` with symlinks resolved, so a PATH entry that links to the working directory is
    recognised as the working directory."""
    return os.path.normcase(os.path.realpath(path))


def _cwd_on_path(entries: List[str]) -> bool:
    cwd = _real_dir(os.getcwd())
    return any(e and os.path.isabs(e) and _real_dir(e) == cwd for e in entries)


def _which_on_path(name: str, entries: List[str]) -> Optional[str]:
    """The first `name` in an absolute PATH entry that is not the working directory."""
    cwd = _real_dir(os.getcwd())
    exts = [""]
    if os.name == "nt" and not os.path.splitext(name)[1]:
        exts = [e for e in os.environ.get("PATHEXT", ".COM;.EXE;.BAT;.CMD").split(os.pathsep) if e] + [""]
    for entry in entries:
        if not entry or not os.path.isabs(entry) or _real_dir(entry) == cwd:
            continue
        for ext in exts:
            candidate = os.path.join(entry, name + ext)
            if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
                return candidate
    return None


def safe_which(name: str, which: Optional[Any] = None) -> Optional[str]:
    """shutil.which() without the working directory. On Windows it looks in the current directory
    before PATH (and so does a bare name handed to subprocess), and a `.` or relative PATH entry
    does the same elsewhere: an `ffmpeg.exe` in a folder the skill is run from would run instead
    of the real one. A hit there (or in a directory that links to it) is dropped and PATH searched
    again, unless the working directory is on PATH as an absolute entry, which is the caller's own
    choice. `which` lets a test pass
    its own lookup."""
    found = (which or shutil.which)(name)
    if not found:
        return found
    entries = os.environ.get("PATH", "").split(os.pathsep)
    if _real_dir(os.path.dirname(os.path.abspath(found))) != _real_dir(os.getcwd()):
        return found
    if _cwd_on_path(entries):
        return os.path.abspath(found)  # Windows answers `.\ffmpeg.EXE`; a later chdir must not change what runs
    return _which_on_path(name, entries)


class SafeShutil:
    """A shutil stand-in whose which() is safe_which(); the transcription code takes a `shutil`
    argument (tests pass their own), so the real one is wrapped where it is handed in."""

    def __init__(self, inner: Any) -> None:
        self._inner = inner

    def which(self, name: str) -> Optional[str]:
        return safe_which(name, self._inner.which)

    def __getattr__(self, attr: str) -> Any:
        return getattr(self._inner, attr)


def ffmpeg_exe(name: str) -> Tuple[str, str]:
    """`(path, source)` of the ffmpeg/ffprobe the tools run; `("", "")` when none is on PATH.

    `source` is "path" (what PATH resolves) or "homebrew-ffmpeg-full" (see _homebrew_full_build).
    Not cached: PATH is read every time, as `shutil.which` was before this existed."""
    found = safe_which(name)
    if not found:
        return "", ""
    full = _homebrew_full_build(found, name)
    return (full, "homebrew-ffmpeg-full") if full else (found, "path")


def found_exe(name: str) -> str:
    """ffmpeg_exe()'s path, or FileNotFoundError when there is none: never the bare name, which
    the OS would look up in the working directory (Windows) or through a relative PATH entry."""
    path = ffmpeg_exe(name)[0]
    if not path:
        raise FileNotFoundError(f"{name} not on PATH")
    return path


def require_tool(name: str) -> str:
    """Return the absolute path of ffmpeg/ffprobe or exit with install steps."""
    path = ffmpeg_exe(name)[0] if name in ("ffmpeg", "ffprobe") else safe_which(name)
    if path and name in ("ffmpeg", "ffprobe"):
        # 3.0.0 removed FFmpeg 5.x (deprecated in 2.14.0) and the workarounds that kept it running:
        # an older build that reports its version is refused before it can fail some other way.
        # (0, 0) is an unreadable version and is not refused; a git/vendor build gives only the
        # libavutil major, which cannot tell 6.0 from 6.1, so it is refused only below 6. The
        # version is ffprobe's (ffmpeg is never run for it: --dry-run promises no ffmpeg run);
        # both ship from one build, and doctor reads each binary's own.
        found = ffmpeg_version()
        if found != (0, 0) and (found[0] < MIN_FFMPEG[0] or (_FFMPEG_VERSION_IS_RELEASE and found < MIN_FFMPEG)):
            system = platform.system()
            hint = UPGRADE_HINTS.get(system, "  See https://ffmpeg.org/download.html")
            floor = f"{MIN_FFMPEG[0]}.{MIN_FFMPEG[1]}"
            refuse("missing_tool", "ffmpeg_unsupported",
                   f"FFmpeg {found[0]}.{found[1]} (read from ffprobe -version) is not supported since ffmpeg-skill 3.0.0 (5.x was deprecated in "
                   f"2.14.0): a newer build is needed, FFmpeg {floor} or later. On {system}:\n{hint}",
                   code=127, version=f"{found[0]}.{found[1]}", required=floor)
        _report_untested_build(found)
    if path:
        return path
    system = platform.system()
    hint = INSTALL_HINTS.get(system, "  See https://ffmpeg.org/download.html")
    die(
        f"'{name}' was not found on PATH.\n"
        f"Install FFmpeg (which includes ffprobe) for {system}:\n{hint}",
        code=127, kind="missing_tool",
    )
    return ""  # unreachable


MIN_FFMPEG = (6, 1)   # requirements.ffmpeg since 3.0.0 (_contract.MIN_FFMPEG is the same floor)
# the FFmpeg majors the test suite runs on (#556; .github/workflows/ci.yml: Ubuntu apt 6.1, Debian
# 7.1, Homebrew 8.x, gyan.dev 9.0; a test keeps the two in step). Whole majors: a defect seen on
# one version so far was one major's behaviour, and a minor outside the exact ones CI runs is no
# less covered than the next patch release.
TESTED_FFMPEG_MAJORS = (6, 9)


def tested_build(found: "Tuple[int, int]", release: bool) -> "Tuple[str, Optional[str]]":
    """("release" | "git" | "unknown", None when the build is one the suite covers, else why not)."""
    lo, hi = TESTED_FFMPEG_MAJORS
    if found == (0, 0):
        return "unknown", "its version could not be read"
    if not release:
        return "git", f"a git or vendor build (FFmpeg {found[0]} from libavutil), so its release cannot be matched to the tested {lo}.x-{hi}.x"
    return "release", None if lo <= found[0] <= hi else f"the test suite runs FFmpeg {lo}.x-{hi}.x"


def _report_untested_build(found: "Tuple[int, int]") -> None:
    """Once per run, a warning when the build on PATH is outside the tested majors, a git build or
    unreadable (#556): the run goes on as before, but its results are not covered by the suite."""
    build, why = tested_build(found, _FFMPEG_VERSION_IS_RELEASE)
    if why is None or any(w.get("code") == "ffmpeg_version_untested" for w in STATE.warnings):
        return
    version = None if build == "unknown" else f"{found[0]}.{found[1]}" if build == "release" else f"{found[0]}"
    warn(f"FFmpeg {version or '(version unknown)'} on PATH: {why}; the results are not covered by the test suite on this build",
         "ffmpeg_version_untested", version=version, build=build,
         tested=f"{TESTED_FFMPEG_MAJORS[0]}.x-{TESTED_FFMPEG_MAJORS[1]}.x")


X264_PRESETS = ("ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow", "placebo")


CODECS = ("h264", "hevc", "av1", "prores")


_ENCODERS: Optional[set] = None
_BSFS: Optional[set] = None
_FILTERS: Optional[set] = None


class Context:
    """Per-process settings that the shared flags (--dry-run, --json, --progress, --fast) set once.

    Scripts read it as attributes (``STATE.dry_run``); the dict-style shims that once served
    older call sites are gone. Keeping it a single explicit object rather than module globals
    makes it obvious what run()/emit() depend on and lets tests reset it with ``STATE.reset()``.
    """

    __slots__ = ("parser", "dry_run", "json", "json_brief", "progress", "fast", "duration_hint", "commands", "timeout", "overwrite", "written", "preexisting", "checked", "plan", "plan_written", "plan_inputs", "codec", "alpha_line",
                 "hw", "hw_source", "hw_notes", "hw_swaps", "hw_fallback", "hw_env_ignored", "hw_stages", "hw_auto",
                 "notes", "warnings", "fallbacks", "skipped", "audit_log", "stage_verification", "first_input", "audio_inputs", "video_inputs", "interlaced_inputs",
                 "source_timecode", "smpte_hint", "delivered", "expected_timecode", "time_mapped", "watched", "temp_dirs", "side_deliveries",
                 "_stream_copy_outputs", "_encoded_media", "measured_plan_inputs", "plan_generated_inputs",
                 "sequence_frames_sha256", "encode_policy", "recipe_extra")

    def __init__(self) -> None:
        self.reset()

    def reset(self) -> None:
        self.dry_run = False      # print ffmpeg commands, run nothing (ffprobe still runs)
        self.json = False         # emit() prints a JSON document instead of the output path
        self.first_input = None   # (path, audio track count, HDR10 metadata, bit depth, track layouts) of the first input probed: emit() reports tracks the output left out
        self.video_inputs = set()  # real paths of the inputs probed that have a picture: with two or more, which one the output shows is the tool's choice (sync --trim-second, a join)
        self.interlaced_inputs: Dict[str, str] = {}  # real path of an input marked interlaced -> what run() notes when a command encodes its picture (once; probe.interlaced_advice)
        self.source_timecode = None  # (start timecode, duration) of the first input probed that carries one (time_arg's SMPTE hint)
        self.expected_timecode = None  # the start timecode a tool that moved the picture's start wrote (timeline.output_timecode_args; "" for none): source_carry compares it
        self.time_mapped = None  # how a tool that changed the output's length moved its chapters (declare_time_map)
        self.smpte_hint = None    # what die() says when an hh:mm:ss:ff flag read past the end looks like a source timecode (#411)
        self.delivered: List[str] = []  # deliverables written before a later step (export --normalize, render's chapters/check): a stop then keeps them (#415)
        self.watched: Dict[str, Any] = {}  # a path a running child writes (render's export stage): its owned_identity() before the child started (watch_destination)
        self.temp_dirs: List[str] = []  # directories this run removes when it exits (render's work directory): nothing in them is kept
        self.side_deliveries: set = set()  # delivered files that are not the run's output (render's <output>.srt): never `output` after a stop
        self.audio_inputs = set()  # real paths of the inputs probed that have sound: with two or more, whose tracks an output should keep is the tool's choice (grid --audio-from, a mix)
        self.json_brief = False   # --json-brief: the same document trimmed to the fields a caller acts on
        self.progress = False     # run() streams percent / ETA to stderr for ffmpeg
        self.fast = False         # x264 preset forced to veryfast
        self.duration_hint: Optional[float] = None  # expected output length, for the progress percent
        self.commands: List[str] = []               # every ffmpeg command line, for --json and --dry-run
        self._stream_copy_outputs: Dict[str, Dict[str, int]] = {}
        self._encoded_media = False
        self.timeout: float = _env_timeout()         # seconds per ffmpeg invocation, 0 = none
        self.overwrite = False                       # --overwrite: an existing output may be replaced
        self.written: set = set()                    # output paths this process has written itself
        self.preexisting: dict = {}                  # output path -> (size, mtime_ns) of a file that was there before we ran
        self.checked: dict = {}                      # real output path -> owned_identity() at its output check (None: absent), or as this run left it; refuse_changed_output() compares it at the replace
        self.plan: Optional[str] = None              # --plan FILE: write the dry-run as a plan document (implies --dry-run)
        self.plan_written = False                    # write_plan() ran (emit or the exit hook), so the hook does not write twice
        self.plan_inputs: List[str] = []             # side inputs (srt/ass/lut/font files) a tool named through escape_filter_path
        self.plan_generated_inputs: set[str] = set()  # temporary inputs reconstructed by the tool
        self.sequence_frames_sha256: Optional[str] = None
        self.measured_plan_inputs: Dict[str, Dict[str, Any]] = {}  # fingerprints taken before plan measurements
        self.encode_policy: Dict[str, Any] = {}      # $FFMPEG_SKILL_ENCODE as read, plus `applied` (#576); {} when unset or not for this tool
        self.codec: Optional[str] = None             # --codec: encoder for the re-encode (None = x264 for SDR, x265 for HDR)
        self.alpha_line: Optional[str] = None        # --keep-alpha / --transparent: the alpha line written (_common.alpha.ALPHA_CODECS)
        self.hw = False                              # --hw / $FFMPEG_SKILL_HW: VideoToolbox encoders where they apply
        self.hw_source: Optional[str] = None         # "flag" (--hw/--no-hw given) or "env" (FFMPEG_SKILL_HW), None = off by default
        self.hw_notes: List[str] = []                # why an encode stayed on (or fell back to) the CPU, for the result document
        self.hw_swaps: List[Tuple[List[str], List[str]]] = []  # (VideoToolbox args, the CPU args they replaced) for run()'s fallback
        self.hw_fallback = False                     # run() re-encoded a job VideoToolbox refused on the CPU (or a stage reported one)
        self.hw_env_ignored = False                  # $FFMPEG_SKILL_HW=1 was set but this tool's delivery preset does not take it (export.py)
        self.hw_stages: List[Dict[str, Any]] = []    # render.py: the `hw` facts each stage (a child process) reported
        self.hw_auto: List[str] = []                 # CPU encoders (libx264/libx265) this ffmpeg build lacks, whose encodes ran on VideoToolbox without --hw
        # The collector (docs/design-decisions.md, "Nothing happens silently"): what this run
        # decided on its own -- a warning, a fallback, a step it skipped -- recorded as it happens
        # by warn()/record_fallback()/record_skip() (stderr too) and merged by emit()/die() into
        # the document: `notes` (strings) and `diagnostics: {warnings, fallbacks, skipped}`.
        self.notes: List[str] = []
        self.warnings: List[Dict[str, Any]] = []
        self.fallbacks: List[Dict[str, Any]] = []
        self.skipped: List[Dict[str, Any]] = []
        self.audit_log: Optional[str] = None         # render.py --audit-log FILE: where audit() appends; None = the event's own default
        # render.py (stages, an executed plan, a pack's renders): the verification steps each child
        # tool reported, tagged with `stage`, which emit() adds to this result's own so that
        # `verified` is the conjunction of every stage's (absorb_stage())
        self.stage_verification: List[Dict[str, Any]] = []
        self.recipe_extra: Dict[str, Any] = {}  # what a stage adds to its recipe for render.py's one-pass render (#357)


STATE = Context()


def finite_float(text: str) -> float:
    """argparse's `float`, minus nan and inf. Python's float() reads "nan", "inf" and "1e999", and
    no flag here means any of them: they reached int() as a traceback, ffmpeg as "Invalid
    argument" (kind ffmpeg, as if the build were at fault), or a comparison that is always false
    and so skipped the check it guarded. add_common() registers this for every `type=float`."""
    import argparse
    import math
    value = float(text)
    if not math.isfinite(value):
        raise argparse.ArgumentTypeError(f"{text!r} is not a finite number")
    return value


SHARED = ("--dry-run", "--json", "--json-brief", "--progress", "--fast", "--timeout", "--overwrite", "--plan", "--output")  # on every tool


def _teach(ap: "argparse.ArgumentParser", message: str = "") -> str:
    """For each --flag on the command line this tool lacks: a near option, else the options whose help uses the word, and the tools
    that take it. When one answer is left for every mistake, the corrected command line follows as `try:`, for a caller that copies."""
    import difflib
    import shlex
    acts = {o: a for o, a in ap._option_string_actions.items() if o.startswith("--")}
    here, tips, fix = os.path.dirname(os.path.abspath(sys.argv[0])), "", {}
    for flag in dict.fromkeys(a.split("=")[0] for a in sys.argv[1:] if re.match(r"--[a-z]", a)):
        if not any(o.startswith(flag) for o in acts):
            word = flag[2:] if len(flag) > 5 and flag != "--from" else "\0"  # --to, --at and --from are in every help text
            # options that share a word with the flag (--pad-color and --fill-color), else a near spelling
            near = [o for o in acts if set(flag[2:].split("-")) - {"to", "at", "in", "no", "min", "max", "from"} & set(o[2:].split("-"))][:5] or difflib.get_close_matches(flag, acts, 2, 0.85)
            said = [o for o, a in acts.items() if re.search(rf"\b{re.escape(word)}".replace("\\-", "[- ]"), a.help or "", re.I) and o not in near and o not in SHARED][:2]
            tools = sorted(n for n in os.listdir(here) if n[0] != "_" and n.endswith(".py") and f'"{flag}"' in open(os.path.join(here, n), encoding="utf-8").read())
            tips += (f"\n{flag} is not an option of this tool" + (f"; did you mean {' or '.join(near)}?" if near else "") + (f"; {' and '.join(said)} mention '{word}'" if said else "")
                     + (f" ({', '.join(tools)} take {flag})" if tools else ""))
            # an answer is one option spelt like a flag no tool takes (in its own file or a shared one): another tool's flag, an
            # option sharing a word or one the help mentions mean something else (speedramp --ramp 3:6:0.5 is not --segment 3:6:0.5)
            taken = tools or [n for n in os.listdir(os.path.join(here, "_common")) if n.endswith(".py") and f'"{flag}"' in open(os.path.join(here, "_common", n), encoding="utf-8", errors="replace").read()]
            fix[flag] = (near + said)[0] if len(near + said) == 1 and not taken and difflib.get_close_matches(flag, near, 1, 0.85) else None
    # a choice with one near neighbour or a common other word for it, and a number written with its unit (-30dB, 0.8s, 1080px)
    wrong = re.search(r"invalid choice: '([^']+)' \(choose from (.*)\)", message)
    if wrong:
        # the other word only when it is a choice: strong is high, never the platform nearest to 'high' (ig); Python 3.13 drops the quotes
        choices = [c.strip(" '") for c in wrong[2].split(",")]
        fix[wrong[1]] = _OTHER_WORDS[wrong[1].lower()] if _OTHER_WORDS.get(wrong[1].lower()) in choices else (difflib.get_close_matches(wrong[1], choices, 1, 0.6) or [None])[0]
    words: List[str] = []
    for a in ([] if None in fix.values() else sys.argv[1:]):
        name, eq, rest = a.partition("=")
        b = fix[name] + eq + rest if name in fix else re.sub(r"^(-?\d+(?:\.\d+)?)(dB|s|px|ms|%)$", r"\1", a, flags=re.I)
        fix[""] = fix.get("") or b != a
        # argparse reads `--threshold -30dB` as two options; joined with = the value stays the option's
        if words and re.match(r"--[a-z][^=]*$", words[-1]) and re.match(r"-\d", b):
            words[-1] += "=" + b
        else:
            words.append(b)
    if fix.get("") and _parses(ap, words):
        # a POSIX shell's single quotes mean nothing to cmd.exe, and a Windows path needs no quoting there
        tips += "\ntry: " + (subprocess.list2cmdline if os.name == "nt" else shlex.join)(["python3", sys.argv[0]] + words)
    return tips


def _parses(ap: "argparse.ArgumentParser", words: List[str]) -> bool:
    """Whether this parser takes the corrected line, so `try:` never prints a command that fails its own usage
    check (#676): `--soft` given as `--mode`, which needs a value, or `--size 1920x1080` as `--width`, a number."""
    def stop(message: str) -> None:
        raise ValueError(message)
    saved, ap.error = ap.error, stop  # type: ignore[method-assign]
    try:
        ap.parse_args(words)
    except (ValueError, SystemExit):
        return False
    finally:
        ap.error = saved  # type: ignore[method-assign]
    return True


_OTHER_WORDS = {"strong": "high", "heavy": "high", "max": "high", "weak": "low", "light": "low", "mild": "low", "mid": "medium", "normal": "medium", "moderate": "medium"}


def taken_range(a: "argparse.Action") -> "Tuple[float, float, Optional[str]]":
    """(low, high, the range as the help states it) apply_common lets a numeric option take: the help's (or its
    shared type's) a..b, "> 0" (low excluded, up to a million), else up to a million either side when the help names
    a negative (-N, dB, degrees, stops) and from 0 when it does not. test_guards reads it for the checks it makes dead."""
    text = (a.help or "") + getattr(a.type, "range", "")  # a shared type states its own
    span = re.search(r"(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?)|> 0\b", text)
    if span:
        return (0.0, 1e6, span[0]) if span[0] == "> 0" else (float(span[1]), float(span[2]), span[0])
    return (-1e6 if re.search(r"-\d|dB|degree|stops", text) else 0.0), 1e6, None


def add_common(ap: "argparse.ArgumentParser", codec: bool = True) -> None:
    """Add the flags every script shares. `codec=False` is for a tool that re-encodes but whose
    preset decides the encoder (export.py): it must not advertise --codec/--quality in its schema."""
    # one place for every tool: argparse looks a `type=` up in this registry at parse time, so the
    # flags a tool added before this call are covered as well
    ap.register("type", float, finite_float)
    usage_error = ap.error

    def error(message: str) -> None:
        # a --json caller gets a failure document for whatever argparse refuses, as for every bad value
        # a tool checks itself. A number that is not finite is one of those (exit 1); anything else
        # stays argparse's usage error: exit 2, its usage text and `try:` line on stderr, the answer in hint
        as_json = bool({"--json", "--json-brief"} & set(sys.argv[1:]))
        STATE.json = STATE.json or as_json
        if as_json and "is not a finite number" in message:
            die(message.replace("argument ", "", 1))
        taught = _teach(ap, message)
        if as_json:
            with contextlib.suppress(SystemExit), contextlib.redirect_stderr(io.StringIO()):  # argparse says it there, below
                die(message.replace("argument ", "", 1), code=2, hint=taught.strip() or None)
        USAGE["end"] = ("usage", None)  # argparse's own refusal (exit 2), for the usage record
        usage_error(message + taught)

    ap.error = error  # type: ignore[method-assign]
    sys.excepthook = internal_error  # an uncaught exception ends in a failure document (kind internal)
    if any(a.nargs in ("*", "+") for a in ap._actions if not a.option_strings):
        # a list of files with an option between them: `sync a b --json c` refused c while `a --json b c` ran.
        # Not after `--`, which Python 3.11's intermixed parse drops (`probe --json -- -report` lost its input)
        # (looked up on the class at each call: the contract's parser capture replaces both there)
        ap.parse_args = lambda args=None, namespace=None: (type(ap).parse_args if "--" in (sys.argv[1:] if args is None else args)  # type: ignore[method-assign]
                                                           else type(ap).parse_intermixed_args)(ap, args, namespace)
    STATE.parser = ap
    start_usage_record()
    g = ap.add_argument_group("agent options")
    g.add_argument("--dry-run", action="store_true", help="print the ffmpeg commands and write no output")
    g.add_argument("--json", action="store_true", help="print a JSON result (output, probe, commands) on stdout instead of the path")
    g.add_argument("--json-brief", action="store_true",
                   help="like --json but trimmed: status, output, dry_run, verified, a compact summary of the output probe, this tool's own keys, and the command count instead of the command lines (a failure prints the full failure document)")
    g.add_argument("--progress", action="store_true", help="show percent / ETA on stderr while ffmpeg encodes")
    g.add_argument("--fast", action="store_true", help="preview quality: x264 preset veryfast (overrides --preset) for quick iterations")
    if "--timeout" not in ap._option_string_actions:  # verify.py defines its own per-step --timeout; apply_common reads either
        g.add_argument("--timeout", type=float, default=None, metavar="SECONDS",
                       help=f"kill an ffmpeg run past this many seconds, kind=timeout (default {DEFAULT_TIMEOUT:.0f}; 0 = no limit)")
    g.add_argument("--overwrite", action="store_true",
                   help="allow replacing an existing output (refused without it)")
    g.add_argument("--plan", metavar="FILE",
                   help="write the dry run as a plan (inputs fingerprinted, commands, expected output, verify steps) that render.py FILE executes later; implies --dry-run")
    if codec and "crf" in ap._defaults:
        # A tool that re-encodes declares its CRF default with set_defaults(crf=N) before calling
        # this; --codec/--quality are its only encoder flags, resolved in video_args(). --crf was
        # the 1.x spelling of --quality (an alias from 1.8, deprecated in 1.10, removed in 2.0).
        g.add_argument("--codec", choices=CODECS, default=None,
                       help="video encoder for the re-encode: h264 (x264, the default for SDR), hevc (x265, the default for HDR), av1 (SVT-AV1 or libaom), prores (422 HQ, needs a .mov/.mkv output); HDR sources keep their colour on hevc/av1/prores")
        g.add_argument("--quality", type=int, default=ap._defaults["crf"], metavar="N",
                       help="encoder quality, CRF scale (default %(default)s; lower = better; 18 visually lossless; av1 up to 63; HDR hevc runs at N+2); ignored by prores")
    if (codec and "crf" in ap._defaults) or not codec:
        _add_hw_flags(g, "encode on the GPU (Apple Silicon: VideoToolbox; elsewhere NVENC, SDR h264/hevc): several times faster, "
                         "larger files at the same quality; falls back to the CPU encoder, reported, where it cannot apply"
                         + ("" if codec else ". The only way to put a delivery preset on the GPU: $FFMPEG_SKILL_HW does not apply here"),
                      "encode on the CPU (x264/x265/SVT-AV1/prores_ks) even when $FFMPEG_SKILL_HW=1")
        ap.set_defaults(_hw_env=bool(codec))


def _add_hw_flags(g: Any, hw_help: str, no_hw_help: str) -> None:
    """--hw and --no-hw, each its own boolean (dests `hw` and `no_hw`). They are not one dest
    with store_true/store_false: the contract's input_schema keeps one property per dest and the
    MCP transport turns `true` into the flag, so a shared dest published --no-hw under the name
    `hw` and an MCP `hw: true` ran on the CPU. hw_flag() reads the pair back as True/False/None."""
    hw = g.add_mutually_exclusive_group()
    hw.add_argument("--hw", action="store_true", help=hw_help)
    hw.add_argument("--no-hw", action="store_true", help=no_hw_help)


def hw_flag(args: "argparse.Namespace") -> Optional[bool]:
    """--hw -> True, --no-hw -> False, neither (or a tool without the flags) -> None."""
    if getattr(args, "hw", False):
        return True
    if getattr(args, "no_hw", False):
        return False
    return None


def apply_common(args: "argparse.Namespace") -> None:
    # argparse takes a shortened option name: `freeze.py --time 3` ran as --timeout 3 and said nothing.
    # A tool's own options keep that (callers use it); the options every tool shares are spelled in full.
    acts = getattr(getattr(STATE, "parser", None), "_option_string_actions", {})
    for flag in [a.split("=")[0] for a in sys.argv[1:] if acts and re.match(r"--[a-z]", a) and a.split("=")[0] not in acts]:
        hit = [o for o in SHARED if o.startswith(flag)]
        if hit:
            STATE.parser.error(f"{flag} is not an option of this tool, and {hit[0]}, the shared option it is the start of, is spelled in full")
    STATE.plan = getattr(args, "plan", None) or None
    STATE.dry_run = bool(getattr(args, "dry_run", False)) or bool(STATE.plan)
    if STATE.plan:
        # tools that print their document instead of calling emit() (probe, and the analysis
        # tools without --json) still get their plan written, at exit, unless die() ran (review 6)
        import atexit
        atexit.register(_plan_at_exit)
    STATE.json_brief = bool(getattr(args, "json_brief", False))
    # --json-brief is a shorter --json, not a second output mode: it implies it, so a caller that
    # passes only --json-brief still gets a JSON document (and --json --json-brief is the brief one).
    STATE.json = bool(getattr(args, "json", False)) or STATE.json_brief
    if hasattr(args, "json"):
        # and a tool that branches on args.json reads the same mode: through 3.8.13, probe --field,
        # check, cropdetect, silence --list, report and verify printed text (or a bare document,
        # or a document and then a path) under --json-brief alone (review of #521)
        args.json = STATE.json
    STATE.progress = bool(getattr(args, "progress", False) or os.environ.get(MCP_PROGRESS_ENV) == "1")
    STATE.fast = bool(getattr(args, "fast", False))
    STATE.overwrite = bool(getattr(args, "overwrite", False))
    if STATE.plan and os.environ.get("FFMPEG_SKILL_READ_ONLY", "") not in ("", "0"):
        # mcp/server.py runs the tools it annotates readOnlyHint (probe, check, cropdetect) with
        # this set: a plan is the one file they could write, so it is refused here, after argparse,
        # whatever spelling of --plan a raw argv used. Refused before the exit hook can write it.
        plan_path, STATE.plan = STATE.plan, None
        refuse("input", "read_only_plan_refused",
               f"--plan {plan_path!r}: this tool runs read-only here (FFMPEG_SKILL_READ_ONLY) and writes no file; "
               "run it from the command line to write a plan", plan=plan_path)
    if STATE.plan:
        # the plan is a file this run writes itself: the side-file guards apply (#408), so it
        # never replaces an input, the output or an existing file without --overwrite
        named = [getattr(args, k, None) for k in ("input", "inputs", "reference", "compare")]
        inputs = [p for v in named for p in (v if isinstance(v, (list, tuple)) else [v]) if isinstance(p, str)]
        out = getattr(args, "output", None)
        guard_sidecar(STATE.plan, *inputs, siblings=(out,) if isinstance(out, str) else ())
    if getattr(args, "timeout", None) is not None:
        # a negative --timeout used to be read as 0 without a word, which removed every limit the
        # caller thought it had tightened, and one past MAX_TIMEOUT was an OverflowError traceback
        # after ffmpeg had started (the MCP call reported a failure while the tool wrote its output)
        if not 0 <= float(args.timeout) <= MAX_TIMEOUT:
            die(f"--timeout must be 0 (no limit) or a number of seconds up to {MAX_TIMEOUT:.0f}, got {float(args.timeout):g}",
                hint="--timeout 0 runs without a time limit")
        STATE.timeout = float(args.timeout)
    else:
        env_limit, env_problem = _read_env_timeout()
        if env_problem:
            warn(env_problem, "timeout_env_invalid", value=os.environ.get("FFMPEG_SKILL_TIMEOUT"), timeout=env_limit)
    # one step for every number a tool takes (#645): the range its help states as a..b or "> 0" (#749)
    # is the range it takes, a negative needs a help that names one, and nothing but a sample count is past a million
    for a in getattr(getattr(STATE, "parser", None), "_actions", ()):
        v, (low, high, stated), text = getattr(args, a.dest, None), taken_range(a), (a.help or "") + getattr(a.type, "range", "")  # a shared type states its own
        typed = next((o for o in a.option_strings if o in [x.split('=')[0] for x in sys.argv[1:]]), a.option_strings[0] if a.option_strings else "")
        # an option typed with nothing in it (`--end ""`, an unset shell variable) read as not given: a help names what empty means
        if typed and v != a.default and "empty" not in text and any(isinstance(x, str) and not x.strip() for x in (v if isinstance(v, list) else [v])):
            die(f"{typed} is empty; give it a value, or leave the option out", hint=text.replace("%%", "%") or None)
        if (a.type in (int, float) or getattr(a.type, "json_type", None) == "number") and isinstance(v, (int, float)) and v != a.default and a.dest not in ("timeout", "length_samples") and (
                not (low < v if stated == "> 0" else low <= v) or v > high):
            die(f"{typed} {v:g} is outside what this option takes" + (f", {stated}" if stated else ""), hint=text.replace("%%", "%") or None)
    STATE.encode_policy = _apply_encode_policy(args)
    if STATE.fast and getattr(args, "preset", None) in X264_PRESETS:
        args.preset = "veryfast"
    STATE.codec = getattr(args, "codec", None) or None
    STATE.hw_notes, STATE.hw_swaps, STATE.hw_fallback, STATE.hw_env_ignored, STATE.hw_stages, STATE.hw_auto = [], [], False, False, [], []
    flag = hw_flag(args)
    if flag is not None:
        STATE.hw, STATE.hw_source = bool(flag), "flag"
        if getattr(args, "_hw_orchestrator", False):
            # render.py / batch.py --hw|--no-hw: every stage they run inherits it as an explicit
            # choice -- export.py's delivery presets included, which $FFMPEG_SKILL_HW never reaches
            os.environ[HW_ENV] = "1" if flag else "0"
            os.environ[HW_FORCED_ENV] = "1"
    elif hasattr(args, "hw") and os.environ.get(HW_FORCED_ENV) == "1":
        STATE.hw, STATE.hw_source = env_hw(), "flag"
    elif hasattr(args, "hw") and getattr(args, "_hw_env", False) and env_hw():
        STATE.hw, STATE.hw_source = True, "env"
    else:
        STATE.hw, STATE.hw_source = False, None
        # export.py (a delivery preset decides the encoder): the machine default is not applied,
        # and the result says so rather than leaving a caller to wonder why the GPU was not used
        STATE.hw_env_ignored = (hasattr(args, "hw") and env_hw() and not getattr(args, "_hw_env", False)
                                and not getattr(args, "_hw_orchestrator", False))
    quality = getattr(args, "quality", None)
    if quality is not None:
        top = 63 if STATE.codec == "av1" else 51
        if not 0 <= int(quality) <= top:
            die(f"--quality must be between 0 and {top} for {STATE.codec or 'h264'} (CRF scale; 18 is visually lossless), got {quality}")
        args.crf = int(quality)  # every tool reads args.crf; --quality is the codec-neutral spelling of it
    if STATE.codec == "prores" and hasattr(args, "output"):
        out = getattr(args, "output", None)
        if not out:
            # every tool defaults its output to the source's extension (or .mp4): ProRes in an .mp4
            # fails inside ffmpeg with "codec not currently supported in container" (review 7)
            die("--codec prores needs an explicit -o NAME.mov (or .mkv): the default output name keeps the source's container, which cannot hold ProRes",
                hint="give -o NAME.mov")
        if os.path.splitext(str(out))[1].lower() not in (".mov", ".mkv"):
            die(f"--codec prores needs a .mov (or .mkv) output; {os.path.basename(str(out))} cannot hold ProRes",
                hint="give -o NAME.mov")
    install_signal_handlers()


ENCODE_ENV = "FFMPEG_SKILL_ENCODE"
_ON, _OFF = ("1", "true", "yes", "on"), ("0", "false", "no", "off")


def given_options() -> "set[str]":
    """The dests of the options this command line names, one typed at its default value included (args alone
    cannot tell it from one left out): a shortened name counts as its option, nothing after `--` counts."""
    opts = STATE.parser._option_string_actions
    return {hit[0].dest for a in sys.argv[1:(sys.argv + ["--"]).index("--")] if a.startswith("--") for name in [a.split("=")[0]]
            for hit in [[opts[name]] if name in opts else [v for o, v in opts.items() if o.startswith(name)]] if len(hit) == 1}


def _apply_encode_policy(args: "argparse.Namespace") -> Dict[str, Any]:
    """$FFMPEG_SKILL_ENCODE (#576), the house settings for the encoder flags, e.g.
    `codec=h264,quality=18,preset=medium,hw=0,locked`: a flag this call did not give takes the house
    value (--codec, --quality, an x264 --preset, --hw/--no-hw as $FFMPEG_SKILL_HW would); with `locked`,
    one given with another value, and --fast where a preset is pinned, is refused before anything runs.
    Only on a tool with one of those flags; an entry that does not read is refused, never skipped."""
    acts = {a.dest: a for a in getattr(STATE.parser, "_actions", ()) if a.dest in ("codec", "quality", "hw")
            or a.dest == "preset" and tuple(a.choices or ()) == X264_PRESETS}
    text = os.environ.get(ENCODE_ENV, "").strip()
    if not acts or not text:
        return {}
    policy: Dict[str, Any] = {}
    for item in [s.strip() for s in text.split(",") if s.strip()]:
        key, _, value = (p.strip().lower() for p in item.partition("="))
        if (key, value) == ("locked", ""):
            policy["locked"] = True
        elif key in ("codec", "preset") and value in (CODECS if key == "codec" else X264_PRESETS):
            policy[key] = value
        elif key == "quality" and value.isascii() and value.isdigit():  # "²" is a digit int() cannot read
            policy[key] = int(value)
        elif key == "hw" and value in _ON + _OFF:
            policy[key] = value in _ON
        else:
            refuse("input", "encode_policy", f"${ENCODE_ENV}: {item!r} is not codec=h264|hevc|av1|prores, quality=N, "
                   "preset=<x264 preset>, hw=0|1 or locked", hint=f"fix or unset ${ENCODE_ENV}", entry=item)
    given = given_options()
    asked = {"codec": getattr(args, "codec", None), "quality": getattr(args, "quality", None),
             "preset": getattr(args, "preset", None), "hw": hw_flag(args)}
    for key in [k for k in ("codec", "quality", "preset", "hw") if k in policy and k in acts]:
        if key in given or (key == "hw" and "no_hw" in given):
            if policy.get("locked") and asked[key] != policy[key]:
                flag = ("--hw" if asked[key] else "--no-hw") if key == "hw" else f"--{key} {asked[key]}"
                refuse("input", "encode_policy", f"{flag} is not the house setting {key}={int(policy[key]) if key == 'hw' else policy[key]} "
                       f"(${ENCODE_ENV} is locked)", hint=f"leave the flag out, or change ${ENCODE_ENV}", key=key, asked=asked[key], policy=policy[key])
        elif key == "hw":
            if os.environ.get(HW_FORCED_ENV) != "1":  # render.py/batch.py --hw|--no-hw chose for their stages
                os.environ[HW_ENV] = "1" if policy["hw"] else "0"
        else:
            setattr(args, key, policy[key])
    if policy.get("locked") and "preset" in policy and STATE.fast:
        refuse("input", "encode_policy", f"--fast replaces the house preset {policy['preset']} (${ENCODE_ENV} is locked)",
               hint=f"leave --fast out, or take preset out of ${ENCODE_ENV}", key="fast", asked=True, policy=policy["preset"])
    # the keys whose default the house set here (hw: where $FFMPEG_SKILL_HW applies; export.py's presets keep theirs)
    policy["applied"] = [k for k in ("codec", "quality", "preset", "hw") if k in policy and k in acts and not {k, "no_" + k} & given
                         and (k != "hw" or getattr(args, "_hw_env", False))]
    return policy


# The child processes this tool is waiting on right now (an ffmpeg, or a sibling script under
# run_tool), with the command whose partial output would need removing. A signal handler
# reads it; the runners keep it current. Before 1.4.9 a SIGTERM to the tool (a cancelled MCP
# call, a supervisor's stop, a closed terminal) killed only the Python parent: ffmpeg carried on
# as an orphan, finished a file nobody verified, and the caller got no JSON at all; SIGINT was a
# KeyboardInterrupt traceback with the partial left on disk.
_CHILDREN: List[Tuple[subprocess.Popen, Sequence[str]]] = []


_SIGNALS_INSTALLED = False


def stop_children() -> None:
    """Stop every child this tool is waiting on and remove each one's partial output: what the
    signal handler does before it exits, for a tool that reports more than "interrupted" after a
    signal (batch.py's partial table)."""
    for proc, cmd in list(_CHILDREN):
        if not cmd:
            # a sibling script (run_tool(), verify.py's steps): its own handler stops its ffmpeg
            # and removes its partial output, given STOP_GRACE; on Windows its whole tree is killed
            _stop_child(proc, communicate=False)
            continue
        try:
            proc.terminate()  # ffmpeg exits promptly on SIGTERM
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        except OSError:
            pass
        if cmd:
            _cleanup_partial_output(cmd)
    _CHILDREN.clear()


def mark_delivered(path: str, side: bool = False) -> None:
    """Record that this run has written its deliverable and still has a step to run on it (export's
    --normalize, render's chapters and check stages): a timeout or an interrupt from then on says the
    file is there and kept, instead of "nothing was written" (#415)."""
    if path and path not in STATE.delivered:
        STATE.delivered.append(path)
    if path and side:
        STATE.side_deliveries.add(path)  # `side`: a file beside the output (an SRT), kept but not the output (#510 review)


def child_exit_code(doc: Any, returncode: Optional[int]) -> int:
    """The exit code a tool passes on from a child tool that failed: the code its document states,
    else its process's own, else 1. A child killed by a signal has a negative returncode (-9), which
    as an exit code wraps (247); it is passed on as the shell reports it, 128 + the signal (137)."""
    code = (doc.get("exit_code") if isinstance(doc, dict) else None) or returncode or 1
    try:
        code = int(code)
    except (TypeError, ValueError):
        return 1
    return 128 - code if code < 0 else code


def watch_destination(path: Optional[str]) -> None:
    """Record what is at `path` before a child tool writes it (render.py's export stage writes the
    delivery itself): if this run is stopped while the child runs, kept_deliverables() compares
    the file then with this record. A file the child changed is this run's and is reported kept;
    one it did not change (the caller's own, restored by the child's cleanup, or never touched)
    is not claimed (#510)."""
    if path and not STATE.dry_run:
        STATE.watched[path] = owned_identity(path)


def unwatch_destination(path: Optional[str]) -> None:
    STATE.watched.pop(path or "", None)


def kept_deliverables() -> List[str]:
    """The deliverables mark_delivered() named that are on disk, and any watched destination that
    is on disk and is not the file that was there when its child started (size, mtime, inode)."""
    kept = [p for p in STATE.delivered if os.path.isfile(p)]
    for path, before in STATE.watched.items():
        now = owned_identity(path)
        if now is not None and now != before and path not in kept:
            kept.append(path)
    return kept


def _in_temp_dir(path: str) -> bool:
    real = os.path.realpath(path)
    return any(real.startswith(os.path.realpath(d) + os.sep) for d in STATE.temp_dirs)


def written_on_disk() -> List[str]:
    """Files this process wrote itself (run()'s outputs, STATE.written) that are still on disk, the
    deliverables mark_delivered() named excepted. A stopped command's partial output is removed
    before a stop is reported, so it is not among them."""
    delivered = {os.path.realpath(p) for p in STATE.delivered}
    # a file in a directory removed at exit (render's work directory) is not on disk after the stop
    return sorted(p for p in STATE.written if p not in delivered and os.path.isfile(p) and not _in_temp_dir(p))


def kept_clause() -> str:
    """How a stopped run's message ends: "nothing was written" only when no file this run wrote is
    on disk (A182: every tool but export and render said it after writing its output), else which
    deliverable it had already written and keeps (not the finished result: the step that was
    stopped did not run on it), or which files it had written before the stop."""
    kept = kept_deliverables()
    if not kept:
        written = written_on_disk()
        if not written:
            return "nothing was written"
        return (f"{', '.join(written)} had already been written by this run before the stop and "
                f"{'is' if len(written) == 1 else 'are'} still on disk")
    return (f"{', '.join(kept)} had already been written by this run and {'is' if len(kept) == 1 else 'are'} kept, "
            "without the step that was stopped (pass --overwrite to make it again)")


def kept_output() -> Optional[str]:
    """The kept file that is this run's output: the last kept one that is not a side delivery (the
    video, not the <output>.srt delivered after it), else the last kept one."""
    kept = kept_deliverables()
    main = [p for p in kept if p not in STATE.side_deliveries]
    return (main or kept or [None])[-1]


def _kept_fields() -> Dict[str, Any]:
    out = kept_output()
    return {"output": out} if out else {}


_STOPPING: Dict[str, Any] = {"signal": None, "held": 0}
_LOCKS: List["_OutputLock"] = []  # the output locks this process holds (registered once made)


# In the main thread, a SIGINT/SIGTERM that arrives in the block is handled when the block ends.
# A stop between a child's start and _watch() did not stop the child, which wrote on; one inside
# an output lock's creation or removal left the lock (#465: a verify.py step stopped by --timeout
# while export.py was making its lock, on a slow macOS runner).
@contextlib.contextmanager
def _signals_held() -> Any:
    import threading
    main = threading.current_thread() is threading.main_thread()
    _STOPPING["held"] += main
    try:
        yield
    finally:
        _STOPPING["held"] -= main
        if main and not _STOPPING["held"] and _STOPPING.get("pending") is not None:
            handler, signum = _STOPPING.pop("pending")  # _on_signal, or batch.py's own handler
            handler(signum, None)


def _on_signal(signum: int, frame: Any) -> None:
    import signal as _signal
    if _STOPPING["signal"] is not None:
        # a second signal while the first one's stop runs: a Ctrl-C reaches every process of the
        # group, and the parent then sends its SIGTERM too. Raising again here exited from the
        # middle of the cleanup the first one started (an output lock's __exit__), and left the
        # lock and its takeover file beside the output (#510). The parent's SIGKILL after
        # STOP_GRACE still ends a cleanup that hangs.
        return
    if _STOPPING["held"]:
        _STOPPING["pending"] = (_on_signal, signum)
        return
    _STOPPING["signal"] = signum
    name = {getattr(_signal, "SIGINT", None): "SIGINT", getattr(_signal, "SIGTERM", None): "SIGTERM"}.get(signum, str(signum))
    stop_children()
    for lock in list(_LOCKS):
        lock.__exit__()  # here: a stop held to the end of a lock's __enter__ unwinds through no with block
    die(f"interrupted by {name}: the running command was stopped and its partial output removed; {kept_clause()}",
        code=128 + signum, kind="interrupted", **_kept_fields())


def install_signal_handlers() -> None:
    """SIGINT/SIGTERM stop the child, remove its partial output and exit with a failure document
    (kind: interrupted, exit 130/143). Main thread only; on Windows SIGTERM is never delivered,
    SIGINT (Ctrl-C) is."""
    global _SIGNALS_INSTALLED
    if _SIGNALS_INSTALLED:
        return
    import signal as _signal
    import threading
    if threading.current_thread() is not threading.main_thread():
        return
    for sig in (getattr(_signal, "SIGINT", None), getattr(_signal, "SIGTERM", None)):
        if sig is None:
            continue
        try:
            _signal.signal(sig, _on_signal)
        except (ValueError, OSError):
            pass
    _SIGNALS_INSTALLED = True


def _watch(proc: subprocess.Popen, cmd: Sequence[str]) -> None:
    _CHILDREN.append((proc, cmd))


def _unwatch(proc: subprocess.Popen) -> None:
    _CHILDREN[:] = [(p, c) for p, c in _CHILDREN if p is not proc]


def _cmdline(cmd: Sequence[str]) -> str:
    return " ".join(shell_quote(c) for c in cmd)


def _is_ffmpeg(cmd: Sequence[str]) -> bool:
    return os.path.basename(cmd[0]).startswith("ffmpeg")


def _cleanup_partial_output(cmd: Sequence[str]) -> None:
    """A failed ffmpeg command can still have opened its output container (muxer header
    written) before erroring out mid-stream -- unlike a failure that happens before ffmpeg ever
    touches the output path (a bad filter argument, a missing input), which never creates the
    file at all. Both are reported the same way (status: failed), but only the first case used
    to leave a stray, usually-0-byte file behind: verify_output()'s cleanup only runs on the
    success path, so a failed run() call never routed through it. Remove whatever ffmpeg managed
    to write so a caller scanning the output directory after a failure never mistakes a partial
    artifact for a real (if unverified) one."""
    # run() also executes ffprobe, whose last argument is an INPUT. Never
    # interpret a read-only tool's failure as permission to remove that file.
    if not _is_ffmpeg(cmd):
        return
    output = cmd[-1]
    if output in ("-", "pipe:0", "pipe:1") or output.startswith("pipe:") or output.startswith("-"):
        return
    try:
        if not os.path.exists(output):
            return
        # A file that was already there before this command ran is someone's deliverable, not
        # our partial. If ffmpeg died before opening it (bad filter argument, unreadable input:
        # the common case) it is byte-for-byte what it was, so leave it alone. Only when ffmpeg
        # did open and truncate it (size or mtime changed) is what remains a partial of ours,
        # and the original is already gone either way; then removing it is still right.
        before = STATE.preexisting.get(os.path.realpath(output))
        if before is not None:
            st = os.stat(output)
            if (st.st_size, st.st_mtime_ns) == before:
                return
        os.remove(output)
    except OSError:
        pass


# ffmpeg's own words for the failures a caller can act on. Each pattern gives `error.reason` and a
# hint; the kind stays "ffmpeg" and the exit code 1 (docs/design-decisions.md), so a caller that
# keyed on those sees no change. Matched against the stderr tail, the first hit wins.
INCOMPLETE_INPUT = re.compile(r"File ended prematurely(?: at pos\.[^\r\n]*)?|(?:stream \d+, offset|root atom offset) 0x[0-9a-fA-F]+: partial file")
FFMPEG_FAILURE_CLASSES = (
    (re.compile(r"No space left on device"), "disk_full",
     "the disk the output is written to is full: free space there (or write elsewhere with -o) and run again"),
    (re.compile(r"Unknown encoder '([^']+)'|Encoder '?([\w-]+)'? not found|Requested encoder '?([\w-]+)'? not found"),
     "encoder_missing", "this ffmpeg build has no {0} encoder: `python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build"),
    (re.compile(r"No such filter: '([^']+)'|Filter '?([\w-]+)'? not found"),
     "filter_missing", "this ffmpeg build has no {0} filter: `python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build"),
    (re.compile(r"moov atom not found|" + INCOMPLETE_INPUT.pattern), "input_incomplete",
     "the input is incomplete: copy it again from its source; if the recording itself was cut off but has its index, `export --preset copy --repair` writes the part that is there so it can be edited; a missing index cannot be rebuilt"),
    (re.compile(r"Invalid data found when processing input"), "input_unreadable",
     "ffmpeg cannot read the input as media: check that it plays and finished copying; `check.py --content` names damaged spans in a file that does"),
)


def classify_ffmpeg_failure(stderr: str) -> "Optional[Tuple[str, str, Dict[str, str]]]":
    """(reason, hint, details) for an ffmpeg stderr that names an actionable cause, else None."""
    for pattern, reason, hint in FFMPEG_FAILURE_CLASSES:
        m = pattern.search(stderr or "")
        if m:
            name = next((g for g in m.groups() if g), "")
            return reason, hint.format(name or "that"), {"name": name} if name else {}
    return None


def _fail(cmd: Sequence[str], returncode: int, stderr: str, ctx: "Optional[Context]" = None, retried: bool = False, diagnostic: Optional[str] = None) -> None:
    # Partial-output cleanup already ran in the caller (_execute) for
    # every failed ffmpeg invocation, not just this check=True path -- see _cleanup_partial_output.
    # The process exit code is always 1 for an ffmpeg failure: ffmpeg's own code (1, 69, 218, 234,
    # a negative signal number...) varies by build and by the failing stage, and 124/127/130/143
    # are reserved for timeout, missing tool and interrupts. The raw code is kept in the JSON
    # document as `ffmpeg_returncode` for a caller that wants it. docs/design-decisions.md.
    #
    # `cmd` is the command that ran last: after run()'s GPU->CPU retry (`retried`), the CPU one.
    # Under --hw / $FFMPEG_SKILL_HW the message names its video encoder and the document carries
    # `encoder` and `hw`, because two encoders may have run and a caller must know whose stderr
    # this is.
    ctx = ctx or STATE
    tail = "\n".join(stderr.strip().splitlines()[-15:])
    what, extra = str(cmd[0]), {}
    enc = video_encoder_of(cmd) if ctx.hw or ctx.hw_auto else None
    if enc:
        on_gpu = gpu_family(enc)
        gpu = on_gpu or next((gpu_family(a) for vt, _ in ctx.hw_swaps for a in vt if gpu_family(a)), "VideoToolbox")
        why = videotoolbox_failure(stderr) if on_gpu else None
        if not on_gpu and retried:
            what += f" (video encoder {enc}, the CPU retry after {gpu} refused the job)"
        elif on_gpu and why is None:
            what += f" (video encoder {enc}; not retried on the CPU: ffmpeg reported no {gpu} error)"
        else:
            what += f" (video encoder {enc})"
        report = hw_report(ctx, enc)
        if on_gpu:
            report["notes"].append(
                f"the {gpu} encode failed and was not retried on the CPU: " +
                ("ffmpeg reported no encoder-open or compression-session error, so the cause is not the GPU (see the message)"
                 if why is None else f"{gpu} refused it ({why}) and no CPU encoder line was recorded to retry with"))
        extra = {"encoder": enc, "hw": report}
    for path in (p for arg in (*shape_of(cmd).inputs, str(cmd[-1])) for p in (arg, os.path.basename(arg)) if diagnostic is None and p not in ("", "-") and classify_ffmpeg_failure(p)):
        stderr = re.sub(r"(?m)(^|(?:file|input|output|for|to) ['\"]?)" + re.escape(path) + r"(?=['\"]|:|\.(?:\s|$))", r"\1<path>", stderr)
    cls = classify_ffmpeg_failure(stderr if diagnostic is None else diagnostic)
    if cls:
        extra["hint"] = cls[1]
    die(f"command {'reported an error despite exit 0' if returncode == 0 else f'failed ({returncode})'}: {what}\n{tail}", code=1, kind="ffmpeg", ctx=ctx, ffmpeg_returncode=returncode,
        error_extra={"reason": cls[0], "details": cls[2]} if cls else None, **extra)


def gpu_family(enc: Optional[str]) -> Optional[str]:
    """The GPU encoder family --hw ran `enc` on (VideoToolbox on Apple Silicon, NVENC off macOS: #694), else None."""
    return {"videotoolbox": "VideoToolbox", "nvenc": "NVENC"}.get(str(enc or "").rpartition("_")[2])


def video_encoder_of(cmd: Sequence[str]) -> Optional[str]:
    """The video encoder an ffmpeg argv names last (-c:v / -vcodec / -codec:v), or None."""
    enc = None
    for i, a in enumerate(cmd[:-1]):
        if a in ("-c:v", "-vcodec", "-codec:v"):
            enc = str(cmd[i + 1])
    return enc


# A protocol prefix (`tcp:`, `http://`, `file:`, `concat:`, ...): ffmpeg opens such a value as a URL,
# while every guard here reads it as a path. Two or more letters, so a Windows
# drive letter (`C:\x.mp4`) is a path; `pipe:` is the skill's own stdout/stdin and stays allowed.
_URL_SCHEME = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]+:")
# Off Windows there are no drive letters, and ffmpeg reads a one-letter `x:y.mp4` as protocol `x`
# too (#408: it then failed as "Protocol not found", with no hint that ./x:y.mp4 works)
_URL_SCHEME_POSIX = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*:")


def _is_subfile_url(value: str) -> bool:
    """ffmpeg's url_find_protocol() also opens `subfile,<options>:<url>` through the subfile
    protocol: the scheme stops at the comma, so the regexes above never see it."""
    return value.startswith("subfile,") and ":" in value[len("subfile,"):]


def looks_like_url(value: str) -> bool:
    """True for a value ffmpeg would open through a protocol rather than as a local file."""
    if _is_subfile_url(value):
        return True
    scheme = _URL_SCHEME if os.name == "nt" else _URL_SCHEME_POSIX
    return bool(scheme.match(value)) and not value.startswith("pipe:")


def url_scheme(value: str) -> str:
    """The protocol name ffmpeg would open `value` through (for a looks_like_url() value)."""
    return "subfile" if _is_subfile_url(value) else value.split(":", 1)[0].lower()


_PLAYLIST_SUFFIXES = (".m3u8", ".m3u", ".ffconcat", ".mpd")
_PLAYLIST_MAGIC = (b"#EXTM3U", b"ffconcat")
# ffmpeg probes a text format over the whole probe buffer (up to -probesize, 5,000,000 bytes), not
# over a fixed prefix, and reads that buffer as a C string, so the scan below stops at the first
# NUL byte: a real media file has one within its first few bytes, a manifest has none.
_MANIFEST_SCAN_LIMIT = 5_000_000


def _manifest_kind(path: str) -> Optional[str]:
    """"DASH" or "IMF" when ffmpeg's own probe would read `path` as that manifest, whatever its
    name: dash_probe() looks for `<MPD` and `dash:profile` or `3GPP:PSS:profile:DASH1`
    (case-insensitively), imf_probe() for
    `<CompositionPlaylist` and `ContentTitle>`. Either one names other files, local or remote, that
    ffmpeg then opens (a DASH BaseURL is followed over HTTP even under -protocol_whitelist file)."""
    buf = bytearray()
    try:
        with open(path, "rb") as fh:
            while len(buf) < _MANIFEST_SCAN_LIMIT:
                chunk = fh.read(65536)
                if not chunk:
                    break
                nul = chunk.find(b"\0")
                if nul >= 0:
                    buf += chunk[:nul]
                    break
                buf += chunk
    except OSError:
        return None
    text = bytes(buf[:_MANIFEST_SCAN_LIMIT])
    low = text.lower()
    if b"<mpd" in low and (b"dash:profile" in low or b"3gpp:pss:profile:dash1" in low):
        return "DASH"
    if b"<CompositionPlaylist" in text and b"ContentTitle>" in text:
        return "IMF"
    return None


def _refuse_playlist(value: str) -> None:
    """Refuse an input that ffmpeg would read as a playlist (HLS .m3u8, a DASH .mpd, an IMF
    composition playlist, an ffconcat list) rather than as media. A playlist names other files by
    path or URL, so a media file handed to the skill could pull in any file the user can read, or
    make ffmpeg fetch a URL. HLS and ffconcat are told by name or by their first bytes; DASH and IMF
    by name or by the content ffmpeg's own probe looks for, anywhere before the first NUL byte. The
    skill's own concat lists pass `-f concat` and are not checked here."""
    if os.path.exists(value) and not os.path.isfile(value) and not os.path.isdir(value):
        # a FIFO or a device: ffmpeg would block on it or read whatever it streams
        refuse("input", "media_path_not_a_file",
               f"{value!r} is not a regular file (a pipe or a device); this skill takes media files only", path=value)
    head = b""
    try:
        if os.path.isfile(value):
            with open(value, "rb") as fh:
                head = fh.read(16).lstrip(b"\xef\xbb\xbf \t\r\n")
    except OSError:
        pass
    kind = None
    if value.lower().endswith(_PLAYLIST_SUFFIXES) or head.startswith(_PLAYLIST_MAGIC):
        kind = "HLS, DASH or ffconcat"
    elif os.path.isfile(value):
        kind = _manifest_kind(value)
    if kind:
        refuse("input", "media_path_is_playlist",
               f"{value!r} is a playlist ({kind}), which ffmpeg would follow to the files or URLs it names; "
               "this skill takes media files only. Pass the media file itself", path=value)


def _refuse_url_media(cmd: Sequence[str]) -> None:
    """Refuse an ffmpeg/ffprobe command that names a URL as an input or as its output, before it
    runs or is recorded. This skill reads and writes local files only, and the path guards below
    (output-is-input, existing output, output directory) only mean something for a local path. A
    `-f lavfi` input is a filtergraph, not a location, and is left alone; a local name that
    contains a colon still works written as `./name`."""
    cmd = [str(a) for a in cmd]  # in-process callers pass Path objects
    base = os.path.basename(cmd[0])
    if not (base.startswith("ffmpeg") or base.startswith("ffprobe")):
        return
    fmt = None
    values = []
    for i, a in enumerate(cmd[1:-1], start=1):
        if a == "-f":
            fmt = cmd[i + 1]
        elif a == "-i":
            if fmt != "lavfi":
                values.append(cmd[i + 1])
            if fmt is None:
                _refuse_playlist(cmd[i + 1])
            fmt = None
    last = cmd[-1]
    if not last.startswith("-"):
        values.append(last)
        if base.startswith("ffprobe"):  # ffprobe's input is its last argument
            _refuse_playlist(last)
    elif base.startswith("ffprobe") and last != "-" and os.path.lexists(last):
        # a file named like an option is still ffprobe's input: guard_input_names() writes it
        # `./name`, so it is checked as a playlist like any other (review of #636)
        _refuse_playlist(last)
        refuse_outside_roots(last)
    for value in values:
        if looks_like_url(value):
            refuse("input", "media_path_is_url",
                   f"{value!r} would be opened by ffmpeg as a URL ({url_scheme(value)}:), not as a local file; "
                   "this skill reads and writes local files only. Pass a plain path (a local name containing "
                   "a colon works as ./name)", path=value, scheme=url_scheme(value))
    for i, value in enumerate(values):  # the last value: an ffmpeg command's output, an option's value after an ffprobe -i
        last_one = i == len(values) - 1 and value == last
        if not (last_one and base.startswith("ffprobe") and "-i" in cmd[1:-1]):
            refuse_outside_roots(value, "output" if last_one and base.startswith("ffmpeg") else "input")


ROOTS_ENV = "FFMPEG_SKILL_ROOTS"
WRITE_ROOTS_ENV = "_FFMPEG_SKILL_WRITE_ROOTS"  # batch.py gives it to its recipe steps: JSON, one list of directories per batch (outer first)
_TEMPLATES = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "templates")


def _under(real: str, root: str) -> bool:
    return real == root or real.startswith(root.rstrip(os.sep) + os.sep)


def outside_roots(path: Any, what: str = "input", entries: "Optional[List[str]]" = None) -> "Optional[Tuple[str, List[str], List[str]]]":
    """With FFMPEG_SKILL_ROOTS set (os.pathsep-separated absolute directories), (resolved path,
    roots, entries) for a path that does not resolve (symlinks followed) under one of them (#572),
    else None. The system temp directory, where the tools write their intermediates and pass them
    between processes, is always allowed, and so is reading the skill's own templates. An entry
    that is not absolute allows nothing. `entries` given: those directories instead of the variable's."""
    p = str(path)
    if entries is None:
        raw = os.environ.get(ROOTS_ENV, "")
        if not raw.strip():
            return None
        entries = [e for e in raw.split(os.pathsep) if e.strip()]
    if p in ("-", os.devnull) or re.fullmatch(r"pipe:\d*", p):  # ffmpeg's streams; "pipe:w" and "pipe:x.json" are files
        return None
    import tempfile
    roots = [os.path.normcase(os.path.realpath(e)) for e in entries if os.path.isabs(e)]
    allowed = roots + [os.path.normcase(os.path.realpath(tempfile.gettempdir()))]
    if what == "input":
        allowed.append(os.path.normcase(os.path.realpath(_TEMPLATES)))
    names = [p]
    if what == "output":
        # a written path with "..": what stands before each ".." is created on the way (mkdir -p)
        # and its lexical form is where a lock or a log beside it goes, so each is held to the
        # roots as well as the place the whole path resolves to. The folder the name itself is in
        # is held too: the lock, the staging file and the final rename go there, so a name that is a
        # link into the roots is replaced by a file where the link stands
        full = os.path.join(os.getcwd(), p).replace(os.altsep or os.sep, os.sep)
        parts = full.split(os.sep)
        names.append(os.path.dirname(full) or os.sep)
        if ".." in parts:
            names += [os.sep.join(parts[:i]) or os.sep for i, part in enumerate(parts) if part == ".."] + [os.path.abspath(full)]
    for name in names:
        real = os.path.normcase(os.path.realpath(name))
        if not any(_under(real, r) for r in allowed):
            return real, roots, entries
    return None


def as_file(path: Any) -> str:
    """A file or directory this process writes itself, named so the directory guards read it as
    one: "-" and "pipe:x" are ffmpeg's streams only as ffmpeg's arguments. Joined to the working
    directory and not normalised, so ".." after a symlink still resolves through the link."""
    return os.path.join(os.getcwd(), str(path))


def outside_batch(path: Any) -> "Optional[Tuple[str, List[str], List[str]]]":
    """outside_roots() for an output, against the directories of every batch.py this process runs
    under: a nested batch's step stays inside the inner batch and inside the outer one. The first
    batch the path is outside of, else None."""
    for group in json.loads(os.environ.get(WRITE_ROOTS_ENV) or "[]"):
        hit = outside_roots(path, "output", group)
        if hit:
            return hit
    return None


def refuse_outside_roots(path: Any, what: str = "input") -> None:
    """outside_roots(), refused: kind input, error.reason path_outside_roots."""
    hit, p = outside_roots(path, what), str(path)
    # a recipe is untrusted JSON: a batch.py step writes inside the batch's own directories (input
    # folder, output, work) or the system temp directory, symlinks followed (GHSA-vp73-3mwv-x47j)
    batch = outside_batch(path) if what == "output" else None
    if batch:
        refuse("input", "output_outside_batch",
               f"output {p!r} resolves to {batch[0]!r}, outside the batch's own directories ({os.pathsep.join(batch[1])}); "
               "a recipe step writes beside its source ({in}.srt), to {out}, or under output_dir", path=p, resolved=batch[0], roots=batch[1])
    if not hit:
        return
    real, roots, entries = hit
    refuse("input", "path_outside_roots",
           f"{what} {p!r} resolves to {real!r}, outside the directories {ROOTS_ENV} allows ({os.pathsep.join(roots) or 'none'}); "
           "move the file under one of them or add its directory to the variable",
           path=p, resolved=real, roots=roots, ignored=[e for e in entries if not os.path.isabs(e)])


def _check_no_overwrite_input(cmd: Sequence[str]) -> None:
    """Refuse an ffmpeg command whose output path resolves to the same file as one of its
    inputs. ffmpeg's own "Output same as Input" guard only catches byte-identical path
    strings; a relative/absolute pair, a leading "./", a redundant ".." segment, or a symlink
    all resolve to the same file but pass that check, so "-o ./same.mp4" on an input opened as
    "same.mp4" would otherwise silently let ffmpeg's -y clobber the source mid-encode. Every
    write-side script routes through this one run() choke point rather than each computing its
    own output path defensively, so the guard lives here once instead of at 25+ call sites."""
    output = cmd[-1]
    if output in ("-", "pipe:0", "pipe:1") or output.startswith("pipe:") or output.startswith("-"):
        return
    try:
        out_real = os.path.realpath(output)
    except OSError:
        return
    for inp in shape_of(cmd).inputs:
        if same_file(inp, output):
            _refuse_output_is_input(output, inp, out_real, "would overwrite it while ffmpeg is still reading it")


def same_file(a: str, b: str) -> bool:
    """Whether two paths name one file: the same resolved path, or, when both exist, the same
    file by identity (os.path.samefile: device and inode). The second catches what the strings
    do not (A5, #465): a hard link, and on a case-insensitive volume (macOS's and Windows'
    defaults) `Clip.mp4` for `clip.mp4`, which --overwrite then replaced. False when either path
    cannot be resolved."""
    try:
        if os.path.realpath(a) == os.path.realpath(b):
            return True
        return os.path.exists(a) and os.path.exists(b) and os.path.samefile(a, b)
    except (OSError, ValueError):
        return False


def _refuse_output_is_input(output: str, inp: str, real: str, why: str) -> None:
    """The one refusal both output-is-input guards end in: structured, and in the audit log when
    one is configured (render.py --audit-log)."""
    details = {"output": output, "input": inp, "resolved": real}
    audit("output_is_input_refused", details)
    refuse("input", "output_is_input",
           f"refusing to run: output {output!r} is the same file as input {inp!r} ({why}) -- choose a different --output/-o path",
           **details)


def refuse_output_is_input(output: str, *inputs: str, why: str = "the result would replace the source") -> None:
    """Tool-level twin of the run() guard, for tools whose final ffmpeg command does not name
    the user's input at all. `cut.py --segments` cuts each part into a temp dir and then concats
    a list file: the last command's only `-i` is that list, so `-o` equal to the input sailed
    through _check_no_overwrite_input() and replaced the source with the join (fourth audit,
    P0). Call it once the output path is known, before any part of the input is consumed."""
    try:
        out_real = os.path.realpath(output)
    except OSError:
        return
    for inp in inputs:
        # a hard link is another name for the same file: compare the files, not just the names
        if same_file(inp, output):
            _refuse_output_is_input(output, inp, out_real, why)


def _check_output_path(cmd: Sequence[str]) -> None:
    """An output whose directory does not exist, or that names a directory, is a caller mistake:
    say so as `kind: input` before ffmpeg runs, instead of the muxer's "No such file or directory"
    as `kind: ffmpeg` (which reads as an encoder failure) or an `OUTPUT_INVALID` after the fact."""
    output = cmd[-1]
    if output == "-" or output.startswith("pipe:"):
        return
    if output.startswith("-"):
        # ffmpeg would read it as an option (-report writes a log file, -y overwrites)
        refuse("input", "output_looks_like_option",
               f"output {output!r} starts with '-', which ffmpeg would read as an option; pass ./{output} for a file of that name",
               output=output)
    if looks_like_url(output):
        refuse("input", "media_path_is_url",
               f"output {output!r} would be opened by ffmpeg as a URL, not as a local file; pass a plain path "
               "(a local name containing a colon works as ./name)", path=output, scheme=output.split(":", 1)[0].lower())
    refuse_outside_roots(output, "output")
    # a numbered pattern may write only into a folder this run made itself (export.py --preset png-sequence's stage)
    if re.search(r"\.(m3u8?|mpd)$|%0?\d*d[^/\\]*\.(png|jpe?g|bmp|tiff?|webp|dpx|exr|tga|p[pg]m|jp2)$", output, re.I) and "-update" not in cmd \
            and os.path.realpath(os.path.dirname(os.path.abspath(output))) not in STATE.written:
        # a playlist or a numbered pattern makes ffmpeg write files it names itself (out0.ts,
        # frame001.png): no guard here has seen them, and -y replaced the ones that existed (#562)
        refuse("input", "output_extension_unsupported",
               f"output {output!r} would make ffmpeg write files it names itself (segments, numbered frames), over any that exist; this skill writes one file per -o",
               output=output)
    if os.path.isdir(output):
        refuse("input", "output_is_directory",
               f"output {output!r} is a directory; pass a file path (e.g. {os.path.join(output, 'result.mp4')!r})", output=output)
    parent = os.path.dirname(os.path.abspath(output))
    if not os.path.isdir(parent):
        refuse("input", "output_dir_missing",
               f"output directory {parent!r} does not exist; create it first (this tool never creates directories)",
               output=output, directory=parent)
    if not os.access(parent, os.W_OK):
        refuse("input", "output_dir_not_writable", f"output directory {parent!r} is not writable", output=output, directory=parent)


class Shape(NamedTuple):
    # What an ffmpeg command line reads and writes, found once: the checks below each used to
    # search the argument list for `-i` and take the last argument as the output themselves.
    inputs: Tuple[str, ...]        # every `-i` value, in order
    output: str                    # the last argument
    output_opts: Tuple[str, ...]   # what follows the last input's path, before the output


def shape_of(cmd: Sequence[str]) -> Shape:
    last_input = max((i for i, tok in enumerate(cmd[:-1]) if tok == "-i"), default=-1)
    return Shape(tuple(str(cmd[i + 1]) for i, tok in enumerate(cmd[:-1]) if tok == "-i"),
                 str(cmd[-1]) if cmd else "", tuple(str(a) for a in cmd[last_input + 2:-1]))


def _check_output_extension(cmd: Sequence[str]) -> None:
    """An ffmpeg output with no file extension and no `-f` after its last input leaves the muxer
    nothing to choose a container by: refused as `kind: input` before anything runs, dry runs
    included. Through 3.8.8 every tool that writes media handed it on and failed as `kind: ffmpeg`
    ("Unable to choose an output format", audit A159's sweep). Only the ffmpeg commands run()
    executes are checked: a sidecar (a report, an SRT) is a plain file and needs no extension,
    and look.py takes an -o without an image extension as a stem (docs/design-decisions.md)."""
    output = cmd[-1]
    if output == "-" or output.startswith("pipe:"):
        return
    forced = "-f" in shape_of(cmd).output_opts
    if len(os.path.splitext(output)[1]) > 1:
        refuse_unwritten_output(output, cmd)
        if not forced:
            _refuse_unknown_extension(output)
        return
    if forced:
        return
    refuse("input", "output_extension_missing",
           f"output {output!r} has no file extension, so ffmpeg cannot tell which container to write; "
           f"name it with one (for example {output + '.mp4'!r})", output=output)


# Extensions every FFmpeg build this skill supports maps to a muxer: an output named with one is
# handed on without asking the build (no process). `.mka` is here because the Matroska audio muxer
# shares its name with the Matroska one, so `ffmpeg -h muxer=matroska` never lists it.
_COMMON_OUTPUT_EXT = frozenset({
    ".mp4", ".mov", ".mkv", ".mka", ".webm", ".m4v", ".m4a", ".avi", ".ts", ".mts", ".m2ts", ".mxf", ".3gp", ".wmv",
    ".wma", ".gif", ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".wav", ".flac", ".mp3", ".aac", ".ogg",
    ".opus", ".aif", ".aiff", ".caf", ".srt", ".ass", ".vtt", ".nut", ".mpg", ".mpeg", ".flv", ".y4m"})
_MUXER_EXT: "List[Optional[frozenset]]" = []  # this build's answer, read once per process


def _muxer_extensions() -> "Optional[frozenset]":
    """Every file extension this ffmpeg build maps to a muxer (lower case, with the dot), or None
    when the build could not be asked: the names from `ffmpeg -muxers`, and each one's "Common
    extensions:" line from `ffmpeg -h muxer=NAME`. That is a short process per muxer (about 190
    on 6.1.1, 1 to 2 s together), so it is asked only for an extension _COMMON_OUTPUT_EXT does not
    hold, and once. One muxer that cannot be read makes the whole answer None, never a shorter list."""
    if _MUXER_EXT:
        return _MUXER_EXT[0]
    found: Optional[frozenset] = None
    try:
        exe = found_exe("ffmpeg")
        kw: Dict[str, Any] = dict(stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL, text=True,
                                  encoding="utf-8", errors="replace", timeout=_probe_limit())
        listing = subprocess.run([exe, "-hide_banner", "-muxers"], **kw)
        names = re.findall(r"^\s*D?E[d ]?\s+(\S+)", listing.stdout.split("--", 1)[-1], re.M) if listing.returncode == 0 else []

        def extensions(name: str) -> List[str]:
            shown = subprocess.run([exe, "-hide_banner", "-h", f"muxer={name.split(',')[0]}"], **kw)
            if shown.returncode != 0 or "Muxer " not in shown.stdout:
                raise OSError(f"muxer {name} could not be read")
            return [e.strip().lower() for line in re.findall(r"^\s*Common extensions:\s*(.+?)\.?\s*$", shown.stdout, re.M)
                    for e in line.split(",") if e.strip()]

        if names:
            from concurrent.futures import ThreadPoolExecutor
            with ThreadPoolExecutor(max_workers=8) as pool:
                exts = {"." + e for group in pool.map(extensions, names) for e in group}
            found = frozenset(exts) or None
    except (OSError, ValueError, subprocess.TimeoutExpired, SystemExit):
        found = None
    _MUXER_EXT.append(found)
    return found


def _refuse_unknown_extension(output: str) -> None:
    """An output whose extension this ffmpeg build maps to no muxer is refused as `kind: input`
    before ffmpeg runs, dry runs included (#558): `-o weird.xyz` failed inside ffmpeg as `kind:
    ffmpeg` ("Unable to choose an output format") after a dry run that completed. FFmpeg chooses
    the muxer by the extension alone, without case, so the build's own list decides
    (_muxer_extensions()); when the build cannot be asked the command runs as before."""
    ext = os.path.splitext(output)[1].lower()
    if ext in _COMMON_OUTPUT_EXT:
        return
    known = _muxer_extensions()
    if known is None or ext in known:
        return
    from _common.decision import AUDIO_CODECS  # decision imports this module
    refuse("input", "output_extension_unknown",
           f"output {output!r}: this ffmpeg build has no muxer for the extension {ext}, so it cannot tell "
           "which container to write",
           hint="name -o with an extension the tool writes: .mp4, .mov or .mkv for video; for a tool that writes "
                f"sound, {', '.join(AUDIO_CODECS)}; for one that writes a picture, .png or .jpg",
           output=output, extension=ext)


# The WMA codecs ffprobe names (FFmpeg's decoders): a stream of one of them copied into `.wma` is
# the WMA it was, which the ASF muxer holds; wmav1 and wmav2 were written so on 6.1.1 (#517)
WMA_CODECS = frozenset({"wmav1", "wmav2", "wmapro", "wmalossless", "wmavoice"})


def _copies_wma_only(cmd: Sequence[str]) -> bool:
    """True when `cmd` encodes nothing and every input holds WMA sound and no picture (or the
    picture is dropped with -vn): a stream copy of a WMA source, which `.wma` holds as it was."""
    if any(tok in ("-filter_complex", "-lavfi", "-filter_complex_script", "-af", "-filter:a", "-vf", "-filter:v")
           for tok in cmd):
        return False
    codecs = [cmd[i + 1] for i, tok in enumerate(cmd[:-2]) if _CODEC_OPTION_RE.match(tok)
              and (_CODEC_OPTION_RE.match(tok).group(1) or _CODEC_OPTION_RE.match(tok).group(2)) in (None, "a")]
    if not codecs or any(c != "copy" for c in codecs):
        return False
    no_video = "-vn" in cmd
    paths: List[str] = []
    parts: List[str] = []
    for i, tok in enumerate(cmd[:-1]):
        if tok != "-i":
            continue
        if "concat" in [cmd[j + 1] for j in range(max(0, i - 6), i) if cmd[j] == "-f"]:
            # a copy join of parts (cut.py --segments): the parts the list names are the inputs
            try:
                with open(cmd[i + 1], encoding="utf-8") as fh:
                    listed = [ln.strip()[5:].strip() for ln in fh if ln.strip().startswith("file ")]
            except OSError:
                return False
            names = [p[1:-1].replace("'\\''", "'") if p.startswith("'") and p.endswith("'") else p for p in listed]
            parts += [os.path.join(os.path.dirname(cmd[i + 1]), p) for p in names]  # a relative name is the list's
        else:
            paths.append(cmd[i + 1])
    if not paths and not parts:
        return False
    for path in paths + parts:
        if not os.path.isfile(path):
            # a dry run has not written the parts it joins; each was a .wma copy its own command let
            # through, so the join of them is one too
            if STATE.dry_run and path in parts and os.path.splitext(path)[1].lower() == os.path.splitext(cmd[-1])[1].lower():
                continue
            return False
        try:
            proc = _ffprobe("-v", "error", "-show_entries", "stream=codec_type,codec_name:stream_disposition=attached_pic",
                            "-of", "json", file_arg(path))
            streams = json.loads(proc.stdout or "{}").get("streams") or []
        except (subprocess.TimeoutExpired, OSError, ValueError):
            return False
        audio = [st.get("codec_name") for st in streams if st.get("codec_type") == "audio"]
        video = [st for st in streams if st.get("codec_type") == "video"]
        if not audio or any(c not in WMA_CODECS for c in audio) or (video and not no_video):
            return False
    return True


def refuse_unwritten_output(output: str, cmd: Optional[Sequence[str]] = None) -> None:
    """An output named with an audio extension this skill reads but does not write
    (decision.UNWRITTEN_AUDIO_EXT: .wma) is refused as `kind: input`, before ffmpeg runs, dry runs
    included (#517): there is no WMA encoder line, and FFmpeg's ASF muxer took the H.264 and AAC
    the tools encode and the run completed, verified, with a file no player takes for WMA. The one
    command let through is a stream copy of WMA sound (`cmd` given, `_copies_wma_only()`): that
    was WMA before and is kept. Called for every ffmpeg command run() checks, and with no `cmd`
    (an encode) by a tool that knows it encodes, before its measuring pass or its own extension
    rule (join.py, render.py, loudness.py, silence.py)."""
    from _common.decision import AUDIO_CODECS, UNWRITTEN_AUDIO_EXT  # decision imports this module
    ext = os.path.splitext(output)[1].lower()
    if ext not in UNWRITTEN_AUDIO_EXT or (cmd is not None and _copies_wma_only(cmd)):
        return
    written = list(AUDIO_CODECS)
    refuse("input", "output_extension_unsupported",
           f"output {output!r}: this skill writes no {ext} file except a stream copy of WMA sound, and this "
           f"run would encode into it",
           hint=f"name -o with an extension it writes: {', '.join(written)} for sound, or a video container",
           output=output, extension=ext, written=written)


# What the WebM muxer takes (6.1: "Only VP8 or VP9 or AV1 video and Vorbis or Opus audio and
# WebVTT subtitles are supported for WebM"), by the encoder a command names (#488).
_WEBM_VIDEO_ENCODER_RE = re.compile(r"^(?:libvpx(?:-vp9)?|vp8|vp9|libaom-av1|libsvtav1|librav1e|av1|vp8_\w+|vp9_\w+|av1_\w+)$")
_WEBM_AUDIO_ENCODER_RE = re.compile(r"^(?:libopus|opus|libvorbis|vorbis)$")
_CODEC_OPTION_RE = re.compile(r"^-(?:c|codec)(?::([va])(?::\d+)?)?$|^-(v|a)codec$")


# What each muxer takes, as (video encoders, sound encoders, what to say, the way out), by extension.
# AVI and ASF store no presentation time, so the B-frame line of the H.264/HEVC encoders reads back
# with none (#754) and a seek, `ffmpeg -ss 0` included, can decode no picture (ProRes in ASF none at all).
_NO_PTS = "which stores no presentation time for B-frame H.264/HEVC, so a reader that seeks (ffmpeg -ss 0 included) can decode no picture from it"
_NO_PTS_HINT = "name a .mp4, .mov or .mkv output"
_CONTAINER_ENCODERS = {
    ".webm": (_WEBM_VIDEO_ENCODER_RE, _WEBM_AUDIO_ENCODER_RE, "WebM, which holds only VP8/VP9/AV1 video and Opus/Vorbis sound",
              "name a .mp4, .mov or .mkv output (Matroska holds what WebM refuses); a transparent VP9 WebM is --keep-alpha --alpha-codec vp9 or export.py --preset vp9-alpha"),
    ".mxf": (re.compile(r"^(?:mpeg2video|dnxhd)$"), re.compile(r"^pcm_\w+$"),
             "MXF, which holds MPEG-2/DNxHD video and PCM sound (the tools' B-frame H.264 is stored without its reorder, so a read-back loses a frame)",
             "name a .mov (--codec prores) or .mkv output; cut.py without --accurate keeps an MXF's own streams"),
    ".avi": (re.compile(r"^(?!(?:libx26[45]|h264_\w+|hevc_\w+)$)"), re.compile(""), "AVI, " + _NO_PTS, _NO_PTS_HINT),
    ".wmv": (re.compile(r"^(?!(?:libx26[45]|h264_\w+|hevc_\w+|prores\w*)$)"), re.compile(""), "ASF, " + _NO_PTS, _NO_PTS_HINT),
}
_CONTAINER_ENCODERS[".mpg"] = _CONTAINER_ENCODERS[".mpeg"] = (re.compile(""), re.compile(r"^(?:mp2|libtwolame|libmp3lame|mp3|ac3|dca|pcm_dvd|pcm_s16be)$"),
    "MPEG-PS, which holds MP1/MP2/MP3, AC-3, DTS and DVD PCM sound", "name a .mp4, .mov, .mkv or .ts output")
_CONTAINER_ENCODERS[".asf"] = _CONTAINER_ENCODERS[".wmv"]
# FLV keeps the pts, but a seek to the start of B-frame H.264/HEVC fails and reading resumes past the keyframe (#762)
_CONTAINER_ENCODERS[".flv"] = (_CONTAINER_ENCODERS[".avi"][0], re.compile(""), "FLV, where a seek to the start of B-frame "
                               "H.264/HEVC fails, so a reader that seeks (ffmpeg -ss 0 included) decodes no picture from it", _NO_PTS_HINT)


def _an_input_has(cmd: Sequence[str], kind: str) -> bool:
    """False only when every input of `cmd` is a file that was read and holds no `kind` ("v"/"a"/"s")
    stream, and no filter graph could make one. An encoder option for a stream the output will
    not have selects nothing (FFmpeg applies -c:a after stream selection), so it is not a reason
    to refuse: cut.py names -c:a aac for a silent source too. Anything not known counts as present."""
    if any(tok in ("-filter_complex", "-lavfi", "-filter_complex_script") for tok in cmd):
        return True
    paths = shape_of(cmd).inputs
    if not paths:
        return True
    for i, tok in enumerate(cmd[:-1]):
        if tok == "-f" and cmd[i + 1] in ("lavfi", "concat"):
            return True
    for path in paths:
        if not os.path.isfile(path):
            return True
        try:
            proc = _ffprobe("-v", "error", "-select_streams", kind, "-show_entries", "stream=index", "-of", "csv=p=0",
                            *input_format_args(path), file_arg(path))
        except subprocess.TimeoutExpired:
            # a stalled read is reported as what it is, not turned into "the stream is there"
            die(f"ffprobe did not finish reading {path} within {_probe_limit():g} s and was killed; nothing was written",
                code=124, kind="timeout", output=cmd[-1])
        except OSError:
            return True
        if proc.returncode != 0 or proc.stdout.strip():
            return True
    return False


# the filters that take a picture's two fields apart
_DEINTERLACERS = frozenset({"yadif", "bwdif", "w3fdif", "estdif", "nnedi", "kerndeint"})


def _note_interlaced_sources(cmd: Sequence[str], ctx: "Context") -> None:
    """Notes each input marked interlaced (probe() keeps them) whose picture this command encodes as
    whole frames, once and by name (#696). Judged from the command, so it holds for every tool that
    encodes and for a dry run. Nothing is said of a stream copy or an FFV1 encode, which keep the
    fields (a ProRes or HEVC file keeps the label and codes whole frames), of a measurement, which
    writes no picture, or of a graph that deinterlaces."""
    marked = ctx.interlaced_inputs
    encoder = video_encoder_of(cmd) or ("gif" if str(cmd[-1]).lower().endswith(".gif") else None)
    if not marked or encoder in (None, "copy", "ffv1"):
        return
    graph = ";".join(str(cmd[i + 1]) for i, tok in enumerate(cmd[:-1]) if tok in _GRAPH_OPTIONS)
    if _DEINTERLACERS & set(graph_filter_names(graph)):
        return
    shape = shape_of(cmd)
    maps = [value for tok, value in zip(shape.output_opts, shape.output_opts[1:]) if tok == "-map"]
    selected = bool(maps) or any(tok in ("-filter_complex", "-lavfi") for tok in cmd)
    # a list for the concat demuxer names the probed files itself (loop.py), and a file this run
    # wrote (loop.py --crossfade's unit, a pacing master) holds the picture of the ones it probed
    listed = any(tok == "-f" and value == "concat" for tok, value in zip(cmd, cmd[1:]))
    for n, path in enumerate(shape.inputs):
        if not (re.search(rf"\[{n}:[vV]", graph) or any(re.match(rf"{n}(?::[vV]|\??$)", m) for m in maps) or (n == 0 and not selected)):
            continue
        real = os.path.realpath(path)
        for key in list(marked) if listed or real in ctx.written else [real] if real in marked else []:
            said = marked.pop(key)
            if key not in ctx.written:
                note(said, ctx=ctx)


def _copies_reordered_video(cmd: Sequence[str]) -> bool:
    """True when an input of `cmd` from another container than the output's has B-frame video
    (ffprobe's has_b_frames): loudness.py copied an MP4's H.264 into .avi, which kept no pts for
    it (#754). A copy from the output's own container keeps what it had; a failed read is no."""
    for path in shape_of(cmd).inputs:
        if os.path.isfile(path) and _CONTAINER_ENCODERS.get(os.path.splitext(path)[1].lower()) is not _CONTAINER_ENCODERS[os.path.splitext(cmd[-1])[1].lower()]:
            try:
                proc = _ffprobe("-v", "error", "-select_streams", "V:0", "-show_entries", "stream=has_b_frames", "-of", "csv=p=0", file_arg(path))
                if proc.stdout.strip() not in ("", "0"):
                    return True
            except (subprocess.TimeoutExpired, OSError):
                pass
    return False


def _check_container_codecs(cmd: Sequence[str]) -> None:
    """A `.webm`, `.mxf`, `.avi`, `.wmv`/`.asf`, `.flv` or `.mpg` output whose command encodes what the muxer
    cannot hold (the tools' H.264/HEVC and AAC lines) is refused before anything runs, dry runs included, not
    after the encode started (#488, MXF #736, AVI/ASF/MPEG-PS #754, FLV #762). A stream copy is left to the
    muxer, except a copy of B-frame video into AVI/ASF/FLV (_copies_reordered_video())."""
    output = cmd[-1]
    rule = _CONTAINER_ENCODERS.get(os.path.splitext(output)[1].lower())
    if not rule:
        return
    refused: List[Any] = []
    for i, tok in enumerate(cmd[:-2]):
        m = _CODEC_OPTION_RE.match(tok)
        if not m:
            continue
        stream, value = m.group(1) or m.group(2), cmd[i + 1]
        if value != "copy" and stream and not rule[0 if stream == "v" else 1].match(value):
            refused.append((stream, value))
        elif value == "copy" and stream != "a" and rule[3] is _NO_PTS_HINT and _copies_reordered_video(cmd):
            refused.append(("v", "a copy of B-frame video"))
    # only for a stream the output will have: asked last, and only when something would be refused
    refused = [value for stream, value in dict.fromkeys(refused) if _an_input_has(cmd, stream)]
    if refused:
        refuse("input", "output_container_codecs",
               f"output {output!r} is {rule[2]}; this tool writes {' and '.join(refused)} for it",
               hint=rule[3], output=output, container=output.rsplit(".", 1)[1].lower(), encoders=refused)


def _check_picture_into_audio_extension(cmd: Sequence[str]) -> None:
    """An output named with an audio-only extension (probe.AUDIO_MEDIA_EXT) whose command encodes
    a picture is refused before anything runs, dry runs included (#539): the tools that always
    write a picture took `-o x.m4a` and completed, verified, with H.264 in a file named for sound,
    and failed in the muxer for `-o x.wav` (`kind: ffmpeg`, "WAVE files have exactly one stream")
    after a dry run that said completed. waveform.py has refused it by its own rule since #516.
    Judged from the command, as the WebM rule above is: a video encoder named for the output
    (`-c:v` other than copy), no `-vn`, and an input that can give a picture. A stream copy is not
    judged (a cover picture copied beside its sound stays), nor is a command that names no
    video encoder (a sound extraction)."""
    from _common.probe import AUDIO_MEDIA_EXT  # probe imports this module
    output = cmd[-1]
    ext = os.path.splitext(output)[1].lower()
    if ext not in AUDIO_MEDIA_EXT:
        return
    if "-vn" in shape_of(cmd).output_opts:
        return
    encoders = []
    for i, tok in enumerate(cmd[:-2]):
        m = _CODEC_OPTION_RE.match(tok)
        if m and (m.group(1) or m.group(2)) == "v" and cmd[i + 1] != "copy":
            encoders.append(cmd[i + 1])
    if not encoders or not _an_input_has(cmd, "v"):
        return
    refuse("input", "output_extension_audio_only",
           f"output {output!r}: {ext} holds sound only, and this run writes a picture ({encoders[0]})",
           hint="name a video file (.mp4, .mov, .mkv); for the sound alone, cut.py or audio.py with an audio "
                "extension extracts it",
           output=output, extension=ext, encoders=list(dict.fromkeys(encoders)))


# the options whose value is a filter graph this module can read the filter names out of
_GRAPH_OPTIONS = frozenset({"-vf", "-af", "-filter:v", "-filter:a", "-filter_complex", "-lavfi"})
_ENCODER_OPTION_RE = re.compile(r"^-(?:c|codec):([vas])(?::\d+)?$|^-([vas])codec$")
# the output option that drops every stream of a kind: an encoder named for that kind selects nothing
_NO_STREAM_OPTION = {"v": "-vn", "a": "-an", "s": "-sn"}
# one row of `ffmpeg -encoders` / `ffmpeg -filters` (the filter row by its io-spec token, so the
# flag-column width of FFmpeg 6/7 and 8+ does not matter): ffmpeg_encoders(), ffmpeg_filters()
_ENCODER_ROW = r"^\s*[VAS][.\w]{5}\s+(\S+)"
_FILTER_ROW = r"^\s*(?:[A-Z.|]{1,6}\s+)?([A-Za-z0-9_]+)\s+\S*->\S*"
# quiet reads of a list the tool itself never asked for: {"-encoders": names, "-filters": names}
_PREFLIGHT_LISTS: Dict[str, set] = {}


def graph_filter_names(graph: str) -> List[str]:
    """The filter names of one filter graph string, in order, without duplicates. A `,` or `;`
    separates filters only outside '...' quotes and when no backslash escapes it; `[labels]` before
    a filter and its `=options` / `@instance` are dropped. A graph-level `sws_flags=` is not a
    filter and is left out, as is anything that is not a plain identifier."""
    parts: List[str] = []
    cur: List[str] = []
    quoted = False
    i = 0
    while i < len(graph):
        ch = graph[i]
        if ch == "\\" and i + 1 < len(graph):
            cur.append(graph[i:i + 2])
            i += 2
            continue
        if ch == "'":
            quoted = not quoted
        elif ch in ",;" and not quoted:
            parts.append("".join(cur))
            cur = []
            i += 1
            continue
        cur.append(ch)
        i += 1
    parts.append("".join(cur))
    names: List[str] = []
    for part in parts:
        part = part.strip()
        while part.startswith("["):
            end = part.find("]")
            if end < 0:
                break
            part = part[end + 1:].lstrip()
        m = re.match(r"[A-Za-z0-9_]+", part)
        if not m or m.end() < len(part) and part[m.end()] not in "=@[ \t":
            continue
        if m.group(0) != "sws_flags" and m.group(0) not in names:
            names.append(m.group(0))
    return names


def _build_list(flag: str) -> set:
    """This build's encoder or filter names for the check below: the list a tool already read, else
    one quiet read. A list that cannot be read is empty here and refuses nothing; the
    `ffmpeg_list_unreadable` warning stays with the tools that decide something on the list."""
    cached = _ENCODERS if flag == "-encoders" else _FILTERS
    if cached is not None:
        return cached
    if flag not in _PREFLIGHT_LISTS:
        _PREFLIGHT_LISTS[flag] = _read_ff_list(flag, _ENCODER_ROW if flag == "-encoders" else _FILTER_ROW, quiet=True)
    return _PREFLIGHT_LISTS[flag]


def _check_build_components(cmd: Sequence[str]) -> None:
    """An encoder or a filter the command names and this ffmpeg build does not have is refused
    before anything runs, dry runs included, with the kind, reason and hint the run got from
    ffmpeg's "Unknown encoder" / "No such filter" (#402): the dry run said completed, and a real
    run found out after its earlier commands had run. Read from the command as built, so every tool
    and every route to an encoder (an HDR source kept as HEVC, --codec, a preset) is covered.
    Only output options are read (a -c:v before an -i picks a decoder), and an encoder only for a
    stream kind the output keeps: not one -an/-vn/-sn drops or no input file carries. A --hw (GPU) encoder is
    left to --hw's own checks and its CPU retry, a -filter_complex_script and a lavfi input are not
    parsed, and a list that could not be read refuses nothing."""
    last_input = max((i for i, tok in enumerate(cmd[:-1]) if tok == "-i"), default=-1)
    encoders: List[str] = []
    streams: Dict[str, set] = {}  # encoder -> the stream kinds ("v", "a", "s") it is named for
    filters: List[str] = []
    output_opts = set(shape_of(cmd).output_opts)
    for i in range(1, len(cmd) - 1):
        tok, value = str(cmd[i]), str(cmd[i + 1])
        m = _ENCODER_OPTION_RE.match(tok)
        if tok in _GRAPH_OPTIONS:
            filters += [n for n in graph_filter_names(value) if n not in filters]
        elif i > last_input and m and value != "copy" and not gpu_family(value):
            if value not in encoders:
                encoders.append(value)
            streams.setdefault(value, set()).add(m.group(1) or m.group(2))

    def selected(name: str) -> bool:
        # ffmpeg picks an encoder per output stream, after stream selection: one named for a kind
        # the output drops (-an/-vn/-sn) or that no input carries (cut.py names -c:a aac for a
        # silent source too) is never opened. What the command cannot tell (a -filter_complex graph, a
        # lavfi or unreadable input) counts as selected; explicit -map lists are not read.
        return any(_NO_STREAM_OPTION[k] not in output_opts and _an_input_has(cmd, k) for k in streams.get(name, ()))

    for flag, wanted, what, reason in (("-encoders", encoders, "encoder", "encoder_missing"),
                                       ("-filters", filters, "filter", "filter_missing")):
        have = _build_list(flag) if wanted else set()
        missing = [n for n in wanted if n not in have] if have else []
        if what == "encoder":
            missing = [n for n in missing if selected(n)]  # asked last: only an encoder that would be refused is probed for
        if missing:
            name = missing[0]
            hint = filter_missing_hint(name) if what == "filter" else filter_missing_hint(name).replace(
                f"no {name} filter", f"no {name} encoder", 1)
            die(f"this ffmpeg build has no {name} {what}, which the command this run builds needs"
                + (f" (also missing: {', '.join(missing[1:])})" if missing[1:] else ""),
                code=1, kind="ffmpeg", hint=hint,
                error_extra={"reason": reason, "details": {"name": name}})


EVEN_SCALE = "scale=trunc(iw/2)*2:trunc(ih/2)*2"


def _pid_dead(pid: int) -> bool:
    """True only when the process is known not to have exited. POSIX: signal 0. Windows:
    OpenProcess fails with ERROR_INVALID_PARAMETER (87) for a pid that is not in use; a process
    that has exited still opens while any handle to it is open (its parent's Popen keeps one), so
    its exit code is read too, and one other than STILL_ACTIVE (259) is dead (review of #530: the
    Windows CI judged a finished child alive and refused its stale lock as held). Any other
    outcome (access denied, an unreadable code) means it is live. Unknown is treated as live."""
    if os.name != "nt":
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return True
        except OSError:
            pass
        return False
    try:
        import ctypes
        k32 = ctypes.windll.kernel32  # type: ignore[attr-defined]
        handle = k32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if handle:
            try:
                code = ctypes.c_ulong(0)
                if k32.GetExitCodeProcess(handle, ctypes.byref(code)):
                    return code.value != 259  # STILL_ACTIVE
                return False
            finally:
                k32.CloseHandle(handle)
        return k32.GetLastError() == 87
    except Exception:
        return False


LOCK_HOUR = 3600.0
LOCK_UNLIMITED = 10 * 365 * 86400.0  # --timeout 0: the deadline is pushed past any run (and kept short of 2038)


SECTION_WAIT = 2.0  # seconds a run waits for another's takeover section before it is refused


class _SectionUnavailable(OSError):
    """This filesystem (or platform) gives no OS file lock to the takeover section."""


def _os_lock(fd: int) -> bool:
    """Lock `fd` exclusively through the OS without waiting: True when locked, False when another
    open file holds it. The kernel releases it when the file is closed or its process ends, killed
    or not. _SectionUnavailable when the filesystem or platform has no such lock."""
    if os.name == "nt":
        import errno
        import msvcrt
        try:
            os.lseek(fd, 0, os.SEEK_SET)
            msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)  # one byte; a lock past the end of a file is allowed
            return True
        except OSError as exc:
            if exc.errno in (errno.EACCES, getattr(errno, "EDEADLOCK", errno.EDEADLK), errno.EDEADLK):
                return False
            raise _SectionUnavailable(str(exc)) from exc
    try:
        import fcntl
    except ImportError as exc:
        raise _SectionUnavailable(f"no fcntl here: {exc}") from exc
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return True
    except BlockingIOError:
        return False
    except OSError as exc:
        raise _SectionUnavailable(str(exc)) from exc


class _TakeoverSection:
    """The section in which a stale output lock is judged, removed and replaced, and in which a
    holder removes its own lock: `<lock>.takeover`, held through an OS file lock (flock on POSIX,
    msvcrt.locking on Windows), never through the file's existence or age. The kernel releases it
    when the run closes it or ends, killed included, so nothing in it expires while its holder
    lives -- a paused holder still holds it -- and nothing is left for anyone to recover (review of
    #530: every timed or claimed scheme before this had a window where a paused run lost it).

    The file itself means nothing: its name is removed when the section is left, so no file stays
    beside the output. On POSIX the name is removed while the lock is still held, and a run that
    opened the old file before that finds, once it has the lock, that the name is now another file
    or none, and starts again (the usual lock-file race). On Windows a file another handle has open
    cannot be removed: the holder closes it first and a failed removal is left alone; the file then
    serves the next run as it is."""

    def __init__(self, lock_path: str) -> None:
        self.path = lock_path + ".takeover"
        self.fd: Optional[int] = None

    def acquire(self, wait: float = SECTION_WAIT) -> Optional[str]:
        """None when held; "busy" when another run held it all through `wait` seconds;
        _SectionUnavailable when the OS lock cannot be had here at all."""
        import time
        deadline = time.monotonic() + max(0.0, wait)
        while True:
            fd = os.open(self.path, os.O_CREAT | os.O_RDWR, 0o644)
            try:
                got = _os_lock(fd)
            except BaseException:
                os.close(fd)
                raise
            if got:
                if os.name == "nt" or self._names(fd):
                    self.fd = fd
                    return None
                os.close(fd)  # locked a file whose name was removed meanwhile: start again
                continue
            os.close(fd)
            if time.monotonic() >= deadline:
                return "busy"
            time.sleep(0.05)

    def _names(self, fd: int) -> bool:
        try:
            mine, there = os.fstat(fd), os.stat(self.path)
        except FileNotFoundError:
            return False
        return (mine.st_dev, mine.st_ino) == (there.st_dev, there.st_ino)

    def release(self) -> None:
        fd, self.fd = self.fd, None
        if fd is None:
            return
        if os.name != "nt":
            try:
                os.remove(self.path)  # still locked: whoever opened this file re-checks its name
            except OSError:
                pass
            os.close(fd)  # closing releases the lock
            return
        try:
            import msvcrt
            os.lseek(fd, 0, os.SEEK_SET)
            msvcrt.locking(fd, msvcrt.LK_UNLCK, 1)
        except OSError:
            pass
        os.close(fd)
        try:
            os.remove(self.path)  # fails while another run has it open: it is left to that run
        except OSError:
            pass


class _OutputLock:
    """Two runs writing the same output at once used to both report `completed` while one of
    them described the other's file (sweep F1). A lock file next to the output, created with
    O_EXCL and holding the writer's pid, makes the second run refuse (`kind: input`,
    `reason: output_locked`, the holder in `details`).

    Stale locks: a lock whose pid is dead is taken over. A lock whose pid is alive is taken over
    only once its holder's own time limit has passed: the writer sets the lock's mtime to that
    deadline minus an hour, so "older than an hour" -- the rule every version since 1.x applies,
    which this keeps compatible in both directions -- means "past the deadline". The deadline is
    child_limit() from now (4x --timeout + 60 s, the ceiling on everything one run() does under
    the lock); with --timeout 0 there is none and a live holder is never taken over. Through 2.10
    the hour ran from the lock's creation, so a legitimate run longer than an hour lost its lock
    to a second writer. A takeover is recorded (`diagnostics.fallbacks`, stderr, and the audit
    log); so is running without a lock where none can be created (`diagnostics.warnings`)."""
    def __init__(self, output: str, on_locked: "Optional[Callable[[str, str, Dict[str, Any]], None]]" = None) -> None:
        # on_locked(message, hint, details): a caller that must not exit (batch.py's item worker)
        # raises its own error for a held lock instead of the refusal below
        self.path: Optional[str] = None
        self.fd: Optional[int] = None
        self.output = output
        self.on_locked = on_locked
        if output == "-" or output.startswith("pipe:") or output.startswith("-"):
            return
        d, base = os.path.split(os.path.abspath(output))
        self.path = os.path.join(d, f".{base}.ffskill-lock")

    def __enter__(self) -> "_OutputLock":
        # a stop waits for the lock to be made and registered, then removes it (_on_signal): one
        # between the lock's creation and the with block left it (#465)
        with _signals_held():
            _LOCKS.append(self._acquire())
        return self

    def _acquire(self) -> "_OutputLock":
        if not self.path:
            return self
        try:
            self.fd = self._create()
            return self
        except FileExistsError:
            pass
        except OSError as exc:
            return self._unlocked(exc)
        holder = self._holder()
        if holder["stale"]:
            holder = self._take_over(holder)
            if holder.get("unlocked"):
                return self
            if self.fd is not None:
                self._record_takeover(holder)
                return self
        name = os.path.basename(self.path)[1:-len(".ffskill-lock")]
        if holder.get("why") == "takeover_unavailable":
            msg = (f"the lock on {name!r} ({self.path}) is stale ({holder.get('stale_why')}), but it cannot be taken over "
                   f"safely here: this filesystem gives no OS file lock ({holder.get('takeover_error')})")
            hint = f"if no other run is writing {name!r}, delete {self.path} and run again"
        else:
            msg = (f"another run is writing {name!r} right now (lock {self.path}"
                   + (f", pid {holder['pid']}" if holder.get("pid") else "") + "); wait for it or choose a different --output/-o path")
            hint = ("wait for that run, or choose another -o path; if pid "
                    f"{holder.get('pid')} is not an ffmpeg-skill run, delete {self.path}")
        details = dict(lock=self.path, output=os.path.abspath(self.output), **{k: v for k, v in holder.items() if k != "stale"})
        if self.on_locked:
            self.on_locked(msg, hint, details)
        refuse("input", "output_locked", msg, hint=hint, **details)
        return self

    def _unlocked(self, exc: OSError) -> "_OutputLock":
        # an unlockable location (a read-only directory surfaces elsewhere): the run goes
        # on without a lock, and says so -- two runs could now both write this output
        details = {"lock": self.path, "output": os.path.abspath(self.output), "error": str(exc)}
        warn(f"could not create the output lock {self.path} ({exc}); running without one, so a second run "
             "writing the same output at the same time would not be refused", "output_unlocked", **details)
        audit("output_unlocked", details, default_path=self._audit_default())
        return self

    def _take_over(self, judged: Dict[str, Any]) -> Dict[str, Any]:
        """Take a lock judged stale over inside the takeover section (A186, #465; review of #530):
        judge it again there, remove it only if it is still stale, and create this run's own lock
        before leaving, so no other run can judge, remove or create between those steps. Sets
        self.fd and returns the holder as judged last when this run now holds the lock; otherwise
        returns why not (held, `takeover_in_progress`, `takeover_unavailable`, `takeover_error`).
        Returns {"unlocked": True} when the lock cannot be created at all (the run goes on
        without one, as __enter__ says)."""
        section = _TakeoverSection(self.path)
        try:
            busy = section.acquire()
        except OSError as exc:
            # no OS lock on this filesystem: nothing safe to fall back on, so the stale lock is
            # left for a person to remove (the refusal says so)
            return dict(judged, stale=False, why="takeover_unavailable", stale_why=judged.get("why"),
                        takeover_error=str(exc))
        if busy:
            return dict(judged, stale=False, why="takeover_in_progress")
        try:
            now = judged
            if os.path.lexists(self.path):
                now = self._holder()
                if not now["stale"]:
                    return now  # taken over, or written again, since our look
                try:
                    os.remove(self.path)
                except FileNotFoundError:
                    pass
                except OSError as exc:
                    # Windows will not delete a file another process holds open, and a live
                    # holder keeps its lock open until it finishes: the takeover fails and
                    # the run is refused, with the reason, instead of passing silently
                    return dict(now, stale=False, takeover_error=str(exc))
            try:
                self.fd = self._create()
            except FileExistsError:
                return self._holder()  # a run that found no lock created one: it holds it
            except OSError as exc:
                self._unlocked(exc)
                return {"unlocked": True}
            return now
        finally:
            section.release()

    def _audit_default(self) -> Optional[str]:
        if not self.path:
            return None
        d, base = os.path.split(os.path.abspath(self.output))
        return os.path.join(d, f".{base}.ffskill-audit.jsonl")

    def _create(self) -> int:
        """Create the lock, already holding this run's pid and dated with its deadline, and
        return an open descriptor on it; FileExistsError when another run's lock is there.

        The pid and the date are written to a file of this run's own first, which is then
        hard-linked to the lock's name: the link is atomic and fails when the name exists, as
        O_EXCL does, so no other run ever reads this lock empty (an empty lock reads as
        `unreadable`, which is stale, and was open to a takeover between the create and the
        write) or undated. Where a hard link cannot be made (a FAT volume, some network shares)
        the lock is created with O_EXCL and written at once, as before."""
        import uuid
        tmp = f"{self.path}.{os.getpid()}-{uuid.uuid4().hex[:12]}.new"
        try:
            fd = os.open(tmp, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o644)
        except OSError:
            return self._create_in_place()
        try:
            try:
                os.write(fd, str(os.getpid()).encode())
            finally:
                os.close(fd)  # closed before the link: Windows links and removes only a closed file
            self._set_deadline(tmp)
            try:
                os.link(tmp, self.path)
            except FileExistsError:
                raise
            except (OSError, NotImplementedError, AttributeError):
                return self._create_in_place()
            return os.open(self.path, os.O_WRONLY)
        finally:
            try:
                os.remove(tmp)
            except OSError:
                pass

    def _create_in_place(self) -> int:
        fd = os.open(self.path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o644)
        os.write(fd, str(os.getpid()).encode())
        self._set_deadline(self.path)
        return fd

    def _set_deadline(self, path: Optional[str] = None) -> None:
        import time
        path = path or self.path
        limit = child_limit()
        deadline = time.time() + (limit if limit else LOCK_UNLIMITED)
        try:
            os.utime(path, (deadline - LOCK_HOUR, deadline - LOCK_HOUR))
        except (OSError, OverflowError, ValueError) as exc:
            warn(f"could not date the output lock {self.path} ({exc}); another run may take it over an hour from now",
                 "lock_deadline_unset", lock=self.path, error=str(exc))

    def _holder(self) -> Dict[str, Any]:
        """Who holds the lock and whether it is stale: {pid, pid_alive, deadline (UTC, the
        mtime plus an hour), why: pid_dead | past_deadline | unreadable | held, stale}.
        _take_over() adds why `takeover_in_progress` (another run is in the takeover section) and
        `takeover_unavailable` (no OS file lock here)."""
        import datetime
        import time
        out: Dict[str, Any] = {"pid": None, "pid_alive": None, "deadline": None, "why": "unreadable", "stale": True}
        try:
            with open(self.path, encoding="utf-8", errors="replace") as f:
                text = f.read().strip()
            deadline = os.path.getmtime(self.path) + LOCK_HOUR
            pid = int(text or "0")
        except (OSError, ValueError):
            return out
        out["deadline"] = datetime.datetime.fromtimestamp(deadline, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        out["pid"] = pid if pid > 0 else None
        if pid > 0 and _pid_dead(pid):
            out.update(pid_alive=False, why="pid_dead")
            return out
        out["pid_alive"] = pid > 0 or None
        if time.time() > deadline:
            out["why"] = "past_deadline"
            return out
        out.update(why="held", stale=False)
        return out

    def _record_takeover(self, holder: Dict[str, Any]) -> None:
        details = {"lock": self.path, "output": os.path.abspath(self.output),
                   **{k: v for k, v in holder.items() if k != "stale"}}
        why = {"pid_dead": f"its pid {holder.get('pid')} no longer runs",
               "past_deadline": f"its holder (pid {holder.get('pid')}, still running) is past its own time limit",
               }.get(holder.get("why") or "", "it could not be read")
        details["audit_log"] = audit("lock_takeover", details, default_path=self._audit_default())
        record_fallback(f"took over the stale output lock {self.path}: {why}", "stale_lock_taken_over", **details)

    def __exit__(self, *exc: Any) -> None:
        with _signals_held():  # a stop during the removal waits for its end (#465)
            self._release()
            if self in _LOCKS:
                _LOCKS.remove(self)

    def _release(self) -> None:
        """Remove this run's own lock, inside the takeover section: a holder past its deadline
        whose lock another run is taking over, or has taken over, never removes that run's lock
        by its name. On POSIX the lock at the name is removed only when it is still this run's
        file; on Windows no other run can remove a lock this run has open, so the name is still
        ours. When the section is busy (a takeover of this lock is under way) the lock is left to
        that run; when there is no OS lock here, the same file check alone decides."""
        fd, self.fd = self.fd, None
        if fd is None or not self.path:
            if fd is not None:
                os.close(fd)
            return
        section = _TakeoverSection(self.path)
        try:
            busy = section.acquire()
        except OSError:
            busy = None  # no OS lock: the file check below alone
        try:
            if busy == "busy":
                return
            if os.name == "nt":
                os.close(fd)
                fd = None
                try:
                    os.remove(self.path)
                except OSError:
                    pass
                return
            try:
                mine, there = os.fstat(fd), os.stat(self.path)
                if (mine.st_dev, mine.st_ino) == (there.st_dev, there.st_ino):
                    os.remove(self.path)
            except OSError:
                pass
        finally:
            if fd is not None:
                try:
                    os.close(fd)
                except OSError:
                    pass
            section.release()


# an odd-sized frame refused for a 4:2:0 line, in x264's, x265's and SVT-AV1's words (the last two failed as kind ffmpeg)
_ODD_FRAME_RE = re.compile("not divisible by 2|integer multiple of the specified chroma subsampling|must be even for YUV_420")


def _odd_dimension_retry(cmd: List[str], stderr: str) -> Optional[List[str]]:
    """An odd-sized source (641x359 screen captures, some 4:4:4 masters) fails every yuv420p
    encode with "width/height not divisible by 2" (sweep F8, 15 tools). Return the same command
    with an even-dimension scale appended to its -vf chain (or a new -vf when the command had
    none); in a -filter_complex, put on each read of the first input's picture, the source the
    tools' graphs keep the size of, through every input that opens that file (a cut opens it once
    per range); None when the failure is something else or the graph never names that picture.

    Appended, not prepended: what the encoder refuses is the frame the chain hands it, and a
    chain can make an even frame odd again (squaring non-square pixels to 636x1401, a conversion
    that restores the source's own size). Through 3.2.3 the scale went first, so caption.py on an
    odd-sized clip retried and failed the same way (#438)."""
    if not _ODD_FRAME_RE.search(stderr) or EVEN_SCALE in cmd or any(EVEN_SCALE in a for a in cmd):
        return None
    new = list(cmd)
    if "-filter_complex" in new:
        i, paths = new.index("-filter_complex") + 1, shape_of(new).inputs
        read = rf"\[(?:{'|'.join(str(k) for k, p in enumerate(paths) if p == paths[0])}):[vV](?::0)?\]"
        reads = re.findall(read, new[i])
        if not reads:
            return None
        n = iter(range(len(reads)))
        new[i] = "".join(f"{r}{EVEN_SCALE}[even{k}];" for k, r in enumerate(reads)) + re.sub(
            read, lambda _m: f"[even{next(n)}]", new[i])
        return new
    if "-vf" in new:
        i = new.index("-vf") + 1
        new[i] = new[i] + "," + EVEN_SCALE
        return new
    if "-c:v" in new and new[new.index("-c:v") + 1] == "copy":
        return None
    return new[:-1] + ["-vf", EVEN_SCALE, new[-1]]


def _check_existing_output(cmd: Sequence[str]) -> None:
    """An output path that already exists is someone's file: a previous result, a source the
    agent mis-named, a deliverable from another run. ffmpeg's -y (which every command carries so
    a run never blocks on a y/N prompt) would replace it without a word. Since 2.0 it is refused
    (kind: input, before anything runs, dry runs included) unless --overwrite gives explicit
    consent; 1.x only warned, and FFMPEG_SKILL_NO_OVERWRITE=1 was the opt-in to this. Paths this
    process wrote itself (a two-pass tool, a copy-then-re-encode fallback) are never in question."""
    output = cmd[-1]
    if output in ("-",) or output.startswith("pipe:") or output.startswith("-"):
        return
    refuse_existing_outputs([output])


def guard_sidecar(path: str, *inputs: str, siblings: Sequence[str] = ()) -> None:
    """The output guards for a file a tool writes itself rather than through ffmpeg (an EDL, a
    chapter list, a project file): not a URL or an option-shaped name, its directory exists and is
    writable, not one of the run's inputs, not another file the same run writes (`siblings`), and
    not an existing file unless --overwrite. Called before the first file is written, so a dry run
    predicts the same refusal."""
    if not path:
        return
    for other in siblings:
        if other and same_file(other, path):
            refuse("input", "output_path_taken",
                   f"{path!r} is also another file this run writes ({other!r}); give each its own path",
                   output=path, other=other)
    _check_output_path([path])
    if path != os.devnull:
        # "-" and "pipe:1" are ffmpeg's stdout only as ffmpeg's output: here they are a file of
        # that name in the working directory, so the directory guards read them as one
        refuse_outside_roots(as_file(path), "output")
    refuse_output_is_input(path, *[p for p in inputs if p])
    refuse_existing_outputs([path])


def refuse_existing_outputs(paths: Sequence[str]) -> None:
    """_check_existing_output() for every file a run will write, named together, before the
    first of them is written. A tool whose outputs are not all ffmpeg's last argument (caption.py's
    .srt/.ass sidecars) calls this up front so a hand-edited sidecar is refused like the video
    is, and a dry run predicts the same refusal."""
    existing: List[str] = []
    facts: List[Dict[str, Any]] = []
    for output in paths:
        if not output:
            continue
        refuse_outside_roots(output, "output")
        try:
            exists = os.path.isfile(output)
            real = os.path.realpath(output)
        except OSError:
            continue
        # what the decision below is about: compared again where the file is replaced
        # (refuse_changed_output), so one put there during the run is not replaced unasked
        _record_checked(output, _checked_state(output) if exists else None)
        if not exists or real in STATE.written:
            continue
        size = mtime_ns = None
        try:
            st = os.stat(output)
            STATE.preexisting[real] = (st.st_size, st.st_mtime_ns)
            size, mtime_ns = st.st_size, st.st_mtime_ns
        except OSError:
            pass
        if output not in existing:
            existing.append(output)
            facts.append({"path": output, "resolved": real, "size": size, "mtime_ns": mtime_ns})
    # a file batch.py delivered on an earlier --watch pass, still exactly as it left it, is that
    # run's own: replaced without --overwrite, per path (anything else existing is still refused)
    if existing and not STATE.overwrite:
        keep = [i for i, p in enumerate(existing) if not owned_replaceable(p)]
        existing, facts = [existing[i] for i in keep], [facts[i] for i in keep]
    if not existing or STATE.overwrite:
        report_owned_targets(paths)
        return
    hint = "pass --overwrite, or choose another -o path"
    if len(existing) == 1:
        refuse("input", "output_exists",
               f"refusing to overwrite existing output {existing[0]!r}: pass --overwrite to replace it, or choose another -o path",
               hint=hint, outputs=facts)
    refuse("input", "output_exists", "refusing to overwrite existing outputs " + ", ".join(repr(p) for p in existing)
           + ": pass --overwrite to replace them, or choose another -o path", hint=hint, outputs=facts)


def _remember_output(cmd: Sequence[str]) -> None:
    output = cmd[-1]
    if output == "-" or output.startswith("pipe:") or output.startswith("-"):
        return
    _remember_identity(output)
    report_committed(output)


def _checked_key(path: str) -> str:
    """The place a check is about: `path`'s directory resolved, its last component as named, so a
    symlink created at an absent target since the check is still that target (#480 review)."""
    full = os.path.abspath(path)
    return os.path.join(os.path.realpath(os.path.dirname(full)), os.path.basename(full))


def _parent(path: str) -> str:
    return os.path.realpath(os.path.dirname(os.path.abspath(path)))


def _checked_state(path: str) -> "Optional[Tuple[Optional[Dict[str, int]], bool]]":
    """What is at `path` now: (owned_identity, is a symlink), or None when nothing is there."""
    if not os.path.lexists(path):
        return None
    return (owned_identity(path), os.path.islink(path))


def _record_checked(path: str, state: Any) -> None:
    """Record what a check (or this run's own write) found at `path`, with the directory the path
    resolved to then, under the resolved place and under the path as named: a directory symlink
    switched since is then found by the name and refused, not looked up as a place never checked."""
    entry = (_parent(path), state)
    key = _checked_key(path)
    STATE.checked[key] = entry
    STATE.checked[os.path.abspath(path)] = entry
    # the same file reached by another spelling of its path (a write through the resolved name
    # after a check through a link) is the same record: a later replace through either matches
    # -- only a record made in the same directory: one whose link has been switched since keeps
    # what it saw, so the replace through it is still refused
    for named in [k for k in STATE.checked if k != key]:
        try:
            if _checked_key(named) == key and STATE.checked[named][0] == entry[0]:
                STATE.checked[named] = entry
        except OSError:
            pass


def _remember_identity(path: str) -> None:
    """Count `path` as this run's own and record the identity this run left it with, which a
    later replace of it compares (refuse_changed_output)."""
    try:
        real = os.path.realpath(path)
        STATE.written.add(real)
    except OSError:
        return
    _record_checked(path, _checked_state(path))


def refuse_changed_output(path: str, cleanup: "Optional[Callable[[], None]]" = None) -> None:
    """Refuse to replace `path` when it is no longer the file its output check decided about.

    refuse_existing_outputs() decides before the encode whether an existing target may be
    replaced (--overwrite, this run's own file, batch.py's own delivery) and records the
    target's identity (owned_identity(), None when absent); _remember_identity() records it again
    when this run writes it. Called under the output's lock just before the replace: a file
    another process put there meanwhile -- a different file at an existing target, or one at a
    target that was absent -- is refused (`kind: input`, `reason: output_exists`) and `cleanup`
    removes the new output's temp, unless --overwrite gave consent to replace whatever is at the
    path (as batch.py's deliver() does). A path with no recorded check is left alone."""
    if STATE.overwrite or not path or path == "-" or path.startswith("pipe:") or path.startswith("-"):
        return
    try:
        key, named, real = _checked_key(path), os.path.abspath(path), os.path.realpath(path)
        # the name first: a resolved place another path also reached says nothing about this one
        recorded = STATE.checked.get(named) or STATE.checked.get(key)
        if recorded is None:
            return
        (parent_then, expected), parent_now, now = recorded, _parent(path), _checked_state(path)
    except OSError:
        return
    if now == expected and parent_now == parent_then:
        return
    if cleanup:
        cleanup()
    if parent_now != parent_then:
        why = (f"is now in another directory ({parent_now!r}, checked in {parent_then!r}): a directory "
               "link on its path was changed during the run")
    elif expected is None:
        why = "did not exist when the run checked it and another process created it during the run"
    elif now is None:
        why = "was removed or replaced by something that is not a regular file during the run"
    else:
        why = "changed during the run (another process wrote or replaced it after the output check)"
    refuse("input", "output_exists",
           f"refusing to replace {path!r}: it {why}; the new output was not put there. Pass --overwrite to "
           "replace it anyway, or choose another -o path",
           hint="pass --overwrite, or choose another -o path",
           outputs=[{"path": path, "resolved": real, "changed_during_run": True,
                     "expected": expected, "found": now}])


def _remove_quietly(path: Optional[str]) -> None:
    if path:
        try:
            os.remove(path)
        except OSError:
            pass


def write_sidecar(path: str, text: str, encoding: str = "utf-8") -> None:
    """Write `text` to a side file a tool writes itself (an EDL, SRT, chapter list, project, report)
    as an output is replaced (#696): under the path's output lock, after refuse_changed_output(), so
    a file another process created or edited there during the run is refused (`kind: input`,
    `reason: output_exists`) unless --overwrite. An existing target is written in place, keeping
    its inode, mode, links and any symlink it is; a failed write can leave it cut short. A new one is
    written to a hidden sibling and installed with os.link(), which refuses a file that appeared
    meanwhile, so a failed write leaves nothing. The identity this run left -- read after the
    text is on disk -- is recorded, so the same run may write the file again (#743 review)."""
    with _OutputLock(path):
        refuse_changed_output(path)
        if os.path.exists(path):
            with open(path, "w", encoding=encoding) as fh:
                fh.write(text)
        else:
            tmp = sibling_temp(path, "side")
            try:
                with open(tmp, "x", encoding=encoding) as fh:
                    fh.write(text)
                try:
                    os.link(tmp, path)
                except FileExistsError:
                    refuse_changed_output(path)  # recorded absent: refused as output_exists
                    os.replace(tmp, path)  # only under --overwrite, or a path with no recorded check
                except OSError:  # a file system without hard links
                    if os.path.lexists(path):
                        refuse_changed_output(path)
                    os.replace(tmp, path)
            finally:
                _remove_quietly(tmp)
    _remember_identity(path)
    report_committed(path)


def replace_checked(tmp: str, final: str) -> None:
    """os.replace(tmp, final) for a file a tool writes itself (a time map, a normalised export):
    under `final`'s output lock, after refuse_changed_output(), which removes `tmp` when it
    refuses."""
    replace_checked_together([(tmp, final)])


def replace_checked_together(pairs: "Sequence[Tuple[str, str]]") -> None:
    """Replace each (tmp, final) only once every final has passed refuse_changed_output(), all
    under their output locks: files that belong together (a fill and its key). A file already at a
    final is moved aside first and put back if a later replace fails, so a failed pair leaves
    what was there. Every tmp is removed on a refusal, a refused lock or a failed replace (#480
    review)."""
    def cleanup() -> None:
        for tmp, _final in pairs:
            _remove_quietly(tmp)
    aside: List[Tuple[str, Optional[str]]] = []  # (final, where its earlier file went, or None)
    try:
        with contextlib.ExitStack() as stack:
            for final in sorted({final for _tmp, final in pairs}):
                stack.enter_context(_OutputLock(final))
            for _tmp, final in pairs:
                refuse_changed_output(final, cleanup)
            try:
                for tmp, final in pairs:
                    kept = None
                    if len(pairs) > 1 and os.path.lexists(final):
                        d, base = os.path.split(final)
                        stem, ext = os.path.splitext(base)
                        kept = reserve_sibling(d, stem, ext, "keep")
                        os.replace(final, kept)
                    try:
                        os.replace(tmp, final)
                    except BaseException:
                        if kept:
                            os.replace(kept, final)
                        raise
                    aside.append((final, kept))  # replaced: undone below if a later one fails
            except BaseException:
                for final, kept in reversed(aside):
                    if kept:
                        try:
                            os.replace(kept, final)
                        except OSError:
                            pass
                    elif os.path.exists(final):
                        _remove_quietly(final)
                raise
            for _final, kept in aside:
                _remove_quietly(kept)
    except BaseException:
        cleanup()
        raise


# set only by batch.py for the steps it runs: the path of a JSON file {"replaceable": {real path:
# owned_identity()}, "report": directory}. "replaceable" is every file that batch process
# delivered (a --watch loop's earlier passes) as it left it; a step replaces one of those without
# --overwrite while it is still that file, and nothing else. Each process that passes the output
# check writes <report>/<pid>.json: {"targets": the paths it was allowed to write, "committed":
# {real path: owned_identity()} taken when each of them was written (report_committed), so batch
# learns the side files (an .srt beside the video) it delivered as they were when written, not as
# they are when the item ends -- an edit made while a later step ran is not adopted.
OWNED_ENV = "_FFMPEG_SKILL_OWNED"
_OWNED_CACHE: Dict[str, Dict[str, Any]] = {}
_OWNED_TARGETS: Dict[str, List[str]] = {}
_OWNED_COMMITTED: Dict[str, Dict[str, Dict[str, int]]] = {}


def owned_identity(path: str) -> "Optional[Dict[str, int]]":
    """{size, mtime_ns, ino, dev} of a regular file: what tells the file batch.py delivered from
    one put at the same path since (a replacement with the same size and mtime is a new inode).
    None when the path is not a regular file."""
    try:
        st = os.stat(path)
    except OSError:
        return None
    if not os.path.isfile(path):
        return None
    return {"size": st.st_size, "mtime_ns": st.st_mtime_ns, "ino": st.st_ino, "dev": st.st_dev}


def _owned_config(config: Optional[str] = None) -> Dict[str, Any]:
    config = config if config is not None else os.environ.get(OWNED_ENV, "")
    if not config:
        return {}
    if config not in _OWNED_CACHE:
        try:
            with open(config, encoding="utf-8") as fh:
                doc = json.load(fh)
        except (OSError, ValueError):
            doc = {}
        _OWNED_CACHE[config] = doc if isinstance(doc, dict) else {}
    return _OWNED_CACHE[config]


def owned_replaceable(path: str, config: Optional[str] = None) -> bool:
    """Whether `path` is a file the batch.py process running this step delivered, still with the
    identity it had then (checked now, at the output check, not when the step was planned)."""
    replaceable = _owned_config(config).get("replaceable")
    if not isinstance(replaceable, dict):
        return False
    try:
        real = os.path.realpath(path)
    except OSError:
        return False
    expected = replaceable.get(real)
    return isinstance(expected, dict) and owned_identity(real) == expected


def report_owned_targets(paths: Sequence[Optional[str]], config: Optional[str] = None) -> None:
    """Under batch.py: record paths this process passed the output check for, in the report
    directory its config names. Nothing outside batch.py; a report that cannot be written only
    means the next pass refuses that file as someone else's."""
    config = config if config is not None else os.environ.get(OWNED_ENV, "")
    report = _owned_config(config).get("report")
    if not isinstance(report, str) or not report:
        return
    targets = _OWNED_TARGETS.setdefault(config, [])
    for p in paths:
        if p:
            try:
                real = os.path.realpath(p)
            except OSError:
                continue
            if real not in targets:
                targets.append(real)
    _write_owned_report(config, report)


def _write_owned_report(config: str, report: str) -> None:
    doc = {"targets": _OWNED_TARGETS.get(config, []), "committed": _OWNED_COMMITTED.get(config, {})}
    try:
        with open(os.path.join(report, f"{os.getpid()}.json"), "w", encoding="utf-8") as fh:
            json.dump(doc, fh)
    except OSError:
        pass


def report_committed(path: Optional[str], config: Optional[str] = None) -> None:
    """Under batch.py: record the identity `path` has right now, just after this process wrote it,
    if it passed this process's output check. What batch later lets a step replace is that file
    as it was written; one edited afterwards no longer matches and is refused."""
    config = config if config is not None else os.environ.get(OWNED_ENV, "")
    report = _owned_config(config).get("report")
    if not path or not isinstance(report, str) or not report:
        return
    try:
        real = os.path.realpath(path)
    except OSError:
        return
    if real not in _OWNED_TARGETS.get(config, []):
        return
    ident = owned_identity(real)
    if ident:
        _OWNED_COMMITTED.setdefault(config, {})[real] = ident
        _write_owned_report(config, report)


def remember_written(*paths: Optional[str]) -> None:
    """Count files a child tool of this run wrote (render.py's stages, batch.py's steps) as this
    run's own, as run() counts its ffmpeg outputs: a later stage that replaces one is not refused
    as replacing someone else's file (#415)."""
    for path in paths:
        if path and os.path.isfile(path):
            _remember_identity(path)
            report_committed(path)


def _timed_out(cmd: Sequence[str], seconds: float) -> "None":
    _cleanup_partial_output(cmd)
    if _is_ffmpeg(cmd) or seconds < PROBE_TIMEOUT:
        advice = "Raise --timeout (or FFMPEG_SKILL_TIMEOUT) if the job is genuinely that long, or check the input for a stall"
    else:
        # a probe's own ceiling, which a higher --timeout does not raise: a read this long is a stall (#415)
        advice = (f"A probe is limited to {PROBE_TIMEOUT:g} s whatever --timeout says, so this is a stall, not a long "
                  "job: check that the input is readable (a network share, a file still being written)")
    die(f"{os.path.basename(cmd[0])} exceeded the {seconds:g} s time limit and was killed; {kept_clause()}. {advice}",
        code=124, kind="timeout", **_kept_fields())


def _stage_existing_output(cmd: Sequence[str]) -> Tuple[List[str], Optional[str], Optional[str]]:
    """When the output path already holds someone's file, run ffmpeg against a hidden sibling
    temp path and move it over the original only on success.

    ffmpeg's -y truncates the output the moment it opens it, and *when* it opens it depends on
    the version: 6.1+ initialises the filter graph first (a bad LUT fails before the file is
    touched), 5.x opens the output during option parsing, before any filter runs, so the same
    bad LUT leaves a 0-byte file where the deliverable was. No amount of post-failure cleanup
    can undo that; the only way to keep an existing file safe across a failed run is for ffmpeg
    never to write to it. Same directory, same extension (the muxer is chosen by it), hidden
    name, so nothing else changes for the encoder. Returns (command to execute, final path,
    temp path); (cmd, None, None) when no staging is needed."""
    output = cmd[-1]
    if output == "-" or output.startswith("pipe:") or output.startswith("-"):
        return list(cmd), None, None
    try:
        if not os.path.isfile(output) or os.path.realpath(output) in STATE.written:
            return list(cmd), None, None
    except OSError:
        return list(cmd), None, None
    d, base = os.path.split(output)
    stem, ext = os.path.splitext(base)
    tmp = reserve_sibling(d, stem, ext)
    return list(cmd[:-1]) + [tmp], output, tmp


def _reserve(d: str, stem: str, ext: str, tag: str) -> "Tuple[str, Optional[int]]":
    """(path, open descriptor) of a hidden sibling created exclusively; (path, None) when the
    directory refuses the create (the write that follows then fails there)."""
    flags = os.O_CREAT | os.O_EXCL | os.O_WRONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    n = 1
    while True:
        path = os.path.join(d, f".{stem}.ffskill-" + (f"{tag}-" if tag else "") + f"{os.getpid()}"
                            + (f"-{n}" if n > 1 else "") + ext)
        try:
            return path, os.open(path, flags, 0o666)
        except FileExistsError:
            n += 1
        except OSError:
            return path, None


def reserve_sibling(d: str, stem: str, ext: str, tag: str = "") -> str:
    """Create the hidden sibling `.<stem>.ffskill-<pid><ext>` (or `...-<pid>-<n><ext>` when that
    name is taken) exclusively, and return its path, for ffmpeg to write with -y. O_EXCL never
    opens an existing entry, a symlink included, so a name planted in the output directory
    beforehand is never written through. What it cannot stop is someone who may delete files in
    that directory replacing this one between the create and ffmpeg's open: not possible in a
    sticky shared directory (/tmp), nor in one only the caller can write. A copy this process makes
    itself goes through copy_to_sibling(), which writes the descriptor it created."""
    path, fd = _reserve(d, stem, ext, tag)
    if fd is None:
        # fail closed: a name that was not created exclusively is never handed to ffmpeg
        refuse("input", "output_dir_not_writable", f"cannot create a temporary file in {d or '.'!r}",
               output=os.path.join(d, stem + ext), directory=d or ".")
    os.close(fd)
    return path


def copy_to_sibling(src: str, dst: str) -> str:
    """Copy `src` into a hidden sibling of `dst` created exclusively, through the descriptor that
    created it (never by reopening the name), and return the sibling's path for os.replace()."""
    import shutil
    d, base = os.path.split(dst)
    stem, ext = os.path.splitext(base)
    path, fd = _reserve(d, stem, ext, "")
    if fd is None:
        raise OSError(f"cannot create a temporary file beside {dst}")
    try:
        fout = os.fdopen(fd, "wb")
    except BaseException:
        os.close(fd)
        try:
            os.remove(path)
        except OSError:
            pass
        raise
    try:
        with fout, open(src, "rb") as fin:
            shutil.copyfileobj(fin, fout, 1 << 20)
    except BaseException:
        try:
            os.remove(path)
        except OSError:
            pass
        raise
    return path


HW_ENV = "FFMPEG_SKILL_HW"
# set only by render.py/batch.py --hw/--no-hw for the stages they run: "the outer command chose
# explicitly", so a child resolves $FFMPEG_SKILL_HW as a flag (export.py included), not a default
HW_FORCED_ENV = "_FFMPEG_SKILL_HW_EXPLICIT"


def add_hw_orchestrator_args(ap: "argparse.ArgumentParser") -> None:
    """--hw / --no-hw on a tool that runs other tools (render.py, batch.py) and encodes nothing itself."""
    _add_hw_flags(ap, "run every stage's encode on the GPU (VideoToolbox on Apple Silicon, NVENC off macOS), the final delivery export included ("
                      "falls back to the CPU, reported, where it cannot apply). Without it, $FFMPEG_SKILL_HW=1 still "
                      "puts the intermediate stages on the GPU and leaves the delivery export on the CPU",
                  "every stage on the CPU encoders, whatever $FFMPEG_SKILL_HW says")
    ap.set_defaults(_hw_orchestrator=True)


def env_hw() -> bool:
    """$FFMPEG_SKILL_HW asks for this machine's GPU encoder by default (1/true/yes/on); anything else is off."""
    return os.environ.get(HW_ENV, "").strip().lower() in ("1", "true", "yes", "on")


def hw_platform_reason() -> Optional[str]:
    """None when this machine can take a VideoToolbox constant-quality encode, else why not.
    `-q:v` on VideoToolbox is Apple-Silicon-only in FFmpeg: an Intel Mac lists the encoders but
    rejects the quality setting, so the machine check is macOS AND Apple Silicon hardware."""
    if platform.system() != "Darwin":
        return "VideoToolbox is macOS-only"
    if not apple_silicon():
        return "VideoToolbox constant-quality encoding needs Apple Silicon"
    return None


_APPLE_SILICON: Optional[bool] = None


def apple_silicon() -> bool:
    """Whether this Mac's hardware is Apple Silicon -- not this interpreter's architecture: an
    x86_64 Python under Rosetta reports platform.machine() "x86_64" on an M-series Mac, where
    `sysctl -n hw.optional.arm64` still reads 1 (an Intel Mac has no such key). What decides -q:v
    is the ffmpeg binary's own build; an x86_64 ffmpeg there refuses it, and run() re-encodes that
    job on the CPU with ffmpeg's line in the note. Read once."""
    global _APPLE_SILICON
    if _APPLE_SILICON is None:
        _APPLE_SILICON = platform.machine() == "arm64"
        if not _APPLE_SILICON and platform.system() == "Darwin":
            try:
                out = subprocess.run([safe_which("sysctl") or "/usr/sbin/sysctl", "-n", "hw.optional.arm64"],
                                     stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8",
                                     errors="replace", timeout=10).stdout
                _APPLE_SILICON = out.strip() == "1"
            except (OSError, subprocess.SubprocessError):
                _APPLE_SILICON = False
    return _APPLE_SILICON


# What FFmpeg prints when a VideoToolbox encoder cannot take a job, read from the sources of 5.1,
# 6.0, 6.1, 7.0, 7.1, 8.0 and master (fftools/ffmpeg*.c, libavcodec/videotoolboxenc.c):
#  - the CLI's encoder-open failure, "Error while opening encoder", on every version. From 6.0 the
#    line carries the output stream's log context, which names the encoder ("[vost#0:0/
#    h264_videotoolbox @ 0x...]", from 8.0 followed by "[enc:h264_videotoolbox @ 0x...]"). 5.1
#    prints "Error initializing output stream 0:0 -- Error while opening encoder for output stream
#    #0:0 ...", which names no encoder, so there it counts only beside an error line the
#    VideoToolbox encoder logged in its own context;
#  - the encoder's own session failures, logged in its codec context ("[h264_videotoolbox @
#    0x...]"): "cannot create compression session", "cannot prepare encoder", "cannot encode
#    frame", "Error encoding frame". Each of them fails the encode. Matched without case and
#    without the "Error: " prefix, which master drops ("Cannot create compression session").
# Deliberately not counted, so the job is not run twice and the GPU is not blamed:
#  - "Could not open encoder before EOF" (7.0+). It names the encoder, but it follows a filter
#    graph that failed before the first frame -- a missing font, a bad filter argument -- so the
#    encoder never got as far as opening;
#  - the encoder's ERROR-level lines that do not fail the encode ("Error setting profile/level
#    property ... Output will be encoded using a supported profile/level combination", the
#    frames_before/frames_after/entropy/realtime/pixel-aspect properties), which a job that fails
#    for another reason (a full disk: "Error submitting a packet to the muxer") can still carry.
# NVENC (#694, Har150n's patch) is read the same way: its open failure names h264_nvenc/hevc_nvenc, and
# its own context says why ("Cannot load libcuda.so.1", "Driver does not support the required nvenc
# API version", "OpenEncodeSessionEx failed", "No capable devices found"): a build lists it on a
# machine whose driver or GPU then refuses every job.
_VT_ENCODER_RE = re.compile(r"(?:h264|hevc|prores)_videotoolbox|(?:h264|hevc)_nvenc")
_VT_OWN_CONTEXT_RE = re.compile(r"\[(?:(?:h264|hevc|prores)_videotoolbox|(?:h264|hevc)_nvenc) @ [^\]]*\]")
_VT_SESSION_RE = re.compile(r"create compression session|prepare encoder|encode frame|encoding frame|nvenc API version|"
                            r"OpenEncodeSessionEx failed|No capable devices found|Cannot load libcuda", re.I)
# the encoder's own ERROR-level lines that do not fail the encode (listed above)
_VT_NONFATAL_RE = re.compile(r"profile/level|entropy|frames_before|frames_after|realtime|pixel aspect|aspect ratio", re.I)
_STREAM_CONTEXT_RE = re.compile(r"\[[a-z]ost#\d+:\d+")
_ENCODER_OPEN_FAILED = "Error while opening encoder"


def videotoolbox_failure(stderr: str) -> Optional[str]:
    """The stderr line that shows a VideoToolbox encoder refused the job (could not open, or its
    compression session failed), with the log contexts' pointers dropped; None when the failure
    is something else. Only such a failure is retried on the CPU (see the notes above)."""
    lines = [ln.strip() for ln in (stderr or "").splitlines() if ln.strip()]
    own = [ln for ln in lines if _VT_OWN_CONTEXT_RE.search(ln)]
    # the lines that can explain a refusal: not the non-fatal property errors, which a job that
    # failed elsewhere (5.1: an audio encoder that could not open) still carries
    fatal = [ln for ln in own if not _VT_NONFATAL_RE.search(ln)]
    found = next((ln for ln in own if _VT_SESSION_RE.search(ln)), None)
    if found is None:
        for ln in lines:
            if _ENCODER_OPEN_FAILED not in ln:
                continue
            if _VT_ENCODER_RE.search(ln):            # 6.0+: the line names the encoder that failed to open
                found = fatal[-1] if fatal else ln
                break
            if fatal and not _STREAM_CONTEXT_RE.search(ln):  # 5.1: no encoder named; the encoder's own error line is
                found = fatal[-1]
                break
    return re.sub(r" @ 0x[0-9a-fA-F]+", "", found)[:200] if found else None


def _hw_fallback(cmd: List[str], ctx: "Context") -> Optional[List[str]]:
    """`cmd` with every VideoToolbox encoder line this process built swapped back to the CPU line
    it replaced, or None when it has none -- for run() when the GPU refused an encode."""
    out, changed = list(cmd), False
    for vt, cpu in ctx.hw_swaps:
        n = len(vt)
        for i in range(len(out) - n + 1):
            if out[i:i + n] == vt:
                out[i:i + n] = cpu
                changed = True
                break
    return out if changed else None


def _record_media_write(ctx: Context, cmd: Sequence[str], output: str) -> None:
    """Record evidence from a successful FFmpeg write, separately from the printable plan."""
    if output == "-" or output.startswith("pipe:"):
        return
    identity = owned_identity(output)
    if not identity:
        return
    options = shape_of(cmd).output_opts
    codecs = [(arg, value) for arg, value in zip(options, options[1:])
              if re.fullmatch(r"-(?:(?:c|codec)(?::\S+)?|[vasdt]codec)", arg)]
    if any(arg in ("-c", "-codec") for arg, _ in codecs) and all(value == "copy" for _, value in codecs):
        ctx._stream_copy_outputs[_checked_key(output)] = identity
    else:
        # A later concat/remux may copy an intermediate that this run encoded.
        ctx._encoded_media = True


def stream_copy_output(ctx: Context, output: str) -> bool:
    """Conservatively prove stream copy for the current file using this runner's write records."""
    identity = ctx._stream_copy_outputs.get(_checked_key(output))
    return bool(identity and not ctx._encoded_media and not ctx.stage_verification
                and owned_identity(output) == identity)


# FFmpeg 9.1's AAC encoder never returns on some mono sound with its new default coder (`nmr`)
# and with `twoloop`, the default until 9.0 (a retimed track led by silence, at 160k and 192k;
# #659). `fast` ended on every case measured, so from 9.1 on every AAC track names it; a command
# that names a coder keeps it. `version` is for the test: the build on PATH otherwise.
def pin_aac_coder(cmd: Sequence[str], version: "Optional[Tuple[int, int]]" = None) -> List[str]:
    return [x for i, a in enumerate(cmd) for x in ([a, "-aac_coder", "fast"] if a == "aac" and i and "-aac_coder" not in cmd and (version or ffmpeg_version()) >= (9, 1) and re.fullmatch(r"-(c|codec):a(:\d+)?|-acodec", cmd[i - 1]) else [a])]


def record_planned(cmd: Sequence[str]) -> None:
    """A dry run's command a tool cannot hand to run() (its output folder is not made): recorded with
    the input rewrites run() applies (-protocol_whitelist, ./-names), not as the tool spelled it."""
    STATE.commands.append(_cmdline(guard_input_names(cmd)))


def run(cmd: Sequence[str], *, quiet: bool = False, check: bool = True, ctx: "Optional[Context]" = None) -> subprocess.CompletedProcess:
    """Run a command, echoing it to stderr unless quiet. Exits on failure when check=True.

    ffmpeg invocations are recorded in STATE.commands (for --json), skipped under --dry-run
    (a fake successful CompletedProcess is returned so scripts can keep planning), and run
    with a progress readout under --progress. ffprobe and other tools always run. An output
    path that already exists is written through a temp file and replaced only on success
    (see _stage_existing_output), so a failed run never costs the caller the file that was there.

    `ctx` is the optional per-request Context; omitted, the commands and flags are read from the
    process-global STATE.
    """
    ctx = ctx or STATE
    is_ffmpeg = _is_ffmpeg(cmd)
    _refuse_url_media(cmd)  # check the caller's formats before the runner adds input options
    cmd = guard_input_names(cmd)  # before it is checked, recorded or run
    if is_ffmpeg:
        # an encoder line that converts a BT.601 source to the BT.709 it is tagged with carries
        # that conversion as a -vf; it joins the tool's own graph here, before anything records
        # or runs the command (color.py imports this module, hence the late import)
        from _common.color import fold_bt709_matrix
        cmd = _stage_command(pin_aac_coder(fold_bt709_matrix(cmd)), ctx)
        _check_no_overwrite_input(cmd)
        _check_output_path(cmd)
        _check_output_extension(cmd)
        _check_container_codecs(cmd)
        _check_picture_into_audio_extension(cmd)
        _check_build_components(cmd)
        _check_existing_output(cmd)
        _note_interlaced_sources(cmd, ctx)
        ctx.commands.append(_cmdline(cmd))
    if not quiet:
        info(("[dry-run] $ " if ctx.dry_run and is_ffmpeg else "$ ") + _cmdline(cmd), ctx=ctx)
    if ctx.dry_run and is_ffmpeg:
        return subprocess.CompletedProcess(list(cmd), 0, "", "")
    if is_ffmpeg:
        flush_drawtext_textfiles(cmd)
    with _OutputLock(cmd[-1] if is_ffmpeg else "-"):
        if is_ffmpeg:
            # a file put at the output since the check above is not ours to stage over
            refuse_changed_output(cmd[-1])
        exec_cmd, final, tmp = _stage_existing_output(cmd) if is_ffmpeg else (list(cmd), None, None)
        def even_retry(proc: subprocess.CompletedProcess, ran: List[str]) -> "Tuple[subprocess.CompletedProcess, List[str]]":
            """An attempt that failed on odd dimensions, run again with an even scale: after the
            first attempt, and after a GPU->CPU retry (VideoToolbox may refuse an odd-sized job
            for another reason before x264 ever reports the size)."""
            if proc.returncode == 0 or not is_ffmpeg:
                return proc, ran
            retry = _odd_dimension_retry(ran, proc.stderr or "")
            if retry is not None:
                # recorded, not only said: the output's frame is a pixel narrower or shorter than
                # the source's, which a caller comparing sizes has to be able to read
                record_fallback("source has odd dimensions; scaling to even before encoding (yuv420p needs it)",
                                "odd_dimensions_scaled_even", ctx=ctx, output=cmd[-1], scale=EVEN_SCALE)
                ctx.commands[-1] = _cmdline(retry[:-1] + [cmd[-1]])
                return _execute(retry, ctx), retry
            if _ODD_FRAME_RE.search(proc.stderr or ""):
                die("the source has odd dimensions (width or height not divisible by 2) and this tool's filter graph "
                    "cannot pad them itself; make them even first, e.g. fit.py --width/--height, then retry",
                    kind="input")
            return proc, ran

        # `tried` is the last command run: the CPU fallback swaps its encoder line in
        proc, tried = even_retry(_execute(exec_cmd, ctx), exec_cmd)
        retried = False
        if proc.returncode != 0 and is_ffmpeg and ctx.hw_swaps:
            cpu_cmd = _hw_fallback(tried, ctx)
            if cpu_cmd is not None:
                # Only a failure VideoToolbox itself reported is retried on the CPU: a bad filter
                # graph, a missing font or a full disk would fail the same way twice and be
                # reported as the GPU's fault (videotoolbox_failure() has the strings and why).
                # A failure that is not one stays a failure of this command: with check=True,
                # _fail() names it; with check=False the caller's own retry decides (a success
                # after that must not carry a note about it).
                why = videotoolbox_failure(proc.stderr or "")
                if why is not None:
                    reason = f"{gpu_family(video_encoder_of(tried)) or 'VideoToolbox'} refused the encode: {why}"
                    # said before the retry, without a claim about its outcome: a retry that never
                    # returns (a timeout exits from inside _execute) leaves this line, which is true
                    _set_refusal_note(ctx, reason, "; retrying on the CPU encoder")
                    info(reason + "; retrying on the CPU encoder")
                    ctx.commands[-1] = _cmdline(cpu_cmd[:-1] + [cmd[-1]])
                    if not quiet:
                        # echoed like the first attempt, so a caller that reads the "$ " lines
                        # (render.py's stages) records the command that really ran
                        info("$ " + ctx.commands[-1], ctx=ctx)
                    proc, tried = even_retry(_execute(cpu_cmd, ctx), cpu_cmd)
                    retried = True
                    # the outcome replaces the line above: a failure document must not claim a
                    # re-encode that did not happen, and hw.fallback is the same claim as a flag
                    ok = proc.returncode == 0
                    _set_refusal_note(ctx, reason, "; re-encoded on the CPU" if ok else "; the CPU retry failed too")
                    ctx.hw_fallback = ctx.hw_fallback or ok
        if proc.returncode != 0 and check:
            _fail(tried, proc.returncode, proc.stderr or "", ctx=ctx, retried=retried)
        if final and tmp:
            if proc.returncode == 0:
                # still under the lock: the target the check let this run replace, not a file
                # another process put there during the encode
                refuse_changed_output(final, lambda: _cleanup_partial_output(exec_cmd))
                try:
                    os.replace(tmp, final)
                except OSError as e:
                    _cleanup_partial_output(exec_cmd)
                    die(f"could not replace {final} with the new output: {e}", kind="output")
                _remember_output(cmd)
            else:
                _cleanup_partial_output(exec_cmd)
        if is_ffmpeg and proc.returncode == 0:
            _record_media_write(ctx, tried, cmd[-1])
    return proc


def _set_refusal_note(ctx: "Context", reason: str, outcome: str) -> None:
    """One note per refusal: the latest outcome for `reason` replaces any earlier line for it, so a
    job of many encodes names it once, and a process that ran an earlier job with the same refusal
    does not keep that job's outcome beside this one."""
    ctx.hw_notes[:] = [n for n in ctx.hw_notes if not n.startswith(reason)]
    ctx.hw_notes.append(reason + outcome)


# A filter graph longer than this is handed to ffmpeg in a file (A138). Linux refuses any single
# argument over 128 KiB (MAX_ARG_STRLEN) and Windows a whole command line over 32767 characters, and
# a graph grows with the items it is built from: scenes.py --sheet's select expression is ~56
# characters a scene, so ~2,340 scenes raised OSError E2BIG before ffmpeg ran, with a traceback and
# no JSON. A graph under the limit is passed as it always was.
LONG_FILTER_CHARS = 8000 if os.name == "nt" else 100_000
_FILTER_OPTION_RE = re.compile(r"^-(?:filter_complex|lavfi|vf|af|filter(?::[^\s]+)?)$")


def _filter_file_option(option: str) -> str:
    """The option that reads `option`'s value from a file: `-/OPTION` from FFmpeg 7.0, which
    deprecated the `_script` spellings, and `-filter_complex_script` / `-filter_script[:spec]`
    before it (6.x, the oldest CI runs)."""
    complex_graph = option in ("-filter_complex", "-lavfi")
    spec = {"-vf": ":v", "-af": ":a"}.get(option, option[len("-filter"):] if option.startswith("-filter:") else "")
    if ffmpeg_version() >= (7, 0):
        return "-/filter_complex" if complex_graph else "-/filter" + spec
    return "-filter_complex_script" if complex_graph else "-filter_script" + spec


@contextlib.contextmanager
def long_filters_in_files(cmd: Sequence[str]) -> "Any":
    """`cmd` with every filter graph longer than LONG_FILTER_CHARS moved into a temp file read by
    ffmpeg's file form of the same option; the files are removed when the block ends. The command a
    run records and prints is the caller's own, with the graph inline."""
    import tempfile
    out = list(cmd)
    made: List[str] = []
    try:
        if _is_ffmpeg(out):
            for i in range(1, len(out) - 1):
                if _FILTER_OPTION_RE.match(out[i]) and len(out[i + 1]) > LONG_FILTER_CHARS:
                    fd, path = tempfile.mkstemp(prefix="ffmpeg-skill-graph-", suffix=".txt")
                    made.append(path)
                    with os.fdopen(fd, "w", encoding="utf-8") as fh:
                        fh.write(out[i + 1])
                    out[i], out[i + 1] = _filter_file_option(out[i]), path
        yield out
    finally:
        for path in made:
            with contextlib.suppress(OSError):
                os.remove(path)


def _execute(exec_cmd: List[str], ctx: "Optional[Context]" = None) -> subprocess.CompletedProcess:
    """One attempt; incomplete input stops before retries or output promotion."""
    with long_filters_in_files(exec_cmd) as cmd:
        if STATE.progress and _is_ffmpeg(cmd) and cmd[-1] != "-":
            proc = _run_with_progress(cmd)
        else:
            proc = _run_captured(cmd)
        if _is_ffmpeg(cmd):
            marker = next((line for line in (proc.stderr or "").splitlines() if INCOMPLETE_INPUT.search(line)), None)
            if marker and not any(a == "-err_detect" and b == "ignore_err" for a, b in zip(cmd, cmd[1:])):
                _cleanup_partial_output(cmd)
                _fail(cmd, proc.returncode, f"inputs: {', '.join(shape_of(cmd).inputs)}\n{marker[:500]}", ctx=ctx, diagnostic=INCOMPLETE_INPUT.search(marker).group(0))
            if proc.returncode:
                _cleanup_partial_output(cmd)
            else:
                _remember_output(cmd)
        return proc


def run_analysis(cmd: Sequence[str], *, check: bool = True, text: bool = True, record: bool = False,
                 timeout_is_fatal: bool = True) -> subprocess.CompletedProcess:
    """Run an ffmpeg *measurement* (scene scores, crop rectangles, decoded PCM, signal stats,
    silence detection, loudness, stabilisation pass 1): output to `-f null`, a pipe or a temp
    file, no deliverable written. These are not run() calls -- they run under --dry-run too,
    since a plan built on a fake measurement is not a plan (silence.py used to report "0
    silences" and loudness.py a made-up -20 LUFS under --dry-run) -- but they get the same
    wall-clock limit as any other ffmpeg invocation and, with check=True, the same `kind: ffmpeg`
    failure instead of an exit-0 "0 scenes found" over a file ffmpeg could not read. record=True
    lists the command in the --json `commands` like run() does. With
    timeout_is_fatal=False, raise TimeoutExpired so advisory callers can report a missing measurement."""
    _refuse_url_media(cmd)
    cmd = guard_input_names(cmd)
    if record:
        STATE.commands.append(_cmdline(cmd))
    limit = _limit_for(cmd)
    try:
        # #234: decode as UTF-8, never as the machine's locale code page -- ffmpeg echoes the
        # input filename on stderr, and loudness/check parse the loudnorm JSON out of it. The
        # encoding kwargs are rejected with text=False, so they are only passed for text mode.
        text_kw = {"encoding": "utf-8", "errors": "replace"} if text else {}
        with long_filters_in_files(cmd) as exec_cmd:
            proc = subprocess.run(exec_cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=text, **text_kw, timeout=limit)
    except subprocess.TimeoutExpired:
        if not timeout_is_fatal:
            raise
        _timed_out(cmd, limit or 0)
    if check and proc.returncode != 0:
        err = proc.stderr if text else proc.stderr.decode(errors="replace")
        _fail(cmd, proc.returncode, err)
    return proc


def path_denied(path: Any) -> bool:
    """True when `path` cannot be looked at or read for lack of permission: a directory on the
    way to it that the user may not search (os.stat fails with EACCES, which os.path.exists()
    reports as "not there"), or a file that is there and may not be read. False for a path that
    is simply absent (#558: both were reported as "not found")."""
    try:
        os.stat(path)
    except PermissionError:
        return True
    except (OSError, ValueError):
        return False
    return not os.path.isdir(path) and not os.access(path, os.R_OK)


def absent_word(path: Any) -> str:
    """"permission denied" or "not found", for the message about a file that could not be opened."""
    return "permission denied" if path_denied(path) else "not found"


def refuse_denied_input(path: Any, what: str = "input") -> None:
    """Refuse a file the user may not reach or read as what it is (`input_permission_denied`),
    for a real run and a dry run alike. Nothing for any other path, an absent one included."""
    if path_denied(path):
        refuse("input", "input_permission_denied", f"{what} cannot be read: permission denied: {path}",
               hint="the file, or a directory on the way to it, is not readable by the user this runs as: "
                    "change its permissions or copy it somewhere readable",
               path=str(path))


def dry_run_input_pending(path: str) -> bool:
    """True when a measurement cannot run because its input does not exist yet under --dry-run:
    in a render.py/batch.py plan each stage's input is the previous stage's output, which a dry
    run never wrote. The measurement is then skipped rather than failing the plan, and the skip is
    recorded (`diagnostics.skipped`, `measurement_input_pending`, once per path) beside its stderr
    line; on a real file the measurement runs even under --dry-run."""
    if STATE.dry_run and not os.path.exists(path):
        record_skip(f"[dry-run] {path} does not exist yet (an earlier dry-run stage would write it); measurement skipped",
                    "measurement_input_pending", path=path)
        return True
    return False


def child_limit(per_call: Optional[float] = None) -> Optional[float]:
    """Wall-clock ceiling for running one sibling script as a subprocess (render/batch/report
    stages, the MCP server's dispatch). A tool runs a handful of ffmpeg/ffprobe calls, each
    under its own --timeout, so the outer ceiling is a multiple of that plus a margin: it never
    fires first on a healthy run, and it is the only thing that ends a child hung for a reason
    that is not ffmpeg (a stuck import, a wedged pipe). None when the per-call limit is 0."""
    limit = STATE.timeout if per_call is None else per_call
    if not limit or limit != limit or limit > MAX_TIMEOUT:
        # 0 is "no limit". A per-call value no run can wait for (nan, inf, 1e300 from an MCP
        # `timeout`) has no ceiling either: the child refuses that --timeout itself, at once, and
        # communicate(timeout=4e300) would raise OverflowError with the child already running
        return None
    return limit * 4 + 60


# How long a sibling script past its outer ceiling gets to stop on SIGTERM before it is killed:
# its handler waits up to 5 s for each ffmpeg it runs (stop_children()), then removes the partial
# output and exits with its failure document.
STOP_GRACE = 15.0


def _taskkill() -> Optional[str]:
    """Windows' own taskkill.exe, by its full path under %SystemRoot% (never a `taskkill` found on
    PATH), or None when it is not there."""
    root = os.environ.get("SystemRoot") or os.environ.get("windir") or r"C:\Windows"
    path = os.path.join(root, "System32", "taskkill.exe")
    return path if os.path.isfile(path) else None


TREE_KILL_TIMEOUT = 30.0


def terminate_tree(child: subprocess.Popen, windows: Optional[bool] = None) -> bool:
    """Ask a sibling script to stop, so that its ffmpeg stops too (review of #530).

    POSIX: SIGTERM to the script; its handler stops its ffmpeg (up to 5 s each), removes the
    partial output and releases the output lock, then exits. Returns True.

    Windows: terminate() is TerminateProcess on the script alone, no handler runs, and its ffmpeg
    would keep encoding with the lock and the partial output in place. The whole tree is killed
    with taskkill /T /F and this returns once taskkill has (True when it says it did). Without
    taskkill, or when it fails or does not finish in TREE_KILL_TIMEOUT, the script alone is
    killed and this returns False: its ffmpeg may outlive it."""
    if windows is None:
        windows = os.name == "nt"
    if child.poll() is not None:
        return True
    if not windows:
        try:
            child.terminate()
        except OSError:
            pass
        return True
    exe = _taskkill()
    if exe:
        try:
            done = subprocess.run([exe, "/T", "/F", "/PID", str(child.pid)], stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL, timeout=TREE_KILL_TIMEOUT)
            if done.returncode == 0:
                return True
        except (OSError, subprocess.TimeoutExpired):
            pass
        if child.poll() is not None:
            return True  # taskkill failed because the tree was already gone
    try:
        child.kill()
    except OSError:
        pass
    return False


def _stop_child(child: subprocess.Popen, communicate: bool = True) -> "Tuple[bool, str]":
    """Stop a sibling script with terminate_tree(): on POSIX SIGTERM, then SIGKILL if it has not
    exited within STOP_GRACE; on Windows its whole tree at once (taskkill /T /F). Returns
    (stopped, stderr): stopped is True when it exited on the SIGTERM, which a sibling script
    handles by removing its partial output and its output lock, and False when it had to be
    killed (always on Windows, where no handler runs). communicate=False waits without reading the
    pipes (stop_children(), whose caller is already reading them or exiting)."""
    def wait(timeout: Optional[float] = None) -> str:
        if communicate:
            return child.communicate(timeout=timeout)[1] or ""
        child.wait(timeout=timeout)
        return ""
    if os.name != "nt":
        try:
            terminate_tree(child, windows=False)
            return True, wait(STOP_GRACE)
        except subprocess.TimeoutExpired:
            pass
        except OSError:
            return False, wait()
        try:
            child.kill()
        except OSError:
            pass
        return False, wait()
    terminate_tree(child, windows=True)
    return False, wait()


def _capture_tool_progress(child: subprocess.Popen, limit: Optional[float],
                           report: Callable[[str], None]) -> Tuple[str, str, Optional[bool]]:
    """Drain both pipes while the tool runs. Only tagged progress is sent to the caller."""
    import threading

    out, err = [], []
    assert child.stdout is not None and child.stderr is not None

    def stdout_reader() -> None:
        out.append(child.stdout.read())

    def stderr_reader() -> None:
        for line in child.stderr:
            if line.startswith(_PROGRESS_PREFIX):
                try:
                    report(line[len(_PROGRESS_PREFIX):].strip())
                except OSError:
                    # A closed transport must not leave the child's stderr pipe undrained.
                    pass
            else:
                err.append(line)

    readers = [threading.Thread(target=reader, daemon=True) for reader in (stdout_reader, stderr_reader)]
    for reader in readers:
        reader.start()
    stopped = None
    try:
        child.wait(timeout=limit)
    except subprocess.TimeoutExpired:
        stopped, _ = _stop_child(child, communicate=False)
    for reader in readers:
        reader.join()
    child.stdout.close()
    child.stderr.close()
    return "".join(out), "".join(err), stopped


def _relay_progress(message: str) -> None:
    sys.stderr.write(_PROGRESS_PREFIX + message + "\n")
    sys.stderr.flush()


def run_tool(argv: Sequence[str], *, per_call: Optional[float] = None,
             env: Optional[Dict[str, str]] = None,
             on_start: "Optional[Callable[[subprocess.Popen], None]]" = None,
             on_progress: "Optional[Callable[[str], None]]" = None) -> subprocess.CompletedProcess:
    """Run a sibling script (`argv[0]` is the script path) under child_limit(). On overrun the
    child is stopped (_stop_child()) and a CompletedProcess is returned whose stdout is this skill's own failure
    document (kind timeout, exit 124), so callers that parse the child's --json see a timeout
    exactly as they would from the child itself. `env` replaces the inherited environment.
    `on_start(child)` is called once the child is running (the MCP server keeps it to stop a call
    the client cancels). Tagged progress is streamed to `on_progress` or relayed to the MCP
    process through a parent tool such as render.py."""
    limit = child_limit(per_call)
    # its own stdin, never ours: under the MCP server ours is the client's JSON-RPC pipe, and on
    # Windows a Python child that inherited it did not finish exiting while the client held it open,
    # so the answer to tools/call was written only when the client hung up (#664)
    with _signals_held():  # watched before a stop is handled: an unwatched one ran on, writing (#465)
        child = subprocess.Popen([sys.executable] + list(argv), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", env=env)
        _watch(child, [])  # a sibling script removes its own partial output; there is none of ours to clean
    if on_start is not None:
        on_start(child)
    report = on_progress
    if report is None and (os.environ if env is None else env).get(MCP_PROGRESS_ENV) == "1":
        report = _relay_progress
    try:
        if report is None:
            out, err = child.communicate(timeout=limit)
            stopped_cleanly = None
        else:
            out, err, stopped_cleanly = _capture_tool_progress(child, limit, report)
    except subprocess.TimeoutExpired:
        stopped_cleanly, err = _stop_child(child)
    finally:
        _unwatch(child)
    if stopped_cleanly is None:
        return subprocess.CompletedProcess(child.args, child.returncode, out, err)
    # Keep the same failure document and SIGTERM cleanup as the non-streaming path (A183).
    name = os.path.basename(str(argv[0]))
    msg = (f"{name} did not finish within {limit:g} s (4x the per-ffmpeg --timeout plus 60 s) and was "
           + ("stopped" if stopped_cleanly else "killed"))
    doc = {"status": "failed", "exit_code": 124,
           "error": {"kind": "timeout", "message": msg, "code": ERROR_CODE["timeout"], "retryable": ERROR_RETRYABLE},
           "commands": []}
    return subprocess.CompletedProcess(list(argv), 124, json.dumps(doc), err + f"\nerror: {msg}\n")


def option_args(flag: str, value: Any) -> List[str]:
    """One option and its value for a sibling tool's argparse, as [flag, value] -- or as the single
    token `flag=value` when the value starts with '-'. argparse reads a separate token that starts
    with '-' (and is not a negative number) as the next option, so overlay text "-50%" was refused
    as "expected one argument" and a value like "--plan=x" became an option of its own. The joined
    form is read as the value whatever it holds. `flag` must be a long option: `-o=x` is not."""
    text = str(value)
    if text.startswith("-"):
        if not flag.startswith("--"):
            raise ValueError(f"option_args: {flag!r} is not a long option")
        return [f"{flag}={text}"]
    return [flag, text]


def child_args() -> List[str]:
    """The shared flags a tool that runs sibling scripts (render.py, batch.py) forwards to them,
    so one `--timeout`/`--overwrite`/`--fast`/`--dry-run` on the outer command governs every
    stage. Before 1.4.3 only --fast and --dry-run were forwarded; a --timeout given to render.py
    stopped at render.py."""
    args: List[str] = []
    if STATE.fast:
        args.append("--fast")
    if STATE.dry_run:
        args.append("--dry-run")
    if STATE.overwrite:
        args.append("--overwrite")
    args += ["--timeout", f"{STATE.timeout:g}"]
    return args


def _has_non_av_streams(cmd: Sequence[str]) -> bool:
    """Whether the command's first input has a subtitle or data stream (True when it cannot be
    told: the retry then runs as before)."""
    src = next(iter(shape_of(cmd).inputs), None)
    if not src or not os.path.isfile(src):
        return True
    try:
        out = _ffprobe("-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", *input_format_args(src), file_arg(src)).stdout
    except (OSError, subprocess.TimeoutExpired):
        return True
    kinds = {ln.strip() for ln in out.splitlines() if ln.strip()}
    return not kinds or bool(kinds & {"subtitle", "data", "attachment"})


def ffmpeg_failure_extra(stderr: str) -> Dict[str, Any]:
    """The die() keywords that carry the cause ffmpeg named in `stderr` -- a missing encoder or
    filter, a full disk, an unreadable input -- as `hint` and the error's `reason`/`details`, or {}
    when it named none (#402): a tool that composes its own failure message (cut.py's re-encode, a
    measurement pass) reports the cause as run()'s own failures do. Used as
    `die(msg, kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr))`, through the caller's own die."""
    cls = classify_ffmpeg_failure(stderr or "")
    return {"hint": cls[1], "error_extra": {"reason": cls[0], "details": cls[2]}} if cls else {}




MATROSKA_EXT = frozenset({".mkv", ".mka", ".mks"})


def carried_stream_maps(src: Optional[str], output: str, *, chapters: bool = True, attachments: bool = True) -> List[str]:
    """What a command that keeps a source's subtitle/data streams (`-map 0:s? -map 0:d?`, or
    `-map 0`) adds so the written file carries what the source does, and nothing it does not:

    - `-map -0:N` for an MP4/MOV chapter track. FFmpeg reads the QuickTime chapter text track as a
      data stream (codec tag `text`) and its muxer writes a new one from the chapters it is given;
      the copied one was written as a `gpmd` data track holding the old titles, so
      `metadata.py --clear-chapters` left them behind and every pass added a track (A173).
    - `-map 0:t? -c:t copy` into Matroska: a subtitle track's fonts are attachments, which no
      `-map 0:s?`/`0:d?` selects, so every tool that kept the subtitles dropped the fonts they are
      drawn with (A256). Other containers hold no attachments; source_carry reports them dropped.

    Nothing when the source cannot be read here (the command then runs as before)."""
    if not src or not os.path.isfile(src):
        return []
    try:
        out = _ffprobe("-v", "error", "-show_entries", "stream=index,codec_type,codec_tag_string:chapter=id", "-of", "json", *input_format_args(src), file_arg(src)).stdout
        doc = json.loads(out or "{}")
    except (OSError, subprocess.TimeoutExpired, ValueError):
        return []
    streams = doc.get("streams") or []
    maps: List[str] = []
    if chapters and doc.get("chapters"):
        for s in streams:
            if s.get("codec_type") == "data" and str(s.get("codec_tag_string") or "").lower() == "text":
                maps += ["-map", f"-0:{s.get('index')}"]
    if attachments and os.path.splitext(output)[1].lower() in MATROSKA_EXT and any(s.get("codec_type") == "attachment" for s in streams):
        maps += ["-map", "0:t?", "-c:t", "copy"]
    return maps


def fail_if_classified(proc: subprocess.CompletedProcess) -> None:
    """Stop with a failed attempt's own error when ffmpeg named a cause a second encode would hit
    the same way (a full disk, a missing encoder or filter, an unreadable input): the rule
    run_keeping_subtitles() follows since #389, for every copy-then-re-encode or keep-then-drop
    fallback (#415). Returns when the failure is unclassified, so the caller's retry runs."""
    if proc.returncode != 0 and classify_ffmpeg_failure(proc.stderr or ""):
        _fail(proc.args, proc.returncode, proc.stderr or "")


# eia_608 (a QuickTime c608 caption track) decodes to text, so it converts like one (ffmpeg 6.1)
TEXT_SUBTITLES = frozenset({"mov_text", "subrip", "srt", "ass", "ssa", "webvtt", "text", "eia_608"})
MP4_FAMILY = frozenset({"mp4", "m4v", "mov"})


def subtitle_codec_for(codec: str, out_ext: str) -> str:
    """The -c:s for one source subtitle stream going into a container with extension `out_ext`
    (no dot): copy when the container holds it as it is, else the container's own text format --
    mov_text in MPEG-4, srt in Matroska for a mov_text track, webvtt in WebM. A bitmap track is
    returned as copy; subtitle_container_holds() says whether that copy can work."""
    out_ext = out_ext.lstrip(".").lower()
    if out_ext == "mov" and codec == "eia_608":
        return "copy"  # QuickTime holds a c608 track as it is; .mp4 has no tag for it
    if out_ext in MP4_FAMILY and codec in TEXT_SUBTITLES and codec != "mov_text":
        return "mov_text"
    if out_ext == "mkv" and codec == "mov_text":
        return "srt"
    if out_ext == "webm" and codec in TEXT_SUBTITLES and codec != "webvtt":
        return "webvtt"
    return "copy"


def subtitle_container_holds(codec: str, out_ext: str) -> bool:
    """Whether a subtitle stream of `codec` can be written to an `out_ext` container at all,
    converted by subtitle_codec_for() where it must be: Matroska takes any, MPEG-4 a text track or
    DVD bitmaps, WebM only text (as WebVTT)."""
    out_ext = out_ext.lstrip(".").lower()
    if out_ext in MP4_FAMILY:
        return codec in TEXT_SUBTITLES or codec == "dvd_subtitle"
    if out_ext == "webm":
        return codec in TEXT_SUBTITLES
    return True


def default_selection_maps(meta: Optional[Dict[str, Any]], dst: str) -> List[str]:
    """The -map arguments for a re-encode that would otherwise rely on ffmpeg's default stream
    selection: none for a file with one picture and one sound (the default picks those, and a
    subtitle stream the container can hold, as it always did), and with several, the picture
    and sound probe() describes plus the first subtitle stream when `dst`'s container can hold it
    -- what the default would have carried, without its largest-picture / most-channels choice
    (A258, #484 review)."""
    from _common.probe import probed_maps, several_av_streams  # probe imports this module
    if not several_av_streams(meta):
        return []
    maps = probed_maps(meta)
    subs = (meta or {}).get("subtitle_stream_details") or []
    codec, ext = (subs[0].get("codec") or "") if subs else "", os.path.splitext(dst)[1]
    if subs and subtitle_container_holds(codec, ext):
        # with its own -c:s: the default subtitle encoder does not exist for every container
        # (none for MP4 in FFmpeg 6.1) and is a text encoder that cannot take a bitmap track
        maps += ["-map", "0:s:0", "-c:s", subtitle_codec_for(codec, ext)]
    return maps


def subtitle_codec_args(src: Optional[str], output: str) -> List[str]:
    """`-c:s` for a command that maps every subtitle stream of `src` (`-map 0:s?`) into `output`:
    copy, and for each text track in a format the container does not take as it is the container's
    own (subtitle_codec_for: mov_text in MP4/MOV, SubRip in Matroska for mov_text, WebVTT in WebM),
    as export.py and a crop of several tracks convert it. A plain copy of SubRip into MP4 failed,
    and the retry dropped the track (#520). Copy alone when the source cannot be read here."""
    args = ["-c:s", "copy"]
    if not src or not os.path.isfile(src):
        return args
    try:
        out = _ffprobe("-v", "error", "-select_streams", "s", "-show_entries", "stream=codec_name", "-of", "csv=p=0", *input_format_args(src), file_arg(src)).stdout
    except (OSError, subprocess.TimeoutExpired):
        return args
    ext = os.path.splitext(output)[1]
    for n, codec in enumerate(ln.strip() for ln in (out or "").splitlines() if ln.strip()):
        conv = subtitle_codec_for(codec, ext)
        if conv != "copy":
            args += [f"-c:s:{n}", conv]
    return args


def _non_av_kinds(src: Optional[str]) -> Optional[Dict[str, int]]:
    """How many subtitle and data streams `src` holds ({"subtitle": n, "data": n}); None when it
    cannot be told (not a file here, or ffprobe failed), so the caller runs as for a source that
    has both."""
    if not src or not os.path.isfile(src):
        return None
    try:
        proc = _ffprobe("-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", *input_format_args(src), file_arg(src))
    except (OSError, subprocess.TimeoutExpired):
        return None
    kinds = [ln.strip().strip(",") for ln in (proc.stdout or "").splitlines() if ln.strip()]
    if proc.returncode != 0 or not kinds:
        return None
    return {"subtitle": kinds.count("subtitle"), "data": kinds.count("data")}


def run_keeping_subtitles(cmd: List[str], output: str, relabel_timecode: bool = False) -> bool:
    """Run an ffmpeg command that already maps its video/audio, trying first to also keep the
    subtitle and data streams the source has (`-map 0:s?`/`0:d?` are no-ops when there are
    none): a text track converted to the container's own format where it needs it
    (subtitle_codec_args), everything else stream-copied. `cmd` is the full argv *without* the
    output path.

    A stream the container refuses fails that attempt, and the tool never touched it, so the
    command is run again without it rather than failed. The rungs are export.py's
    (_run_keeping_non_av): subtitles and data, then the subtitles alone, then neither. A refused
    data stream (a timecode track into Matroska, and on FFmpeg 6.1.1 a copied tmcd track into
    MP4) so no longer costs the subtitles beside it (#539); the last rung is left for a track no
    conversion fits (a bitmap track in MPEG-4). A rung is tried only when the source has what it
    drops, so a source with one kind of stream is encoded twice at most, as before.

    Returns True when a subtitle or data stream of the source is not in the output: always after
    the last rung, and after the data-only rung unless the written file holds as many data
    streams as the source (the MOV/MP4 muxer writes a timecode track of its own from the picture's
    timecode tag, so the track that could not be copied is there all the same; read back, as
    export.py does).

    Each retry is recorded with the failed attempt's error (`diagnostics.fallbacks`,
    `non_av_streams_dropped`, `dropped`: the stream types that retry leaves out): the caller's
    `dropped_non_av_streams` says that streams went, the record says which and why, which is the
    only way to tell a container that cannot hold them from an attempt that failed for another
    reason and happened to succeed the next time.

    `relabel_timecode`: the command writes its own start timecode (timeline.output_timecode_args),
    so a source's tmcd data track is not copied -- its label, at the source's rate, would win over
    the new one; the MOV/MP4 muxer builds the track again from the label."""
    # a command that writes its own label (a -metadata:s:v:0 timecode=...) relabels whoever built it
    relabel_timecode = relabel_timecode or any(a.startswith("timecode=") for a in cmd)
    skip_tmcd = ["-map", "-0:d:m:timecode"] if relabel_timecode else []
    src = next(iter(shape_of(cmd).inputs), None)
    sub_args = ["-map", "0:s?"] + carried_stream_maps(src, output, chapters=False) + subtitle_codec_args(src, output)
    data_args = ["-map", "0:d?"] + skip_tmcd + carried_stream_maps(src, output, attachments=False) + ["-c:d", "copy"]
    first = run(cmd + sub_args + data_args + [output], check=False)
    if first.returncode == 0:
        return False
    if classify_ffmpeg_failure(first.stderr or "") or not _has_non_av_streams(cmd):
        # a full disk, a missing encoder or an unreadable input fails the second encode the same
        # way: report the first failure rather than run the whole encode again and blame streams
        # the source may not even have
        _fail(first.args, first.returncode, first.stderr or "")
    kinds = _non_av_kinds(src)
    both = kinds is None or (kinds["subtitle"] > 0 and kinds["data"] > 0)
    attempt = first
    if both:
        _record_non_av_retry(attempt, output, ["data"])
        attempt = run(cmd + sub_args + [output], check=False)
        if attempt.returncode == 0:
            if STATE.dry_run or kinds is None:
                return True
            written = _non_av_kinds(output)
            return written is None or written["data"] < kinds["data"]
        fail_if_classified(attempt)
    _record_non_av_retry(attempt, output, [k for k in ("subtitle", "data") if kinds is None or kinds[k]] or ["subtitle", "data"])
    run(cmd + [output])
    return True


def _record_non_av_retry(attempt: subprocess.CompletedProcess, output: str, going: List[str]) -> None:
    """The `non_av_streams_dropped` fallback of one failed rung of run_keeping_subtitles():
    `going` is what the next attempt leaves out."""
    error = " | ".join([ln.strip() for ln in (attempt.stderr or "").splitlines() if ln.strip()][-3:])[-500:]
    record_fallback(f"the {' and '.join(going)} stream(s) could not be written into {os.path.basename(output)} "
                    f"({error or 'ffmpeg exit ' + str(attempt.returncode)}); encoding again without them",
                    "non_av_streams_dropped", output=output, returncode=attempt.returncode, error=error, dropped=list(going))


def _limit_for(cmd: Sequence[str]) -> Optional[float]:
    """The wall-clock ceiling for this command: ffprobe (and other read-only probes) get a short
    one, PROBE_TIMEOUT or --timeout when that is lower (as _read_ff_list() does: a caller's
    --timeout 2 bounds every child, #415), ffmpeg the configured one; None means unlimited."""
    if not _is_ffmpeg(cmd):
        return min(PROBE_TIMEOUT, STATE.timeout) if STATE.timeout else None
    return STATE.timeout or None


def _die_with_parent() -> None:
    """Linux: have the kernel SIGKILL this child when the tool that started it dies, even by
    SIGKILL (which no handler can catch). Without it a tool killed by an agent's time limit left
    ffmpeg running orphaned, writing the output under its final name after the caller had been
    told the run failed. macOS and Windows have no equivalent; SIGTERM/SIGINT are handled there
    as everywhere (`kind: interrupted`, the child stopped)."""
    try:
        import ctypes
        ctypes.CDLL("libc.so.6", use_errno=True).prctl(1, 9)  # PR_SET_PDEATHSIG, SIGKILL
    except Exception:  # noqa: BLE001 - best effort; a child without it is what every other OS gets
        pass


def child_kwargs() -> Dict[str, Any]:
    """Extra Popen arguments for an ffmpeg/ffprobe child (see _die_with_parent)."""
    # no child reads this process's stdin: under the MCP server that is the client's JSON-RPC pipe (#664)
    return dict({"preexec_fn": _die_with_parent} if sys.platform.startswith("linux") else {}, stdin=subprocess.DEVNULL)


def _run_captured(cmd: List[str]) -> subprocess.CompletedProcess:
    """Plain run with stdout/stderr captured."""
    limit = _limit_for(cmd)
    with _signals_held():  # watched before a stop is handled (#465)
        child = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace",
                                 **child_kwargs())
        _watch(child, cmd)
    try:
        out, err = child.communicate(timeout=limit)
    except subprocess.TimeoutExpired:
        child.kill()
        child.communicate()
        _unwatch(child)
        _timed_out(cmd, limit or 0)
    finally:
        _unwatch(child)
    return subprocess.CompletedProcess(list(cmd), child.returncode, out, err)


def _progress_line(done: float, total: float, elapsed: float) -> str:
    if total > 0:
        pct = min(99.9, done / total * 100)
        eta = (elapsed / pct * (100 - pct)) if pct > 0.5 else 0
        return f"\r  {pct:5.1f}%  {done:7.1f}s / {total:.1f}s  ETA {eta:4.0f}s"
    return f"\r  {done:7.1f}s encoded"


def _run_with_progress(cmd: List[str]) -> subprocess.CompletedProcess:
    """Run ffmpeg with -progress on a pipe and print percent/ETA to stderr.

    The time limit is checked on a clock, not per progress line: a deadlocked ffmpeg (the very
    case --timeout exists for) prints nothing, so a loop that only looked at the deadline when a
    line arrived waited on it forever. Reader threads drain both pipes; the main loop wakes at
    least twice a second to compare the clock against the limit."""
    import queue
    import threading
    import time
    total = STATE.duration_hint or 0.0
    full = cmd[:1] + ["-progress", "pipe:1", "-nostats"] + cmd[1:]
    t0 = time.time()
    limit = _limit_for(cmd)
    with _signals_held():  # watched before a stop is handled (#465)
        proc = subprocess.Popen(full, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace",
                                **child_kwargs())
        _watch(proc, cmd)
    assert proc.stdout is not None and proc.stderr is not None
    lines: "queue.Queue[Optional[str]]" = queue.Queue()
    err_chunks: List[str] = []

    def pump_out() -> None:
        for line in proc.stdout:  # type: ignore[union-attr]
            lines.put(line)
        lines.put(None)

    def pump_err() -> None:
        err_chunks.append(proc.stderr.read())  # type: ignore[union-attr]

    threading.Thread(target=pump_out, daemon=True).start()
    err_thread = threading.Thread(target=pump_err, daemon=True)
    err_thread.start()
    last = ""
    mcp_progress = os.environ.get(MCP_PROGRESS_ENV) == "1"

    def clear_line() -> None:
        if last and not mcp_progress:
            sys.stderr.write("\r" + " " * len(last) + "\r")

    def timed_out() -> None:
        proc.kill()
        proc.wait()
        clear_line()
        _timed_out(cmd, limit or 0)

    while True:
        remaining = (limit - (time.time() - t0)) if limit else None
        if remaining is not None and remaining <= 0:
            timed_out()
        try:
            line = lines.get(timeout=min(0.5, remaining) if remaining is not None else 0.5)
        except queue.Empty:
            continue
        if line is None:
            break
        if line.startswith("out_time_us=") or line.startswith("out_time_ms="):
            try:
                done = int(line.split("=")[1]) / 1_000_000
            except ValueError:
                continue
            msg = _progress_line(done, total, time.time() - t0)
            if msg != last:
                if mcp_progress:
                    message = msg.strip() if total > 0 else f"{max(0.0, done):.1f}s processed"
                    _relay_progress(message)
                else:
                    sys.stderr.write(msg)
                    sys.stderr.flush()
                last = msg
    try:
        proc.wait(timeout=(max(5.0, limit - (time.time() - t0)) if limit else None))
    except subprocess.TimeoutExpired:
        timed_out()
    _unwatch(proc)
    err_thread.join()
    err = "".join(err_chunks)
    clear_line()
    return subprocess.CompletedProcess(full, proc.returncode, "", err)


def shell_quote(s: str) -> str:
    """One argument as a POSIX shell word, so a printed command can be pasted and run again.
    Anything outside a known-safe set is single-quoted: the old deny-list left a backtick, `!`, a
    leading `#` or `~` and non-ASCII bare, and a shell ran `x`id`.mp4`'s backtick as a command
    and dropped `#tag.mp4` (and everything after it) as a comment."""
    if s and _SHELL_SAFE.fullmatch(s):
        return s
    return "'" + s.replace("'", "'\\''") + "'"


_SHELL_SAFE = re.compile(r"[A-Za-z0-9_@%+=:,./-]+")


def ffmpeg_base(overwrite: bool = True) -> List[str]:
    cmd = [require_tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-nostdin"]
    cmd.append("-y" if overwrite else "-n")
    return cmd


def place_output(src: str, dst: str, move: bool = False) -> None:
    """Deliver an already-rendered file to `dst` under the same rules as an ffmpeg output:
    the path is checked, the output's lock is held (as run() holds it for an ffmpeg write), an
    existing file is only replaced through a sibling temp so a failed copy never costs the
    caller what was there, and the result is remembered as ours. render.py's final
    `copyfile()` used to bypass all of them.

    `move`: `src` is a temp file the caller wrote next to `dst` (sibling_temp), renamed into place
    with os.replace() under the lock instead of copied -- a checked `cut.py --segments` join was
    copied whole, about 2 s for 240 MB. A rename that fails (another filesystem) falls back to
    the copy."""
    cmd = ["ffmpeg", dst]
    _check_output_path(cmd)
    _check_existing_output(cmd)
    d, base = os.path.split(dst)
    stem, ext = os.path.splitext(base)
    with _OutputLock(dst):
        copied = stream_copy_output(STATE, src)
        # under the lock: the target the check above decided about, not one put there since
        # (`src` is the caller's to remove, as on every other refusal)
        refuse_changed_output(dst)
        if move:
            try:
                os.replace(src, dst)
                _remember_output(cmd)
                if copied and (identity := owned_identity(dst)):
                    STATE._stream_copy_outputs[_checked_key(dst)] = identity
                return
            except OSError:
                pass
        tmp = None
        try:
            tmp = copy_to_sibling(src, dst)
            refuse_changed_output(dst, lambda: _remove_quietly(tmp))
            os.replace(tmp, dst)
        except OSError as e:
            if tmp:
                try:
                    os.remove(tmp)
                except OSError:
                    pass
            die(f"could not place {dst}: {e}", kind="output")
        _remember_output(cmd)
        if copied and (identity := owned_identity(dst)):
            STATE._stream_copy_outputs[_checked_key(dst)] = identity


# extensions ffmpeg can open through the image2 demuxer, the only one that expands `%d` in a name
# and the only one that has a `pattern_type` option (gif, avif, mp4... reject it: "Option
# pattern_type not found")
_IMAGE2_EXT = (".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".dpx", ".exr", ".tga",
               ".ppm", ".pgm", ".pbm", ".pam", ".sgi", ".jp2", ".j2k", ".xbm", ".xpm", ".pcx", ".qoi")


def still_input_args(path: str) -> List[str]:
    """`-f image2 -pattern_type none` for a still with an image extension whose path has a `%` in
    it (#408): image2 otherwise reads `logo%d.png` as a numbered sequence and opens `logo1.png`, a
    file the run's guards and fingerprints never looked at. The demuxer is named because FFmpeg
    chooses image2 by itself only for a name it reads as a pattern: `a%20b.png` and `50%.png` are
    opened by png_pipe (jpeg_pipe, ...), which has no `pattern_type` and failed with "Option
    pattern_type not found" (#558; measured on 6.1.1 for every extension above that it writes).
    Forced, image2 takes the codec from the extension and reads the one file of that name. Empty
    for every other path, a video or a GIF with a `%` in its name included: their demuxers never
    expand it and reject the option."""
    p = str(path)
    if "%" in p and os.path.splitext(p)[1].lower() in _IMAGE2_EXT:
        return ["-f", "image2", "-pattern_type", "none"]
    return []


def file_arg(path: Any) -> str:
    """`path` as an argument a command line reads as a file: a relative name starting with a
    dash is written `./name` (#558). ffprobe, whose input is a bare argument, read `-report` and
    `-dash.mp4` as options ("You have to specify one input file", and a log file written beside
    the caller). The name itself is unchanged everywhere else (documents, messages, guards)."""
    p = str(path)
    return "./" + p if p.startswith("-") and p != "-" else p


def guard_input_names(cmd: Sequence[str]) -> List[str]:
    """`cmd` with every input named so that ffmpeg and ffprobe read it as that one file: an input
    whose name starts with a dash is written `./name` (file_arg(): each `-i` value of an ffmpeg
    command, and the last argument of an ffprobe one when a file of that name exists, which tells
    it from an option), then guard_input_formats(). run() and run_analysis() apply it to every
    command, and so do the frame readers and stream checks that start their own process."""
    cmd = [str(a) for a in cmd]
    base = os.path.basename(cmd[0]) if cmd else ""
    if base.startswith("ffprobe"):
        if len(cmd) > 1 and cmd[-1].startswith("-") and cmd[-1] != "-" and os.path.lexists(cmd[-1]):
            cmd[-1] = file_arg(cmd[-1])
    elif base.startswith("ffmpeg"):
        for i in range(1, len(cmd) - 1):
            if cmd[i] == "-i":
                cmd[i + 1] = file_arg(cmd[i + 1])
    return guard_input_protocols(guard_input_formats(cmd))


# The protocols an input, and every file its demuxer opens (a concat list's entries, an image
# sequence's frames), may go through (#572). FFmpeg's own default for a local file is
# file,crypto,data; the skill's commands need file alone (measured over the test suites).
PROTOCOL_WHITELIST = "file"


def guard_input_protocols(cmd: Sequence[str]) -> List[str]:
    """`cmd` with `-protocol_whitelist PROTOCOL_WHITELIST` first among each input's options (or a
    value the caller gave replaced): for each `-i` of an ffmpeg or ffprobe command, and for the
    last argument of an ffprobe command without `-i` when that argument is its input. A second guard
    behind _refuse_url_media() and _refuse_playlist(), for a URL a demuxer finds inside a file."""
    cmd = [str(a) for a in cmd]
    base = os.path.basename(cmd[0]) if cmd else ""
    if not base.startswith(("ffmpeg", "ffprobe")):
        return cmd
    if base.startswith("ffprobe") and "-i" not in cmd[1:-1]:
        at = {len(cmd) - 1} if len(cmd) > 1 and not cmd[-1].startswith("-") else set()
    else:
        at = {i for i in range(1, len(cmd) - 1) if cmd[i] == "-i"}
    lead = 1  # after the global flags ffmpeg_base() and the probes start with, which stay first
    while lead < len(cmd) - 1 and (cmd[lead] in ("-hide_banner", "-nostdin", "-y", "-n") or cmd[lead] in ("-v", "-loglevel") and lead + 1 not in at):
        lead += 2 if cmd[lead] in ("-v", "-loglevel") else 1
    out: List[str] = cmd[:lead]
    since = lead  # where the current input's options start in `out`; the list goes first among them
    for i, a in enumerate(cmd[lead:], start=lead):
        if i in at:
            opts = out[since:]
            if "-protocol_whitelist" in opts[:-1]:
                out[since + opts.index("-protocol_whitelist") + 1] = PROTOCOL_WHITELIST
            else:
                out[since:since] = ["-protocol_whitelist", PROTOCOL_WHITELIST]
        out.append(a)
        if i - 1 in at or (i in at and a != "-i"):
            since = len(out)
    return out


def riff_wave_args(path: str) -> List[str]:
    """Select WAV from its RIFF/WAVE header (#518). FFmpeg 9.0.2 can otherwise
    mistake ordinary PCM for MPEG-TS."""
    if looks_like_url(path) or not os.path.isfile(path):
        return []
    try:
        with open(path, "rb") as fh:
            head = fh.read(12)
    except OSError:
        return []
    return ["-f", "wav"] if head[:4] == b"RIFF" and head[8:12] == b"WAVE" else []


def input_format_args(path: str) -> List[str]:
    return riff_wave_args(path) or still_input_args(path)


def guard_input_formats(cmd: Sequence[str]) -> List[str]:
    """Use literal still paths and RIFF/WAVE headers for implicit inputs.

    FFmpeg input options belong to each `-i`. The ffprobe calls without `-i`
    put the input path last. Keep any explicitly selected input format.
    """
    cmd = [str(a) for a in cmd]
    base = os.path.basename(cmd[0]) if cmd else ""
    if base.startswith("ffprobe") and "-i" not in cmd[1:-1]:
        if "-pattern_type" not in cmd[:-1] and "-f" not in cmd[:-1]:
            return cmd[:-1] + input_format_args(cmd[-1]) + cmd[-1:]
        return cmd
    if not base.startswith(("ffmpeg", "ffprobe")):
        return cmd
    out: List[str] = []
    since = 0  # where the current input's options start in `out`
    i = 0
    while i < len(cmd):
        a = cmd[i]
        if a == "-i" and i + 1 < len(cmd):
            opts = out[since:]
            if "-pattern_type" not in opts and "-f" not in opts:
                out += input_format_args(cmd[i + 1])
            out += [a, cmd[i + 1]]
            since = len(out)
            i += 2
            continue
        out.append(a)
        i += 1
    return out


def sibling_temp(dst: str, tag: str) -> str:
    """A hidden path next to `dst`, with its extension (the muxer is chosen by it), for a file
    place_output(..., move=True) renames into place: same directory, so the rename never
    crosses a filesystem."""
    d, base = os.path.split(dst)
    stem, ext = os.path.splitext(base)
    path = os.path.join(d, f".{stem}.ffskill-{tag}-{os.getpid()}{ext}")
    n = 1
    while os.path.lexists(path):  # a leftover of an earlier run with this pid: not ours to replace
        n += 1
        path = os.path.join(d, f".{stem}.ffskill-{tag}-{os.getpid()}-{n}{ext}")
    return path


_DRAWTEXT_TMPDIR: "Optional[str]" = None


_DRAWTEXT_PENDING: "Dict[str, str]" = {}


def _drawtext_tmpdir(create: bool = True) -> str:
    """The private, per-run directory drawn-text files live in.

    tempfile.mkdtemp() creates it 0700 under a name nobody can guess, which is the whole point:
    the 1.15.0 shape (a fixed, world-writable `/tmp/ffmpeg-skill-text` entered with
    makedirs(exist_ok=True) and content-addressed filenames) let any other user on the machine
    pre-create the directory or plant a symlink at a predictable name, and handed the second
    user of a shared box a PermissionError out of filter construction instead of a `kind: input`
    refusal. The directory is removed when the process ends, whether it succeeded or failed.
    """
    global _DRAWTEXT_TMPDIR
    import tempfile
    if _DRAWTEXT_TMPDIR and os.path.isdir(_DRAWTEXT_TMPDIR):
        return _DRAWTEXT_TMPDIR
    if not create:
        # --dry-run names the path it WOULD use and creates nothing (a dry run writes nothing).
        return os.path.join(tempfile.gettempdir(), "ffmpeg-skill-text-%d" % os.getpid())
    if stage_spec().get("recipe") and stage_spec().get("output"):
        # a planned stage's text is read by the one-pass export after this process ends: it goes in
        # render.py's work directory (private, removed by render), not a directory removed at exit
        _DRAWTEXT_TMPDIR = os.path.join(os.path.dirname(os.path.abspath(stage_spec()["output"])), "drawtext")
        os.makedirs(_DRAWTEXT_TMPDIR, exist_ok=True)
        return _DRAWTEXT_TMPDIR
    import atexit
    _DRAWTEXT_TMPDIR = tempfile.mkdtemp(prefix="ffmpeg-skill-text-")
    atexit.register(shutil.rmtree, _DRAWTEXT_TMPDIR, True)
    return _DRAWTEXT_TMPDIR


def declare_time_map(how: str) -> None:
    """A tool that changes the output's length says how its time-bearing items follow: "mapped"
    (with_mapped_chapters did it) or why FFmpeg's own handling is right ("input seek": FFmpeg
    moves chapters with an input -ss; "clipped": the output keeps the source's clock and only ends
    earlier or later). Without it, emit's source_carry says chapters_not_retimed whenever the
    length changed (the guard for the time class, docs/defect-guards.json)."""
    STATE.time_mapped = how


def segments_map(segments: "Sequence[Tuple[float, float]]") -> "Callable[[float], float]":
    """The time map of a join of `segments` of one source (cut --segments/--remove, silence): a
    source time inside a kept range lands at that range's place in the output; a removed time
    collapses onto the join, so a chapter wholly inside a removed range is left with no length."""
    return lambda t: sum(min(max(t - s, 0.0), e - s) for s, e in segments)


def with_mapped_chapters(cmd: "List[str]", meta: "Optional[Dict[str, Any]]", to_output: "Callable[[float], float]",
                         length: "Optional[float]") -> "List[str]":
    """`cmd` (without its output path) with the source's chapters moved onto the output's clock:
    FFmpeg copies them as they were, so pad --start, a speed change, a reverse, a hold or a speed
    ramp left them where the source had them (#470). `to_output` maps a source time to the
    output's; each chapter is clipped to [0, length] and one left with no length is dropped. The
    chapters go in as an ffmetadata input of their own, written into the run's private temp
    directory when the command runs (flush_drawtext_textfiles), so a dry run writes nothing."""
    chapters = (meta or {}).get("chapters") or []
    declare_time_map("mapped")
    if not chapters or "-map_chapters" in cmd:
        return cmd
    mapped = []
    for c in chapters:
        a, b = sorted((to_output(float(c["start"] or 0.0)), to_output(float(c["end"] or 0.0))))
        a, b = max(a, 0.0), min(b, length) if length else b
        if b - a >= 0.0005:
            mapped.append((a, b, c.get("title") or ""))
    esc = lambda v: "".join("\\" + ch if ch in "=;#\\\n" else ch for ch in v)
    body = ";FFMETADATA1\n" + "".join(f"[CHAPTER]\nTIMEBASE=1/1000\nSTART={round(a * 1000)}\nEND={round(b * 1000)}\ntitle={esc(t)}\n"
                                      for a, b, t in sorted(mapped))
    path = os.path.join(_drawtext_tmpdir(create=not STATE.dry_run), f"chapters-{os.getpid()}-{len(_DRAWTEXT_PENDING)}.ffmeta")
    _DRAWTEXT_PENDING[path] = body
    last = max(i for i, a in enumerate(cmd) if a == "-i")
    n = sum(1 for a in cmd if a == "-i")
    return cmd[:last + 2] + ["-f", "ffmetadata", "-i", path] + cmd[last + 2:] + ["-map_chapters", str(n)]


def flush_drawtext_textfiles(cmd: "Sequence[str]") -> "List[str]":
    """Write the drawn-text files this command actually names, and return their paths.

    The text is registered when the filter STRING is built, but a filter string is not a run:
    graphics.py builds the drawtext graph even on a job that is finally rendered through libass,
    and every tool builds one under --dry-run. Writing here -- from run(), past the dry-run
    return, against the command that is about to be executed -- is what keeps both of those from
    leaving a file behind.
    """
    if not _DRAWTEXT_PENDING:
        return []
    joined = " ".join(str(a) for a in cmd)
    written = []
    for path, body in list(_DRAWTEXT_PENDING.items()):
        # match on the unique file name, not the full path: inside a filter string the path is
        # escaped (a Windows drive colon becomes `C\\:`, and the separators are forward slashes),
        # so the registered spelling never appears verbatim in the command
        if os.path.basename(path) not in joined or os.path.exists(path):
            continue
        # O_NOFOLLOW exists on POSIX only; the directory is private (mkdtemp, 0700) so the
        # symlink guard is belt and braces there and unavailable on Windows
        flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC | getattr(os, "O_NOFOLLOW", 0)
        fd = os.open(path, flags, 0o600)
        # newline="\n": text mode would write each kept line break as CRLF on Windows, and
        # drawtext from FFmpeg 6.1 draws that as a blank line plus a line break
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(body)
        written.append(path)
    return written


def ffmpeg_encoders() -> set:
    """Names from `ffmpeg -encoders` -- the build that will run the encode -- read once; empty when
    it cannot be read. Used to pick an AV1 encoder, to refuse --codec av1 / prores before ffmpeg
    would, and to see whether --hw's VideoToolbox encoders are built in.

    Under --dry-run only, the list comes from `ffprobe -encoders` instead: a dry run promises
    never to run ffmpeg (docs/contract.md: ffmpeg_execution "none") while ffprobe always may, as in
    ffmpeg_version(). That is the one case for ffprobe. On a mixed install (a Homebrew ffprobe next
    to a static ffmpeg) its list is another build's, so a real run never uses it: the AV1/ProRes
    refusals and the VideoToolbox check must describe the binary that encodes, and a plan that
    read ffprobe's list is re-decided against ffmpeg's when it runs.

    An empty list is not "this build has none": when the list could not be read (the binary did
    not run, timed out, exited non-zero, or printed nothing a list is made of), the reason is kept
    (ffmpeg_list_error("encoders")) and recorded once as a `ffmpeg_list_unreadable` warning, so a
    refusal or a CPU note built on the empty set names the read failure, not a missing encoder."""
    global _ENCODERS
    if _ENCODERS is None:
        _ENCODERS = _read_ff_list("-encoders", _ENCODER_ROW)
    return _ENCODERS


def ffmpeg_bsfs() -> set:
    """Names from `ffmpeg -bsfs`, read once, empty when it cannot be read (the reason is kept and
    recorded as ffmpeg_encoders() keeps it); from ffprobe under --dry-run, for the reason
    ffmpeg_encoders() gives. color.py --retag rewrites an H.264/HEVC stream's colour description
    with h264_metadata/hevc_metadata only when the build has it."""
    global _BSFS
    if _BSFS is None:
        _BSFS = _read_ff_list("-bsfs", r"^\s*([a-z0-9_]+)\s*$")
    return _BSFS


def ffmpeg_filters() -> set:
    """Names from `ffmpeg -filters`, read once, empty when it cannot be read (the reason is kept and
    recorded as ffmpeg_encoders() keeps it); from ffprobe under --dry-run, for the reason
    ffmpeg_encoders() gives. The row is recognised by its io-spec token (`V->V`, `|->V`), so the
    flag-column width of FFmpeg 6/7 (three) and 8+ (two) does not matter."""
    global _FILTERS
    if _FILTERS is None:
        _FILTERS = _read_ff_list("-filters", _FILTER_ROW)
    return _FILTERS


def require_filter(name: str, why: str) -> None:
    """Refuse before ffmpeg runs (under --dry-run too) when this build has no `name` filter, with
    the same kind/reason/hint a run that hit "No such filter" gets (#393). A list that could not be
    read refuses nothing: an unreadable list is not a missing filter (ffmpeg_list_error)."""
    names = ffmpeg_filters()
    if not names or name in names:
        return
    die(f"this ffmpeg build has no {name} filter, which {why} needs", code=1, kind="ffmpeg",
        error_extra={"reason": "filter_missing", "details": {"name": name}},
        hint=filter_missing_hint(name))


def with_flags(argv: Sequence[str], flags: Sequence[str]) -> List[str]:
    """`argv` with `flags` added where argparse still reads them as options: before a bare `--`
    when there is one (everything after it is positional, so `--dry-run --json` appended after
    `render.py -- project.json` was refused as unrecognised arguments, #510 review), else at the end."""
    argv = [str(a) for a in argv]
    if "--" in argv:
        i = argv.index("--")
        return argv[:i] + list(flags) + argv[i:]
    return argv + list(flags)


def refuse_unread(ap: argparse.ArgumentParser, args: argparse.Namespace, reads: Sequence[Tuple[str, bool, str]]) -> None:
    """3.8.5's rule in one step: an option given away from its default that this call does not read
    is refused, not dropped. `reads` holds (dest, read, need): whether this call reads `dest`, and
    what makes a call read it ("with --method trim"). tests/test_guards.py runs every option of
    every tool against it."""
    for dest, read, need in reads:
        if not read and getattr(args, dest, None) != ap.get_default(dest):
            flag = next((o for a in ap._actions if a.dest == dest for o in a.option_strings if o.startswith("--")), dest)
            fix = f"add {need[5:]}, or leave {flag} out" if need.startswith("with ") else f"leave {flag} out"
            die(f"{flag} was given, and it is only read {need}: {fix}", kind="input", hint=fix)


LANG_TOKEN_RE = re.compile(r"^[a-z]{2,3}(-[A-Za-z0-9]{2,8})*$")  # a stream's language tag (BCP 47)
LANG_HINT_RE = re.compile(r"^[A-Za-z]{2,3}([-_][A-Za-z0-9]{2,8})*$")  # a hint: the locale form ja_JP too (A71)


def refuse_bad_lang(value: Optional[str], flag: str, tag: bool = False) -> None:
    """A language code a tool reads is refused when it is not one: as a track tag (BCP 47), or as the
    hint a font pick and the line breaker read, which also take a locale's ja_JP."""
    if value and not (LANG_TOKEN_RE if tag else LANG_HINT_RE).match(value):
        die(f"{flag}: '{value}' is not a language code (two or three letters, optionally with a region, e.g. en, ja, pt-BR"
            + (")" if tag else ", ja_JP)"), kind="input")


BUILD_COMPONENT_REASONS = ("filter_missing", "encoder_missing")


def refuse_missing_components_first(script: str, why: str) -> None:
    """A tool that runs its work as several stages (render.py, waveform.py with a title or
    captions) finds a filter or an encoder the build lacks at the stage that needs it, after the
    stages before it have encoded (#510). Its --dry-run runs every stage's own dry run, which
    refuses such a stage before anything is written, so a real run runs that dry run first (this
    same command line with --dry-run) and, when it is refused for a component this build lacks,
    is refused with the same document: kind, message, reason, details, hint and stage. Any other
    outcome of the dry run, a refusal for another reason or a timeout included, is left to the
    real run, which decides on the files as they then are. Nothing to do under --dry-run itself."""
    if STATE.dry_run:
        return
    info(f"checking every {why} against this ffmpeg build first (a dry run of this command)")
    proc = run_tool([script] + with_flags(sys.argv[1:], ["--dry-run", "--json"]))
    try:
        doc = json.loads(proc.stdout.strip() or "{}")
    except ValueError:
        doc = None
    err = doc.get("error") if isinstance(doc, dict) else None
    if proc.returncode == 0:
        return
    if not isinstance(err, dict) or err.get("reason") not in BUILD_COMPONENT_REASONS:
        # not a component this build lacks: the real run meets the same thing, or not, itself
        info("the dry run did not complete (" + (str(err.get("message"))[:200] if isinstance(err, dict) else
                                                f"exit {proc.returncode}, no document")
             + "); its stages are checked as they run")
        return
    extra: Dict[str, Any] = {"hint": err["hint"]} if err.get("hint") else {}
    for key in ("stage", "encoder"):
        if doc.get(key):
            extra[key] = doc[key]
    die(str(err.get("message") or err["reason"]), code=int(doc.get("exit_code") or 1), kind=str(err.get("kind") or "ffmpeg"),
        error_extra={k: err[k] for k in ("reason", "details") if err.get(k) is not None}, **extra)


def filter_missing_hint(name: str) -> str:
    """The filter_missing hint, with the platform's fuller-build line doctor prints for it."""
    base = f"this ffmpeg build has no {name} filter: `python3 scripts/_contract.py doctor` lists what it has and how to get a fuller build"
    system = platform.system()
    if system == "Darwin":
        return base + "; on macOS: brew install ffmpeg-full, then put $(brew --prefix ffmpeg-full)/bin first on PATH"
    if system == "Windows":
        return base + "; on Windows: winget install Gyan.FFmpeg (the full build)"
    return base


# why the last read of a capability list came back empty: "-encoders"/"-bsfs" -> reason
_LIST_ERRORS: Dict[str, str] = {}


def ffmpeg_list_error(flag: str) -> Optional[str]:
    """Why `ffmpeg -encoders` / `-bsfs` (flag "encoders" or "bsfs") could not be read, or None when
    it was read (or not yet asked for). Only while the cached list is empty: a list a test or a
    later read filled in has nothing to explain."""
    flag = "-" + flag.lstrip("-")
    cache = {"-encoders": _ENCODERS, "-bsfs": _BSFS, "-filters": _FILTERS}.get(flag)
    return None if cache else _LIST_ERRORS.get(flag)


def _read_ff_list(flag: str, pattern: str, quiet: bool = False) -> set:
    tool = "ffprobe" if STATE.dry_run else "ffmpeg"
    # --timeout bounds this read too: on Apple Silicon every CPU re-encode asks for the list
    # (#314), so a deadlocked ffmpeg must not outlive the limit the caller set before the encode
    limit = _probe_limit()
    if not quiet:
        _LIST_ERRORS.pop(flag, None)
    names: set = set()
    why = None
    try:
        proc = subprocess.run([found_exe(tool), "-hide_banner", flag], stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace", timeout=limit)
        names = set(re.findall(pattern, proc.stdout or "", re.M))
        if not names:
            tail = [ln.strip() for ln in (proc.stderr or "").splitlines() if ln.strip()][-1:]
            why = (f"{tool} {flag} exited {proc.returncode}" if proc.returncode else f"{tool} {flag} listed nothing") + \
                (f": {tail[0][:200]}" if tail else "")
    except subprocess.TimeoutExpired:
        why = f"{tool} {flag} did not answer within {limit:g} s"
    except (OSError, subprocess.SubprocessError) as exc:
        why = f"{tool} {flag} could not run: {exc}"
    if why and quiet:
        return set()
    if why:
        _LIST_ERRORS[flag] = why
        what = {"-encoders": "encoder", "-decoders": "decoder", "-bsfs": "bitstream filter"}.get(flag, "filter")
        warn(f"could not read this ffmpeg build's {what} list ({why}); nothing that needs it can be confirmed, which is not the same as the build lacking it",
             "ffmpeg_list_unreadable", list=flag.lstrip("-"), tool=tool, error=why)
    return names


_LINE_END = re.compile(r"\r*\n|\r")


def normalize_text(text: str) -> str:
    """A caller's text as every reader here takes it: a leading UTF-8 BOM dropped, and every line
    ending `\\n`. `\\r\\r\\n` is one line end, as ffmpeg's text demuxers read it (a CRLF file passed
    through a second CRLF conversion); a lone `\\r` (classic Mac) is one too. Only these: a line is
    never split at U+2028, U+0085, \\v or \\f, which str.splitlines() also splits at."""
    return _LINE_END.sub("\n", text.lstrip("\ufeff"))


def register_plan_input(path: "os.PathLike[str] | str") -> None:
    """Bind a file the tool read through a parsed argument, regardless of its argv spelling."""
    if STATE.plan:
        STATE.plan_inputs.append(os.fspath(path))


def read_text_or_die(path: str, flag: str) -> str:
    """Read a caller-supplied UTF-8 text file (a cue list, chapters, notes) or fail as kind input
    with the flag named, instead of a FileNotFoundError / UnicodeDecodeError traceback. The text
    comes back through normalize_text(): no BOM, `\\n` line ends."""
    refuse_outside_roots(path)
    if os.path.isdir(path):
        # checked first: Windows raises PermissionError, not IsADirectoryError, for a directory
        die(f"{flag}: {path} is a directory, not a text file")
    try:
        with open(path, "r", encoding="utf-8", newline="") as fh:
            text = normalize_text(fh.read())
        register_plan_input(path)
        return text
    except FileNotFoundError:
        die(f"{flag}: {path} does not exist")
    except IsADirectoryError:
        die(f"{flag}: {path} is a directory, not a text file")
    except UnicodeDecodeError as e:
        die(f"{flag}: {path} is not UTF-8 text ({e.reason} at byte {e.start}); save it as UTF-8")
    except OSError as e:
        die(f"{flag}: cannot read {path}: {e.strerror}")
    return ""  # unreachable


# Deeper than any project, recipe, brand, plan or transcript this skill reads (those are four or
# five levels); a file nested past it is refused before code that walks it recursively
# (copy.deepcopy, json.dumps) can raise RecursionError.
JSON_MAX_DEPTH = 64


class JsonTooDeep(ValueError):
    """parse_json()'s refusal of a document nested past JSON_MAX_DEPTH: a ValueError, so callers
    that catch ValueError refuse it as malformed JSON; one that falls back on a non-JSON file (a
    media file) can tell this apart, since the file was JSON."""


def parse_json(text: str) -> Any:
    """json.loads for a caller's file: a BOM is dropped, and every way the text can fail to be a
    document this skill can walk raises ValueError -- malformed JSON (json's own ValueError),
    nesting too deep for the parser (RecursionError) or deeper than JSON_MAX_DEPTH. Callers that
    already catch ValueError therefore refuse all three as they refuse malformed JSON."""
    try:
        data = json.loads(text.lstrip("\ufeff"))
    except RecursionError:
        raise JsonTooDeep(f"nested more than {JSON_MAX_DEPTH} levels deep") from None
    stack = [(data, 1)]
    while stack:
        value, depth = stack.pop()
        if isinstance(value, (dict, list)):
            if depth > JSON_MAX_DEPTH:
                raise JsonTooDeep(f"nested more than {JSON_MAX_DEPTH} levels deep")
            if isinstance(value, dict):
                stack.extend((k, depth) for k in value)
            stack.extend((v, depth + 1) for v in (value.values() if isinstance(value, dict) else value))
        elif isinstance(value, str) and _SURROGATE.search(value):
            # A264: "\ud83d" alone is valid JSON and no text: json reads it as a lone surrogate,
            # which no UTF-8 file, argument or stdout can encode -- the run died on the first write
            # with a UnicodeEncodeError traceback and nothing on stdout
            bad = _SURROGATE.search(value).group(0)
            raise ValueError(f"the string \"{value[:60].encode('ascii', 'backslashreplace').decode()}\" holds \\u{ord(bad):04x}, "
                             "half of a UTF-16 surrogate pair with no other half: it is no character, so no file can "
                             "hold it -- write the character itself, or both halves of its \\u escape")
    return data


_SURROGATE = re.compile("[\ud800-\udfff]")


def read_json(path: "os.PathLike[str] | str") -> Any:
    """parse_json() of a UTF-8 file. Raises OSError for a file that cannot be read and ValueError
    (UnicodeDecodeError is one) for anything else, so `except (OSError, ValueError)` covers it."""
    refuse_outside_roots(path)
    with open(path, "r", encoding="utf-8") as fh:
        doc = parse_json(fh.read())
    register_plan_input(path)
    return doc


# Deferred to the foot of the module on purpose. runner is the first module the package loads and
# emit needs runner's Context/STATE/ERROR_CODE, so the two form a cycle that has to be cut
# somewhere: by the time this line runs every name emit reads from runner above is defined, and
# every name runner reads from emit is only ever read inside a function body, never at import.
from _common.emit import _plan_at_exit, audit, die, hw_report, info, internal_error, json_text, note, record_fallback, record_skip, refuse, start_usage_record, USAGE, warn  # noqa: E402
