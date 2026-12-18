#!/usr/bin/env python3
"""Composite a logo/image or a text title onto a video with position, timing,
opacity and fade in/out.

Positions: top-left, top, top-right, left, center, right, bottom-left, bottom,
bottom-right, or explicit "X,Y" pixels (negative counts from the far edge).

--video composites a second VIDEO as a picture-in-picture layer (position,
scale, opacity, time-range -- same knobs as --image), instead of a still
image or text. --place SRC_START-SRC_END@AT (repeatable, with --video) shows only
that range of the layer, starting at AT on the main timeline: one pass lays
several pieces of a layer (say, graphics rendered back to back) at their own
times, and the main picture shows untouched everywhere else. Only the main input's audio is kept; the PiP layer's own
audio track, if any, is dropped -- mixing two audio tracks is a job for
audio.py, not this tool. --chromakey COLOR (with --video) turns that colour
transparent first (green-screen removal) before compositing.

Examples:
  python3 overlay.py input.mp4 --image logo.png --position top-right --scale 200 --opacity 0.8
  python3 overlay.py input.mp4 --image lower_third.png --position bottom-left --start 2 --end 8 --fade 0.5
  python3 overlay.py input.mp4 --text "Episode 12" --position bottom --font-size 48 --start 1 --end 5 --fade 0.3
  python3 overlay.py input.mp4 --text "こんにちは" --font-file /path/NotoSansCJK-Bold.ttc --box
  python3 overlay.py input.mp4 --video webcam.mp4 --position bottom-right --scale 480 --opacity 0.9
  python3 overlay.py bg.mp4 --video greenscreen.mp4 --chromakey 0x00ff00 --chromakey-similarity 0.15
  python3 overlay.py talk.mp4 --video cues.mov --position 0,0 --margin 0 --place 0-2.5@12 --place 2.5-6@40
  python3 overlay.py canvas.mov --image logo.png --position center --keep-alpha -o logo_layer.mov

A VP9 --video layer stored with an alpha layer (a WebM from export.py --preset vp9-alpha) is decoded
with libvpx-vp9, so its transparency reaches the composite (FFmpeg's own VP9 decoder drops it).
"""
import argparse
import ast
import re
import sys
from typing import Any, Dict, List, Optional

from _platforms import PLATFORMS, PLATFORM_CHOICES, safe_margins_px, resolve as resolve_platform
from _common import still_input_args  # noqa: E402
from _common import STATE, script_font_for_text, drawtext_clean, drawtext_line_metrics, drawtext_text_opts, drawtext_draws_newline_glyph, is_multiline, needs_shaping, LANGUAGE_NAMES, has_emoji, detect_script, emoji_clusters, load_brand, drawn_chain, label_chain, layer_base_chain, matrix_chain, overlay_format, range_chain, rgb_chain_to_bt709, video_args, add_common, apply_common, emit, cfr_args, cfr_filter, cfr_at_input, with_cfr, default_output, die, escape_drawtext, ffmpeg_base, info, probe, run_keeping_subtitles, validate_color, X264_PRESETS, time_arg, fmt_secs
from _common.emit import note, warn
from _common.placement import measure_placement
from _common.color import is_rgb
from _common.decision import kept_audio_args, layer_defaults, length_output_t, window_expr, windowed_overlay_x
from _common.alpha import (add_alpha_args, audio_line, check_alpha_args, decoder_args_for, default_ext, finish_chain,
                           has_alpha_plane, report as alpha_report, source_alpha, source_format, tag_args, video_line)
from _common.probe import display_size, refuse_not_a_still, square_pixels, square_pixels_note
from _common.drawtext import shaping_refusal
from _common.wrap import wrap_text
from _common import text_width_em, refuse_output_is_input, refuse_unread
from _common.fonts import font_choice, record_font_choice, require_font_file
from _common import drawtext_fontfile  # noqa: E402

# Per-edge margins: a platform's UI does not cover the same fraction of every edge (TikTok's
# like column is 14 % of the width, its description block 22 % of the height), so a position
# names the edges it is measured from rather than one --margin for all four.
POS = {
    "top-left": ("{left}", "{top}"),
    "top": ("(W-w)/2", "{top}"),
    "top-right": ("W-w-{right}", "{top}"),
    "left": ("{left}", "(H-h)/2"),
    "center": ("(W-w)/2", "(H-h)/2"),
    "right": ("W-w-{right}", "(H-h)/2"),
    "bottom-left": ("{left}", "H-h-{bottom}"),
    "bottom": ("(W-w)/2", "H-h-{bottom}"),
    "bottom-right": ("W-w-{right}", "H-h-{bottom}"),
}


def position_exprs(pos: str, margin: int, text_mode: bool, margins: Optional[dict] = None):
    edges = margins or {}
    m = {edge: int(edges.get(edge, margin)) for edge in ("top", "bottom", "left", "right")}
    if pos in POS:
        x, y = (e.format(**m) for e in POS[pos])
    else:
        try:
            xs, ys = pos.split(",")
            xv, yv = int(xs), int(ys)
        except ValueError:
            die(f"bad --position '{pos}': use X,Y in pixels or one of {', '.join(POS)}")
        x = f"W-w{xv}" if xv < 0 else str(xv)
        y = f"H-h{yv}" if yv < 0 else str(yv)
    if text_mode:
        # drawtext uses w/h for the text box but lower-case main dims differ: W/H -> w/h, w/h -> text_w/text_h
        x = x.replace("W", "main_w").replace("w", "text_w").replace("H", "main_h").replace("h", "text_h")
        y = y.replace("W", "main_w").replace("w", "text_w").replace("H", "main_h").replace("h", "text_h")
        x = x.replace("main_text_w", "main_w").replace("main_text_h", "main_h")
        y = y.replace("main_text_w", "main_w").replace("main_text_h", "main_h")
    return x, y


