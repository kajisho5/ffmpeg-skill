#!/usr/bin/env python3
"""Two-pass EBU R128 loudness normalisation (ffmpeg loudnorm), or just a measurement (--measure-only): loudness, level per octave band, stereo width.

Pass 1 measures integrated loudness, true peak, LRA and threshold; pass 2
applies loudnorm in linear mode with those measurements so the result hits
the target without the pumping of single-pass mode. Video is stream-copied.

Common targets: -14 LUFS (YouTube/Spotify), -16 (Apple Podcasts), -23 (EBU broadcast).

Examples:
  python3 loudness.py input.mp4                       # -14 LUFS, -1 dBTP
  python3 loudness.py podcast.wav -I -16 --tp -1.5 -o podcast_norm.wav
  python3 loudness.py input.mp4 --measure-only
  python3 loudness.py music.wav --lra 7                 # tighter loudness range target
"""
import argparse
import json
import os
import re
import sys

from _platforms import TP_TOLERANCE_DB

AUDIO_LENGTH_TOLERANCE = 0.03  # seconds: one AAC frame at 48 kHz is 0.021 s
LUFS_TOLERANCE = 1.0  # LU: a normalised file within this of the requested -I is on target
from _common.bands import measure as band_levels
from _common.decision import time_arg
from _common.probe import PROBED_AUDIO, probed_maps, sound_clock, shorter_than_a_loudness_block
from _common.emit import json_text, note, own_length, refuse
from _common.runner import ffmpeg_failure_extra
from _common.decision import KEEP_TOP_BAND, LOSSLESS_AUDIO_EXT, PAD_SOUND_FROM_ZERO, late_sound_lead
from _common import STATE, add_common, apply_common, emit, AUDIO_CODECS, refuse_unwritten_output, audio_codec_for, default_output, die, ffmpeg_base, info, probe, require_tool, run, run_analysis, run_keeping_subtitles, dry_run_input_pending



# --versions' named targets: integrated loudness (LUFS) and true-peak ceiling (dBTP)
VERSION_TARGETS = {
    "streaming": (-14.0, -1.0),     # YouTube, Spotify and most streaming services
    "ebu-r128": (-23.0, -1.0),      # EBU R128 broadcast
    "broadcast-jp": (-24.0, -1.0),  # ARIB TR-B32 (Japanese broadcast, LKFS = LUFS)
}


def parse_versions(text: str) -> "list":
    """[(label, lufs, tp)] from --versions; a refusal names the item that did not parse."""
    out, seen = [], set()
    for item in (x.strip() for x in text.split(",")):
        if not item:
            continue
        if item in VERSION_TARGETS:
            label, (lufs, tp) = item, VERSION_TARGETS[item]
        else:
            try:
                lufs_s, tp_s = item.split("/")
                lufs, tp = float(lufs_s), float(tp_s)
            except ValueError:
                die(f"--versions item {item!r} is neither a named target ({', '.join(VERSION_TARGETS)}) nor LUFS/TP such as -16/-1.5")
            if not (-70 <= lufs <= -5 and -9 <= tp <= 0):
                die(f"--versions item {item!r}: LUFS must be -70..-5 and TP -9..0 (loudnorm's ranges)")
            label = f"{lufs:g}lufs{tp:g}tp".replace("-", "m").replace(".", "_")
        if label in seen:
            die(f"--versions names {label!r} twice")
        seen.add(label)
        out.append((label, lufs, tp))
    if not out:
        die("--versions is empty")
    return out


def reported(stats: dict, *more: str) -> dict:
    """The `measured` block of a result: null for an input that does not exist yet, whose stats are stand-ins for the planned command."""
    return {k: None if stats.get("placeholder") else stats[k] for k in ("input_i", "input_tp", "input_lra", "input_thresh", "target_offset", *more)}


