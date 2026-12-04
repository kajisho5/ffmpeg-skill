#!/usr/bin/env python3
"""Audio post: denoise, voice clean-up, EQ, pan and level automation, typed dynamics (compressor, limiter, gate),
background music with auto-ducking, fades and stereo/mono handling.
Video is stream-copied; an audio output extension (.wav/.flac/.mp3/.m4a/...)
drops the picture, so `audio.py talk.mp4 -o talk.wav` is an extraction.

Examples:
  python3 audio.py interview.mp4 --denoise                      # FFT noise reduction
  python3 audio.py interview.mp4 --voice                        # highpass + de-esser + compressor + denoise
  python3 audio.py interview.mp4 --voice light                  # highpass + gentle compression only (light|medium|strong)
  python3 audio.py talk.mp4 --music bed.mp3 --duck              # music under speech, auto-ducked
  python3 audio.py talk.mp4 --music bed.mp3 --music-volume -18 --music-fade-out 3   # bed fades, voice does not
  python3 audio.py clip.mp4 --fade-in 0.5 --fade-out 1 --stereo
  python3 audio.py talk.mp4 --music bed.mp3 --duck --duck-threshold -30 --duck-release 250   # ducks earlier and recovers faster
  python3 audio.py band.wav --stereo-widen 0.5 -o wide.wav      # wider stereo image (a real stereo source; mono is refused)
  python3 audio.py surround.mov --downmix                       # 5.1 -> stereo, ITU-R BS.775 weights, scaled not to clip
  python3 audio.py clip.mp4 --replace narration.wav             # swap the audio track entirely
  python3 audio.py interview.mp4 -o interview.wav               # extract the audio (no video in the output)
  python3 audio.py multi.mkv --audio-stream 1 --voice -o lav.m4a # pick the second audio track, clean it, write M4A
  python3 audio.py talk.wav --compress --comp-threshold -20 --comp-ratio 4 --limit --limit-ceiling -1 -o talk_dyn.wav
  python3 audio.py mix.wav --eq peak:1000:+3:q=1.0 --eq lowshelf:120:-2 --eq highpass:40 -o eq.wav   # a typed parametric EQ, no delay
  python3 audio.py mix.wav --eq-file curve.json --eq-max-gain 6 -o eq.wav   # a third-octave curve, refused if a band needs more than 6 dB
  python3 audio.py line.wav --tempo 1.25 --length-samples 96000 -o line_fit.wav   # faster, same pitch, exactly 2 s at 48 kHz
  python3 audio.py room.wav --channel 2 --sample-rate 48000 -o mic3.wav   # the third microphone alone, resampled to 48 kHz
  python3 audio.py pic.mov --track music.wav --track fx.wav --track-name Dialogue --track-name Music --track-name FX --track-lang eng --track-lang eng --track-lang eng -o stems.mov   # one stream per stem, named and tagged
"""
import argparse
import json
import math
import os
import re
import sys
from bisect import bisect_right
from pathlib import Path
from typing import Any, Dict, List, Tuple

from _common.probe import SILENT_PEAK_DBFS, sound_clock
from _common.runner import JsonTooDeep, absent_word, path_denied, read_json, refuse_output_is_input
from _common import STATE, add_common, dry_run_input_pending, require_tool, apply_common, audio_codec_for, db_to_linear, default_output, die, emit, ffmpeg_base, info, is_audio_output, measured_level_dbfs, probe, run, run_keeping_subtitles, fmt_secs
from _common.emit import file_origin, own_length, refuse, stream_end, warn
from _common import eq as parametric_eq
from _common.decision import KEEP_TOP_BAND, LOSSLESS_AUDIO_EXT, PAD_SOUND_FROM_ZERO, atempo_chain_with_lead, conform_filter, conform_to_length, late_sound_lead, stream_starts

# --downmix: ITU-R BS.775 fold-down, renormalised by pan's '<' (see main()).
DOWNMIX_PAN = "pan=stereo|FL<FL+0.707*FC+0.707*BL+0.707*SL|FR<FR+0.707*FC+0.707*BR+0.707*SR"
VOICE_DENOISE = "afftdn=nf=-25:tn=1"  # the denoise stage of the medium and strong chains
VOICE_CHAIN = f"highpass=f=80,deesser=i=0.4,{VOICE_DENOISE},acompressor=threshold=-18dB:ratio=3:attack=5:release=80:makeup=2"

# --voice [light|medium|strong] (1.13). "medium" is the chain --voice has always produced, so a
# bare --voice (and every existing call and MCP request) is byte-identical to before. "light"
# leaves the noise floor and the sibilance alone -- it only removes rumble and evens the level,
# which is what a good room recording needs; "strong" is for phone/laptop audio: a harder
# de-esser, a second compression stage and a soft limiter at -1 dBFS so the peaks stop there
# instead of at whatever the make-up gain produced.
VOICE_LIMITER = "alimiter=limit=0.891251:level=disabled:latency=1"  # --voice strong's -1 dBFS ceiling
VOICE_LEVELS = {
    "light": "highpass=f=80,acompressor=threshold=-18dB:ratio=2:attack=5:release=80:makeup=1",
    "medium": VOICE_CHAIN,
    "strong": VOICE_CHAIN + ",deesser=i=0.6,acompressor=threshold=-24dB:ratio=4:attack=5:release=120:makeup=3," + VOICE_LIMITER,
}



def voice_chain(level: str, denoise_strength: "float | None") -> str:
    """The --voice chain, with --denoise in it when asked (A136). `light` has no denoise of its
    own, so --voice light --denoise used to drop the denoise without a word: it goes after the
    highpass, where the other levels have theirs. `medium` and `strong` already denoise at
    nf=-25; with --denoise that stage runs at --denoise-strength (25 by default, so the chain
    --voice medium --denoise has always produced is unchanged)."""
    chain = VOICE_LEVELS[level]
    if denoise_strength is None:
        return chain
    stage = f"afftdn=nf=-{denoise_strength:g}:tn=1"
    if VOICE_DENOISE in chain:
        return chain.replace(VOICE_DENOISE, stage)
    return chain.replace("highpass=f=80,", f"highpass=f=80,{stage},", 1)


# The sidechain threshold the music bed has used since 1.4 is the linear 0.05 the filter takes;
# -26.0206 dBFS is that same number in the unit the flag speaks.
DUCK_THRESHOLD_DB = -26.0206

# the knee the filters take is a linear 1..8 (default 2.82843): in the dB the flag speaks that is
# 0..18.06 dB, default 9.03 dB. The flag used to accept 1..8 *dB* (linear 1.12..2.51), so no knee
# from 2.51 up to ffmpeg's own default could be asked for, and the help gave the default as 2.83 dB
KNEE_MAX_DB = 18.06  # 20*log10(8) = 18.0618, rounded down so the linear value stays inside 1..8

# --duck (A134): the bed is lowered by exactly --duck-amount dB while the speech is above the
# threshold. A sidechain gate keyed by the speech passes the bed where there is speech and nothing
# elsewhere; that part, scaled by -(1 - 10^(-amount/20)), is added back to the bed, which leaves
# 10^(-amount/20) of it under speech and all of it in the pauses. The sidechain compressor used
# through 3.8.8 took the amount as ratio = max(2, amount/3), and a compressor's depth is how far
# the speech rises over its threshold: on the test's speech 0 and 3 ducked the same 9.7 dB, 60 ducked 18.
# The key gets a DC offset far below any threshold (-120 dBFS) because agate's detector leaves the
# gate open on a key that is exact zeros from its first sample. The knee is hard (knee=1): agate's
# default soft knee (2.82843) opened the gate only about 2 dB over the threshold, so a key just
# over it left the bed at its level (measured: a sine 1.5 dB over -7.5 dBFS ducked 0 dB of 12).
DUCK_GATE_RATIO = 9000.0  # agate's largest: closed below the threshold
DUCK_KEY_DC = "dcshift=shift=0.000001"


# #671: since FFmpeg 7 the CLI reads each input on its own thread, and sidechaingate forwards the EOF of its
# first input without draining the second, so a bed that ended before the key lost the gate's tail and the duck
# lifted at a random point. The gated copy is padded (never ends first); the amix after it ends with the dry bed.
def duck_graph(threshold_db: float, amount_db: float, attack: float, release: float) -> List[str]:
    """The filter-graph lines that turn `[music]` and the speech key `[sc]` into `[ducked]`."""
    cut = 1.0 - 10 ** (-amount_db / 20.0)
    return ["[music]asplit=2[mdry][mraw];[mraw]apad[mwet]",
            f"[sc]{DUCK_KEY_DC}[key]",
            f"[mwet][key]sidechaingate=threshold={db_to_linear(threshold_db):.6g}:ratio={DUCK_GATE_RATIO:g}:range=0:knee=1"
            f":attack={attack:g}:release={release:g}[mspeech]",
            f"[mspeech]volume={-cut:.6g}[mcut]",
            "[mdry][mcut]amix=inputs=2:duration=first:normalize=0[ducked]"]


# Typed dynamics: every flag maps to one real option of one ffmpeg filter, validated against the
# range that filter documents (ffmpeg -h filter=acompressor / alimiter / agate). dB flags are
# converted to the linear value the filter takes, so no string reaches the graph unchecked.
DYNAMICS = {
    "acompressor": {
        "comp_threshold": ("threshold", "dB", -60.0, 0.0),        # 0.000976563..1 linear
        "comp_ratio": ("ratio", "x", 1.0, 20.0),
        "comp_attack": ("attack", "ms", 0.01, 2000.0),
        "comp_release": ("release", "ms", 0.01, 9000.0),
        "comp_makeup": ("makeup", "dB", 0.0, 36.0),               # 1..64 linear
        "comp_knee": ("knee", "dB", 0.0, KNEE_MAX_DB),         # 1..8 linear (A135: was 1..8 dB, linear 1.12..2.51)
    },
    "alimiter": {
        "limit_ceiling": ("limit", "dB", -24.0, 0.0),             # 0.0625..1 linear
        "limit_attack": ("attack", "ms", 0.1, 80.0),
        "limit_release": ("release", "ms", 1.0, 8000.0),
    },
    "agate": {
        "gate_threshold": ("threshold", "dB", -60.0, 0.0),        # 0..1 linear
        "gate_ratio": ("ratio", "x", 1.0, 9000.0),
        "gate_attack": ("attack", "ms", 0.01, 9000.0),
        "gate_release": ("release", "ms", 0.01, 9000.0),
        "gate_range": ("range", "dB", -90.0, 0.0),                # 0..1 linear: how far the gate closes
        "gate_knee": ("knee", "dB", 0.0, KNEE_MAX_DB),         # 1..8 linear
    },
}


