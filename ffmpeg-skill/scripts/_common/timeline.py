"""render.py project -> an editor's timeline (EDL, FCPXML, XMEML, OTIO).

`render.py project.json --export-timeline edit.fcpxml|.xml|.edl|.otio` hands a rough cut to a person
who finishes it in Premiere, DaVinci Resolve or Final Cut. It is a translation, not a render:
nothing is encoded, and every decision in the file is one the project already made.

The timeline has to match what render.py itself would deliver, or the editor opens a different
cut than the agent showed. join.py's crossfade overlaps neighbouring clips by the transition
duration `d` (xfade: the last `d` s of A blend with the first `d` s of B, so the whole is `d`
shorter). Editors model a dissolve centred on a cut, using media beyond each clip's visible
range ("handles"), so each side of a dissolve is trimmed by `d/2` and the dissolve spans `d/2`
either side of the new cut: the same frames blend over the same span, and the total length is
the rendered one.

Only what an editor timeline can carry is exported: clips (with in/out and speed), the
transition between them, a music bed on its own audio track, and chapters as markers, on a
sequence of the project's frame (sized by the rule fit.py renders it with). FCPXML also states
how a clip of another aspect fills that frame (`adjust-conform`); EDL, XMEML and OTIO cannot.
XMEML also places `image`, `logo` and `video` entries from `overlays[]` on their own upper video
tracks with their timing, position, scale and opacity; FCPXML, EDL and OTIO leave overlays in
`not_exported`. Everything else in the project -- captions, graphics, unexported overlays or
overlay options, the silence cut, fit/crop, a reframe the format cannot state, audio processing,
loudness, the export preset -- is listed under `not_exported`, never silently dropped.
"""
import json
import math
import os
import re
from fractions import Fraction
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from _common.decision import MissingFpsError, aspect_ratio, frame_size, frame_window, parse_time, stream_starts
from _common.emit import warn
from _common.probe import display_size

FORMATS = {".edl": "edl", ".fcpxml": "fcpxml", ".xml": "xmeml", ".otio": "otio"}
# Common NTSC rates are stored as the exact ratio an editor expects, not as 29.97.
_NTSC = {23.976: Fraction(24000, 1001), 29.97: Fraction(30000, 1001), 59.94: Fraction(60000, 1001),
         47.952: Fraction(48000, 1001), 119.88: Fraction(120000, 1001)}
# project keys an editor timeline cannot carry, with what the caller should know about each
_NOT_EXPORTED = {
    "silence": "the silence cut (render.py measures it at render time; the timeline keeps the clips whole)",
    "captions": "captions (burn them with render.py, or import the .srt into the editor)",
    "graphics": "graphics (titles, lower thirds, social templates)",
    "overlays": "overlays (logos, images, text and video layers)",
    "fit": "fit / reframe to the delivery aspect (set the sequence frame in the editor)",
    "audiogram": "the audiogram picture",
    "loudness": "loudness normalisation",
    "export": "the export preset (the editor's own export decides the delivery)",
    "check": "the platform check",
    "brand": "brand styles",
    "snap": "beat snapping (the timeline uses the project's in/out as written, before any snap)",
}
# frame.fit -> the FCPXML adjust-conform type that fills the sequence the same way. blur has no
# conform of its own: the picture is fitted whole, and its blurred background is not exported.
_CONFORM = {"pad": "fit", "crop": "fill", "blur": "fit"}
# a source's transfer -> the FCPXML colorSpace its format states (#731). Anything else is Rec. 709,
# untagged included (players take untagged SDR as BT.709), as FCP warns on a format with neither
_FCP_COLOR = {None: "1-1-1 (Rec. 709)", "smpte2084": "9-16-9 (Rec. 2020 PQ)", "arib-std-b67": "9-18-9 (Rec. 2020 HLG)"}
_AUDIO_NOT_EXPORTED = ("replace", "voice", "denoise", "duck", "duck_amount", "duck_threshold", "duck_attack",
                       "duck_release", "gain", "stereo", "mono", "downmix", "stereo_widen", "effects",
                       "effects_volume", "stems", "music_volume", "fade_in", "fade_out", "music_fade_out",
                       "music_loop")


class TimelineError(ValueError):
    """A project that cannot be expressed as a timeline (a caller-facing `kind: input`)."""


def exact_rate(fps: float) -> Fraction:
    for approx, exact in _NTSC.items():
        if abs(fps - approx) < 0.01:
            return exact
    frac = Fraction(fps).limit_denominator(1001)
    if frac <= 0:
        raise TimelineError(f"frame rate {fps!r} is not usable for a timeline")
    return frac


def _number(value: Any, what: str, *, low: Optional[float] = None, inclusive: bool = True) -> float:
    """A numeric project value (a rate, a size, a speed, a transition length) as a float, or a
    TimelineError naming it -- never float()'s traceback."""
    try:
        number = float(value)
    except (TypeError, ValueError):
        number = math.nan
    if not math.isfinite(number):
        raise TimelineError(f"{what}: {value!r} is not a number")
    if low is not None and (number < low if inclusive else number <= low):
        raise TimelineError(f"{what} must be {'non-negative' if low == 0 and inclusive else 'positive'}, got {value!r}")
    return number


def _seconds(value: Any, what: str, fps: Optional[float]) -> float:
    """A project time read with the grammar render.py's own stages read it (time_arg()): seconds,
    mm:ss, hh:mm:ss.ms, or hh:mm:ss:ff at `fps` or its own @fps. A value it refuses is a
    TimelineError, so `--json` gets a `kind: input` document, not a traceback and empty stdout."""
    try:
        seconds = parse_time(str(value), fps)
    except MissingFpsError as exc:
        raise TimelineError(f"{what}: {exc}")
    except ValueError as exc:
        raise TimelineError(f"{what}: {exc} (use seconds, mm:ss, hh:mm:ss.ms, or hh:mm:ss:ff at the "
                            "source's fps or with an explicit @fps suffix)")
    if not math.isfinite(seconds):
        raise TimelineError(f"{what}: {value!r} is not a time")
    return seconds


def _picture(meta: Dict[str, Any]) -> Optional[Tuple[int, int]]:
    """A source's displayed width x height, as fit.py reads it: rotation metadata swaps them, and
    non-square pixels are squared at the display aspect (probe.display_size(), #411)."""
    w, h = display_size(meta.get("video") or {})
    if not (w and h):
        return None
    return (w, h)


_TC = re.compile(r"^(\d{2}):(\d{2}):(\d{2})[:;.](\d{2,3})$")


def _drop_frame(drop: Optional[bool], rate: Fraction) -> bool:
    """Drop-frame counting applies to the NTSC rates only (29.97 and 59.94)."""
    return bool(drop) and rate.denominator == 1001 and round(float(rate)) in (30, 60)


