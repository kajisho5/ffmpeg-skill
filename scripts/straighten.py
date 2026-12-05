#!/usr/bin/env python3
"""Rotate a video by an arbitrary angle (horizon correction, not a 90/180/270 turn).

Distinct from fit.py --rotate, which only turns the picture in exact 90-degree
steps (swapping width/height, lossless in intent). This tool wraps FFmpeg's
rotate filter for a small corrective tilt -- "the horizon is 2 degrees off" --
which necessarily crops or pads the corners: rotating a rectangle by a
non-90-degree angle leaves triangular gaps at the corners. --fit crop scales
up just enough to fill the frame with no visible gap (losing a thin border
of the original picture); --fit pad keeps the full original picture inside
the rotated frame and fills the gaps with --fill-color.

This tool does not measure the tilt itself -- it has no way to find a
horizon line in a frame; that is a look.py/vision judgement call. Give the
degrees once you can see how far off it is.

Examples:
  python3 straighten.py tilted.mp4 --degrees -2.5
  python3 straighten.py handheld.mp4 --degrees 1.2 --fit pad --fill-color 0x101010
"""
import argparse
import math
import sys

from _common import add_common, apply_common, refuse_unread, aac_args, cfr_args, with_cfr, default_output, die, drawn_chain, emit, ffmpeg_base, info, probe, run_keeping_subtitles, validate_color, video_args, X264_PRESETS, fmt_secs, fps_value
from _common.emit import note
from _common.probe import display_size, square_pixels, square_pixels_note


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input")
    ap.add_argument("-o", "--output", help="output file (default: <name>_straighten.<ext>)")
    ap.add_argument("--angle", "--degrees", dest="degrees", type=float, required=True, help="rotation angle in degrees, -45..45, positive = clockwise")
    ap.add_argument("--fit", choices=["crop", "pad"], default="crop",
                     help="crop (default): scale up to fill the frame, no visible corner gap; pad: keep the full picture (no crop), fill the corner gaps with --fill-color")
    ap.add_argument("--pad-color", "--fill-color", dest="fill_color", default="black", help="corner fill colour with --fit pad (default black)")
    ap.add_argument("--audio-stream", type=int, default=0,
                     help="which audio stream of the input to keep, 0-based in file order (default 0)")
    ap.set_defaults(crf=18)  # --quality's default (the --crf alias was removed in 2.0)
    ap.add_argument("--preset", default="medium", choices=X264_PRESETS, help="x264 preset")
    ap.add_argument("--fps", type=fps_value, help="force a constant output frame rate (recommended for VFR sources)")
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)
    if args.fps is not None and args.fps <= 0:
        die(f"--fps must be positive, got {args.fps:g}")

    if args.degrees == 0:
        die("--degrees must be nonzero (nothing to straighten)")
    validate_color(args.fill_color, "--fill-color")
    refuse_unread(ap, args, [("fill_color", args.fit == "pad", "with --fit pad")])

    meta = probe(args.input)
    if not meta.get("video"):
        die("input has no video stream")
    has_audio = bool(meta.get("audio"))
    audio_streams = meta.get("audio_streams") or []
    if audio_streams and not (0 <= args.audio_stream < len(audio_streams)):
        die(f"--audio-stream {args.audio_stream}: input has {len(audio_streams)} audio stream(s), 0..{len(audio_streams) - 1}")
    if args.audio_stream and not audio_streams:
        die("--audio-stream needs an input with audio streams")
    output = args.output or default_output(args.input, "straighten")

    radians = math.radians(args.degrees)
    if args.fit == "pad":
        geometry = f"ow=trunc(rotw({radians:.8f})/2)*2:oh=trunc(roth({radians:.8f})/2)*2"
        # a --fill-color with chroma lands in the BT.709 the output is tagged with (drawn_chain)
        rotate = drawn_chain(f"rotate={radians:.8f}:fillcolor={args.fill_color}:{geometry}", meta, [args.fill_color],
                             f"rotate={radians:.8f}:fillcolor=black:{geometry}")
    else:
        # Pre-scale the frame up so the rotated content fully covers the original W:H window with
        # no black corner, then rotate in place (canvas stays at the scaled size) and crop back
        # down to the original W:H, centred. The window turned back by the angle must fit inside
        # the scaled frame: W*cos + H*sin <= s*W and W*sin + H*cos <= s*H, so
        # s = |cos| + max(W/H, H/W) * |sin| for the displayed (squared, upright) frame. Through
        # 3.1.5 it was |cos| + |sin|, a square's factor, which left two corners black on 16:9
        # (#416 review).
        dw, dh = display_size(meta["video"])
        aspect = max(dw / dh, dh / dw) if dw and dh else 1.0
        s = abs(math.cos(radians)) + aspect * abs(math.sin(radians))
        # The window is the displayed frame's own size, to even (4:2:0 chroma), and the scaled frame
        # is rounded UP to even so it still covers it. Scaling to iw*s and cropping back to
        # trunc(iw/s/2)*2 lost to two roundings: 1920x1080 came out 1918x1078, and the scale's
        # rounding left a non-square SAR such as 6112:6111 (A235).
        cw, ch = (dw // 2 * 2, dh // 2 * 2) if dw and dh else (0, 0)
        if cw and ch:
            # the margin on each axis is a multiple of 4, so the centred crop's offset is even:
            # crop floors an odd one to the chroma grid, which moved the window a pixel up and
            # left and could bring the fill into the top-left corner
            sw, sh = (c + math.ceil(max(0.0, c * s - c) / 4) * 4 for c in (cw, ch))
            rotate = (f"scale={sw}:{sh},setsar=1,"
                      f"rotate={radians:.8f},crop={cw}:{ch},setsar=1")
        else:  # a dry run's pending input has no size yet: the old expression, planned only
            rotate = f"scale=iw*{s:.8f}:ih*{s:.8f},rotate={radians:.8f},crop=trunc(iw/{s:.8f}/2)*2:trunc(ih/{s:.8f}/2)*2"

    # a rotation of non-square pixels is a shear on screen: the picture is squared at its
    # display aspect first (#411)
    if square_pixels(meta["video"]):
        rotate = square_pixels(meta["video"]) + "," + rotate
        note(square_pixels_note(meta["video"]))
    cmd = ffmpeg_base() + ["-i", args.input, "-vf", with_cfr(rotate, meta, args.fps), "-map", "0:v:0"]
    if has_audio:
        cmd += ["-map", f"0:a:{args.audio_stream}?"]
    cmd += video_args(meta, args.crf, args.preset)
    cmd += cfr_args(meta, args.fps)
    if has_audio:
        cmd += aac_args()
    else:
        cmd += ["-an"]
    dropped_streams = run_keeping_subtitles(cmd, output)

    result = probe(output, role="output")
    v = result["video"]
    info(f"wrote {output} ({fmt_secs(result['duration'])}, {v['width']}x{v['height']}, degrees={args.degrees:g}, fit={args.fit})")
    emit(output, dropped_non_av_streams=dropped_streams)
    return 0


if __name__ == "__main__":
    sys.exit(main())