def dynamics_filter(name: str, args: argparse.Namespace) -> str:
    """One validated `acompressor=...` / `alimiter=...` / `agate=...` filter string from typed flags."""
    opts = []
    for flag, (opt, unit, lo, hi) in DYNAMICS[name].items():
        value = getattr(args, flag)
        if value is None:
            continue
        if not (lo <= value <= hi):
            die(f"--{flag.replace('_', '-')} {value:g} is outside {lo:g}..{hi:g} {unit if unit != 'x' else ''}".rstrip()
                + f" (the range ffmpeg's {name} accepts)")
        if unit == "dB":
            # the filters take linear amplitude (agate range: -90 dB -> 0.00003 closed, 0 dB -> 1 open)
            opts.append(f"{opt}={db_to_linear(value):.6g}")
        else:
            opts.append(f"{opt}={value:g}")
    if name == "alimiter":
        opts.append("level=disabled")  # keep the level: a limiter must not normalise the whole track upwards
        # latency compensation: without it the output is the input delayed by the look-ahead
        # (--limit-attack, 5 ms by default: 240 samples at 48 kHz) and drifts off the picture (#476)
        opts.append("latency=1")
    return name + ("=" + ":".join(opts) if opts else "")


def preflight_beds(args: argparse.Namespace) -> List[Dict[str, Any]]:
    """Every problem with every --replace / --music / --effects file, found before anything runs:
    missing, a directory, empty, unreadable, or readable but with no audio stream (a picture-only
    clip given as a bed used to reach ffmpeg's `[1:a:0]` and fail there, as kind ffmpeg, one file
    at a time). Under --dry-run a file that does not exist yet is an earlier stage's output and is
    left to the plan, as join.py's preflight does; a real file is checked under --dry-run too."""
    problems: List[Dict[str, Any]] = []
    beds = [(f, v) for f, v in (("--replace", args.replace), ("--music", args.music),
                                ("--effects", args.effects)) if v] + [("--track", t) for t in args.track or []]
    if not beds:
        return problems
    ffprobe = require_tool("ffprobe")
    for flag, path in beds:
        if dry_run_input_pending(path):
            continue
        reason = None
        if path_denied(path) or not os.path.exists(path):
            reason = "permission denied" if path_denied(path) else "missing"
        elif os.path.isdir(path):
            reason = "a directory, not a file"
        elif os.path.getsize(path) == 0:
            reason = "empty (0 bytes)"
        else:
            proc = run([ffprobe, "-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", path],
                       quiet=True, check=False)
            kinds = {line.strip() for line in (proc.stdout or "").splitlines() if line.strip()}
            if proc.returncode != 0 or not kinds:
                reason = "unreadable: " + ((proc.stderr or "").strip().splitlines() or ["no streams"])[-1]
            elif "audio" not in kinds:
                reason = "no audio stream"
        if reason:
            problems.append({"flag": flag, "path": path, "reason": reason})
    return problems


def find_silent_tracks(args: argparse.Namespace, problems: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
    """Every extra file (and, under --duck, the voice track that keys the ducking) whose whole-file
    peak is at or below --silence-threshold dBFS: a silent --music / --replace / --effects bed
    used to be mixed and reported as verified, and a silent voice leaves --duck with nothing to
    duck on. Files already named in `problems`, and files an earlier stage has not written yet
    (--dry-run), are not measured; a real file is measured under --dry-run too, like the preflight."""
    bad = {p["path"] for p in problems}
    tracks = [(f, v, None) for f, v in (("--replace", args.replace), ("--music", args.music),
                                         ("--effects", args.effects)) if v and v not in bad]
    if args.duck and not args.replace:
        tracks.append(("input", args.input, args.audio_stream))
    silent: List[Dict[str, Any]] = []
    if STATE.dry_run:
        # a writing tool's dry run runs no ffmpeg (docs/contract.md); the real run measures
        return silent
    for flag, path, stream in tracks:
        if dry_run_input_pending(path) or not os.path.isfile(path):
            continue
        level = measured_level_dbfs(path, seconds=None, audio_stream=stream)
        if level is not None and level["peak_dbfs"] <= args.silence_threshold:
            silent.append({"flag": flag, "path": path, "peak_db": level["peak_dbfs"]})
    return silent


def bed_channels(path: str) -> int:
    """Channels of a bed's first audio stream; 0 when not known yet (a dry run's pending file), planned as stereo."""
    return 0 if dry_run_input_pending(path) else (probe(path, role="inspect", required=False).get("audio") or {}).get("channels") or 0


def main_track_channels(args: argparse.Namespace, meta: Dict[str, Any]) -> int:
    """Channel count of the track audio.py processes: --replace's first audio track, else the
    input's --audio-stream track; 0 when it is not known (a dry run's pending input)."""
    if args.replace:
        if dry_run_input_pending(args.replace) or not os.path.isfile(args.replace):
            return 0
        proc = run([require_tool("ffprobe"), "-v", "error", "-select_streams", "a:0", "-show_entries",
                    "stream=channels", "-of", "csv=p=0", args.replace], quiet=True, check=False)
        first = (proc.stdout or "").strip().splitlines()[:1]
        return int(first[0]) if first and first[0].strip().isdigit() else 0
    streams = meta.get("audio_streams") or []
    if 0 <= args.audio_stream < len(streams):
        return streams[args.audio_stream].get("channels") or 0
    return (meta.get("audio") or {}).get("channels") or 0


def main_track_timing(args: argparse.Namespace, meta: Dict[str, Any]) -> "tuple[float | None, float]":
    """The processed track's end and exact non-negative start offset on its file timeline."""
    if args.replace:
        track = {} if dry_run_input_pending(args.replace) else probe(args.replace, role="inspect")
    elif args.audio_stream:
        track = probe(args.input, role="inspect", audio_stream=args.audio_stream)
    else:
        track = meta
    stop = stream_end(track, "audio")
    return stop - file_origin(track) if stop is not None else None, max(0.0, stream_starts(track)[1])


def main_track_lead(args: argparse.Namespace, meta: Dict[str, Any]) -> float:
    """late_sound_lead() of the track audio.py processes: --replace's file, or the input's
    --audio-stream N. probe() describes the first audio stream, so for another track its own start
    is read (a second track that starts late beside a first that does not lost its lead, and the
    other way round a pad was written that did nothing; #554 review). 0.0 when it cannot be read."""
    if args.replace:
        return 0.0 if dry_run_input_pending(args.replace) else late_sound_lead(probe(args.replace))
    if not args.audio_stream or meta.get("dry_run"):
        return late_sound_lead(meta)
    proc = run([require_tool("ffprobe"), "-v", "error", "-select_streams", f"a:{args.audio_stream}", "-show_entries",
                "stream=start_time", "-of", "csv=p=0", args.input], quiet=True, check=False)
    first = (proc.stdout or "").strip().splitlines()[:1]
    try:
        lead = float(first[0].strip().strip(",")) - file_origin(meta)
    except (IndexError, ValueError):
        return 0.0
    return lead if lead > 0.0005 else 0.0


def main_track_rate(args: argparse.Namespace, meta: Dict[str, Any]) -> int:
    """Sample rate of the track audio.py processes (as main_track_channels() picks it); 0 when it
    is not known (a dry run's pending input)."""
    if args.replace:
        if dry_run_input_pending(args.replace) or not os.path.isfile(args.replace):
            return 0
        proc = run([require_tool("ffprobe"), "-v", "error", "-select_streams", "a:0", "-show_entries",
                    "stream=sample_rate", "-of", "csv=p=0", args.replace], quiet=True, check=False)
        first = (proc.stdout or "").strip().splitlines()[:1]
        return int(first[0]) if first and first[0].strip().isdigit() else 0
    streams = meta.get("audio_streams") or []
    track = streams[args.audio_stream] if 0 <= args.audio_stream < len(streams) else (meta.get("audio") or {})
    try:
        return int(track.get("sample_rate") or 0)
    except (TypeError, ValueError):
        return 0


# --tempo: atempo keeps the pitch; one stage is kept within 0.5..2.0 (above 2 it drops whole
# blocks of samples), so a factor outside that range is a chain of stages whose product is it (#486)
TEMPO_RANGE = (0.1, 10.0)
LOSSLESS_AUDIO = ("pcm_", "flac", "alac", "wavpack", "tta")
# samples per frame of the lossy encoders audio_codec_for() picks: a decoded length can differ from
# the samples written by the encoder's own padding, by at most one frame
CODEC_FRAME_SAMPLES = {"aac": 1024, "mp3": 1152, "opus": 960, "vorbis": 2048, "ac3": 1536, "eac3": 1536}


def atempo_steps(factor: float) -> List[float]:
    """atempo stages, each in 0.5..2.0, whose product is `factor`."""
    steps: List[float] = []
    while factor > 2.0:
        steps.append(2.0)
        factor /= 2.0
    while factor < 0.5:
        steps.append(0.5)
        factor /= 0.5
    return steps + [factor]


def decoded_samples(path: str, stream: int = 0) -> "int | None":
    """Samples per channel of audio track `stream` (the first by default), counted by decoding it
    (astats); None when the count could not be read."""
    proc = run([require_tool("ffmpeg"), "-hide_banner", "-nostats", "-i", path, "-map", f"0:a:{stream}", "-af",
                "astats=measure_perchannel=none:measure_overall=Number_of_samples", "-f", "null", "-"],
               quiet=True, check=False)
    found = [line.rsplit(":", 1)[-1].strip() for line in (proc.stderr or "").splitlines() if "Number of samples:" in line]
    return int(found[-1]) if proc.returncode == 0 and found and found[-1].isdigit() else None


def length_step(path: str, codec: str, expected: int) -> Dict[str, Any]:
    """The `length_samples` verification step: the written track's decoded length against
    --length-samples, exact for a lossless codec, within one codec frame for a lossy one."""
    measured = decoded_samples(path)
    lossless = codec.startswith(LOSSLESS_AUDIO)
    tolerance = 0 if lossless else CODEC_FRAME_SAMPLES.get(codec, 2048)
    step: Dict[str, Any] = {"step": "length_samples", "expected": expected, "measured": measured,
                            "tolerance_samples": tolerance, "codec": codec}
    if measured is None:
        return dict(step, ok=False, reason="not_measured")
    return dict(step, ok=abs(measured - expected) <= tolerance)


TRUE_PEAK_OVERSAMPLE = 4  # BS.1770-4's own factor for measuring a true peak: 48 kHz -> 192 kHz
TRUE_PEAK_TOLERANCE_DB = 0.1  # the resampler back to the sample rate is not exact: what the step lets through
TRUE_PEAK_PASSES = 3  # #842: the way back from 4x adds overshoot when the limiter works hard; each pass lowers its limit by what came back


def true_peak_limiter(limiter: str, rate: int) -> str:
    """`limiter` run at TRUE_PEAK_OVERSAMPLE x `rate`, where a peak between two samples is a sample, and
    returned to `rate` (#806). alimiter's latency=1 is in time, so the oversampled stage adds no delay."""
    return f"aresample={rate * TRUE_PEAK_OVERSAMPLE}:{KEEP_TOP_BAND},{limiter},aresample={rate}:{KEEP_TOP_BAND}"


def true_peak_step(path: str, ceiling: float) -> Dict[str, Any]:
    """The `true_peak` verification step (#806): the written audio's true peak (ebur128, 4x oversampled)
    against --limit-ceiling, within TRUE_PEAK_TOLERANCE_DB; `reason: not_measured` when it could not be read."""
    proc = run([require_tool("ffmpeg"), "-hide_banner", "-nostats", "-i", path, "-map", "0:a:0", "-af", "ebur128=peak=true",
                "-f", "null", "-"], quiet=True, check=False)
    found = re.findall(r"True peak:\s*Peak:\s*(-?[\d.]+|-inf)\s*dBFS", proc.stderr or "")
    step: Dict[str, Any] = {"step": "true_peak", "expected": ceiling, "tolerance": TRUE_PEAK_TOLERANCE_DB}
    if proc.returncode != 0 or not found:
        return dict(step, measured=None, ok=False, reason="not_measured")
    if found[-1] == "-inf":  # digital silence: nothing to exceed the ceiling
        return dict(step, measured=None, ok=True, reason="silent")
    return dict(step, measured=float(found[-1]), ok=float(found[-1]) <= ceiling + TRUE_PEAK_TOLERANCE_DB)


# --gain-envelope / --gain-point (#808): a time-varying gain on the main track or a bed, applied per sample.
GAIN_RANGE_DB = (-96.0, 24.0)
GAIN_MAX_POINTS = 10000  # a point is ~60 characters of expression; runner.long_filters_in_files hands a long graph to ffmpeg in a file
GAIN_INTERPOLATIONS = ("linear_db", "linear_amplitude", "step")
GAIN_PAST_END_SLACK = 0.01  # seconds a point may lie past the media's end: a container's length is rounded
GAIN_TOLERANCE_DB = 0.5  # what the gain_envelope step lets a measured window differ from the envelope
GAIN_STEP_WINDOWS = 6  # windows the step measures, spread over the envelope's segments
GAIN_MIN_STRETCH = 0.004  # seconds: a stretch of the envelope shorter than this is not measured (the window is a quarter of it)
# what also changes the level of the main track, so the written level no longer says what the envelope did
GAIN_LEVEL_FLAGS = ("denoise", "voice", "gate", "compress", "limit", "music", "effects", "replace", "stereo_widen", "downmix",
                    "mono", "stereo", "fade_in", "fade_out", "eq", "eq_file")


def load_gain_envelope(args: argparse.Namespace, dur: float) -> Dict[str, Any]:
    """The envelope of --gain-envelope FILE ({"interpolation", "points": [{"t", "gain_db"}]}) or of the
    --gain-point T=DB flags, checked before ffmpeg runs: {points: [(t, db)], interpolation}. `dur` 0 (a
    dry run's pending input) leaves the end of the media unchecked."""
    path, given = args.gain_envelope, args.gain_point or []

    def bad(msg: str) -> None:
        refuse("input", "gain_envelope_invalid", msg, hint="--gain-envelope FILE is {\"interpolation\": \"linear_db\", \"points\": [{\"t\": 12.0, \"gain_db\": 0}, ...]}; "
               "--gain-point is T=DB, as 12.2=-6", path=path)
    if path and given:
        refuse("input", "gain_envelope_conflict", "--gain-envelope and --gain-point both give the envelope", hint="use one of them", flags=["--gain-envelope", "--gain-point"])
    interp, rows = args.gain_interpolation or "linear_db", []
    if path:
        try:
            if not os.path.isfile(path):
                bad(f"--gain-envelope {path}: " + ("not a regular file" if os.path.exists(path) else absent_word(path)))
            doc = read_json(path)
        except JsonTooDeep as exc:
            bad(f"--gain-envelope {path}: {exc}")
        except OSError as exc:
            bad(f"--gain-envelope {path} cannot be read: {exc.strerror or exc}")
        except ValueError as exc:
            bad(f"--gain-envelope {path} is not valid JSON: {exc}")
        if not isinstance(doc, dict) or not isinstance(doc.get("points"), list):
            bad(f"--gain-envelope {path} must be a JSON object holding a `points` list")
        if args.gain_interpolation:
            refuse("input", "gain_envelope_conflict", "--gain-interpolation is given beside --gain-envelope, whose file holds its own `interpolation`",
                   hint="put the interpolation in the file, or use --gain-point", flags=["--gain-envelope", "--gain-interpolation"])
        interp = doc.get("interpolation", "linear_db")
        if interp not in GAIN_INTERPOLATIONS:
            bad(f"--gain-envelope {path}: interpolation {interp!r} is not one of {', '.join(GAIN_INTERPOLATIONS)}")
        rows = [(f"point {i}", p.get("t"), p.get("gain_db")) if isinstance(p, dict) else (f"point {i}", None, None) for i, p in enumerate(doc["points"])]
    else:
        for text in given:
            t, _, db = text.partition("=")
            try:
                rows.append((f"--gain-point {text}", float(t), float(db)))
            except ValueError:
                bad(f"--gain-point {text!r} is not T=DB (seconds, then dB, as 12.2=-6)")
    if not rows or len(rows) > GAIN_MAX_POINTS:
        bad(f"an envelope needs 1..{GAIN_MAX_POINTS} points, got {len(rows)}")
    points: List[Any] = []
    for name, t, db in rows:
        if any(isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) for v in (t, db)):
            bad(f"{name}: t and gain_db must be finite numbers")
        if t < 0 or (points and (t < points[-1][0] or (t == points[-1][0] and interp != "step"))):
            refuse("input", "gain_envelope_order", f"{name}: t {t:g} is not after the point before it" if points else f"{name}: t {t:g} is before 0",
                   hint="t is seconds, strictly increasing (equal times are allowed with interpolation step, where they are a jump)", point=name, t=t)
        if not GAIN_RANGE_DB[0] <= db <= GAIN_RANGE_DB[1]:
            refuse("input", "gain_envelope_range", f"{name}: {db:g} dB is outside {GAIN_RANGE_DB[0]:g}..{GAIN_RANGE_DB[1]:g}", point=name, gain_db=db)
        if dur and t > dur + GAIN_PAST_END_SLACK:
            refuse("input", "gain_envelope_past_end", f"{name}: t {t:g} is after the end of the media ({dur:.3f} s)",
                   hint="drop the point, or move it inside the media", point=name, t=t, duration=round(dur, 3))
        points.append((float(t), float(db)))
    return {"points": points, "interpolation": interp}