def start_tc_frames(tc: Dict[str, Any], rate: Fraction) -> int:
    """A source's start timecode (probe()'s `timecode`: {value, drop_frame}) as a frame count at
    its own `rate`, drop-frame counted where it is one; 0 when the source has none (#414). A
    label that does not exist at that rate (frame 29 at 25 fps, or a frame drop-frame counting
    skips) is read as none, as probe() skips a malformed tag, rather than as a shifted start."""
    m = _TC.match(str((tc or {}).get("value") or "").strip())
    if not m:
        return 0
    h, mi, se, fr = (int(g) for g in m.groups())
    nominal = int(round(float(rate)))
    if mi > 59 or se > 59 or fr >= nominal:
        return 0
    frames = ((h * 60 + mi) * 60 + se) * nominal + fr
    if _drop_frame(tc.get("drop_frame"), rate):
        if se == 0 and mi % 10 and fr < nominal // 15:
            return 0
        minutes = h * 60 + mi
        frames -= (nominal // 15) * (minutes - minutes // 10)
    return frames


def _tc_label(frames: int, rate: Fraction, drop: bool) -> str:
    """`frames` as hh:mm:ss:ff at the nominal integer rate; drop-frame (`;`) for an NTSC source
    whose own timecode is drop-frame, so the label is the one the media itself shows. Timecode
    wraps at 24 hours as the media's own does (output_timecode_args() counts the same day): a
    source starting at 23:59:50:00 is labelled 00:00:00:00 ten seconds in, not 24:00:00:00, which
    no editor reads (A266)."""
    nominal = int(round(float(rate)))
    if not _drop_frame(drop, rate):
        return _tc(frames % (nominal * 86400), nominal) if nominal >= 1 else _tc(frames, nominal)
    d = nominal // 15
    frames %= (nominal * 600 - d * 9) * 144
    per_10, per_min = nominal * 600 - d * 9, nominal * 60 - d
    tens, rem = divmod(frames, per_10)
    frames += d * 9 * tens + (d * ((rem - d) // per_min) if rem > d else 0)
    return _tc(frames, nominal)[:-3] + ";" + _tc(frames, nominal)[-2:]


def output_timecode_args(meta: Dict[str, Any], first_frame: Optional[float], rate: Optional[float] = None) -> List[str]:
    """The arguments that give an output the start timecode of the source frame it starts on:
    `first_frame` seconds after the source picture's first frame (negative: a head the tool
    added), or None to write no start timecode at all (a join, whose later frames no single start
    label describes). A tool that moves the start of the picture used to write the source's own
    start timecode unchanged: FFmpeg copies the video stream's `timecode` tag, and the MOV/MP4
    muxer rebuilds a tmcd track from it, so a cut from 1 s was stamped 01:00:00:00 for frame 30.
    Both the stream and the container tag are set (Matroska keeps a stale stream tag otherwise;
    MXF reads the container's). Nothing for a source without a start timecode. The label also
    goes on STATE.expected_timecode, which source_carry compares the written file with: an
    MXF, which always writes one, reads 00:00:00:00 when none is wanted and is listed as dropped.
    `rate` is the frame rate the output is delivered at when the tool changes it (fit --fps, a
    VFR source conformed to a constant rate), None for the source's own: the source's label is
    read at the source's rate and the output's is counted at the output's, so 01:00:00:12 at 25
    fps (0.48 s past the hour) is 01:00:00:24 at 50."""
    from _common.runner import STATE
    tc = (meta or {}).get("timecode") or {}
    fps = ((meta or {}).get("video") or {}).get("fps")
    if not tc.get("value") or not fps:
        return []
    label = ""
    if first_frame is not None:
        src_rate = exact_rate(float(fps))
        out_rate = exact_rate(float(rate)) if rate else src_rate
        drop = _drop_frame(tc.get("drop_frame"), out_rate)
        nominal = round(float(out_rate))
        if nominal >= 1:
            day = (nominal * 600 - (nominal // 15) * 9) * 144 if drop else nominal * 86400
            # the source label and the offset to the first frame, both in output frames, rounded
            # once: 00:00:00:02 at 25 fps plus 0.08 s is 4.8 frames at 30, so frame 5, not 2 + 2
            pos = (Fraction(start_tc_frames(tc, src_rate)) / src_rate
                   + Fraction(first_frame).limit_denominator(1000000)) * out_rate
            label = _tc_label(math.floor(pos + Fraction(1, 2)) % day, out_rate, drop)
        # below 1 fps no frame count can name a frame: the label is removed, as when the first
        # frame is unknown, rather than divide by a zero-length day
    STATE.expected_timecode = label
    return ["-metadata:s:v:0", f"timecode={label}", "-metadata", f"timecode={label}"]


def build(proj: Dict[str, Any], probes: Dict[str, Dict[str, Any]], rel,
          brand: Optional[Dict[str, Any]] = None) -> Dict[str, Any]:
    """The editor-neutral timeline: every time in frames at `rate`.

    `probes` maps each resolved clip/music path to its probe(); `rel` resolves a project path
    the way render.py does. Raises TimelineError for what an editor timeline cannot represent."""
    clips_in = proj.get("clips") or []
    if not clips_in:
        raise TimelineError("project.clips is empty")
    for i, c in enumerate(clips_in):
        if not isinstance(c, dict) or not c.get("src"):
            raise TimelineError(f"clips[{i}]: no src")
    frame = proj.get("frame") or {}
    first = probes[rel(clips_in[0]["src"])]
    frame_fps = _number(frame["fps"], "frame.fps", low=0, inclusive=False) if frame.get("fps") is not None else None
    fps = frame_fps if frame_fps is not None else (first.get("video") or {}).get("fps")
    if not fps:
        raise TimelineError("no frame rate: the first clip has no video stream and project.frame.fps is not set")
    rate = exact_rate(float(fps))
    # The sequence is the project's frame sized by fit.py's rule (render.py has already filled an
    # aspect-only frame from the export preset), so {aspect 16:9, width 1920} is 1920x1080
    # whatever the source's height -- the size the render's fit stage delivers. No frame at all
    # is the first clip's own picture, which is what the render keeps.
    aspect = frame.get("aspect")
    ratio = aspect_ratio(aspect) if aspect else None
    if aspect and ratio is None:
        raise TimelineError(f"frame.aspect {aspect!r}: use W:H with whole numbers, like 16:9 (fit.py refuses it too)")
    want_w, want_h = (int(_number(frame[k], f"frame.{k}")) if frame.get(k) is not None else None for k in ("width", "height"))
    if (want_w is not None and want_w <= 0) or (want_h is not None and want_h <= 0):
        raise TimelineError(f"frame width/height must be positive, got {frame.get('width')!r} x {frame.get('height')!r}")
    src_w, src_h = _picture(first) or (1920, 1080)
    fit_mode = str(frame.get("fit") or "pad")
    if ratio is None and not want_w and not want_h and not (fit_mode == "crop" and len(clips_in) > 1):
        width, height = src_w, src_h
    else:
        width, height = frame_size(ratio, want_w, want_h, src_w, src_h)
    if fit_mode not in _CONFORM:
        raise TimelineError(f"frame.fit {frame.get('fit')!r}: use pad, crop or blur (fit.py's --fit)")

    # A half frame rounds up, floor(x + 1/2), in every count of frames here: velisa/timebase@1 TB-4,
    # decision.py and FFmpeg's av_rescale all do, and round() took 12.5 to 12 (#638).
    def fr(seconds: float) -> int:
        return math.floor(Fraction(seconds).limit_denominator(1000000) * rate + Fraction(1, 2))

    trans = proj.get("transition") or {}
    t_type = str(trans.get("type", "fade")) if len(clips_in) > 1 else "none"
    d_frames = 0 if t_type == "none" else fr(_number(trans.get("duration", 0.5), "transition.duration", low=0))
    notes: List[str] = []
    if d_frames and t_type != "fade":
        notes.append(f'transition "{t_type}" is exported as a cross dissolve: editors do not share xfade\'s other patterns')

    clips: List[Dict[str, Any]] = []
    reframed: List[str] = []
    for i, c in enumerate(clips_in):
        src = rel(c["src"])
        meta = probes[src]
        dur = float(meta.get("duration") or 0.0)
        # in/out are on the source's own clock, as cut.py reads them: hh:mm:ss:ff at the
        # source's fps, never frame.fps. A clip with no picture has no fps, and cut.py takes no
        # other, so its hh:mm:ss:ff needs an @fps suffix here as in the render.
        clip_fps = (meta.get("video") or {}).get("fps")
        start = _seconds(c["in"], f"clips[{i}].in", clip_fps) if c.get("in") is not None else 0.0
        if start < 0:
            raise TimelineError(f"clips[{i}].in must not be negative, got {c['in']!r}")
        end = _seconds(c["out"], f"clips[{i}].out", clip_fps) if c.get("out") is not None else dur
        # as cut.py reads them (#414): an in at or past the media's end is refused, an out past it
        # is the media's end -- the render clamps it there, so the timeline does too, and says so
        if dur > 0 and start >= dur:
            raise TimelineError(f"clips[{i}].in ({start:g}s) is at or past the end of {os.path.basename(src)} ({dur:.3f}s)")
        if dur > 0:
            if end > dur + 1e-6:
                notes.append(f"clips[{i}].out ({end:g}s) is past the end of {os.path.basename(src)} ({dur:.3f}s): "
                             "the clip ends at the media's end, as the render cuts it")
            end = min(end, dur)
        if end <= start:
            raise TimelineError(f"clip {i}: out ({end:g}) is not after in ({start:g})")
        speed = _number(1.0 if c.get("speed") is None else c["speed"], f"clips[{i}].speed", low=0) or 1.0
        picture = _picture(meta)
        reframe = bool(picture and abs(Fraction(*picture) - Fraction(width, height)) > Fraction(1, 100))
        if reframe:
            reframed.append(os.path.basename(src))
        src_in, src_out = fr(start), fr(end)
        # the source's own clock (#414): its frame rate, and its start timecode as a frame count at
        # that rate. EDL source timecodes are counted at it (a 25 fps clip in a 29.97 sequence has
        # no frame :29); FCPXML and OTIO start the media at it, so a conform finds the frames.
        clip_rate = exact_rate(float(clip_fps)) if clip_fps else rate
        tc = meta.get("timecode") or {}
        tc_start = start_tc_frames(tc, clip_rate)
        clips.append({"index": i, "src": os.path.abspath(src), "name": os.path.basename(src),
                      "src_in": src_in, "src_out": src_out, "speed": speed,
                      "in_seconds": Fraction(start).limit_denominator(1000000), "rate": clip_rate,
                      "tc_start": tc_start, "tc_seconds": Fraction(tc_start) / clip_rate,
                      "timecode": tc, "drop_frame": _drop_frame(tc.get("drop_frame"), clip_rate),
                      "length": math.floor(Fraction(src_out - src_in) / Fraction(speed) + Fraction(1, 2)),
                      "media_frames": fr(dur), "media_seconds": Fraction(dur).limit_denominator(1000000), "has_video": bool(meta.get("video")),
                      "has_audio": bool(meta.get("audio")),
                      "picture": picture, "fps": clip_fps, "reframed": reframe, "trc": (meta.get("video") or {}).get("color_transfer")})

    # Centre each dissolve on the cut: trim d/2 off the outgoing tail and d/2 off the incoming head.
    half_a, half_b = d_frames // 2, d_frames - d_frames // 2
    for i, c in enumerate(clips):
        c["trim_head"] = half_b if (i > 0 and d_frames) else 0
        c["trim_tail"] = half_a if (i < len(clips) - 1 and d_frames) else 0
        visible = c["length"] - c["trim_head"] - c["trim_tail"]
        if visible <= 0:
            raise TimelineError(f"clip {c['index']} ({c['name']}) is shorter than its transitions")
        c["visible"] = visible
    pos = 0
    for c in clips:
        c["record_in"] = pos
        pos += c["visible"]
    total = pos
    previous_transition_end = 0
    for i in range(len(clips) - 1):
        transition_start = clips[i + 1]["record_in"] - clips[i + 1]["trim_head"]
        transition_end = transition_start + d_frames
        if d_frames and (transition_start < 0 or transition_end > total or
                         transition_start < previous_transition_end):
            c = clips[0] if transition_start < 0 else clips[-1] if transition_end > total else clips[i]
            raise TimelineError(f"clip {c['index']} ({c['name']}) is shorter than its transitions")
        previous_transition_end = transition_end

    music = None
    audio = proj.get("audio") or {}
    if audio.get("music"):
        msrc = rel(audio["music"])
        mmeta = probes[msrc]
        if not mmeta.get("audio"):
            raise TimelineError(f"music {os.path.basename(msrc)} has no audio stream")
        mlen = min(fr(float(mmeta.get("duration") or 0.0)), total)
        if mlen > 0:
            music = {"src": os.path.abspath(msrc), "name": os.path.basename(msrc), "length": mlen,
                     "media_frames": fr(float(mmeta.get("duration") or 0.0))}
        if audio.get("music_loop"):
            notes.append("music_loop is not exported: the bed plays once, up to the timeline's length")

    markers: List[Dict[str, Any]] = []
    chapters = proj.get("chapters")
    if isinstance(chapters, list):
        total_seconds = Fraction(total) / rate
        previous: Optional[float] = None
        for j, ch in enumerate(chapters):
            # read as render.py's chapters stage reads it (metadata.py): a chapter list carries
            # no fps, so hh:mm:ss:ff needs its @fps there and here alike. What metadata.py refuses
            # is refused here too, never dropped (#414): a chapter at or past the end, or one that
            # does not come after the one before it.
            at_s = _seconds(ch.get("at", 0), f"chapters[{j}].at", None)
            if at_s < 0:
                raise TimelineError(f"chapters[{j}].at must not be negative, got {ch.get('at')!r}")
            if previous is not None and at_s <= previous:
                raise TimelineError(f"chapters[{j}]: the chapter at {at_s:g}s does not come after the previous one "
                                    f"at {previous:g}s (metadata.py refuses it too)")
            if at_s >= total_seconds:
                raise TimelineError(f"chapters[{j}]: the chapter at {at_s:g}s starts at or after the end of the "
                                    f"timeline ({float(total_seconds):.3f}s); metadata.py refuses it too")
            previous = at_s
            markers.append({"at": min(fr(at_s), total - 1), "title": str(ch.get("title") or "")})
    elif chapters:
        notes.append("chapters given as a file are not exported as markers; write them inline as [{at, title}]")

    # A clip of another aspect than the sequence is a reframe: whether the file can state it
    # depends on the format, so summary() adds it to not_exported per format (_reframe_note).
    not_exported = [text for key, text in _NOT_EXPORTED.items() if proj.get(key)]
    dropped_audio = sorted(k for k in _AUDIO_NOT_EXPORTED if audio.get(k) not in (None, False, "", 0) and k != "music")
    if dropped_audio:
        not_exported.append("audio processing: " + ", ".join(dropped_audio))
    return {"name": Path(str(proj.get("output") or "timeline")).stem, "rate": rate,
            "rate_source": "frame.fps" if frame_fps is not None else f"the first clip {clips[0]['name']}", "width": width, "height": height,
            "fit": fit_mode, "reframed": list(dict.fromkeys(reframed)),
            "clips": clips, "transition": t_type if d_frames else "none", "transition_frames": d_frames,
            "music": music, "markers": markers, "total": total, "notes": notes, "not_exported": not_exported,
            "overlays_in": proj.get("overlays"), "probes": probes, "rel": rel, "brand": brand,
            "template_platform": str(proj["check"].get("platform") or "") if proj.get("template") and isinstance(proj.get("check"), dict) else ""}


def _reframe_note(tl: Dict[str, Any], fmt: str) -> List[str]:
    """What `not_exported` says about the clips whose picture has another aspect than the
    sequence. FCPXML states each one's spatial conform (adjust-conform: fit for frame.fit pad,
    fill for crop), so there only blur's blurred background is missing; EDL, XMEML and OTIO have no
    field for a conform at all, so the editor's own default decides and the caller is told."""
    if not tl["reframed"]:
        return []
    names = ", ".join(tl["reframed"])
    if fmt == "fcpxml":
        if tl["fit"] != "blur":
            return []
        return [f"frame.fit blur's blurred background behind {names}: the FCPXML fits the picture into "
                f"{tl['width']}x{tl['height']} (adjust-conform fit), leaving bars where the render blurs"]
    return [f"the reframe to {tl['width']}x{tl['height']} (frame.fit {tl['fit']}) of {names}: "
            "set the clips' spatial conform in the editor (fit = pad, fill = crop)"]


# ---------------------------------------------------------------------------------------- EDL
def _tc(frames: int, fps_int: int) -> str:
    h, rem = divmod(frames, fps_int * 3600)
    m, rem = divmod(rem, fps_int * 60)
    s, f = divmod(rem, fps_int)
    return f"{h:02d}:{m:02d}:{s:02d}:{f:02d}"


# CMX 3600 numbers events in a three-digit field, and record timecode runs from 01:00:00:00 within
# one 24-hour day.
EDL_MAX_EVENTS = 999


def _edl_text(value: Any) -> str:
    """Caller text (a file name, a clip or chapter name, the title) on one EDL line. The format is
    one statement per line with no escape, so a line break -- any str.splitlines() boundary -- or
    another control character in a name added lines, or whole events, that parse_error() then
    accepted (A261). Each becomes a space."""
    return "".join(" " if (ch in "\x85\u2028\u2029" or ord(ch) < 32 or ord(ch) == 127) else ch for ch in str(value))


def to_edl(tl: Dict[str, Any]) -> str:
    """CMX 3600, non-drop timecode at the nominal integer rate, record starting at 01:00:00:00.
    Every event is reel AX (the convention for file-based media) with the file named in
    FROM CLIP NAME / SOURCE FILE comments, which Premiere and Resolve both relink from. A speed
    change is an M2 line. A dissolve is the standard pair: a zero-length cut on the outgoing
    source where its event ended, then a D event that brings the incoming clip in over `d`
    frames starting at the incoming clip's own in point -- so each event's record range runs
    from where the previous one stopped to where the next dissolve begins."""
    fps_int = int(round(float(tl["rate"])))
    hour = fps_int * 3600
    rate = tl["rate"]
    clips = tl["clips"]
    d = tl["transition_frames"]
    # record range of each event: starts `trim_head` before its visible start (the dissolve
    # window), ends where the next event starts
    starts = [c["record_in"] - c["trim_head"] for c in clips]
    ends = starts[1:] + [tl["total"]]
    events = len(clips) + (1 if tl["music"] else 0)
    if events > EDL_MAX_EVENTS:
        # A265: f"{n:03d}" wrote event 1000 as four digits, outside the field
        raise TimelineError(f"an EDL numbers its events in three digits (at most {EDL_MAX_EVENTS}); this timeline has "
                            f"{events} -- export .fcpxml, .xml or .otio, or split the project")
    if hour + tl["total"] > fps_int * 86400:
        raise TimelineError(f"the timeline ({float(Fraction(tl['total']) / rate):.0f}s) runs past 24:00:00:00 when the "
                            "EDL's record starts at 01:00:00:00 -- export .fcpxml, .xml or .otio, or split the project")
    lines = [f"TITLE: {_edl_text(tl['name'])}", "FCM: NON-DROP FRAME", ""]
    n = 0
    prev_src_end = ""

    def src_tc(c: Dict[str, Any], seq_frames: int) -> str:
        """The source timecode `seq_frames` (sequence frames of source media) after the clip's in
        point: counted at the clip's own rate from its own start timecode (#414)."""
        own = c.get("rate") or rate
        seconds = c.get("in_seconds", Fraction(c["src_in"]) / rate) + Fraction(seq_frames) / rate
        return _tc_label(math.floor(seconds * own + Fraction(1, 2)) + c.get("tc_start", 0), own, c.get("drop_frame", False))

    for i, c in enumerate(clips):
        n += 1
        chan = "B" if c["has_audio"] and c["has_video"] else ("V" if c["has_video"] else "A")
        rec_in, rec_out = hour + starts[i], hour + ends[i]
        s_in = src_tc(c, 0)
        s_out = src_tc(c, math.floor((ends[i] - starts[i]) * Fraction(c["speed"]) + Fraction(1, 2)))
        if i > 0 and d:
            lines.append(f"{n:03d}  AX       {chan:<5} C        {prev_src_end} {prev_src_end} "
                         f"{_tc(rec_in, fps_int)} {_tc(rec_in, fps_int)}")
            lines.append(f"{n:03d}  AX       {chan:<5} D    {d:03d} {s_in} {s_out} "
                         f"{_tc(rec_in, fps_int)} {_tc(rec_out, fps_int)}")
            lines.append(f"* FROM CLIP NAME: {_edl_text(clips[i - 1]['name'])}")
            lines.append(f"* TO CLIP NAME: {_edl_text(c['name'])}")
        else:
            lines.append(f"{n:03d}  AX       {chan:<5} C        {s_in} {s_out} "
                         f"{_tc(rec_in, fps_int)} {_tc(rec_out, fps_int)}")
            lines.append(f"* FROM CLIP NAME: {_edl_text(c['name'])}")
        lines.append(f"* SOURCE FILE: {_edl_text(c['src'])}")
        if abs(c["speed"] - 1.0) > 1e-6:
            # the speed in source frames per second, at the rate the source labels are counted in
            own_fps = int(round(float(c.get("rate") or rate)))
            lines.append(f"M2   AX       {own_fps * c['speed']:05.1f}                {s_in}")
        lines.append("")
        prev_src_end = s_out
    if tl["music"]:
        n += 1
        m = tl["music"]
        lines.append(f"{n:03d}  AX       A2    C        {_tc(0, fps_int)} {_tc(m['length'], fps_int)} "
                     f"{_tc(hour, fps_int)} {_tc(hour + m['length'], fps_int)}")
        lines.append(f"* FROM CLIP NAME: {_edl_text(m['name'])}")
        lines.append(f"* SOURCE FILE: {_edl_text(m['src'])}")
        lines.append("")
    for mk in tl["markers"]:
        lines.append(f"* LOC: {_tc(hour + mk['at'], fps_int)} WHITE   {_edl_text(mk['title'])}")
    return "\n".join(lines).rstrip("\n") + "\n"


# ---------------------------------------------------------------------------------------- FCPXML
def _t(frames: int, rate: Fraction) -> str:
    """A rational FCPXML time: frames at `rate`, as `N/Ds` (or `Ns` when whole)."""
    value = Fraction(frames) / rate
    return f"{value.numerator}s" if value.denominator == 1 else f"{value.numerator}/{value.denominator}s"


def _ts(value: Fraction) -> str:
    """A rational FCPXML time from seconds."""
    return f"{value.numerator}s" if value.denominator == 1 else f"{value.numerator}/{value.denominator}s"


def _url(path: str) -> str:
    # pathlib builds the percent-encoded file:// URL itself (and the drive-letter form on
    # Windows): no network-library import in scripts/, not even for quoting (see the no-fetch test)
    return Path(os.path.abspath(path)).as_uri()


def _xmeml_pathurl(url: str) -> str:
    """Premiere's local-file spelling, without changing an existing UNC host."""
    return "file://localhost/" + url[len("file:///"):] if url.startswith("file:///") else url


def _xml_text(value: Any) -> str:
    """Caller text as XML 1.0 can hold it: a control character other than tab, line feed and
    carriage return (and U+FFFE/U+FFFF) has no representation at all, not even escaped, so a clip
    or chapter name carrying one made the FCPXML not well-formed (the sibling of A261). Each
    becomes a space."""
    return "".join(" " if ((ord(ch) < 32 and ch not in "\t\n\r") or ch in "\ufffe\uffff") else ch for ch in str(value))


def to_fcpxml(tl: Dict[str, Any]) -> str:
    """FCPXML 1.10 (Final Cut Pro 10.6+, DaVinci Resolve): one library/event/project, a spine of
    asset-clips with cross dissolves between them, the music bed as a connected clip on lane -1
    of the first clip, chapters as chapter-markers. Speed is a linear timeMap on the clip. The
    sequence has its own format (r1); each video asset has its source's, and a clip of another
    aspect states its spatial conform (adjust-conform) for frame.fit."""
    from xml.sax.saxutils import escape as _xml_escape  # a heavy import chain: only an FCPXML write pays for it
    rate = tl["rate"]
    q = lambda s: _xml_escape(_xml_text(s), {'"': "&quot;"})  # noqa: E731
    fd = _t(1, rate)
    res: List[str] = []
    ids: Dict[Any, str] = {}  # a format's (width, height, frameDuration, colorSpace) or an asset's path -> its id

    def fmt(width: int, height: int, frame_duration: str, color: str = _FCP_COLOR[None]) -> str:
        key = (width, height, frame_duration, color)  # an HDR source of the frame's size has its own
        if key not in ids:
            ids[key] = f"r{len(ids) + 1}"
            # No name: Final Cut Pro's names carry the rate (FFVideoFormat1080p30), and one without it
            # (FFVideoFormat1080p) is "an unexpected value" on import (#731). FCP 13 writes a format
            # it has no name for as size, frameDuration and colorSpace, and that imports cleanly.
            res.append(f'    <format id="{ids[key]}" frameDuration="{frame_duration}" width="{width}" height="{height}" colorSpace="{color}"/>')
        return ids[key]

    seq_fmt = fmt(tl["width"], tl["height"], fd)  # r1: the sequence's frame

    def clip_fmt(c: Dict[str, Any]) -> str:
        # An asset describes its own media, not the sequence: with every asset on r1, a 320x180
        # file under a 1080x1920 frame claimed to be 1080x1920, and its conform had nothing to do.
        if not (c["has_video"] and c["picture"]):
            return seq_fmt
        return fmt(c["picture"][0], c["picture"][1], _t(1, exact_rate(float(c["fps"]))) if c["fps"] else fd, _FCP_COLOR.get(c.get("trc"), _FCP_COLOR[None]))

    def asset(path: str, name: str, frames: int, has_video: bool, has_audio: bool, format_id: str = "",
              start: Fraction = Fraction(0)) -> str:
        if path in ids:
            return ids[path]
        rid = f"r{len(ids) + 1}"
        ids[path] = rid
        # the media starts at its own start timecode (#414): a clip's start is counted from there
        res.append(f'    <asset id="{rid}" name="{q(name)}" start="{_ts(start)}" duration="{_t(frames, rate)}" '
                   f'hasVideo="{int(has_video)}" hasAudio="{int(has_audio)}"'
                   + (f' format="{format_id}"' if has_video else "") + ' audioSources="1" audioChannels="2">\n'
                   f'      <media-rep kind="original-media" src="{q(_url(path))}"/>\n    </asset>')
        return rid

    spine: List[str] = []
    d = tl["transition_frames"]
    markers = list(tl["markers"])
    for i, c in enumerate(tl["clips"]):
        cid = clip_fmt(c)
        base = c.get("tc_seconds", Fraction(0))
        rid = asset(c["src"], c["name"], c["media_frames"], c["has_video"], c["has_audio"], cid, base)
        if i > 0 and d:
            spine.append(f'        <transition name="Cross Dissolve" offset="{_t(c["record_in"] - c["trim_head"], rate)}" '
                         f'duration="{_t(d, rate)}"/>')
        src_start = c["src_in"] + math.floor(c["trim_head"] * Fraction(c["speed"]) + Fraction(1, 2))
        inner: List[str] = []
        if abs(c["speed"] - 1.0) > 1e-6:
            # timeMap maps clip-local time to source time; two linear points give a constant speed
            inner.append("          <timeMap>")
            inner.append(f'            <timept time="0s" value="{_ts(base + Fraction(src_start) / rate)}" interp="linear"/>')
            inner.append(f'            <timept time="{_t(c["visible"], rate)}" '
                         f'value="{_ts(base + Fraction(src_start + math.floor(c["visible"] * Fraction(c["speed"]) + Fraction(1, 2))) / rate)}" interp="linear"/>')
            inner.append("          </timeMap>")
            start_attr = "0s"
        else:
            start_attr = _ts(base + Fraction(src_start) / rate)
        # the clip's local time: the source's (from its start timecode), or 0 under a timeMap
        local0 = base + Fraction(src_start) / rate if abs(c["speed"] - 1.0) <= 1e-6 else Fraction(0)
        # the FCPXML 1.10 DTD's order inside an asset-clip: timeMap, then the adjust-* elements
        # (adjust-conform), then anchored items (the music bed), then markers. Anything out of
        # that order does not validate, and Final Cut validates what it imports against that DTD.
        if c["reframed"]:
            # the DTD reads a missing adjust-conform as fit, so crop has to say fill; fit is
            # written too, so the file states the project's choice rather than a default
            inner.append(f'          <adjust-conform type="{_CONFORM[tl["fit"]]}"/>')
        if i == 0 and tl["music"]:
            m = tl["music"]
            mid = asset(m["src"], m["name"], m["media_frames"], False, True)
            inner.append(f'          <asset-clip ref="{mid}" lane="-1" offset="{_ts(local0)}" name="{q(m["name"])}" '
                         f'start="0s" duration="{_t(m["length"], rate)}" audioRole="music"/>')
        for mk in [m for m in markers if c["record_in"] <= m["at"] < c["record_in"] + c["visible"]]:
            inner.append(f'          <chapter-marker start="{_ts(local0 + Fraction(mk["at"] - c["record_in"]) / rate)}" '
                         f'duration="{fd}" value="{q(mk["title"])}"/>')
        head = (f'        <asset-clip ref="{rid}" offset="{_t(c["record_in"], rate)}" name="{q(c["name"])}" '
                f'start="{start_attr}" duration="{_t(c["visible"], rate)}" format="{cid}" '
                f'tcFormat="{"DF" if c.get("drop_frame") else "NDF"}"')
        spine.append(head + (">\n" + "\n".join(inner) + "\n        </asset-clip>" if inner else "/>"))
    out = ['<?xml version="1.0" encoding="UTF-8"?>', "<!DOCTYPE fcpxml>", '<fcpxml version="1.10">',
           "  <resources>", *res, "  </resources>", "  <library>", f'    <event name="{q(tl["name"])}">',
           f'      <project name="{q(tl["name"])}">',
           f'        <sequence format="{seq_fmt}" duration="{_t(tl["total"], rate)}" tcStart="0s" tcFormat="NDF">',
           "      <spine>", *spine, "      </spine>", "        </sequence>", "      </project>", "    </event>",
           "  </library>", "</fcpxml>"]
    return "\n".join(out) + "\n"


# ---------------------------------------------------------------------------------------- XMEML
_OVERLAY_POS = ("top-left", "top", "top-right", "left", "center", "right", "bottom-left", "bottom", "bottom-right")


def _xmeml_overlays(tl: Dict[str, Any]) -> Tuple[List[Dict[str, Any]], List[str], List[str]]:
    """Resolve `overlays[]` for XMEML only: image, logo and video entries on upper tracks,
    everything XMEML cannot carry in `not_exported`, and any end-clamping notes."""
    overlays_in = tl.get("overlays_in")
    if not overlays_in:
        return [], [], []
    if not isinstance(overlays_in, list):
        raise TimelineError(f"overlays: must be a list of objects [{{...}}], got {type(overlays_in).__name__}")
    rate, total, W, H = tl["rate"], tl["total"], tl["width"], tl["height"]
    total_seconds = Fraction(total) / rate
    probes, rel, brand = tl.get("probes") or {}, tl["rel"], tl.get("brand")
    fr = lambda s: math.floor(Fraction(s).limit_denominator(1000000) * rate + Fraction(1, 2))  # noqa: E731
    exported: List[Dict[str, Any]] = []
    not_exported: List[str] = []
    notes: List[str] = []
    for i, ov in enumerate(overlays_in):
        if not isinstance(ov, dict):
            raise TimelineError(f"overlays[{i}]: must be an object {{...}}, got {type(ov).__name__}")
        if ov.get("logo"):
            if not brand or not brand.get("logo"):
                raise TimelineError(f"overlays[{i}]: logo needs a brand.json with a 'logo' entry")
            kind, resolved = "logo", brand["logo"]
        elif ov.get("image"):
            if not isinstance(ov["image"], str):
                raise TimelineError(f"overlays[{i}].image: must be a file path")
            kind, resolved = "image", rel(ov["image"])
        elif ov.get("text"):
            not_exported.append(f"overlays[{i}]: text overlay (burn it with render.py, or add a title in the editor)")
            continue
        elif ov.get("video"):
            if not isinstance(ov["video"], str):
                raise TimelineError(f"overlays[{i}].video: must be a file path")
            kind, resolved = "video", rel(ov["video"])
        else:
            raise TimelineError(f"overlays[{i}] needs logo, image, text or video")
        path = os.path.abspath(resolved)
        name = os.path.basename(path)
        meta = probes[resolved] if resolved in probes else probes.get(path)
        if not isinstance(meta, dict):
            raise TimelineError(f"overlays[{i}].{kind}: missing probe for {name}")
        if not isinstance(meta.get("video"), dict):
            raise TimelineError(f"overlays[{i}].{kind} ({name}) has no video stream")
        is_video = kind == "video"
        fmt_name = str(meta.get("format") or "")
        if not is_video and fmt_name and fmt_name != "image2" and not fmt_name.endswith("_pipe"):
            raise TimelineError(f"overlays[{i}].{kind} ({name}) is not a still image (use \"video\" for a moving layer)")
        start_s = _seconds(ov["start"], f"overlays[{i}].start", float(rate)) if ov.get("start") is not None else 0.0
        if start_s < 0:
            raise TimelineError(f"overlays[{i}].start must not be negative, got {ov['start']!r}")
        if start_s >= total_seconds:
            raise TimelineError(f"overlays[{i}].start ({start_s:g}s) is at or after the end of the timeline ({float(total_seconds):.3f}s)")
        end_s = None
        if ov.get("end") is not None:
            end_s = _seconds(ov["end"], f"overlays[{i}].end", float(rate))
            if end_s <= start_s:
                raise TimelineError(f"overlays[{i}]: end ({end_s:g}) is not after start ({start_s:g})")
            if end_s > total_seconds + 1e-6:
                notes.append(f"overlays[{i}].end ({end_s:g}s) is past the end of the timeline ({float(total_seconds):.3f}s): the overlay ends with the timeline")
        # frame_window() returns the half-frame boundaries used by the renderer;
        # XMEML starts at the first selected frame and ends just after the last.
        lo, hi = frame_window(start_s, end_s, {"video": {"fps": float(rate)}})
        start_frame = round(lo * rate + 0.5)
        end_frame = total if hi is None else min(round(hi * rate + 0.5), total)
        if end_frame <= start_frame:
            raise TimelineError(f"overlays[{i}] ({name}) is shorter than one frame on the sequence grid")
        source_in = 0
        dur = float(meta["video"].get("duration") or meta.get("duration") or 0.0) if is_video else 0.0
        media_frames = fr(dur) if dur > 0 else 0
        if is_video:
            # The normal overlay render gates visibility; it never restarts the layer at start.
            origin = stream_starts(meta)[0]
            origin_frame = math.ceil(origin * rate - 1e-6)
            start_frame = max(start_frame, origin_frame)
            source_in = start_frame - origin_frame
            if dur > 0:
                media_end = origin_frame + media_frames
                if end_frame > media_end:
                    end_frame = media_end
                    notes.append(f"overlays[{i}] ({name}) ends at frame {end_frame}: the video layer is {dur:.3f}s long")
        clip_len = end_frame - start_frame  # 0 or less: a video layer with no frames in the window, left out below
        bget = lambda key, default: (brand[key] if brand and brand.get(key) is not None else default)  # noqa: E731
        # overlay.py reads a parser default under a brand as unset (logo position/opacity, margin)
        unset = {k for k, d in (("opacity", 1), ("position", "top-right"), ("margin", 24)) if ov.get(k) is None or brand and ov[k] == d}
        raw_opacity = ov["opacity"] if "opacity" not in unset or kind != "logo" and ov.get("opacity") is not None else (bget("logo_opacity", 1.0) if kind == "logo" else 1.0)
        opacity = _number(raw_opacity, f"overlays[{i}].opacity", low=0)
        if opacity > 1:
            raise TimelineError(f"overlays[{i}].opacity must be within 0..1, got {raw_opacity!r}")
        raw_scale = ov["scale"] if ov.get("scale") is not None else (bget("logo_scale", 160) if kind == "logo" else None)
        scale_w = _number(raw_scale, f"overlays[{i}].scale", low=1) if raw_scale is not None else None
        fade = _number(ov["fade"], f"overlays[{i}].fade", low=0) if ov.get("fade") is not None else 0.0
        dropped = (["chromakey"] if ov.get("chromakey") else []) + (["fade"] if fade > 0 else [])
        raw_pos = ov["position"] if "position" not in unset or kind != "logo" and ov.get("position") is not None else (bget("logo_position", "top-right") if kind == "logo" else "top-right")
        pos, xy = str(raw_pos), None
        if pos not in _OVERLAY_POS:
            parts = pos.split(",")
            try:
                if len(parts) != 2:
                    raise ValueError
                xy = (int(parts[0]), int(parts[1]))
            except ValueError:
                raise TimelineError(f"overlays[{i}].position {raw_pos!r}: use X,Y in pixels or one of {', '.join(_OVERLAY_POS)}")
        margin_explicit = "margin" not in unset
        margin = int(_number(ov["margin"], f"overlays[{i}].margin")) if margin_explicit else int(_number(bget("safe_margin", 24), "brand.safe_margin"))
        edges: Dict[str, int] = {}
        if ov.get("platform") is not None or tl.get("template_platform"):
            from _platforms import PLATFORMS, resolve as resolve_platform, safe_margins_px
            plat = resolve_platform(ov.get("platform") if ov.get("platform") is not None else tl.get("template_platform"))
            if ov.get("platform") is not None and plat not in PLATFORMS:
                raise TimelineError(f"overlays[{i}].platform {ov['platform']!r}: unknown platform")
            if plat in PLATFORMS and PLATFORMS[plat].get("frame") and not margin_explicit and margin == 24:
                edges = safe_margins_px(plat, W, H)
        picture = _picture(meta)
        scale_pct: Optional[float] = None
        center: Optional[Tuple[float, float]] = None
        if picture:
            iw, ih = picture
            lw, lh = (scale_w, ih * scale_w / iw) if scale_w is not None else (float(iw), float(ih))
            if scale_w is not None:
                scale_pct = 100.0 * scale_w / iw
            if xy is not None:
                x = (W - lw + xy[0]) if xy[0] < 0 else float(xy[0])
                y = (H - lh + xy[1]) if xy[1] < 0 else float(xy[1])
            else:
                mt, mb, ml, mr = (edges.get(e, margin) for e in ("top", "bottom", "left", "right"))
                x = float(ml) if "left" in pos else (W - lw - mr if "right" in pos else (W - lw) / 2.0)
                y = float(mt) if "top" in pos else (H - lh - mb if "bottom" in pos else (H - lh) / 2.0)
            hx, vy = (x + lw / 2.0) / W - 0.5, (y + lh / 2.0) / H - 0.5
            center = (0.0 if abs(hx) < 1e-12 else hx, 0.0 if abs(vy) < 1e-12 else vy)
        else:
            if scale_w is not None:
                dropped.append("scale")
            if pos == "center":
                center = (0.0, 0.0)
            else:
                dropped.append("position")
                if margin_explicit or edges:
                    dropped.append("margin")
        if clip_len <= 0:  # after every value is checked: a window with no frames still refuses a bad one
            not_exported.append(f"overlays[{i}] ({name}): no video frames in the requested window (the editor cannot carry a held last frame)")
            continue
        if dropped:
            not_exported.append(f"overlays[{i}] ({name}): {', '.join(dropped)}")
        ov_fps = (meta.get("video") or {}).get("fps") if is_video else None
        exported.append({"index": i, "src": path, "name": name, "start": start_frame, "end": end_frame, "length": clip_len,
                         "source_in": source_in, "source_out": source_in + clip_len,
                         "media_frames": media_frames, "media_seconds": Fraction(dur).limit_denominator(1000000),
                         "rate": exact_rate(float(ov_fps)) if ov_fps else rate, "timecode": (meta.get("timecode") or {}) if is_video else {},
                         "has_video": True, "has_audio": bool(is_video and meta.get("audio")), "picture": picture,
                         "scale_pct": scale_pct, "center": center, "opacity": opacity})
    return exported, not_exported, notes


def to_xmeml(tl: Dict[str, Any]) -> str:
    """Final Cut Pro 7 XML (XMEML v5, imported by Premiere Pro and DaVinci Resolve): V1 and
    linked A1 clips, each image/logo/video overlay on its own upper video track, a separate music
    track, centred cross dissolves, sequence markers and the standard constant-speed Time Remap
    effect. For a retimed clip, in/out/duration use the speed-adjusted sequence timebase, as FCP7
    and Premiere expect; each file separately states its nearest whole/NTSC rate and source start
    timecode. XMEML has no portable spatial-conform field, so reframe is left to the editor and
    summary() names it in not_exported.
    """
    from xml.sax.saxutils import escape as _xml_escape
    rate, clips, d = tl["rate"], tl["clips"], tl["transition_frames"]
    overlays, _, overlay_notes = _xmeml_overlays(tl)
    q = lambda s: _xml_escape(_xml_text(s), {'"': "&quot;"})  # noqa: E731
    audio_source = ["        <sourcetrack>", "          <mediatype>audio</mediatype>",
                    "          <trackindex>1</trackindex>", "        </sourcetrack>"]

    def rate_xml(value: Fraction, pad: str, sequence: bool = False) -> List[str]:
        if value.denominator != 1 and not (value.denominator == 1001 and value.numerator % 1000 == 0):
            if sequence:
                raise TimelineError(f"XMEML cannot state the sequence rate {float(value):g} (from {tl['rate_source']}; "
                                    f"set {'fit.fps' if tl['rate_source'] == 'fit.fps' else 'frame.fps'}, for example 30 or 29.97, or export .fcpxml or .otio)")
            raise TimelineError(f"XMEML cannot state frame rate {float(value):g}; export .fcpxml or .otio instead")
        timebase = value.numerator // 1000 if value.denominator == 1001 else value.numerator
        return [pad + "<rate>", pad + f"  <timebase>{timebase}</timebase>",
                pad + f"  <ntsc>{'TRUE' if value.denominator == 1001 else 'FALSE'}</ntsc>", pad + "</rate>"]

    def file_rate(c: Dict[str, Any]) -> Fraction:
        value = c.get("rate") or rate
        nominal = round(float(value))
        candidates = ([Fraction(nominal)] + ([Fraction(nominal * 1000, 1001)]
                      if nominal in {round(v) for v in _NTSC} else [])) if nominal > 0 else []
        own = min(candidates, key=lambda v: abs(v - value)) if candidates else value
        if not candidates or abs(value - own) * 1000 >= own:
            raise TimelineError(f"XMEML cannot state frame rate {float(value):g} for {c['name']}; "
                                "export .fcpxml or .otio instead")
        return own

    def source_window(c: Dict[str, Any]) -> Tuple[int, int, int]:
        raw_in = c["src_in"] + math.floor(c["trim_head"] * Fraction(c["speed"]) + Fraction(1, 2))
        source_in = math.floor(Fraction(raw_in) / Fraction(c["speed"]) + Fraction(1, 2))
        source_out = source_in + c["visible"]
        media_duration = (math.floor(Fraction(c["media_frames"]) / Fraction(c["speed"]) + Fraction(1, 2))
                          if c["media_frames"] else source_out)
        if c["media_frames"] and source_out > media_duration:
            source_in -= source_out - media_duration
            source_out = media_duration
        return source_in, source_out, media_duration

    unknown_durations: Dict[str, int] = {}
    for c in clips:
        if not c["media_frames"]:
            source_out = source_window(c)[1]
            end = math.ceil(Fraction(source_out) * Fraction(c["speed"]) * file_rate(c) / rate)
            unknown_durations[c["src"]] = max(unknown_durations.get(c["src"], 0), end)
    for ov in overlays:
        if not ov["media_frames"]:
            end = math.ceil(Fraction(ov["source_out"]) * file_rate(ov) / rate)
            unknown_durations[ov["src"]] = max(unknown_durations.get(ov["src"], 0), end)

    file_ids: Dict[str, str] = {}
    written: set = set()

    def file_xml(c: Dict[str, Any], pad: str) -> List[str]:
        path = c["src"]
        fid = file_ids.setdefault(path, f"file-{len(file_ids) + 1}")
        if path in written:
            return [pad + f'<file id="{fid}"/>']
        written.add(path)
        own = file_rate(c)
        source_tc = c.get("timecode") or {}
        tc = start_tc_frames(source_tc, own)
        drop = _drop_frame(source_tc.get("drop_frame"), own)
        duration = (math.floor(c.get("media_seconds", Fraction(c["media_frames"]) / rate) * own + Fraction(1, 2))
                    if c["media_frames"] else unknown_durations[path])
        pathurl = _xmeml_pathurl(_url(path))
        out = [pad + f'<file id="{fid}">', pad + f"  <name>{q(c['name'])}</name>",
               pad + f"  <pathurl>{q(pathurl)}</pathurl>", pad + f"  <duration>{duration}</duration>",
               *rate_xml(own, pad + "  "),
               pad + "  <timecode>", *rate_xml(own, pad + "    "),
               pad + f"    <string>{_tc_label(tc, own, drop)}</string>",
               pad + f"    <frame>{tc}</frame>", pad + f"    <displayformat>{'DF' if drop else 'NDF'}</displayformat>",
               pad + "  </timecode>", pad + "  <media>"]
        if c.get("has_video"):
            if c.get("picture"):
                out += [pad + "    <video>", pad + "      <samplecharacteristics>",
                        pad + f"        <width>{c['picture'][0]}</width>", pad + f"        <height>{c['picture'][1]}</height>",
                        pad + "      </samplecharacteristics>", pad + "    </video>"]
            else:
                out.append(pad + "    <video/>")
        if c.get("has_audio"):
            out.append(pad + "    <audio/>")
        return out + [pad + "  </media>", pad + "</file>"]

    def overlay_filters_xml(ov: Dict[str, Any], pad: str) -> List[str]:
        out: List[str] = []
        motion: List[str] = []
        if ov["scale_pct"] is not None:
            motion += [pad + "    <parameter>", pad + "      <parameterid>scale</parameterid>",
                       pad + "      <name>Scale</name>", pad + "      <valuemin>0</valuemin>",
                       pad + "      <valuemax>10000</valuemax>", pad + f"      <value>{ov['scale_pct']:.10g}</value>",
                       pad + "    </parameter>"]
        if ov["center"] is not None:
            motion += [pad + "    <parameter>", pad + "      <parameterid>center</parameterid>",
                       pad + "      <name>Center</name>", pad + "      <value>",
                       pad + f"        <horiz>{ov['center'][0]:.10g}</horiz>",
                       pad + f"        <vert>{ov['center'][1]:.10g}</vert>",
                       pad + "      </value>", pad + "    </parameter>"]
        if motion:
            out += [pad + "<filter>", pad + "  <effect>", pad + "    <name>Basic Motion</name>",
                    pad + "    <effectid>basic</effectid>", pad + "    <effectcategory>motion</effectcategory>",
                    pad + "    <effecttype>motion</effecttype>", pad + "    <mediatype>video</mediatype>",
                    *motion, pad + "  </effect>", pad + "</filter>"]
        if abs(ov["opacity"] - 1.0) > 1e-6:
            out += [pad + "<filter>", pad + "  <effect>", pad + "    <name>Opacity</name>",
                    pad + "    <effectid>opacity</effectid>", pad + "    <effectcategory>motion</effectcategory>",
                    pad + "    <effecttype>motion</effecttype>", pad + "    <mediatype>video</mediatype>",
                    pad + "    <parameter>", pad + "      <parameterid>opacity</parameterid>",
                    pad + "      <name>opacity</name>", pad + "      <valuemin>0</valuemin>",
                    pad + "      <valuemax>100</valuemax>", pad + f"      <value>{ov['opacity'] * 100:.10g}</value>",
                    pad + "    </parameter>", pad + "  </effect>", pad + "</filter>"]
        return out

    def speed_xml(c: Dict[str, Any], media: str, pad: str) -> List[str]:
        if abs(c.get("speed", 1.0) - 1.0) <= 1e-6:
            return []
        if c["speed"] > 100:
            raise TimelineError(f"XMEML cannot state {c['speed']:g}x speed for {c['name']} (maximum 100x); "
                                "export .fcpxml or .otio instead")
        return [pad + "<filter>", pad + "  <effect>", pad + "    <name>Time Remap</name>",
                pad + "    <effectid>timeremap</effectid>", pad + "    <effectcategory>motion</effectcategory>",
                pad + "    <effecttype>motion</effecttype>", pad + f"    <mediatype>{media}</mediatype>",
                pad + "    <parameter>", pad + "      <parameterid>variablespeed</parameterid>",
                pad + "      <name>variable speed</name>", pad + "      <value>0</value>", pad + "    </parameter>",
                pad + "    <parameter>", pad + "      <parameterid>speed</parameterid>",
                pad + "      <name>speed</name>", pad + "      <valuemin>0</valuemin>",
                pad + "      <valuemax>10000</valuemax>", pad + f"      <value>{float(c['speed']) * 100:.10g}</value>",
                pad + "    </parameter>", pad + "    <parameter>", pad + "      <parameterid>reverse</parameterid>",
                pad + "      <name>reverse</name>", pad + "      <value>FALSE</value>", pad + "    </parameter>",
                pad + "    <parameter>", pad + "      <parameterid>frameblending</parameterid>",
                pad + "      <name>frame blending</name>", pad + "      <value>FALSE</value>", pad + "    </parameter>",
                pad + "  </effect>", pad + "</filter>"]

    def transition_xml(start: int, media: str, pad: str) -> List[str]:
        name, effectid = (("Cross Dissolve", "Cross Dissolve") if media == "video" else
                          ("Cross Fade (+3dB)", "KGAudioTransCrossFade3dB"))
        return [pad + "<transitionitem>", pad + f"  <start>{start}</start>", pad + f"  <end>{start + d}</end>",
                pad + "  <alignment>center</alignment>", pad + "  <effect>", pad + f"    <name>{name}</name>",
                pad + f"    <effectid>{effectid}</effectid>", pad + "    <effectcategory>Dissolve</effectcategory>",
                pad + "    <effecttype>transition</effecttype>", pad + f"    <mediatype>{media}</mediatype>",
                pad + "  </effect>", pad + "</transitionitem>"]

    rate_xml(rate, "", sequence=True)
    video: List[str] = []
    audio: List[str] = []
    for i, c in enumerate(clips, 1):
        start, end = c["record_in"], c["record_in"] + c["visible"]
        source_in, source_out, media_duration = source_window(c)
        requested_in = c["in_seconds"] * rate + c["trim_head"] * Fraction(c["speed"])
        moved = Fraction(source_in) * Fraction(c["speed"]) - requested_in
        shift_source = moved * file_rate(c) / rate
        if abs(c["speed"] - 1.0) > 1e-6 and abs(shift_source) > Fraction(1, 2):
            direction = "after" if moved > 0 else "before"
            tl["notes"].append(f"clips[{c['index']}] ({c['name']}) at {c['speed']:g}x: XMEML states its start on the "
                               f"{c['speed']:g}x frame grid, {abs(float(shift_source)):g} source frames {direction} the project's "
                               "in point; .fcpxml and .otio avoid this additional speed-grid rounding")
        vid, aud = f"clipitem-v-{i}", f"clipitem-a-{i}"
        video_index, audio_index = sum(x["has_video"] for x in clips[:i]), sum(x["has_audio"] for x in clips[:i])
        links = (["        <link>", f"          <linkclipref>{vid}</linkclipref>", "          <mediatype>video</mediatype>",
                  "          <trackindex>1</trackindex>", f"          <clipindex>{video_index}</clipindex>", "        </link>",
                  "        <link>", f"          <linkclipref>{aud}</linkclipref>", "          <mediatype>audio</mediatype>",
                  "          <trackindex>1</trackindex>", f"          <clipindex>{audio_index}</clipindex>", "        </link>"]
                 if c["has_video"] and c["has_audio"] else [])
        if c["has_video"]:
            video += [f'      <clipitem id="{vid}">', f"        <name>{q(c['name'])}</name>",
                      f"        <duration>{media_duration}</duration>", *rate_xml(rate, "        "),
                      f"        <start>{start}</start>", f"        <end>{end}</end>",
                      f"        <in>{source_in}</in>", f"        <out>{source_out}</out>",
                      *file_xml(c, "        "), *speed_xml(c, "video", "        "), *links, "      </clipitem>"]
        if i < len(clips) and d and c["has_video"] and clips[i]["has_video"]:
            transition_start = clips[i]["record_in"] - clips[i]["trim_head"]
            video += transition_xml(transition_start, "video", "      ")
        elif i < len(clips) and d and c["has_video"] != clips[i]["has_video"]:
            left = f"{c['name']}, no picture" if not c["has_video"] else c["name"]
            right = f"{clips[i]['name']}, no picture" if not clips[i]["has_video"] else clips[i]["name"]
            tl["notes"].append(f"no dissolve is written between clips[{c['index']}] ({left}) and clips[{clips[i]['index']}] "
                               f"({right}); the picture handles it would use are left out")
        if c["has_audio"]:
            audio += [f'      <clipitem id="{aud}">', f"        <name>{q(c['name'])}</name>",
                      f"        <duration>{media_duration}</duration>", *rate_xml(rate, "        "),
                      *audio_source,
                      f"        <start>{start}</start>", f"        <end>{end}</end>",
                      f"        <in>{source_in}</in>", f"        <out>{source_out}</out>",
                      *file_xml(c, "        "), *speed_xml(c, "audio", "        "), *links, "      </clipitem>"]
        if i < len(clips) and d and c["has_audio"] and clips[i]["has_audio"]:
            transition_start = clips[i]["record_in"] - clips[i]["trim_head"]
            audio += transition_xml(transition_start, "audio", "      ")
        elif (i < len(clips) and d and c["has_audio"] != clips[i]["has_audio"]
              and c["has_video"] and clips[i]["has_video"]):
            sound, silent = (c, clips[i]) if c["has_audio"] else (clips[i], c)
            tl["notes"].append(f"the sound of clips[{sound['index']}] ({sound['name']}) is cut, not faded, at its dissolve with clips[{silent['index']}] ({silent['name']}), which has no sound")
    overlay_tracks: List[str] = []
    for n, ov in enumerate(overlays, 1):
        overlay_tracks += ["    <track>", f'      <clipitem id="clipitem-overlay-{n}">', f"        <name>{q(ov['name'])}</name>",
                           f"        <duration>{ov['media_frames'] or ov['source_out']}</duration>", *rate_xml(rate, "        "),
                           f"        <start>{ov['start']}</start>", f"        <end>{ov['end']}</end>",
                           f"        <in>{ov['source_in']}</in>", f"        <out>{ov['source_out']}</out>",
                           *file_xml(ov, "        "), *overlay_filters_xml(ov, "        "),
                           "      </clipitem>", "    </track>"]
    for note in overlay_notes:
        if note not in tl["notes"]:
            tl["notes"].append(note)
    audio_tracks = ["    <audio>", "    <track>", *audio, "    </track>"]
    if tl["music"]:
        m = dict(tl["music"], has_audio=True, has_video=False, rate=rate, tc_start=0, drop_frame=False)
        audio_tracks += ["    <track>", '      <clipitem id="clipitem-music-1">', f"        <name>{q(m['name'])}</name>",
                         f"        <duration>{m['media_frames']}</duration>", *rate_xml(rate, "        "),
                         *audio_source,
                         "        <start>0</start>", f"        <end>{m['length']}</end>", "        <in>0</in>",
                         f"        <out>{m['length']}</out>", *file_xml(m, "        "), "      </clipitem>", "    </track>"]
    audio_tracks.append("    </audio>")
    markers = sum((["  <marker>", f"    <name>{q(m['title'])}</name>", f"    <in>{m['at']}</in>",
                    "    <out>-1</out>", "  </marker>"] for m in tl["markers"]), [])
    out = ['<?xml version="1.0" encoding="UTF-8"?>', "<!DOCTYPE xmeml>", '<xmeml version="5">',
           '  <sequence id="sequence-1">', f"  <name>{q(tl['name'])}</name>", f"  <duration>{tl['total']}</duration>",
           *rate_xml(rate, "  "), "  <timecode>", *rate_xml(rate, "    "), "    <string>00:00:00:00</string>",
           "    <frame>0</frame>", "    <displayformat>NDF</displayformat>", "  </timecode>", "  <media>", "    <video>",
           "      <format>", "        <samplecharacteristics>", *rate_xml(rate, "          "),
           f"          <width>{tl['width']}</width>", f"          <height>{tl['height']}</height>",
           "        </samplecharacteristics>", "      </format>", "    <track>", *video, "    </track>",
           *overlay_tracks, "    </video>",
           *audio_tracks, "  </media>", *markers, "  </sequence>", "</xmeml>"]
    return "\n".join(out) + "\n"


# ---------------------------------------------------------------------------------------- OTIO
def _rt(frames: int, rate: Fraction) -> Dict[str, Any]:
    return {"OTIO_SCHEMA": "RationalTime.1", "rate": float(rate), "value": float(frames)}


def _range(start: int, dur: int, rate: Fraction) -> Dict[str, Any]:
    return {"OTIO_SCHEMA": "TimeRange.1", "start_time": _rt(start, rate), "duration": _rt(dur, rate)}


def to_otio(tl: Dict[str, Any]) -> str:
    """OpenTimelineIO JSON (Resolve imports it natively; Premiere/Avid through OTIO's adapters):
    a video track of clips and SMPTE dissolves, a music track, markers on the stack. Times are in
    timeline frames; a speed change is a LinearTimeWarp effect over the clip's source range."""
    rate = tl["rate"]
    d = tl["transition_frames"]
    video: List[Dict[str, Any]] = []
    for i, c in enumerate(tl["clips"]):
        if i > 0 and d:
            video.append({"OTIO_SCHEMA": "Transition.1", "name": "Cross Dissolve", "metadata": {},
                          "transition_type": "SMPTE_Dissolve",
                          # OTIO: in_offset is the part before the cut, out_offset the part after
                          "in_offset": _rt(c["trim_head"], rate), "out_offset": _rt(tl["clips"][i - 1]["trim_tail"], rate)})
        src_start = c["src_in"] + math.floor(c["trim_head"] * Fraction(c["speed"]) + Fraction(1, 2))
        # the media's range starts at its start timecode (#414), in timeline frames
        base = c.get("tc_seconds", Fraction(0)) * rate
        clip = {"OTIO_SCHEMA": "Clip.2", "name": c["name"], "metadata": {}, "enabled": True,
                # OTIO's own convention: source_range starts at the media's in point and lasts the
                # clip's length on the timeline; a LinearTimeWarp says how fast the media runs
                # through it (core OTIO does not rescale durations by effects).
                "source_range": _range(base + src_start, c["visible"], rate),
                "effects": [], "markers": [],
                "media_references": {"DEFAULT_MEDIA": {
                    "OTIO_SCHEMA": "ExternalReference.1", "name": c["name"], "metadata": {},
                    "target_url": _url(c["src"]), "available_range": _range(base, c["media_frames"], rate),
                    "available_image_bounds": None}},
                "active_media_reference_key": "DEFAULT_MEDIA"}
        if abs(c["speed"] - 1.0) > 1e-6:
            clip["effects"].append({"OTIO_SCHEMA": "LinearTimeWarp.1", "name": "speed", "metadata": {},
                                    "effect_name": "LinearTimeWarp", "time_scalar": c["speed"]})
        video.append(clip)
    tracks = [{"OTIO_SCHEMA": "Track.1", "name": "V1", "kind": "Video", "metadata": {}, "enabled": True,
               "source_range": None, "effects": [], "markers": [], "children": video}]
    if tl["music"]:
        m = tl["music"]
        tracks.append({"OTIO_SCHEMA": "Track.1", "name": "Music", "kind": "Audio", "metadata": {}, "enabled": True,
                       "source_range": None, "effects": [], "markers": [], "children": [{
                           "OTIO_SCHEMA": "Clip.2", "name": m["name"], "metadata": {}, "enabled": True,
                           "source_range": _range(0, m["length"], rate), "effects": [], "markers": [],
                           "media_references": {"DEFAULT_MEDIA": {
                               "OTIO_SCHEMA": "ExternalReference.1", "name": m["name"], "metadata": {},
                               "target_url": _url(m["src"]), "available_range": _range(0, m["media_frames"], rate),
                               "available_image_bounds": None}},
                           "active_media_reference_key": "DEFAULT_MEDIA"}]})
    markers = [{"OTIO_SCHEMA": "Marker.2", "name": mk["title"], "metadata": {}, "color": "RED", "comment": "",
                "marked_range": _range(mk["at"], 0, rate)} for mk in tl["markers"]]
    doc = {"OTIO_SCHEMA": "Timeline.1", "name": tl["name"], "metadata": {}, "global_start_time": _rt(0, rate),
           "tracks": {"OTIO_SCHEMA": "Stack.1", "name": "tracks", "metadata": {}, "enabled": True,
                      "source_range": None, "effects": [], "markers": markers, "children": tracks}}
    return json.dumps(doc, indent=2, ensure_ascii=False) + "\n"


WRITERS = {"edl": to_edl, "fcpxml": to_fcpxml, "xmeml": to_xmeml, "otio": to_otio}


def parses(path: str, fmt: str) -> bool:
    """The verification step: the written file reads back as what it claims to be. A file that
    does not is recorded with the reason (`diagnostics.warnings`, `timeline_parse_failed`: the
    exception, or what was read instead), beside the step's `ok: false`."""
    why = parse_error(path, fmt)
    if why:
        warn(f"{path} does not read back as {fmt}: {why}", "timeline_parse_failed", path=path, format=fmt, error=why)
    return why is None


def _xml_root_tag(data: bytes) -> str:
    """The root element of a well-formed XML document, read with expat directly.

    ElementTree expands entities declared in an internal DTD, and on Python 3.9/3.10 (both
    supported) that is an entity-expansion ("billion laughs") risk on a file the tool did not
    write. A timeline never declares an entity (to_fcpxml writes a bare `<!DOCTYPE fcpxml>`), so
    a declaration is refused rather than expanded. Errors are ElementTree's ParseError, so a
    failure reads the same as before."""
    from xml.etree.ElementTree import ParseError
    from xml.parsers import expat
    parser = expat.ParserCreate()
    parser.SetParamEntityParsing(expat.XML_PARAM_ENTITY_PARSING_NEVER)
    root: List[str] = []

    def start(name: str, _attrs: Any) -> None:
        if not root:
            root.append(name)

    def entity(name: str, *_rest: Any) -> None:
        raise ParseError(f"the document declares the entity {name!r}; a timeline never declares one")

    parser.StartElementHandler = start
    parser.EntityDeclHandler = entity
    try:
        parser.Parse(data, True)
    except expat.ExpatError as exc:
        raise ParseError(str(exc)) from None
    return root[0]


def parse_error(path: str, fmt: str) -> Optional[str]:
    """Why `path` does not read back as `fmt`, or None when it does (parses() without the record)."""
    try:
        text = Path(path).read_text(encoding="utf-8")
        if fmt in ("fcpxml", "xmeml"):
            tag = _xml_root_tag(text.encode("utf-8"))
            return None if tag == fmt else f"the root element is <{tag}>, not <{fmt}>"
        if fmt == "otio":
            doc = json.loads(text)
            schema = doc.get("OTIO_SCHEMA") if isinstance(doc, dict) else None
            return None if schema == "Timeline.1" else f"OTIO_SCHEMA is {schema!r}, not 'Timeline.1'"
        if not text.startswith("TITLE:"):
            return "the first line is not TITLE:"
        return None if any(line[:3].isdigit() for line in text.splitlines()) else "no numbered event line"
    except (OSError, ValueError, SyntaxError) as exc:
        return f"{type(exc).__name__}: {exc}"


def summary(tl: Dict[str, Any], fmt: str) -> Dict[str, Any]:
    """The part of the timeline a caller reads back in render.py's --json document."""
    rate = tl["rate"]
    not_exported = list(tl["not_exported"])
    if fmt == "xmeml" and tl.get("overlays_in"):
        ov_dropped = _xmeml_overlays(tl)[1]
        if _NOT_EXPORTED["overlays"] in not_exported:
            idx = not_exported.index(_NOT_EXPORTED["overlays"])
            not_exported[idx:idx + 1] = ov_dropped
        else:
            not_exported.extend(ov_dropped)
    return {"format": fmt, "rate": f"{rate.numerator}/{rate.denominator}" if rate.denominator != 1 else str(rate.numerator),
            "duration": round(float(Fraction(tl["total"]) / rate), 3), "frames": tl["total"],
            "clips": len(tl["clips"]), "transition": tl["transition"],
            "transition_frames": tl["transition_frames"], "music": bool(tl["music"]),
            "markers": len(tl["markers"]), "notes": tl["notes"],
            "not_exported": not_exported + _reframe_note(tl, fmt)}
