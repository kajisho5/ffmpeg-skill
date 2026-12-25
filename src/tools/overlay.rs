//! overlay: a port of ffmpeg-skill's overlay.py. A logo/image, a line of text or a second video
//! composited over the clip: a named position or X,Y (negative from the far edge), margins from
//! --margin, the brand or a platform's safe zone, a --start/--end window, opacity and a fade; a
//! layer placed on the 4:2:0 chroma grid with a transparent edge so its luma lands where it was
//! asked; a video layer scaled, keyed (--chromakey) or laid in placed pieces (--place); text
//! wrapped to the frame. The placement of what was drawn is measured from the run's own graph.
//! tests/compare.py runs both on the same inputs.
//!
//! Multi-line --text on FFmpeg 8.0/8.0.1/8.1.0, whose drawtext draws a box at each line break, is
//! drawn one line per drawtext, each line measured alone by drawtext itself.

use crate::alpha::{self, Done};
use crate::analysis::{display_size, square_pixels, square_pixels_note};
use crate::args::{
    Opt, Ty, Val, apply_common, argv, choice, common, opt, parse, refuse_unread, set_argv,
};
use crate::brand::{load_brand, number_of, text_of, whole_of};
use crate::chars::{emoji_clusters, script_in_text};
use crate::color::{drawn_chain, label_chain, range_chain, rgb_chain_to_bt709, validate_color};
use crate::decision::{
    X264_PRESETS, cfr_args, cfr_at_input, cfr_filter, default_output, default_output_ext, fmt_secs,
    is_rgb, length_output_t, matrix_chain_line, overlay_format, time_arg, time_arg_in, truthy,
    video_args, video_args_mixed, windowed_overlay_x, with_cfr,
};
use crate::emit::emit;
use crate::fonts::{Asked, language_name, script_font_for_text};
use crate::layers::{
    kept_audio_args, layer_base_chain, measure_placement, safe_margins_px, window_expr_checked,
};
use crate::platforms::{PLATFORM_CHOICES, frame_and_safe, resolve};
use crate::probe::{Role, STILL_EXT, probe};
use crate::py::{drawtext_clean, escape_drawtext, g, repr};
use crate::runner::{
    drawtext_text_opts, ext_of, ffmpeg_base, refuse_output_is_input, run_keeping_subtitles,
    still_input_args,
};
use crate::state::{DieOpts, die, die_hint, die_with, info, note, st, warn};
use crate::text::{
    drawtext_draws_newline_glyph, drawtext_fontfile, drawtext_line_metrics, font_choice, is_blank,
    is_multiline, needs_shaping, record_font_choice, require_font_file, shaping_refusal, width_em,
    wrap_text,
};
use serde_json::{Value, json};

const TOOL: &str = "overlay";
const DEFAULT_FONT: &str = "DejaVu Sans";
const POS: [(&str, &str, &str); 9] = [
    ("top-left", "{left}", "{top}"),
    ("top", "(W-w)/2", "{top}"),
    ("top-right", "W-w-{right}", "{top}"),
    ("left", "{left}", "(H-h)/2"),
    ("center", "(W-w)/2", "(H-h)/2"),
    ("right", "W-w-{right}", "(H-h)/2"),
    ("bottom-left", "{left}", "H-h-{bottom}"),
    ("bottom", "(W-w)/2", "H-h-{bottom}"),
    ("bottom-right", "W-w-{right}", "H-h-{bottom}"),
];

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--audio-stream"],
            "audio_stream",
            Ty::Int,
            "which audio stream of the input to keep, 0-based in file order (ffmpeg-skill probe lists them under audio_streams) -- matters on a multi-track input (dubbed languages, M&E stems); default 0, the first track, same as leaving it unset always did",
            Val::Int(0),
        ),
        opt(&["--image"], "image", Ty::Str, "", Val::None),
        opt(&["--text"], "text", Ty::Str, "", Val::None),
        opt(&["--logo"], "logo", Ty::Flag, "", Val::Bool(false)),
        opt(&["--video"], "video", Ty::Str, "", Val::None),
        opt(&["--place"], "place", Ty::Append, "", Val::None),
        opt(&["--chromakey"], "chromakey", Ty::Str, "", Val::None),
        opt(
            &["--chromakey-similarity"],
            "chromakey_similarity",
            Ty::Float,
            "how close a pixel must be to --chromakey to become transparent, 0..1 (default 0.15)",
            Val::Float(0.15),
        ),
        opt(
            &["--chromakey-blend"],
            "chromakey_blend",
            Ty::Float,
            "soften the key edge, 0..1 (default 0.05)",
            Val::Float(0.05),
        ),
        opt(&["--brand"], "brand", Ty::Str, "", Val::None),
        opt(
            &["--position"],
            "position",
            Ty::Str,
            "",
            Val::Str("top-right".into()),
        ),
        opt(
            &["--margin"],
            "margin",
            Ty::Int,
            "margin from the edges in px (default 24)",
            Val::Int(24),
        ),
        Opt {
            choices: Some(PLATFORM_CHOICES.to_vec()),
            ..opt(&["--platform"], "platform", Ty::Str, "", Val::None)
        },
        opt(&["--start"], "start", Ty::Str, "", Val::None),
        opt(&["--end"], "end", Ty::Str, "", Val::None),
        opt(
            &["--fade"],
            "fade",
            Ty::Seconds,
            "fade-in duration in seconds (at --start or 0); the fade-out happens only at --end",
            Val::Float(0.0),
        ),
        opt(
            &["--opacity"],
            "opacity",
            Ty::Float,
            "0..1 (default 1)",
            Val::Float(1.0),
        ),
        opt(
            &["--scale"],
            "scale",
            Ty::Int,
            "width in px for an image, logo or video layer (keeps aspect); text size is --font-size",
            Val::None,
        ),
        opt(
            &["--scale-percent"],
            "scale_percent",
            Ty::Float,
            "width as a %% of the displayed frame for an image, logo or video layer (keeps aspect); a 90 or 270 degree rotation uses the stored height; text size is --font-size",
            Val::None,
        ),
        opt(
            &["--font"],
            "font",
            Ty::Str,
            "",
            Val::Str(DEFAULT_FONT.into()),
        ),
        opt(&["--font-file"], "font_file", Ty::Str, "", Val::None),
        opt(
            &["--font-size"],
            "font_size",
            Ty::Int,
            "text size in px, 1..2000 (default 42)",
            Val::Int(42),
        ),
        opt(
            &["--font-color"],
            "font_color",
            Ty::Str,
            "",
            Val::Str("white".into()),
        ),
        opt(
            &["--border"],
            "border",
            Ty::Int,
            "text outline width (default 2)",
            Val::Int(2),
        ),
        opt(
            &["--border-color"],
            "border_color",
            Ty::Str,
            "",
            Val::Str("black".into()),
        ),
        opt(&["--box"], "box", Ty::Flag, "", Val::Bool(false)),
        choice(
            &["--emoji"],
            "emoji",
            &["auto", "color", "png", "mono", "none"],
            "auto",
        ),
        opt(
            &["--box-color"],
            "box_color",
            Ty::Str,
            "",
            Val::Str("black@0.5".into()),
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--keep-alpha"],
            "keep_alpha",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--drop-alpha"],
            "drop_alpha",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        Opt {
            choices: Some(vec!["png", "prores4444", "qtrle", "vp9"]),
            ..opt(&["--alpha-codec"], "alpha_codec", Ty::Str, "", Val::None)
        },
        Opt {
            choices: Some(vec!["straight", "premultiplied"]),
            ..opt(&["--alpha-mode"], "alpha_mode", Ty::Str, "", Val::None)
        },
    ];
    o.extend(common(18));
    o
}

