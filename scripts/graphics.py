#!/usr/bin/env python3
"""Motion-graphics templates rendered with drawbox/drawtext expressions —
no After Effects, no image assets, brand colours from brand.json.

Templates:
  lower-third   name + title bar sliding in from the left (--name, --title)
  title         centred title card with optional subtitle, fade in/out (--title, --subtitle)
  chapter       small chip in a corner (--title), e.g. "Part 2 — Setup"
  progress      thin progress bar along the bottom that fills over the clip (or --start/--end)
  countdown     big numbers counting down from --from to 0 (--start/--end define the window)
  bug           persistent text bug (--title) in a corner, e.g. "@handle" or "LIVE"
  sticker       rounded filled chip of --text that pops in at --position (the social sticker)
  hook          full-width opening title card (--title) for --duration seconds with a thin
                progress bar along the top -- the TikTok/Shorts opener
  meme          white upper-case --top / --bottom lines with a heavy black outline

Examples:
  python3 graphics.py talk.mp4 --template lower-third --name "Ada Lovelace" --title "Analyst" --start 2 --end 8
  python3 graphics.py talk.mp4 --template title --title "Episode 12" --subtitle "The math of video" --start 0 --end 4
  python3 graphics.py talk.mp4 --template progress --brand brand.json
  python3 graphics.py intro.mp4 --template countdown --from 5 --start 1 --end 6
  python3 graphics.py talk.mp4 --template lower-third --name "김민준" --title "감독" --lang ko
  python3 graphics.py clip.mp4 --template chapter --title "Part 2 — Setup" --position top-left --start 0 --end 5
  python3 graphics.py reel.mp4 --template sticker --text "NEW" --position top-right --platform tiktok
  python3 graphics.py reel.mp4 --template hook --title "How I cut this in one command" --duration 3
  python3 graphics.py clip.mp4 --template meme --top "when the render" --bottom "finally finishes"
  python3 background.py --transparent --duration 4 --width 1920 --height 1080 -o canvas.mov
  python3 graphics.py canvas.mov --template lower-third --name "Ada Lovelace" --keep-alpha -o lower_third.mov
"""
import argparse
import os
import re
import sys
from typing import List, Optional, Tuple

from _platforms import PLATFORMS, PLATFORM_CHOICES, safe_margins_px, resolve as resolve_platform
from _common.emoji import emoji_missing_asset_note, emoji_mono_on_colour_note
from _common.drawtext import shaping_refusal
from _common import (guard_sidecar, refuse_output_is_input, refuse_unread, refuse_bad_lang, require_filter, add_common, brand_caption_style, script_font_for_text, apply_common, cfr_args, cfr_at_input, with_cfr,
                     color_hex, default_output, die, draws_chroma, drawn_chain, emit, escape_drawtext, escape_filter_path,
                     ffmpeg_base, info, layer_base_chain, load_brand, overlay_format, probe, rgb_chain_to_bt709, run_keeping_subtitles, video_args,
                     drawtext_boxborderw, drawtext_center_align, X264_PRESETS, time_arg, fmt_secs, STATE, drawtext_text_opts,
                     LANGUAGE_NAMES, needs_shaping, detect_script, BIDI_SCRIPTS, font_family_of_file, font_family_for_script, has_emoji,
                     emoji_clusters, emoji_codepoint_name, char_script, emoji_filter_chain, emoji_asset_for, emoji_support, resolve_emoji_assets,
                     EMOJI_ASSET_HINT, text_width_em, wrap_text, WRAP_MODES,
                     SAFE_WIDTH_FRACTION, drawtext_draws_newline_glyph, is_multiline, _DRAWTEXT_PENDING)
from _common.emit import note, warn
from _common.placement import measure_placement
from _common.alpha import (add_alpha_args, audio_line, check_alpha_args, decoder_args_for, default_ext, finish_chain,
                           report as alpha_report, source_alpha, source_format, tag_args, video_line)
from _common.fonts import font_choice, record_font_choice, require_font_file
from _common.probe import display_size, square_pixels, square_pixels_note
from _ass_overlay import text_overlay_ass, EMOJI_SENTINEL
from _common import drawtext_fontfile  # noqa: E402
from _common.decision import kept_audio_args, window_expr, windowed_overlay_x  # noqa: E402
from _common.emit import input_length  # noqa: E402

# where the template's text chain goes in a filter_complex it builds (graphics.main fills it in)
TEXT = "@TEXT@"
BOX = "@BOX@"  # a box's place in the filter chain, followed by its index (graphics.main fill_box)
TEMPLATES = ["lower-third", "title", "chapter", "progress", "countdown", "bug", "sticker", "hook", "meme"]
# --dry-run on an input that does not exist yet, with no --end: how long after --start the planned
# graphic ends (its length is unknown; the plan says so in a note)
PENDING_PLACEHOLDER_SECONDS = 10.0


def ff_color(hex_rgb: str, alpha: float = 1.0) -> str:
    return f"0x{color_hex(hex_rgb)}@{alpha:g}"


def font_opts(brand: dict, font: Optional[str], font_file: Optional[str], script_file: Optional[str] = None,
              script_family: Optional[str] = None, renderer: str = "drawtext") -> "Tuple[str, dict]":
    """(the drawtext font option, the choice behind it -- the result's `font_used`): the caller's
    file, a font picked by the script of the text itself (1.12), the asked family resolved to a
    file, or the family by name when nothing resolves."""
    choice = font_choice(font or brand.get("font", "DejaVu Sans"), font_file=font_file or brand.get("font_file"),
                         script_file=script_file, script_family=script_family, renderer=renderer)
    if choice["file"]:
        return drawtext_fontfile(choice['file']), choice
    return f"font='{escape_drawtext(font or brand.get('font', 'DejaVu Sans'))}'", choice