def _scaled_height(w: int, src_w: int, src_h: int, factor: int) -> int:
    """The height scale=W:-1 (factor 1) or scale=W:-2 (factor 2) gives a src_w x src_h picture:
    av_rescale(w, ih, iw * factor) * factor, rounded half away from zero as FFmpeg rounds it."""
    den = src_w * factor
    return max(factor, (2 * w * src_h + den) // (2 * den) * factor)


def on_grid(x: str, y: str, main: "tuple", layer: "tuple") -> "Optional[tuple]":
    """Where the layer goes so its top-left pixel is at (x, y) in luma, x and y being the overlay
    expressions position_exprs() gives, as overlay evaluates them (the integer part).

    overlay places a layer on a 4:2:0 picture on the chroma grid: an odd x or y is taken down to
    the even one before it (#512: --position 11,13 drew the logo at 10,12, and a centred or
    right-aligned layer whose position came out odd moved the same way). So the layer gets one
    transparent column/row on the left/top where x/y is odd, and is overlaid at the even position
    before it: its luma lands where it was asked, and the chroma sample on that edge is shared
    with the pixel outside it. Returns (x_even, y_even, pad filter or ""), or None when a size is
    unknown (a dry run's pending input): the overlay then gets the expressions, as before."""
    (mw, mh), (lw, lh) = main, layer
    if not (mw and mh and lw and lh):
        return None

    def arith(node: Any) -> float:
        # the four operations on whole numbers position_exprs() writes, and nothing else
        if isinstance(node, ast.Expression):
            return arith(node.body)
        if isinstance(node, ast.Constant) and isinstance(node.value, int):
            return float(node.value)
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, (ast.USub, ast.UAdd)):
            return -arith(node.operand) if isinstance(node.op, ast.USub) else arith(node.operand)
        if isinstance(node, ast.BinOp) and isinstance(node.op, (ast.Add, ast.Sub, ast.Mult, ast.Div)):
            a, b = arith(node.left), arith(node.right)
            return {ast.Add: a + b, ast.Sub: a - b, ast.Mult: a * b}.get(type(node.op), a / b if b else 0.0)
        raise ValueError(f"not a position: {ast.dump(node)}")

    def value(expr: str, big: int, small: int, axis: str) -> Optional[int]:
        num = re.sub(axis.upper(), str(big), re.sub(axis, str(small), expr))
        try:
            return int(arith(ast.parse(num, mode="eval")))  # the integer part, as overlay's (int) cast takes it
        except (SyntaxError, ValueError):
            return None

    px, py = value(x, mw, lw, "w"), value(y, mh, lh, "h")
    if px is None or py is None:
        return None
    ox, oy = px & 1, py & 1  # two's complement: -3 is one column right of -4
    pad = f"pad=iw+{ox}:ih+{oy}:{ox}:{oy}:color=black@0" if ox or oy else ""
    return px - ox, py - oy, pad


def _wrap_to_frame(args, frame_w: int, margins: Optional[dict], frame_h: int = 0) -> str:
    """--text broken into lines that fit between the frame's side margins at --font-size, by the
    same phrase rules graphics.py and caption.py wrap with; text that fits comes back unchanged.
    drawtext never wraps, so through 3.1.3 a long line ran off the frame with no word (#411). The
    width is the averaged advance table's estimate, so a wrapped run says so in its notes."""
    text = args.text or ""
    if not (frame_w and text and args.font_size > 0):
        return text
    m = {edge: int((margins or {}).get(edge, args.margin)) for edge in ("left", "right")}
    left, right = m["left"], m["right"]
    if args.position not in POS:
        try:
            xv = int(args.position.split(",")[0])
            left, right = (xv, right) if xv >= 0 else (0, -xv)
        except ValueError:
            pass
    inset = 2 * args.border + (24 if args.box else 0)  # the border on both sides, boxborderw=12
    room = frame_w - left - right - inset
    if room <= args.font_size:
        # a position this close to the edge leaves no room to wrap in: say the text runs off
        # rather than draw it past the edge without a word (#416 review)
        if max(text_width_em(ln) for ln in text.split("\n")) * args.font_size > max(room, 0):
            note(f"--text does not fit: --position {args.position} leaves {max(room, 0)} px to the frame's edge "
                 f"at --font-size {args.font_size}, so the text runs past it")
        return text
    lines: List[str] = []
    for para in text.split("\n"):
        lines.extend(wrap_text(para, room / float(args.font_size), lang=getattr(args, "lang", None),
                               slice_overlong=True) if para.strip() else [para])
    wrapped = "\n".join(lines)
    if wrapped != text:
        note(f"--text is wider than the frame at --font-size {args.font_size} "
             f"({frame_w} px, {left}/{right} px margins): wrapped to {len(lines)} lines")
        # the wrap only measures width: a block taller than the frame loses the lines past its
        # edge (at a bottom position, the first ones), so that is said too (#416 review)
        tall = args.font_size + (len(lines) - 1) * int(args.font_size * 1.2)
        if frame_h and tall > frame_h:
            note(f"the {len(lines)} wrapped lines are about {tall} px tall, taller than the {frame_h} px frame: "
                 f"the lines past its edge are not drawn -- lower --font-size or shorten --text")
    return wrapped


def enable_expr(start: Optional[float], end: Optional[float], meta: Optional[dict] = None) -> str:
    """True on the main picture's frames from --start to --end, both inclusive (window_expr):
    the bounds sit half a frame from the frames they select, not on a frame's own time."""
    if start is None and end is None:
        return ""
    return window_expr(start, end, meta)


def fade_out_length(start: float, end: float, fade: float) -> float:
    """The fade-out of a layer shown from `start` to `end`: --fade, cut to the window when the window
    is shorter, so the fade still ends at `end` (audio.py and cut.py cap theirs the same way)."""
    return min(fade, end - start)


def alpha_expr(opacity: float, start: Optional[float], end: Optional[float], fade: float) -> str:
    """Time-varying alpha with linear fade in/out inside [start, end]."""
    if fade <= 0 or (start is None and end is None):
        return f"{opacity:g}"
    s = start if start is not None else 0.0
    parts = [f"{opacity:g}"]
    fin = f"min(1,(t-{s:.3f})/{fade:g})"
    parts.append(fin)
    if end is not None and end > s:
        parts.append(f"min(1,({end:.3f}-t)/{fade_out_length(s, end, fade):g})")
    return "max(0," + "*".join(parts) + ")"


def _num(v: float) -> str:
    """A measured pixel value as an expression literal (no exponent form)."""
    return f"{v:.6f}".rstrip("0").rstrip(".")