/// Python's `//` on ints.
fn fdiv(a: i128, b: i128) -> i128 {
    a.div_euclid(b)
}

/// position_exprs(pos, margin, text_mode, margins): the overlay (or drawtext) x and y.
fn position_exprs(
    pos: &str,
    margin: i128,
    text_mode: bool,
    margins: Option<(i64, i64, i64, i64)>,
) -> (String, String) {
    let (top, bottom, left, right) = match margins {
        Some((t, b, l, r)) => (t as i128, b as i128, l as i128, r as i128),
        None => (margin, margin, margin, margin),
    };
    let fill = |e: &str| {
        e.replace("{left}", &left.to_string())
            .replace("{right}", &right.to_string())
            .replace("{top}", &top.to_string())
            .replace("{bottom}", &bottom.to_string())
    };
    let (mut x, mut y) = if let Some((_, ex, ey)) = POS.iter().find(|p| p.0 == pos) {
        (fill(ex), fill(ey))
    } else {
        let bad = || -> ! {
            die(format!(
                "bad --position '{pos}': use X,Y in pixels or one of {}",
                POS.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")
            ))
        };
        let Some(xy) = crate::decision::whole_numbers(pos, ',', 2, true) else {
            bad()
        };
        let (xv, yv) = (xy[0], xy[1]);
        if xv.abs() >= 10i128.pow(15) || yv.abs() >= 10i128.pow(15) {
            bad();
        }
        (
            if xv < 0 {
                format!("W-w{xv}")
            } else {
                xv.to_string()
            },
            if yv < 0 {
                format!("H-h{yv}")
            } else {
                yv.to_string()
            },
        )
    };
    if text_mode {
        let t = |s: &str| {
            s.replace('W', "main_w")
                .replace('w', "text_w")
                .replace('H', "main_h")
                .replace('h', "text_h")
                .replace("main_text_w", "main_w")
                .replace("main_text_h", "main_h")
        };
        x = t(&x);
        y = t(&y);
    }
    (x, y)
}

/// _scaled_height(w, src_w, src_h, factor)
fn scaled_height(w: i128, src_w: i128, src_h: i128, factor: i128) -> i128 {
    let den = src_w * factor;
    factor.max(fdiv(2 * w * src_h + den, 2 * den) * factor)
}

/// The four operations on whole numbers position_exprs() writes, evaluated as Python's ast walk
/// in on_grid() does (floats, a division by zero is 0). None for anything else.
fn arith(expr: &str) -> Option<f64> {
    struct P<'a> {
        b: &'a [u8],
        i: usize,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.b.len() && self.b[self.i] == b' ' {
                self.i += 1;
            }
        }
        fn expr(&mut self) -> Option<f64> {
            let mut v = self.term()?;
            loop {
                self.ws();
                match self.b.get(self.i) {
                    Some(b'+') => {
                        self.i += 1;
                        v += self.term()?;
                    }
                    Some(b'-') => {
                        self.i += 1;
                        v -= self.term()?;
                    }
                    _ => return Some(v),
                }
            }
        }
        fn term(&mut self) -> Option<f64> {
            let mut v = self.unary()?;
            loop {
                self.ws();
                match self.b.get(self.i) {
                    Some(b'*') => {
                        self.i += 1;
                        v *= self.unary()?;
                    }
                    Some(b'/') => {
                        self.i += 1;
                        let d = self.unary()?;
                        v = if d != 0.0 { v / d } else { 0.0 };
                    }
                    _ => return Some(v),
                }
            }
        }
        fn unary(&mut self) -> Option<f64> {
            self.ws();
            match self.b.get(self.i) {
                Some(b'-') => {
                    self.i += 1;
                    Some(-self.unary()?)
                }
                Some(b'+') => {
                    self.i += 1;
                    self.unary()
                }
                Some(b'(') => {
                    self.i += 1;
                    let v = self.expr()?;
                    self.ws();
                    (self.b.get(self.i) == Some(&b')')).then(|| {
                        self.i += 1;
                        v
                    })
                }
                Some(c) if c.is_ascii_digit() => {
                    let s = self.i;
                    while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                        self.i += 1;
                    }
                    std::str::from_utf8(&self.b[s..self.i]).ok()?.parse().ok()
                }
                _ => None,
            }
        }
    }
    let mut p = P {
        b: expr.as_bytes(),
        i: 0,
    };
    let v = p.expr()?;
    p.ws();
    (p.i == p.b.len()).then_some(v)
}

/// on_grid(x, y, main, layer): (x_even, y_even, pad) placing the layer's top-left luma pixel at
/// (x, y), or None when a size is unknown.
fn on_grid(
    x: &str,
    y: &str,
    main: (i64, i64),
    layer: (i128, i128),
) -> Option<(i128, i128, String)> {
    let ((mw, mh), (lw, lh)) = (main, layer);
    if mw == 0 || mh == 0 || lw == 0 || lh == 0 {
        return None;
    }
    let value = |expr: &str, big: i128, small: i128, axis: char| -> Option<i128> {
        let num = expr
            .replace(axis, &small.to_string())
            .replace(axis.to_ascii_uppercase(), &big.to_string());
        Some(arith(&num)?.trunc() as i128)
    };
    let px = value(x, mw as i128, lw, 'w')?;
    let py = value(y, mh as i128, lh, 'h')?;
    let (ox, oy) = (px & 1, py & 1);
    let pad = if ox != 0 || oy != 0 {
        format!("pad=iw+{ox}:ih+{oy}:{ox}:{oy}:color=black@0")
    } else {
        String::new()
    };
    Some((px - ox, py - oy, pad))
}

/// `[^@-]+(?:@[0-9.]+)?` from `at`: every end it can match, in the order the regex tries them.
fn place_time_ends(s: &[char], at: usize) -> Vec<usize> {
    let mut out = vec![];
    let mut run = at;
    while run < s.len() && s[run] != '@' && s[run] != '-' {
        run += 1;
    }
    for end in (at + 1..=run).rev() {
        // greedy optional @fps suffix first
        if end < s.len() && s[end] == '@' {
            let mut k = end + 1;
            while k < s.len() && (s[k].is_ascii_digit() || s[k] == '.') {
                k += 1;
            }
            for e2 in (end + 2..=k).rev() {
                out.push(e2);
            }
        }
        out.push(end);
    }
    out
}