def main(force_route: Optional[str] = None) -> int:
    """`force_route` is the second pass of an auto run whose drawtext labels came out multi-line on a
    build that draws a box at every line break (see the check after the templates)."""
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("input")
    ap.add_argument("-o", "--output", help="output file (default: <name>_gfx.<ext>)")
    ap.add_argument("--audio-stream", type=int, default=0,
                     help="which audio stream of the input to keep, 0-based in file order (probe.py lists them under "
                          "audio_streams) -- matters on a multi-track input (dubbed languages, M&E stems); default 0, "
                          "the first track, same as leaving it unset always did")
    ap.add_argument("--template", choices=TEMPLATES, required=True, help="graphic to draw: " + ", ".join(TEMPLATES))
    ap.add_argument("--brand", help="brand.json for colours, font, safe margin")
    ap.add_argument("--name", help="lower-third: name line")
    ap.add_argument("--title", help="title / chapter / bug / hook text, or lower-third second line")
    ap.add_argument("--text", help="sticker: the chip's text")
    ap.add_argument("--top", help="meme: upper line")
    ap.add_argument("--bottom", help="meme: lower line")
    ap.add_argument("--duration", type=float, default=3.0, help="hook: seconds the opening card stays up (default 3)")
    ap.add_argument("--subtitle", help="title: smaller second line")
    ap.add_argument("--from", dest="count_from", type=int, default=5, help="countdown start number, 0..600 (default 5)")
    ap.add_argument("--start", help="show from (default 0)")
    ap.add_argument("--end", help="hide after (default end of clip)")
    ap.add_argument("--position", choices=["top-left", "top-right", "bottom-left", "bottom-right"], default=None, help="corner for chapter/bug/sticker (default bottom-left / top-right / top-right)")
    ap.add_argument("--margin", type=int, default=None, help="distance from the frame edge in px (default: brand safe_margin, or the --platform safe zone)")
    ap.add_argument("--platform", choices=PLATFORM_CHOICES, default=None,
                    help="keep the graphic out of this destination's UI: margins become the platform's safe zone "
                         "(TikTok's description bar and like column, the Reels/Shorts chrome). An explicit --margin wins")
    ap.add_argument("--primary", help="override brand primary colour RRGGBB")
    ap.add_argument("--text-color", help="override text colour RRGGBB")
    ap.add_argument("--font", help="font family (fontconfig name; default DejaVu Sans, or the --brand file's font)")
    ap.add_argument("--font-file", help="explicit .ttf/.otf/.ttc path (use this for CJK fonts)")
    ap.add_argument("--lang", help="language code of the text (e.g. ja, zh, ko): the hint that says whether Han-only "
                                   "text is Chinese, Japanese or Korean when a font is picked by script")
    ap.add_argument("--scale", type=float, default=1.0, help="size multiplier (default 1)")
    ap.add_argument("--wrap", choices=list(WRAP_MODES), default="phrase",
                    help="how a label too wide for the frame is broken into lines: 'phrase' (default, 1.16) never "
                         "breaks inside a word or a hyphen's wrong side, never leaves a lone digit, kana or "
                         "punctuation on its own line, prefers Japanese sentence ends and particles, and never ends "
                         "a line on an article or preposition; 'measured' is 1.15's width-only wrap. A label that "
                         "already fits one line is untouched either way")
    ap.add_argument("--text-render", choices=["auto", "ass", "drawtext"], default="auto",
                    help="which renderer draws the template's text: 'auto' (default) uses libass for "
                         "scripts drawtext cannot shape (Devanagari, Bengali, Tamil, Thai, Lao ...) and for "
                         "emoji overlays, and for multi-line text on FFmpeg 8.0, 8.0.1 and 8.1.0 (their drawtext draws "
                         "a box at each line break), and drawtext for everything else -- Latin/CJK/Arabic frames are "
                         "pixel-identical to 1.14 (the drawtext command itself changed: the label is "
                         "passed as textfile=, not text=); 'ass' always uses libass; 'drawtext' forces the old renderer and is "
                         "refused for a script it cannot shape")
    ap.add_argument("--write-ass", metavar="PATH",
                    help="where to save the generated ASS when the libass route is used (default: <output stem>_gfx.ass)")
    emo = ap.add_argument_group("emoji (1.15)")
    emo.add_argument("--emoji", choices=["auto", "color", "png", "mono", "none"], default="auto",
                     help="how emoji in the template text are drawn (see caption.py --emoji)")
    emo.add_argument("--emoji-assets", metavar="DIR",
                     help="directory of emoji PNGs named by code point (1f389.png); nothing is ever downloaded")
    emo.add_argument("--emoji-scale", type=float, default=1.0,
                     help="emoji box as a multiple of the line's font size, > 0 (default 1.0)")
    emo.add_argument("--emoji-max", type=int, default=60, help="most emoji overlays one run may build (default 60)")
    ap.set_defaults(crf=18)  # --quality's default (the --crf alias was removed in 2.0)
    ap.add_argument("--preset", default="medium", choices=X264_PRESETS, help="x264 preset")
    add_alpha_args(ap)
    add_common(ap)
    args = ap.parse_args()
    apply_common(args)
    on = lambda *names: (args.template in names, "with --template " + " or ".join(names))
    refuse_unread(ap, args, [(d, *on(*names)) for d, names in (
        ("name", ("lower-third",)), ("title", ("lower-third", "title", "chapter", "bug", "hook")), ("subtitle", ("title",)),
        ("text", ("sticker",)), ("top", ("meme",)), ("bottom", ("meme",)), ("duration", ("hook",)), ("count_from", ("countdown",)),
        ("position", ("chapter", "bug", "sticker")))])
    # A176: --from -1 divided by zero (a traceback, no JSON); --from -3 built an empty filter
    # graph and --scale 0 or below a 0-px or negative box, both refused by ffmpeg (kind ffmpeg)
    if args.scale <= 0:
        die(f"--scale must be more than 0 (a size multiplier; 1 is the template's own size), got {args.scale:g}")
    # 2.2.6: whitespace-only text is no text -- stripped before the "needs --title" checks, which
    # used to pass on "  " and burn an empty bar
    for _attr in ("name", "title", "subtitle", "text", "top", "bottom"):
        _v = getattr(args, _attr, None)
        if isinstance(_v, str):
            # one line-break form for every route: libass draws a bare CR as nothing, drawtext
            # ignores one trailing newline, and lines_of() counts the rest -- so the layout and the
            # drawn lines agree only if the text is normalised here, once
            _v = _v.replace("\r\n", "\n").replace("\r", "\n").rstrip("\n")
            setattr(args, _attr, _v if _v.strip() else None)

    args.platform = resolve_platform(args.platform)
    if args.platform and not PLATFORMS[args.platform].get("frame"):
        info(f"--platform {args.platform}: this destination has no frame and no app chrome; margins unchanged")
        args.platform = None
    brand = load_brand(args.brand)
    primary = color_hex(args.primary or brand["colors"]["primary"])
    text_c = color_hex(args.text_color or brand["colors"]["text"])
    bg = color_hex(brand["colors"].get("background", "101418"))
    margin = int(brand.get("safe_margin", 48))
    style = brand_caption_style(brand)  # styles.caption is shared with caption.py
    if args.brand and style.get("font") and not args.font:
        args.font = style["font"]
    if args.brand and style.get("color") and not args.text_color:
        text_c = color_hex(style["color"])
    args.lang = args.lang or (brand.get("lang") if args.brand else None)
    refuse_bad_lang(args.lang, "--lang")
    # checked where text is drawn with it: the progress template draws a bar only (review of #532)
    if args.template != "progress" and (args.font_file or brand.get("font_file")):
        require_font_file(args.font_file or brand["font_file"], "--font-file" if args.font_file else "the --brand file's font_file")
    # a font that covers the text before drawtext renders boxes instead of glyphs (1.12)
    _script, script_file, _family = script_font_for_text(
        " ".join(t for t in (args.name, args.title, args.subtitle, args.text, args.top, args.bottom) if t),
        lang=args.lang, font=args.font, font_explicit=bool(args.font), font_file=args.font_file or brand.get("font_file"))
    fo, font_used = font_opts(brand, args.font, args.font_file, script_file, _family)

    meta = probe(args.input)
    if not meta.get("video"):
        die("input has no video stream")
    # --keep-alpha: drawn on the source's alpha (a transparent canvas from background.py
    # --transparent, or any alpha clip), written in an alpha line with the source's tags kept
    alpha_codec = check_alpha_args(args, args.output)
    src_alpha = source_alpha(args, meta, args.input)
    audio_streams = meta.get("audio_streams") or []
    if audio_streams and not (0 <= args.audio_stream < len(audio_streams)):
        die(f"--audio-stream {args.audio_stream}: input has {len(audio_streams)} audio stream(s), 0..{len(audio_streams) - 1}")
    if args.audio_stream and not audio_streams:
        die("--audio-stream needs an input with audio streams")
    # the displayed frame: rotation applied, non-square pixels squared (square_pixels(), #411)
    W, H = display_size(meta["video"])
    square = square_pixels(meta["video"])
    if square:
        note(square_pixels_note(meta["video"]))
    dur = meta.get("duration") or 0.0
    # Per-edge margins. Without --margin/--platform every edge is the brand safe margin, exactly
    # as before; --margin sets all four; --platform takes each edge from the destination's safe
    # zone (scripts/_platforms.py), which is what keeps a sticker off TikTok's like column.
    m_top = m_bottom = m_left = m_right = margin
    if args.margin is not None:
        if args.margin < 0:
            die(f"--margin must be >= 0, got {args.margin}")
        m_top = m_bottom = m_left = m_right = margin = args.margin
    elif args.platform:
        px = safe_margins_px(args.platform, W, H)
        m_top, m_bottom, m_left, m_right = px["top"], px["bottom"], px["left"], px["right"]
        margin = m_left
        info(f"--platform {args.platform}: safe margins top {m_top} / bottom {m_bottom} / left {m_left} / right {m_right} px")
    fps = meta["video"].get("fps")
    s = time_arg(args.start, "--start", fps) if args.start else 0.0
    if args.end:
        e = time_arg(args.end, "--end", fps)
    elif meta.get("dry_run"):
        # #466 A202: an input an earlier --dry-run stage would write is probe()'s stub, whose
        # length is unknown, not 0 s: planning to "the clip's end" refused with "--end must be
        # after --start". The plan ends the graphic at a stated placeholder instead
        e = s + PENDING_PLACEHOLDER_SECONDS
        note(f"{args.input} does not exist yet, so its length is unknown: the planned graphic ends at a placeholder "
             f"{e:g} s; a real run ends it at the clip's end (or pass --end)")
    else:
        e = input_length(meta)  # no --end is the clip's end (#491)
    # the picture's own length first: sound that runs on keeps the container open past the last frame
    picture_len = meta["video"].get("duration") or dur
    if picture_len and s >= picture_len:
        # A172: a graphic that starts after the picture ends draws nothing (verified: true before)
        die(f"--start {s:g} is at or after the end of the video ({picture_len:.3f} s): nothing would be drawn",
            hint="give a --start inside the clip")
    if e <= s:
        die("--end must be after --start")
    # the window's bounds sit half a frame from the frames they select (window_expr): `{:.3f}`
    # put the frame at 1.234567 s of a 30000/1001 picture after a --start of "1.235"
    en = f"enable='{window_expr(s, e, meta)}'"
    base = min(W, H) * args.scale  # scale everything from the short side
    filters: List[str] = []
    rate = f"{meta['video'].get('fps') or 30:g}"
    # A drawn colour lands in the BT.709 the output is tagged with. When a template's box has
    # chroma, its boxes are colour sources made in RGB and converted (rgb_chain_to_bt709), overlaid
    # under the text, in order: drawbox turns its colour into YUV with BT.601 on every FFmpeg (and
    # blends 4:2:0 chroma four times over, so a translucent box was nearly opaque in colour). A
    # template whose boxes are all grey keeps its drawboxes, which are the same under every matrix.
    # The text (drawtext, libass) goes through drawn_chain() at the end.
    boxes: List[tuple] = []  # (colour, alpha, drawbox geometry, x, y, w, h, enable, x_expr), in order
    layers: List[tuple] = []  # (colour source chain, overlay position and enable), under the text
    converted: List[str] = []  # the colour sources layer_src() converted

    def fill_box(colour: str, alpha: float, drawbox_geo: str, x: int, y: int, w: int, h: int, enable: str,
                 x_expr: Optional[str] = None) -> None:
        """A filled box: a drawbox (`drawbox_geo`) at its place in the filter chain, or a colour layer
        of w x h at x, y (or at the per-frame `x_expr`) -- decided for all of a template's boxes."""
        filters.append(f"{BOX}{len(boxes)}")
        boxes.append((colour, alpha, drawbox_geo, x, y, w, h, enable, x_expr))

    def layer_at(x, y, enable: str) -> str:
        """An overlay's `x=...:y=...` for a layer shown inside `enable`'s window: the window is in
        the layer's position, which is evaluated on the picture's frames, where overlay's own
        enable is evaluated on the layer's frames too (windowed_overlay_x)."""
        return f"x={windowed_overlay_x(str(x).strip(chr(39)), enable[len('enable='):].strip(chr(39)))}:y={y}"

    def layer_src(colour: str, alpha: float, w: int, h: int, left: int = 0, top: int = 0) -> str:
        """A colour source to overlay (a box, the lower-third bar, the progress fill), converted when it
        has chroma. overlay places a 4:2:0 picture on even rows and columns only: a box that starts on
        an odd one is placed one earlier with a transparent first column/row (`left`, `top`), so it
        covers the rows and columns the drawbox did."""
        conv = rgb_chain_to_bt709(meta) if (alpha_codec or draws_chroma([colour], meta)) else ""
        if conv:
            converted.append(colour)
        edge = f",pad={w + left}:{h + top}:{left}:{top}:color=black@0" if left or top else ""
        return (f"color=c=0x{colour}" + (f"@{alpha:g}" if alpha < 1 else "") + f":s={w}x{h}:r={rate},format=rgba"
                + edge + conv)
    # Every template fades its text in and out over 0.3 s, cut to half the window when the window
    # is shorter than the two together (#539): with a fixed 0.3 s a window under 0.3 s never
    # reached its fade-out and vanished part way up, and one between 0.3 and 0.6 s jumped down in
    # brightness where the fade-out took over, on drawtext and on the ASS route (\fad) alike. The
    # emoji PNGs ride the same envelope (emoji_overlays below), as overlay.py cuts its fade-out.
    fade_s = min(0.3, (e - s) / 2.0)
    fade_ms = (round(fade_s * 1000), round(fade_s * 1000))
    # Held in 0..1 for every t: the window selects frames by their own times, half a frame either
    # side, so a frame a hair before --start (1.234567 s for "1.235" at 30000/1001) gave a
    # negative alpha. FFmpeg 6.1.1 draws nothing for it; FFmpeg 9.0.2 drew the window's first
    # frame far brighter than any other in #554's CI (drawtext only, one window; the cause was not
    # established there, and no FFmpeg 9 was run here)
    fade_a = (f"max(0,min(1,if(lt(t,{s:.3f}+{fade_s:g}),(t-{s:.3f})/{fade_s:g},"
              f"if(gt(t,{e:.3f}-{fade_s:g}),({e:.3f}-t)/{fade_s:g},1))))")

    # --- which renderer draws the text (1.15) --------------------------------------------------
    # drawtext does bidi and Arabic joining on a fribidi build, but it never reorders or
    # re-clusters (no harfbuzz), so Indic matras and Thai/Lao mark stacking come out wrong on
    # every build. Those scripts -- and any run that has to reserve a gap for an emoji PNG -- go
    # through libass instead; everything else keeps the exact drawtext graph 1.14 produced.
    all_text = " ".join(t for t in (args.name, args.title, args.subtitle, args.text, args.top, args.bottom) if t)
    shaping = needs_shaping(_script)
    emoji_assets = resolve_emoji_assets(args.emoji_assets, None, brand if args.brand else None)
    emoji_mode = None
    emoji_overlays: List[dict] = []
    if has_emoji(all_text):
        _ff = args.font_file or brand.get("font_file")
        support = emoji_support(emoji_assets, probe=True, fonts_dir=os.path.dirname(os.path.abspath(_ff)) if _ff else None)
        emoji_mode = support["mode"] if args.emoji == "auto" else args.emoji
        if args.emoji == "color" and not support["libass_color"]:
            die("--emoji color: this ffmpeg renders emoji monochrome through libass "
                f"({support['detail']}) -- pass --emoji-assets DIR for colour, or --emoji mono", kind="input")
        if args.emoji == "png" and not emoji_assets:
            die("--emoji png: no emoji assets directory resolved -- " + EMOJI_ASSET_HINT, kind="input")
        if args.emoji == "mono" and support.get("libass_glyph") is False:
            die("--emoji mono: this ffmpeg draws no emoji glyph through libass "
                f"({support['detail']}), so they would come out as empty boxes -- pass --emoji-assets DIR "
                "for colour, or --emoji none", kind="input")
    if args.text_render == "drawtext" and shaping:
        die(f"{LANGUAGE_NAMES.get(_script, _script)} text {shaping_refusal(_script)}: drop "
            "--text-render drawtext to render it through libass, or draw it with caption.py",
            kind="input")
    route = "ass" if (args.text_render == "ass" or
                      (args.text_render == "auto" and (shaping or emoji_mode == "png"))) else "drawtext"
    if force_route:
        route = force_route
    # drawtext loads exactly ONE font file and has no fallback chain, so "whatever glyph the text
    # font has" for an emoji is an empty box on DejaVu Sans and on every script font: reporting
    # mode "mono" from the drawtext route is a claim the frame does not keep. libass DOES have a
    # fallback chain, so an auto run routes there instead; a run that pinned --text-render
    # drawtext degrades to "none" (strip) and says so rather than drawing tofu.
    # "color" as much as "mono" (#403): an auto run on a build whose libass draws colour reported
    # mode color from the drawtext route, which drew the empty box.
    emoji_count = len(emoji_clusters(all_text))
    emoji_names = sorted({emoji_codepoint_name(cl) for _i, cl in emoji_clusters(all_text)})
    not_drawn = None
    mono_in_colour = emoji_mode == "mono" and args.emoji == "mono" and bool(support.get("libass_color"))
    if mono_in_colour:
        emoji_mode = "color"
    if emoji_mode in ("mono", "color") and route == "drawtext":
        if args.text_render == "auto":
            route = "ass"
        else:
            emoji_mode = "none"
            not_drawn = "--text-render drawtext has no font fallback chain, so each would be an empty box (--text-render auto draws them through libass)"
    elif emoji_mode == "none" and args.emoji == "auto":
        not_drawn = ("libass draws no emoji glyph on this build (an empty box at best)"
                     if support.get("libass_glyph") is False else "no face here draws them")
    if mono_in_colour and emoji_mode == "color":
        # said once the route is final: a pinned drawtext route strips them instead (mode none)
        warn(emoji_mono_on_colour_note(support), "emoji_mono_drawn_in_colour")
    if emoji_mode == "mono":
        warn("emoji rendered monochrome (no colour path on this ffmpeg; "
             "--emoji-assets DIR for colour). " + support["detail"], "emoji_monochrome")
    if emoji_mode == "none":
        if not "".join(ch for ch in all_text if char_script(ch) != "emoji").strip():
            die("the template's text is nothing but emoji and this machine can draw none of them "
                "(no glyph, no --emoji-assets DIR): that frame would be blank, which is not a "
                "delivery -- " + EMOJI_ASSET_HINT, kind="input")

        def _strip_emoji(text):
            if not text:
                return text
            for _i, cl in emoji_clusters(text):
                text = text.replace(cl, "")
            return re.sub(r"[ \t]{2,}", " ", text).strip()

        for _attr in ("name", "title", "subtitle", "text", "top", "bottom"):
            setattr(args, _attr, _strip_emoji(getattr(args, _attr, None)))
        all_text = " ".join(t for t in (args.name, args.title, args.subtitle, args.text,
                                        args.top, args.bottom) if t)
        if not_drawn:
            # an auto or rerouted run did not get --emoji none: it says what it left out and why,
            # as caption.py does (emoji_not_drawn), and counts what it left out
            warn(f"emoji: {emoji_count} left out of the drawn text: {not_drawn} -- pass --emoji-assets DIR to draw them as PNGs",
                 "emoji_not_drawn", count=emoji_count, reason=support.get("detail"))
        else:
            info("emoji: stripped from the drawn text (--emoji none)")
    elements: List[dict] = []

    def ass_font_family() -> "Optional[str]":
        explicit = args.font_file or brand.get("font_file")
        if explicit:
            return font_family_of_file(explicit) or args.font or brand.get("font")
        if script_file:
            return _family or font_family_of_file(script_file) or font_family_for_script(_script)
        return args.font or brand.get("font", "DejaVu Sans")

    def ass_fonts_dir() -> "Optional[str]":
        explicit = args.font_file or brand.get("font_file")
        if explicit:
            return os.path.dirname(os.path.abspath(explicit))
        if script_file:
            return os.path.dirname(os.path.abspath(script_file))
        return None

    def chip_frac(left, right, pad):
        """The fraction of the frame a boxed label may use: the span between the margins, less
        drawtext's own box padding on each side."""
        usable = W - left - right - 2 * pad
        return max(0.1, min(SAFE_WIDTH_FRACTION, usable / float(W))) if W else SAFE_WIDTH_FRACTION

    sliced_atoms: List[int] = []

    def wrapped(text, size_px, frac=SAFE_WIDTH_FRACTION):
        """A label broken to the frame's safe width (1.16).

        drawtext and libass both render a literal newline as a line break, and every template
        below already passes its label through one of them -- so wrapping is a matter of putting
        the breaks in, at the same measured width and by the same four phrase rules caption.py
        uses. A label that already fits comes back unchanged, which is why this is additive: the
        only text it touches is text that used to run off the edge of the frame.

        `slice_overlong=True` matches caption.py's burn path (1.18.4): a single atom that is
        still wider than the column even alone -- a long hashtag/URL/name with no break point --
        is hard-sliced at the column's edge (preferring an existing hyphen) rather than left to
        render past the frame. An atom that already fits is never touched, so a fitting Thai
        phrase or katakana run comes through exactly as before.
        """
        text = str(text or "")
        if not text or not size_px:
            return text
        max_em = (W * frac) / float(size_px)
        if max_em <= 0:
            return text
        out = []
        for para in text.split("\n"):
            out.extend(wrap_text(para, max_em, mode=args.wrap, lang=args.lang,
                                  slice_overlong=True, sliced=sliced_atoms) if para.strip() else [para])
        return "\n".join(out)

    def lines_of(text):
        """How many lines drawtext and libass draw for `text` (a trailing newline is not one)."""
        return max(1, len(str(text or "").replace("\r\n", "\n").replace("\r", "\n").rstrip("\n").split("\n")))

    def block_h(text, size_px):
        """The height the layouts below give a label: `size_px` for the first line, as they always
        have, and a line pitch of 1.2 x the size for each further one."""
        return size_px + (lines_of(text) - 1) * int(size_px * 1.2)

    def add_text(text, drawtext, *, target=None, **el):
        """One line of template text: a drawtext filter on the old route, an ASS element on the
        new one. The geometry is computed identically either way."""
        if route != "ass":
            (filters if target is None else target).append(drawtext)
            return
        el["text"] = text
        elements.append(el)

    fc: List[str] = []  # filter_complex chains (used by templates that need animated boxes)
    if 0 < min(W, H) < 64:  # 0x0 is a dry-run probe of an intermediate that does not exist yet
        die(f"the frame is {W}x{H}; the templates are sized from it and need at least 64 px on the short side")
    if args.template == "lower-third":
        if not args.name:
            die("lower-third needs --name")
        h1 = int(base * 0.055)
        h2 = int(base * 0.038)
        pad = int(base * 0.02)
        tx_pad = int(base * 0.035)
        # both lines wrap to the room between the side margins, less the text's own inset, and
        # the bar widens (up to that room) to the widest line: through 3.1.3 the bar was a fixed
        # 62 % of the short side and a long name ran past it and off the frame (#411)
        room = W - m_left - m_right
        lt_frac = max(0.1, min(1.0, (room - 2 * tx_pad) / float(W))) if W else SAFE_WIDTH_FRACTION
        lt_name = wrapped(args.name, h1, lt_frac)
        lt_title = wrapped(args.title, h2, lt_frac) if args.title else args.title
        widest = max([text_width_em(ln) * h1 for ln in lt_name.split("\n")]
                     + [text_width_em(ln) * h2 for ln in (lt_title or "").split("\n")])
        name_h = block_h(lt_name, h1)
        bar_h = name_h + (block_h(lt_title, h2) + pad if lt_title else 0) + pad * 2
        # the 62 % floor never takes the bar past the right margin (#416 review: at a large --scale
        # it did)
        bar_w = max(1, min(room, max(int(base * 0.62), int(widest + 0.999) + 2 * tx_pad)))
        y0 = H - m_bottom - bar_h
        # slide in from the left over 0.4 s, slide out over 0.3 s (overlay evaluates x per frame);
        # a window shorter than the two together shares itself between them 4:3, so the bar still
        # ends off the frame and does not jump where the slide-out takes over (#539)
        in_s, out_s = min(0.4, (e - s) * 4 / 7), min(0.3, (e - s) * 3 / 7)
        if in_s + out_s >= e - s:
            # the two meet at one instant, which the ASS route writes in centiseconds: put it on
            # one for both routes, or the text's slide-out started up to 5 ms before the bar's
            # and sat ahead of it for the whole exit (11 px at 640 px wide, 60 fps; #554 review)
            meet = round((s + in_s) * 100) / 100
            if s < meet < e:
                in_s, out_s = meet - s, e - meet
        x_expr = (f"if(lt(t,{s:.3f}+{in_s:g}),-{bar_w}+({bar_w}+{m_left})*((t-{s:.3f})/{in_s:g}),"
                  f"if(gt(t,{e:.3f}-{out_s:g}),{m_left}-({bar_w}+{m_left})*(1-({e:.3f}-t)/{out_s:g}),{m_left}))")
        fc.append(f"{layer_src(bg, 0.85, bar_w, bar_h)}[bar]")
        fc.append(f"{layer_src(primary, 1.0, int(base * 0.012), bar_h)}[acc]")
        fc.append(f"[0:v][bar]overlay={layer_at(x_expr, y0, en)}:eof_action=pass[v1]")
        fc.append(f"[v1][acc]overlay={layer_at(x_expr, y0, en)}:eof_action=pass[v2]")
        tx = f"({x_expr})+{tx_pad}"
        x_rest, x_off = m_left + tx_pad, -bar_w + tx_pad
        draws = []
        for text, fs, colour, ty in ((lt_name, h1, text_c, y0 + pad),
                                     (lt_title, h2, primary, y0 + pad + name_h + pad // 2)):
            if not text:
                continue
            draws.append(f"drawtext={drawtext_text_opts(text)}:{fo}:fontsize={fs}:"
                         f"fontcolor={ff_color(colour)}:x='{tx}':y={ty}:{en}")
            if route == "ass":
                # the same three phases the bar itself slides through, as \move Dialogues
                elements.append(dict(text=text, size=fs, color=colour, font=ass_font_family(),
                                     align=7, x=x_rest, y=ty, outline=max(1.0, fs / 16.0),
                                     outline_color="000000", start=s, end=s + in_s,
                                     move=(x_off, ty, x_rest, ty, 0, round(in_s * 1000)), x_expr=tx))
                if e - out_s > s + in_s:
                    # no rest phase in a window the two slides fill: a line of no length drew
                    # nothing, but its emoji PNG, which has no fade, showed for the one frame at
                    # that instant between the other two phases' faded ones (#554 review)
                    elements.append(dict(text=text, size=fs, color=colour, font=ass_font_family(),
                                         align=7, x=x_rest, y=ty, outline=max(1.0, fs / 16.0),
                                         outline_color="000000", start=s + in_s, end=e - out_s,
                                         x_expr=tx))
                elements.append(dict(text=text, size=fs, color=colour, font=ass_font_family(),
                                     align=7, x=x_rest, y=ty, outline=max(1.0, fs / 16.0),
                                     outline_color="000000", start=e - out_s, end=e,
                                     move=(x_rest, ty, x_off, ty, 0, round(out_s * 1000)), x_expr=tx))
        fc.append(f"[v2]{TEXT}[vout]" if route != "ass" else "[v2]null[vout]")
        if route != "ass":
            filters.extend(draws)  # the text chain, which drawn_chain() places at TEXT

    elif args.template == "title":
        if not args.title:
            die("title needs --title")
        h1 = int(base * 0.11)
        h2 = int(base * 0.045)
        # the title and the subtitle wrap to the frame's safe width (#411: they never did)
        title_t = wrapped(args.title, h1)
        sub_t = wrapped(args.subtitle, h2) if args.subtitle else args.subtitle
        fill_box(bg, 0.55, "x=0:y=0:w=iw:h=ih", 0, 0, W, H, en)
        # the title is centred as a block, so the bar and the subtitle sit below its last line:
        # `title_h` is the block's height, as the one-line layout has always taken h1; a further
        # subtitle line hangs below the first, whose position the one-line layout fixes
        title_h = block_h(title_t, h1)
        sub_y = title_h // 2 + int(base * 0.03)
        sub_extra = block_h(sub_t, h2) - h2 if sub_t else 0
        tall = title_h + (sub_y - title_h // 2 + block_h(sub_t, h2) if sub_t else 0)
        if tall > H:
            # the wrap measures width only; a centred block taller than the frame loses its first
            # and last lines off the edges (#416 review)
            note(f"the wrapped title{' and subtitle' if sub_t else ''} are about {tall} px tall, taller than the "
                 f"{H} px frame: the lines past its edges are not drawn -- shorten the text or lower --scale")
        add_text(title_t,
                 f"drawtext={drawtext_text_opts(title_t)}:{fo}:fontsize={h1}:fontcolor={ff_color(text_c)}{drawtext_center_align()}:x=(w-text_w)/2:y=(h-text_h)/2-{h2 if sub_t else 0}:alpha='{fade_a}':{en}",
                 size=h1, color=text_c, font=ass_font_family(), align=5, x=W / 2,
                 y=H / 2 - (h2 if sub_t else 0), outline=max(1.0, h1 / 20.0),
                 outline_color="000000", start=s, end=e, fade=fade_ms)
        acc_w, acc_h = int(base * 0.12), max(2, int(base * 0.006))
        fill_box(primary, 1.0, f"x=(iw-{acc_w})/2:y=(ih)/2+{title_h // 2}:w={acc_w}:h={acc_h}",
                 (W - acc_w) // 2, H // 2 + title_h // 2, acc_w, acc_h, en)
        if sub_t:
            add_text(sub_t,
                     f"drawtext={drawtext_text_opts(sub_t)}:{fo}:fontsize={h2}:fontcolor={ff_color(primary)}{drawtext_center_align()}:x=(w-text_w)/2:y=(h-text_h)/2+{sub_y + sub_extra // 2}:alpha='{fade_a}':{en}",
                     size=h2, color=primary, font=ass_font_family(), align=5, x=W / 2,
                     y=H / 2 + sub_y + sub_extra // 2, outline=max(1.0, h2 / 20.0),
                     outline_color="000000", start=s, end=e, fade=fade_ms)

    elif args.template in ("chapter", "bug"):
        if not args.title:
            die(f"{args.template} needs --title")
        pos = args.position or ("bottom-left" if args.template == "chapter" else "top-right")
        fs = int(base * (0.04 if args.template == "chapter" else 0.032))
        padx, pady = int(fs * 0.6), int(fs * 0.35)
        # the chip wraps to the room between the side margins, as the sticker's does (#411)
        chip_t = wrapped(args.title, fs, chip_frac(m_left, m_right, padx))
        xe = f"{m_left}" if "left" in pos else f"w-text_w-{m_right}"
        ye = f"{m_top}" if "top" in pos else f"h-text_h-{m_bottom}"
        box_color = ff_color(primary if args.template == "chapter" else bg, 0.9 if args.template == "chapter" else 0.7)
        txt_color = ff_color(bg if args.template == "chapter" else text_c)
        box_hex = primary if args.template == "chapter" else bg
        txt_hex = bg if args.template == "chapter" else text_c
        align = (7 if "left" in pos else 9) if "top" in pos else (1 if "left" in pos else 3)
        add_text(chip_t,
                 f"drawtext={drawtext_text_opts(chip_t)}:{fo}:fontsize={fs}:fontcolor={txt_color}:x={xe}:y={ye}:box=1:boxcolor={box_color}:boxborderw={drawtext_boxborderw(pady, padx)}:alpha='{fade_a}':{en}",
                 size=fs, color=txt_hex, font=ass_font_family(), align=align,
                 x=(m_left if "left" in pos else W - m_right),
                 y=(m_top if "top" in pos else H - m_bottom),
                 box=True, box_color=box_hex, box_alpha=(0x19 if args.template == "chapter" else 0x4C),
                 outline=float(pady), outline_color=box_hex, start=s, end=e, fade=fade_ms)

    elif args.template == "progress":
        h = max(3, int(base * 0.008))
        fps = meta['video'].get('fps') or 30
        fc.append(f"{layer_src(primary, 1.0, W, h)}[pb]")
        if draws_chroma([bg], meta) or alpha_codec or overlay_format(meta):
            # a layer (overlay composites the alpha too; drawbox leaves it as it was, and takes a
            # 10-bit picture to 8 bits)
            fc.append(f"{layer_src(bg, 0.5, W, h, 0, (H - h) % 2)}[pbg]")
            fc.append(f"[0:v][pbg]overlay={layer_at(0, (H - h) // 2 * 2, en)}:eof_action=pass[v1]")
        else:
            fc.append(f"[0:v]drawbox=x=0:y=ih-{h}:w=iw:h={h}:color={ff_color(bg, 0.5)}:t=fill:{en}[v1]")
        fc.append(f"[v1][pb]overlay={layer_at(f'-w+w*min(1,max(0,(t-{s:.3f})/{e - s:.3f}))', H - h, en)}:eof_action=pass[vout]")

    elif args.template == "sticker":
        # A social sticker: a filled chip of text that pops in. drawtext's box gives the chip
        # (its corners are square -- drawtext has no rounded box), and the pop is the two things
        # drawtext *can* animate per frame: alpha and position, so the chip fades up while
        # rising the last few pixels into place over 0.25 s.
        if not args.text:
            die("sticker needs --text")
        pos = args.position or "top-right"
        fs = int(base * 0.05)
        padx, pady = int(fs * 0.7), int(fs * 0.45)
        rise = int(fs * 0.5)
        # the pop is cut to the fade's length in a short window, on both routes: drawtext kept
        # its 0.25 s while the ASS \fad was cut, so the chip reached half the brightness there
        # (#554 review)
        pop_s = min(0.25, fade_s)
        pop = f"max(0,min(1,(t-{s:.3f})/{pop_s:g}))"  # held in 0..1, as fade_a is, for a frame selected before --start
        xe = f"{m_left}" if "left" in pos else f"w-text_w-{m_right}"
        # every position rises into place, on both routes: a bottom chip started `rise` px above
        # its rest on drawtext and dropped, where the ASS \move below rises (A177)
        ye = (f"{m_top}+{rise}*(1-{pop})" if "top" in pos else f"h-text_h-{m_bottom}+{rise}*(1-{pop})")
        alpha = f"min({pop},{fade_a})"
        align = (7 if "left" in pos else 9) if "top" in pos else (1 if "left" in pos else 3)
        y_rest = m_top if "top" in pos else H - m_bottom
        y_start = y_rest + rise if "top" in pos else y_rest + rise
        # the chip is a box between the two side margins, not the whole frame: wrapping to the
        # frame width let a long --text run off the plate even though it "fitted"
        sticker_text = wrapped(args.text, fs, chip_frac(m_left, m_right, padx))
        add_text(sticker_text,
                 f"drawtext={drawtext_text_opts(sticker_text)}:{fo}:fontsize={fs}:fontcolor={ff_color(bg)}:"
                 f"x={xe}:y='{ye}':box=1:boxcolor={ff_color(primary, 0.95)}:boxborderw={drawtext_boxborderw(pady, padx)}:"
                 f"alpha='{alpha}':{en}",
                 size=fs, color=bg, font=ass_font_family(), align=align,
                 x=(m_left if "left" in pos else W - m_right), y=y_rest,
                 box=True, box_color=primary, box_alpha=0x0D, outline=float(pady),
                 outline_color=primary, start=s, end=e, fade=(round(pop_s * 1000), min(250, fade_ms[1])),
                 move=(m_left if "left" in pos else W - m_right, y_start,
                       m_left if "left" in pos else W - m_right, y_rest, 0, round(pop_s * 1000)))

    elif args.template == "hook":
        # The opener: a full-width card over the first --duration seconds with a thin bar along
        # the top that empties as the card's time runs out, so the viewer sees how long it lasts.
        if not args.title:
            die("hook needs --title")
        if args.duration <= 0:
            die(f"--duration must be > 0, got {args.duration:g}")
        he = min(e, s + args.duration)
        hen = f"enable='{window_expr(s, he, meta)}'"
        h1 = int(base * 0.085)
        bar_h = max(3, int(base * 0.01))
        hook_title = wrapped(args.title, h1)
        # the base band (30% of the short side) holds two lines; a longer wrapped title (a 9:16
        # hook is four or five) grows the band to the text plus 0.7 of a line of margin, instead of
        # drawing white text on the bare video. The band is clipped at the frame edges.
        band_h = min(H, max(int(base * 0.30), block_h(hook_title, h1) + int(h1 * 0.7)))
        y0 = (H - band_h) // 2
        fill_box(bg, 0.78, f"x=0:y={y0}:w=iw:h={band_h}", 0, y0, W, band_h, hen)
        add_text(hook_title,
                 f"drawtext={drawtext_text_opts(hook_title)}:{fo}:fontsize={h1}:fontcolor={ff_color(text_c)}"
                 f"{drawtext_center_align()}:x=(w-text_w)/2:y=(h-text_h)/2:{hen}",
                 size=h1, color=text_c, font=ass_font_family(), align=5, x=W / 2, y=H / 2,
                 outline=max(1.0, h1 / 20.0), outline_color="000000", start=s, end=he)
        # the bar empties from the right: the overlay slides a full-width bar out to the left
        fill_box(primary, 1.0, f"x=0:y=0:w='iw*max(0,1-(t-{s:.3f})/{max(0.001, he - s):.3f})':h={bar_h}", 0, 0, W, bar_h,
                 hen, x_expr=f"'-W*min(1,max(0,(t-{s:.3f})/{max(0.001, he - s):.3f}))'")

    elif args.template == "meme":
        # The classic layout: heavy white upper-case lines with a black outline, top and bottom,
        # sized so a short line fills the frame's width; a longer one is broken by the same
        # phrase-aware wrap caption.py uses (1.16 -- drawtext itself still never wraps).
        if not (args.top or args.bottom):
            die("meme needs --top and/or --bottom")
        fs = int(base * 0.09)
        bw = max(2, int(fs / 12))
        white, black = ff_color("FFFFFF"), ff_color("000000")
        for text, y in ((args.top, f"{m_top}"), (args.bottom, f"h-text_h-{m_bottom}")):
            if not text:
                continue
            meme_line = wrapped(text.upper(), fs)
            add_text(meme_line,
                     f"drawtext={drawtext_text_opts(meme_line)}:{fo}:fontsize={fs}:fontcolor={white}:"
                     f"borderw={bw}:bordercolor={black}{drawtext_center_align()}:x=(w-text_w)/2:y={y}:{en}",
                     size=fs, color="FFFFFF", font=ass_font_family(), bold=True,
                     align=(8 if y == f"{m_top}" else 2), x=W / 2,
                     y=(m_top if y == f"{m_top}" else H - m_bottom),
                     outline=float(bw), outline_color="000000", start=s, end=e)

    elif args.template == "countdown":
        n = args.count_from
        seg = (e - s) / (n + 1)
        fs = int(base * 0.32)
        for k in range(n, -1, -1):
            ks = s + (n - k) * seg
            ke = ks + seg
            pulse = f"1-0.15*min(1,(t-{ks:.3f})/{seg * 0.5:.3f})"
            add_text(str(k),
                     f"drawtext=text='{k}':{fo}:fontsize={fs}:fontcolor={ff_color(primary)}:borderw={max(2, fs // 40)}:bordercolor={ff_color(bg)}:x=(w-text_w)/2:y=(h-text_h)/2:alpha='{pulse}':enable='{window_expr(ks, ke, meta, half_open=k > 0)}'",
                     size=fs, color=primary, font=ass_font_family(), align=5, x=W / 2, y=H / 2,
                     outline=float(max(2, fs // 40)), outline_color=bg, start=ks, end=ke,
                     scale_t=(0, seg * 500, 115))

    # FFmpeg 8.0, 8.0.1 and 8.1 draw the font's missing-glyph box at the end of every line but the
    # last of a multi-line drawtext (and widen text_w by it). Every template lays out the same
    # elements for libass, so an auto run whose labels came out multi-line -- given that way or
    # wrapped to the frame above -- is laid out again on that route; a pinned drawtext run says so.
    if route == "drawtext" and drawtext_draws_newline_glyph() and any(is_multiline(t) for t in _DRAWTEXT_PENDING.values()):
        if args.text_render == "auto" and not force_route:
            info("multi-line text: this ffmpeg's drawtext draws a box at each line break "
                 "(FFmpeg 8.0-8.0.1 and 8.1.0; fixed in 8.0.2/8.1.1), so it is rendered through libass")
            _DRAWTEXT_PENDING.clear()
            return main(force_route="ass")
        warn("this ffmpeg's drawtext draws a box at each line break of a multi-line label "
             "(FFmpeg 8.0-8.0.1 and 8.1.0; fixed in 8.0.2/8.1.1): drop --text-render drawtext to render it "
             "through libass, or upgrade FFmpeg", "drawtext_newline_glyph", text_render="drawtext")

    output = args.output or default_output(args.input, "gfx", default_ext(alpha_codec) if alpha_codec else None)
    # the brand file and the font file are read here and by drawtext's fontfile=, never as an -i, so
    # run()'s guard did not see them (#522's sweep)
    refuse_output_is_input(output, *[q for q in (args.brand, args.font_file or brand.get("font_file")) if isinstance(q, str) and q])
    ass_path = None
    emoji_result = None
    if route == "ass":
        scale_em = float(args.emoji_scale)
        missing: List[str] = []
        seen: List[str] = []
        for el in elements:
            el["box_px"] = int(round(el["size"] * scale_em))
            if not emoji_clusters(el["text"]) or emoji_mode not in ("png",):
                continue
            # a wrapped label is several lines: each is measured from its own start and sits one
            # line pitch below the last (#416 review: they were measured as one line, on the first)
            all_lines = el["text"].split("\n")
            align = int(el.get("align", 7))
            line_h = el["size"] * 1.2
            block = len(all_lines) * line_h
            block_top = el["y"] if align in (7, 8, 9) else (
                el["y"] - block / 2.0 if align in (4, 5, 6) else el["y"] - block)
            rebuilt_lines = []
            for k, line in enumerate(all_lines):
                clusters = emoji_clusters(line)
                if not clusters:
                    rebuilt_lines.append(line)
                    continue
                line_w = text_width_em(line, scale_em) * el["size"]
                left = el["x"] if align in (7, 4, 1) else (
                    el["x"] - line_w / 2.0 if align in (8, 5, 2) else el["x"] - line_w)
                y_top = block_top + k * line_h
                # An RTL line is rendered right-to-left: measure the suffix, not the logical prefix.
                rtl = detect_script(line) in BIDI_SCRIPTS
                rebuilt, cursor = "", 0
                for idx, cluster in clusters:
                    name = emoji_codepoint_name(cluster)
                    if name not in seen:
                        seen.append(name)
                    asset = emoji_asset_for(cluster, emoji_assets)
                    if not asset:
                        if name not in missing:
                            missing.append(name)
                        rebuilt += line[cursor:idx + len(cluster)]
                        cursor = idx + len(cluster)
                        continue
                    if rtl:
                        prefix_px = line_w - text_width_em(line[:idx] + cluster, scale_em) * el["size"]
                    else:
                        prefix_px = text_width_em(line[:idx], scale_em) * el["size"]
                    if el.get("x_expr"):
                        # the lower-third slides: the emoji rides the same expression the bar does
                        x = f"({el['x_expr']})+{prefix_px:.0f}"
                    else:
                        x = int(round(max(0.0, min(left + prefix_px, W - el["box_px"]))))
                    emoji_overlays.append({"asset": asset, "cluster": name, "x": x,
                                           "y": int(round(max(0.0, min(y_top + (line_h - el["box_px"]) / 2.0,
                                                                       H - el["box_px"])))),
                                           "start": round(el["start"], 3), "end": round(el["end"], 3),
                                           "box": el["box_px"],
                                           # every template fades its text in and out over 0.3 s
                                           # (fade_a above); the PNG rides the same envelope.
                                           "fade_in": round(min(0.3, max(0.0, (el["end"] - el["start"]) / 2.0)), 3),
                                           "fade_out": round(min(0.3, max(0.0, (el["end"] - el["start"]) / 2.0)), 3)})
                    rebuilt += line[cursor:idx] + EMOJI_SENTINEL
                    cursor = idx + len(cluster)
                rebuilt_lines.append(rebuilt + line[cursor:])
            el["text"] = "\n".join(rebuilt_lines)
        # `or 60` would swallow --emoji-max 0, the one value meaning "none at all".
        _max = 60 if args.emoji_max is None else int(args.emoji_max)
        if len(emoji_overlays) > _max:
            die(f"{len(emoji_overlays)} emoji overlays would be built for this job "
                f"(limit {_max}, --emoji-max raises it); ffmpeg's filter graph and the "
                "per-frame cost both grow linearly -- split the job, or use --emoji none", kind="input")
        if missing:
            warn(emoji_missing_asset_note(list(missing), support), "emoji_assets_missing", missing=list(missing))
        if emoji_mode:
            emoji_result = {"mode": emoji_mode, "count": emoji_count,
                            "clusters": sorted(seen) or emoji_names,
                            "assets": emoji_assets, "missing": missing,
                            "overlays": len(emoji_overlays)}
        ass_path = args.write_ass or os.path.splitext(output)[0] + "_gfx.ass"
        require_filter("ass", "drawing this text through libass")  # before the sidecar is written
        # a file this run writes itself: never the input or the video, a missing directory or an
        # existing file without --overwrite is refused before anything is written (#408)
        # the font the text is drawn with, a brand file's font_file included (review of #534: only
        # --font-file was here, and --write-ass naming the brand's font replaced it with ASS text)
        guard_sidecar(ass_path, *[q for q in (args.input, getattr(args, "brand", None), args.font_file or brand.get("font_file"))
                                  if isinstance(q, str) and q], siblings=(output,))
        if STATE.dry_run:
            info(f"[dry-run] would write {ass_path} ({len(elements)} text elements)")
        else:
            text_overlay_ass(elements, play_w=W, play_h=H, path=ass_path, fonts_dir=ass_fonts_dir())
            info(f"wrote {ass_path} ({len(elements)} text elements, rendered through libass)")
    elif emoji_mode:
        emoji_result = {"mode": emoji_mode, "count": emoji_count,
                        "clusters": emoji_names,
                        "assets": emoji_assets, "missing": [], "overlays": 0}

    # The boxes with chroma (layers) go under the text, and the picture they and a converted colour
    # source are overlaid on gets its BT.709 label (an untagged one, tags only), so 7.1+'s overlay
    # converts neither picture to the other's matrix. The text is drawn in BT.709 (drawn_chain).
    # On an alpha line every box is a layer: overlay composites the box's alpha over the picture's,
    # while drawbox paints the colour and leaves the alpha as it was (a box on a transparent canvas
    # stayed invisible). On a 10-bit picture too: drawbox is 8-bit only on 6.1, so FFmpeg took the
    # whole picture to 8 bits around it (overlay_format)
    as_layers = bool(alpha_codec) or bool(overlay_format(meta)) or any(draws_chroma([b[0]], meta) for b in boxes)
    drawboxes = []
    for colour, alpha, geo, x, y, w, h, enable, x_expr in boxes:
        if as_layers:
            layers.append((layer_src(colour, alpha, w, h, x % 2, y % 2), layer_at(x_expr or x - x % 2, y - y % 2, enable)))
        drawboxes.append(f"drawbox={geo}:color={ff_color(colour, alpha)}:t=fill:{enable}")
    filters = [("" if as_layers else drawboxes[int(f[len(BOX):])]) if f.startswith(BOX) else f for f in filters]
    filters = [f for f in filters if f]
    base_label = layer_base_chain(meta) if (layers or converted) else ""
    text = (drawn_chain(",".join(filters), meta, re.findall(r"color=([0-9A-Za-z#@.]+)", ",".join(filters)),
                        labelled=bool(base_label)) if filters else "")
    if layers:
        cur = "0:v"
        for k, (src, pos) in enumerate(layers):
            fc.append(f"{src}[gl{k}]")
            fc.append(f"[{cur}][gl{k}]overlay={pos}:eof_action=pass[gv{k}]")
            cur = f"gv{k}"
        fc.append(f"[{cur}]{TEXT}[vout]")
    fc = [c.replace(TEXT, text or "null") for c in fc]
    if fc and base_label:
        fc = [f"[0:v]{base_label}null[gbase]"] + [c.replace("[0:v]", "[gbase]") for c in fc]
    if fc and square:
        fc = [f"[0:v]{square}[gsq]"] + [c.replace("[0:v]", "[gsq]") for c in fc]
    if alpha_codec:
        # the picture is drawn on at 4:4:4 with its alpha plane, and every layer is overlaid at
        # 4:4:4 (overlay's default is 4:2:0); drawtext and libass (alpha=1) draw into the alpha too
        fc = [c.replace(":eof_action=pass", ":eof_action=pass:format=yuv444") for c in fc]
        if fc:
            fc = [f"[0:v]{source_format(meta)}[ka0]"] + [c.replace("[0:v]", "[ka0]") for c in fc]
        square = source_format(meta) + ("," + square if square else "")
    elif overlay_format(meta):
        # a 10-bit picture on a 10-bit line is composited at 10 bits (overlay's default is 8-bit)
        fc = [c.replace(":eof_action=pass", ":eof_action=pass" + overlay_format(meta)) for c in fc]
    finish = finish_chain(alpha_codec, args.alpha_mode, meta) if alpha_codec else ""

    cmd = ffmpeg_base() + (decoder_args_for(meta, args.input) if alpha_codec else []) + ["-i", args.input]
    if route == "ass" or emoji_overlays:
        chains = list(fc) if fc else [f"[0:v]{(square + ',') if square else ''}{text or 'null'}[vout]"]
        last = "vout"
        if route == "ass":
            vf = f"ass=filename={escape_filter_path(ass_path)}"
            fdir = ass_fonts_dir()
            if fdir:
                vf += f":fontsdir={escape_filter_path(fdir)}"
            if alpha_codec:
                vf += ":alpha=1"
            vf = drawn_chain(vf, meta, [el.get(k) for el in elements for k in ("color", "outline_color", "box_color")],
                             labelled=bool(base_label))
            chains.append(f"[{last}]{vf}[vtxt]")
            last = "vtxt"
        eo, emoji_inputs = emoji_filter_chain({"overlays": emoji_overlays}, last, "vfinal", first_input=1,
                                              to_yuv=rgb_chain_to_bt709(meta),
                                              base_chain=layer_base_chain(meta), overlay_opts=overlay_format(meta))
        for spec in emoji_inputs:
            cmd += spec
            asset = spec[-1]
            if asset not in STATE.plan_inputs:
                STATE.plan_inputs.append(asset)
        if eo:
            if alpha_codec:
                # at 4:4:4 like every other layer here (overlay's default 4:2:0 subsamples the picture)
                eo = [re.sub(r"(overlay=x=.*?:enable='[^']*')\[", r"\1:format=yuv444[", c) for c in eo]
            chains += eo
            last = "vfinal"
        if finish:
            chains.append(f"[{last}]{finish}[ka_v]")
            last = "ka_v"
        # the conform of a VFR source is the fps filter on the picture as it is decoded (#512)
        cmd += ["-filter_complex", cfr_at_input(";".join(chains), meta), "-map", f"[{last}]",
                "-map", f"0:a:{args.audio_stream}?"]
    elif fc:
        if finish:
            fc.append(f"[vout]{finish}[ka_v]")
        cmd += ["-filter_complex", cfr_at_input(";".join(fc), meta), "-map", "[ka_v]" if finish else "[vout]",
                "-map", f"0:a:{args.audio_stream}?"]
    else:
        vf = ",".join(p for p in (square, text, finish) if p) if finish else (square + "," if square else "") + text
        cmd += ["-vf", with_cfr(vf, meta),
                "-map", "0:v:0", "-map", f"0:a:{args.audio_stream}?"]
    if alpha_codec:
        cmd += video_line(alpha_codec) + tag_args(meta) + cfr_args(meta)
        cmd += audio_line(alpha_codec) if meta.get("audio") else ["-an"]
        if STATE.hw:
            note(f"--hw: --alpha-codec {alpha_codec} stays on the CPU (no VideoToolbox encoder writes it with its alpha)")
    else:
        cmd += video_args(meta, args.crf, args.preset) + cfr_args(meta)
        cmd += kept_audio_args(meta, output, args.audio_stream) if meta.get("audio") else ["-an"]
    dropped_streams = run_keeping_subtitles(cmd, output)
    r = probe(output, role="output")
    info(f"wrote {output} ({fmt_secs(r['duration'])}, {args.template})")
    if route == "ass":
        # libass looks the family up itself (fontconfig): the same choice, asked for that renderer
        font_used = font_opts(brand, args.font, args.font_file, script_file, _family, renderer="libass")[1]
    extra = {"template": args.template, "dropped_non_av_streams": dropped_streams,
             "text_renderer": route, "script": _script, "font_used": record_font_choice(font_used)}
    if ass_path:
        extra["ass"] = ass_path
    if emoji_result:
        extra["emoji"] = emoji_result
    if sliced_atoms:
        extra["broken_inside_word"] = len(sliced_atoms)
    if not STATE.dry_run:
        # a template moves and fades, so its box is the union over four instants of its own span
        # (the hook's is --duration, not the clip's)
        span = (min(e, s + args.duration) if args.template == "hook" else e) - s
        extra["placement"] = measure_placement(cmd, meta, r["video"], [s + span * f for f in (0.2, 0.5, 0.8, 0.97)])
    # drawn layers add coverage: with --keep-alpha the written alpha is at or above the source's
    # in every frame; without it, an output that lost a used alpha fails the `alpha` step
    alpha_report(args, alpha_codec, src_alpha, output, extra, composite=True)
    emit(output, **extra)
    return 0


if __name__ == "__main__":
    sys.exit(main())