def gain_segments(env: Dict[str, Any]) -> List[Any]:
    """One (a, slope, t0) per stretch of the envelope, in its own unit (dB, or linear amplitude for
    linear_amplitude): stretch k is [t_(k-1), t_k), the first holds point 0 and the last the last point."""
    points, amp, n = env["points"], env["interpolation"] == "linear_amplitude", len(env["points"])
    val = (lambda db: 10 ** (db / 20.0)) if amp else (lambda db: db)
    segs = []
    for k in range(n + 1):
        a = val(points[max(k - 1, 0)][1])
        flat = env["interpolation"] == "step" or k in (0, n) or points[k][0] == points[k - 1][0]
        segs.append((a, 0.0 if flat else (val(points[k][1]) - a) / (points[k][0] - points[k - 1][0]), points[max(k - 1, 0)][0]))
    return segs


def gain_envelope_filter(env: Dict[str, Any]) -> str:
    """`aeval` with the envelope as an expression of the sample's own time `t`, so a point lands on its
    sample, where `volume=eval=frame` steps once per frame (1024 samples). The stretches are a balanced
    tree of if(lt(t,T),..,..), so a sample costs log2(points) comparisons, not one per point."""
    segs, points = gain_segments(env), env["points"]
    leaf = lambda k: f"({segs[k][0]:.12g}+({segs[k][1]:.12g})*(t-{segs[k][2]:.12g}))" if segs[k][1] else f"{segs[k][0]:.12g}"

    def node(lo: int, hi: int) -> str:
        mid = (lo + hi) // 2
        return leaf(lo) if lo == hi else f"if(lt(t,{points[mid][0]:.12g}),{node(lo, mid)},{node(mid + 1, hi)})"
    tree = node(0, len(points))
    gain = tree if env["interpolation"] == "linear_amplitude" else f"pow(10,({tree})/20)"
    return f"aeval=exprs='val(ch)*{gain}':channel_layout=same"


def gain_at(env: Dict[str, Any], t: float) -> float:
    """The envelope's gain in dB at `t`, from the same stretches the filter is built from."""
    a, slope, t0 = gain_segments(env)[bisect_right([p[0] for p in env["points"]], t)]
    value = a + slope * (t - t0)
    return 20 * math.log10(value) if env["interpolation"] == "linear_amplitude" else value


def window_rms(path: str, start: float, length: float, stream: int) -> "float | None":
    """RMS level in dBFS of `length` seconds of audio stream `stream` of `path` from `start`; None when it could not be measured."""
    proc = run([require_tool("ffmpeg"), "-hide_banner", "-nostats", "-ss", f"{start:.6f}", "-t", f"{length:.6f}", "-i", path, "-map", f"0:a:{stream}",
                "-af", "astats=measure_perchannel=none:measure_overall=RMS_level", "-f", "null", "-"], quiet=True, check=False)
    found = re.findall(r"RMS level dB:\s*(-?[\d.]+)", proc.stderr or "")
    return float(found[-1]) if proc.returncode == 0 and found else None


def gain_envelope_step(source: str, stream: int, output: str, env: Dict[str, Any], dur: float, offset_db: float) -> Dict[str, Any]:
    """The `gain_envelope` verification step (#808): the written audio's level against the source's in up to
    GAIN_STEP_WINDOWS windows, one at the middle of each stretch of the envelope that is long enough, and the
    difference against the envelope's gain there (+ --gain). `reason: not_measured` when no window could be."""
    times = [0.0] + [p[0] for p in env["points"]] + [dur or env["points"][-1][0]]
    stretches = [(a, b) for a, b in zip(times, times[1:]) if b - a >= GAIN_MIN_STRETCH]
    picks = sorted({round(i * (len(stretches) - 1) / (GAIN_STEP_WINDOWS - 1)) for i in range(GAIN_STEP_WINDOWS)}) if len(stretches) > GAIN_STEP_WINDOWS else range(len(stretches))
    rows = []
    for i in picks:
        a, b = stretches[i]
        mid, width = (a + b) / 2, min(0.2, (b - a) / 4)
        before, after = (window_rms(path, mid - width / 2, width, s) for path, s in ((source, stream), (output, 0)))
        if before is not None and after is not None:
            want = round(gain_at(env, mid) + offset_db, 3)
            rows.append({"start": round(mid - width / 2, 4), "end": round(mid + width / 2, 4), "expected_db": want,
                         "measured_db": round(after - before, 3), "ok": abs(after - before - want) <= GAIN_TOLERANCE_DB})
    step: Dict[str, Any] = {"step": "gain_envelope", "tolerance": GAIN_TOLERANCE_DB, "windows": rows}
    return dict(step, ok=all(r["ok"] for r in rows)) if rows else dict(step, ok=False, reason="not_measured")

PAN_LAWS = (-3.0, -4.5, -6.0, 0.0)  # dB each side loses at the centre; the default -3 is --stereo's own placement of a mono track