/// re.fullmatch(r"\s*(T)-(T)@(T)\s*", spec): the three time texts.
fn place_match(spec: &str) -> Option<(String, String, String)> {
    let s: Vec<char> = spec.chars().collect();
    let lead = s.iter().take_while(|c| c.is_whitespace()).count();
    for start in (0..=lead).rev() {
        for e1 in place_time_ends(&s, start) {
            if s.get(e1) != Some(&'-') {
                continue;
            }
            for e2 in place_time_ends(&s, e1 + 1) {
                if s.get(e2) != Some(&'@') {
                    continue;
                }
                for e3 in place_time_ends(&s, e2 + 1) {
                    if s[e3..].iter().all(|c| c.is_whitespace()) {
                        let t = |a: usize, b: usize| s[a..b].iter().collect::<String>();
                        return Some((t(start, e1), t(e1 + 1, e2), t(e2 + 1, e3)));
                    }
                }
            }
        }
    }
    None
}

fn parse_placements(
    specs: &[String],
    main_fps: Option<f64>,
    layer_fps: Option<f64>,
    layer_meta: &Value,
    main_meta: &Value,
) -> Vec<(f64, f64, f64)> {
    let mut out = vec![];
    for spec in specs {
        let Some((a, b, at)) = place_match(spec) else {
            die(format!(
                "--place {}: use SRC_START-SRC_END@AT, e.g. 0-2.5@12 (times are not negative)",
                repr(spec)
            ))
        };
        let a = time_arg_in(&a, "--place", layer_fps, Some(layer_meta));
        let b = time_arg_in(&b, "--place", layer_fps, Some(layer_meta));
        let at = time_arg_in(&at, "--place", main_fps, Some(main_meta));
        if b <= a {
            die(format!(
                "--place {}: the layer range ends before it starts",
                repr(spec)
            ));
        }
        out.push((a, b, at));
    }
    let mut spans: Vec<(f64, f64)> = out.iter().map(|(a, b, at)| (*at, at + (b - a))).collect();
    spans.sort_by(|x, y| x.partial_cmp(y).unwrap());
    for w in spans.windows(2) {
        let ((s1, e1), (s2, _)) = (w[0], w[1]);
        if s2 < e1 - 1e-6 {
            die(format!(
                "--place: pieces overlap on the main timeline ({}-{} s and from {} s)",
                g(s1),
                g(e1),
                g(s2)
            ));
        }
    }
    out
}

fn alpha_expr(opacity: f64, start: Option<f64>, end: Option<f64>, fade: f64) -> String {
    if fade <= 0.0 || (start.is_none() && end.is_none()) {
        return g(opacity);
    }
    let s = start.unwrap_or(0.0);
    let mut parts = vec![g(opacity), format!("min(1,(t-{s:.3})/{})", g(fade))];
    if let Some(e) = end
        && e > s
    {
        parts.push(format!("min(1,({e:.3}-t)/{})", g(fade.min(e - s))));
    }
    format!("max(0,{})", parts.join("*"))
}

/// probe.refuse_not_a_still(path, meta, flag, instead)
fn refuse_not_a_still(path: &str, meta: &Value, flag: &str, instead: &str) {
    let fmt = meta["format"].as_str().unwrap_or("");
    if st().dry_run && truthy(&meta["dry_run"]) {
        return;
    }
    if fmt == "image2" || fmt.ends_with("_pipe") {
        return;
    }
    if fmt == "gif" {
        die(format!(
            "{flag} {path} is a GIF, and {flag} reads a still image through the image demuxers, which do not open GIF: convert it to PNG first (`ffmpeg-skill look FILE --at 0 -o still.png` writes its first frame)"
        ));
    }
    let kind = fmt
        .split(',')
        .next()
        .filter(|k| !k.is_empty())
        .unwrap_or("media");
    let length = meta["duration"]
        .as_f64()
        .filter(|l| *l != 0.0)
        .map(|l| format!(" ({l:.3}s)"))
        .unwrap_or_default();
    die_hint(
        format!(
            "{flag} {path} is not a still image: it is a {kind} file{length}, and {flag} is read as one picture"
        ),
        instead,
    );
}

/// _num(v): a measured pixel value as an expression literal (no exponent form).
fn num6(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// re.sub(r"\b{word}\b", with, expr)
fn replace_word(expr: &str, word: &str, with: &str) -> String {
    let is_w = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut i = 0;
    while let Some(k) = expr[i..].find(word) {
        let at = i + k;
        let end = at + word.len();
        let before_ok = expr[..at].chars().next_back().is_none_or(|c| !is_w(c));
        let after_ok = expr[end..].chars().next().is_none_or(|c| !is_w(c));
        out.push_str(&expr[i..at]);
        if before_ok && after_ok {
            out.push_str(with);
        } else {
            out.push_str(word);
        }
        i = end;
    }
    out.push_str(&expr[i..]);
    out
}

/// The caller's paint for per_line_drawtext().
struct PerLine<'a> {
    font_size: i128,
    border: i128,
    border_color: &'a str,
    font_color: &'a str,
}

/// per_line_drawtext(): the drawtext chain for a multi-line --text on a release whose drawtext
/// draws a box at each line break: one drawtext per line, each line alone (measured by
/// drawtext_line_metrics, so the box the bug adds is in no number), placed where one multi-line
/// drawtext puts it on a fixed release -- text_w the widest line, text_h = lh*(lines-1) + the
/// first line's top_a + the last line's bottom_d, line i's baseline at y + top_a + i*lh. Every
/// line's outline is drawn before any line's text; the --box is drawn once, by the first line,
/// at the block's size.
fn per_line_drawtext(
    lines: &[String],
    x: &str,
    y: &str,
    font_opt: &str,
    p: PerLine,
    boxo: &[String],
    timing: &[String],
) -> String {
    let m = drawtext_line_metrics(lines, font_opt, p.font_size);
    let seen: Vec<_> = m.iter().flatten().collect();
    let lh = seen[0].lh;
    let width = seen
        .iter()
        .map(|d| d.w)
        .fold(f64::NEG_INFINITY, |a, b| if b > a { b } else { a });
    // an empty first/last line has no glyphs: drawtext's -32000/64 start values, as it measures them
    let top = m[0].map(|d| d.top).unwrap_or(-500.0);
    let bottom = m[m.len() - 1].map(|d| d.bottom).unwrap_or(-500.0);
    let height = lh * (lines.len() as f64 - 1.0) + top + bottom;
    let block = |e: &str| {
        replace_word(
            &replace_word(e, "text_w", &num6(width)),
            "text_h",
            &num6(height),
        )
    };
    let (bx, by) = (block(x), block(y));
    let passes: Vec<Vec<String>> = if p.border != 0 {
        vec![
            vec![
                format!("borderw={}", p.border),
                format!("bordercolor={}", p.border_color),
                "fontcolor=black@0".into(),
            ],
            vec![format!("fontcolor={}", p.font_color)],
        ]
    } else {
        vec![vec![format!("fontcolor={}", p.font_color)]]
    };
    let mut filters: Vec<String> = vec![];
    for (n, paint) in passes.iter().enumerate() {
        for (i, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let mut opts = vec![
                drawtext_text_opts(line),
                format!("fontsize={}", p.font_size),
                format!("x={bx}"),
                format!("y={by}+{}", num6(top + i as f64 * lh)),
                "y_align=baseline".into(),
                font_opt.to_string(),
            ];
            opts.extend(paint.iter().cloned());
            opts.extend(timing.iter().take(1).cloned());
            if !boxo.is_empty() && n == 0 && filters.is_empty() {
                opts.extend(boxo.iter().cloned());
                opts.push(format!("boxw={}", num6(width)));
                opts.push(format!("boxh={}", num6(height)));
            }
            opts.extend(timing.iter().skip(1).cloned());
            filters.push(format!("drawtext={}", opts.join(":")));
        }
    }
    filters.join(",")
}

