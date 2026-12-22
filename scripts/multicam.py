#!/usr/bin/env python3
"""Multicam: align two or more cameras (and an optional external recorder) by
audio, then cut between them from a simple switch list.

All sources are aligned to the FIRST input (the reference) using the same
cross-correlation as sync.py. The output takes video from whichever camera the
switch list names for each time range (reference timeline), and audio from the
reference unless --audio picks another source.

Switch list format: "START-END:CAM,START-END:CAM,..." with times on the
reference timeline (seconds or mm:ss) and CAM = input index (0 = reference).
Gaps fall back to camera 0.

Each camera's `confidence` (in the report, and warned on stderr below 0.1)
is how well its audio matched the reference's, not a guarantee the cut lands
in sync: a source with no shared audio event (music-only vs. a silent room,
or two rooms recording different conversations) can score low and still get
an offset applied. Check it before trusting a low-confidence multicam edit.
This aligns audio tracks to each other, the same as sync.py, and does not
check lip sync (mouth movement vs. audio) at all -- see sync.py's docstring.

Examples:
  python3 multicam.py camA.mp4 camB.mp4 --offsets-only                    # just report the offsets
  python3 multicam.py camA.mp4 camB.mp4 --switch "0-12:0,12-30:1,30-45:0" -o edit.mp4
  python3 multicam.py camA.mp4 camB.mp4 recorder.wav --audio 2 --switch "0-20:0,20-40:1" --fix-drift
  python3 multicam.py camA.mp4 camB.mp4 --auto 8 -o edit.mp4              # alternate cameras every 8 s
"""
import argparse
import math
import os
import sys
from typing import Dict, List, Optional, Tuple

from _common import guard_sidecar, write_sidecar, mix_color_chains, video_args, aac_args, add_common, apply_common, default_output, die, emit, ffmpeg_base, info, time_arg, probe, run, X264_PRESETS, fmt_secs, decode_pcm_mono, rms_envelope, STATE, fps_value, rate_text
from _common.emit import json_text, note, record_fallback, record_skip, warn
from _common.decision import KEEP_TOP_BAND, av_trim, conform_output_t, conform_to_length, rebase_project_paths, source_rate
from _common.probe import display_size, square_pixels, square_pixels_note
from _common.emit import input_length
from sync import measure_offset

ENERGY_WINDOW_S = 0.25  # --switch energy: loudness measured over this window on the reference timeline
ENERGY_RATE = 8000      # decode rate for the per-camera loudness envelope


def parse_switch(spec: str, n: int) -> List[Tuple[float, float, int]]:
    out = []
    for raw in spec.split(","):
        raw = raw.strip()
        if not raw:
            continue
        try:
            rng, cam = raw.rsplit(":", 1)
            a, b = rng.rsplit("-", 1)
            c = int(cam)
        except ValueError:
            die(f"bad switch entry '{raw}' (want START-END:CAM)")
        s, e = time_arg(a, f"--switch {raw!r} start"), time_arg(b, f"--switch {raw!r} end")
        if not 0 <= c < n:
            die(f"camera {c} does not exist (inputs are 0..{n - 1})")
        if e <= s:
            die(f"switch entry '{raw}': end must be after start")
        if round(e, 3) <= round(s, 3):
            # the cut list (--edl, `cuts`) is written to the millisecond: this range was its
            # "0.000-0.000", a line cut.py --segments refuses (the scenes.py --edl sibling)
            die(f"switch entry '{raw}': shorter than a millisecond, the precision the cut list is written in",
                kind="input")
        out.append((s, e, c))
    out.sort()
    # A132: ranges on one timeline cannot overlap. The fill below kept both, so the picture of the
    # overlap played twice while the sound played once, and every later cut ran behind it
    for (s0, e0, _c0), (s1, e1, _c1) in zip(out, out[1:]):
        if s1 < e0:
            die(f"--switch ranges overlap: {fmt_secs(s0)}-{fmt_secs(e0)} and {fmt_secs(s1)}-{fmt_secs(e1)} "
                "(on the reference timeline each moment has one camera)", kind="input")
    return out


