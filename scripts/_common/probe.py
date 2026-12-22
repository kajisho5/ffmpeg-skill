"""ffprobe and the measured facts read back off a file: the probe document every script starts
from, the verification every script ends with, and the level/waveform measurements.

Reading only -- the choices made from these facts live in decision.py.
"""
from __future__ import annotations

import json
import math
import os
import re
import stat
import statistics
import sys
from array import array
from fractions import Fraction
from typing import Any, Dict, List, Optional, Sequence, Tuple
from _common.emit import die, note, refuse, warn
from _common.runner import ffmpeg_failure_extra, refuse_denied_input, STATE, dry_run_input_pending, planned_input, register_plan_input, require_tool, run, run_analysis, still_input_args

# The streams probe() describes, as stream specifiers: its `video` is the first picture that is not
# a cover (`V`), its `audio` the first sound stream. Without a -map, FFmpeg picks the largest
# picture and the sound with the default disposition or the most channels, so on a file with two
# of either a tool measured one stream and wrote another: loudness measured track 1 and applied the
# gain to track 0, cut and crop wrote the larger picture they never probed (A110, A118, A128, A258).
PROBED_VIDEO = "V:0"
PROBED_AUDIO = "a:0"


def fingerprint(path: str, *, complete: bool = False) -> Dict[str, Any]:
    """Size plus a sha256 over the first and last 8 MiB: enough to notice a re-export, a re-trim
    or a swapped file, cheap enough for a multi-GB source (hashing a whole master would make
    planning slower than the edit). Sequence plans also request a full-file hash."""
    import hashlib
    h = hashlib.sha256()
    chunk = 8 * 1024 * 1024
    # A file could have been replaced by a FIFO since the caller checked its type.
    def open_without_waiting(name, flags):
        return os.open(name, flags | getattr(os, "O_NONBLOCK", 0))

    with open(path, "rb", opener=open_without_waiting) as f:
        st = os.fstat(f.fileno())
        if not stat.S_ISREG(st.st_mode):
            raise OSError(f"{path!r} is not a regular file")
        h.update(f.read(chunk))
        if st.st_size > 2 * chunk:
            f.seek(-chunk, os.SEEK_END)
            h.update(f.read(chunk))
        elif st.st_size > chunk:
            h.update(f.read())
        result = {"path": os.path.abspath(path), "size": st.st_size, "sha256_head_tail": h.hexdigest()}
        if complete:
            if st.st_size > 2 * chunk:
                whole = hashlib.sha256()
                f.seek(0)
                for data in iter(lambda: f.read(chunk), b""):
                    whole.update(data)
                result["sha256_full"] = whole.hexdigest()
            else:
                result["sha256_full"] = result["sha256_head_tail"]
    return result


def sound_clock(meta: "Optional[Dict[str, Any]]", start: float = 0.0, *, pad: bool = True) -> str:
    """A sound-only decode's filter, to keep its samples on the file's clock under `-copyts` (#787);
    `pad=False` keeps the timestamps and leaves a late sound's lead unpadded (audio.py's beds)."""
    return f"asetpts=PTS-{float((meta or {}).get('start_time') or 0.0) + start:.6f}/TB" + ",aresample=async=1:first_pts=0" * pad