def measure(path: str, I: float, tp: float, lra: float) -> dict:
    if dry_run_input_pending(path):
        return {"input_i": "-20.0", "input_tp": "-3.0", "input_lra": "8.0", "input_thresh": "-30.0", "target_offset": "0.0", "silent": False, "placeholder": True}
    ffmpeg = require_tool("ffmpeg")
    # the first audio track, the one pass 2 normalises and probe() describes: without a -map,
    # FFmpeg measured the track with the default disposition or the most channels, and the gain
    # for that track was applied to a:0 (A110)
    cmd = [ffmpeg, "-hide_banner", "-nostdin", "-i", path, "-map", f"0:{PROBED_AUDIO}", "-vn",
           "-af", f"aresample=192000:async=1:min_hard_comp=0.01:{KEEP_TOP_BAND},loudnorm=I={I}:TP={tp}:LRA={lra}:print_format=json", "-f", "null", "-"]
    # Pass 1 is a measurement: it runs under --dry-run too, so the planned pass-2 command and
    # the reported input_i are real (before 1.4.6 a dry run returned a made-up -20 LUFS).
    proc = run_analysis(cmd, check=False, record=True)
    m = re.search(r"\{[^{}]*\"input_i\"[^{}]*\}", proc.stderr, re.S)
    if proc.returncode != 0 or not m:
        die(f"loudness measurement failed:\n{proc.stderr.strip()[-1500:]}", kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr))
    data = json.loads(m.group(0))
    data["too_short"] = False
    for k in ("input_i", "input_tp", "input_lra", "input_thresh", "target_offset"):
        if data.get(k) in (None, "-inf", "inf", "nan"):
            # A257: a clip shorter than one 400 ms gating block has no integrated loudness but a
            # true peak; that is not silence, and telling the caller to replace the audio was wrong.
            # The length decides it, not the peak: a long track under the absolute gate has a
            # finite peak and no integrated loudness as well, and stays "silent" as before.
            data["too_short"] = (data.get("input_tp") not in (None, "-inf", "inf", "nan")
                                 and shorter_than_a_loudness_block(audio_length(probe(path))))
            data["silent"] = not data["too_short"]
            return data
    data["silent"] = False
    return data


def loudnorm_mode(stats: dict, lufs: float, tp: float, lra: float) -> str:
    """The mode loudnorm runs pass 2 in, by its own rule (af_loudnorm.c init): linear only when the
    measured values are all usable and the linear gain keeps the true peak under the ceiling and
    the range within --lra; otherwise it falls back to dynamic, which compresses the range and can
    land away from the target on its own (A111). The values are the strings pass 1 printed, which
    are the ones pass 2 is given, so the comparison is ffmpeg's own. Checked against loudnorm's
    print_format=json normalization_type by test_loudnorm_mode_matches_what_ffmpeg_reports."""
    try:
        mi, mtp, mlra, mth = (float(stats[k]) for k in ("input_i", "input_tp", "input_lra", "input_thresh"))
    except (KeyError, TypeError, ValueError):
        return "dynamic"
    if mtp == 99 or mth == -70 or mlra == 0 or mi == 0:
        return "dynamic"
    return "linear" if mtp + (lufs - mi) <= tp and mlra <= lra else "dynamic"


