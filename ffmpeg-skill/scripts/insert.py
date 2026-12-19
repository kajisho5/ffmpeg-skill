#!/usr/bin/env python3
"""Turn a still image into a silent, timed video clip.

Produces a fixed-duration, constant-frame-rate video from one image -- for
example a title card, an end slate, or a placeholder to slot into join.py
alongside real footage. The output has no audio track: pair it with audio.py
or export.py's own audio handling if the surrounding edit needs sound under
the still.

--width/--height set the output frame size the same way fit.py does: give
one and the other follows the image's own aspect; give both for an exact
frame (the image is scaled to fill it, centre-cropping any excess -- never
distorted). Omit both to keep the image's native size (evened for 4:2:0).

--zoom in|out applies a Ken Burns effect: a slow, linear zoom across the
clip's duration (--zoom-amount sets the end/start zoom factor, default 1.3 =
30% zoomed in by the end). --pan left|right|up|down drifts the visible
window across the image while zoomed (ignored, with a warning, if --zoom is
not also given -- panning needs the extra image area a zoom exposes).

Examples:
  python3 insert.py title.png --duration 3
  python3 insert.py slate.jpg --duration 5 --width 1920 --height 1080 --fps 30 -o slate.mp4
  python3 insert.py photo.jpg --duration 6 --zoom in --pan right --width 1920 --height 1080
"""
import argparse
import math
import sys

from _common import still_input_args, fps_value, rate_text  # noqa: E402
from _common import add_common, apply_common, default_output, die, emit, ffmpeg_base, info, probe, run, video_args, X264_PRESETS, time_arg, fmt_secs
from _common.decision import even
from _common.emit import note
from _common.probe import display_size, square_pixels, square_pixels_note


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input", help="still image (PNG/JPG/...)")
    ap.add_argument("-o", "--output", help="output file (default: <name>_insert.mp4)")
    ap.add_argument("--duration", required=True, help="clip duration (seconds or mm:ss)")
    ap.add_argument("--width", type=int, help="output width in px, > 0; with --height also given, both are used directly (a size or resolution WxH is --width W --height H)")
    ap.add_argument("--height", type=int, help="output height in px, > 0; with --width also given, both are used directly")
    ap.add_argument("--fps", type=fps_value, default=30.0, help="output frame rate (default 30)")
    ap.add_argument("--zoom", choices=["in", "out"], help="Ken Burns: slow linear zoom in or out across the clip")
    ap.add_argument("--zoom-amount", type=float, default=1.3, help="end (zoom in) or start (zoom out) zoom factor, > 1.0 (default 1.3)")
    ap.add_argument("--pan", choices=["left", "right", "up", "down"], help="drift the visible window this direction while zoomed (needs --zoom)")
    ap.set_defaults(crf=18)  # --quality's default (the --crf alias was removed in 2.0)
    ap.add_argument("--preset", default="medium", choices=X264_PRESETS, help="x264 preset")
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)

    target = time_arg(args.duration, "--duration", args.fps)
    if target <= 0:
        die("--duration must be > 0")
    if f"{target:.3f}" == "0.000":  # the -t below: 0.000 wrote a file with no stream at all
        die(f"--duration {args.duration} is 0.000 s to the millisecond, which holds no frame; one frame at {args.fps:g} fps is {1 / args.fps:.3f} s")
    if args.zoom_amount <= 1.0:
        die(f"--zoom-amount must be > 1.0, got {args.zoom_amount}")
    if args.pan and not args.zoom:
        die("--pan needs --zoom in|out")

    meta = probe(args.input)
    if not meta.get("video"):
        die("input has no image/video stream")
    # a dry run's pending input (an earlier stage's output) is the probe stub: no length, sound or size to judge
    if not meta.get("dry_run") and ((meta.get("duration") or 0) > 0.5 or meta.get("audio")):
        die(f"{args.input} is a video, not a still image; insert.py animates a still (Ken Burns). "
            f"For a clip use broll.py (cutaway) or cut.py/join.py")
    # the displayed picture: ffmpeg turns an EXIF-rotated still upright on decode (probe reads
    # the Orientation off the decoded frame), and non-square pixels are squared (#411)
    sw, sh = display_size(meta["video"])
    if square_pixels(meta["video"]):
        note(square_pixels_note(meta["video"]))
    ratio = sw / sh if sh else 1.0
    if not sh:
        note(f"{args.input} does not exist yet, so the planned frame is a placeholder: a real run sizes it from that still")

    if args.width and args.height:
        out_w, out_h = even(args.width), even(args.height)
    elif args.width:
        out_w = even(args.width)
        out_h = even(out_w / ratio)
    elif args.height:
        out_h = even(args.height)
        out_w = even(out_h * ratio)
    else:
        out_w, out_h = even(sw), even(sh)

    if args.zoom:
        frames = max(1, round(target * args.fps))
        amount = args.zoom_amount
        if args.zoom == "in":
            zexpr = f"if(eq(on,0),1,min(zoom+{(amount - 1) / frames:.8f},{amount:g}))"
        else:
            zexpr = f"if(eq(on,0),{amount:g},max(zoom-{(amount - 1) / frames:.8f},1))"
        pan_x = {
            "left": f"(iw-iw/zoom)*(1-on/{frames})",
            "right": f"(iw-iw/zoom)*on/{frames}",
        }.get(args.pan, "iw/2-(iw/zoom/2)")
        pan_y = {
            "up": f"(ih-ih/zoom)*(1-on/{frames})",
            "down": f"(ih-ih/zoom)*on/{frames}",
        }.get(args.pan, "ih/2-(ih/zoom/2)")
        # zoompan samples from the still at its native resolution; scale it up first so the
        # zoomed-in crop still has real pixels to draw from instead of upscaling blur.
        upscale = max(2, math.ceil(amount * 2))
        vf = [
            f"scale={out_w * upscale}:{out_h * upscale}:force_original_aspect_ratio=increase",
            f"crop={out_w * upscale}:{out_h * upscale}",
            f"zoompan=z='{zexpr}':x='{pan_x}':y='{pan_y}':d={frames}:s={out_w}x{out_h}:fps={rate_text(args.fps)}",
            "setsar=1",
        ]
    else:
        vf = [
            f"scale={out_w}:{out_h}:force_original_aspect_ratio=increase",
            f"crop={out_w}:{out_h}",
            "setsar=1",
            f"fps={rate_text(args.fps)}",
        ]

    if square_pixels(meta["video"]):
        vf.insert(0, square_pixels(meta["video"]))  # the scale and crop above size the squared picture
    output = args.output or default_output(args.input, "insert", "mp4")
    cmd = ffmpeg_base() + ["-loop", "1", *still_input_args(args.input), "-i", args.input, "-t", f"{target:.3f}", "-vf", ",".join(vf)]
    # the SDR line, whatever the image is; its RGB (PNG) or BT.601 (JPEG) pixels are converted to
    # the BT.709 that line is tagged with
    cmd += video_args(None, args.crf, args.preset, source=meta)
    cmd += ["-an", output]
    run(cmd)

    result = probe(output, role="output")
    v = result["video"]
    info(f"wrote {output} ({fmt_secs(result['duration'])}, {v['width']}x{v['height']}, {v['fps']:g}fps)")
    emit(output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
