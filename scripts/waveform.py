#!/usr/bin/env python3
"""Render an audio track as a waveform or spectrum visualization video.

Wraps FFmpeg's showwaves (--style waveform, the default) or showspectrum
(--style spectrum) source filter over the input's audio -- for a podcast
episode, a music release, or any clip that has no picture worth showing.
The rendered clip always carries the same audio it visualizes; the video is
generated fresh, there is no source picture involved.

--style waveform draws the amplitude over time; --style spectrum draws a
frequency-over-time heatmap instead, which reads more information out of
dense mixes at the cost of being less immediately readable to a general
audience. Both accept --width/--height and --split-channels (stereo drawn as
two separate lanes instead of summed to one); waveform additionally takes
--color and --waveform-mode (how each sample is drawn). The spectrum is drawn
in showspectrum's own colour map, so --color with --style spectrum is refused.

Examples:
  python3 waveform.py podcast.wav -o waveform.mp4
  python3 waveform.py track.wav --style spectrum --width 1920 --height 1080 -o spectrum.mp4
  python3 waveform.py interview.mp4 --split-channels --color cyan|magenta
  python3 waveform.py interview.mp4 --at 12.4 --at 35.1 --window 2 -o cuts.png

An *audiogram* is the same render over a picture: --image cover.png puts a
still behind the visualisation, --platform sizes the frame for a
destination, --srt burns the captions on afterwards (by running caption.py,
not by re-implementing the subtitle path) and --title draws one static
label through graphics.py. Nothing is ever fetched and no cover art is ever
invented: give an image or a colour.

  python3 waveform.py ep.m4a --image cover.png --platform reels --position strip -o ep.mp4
  python3 waveform.py ep.m4a --image cover.png --srt ep.srt --title "Episode 12" -o ep.mp4
"""
import argparse
import json
import math
import os
import sys
from pathlib import Path

from _platforms import PLATFORMS, PLATFORM_CHOICES, resolve as resolve_platform
from _common.probe import SILENT_PEAK_DBFS, refuse_not_a_still, sound_clock, square_pixels, square_pixels_note
from _common import still_input_args, fps_value, rate_text  # noqa: E402
from _common import (add_common, apply_common, refuse_unread, aac_args, color_hex, default_output, die, draws_chroma, emit, ffmpeg_base,
                     info, load_brand, pad_filters, probe, rgb_chain_to_bt709, run, STATE, validate_color, video_args, X264_PRESETS,
                     fmt_secs, child_args, run_tool, measured_level_dbfs, sibling_temp)
from _common import (default_font_file, drawtext_fontfile, input_length, refuse_existing_outputs,
                     refuse_output_is_input, require_filter, time_arg)
from _common.emit import absorb_stage_hw, note, refuse, warn
from _common.runner import absent_word, refuse_missing_components_first
from _common.decision import length_output_t
from _common.probe import AUDIO_MEDIA_EXT

WAVEFORM_MODES = ["point", "line", "p2p", "cline"]
# flags that shape the video output and mean nothing to --at's PNGs
WAVEFORM_VIDEO_ONLY = {"fps", "silence_threshold", "preset", "image_fit", "position", "vis_height", "opacity",
                       "fast", "codec", "quality", "hw", "no_hw"}