def pan_plan(position: float, law: float, channels: int) -> Tuple[str, Dict[str, Any]]:
    """The `pan` filter and the result's entry for one source at `position` (-1 left .. +1 right) under `law` (#809).
    A mono source is placed: left = cos((P+1)pi/4) and right = sin(..) at -3 (constant power), (1-P)/2 and
    (1+P)/2 at -6 (linear), their geometric mean at -4.5, min(1, 1-P) and min(1, 1+P) at 0. A stereo source is
    balanced: each side keeps its channel, scaled by the law's gain over the law's gain at the centre and capped
    at 1, so the near side is untouched, the far side falls and nothing is summed across."""
    def left(p: float) -> float:
        power, linear = math.cos((p + 1) * math.pi / 4), (1 - p) / 2
        return {-3.0: power, -6.0: linear, -4.5: math.sqrt(power * linear), 0.0: min(1.0, 1 - p)}[law]
    balance = channels != 1
    gains = [left(position), left(-position)]
    gains = [min(1.0, g / left(0.0)) if balance else g for g in gains]
    gains = [g if g > 1e-9 else 0.0 for g in gains]
    spec = "|".join(f"c{i}={g:.8g}*c{i if balance else 0}" for i, g in enumerate(gains))
    return f"pan=stereo|{spec}", {"position": position, "law": law, "mode": "balance" if balance else "place",
                                  "gains_db": {side: round(20 * math.log10(g), 2) if g else None for side, g in zip(("left", "right"), gains)}}


def pan_source(pans: Dict[str, Any], key: str, position: "float | None", law: "float | None", channels: int) -> List[str]:
    """[the pan filter] of one source, its entry recorded in `pans[key]`; [] when it is not panned (#809)."""
    if position is None:
        return []
    if channels > 2:
        refuse("input", "pan_channels", f"{key} needs a mono or stereo track; this one has {channels} channels",
               hint="add --downmix (the balance is then applied to the stereo fold-down) or pick one channel with --channel N; "
                    "a bed with more than two channels is not panned", source=key, channels=channels)
    filt, pans[key] = pan_plan(position, -3.0 if law is None else law, channels)
    return [filt]


SAMPLE_RATE_RANGE = (1000, 768000)
OPUS_DECODED_RATE = 48000  # what an Opus stream decodes at, whatever rate was encoded (measured: 16 kHz in, 48 kHz out)


def property_step(name: str, expected: int, measured: Any) -> Dict[str, Any]:
    """A verification step comparing one probed property of the written track with the request
    (#487: `sample_rate`, `channels`); `reason: not_measured` when probe could not read it."""
    try:
        value = int(measured)
    except (TypeError, ValueError):
        return {"step": name, "expected": expected, "measured": None, "ok": False, "reason": "not_measured"}
    return {"step": name, "expected": expected, "measured": value, "ok": value == expected}


# --track (#420): the input's sound and each FILE's, one audio stream apiece, written as they are.
TRACK_CONTAINERS = (".mov", ".mkv", ".mp4")
# what rebuilds or re-times the sound: refused beside --track, which keeps every track as it is
TRACK_REFUSED = ("denoise", "voice", "mute", "gain", "gain_envelope", "gain_point", "music", "effects", "replace", "fade_in", "fade_out", "stereo", "mono",
                 "music_start", "effects_start", "stereo_widen", "pan", "music_pan", "effects_pan", "pan_law", "channel", "downmix", "tempo", "length_samples", "sample_rate", "compress", "limit", "gate",
                 "on_silent", "silence_threshold", "eq", "eq_file", "eq_max_gain")
ISO639_2 = re.compile(r"^[a-z]{3}$")


def check_track_flags(ap: argparse.ArgumentParser, args: argparse.Namespace, output: str) -> None:
    """What --track refuses before anything is probed: an output that holds one stream or cannot name
    them, a flag that rebuilds the sound, a language that is not a three-letter code. The labels on their
    own (#807) name the input's own sound, so a refusal beside them names the labels, not --track."""
    ext = Path(output).suffix.lower()
    labels_only = not args.track
    if ext not in TRACK_CONTAINERS:
        refuse("input", "track_container", (f"--track-name / --track-lang label the input's own sound, and {output!r} cannot hold it with a name and a language" if labels_only else f"--track writes one audio stream per track, and {output!r} cannot hold them with a name and a language each"),
               hint="write -o NAME.mov, .mkv or .mp4 (a WAV, FLAC or MP3 holds one stream; FFmpeg's MXF muxer writes no track names or languages "
                    "and cuts every track to the shortest)", output=output, extension=ext)
    clash = [f"--{n.replace('_', '-')}" for n in TRACK_REFUSED if getattr(args, n) != ap.get_default(n)]
    if clash:
        refuse("input", "track_rebuilds_sound", f"{clash[0]} changes the sound, and " + ("--track-name / --track-lang label the input's own sound as it is" if labels_only else "--track writes every track as it is"),
               hint=("run the sound flags first (-o stem.wav), then label the result's own sound with --track-name / --track-lang" if labels_only else "run audio.py on each stem first (-o stem.wav), then add the results with --track"), flags=clash)
    for code in args.track_lang or []:
        if code and not ISO639_2.match(code):
            refuse("input", "track_language", f"--track-lang {code!r} is not an ISO 639-2 language code (three lowercase letters)",
                   hint="eng, jpn, fra, deu, spa, or und for undetermined", language=code)
    if args.bitrate is not None and ext != ".mp4":
        die(f"--bitrate has no effect on the PCM tracks of a {ext} output; drop it, or write .mp4 (AAC)")


def read_tracks(output: str, titles: List[str]) -> List[Dict[str, Any]]:
    """The audio streams of the written file as ffprobe reads them, in order: channels, language, name
    (MOV and MP4 keep it as the handler name, read only where a name was asked) and the length the
    decoder counts for each (None where it could not be counted)."""
    proc = run([require_tool("ffprobe"), "-v", "error", "-select_streams", "a", "-show_entries",
                "stream=channels,sample_rate:stream_tags=language,title,handler_name", "-of", "json", output], quiet=True, check=False)
    try:
        streams = json.loads(proc.stdout or "{}").get("streams") or []
    except ValueError:
        streams = []
    found = []
    for i, s in enumerate(streams):
        tags, rate, samples = s.get("tags") or {}, int(s.get("sample_rate") or 0), decoded_samples(output, i)
        # no language tag is ISO 639 "und": MOV writes an asked-for und as no tag
        found.append({"title": tags.get("title") or (tags.get("handler_name") if i < len(titles) and titles[i] else None),
                      "language": tags.get("language") or "und", "channels": s.get("channels"),
                      "duration": round(samples / rate, 3) if samples is not None and rate else None})
    return found