def _normalize(args, meta: dict, stats: dict, lufs: float, tp_max: float, output: str) -> dict:
    """One normalised file at `lufs` / `tp_max`, measured after: the keys emit() takes for it."""
    sr = args.sample_rate or meta["audio"].get("sample_rate") or 48000
    ext = os.path.splitext(output)[1].lower()
    bitrate_pinned = args.audio_bitrate is not None
    # an AAC audio extension starts at its own rate (256k for .m4a/.aac), which is what it was
    # written at: a pinned --audio-bitrate and the raised retries below never reached it, so the
    # retries re-encoded at 256k and audio_bitrate_used said 192k, then 256k and 320k (A143)
    codec = AUDIO_CODECS.get(ext, [])
    own_rate = codec[codec.index("-b:a") + 1] if "aac" in codec and "-b:a" in codec else None
    bitrate = args.audio_bitrate or own_rate or "192k"

    dropped_streams = False
    # loudnorm emits its last block whole, and through the AAC encoder that came out as 0.1 s more
    # sound than the input had (a 90.000 s Reels export left at 90.100 s, which check.py fails):
    # the sound is trimmed back to the input's own length. `duration=` counts from the first sample,
    # so sound that starts late keeps its end (`end=` is a timestamp, and cut it). atrim follows
    # loudnorm directly: an aresample between them fails channel-layout negotiation on FFmpeg 5.1
    in_audio = audio_length(meta)
    # A sound-only output of a source whose sound starts after the file's origin (late against its
    # picture) carries that lead as silence: .wav and .flac have no start time and lost it, .m4a
    # kept it as an edit a decoder does not pad, so the file played that much early (#539). Beside
    # a copied picture the container holds the start, and nothing is padded.
    sound_only = ext in AUDIO_CODECS or not meta.get("video")
    lead = late_sound_lead(meta) if sound_only else 0.0
    # on the file's clock (-copyts and the shift, which pads the lead): an MPEG-TS/PS decode of the sound alone counted from the sound (#787)
    clock = sound_only and bool(meta.get("start_time"))

    def encode(tp: float, bitrate: str) -> None:
        nonlocal dropped_streams
        af = (
            f"aresample=192000:async=1:min_hard_comp=0.01:{KEEP_TOP_BAND},loudnorm=I={lufs}:TP={tp}:LRA={args.lra}"
            f":measured_I={stats['input_i']}:measured_TP={stats['input_tp']}:measured_LRA={stats['input_lra']}"
            f":measured_thresh={stats['input_thresh']}:offset={stats['target_offset']}:linear=true:print_format=summary"
        )
        if loudnorm_mode(stats, lufs, tp, args.lra) == "dynamic":
            # In dynamic mode loudnorm stamps the frames it buffers itself, and they jumped about
            # 0.1 s after a stretch of digital silence (FFmpeg 6.1) while the samples ran on: every
            # sound after the jump played 89 ms late against a copied picture, and atrim, which
            # counts time, cut as much off the end. The samples are restamped in order from the
            # first one's time (a late start keeps its lead). A gap in the source's sound is
            # filled with silence before loudnorm (aresample=async=1, both modes; from 10 ms
            # up, swresample's own threshold of 100 ms left an 80 ms gap closed): the restamp
            # closed it, and everything after the gap played that much early (review of #636).
            af += ",asetpts=N/SR/TB+STARTPTS"
        if in_audio:
            af += f",atrim=duration={float(in_audio) + lead * clock:.6f}"
        if lead:
            af += "," + PAD_SOUND_FROM_ZERO  # after the trim, which counts from the first sample
        af += f",aresample={sr}:{KEEP_TOP_BAND}"  # loudnorm writes 192 kHz; -ar's default way back lost 0.6 dB at 20 kHz (#842)
        cmd = ffmpeg_base() + ["-copyts"] * clock + ["-i", args.input, "-af", f"{sound_clock(meta)},{af}" if clock else af, "-ar", str(sr)]
        if ext in AUDIO_CODECS or not meta.get("video"):
            # the rate reaches an audio extension's codec when it was pinned or is AAC's (an
            # .mp3/.ogg/.opus left alone keeps its own setting, as it always has)
            cmd += ["-map", f"0:{PROBED_AUDIO}", "-vn"] + audio_codec_for(output, bitrate if ext not in AUDIO_CODECS or bitrate_pinned or own_rate else None)
        else:
            cmd += probed_maps(meta) + ["-c:v", "copy", "-c:a", "aac", "-b:a", bitrate]
            if ext in (".mp4", ".mov", ".m4v"):
                cmd += ["-movflags", "+faststart"]
            dropped_streams = run_keeping_subtitles(cmd, output)
            return
        cmd.append(output)
        run(cmd)

    encode(tp_max, bitrate)
    if STATE.dry_run:
        # pass 1 measured the input for real; there is no output to measure
        if stats.get("placeholder"):
            note("the measured_* values and the offset in the planned command are stand-ins: a real run measures them from the input")
        return {"output": output, "measured": reported(stats, "silent"),
                "loudnorm_mode": None if stats.get("placeholder") else loudnorm_mode(stats, lufs, tp_max, args.lra)}
    after = measure(output, lufs, tp_max, args.lra)
    # loudnorm holds the ceiling on the float samples it outputs; the lossy encoder then adds
    # its own overshoot. ffmpeg's native AAC at 192k turned one transient of a 12-minute film
    # from -2.4 dBFS into +3.7 dBFS, so the file measured +1.2 dBTP after "--tp -1" and
    # check.py's fix hint pointed straight back here. Two remedies, in this order: more bits
    # (256k, then 320k: the overshoot is quantisation noise and shrinks with bitrate, and the
    # loudness target is untouched) when the caller did not pin the bitrate; then a lower
    # loudnorm ceiling by the measured overshoot, which in linear mode also lowers the
    # integrated loudness -- reported, never hidden.
    ceiling, rounds = tp_max, 0
    steps = [] if bitrate_pinned or ext in AUDIO_CODECS and "aac" not in AUDIO_CODECS[ext] else [b for b in ("256k", "320k") if _kbps(b) > _kbps(bitrate)]
    while not after.get("silent") and float(after["input_tp"]) > tp_max + TP_TOLERANCE_DB and rounds < 5:
        rounds += 1
        overshoot = float(after["input_tp"]) - tp_max
        if steps:
            bitrate = steps.pop(0)
            info(f"true peak {float(after['input_tp']):.2f} dBTP exceeds the requested {tp_max:g} dBTP after encoding "
                 f"(codec overshoot); re-encoding at {bitrate}")
        else:
            ceiling -= overshoot + 0.2
            info(f"true peak {float(after['input_tp']):.2f} dBTP exceeds the requested {tp_max:g} dBTP after encoding "
                 f"(codec overshoot); re-encoding with the loudnorm ceiling at {ceiling:.2f} dBTP")
        encode(ceiling, bitrate)
        after = measure(output, lufs, tp_max, args.lra)
    if not after.get("silent"):
        info(f"result:   {float(after['input_i']):.1f} LUFS, TP {float(after['input_tp']):.1f} dBTP (target {lufs} LUFS, TP <= {tp_max:g})")
    result = {k: after[k] for k in ("input_i", "input_tp", "input_lra", "input_thresh", "target_offset", "silent")}
    result["tp_ceiling_used"] = round(ceiling, 2)
    if ext not in AUDIO_CODECS or "aac" in AUDIO_CODECS[ext] or bitrate_pinned:
        # a pinned rate reaches an .mp3/.ogg/.opus codec too (A143); unpinned, those keep their own
        result["audio_bitrate_used"] = bitrate
    result["encodes"] = rounds + 1
    # the mode of the last encode: its ceiling is the one the file was made with
    result["loudnorm_mode"] = loudnorm_mode(stats, lufs, ceiling, args.lra)
    if not after.get("silent") and not after.get("too_short") and abs(float(after["input_i"]) - lufs) > LUFS_TOLERANCE:
        if result["loudnorm_mode"] == "dynamic":
            # A111: the miss is loudnorm's dynamic mode, not an encoder overshoot (it happens on a
            # lossless output too): a linear gain to the target would have put the true peak over
            # the ceiling, or the range is wider than --lra
            result["note"] = (f"integrated loudness is {float(after['input_i']) - lufs:+.1f} LU from the target because "
                              f"loudnorm could not apply one linear gain (the input's true peak {float(stats['input_tp']):.1f} dBTP "
                              f"plus the gain would pass the {ceiling:.2f} dBTP ceiling, or its range "
                              f"{float(stats['input_lra']):.1f} LU is outside 0 < LRA <= --lra {args.lra:g}) and fell back to "
                              f"dynamic mode, which compresses the range; a lower -I, a higher --tp or a wider --lra keeps it linear")
        else:
            result["note"] = (f"integrated loudness is {float(after['input_i']) - lufs:+.1f} LU from the target because the "
                              f"true-peak ceiling had to absorb the encoder's overshoot; a lossless delivery (wav/flac) or a pinned "
                              f"higher --audio-bitrate keeps both")
    if not after.get("silent") and float(after["input_tp"]) > tp_max + TP_TOLERANCE_DB:
        die(f"true peak is still {float(after['input_tp']):.2f} dBTP after {rounds + 1} encodes (requested <= {tp_max:g}); "
            f"the encoder overshoots more than the loudnorm ceiling can absorb at this bitrate",
            kind="verification", output=output, result=result,
            hint="raise --audio-bitrate (e.g. 256k) or deliver a lossless format (wav/flac) and let the platform encode")
    if after.get("silent") or after.get("too_short"):
        # an output with no integrated loudness was not measured against the target: through
        # 3.6 a silent one passed this step (ok: true) with -inf in its numbers
        verification = [{"step": "loudness", "ok": False, "target_lufs": lufs, "target_tp": tp_max,
                         "property": "loudness", "expected": {"lufs": lufs, "tp_max": tp_max},
                         "reason": "not_measured: the output has no integrated loudness ("
                                   + ("silent" if after.get("silent") else "shorter than one 400 ms block") + ")",
                         "provenance": "user_specified"}]
    else:
        verification = [{"step": "loudness",
                         "ok": abs(float(after["input_i"]) - lufs) <= LUFS_TOLERANCE and float(after["input_tp"]) <= tp_max + TP_TOLERANCE_DB,
                         "lufs": float(after["input_i"]), "tp": float(after["input_tp"]), "target_lufs": lufs, "target_tp": tp_max,
                         "property": "loudness", "expected": {"lufs": lufs, "tp_max": tp_max},
                         "measured": {"lufs": float(after["input_i"]), "tp": float(after["input_tp"])},
                         "delta": {"lufs": round(float(after["input_i"]) - lufs, 2), "tp": round(float(after["input_tp"]) - tp_max, 2)},
                         "tolerance": {"lufs": LUFS_TOLERANCE, "tp": TP_TOLERANCE_DB}, "provenance": "user_specified"}]
    written = probe(output, role="output")
    out_audio = audio_length(written)
    if in_audio and out_audio:
        # a levels pass changes no timing: the sound is as long as the input's, to one AAC frame
        tol = max(1024.0 / float(sr), AUDIO_LENGTH_TOLERANCE)
        want = float(in_audio) + lead  # the padded lead is part of a sound-only output's length
        verification.append({"step": "duration", "property": "audio_duration", "ok": abs(out_audio - want) <= tol,
                             "expected": round(want, 3), "measured": round(float(out_audio), 3),
                             "delta": round(float(out_audio) - want, 3), "tolerance": round(tol, 3),
                             "provenance": "input_premeasurement"})
    else:
        # a length that could not be read is not a length that matched
        verification.append({"step": "duration", "property": "audio_duration", "ok": False,
                             "reason": "not_measured: the " + ("input" if not in_audio else "output") + " reports no duration"})
    return {"output": output, "result": result, "dropped_non_av_streams": dropped_streams,
            "measured": reported(stats, "silent"),
            "targets": {"lufs": lufs, "tp": tp_max, "lra": args.lra}, "verification": verification}