/// Text whose marks drawtext cannot put in place is refused, naming the tools that draw it.
fn refuse_unshaped(text: &str) {
    if let Some(script) = script_in_text(text, needs_shaping) {
        die_with(
            "input",
            format!(
                "{} text {}: draw it with ffmpeg-skill caption (--text cues, burned through libass) or ffmpeg-skill graphics (--template with --text-render ass) instead",
                language_name(script),
                shaping_refusal(script)
            ),
            DieOpts::default(),
        );
    }
}

/// The text with its emoji taken out (--emoji none), or left to the text's font and said so.
fn with_emoji_left(text: &str, asked: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let clusters = emoji_clusters(&chars);
    if clusters.is_empty() {
        return text.to_string();
    }
    if ["png", "color"].contains(&asked) {
        die_with(
            "input",
            format!(
                "--emoji {asked}: ffmpeg-skill overlay draws text with drawtext, which cannot load a colour emoji font and cannot place a PNG inside a line -- use ffmpeg-skill caption (--emoji-assets) for cues or ffmpeg-skill graphics (--template) for a title card"
            ),
            DieOpts::default(),
        );
    }
    if asked != "none" {
        warn(
            "emoji are left to the text font here: drawtext loads that one font and has no fallback, so a font without the glyph draws an empty box (monochrome at best with one). --emoji none leaves them out; ffmpeg-skill edit --text, caption and graphics draw them in colour",
            "emoji_monochrome",
            vec![],
        );
        return text.to_string();
    }
    let mut left = chars;
    for (at, cluster) in clusters.iter().rev() {
        left.drain(*at..at + cluster.len());
    }
    warn(
        "emoji: stripped from the drawn text (--emoji none)",
        "emoji_stripped",
        vec![("mode", json!("none"))],
    );
    left.into_iter().collect()
}

/// `--logo FILE`, as `edit` takes it: a picture named after `--logo` is the one to lay on. Nothing else
/// there could be a picture, since what a layer goes on is a video.
fn logo_by_name() {
    let mut words = argv();
    let still = |w: &str| {
        let ext = ext_of(w).to_lowercase();
        ext != ".gif" && STILL_EXT.contains(&ext.as_str())
    };
    let end = words.iter().position(|w| w == "--").unwrap_or(words.len());
    for i in 0..end {
        let beside = words[i].strip_prefix("--logo=").is_some_and(still);
        let after = words[i] == "--logo" && words[i + 1..end].first().is_some_and(|w| still(w));
        if beside || after {
            words[i] = words[i].replacen("--logo", "--image", 1);
        }
    }
    set_argv(words);
}