def _waveform_stills(args, meta: dict, rate: int) -> int:
    given = [flag for flag, on in (("--style", args.style != "waveform"), ("--image", args.image), ("--srt", args.srt), ("--text", args.text),
                                   ("--title", args.title), ("--platform", args.platform), ("--background", args.background != "black"),
                                   ("--waveform-mode", args.waveform_mode != "line"), ("--on-silent", args.on_silent != "warn")) if on]
    if given:
        die(f"--at draws waveform PNGs; {', '.join(given)} only appl{'ies' if len(given) == 1 else 'y'} to the video output")
    if not 0 < args.window <= 30 or not math.isfinite(args.window):
        die("--window must be a positive number of seconds up to 30")
    if args.width < 240 or args.height < 64:
        die("--at needs at least 240x64 pixels for the waveform and its label")
    duration = input_length(meta)
    if duration <= 0:
        die("--at needs a source with a known positive duration")
    if not rate:
        die("--at needs a known sample rate for the selected audio stream")
    marked = [time_arg(t, "--at", (meta.get("video") or {}).get("fps")) for t in args.at]
    output = Path(args.output or default_output(args.input, "waveform_review", "png"))
    if output.suffix.lower() != ".png":
        die("--at writes PNG images; name a .png output")
    rows = []
    for index, time in enumerate(marked, start=1):
        if not 0 <= time <= duration:
            die(f"--at {time:g}: outside the input's 0–{duration:g}s timeline")
        start = round(max(0.0, time - args.window / 2), 6)
        end = round(min(duration, time + args.window / 2), 6)
        length = round(end - start, 6)
        # showwavespic uses fixed integer sample bins and puts the remainder in the final bin.
        samples_per_column = round(length * rate) // args.width
        if not samples_per_column:
            die(f"--at {time:g}: window holds fewer samples than the image has columns; increase --window or reduce --width")
        image = output if len(marked) == 1 else output.with_name(f"{output.stem}_{index:02d}.png")
        marker = min(args.width - 1, round((time - start) * rate) // samples_per_column)
        rows.append({"output": str(image), "time": round(time, 6), "start": start, "end": end,
                     "window_seconds": length, "marker_x": marker})
    paths = [row["output"] for row in rows]
    for out in paths:
        refuse_output_is_input(out, args.input)
    refuse_existing_outputs(paths)
    require_filter("showwavespic", "rendering a still waveform")
    require_filter("drawtext", "labeling a still waveform")
    font = default_font_file("DejaVu Sans")
    face = f"{drawtext_fontfile(font)}:" if font else ""
    steps = []
    for row in rows:
        out, start, length = row["output"], row["start"], row["window_seconds"]
        label = f"Cut {row['time']:.3f} s  |  Window {length:.3f} s"
        chain = (
            f"[0:a:{args.audio_stream}]{sound_clock(meta, start)},apad,atrim=end_sample={round(length * rate)},"
            f"showwavespic=s={args.width}x{args.height - 32}:split_channels={int(args.split_channels)}:colors={args.color},"
            "format=rgb24,pad=iw:ih+32:0:32:color=black,"
            f"drawbox=x={row['marker_x']}:y=32:w=2:h=ih-32:c=0xFFAA44:t=fill,"
            f"drawtext={face}text='{label}':fontsize=14:fontcolor=white:x=8:y=8[still]"
        )
        # -copyts: an MPEG-TS/PS would otherwise have its sound shifted to start at the seek (#787);
        # with it the seek is on the file's own clock, which is what sound_clock() shifts back to 0
        run(ffmpeg_base() + ["-copyts", "-ss", f"{start:.6f}", "-t", f"{length:.6f}", "-i", args.input,
                             "-filter_complex", chain, "-map", "[still]", "-frames:v", "1", "-update", "1", out])
        if not STATE.dry_run:
            video = probe(out, role="output").get("video") or {}
            expected = [args.width, args.height]
            measured = [video.get("width"), video.get("height")]
            ok = video.get("codec") == "png" and measured == expected
            steps.append({"step": "waveform_image", "output": out, "ok": ok,
                          "expected": expected, "measured": measured, "codec": video.get("codec")})
            if not ok:
                die(f"waveform image verification failed: {out}", kind="verification",
                    output=out, verification=steps, verified=False)
            info(f"wrote {out} (cut {row['time']:.3f}s; window {start:.3f}–{row['end']:.3f}s)")
    fields = {"planned_waveforms" if STATE.dry_run else "waveforms": rows}
    emit(paths[0], outputs=paths, verification=steps, **fields)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input")
    ap.add_argument("-o", "--output", help="output video, or a .png path with --at")
    ap.add_argument("--at", action="append", metavar="TIME", help="write a waveform PNG around this time (repeat for several points)")
    ap.add_argument("--window", type=float, default=None, metavar="SECONDS", help="total waveform time around each --at (default 2, up to 30)")
    ap.add_argument("--style", choices=["waveform", "spectrum"], default="waveform", help="waveform (default) or spectrum visualization")
    ap.add_argument("--width", type=int, default=1920, help="output width in px, 2..16384, must be even (default 1920)")
    ap.add_argument("--height", type=int, default=1080, help="output height in px, 2..16384, must be even (default 1080)")
    ap.add_argument("--fps", type=fps_value, default=25.0, help="output frame rate (default 25)")
    ap.add_argument("--color", default="lime", help="--style waveform only: channel colour(s), pipe-separated per channel, e.g. 'lime' or 'cyan|magenta' (default lime)")
    ap.add_argument("--background", default="black", help="background colour (default black)")
    ap.add_argument("--waveform-mode", choices=WAVEFORM_MODES, default="line", help="--style waveform only: how each sample is drawn (default line)")
    ap.add_argument("--split-channels", action="store_true", help="draw each channel in its own lane instead of summing to one")
    ap.add_argument("--audio-stream", type=int, default=0,
                     help="which audio stream of the input to render, 0-based in file order (default 0)")
    ap.add_argument("--on-silent", choices=["warn", "fail"], default="warn",
                    help="input audio whose peak is at or below --silence-threshold (the render would be a flat "
                         "line): warn (default: render it, report `silent: true`) or fail (refuse before ffmpeg runs)")
    ap.add_argument("--silence-threshold", type=float, default=SILENT_PEAK_DBFS, metavar="DBFS",
                    help="peak level in dBFS at or below which the input counts as silent (default -50)")
    ag = ap.add_argument_group("audiogram",
                               "The visualisation over a picture, for an episode that has no video. The image is a "
                               "local file you give: this skill has no network access and never invents cover art.")
    ag.add_argument("--image", help="still image or brand plate to put behind the visualisation (a local file; scaled to cover the frame and centre-cropped)")
    ag.add_argument("--image-fit", choices=["cover", "contain", "blur"], default="cover",
                    help="how a still of the wrong aspect fills the frame: cover (default, crop the overflow), contain (bars in --background), blur (bars are a blurred copy, as fit.py)")
    ag.add_argument("--position", choices=["bottom", "centre", "center", "top", "strip"], default="strip",
                    help="where the visualisation sits over the plate (default strip: a band of --vis-height along the bottom, the podcast-audiogram convention)")
    ag.add_argument("--vis-height", type=float, default=0.35,
                    help="height of the visualisation band as a fraction of the frame (default 0.35)")
    ag.add_argument("--opacity", type=float, default=1.0, help="visualisation alpha over the plate, 0..1 (default 1)")
    ag.add_argument("--platform", choices=PLATFORM_CHOICES, default=None,
                    help="take the frame size and fps from this destination instead of --width/--height/--fps")
    ag.add_argument("--srt", help="burn these captions into the render afterwards, by running caption.py (never re-implemented here)")
    ag.add_argument("--text", help="plain cue file to burn, same as caption.py --text")
    ag.add_argument("--title", help="one static label drawn over the plate, through graphics.py's sticker template")
    ag.add_argument("--brand", help="brand.json: --color / --background / font defaults")
    ap.set_defaults(crf=18)  # --quality's default (the --crf alias was removed in 2.0)
    ap.add_argument("--preset", default="medium", choices=X264_PRESETS, help="x264 preset")
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)

    args.platform = resolve_platform(args.platform)
    if args.platform:
        frame = PLATFORMS[args.platform].get("frame")
        if not frame:
            die(f"--platform {args.platform}: that destination has no frame (it is an audio spec); "
                "give --width/--height, or name a destination that has a picture", kind="input")
        args.width, args.height = frame["w"], frame["h"]
        args.fps = float(PLATFORMS[args.platform].get("fps") or args.fps)
        info(f"--platform {args.platform}: {args.width}x{args.height} @ {args.fps:g}fps")
    if args.style == "spectrum" and args.color != ap.get_default("color"):
        # A144: showspectrum takes no colour, so the flag was accepted and the heatmap drawn in
        # its own colour map (a brand's primary colour is a default and is not refused)
        die(f"--color {args.color} colours the waveform's channels; --style spectrum is drawn in showspectrum's own "
            "colour map and takes no colour", hint="drop --color, or use --style waveform")
    if args.style == "spectrum" and args.waveform_mode != ap.get_default("waveform_mode"):
        die(f"--waveform-mode {args.waveform_mode} is how --style waveform draws each sample; --style spectrum has no "
            "such mode", hint="drop --waveform-mode, or use --style waveform")
    brand = load_brand(args.brand) if args.brand else None
    if brand:
        bc = brand.get("colors") or {}
        # read as caption.py, graphics.py and overlay.py read a brand colour (#535): a brand file
        # writes six hex digits with or without # or 0x
        if args.color == "lime" and bc.get("primary"):
            args.color = color_hex(bc["primary"])
        if args.background == "black" and bc.get("background"):
            args.background = color_hex(bc["background"])
    if args.image:
        if "://" in args.image:
            die("--image must be a readable local file; this skill has no network access, so save "
                "the image locally and pass its path", kind="input")
        if not os.path.exists(args.image):
            die(f"--image file {absent_word(args.image)}: {args.image}", kind="input")
        # read under --dry-run too (the file exists, checked above): a plate the real run refuses
        # is refused by the plan (#404: a dry run completed on a video given as --image)
        plate = probe(args.image, role="input")
        if not (plate.get("video") or {}).get("width"):
            die(f"--image is not an image ffmpeg can decode: {args.image}", kind="input")
        refuse_not_a_still(args.image, plate, "--image",
                           "`look.py FILE --at T` writes one frame of a video as a PNG")
        if args.background != "black":
            die("--image and a non-default --background exclude each other: the plate is either "
                "the picture or the colour", kind="input")
    if not 0.0 < args.vis_height <= 1.0:
        die(f"--vis-height must be between 0 and 1, got {args.vis_height:g}")
    refuse_unread(ap, args, [(d, bool(args.image or args.at), "with --image") for d in ("image_fit", "position", "vis_height", "opacity")])  # --at refuses them by name
    if args.srt and args.text:
        die("--srt and --text exclude each other (both name the cues to burn)")
    # caption.py would refuse a missing cue file too, but only after the visualisation had been
    # encoded: check it here, before any encode, and name the flag the caller gave
    for flag, path in (("--srt", args.srt), ("--text", args.text)):
        if path and not os.path.isfile(path):
            die(f"{flag} file {absent_word(path)}: {path}", kind="input")

    if args.width % 2 or args.height % 2:
        die(f"--width/--height must be even (4:2:0 chroma), got width={args.width} height={args.height}")
    for token in args.color.split("|"):
        validate_color(token, "--color")
    validate_color(args.background, "--background")

    meta = probe(args.input)
    if not meta.get("audio"):
        die("input has no audio stream")
    audio_streams = meta.get("audio_streams") or [meta["audio"]]
    if not (0 <= args.audio_stream < len(audio_streams)):
        die(f"--audio-stream {args.audio_stream}: input has {len(audio_streams)} audio stream(s), 0..{len(audio_streams) - 1}")
    if args.at:
        # a video-only flag would be accepted and ignored: refused by name (a flag the tool cannot
        # honour is refused, docs/design-decisions.md)
        video_only = [a for a in ap._actions if a.option_strings and a.dest in WAVEFORM_VIDEO_ONLY
                      and getattr(args, a.dest) != a.default
                      and not (a.dest == "preset" and args.fast)  # --fast sets the preset itself
                      and not (a.dest == "fps" and args.platform)]  # and --platform the rate: refused by its own name
        if video_only:
            die(f"--at draws waveform PNGs; {', '.join(a.option_strings[-1] for a in video_only)} "
                f"only appl{'ies' if len(video_only) == 1 else 'y'} to the video output")
        args.window = 2.0 if args.window is None else args.window
        return _waveform_stills(args, meta, audio_streams[args.audio_stream].get("sample_rate") or 0)
    if args.window is not None:
        die("--window needs --at")
    if args.silence_threshold >= 0:
        die(f"--silence-threshold is a peak level in dBFS and must be negative, got {args.silence_threshold:g}")
    # A137: the output always holds a picture, so an audio input's extension is not the default:
    # talk.wav made talk_waveform.wav, which the WAV muxer refused (kind ffmpeg), and talk.m4a an
    # H.264 video named .m4a
    in_ext = os.path.splitext(args.input)[1].lower()
    output = args.output or default_output(args.input, "waveform", "mp4" if in_ext in AUDIO_MEDIA_EXT else None)
    # every audio-only extension this skill reads, not only those it writes (is_audio_output():
    # .aif, .aiff, .caf and .wma are not there, and passed this to fail in ffmpeg, or in a dry run not at all)
    if os.path.splitext(output)[1].lower() in AUDIO_MEDIA_EXT:
        # the reason every tool that writes a picture gives (runner._check_picture_into_audio_extension,
        # #539), from here because it comes before the measuring passes: the level measurement
        # below runs ffmpeg over the whole input, and a silent input stopped there first (#554 review)
        refuse("input", "output_extension_audio_only",
               f"{output}: waveform.py writes a video, and {os.path.splitext(output)[1].lower()} holds sound only; "
               "name a video file (.mp4, .mov, .mkv)",
               output=output, extension=os.path.splitext(output)[1].lower(), encoders=[])
    # silent input draws a flat line that used to be reported as verified; a writing tool's dry
    # run runs no ffmpeg (docs/contract.md), so only the real run measures
    silent_peak = None
    if not STATE.dry_run:
        level = measured_level_dbfs(args.input, seconds=None, audio_stream=args.audio_stream)
        if level is not None and level["peak_dbfs"] <= args.silence_threshold:
            silent_peak = level["peak_dbfs"]
            if args.on_silent == "fail":
                die(f"{args.input} is silent (audio stream {args.audio_stream} peaks at {silent_peak:g} dBFS, at or below "
                    f"--silence-threshold {args.silence_threshold:g}): the visualisation would be a flat line",
                    kind="input", hint="check the audio, or pass --on-silent warn to render it anyway")

    # The visualisation's own band. Without --image/--position it fills the frame, which is what
    # every 1.15 command line did, so the graph below is byte-identical when no new flag is given.
    vis_h = args.height
    vis_y = 0
    if args.image:
        vis_h = max(2, int(round(args.height * args.vis_height)) // 2 * 2)
        pos = "centre" if args.position == "center" else args.position
        vis_y = {"top": 0, "centre": (args.height - vis_h) // 2,
                 "bottom": args.height - vis_h, "strip": args.height - vis_h}[pos]

    if args.style == "waveform":
        vf = (f"showwaves=s={args.width}x{vis_h}:mode={args.waveform_mode}:rate={rate_text(args.fps)}:"
              f"split_channels={1 if args.split_channels else 0}:colors={args.color}")
    else:
        vf = f"showspectrum=s={args.width}x{vis_h}:mode={'separate' if args.split_channels else 'combined'}:fps={rate_text(args.fps)}"
    if args.image:
        # One filter_complex, one encode: the still gets a timeline with -loop 1, is scaled to the
        # frame by --image-fit, and the visualisation is overlaid on it at --opacity.
        if args.image_fit == "cover":
            plate = (f"scale={args.width}:{args.height}:force_original_aspect_ratio=increase,"
                     f"crop={args.width}:{args.height},setsar=1")
        else:
            plate = pad_filters(args.width, args.height,
                                "blur" if args.image_fit == "blur" else "color",
                                args.background, 20)
        # a non-square-pixel still is squared at its display aspect before it is fitted (#411)
        plate_v = probe(args.image, role="input").get("video") if not STATE.dry_run else None
        plate_sq = square_pixels(plate_v)
        if plate_sq:
            note(square_pixels_note(plate_v, "--image"))
        graph = f"[1:v]{plate_sq + ',' if plate_sq else ''}{plate},format=rgba[plate];[0:a:{args.audio_stream}]{vf},format=rgba"
        if args.opacity < 1.0:
            graph += f",colorchannelmixer=aa={args.opacity:g}"
        # the composite is RGBA (the plate is): converted to the BT.709 the output is tagged with,
        # not by the encoder's BT.601 default
        graph += f"[vis];[plate][vis]overlay=x=(W-w)/2:y={vis_y}:format=auto{rgb_chain_to_bt709(None, 'yuv420p')}[v]"
        vf = graph
    else:
        # showwaves/showspectrum paint the visualization on a transparent-black canvas; composite
        # it over an explicit solid background instead of assuming that canvas already matches
        # --background.
        bg, vis = f"color=c={args.background}:s={args.width}x{args.height}:r={rate_text(args.fps)}", vf
        if draws_chroma([args.background] + (args.color.split("|") if args.style == "waveform" else []), None):
            # the background and the RGBA waves are converted to the BT.709 the output is tagged
            # with (the encoder line's own RGB-to-YUV step used BT.601); the spectrum is YUV of its
            # own and only gets the label the background carries, so 7.1+'s overlay converts neither
            bg += ",format=rgb24" + rgb_chain_to_bt709(None, "yuv420p")
            vis += rgb_chain_to_bt709(None, "yuva420p") if args.style == "waveform" else ",setparams=colorspace=bt709"
        vf = f"{bg}[bg];[0:a:{args.audio_stream}]{vis}[vis];[bg][vis]overlay=format=auto"

    render = output
    if args.title or args.srt or args.text:
        # the visualisation is rendered first and the label/captions are drawn on it by the tools
        # that own those code paths, so neither is re-implemented here
        # hidden, pid-named siblings (#408): a fixed `<out>_vis` name was removed afterwards
        # whoever had written it, the input or another file of the caller's included
        render = sibling_temp(output, "vis")
    cmd = ffmpeg_base() + ["-i", args.input]
    if args.image:
        # -framerate before -loop: a looped still defaults to 25 fps, and overlay takes its rate
        # from the FIRST input -- so without this the file came out 25 fps however loud --fps or
        # --platform said otherwise (the colour-plate path never had the bug: `color=` carries r=).
        cmd += ["-framerate", rate_text(args.fps), "-loop", "1", *still_input_args(args.image), "-i", args.image]
    cmd += ["-filter_complex", vf]
    if args.image:
        cmd += ["-map", "[v]"]
    cmd += ["-map", f"0:a:{args.audio_stream}"]
    cmd += video_args(None, args.crf, args.preset)  # the one encoder line, so --codec / --quality reach it (review 7)
    cmd += aac_args()
    # -shortest alone is not enough on FFmpeg 5.x: showwaves keeps emitting frames after the
    # audio ends (a 12 s source came out 14.08 s on 5.1.1, #146), so the output is also capped
    # at the source's own duration when probe knows it.
    if meta.get("duration"):
        # to the sample of the drawn track when the millisecond would cut it (length_output_t)
        drawn_track = audio_streams[args.audio_stream] if audio_streams else meta["audio"]
        cmd += ["-t", length_output_t(float(meta["duration"]), drawn_track.get("sample_rate"))]
    cmd += ["-shortest", render]
    if args.title or args.srt or args.text:
        # #510: the title and captions are later stages; one that needs a filter this build lacks
        # (drawtext, subtitles) is refused before the visualisation is encoded, as the dry run is
        refuse_missing_components_first(os.path.abspath(__file__), "stage's filters and encoders")
    titled_tmp = sibling_temp(output, "titled")
    intermediates = [p for p in (render, titled_tmp) if p != output]
    try:
        run(cmd)

        stages = ["waveform"]
        current = render
        if args.title:
            titled = titled_tmp if (args.srt or args.text) else output
            if titled == titled_tmp:
                # graphics.py's libass route writes <its output stem>_gfx.ass beside it (#413 review)
                titled_ass = os.path.splitext(titled)[0] + "_gfx.ass"
                if not os.path.exists(titled_ass):
                    intermediates.append(titled_ass)
            # a dry run rendered no _vis file for graphics.py to probe, so its default --end (the
            # clip's end) came out 0 and the plan failed: give it the source's duration, which
            # is what -t caps the render at. A real run is unchanged.
            end = (["--end", f"{float(meta['duration']):.3f}"]
                   if STATE.dry_run and meta.get("duration") else [])
            _child("graphics.py", [current, "--template", "sticker", "--text", args.title,
                                   "--position", "top-left"] + end + ["-o", titled]
                   + (["--brand", args.brand] if args.brand else []))
            stages.append("title")
            current = titled
        if args.srt or args.text:
            _child("caption.py", [current] + (["--srt", args.srt] if args.srt else ["--text", args.text])
                   + (["--platform", args.platform] if args.platform else []) + ["-o", output])
            stages.append("captions")
            current = output
        if current != output and not STATE.dry_run:
            os.replace(current, output)
            current = output
    finally:
        # the intermediates exist only to keep each tool's own code path the only one there is;
        # a failed stage removes them too, not only a finished chain
        if not STATE.dry_run:
            for temp in intermediates:
                if os.path.exists(temp):
                    os.remove(temp)

    result = probe(output, role="output")
    v = result["video"] or {}
    notes: "list" = []
    if args.image and args.platform and args.srt:
        safe_px = int(round(PLATFORMS[args.platform]["safe"]["bottom"] * args.height))
        overlap = (vis_h + safe_px) - args.height
        if args.position in ("strip", "bottom") and overlap > 0:
            notes.append(f"the visualisation band and {args.platform}'s bottom safe zone overlap by "
                         f"{overlap}px: the captions or the app's own UI will sit over the waveform "
                         f"(lower --vis-height to {max(0.05, (args.height - safe_px) / args.height):.2f})")
    if STATE.dry_run and (args.title or args.srt or args.text):
        # graphics.py / caption.py plan on the render this dry run did not write, whose frame they
        # cannot measure: their sizes and offsets come out 0 in the plan, and the real run takes
        # them from the WxH render (#415). Said here, so a plan is not read as the real numbers.
        later = " and ".join(n for n, on in (("title", args.title), ("captions", args.srt or args.text)) if on)
        notes.append(f"the {later} stage was planned on the visualisation render this dry run did not write, so the "
                     f"font sizes and offsets in its planned command are placeholders (0); the real run sizes them "
                     f"from the {args.width}x{args.height} render")
    if silent_peak is not None:
        warn(f"{args.input} is silent (peak {silent_peak:g} dBFS); the visualisation is a flat line", "silent_input",
             path=args.input, peak_db=silent_peak)
        notes.append(f"the input audio is silent (peak {silent_peak:g} dBFS, at or below --silence-threshold "
                     f"{args.silence_threshold:g}): the visualisation is a flat line; pass --on-silent fail to refuse instead")
    duration_ok = True
    if not STATE.dry_run and meta.get("duration") and result.get("duration"):
        duration_ok = abs(float(result["duration"]) - float(meta["duration"])) <= 0.05
        if not duration_ok:
            notes.append("the render is " + fmt_secs(result.get("duration")) + " against "
                         + fmt_secs(meta.get("duration")) + " of audio")
    size_ok = (v.get("width"), v.get("height")) == (args.width, args.height) or STATE.dry_run
    # the rate the run announced is the rate the file must carry: the audiogram path builds the
    # plate as a second input, so getting this wrong is silent (see the -framerate above)
    fps_ok = True
    if not STATE.dry_run and v.get("fps"):
        fps_ok = abs(float(v["fps"]) - float(args.fps)) <= 0.01
        if not fps_ok:
            notes.append(f"the render is {float(v['fps']):g} fps against the {args.fps:g} fps asked for")
    # reported on every run, not only an audiogram one: a caller that keys on `audiogram.background`
    # should not have to guess whether the key exists (`"color"` is the plain-waveform answer).
    extra = {"silent": None if STATE.dry_run else silent_peak is not None, "audiogram": {
        "style": args.style,
        "background": "image" if args.image else "color",
        "image": args.image,
        "position": args.position if args.image else None,
        "vis_height": args.vis_height if args.image else 1.0,
        "platform": args.platform,
        "captions": (args.srt or args.text) if (args.srt or args.text) else None,
        "title": args.title,
        "stages": stages,
        # a dry run rendered nothing, so there is nothing to have verified -- the common
        # top-level `verified` says false for the same run and these two must not disagree
        "verified": False if STATE.dry_run else bool(duration_ok and size_ok and fps_ok),
    }}
    if notes:
        extra["notes"] = notes
    info(f"wrote {output} ({fmt_secs(result['duration'])}, {v.get('width')}x{v.get('height')}, {args.style}"
         + (", audiogram" if args.image else "") + ")")
    emit(output, **extra)
    return 0


def _child(script_name: str, argv: "list") -> None:
    """Run one of this skill's own tools as a second process, so the code path it owns (the ASS
    generator, the drawtext template) stays the only one there is. The shared flags (--overwrite,
    --timeout, --fast, --dry-run) reach it through child_args(), as render.py's stages get them,
    and a failure is re-raised with the child's own kind, exit code and hint.

    The GPU choice reaches it too: an explicit --hw/--no-hw is passed on (the child would
    otherwise resolve $FFMPEG_SKILL_HW for itself, and the last stage writes the deliverable),
    and the child's commands and `hw` facts join this result, so `encoder`/`hw` describe the
    file delivered rather than the intermediate render."""
    here = os.path.dirname(os.path.abspath(__file__))
    hw = (["--hw"] if STATE.hw else ["--no-hw"]) if STATE.hw_source == "flag" else []
    cmd = [os.path.join(here, script_name)] + [str(a) for a in argv] + hw + child_args() + ["--json"]
    info("-> " + " ".join(os.path.basename(c) if c.endswith(".py") else str(c) for c in cmd[:-1]))
    proc = run_tool(cmd)
    try:
        doc = json.loads(proc.stdout.strip() or "{}")
    except ValueError:
        doc = {}
    if not isinstance(doc, dict):
        doc = {}
    STATE.commands.extend(str(c) for c in (doc.get("commands") or []))
    absorb_stage_hw(os.path.splitext(script_name)[0], doc)
    if proc.returncode != 0:
        err = doc.get("error") or {}
        extra = {"hint": err["hint"]} if err.get("hint") else {}
        if doc.get("encoder"):
            extra["encoder"] = doc["encoder"]
        # the stage's own reason and details ride along (#402: a caller keyed on error.reason saw
        # filter_missing from caption.py and graphics.py run by hand, and nothing from here)
        why = {k: err[k] for k in ("reason", "details") if err.get(k) is not None}
        die(f"{script_name} failed: {err.get('message') or (proc.stderr.strip().splitlines() or ['?'])[-1][:300]}",
            code=int(doc.get("exit_code") or 1), kind=err.get("kind") or "input", stage=script_name,
            error_extra=why or None, **extra)

if __name__ == "__main__":
    sys.exit(main())