def _versions(args, meta: dict, plan: list) -> int:
    """--versions: one file per target from the one master, each a whole two-pass normalisation
    (pass 1 is per target: loudnorm's target_offset depends on it) measured after. `verified` is
    true only when every version met its own target."""
    versions, steps, dropped = [], [], False
    for label, lufs, tp in plan:
        out = default_output(args.input, f"loudnorm_{label}")
        stats = measure(args.input, lufs, tp, args.lra)
        if stats.get("too_short"):
            refuse("input", "audio_too_short",
               f"input audio peaks at {stats.get('input_tp')} dBTP but is shorter than one 400 ms loudness block, so it has "
               "no integrated loudness to normalise from (this is not silence)", input_tp=stats.get("input_tp"))
        if stats.get("silent"):
            die("input audio is silent; loudness normalisation is meaningless (use audio.py --replace to add a track)")
        doc = _normalize(args, meta, stats, lufs, tp, out)
        dropped = dropped or bool(doc.get("dropped_non_av_streams"))
        versions.append({"target": label, "output": out, "targets": {"lufs": lufs, "tp": tp, "lra": args.lra},
                         **({"result": doc["result"]} if "result" in doc else {})})
        steps += [dict(st, version=label) for st in doc.get("verification") or []]
    outputs = [v["output"] for v in versions]
    emit(None, versions=versions, outputs=outputs, verification_paths=outputs, dropped_non_av_streams=dropped,
         **({"verification": steps} if steps else {}))
    if not STATE.json and not STATE.plan:
        print("\n".join(v["output"] for v in versions))  # one path per line, as a single run prints its one
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input")
    ap.add_argument("-o", "--output", help="output file (default: <name>_loudnorm.<ext>)")
    ap.add_argument("-I", "--lufs", "--target", type=float, default=-14.0, help="integrated loudness target in LUFS (default -14)")
    ap.add_argument("--tp", "--true-peak", type=float, default=-1.0, help="true peak ceiling in dBTP (default -1)")
    ap.add_argument("--lra", type=float, default=11.0, help="loudness range target in LU (default 11)")
    ap.add_argument("--measure-only", action="store_true", help="print the measured stats as JSON and exit")
    ap.add_argument("--bands", choices=("octave", "third_octave"), help="with --measure-only: the average level per band, unweighted dBFS over the blocks a gate keeps (#805)")
    ap.add_argument("--stereo-width", action="store_true", help="with --measure-only: L/R correlation and side-to-mid dB over the same blocks (#805)")
    ap.add_argument("--per-channel", action="store_true", help="with --bands: each channel's levels too")
    ap.add_argument("--start", help="with --bands/--stereo-width: window start (seconds or mm:ss from the first sample)")
    ap.add_argument("--end", help="with --bands/--stereo-width: window end, in seconds from the first sample (--end 30 is the first 30 s: the duration to measure when --start is 0)")
    ap.add_argument("--audio-bitrate", default=None, help="audio bitrate: AAC's in a video container (default 192k), and the codec's of a lossy audio output (.m4a/.aac default 256k, .mp3/.ogg/.opus their own setting); "
                         "refused for .wav/.flac/.aif/.aiff/.caf/.mka. Raised to 256k/320k for AAC only when the encoder overshoots the true-peak ceiling and you did not pin it")
    ap.add_argument("--versions", metavar="LIST",
                    help="write one normalised file per target from this master, each measured after: a comma list of "
                         + ", ".join(f"{n} ({i:g} LUFS / {t:g} dBTP)" for n, (i, t) in VERSION_TARGETS.items())
                         + ", or LUFS/TP pairs such as -16/-1.5; files are <name>_loudnorm_<target>.<ext> (not with -o)")
    ap.add_argument("--sample-rate", type=int, help="output sample rate (default: 48000; loudnorm upsamples internally to 192k)")
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)
    # parsed before anything is measured, and an explicitly empty --versions ('' or ',') is refused
    # by parse_versions rather than read as "not given", which wrote one default file instead
    plan = parse_versions(args.versions) if args.versions is not None else None
    # A124/A185: loudnorm's own ranges, checked here as --versions checks its items. Outside them
    # the measurement pass failed inside ffmpeg (kind ffmpeg, with a page of stderr)
    for flag, value, lo, hi, unit in (("-I/--lufs", args.lufs, -70.0, -5.0, "LUFS"), ("--tp", args.tp, -9.0, 0.0, "dBTP"),
                                      ("--lra", args.lra, 1.0, 50.0, "LU")):
        if not lo <= value <= hi:
            die(f"{flag} must be {lo:g}..{hi:g} {unit} (loudnorm's range), got {value:g}")
    if args.sample_rate is not None and args.sample_rate <= 0:
        die(f"--sample-rate must be a positive number of Hz, got {args.sample_rate}")
    if plan is not None and args.output:
        die("--versions writes one file per target, named <name>_loudnorm_<target>.<ext>; it does not take -o")

    meta = probe(args.input)
    if not meta.get("audio"):
        die("input has no audio stream")
    asked = bool(args.bands or args.stereo_width)
    for flag, given, needs in (("--bands/--stereo-width", asked, args.measure_only), ("--per-channel", args.per_channel, args.bands),
                               ("--start/--end", args.start or args.end, asked)):
        if given and not needs:
            die(f"{flag} belongs to {'--measure-only' if flag.startswith('--bands') else '--bands'}"
                f"{'' if flag.startswith('--bands') or flag == '--per-channel' else ' or --stereo-width'}; this run does not take it")
    start, end = (time_arg(args.start, "--start") if args.start else 0.0), (time_arg(args.end, "--end") if args.end else None)
    if end is not None and end <= start:  # a negative is time_arg's refusal
        die(f"--end must be after --start and after 0 (got --start {start:g} s and --end {end:g} s)")
    extra = band_levels(args.input, args.bands, args.stereo_width, args.per_channel, start, end, meta) if asked and not dry_run_input_pending(args.input) else {}
    out_ext = os.path.splitext(args.output or default_output(args.input, "loudnorm"))[1].lower()
    if not args.measure_only:
        # loudnorm encodes the sound: a .wma name (an -o, or a .wma input's default) is refused
        # before the measuring pass, not after it (#517)
        refuse_unwritten_output(args.output or default_output(args.input, "loudnorm"))
    if args.audio_bitrate is not None and not args.measure_only and out_ext in LOSSLESS_AUDIO_EXT:
        # A143: the rate was dropped without a word; a lossless codec has none to set
        die(f"--audio-bitrate has no effect on a lossless {out_ext} output; drop it, or write a lossy one (.m4a, .mp3, ...)")
    if plan is not None and not args.measure_only:
        # each version measures the master against its own target (loudnorm's offset depends on
        # it): a pass against -I/--tp first would be one more full decode whose result is unused
        return _versions(args, meta, plan)

    stats = measure(args.input, args.lufs, args.tp, args.lra)
    if stats.get("too_short"):
        info(f"audio is shorter than one 400 ms loudness block: no integrated loudness (true peak {stats.get('input_tp')} dBTP)")
        if args.measure_only:
            measured = {"silent": False, "too_short": True, "input_i": None, "input_tp": stats.get("input_tp")}
            if STATE.json:
                emit(None, measured=measured, **extra)
            else:
                print(json_text({**measured, **extra}, indent=2))
            return 0
        refuse("input", "audio_too_short",
               f"input audio peaks at {stats.get('input_tp')} dBTP but is shorter than one 400 ms loudness block, so it has "
               "no integrated loudness to normalise from (this is not silence)", input_tp=stats.get("input_tp"))
    if stats.get("silent"):
        info("audio is silent (integrated loudness -inf); nothing to normalise")
        if args.measure_only:
            if STATE.json:
                emit(None, measured={"silent": True, "input_i": "-inf"}, **extra)
            else:
                print(json_text({"silent": True, "input_i": "-inf", **extra}, indent=2))
            return 0
        die("input audio is silent; loudness normalisation is meaningless (use audio.py --replace to add a track)")
    if not stats.get("placeholder"):
        info(f"measured: {float(stats['input_i']):.1f} LUFS, TP {float(stats['input_tp']):.1f} dBTP, LRA {float(stats['input_lra']):.1f} LU")
    if args.measure_only:
        measured = reported(stats)
        if STATE.json:
            emit(None, measured=measured, **extra)  # the contract's document shape (status, commands), not a bare dict
        else:
            print(json_text({**measured, **extra}, indent=2))
        return 0

    output = args.output or default_output(args.input, "loudnorm")
    doc = _normalize(args, meta, stats, args.lufs, args.tp, output)
    emit(doc.pop("output"), **doc)
    return 0


def audio_length(meta: dict) -> "Optional[float]":
    """The sound's own length: the stream's duration, else Matroska's DURATION tag. Never the
    container's, which is the picture's when the picture runs longer (and would fail a correct
    output against an expected length the sound never had)."""
    return own_length(meta.get("audio"))


def _kbps(value: str) -> int:
    v = value.lower().rstrip("k")
    try:
        return int(float(v)) if value.lower().endswith("k") else int(float(v)) // 1000
    except ValueError:
        return 0


if __name__ == "__main__":
    sys.exit(main())