pub fn main() {
    let opts = options();
    logo_by_name();
    let mut a = parse(TOOL, &opts);
    let one = ["image", "text", "logo", "video"];
    crate::args::one_of(TOOL, &opts, &a, &one, false);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let text_given = a.str("text").filter(|t| !t.is_empty()).is_some();
    let ck_given = a.str("chromakey").filter(|t| !t.is_empty()).is_some();
    let mut reads: Vec<(&str, bool, &str)> = [
        "font",
        "font_file",
        "font_size",
        "font_color",
        "border",
        "border_color",
        "box",
        "box_color",
        "emoji",
    ]
    .iter()
    .map(|d| (*d, text_given, "with --text"))
    .collect();
    reads.push(("chromakey_similarity", ck_given, "with --chromakey"));
    reads.push(("chromakey_blend", ck_given, "with --chromakey"));
    refuse_unread(&a, &opts, &reads);

    let brand_path = a.str("brand");
    let brand = load_brand(brand_path.as_deref());
    let has_brand = brand_path.as_deref().is_some_and(|b| !b.is_empty());
    let logo = a.flag("logo");
    let mut image = a.str("image").filter(|i| !i.is_empty());
    if logo {
        match &brand["logo"] {
            Value::String(l) if !l.is_empty() => image = Some(l.clone()),
            v if !truthy(v) => die("--logo needs a brand.json with a 'logo' entry"),
            v => image = text_of(&brand, v, "logo"),
        }
    }
    // layer_defaults(): what was typed wins, a default value included
    let typed = |k: &str| a.given.contains(&k);
    let mut position = a.str("position").unwrap();
    let mut opacity = a.float("opacity").unwrap_or(1.0);
    let mut margin = a.int("margin").unwrap_or(24);
    let mut scale = a.int("scale");
    let scale_percent = a.float("scale_percent");
    let mut layer_scale = scale;
    if logo {
        if !typed("position") {
            position =
                text_of(&brand, &brand["logo_position"], "logo_position").unwrap_or(position);
        }
        if !typed("opacity") {
            opacity = number_of(&brand, &brand["logo_opacity"], "logo_opacity");
        }
        if layer_scale.is_none() {
            layer_scale = Some(whole_of(&brand, &brand["logo_scale"], "logo_scale"));
        }
    }
    if has_brand && !typed("margin") {
        margin = whole_of(&brand, &brand["safe_margin"], "safe_margin");
    }
    let platform_margins = !typed("margin") && margin == 24;
    if scale_percent.is_none() {
        scale = layer_scale;
    }
    let text = a.str("text");
    if let Some(t) = &text
        && is_blank(t)
    {
        die_with(
            "input",
            "--text is blank -- give the words to draw",
            DieOpts::default(),
        );
    }
    let mut text = text.filter(|t| !t.is_empty());
    let video = a.str("video").filter(|v| !v.is_empty());
    if image.is_none() && text.is_none() && video.is_none() {
        die("give --image, --text, --logo or --video");
    }
    if text.is_some()
        && image.is_none()
        && video.is_none()
        && (scale.is_some() || scale_percent.is_some())
    {
        die_with(
            "input",
            "--scale and --scale-percent size an image, logo or video layer; text size is --font-size",
            DieOpts::default(),
        );
    }
    let mut font = a.str("font").unwrap();
    let mut font_file = a.str("font_file").filter(|f| !f.is_empty());
    let mut font_file_from = "--font-file";
    if has_brand {
        if !typed("font") {
            font = text_of(&brand, &brand["font"], "font").unwrap_or(font);
        }
        if font_file.is_none()
            && let Some(f) = brand["font_file"].as_str().filter(|f| !f.is_empty())
        {
            font_file = Some(f.to_string());
            font_file_from = "the --brand file's font_file";
        }
    }
    if let Some(t) = &mut text {
        refuse_unshaped(t);
        *t = with_emoji_left(t, &a.str("emoji").unwrap());
    }
    let written = text.is_some();
    text = text.filter(|t| !t.trim().is_empty());
    if written && text.is_none() && image.is_none() && video.is_none() {
        die_with(
            "input",
            "--text is nothing but emoji, and those are left out here: nothing would be drawn",
            DieOpts::default(),
        );
    }
    if text.is_some()
        && let Some(ff) = &font_file
    {
        require_font_file(ff, font_file_from);
    }
    let mut script = None;
    if let Some(t) = text.as_ref().filter(|_| font_file.is_none()) {
        let asked = Asked {
            font: Some(&font),
            explicit: font != DEFAULT_FONT,
            ..Default::default()
        };
        script = script_font_for_text(t, &asked).1;
    }
    let font_used = font_choice(&font, font_file.as_deref(), &script);
    let font_file = font_used["file"].as_str().map(str::to_string);
    if text.is_some() {
        record_font_choice(&font_used);
    }
    let input = a.input.clone();
    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let given = a.str("output").filter(|o| !o.is_empty());
    let line = alpha::line(&a, "--keep-alpha", given.as_deref());
    let src_alpha = alpha::of_source(line.is_some(), &meta, &input);
    let audio_stream = a.int("audio_stream").unwrap_or(0);
    let audio_streams = meta["audio_streams"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let n_audio = audio_streams.len() as i128;
    if n_audio > 0 && !(0..n_audio).contains(&audio_stream) {
        die(format!(
            "--audio-stream {audio_stream}: input has {n_audio} audio stream(s), 0..{}",
            n_audio - 1
        ));
    }
    if audio_stream != 0 && n_audio == 0 {
        die("--audio-stream needs an input with audio streams");
    }
    let kept_track = if n_audio > 0 {
        audio_streams[audio_stream as usize].clone()
    } else if meta["audio"].is_object() {
        meta["audio"].clone()
    } else {
        json!({})
    };
    let main_t = meta["duration"]
        .as_f64()
        .filter(|d| *d != 0.0)
        .map(|d| length_output_t(d, kept_track["sample_rate"].as_i64(), false));
    let v = &meta["video"];
    let (vw, vh) = display_size(v);
    let square = square_pixels(v);
    if let Some(n) = square_pixels_note(v, "the input") {
        note(n);
    }
    let mut safe_margins = None;
    let platform = resolve(a.str("platform").as_deref());
    if let Some(p) = &platform
        && platform_margins
        && let Some((Some((fw, fh)), _)) = frame_and_safe(p)
    {
        let (pw, ph) = (if vw != 0 { vw } else { fw }, if vh != 0 { vh } else { fh });
        let m = safe_margins_px(p, pw, ph);
        info(&format!(
            "--platform {p}: safe margins top {} / bottom {} / left {} / right {} px (clear of the app's own UI)",
            m.0, m.1, m.2, m.3
        ));
        safe_margins = Some(m);
    }
    let fps_arg = v["fps"].as_f64();
    let start = a
        .str("start")
        .filter(|s| !s.is_empty())
        .map(|x| time_arg(&x, "--start", fps_arg));
    let end = a
        .str("end")
        .filter(|s| !s.is_empty())
        .map(|x| time_arg(&x, "--end", fps_arg));
    if let (Some(s), Some(e)) = (start, end)
        && e <= s
    {
        die("--end must be after --start");
    }
    let main_len = v["duration"]
        .as_f64()
        .filter(|d| *d != 0.0)
        .or(meta["duration"].as_f64());
    if let (Some(s), Some(ml)) = (start, main_len.filter(|m| *m != 0.0))
        && s >= ml
    {
        die_hint(
            format!(
                "--start {} is at or after the end of the video ({ml:.3} s): nothing would be drawn",
                g(s)
            ),
            "give a --start inside the clip",
        );
    }
    if let Some(sc) = scale
        && sc < 1
    {
        die(format!("--scale must be a positive width in px, got {sc}"));
    }
    if let Some(sp) = scale_percent
        && sp <= 0.0
    {
        die(format!(
            "--scale-percent must be more than 0, got {}",
            g(sp)
        ));
    }
    let fade = a.float("fade").unwrap_or(0.0);
    if fade < 0.0 {
        die(format!("--fade must be 0 or more seconds, got {}", g(fade)));
    }
    let border = a.int("border").unwrap_or(2);
    if border < 0 {
        die(format!("--border must be 0 or more px, got {border}"));
    }
    let chromakey = a.str("chromakey").filter(|c| !c.is_empty());
    if chromakey.is_some() && video.is_none() {
        die("--chromakey needs --video");
    }
    if let Some(c) = &chromakey {
        validate_color(c, "--chromakey");
    }
    let font_color = a.str("font_color").unwrap();
    let border_color = a.str("border_color").unwrap();
    let box_color = a.str("box_color").unwrap();
    validate_color(&font_color, "--font-color");
    validate_color(&border_color, "--border-color");
    validate_color(&box_color, "--box-color");
    let sim = a.float("chromakey_similarity").unwrap_or(0.15);
    let blend = a.float("chromakey_blend").unwrap_or(0.05);
    if !(0.0 < sim && sim <= 1.0) {
        die("--chromakey-similarity must be within (0, 1]");
    }
    let place = a.list("place");
    if !place.is_empty() && video.is_none() {
        die("--place needs --video");
    }
    let start_given = a.str("start").is_some_and(|s| !s.is_empty());
    let end_given = a.str("end").is_some_and(|s| !s.is_empty());
    if !place.is_empty() && (start_given || end_given || fade != 0.0) {
        die("--place sets when each piece shows: drop --start / --end / --fade");
    }
    if video.is_some() && fade != 0.0 {
        die_hint(
            format!(
                "--fade {} fades an image, logo or text layer; a video layer (--video) is shown from --start to --end without a fade",
                g(fade)
            ),
            "drop --fade for the video layer",
        );
    }

    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| match line {
            Some(l) => default_output_ext(&input, "overlay", l.default_ext()),
            None => default_output(&input, "overlay"),
        });
    let guarded: Vec<String> = [
        brand_path.clone(),
        if text.is_some() {
            font_file.clone()
        } else {
            None
        },
    ]
    .into_iter()
    .flatten()
    .filter(|q| !q.is_empty())
    .collect();
    refuse_output_is_input(&output, &guarded, "the result would replace the source");
    let enable = if start.is_none() && end.is_none() {
        String::new()
    } else {
        window_expr_checked(start, end, &meta, false)
    };
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), input.clone()]);
    let mut placements: Vec<(f64, f64, f64)> = vec![];
    let of = overlay_format(&meta);
    let has_duration = meta["duration"].as_f64().is_some_and(|d| d != 0.0);
    let audio_map = format!("0:a:{audio_stream}?");
    let font_size = a.int("font_size").unwrap_or(42);
    let boxed = a.flag("box");

    if let Some(img) = &image {
        let image_meta = probe(img, Role::Input);
        refuse_not_a_still(
            img,
            &image_meta,
            "--image",
            "--video composites a moving layer; `ffmpeg-skill look FILE --at T` writes one frame of it as a PNG",
        );
        let iv = &image_meta["video"];
        let mut chain: Vec<String> = vec!["format=rgba".into()];
        let sq = square_pixels(iv);
        if !sq.is_empty() {
            chain.push(sq);
            if let Some(n) = square_pixels_note(iv, "the --image") {
                note(n);
            }
        }
        let (iw, ih) = display_size(iv);
        let (iw, ih) = (iw as i128, ih as i128);
        let lw: i128 = match scale_percent {
            Some(sp) if sp != 0.0 => (vw as f64 * sp / 100.0) as i128,
            _ => scale.filter(|s| *s != 0).unwrap_or(iw),
        };
        let lh = if lw != iw && iw != 0 && ih != 0 {
            scaled_height(lw, iw, ih, 1)
        } else {
            ih
        };
        if scale_percent.is_some_and(|s| s != 0.0) {
            chain.push(format!("scale={lw}:-1"));
        } else if let Some(sc) = scale.filter(|s| *s != 0) {
            chain.push(format!("scale={sc}:-1"));
        }
        if opacity < 1.0 {
            chain.push(format!("colorchannelmixer=aa={}", g(opacity)));
        }
        if fade > 0.0 {
            let s = start.unwrap_or(0.0);
            chain.push(format!("fade=t=in:st={s:.3}:d={}:alpha=1", g(fade)));
            if let Some(e) = end
                && e > s
            {
                let out = fade.min(e - s);
                chain.push(format!("fade=t=out:st={:.3}:d={}:alpha=1", e - out, g(out)));
            }
        }
        let (mut x, mut y) = position_exprs(&position, margin, false, safe_margins);
        if let Some((gx, gy, pad)) = on_grid(&x, &y, (vw, vh), (lw, lh)) {
            x = gx.to_string();
            y = gy.to_string();
            if !pad.is_empty() {
                chain.push(pad);
            }
        }
        let mut ov = format!(
            "overlay={}:{y}{}",
            if enable.is_empty() {
                x.clone()
            } else {
                windowed_overlay_x(&x, &enable)
            },
            if of.is_empty() { ":format=auto" } else { &of }
        );
        if !has_duration {
            ov += ":shortest=1";
        }
        cmd = ffmpeg_base();
        cmd.extend(["-i".into(), input.clone(), "-loop".into(), "1".into()]);
        cmd.extend(still_input_args(img));
        cmd.extend(["-i".into(), img.clone()]);
        let base = layer_base_chain(&meta);
        let fc = format!(
            "[1:v]{},setpts=PTS-STARTPTS{}[ov];{}[ov]{ov}[out]",
            chain.join(","),
            rgb_chain_to_bt709(&meta, "yuva420p"),
            if base.is_empty() {
                "[0:v]".to_string()
            } else {
                format!("[0:v]{base}null[base];[base]")
            }
        );
        cmd.extend([
            "-filter_complex".into(),
            fc,
            "-map".into(),
            "[out]".into(),
            "-map".into(),
            audio_map.clone(),
        ]);
        match &main_t {
            Some(t) => cmd.extend(["-t".into(), t.clone()]),
            None => cmd.push("-shortest".into()),
        }
    } else if let Some(vid) = &video {
        let pip_meta = probe(vid, Role::Input);
        if !truthy(&pip_meta["video"]) {
            die(format!("--video {vid} has no video stream"));
        }
        let pip_audio = pip_meta["audio_streams"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        if pip_audio > 0 {
            warn(
                &format!(
                    "--video {vid} has sound, and the output carries only the main input's: put the layer's in afterwards with ffmpeg-skill audio OUT --replace LAYER (or --music LAYER to mix it)"
                ),
                "audio_tracks_dropped",
                vec![
                    ("source", json!(n_audio as usize + pip_audio)),
                    ("kept", json!(if n_audio > 0 { 1 } else { 0 })),
                    ("dropped", json!(pip_audio)),
                ],
            );
        }
        let pv = &pip_meta["video"];
        let layer_fps = pv["fps"].as_f64();
        if !place.is_empty() {
            placements = parse_placements(&place, fps_arg, layer_fps, &pip_meta, &meta);
        }
        let layer_dur = pv["duration"]
            .as_f64()
            .filter(|d| *d != 0.0)
            .or(pip_meta["duration"].as_f64())
            .filter(|d| *d != 0.0);
        let main_dur = v["duration"]
            .as_f64()
            .filter(|d| *d != 0.0)
            .or(meta["duration"].as_f64())
            .filter(|d| *d != 0.0);
        let slack = match layer_fps.filter(|f| *f != 0.0) {
            Some(f) => 0.5 / f,
            None => 0.02,
        };
        for (pa, pb, at) in &placements {
            let what = format!("--place {}-{}@{}", g(*pa), g(*pb), g(*at));
            if let Some(ld) = layer_dur
                && *pa >= ld
            {
                die(format!(
                    "{what}: starts at or after the layer's end ({ld:.3} s)"
                ));
            }
            if let Some(ld) = layer_dur
                && *pb > ld + slack
            {
                die(format!("{what}: the layer is only {ld:.3} s long"));
            }
            if let Some(md) = main_dur
                && *at >= md
            {
                die(format!(
                    "{what}: starts after the main video ends ({md:.3} s)"
                ));
            }
        }
        let mut chain: Vec<String> = vec![];
        let sq = square_pixels(pv);
        if !sq.is_empty() {
            chain.push(sq);
        }
        let (iw, ih) = display_size(pv);
        let (iw, ih) = (iw as i128, ih as i128);
        let sp_on = scale_percent.is_some_and(|s| s != 0.0);
        let sc_on = scale.is_some_and(|s| s != 0);
        let lw: i128 = if sp_on {
            (vw as f64 * scale_percent.unwrap() / 100.0) as i128
        } else if sc_on {
            scale.unwrap()
        } else {
            iw
        };
        let lh = if (sp_on || sc_on) && iw != 0 && ih != 0 {
            scaled_height(lw, iw, ih, 2)
        } else {
            ih
        };
        if sp_on {
            chain.push(format!("scale={lw}:-2"));
        } else if sc_on {
            chain.push(format!("scale={}:-2", scale.unwrap()));
        }
        let deep = !of.is_empty() && pv["bit_depth"].as_i64().filter(|d| *d != 0).unwrap_or(8) > 8;
        // an RGB layer on a line with an alpha plane that is BT.709 is made so here: nothing converts
        // it after this
        let to_709 = match line.is_some() && is_rgb(&pip_meta) {
            true => rgb_chain_to_bt709(&meta, "yuva420p"),
            false => String::new(),
        };
        let first = match (to_709.is_empty(), line) {
            (false, _) => {
                let palette = pv["pix_fmt"] == "pal8";
                let first = if palette { "format=rgba," } else { "" };
                // the key is a colour of BT.601 YUV whatever the frames say
                let made = match chromakey {
                    Some(_) => "scale=out_color_matrix=bt601:out_range=tv,format=yuva444p",
                    None => &to_709[1..],
                };
                format!("{first}{made}")
            }
            (_, Some(_)) => "format=yuva444p".into(),
            _ if deep => "format=yuva420p10le".into(),
            _ => "format=yuva420p".into(),
        };
        chain.push(first);
        if let Some(c) = &chromakey {
            chain.push(format!("chromakey={c}:{}:{}", g(sim), g(blend)));
            if !to_709.is_empty() {
                chain.push("scale=in_color_matrix=bt601:out_color_matrix=bt709:in_range=tv:out_range=tv,format=yuva444p".into());
            }
        }
        if opacity < 1.0 {
            chain.push(format!("lut=y=val:u=val:v=val:a=val*{}", g(opacity)));
        }
        let (mut x, mut y) = position_exprs(&position, margin, false, safe_margins);
        if let Some((gx, gy, pad)) = on_grid(&x, &y, (vw, vh), (lw, lh)) {
            x = gx.to_string();
            y = gy.to_string();
            if !pad.is_empty() {
                if !chain
                    .iter()
                    .any(|c| c.ends_with("yuva444p") || c.ends_with("yuva444p10le"))
                {
                    chain.push(if deep {
                        "format=yuva444p10le".into()
                    } else {
                        "format=yuva444p".into()
                    });
                }
                chain.push(pad);
            }
        }
        let ov = format!(
            "overlay={}:{y}{}",
            if enable.is_empty() {
                x.clone()
            } else {
                windowed_overlay_x(&x, &enable)
            },
            if of.is_empty() { ":format=auto" } else { &of }
        );
        cmd = ffmpeg_base();
        cmd.extend(["-i".into(), input.clone()]);
        cmd.extend(alpha::decoder_args(&pip_meta, vid));
        cmd.extend(["-i".into(), vid.clone()]);
        let mut base = matrix_chain_line(&meta, &meta);
        let mut pip = matrix_chain_line(&pip_meta, &meta);
        if !pip.is_empty() && alpha::in_file(&pip_meta, vid) {
            pip = pip.replace("format=yuv444p", "format=yuva444p");
        }
        let tagged = |m: &Value| {
            let cs = m["video"]["color_space"]
                .as_str()
                .filter(|c| !c.is_empty())
                .unwrap_or("unknown");
            cs != "unknown" && cs != "unspecified"
        };
        if !base.is_empty() || !pip.is_empty() || tagged(&meta) != tagged(&pip_meta) {
            if base.is_empty() {
                base = label_chain(&meta, &meta);
            }
            if pip.is_empty() {
                pip = label_chain(&pip_meta, &meta);
            }
        }
        base += &range_chain(&meta, &meta);
        pip += &range_chain(&pip_meta, &meta);
        let fc = if !placements.is_empty() {
            let pieces = placements.len();
            let mut fc = format!(
                "[1:v]setpts=PTS-STARTPTS,{pip}{},split={pieces}{};",
                chain.join(","),
                (0..pieces).map(|i| format!("[p{i}]")).collect::<String>()
            );
            for (i, (pa, pb, at)) in placements.iter().enumerate() {
                fc += &format!(
                    "[p{i}]trim=start={pa:.6}:end={pb:.6},setpts=PTS-STARTPTS+{at:.6}/TB[q{i}];"
                );
            }
            if !base.is_empty() {
                fc += &format!("[0:v]{base}null[m];");
            }
            let mut cur = if base.is_empty() {
                "[0:v]".to_string()
            } else {
                "[m]".to_string()
            };
            for i in 0..pieces {
                let last = i == pieces - 1;
                let nxt = if last {
                    "[out]".to_string()
                } else {
                    format!("[m{i}]")
                };
                fc += &format!(
                    "{cur}[q{i}]{ov}:eof_action=pass{nxt}{}",
                    if last { "" } else { ";" }
                );
                cur = nxt;
            }
            fc
        } else {
            format!(
                "[1:v]{pip}{}[ov];{}[ov]{ov}[out]",
                chain.join(","),
                if base.is_empty() {
                    "[0:v]".to_string()
                } else {
                    format!("[0:v]{base}null[base];[base]")
                }
            )
        };
        cmd.extend([
            "-filter_complex".into(),
            fc,
            "-map".into(),
            "[out]".into(),
            "-map".into(),
            audio_map.clone(),
        ]);
        match &main_t {
            Some(t) => cmd.extend(["-t".into(), t.clone()]),
            None => cmd.push("-shortest".into()),
        }
    } else {
        let t = text.clone().unwrap();
        let wrapped = wrap_to_frame(
            &t,
            &position,
            margin,
            border,
            boxed,
            font_size,
            vw,
            vh,
            safe_margins,
        );
        text = Some(wrapped.clone());
        let (x, y) = position_exprs(&position, margin, true, safe_margins);
        let font_opt = match &font_file {
            Some(f) => drawtext_fontfile(f),
            None => format!("font='{}'", escape_drawtext(&font)),
        };
        let alpha_start = match start {
            Some(s) => Some(s),
            None if fade > 0.0 => Some(0.0),
            None => None,
        };
        let alpha = alpha_expr(opacity, alpha_start, end, fade);
        let mut timing = vec![];
        if alpha != "1" {
            timing.push(format!("alpha='{alpha}'"));
        }
        if !enable.is_empty() {
            timing.push(format!("enable='{enable}'"));
        }
        let boxo: Vec<String> = if boxed {
            vec![
                "box=1".into(),
                format!("boxcolor={box_color}"),
                "boxborderw=12".into(),
            ]
        } else {
            vec![]
        };
        let drawing = if is_multiline(&wrapped) && drawtext_draws_newline_glyph() {
            // this release's drawtext draws the font's missing-glyph box at every line break and
            // counts it in text_w: one drawtext per line, placed where one block would put it
            let lines: Vec<String> = drawtext_clean(&wrapped)
                .split('\n')
                .map(str::to_string)
                .collect();
            per_line_drawtext(
                &lines,
                &x,
                &y,
                &font_opt,
                PerLine {
                    font_size,
                    border,
                    border_color: &border_color,
                    font_color: &font_color,
                },
                &boxo,
                &timing,
            )
        } else {
            let mut o: Vec<String> = vec![
                drawtext_text_opts(&wrapped),
                format!("fontsize={font_size}"),
                format!("x={x}"),
                format!("y={y}"),
                format!("borderw={border}"),
                format!("bordercolor={border_color}"),
                font_opt,
                format!("fontcolor={font_color}"),
            ];
            o.extend(timing.iter().take(1).cloned());
            o.extend(boxo);
            o.extend(timing.iter().skip(1).cloned());
            format!("drawtext={}", o.join(":"))
        };
        let mut colours: Vec<&str> = vec![&font_color];
        if border != 0 {
            colours.push(&border_color);
        }
        if boxed {
            colours.push(&box_color);
        }
        let sq = if square.is_empty() {
            String::new()
        } else {
            format!("{square},")
        };
        cmd.extend([
            "-vf".into(),
            sq + &drawn_chain(&drawing, &meta, &colours, "null"),
            "-map".into(),
            "0:v:0".into(),
        ]);
        if truthy(&meta["audio"]) {
            cmd.extend(["-map".into(), format!("0:a:{audio_stream}")]);
        }
    }

    if !square.is_empty()
        && let Some(i) = cmd.iter().position(|c| c == "-filter_complex")
    {
        cmd[i + 1] = format!("[0:v]{square}[sq];{}", cmd[i + 1].replace("[0:v]", "[sq]"));
    }
    if let Some(l) = line {
        // the picture keeps its alpha plane, every layer is laid over it at 4:4:4, and the line's own
        // pixel format ends the graph
        let first = alpha::source_format(&meta);
        let finish = alpha::finish_chain(l, a.str("alpha_mode").as_deref(), &meta, false);
        let i = cmd.iter().position(|c| c == "-i").unwrap_or(0);
        cmd.splice(i..i, alpha::decoder_args(&meta, &input));
        if let Some(i) = cmd.iter().position(|c| c == "-filter_complex") {
            let graph = cmd[i + 1].replace("[0:v]", "[ka0]");
            let graph = graph.replace(":format=auto", ":format=yuv444");
            cmd[i + 1] = format!("[0:v]{first}[ka0];{graph};[out]{finish}[ka_v]");
            if let Some(k) = cmd.iter().position(|c| c == "[out]") {
                cmd[k] = "[ka_v]".into();
            }
        } else if let Some(i) = cmd.iter().position(|c| c == "-vf") {
            cmd[i + 1] = format!("{first},{},{finish}", cmd[i + 1]);
        }
        cmd.extend(l.video_args());
        crate::gpu::note_alpha(l.name);
        cmd.extend(alpha::tag_args(&meta));
    } else if video.is_some() {
        cmd.extend(video_args_mixed(&meta, crf, &preset));
    } else {
        cmd.extend(video_args(&meta, crf, &preset));
    }
    cmd.extend(cfr_args(&meta, None));
    match line {
        _ if !truthy(&meta["audio"]) => cmd.push("-an".into()),
        Some(l) => cmd.extend(l.audio_args()),
        None => cmd.extend(kept_audio_args(&meta, &output, audio_stream)),
    }
    if !cfr_filter(&meta, None).is_empty() {
        if let Some(i) = cmd.iter().position(|c| c == "-filter_complex") {
            cmd[i + 1] = cfr_at_input(&cmd[i + 1], &meta, None, "[0:v]", None);
        } else if let Some(i) = cmd.iter().position(|c| c == "-vf") {
            cmd[i + 1] = with_cfr(&cmd[i + 1], &meta, None);
        }
    }
    let dropped = run_keeping_subtitles(cmd.clone(), &output);
    let dry = st().dry_run;
    let mut result = Value::Null;
    if !dry {
        result = probe(&output, Role::Output);
        info(&format!(
            "wrote {output} ({})",
            fmt_secs(result["duration"].as_f64())
        ));
    }
    let mut extra: Vec<(String, Value)> = vec![("dropped_non_av_streams".into(), json!(dropped))];
    if text.is_some() {
        extra.push(("font_used".into(), font_used));
    }
    if !dry {
        let s0 = start.filter(|s| *s != 0.0).unwrap_or(0.0);
        let at = if video.is_some() && !placements.is_empty() {
            placements[0].2
        } else {
            s0 + fade
        };
        let when = match end.filter(|e| *e != 0.0) {
            Some(e) => at.min((s0 + e) / 2.0),
            None => at,
        };
        extra.push((
            "placement".into(),
            measure_placement(&cmd, &meta, &result["video"], &[when]),
        ));
    }
    // a layer adds to the alpha
    let mode = a.str("alpha_mode");
    let done = Done {
        line,
        mode: mode.as_deref(),
        dropped: a.flag("drop_alpha"),
        composite: true,
        ..Default::default()
    };
    alpha::report(&done, src_alpha.as_ref(), &output, &mut extra);
    emit(&output, extra);
}

