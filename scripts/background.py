#!/usr/bin/env python3
"""Generate a solid-colour or two-colour gradient background clip.

No input file: a silent, fixed-duration, exact-size clip generated entirely
by ffmpeg's own source filters (`color` for solid, `gradients` for a
two-colour gradient) -- for a title card background, a placeholder behind a
logo, or a base layer for overlay.py to composite onto. --transparent writes a
fully transparent canvas in an alpha line (ProRes 4444 by default, --alpha-codec),
the base layer graphics.py and overlay.py --keep-alpha draw on.

Examples:
  python3 background.py --duration 3 --width 1920 --height 1080 --color 0x101010
  python3 background.py --duration 5 --width 1080 --height 1920 --gradient 0xff6a00:0x0057ff --angle 45
  python3 background.py --duration 4 --width 1920 --height 1080 --transparent -o canvas.mov
"""
import argparse
import math
import sys
from fractions import Fraction

from _common.alpha import add_alpha_args, check_alpha_args, finish_chain, report as alpha_report, video_line
from _common.emit import note
from _common import STATE,  add_common, apply_common, die, draws_chroma, emit, ffmpeg_base, info, probe, rgb_chain_to_bt709, run, validate_color, video_args, X264_PRESETS, time_arg, fmt_secs


def parse_fps(value: str) -> tuple[Fraction, str]:
    """--fps as given: a number (30, 29.97) or a rational (30000/1001). Returns the rate and
    the text the lavfi source is written with: a rational keeps its exact numerator and
    denominator, a number keeps the :g text it has always been written with -- writing the
    rate with :g alone rounded 30000/1001 to 29.97, which lavfi read back as 2997/100, so a
    canvas could not be made on an NTSC programme's time grid (#840)."""
    text = str(value).strip()
    if "/" in text:
        try:
            rate = Fraction(text)
        except (ValueError, ZeroDivisionError):
            die(f"--fps must be a number or a rational such as 30000/1001, got '{value}'", kind="input")
        # Fraction takes a digit string of any length, so a rational can be finite as a
        # Fraction and still be a rate no float holds: 1 followed by 400 zeros over 1
        # overflows float() at the caller (a traceback, not the input document), and its
        # reciprocal underflows to 0.0, a rate no frame grid can be built on. The number
        # path below refuses what float() cannot hold; the rational path refuses it too.
        try:
            rate_float = float(rate)
        except OverflowError:
            rate_float = math.inf
        if not math.isfinite(rate_float) or (rate != 0 and rate_float == 0.0):
            die(f"--fps must be a number or a rational such as 30000/1001, got '{value}'", kind="input")
        return rate, f"{rate.numerator}/{rate.denominator}"
    try:
        number = float(text)
    except ValueError:
        die(f"--fps must be a number or a rational such as 30000/1001, got '{value}'", kind="input")
    if not math.isfinite(number):
        # float() also takes nan and inf (and 1e400, which overflows to inf); Fraction() raises
        # on both, outside the try, so a --json caller got a traceback, not the input document
        die(f"--fps must be a number or a rational such as 30000/1001, got '{value}'", kind="input")
    return Fraction(number).limit_denominator(10 ** 6), f"{number:g}"