def decode_pcm_mono(path: str, sample_rate: int, seconds: Optional[float] = None, start: float = 0.0,
                    *, check: bool = True) -> "Sequence[float]":
    """Decode (part of) a file's audio to mono float samples in [-1, 1) at `sample_rate` via a
    single ffmpeg pass under --timeout. Shared by scenes.py (audio envelope for cut scoring) and
    sync.py (cross-correlation); an undecodable input is kind ffmpeg when check=True, else [].
    The samples are on the file's clock: a sound that starts late is padded at its head.

    The samples are an array('f'), 4 bytes each: a list of Python floats took about 32 (24 for the
    float, 8 for the slot), so scenes.py held ~2.3 GB per hour of audio at 8 kHz + 22.05 kHz and
    multicam --switch energy one such list per camera (A140). An s16 sample divided by 32768 is
    exact in a float32, so every value read back is the double the list held."""
    register_plan_input(path)
    ffmpeg = require_tool("ffmpeg")
    # -copyts: without it the demuxer rewrites the timestamps of an MPEG-TS/PS to start at the
    # earliest stream it reads -- here the sound alone -- and the sound's own start becomes 0 (#787)
    cmd = [ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin", "-copyts"]
    if start:
        cmd += ["-ss", f"{start:.3f}"]
    cmd += ["-i", path]
    if seconds is not None:
        cmd += ["-t", f"{seconds:.3f}"]
    # first_pts=0 pads a sound that starts after the file's start (or after `start`) with silence,
    # so sample i is at start + i / sample_rate on the file's clock: sync.py measured a track that
    # starts 0.3 s late 0.279 s off, and --replace-audio placed it that far late (#409)
    # the first audio track, the one probe() describes (default selection takes the most channels)
    cmd += ["-map", f"0:{PROBED_AUDIO}", "-vn", "-af", sound_clock(probe(path, required=False), start), "-ac", "1",
            "-ar", str(sample_rate), "-f", "s16le", "-"]
    proc = run_analysis(cmd, check=False, text=False)
    if proc.returncode != 0 or not proc.stdout:
        if check:
            die(f"could not decode audio from {path}:\n{proc.stderr.decode(errors='replace').strip()}", kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr.decode(errors="replace")))
        return []
    data, proc = proc.stdout, None
    pcm = array("h")
    pcm.frombytes(memoryview(data)[: len(data) // 2 * 2])
    del data
    if sys.byteorder == "big":
        pcm.byteswap()  # s16le on the pipe
    return array("f", (v / 32768.0 for v in pcm))


def rms_envelope(samples: Sequence[float], step: int, *, full_blocks_only: bool = False, remove_mean: bool = False) -> List[float]:
    """RMS per block of `step` samples. full_blocks_only drops a short tail block (sync.py: every
    block must be the same length for the correlation); remove_mean subtracts the envelope's mean
    (sync.py: so silence does not correlate). scenes.py keeps the tail and the absolute level."""
    step = max(1, int(step))
    n = len(samples)
    stop = n - step + 1 if full_blocks_only else n
    env: List[float] = []
    for i in range(0, max(0, stop), step):
        block = samples[i:i + step]
        env.append(math.sqrt(sum(x * x for x in block) / len(block)))
    if remove_mean and env:
        mean = sum(env) / len(env)
        env = [e - mean for e in env]
    return env


# the audio members of MEDIA_EXT: every audio file this skill reads, a wider set than the audio
# outputs it writes (AUDIO_CODECS / is_audio_output() -- no .wma there: an output named so is
# refused, decision.UNWRITTEN_AUDIO_EXT)
AUDIO_MEDIA_EXT = {".wav", ".flac", ".mp3", ".m4a", ".aac", ".ogg", ".opus", ".aif", ".aiff", ".caf", ".mka", ".wma"}
# A written file named outside this list is taken for an .srt or .json and never probed, and a folder
# walk (batch.py, verify.py) passes it by: every container the runner knows by name is in it.
MEDIA_EXT = {".mp4", ".mov", ".mkv", ".webm", ".m4v", ".avi", ".ts", ".mts", ".m2ts", ".m2t", ".mxf", ".3gp", ".3g2", ".wmv", ".asf",
             ".mpg", ".mpeg", ".vob", ".flv", ".f4v", ".ogv", ".nut", ".dv", ".y4m", ".gif",
             ".png", ".jpg", ".jpeg", ".webp"} | AUDIO_MEDIA_EXT


def seek_args(path: str, at: float, seconds: "Optional[float]" = None) -> "Tuple[List[str], str]":
    """decision.picture_seek() for `path`: the input options and the filter head of a decode of its
    picture from `at` (for `seconds`) on the file's clock, the seek early on MPEG-TS (#696, #766)."""
    from _common.decision import picture_seek
    return picture_seek(probe(path, required=False) or {}, at, 0.0, seconds)


def decode_gray_frames(path: str, fps: float, width: int, height: int, *, start: float = 0.0,
                       seconds: "Optional[float]" = None, check: bool = True) -> "List[bytes]":
    """Decode `path` to raw 8-bit grayscale frames at a low `fps`/`width`x`height`, one ffmpeg
    pass to stdout. Used by scenes.py --shots (per-shot flow label) and cropdetect.py
    --motion-centre (motion centroid): both need pixel data, not a filter's own summary number,
    but at 1.18.0's resolutions (tens of pixels a side, a few fps) a whole shot is a few KB, so
    piping raw frames through Python stays cheap and needs no extra dependency."""
    ffmpeg = require_tool("ffmpeg")
    pre, head = seek_args(path, start, None if seconds is None else max(0.0, seconds))
    cmd = [ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin", *pre, "-i", path]
    cmd += ["-map", f"0:{PROBED_VIDEO}", "-vf", f"{head}fps={fps:g},scale={width}:{height}:flags=area,format=gray",
            "-f", "rawvideo", "-"]
    proc = run_analysis(cmd, check=False, text=False)
    if proc.returncode != 0 or not proc.stdout:
        if check:
            die(f"could not decode frames from {path}:\n{proc.stderr.decode(errors='replace').strip()}", kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr.decode(errors="replace")))
        return []
    frame_size = width * height
    data = proc.stdout
    return [data[i:i + frame_size] for i in range(0, len(data) - frame_size + 1, frame_size)]


def _output_failed(path: str, why: str) -> "None":
    """An ffmpeg run reported success but the artifact is not usable: say so, and do not leave a
    0-byte file behind that a later step could mistake for a result."""
    try:
        if os.path.exists(path) and os.path.getsize(path) == 0:
            os.remove(path)
            why += " (empty file removed)"
    except OSError:
        pass
    die(f"output verification failed: {path}: {why}", kind="output")


def verify_output(path: str) -> Dict[str, Any]:
    """The success criterion for every writing tool: the file exists, is not empty and ffprobe
    can read at least one stream from it. Non-media artifacts (srt, edl, html, md) only need to
    exist and be non-empty. Returns the probe (empty dict for non-media)."""
    if not os.path.isfile(path):
        _output_failed(path, "not written")
    if os.path.getsize(path) == 0:
        _output_failed(path, "0 bytes")
    if os.path.splitext(path)[1].lower() not in MEDIA_EXT:
        return {}
    meta = probe(path, role="output")
    if not meta.get("video") and not meta.get("audio"):
        _output_failed(path, "no video or audio stream")
    return meta


_TIMECODE = re.compile(r"^(\d{2}):([0-5]\d):([0-5]\d)([:;.])(\d{2,3})$")


def _tag(entry: Dict[str, Any], key: str) -> Optional[str]:
    return next((v for k, v in (entry.get("tags") or {}).items() if k.lower() == key), None)


def _nominal_fps(video: Optional[Dict[str, Any]]) -> Optional[int]:
    """The integer timecode rate of the picture (30 for 29.97), from avg_frame_rate, else
    r_frame_rate: the order probe()'s `fps` uses, which the timeline export validates against."""
    for key in ("avg_frame_rate", "r_frame_rate"):
        try:
            num, _, den = str((video or {}).get(key) or "").partition("/")
            rate = float(num) / float(den or 1)
        except (ValueError, ZeroDivisionError):
            continue
        if 0 < rate <= 240:
            return int(round(rate))
    return None


def start_timecode(streams: List[Dict[str, Any]], fmt: Dict[str, Any],
                   video: Optional[Dict[str, Any]]) -> Dict[str, Any]:
    """The first well-formed `timecode` tag, from the video stream, then a `tmcd` data stream,
    then the container: {value, drop_frame, source}. `drop_frame` is the `;` (or `.`) separator
    before the frames field; `source` is `stream:<ffprobe index>` or `format`. None when no
    source carries one (all three null). A tag that is not HH:MM:SS[:;.]FF, or whose frames field
    the picture's rate cannot reach, is skipped, not repaired."""
    candidates = []
    if video is not None:
        candidates.append((video, f"stream:{video.get('index')}"))
    candidates += [(s, f"stream:{s.get('index')}") for s in streams
                   if s.get("codec_type") == "data" and str(s.get("codec_tag_string", "")).lower() == "tmcd"]
    candidates.append((fmt, "format"))
    nominal = _nominal_fps(video)
    for entry, source in candidates:
        value = _tag(entry, "timecode")
        m = _TIMECODE.match(value.strip()) if isinstance(value, str) else None
        # a frames field the picture's rate cannot reach (frame 29 at 25 fps) is no timecode
        # either: the next candidate (a tmcd track's own tag) may still hold a real one (#427)
        if m and not (nominal and int(m.group(5)) >= nominal):
            return {"value": value.strip(), "drop_frame": m.group(4) in ";.", "source": source}
    return {"value": None, "drop_frame": None, "source": None}


# EBU R128 integrated loudness is gated over 400 ms blocks: sound shorter than one has a true peak
# and no integrated loudness. A longer track can read -inf too (every block under the absolute
# gate), so "too short" is decided on the sound's length, never on a finite peak alone.
LOUDNESS_BLOCK_SECONDS = 0.4


def shorter_than_a_loudness_block(length: "Optional[float]") -> bool:
    return length is not None and 0 < length < LOUDNESS_BLOCK_SECONDS


# ffmpeg's log prefix for a component, with the address of its context: `[mov,mp4,m4a @ 0x55d1]`
# (no `0x` on Windows). It differs on every run and tells a caller nothing.
_LOG_CONTEXT_RE = re.compile(r"\[[^\]\n]*@ (?:0x)?[0-9A-Fa-f]+\]\s*")


def _refuse_unusable_input(path: str) -> None:
    """Say what an input that cannot be media is, before ffprobe is asked (#558): a directory, an
    empty file (the usual trace of a recording, download or TTS step that failed after creating
    its file) or a file the user may not read. Each reached ffprobe and came back as its raw
    text ("moov atom not found", "Is a directory") with no reason and no hint; join.py's
    preflight has worded the first two itself since 2.2."""
    if os.path.isdir(path):
        refuse("input", "input_is_directory", f"input is a directory, not a file: {path}",
               hint="pass one media file; verify.py and batch.py take a folder", path=path)
    if not os.path.isfile(path):
        return  # a pipe or a device: run() refuses it (media_path_not_a_file)
    refuse_denied_input(path)
    try:
        empty = os.path.getsize(path) == 0
    except OSError:
        return
    if empty:
        refuse("input", "input_empty", f"input is empty (0 bytes): {path}",
               hint="the step that should have written it wrote nothing: record, download or render it again", path=path)


def _refuse_not_media(path: str, stderr: str) -> "None":
    """ffprobe could not read an input: `input_not_media`, with ffprobe's own lines as the detail
    (their `[demuxer @ 0x...]` prefixes removed, #558) and a hint. The message still opens with
    "ffprobe failed on PATH", which verify.py's report rows and callers have matched since 1.x."""
    lines = [_LOG_CONTEXT_RE.sub("", ln).strip() for ln in (stderr or "").strip().splitlines()]
    detail = "; ".join(dict.fromkeys(ln for ln in lines if ln)) or "ffprobe gave no reason"
    hint = ("pass a video, audio or picture file; a recording or a copy that was cut short reads this way too "
            "(\"moov atom not found\") and has to be copied again from its source")
    refuse("input", "input_not_media", f"ffprobe failed on {path}: not a media file ffprobe can read ({detail})",
           hint=hint, path=path)


# ffprobe's answer for a file, kept while the file is the same one (#357 audit: fit.py read its
# input 9 times, once per crop sample through seek_args()). Keyed by what a rewrite changes: the
# inode, the size and the modification time in nanoseconds; a read that failed is never kept.
_PROBE_READS: Dict[Tuple[str, int, int, int], Any] = {}


def _probe_read(ffprobe: str, path: str) -> Any:
    try:
        st = os.stat(path)
        key: "Optional[Tuple[str, int, int, int]]" = (os.path.realpath(path), st.st_ino, st.st_size, st.st_mtime_ns)
    except OSError:
        key = None
    if key in _PROBE_READS:
        return _PROBE_READS[key]
    proc = run([ffprobe, "-v", "error", "-print_format", "json", "-show_format", "-show_streams", "-show_chapters", path],
               quiet=True, check=False)
    if key is not None and proc.returncode == 0 and (proc.stdout or "").strip():
        _PROBE_READS[key] = proc
    return proc


# ffprobe's words for a picture stored as two fields. "progressive", "unknown" and none at all are
# whole frames as far as the file says
INTERLACED_ORDERS = ("tt", "bb", "tb", "bt")


def interlaced_advice(path: str) -> str:
    """What is said of a file marked interlaced: by the tool asked about the file itself (probe.py,
    check.py) and, for every other tool, by the runner when a command encodes its picture."""
    return (f"{os.path.basename(path)} is marked interlaced: encoded as it is, its two fields become one frame, "
            "with comb lines where something moves. Run deinterlace.py on it first.")


def probe(path: str, role: str = "input", *, required: bool = True, advise_deinterlace: bool = False,
          audio_stream: int = 0) -> Dict[str, Any]:
    """Return a compact, script-friendly description of a media file.

    role="output" marks a file this tool just wrote: a read failure is then reported as an
    output-verification failure (kind "output") instead of an input problem. role="inspect"
    reads an input without recording it in the plan or its source-carry inventory.
    For an aggregate's evidence check, required=False returns {} on an unreadable file.
    advise_deinterlace=True notes an interlaced picture here (probe.py, check.py: the file is what
    was asked about); otherwise run() notes it when a command encodes that picture."""
    if not os.path.exists(path) or (role == "output" and STATE.dry_run):
        if not required:
            return {}
        if role == "output" and not STATE.dry_run:
            _output_failed(path, "not written")
        if role != "output":
            # a file behind a directory the user may not search is not "not found", and not an
            # earlier dry-run stage's output either (#558)
            refuse_denied_input(path)
        if STATE.dry_run:
            # also for an output path that holds a file: a dry run did not write it, and reading it
            # reported an earlier run's file as this plan's result (#403: cut.py's output_duration)
            # width/height/fps are honestly 0/0/0.0 -- "not measured", matching duration/size_bytes
            # below -- because this is a dry run: the file doesn't exist yet, so there is nothing to
            # probe. Earlier this stub used plausible-looking placeholders (1920x1080x30.0) instead,
            # which some tools' dry-run summary line echoed verbatim as if it were a real computed
            # preview (#77). That was reverted once, because a couple of call sites divided by these
            # values for aspect-ratio math and crashed on a real 0 (join.py, fit.py); those call
            # sites are now guarded to treat 0 as "unknown" and fall back sanely instead of dividing
            # by it, so the stub can finally report the honest, unknown value.
            return {"file": path, "dry_run": True, "format": None, "duration": 0.0, "size_bytes": 0, "bitrate": None,
                    "video": {"codec": None, "width": 0, "height": 0, "fps": 0.0, "pix_fmt": None, "hdr": False, "bt2020_or_hdr": False,
                              "color_transfer": None, "color_primaries": None, "rotation": 0, "variable_frame_rate_suspected": False, "field_order": None},
                    "audio": {"codec": None, "channels": 0, "sample_rate": 0}, "subtitle_streams": 0, "data_streams": 0}
        die(f"input not found: {path}")
    if role != "output":
        if not required and (os.path.isdir(path) or (os.path.isfile(path) and os.path.getsize(path) == 0)):
            return {}  # an optional probe reports "not usable" as {} (as a failed ffprobe did), never exits
        _refuse_unusable_input(path)
    ffprobe = require_tool("ffprobe")
    proc = _probe_read(ffprobe, path)
    if proc.returncode != 0:
        if not required:
            return {}
        if role == "output":
            _output_failed(path, f"ffprobe cannot read it:\n{proc.stderr.strip()}")
        _refuse_not_media(path, proc.stderr)
    if role == "input":
        register_plan_input(path)
    if not (proc.stdout or "").strip():
        if not required:
            return {}
        # ffprobe exited 0 and printed nothing we could read. Before 1.17.1 that produced a
        # SUCCESS document of nulls -- "?s | no video | no audio", exit 0 -- which is how #234
        # showed up on a Windows cp932 machine: the capture decoded ffprobe's UTF-8 JSON with the
        # locale code page, the reader thread raised UnicodeDecodeError and stdout came back
        # empty. Every child capture is decoded as UTF-8 with errors="replace" now; if a document
        # still does not arrive, refuse rather than report an unmeasured file as measured.
        msg = (f"ffprobe printed no output for {path}: its JSON could not be read (a decoding or "
               "pipe failure, not a measurement)")
        if proc.stderr.strip():
            msg += f"\n{proc.stderr.strip()}"
        if role == "output":
            _output_failed(path, msg)
        die(msg, kind="input")
    try:
        raw = json.loads(proc.stdout or "{}")
    except ValueError as e:
        if not required:
            return {}
        if role == "output":
            _output_failed(path, f"ffprobe printed unreadable JSON: {e}")
        die(f"ffprobe printed unreadable JSON for {path}: {e}", kind="ffmpeg")
    fmt = raw.get("format", {})
    streams = raw.get("streams", [])
    video = next((s for s in streams if s.get("codec_type") == "video" and s.get("disposition", {}).get("attached_pic", 0) == 0), None)
    audios = [s for s in streams if s.get("codec_type") == "audio"]
    audio = audios[audio_stream] if 0 <= audio_stream < len(audios) else None
    subs = [s for s in streams if s.get("codec_type") == "subtitle"]
    data_stream_count = sum(1 for s in streams if s.get("codec_type") in ("data", "attachment"))
    if role == "output" and not (video or audios) and os.path.splitext(path)[1].lower() in MEDIA_EXT:
        _output_failed(path, "no video or audio stream")  # verify_output()'s rule, before a tool's own line reads the probe

    duration = _to_float(fmt.get("duration"))
    if duration is None and video:
        duration = _to_float(video.get("duration"))
    if duration is None and audio:
        duration = _to_float(audio.get("duration"))
    if duration and STATE.duration_hint is None:
        STATE.duration_hint = duration

    out: Dict[str, Any] = {
        "file": path,
        "format": fmt.get("format_name"),
        "duration": duration,
        # where the file's timeline starts (MPEG-TS starts at 1.4 s, not 0): a -ss and a cut's
        # --start count from here
        "start_time": _to_float(fmt.get("start_time")),
        "size_bytes": _to_int(fmt.get("size")),
        "bitrate": _to_int(fmt.get("bit_rate")),
        "video": None,
        "audio": None,
        "subtitle_streams": len(subs),
        "data_streams": data_stream_count,
        # how many picture and sound streams the file carries (a cover picture is not a video
        # stream); the streams check compares them with what the operation should have written
        "stream_counts": {
            "video": sum(1 for s in streams if s.get("codec_type") == "video" and s.get("disposition", {}).get("attached_pic", 0) == 0),
            "audio": sum(1 for s in streams if s.get("codec_type") == "audio"),
        },
        # container-level chapter markers and the common tags, so metadata.py's result is
        # verifiable the same way every other tool's is (additive keys, 1.x-safe)
        "chapters": [{
            "index": n,
            "start": _to_float(ch.get("start_time")),
            "end": _to_float(ch.get("end_time")),
            "title": (ch.get("tags") or {}).get("title"),
        } for n, ch in enumerate(raw.get("chapters") or [])],
        "tags": {k.lower(): v for k, v in (fmt.get("tags") or {}).items() if k.lower() in ("title", "artist", "album", "comment", "date", "genre")},
        # the source's start timecode (a camera's 10:00:00:00), for an edit list or an NLE relink
        "timecode": start_timecode(streams, fmt, video),
        # every subtitle stream in file order: index n here is `-map 0:s:n`
        "subtitle_stream_details": [{
            "index": n,
            "codec": s.get("codec_name"),
            "language": (s.get("tags") or {}).get("language"),
            "title": (s.get("tags") or {}).get("title"),
            # the stream's default disposition as the file states it (caption.py --mode mux
            # reports a kept track's from here, A60)
            "default": bool((s.get("disposition") or {}).get("default")),
        } for n, s in enumerate(subs)],
    }
    if video:
        if video.get("field_order") in INTERLACED_ORDERS:
            if advise_deinterlace:
                note(interlaced_advice(path))
            elif role == "input":
                STATE.interlaced_inputs[os.path.realpath(path)] = interlaced_advice(path)
        r_rate = _fraction(video.get("r_frame_rate"))
        avg_rate = _fraction(video.get("avg_frame_rate"))
        fps = float(avg_rate) if avg_rate else (float(r_rate) if r_rate else None)
        vfr = bool(r_rate and avg_rate and abs(float(r_rate) - float(avg_rate)) > 0.01)
        w, h = _to_int(video.get("width")), _to_int(video.get("height"))
        if not (w and h) and _is_still(fmt, video):
            if not required:
                return {}
            # audit A184 (#465): a text file named .png reaches the image demuxer, which lists a
            # png stream it could not decode as 0x0. That was reported as a measured picture
            # (probe.py exit 0) and divided by in insert.py and check.py (tracebacks, no JSON).
            # A video container's stream with no size is left to the tool that reads it.
            msg = (f"{path} is not a picture ffmpeg can decode: its image demuxer ({fmt.get('format_name')}) found a "
                   f"{video.get('codec_name') or 'picture'} stream with no frame size"
                   + (f"\n{proc.stderr.strip()}" if proc.stderr.strip() else ""))
            if role == "output":
                _output_failed(path, msg)
            refuse("input", "still_unreadable", msg, path=path, format=fmt.get("format_name"),
                   codec=video.get("codec_name"))
        rotation = 0
        for sd in video.get("side_data_list", []) or []:
            if "rotation" in sd:
                rotation = int(round(float(sd["rotation"])))
        if "rotate" in (video.get("tags") or {}):
            try:
                rotation = int(video["tags"]["rotate"])
            except ValueError:
                pass
        if not rotation and _is_still(fmt, video):
            # an EXIF Orientation reaches ffmpeg as the decoded frame's display matrix, not as
            # stream side data, so -show_streams has no rotation for a phone's portrait JPEG;
            # ffmpeg still turns the picture upright on decode, and every tool that sizes the
            # frame has to know it did (#411)
            rotation = _still_rotation(path)
        pix = video.get("pix_fmt") or ""
        trc = video.get("color_transfer") or ""
        prim = video.get("color_primaries") or ""
        hdr = trc in ("smpte2084", "arib-std-b67") or prim == "bt2020"
        dovi = None
        for sd in video.get("side_data_list", []) or []:
            if "dv_profile" in sd or "DOVI" in str(sd.get("side_data_type", "")):
                dovi = {"profile": sd.get("dv_profile"), "level": sd.get("dv_level"), "bl_compatibility_id": sd.get("dv_bl_signal_compatibility_id")}
        if dovi:  # a Dolby Vision stream is HDR even when its base layer tags are missing
            hdr = True
        hdr_signal = trc in ("smpte2084", "arib-std-b67") or bool(dovi)
        out["video"] = {
            "codec": video.get("codec_name"),
            "profile": video.get("profile"),
            "width": w,
            "height": h,
            "display_aspect": video.get("display_aspect_ratio") or _aspect_string(w, h),
            # the stored pixel's shape (DV, HDV 1440x1080, DVD and XDCAM store non-square pixels);
            # every tool that sizes or draws on the picture works on square pixels at the display
            # aspect (square_pixels() / display_size() below)
            "sample_aspect_ratio": _sar_string(video.get("sample_aspect_ratio")),
            "fps": round(fps, 3) if fps else None,
            "r_frame_rate": video.get("r_frame_rate"),
            "avg_frame_rate": video.get("avg_frame_rate"),
            "variable_frame_rate_suspected": vfr,
            "pix_fmt": video.get("pix_fmt"),
            "bit_depth": _bit_depth(pix),
            "field_order": video.get("field_order"),  # INTERLACED_ORDERS, "progressive", "unknown" or None
            # 2.0: `hdr` is true only for a PQ / HLG transfer or Dolby Vision, i.e. a genuinely HDR
            # signal (1.x also counted BT.2020 primaries on an SDR transfer). `hdr_signal` (1.9) is
            # kept, equal to it, for callers that moved to it. `bt2020_or_hdr` is the 1.x meaning,
            # which every editing tool still routes on: a BT.2020 SDR source goes through the
            # 10-bit path with its own tags, since x264 with BT.709 tags would shift its colours.
            "hdr": hdr_signal,
            "hdr_signal": hdr_signal,
            "bt2020_or_hdr": hdr,
            "hdr_format": (("Dolby Vision %s" % (("profile %s" % dovi["profile"]) if dovi and dovi.get("profile") is not None else "")).strip() if dovi else
                           "HDR10/PQ" if trc == "smpte2084" else "HLG" if trc == "arib-std-b67" else "BT.2020 SDR" if hdr else None),
            "dolby_vision": dovi,
            # HDR10 static metadata (mastering display, content light level) as the encoders take it:
            # FFmpeg before 7 does not hand it from the decoded frames to libx265 / libsvtav1, so the
            # tools pass it explicitly (decision.hdr10_x265_params). None when the source has none.
            "hdr10_static": _hdr10_static(ffprobe, path, video) if trc == "smpte2084" else None,
            "color_space": video.get("color_space"),
            "color_primaries": video.get("color_primaries"),
            "color_transfer": video.get("color_transfer"),
            "color_range": video.get("color_range"),
            "rotation": rotation,
            "nb_frames": _to_int(video.get("nb_frames")),
            # the stream's own length (a container's also counts audio priming and a longer track)
            "duration": _to_float(video.get("duration")),
            # Matroska/WebM keep the stream's length in a DURATION tag only, as for audio below
            "tagged_duration": _tag_seconds((video.get("tags") or {}).get("DURATION")),
            # where the stream starts; a video stream that starts after its audio (or the reverse)
            # is how a lossless cut's A/V skew shows up
            "start_time": _to_float(video.get("start_time")),
            "bitrate": _to_int(video.get("bit_rate")),
        }
    if audio:
        out["audio"] = {
            "codec": audio.get("codec_name"),
            "channels": _to_int(audio.get("channels")),
            "channel_layout": audio.get("channel_layout"),
            "sample_rate": _to_int(audio.get("sample_rate")),
            "bitrate": _to_int(audio.get("bit_rate")),
            "duration": _to_float(audio.get("duration")),
            "start_time": _to_float(audio.get("start_time")),
            # Matroska/WebM give no stream duration, only a DURATION tag; the container's own length
            # is the longest stream's, which is not the sound's when the picture runs longer (2.20)
            "tagged_duration": _tag_seconds((audio.get("tags") or {}).get("DURATION")),
        }
        # every audio stream in file order: index n here is `-map 0:a:n` (audio.py --audio-stream n)
        out["audio_streams"] = [{
            "index": n,
            "codec": a.get("codec_name"),
            "channels": _to_int(a.get("channels")),
            "channel_layout": a.get("channel_layout"),
            "sample_rate": _to_int(a.get("sample_rate")),
            "language": (a.get("tags") or {}).get("language"),
            "title": (a.get("tags") or {}).get("title"),
        } for n, a in enumerate(s for s in streams if s.get("codec_type") == "audio")]
    if fmt.get("format_name") in ("nut", "flv", "mpegts"):
        # NUT and FLV state no stream length, MPEG-TS one from a PES timestamp several AAC frames
        # before the sound's end (#762): each stream ends where its last packet does
        ends = _packet_ends(ffprobe, path, fmt)
        for key, s in (("video", video), ("audio", audio)):
            start = (out.get(key) or {}).get("start_time")
            if s and start is not None and ends.get(s.get("index"), start) > start:
                out[key]["duration"] = round(ends[s["index"]] - start, 6)
        if ends and not any(_to_float(s.get("duration")) for s in streams):  # NUT's is its last pts, not a length
            out["duration"] = round(max(ends.values()) - (out["start_time"] or 0.0), 6)
    if role == "input" and out.get("video") and out["video"].get("codec") \
            and os.path.splitext(path)[1].lower() not in _STILL_EXT:
        # a still (an overlay's logo, an insert card) is not a second picture source (#412 review)
        STATE.video_inputs.add(os.path.realpath(path))
    if role == "input" and out.get("audio_streams"):
        STATE.audio_inputs.add(os.path.realpath(path))
    if role == "input" and getattr(STATE, "first_input", None) is None:
        STATE.first_input = (path, len(out.get("audio_streams") or []),
                             (out.get("video") or {}).get("hdr10_static"), (out.get("video") or {}).get("bit_depth"),
                             track_layouts(out.get("audio_streams")))
    if role == "input" and out["timecode"].get("value") and getattr(STATE, "source_timecode", None) is None:
        STATE.source_timecode = (out["timecode"]["value"], duration)
    # what a source carries besides its picture and sound, for emit()'s source_carry comparison:
    # kept beside the probe, not in it, so no probe document changes
    lang = (audio.get("tags") or {}).get("language") if audio else None
    if role != "inspect":
        _CARRY[os.path.realpath(path)] = {
            "subtitles": len(subs),
            "chapters": len(raw.get("chapters") or []),
            "cover_art": sum(1 for s in streams if s.get("codec_type") == "video" and s.get("disposition", {}).get("attached_pic", 0)),
            # Matroska attachments (a subtitle track's fonts, A256) and the playable pictures beside
            # the one probe() describes, which a tool that writes one picture leaves out (A258)
            "attachments": sum(1 for s in streams if s.get("codec_type") == "attachment"),
            "video_streams": sum(1 for s in streams if s.get("codec_type") == "video"
                                 and not s.get("disposition", {}).get("attached_pic", 0)),
            "creation_time": 1 if any(k.lower() == "creation_time" for k in (fmt.get("tags") or {})) else 0,
            "audio_language": 1 if lang and lang.lower() != "und" else 0,
            "timecode": 1 if out["timecode"].get("value") else 0,
            "timecode_value": out["timecode"].get("value"),
            "audio_channels": (_to_int(audio.get("channels")) or 0) if audio else 0,
            "has_video": bool(video), "has_audio": bool(audio),
            # the guard on time-bearing items (emit.source_carry): the length, and where the chapters are
            "duration": out.get("duration"),
            "chapter_times": [(round(_to_float(c.get("start_time")) or 0.0, 2), round(_to_float(c.get("end_time")) or 0.0, 2))
                              for c in (raw.get("chapters") or [])],
        }
    return planned_input(path, out) if role == "input" else out


_CARRY: Dict[str, Dict[str, Any]] = {}


def probed_maps(meta: Optional[Dict[str, Any]], *, video: bool = True, audio: bool = True,
                audio_stream: int = 0, input_index: int = 0) -> List[str]:
    """`-map` arguments for the picture and sound probe() describes in `meta` (audio track
    `audio_stream` where a tool takes --audio-stream). A kind the file does not have is left out,
    so the same call serves a silent clip and an audio-only file."""
    out: List[str] = []
    if video and (meta or {}).get("video"):
        out += ["-map", f"{input_index}:{PROBED_VIDEO}"]
    if audio and (meta or {}).get("audio"):
        out += ["-map", f"{input_index}:a:{audio_stream}"]
    return out


def track_layouts(streams: "Optional[Sequence[Dict[str, Any]]]") -> str:
    """"mono, stereo": the channel layout of each of probe()'s audio_streams, in file order."""
    return ", ".join(s.get("channel_layout") or ("mono" if s.get("channels") == 1 else f"{s.get('channels') or '?'} channels") for s in streams or ())


def several_av_streams(meta: Optional[Dict[str, Any]]) -> bool:
    """True when FFmpeg's default stream selection could pick a picture or a sound other than the
    one probe() describes: more than one playable video stream or more than one audio stream."""
    counts = (meta or {}).get("stream_counts") or {}
    return (counts.get("video") or 0) > 1 or (counts.get("audio") or 0) > 1


def carry_inventory(path: str) -> "Optional[Dict[str, Any]]":
    """The carry-over items probe() last read off `path` (see emit()'s source_carry), or None."""
    return _CARRY.get(os.path.realpath(path)) if path else None


def _hdr10_static(ffprobe: str, path: str, stream: Dict[str, Any]) -> "Optional[Dict[str, Any]]":
    """A PQ stream's mastering display and content light level, from the stream (an mdcv/clli box,
    a Matroska colour element) or else its first frame (the HEVC SEI / AV1 metadata OBU): one
    frame is decoded when either part is missing or incomplete in the stream. Each part is taken
    from wherever it is complete first, the stream before the frame. Chromaticities are CIE 1931
    x/y, luminances cd/m2. None when it has neither."""
    out = _hdr10_parts(stream.get("side_data_list") or [])
    if len(out) < 2:
        # V:0, not v:0: an attached cover picture before the motion video has no HDR side data
        proc = run([ffprobe, "-v", "error", "-select_streams", "V:0", "-read_intervals", "%+#1", "-show_frames",
                    "-show_entries", "frame=side_data_list", "-of", "json", path], quiet=True, check=False)
        frames: List[Dict[str, Any]] = []
        if proc.returncode == 0:
            try:
                frames = json.loads(proc.stdout or "{}").get("frames") or []
            except ValueError:
                pass
        for k, v in _hdr10_parts((frames[0].get("side_data_list") or []) if frames else []).items():
            out.setdefault(k, v)
    return out or None


def _hdr10_parts(sides: Sequence[Dict[str, Any]]) -> Dict[str, Any]:
    """The complete parts in one side-data list: a mastering display with every field, a content
    light level with both values; an incomplete record counts as absent."""
    out: Dict[str, Any] = {}
    for sd in sides:
        kind = _side_kind(sd)
        if kind == "mastering" and "mastering_display" not in out:
            vals = {k: _ratio(sd.get(k)) for k in ("red_x", "red_y", "green_x", "green_y", "blue_x", "blue_y",
                                                    "white_point_x", "white_point_y", "min_luminance", "max_luminance")}
            if all(v is not None for v in vals.values()):
                out["mastering_display"] = {k: float(v) for k, v in vals.items()}
        elif kind == "light" and "content_light" not in out:
            mc, ma = _to_int(sd.get("max_content")), _to_int(sd.get("max_average"))
            if mc is not None and ma is not None:
                out["content_light"] = {"max_content": mc, "max_average": ma}
    return out


_STILL_EXT = (".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".gif", ".avif", ".heic")


def _ratio(v: Any) -> "Optional[Fraction]":
    """A side-data value such as "34000/50000" or "0/10000". Unlike _fraction() a zero is a value
    (a mastering display's minimum luminance may be 0 cd/m2); only a missing or malformed one is None."""
    try:
        f = Fraction(str(v))
    except (ValueError, ZeroDivisionError, TypeError):
        return None
    return f if f >= 0 else None


def _side_kind(sd: Dict[str, Any]) -> "Optional[str]":
    t = str(sd.get("side_data_type") or "")
    return "mastering" if t == "Mastering display metadata" else "light" if t == "Content light level metadata" else None


def _bit_depth(pix_fmt: Optional[str]) -> int:
    """Bits per component from a pixel format name. `"10" in pix` used to read yuv410p (4:1:0
    chroma) as 10-bit; the depth is the number that ends the name (before an le/be suffix):
    yuv420p10le -> 10, gbrp12be -> 12, gray16le -> 16, yuv410p / yuv420p / rgb24 -> 8."""
    m = re.search(r"(\d{1,2})(?:le|be)?$", pix_fmt or "")
    if not m:
        return 8
    n = int(m.group(1))
    if n in (24, 32):      # packed 8-bit rgb24/bgr32/rgb0 etc.
        return 8
    if n in (48, 64):      # packed 16-bit rgb48/rgba64
        return 16
    return n if 8 <= n <= 16 else 8


def keyframe_times(path: str, lo: float, hi: float, stream: str = "v:0") -> Optional[List[float]]:
    """Keyframe timestamps of `stream` read from lo to hi seconds (file time), ascending and as
    ffprobe prints them (microseconds). Read with -read_intervals so a long file is not scanned end
    to end; the read starts at the keyframe at or before lo, so the first may lie before it. None
    when ffprobe fails (unmeasured, not "no keyframes")."""
    # an interval's end is exclusive (6.1: a keyframe at exactly hi is not read), so read a
    # little past it and drop what lies beyond hi
    proc = run([require_tool("ffprobe"), "-v", "error", "-select_streams", stream, "-skip_frame", "nokey",
                "-read_intervals", f"{max(0.0, lo):.6f}%{hi + 0.01:.6f}", "-show_entries", "frame=pts_time",
                "-of", "csv=p=0", path], quiet=True, check=False)
    if proc.returncode != 0:
        return None
    out: List[float] = []
    for line in proc.stdout.splitlines():
        try:
            k = float(line.strip().rstrip(","))
        except ValueError:
            continue
        if k <= hi + 1e-6:
            out.append(k)
    return sorted(set(out))


def keyframes_near(path: str, t: float, window: float = 5.0) -> List[float]:
    """Video keyframe timestamps within +-window seconds of t (to the ms), ascending; empty when
    ffprobe cannot say (cut.py's best-effort hints; probe.py --keyframes-near uses keyframe_times)."""
    return sorted(set(round(k, 3) for k in keyframe_times(path, t - window, t + window) or []))


# frame timing: is a stream's frame rate really variable? (cut.py's VFR guard)
TIMING_WINDOWS = 5          # sampled windows per file, fewer on a short one
TIMING_WINDOW_SECONDS = 6
TIMING_MIN_DELTAS = 20      # fewer measured intervals than this is no evidence either way


def complete_pts(packets: Sequence[Dict[str, Any]]) -> List[Any]:
    """The pts of `packets` (as read, in decode order) whose frames are all there: those at or
    before the last dts read. A read that stops just after a frame stored ahead of the B-frames
    shown before it has missed those B-frames, and their gap would read as a dropped frame; every
    frame shown by the last dts was decoded by then, so it was read. (FFmpeg 9.0's interval reads
    measured whole on MP4; this keeps a demuxer that stops elsewhere from faking VFR.)"""
    dts = [p["dts"] for p in packets if isinstance(p.get("dts"), int)]
    pts = [p.get("pts") for p in packets]
    return pts if not dts else [t for t in pts if isinstance(t, int) and t <= max(dts)]


def classify_frame_timing(windows: Sequence[Sequence[Any]], time_base: Any) -> Dict[str, Any]:
    """Whether the frame timing in sampled windows is constant. `windows` are lists of pts in
    `time_base` ticks, the first starting at the file's first packet.

    Each window's pts are sorted (decode order stores B-frames out of sequence) and differenced,
    with repeats and missing values dropped. The file-start window also drops its first interval:
    an edit list or encoder priming can stretch it without the frame rate being variable.
    `sampled_cfr` needs every interval within one tick (at least 1 ms) of its window's median and
    the window medians to agree, so a single dropped or irregular frame is `vfr`. The tolerance
    never exceeds half a frame: a tick that coarse (AVI's 1/fps) cannot round an interval, and one
    tick of slack there would pass a dropped frame. Fewer than
    TIMING_MIN_DELTAS intervals is `inconclusive`. What happens between the windows is not seen."""
    result: Dict[str, Any] = {"measured": "inconclusive", "windows": len(windows), "deltas": 0}
    tick = _fraction(str(time_base)) if time_base else None
    if not tick or tick <= 0:
        return result
    per_window: List[List[float]] = []
    for i, pts in enumerate(windows):
        vals = sorted(float(p) for p in pts if isinstance(p, (int, float)) and math.isfinite(p))
        deltas = [(b - a) * float(tick) for a, b in zip(vals, vals[1:]) if b != a]
        per_window.append(deltas[1:] if i == 0 else deltas)
    per_window = [d for d in per_window if d]
    result["deltas"] = sum(len(d) for d in per_window)
    if result["deltas"] < TIMING_MIN_DELTAS:
        return result
    medians = [statistics.median(d) for d in per_window]
    tol = min(max(0.001, float(tick) + 1e-6), min(medians) / 2)
    steady = all(abs(x - m) <= tol for d, m in zip(per_window, medians) for x in d)
    result["measured"] = "sampled_cfr" if steady and max(medians) - min(medians) <= tol else "vfr"
    return result


def timing_window_starts(duration: float, start: float = 0.0) -> List[float]:
    """Up to TIMING_WINDOWS non-overlapping window starts spread over the file, the first on its
    first packet. -read_intervals takes timestamps, so a file that starts at 10 s is read from 10."""
    n = max(1, min(TIMING_WINDOWS, int((duration or 0.0) // TIMING_WINDOW_SECONDS)))
    span = (duration or 0.0) - TIMING_WINDOW_SECONDS
    return [round(start + (span * i / (n - 1) if n > 1 else 0.0), 3) for i in range(n)]


def measure_frame_timing(path: str, duration: Optional[float], start: float = 0.0) -> Dict[str, Any]:
    """classify_frame_timing over sampled windows of `path`'s first video stream that is not cover
    art (probe()'s choice): one packet-only ffprobe per window, no decoding. An interval read seeks
    back to the keyframe before its start and, given a relative end, ends that far past the
    keyframe -- on a long GOP every window read the file's first seconds -- so each window names
    its absolute end and keeps only the frames from its start. The first window does not seek at
    all: a seek to the start of an edit-listed MP4 skips its keyframe, stored before the start
    with a negative pts, and loses the frames that depend on it (seeks near the start behave
    erratically, so no margin is safe). The cost: a file whose video begins long after its first
    packet is demuxed, not decoded, up to the video start. An ffprobe failure is `inconclusive`."""
    ffprobe = require_tool("ffprobe")
    windows: List[List[Any]] = []
    time_base = None
    for i, t in enumerate(timing_window_starts(duration or 0.0, start)):
        proc = run([ffprobe, "-v", "error", "-select_streams", "V:0", "-show_packets",
                    "-show_entries", "packet=pts,dts,flags:stream=time_base", "-of", "json",
                    "-read_intervals", f"{t if i else ''}%{t + TIMING_WINDOW_SECONDS:.3f}", path], quiet=True, check=False)
        try:
            doc = json.loads(proc.stdout) if proc.returncode == 0 else None
        except ValueError:
            doc = None
        if not isinstance(doc, dict):
            return {"measured": "inconclusive", "windows": len(windows), "deltas": 0}
        time_base = time_base or ((doc.get("streams") or [{}])[0] or {}).get("time_base")
        tick = float(_fraction(str(time_base)) or 0) if time_base else 0.0
        packets = doc.get("packets") or []
        floor = t - 1e-6
        if i:
            # a seek into MPEG-TS lands mid-GOP, not on a keyframe: a frame stored before the
            # landing point is missing, which read as a dropped frame (a constant TS measured
            # `vfr`). Judge a seeked window from its first keyframe's presentation on.
            key = next((p.get("pts") for p in packets if "K" in str(p.get("flags", "")) and isinstance(p.get("pts"), int)), None)
            if key is not None:
                floor = max(floor, key * tick - 1e-6)
        windows.append([p for p in complete_pts(packets) if isinstance(p, int) and p * tick >= floor])
    return classify_frame_timing(windows, time_base)


def measured_level_dbfs(path: str, seconds: Optional[float] = 120.0,
                        audio_stream: Optional[int] = None) -> Optional[Dict[str, float]]:
    """Mean and peak level of the first `seconds` of audio (volumedetect), in dBFS; None if unmeasurable.
    Cheap enough to run once as a hint when a threshold-based tool found nothing. seconds=None
    measures the whole file; audio_stream picks the Nth audio stream (default: the first, the one
    probe() describes; FFmpeg's own choice was the track with the most channels)."""
    ffmpeg = require_tool("ffmpeg")
    head = ["-t", f"{seconds:.0f}"] if seconds is not None else []
    pick = ["-map", f"0:a:{audio_stream or 0}"]
    proc = run_analysis([ffmpeg, "-hide_banner", "-nostdin", *head, "-i", path, *pick, "-vn",
                         "-af", "volumedetect", "-f", "null", "-"], check=False)
    m_mean = re.search(r"mean_volume:\s*(-?[0-9.]+) dB", proc.stderr)
    m_max = re.search(r"max_volume:\s*(-?[0-9.]+) dB", proc.stderr)
    if not (m_mean and m_max):
        return None
    return {"mean_dbfs": float(m_mean.group(1)), "peak_dbfs": float(m_max.group(1))}


# Legal signal range of limited-range Y'CbCr (check.py --levels, color.py --legalize). Each standard
# is stated in percent of the nominal swing, so the code limits follow from the bit depth: 0 % luma is
# code 16 << (depth - 8), 100 % is 235 << (depth - 8); chroma's nominal swing is 16..240 (scaled the
# same way) around the midpoint. A sample is legal when its code lies inside [lo, hi] inclusive.
#   bt709     ITU-R BT.709 nominal range: luma 0..100 %, chroma 16..240 (8-bit) -- no excursion.
#   ebu-r103  EBU R 103 tolerance: luma -1 %..103 %, RGB components -5 %..105 %. Chroma is held to the
#             widest Cb/Cr an RGB triple inside -5 %..105 % can produce (|C| <= 0.55 of the RGB span,
#             i.e. 8-bit 5..251); RGB gamut itself is not measured here (a per-plane Y'CbCr count).
LEGAL_RANGES: Dict[str, Dict[str, Any]] = {
    "bt709": {"luma_pct": (0.0, 100.0), "chroma_half_swing": 0.5,
              "reference": "ITU-R BT.709 nominal range: luma 16-235, chroma 16-240 (8-bit; 10-bit 64-940 / 64-960)"},
    "ebu-r103": {"luma_pct": (-1.0, 103.0), "chroma_half_swing": 0.55,
                 "reference": "EBU R 103 tolerance: luma -1 %..103 % (8-bit 14-241), chroma as far as RGB -5 %..105 % "
                              "reaches (8-bit 5-251)"},
}
LEGAL_RANGE_CHOICES = sorted(LEGAL_RANGES)


def legal_limits(standard: str, bit_depth: int = 8) -> Dict[str, Tuple[int, int]]:
    """{"y": (lo, hi), "c": (lo, hi)}: the inclusive legal code range of a limited-range sample at
    `bit_depth`. A limit that falls between two codes is rounded inward (the code past it is out)."""
    spec = LEGAL_RANGES[standard]
    scale = 1 << (max(8, int(bit_depth)) - 8)
    black, white = 16 * scale, 235 * scale
    span = white - black
    p_lo, p_hi = spec["luma_pct"]
    y = (math.ceil(black + span * p_lo / 100.0 - 1e-9), math.floor(white + span * (p_hi - 100.0) / 100.0 + 1e-9))
    mid, cspan = 128 * scale, 224 * scale
    half = spec["chroma_half_swing"] * cspan
    c = (max(0, math.ceil(mid - half - 1e-9)), min((256 * scale) - 1, math.floor(mid + half + 1e-9)))
    return {"y": y, "c": c}


_COMPONENT_DEPTHS: Dict[str, int] = {}


def component_depth(pix_fmt: Optional[str]) -> int:
    """Bits per luma sample of `pix_fmt`, from ffmpeg's own pixel-format table (`-pix_fmts`,
    BIT_DEPTHS column): the depth the planes really hold, which the name does not always say --
    nv12 is 8-bit 4:2:0 (the 12 is bits per pixel), p010le is 10-bit. Falls back to _bit_depth()
    when ffmpeg does not list the format."""
    name = str(pix_fmt or "")
    if not _COMPONENT_DEPTHS:
        proc = run_analysis([require_tool("ffmpeg"), "-hide_banner", "-pix_fmts"], check=False)
        for line in (proc.stdout or "").splitlines():
            cols = line.split()
            if len(cols) == 5 and re.fullmatch(r"\d+(?:-\d+)*", cols[4]):
                _COMPONENT_DEPTHS[cols[1]] = int(cols[4].split("-")[0])
    return _COMPONENT_DEPTHS.get(name) or _bit_depth(name)


def _metadata_frames(text: str, keys: Optional[frozenset] = None) -> List[Tuple[float, Dict[str, float]]]:
    """metadata=print's output: one (pts_time, {key: value}) per `frame:` block, signalstats keys only
    (only those in `keys` when given: signalstats prints ~25 per frame and an hour is 100k frames)."""
    frames: List[Tuple[float, Dict[str, float]]] = []
    for line in text.splitlines():
        if line.startswith("frame:"):
            m = re.search(r"pts_time:\s*(-?[0-9.]+|nan)", line)
            t = float(m.group(1)) if m and m.group(1) != "nan" else float("nan")
            frames.append((t, {}))
        elif "lavfi.signalstats." in line and "=" in line and frames:
            key, val = line.split("lavfi.signalstats.", 1)[1].split("=", 1)
            key = key.strip()
            if keys is not None and key not in keys:
                continue
            try:
                frames[-1][1][key] = float(val)
            except ValueError:
                pass
    return frames


# the signalstats keys measure_signal_range reads: the frame's own extremes and BRNG, and the mask's means
_OWN_KEYS = frozenset({"BRNG", "YMIN", "YMAX", "UMIN", "UMAX", "VMIN", "VMAX"})
_MASK_KEYS = frozenset({"YAVG", "UAVG", "VAVG"})


def measure_signal_range(path: str, standard: str, window: float = 10.0,
                         bit_depth: Optional[int] = None, pix_fmt: Optional[str] = None) -> Optional[Dict[str, Any]]:
    """Share of luma and chroma samples outside `standard`'s legal range, per clip and per `window`
    seconds, plus min/max Y/U/V, from one decode of every frame of the first video stream.

    The count is exact, not sampled from a histogram: each plane goes through lutyuv, which maps an
    out-of-range code to the depth's top code (255 at 8 bits) and every other code to 0, and
    signalstats' mean of that mask is the top code x the out-of-range share of that plane in that frame. Chroma planes are
    counted at their own (subsampled) resolution, so "chroma" is the share of Cb and Cr samples. A
    second signalstats ahead of the mask reads the frame's own MIN/MAX and BRNG (the share of pixels
    with any component outside the BT.601/709 nominal range, signalstats' fixed limits). Every frame
    holds the same number of samples, so a clip's share is the mean of its frames' shares.

    The limits and the mask use `bit_depth`, or else the depth of `pix_fmt`'s planes
    (component_depth(): nv12 is 8-bit, not 12). None when the measurement is not whole: nothing
    decoded, ffmpeg failed part-way (a share from the frames read before the failure would grade a
    file nobody measured to the end), or the two passes counted different frames."""
    if standard not in LEGAL_RANGES:
        die(f"unknown legal range {standard!r}; choose from {', '.join(LEGAL_RANGE_CHOICES)}")
    import tempfile
    from _common.decision import escape_filter_path
    ffmpeg = require_tool("ffmpeg")
    depth = int(bit_depth or component_depth(pix_fmt))
    lim = legal_limits(standard, depth)
    (ylo, yhi), (clo, chi) = lim["y"], lim["c"]
    top = (1 << depth) - 1  # a literal: lutyuv's own maxval is 235 for limited-range luma, 240 for chroma
    out = str(top) + "*(lt(val\\,{lo})+gt(val\\,{hi}))"
    mask = (f"lutyuv=y='{out.format(lo=ylo, hi=yhi)}':u='{out.format(lo=clo, hi=chi)}'"
            f":v='{out.format(lo=clo, hi=chi)}'")
    with tempfile.TemporaryDirectory(prefix="ffskill_levels_") as tmp:
        stats_file = os.path.join(tmp, "stats.txt")
        pre, head = seek_args(path, 0.0)  # each frame's time on the file's clock, where look --at reads it (#766)
        vf = (f"{head}signalstats=stat=brng,metadata=print:file={escape_filter_path(stats_file)},"
              f"{mask},signalstats,metadata=print:file=-")
        cmd = [ffmpeg, "-hide_banner", "-nostdin", *pre, "-i", path, "-map", f"0:{PROBED_VIDEO}", "-an", "-sn", "-dn", "-vf", vf, "-f", "null", "-"]
        proc = run_analysis(cmd, check=False, record=True)
        try:
            with open(stats_file, encoding="utf-8", errors="replace") as f:
                own = _metadata_frames(f.read(), _OWN_KEYS)
        except OSError:
            own = []
    masks = _metadata_frames(proc.stdout or "", _MASK_KEYS)
    if proc.returncode != 0 or not own or len(own) != len(masks):
        return None
    rows: List[Dict[str, Any]] = []
    for (t, s), (_, m) in zip(own, masks, strict=True):
        y, u, v = (m.get(k, 0.0) / top * 100.0 for k in ("YAVG", "UAVG", "VAVG"))
        rows.append({"t": t if t == t else None, "y": y, "u": u, "v": v, "brng": s.get("BRNG", 0.0) * 100.0,
                     "min": {k: s.get(k.upper() + "MIN") for k in "yuv"}, "max": {k: s.get(k.upper() + "MAX") for k in "yuv"}})

    def summary(frames: List[Dict[str, Any]]) -> Dict[str, Any]:
        k = len(frames)
        share = {p: sum(f[p] for f in frames) / k for p in ("y", "u", "v", "brng")}
        worst = max(frames, key=lambda f: max(f["y"], (f["u"] + f["v"]) / 2))
        def ext(which: str, fn: Any) -> Dict[str, Any]:
            vals = {p: [f[which][p] for f in frames if f[which][p] is not None] for p in "yuv"}
            return {p: (int(fn(v)) if v else None) for p, v in vals.items()}
        return {"frames": k,
                "out_of_range_pct": {"y": round(share["y"], 4), "u": round(share["u"], 4), "v": round(share["v"], 4),
                                     "chroma": round((share["u"] + share["v"]) / 2, 4)},
                "brng_pct": round(share["brng"], 4),
                "worst_frame": {"time": None if worst["t"] is None else round(worst["t"], 3),
                                "y_pct": round(worst["y"], 4), "chroma_pct": round((worst["u"] + worst["v"]) / 2, 4)},
                "min": ext("min", min), "max": ext("max", max)}

    doc = {"standard": standard, "reference": LEGAL_RANGES[standard]["reference"], "bit_depth": depth,
           "legal": {"y": list(lim["y"]), "c": list(lim["c"])}, "window_seconds": window, **summary(rows)}
    windows: List[Dict[str, Any]] = []
    if window and window > 0:
        buckets: Dict[int, List[Dict[str, Any]]] = {}
        for i, f in enumerate(rows):
            buckets.setdefault(int((f["t"] if f["t"] is not None else i) // window), []).append(f)
        for idx in sorted(buckets):
            w = summary(buckets[idx])
            windows.append({"start": round(idx * window, 3), "end": round((idx + 1) * window, 3), **w})
    doc["windows"] = windows
    return doc


def refuse_not_a_still(path: str, meta: Dict[str, Any], flag: str, instead: str) -> None:
    """`flag` takes a still image and is read with `-loop 1`, an option of the image demuxers only:
    a video or a GIF (one frame or many: the gif demuxer has no such option) given there failed as
    "Option loop not found" / "Option framerate not found", naming neither the file nor the flag
    (#404). `instead` says what takes a video."""
    fmt = str(meta.get("format") or "")
    if STATE.dry_run and meta.get("dry_run"):
        return  # a pending input: nothing was read
    if fmt == "image2" or fmt.endswith("_pipe"):
        return
    if fmt == "gif":
        die(f"{flag} {path} is a GIF, and {flag} reads a still image through the image demuxers, which do not "
            "open GIF: convert it to PNG first (`look.py FILE --at 0 -o still.png` writes its first frame)", kind="input")
    length = meta.get("duration")
    die(f"{flag} {path} is not a still image: it is a {fmt.split(',')[0] or 'media'} file"
        + (f" ({length:.3f}s)" if length else "") + f", and {flag} is read as one picture", kind="input", hint=instead)


def is_still_input(meta: Dict[str, Any]) -> bool:
    """A probe document of one picture read by an image demuxer (_is_still()'s rule, on the
    document): a still given where a clip is taken. Read with a plain `-i` it is one frame, so a
    tool that shows it for a while opens it with still_loop_args() (#510)."""
    fmt = str((meta or {}).get("format") or "")
    return not (meta or {}).get("dry_run") and (fmt == "image2" or fmt.endswith("_pipe"))


def still_loop_args(path: str, seconds: float) -> List[str]:
    """The input options that show a still picture for `seconds`: `-loop 1` repeats its one frame
    (the image demuxers' option) and `-t` ends the repeat, so the input is bounded."""
    return ["-loop", "1", *still_input_args(path), "-t", f"{max(seconds, 0.001):.3f}"]


def analyze_levels(path: str, seconds: float = 20.0) -> Dict[str, Any]:
    """Sample luma/saturation statistics (signalstats) and guess whether the picture is Log-encoded.

    Log gammas (S-Log3, V-Log, C-Log, HLG-looking flat profiles) put black around 90-95/255 and
    white below ~235 with low saturation: the image looks grey and flat but is tagged as plain SDR.
    """
    ffmpeg = require_tool("ffmpeg")
    cmd = [ffmpeg, "-hide_banner", "-nostdin", "-t", f"{seconds:.1f}", "-i", path, "-map", f"0:{PROBED_VIDEO}", "-an",
           "-vf", "fps=2,signalstats,metadata=print:file=-", "-f", "null", "-"]
    proc = run_analysis(cmd, check=False)
    vals: Dict[str, List[float]] = {}
    for line in proc.stdout.splitlines():
        if "lavfi.signalstats." in line and "=" in line:
            key, val = line.split("lavfi.signalstats.", 1)[1].split("=", 1)
            try:
                vals.setdefault(key, []).append(float(val))
            except ValueError:
                pass
    if not vals.get("YAVG"):
        return {"error": "no frames analysed"}
    def mean(k: str) -> float:
        v = vals.get(k) or [0.0]
        return sum(v) / len(v)
    ymin, ymax, yavg, sat = min(vals.get("YMIN") or [0]), max(vals.get("YMAX") or [255]), mean("YAVG"), mean("SATAVG")
    # signalstats reports in the planes' own depth (at most 16: a float picture is read as 16-bit);
    # normalise everything to an 8-bit scale. The depth is the pixel format's, not guessed from the
    # values: a dark 10-bit picture stays under code 255 and read as a flat Log one
    pix_fmt = ((probe(path, "inspect", required=False) or {}).get("video") or {}).get("pix_fmt")
    scale = 1.0 / (1 << (min(max(component_depth(pix_fmt), 8), 16) - 8))
    ymin, ymax, yavg, sat = ymin * scale, ymax * scale, yavg * scale, sat * scale
    # 5th/95th percentile of per-frame lows/highs is more robust than the absolute min/max
    lows = sorted(x * scale for x in (vals.get("YLOW") or vals.get("YMIN") or [0]))
    highs = sorted(x * scale for x in (vals.get("YHIGH") or vals.get("YMAX") or [255]))
    p_low = lows[len(lows) // 20]
    p_high = highs[-1 - len(highs) // 20]
    looks_log = p_low >= 64 and p_high <= 235 and sat < 40
    return {
        "scale": "8-bit equivalent",
        "y_min": round(ymin, 1), "y_max": round(ymax, 1), "y_avg": round(yavg, 1), "y_low_p5": round(p_low, 1), "y_high_p95": round(p_high, 1),
        "saturation_avg": round(sat, 1),
        "looks_like_log": looks_log,
        "note": ("flat, low-contrast, desaturated picture tagged as SDR: probably a Log profile (S-Log/V-Log/C-Log). "
                 "Apply the camera's conversion LUT with color.py --lut" if looks_log else "contrast and saturation look like normal display-referred SDR"),
    }


def _packet_ends(ffprobe: str, path: str, fmt: Dict[str, Any]) -> Dict[int, float]:
    """Where each stream's packets end (the largest pts plus duration) in the file's last 10 s, by
    stream index; {} when the file states no length or the read fails."""
    start, length = _to_float(fmt.get("start_time")) or 0.0, _to_float(fmt.get("duration"))
    if length is None:
        return {}
    proc = run([ffprobe, "-v", "error", "-read_intervals", "%.3f%%" % max(0.0, start + length - 10.0), "-show_entries",
                "packet=stream_index,pts_time,duration_time", "-of", "csv=p=0", path], quiet=True, check=False)
    ends: Dict[int, float] = {}
    for line in (proc.stdout or "").splitlines() if proc.returncode == 0 else ():
        try:
            index, pts, dur = line.split(",")[:3]
            index, end = int(index), float(pts) + (float(dur) if dur not in ("", "N/A") else 0.0)
        except ValueError:
            continue
        if math.isfinite(end):
            ends[index] = max(end, ends.get(index, end))
    return ends


def _tag_seconds(value: Any) -> "Optional[float]":
    """A Matroska DURATION tag ("00:00:04.008000000") in seconds, or None."""
    try:
        if "-" in str(value):  # "-00:00:01": int("-00") is 0, so the sign would be lost
            return None
        h, m, sec = str(value).split(":")
        seconds = int(h) * 3600 + int(m) * 60 + float(sec)
    except (TypeError, ValueError):
        return None
    # float() reads "nan" and "inf": a length that is not a finite, non-negative number is none
    return seconds if math.isfinite(seconds) and seconds >= 0 else None


def _to_float(v: Any) -> Optional[float]:
    try:
        return float(v) if v is not None else None
    except (TypeError, ValueError):
        return None


def _to_int(v: Any) -> Optional[int]:
    try:
        return int(v) if v is not None else None
    except (TypeError, ValueError):
        return None


def _fraction(v: Optional[str]) -> Optional[Fraction]:
    if not v or v in ("0/0", "0"):
        return None
    try:
        f = Fraction(v)
        return f if f > 0 else None
    except (ValueError, ZeroDivisionError):
        return None


def _sar_string(v: Optional[str]) -> str:
    """ffprobe's sample_aspect_ratio as "N:D", "1:1" when unset (0:1, N/A, missing)."""
    f = _fraction((v or "").replace(":", "/"))
    return f"{f.numerator}:{f.denominator}" if f else "1:1"


def pixel_aspect(video: Optional[Dict[str, Any]]) -> Fraction:
    """The stored pixel's width over its height (the SAR); 1 when the stream does not say."""
    return _fraction(str((video or {}).get("sample_aspect_ratio") or "").replace(":", "/")) or Fraction(1)


def _square_size(video: Optional[Dict[str, Any]]) -> "Tuple[int, int, Fraction]":
    """(width, height, SAR) of the frame the filter graph receives: rotation applied (ffmpeg
    autorotates on decode, and its transpose turns the SAR over too), pixels not yet squared."""
    video = video or {}
    w, h = int(video.get("width") or 0), int(video.get("height") or 0)
    sar = pixel_aspect(video)
    if video.get("rotation") in (90, -90, 270, -270):
        w, h, sar = h, w, 1 / sar
    return w, h, sar


def display_size(video: Optional[Dict[str, Any]]) -> "Tuple[int, int]":
    """The displayed frame in square pixels: rotation applied, and a non-square-pixel picture
    widened or narrowed to its display aspect at its own height (1440x1080 at 4:3 is 1920x1080,
    720x480 at 8:9 is 640x480). It is the frame square_pixels() hands the rest of a graph, so a
    tool sizes, places and draws in it. 0x0 when unknown (a dry run's pending input)."""
    w, h, sar = _square_size(video)
    if w and h and sar != 1:
        w = max(2, int(round(w * sar / 2)) * 2)
    return w, h


def square_pixels(video: Optional[Dict[str, Any]]) -> str:
    """The filter that makes a non-square-pixel picture square at its display aspect
    ("scale=640:360,setsar=1"), or "" when the pixels are square already. A tool that scales,
    crops, places or draws starts its video chain with it, so every such tool agrees on one
    frame (display_size()) and nothing is squashed or drawn stretched (#411). Tools that only
    re-encode keep the stored size and its SAR, which the encoder writes through."""
    w, h, sar = _square_size(video)
    if not (w and h) or sar == 1:
        return ""
    dw, dh = display_size(video)
    return f"scale={dw}:{dh},setsar=1"


def square_pixels_note(video: Optional[Dict[str, Any]], what: str = "the input") -> Optional[str]:
    """The notes line for a square_pixels() scale, or None when there is none."""
    if not square_pixels(video):
        return None
    w, h, _ = _square_size(video)
    dw, dh = display_size(video)
    return (f"{what} stores non-square pixels (SAR {(video or {}).get('sample_aspect_ratio')}): "
            f"its {w}x{h} picture was scaled to {dw}x{dh} square pixels, its display aspect")


def _is_still(fmt: Dict[str, Any], video: Dict[str, Any]) -> bool:
    """A single picture read by an image demuxer (image2, jpeg_pipe, png_pipe, ...)."""
    name = fmt.get("format_name") or ""
    return name == "image2" or name.endswith("_pipe")


def _still_rotation(path: str) -> int:
    """The display rotation of a still's first decoded frame (an EXIF Orientation), 0 if none."""
    proc = run([require_tool("ffprobe"), "-v", "error", *still_input_args(path), "-select_streams", "v:0",
                "-read_intervals", "%+#1", "-show_entries", "frame_side_data=rotation", "-of", "json", path],
               quiet=True, check=False)
    try:
        frames = json.loads(proc.stdout or "{}").get("frames") or []
        for sd in (frames[0].get("side_data_list") or []) if frames else []:
            if "rotation" in sd:
                return int(round(float(sd["rotation"])))
    except (ValueError, TypeError, AttributeError):
        pass
    return 0


def _aspect_string(w: Optional[int], h: Optional[int]) -> Optional[str]:
    if not w or not h:
        return None
    f = Fraction(w, h)
    return f"{f.numerator}:{f.denominator}"


# --------------------------------------------------------------- structure detectors (1.16)
# silencedetect and scdet, lifted out of silence.py and scenes.py byte-for-byte in 1.16.0 so that
# metadata.py --auto-chapters can measure structure without importing another tool (no script in
# scripts/ imports a sibling tool; only the _-prefixed modules are shared). silence.py and
# scenes.py import them back from here, so their behaviour is unchanged.

SIL_RE = re.compile(r"silence_(start|end): ([0-9.]+)")


def detect_silences(path: str, threshold: float, min_silence: float) -> "List[Tuple[float, float]]":
    if dry_run_input_pending(path):
        return []
    ffmpeg = require_tool("ffmpeg")
    # the file's clock, as decode_pcm_mono() reads it: on an MPEG-TS/PS the demuxer would
    # otherwise count from the sound's first sample, which is late when the sound starts last (#787)
    cmd = [ffmpeg, "-hide_banner", "-nostdin", "-copyts", "-i", path, "-map", f"0:{PROBED_AUDIO}", "-vn",
           "-af", f"{sound_clock(probe(path, required=False))},silencedetect=noise={threshold}dB:d={min_silence}",
           "-f", "null", "-"]
    proc = run_analysis(cmd, check=False, record=True)
    if proc.returncode != 0:
        die(f"silencedetect failed:\n{proc.stderr.strip()[-800:]}", kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr))
    silences: "List[Tuple[float, float]]" = []
    start = None
    for kind, val in SIL_RE.findall(proc.stderr):
        if kind == "start":
            start = float(val)
        elif start is not None:
            silences.append((start, float(val)))
            start = None
    if start is not None:  # silence runs to the end
        silences.append((start, float("inf")))
    return silences


# 2.3.0's silence threshold: a track whose whole-file peak is at or below this is digital
# silence (join.py / audio.py --silence-threshold default, check.py's audio row).
SILENT_PEAK_DBFS = -50.0

# check.py --content thresholds (docs/design-decisions.md "check.py --content").
CONTENT_BLACK_PIX_TH = 0.10      # blackdetect pixel threshold (share of the luma range)
CONTENT_MIN_SPAN = 0.1           # blackdetect minimum run, seconds
CONTENT_FREEZE_NOISE = "-60dB"   # freezedetect noise tolerance
CONTENT_FREEZE_MIN = 0.5         # freezedetect minimum run, seconds
CONTENT_SILENCE_MIN = 0.5        # silencedetect minimum run, seconds
# 2.17: a dropout is a short run of (near) digital silence with sound on both sides -- a join
# that lost its audio, a glitched decode. Far quieter than the silence row's -50 dB, so a
# recording's own pauses (room tone) do not count; a noise gate does produce them, which is
# why the row only ever WARNs.
CONTENT_DROPOUT_DB = -80.0
CONTENT_DROPOUT_MIN, CONTENT_DROPOUT_MAX = 0.02, 1.0   # seconds
CONTENT_DROPOUT_EDGE = 0.05      # a gap this close to the start or end is a lead-in/out, not a dropout
CONTENT_DROPOUT_PAD = 2.0        # zeros appended before the dropout pass; > MAX, so a tail that runs into it never counts

# 2.23: a flash is one frame that differs from both of its neighbours while they match each other
# (a stray frame from another shot, a white or black frame at a join, a decode glitch). Measured on
# 64x36 grey frames as the mean absolute luma difference (0-255): moving footage stays at a few
# units, a cut or a flash moves the whole frame by tens.
CONTENT_FLASH_JUMP = 12.0        # both steps into and out of the frame are at least this
CONTENT_FLASH_RETURN = 0.25      # ...and the frames either side differ by at most this share of the smaller step
CONTENT_FLAT_STD = 4.0           # first frame: luma standard deviation (0-255) below this is one flat colour
_DIFF_W, _DIFF_H = 64, 36

_BLACK_RE = re.compile(r"black_start:\s*([0-9.]+)\s+black_end:\s*([0-9.]+)")
_FREEZE_RE = re.compile(r"lavfi\.freezedetect\.freeze_(start|end):\s*([0-9.]+)")


def detect_content(path: str, duration: float, *, video: bool = True, audio: bool = True) -> Dict[str, Any]:
    """One decode pass of blackdetect + freezedetect (video) and silencedetect (audio, at
    SILENT_PEAK_DBFS). Returns {"black": [(s, e)], "frozen": [(s, e)], "silence": [(s, e)]}
    with open-ended spans closed at `duration`; a key is absent when its stream is. {} when the
    input is a pending dry-run placeholder."""
    if dry_run_input_pending(path) or not (video or audio):
        return {}
    ffmpeg = require_tool("ffmpeg")
    cmd = [ffmpeg, "-hide_banner", "-nostdin", "-i", path]
    if video:
        cmd += ["-map", "0:V:0", "-vf", f"blackdetect=d={CONTENT_MIN_SPAN}:pix_th={CONTENT_BLACK_PIX_TH},"
                f"freezedetect=n={CONTENT_FREEZE_NOISE}:d={CONTENT_FREEZE_MIN}"]
    if audio:
        cmd += ["-map", "0:a:0", "-af", f"silencedetect=noise={SILENT_PEAK_DBFS:g}dB:d={CONTENT_SILENCE_MIN}"]
    proc = run_analysis(cmd + ["-f", "null", "-"], check=False, record=True)
    if proc.returncode != 0:
        die(f"content detection failed:\n{proc.stderr.strip()[-800:]}", kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr))
    end = max(duration, 0.0)
    out: Dict[str, Any] = {}
    if video:
        out["black"] = [(float(a), min(float(b), end) if end else float(b)) for a, b in _BLACK_RE.findall(proc.stderr)]
        frozen: "List[Tuple[float, float]]" = []
        start = None
        for kind, val in _FREEZE_RE.findall(proc.stderr):
            if kind == "start":
                start = float(val)
            elif start is not None:
                frozen.append((start, float(val)))
                start = None
        if start is not None:
            frozen.append((start, end))
        out["frozen"] = frozen
    if audio:
        sil: "List[Tuple[float, float]]" = []
        start = None
        for kind, val in SIL_RE.findall(proc.stderr):
            if kind == "start":
                start = float(val)
            elif start is not None:
                sil.append((start, min(float(val), end) if end else float(val)))
                start = None
        if start is not None:
            sil.append((start, end))
        out["silence"] = sil
        out["dropouts"] = _detect_dropouts(path, end)
    return out


def _detect_dropouts(path: str, end: float) -> "List[Tuple[float, float]]":
    """Short (near) digital-silence gaps inside the first audio stream: one audio-only pass
    (silencedetect at CONTENT_DROPOUT_DB). A second silencedetect in the main pass would log
    under the same name as the silence row's, so its lines could not be told apart. The audio
    is padded with CONTENT_DROPOUT_PAD s of zeros first: a silent tail of audio that ends before
    the container does then runs into the pad and is too long to count, instead of closing at
    the audio's EOF and passing the container-duration edge test."""
    # -copyts and the shift: on an MPEG-TS/PS a sound-only decode counts from the sound's own start (#787)
    proc = run_analysis([require_tool("ffmpeg"), "-hide_banner", "-nostdin", "-copyts", "-i", path, "-map", "0:a:0", "-af",
                         f"{sound_clock(probe(path, required=False))},apad=pad_dur={CONTENT_DROPOUT_PAD:g},"
                         f"silencedetect=noise={CONTENT_DROPOUT_DB:g}dB:d={CONTENT_DROPOUT_MIN}", "-f", "null", "-"],
                        check=False, record=True)
    if proc.returncode != 0:
        die(f"dropout detection failed:\n{proc.stderr.strip()[-800:]}", kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr))
    gaps: "List[Tuple[float, float]]" = []
    start = None
    for kind, val in SIL_RE.findall(proc.stderr):
        if kind == "start":
            start = float(val)
        elif start is not None:
            s, e = start, float(val)
            start = None
            inside = s > CONTENT_DROPOUT_EDGE and (not end or e < end - CONTENT_DROPOUT_EDGE)
            if inside and CONTENT_DROPOUT_MIN <= e - s <= CONTENT_DROPOUT_MAX:
                gaps.append((s, e))
    return gaps  # a gap still open at the end is a tail, never a dropout


def detect_flashes(path: str) -> "Optional[List[int]]":
    """Frame indexes of single-frame flashes in the first video stream: frame n differs from n-1 and
    from n+1 by at least CONTENT_FLASH_JUMP while n-1 and n+1 differ by at most
    CONTENT_FLASH_RETURN of the smaller step. One video-only pass; ffmpeg reduces each frame to
    three 16-bit numbers (|f[n]-f[n-1]| and the two clipped halves of f[n]-f[n-2]): 6 bytes a
    frame in the captured output (1.3 MB for an hour at 60 fps), read in place. The caller turns an index into a time;
    the comparison itself needs no frame rate. None when no frame decoded or the pass failed
    (nothing was compared; a failure is also a flash_pass_failed warning)."""
    if dry_run_input_pending(path):
        return []
    graph = (f"[0:V:0]scale={_DIFF_W}:{_DIFF_H}:flags=area,format=gray16le,split=3[a][b][c];"
             "[a]tblend=all_mode=difference,scale=1:1:flags=area[d];"
             "[b]tmix=frames=3:weights='-1 0 1':scale=1,scale=1:1:flags=area[p];"
             "[c]tmix=frames=3:weights='1 0 -1':scale=1,scale=1:1:flags=area[q];"
             "[d][p][q]hstack=inputs=3")
    proc = run_analysis([require_tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-nostdin", "-i", path,
                         "-filter_complex", graph, "-fps_mode", "passthrough", "-f", "rawvideo", "-"],
                        check=False, text=False, record=True)
    if proc.returncode != 0:
        # an unmeasured row, not the end of the report: the other content rows stand
        warn("flash detection failed: " + (proc.stderr.decode(errors="replace").strip().splitlines() or ["ffmpeg exited " + str(proc.returncode)])[-1][:300],
             "flash_pass_failed")
        return None
    # tblend has no output for frame 0, so record r is frame r+1: a zero record in front puts
    # every value at its own frame's index. passthrough keeps the rawvideo muxer from padding a
    # constant rate, which repeated records over timestamp gaps (a repeat is a zero step, and a
    # flash before a gap went unreported)
    if len(proc.stdout) < 6:
        return None
    data = bytes(6) + proc.stdout
    n = len(data) // 6

    def record(i: int) -> "Tuple[float, float]":
        """(|f[i] - f[i-1]|, |f[i] - f[i-2]|), 0-255; read from the buffer, never kept per frame."""
        d, p, q = (int.from_bytes(data[i * 6 + k:i * 6 + k + 2], "little") / 256.0 for k in (0, 2, 4))
        return d, p + q

    flashes = []
    into = record(1)[0] if n > 1 else 0.0
    for i in range(1, n - 1):
        out, back = record(i + 1)
        if into >= CONTENT_FLASH_JUMP and out >= CONTENT_FLASH_JUMP and back <= CONTENT_FLASH_RETURN * min(into, out):
            flashes.append(i)
        into = out
    return flashes


def presentation_times(path: str, start: float) -> "List[float]":
    """The presentation time of every frame of the first video stream (attached pictures
    excluded), in order: its packets' pts sorted, those before the stream's own start (an edit
    list's hidden pre-roll, never shown) dropped. From packets, so no decode. [] when unreadable,
    also when one packet has no pts: skipping it would shift every later time onto the wrong frame."""
    proc = run([require_tool("ffprobe"), "-v", "error", "-select_streams", "V:0", "-show_entries", "packet=pts_time",
                "-of", "csv=p=0", path], quiet=True, check=False)
    times = []
    for line in (proc.stdout or "").split() if proc.returncode == 0 else []:
        try:
            times.append(float(line.split(",")[0]))
        except ValueError:
            return []
    return sorted(t for t in times if t >= start - 1e-6)


def first_frame_stats(path: str) -> "Optional[Tuple[float, float]]":
    """(mean, standard deviation) of the first frame's luma, 0-255, at 64x36; None when it does
    not decode or the input is a pending dry-run placeholder."""
    if dry_run_input_pending(path):
        return None
    proc = run_analysis([require_tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-nostdin", "-i", path,
                         "-map", "0:V:0", "-frames:v", "1", "-vf", f"scale={_DIFF_W}:{_DIFF_H}:flags=area,format=gray",
                         "-f", "rawvideo", "-"], check=False, text=False, record=True)
    px = list(proc.stdout[:_DIFF_W * _DIFF_H])
    if proc.returncode != 0 or len(px) < _DIFF_W * _DIFF_H:
        return None
    return statistics.fmean(px), statistics.pstdev(px)


SCORE_RE = re.compile(r"frame:(\d+)\s+pts:\d+\s+pts_time:([0-9.]+)")


def detect_scenes(path: str, threshold: float, min_len: float, duration: float, ratio: float = 3.0) -> "List[float]":
    """Scene cuts = frames whose scdet score is above `threshold` AND stands out from its
    neighbourhood (score > ratio x median of the surrounding +-12 frames). Sustained motion,
    flashes and fast pans raise the score on many consecutive frames and are rejected;
    a real cut is a one-frame spike. On real footage this roughly doubles precision at
    equal recall compared with the raw scdet threshold."""
    ffmpeg = require_tool("ffmpeg")
    pre, head = seek_args(path, 0.0)  # on the file's clock: a cut is a time a cut.py --start names (#766)
    proc = run_analysis([ffmpeg, "-hide_banner", "-nostdin", *pre, "-i", path, "-map", f"0:{PROBED_VIDEO}", "-an", "-vf",
                         head + "scale=320:-2,scdet=threshold=0,metadata=print:file=-", "-f", "null", "-"])
    # No `sc_pass=1` on scdet: it may drop the frames under the threshold, and a cut beside a still
    # scene then fails the ratio test (#146). Scores are indexed by frame number and a frame the
    # filter did not report counts as 0, so dropped frames cannot shift the neighbourhood.
    by_frame: "Dict[int, Tuple[float, float]]" = {}
    cur = None
    for line in proc.stdout.splitlines():
        m = SCORE_RE.match(line)
        if m:
            cur = (int(m.group(1)), float(m.group(2)))
            continue
        if line.startswith("lavfi.scd.score=") and cur is not None:
            try:
                by_frame[cur[0]] = (cur[1], float(line.split("=", 1)[1]))
            except ValueError:
                pass
    cuts = [0.0]
    if not by_frame:
        return cuts
    n_frames = max(by_frame) + 1
    times: "List[float]" = [by_frame[i][0] if i in by_frame else -1.0 for i in range(n_frames)]
    scores: "List[float]" = [by_frame[i][1] if i in by_frame else 0.0 for i in range(n_frames)]
    w = 12
    for i, sc in enumerate(scores):
        if sc < threshold:
            continue
        lo, hi = max(0, i - w), min(len(scores), i + w + 1)
        neigh = sorted(scores[lo:i] + scores[i + 1:hi])
        med = neigh[len(neigh) // 2] if neigh else 0.0
        if sc < ratio * max(med, 0.5):
            continue
        # keep only the local maximum inside +-2 frames
        if any(scores[j] > sc for j in range(max(0, i - 2), min(len(scores), i + 3)) if j != i):
            continue
        t = times[i]
        if t - cuts[-1] >= min_len:
            cuts.append(t)
    if duration - cuts[-1] < min_len and len(cuts) > 1:
        cuts.pop()
    return cuts


# What a stream-copy join compares (cut.py --segments, join.py --copy).
# codecs that carry no out-of-band configuration in these containers, so no extradata on
# either side is a match, not a difference
IN_BAND_CONFIG = ("mp3", "mp2", "vp8", "vp9")
TS_EXTS = (".ts", ".m2ts", ".mts")
_SIG_FIELDS = {"video": ("codec_name", "profile", "pix_fmt", "width", "height", "r_frame_rate", "time_base",
                         "sample_aspect_ratio", "color_space", "color_range", "color_transfer", "color_primaries"),
               "audio": ("codec_name", "profile", "sample_rate", "channels", "time_base")}


def stream_signature(doc: Dict[str, Any]) -> "List[Dict[str, Any]]":
    """What a stream-copy join needs to be identical across parts, from one ffprobe document
    (-show_streams with -show_data_hash sha256): each stream's type, codec parameters, rotation
    and extradata hash. Shared by cut.py's --segments join and join.py --copy."""
    sig = []
    for st in doc.get("streams") or []:
        kind = st.get("codec_type")
        entry = {"type": kind, "extradata_hash": st.get("extradata_hash")}
        entry.update({f: st.get(f) for f in _SIG_FIELDS.get(kind, ("codec_name",))})
        if kind == "video":
            entry["rotation"] = next((sd.get("rotation") for sd in st.get("side_data_list") or []
                                      if "rotation" in sd), None)
        sig.append(entry)
    return sig


def signatures_match(sigs: list, ext: str) -> bool:
    """True when every part can be joined by stream copy: same streams in the same order with the
    same parameters. A missing extradata hash only matches another missing one where the codec (or
    an MPEG-TS output) carries its configuration in-band -- PCM has none at all."""
    if not sigs or any(sig is None for sig in sigs):
        return False
    first = sigs[0]
    for sig in sigs[1:]:
        if len(sig) != len(first):
            return False
        for a, b in zip(first, sig):
            if {k: v for k, v in a.items() if k != "extradata_hash"} != {k: v for k, v in b.items() if k != "extradata_hash"}:
                return False
            ha, hb = a.get("extradata_hash"), b.get("extradata_hash")
            if ha or hb:
                if ha != hb:
                    return False
            else:
                codec = str(a.get("codec_name") or "")
                if not (codec.startswith("pcm_") or codec in IN_BAND_CONFIG or ext.lower() in TS_EXTS):
                    return False
    return True


# check.py --compare (2.24): the output's picture against a reference, frame by frame.
COMPARE_SSIM_WARN = 0.98   # mean SSIM below this: a visible difference somewhere is likely
# the channel letters follow the negotiated format: Y U V (or y u v) for YUV, R G B for RGB
_SSIM_SUMMARY = re.compile(r"SSIM [A-Za-z]:[0-9.]+ .*All:([0-9.]+)")
_PSNR_SUMMARY = re.compile(r"PSNR [a-z]:\S+ .*average:(\S+)")
_SSIM_FRAME = re.compile(r"n:(\d+) .*All:([0-9.]+)")


def compare_pictures(path: str, reference: str, squares: "Tuple[str, str]" = ("", "")) -> "Optional[Dict[str, Any]]":
    """SSIM (mean and the worst frame) and PSNR (mean) of `path`'s first video stream against
    `reference`'s, frame by frame in decode order, in one pass. ffmpeg's ssim and psnr filters
    need equal sizes: the caller checks display_size() first and `squares` is each file's square_pixels()
    filter, as in change_tiles(). None when the pass fails."""
    import tempfile
    from _common.decision import escape_filter_path
    sq_a, sq_b = (s + "," if s else "" for s in squares)
    with tempfile.TemporaryDirectory(prefix="ffskill_compare_") as tmp:
        stats = os.path.join(tmp, "ssim.log")
        # frames paired by index (settb/setpts=N): ssim and psnr otherwise pair by timestamp, so a
        # shifted or irregular timestamp would meet the wrong reference frame
        # shortest=1: by default the shorter file's last frame is repeated against the rest of
        # the longer one, which measures pairs that do not exist. format=yuv444p on both: the
        # filters otherwise take the first input's format, so an RGB file against a YUV one
        # measured differently by argument order
        graph = (f"[0:V:0]{sq_a}settb=1/1000,setpts=N,format=yuv444p,split[a0][a1];"
                 f"[1:V:0]{sq_b}settb=1/1000,setpts=N,format=yuv444p,split[b0][b1];"
                 f"[a0][b0]ssim=shortest=1:stats_file={escape_filter_path(stats, bind=False)};[a1][b1]psnr=shortest=1")
        proc = run_analysis([require_tool("ffmpeg"), "-hide_banner", "-nostdin", "-i", path, "-i", reference,
                             "-filter_complex", graph, "-f", "null", "-"], check=False, record=True)
        if proc.returncode != 0:
            return None
        ssim, psnr = _SSIM_SUMMARY.search(proc.stderr), _PSNR_SUMMARY.search(proc.stderr)
        frames = []
        try:
            with open(stats, encoding="utf-8") as fh:
                frames = [(int(m.group(1)), float(m.group(2))) for m in map(_SSIM_FRAME.search, fh) if m]
        except OSError:
            pass
    if not ssim or not frames:
        return None
    worst = min(frames, key=lambda f: f[1])
    mean_psnr = psnr.group(1) if psnr else None
    return {"ssim": float(ssim.group(1)), "worst_ssim": worst[1], "worst_frame": worst[0] - 1, "frames": len(frames),
            "psnr": None if mean_psnr is None else (float("inf") if mean_psnr == "inf" else float(mean_psnr))}


# check.py --compare --expect-changed (#439): where the picture differs from the reference.
CHANGE_GRID = (32, 18)   # tiles across and down: one is 60x60 px at 1080p
# a tile whose largest channel difference (0-255, area mean) is above this changed, per --change-grid
# (tiles across; down is 9/16 of it): 60, 30 and 20 px at 1080p, from the survey in tests/change_floor_survey.py
CHANGE_FLOORS = {32: 24, 64: 32, 96: 48}


def change_tiles(path: str, reference: str, floor: int, grid: "Tuple[int, int]" = CHANGE_GRID,
                 squares: "Tuple[str, str]" = ("", ""), removed: "Sequence[Tuple[float, float]]" = ()) -> "Optional[Dict[str, Any]]":
    """Which tiles of which frames of `path` differ from `reference`, frame i against frame i in
    decode order (as compare_pictures() pairs them; the caller checks sizes and frame counts).
    Both pictures go to 8-bit RGB planes, are subtracted, and each frame of the difference is
    area-scaled to `grid`; a tile's value is the largest of its three channels. `squares` is each
    file's square_pixels() filter, so the grid covers the displayed picture (display_size()) and a
    caller's rectangle in displayed pixels names the tiles it means on a non-square-pixel file.
    {frames, changed {frame index: a bit mask of the tiles above `floor`, bit column + row * columns;
    change_mask_tiles() lists them}, peaks {frame index: its largest tile}, quiet_peak (the largest
    tile at or under the floor)}. `removed` (#442 phase 3): [(start, end)] in the reference's own
    timestamps, seconds; a reference frame whose time is in one (start included, end not) is dropped
    before the pairing, so a cut is compared against the reference with the same spans taken out. A mask and not a list: two unrelated hours differ in every tile
    of every frame, which as tuples is tens of millions of objects.
    None when the pass fails, times out of its bytes mid-frame, or decodes no frame: nothing was
    compared, which the caller must not read as "nothing changed"."""
    import subprocess
    import threading
    from _common import runner as _runner
    gw, gh = grid
    sq_a, sq_b = (s + "," if s else "" for s in squares)
    drop = "+".join(f"gte(t\\,{s!r})*lt(t\\,{e!r})" for s, e in removed)
    sq_b = (f"select=not({drop})," if drop else "") + sq_b
    graph = (f"[0:V:0]{sq_a}settb=1/1000,setpts=N,format=gbrp[a];[1:V:0]{sq_b}settb=1/1000,setpts=N,format=gbrp[b];"
             f"[a][b]blend=all_mode=difference:shortest=1,scale={gw}:{gh}:flags=area[o]")
    # passthrough: the frames carry index timestamps, and a constant-rate muxer would drop
    # nearly all of them as duplicates (12 of 300 came out without it)
    cmd = [require_tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-nostdin", "-i", path, "-i", reference,
           "-filter_complex", graph, "-map", "[o]", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]
    # read frame by frame as ffmpeg writes them: 1728 bytes a frame is 187 MB for an hour at
    # 30 fps, and only the frames with a changed tile are kept. Same wall-clock limit as run_analysis()
    _runner._refuse_url_media(cmd)
    cmd = _runner.guard_input_names(cmd)
    limit = _runner._limit_for(cmd)
    size, tiles = gw * gh * 3, gw * gh
    changed: Dict[int, int] = {}
    peaks: Dict[int, int] = {}
    quiet, n, pending = 0, 0, b""
    child = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, **_runner.child_kwargs())
    _runner._watch(child, cmd)
    expired = threading.Event()

    def _expire() -> None:
        expired.set()
        child.kill()

    timer = threading.Timer(limit, _expire) if limit else None
    if timer:
        timer.daemon = True
        timer.start()
    try:
        while True:
            chunk = child.stdout.read(size * 64)
            if not chunk:
                break
            pending += chunk
            whole = len(pending) - len(pending) % size
            for i in range(0, whole, size):
                frame = pending[i:i + size]
                top = max(frame)
                if top <= floor:
                    quiet = max(quiet, top)
                else:
                    mask = 0
                    for t in range(tiles):
                        value = max(frame[3 * t:3 * t + 3])
                        if value > floor:
                            mask |= 1 << t
                        elif value > quiet:
                            quiet = value
                    changed[n], peaks[n] = mask, top
                n += 1
            pending = pending[whole:]
        child.wait()
    finally:
        if timer:
            timer.cancel()
        _runner._unwatch(child)
        child.stdout.close()
    if expired.is_set():
        _runner._timed_out(cmd, limit or 0)
    if child.returncode != 0 or not n or pending:
        return None
    return {"frames": n, "changed": changed, "peaks": peaks, "quiet_peak": quiet}


def change_mask_tiles(mask: int, grid: "Tuple[int, int]" = CHANGE_GRID) -> "List[Tuple[int, int]]":
    """change_tiles()'s bit mask as [(column, row)], row by row."""
    gw = grid[0]
    return [(t % gw, t // gw) for t in range(grid[0] * grid[1]) if mask >> t & 1]


# check.py --compare --expect-audio-changed (#442 phase 2): where the sound differs from the reference.
AUDIO_WINDOW = 0.1       # seconds per window of the difference
AUDIO_REL_DB = -3.0      # a window changed when the difference is louder than this against the louder file's own level (dB)
AUDIO_LEVEL_DB = 2.5     # ... or when the two files' levels in it are further apart than this (dB)
AUDIO_GATE_DB = -70.0    # a difference quieter than this (dBFS) is not a change, and a level under -60 is not compared


def audio_change_windows(path: str, reference: str, seconds: float,
                         removed: "Sequence[Tuple[float, float]]" = ()) -> "Optional[Dict[str, Any]]":
    """Which windows of `path`'s first audio track differ from `reference`'s, over the first `seconds`
    rounded down to whole windows (the stretch under one window is not compared: a codec's padding
    there made a window of a few samples that differed from its reference by chance). Both go to 48 kHz
    stereo float, are subtracted per channel, and ffmpeg's astats gives the RMS of the difference
    and of each file per AUDIO_WINDOW. A window
    changed when, in either channel, the difference is above AUDIO_GATE_DB and more than
    AUDIO_REL_DB against the louder file (a codec's error is a fraction of the signal, so it is
    judged against it), or the two levels (above -60 dBFS) are more than AUDIO_LEVEL_DB apart
    (a gain change leaves a waveform difference under the first test).
    {windows, changed [window indexes], peaks {index: dB of the first test}, quiet_peak (the
    largest value of the first test in a window that did not change; None when none was above
    the gate)}. `removed` (#442 phase 3): [(start, end)] seconds from the start of the reference's
    track, taken out of it (the parts left joined end to end) before the subtraction. None when the pass fails or yields fewer windows than `seconds` holds (a decode that stopped early): not measured, never "unchanged"."""
    count = int(seconds / AUDIO_WINDOW + 0.05)
    if count < 1:
        return None
    pre = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo"
    ref = f"[1:a:0]{pre}[b];"
    if removed:
        edges = [0.0] + [t for span in removed for t in span] + [None]
        kept = [(edges[i], edges[i + 1]) for i in range(0, len(edges), 2) if edges[i + 1] is None or edges[i + 1] > edges[i]]
        ref = (f"[1:a:0]{pre},asetpts=PTS-STARTPTS,asplit={len(kept)}" + "".join(f"[r{i}]" for i in range(len(kept))) + ";"
               + "".join(f"[r{i}]atrim=start={s!r}" + (f":end={e!r}" if e is not None else "") + f",asetpts=PTS-STARTPTS[k{i}];"
                         for i, (s, e) in enumerate(kept))
               + "".join(f"[k{i}]" for i in range(len(kept))) + f"concat=n={len(kept)}:v=0:a=1[b];")
    graph = (f"[0:a:0]{pre}[a];{ref}[a][b]amerge=inputs=2,pan=6c|c0=c0-c2|c1=c1-c3|c2=c0|c3=c1|c4=c2|c5=c3,"
             f"atrim=end_sample={count * round(AUDIO_WINDOW * 48000)},asetnsamples=n={round(AUDIO_WINDOW * 48000)},astats=metadata=1:reset=1:measure_perchannel=RMS_level:measure_overall=none,"
             "ametadata=mode=print:file=-")
    proc = run_analysis([require_tool("ffmpeg"), "-hide_banner", "-nostdin", "-loglevel", "error", "-i", path, "-i", reference,
                         "-filter_complex", graph, "-f", "null", "-"], check=False)
    levels = [float(line.rpartition("=")[2]) for line in proc.stdout.splitlines() if line.startswith("lavfi.astats.")]
    if proc.returncode != 0 or len(levels) != 6 * count:
        return None
    changed: "List[int]" = []
    peaks: "Dict[int, Optional[float]]" = {}
    quiet: "Optional[float]" = None
    for n in range(len(levels) // 6):
        diff, a, b = levels[6 * n:6 * n + 2], levels[6 * n + 2:6 * n + 4], levels[6 * n + 4:6 * n + 6]
        rel = max([d - max(x, y) for d, x, y in zip(diff, a, b) if d > AUDIO_GATE_DB], default=None)
        if rel is not None and rel > AUDIO_REL_DB or any(max(x, y) > -60 and abs(x - y) > AUDIO_LEVEL_DB for x, y in zip(a, b)):
            changed.append(n)
            peaks[n] = None if rel is None else round(rel, 1)
        elif rel is not None and (quiet is None or rel > quiet):
            quiet = rel
    return {"windows": len(levels) // 6, "changed": changed, "peaks": peaks, "quiet_peak": None if quiet is None else round(quiet, 1)}