def per_line_drawtext(lines: List[str], x: str, y: str, font_opt: str, args: argparse.Namespace,
                      box: List[str], timing: List[str]) -> str:
    """The drawtext chain for a multi-line --text on a release whose drawtext draws a box at each
    line break (drawtext_draws_newline_glyph): one drawtext per line, each line alone, placed
    where one multi-line drawtext puts it on a fixed release.

    That block's layout is drawtext's own (measure_text/draw_text): text_w is the widest line,
    text_h = lh*(lines-1) + the first line's top_a + the last line's bottom_d, the lines are
    left-aligned at x, and line i's baseline is y + top_a + i*lh. Each line is measured alone
    (drawtext_line_metrics), so the box the bug adds is in no number; x and y keep the caller's
    position expressions with text_w/text_h replaced by the block's values, and each line is
    drawn with y_align=baseline at its own baseline. The outlines of every line are drawn before
    any line's text, as one drawtext draws them, so a descender's outline never covers the next
    line's glyphs; the --box is drawn once, by the first line, at the block's size (boxw/boxh).
    Bit-identical to one multi-line drawtext on 8.1.3 for every named position, with and without
    --box; a font whose glyph boxes are not whole pixels (no hinting) can sit one row lower, since
    drawtext reports top_a rounded up."""
    m = drawtext_line_metrics(lines, font_opt, args.font_size)
    seen = [d for d in m if d]
    lh = seen[0]["lh"]
    width = max(d["w"] for d in seen)
    # an empty first/last line has no glyphs: drawtext's -32000/64 start values, as it measures them
    top = m[0]["top"] if m[0] else -500.0
    bottom = m[-1]["bottom"] if m[-1] else -500.0
    height = lh * (len(lines) - 1) + top + bottom

    def block(expr: str) -> str:
        return re.sub(r"\btext_h\b", _num(height), re.sub(r"\btext_w\b", _num(width), expr))

    bx, by = block(x), block(y)
    passes = ([[f"borderw={args.border}", f"bordercolor={args.border_color}", "fontcolor=black@0"],
               ["fontcolor=" + args.font_color]] if args.border else [["fontcolor=" + args.font_color]])
    filters = []
    for n, paint in enumerate(passes):
        for i, line in enumerate(lines):
            if not line:
                continue
            opts = [drawtext_text_opts(line), f"fontsize={args.font_size}", f"x={bx}", f"y={by}+{_num(top + i * lh)}",
                    "y_align=baseline", font_opt] + paint + timing[:1]
            if box and n == 0 and not filters:
                opts += box + [f"boxw={_num(width)}", f"boxh={_num(height)}"]
            filters.append("drawtext=" + ":".join(opts + timing[1:]))
    return ",".join(filters)


# one time inside --place: seconds, mm:ss, hh:mm:ss.ms or hh:mm:ss:ff with an optional @fps
# suffix (the time grammar's own); times are never negative, so '-' only separates the range
_PLACE_TIME = r"[^@\-]+(?:@[0-9.]+)?"