/// _wrap_to_frame(): --text broken into lines that fit between the frame's side margins.
#[allow(clippy::too_many_arguments)]
fn wrap_to_frame(
    text: &str,
    position: &str,
    margin: i128,
    border: i128,
    boxed: bool,
    font_size: i128,
    frame_w: i64,
    frame_h: i64,
    margins: Option<(i64, i64, i64, i64)>,
) -> String {
    if frame_w == 0 || text.is_empty() || font_size <= 0 {
        return text.to_string();
    }
    let (mut left, mut right) = match margins {
        Some((_, _, l, r)) => (l as i128, r as i128),
        None => (margin, margin),
    };
    if !POS.iter().any(|p| p.0 == position)
        && let Some(xv) = crate::py::py_int_clamped(position.split(',').next().unwrap_or(""))
    {
        (left, right) = if xv >= 0 { (xv, right) } else { (0, -xv) };
    }
    let inset = 2 * border + if boxed { 24 } else { 0 };
    let room = frame_w as i128 - left - right - inset;
    if room <= font_size {
        let widest = text
            .split('\n')
            .map(width_em)
            .fold(f64::NEG_INFINITY, f64::max);
        if widest * font_size as f64 > room.max(0) as f64 {
            note(format!(
                "--text does not fit: --position {position} leaves {} px to the frame's edge at --font-size {font_size}, so the text runs past it",
                room.max(0)
            ));
        }
        return text.to_string();
    }
    let mut lines: Vec<String> = vec![];
    let mut sliced = vec![];
    for para in text.split('\n') {
        if is_blank(para) {
            lines.push(para.to_string());
        } else {
            lines.extend(wrap_text(
                para,
                room as f64 / font_size as f64,
                "phrase",
                None,
                true,
                &mut sliced,
            ));
        }
    }
    let wrapped = lines.join("\n");
    if wrapped != text {
        note(format!(
            "--text is wider than the frame at --font-size {font_size} ({frame_w} px, {left}/{right} px margins): wrapped to {} lines",
            lines.len()
        ));
        let tall = font_size + (lines.len() as i128 - 1) * (font_size as f64 * 1.2) as i128;
        if frame_h != 0 && tall > frame_h as i128 {
            note(format!(
                "the {} wrapped lines are about {tall} px tall, taller than the {frame_h} px frame: the lines past its edge are not drawn -- lower --font-size or shorten --text",
                lines.len()
            ));
        }
    }
    wrapped
}