def write_tracks(args: argparse.Namespace, meta: Dict[str, Any], output: str) -> int:
    """--track (#420): the input's sound (--audio-stream) and the first audio stream of each --track
    FILE, one audio stream apiece after the picture (stream-copied), each with its own channels and
    length and its --track-name / --track-lang, as PCM (AAC in .mp4). No filter runs; the labels with no --track (#807) take this path with the input's sound as the only track."""
    has_video, ext = bool(meta.get("video")), Path(output).suffix.lower()
    sources = ([args.input] if meta.get("audio") else []) + list(args.track or [])
    titles, langs = list(args.track_name or []), list(args.track_lang or [])
    for flag, given in (("--track-name", titles), ("--track-lang", langs)):
        if len(given) > len(sources):
            refuse("input", "track_labels", f"{len(given)} {flag} values for {len(sources)} track(s)",
                   hint="the input's own sound is track 0, then each --track in order; an empty value leaves a track as it is",
                   flag=flag, given=len(given), tracks=len(sources))
    titles, langs = (given + [""] * (len(sources) - len(given)) for given in (titles, langs))
    cmd = ffmpeg_base() + ["-i", args.input] + [x for t in args.track or [] for x in ("-i", t)]
    cmd += (["-map", "0:v:0", "-c:v", "copy"] if has_video else []) + (["-map", f"0:a:{args.audio_stream}"] if meta.get("audio") else [])
    cmd += [x for i in range(len(args.track or [])) for x in ("-map", f"{i + 1}:a:0")]
    cmd += audio_codec_for(output, args.bitrate) if ext == ".mp4" else ["-c:a", "pcm_s24le"]
    for i, (title, lang) in enumerate(zip(titles, langs)):
        tags = {"title": title, "language": lang}
        if ext != ".mkv":
            tags["handler_name"] = title  # FFmpeg's MOV/MP4 muxer writes no title atom: a track's name is its handler name
        cmd += [x for k, v in tags.items() if v for x in (f"-metadata:s:a:{i}", f"{k}={v}")]
    dropped = False
    if has_video:
        dropped = run_keeping_subtitles(cmd + (["-movflags", "+faststart"] if ext != ".mkv" else []), output)
    else:
        run(cmd + [output])
    r = probe(output, role="output")
    blank = {"title": None, "language": None, "channels": None, "duration": None}
    found = [dict(blank, title=t or None, language=g or None) for t, g in zip(titles, langs)] if STATE.dry_run else read_tracks(output, titles)
    found += [blank] * (len(sources) - len(found))
    tracks = [{"index": i, "file": src, **found[i]} for i, src in enumerate(sources)]
    info(f"wrote {output} ({len(sources)} audio track(s)" + (", video stream-copied" if has_video else "") + ")")
    steps: List[Dict[str, Any]] = []
    if not STATE.dry_run:
        want = [{"index": i, **{k: v for k, v in (("title", titles[i]), ("language", langs[i])) if v}}
                for i in range(len(sources)) if titles[i] or langs[i]]
        got = [dict(w, **{k: tracks[w["index"]][k] for k in w if k != "index"}) for w in want]
        if want:
            steps.append({"step": "track_tags", "expected": want, "measured": got, "ok": got == want})
        if any(t["duration"] is None for t in tracks):
            steps.append({"step": "track_duration", "ok": False, "reason": "not_measured",
                          "tracks": [t["index"] for t in tracks if t["duration"] is None]})
        picture, fps = own_length(r.get("video")), (r.get("video") or {}).get("fps")
        over = [t["index"] for t in tracks if picture and t["duration"] is not None and t["duration"] > picture + (1 / fps if fps else 0.04)]
        if over:
            warn(f"track(s) {over} are longer than the picture ({picture:.3f} s); they are kept whole, not trimmed to it",
                 "track_longer_than_picture", tracks=over, picture_seconds=round(picture, 3))
    emit(output, expect_streams={"video": int(has_video), "audio": len(sources)}, tracks=tracks, verification=steps,
         video=has_video, audio_stream=args.audio_stream, dropped_non_av_streams=dropped)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input")
    ap.add_argument("-o", "--output", help="output file (default: <name>_audio.<ext>)")
    clean = ap.add_argument_group("clean-up")
    clean.add_argument("--denoise", action="store_true", help="FFT noise reduction (afftdn, adaptive)")
    clean.add_argument("--denoise-strength", type=float, default=25.0, help="afftdn noise floor in dB below full scale, 20..60 (default 25; ffmpeg accepts nf -80..-20, and tn=1 then tracks the floor from this starting point)")
    clean.add_argument("--voice", nargs="?", const="medium", choices=["light", "medium", "strong"], default=None,
                       help="speech preset (default medium when the flag is given bare): light = highpass 80 Hz + gentle compression; "
                            "medium = highpass, de-esser, denoise, gentle compression; strong = medium plus a harder de-esser, a second "
                            "compressor and a soft limiter at -1 dBFS. MCP/JSON callers may still send the 1.12 boolean true, "
                            "which is the bare flag and so means medium")
    clean.add_argument("--mute", action="store_true", help="write the picture with no sound track at all (the picture is copied, not re-encoded); nothing else is done")
    clean.add_argument("--gain", type=float, help="gain in dB applied to the main track, -96..96 (added to --gain-envelope's, which runs after it)")
    clean.add_argument("--gain-envelope", metavar="FILE", help='level automation, a gain that changes over time (#808), applied per sample: JSON {"interpolation": "linear_db", '
                       '"points": [{"t": 12.0, "gain_db": 0}, {"t": 12.2, "gain_db": -6}]}; t in seconds on the input\'s clock, strictly increasing, '
                       'gain_db -96..24; before the first point and after the last the end values hold. Fades come after it')
    clean.add_argument("--gain-point", action="append", metavar="T=DB", help="one point of the level automation (the envelope), as 12.2=-6 (repeatable; the same as --gain-envelope's file, refused beside it)")
    clean.add_argument("--gain-interpolation", choices=GAIN_INTERPOLATIONS, default=None,
                       help="between --gain-point points: linear_db (default; a straight line in dB), linear_amplitude (a straight line in amplitude) or step (a jump at each point)")
    clean.add_argument("--gain-envelope-target", choices=("main", "music", "effects"), default=None,
                       help="what the envelope rides: main (default), the --music bed or the --effects bed, before it is mixed (and, for music, ducked)")
    music = ap.add_argument_group("music")
    music.add_argument("--music", help="music file to mix underneath")
    music.add_argument("--music-start", type=float, default=0.0, metavar="SECONDS",
                       help="start the music at SECONDS on the output timeline, 0..100000 seconds; must be within the main sound (default 0)")
    music.add_argument("--music-volume", type=float, default=-14.0, help="music level in dB relative to full scale (default -14)")
    music.add_argument("--duck", action="store_true", help="auto-duck the music by --duck-amount dB while the main track has speech (a sidechain gate keyed by it)")
    music.add_argument("--duck-amount", type=float, default=12.0, help="how many dB the music is lowered under speech, 0..60 (default 12)")
    music.add_argument("--duck-threshold", type=float, default=DUCK_THRESHOLD_DB,
                       help="sidechain threshold in dBFS: the main track is heard as speech above this (default -26.02, the 0.05 linear used since 1.4)")
    music.add_argument("--duck-attack", type=float, default=20.0, help="ms the bed takes to duck once speech starts (default 20)")
    music.add_argument("--duck-release", type=float, default=400.0, help="ms the bed takes to come back up after speech (default 400)")
    music.add_argument("--effects", help="a third track (sound effects/atmos) mixed in at --effects-volume; never ducked")
    music.add_argument("--effects-start", type=float, default=0.0, metavar="SECONDS",
                       help="start the effects at SECONDS on the output timeline, 0..100000 seconds; must be within the main sound (default 0)")
    music.add_argument("--effects-volume", type=float, default=-14.0, help="effects level in dB relative to full scale (default -14)")
    music.add_argument("--music-pan", type=float, default=None, metavar="P", help="--pan (-1 is full left, +1 full right) for the --music bed, before it is mixed and ducked")
    music.add_argument("--effects-pan", type=float, default=None, metavar="P", help="--pan (-1 is full left, +1 full right) for the --effects bed, before it is mixed")
    music.add_argument("--music-loop", action="store_true", help="loop the music if shorter than the video")
    fades = ap.add_argument_group("fades / layout")
    fades.add_argument("--fade-in", type=float, default=0.0, help="seconds")
    fades.add_argument("--fade-out", type=float, default=0.0, help="seconds; fades the whole final mix (voice included)")
    music.add_argument("--music-fade-out", type=float, default=0.0, help="seconds; fades only the music bed at the end, voice untouched")
    channels = fades.add_mutually_exclusive_group()
    channels.add_argument("--stereo", action="store_true", help="force 2-channel output (mono is mixed into both sides at about -3.01 dB each, including after --channel)")
    channels.add_argument("--mono", action="store_true", help="force 1-channel output")
    fades.add_argument("--stereo-widen", type=float, default=None, metavar="AMOUNT",
                       help="widen the stereo image, 0..1 (0 = untouched, 1 = maximum); needs a real stereo source: a mono input is "
                            "refused (duplicating it leaves both channels identical, so there is nothing to widen) and more than two "
                            "channels are refused unless --downmix folds them to stereo first")
    fades.add_argument("--pan", type=float, default=None, metavar="P",
                       help="place a mono track in the stereo field, or balance a stereo one (not summed), at P: -1 is full left, 0 the centre, "
                            "+1 full right. After --channel / --downmix and --stereo-widen")
    fades.add_argument("--pan-law", type=float, default=None, metavar="DB",
                       help="dB each side loses at the centre: -3 (default, constant power), -4.5, -6 (linear) or 0; applies to every pan flag")
    fades.add_argument("--channel", type=int, default=None, metavar="N",
                       help="keep only channel N of the track (0-based, in the track's own order), as a 1-channel output "
                            "(--stereo duplicates it to both sides); checked on the output by probe")
    fades.add_argument("--sample-rate", type=int, default=None, metavar="HZ",
                       help="resample the output to HZ (aresample); checked on the output by probe. Default: the track's own rate")
    fades.add_argument("--downmix", action="store_true", help="downmix 5.1/7.1 to stereo with the ITU-R BS.775 weights (centre and surrounds -3 dB, LFE dropped), scaled so the fold-down cannot clip")
    fades.add_argument("--replace", help="replace the audio with this file (trimmed/padded to the video)")
    timing = ap.add_argument_group("timing (an audio output, or --replace beside a kept picture)")
    timing.add_argument("--tempo", type=float, default=None, metavar="FACTOR",
                        help="change the tempo of the main track keeping its pitch (atempo; 2 = twice as fast, half as long), "
                             f"{TEMPO_RANGE[0]:g}..{TEMPO_RANGE[1]:g}; outside 0.5..2.0 it is a chain of atempo stages. "
                             "Refused on the input's own sound while its picture is stream-copied (use fit.py --method speed)")
    timing.add_argument("--length-samples", type=int, default=None, metavar="N",
                        help="pad with silence or trim the output to exactly N samples per channel at the output rate "
                             "(an audio output only: beside a picture the sound is conformed to the picture)")
    dyn = ap.add_argument_group("dynamics (typed; each flag is one option of ffmpeg's acompressor / alimiter / agate)")
    dyn.add_argument("--compress", action="store_true", help="compressor (acompressor); order: gate -> compressor -> limiter")
    dyn.add_argument("--comp-threshold", type=float, help="dBFS above which gain is reduced, -60..0 (ffmpeg default -18.06, its linear 0.125)")
    dyn.add_argument("--comp-ratio", type=float, help="ratio 1..20 (default 2)")
    dyn.add_argument("--comp-attack", type=float, help="ms 0.01..2000 (default 20)")
    dyn.add_argument("--comp-release", type=float, help="ms 0.01..9000 (default 250)")
    dyn.add_argument("--comp-makeup", type=float, help="make-up gain dB 0..36 (default 0)")
    dyn.add_argument("--comp-knee", type=float, help="knee width dB 0..18.06 (ffmpeg's linear 1..8; default 9.03, its 2.82843)")
    dyn.add_argument("--limit", action="store_true", help="look-ahead limiter (alimiter), level left as is")
    dyn.add_argument("--limit-mode", choices=("sample", "true-peak"), default=None,
                     help="sample (default): the ceiling holds for the samples; true-peak: the limiter runs at 4x the sample rate, "
                          "so the ceiling holds between them too, in dBTP (the result's true_peak step measures it)")
    dyn.add_argument("--limit-ceiling", type=float, help="ceiling dBFS (dBTP with --limit-mode true-peak) -24..0 (default 0)")
    dyn.add_argument("--limit-attack", type=float, help="ms 0.1..80 (default 5)")
    dyn.add_argument("--limit-release", type=float, help="ms 1..8000 (default 50)")
    dyn.add_argument("--gate", action="store_true", help="noise gate (agate)")
    dyn.add_argument("--gate-threshold", type=float, help="dBFS below which the gate closes, -60..0 (default -18.06, ffmpeg's linear 0.125)")
    dyn.add_argument("--gate-ratio", type=float, help="ratio 1..9000 (default 2)")
    dyn.add_argument("--gate-attack", type=float, help="ms 0.01..9000 (default 20)")
    dyn.add_argument("--gate-release", type=float, help="ms 0.01..9000 (default 250)")
    dyn.add_argument("--gate-range", type=float, help="attenuation when closed, dB -90..0 (default -24.26, ffmpeg's linear 0.06125)")
    dyn.add_argument("--gate-knee", type=float, help="knee width dB 0..18.06 (ffmpeg's linear 1..8; default 9.03, its 2.82843)")
    eq = ap.add_argument_group("equaliser (typed; main track, after --voice and before --gain and the dynamics, no delay)")
    eq.add_argument("--eq", action="append", metavar="BAND",
                    help="TYPE:FREQ[:GAIN][:q=Q][:order=1|2], repeatable, in order: peak:1000:+3:q=1.0 (Q 1), lowshelf:120:-2, highshelf:8000:+1.5 "
                         "(Q 0.7071), highpass:40, lowpass:12000 (2 poles, or order=1). FREQ 20..min(20000, 0.45 x rate) Hz, GAIN -24..+24 dB, Q 0.1..20, at most 31 bands")
    eq.add_argument("--eq-file", metavar="FILE",
                    help="the bands as JSON: {\"bands\": [{type, freq_hz, gain_db, q}]}, or a curve {\"grid\": \"third_octave\" or \"octave\", \"gains_db\": {\"63\": 1.5, ...}} "
                         "(a centre left out is 0 dB; the gains applied are solved so each centre gets the dB asked)")
    eq.add_argument("--eq-max-gain", type=float, metavar="DB", help="refuse, never clamp, a band beyond +-DB, 0..24 (a curve: asked and applied)")
    ap.add_argument("--audio-stream", type=int, default=0, help="which audio stream of the input to process, 0-based in file order (probe lists them under audio_streams)")
    tracks = ap.add_argument_group("tracks (one audio stream per source in one file; each is written as it is)")
    tracks.add_argument("--track", action="append", metavar="FILE",
                        help="add FILE's sound as one more audio track after the input's own (repeatable); -o .mov, .mkv or .mp4")
    tracks.add_argument("--track-name", "--track-title", action="append", metavar="NAME",
                        help="a track's name, in track order (the input's own sound first); empty keeps the source's; no --track: the input's own sound")
    tracks.add_argument("--track-lang", "--track-language", action="append", metavar="CODE",
                        help="a track's ISO 639-2 language code (eng, jpn ...), in track order; no --track: the input's own sound")
    ap.add_argument("--bitrate", default=None,
                    help="audio bitrate: AAC's beside a picture (default 192k), and the codec's of a lossy audio output "
                         "(.m4a/.aac default 256k, .mp3 -q:a 0, .ogg -q:a 6, .opus 128k); refused for .wav/.flac/.aif/.aiff/.caf/.mka")
    ap.add_argument("--on-silent", choices=["warn", "fail"], default="warn",
                    help="a --music/--replace/--effects file (or, under --duck, the voice) whose peak is at or below "
                         "--silence-threshold: warn (default: mix it, report it under `silent`) or fail (refuse before ffmpeg runs)")
    ap.add_argument("--silence-threshold", type=float, default=SILENT_PEAK_DBFS, metavar="DBFS",
                    help="peak level in dBFS at or below which a track counts as silent (default -50)")
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)
    for flag_group, switch in (("acompressor", "compress"), ("alimiter", "limit"), ("agate", "gate")):
        if not getattr(args, switch) and (any(getattr(args, f) is not None for f in DYNAMICS[flag_group])
                                          or (switch == "limit" and args.limit_mode)):
            die(f"--{switch} is off but one of its parameters was given; add --{switch}")

    if (args.eq and args.eq_file) or (args.eq_max_gain is not None and not (args.eq or args.eq_file)):
        refuse("input", "eq_flags", "--eq and --eq-file are two ways to give one EQ, use one" if args.eq and args.eq_file
               else "--eq-max-gain limits the bands of --eq or --eq-file, and neither was given", hint="--eq BAND (repeatable) or --eq-file FILE; --eq-max-gain DB with either")

    # Same rule as the typed dynamics above, for the ducking knobs: a parameter for a switch that
    # is off does nothing, and a caller who says --duck-release 250 and gets the default 400 ms has
    # no way to notice. --duck itself needs a bed to duck.
    duck_params = [f"--duck-{name}" for name in ("threshold", "attack", "release")
                   if getattr(args, f"duck_{name}") != ap.get_default(f"duck_{name}")] + \
                  (["--duck-amount"] if args.duck_amount != ap.get_default("duck_amount") else [])
    if not args.duck and duck_params:
        die(f"--duck is off but {duck_params[0]} was given; add --duck")
    if args.duck and not args.music:
        die("--duck ducks the music bed under the main track, but no --music was given; add --music FILE")
    # A141: the same rule for the other parameters of a switch that is off. Each was accepted and
    # did nothing: --music-fade-out 2 without --music faded nothing, --denoise-strength 40 without
    # --denoise (also under --voice, whose own denoise stayed at 25) removed nothing more
    bed_params = [flag for flag, name in (("--music-start", "music_start"), ("--music-volume", "music_volume"), ("--music-fade-out", "music_fade_out"))
                  if getattr(args, name) != ap.get_default(name)] + (["--music-loop"] if args.music_loop else [])
    if not args.music and bed_params:
        die(f"--music is off but {bed_params[0]} was given; add --music FILE")
    effects_params = [flag for flag, name in (("--effects-start", "effects_start"), ("--effects-volume", "effects_volume"))
                      if getattr(args, name) != ap.get_default(name)]
    if not args.effects and effects_params:
        die(f"--effects is off but {effects_params[0]} was given; add --effects FILE")
    if not args.denoise and args.denoise_strength != ap.get_default("denoise_strength"):
        die("--denoise is off but --denoise-strength was given; add --denoise"
            + (f" (--voice {args.voice} then denoises at that strength)" if args.voice else ""))
    # afftdn's nf accepts -80..-20 only; 10..19.99 used to pass here and then fail inside ffmpeg.
    for flag, value in (("--fade-in", args.fade_in), ("--fade-out", args.fade_out), ("--music-fade-out", args.music_fade_out)):
        if value < 0:  # a negative length reached afade, which refused it (kind ffmpeg)
            die(f"{flag} must be 0 or more seconds, got {value:g}")

    for flag, value, lo, hi in (("--duck-amount", args.duck_amount, 0.0, 60.0),
                                ("--duck-threshold", args.duck_threshold, -60.0, 0.0),
                                ("--duck-attack", args.duck_attack, 0.01, 2000.0),
                                ("--duck-release", args.duck_release, 0.01, 9000.0)):
        if not (lo <= value <= hi):
            die(f"{flag} {value:g} is outside {lo:g}..{hi:g}")

    if not (args.gain_envelope or args.gain_point) and (args.gain_interpolation or args.gain_envelope_target):
        die("--gain-envelope is off but --gain-interpolation / --gain-envelope-target was given; add --gain-envelope FILE or --gain-point T=DB")
    target = args.gain_envelope_target or "main"
    if (args.gain_envelope or args.gain_point) and (args.tempo is not None or (target != "main" and not getattr(args, target))):
        refuse("input", "gain_envelope_conflict", "--tempo moves the clock the envelope's t is on" if args.tempo is not None
               else f"--gain-envelope-target {target} rides the --{target} bed, and no --{target} was given",
               hint="drop --tempo (run audio.py twice: --tempo first, then the envelope), or add the bed", target=target, tempo=args.tempo)
    pan_flags = [(f, v) for f, v in (("--pan", args.pan), ("--music-pan", args.music_pan), ("--effects-pan", args.effects_pan)) if v is not None]
    if args.pan_law is not None and not pan_flags:
        refuse("input", "pan_conflict", "--pan-law was given but nothing is panned; add --pan P, --music-pan P or --effects-pan P", flags=["--pan-law"])
    for flag, value in pan_flags + ([("--pan-law", args.pan_law)] if args.pan_law is not None and args.pan_law not in PAN_LAWS else []):
        if flag == "--pan-law" or not (-1.0 <= value <= 1.0):
            refuse("input", "pan_range", f"{flag} {value:g} is outside " + ("the laws -3, -4.5, -6 and 0" if flag == "--pan-law" else "-1..1"),
                   hint="-1 is full left, 0 the centre, +1 full right", flag=flag, value=value)
    for flag, off in (("--music-pan", args.music_pan is not None and not args.music), ("--effects-pan", args.effects_pan is not None and not args.effects),
                      ("--mono", pan_flags and args.mono), ("--stereo", args.pan is not None and args.stereo)):
        if off:
            refuse("input", "pan_conflict", f"{flag} " + ("has no bed to pan; add the bed file" if flag.endswith("-pan") else "and a pan contradict each other: a pan writes stereo, and --stereo / --mono is the layout"),
                   flags=[flag])
    if args.track or args.track_name or args.track_lang:
        check_track_flags(ap, args, args.output or default_output(args.input, "audio"))
    problems = preflight_beds(args)
    meta = probe(args.input)
    output = args.output or default_output(args.input, "audio")
    audio_out = is_audio_output(output)
    if not problems and args.replace and meta.get("video") and not audio_out and (args.music_start or args.effects_start):
        replacement = probe(args.replace, role="inspect")
        if replacement.get("video") and replacement.get("format") in ("mpegts", "mpeg") and stream_starts(replacement)[1] > 0:
            die("a placed bed cannot use this MPEG-TS/PS replacement's rebased sound clock; extract the replacement sound to a WAV or FLAC first, then pass that file to --replace", kind="input")
    silent = find_silent_tracks(args, problems)
    if args.on_silent == "fail":
        problems += [{"flag": t["flag"], "path": t["path"], "reason": f"silent (peak {t['peak_db']:g} dBFS)"} for t in silent]
        silent = []
    if problems:
        die(f"{len(problems)} of the extra audio files cannot be mixed: "
            + "; ".join(f"{p['flag']} {p['path']}: {p['reason']}" for p in problems),
            kind="input", problems=problems,
            hint="each --music / --effects / --replace file must be a readable file with an audio stream"
                 + (f" and a peak above {args.silence_threshold:g} dBFS (--on-silent warn mixes a silent one anyway)"
                    if args.on_silent == "fail" else ""))
    notes: List[str] = []
    if silent:
        notes.append("silent track(s) mixed anyway: " + "; ".join(
            f"{t['flag']} {t['path']} peaks at {t['peak_db']:g} dBFS" for t in silent)
            + f" (at or below --silence-threshold {args.silence_threshold:g}); pass --on-silent fail to refuse instead")
        warn(notes[-1], "silent_track_mixed", tracks=[t["path"] for t in silent])

    dur = meta.get("duration") or 0.0
    has_video = bool(meta.get("video"))
    if not meta.get("audio") and not args.replace and not args.track and not args.track_name and not args.track_lang:
        die("input has no audio stream (use --replace to add one)")
    if args.mute:  # the picture and its subtitles as they are, copied; the sound tracks left out
        if not has_video or audio_out:
            die("--mute leaves nothing to write: it needs a picture and a video output", kind="input")
        run(ffmpeg_base() + ["-i", args.input, "-map", "0:V", "-map", "0:s?", "-c", "copy", output])
        emit(output, expect_streams={"video": 1, "audio": 0})
        return 0
    if args.bitrate is not None and Path(output).suffix.lower() in LOSSLESS_AUDIO_EXT:
        # A143: the rate used to be dropped without a word for every audio extension
        die(f"--bitrate has no effect on a lossless {Path(output).suffix.lower()} output; drop it, or write a lossy one (.m4a, .mp3, ...)")
    streams = meta.get("audio_streams") or []
    if streams and not (0 <= args.audio_stream < len(streams)) and not STATE.dry_run:
        die(f"--audio-stream {args.audio_stream}: input has {len(streams)} audio stream(s), 0..{len(streams) - 1}")
    if args.audio_stream and not streams and not STATE.dry_run:
        die("--audio-stream needs an input with audio streams")
    # the channels of the track the graph processes (main_src below): the --audio-stream track,
    # or --replace's first track. meta["audio"] is the input's first track, so a mono a:0 left a
    # stereo --audio-stream 1 unfolded by --mono, and a stereo a:0 halved a mono one (A128)
    if args.eq_file:
        refuse_output_is_input(output, args.eq_file, why="the EQ file would be replaced by the audio")
    if args.track or args.track_name or args.track_lang:
        return write_tracks(args, meta, output)
    in_channels = main_track_channels(args, meta)
    keep_video = has_video and not audio_out
    if args.tempo is not None:
        if not (TEMPO_RANGE[0] <= args.tempo <= TEMPO_RANGE[1]):
            die(f"--tempo must be {TEMPO_RANGE[0]:g}..{TEMPO_RANGE[1]:g}, got {args.tempo:g}")
        if keep_video and not args.replace:
            die("--tempo changes the length of the input's own sound, and its picture is stream-copied, so the two "
                "would drift apart; write an audio output (-o NAME.wav), or retime both with fit.py --method speed",
                kind="input")
    if args.length_samples is not None:
        if args.length_samples < 1:
            die(f"--length-samples must be a positive number of samples, got {args.length_samples}")
        if keep_video:
            die("--length-samples needs an audio output: beside a stream-copied picture the sound is conformed to "
                "the picture's length; write -o NAME.wav (or .flac, .m4a, ...)", kind="input")
    if args.sample_rate is not None and not (SAMPLE_RATE_RANGE[0] <= args.sample_rate <= SAMPLE_RATE_RANGE[1]):
        die(f"--sample-rate must be {SAMPLE_RATE_RANGE[0]}..{SAMPLE_RATE_RANGE[1]} Hz, got {args.sample_rate}")
    if args.channel is not None:
        if args.channel < 0:
            die(f"--channel is a 0-based channel index, got {args.channel}")
        if args.downmix:
            die("--channel and --downmix contradict each other: --channel keeps one channel, --downmix folds them all to stereo")
        if in_channels and args.channel >= in_channels:
            die(f"--channel {args.channel}: the track has {in_channels} channel(s), 0..{in_channels - 1}",
                kind="input", channels=in_channels)
        in_channels = 1  # what every later stage sees: the one channel kept
    if args.stereo_widen is not None:
        if args.mono:
            die("--stereo-widen and --mono contradict each other: there is no stereo image in a 1-channel output")
        # Widening scales the side signal (L-R). Duplicating a mono track to two channels leaves
        # L == R, so the side signal is exactly zero and scaling it changes nothing: --stereo is
        # not a way in, it is a way to a file that measures mono no matter the amount asked for.
        if in_channels == 1:
            die("--stereo-widen needs a real stereo source: mono has no stereo image to widen; keep it mono or "
                "use --stereo to duplicate it, but widening needs a real stereo source")
        if in_channels > 2 and not args.downmix:
            die(f"--stereo-widen needs a stereo track; this input has {in_channels} channels. Add --downmix to fold it "
                "to stereo first (the widening then happens after the downmix), or leave the channels alone.")

    envelope = (load_gain_envelope(args, dur)
                if (args.gain_envelope or args.gain_point) and target == "main" else None)
    ride = [gain_envelope_filter(envelope)] if envelope else []
    inputs: List[str] = ["-i", args.input]
    main_src = f"0:a:{args.audio_stream}"
    idx = 1
    if args.replace:
        inputs += ["-i", args.replace]
        main_src = f"{idx}:a:0"
        idx += 1

    clocked: List[str] = []

    def clock(path: str, pad: bool = False) -> List[str]:
        """A sound read alone on its file's clock (#787): an MPEG-TS/PS decode of it counted from
        the sound's own start. Beside a copied picture (-copyts would move it) nothing moves; a
        bed keeps a late start unpadded, as amix plays it from the output's start on any container."""
        bed = {} if keep_video else probe(path, required=False)
        clocked.extend([sound_clock(bed, pad=pad)] if bed.get("start_time") else [])
        return clocked[-1:] if bed.get("start_time") else []
    fx: List[str] = clock(args.replace or args.input, pad=True)
    if not keep_video:
        # A sound-only output of a track that starts after its file's origin (late against its
        # picture): the lead is written as silence, first, so every stage after it works on the
        # file's clock from 0 (--tempo retimes the lead with the sound). .wav and .flac have no
        # start time and lost it, .m4a kept it as an edit a decoder does not pad, so the
        # extraction played that much early (#539). Beside a copied picture the container holds
        # the start, and nothing is padded.
        if main_track_lead(args, meta):
            fx.append(PAD_SOUND_FROM_ZERO)
    if args.channel is not None:
        # #487: one channel by index, first, so every later stage works on it alone
        fx.append(f"pan=mono|c0=c{args.channel}")
    if args.downmix:
        # ITU-R BS.775: centre and surrounds at -3 dB (0.707), LFE dropped. pan's '<' scales each
        # output so its gains sum to 1 over the channels the input has (1/2.414 on 5.1, 1/3.121 on
        # 7.1), so in-phase channels at full scale cannot clip; '=' summed 2.7x and clipped a loud
        # 5.1 while the run said verified.
        fx.append(DOWNMIX_PAN)
    # A129: a limiter is the ceiling of what is delivered, so with a bed mixed in it runs after the
    # mix: on the voice alone, the music and effects added on top of it peaked over the ceiling
    # (--limit-ceiling -6 delivered 0 dBFS, --voice strong's -1 dBFS -0.2)
    limit_after_mix = bool(args.music or args.effects)
    post_limit: List[str] = []
    if args.voice:
        chain = voice_chain(args.voice, args.denoise_strength if args.denoise else None)
        if limit_after_mix and chain.endswith("," + VOICE_LIMITER):
            chain = chain[: -len("," + VOICE_LIMITER)]
            post_limit.append(VOICE_LIMITER)
        fx.append(chain)
    elif args.denoise:
        fx.append(f"afftdn=nf=-{args.denoise_strength:g}:tn=1")
    eq_bands, eq_curve = [], None
    if (args.eq or args.eq_file) and not (args.eq_file and dry_run_input_pending(args.eq_file)):
        # the bands run at the track's rate, before --sample-rate resamples (a pending input is planned at 48 kHz)
        track_rate = main_track_rate(args, meta)
        eq_bands, eq_curve = parametric_eq.build(args.eq, args.eq_file, args.eq_max_gain,
                                                 min(track_rate, args.sample_rate or track_rate) if track_rate else args.sample_rate or 48000)
        fx.extend([parametric_eq.chain(eq_bands)] if eq_bands else [])
    if args.gain:
        fx.append(f"volume={args.gain:g}dB")
    if target == "main":
        fx += ride
    if args.gate:
        fx.append(dynamics_filter("agate", args))
    if args.compress:
        fx.append(dynamics_filter("acompressor", args))
    if args.limit:
        limiter = dynamics_filter("alimiter", args)
        if args.limit_mode == "true-peak":
            limiter = true_peak_limiter(limiter, main_track_rate(args, meta) or 48000)  # a pending input is planned at 48 kHz
        (post_limit if limit_after_mix else fx).append(limiter)
    if args.mono:
        # after --downmix the track is the stereo fold-down, whatever the source had
        in_ch = 2 if args.downmix else (in_channels or 2)
        if in_ch == 2:
            fx.append("pan=mono|c0=0.5*c0+0.5*c1")
        elif in_ch > 2:
            fx.append("aformat=channel_layouts=mono")  # swresample's standard downmix (centre/LFE weighted)
        # 1 channel: already mono; the stereo pan used to halve it (-6 dB) because c1 was silence
    elif args.stereo:
        fx.append("aformat=channel_layouts=stereo")
    if args.stereo_widen is not None:
        # extrastereo widens by scaling the side (L-R) signal: m=1 is the input, m=3 is as wide
        # as it goes before the centre collapses. It runs after the channel layout is settled, so
        # a --downmix 5.1 source is widened on the stereo fold-down rather than on six channels.
        fx.append(f"extrastereo=m={1 + 2 * args.stereo_widen:g}")
    pans: Dict[str, Any] = {}
    fx += pan_source(pans, "--pan", args.pan, args.pan_law, 2 if args.downmix else in_channels)  # after the widening: width first, then position
    tempo_steps = atempo_steps(args.tempo) if args.tempo is not None and args.tempo != 1.0 else []
    if tempo_steps:
        # led by the samples atempo leaves out, at the rate the track has there (the source's:
        # --sample-rate resamples after the chain), or it opened 21 ms in (#523)
        fx.append(atempo_chain_with_lead([f"{f:.10g}" for f in tempo_steps], main_track_rate(args, meta)))
    # the main track's length in the output: the source's, or the source's / --tempo on an audio
    # output of the input's own sound (beside a picture, or for --replace, it is the picture's)
    main_dur = dur / args.tempo if dur and tempo_steps and not (keep_video or args.replace) else dur
    mix_rate = main_track_rate(args, meta)
    rate = args.sample_rate or mix_rate
    # where the output ends, which is where a fade-out has to end: --length-samples when it is
    # given (a fade timed on the source's length sat past the trim and was never heard)
    end_dur = args.length_samples / rate if args.length_samples is not None and rate else main_dur
    sound_end, sound_lead = (main_track_timing(args, meta)
                             if args.music_start or args.effects_start else (None, 0.0))
    if sound_end is not None and tempo_steps:
        sound_end = sound_lead + (sound_end - sound_lead) / args.tempo if keep_video else sound_end / args.tempo
    if not keep_video:
        sound_lead = 0.0  # the main track is padded from the output's zero above
    bounds = [t for t in (sound_end, end_dur, main_dur) if t]
    start_bound = min(bounds) if bounds else None
    for flag, start in (("--music-start", args.music_start), ("--effects-start", args.effects_start)):
        if start and start < sound_lead:
            die(f"{flag} {start:g} is before the main sound begins at {sound_lead:.6g} seconds",
                kind="input", start=start, main_track_start=sound_lead)
        if start and start_bound is not None and ((mix_rate and round(start * mix_rate) >= round(start_bound * mix_rate))
                                                   or (not mix_rate and start >= start_bound)):
            die(f"{flag} {start:g} must be before the bed is cut at {start_bound:.6g} seconds",
                kind="input", start=start, main_track_end=start_bound)
    if (args.gain_envelope or args.gain_point) and target != "main":
        start = getattr(args, f"{target}_start")
        if not start:
            envelope_dur = dur  # #808: an unplaced bed is bounded by the output, like main
        elif dry_run_input_pending(getattr(args, target)):
            envelope_dur = 0.0
        else:
            limits = ([max(0.0, start_bound - start)] if start_bound is not None else [])
            if target != "music" or not args.music_loop:
                target_meta = probe(getattr(args, target), role="inspect")
                target_length = own_length(target_meta.get("audio"))
                if target_length is not None:
                    limits.append(target_length)
            envelope_dur = min(limits) if limits else 0.0
        envelope = load_gain_envelope(args, envelope_dur)
        ride = [gain_envelope_filter(envelope)]
    if args.length_samples is not None and rate and rate != OPUS_DECODED_RATE and "libopus" in audio_codec_for(output, args.bitrate):
        # An Opus stream decodes at 48 kHz whatever rate went in (a 16 kHz track too), so the
        # decoded track has N * 48000 / rate samples and the count asked for is not the file's
        die(f"--length-samples counts at {rate} Hz, and an Opus output decodes at {OPUS_DECODED_RATE} Hz: "
            f"the file would not hold {args.length_samples} samples",
            kind="input", hint="add --sample-rate 48000 and give the length in 48 kHz samples, or write .wav/.flac")

    graph: List[str] = []
    graph.append(f"[{main_src}]{','.join(fx) if fx else 'anull'}[main]")
    last = "main"

    def bed_delay(start: float) -> List[str]:
        delay = start - sound_lead
        # FFmpeg 7.1/8.0 adelay padding can have unset timestamps, which the following atrim drops.
        return ([f"aresample={mix_rate}:{KEEP_TOP_BAND}", f"adelay={round(delay * mix_rate)}S:all=1", "asetpts=N/SR/TB"]
                if mix_rate else [f"adelay={round(delay * 1000)}:all=1", "asetpts=N/SR/TB"])

    if args.music:
        if args.music_loop:
            inputs += ["-stream_loop", "-1", "-i", args.music]
        else:
            inputs += ["-i", args.music]
        m = f"{idx}:a:0"
        idx += 1
        mfx = clock(args.music) + (["asetpts=PTS-STARTPTS"] if args.music_start else [])
        mfx += pan_source(pans, "--music-pan", args.music_pan, args.pan_law, bed_channels(args.music)) + [f"volume={args.music_volume:g}dB"]
        mfx += ride * (target == "music")
        if args.music_start:
            mfx += bed_delay(args.music_start)
        mfx.append(f"atrim=0:{main_dur:.6f}" if main_dur else "anull")
        # A142: a bed shorter than the output (and not looped) stops at its own end, so its fade
        # ends there: timed on the output's end it started after the bed had stopped at full level
        # ... and at the main track's end when the output runs past it (--length-samples): the
        # atrim above has cut the bed there. Without an explicit start these are timestamps, which
        # is what afade reads: a bed whose sound runs from 2 to 5 s fades at 5, not at its 3 s
        # length. With a start, every end (including the sound's) is on the filter clock, less its lead.
        ends = [t - sound_lead if args.music_start else t for t in (end_dur, main_dur, sound_end if args.music_start else None) if t]
        if args.music_fade_out and not args.music_loop and not dry_run_input_pending(args.music):
            bed_meta = probe(args.music)
            bed_stop = stream_end(bed_meta, "audio")
            if bed_stop is not None and bed_stop - file_origin(bed_meta) > 0:
                ends.append(args.music_start - sound_lead + (own_length(bed_meta.get("audio")) or 0) if args.music_start else bed_stop - file_origin(bed_meta))
        bed_end = min(ends) if ends else None
        if args.music_fade_out and bed_end:
            # a fade longer than the bed is cut to it, so the bed still ends silent (a 5 s fade on
            # a 2 s bed started at 0 and stopped at 60% gain)
            m_fade = min(args.music_fade_out, bed_end - (args.music_start - sound_lead if args.music_start else 0))
            mfx.append(f"afade=t=out:st={bed_end - m_fade:.6f}:d={m_fade:.6f}" if args.music_start else f"afade=t=out:st={bed_end - m_fade:.3f}:d={m_fade:g}")
        graph.append(f"[{m}]{','.join(mfx)}[music]")
        if args.duck:
            graph.append("[main]asplit=2[mainA][sc]")
            graph += duck_graph(args.duck_threshold, args.duck_amount, args.duck_attack, args.duck_release)
            graph.append("[mainA][ducked]amix=inputs=2:duration=first:dropout_transition=2:normalize=0[mix]")
        else:
            graph.append("[main][music]amix=inputs=2:duration=first:dropout_transition=2:normalize=0[mix]")
        last = "mix"

    if args.effects:
        # A third bed, mixed in at its own level and deliberately never ducked: effects are cut
        # to the picture, so dipping them under speech would move them off their own frames.
        inputs += ["-i", args.effects]
        e = f"{idx}:a:0"
        idx += 1
        efx = clock(args.effects) + (["asetpts=PTS-STARTPTS"] if args.effects_start else [])
        efx += pan_source(pans, "--effects-pan", args.effects_pan, args.pan_law, bed_channels(args.effects)) + [f"volume={args.effects_volume:g}dB"]
        efx += ride * (target == "effects")
        if args.effects_start:
            efx += bed_delay(args.effects_start)
        efx.append(f"atrim=0:{main_dur:.6f}" if main_dur else "anull")
        graph.append(f"[{e}]{','.join(efx)}[effects]")
        graph.append(f"[{last}][effects]amix=inputs=2:duration=first:dropout_transition=2:normalize=0[mixfx]")
        last = "mixfx"

    post: List[str] = list(post_limit)
    if args.fade_in:
        post.append(f"afade=t=in:st=0:d={args.fade_in:g}")
    if args.fade_out and end_dur:
        fade_out = min(args.fade_out, end_dur)  # cut to the output, so it still ends silent
        post.append(f"afade=t=out:st={end_dur - fade_out:.3f}:d={fade_out:g}")
    # The audio track is conformed to the source duration whenever it is known: padded with
    # silence if the graph came out short, trimmed if long. A mixed track can come out a few
    # hundredths short (amix's dropout_transition, a looped bed's atrim boundary), and with
    # -shortest below that used to shorten the *video* to match: 12.00 s in, 11.925 s out, four
    # frames of a stream-copied picture gone (#164). Padding the audio, not cutting the picture,
    # is the only correct answer for a tool whose contract says the video is never touched.
    if args.sample_rate:
        # #487: resampled after the mix and the fades, ahead of the sample count, which is in this rate
        post.append(f"aresample={args.sample_rate}:{KEEP_TOP_BAND}")
    conform_samples = None
    if args.length_samples is not None:
        # #486: an exact length asked for, counted at the track's rate (unknown only for a dry
        # run's pending input, whose real run pins it)
        conform_samples = args.length_samples
        post.append(conform_filter(conform_samples, rate))
    elif main_dur and (args.replace or args.music or keep_video):
        if rate:
            conform_samples = round(main_dur * rate)
            # counted in samples and ended on the timestamp, so sound that starts after the picture
            # still ends with it (conform_to_length, shared with grid, broll and multicam since #493)
            post.append(conform_to_length(main_dur, rate))
        else:
            # a dry run's pending input: no rate to count in yet; the real run counts samples
            post.append(f"apad,atrim=0:{main_dur:.6f}")
    if post:
        graph.append(f"[{last}]{','.join(post)}[out]")
        last = "out"

    # the picture is mapped first, so it stays stream 0 as in the source (#470: the sound was 0)
    cmd = ffmpeg_base() + ["-copyts"] * bool(clocked) + inputs + ["-filter_complex", ";".join(graph)] + (["-map", "0:v:0"] if keep_video else []) + ["-map", f"[{last}]"]
    if keep_video:
        cmd += ["-c:v", "copy"]
        if Path(output).suffix.lower() in (".mp4", ".mov", ".m4v"):
            cmd += ["-movflags", "+faststart"]
    elif has_video:
        cmd += ["-vn"]  # audio extension: the picture is dropped, not copied into a container that cannot hold it
    cmd += audio_codec_for(output, args.bitrate)
    if not keep_video:
        # audio-only outputs: a looped music bed is infinite, -shortest ends the run with the main track
        cmd.append("-shortest")
    def write() -> bool:
        if keep_video:
            return run_keeping_subtitles(cmd, output)
        run(cmd + [output])
        return bool(has_video and (meta.get("subtitle_streams") or meta.get("data_streams")))
    dropped_streams = write()
    r = probe(output, role="output")
    a = r["audio"]
    if r.get("video") and audio_out and not STATE.dry_run:
        die(f"{output} unexpectedly contains a video stream")
    info(f"wrote {output} ({fmt_secs(r['duration'])}, audio {a['codec']} {a['channels']}ch {a['sample_rate']}Hz"
         + (", video stream-copied" if has_video and not audio_out else ", video dropped" if has_video else "") + ")")
    audio_block: Dict[str, Any] = {"voice": args.voice, "stereo_widen": args.stereo_widen,
                                   "effects": bool(args.effects), "effects_volume": args.effects_volume if args.effects else None,
                                   "effects_start": args.effects_start if args.effects else None}
    if args.music:
        audio_block["music_volume"] = args.music_volume
        audio_block["music_start"] = args.music_start
        audio_block["duck"] = ({"amount_db": args.duck_amount, "threshold_db": round(args.duck_threshold, 4),
                                "threshold_linear": float(f"{db_to_linear(args.duck_threshold):.6g}"),
                                "ratio": DUCK_GATE_RATIO,
                                "attack_ms": args.duck_attack, "release_ms": args.duck_release}
                               if args.duck else None)
    verification: List[Dict[str, Any]] = []
    if args.length_samples is not None and not STATE.dry_run:
        verification.append(length_step(output, str(a.get("codec") or ""), args.length_samples))
    if args.sample_rate is not None and not STATE.dry_run:
        verification.append(property_step("sample_rate", args.sample_rate, a.get("sample_rate")))
    if args.channel is not None and not STATE.dry_run:
        verification.append(property_step("channels", 2 if args.stereo or args.pan is not None else 1, a.get("channels")))
    true_peak = args.limit and args.limit_mode == "true-peak"
    ceiling = args.limit_ceiling if args.limit_ceiling is not None else 0.0
    if true_peak and not STATE.dry_run:
        step, at = true_peak_step(output, ceiling), next(i for i, c in enumerate(cmd) if limiter in c)
        for passes in range(2, TRUE_PEAK_PASSES + 1):
            if step["ok"] or step["measured"] is None:
                break
            # #842: what the resampler back from 4x added comes off the limit inside the oversampled stage
            inner = float(re.search(r"alimiter=limit=([\d.]+)", limiter)[1]) / db_to_linear(step["measured"] - ceiling + 0.05)
            lowered = re.sub(r"alimiter=limit=[\d.]+", f"alimiter=limit={max(inner, 0.0625):.6f}", limiter, 1)
            cmd[at], limiter = cmd[at].replace(limiter, lowered), lowered
            info(f"true peak {step['measured']:g} dBTP over the {ceiling:g} ceiling: pass {passes} with the 4x limit at {20 * math.log10(max(inner, 0.0625)):.2f} dB")
            dropped_streams = write()
            step = true_peak_step(output, ceiling)
        verification.append(step)
        if not step["ok"] and step["measured"] is not None:
            die(f"true peak is still {step['measured']:g} dBTP after {TRUE_PEAK_PASSES} passes (--limit-ceiling {ceiling:g}); "
                "the way back from the 4x limiter overshoots more than its limit can absorb", kind="verification",
                output=output, verification=verification, hint="lower --limit-ceiling by the overshoot, or drive the limiter less")
    # only where the envelope is all that changes the main track's level can the written level be held to it
    # Channel 0 selects one channel, and a pan of 0 still places a mono source in stereo.
    measured = (bool(envelope) and target == "main" and args.channel is None and args.pan is None
                and not any(getattr(args, n) for n in GAIN_LEVEL_FLAGS))
    if measured and not STATE.dry_run:
        verification.append(gain_envelope_step(args.input, args.audio_stream, output, envelope, dur, args.gain or 0.0))
    if eq_bands and parametric_eq.boosts(eq_bands) and not STATE.dry_run:
        verification.append(parametric_eq.peak_step(output))
    audio_block.update(channel=args.channel, sample_rate=args.sample_rate)
    timing_block = {"tempo": args.tempo, "atempo": tempo_steps, "length_samples": args.length_samples,
                    "sample_rate": rate or None}
    emit(output, audio=audio_block, timing=timing_block, **({"verification": verification} if verification else {}), video=bool(has_video and not audio_out), audio_stream=args.audio_stream,
         **({"pan": pans} if pans else {}),
         **({"limiter": {"mode": "true-peak", "ceiling_dbtp": ceiling, "oversample": TRUE_PEAK_OVERSAMPLE}} if true_peak else {}),
         **({"gain_envelope": {"points": len(envelope["points"]), "interpolation": envelope["interpolation"], "target": target,
                               "first_t": envelope["points"][0][0], "last_t": envelope["points"][-1][0],
                               "measured": measured and not STATE.dry_run}} if envelope else {}),
         **({"eq": eq_bands} if args.eq or args.eq_file else {}), **({"eq_curve": eq_curve} if eq_curve else {}),
         dynamics=[f for f in (args.gate and "agate", args.compress and "acompressor", args.limit and "alimiter") if f],
         dropped_non_av_streams=dropped_streams,
         **({"silent": silent, "notes": notes} if silent else {}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