def parse_placements(specs: List[str], main_fps: Optional[float], layer_fps: Optional[float],
                     layer_meta: Optional[dict] = None, main_meta: Optional[dict] = None) -> List[tuple]:
    """--place SRC_START-SRC_END@AT -> [(src_start, src_end, at)], refusing empty, negative or
    overlapping placements (two pieces on screen at once would stack in an order nobody asked for).
    SRC_START/SRC_END are positions in the layer, so an hh:mm:ss:ff timecode there counts the
    layer's frames; AT is a position on the main timeline and counts the main video's."""
    out = []
    for spec in specs:
        m = re.fullmatch(rf"\s*({_PLACE_TIME})-({_PLACE_TIME})@({_PLACE_TIME})\s*", spec)
        if not m:
            die(f"--place {spec!r}: use SRC_START-SRC_END@AT, e.g. 0-2.5@12 (times are not negative)")
        a = time_arg(m.group(1), "--place", layer_fps, source=layer_meta)
        b = time_arg(m.group(2), "--place", layer_fps, source=layer_meta)
        at = time_arg(m.group(3), "--place", main_fps, source=main_meta)
        if b <= a:
            die(f"--place {spec!r}: the layer range ends before it starts")
        out.append((a, b, at))
    spans = sorted((at, at + (b - a)) for a, b, at in out)
    for (s1, e1), (s2, _e2) in zip(spans, spans[1:]):
        if s2 < e1 - 1e-6:
            die(f"--place: pieces overlap on the main timeline ({s1:g}-{e1:g} s and from {s2:g} s)")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input")
    ap.add_argument("-o", "--output", help="output file (default: <name>_overlay.<ext>)")
    ap.add_argument("--audio-stream", type=int, default=0,
                     help="which audio stream of the input to keep, 0-based in file order (probe.py lists them under "
                          "audio_streams) -- matters on a multi-track input (dubbed languages, M&E stems); default 0, "
                          "the first track, same as leaving it unset always did")
    src = ap.add_mutually_exclusive_group()
    src.add_argument("--image", help="PNG/JPG (alpha respected) to composite")
    src.add_argument("--text", help="text to draw (drawtext)")
    src.add_argument("--logo", action="store_true", help="composite the brand logo from --brand (position/scale/opacity from brand.json)")
    src.add_argument("--video", help="a second video to composite as a picture-in-picture layer")
    ap.add_argument("--place", action="append", default=[], metavar="SRC_START-SRC_END@AT",
                    help="with --video, repeatable: show this range of the layer starting at AT on the main "
                         "timeline (e.g. 0-2.5@12); the layer is hidden outside its placed ranges. Times in "
                         "seconds or HH:MM:SS. Not with --start/--end/--fade")
    ck = ap.add_argument_group("chroma key (with --video)")
    ck.add_argument("--chromakey", help="colour to key out (green-screen removal), e.g. 0x00ff00 or green")
    ck.add_argument("--chromakey-similarity", type=float, default=0.15, help="how close a pixel must be to --chromakey to become transparent, 0..1 (default 0.15)")
    ck.add_argument("--chromakey-blend", type=float, default=0.05, help="soften the key edge, 0..1 (default 0.05)")
    ap.add_argument("--brand", help="brand.json (logo, font, colours, safe margin)")
    ap.add_argument("--position", default="top-right", help="named position or X,Y (default top-right)")
    ap.add_argument("--margin", type=int, default=24, help="margin from the edges in px (default 24)")
    ap.add_argument("--platform", choices=PLATFORM_CHOICES, default=None,
                    help="keep the overlay out of this destination's UI: each edge's margin becomes that "
                         "platform's safe zone (scripts/_platforms.py), so a top-left logo clears TikTok's "
                         "status bar and a right-hand one clears the like column. An explicit --margin wins")
    ap.add_argument("--start", help="show from this time (default: whole video)")
    ap.add_argument("--end", help="hide after this time")
    ap.add_argument("--fade", type=float, default=0.0, help="fade-in duration in seconds (at --start or 0); the fade-out happens only at --end")
    ap.add_argument("--opacity", type=float, default=1.0, help="0..1 (default 1)")
    img = ap.add_argument_group("image options")
    img.add_argument("--scale", type=int, help="width in px for an image, logo or video layer (keeps aspect); text size is --font-size")
    img.add_argument("--scale-percent", type=float,
                     help="width as a %% of the displayed frame for an image, logo or video layer (keeps aspect); "
                          "a 90 or 270 degree rotation uses the stored height; text size is --font-size")
    txt = ap.add_argument_group("text options")
    txt.add_argument("--font", default="DejaVu Sans", help="fontconfig font name")
    txt.add_argument("--font-file", help="explicit .ttf/.otf/.ttc path (use this for CJK fonts)")
    txt.add_argument("--font-size", type=int, default=42, help="text size in px, 1..2000 (default 42)")
    txt.add_argument("--font-color", default="white", help="text colour (default white)")
    txt.add_argument("--border", type=int, default=2, help="text outline width (default 2)")
    txt.add_argument("--border-color", default="black", help="text outline colour (default black)")
    txt.add_argument("--box", action="store_true", help="draw a translucent box behind the text")
    emo = ap.add_argument_group("emoji (1.15)")
    emo.add_argument("--emoji", choices=["auto", "color", "png", "mono", "none"], default="auto",
                     help="how emoji in --text are drawn. overlay.py draws through drawtext, which cannot load "
                          "a colour emoji font at all, so only 'mono'/'none' render here -- 'png'/'color' name "
                          "caption.py/graphics.py instead")
    txt.add_argument("--box-color", default="black@0.5", help="colour of the --box behind the text, optionally @alpha (default black@0.5)")
    enc = ap.add_argument_group("encoding")
    enc.set_defaults(crf=18)  # --quality's default (the --crf alias was removed in 2.0)
    enc.add_argument("--preset", default="medium", choices=X264_PRESETS, help="x264 preset")
    add_alpha_args(ap)
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)
    refuse_unread(ap, args, [(d, args.text, "with --text") for d in ("font", "font_file", "font_size", "font_color", "border", "border_color",
                                                                    "box", "box_color", "emoji")]
                  + [(d, args.chromakey, "with --chromakey") for d in ("chromakey_similarity", "chromakey_blend")])

    brand = load_brand(args.brand)
    if args.logo:
        if not brand.get("logo"):
            die("--logo needs a brand.json with a 'logo' entry")
        args.image = brand["logo"]
    # one reading with the XMEML export (layer_defaults): a default value under a brand is unset
    args.position, args.opacity, args.margin, scale, platform_margins = layer_defaults(
        bool(args.logo), brand if args.brand else None, args.position, args.opacity, args.margin, args.scale)
    args.scale = scale if args.scale_percent is None else args.scale  # a given 0 is refused below, not replaced
    if args.text is not None and not args.text.strip():
        die("--text is blank -- give the words to draw", kind="input")
    if not (args.image or args.text or args.video):
        die("give --image, --text, --logo or --video")
    # --scale is a layer width. On a text draw it used to be accepted and ignored (fontsize stayed
    # at --font-size), so a project that asked for 200 px text completed with the 42 px default.
    if args.text and not (args.image or args.video) and (args.scale is not None or args.scale_percent is not None):
        die("--scale and --scale-percent size an image, logo or video layer; text size is --font-size", kind="input")
    font_file_from = "--font-file"  # what the refusal of a font file that is not one names
    if args.brand:
        if args.font == ap.get_default("font"):
            args.font = brand.get("font", args.font)
        if not args.font_file and brand.get("font_file"):
            args.font_file = brand["font_file"]
            font_file_from = "the --brand file's font_file"
    if args.text:
        # 1.15: drawtext never reorders or re-clusters (no harfbuzz), so Devanagari matras and
        # Thai/Lao mark stacking come out wrong on EVERY build. A wrong frame is not a delivery:
        # refuse and name the two tools that render the script correctly through libass.
        _sc = detect_script(args.text, getattr(args, "lang", None))
        if needs_shaping(_sc):
            die(f"{LANGUAGE_NAMES.get(_sc, _sc)} text {shaping_refusal(_sc)}: draw it with "
                "caption.py (--text cues, burned through libass) or graphics.py (--template with "
                "--text-render ass) instead", kind="input")
        if has_emoji(args.text):
            if args.emoji in ("png", "color"):
                die(f"--emoji {args.emoji}: overlay.py draws text with drawtext, which cannot load a colour "
                    "emoji font and cannot place a PNG inside a line -- use caption.py (--emoji-assets) for "
                    "cues or graphics.py (--template) for a title card", kind="input")
            if args.emoji == "none":
                for _i, _cl in list(reversed(emoji_clusters(args.text))):
                    args.text = args.text[:_i] + args.text[_i + len(_cl):]
                warn("emoji: stripped from the drawn text (--emoji none)", "emoji_stripped", mode="none")
            else:
                # not "drawn by the text font": drawtext loads that one font and has no fallback, so
                # a font without the glyph (DejaVu Sans, every script font) draws an empty box (#403)
                warn("emoji are left to the text font here: drawtext loads that one font and has no fallback, so "
                     "a font without the glyph draws an empty box (monochrome at best with one). --emoji none "
                     "leaves them out; caption.py/graphics.py composite colour PNGs with --emoji-assets",
                     "emoji_monochrome")
    if args.text and args.font_file:
        require_font_file(args.font_file, font_file_from)
    script_file = script_family = None
    if args.text and not args.font_file:
        # 1.12: non-Latin overlay text picks a font by script, so a title in Japanese, Korean,
        # Arabic ... draws glyphs instead of boxes. drawtext does not shape or reorder RTL text --
        # see references/gotchas.md#fonts-by-script.
        _script, script_file, script_family = script_font_for_text(
            args.text, font=args.font, font_explicit=args.font != ap.get_default("font"), font_file=args.font_file)
    # the font drawtext gets, reported as `font_used` and recorded when it is not the one asked for
    font_used = font_choice(args.font, font_file=args.font_file, script_file=script_file, script_family=script_family)
    args.font_file = font_used["file"]
    if args.text:
        record_font_choice(font_used)
    meta = probe(args.input)
    if not meta.get("video"):
        die("input has no video stream")
    # --keep-alpha: composited onto the main input's alpha (a transparent canvas from background.py
    # --transparent, or any alpha clip) and written in an alpha line with the source's tags kept
    alpha_codec = check_alpha_args(args, args.output)
    src_alpha = source_alpha(args, meta, args.input)
    audio_streams = meta.get("audio_streams") or []
    if audio_streams and not (0 <= args.audio_stream < len(audio_streams)):
        die(f"--audio-stream {args.audio_stream}: input has {len(audio_streams)} audio stream(s), 0..{len(audio_streams) - 1}")
    if args.audio_stream and not audio_streams:
        die("--audio-stream needs an input with audio streams")
    # the -t that ends a layer at the main input's length: to the sample of the kept track when the
    # millisecond would cut it (length_output_t); no sound, or a pending input, keeps the millisecond
    kept_track = audio_streams[args.audio_stream] if audio_streams else (meta.get("audio") or {})
    main_t = length_output_t(meta["duration"], kept_track.get("sample_rate")) if meta.get("duration") else None
    # ffmpeg applies display rotation before the filter graph, so the frame this overlay is
    # composited on is the displayed one. A 320x180 phone file tagged 90 degrees is 180 wide here.
    # A non-square-pixel source is made square at its display aspect first (#411), so a logo or
    # a line of text is not drawn stretched by the player's SAR.
    vw, vh = display_size(meta["video"])
    square = square_pixels(meta["video"])
    if square:
        note(square_pixels_note(meta["video"]))
    # --platform: the edges this destination's own UI covers, in pixels of this frame. An
    # explicit --margin (or a brand safe_margin, applied above) is the more specific statement
    # and wins; without either, the historical 24 px default is unchanged.
    safe_margins = None
    args.platform = resolve_platform(args.platform)
    if args.platform and platform_margins and PLATFORMS[args.platform].get("frame"):
        # a dry run has no real frame to measure (the probe is stubbed rather than guessed), so
        # fall back to the destination's own delivery frame -- which is what the fitted
        # intermediate this stage runs on will be anyway
        frame = PLATFORMS[args.platform]["frame"]
        pw, ph = vw or frame["w"], vh or frame["h"]
        safe_margins = safe_margins_px(args.platform, pw, ph)
        info(f"--platform {args.platform}: safe margins top {safe_margins['top']} / bottom {safe_margins['bottom']} / "
             f"left {safe_margins['left']} / right {safe_margins['right']} px (clear of the app's own UI)")
    fps = meta["video"].get("fps")
    start = time_arg(args.start, "--start", fps) if args.start else None
    end = time_arg(args.end, "--end", fps) if args.end else None
    if start is not None and end is not None and end <= start:
        die("--end must be after --start")
    main_len = (meta.get("video") or {}).get("duration") or meta.get("duration")
    if start is not None and main_len and start >= main_len:
        # A172: an overlay that starts after the picture ends draws nothing, and the run said
        # verified: true; --place already refuses the same case
        die(f"--start {start:g} is at or after the end of the video ({main_len:.3f} s): nothing would be drawn",
            hint="give a --start inside the clip")
    # A190: a size of 0 or below drew nothing (--font-size -10 completed, verified: true, with no
    # text in the picture; --scale -1 is ffmpeg's "keep the size") and a negative fade was no fade
    if args.scale is not None and args.scale < 1:
        die(f"--scale must be a positive width in px, got {args.scale}")
    if args.scale_percent is not None and args.scale_percent <= 0:
        die(f"--scale-percent must be more than 0, got {args.scale_percent:g}")
    if args.fade < 0:
        die(f"--fade must be 0 or more seconds, got {args.fade:g}")
    if args.border < 0:
        die(f"--border must be 0 or more px, got {args.border}")
    if args.chromakey and not args.video:
        die("--chromakey needs --video")
    if args.chromakey:
        validate_color(args.chromakey, "--chromakey")
    validate_color(args.font_color, "--font-color")
    validate_color(args.border_color, "--border-color")
    validate_color(args.box_color, "--box-color")
    if not 0 < args.chromakey_similarity <= 1:
        die("--chromakey-similarity must be within (0, 1]")
    if args.place and not args.video:
        die("--place needs --video")
    if args.place and (args.start or args.end or args.fade):
        die("--place sets when each piece shows: drop --start / --end / --fade")
    if args.video and args.fade:
        # A171: the fade is built for an image, logo or text layer; a video layer was composited
        # with a hard edge and the result said nothing
        die(f"--fade {args.fade:g} fades an image, logo or text layer; a video layer (--video) is shown "
            "from --start to --end without a fade", hint="drop --fade for the video layer")

    output = args.output or default_output(args.input, "overlay", default_ext(alpha_codec) if alpha_codec else None)
    # the brand file and a text layer's font file are read here and by drawtext's fontfile=, never
    # as an -i, so run()'s guard did not see them (#522's sweep)
    refuse_output_is_input(output, *[q for q in (args.brand, args.font_file if args.text else None) if isinstance(q, str) and q])
    enable = enable_expr(start, end, meta)
    cmd = ffmpeg_base() + ["-i", args.input]

    if args.image:
        image_meta = probe(args.image)
        refuse_not_a_still(args.image, image_meta, "--image",
                           "--video composites a moving layer; `look.py FILE --at T` writes one frame of it as a PNG")
        chain: List[str] = ["format=rgba"]
        # a still that stores non-square pixels (a PNG's pHYs, a JPEG's density) is made square at
        # its display aspect first, as a --video layer is: its size and position are computed in
        # that frame, and placed from it at its stored size a 100x100 PNG at SAR 2:1 drew 100 px
        # wide at x=120 of a 320 px main for top-right, 100 px short of the edge
        if square_pixels(image_meta.get("video")):
            chain.append(square_pixels(image_meta.get("video")))
            note(square_pixels_note(image_meta.get("video"), "the --image"))
        iw, ih = display_size(image_meta.get("video"))
        lw = int(vw * args.scale_percent / 100) if args.scale_percent else args.scale or iw
        lh = _scaled_height(lw, iw, ih, 1) if lw != iw and iw and ih else ih
        if args.scale_percent:
            chain.append(f"scale={lw}:-1")
        elif args.scale:
            chain.append(f"scale={args.scale}:-1")
        if args.opacity < 1:
            chain.append(f"colorchannelmixer=aa={args.opacity:g}")
        if args.fade > 0:
            # no --start: fade in at 0. The fade-out only exists when --end names a moment the
            # overlay leaves; without --end it stays to the last frame ("fade in at the start" is
            # the common ask, and a matching fade-out at the very end surprised every eval run)
            s = start if start is not None else 0.0
            chain.append(f"fade=t=in:st={s:.3f}:d={args.fade:g}:alpha=1")
            if end is not None and end > s:
                # a fade-out longer than the layer's window is cut to it, so the layer still leaves
                # at --end fully faded (#517: with --end at or before --fade it was left out, and the
                # layer vanished at full opacity); the text layer's alpha_expr() caps it the same way
                out = fade_out_length(s, end, args.fade)
                chain.append(f"fade=t=out:st={end - out:.3f}:d={out:g}:alpha=1")
        x, y = position_exprs(args.position, args.margin, text_mode=False, margins=safe_margins)
        grid = on_grid(x, y, (vw, vh), (lw, lh))
        if grid:
            # padded in RGBA, where a one-pixel offset is exact, before the layer is made YUV
            x, y = grid[0], grid[1]
            chain += [grid[2]] if grid[2] else []
        # a 10-bit main on a 10-bit line is composited at 10 bits in YUV: format=auto with an RGBA
        # still took the whole picture through 8-bit RGB (overlay_format)
        # a --start/--end window is in the layer's position, which is evaluated on the main
        # picture's frames; overlay's enable is evaluated on the layer's frames too
        ov = f"overlay={windowed_overlay_x(x, enable) if enable else x}:{y}" + (overlay_format(meta) or ":format=auto")
        if not meta.get("duration"):
            # nothing to bound by -t: the overlay ends with the main picture. -shortest alone never
            # ended a still main (one picture, no duration): overlay kept repeating it under the
            # looped layer and the run went on until its timeout (#510)
            ov += ":shortest=1"
        # -loop 1 turns the still into a timed stream so fade/enable expressions see real timestamps
        cmd = ffmpeg_base() + ["-i", args.input, "-loop", "1", *still_input_args(args.image), "-i", args.image]
        # the RGBA still is converted to the BT.709 the output is tagged with (overlay's own
        # RGB-to-YUV step used BT.601), and an untagged main is labelled BT.709 (tags only) so
        # 7.1+'s negotiation does not convert one picture to the other's "unknown" matrix
        base = layer_base_chain(meta)
        fc = (f"[1:v]{','.join(chain)},setpts=PTS-STARTPTS{rgb_chain_to_bt709(meta)}[ov];"
              + (f"[0:v]{base}null[base];[base]" if base else "[0:v]") + f"[ov]{ov}[out]")
        cmd += ["-filter_complex", fc, "-map", "[out]", "-map", f"0:a:{args.audio_stream}?"]
        if meta.get("duration"):
            # An explicit -t is exact and, unlike -shortest, only bounds the *main* input's
            # streams -- a preserved subtitle/data stream that ends earlier (run_keeping_subtitles)
            # must not be allowed to cut the whole output short via -shortest's "stop at whichever
            # mapped stream finishes first" semantics.
            cmd += ["-t", main_t]
        else:
            # No known duration to bound by -t (e.g. probe found no video duration): -shortest is
            # the only thing stopping the looped still from running forever. FFmpeg 7+'s
            # shortest_buf_duration slack (up to 10s) is an accepted imprecision here since there is
            # no better bound available.
            cmd += ["-shortest"]
    elif args.video:
        pip_meta = probe(args.video)
        if not pip_meta.get("video"):
            die(f"--video {args.video} has no video stream")
        if pip_meta.get("audio_streams"):  # its picture is drawn, its sound is not mixed in: say so, not only in --help
            warn(f"--video {args.video} has sound, and the output carries only the main input's: "
                 "put the layer's in afterwards with audio.py OUT --replace LAYER (or --music LAYER to mix it)",
                 "audio_tracks_dropped", source=len(meta.get("audio_streams") or []) + len(pip_meta["audio_streams"]),
                 kept=1 if meta.get("audio_streams") else 0, dropped=len(pip_meta["audio_streams"]))
        layer_fps = pip_meta["video"].get("fps")
        placements = parse_placements(args.place, fps, layer_fps, pip_meta, meta) if args.place else []
        # bounds from the video streams (a longer audio track would let a range run past the last
        # picture); the container duration only when a stream has none
        layer_dur = pip_meta["video"].get("duration") or pip_meta.get("duration")
        main_dur = meta["video"].get("duration") or meta.get("duration")
        # half a layer frame of slack absorbs a hand-typed end that rounds the last frame's end
        # (2.033 for 61 frames at 30 fps); anything longer asks for pictures the layer does not have
        slack = 0.5 / layer_fps if layer_fps else 0.02
        for a, b, at in placements:
            if layer_dur and a >= layer_dur:
                # the slack below is for an end rounded past the last frame; a start there selects
                # no picture at all and the "placed" piece would silently never show
                die(f"--place {a:g}-{b:g}@{at:g}: starts at or after the layer's end ({layer_dur:.3f} s)")
            if layer_dur and b > layer_dur + slack:
                die(f"--place {a:g}-{b:g}@{at:g}: the layer is only {layer_dur:.3f} s long")
            if main_dur and at >= main_dur:
                die(f"--place {a:g}-{b:g}@{at:g}: starts after the main video ends ({main_dur:.3f} s)")
        chain = [square_pixels(pip_meta["video"])] if square_pixels(pip_meta["video"]) else []
        iw, ih = display_size(pip_meta["video"])
        lw = int(vw * args.scale_percent / 100) if args.scale_percent else args.scale or iw
        lh = _scaled_height(lw, iw, ih, 2) if (args.scale_percent or args.scale) and iw and ih else ih
        if args.scale_percent:
            chain.append(f"scale={lw}:-2")
        elif args.scale:
            chain.append(f"scale={args.scale}:-2")
        # an alpha line composites at 4:4:4: the layer is not taken through 4:2:0 on the way
        # a 10-bit layer over a main overlay_format() composites at 10 bits stays 10-bit
        deep = bool(overlay_format(meta)) and (pip_meta["video"].get("bit_depth") or 8) > 8
        keyed_601 = False
        if alpha_codec and is_rgb(pip_meta) and rgb_chain_to_bt709(meta):
            # an RGB layer (qtrle, PNG in .mov) on an alpha line that is BT.709 (a BT.709-tagged
            # main, or an RGB main on a ProRes 4444/VP9 line): matrix_chain() converts nothing on
            # an alpha line, so the layer became YUV with FFmpeg's BT.601 default and pure red
            # read FF1800 under the line's tag (#496's sweep)
            pal = "format=rgba," if pip_meta["video"].get("pix_fmt") == "pal8" else ""
            if args.chromakey:
                # chromakey turns its RGB key into YUV with BT.601 whatever the frames say, so the
                # layer is keyed as BT.601 YUV (what it was before #496, and what the key is
                # computed in) and taken to the line's BT.709 after the key
                chain.append(pal + "scale=out_color_matrix=bt601:out_range=tv,format=yuva444p")
                keyed_601 = True
            else:
                chain.append(pal + rgb_chain_to_bt709(meta).lstrip(","))
        else:
            chain.append("format=yuva444p" if alpha_codec else "format=yuva420p10le" if deep else "format=yuva420p")
        if args.chromakey:
            chain.append(f"chromakey={args.chromakey}:{args.chromakey_similarity:g}:{args.chromakey_blend:g}")
            if keyed_601:
                chain.append("scale=in_color_matrix=bt601:out_color_matrix=bt709:in_range=tv:out_range=tv,format=yuva444p")
        if args.opacity < 1:
            # the alpha is scaled in YUV: colorchannelmixer takes RGB only, so FFmpeg converted the
            # layer to RGB and overlay=format=auto then composited the whole main picture in RGB,
            # which came back BT.601 under the BT.709 tag (#333's defect, on this path)
            chain.append(f"lut=y=val:u=val:v=val:a=val*{args.opacity:g}")
        x, y = position_exprs(args.position, args.margin, text_mode=False, margins=safe_margins)
        grid = on_grid(x, y, (vw, vh), (lw, lh))
        if grid:
            x, y = grid[0], grid[1]
            if grid[2]:
                # padded at 4:4:4, where a one-pixel offset is exact; overlay takes the layer back
                # to the main's 4:2:0 on its own grid, as the layer is now aligned with it
                if not any(c.endswith("yuva444p") or c.endswith("yuva444p10le") for c in chain):
                    chain.append("format=yuva444p10le" if deep else "format=yuva444p")
                chain.append(grid[2])
        # a --start/--end window is in the layer's position, which is evaluated on the main
        # picture's frames; overlay's enable is evaluated on the layer's frames too
        ov = f"overlay={windowed_overlay_x(x, enable) if enable else x}:{y}" + (overlay_format(meta) or ":format=auto")
        # a VP9 layer stored with an alpha layer is decoded with libvpx-vp9: FFmpeg's own decoder
        # drops the alpha, and the layer covered the picture as an opaque rectangle
        cmd = ffmpeg_base() + ["-i", args.input] + decoder_args_for(pip_meta, args.video) + ["-i", args.video]
        # both pictures converted by their own colour tags to the BT.709 the output is tagged with;
        # beside a converted one an untagged one gets its BT.709 label, tags only, so 7.1+'s
        # overlay does not convert one to the other's "unknown" (BT.601) matrix
        base, pip = matrix_chain(meta, meta), matrix_chain(pip_meta, meta)
        if pip and has_alpha_plane(pip_meta, args.video):
            # an RGB layer with alpha (qtrle, PNG in .mov, a graphics.py/background.py alpha line) is
            # converted to BT.709 YUV with its alpha plane: the 4:4:4 the conversion ends in had none,
            # and the layer covered the picture as an opaque rectangle
            pip = pip.replace("format=yuv444p", "format=yuva444p")
        # an untagged picture is labelled beside a converted one, and beside a tagged one too: FFmpeg
        # 8.0's overlay negotiates one colorspace for both inputs, and a BT.709-tagged main under an
        # untagged PiP was converted to the PiP's "unknown" (BT.601) matrix, away from the PiP too
        # (C03028 at 80/110/192 came back 88/103/192 on 8.0.1). Two untagged pictures agree as they are.
        def tagged(m: Dict[str, Any]) -> bool:
            return ((m.get("video") or {}).get("color_space") or "unknown") not in ("unknown", "unspecified")
        if base or pip or tagged(meta) != tagged(pip_meta):
            base, pip = base or label_chain(meta, meta), pip or label_chain(pip_meta, meta)
        # overlay mixes samples: a full-range picture is taken to limited range (#410)
        base, pip = base + range_chain(meta, meta), pip + range_chain(pip_meta, meta)
        if placements:
            # each placed piece: its range of the layer, re-timed to start at AT; eof_action=pass shows
            # the main picture untouched once a piece ends (the default would freeze its last frame)
            pieces = len(placements)
            # trim selects by timestamp: start the layer's at 0 so SRC_START/SRC_END count from its
            # first picture even when its video stream starts later than the file (audio first)
            fc = f"[1:v]setpts=PTS-STARTPTS,{pip}{','.join(chain)},split={pieces}" + "".join(f"[p{i}]" for i in range(pieces)) + ";"
            for i, (a, b, at) in enumerate(placements):
                fc += f"[p{i}]trim=start={a:.6f}:end={b:.6f},setpts=PTS-STARTPTS+{at:.6f}/TB[q{i}];"
            prev = f"[0:v]{base}null[m]" if base else None
            if prev:
                fc += prev + ";"
            cur = "[m]" if base else "[0:v]"
            for i in range(pieces):
                nxt = "[out]" if i == pieces - 1 else f"[m{i}]"
                fc += f"{cur}[q{i}]{ov}:eof_action=pass{nxt}" + ("" if i == pieces - 1 else ";")
                cur = nxt
        else:
            fc = (f"[1:v]{pip}{','.join(chain)}[ov];"
                  + (f"[0:v]{base}null[base];[base]" if base else "[0:v]") + f"[ov]{ov}[out]")
        cmd += ["-filter_complex", fc, "-map", "[out]", "-map", f"0:a:{args.audio_stream}?"]
        if meta.get("duration"):
            # See the --image branch above: -t (exact, bounds only the main input) instead of
            # -shortest (would also stop at a preserved subtitle/data stream that ends earlier).
            cmd += ["-t", main_t]
        else:
            cmd += ["-shortest"]
    else:
        args.text = _wrap_to_frame(args, vw, safe_margins, vh)
        x, y = position_exprs(args.position, args.margin, text_mode=True, margins=safe_margins)
        # 1.15: the text goes in a FILE with expansion off, so `'` and `%` survive verbatim
        # (they used to be dropped by escape_drawtext) and no character can reach the graph parser.
        font_opt = (drawtext_fontfile(args.font_file) if args.font_file
                    else f"font='{escape_drawtext(args.font)}'")
        alpha = alpha_expr(args.opacity, start if start is not None else (0.0 if args.fade > 0 else None), end, args.fade)
        timing = ([f"alpha='{alpha}'"] if alpha != "1" else []) + ([f"enable='{enable}'"] if enable else [])
        box = ["box=1", f"boxcolor={args.box_color}", "boxborderw=12"] if args.box else []
        if is_multiline(args.text) and drawtext_draws_newline_glyph():
            # this release's drawtext draws the font's missing-glyph box at every line break and
            # counts it in text_w: one drawtext per line, placed where one block would put it
            drawing = per_line_drawtext(drawtext_clean(args.text).split("\n"), x, y, font_opt, args, box, timing)
        else:
            opts = [drawtext_text_opts(args.text), f"fontsize={args.font_size}", f"x={x}", f"y={y}",
                    f"borderw={args.border}", f"bordercolor={args.border_color}", font_opt,
                    f"fontcolor={args.font_color}"] + timing[:1] + box + timing[1:]
            drawing = "drawtext=" + ":".join(opts)
        # a font/border/box colour with chroma lands in the BT.709 the output is tagged with
        colours = [args.font_color] + ([args.border_color] if args.border else []) + ([args.box_color] if args.box else [])
        cmd += ["-vf", (square + "," if square else "") + drawn_chain(drawing, meta, colours), "-map", "0:v:0"]
        if meta.get("audio"):
            cmd += ["-map", f"0:a:{args.audio_stream}"]

    if square and "-filter_complex" in cmd:
        i = cmd.index("-filter_complex") + 1
        cmd[i] = f"[0:v]{square}[sq];" + cmd[i].replace("[0:v]", "[sq]")
    if alpha_codec:
        # the main picture keeps its alpha plane at 4:4:4, every layer is overlaid at 4:4:4 (overlay
        # composites the alpha when the main picture has one) and drawtext draws into the alpha too;
        # the line's pixel format ends the graph so nothing after it can drop the plane
        finish = finish_chain(alpha_codec, args.alpha_mode, meta)
        first = cmd.index("-i")
        cmd[first:first] = decoder_args_for(meta, args.input)
        if "-filter_complex" in cmd:
            i = cmd.index("-filter_complex") + 1
            cmd[i] = (f"[0:v]{source_format(meta)}[ka0];" + cmd[i].replace("[0:v]", "[ka0]").replace(":format=auto", ":format=yuv444")
                      + f";[out]{finish}[ka_v]")
            cmd[cmd.index("[out]")] = "[ka_v]"
        else:
            i = cmd.index("-vf") + 1
            cmd[i] = f"{source_format(meta)},{cmd[i]},{finish}"
        cmd += video_line(alpha_codec) + tag_args(meta) + cfr_args(meta)
        cmd += audio_line(alpha_codec) if meta.get("audio") else ["-an"]
        if STATE.hw:
            note(f"--hw: --alpha-codec {alpha_codec} stays on the CPU (no VideoToolbox encoder writes it with its alpha)")
    else:
        cmd += video_args(meta, args.crf, args.preset, convert_matrix=not args.video) + cfr_args(meta)
        cmd += kept_audio_args(meta, output, args.audio_stream) if meta.get("audio") else ["-an"]
    if cfr_filter(meta):
        # the conform of a VFR source is the fps filter (in a graph, on the main picture as it is
        # decoded): the encoder line's -fps_mode cfr alone let a frame run up to two frames late (#512)
        if "-filter_complex" in cmd:
            i = cmd.index("-filter_complex") + 1
            cmd[i] = cfr_at_input(cmd[i], meta)
        else:
            i = cmd.index("-vf") + 1
            cmd[i] = with_cfr(cmd[i], meta)
    dropped_streams = run_keeping_subtitles(cmd, output)
    if not STATE.dry_run:
        result = probe(output, role="output")
        info(f"wrote {output} ({fmt_secs(result['duration'])})")
    extra = {"dropped_non_av_streams": dropped_streams, **({"font_used": font_used} if args.text else {})}
    if not STATE.dry_run:
        # one instant: the position is fixed, so the box is the same wherever the layer is on
        # screen -- the end of its fade-in (halfway when the window is shorter), or its first
        # placed piece; a moving or keyed --video covers what its frame at that instant does
        s0 = start or 0.0
        at = placements[0][2] if args.video and placements else s0 + args.fade
        extra["placement"] = measure_placement(cmd, meta, result["video"], [min(at, (s0 + end) / 2) if end else at])
    # a layer adds coverage: with --keep-alpha the written alpha is at or above the main input's in
    # every frame; without it, an output that lost the main input's used alpha fails the `alpha` step
    alpha_report(args, alpha_codec, src_alpha, output, extra, composite=True)
    emit(output, **extra)
    return 0


if __name__ == "__main__":
    sys.exit(main())