def energy_switch(inputs: List[str], metas: List["Dict"], offsets: List[float], ratios: List[float],
                  ref_dur: float, min_shot: float, window_s: float = ENERGY_WINDOW_S) -> List[Tuple[float, float, int]]:
    """Auto-switch cuts: at every `window_s` step on the reference timeline, cut to whichever
    camera (of those WITH video) measures the loudest audio at that moment, then merge the
    winners into runs and fold any run shorter than `min_shot` into its neighbour. This is a
    measured loudest-camera pick, the same spirit as scenes.py --rank-by audio: it is a proxy for
    "who is talking", not a judgement -- a loud crowd or a camera with a hot mic wins over a
    quiet subject exactly like scenes.py's own audio ranking does."""
    candidates = [c for c, m in enumerate(metas) if m.get("video")]
    if not candidates:
        die("no input has video; --switch energy needs at least one camera with a picture")
    envs: "Dict[int, List[float]]" = {}
    step = max(1, int(ENERGY_RATE * window_s))
    for c in candidates:
        samples = decode_pcm_mono(inputs[c], ENERGY_RATE, check=False)
        envs[c] = rms_envelope(samples, step) if samples else []
    n_windows = max(1, int(math.ceil(ref_dur / window_s)))
    winners: List[int] = []
    for i in range(n_windows):
        t = i * window_s
        best_c, best_v = candidates[0], -1.0
        for c in candidates:
            src_t = (t - offsets[c]) * ratios[c]
            idx = int(src_t / window_s)
            env = envs[c]
            val = env[idx] if 0 <= idx < len(env) else -1.0
            if val > best_v:
                best_v, best_c = val, c
        winners.append(best_c)
    # collapse into runs
    runs: List[List] = []
    for i, c in enumerate(winners):
        t0, t1 = i * window_s, min(ref_dur, (i + 1) * window_s)
        if runs and runs[-1][2] == c:
            runs[-1][1] = t1
        else:
            runs.append([t0, t1, c])
    # fold a run shorter than min_shot into its neighbour: the next run if there is one, else the
    # previous one -- a single pass is enough because folding only ever lengthens a run, and a
    # run just extended is re-checked on the next iteration through the while loop.
    changed = True
    while changed and len(runs) > 1:
        changed = False
        for i, r in enumerate(runs):
            if r[1] - r[0] < min_shot:
                if i + 1 < len(runs):
                    runs[i + 1][0] = r[0]
                else:
                    runs[i - 1][1] = r[1]
                del runs[i]
                changed = True
                break
    return [(s, e, c) for s, e, c in runs]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("inputs", nargs="+", help="reference camera first, then other cameras / recorders")
    ap.add_argument("-o", "--output", help="output file (default: <reference>_multicam.mp4)")
    ap.add_argument("--switch", help="switch list START-END:CAM,... on the reference timeline, or "
                                     "the literal 'energy' to auto-switch to whichever camera is "
                                     "loudest at each moment (respecting --min-shot)")
    ap.add_argument("--auto", type=float, help="no switch list: next camera every N seconds, > 0")
    ap.add_argument("--min-shot", type=float, default=1.5,
                    help="--switch energy: never cut to a new camera for less than this many "
                         "seconds (default 1.5)")
    ap.add_argument("--edl", help="write the resulting cut list to this file, one START-END per line "
                                  "(cut.py --segments format); the camera index for each cut is in "
                                  "the JSON `cuts` field alongside it")
    ap.add_argument("--write-project", help="also write a render.py-compatible project JSON to this "
                                            "file, reproducing the exact same cut decision: one "
                                            "clips[] entry per cut, naming that cut's own camera "
                                            "file with in/out on THAT camera's timeline (the "
                                            "reference cut shifted by its measured offset). Running "
                                            "render.py on it reproduces this same edit; the combined "
                                            "output above is still written as usual.")
    ap.add_argument("--audio", type=int, default=0, help="input index to take audio from (default 0 = reference)")
    ap.add_argument("--offsets-only", action="store_true", help="print the measured offsets and exit")
    ap.add_argument("--max-offset", type=float, default=30.0, help="largest offset searched in seconds, > 0 (default 30)")
    ap.add_argument("--analyze-seconds", type=float, default=120.0, help="seconds of audio read per file, > 0 (default 120, at most 900)")
    ap.add_argument("--fix-drift", action="store_true", help="also correct clock drift of each source (long recordings)")
    ap.add_argument("--width", type=int, help="output width, > 0 (default: reference)")
    ap.add_argument("--height", type=int, help="output height, > 0 (default: reference)")
    ap.add_argument("--fps", type=fps_value, help="output fps (default: reference)")
    ap.set_defaults(crf=18)  # --quality's default (the --crf alias was removed in 2.0)
    ap.add_argument("--preset", default="medium", choices=X264_PRESETS, help="x264 preset")
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)
    if not args.offsets_only:  # an offsets-only run writes nothing
        media_out = args.output or default_output(args.inputs[0], "multicam", "mp4")
        guard_sidecar(args.edl, *args.inputs, siblings=(args.write_project, media_out))
        guard_sidecar(args.write_project, *args.inputs, siblings=(media_out,))
        if args.edl or args.write_project:  # refused up front with them, before any decode
            guard_sidecar(media_out, *args.inputs)
    if args.analyze_seconds > 900:
        die(f"--analyze-seconds {args.analyze_seconds:g}: the window is decoded into memory; 900 s is the ceiling")
    if not 0 <= args.audio < len(args.inputs):
        die(f"--audio {args.audio}: inputs are numbered 0..{len(args.inputs) - 1}")

    n = len(args.inputs)
    if n < 2:
        die("give at least two inputs")
    metas = [probe(p) for p in args.inputs]
    for p, m in zip(args.inputs, metas):
        if not m.get("audio"):
            die(f"{p} has no audio to align with")
    if not metas[0].get("video"):
        die("the reference (first input) must have video")

    offsets = [0.0]
    ratios = [1.0]
    conf = [1.0]
    # A131: per camera, why --fix-drift measured no drift (too_short / low_confidence, as sync.py
    # says it); None when it was measured, and for the reference, which is the clock (0 by definition)
    drift_skipped: List[object] = [None]
    for p in args.inputs[1:]:
        off, score = measure_offset(args.inputs[0], p, 0.0, args.analyze_seconds, 20.0, args.max_offset, 1.0)
        ratio = 1.0
        skipped_reason = None
        if args.fix_drift:
            ref_dur = input_length(metas[0])
            sec_dur = input_length(probe(p))
            overlap_end = min(ref_dur, sec_dur + off)
            window = 60.0
            head_len = min(args.analyze_seconds, overlap_end)
            tail_start = overlap_end - window
            if tail_start <= head_len / 2 + 5:
                skipped_reason = "too_short"
                record_skip(f"{p} too short to measure drift reliably; skipping drift correction", "drift_correction_skipped",
                            path=p, reason=skipped_reason, overlap_seconds=round(overlap_end, 3), drift_window=window)
            else:
                ref_start, sec_start = tail_start, tail_start - off
                if sec_start < 0:
                    ref_start -= sec_start
                    sec_start = 0.0
                from sync import decode_mono, envelope, cross_correlate, refine, SR
                ref_s = decode_mono(args.inputs[0], window, ref_start)
                oth_s = decode_mono(p, window, sec_start)
                step = int(SR * 0.02)
                lag, sc = cross_correlate(envelope(ref_s, step), envelope(oth_s, step), int(2.0 * SR / step))
                residual = refine(ref_s, oth_s, lag * step / SR, int(SR * 0.001), 0.04)
                elapsed = (ref_start + window / 2) - head_len / 2
                if elapsed > 0 and sc > 0.1:
                    ratio = 1.0 - residual / elapsed
                    off = off + (ratio - 1.0) * (head_len / 2)
                else:
                    skipped_reason = "low_confidence"
                    record_skip(f"could not measure drift with confidence for {p}; skipping drift correction",
                                "drift_correction_skipped", path=p, reason=skipped_reason,
                                confidence=round(max(0.0, sc), 3), measured_over_seconds=round(elapsed, 2))
        drift_skipped.append(skipped_reason)
        offsets.append(off)
        ratios.append(ratio)
        conf.append(score)
        info(f"{p}: offset {off:+.3f}s (confidence {score:.2f})"
             + (f", drift {(ratio - 1) * 1e6:+.0f} ppm" if args.fix_drift and not skipped_reason else
                f", drift not measured ({skipped_reason})" if args.fix_drift else ""))
        if score < 0.1:
            warn(f"{p} has low correlation confidence ({score:.2f}); check that it shares an audio event with the reference before "
                 "trusting this offset", "sync_low_confidence", path=p, confidence=round(score, 3))

    report = {"inputs": args.inputs, "offsets_seconds": [round(o, 4) for o in offsets],
              "confidence": [round(c, 3) for c in conf]}
    if args.fix_drift:
        report["drift_ppm"] = [None if why else round((r - 1) * 1e6, 1) for r, why in zip(ratios, drift_skipped)]
        report["drift_skipped_reason"] = drift_skipped
    if args.offsets_only:
        emit(None, **report)
        if not args.json:
            for p, o, c in zip(args.inputs, offsets, conf):
                print(f"{p}: {o:+.3f}s (confidence {c:.2f})")
        return 0

    if args.min_shot <= 0:
        die(f"--min-shot must be positive, got {args.min_shot:g}")
    ref_dur = input_length(metas[0])
    energy_mode = args.switch == "energy"
    if energy_mode:
        cuts = energy_switch(args.inputs, metas, offsets, ratios, ref_dur, args.min_shot)
    elif args.switch:
        cuts = parse_switch(args.switch, n)
    elif args.auto:
        cams = [i for i, m in enumerate(metas) if m.get("video")]
        cuts, t, k = [], 0.0, 0
        while t < ref_dur:
            cuts.append((t, min(ref_dur, t + args.auto), cams[k % len(cams)]))
            t += args.auto
            k += 1
        # a clip a little longer than a multiple of N (its sound ends some milliseconds after its picture) ended on a
        # flash of the next camera: a last shot much shorter than the others stays on the one before it
        if len(cuts) > 1 and cuts[-1][1] - cuts[-1][0] < min(args.min_shot, args.auto / 2):
            cuts[-2:] = [(cuts[-2][0], cuts[-1][1], cuts[-2][2])]
    else:
        die("give --switch or --auto (or --offsets-only)")
    # fill gaps with camera 0 and clip to the reference length
    filled: List[Tuple[float, float, int]] = []
    cursor = 0.0
    for s, e, c in cuts:
        s, e = max(0.0, s), min(ref_dur, e)
        if s > cursor:
            filled.append((cursor, s, 0))
        if e > s:
            filled.append((s, e, c))
        cursor = max(cursor, e)
    if cursor < ref_dur:
        filled.append((cursor, ref_dur, 0))
    # a gap or a clipped range under a millisecond is nothing at the precision the cut list is
    # written in (--switch "0.0004-3:1" left a leading "0.000-0.000", the line cut.py --segments
    # refuses, and a 0.4 ms trim in the render): its neighbour takes it, so the timeline stays whole
    whole: List[Tuple[float, float, int]] = []
    carry: Optional[float] = None
    for s, e, c in filled:
        if carry is not None:
            s, carry = carry, None
        if round(e, 3) <= round(s, 3):
            if whole:
                whole[-1] = (whole[-1][0], e, whole[-1][2])
            else:
                carry = s
            continue
        whole.append((s, e, c))
    filled = whole
    for s, e, c in filled:
        if not metas[c].get("video"):
            die(f"camera {c} ({args.inputs[c]}) has no video; it can only be used with --audio")

    v0 = metas[0]["video"]
    # camera 0's displayed frame: rotation applied, non-square pixels squared (#411)
    w, h = args.width or display_size(v0)[0], args.height or display_size(v0)[1]
    if w % 2 or h % 2:  # every camera is fitted to this frame, which 4:2:0 cannot hold at an odd size
        record_fallback(f"the frame is {w}x{h}, which 4:2:0 cannot hold: {max(2, w - w % 2)}x{max(2, h - h % 2)}",
                        "odd_dimensions_scaled_even", output=args.output or default_output(args.inputs[0], "multicam", "mp4"))
        w, h = max(2, w - w % 2), max(2, h - h % 2)
    fps = args.fps or v0.get("fps") or 30.0
    fps = round(fps) if abs(fps - round(fps)) < 0.02 else args.fps or source_rate(metas[0])
    pixfmt = "yuv420p10le" if v0.get("bt2020_or_hdr") else "yuv420p"
    geo = f"scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={rate_text(fps)},format={pixfmt}"

    for p, m in zip(args.inputs, metas):
        if square_pixels(m.get("video")):
            note(square_pixels_note(m["video"], p))
    cmd = ffmpeg_base()
    for p in args.inputs:
        cmd += ["-i", p]
    parts: List[str] = []
    labels: List[str] = []
    project_clips: List[Dict] = []
    convert = mix_color_chains(metas, metas[0])
    # what is actually rendered: a range whose camera has not started yet plays camera 0, and the
    # result says so (`cuts` names the camera on screen, diagnostics.fallbacks the one asked for)
    rendered: List[Tuple[float, float, int]] = []
    for i, (s, e, c) in enumerate(filled):
        # reference time t maps to source time (t - offset_c) * ratio_c
        src_s = (s - offsets[c]) * ratios[c]
        src_e = (e - offsets[c]) * ratios[c]
        if src_s < 0:
            record_fallback(f"camera {c} has not started at reference {s:.2f}s; using camera 0 for that range "
                            f"({s:.3f}-{e:.3f}s)", "camera_not_started", start=round(s, 3), end=round(e, 3),
                            requested_camera=c, camera=0, starts_at=round(offsets[c], 3))
            c, src_s, src_e = 0, s, e
        rendered.append((s, e, c))
        sq = (square_pixels(metas[c]["video"]) + ",") if square_pixels(metas[c]["video"]) else ""
        # A130: a drift-corrected camera's range is (e - s) * ratio of its own time; played at that
        # rate it lasts e - s on the reference, as its sound does (asetrate) -- at its own rate the
        # picture ran (ratio - 1) * (e - s) long and every later cut fell behind the sound
        retime = f"(PTS-STARTPTS)/{ratios[c]:.9f}" if abs(ratios[c] - 1.0) > 1e-7 else "PTS-STARTPTS"
        parts.append(f"[{c}:v]trim=start={src_s:.4f}:end={src_e:.4f},setpts={retime},{convert[c]}{sq}{geo}[v{i}]")
        labels.append(f"[v{i}]")
        clip = {"src": args.inputs[c], "in": round(src_s, 3), "out": round(src_e, 3)}
        if abs(ratios[c] - 1.0) > 1e-7:
            # render.py plays a clip at clips[].speed (its length / speed), as the retime above
            # does: without it a drift-corrected camera's clip ran (ratio - 1) * (e - s) long
            clip["speed"] = round(ratios[c], 9)
        project_clips.append(clip)
    parts.append("".join(labels) + f"concat=n={len(filled)}:v=1:a=0[vout]")
    a = args.audio
    a_start = -offsets[a] if offsets[a] < 0 else 0.0
    # a_start is a trim point in the source's own, pre-drift-correction time axis, so it must be
    # applied before asetrate/aresample rescale that axis -- otherwise the trim lands at the wrong
    # point once the stream's timebase has already been stretched/compressed by the drift ratio
    # (mirrors sync.py, which seeks with -ss, an input-level operation, before its drift_af filters).
    # shifted by a_start, not to its own first sample: a sound that starts after its file's start
    # keeps that offset (padded with silence), as the offset was measured on the file's clock (#409)
    afx = [av_trim(a_start, None)[1]]
    if abs(ratios[a] - 1.0) > 1e-7:
        sr = metas[a]["audio"].get("sample_rate") or 48000
        afx += [f"asetrate={sr * ratios[a]:.6f}", f"aresample={sr}:{KEEP_TOP_BAND}"]
    if offsets[a] > 0:
        afx.append(f"adelay={int(round(offsets[a] * 1000))}:all=1")
    # the sound ends with the reference, to the sample (#493), counted at the 48 kHz it is written
    # in; `atrim=0:{:.3f}` and `-t {:.3f}` cut it to the millisecond. A dry run's pending reference
    # has no length to count, and keeps the old filter.
    conformed = ref_dur > 0
    afx += [conform_to_length(ref_dur, 48000) if conformed else f"atrim=0:{ref_dur:.3f}",
            "aformat=sample_rates=48000:channel_layouts=stereo"]
    parts.append(f"[{a}:a]{','.join(afx)}[aout]")

    output = args.output or default_output(args.inputs[0], "multicam", "mp4")
    cmd += ["-filter_complex", ";".join(parts), "-map", "[vout]", "-map", "[aout]"]
    cmd += video_args(metas[0], args.crf, args.preset, convert_matrix=False) + aac_args() + ["-t", conform_output_t(ref_dur, 48000) if conformed else f"{ref_dur:.3f}", output]

    if args.write_project:
        # Same cut decision as the combined render above (project_clips was built alongside the
        # filter graph, from the same src_s/src_e/c after the camera-0 fallback), expressed as a
        # render.py project instead of the direct render this tool already does -- additive, not
        # a replacement: the combined output below is still written as usual.
        project = {"output": default_output(args.inputs[0], "multicam_project", "mp4"),
                   "clips": project_clips,
                   # a switch is a cut: render.py's default is a 0.5 s crossfade at every join,
                   # which shortens the timeline by 0.5 s a switch and moves every later one
                   "transition": {"type": "none"}}
        # the inputs are named as given, relative to the working directory, and render.py reads a
        # project's relative paths against the project file's directory: written elsewhere
        # (--write-project out/cut.json), they named files that are not there
        project = rebase_project_paths(project, os.getcwd())

    run(cmd)
    # the EDL and the project record the cut: written once it exists, not before an encode that then
    # failed (#462 A41, the silence.py --edl sibling)
    if args.edl:
        if not STATE.dry_run:
            write_sidecar(args.edl, "".join(f"{s:.3f}-{e:.3f}\n" for s, e, _c in filled))
        info(f"wrote {args.edl}")
    if args.write_project:
        if not STATE.dry_run:
            write_sidecar(args.write_project, json_text(project, indent=2) + "\n")
        info(f"wrote {args.write_project}")
    r = probe(output, role="output")
    info(f"wrote {output} ({fmt_secs(r['duration'])}, {len(filled)} cuts, audio from input {a})")
    extra = {"switch_mode": "energy", "min_shot": args.min_shot} if energy_mode else {}
    emit(output, cuts=[[round(s, 3), round(e, 3), c] for s, e, c in rendered], picture_from=[args.inputs[c] for _s, _e, c in rendered],
         **report, **extra)
    return 0


if __name__ == "__main__":
    sys.exit(main())