def gradient_source(w: int, h: int, rate_text: str, c0: str, c1: str, angle: float) -> str:
    """The `gradients` source for a `w`x`h` gradient at `angle` degrees (0 = left to right, 90 =
    top to bottom) that runs from the frame's first corner along that direction to its last: c0
    on the corner the direction starts from, c1 on the one opposite.

    `gradients` takes its two points inside its own frame: a coordinate below -1 is refused and
    one outside 0..w-1 / 0..h-1 is replaced by a seeded random one. The points were (0, 0) and the
    width along the angle, so every angle outside 0-90 failed as kind ffmpeg (135 put x1 at -45:
    A169), and inside it the far point was past the frame (x1 = w at 0, y1 = w at 90) and drawn
    from the seed instead. A line of any direction that crosses the whole frame fits inside a
    square canvas as wide as the frame's diagonal, so the gradient is drawn there, through the
    centre, over the frame's extent along the direction (w|cos| + h|sin|), and the frame is cropped
    from the middle."""
    rad = math.radians(angle)
    c, s = math.cos(rad), math.sin(rad)
    side = 2 * math.ceil((math.hypot(w, h) + 4) / 2)  # even, so the centred crop is whole pixels
    half = (w * abs(c) + h * abs(s)) / 2
    mid = side / 2
    x0, y0, x1, y1 = (round(mid - half * c), round(mid - half * s), round(mid + half * c), round(mid + half * s))
    # gradients defaults to seed=-1 (a random seed picked fresh each run) and speed=0.01 (a
    # slow rotation applied every frame), so without pinning both, this "static" background
    # was neither reproducible between runs nor actually static across its own duration --
    # violating the bit_exact/deterministic contract _contract.py declares for this tool.
    # speed's own valid range bottoms out at 1e-05 (0 is refused), so that's the closest to
    # motionless the filter allows.
    return (f"gradients=size={side}x{side}:rate={rate_text}:c0={c0}:c1={c1}:x0={x0}:y0={y0}:x1={x1}:y1={y1}"
            f":seed=0:speed=1e-05,crop={w}:{h}:{(side - w) // 2}:{(side - h) // 2}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("-o", "--output", required=True, help="output file")
    ap.add_argument("--duration", required=True, help="clip duration (seconds or mm:ss)")
    ap.add_argument("--width", type=int, required=True, help="output width in px (must be even); a size or resolution WxH is --width W --height H")
    ap.add_argument("--height", type=int, required=True, help="output height in px (must be even)")
    ap.add_argument("--fps", default="30", help="output frame rate: a number, or a rational such as 30000/1001 (default 30)")
    src = ap.add_mutually_exclusive_group()
    src.add_argument("--color", default="black", help="solid background colour, e.g. black, 0x101010 (default black)")
    src.add_argument("--gradient", help="two colours as C1:C2 for a linear gradient, e.g. 0xff6a00:0x0057ff")
    ap.add_argument("--angle", type=float, default=0.0, help="gradient angle in degrees (with --gradient, default 0 = left to right)")
    ap.set_defaults(crf=18)  # --quality's default (the --crf alias was removed in 2.0)
    ap.add_argument("--preset", default="medium", choices=X264_PRESETS, help="x264 preset")
    add_alpha_args(ap, transparent=True)
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)

    fps_rate, fps_text = parse_fps(args.fps)
    fps = float(fps_rate)
    target = time_arg(args.duration, "--duration", fps)
    if target <= 0:
        die("--duration must be > 0")
    if fps_rate <= 0:
        die("--fps must be > 0")
    if args.width <= 0 or args.height <= 0:
        die(f"--width/--height must be > 0, got width={args.width} height={args.height}")
    if args.width % 2 or args.height % 2:
        die(f"--width/--height must be even (4:2:0 chroma), got width={args.width} height={args.height}")
    alpha_codec = check_alpha_args(args, args.output)

    if alpha_codec:
        # a canvas with nothing on it: alpha 0 everywhere, black colour beneath (what straight and
        # premultiplied colour agree on), in the alpha line's own pixel format
        if args.gradient or args.color != ap.get_default("color"):
            die("--transparent writes a canvas with nothing on it: --color/--gradient do not apply", kind="input")
        src_filter = (f"color=c=black@0:size={args.width}x{args.height}:rate={fps_text},format=rgba,"
                      + finish_chain(alpha_codec, args.alpha_mode))
        colours = []
    elif args.gradient:
        try:
            c0, c1 = args.gradient.split(":")
        except ValueError:
            die(f"--gradient needs two colours as C1:C2, got '{args.gradient}'")
        validate_color(c0, "--gradient")
        validate_color(c1, "--gradient")
        src_filter = gradient_source(args.width, args.height, fps_text, c0, c1, args.angle)
        colours = [c0, c1]
    else:
        validate_color(args.color, "--color")
        src_filter = f"color=c={args.color}:size={args.width}x{args.height}:rate={fps_text}"
        colours = [args.color]
    if colours and draws_chroma(colours, None):
        # the colours are made in RGB and converted to the BT.709 the output is tagged with: left to
        # the encoder line's own conversion (or `color`'s YUV), they were BT.601 under that tag
        # (pure red decoded as (255,24,0)); a grey is the same under every matrix
        src_filter += (",format=rgb24" if not args.gradient else "") + rgb_chain_to_bt709(None, "yuv420p")

    output = args.output
    cmd = ffmpeg_base() + ["-f", "lavfi", "-i", src_filter, "-t", f"{target:.3f}"]
    if alpha_codec:
        cmd += video_line(alpha_codec)
        if STATE.hw:
            note(f"--hw: --alpha-codec {alpha_codec} stays on the CPU (no VideoToolbox encoder writes it with its alpha)")
    else:
        cmd += video_args(None, args.crf, args.preset)
    cmd += ["-an", output]
    run(cmd)

    result = probe(output, role="output")
    v = result["video"]
    info(f"wrote {output} ({fmt_secs(result['duration'])}, {v['width']}x{v['height']}, {v['fps']:g}fps)")
    extra: dict = {}
    if v.get("r_frame_rate"):
        # the rate as a rational (30000/1001), so a caller can compare it with the programme
        # it will lie over; the float fps alone cannot tell 30000/1001 from 2997/100 (#840)
        extra["r_frame_rate"] = v["r_frame_rate"]
    if alpha_codec:
        # read back: the written alpha must be 0 in every frame (expected: a canvas of the same
        # frame count, all transparent)
        frames = result["video"].get("nb_frames") or round(target * fps)
        clear = None if STATE.dry_run else {"mean": 0.0, "min": 0.0, "frames": int(frames), "per_frame": [0.0] * int(frames)}
        alpha_report(args, alpha_codec, clear, output, extra, composite=False, provenance="specification")
    emit(output, **extra)
    return 0


if __name__ == "__main__":
    sys.exit(main())
