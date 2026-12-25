//! graphics: a port of ffmpeg-skill's graphics.py. Motion-graphics templates (lower-third, title,
//! chapter, progress, countdown, bug, sticker, hook, meme) drawn with drawtext and colour layers,
//! brand colours and font from brand.json, margins from the brand, --margin or a platform's safe
//! zone, labels wrapped to the frame by the phrase rules, every template fading in and out over
//! its window. The placement of what was drawn is measured from the run's own graph.
//! tests/compare.py runs both on the same inputs.
//!
//! The libass route (--text-render ass, a script whose marks need harfbuzz, emoji, and the second
//! pass an auto run makes for multi-line text on FFmpeg 8.0/8.0.1/8.1.0, whose drawtext draws a box
//! at each line break) writes the same layout as an ASS file drawn by the ass filter; an emoji with
//! a picture in --emoji-assets leaves a gap there, and the picture is laid over it.

use crate::alpha::{self, Done};
use crate::analysis::{
    display_size, guard_sidecar, input_length, square_pixels, square_pixels_note,
};
use crate::args::{
    Opt, Parsed, Ty, Val, apply_common, choice, common, opt, parse_opts, refuse_unread,
};
use crate::brand::{brand_caption_style, color_hex, load_brand, text_of, whole_of};
use crate::captions::{
    EMOJI_SENTINEL, ass_base_encoding, ass_color, ass_escape, emoji_placeholder, splitext_root,
};
use crate::chars::{char_script, detect_script, emoji_clusters, script_in_text};
use crate::color::{drawn_chain_full, draws_chroma, rgb_chain_to_bt709};
use crate::cuetimes::ws;
use crate::decision::source_rate;
use crate::decision::{
    X264_PRESETS, cfr_args, cfr_at_input, default_output, default_output_ext, escape_filter_path,
    fmt_secs, overlay_format, time_arg, truthy, video_args, windowed_overlay_x, with_cfr,
};
use crate::emit::emit;
use crate::emoji::{self, Held, Onto, Pictures, Script, Support};
use crate::fonts::{Asked, language_name, script_font_for_text};
use crate::layers::{
    kept_audio_args, layer_base_chain, measure_placement, safe_margins_px, window_expr_checked,
};
use crate::platforms::{PLATFORM_CHOICES, frame_and_safe, resolve};
use crate::probe::{Role, probe};
use crate::py::{escape_drawtext, g, py_str};
use crate::runner::{
    drawtext_text_opts, ffmpeg_base, refuse_output_is_input, require_filter, run_keeping_subtitles,
};
use crate::state::{DieOpts, die, die_hint, die_with, info, note, warn};
use crate::text::{
    BIDI_SCRIPTS, EMOJI_ASSET_HINT, SAFE_WIDTH_FRACTION, drawtext_draws_newline_glyph,
    drawtext_fontfile, font_choice, is_blank, libass_font_choice, needs_shaping, pending_multiline,
    record_font_choice, refuse_bad_lang, require_font_file, resolve_emoji_assets, shaping_refusal,
    width_em, width_em_with, wrap_text,
};
use serde_json::{Value, json};

const TOOL: &str = "graphics";
const TEXT: &str = "@TEXT@";
const BOX: &str = "@BOX@";
const TEMPLATES: [&str; 9] = [
    "lower-third",
    "title",
    "chapter",
    "progress",
    "countdown",
    "bug",
    "sticker",
    "hook",
    "meme",
];
const PENDING_PLACEHOLDER_SECONDS: f64 = 10.0;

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
        Opt {
            choices: Some(TEMPLATES.to_vec()),
            ..opt(&["--template"], "template", Ty::Str, "", Val::None)
        },
        opt(&["--brand"], "brand", Ty::Str, "", Val::None),
        opt(&["--name"], "name", Ty::Str, "", Val::None),
        opt(&["--title"], "title", Ty::Str, "", Val::None),
        opt(&["--text"], "text", Ty::Str, "", Val::None),
        opt(&["--top"], "top", Ty::Str, "", Val::None),
        opt(&["--bottom"], "bottom", Ty::Str, "", Val::None),
        opt(
            &["--duration"],
            "duration",
            Ty::Seconds,
            "hook: seconds the opening card stays up (default 3)",
            Val::Float(3.0),
        ),
        opt(&["--subtitle"], "subtitle", Ty::Str, "", Val::None),
        opt(
            &["--from"],
            "count_from",
            Ty::Int,
            "countdown start number, 0..600 (default 5)",
            Val::Int(5),
        ),
        opt(&["--start"], "start", Ty::Str, "", Val::None),
        opt(&["--end"], "end", Ty::Str, "", Val::None),
        Opt {
            choices: Some(vec!["top-left", "top-right", "bottom-left", "bottom-right"]),
            ..opt(&["--position"], "position", Ty::Str, "", Val::None)
        },
        opt(
            &["--margin"],
            "margin",
            Ty::Int,
            "distance from the frame edge in px (default: brand safe_margin, or the --platform safe zone)",
            Val::None,
        ),
        Opt {
            choices: Some(PLATFORM_CHOICES.to_vec()),
            ..opt(&["--platform"], "platform", Ty::Str, "", Val::None)
        },
        opt(&["--primary"], "primary", Ty::Str, "", Val::None),
        opt(&["--text-color"], "text_color", Ty::Str, "", Val::None),
        opt(&["--font"], "font", Ty::Str, "", Val::None),
        opt(&["--font-file"], "font_file", Ty::Str, "", Val::None),
        opt(&["--lang"], "lang", Ty::Str, "", Val::None),
        opt(
            &["--scale"],
            "scale",
            Ty::Float,
            "size multiplier (default 1)",
            Val::Float(1.0),
        ),
        choice(&["--wrap"], "wrap", &["phrase", "measured"], "phrase"),
        choice(
            &["--text-render"],
            "text_render",
            &["auto", "ass", "drawtext"],
            "auto",
        ),
        opt(&["--write-ass"], "write_ass", Ty::Str, "", Val::None),
        choice(
            &["--emoji"],
            "emoji",
            &["auto", "color", "png", "mono", "none"],
            "auto",
        ),
        opt(&["--emoji-assets"], "emoji_assets", Ty::Str, "", Val::None),
        opt(
            &["--emoji-scale"],
            "emoji_scale",
            Ty::Float,
            "emoji box as a multiple of the line's font size, > 0 (default 1.0)",
            Val::Float(1.0),
        ),
        opt(
            &["--emoji-max"],
            "emoji_max",
            Ty::Int,
            "most emoji overlays one run may build (default 60)",
            Val::Int(60),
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

/// ff_color(hex, alpha): `0xRRGGBB@a`.
fn ff_color(hex: &str, alpha: f64) -> String {
    format!("0x{}@{}", color_hex(&json!(hex)), g(alpha))
}

/// re.findall(r"color=([0-9A-Za-z#@.]+)", text)
fn find_colours(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(k) = text[i..].find("color=") {
        let start = i + k + "color=".len();
        let run: String = text[start..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '@' | '.'))
            .collect();
        if run.is_empty() {
            i = start;
            continue;
        }
        i = start + run.len();
        out.push(run);
    }
    out
}

/// Python's `//` on ints.
fn fdiv(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}

struct Boxed {
    colour: String,
    alpha: f64,
    geo: String,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    enable: String,
    x_expr: Option<String>,
}

/// One text element of the libass route (_ass_overlay.text_overlay_ass's dict).
#[derive(Clone, Default)]
struct El {
    text: String,
    size: f64,
    color: String,
    font: Option<String>,
    bold: bool,
    align: i64,
    x: f64,
    y: f64,
    outline: f64,
    outline_color: String,
    start: f64,
    end: f64,
    fade: Option<(i64, i64)>,
    move_: Option<[f64; 6]>,
    scale_t: Option<[f64; 3]>,
    boxed: bool,
    box_color: Option<String>,
    box_alpha: u32,
    /// How large an emoji's picture is, and with it the gap its text keeps.
    box_px: i64,
    /// Where the line is at each moment, for one that slides.
    x_expr: Option<String>,
}

/// The ASS numpad alignment of a corner chip: 7/9 at the top, 1/3 at the bottom.
fn corner_align(left: bool, top: bool) -> i64 {
    match (top, left) {
        (true, true) => 7,
        (true, false) => 9,
        (false, true) => 1,
        (false, false) => 3,
    }
}

/// _ass_overlay.ass_time(sec)
fn ass_time(sec: f64) -> String {
    let cs = (sec.max(0.0) * 100.0).round_ties_even() as i64;
    let (h, rem) = (cs / 360000, cs % 360000);
    let (m, rem) = (rem / 6000, rem % 6000);
    let (sec, cs) = (rem / 100, rem % 100);
    format!("{h}:{m:02}:{sec:02}.{cs:02}")
}

/// _ass_overlay.ass_field(name): no ASS field delimiter, "Sans" when nothing is left.
fn ass_field(name: &str) -> String {
    let out: String = name
        .chars()
        .filter(|c| *c as u32 >= 0x20 && !",:\\'".contains(*c))
        .collect();
    if out.is_empty() { "Sans".into() } else { out }
}

/// _ass_overlay.text_overlay_ass(elements, play_w, play_h, path): the ASS document, its head and
/// its events (written UTF-8 with a BOM by the caller).
fn text_overlay_ass(elements: &[El], play_w: i64, play_h: i64) -> (Vec<String>, Vec<String>) {
    let mut header: Vec<String> = [
        "[Script Info]".to_string(),
        "ScriptType: v4.00+".into(),
        format!("PlayResX: {play_w}"),
        format!("PlayResY: {play_h}"),
        "WrapStyle: 2".into(),
        "ScaledBorderAndShadow: yes".into(),
        "YCbCr Matrix: None".into(),
        String::new(),
        "[V4+ Styles]".into(),
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding".into(),
    ]
    .to_vec();
    let mut events: Vec<String> = vec![];
    for (i, el) in elements.iter().enumerate() {
        let name = format!("E{i}");
        let colour = ass_color(&el.color, 0);
        let outline_colour = ass_color(&el.outline_color, 0);
        let back = ass_color(
            el.box_color.as_deref().unwrap_or(&el.outline_color),
            el.box_alpha,
        );
        header.push(format!(
            "Style: {name},{},{},{colour},{colour},{outline_colour},{back},{},0,0,0,100,100,0,0,{},{:.1},{:.1},{},0,0,0,{}",
            ass_field(el.font.as_deref().filter(|f| !f.is_empty()).unwrap_or("Sans")),
            el.size.round_ties_even() as i64,
            if el.bold { -1 } else { 0 },
            if el.boxed { 3 } else { 1 },
            el.outline,
            0.0,
            el.align,
            ass_base_encoding([el.text.as_str()])
        ));
        let gap = if el.box_px != 0 {
            el.box_px as f64
        } else {
            el.size
        };
        let mut tags = format!("\\an{}", el.align);
        match el.move_ {
            Some([x1, y1, x2, y2, t1, t2]) => tags.push_str(&format!(
                "\\move({x1:.0},{y1:.0},{x2:.0},{y2:.0},{t1:.0},{t2:.0})"
            )),
            None => tags.push_str(&format!("\\pos({:.0},{:.0})", el.x, el.y)),
        }
        if let Some((a, b)) = el.fade {
            tags.push_str(&format!("\\fad({a},{b})"));
        }
        if let Some([t1, t2, pct]) = el.scale_t {
            tags.push_str(&format!(
                "\\fscx{pct:.0}\\fscy{pct:.0}\\t({t1:.0},{t2:.0},\\fscx100\\fscy100)"
            ));
        }
        events.push(format!(
            "Dialogue: 0,{},{},{name},,0,0,0,,{{{tags}}}{}",
            ass_time(el.start),
            ass_time(el.end),
            ass_escape(&el.text).replace(
                EMOJI_SENTINEL,
                &emoji_placeholder(gap, el.box_alpha, el.boxed)
            )
        ));
    }
    header.extend([
        String::new(),
        "[Events]".into(),
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text".into(),
    ]);
    (header, events)
}

/// fonts.font_family_of_file(path): the family name fc-scan reads from the file, else its stem.
fn font_family_of_file(path: &str) -> Option<String> {
    if path.is_empty() || !std::path::Path::new(path).is_file() {
        return None;
    }
    if let Some(exe) = crate::runner::which("fc-scan")
        && let Some(out) = crate::runner::capture_plain(
            &[exe, "--format".into(), "%{family[0]}".into(), path.into()],
            Some(10.0),
            false,
        )
        && out.code == 0
        && !is_blank(&out.stdout)
    {
        return Some(
            out.stdout
                .trim()
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string(),
        );
    }
    Some(crate::py::path_stem(path))
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &["template"]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    run(&a, &opts, false);
}

/// main(force_route): `force_ass` is the second pass of an auto run whose drawtext labels came
/// out multi-line on a build that draws a box at every line break (see the check after the
/// templates): everything is laid out again, for libass.
/// The emoji of one run: how they are drawn, and what became of them.
struct Emoji {
    mode: Option<&'static str>,
    support: Option<Support>,
    count: usize,
    all: Vec<String>,
    seen: Vec<String>,
    missing: Vec<String>,
    /// Why they were left out, where nobody asked for that.
    left_out: Option<&'static str>,
}

impl Emoji {
    fn new(clusters: &[Vec<char>]) -> Self {
        let mut all: Vec<String> = clusters.iter().map(|c| emoji::codepoint_name(c)).collect();
        all.sort();
        all.dedup();
        Emoji {
            mode: None,
            support: None,
            count: clusters.len(),
            all,
            seen: vec![],
            missing: vec![],
            left_out: None,
        }
    }

    /// The way asked for, refused where this machine cannot do it.
    fn ask(&mut self, asked: &str, support: Support) {
        self.mode = Some(emoji::choose(
            asked,
            &support,
            "so they would come out as empty boxes -- pass --emoji-assets DIR for colour, or --emoji none",
        ));
        self.support = Some(support);
    }

    /// drawtext loads one font and has no other to fall back on, so a run that may choose draws the
    /// emoji through libass; one that may not leaves them out. True: libass draws the text.
    fn settle(&mut self, asked: &str, ass: bool, free: bool) -> bool {
        let support = self.support.clone().expect("asked before");
        let mut ass = ass;
        let in_colour = asked == "mono" && support.libass_color == Some(true);
        if in_colour {
            self.mode = Some("color");
        }
        if matches!(self.mode, Some("mono" | "color")) && !ass {
            if free {
                ass = true;
            } else {
                self.mode = Some("none");
                self.left_out = Some(
                    "--text-render drawtext has no font fallback chain, so each would be an empty box (--text-render auto draws them through libass)",
                );
            }
        } else if self.mode == Some("none") && asked == "auto" {
            self.left_out = Some(support.why_none());
        }
        if in_colour && self.mode == Some("color") {
            support.say_in_colour();
        }
        if self.mode == Some("mono") {
            support.say_monochrome();
        }
        ass
    }

    /// The emoji the result names: the ones laid over, or all there are.
    fn names(&self, ass: bool) -> Vec<String> {
        let mut names = if ass && !self.seen.is_empty() {
            self.seen.clone()
        } else {
            self.all.clone()
        };
        names.sort();
        names
    }
}

/// Take the emoji that have a picture out of a text, a gap in place of each. `name`: the text's
/// style. None where it has none.
fn hold_emoji(
    el: &mut El,
    name: String,
    drawn: &mut Emoji,
    pictures: &mut Pictures,
    asked: (f64, f64),
    window: (f64, f64),
) -> Option<Held> {
    let (scale_em, em_share) = asked;
    let lines: Vec<String> = el.text.split('\n').map(String::from).collect();
    let line_h = el.size * 1.2;
    let block = lines.len() as f64 * line_h;
    let top = match el.align {
        7..=9 => el.y,
        4..=6 => el.y - block / 2.0,
        _ => el.y - block,
    };
    let sliding = el.x_expr.as_ref();
    let (start, end) = if sliding.is_some() {
        window
    } else {
        (el.start, el.end)
    };
    let (fade_in, fade_out) = el.fade.unwrap_or((0, 0));
    let mut held = Held {
        text: String::new(),
        style: name,
        pictures: vec![],
        reckoned: vec![],
        side: el.box_px,
        em: el.size * em_share,
        start,
        end,
        fades: (fade_in as f64 / 1000.0, fade_out as f64 / 1000.0),
        slides: sliding.map(|x| (x.clone(), el.x)),
        rises: None,
    };
    let mut rebuilt: Vec<String> = vec![];
    for (k, line) in lines.iter().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        let line_w = width_em_with(line, scale_em) * el.size;
        let left = match el.align {
            1 | 4 | 7 => el.x,
            2 | 5 | 8 => el.x - line_w / 2.0,
            _ => el.x - line_w,
        };
        let y = top + k as f64 * line_h + (line_h - el.box_px as f64) / 2.0;
        let backwards = BIDI_SCRIPTS.contains(&detect_script(line, None));
        let (mut built, mut cursor) = (String::new(), 0);
        for (at, cluster) in emoji_clusters(&chars) {
            let after = at + cluster.len();
            let name = emoji::codepoint_name(&cluster);
            if !drawn.seen.contains(&name) {
                drawn.seen.push(name.clone());
            }
            let Some(file) = pictures.of(&cluster, el.box_px) else {
                if !drawn.missing.contains(&name) {
                    drawn.missing.push(name);
                }
                built.extend(&chars[cursor..after]);
                cursor = after;
                continue;
            };
            let upto = |n: usize| {
                width_em_with(&chars[..n].iter().collect::<String>(), scale_em) * el.size
            };
            let before = if backwards {
                line_w - upto(after)
            } else {
                upto(at)
            };
            held.pictures.push(file);
            held.reckoned.push((left + before, y));
            built.extend(&chars[cursor..at]);
            built.push(EMOJI_SENTINEL);
            cursor = after;
        }
        built.extend(&chars[cursor..]);
        rebuilt.push(built);
    }
    if held.pictures.is_empty() {
        return None;
    }
    el.text = rebuilt.join("\n");
    // where the line comes to rest
    held.text = format!(
        "{{\\an{}\\pos({:.0},{:.0})}}{}",
        el.align,
        el.x,
        el.y,
        ass_escape(&el.text)
    );
    Some(held)
}

fn run(a: &Parsed, opts: &[Opt], force_ass: bool) {
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let template = a.str("template").unwrap();
    let text_render = a.str("text_render").unwrap();
    let on = |names: &[&str]| -> (bool, String) {
        (
            names.contains(&template.as_str()),
            format!("with --template {}", names.join(" or ")),
        )
    };
    let reads: Vec<(&str, (bool, String))> = vec![
        ("name", on(&["lower-third"])),
        (
            "title",
            on(&["lower-third", "title", "chapter", "bug", "hook"]),
        ),
        ("subtitle", on(&["title"])),
        ("text", on(&["sticker"])),
        ("top", on(&["meme"])),
        ("bottom", on(&["meme"])),
        ("duration", on(&["hook"])),
        ("count_from", on(&["countdown"])),
        ("position", on(&["chapter", "bug", "sticker"])),
    ];
    let reads: Vec<(&str, bool, &str)> = reads
        .iter()
        .map(|(d, (r, n))| (*d, *r, n.as_str()))
        .collect();
    refuse_unread(a, opts, &reads);
    let scale = a.float("scale").unwrap_or(1.0);
    if scale <= 0.0 {
        die(format!(
            "--scale must be more than 0 (a size multiplier; 1 is the template's own size), got {}",
            g(scale)
        ));
    }
    // whitespace-only text is no text; one line-break form for every route
    let field = |k: &str| -> Option<String> {
        let v = a.str(k)?;
        let v = v.replace("\r\n", "\n").replace('\r', "\n");
        let v = v.trim_end_matches('\n').to_string();
        (!is_blank(&v)).then_some(v)
    };
    let mut name = field("name");
    let mut title = field("title");
    let mut subtitle = field("subtitle");
    let mut text_arg = field("text");
    let mut top = field("top");
    let mut bottom = field("bottom");

    let mut platform = resolve(a.str("platform").as_deref());
    if let Some(p) = platform.clone()
        && frame_and_safe(&p).and_then(|f| f.0).is_none()
    {
        info(&format!(
            "--platform {p}: this destination has no frame and no app chrome; margins unchanged"
        ));
        platform = None;
    }
    let brand_path = a.str("brand");
    let brand = load_brand(brand_path.as_deref());
    let has_brand = brand_path.as_deref().is_some_and(|b| !b.is_empty());
    let pick = |flag: &str, key: &str| -> Value {
        match a.str(flag).filter(|s| !s.is_empty()) {
            Some(s) => json!(s),
            None => brand["colors"][key].clone(),
        }
    };
    let primary = color_hex(&pick("primary", "primary"));
    let mut text_c = color_hex(&pick("text_color", "text"));
    let bg = color_hex(
        brand["colors"]
            .as_object()
            .and_then(|c| c.get("background"))
            .unwrap_or(&json!("101418")),
    );
    let mut margin = whole_of(&brand, &brand["safe_margin"], "safe_margin") as i64;
    let style = brand_caption_style(&brand);
    let mut font = a.str("font").filter(|f| !f.is_empty());
    if has_brand
        && let Some(f) = style.get("font").filter(|f| truthy(f))
        && font.is_none()
    {
        font = text_of(&brand, f, "caption.font");
    }
    if has_brand
        && let Some(c) = style.get("color").filter(|c| truthy(c))
        && a.str("text_color").filter(|s| !s.is_empty()).is_none()
    {
        text_c = color_hex(c);
    }
    let mut lang = a.str("lang").filter(|l| !l.is_empty());
    if lang.is_none() && has_brand && truthy(&brand["lang"]) {
        lang = text_of(&brand, &brand["lang"], "lang");
    }
    refuse_bad_lang(lang.as_deref(), "--lang");
    let font_file_arg = a.str("font_file").filter(|f| !f.is_empty());
    let brand_font_file = brand["font_file"]
        .as_str()
        .filter(|f| !f.is_empty())
        .map(str::to_string);
    let font_file = font_file_arg.clone().or(brand_font_file.clone());
    if template != "progress"
        && let Some(ff) = &font_file
    {
        require_font_file(
            ff,
            if font_file_arg.is_some() {
                "--font-file"
            } else {
                "the --brand file's font_file"
            },
        );
    }
    let all_text = |n: &Option<String>,
                    t: &Option<String>,
                    s: &Option<String>,
                    x: &Option<String>,
                    tp: &Option<String>,
                    b: &Option<String>|
     -> String {
        [n, t, s, x, tp, b]
            .into_iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let joined = all_text(&name, &title, &subtitle, &text_arg, &top, &bottom);
    // a font that covers the text, before drawtext draws boxes instead of glyphs
    let (script, script_face) = script_font_for_text(
        &joined,
        &Asked {
            lang: lang.as_deref(),
            font: font.as_deref(),
            explicit: font.is_some(),
            file: font_file.as_deref(),
            ..Default::default()
        },
    );
    // font_opts(): the caller's file, the asked family resolved to a file, or the family by name
    let asked = match &font {
        Some(f) => f.clone(),
        None => text_of(&brand, &brand["font"], "font").unwrap_or_else(|| "DejaVu Sans".into()),
    };
    let font_used = font_choice(&asked, font_file.as_deref(), &script_face);
    let fo = match font_used["file"].as_str() {
        Some(f) => drawtext_fontfile(f),
        None => format!("font='{}'", escape_drawtext(&asked)),
    };

    let input = a.input.clone();
    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let given = a.str("output").filter(|o| !o.is_empty());
    let line = alpha::line(a, "--keep-alpha", given.as_deref());
    let src_alpha = alpha::of_source(line.is_some(), &meta, &input);
    let audio_stream = a.int("audio_stream").unwrap_or(0);
    let n_audio = meta["audio_streams"].as_array().map(Vec::len).unwrap_or(0) as i128;
    if n_audio > 0 && !(0..n_audio).contains(&audio_stream) {
        die(format!(
            "--audio-stream {audio_stream}: input has {n_audio} audio stream(s), 0..{}",
            n_audio - 1
        ));
    }
    if audio_stream != 0 && n_audio == 0 {
        die("--audio-stream needs an input with audio streams");
    }
    let v = &meta["video"];
    let (w, h) = display_size(v);
    let square = square_pixels(v);
    if let Some(n) = square_pixels_note(v, "the input") {
        note(n);
    }
    let dur = meta["duration"].as_f64().unwrap_or(0.0);
    let (mut m_top, mut m_bottom, mut m_left, mut m_right) = (margin, margin, margin, margin);
    if let Some(mg) = a.int("margin") {
        if mg < 0 {
            die(format!("--margin must be >= 0, got {mg}"));
        }
        margin = mg as i64;
        (m_top, m_bottom, m_left, m_right) = (margin, margin, margin, margin);
    } else if let Some(p) = &platform {
        (m_top, m_bottom, m_left, m_right) = safe_margins_px(p, w, h);
        info(&format!(
            "--platform {p}: safe margins top {m_top} / bottom {m_bottom} / left {m_left} / right {m_right} px"
        ));
    }
    let _ = margin;
    let fps_arg = v["fps"].as_f64();
    let start_s = a.str("start").filter(|s| !s.is_empty());
    let end_s = a.str("end").filter(|s| !s.is_empty());
    let s = start_s
        .as_ref()
        .map(|x| time_arg(x, "--start", fps_arg))
        .unwrap_or(0.0);
    let e = if let Some(x) = &end_s {
        time_arg(x, "--end", fps_arg)
    } else if truthy(&meta["dry_run"]) {
        let e = s + PENDING_PLACEHOLDER_SECONDS;
        note(format!(
            "{input} does not exist yet, so its length is unknown: the planned graphic ends at a placeholder {} s; a real run ends it at the clip's end (or pass --end)",
            g(e)
        ));
        e
    } else {
        input_length(&meta, &input)
    };
    let picture_len = v["duration"].as_f64().filter(|d| *d != 0.0).unwrap_or(dur);
    if picture_len != 0.0 && s >= picture_len {
        die_hint(
            format!(
                "--start {} is at or after the end of the video ({picture_len:.3} s): nothing would be drawn",
                g(s)
            ),
            "give a --start inside the clip",
        );
    }
    if e <= s {
        die("--end must be after --start");
    }
    let en = format!(
        "enable='{}'",
        window_expr_checked(Some(s), Some(e), &meta, false)
    );
    let base = w.min(h) as f64 * scale;
    let rate = source_rate(&meta, 1).text;
    let mut filters: Vec<String> = vec![];
    let mut boxes: Vec<Boxed> = vec![];
    let mut layers: Vec<(String, String)> = vec![];
    let mut converted: Vec<String> = vec![];

    let layer_at = |x: &str, y: i64, enable: &str| -> String {
        let window = enable["enable=".len()..].trim_matches('\'');
        format!(
            "x={}:y={y}",
            windowed_overlay_x(x.trim_matches('\''), window)
        )
    };
    let layer_src = |converted: &mut Vec<String>,
                     colour: &str,
                     alpha: f64,
                     bw: i64,
                     bh: i64,
                     left: i64,
                     top: i64|
     -> String {
        let conv = if line.is_some() || draws_chroma(&[colour], &meta) {
            rgb_chain_to_bt709(&meta, "yuva420p")
        } else {
            String::new()
        };
        if !conv.is_empty() {
            converted.push(colour.to_string());
        }
        let edge = if left != 0 || top != 0 {
            format!(",pad={}:{}:{left}:{top}:color=black@0", bw + left, bh + top)
        } else {
            String::new()
        };
        format!(
            "color=c=0x{colour}{}:s={bw}x{bh}:r={rate},format=rgba{edge}{conv}",
            if alpha < 1.0 {
                format!("@{}", g(alpha))
            } else {
                String::new()
            }
        )
    };
    let fade_s = 0.3f64.min((e - s) / 2.0);
    let fade_a = format!(
        "max(0,min(1,if(lt(t,{s:.3}+{fs}),(t-{s:.3})/{fs},if(gt(t,{e:.3}-{fs}),({e:.3}-t)/{fs},1))))",
        fs = g(fade_s)
    );
    let fade_ms = (
        (fade_s * 1000.0).round_ties_even() as i64,
        (fade_s * 1000.0).round_ties_even() as i64,
    );

    // which renderer draws the text: libass when asked for, for a script whose marks drawtext
    // cannot put in place, for emoji, and for the second pass of an auto run whose drawtext labels
    // came out multi-line on FFmpeg 8.0-8.0.1/8.1.0
    let shaping = script_in_text(&joined, needs_shaping);
    let emoji_assets_flag = a.str("emoji_assets");
    let emoji_assets = resolve_emoji_assets(
        emoji_assets_flag.as_deref().filter(|f| !f.is_empty()),
        if has_brand { Some(&brand) } else { None },
    );
    let explicit_font = font_file_arg.clone().or(brand_font_file.clone());
    let dir_of = |f: &str| crate::runner::dirname(&crate::runner::abspath(f));
    let letters: Vec<char> = joined.chars().collect();
    let clusters: Vec<Vec<char>> = emoji_clusters(&letters).into_iter().map(|c| c.1).collect();
    let mut drawn = Emoji::new(&clusters);
    let asked_emoji = a.str("emoji").unwrap();
    if !clusters.is_empty() {
        let fonts = explicit_font.as_deref().map(dir_of);
        let support = emoji::support(emoji_assets.as_deref(), fonts.as_deref());
        drawn.ask(&asked_emoji, support);
    }
    if text_render == "drawtext"
        && let Some(script) = shaping
    {
        die_with(
            "input",
            format!(
                "{} text {}: drop --text-render drawtext to render it through libass, or draw it with ffmpeg-skill caption",
                language_name(script),
                shaping_refusal(script)
            ),
            DieOpts::default(),
        );
    }
    let through_libass = shaping.is_some() || drawn.mode == Some("png");
    let mut ass = text_render == "ass" || force_ass || (text_render == "auto" && through_libass);
    if !clusters.is_empty() {
        ass = drawn.settle(&asked_emoji, ass, text_render == "auto");
        if drawn.mode == Some("none") {
            let words = letters.iter().filter(|c| char_script(**c) != "emoji");
            if words.collect::<String>().chars().all(ws) {
                if asked_emoji == "none" {
                    die_with(
                        "input",
                        "the template's text is nothing but emoji, and --emoji none leaves those out: nothing would be drawn",
                        DieOpts::default(),
                    );
                }
                die_with(
                    "input",
                    format!(
                        "the template's text is nothing but emoji and this machine can draw none of them (no glyph, no --emoji-assets DIR): that frame would be blank, which is not a delivery -- {EMOJI_ASSET_HINT}"
                    ),
                    DieOpts::default(),
                );
            }
            for t in [
                &mut name,
                &mut title,
                &mut subtitle,
                &mut text_arg,
                &mut top,
                &mut bottom,
            ] {
                *t = t
                    .take()
                    .map(|t| emoji::words_only(&t))
                    .filter(|t| !t.is_empty());
            }
            if let Some(support) = &drawn.support {
                support.say_left_out(drawn.count, drawn.left_out);
            }
        }
    }
    let route = if ass { "ass" } else { "drawtext" };
    // ass_font_family(): what libass is asked for by name
    let ass_font: Option<String> = if !ass {
        None
    } else if let Some(ex) = &explicit_font {
        font_family_of_file(ex)
            .or(font.clone())
            .or(brand["font"].as_str().map(str::to_string))
    } else if let Some((_, family)) = &script_face {
        Some(family.clone())
    } else {
        Some(asked.clone())
    };
    let mut elements: Vec<El> = vec![];
    let (wf, hf) = (w as f64, h as f64);
    let wrap_mode = a.str("wrap").unwrap();
    let mut sliced: Vec<usize> = vec![];
    let mut wrapped = |text: &str, size_px: i64, frac: f64| -> String {
        if text.is_empty() || size_px == 0 {
            return text.to_string();
        }
        let max_em = (w as f64 * frac) / size_px as f64;
        if max_em <= 0.0 {
            return text.to_string();
        }
        let mut out: Vec<String> = vec![];
        for para in text.split('\n') {
            if is_blank(para) {
                out.push(para.to_string());
            } else {
                out.extend(wrap_text(
                    para,
                    max_em,
                    &wrap_mode,
                    lang.as_deref(),
                    true,
                    &mut sliced,
                ));
            }
        }
        out.join("\n")
    };
    let lines_of = |text: &str| -> i64 {
        let t = text.replace("\r\n", "\n").replace('\r', "\n");
        (t.trim_end_matches('\n').split('\n').count() as i64).max(1)
    };
    let block_h = |text: &str, size_px: i64| -> i64 {
        size_px + (lines_of(text) - 1) * (size_px as f64 * 1.2) as i64
    };
    let chip_frac = |left: i64, right: i64, pad: i64| -> f64 {
        let usable = w - left - right - 2 * pad;
        if w != 0 {
            0.1f64.max(SAFE_WIDTH_FRACTION.min(usable as f64 / w as f64))
        } else {
            SAFE_WIDTH_FRACTION
        }
    };
    let mut fill_box = |filters: &mut Vec<String>, b: Boxed| {
        filters.push(format!("{BOX}{}", boxes.len()));
        boxes.push(b);
    };

    let mut fc: Vec<String> = vec![];
    if 0 < w.min(h) && w.min(h) < 64 {
        die(format!(
            "the frame is {w}x{h}; the templates are sized from it and need at least 64 px on the short side"
        ));
    }
    let center = ":text_align=C";
    match template.as_str() {
        "lower-third" => {
            let Some(nm) = name.take() else {
                die("lower-third needs --name")
            };
            let h1 = (base * 0.055) as i64;
            let h2 = (base * 0.038) as i64;
            let pad = (base * 0.02) as i64;
            let tx_pad = (base * 0.035) as i64;
            let room = w - m_left - m_right;
            let lt_frac = if w != 0 {
                0.1f64.max(1.0f64.min((room - 2 * tx_pad) as f64 / w as f64))
            } else {
                SAFE_WIDTH_FRACTION
            };
            let lt_name = wrapped(&nm, h1, lt_frac);
            let lt_title = title.take().map(|t| wrapped(&t, h2, lt_frac));
            let mut widest = f64::NEG_INFINITY;
            for ln in lt_name.split('\n') {
                widest = widest.max(width_em(ln) * h1 as f64);
            }
            for ln in lt_title.as_deref().unwrap_or("").split('\n') {
                widest = widest.max(width_em(ln) * h2 as f64);
            }
            let name_h = block_h(&lt_name, h1);
            let bar_h = name_h
                + lt_title
                    .as_ref()
                    .filter(|t| !t.is_empty())
                    .map(|t| block_h(t, h2) + pad)
                    .unwrap_or(0)
                + pad * 2;
            let bar_w = 1i64
                .max(room.min(((base * 0.62) as i64).max((widest + 0.999) as i64 + 2 * tx_pad)));
            let y0 = h - m_bottom - bar_h;
            let (mut in_s, mut out_s) = (
                0.4f64.min((e - s) * 4.0 / 7.0),
                0.3f64.min((e - s) * 3.0 / 7.0),
            );
            if in_s + out_s >= e - s {
                let meet = ((s + in_s) * 100.0).round_ties_even() / 100.0;
                if s < meet && meet < e {
                    (in_s, out_s) = (meet - s, e - meet);
                }
            }
            let x_expr = format!(
                "if(lt(t,{s:.3}+{i}),-{bar_w}+({bar_w}+{m_left})*((t-{s:.3})/{i}),if(gt(t,{e:.3}-{o}),{m_left}-({bar_w}+{m_left})*(1-({e:.3}-t)/{o}),{m_left}))",
                i = g(in_s),
                o = g(out_s)
            );
            fc.push(format!(
                "{}[bar]",
                layer_src(&mut converted, &bg, 0.85, bar_w, bar_h, 0, 0)
            ));
            fc.push(format!(
                "{}[acc]",
                layer_src(
                    &mut converted,
                    &primary,
                    1.0,
                    (base * 0.012) as i64,
                    bar_h,
                    0,
                    0
                )
            ));
            fc.push(format!(
                "[0:v][bar]overlay={}:eof_action=pass[v1]",
                layer_at(&x_expr, y0, &en)
            ));
            fc.push(format!(
                "[v1][acc]overlay={}:eof_action=pass[v2]",
                layer_at(&x_expr, y0, &en)
            ));
            let tx = format!("({x_expr})+{tx_pad}");
            let (x_rest, x_off) = (m_left + tx_pad, -bar_w + tx_pad);
            let mut draws = vec![];
            for (text, fs, colour, ty) in [
                (Some(lt_name.clone()), h1, text_c.clone(), y0 + pad),
                (
                    lt_title.clone(),
                    h2,
                    primary.clone(),
                    y0 + pad + name_h + fdiv(pad, 2),
                ),
            ] {
                let Some(text) = text.filter(|t| !t.is_empty()) else {
                    continue;
                };
                draws.push(format!(
                    "drawtext={}:{fo}:fontsize={fs}:fontcolor={}:x='{tx}':y={ty}:{en}",
                    drawtext_text_opts(&text),
                    ff_color(&colour, 1.0)
                ));
                if ass {
                    // the same three phases the bar itself slides through, as \move Dialogues
                    let el = El {
                        text: text.clone(),
                        size: fs as f64,
                        color: colour.clone(),
                        font: ass_font.clone(),
                        align: 7,
                        x: x_rest as f64,
                        y: ty as f64,
                        outline: 1.0f64.max(fs as f64 / 16.0),
                        outline_color: "000000".into(),
                        x_expr: Some(tx.clone()),
                        ..Default::default()
                    };
                    let (xr, xo, tyf) = (x_rest as f64, x_off as f64, ty as f64);
                    elements.push(El {
                        start: s,
                        end: s + in_s,
                        move_: Some([xo, tyf, xr, tyf, 0.0, (in_s * 1000.0).round_ties_even()]),
                        ..el.clone()
                    });
                    if e - out_s > s + in_s {
                        elements.push(El {
                            start: s + in_s,
                            end: e - out_s,
                            ..el.clone()
                        });
                    }
                    elements.push(El {
                        start: e - out_s,
                        end: e,
                        move_: Some([xr, tyf, xo, tyf, 0.0, (out_s * 1000.0).round_ties_even()]),
                        ..el
                    });
                }
            }
            if ass {
                fc.push("[v2]null[vout]".into());
            } else {
                fc.push(format!("[v2]{TEXT}[vout]"));
                filters.extend(draws);
            }
        }
        "title" => {
            let Some(tt) = title.take() else {
                die("title needs --title")
            };
            let h1 = (base * 0.11) as i64;
            let h2 = (base * 0.045) as i64;
            let title_t = wrapped(&tt, h1, SAFE_WIDTH_FRACTION);
            let sub_t = subtitle
                .take()
                .map(|t| wrapped(&t, h2, SAFE_WIDTH_FRACTION));
            let sub_t = sub_t.filter(|t| !t.is_empty());
            fill_box(
                &mut filters,
                Boxed {
                    colour: bg.clone(),
                    alpha: 0.55,
                    geo: "x=0:y=0:w=iw:h=ih".into(),
                    x: 0,
                    y: 0,
                    w,
                    h,
                    enable: en.clone(),
                    x_expr: None,
                },
            );
            let title_h = block_h(&title_t, h1);
            let sub_y = fdiv(title_h, 2) + (base * 0.03) as i64;
            let sub_extra = sub_t.as_ref().map(|t| block_h(t, h2) - h2).unwrap_or(0);
            let tall = title_h
                + sub_t
                    .as_ref()
                    .map(|t| sub_y - fdiv(title_h, 2) + block_h(t, h2))
                    .unwrap_or(0);
            if tall > h {
                note(format!(
                    "the wrapped title{} are about {tall} px tall, taller than the {h} px frame: the lines past its edges are not drawn -- shorten the text or lower --scale",
                    if sub_t.is_some() { " and subtitle" } else { "" }
                ));
            }
            let drawing = format!(
                "drawtext={}:{fo}:fontsize={h1}:fontcolor={}{center}:x=(w-text_w)/2:y=(h-text_h)/2-{}:alpha='{fade_a}':{en}",
                drawtext_text_opts(&title_t),
                ff_color(&text_c, 1.0),
                if sub_t.is_some() { h2 } else { 0 }
            );
            if ass {
                elements.push(El {
                    text: title_t.clone(),
                    size: h1 as f64,
                    color: text_c.clone(),
                    font: ass_font.clone(),
                    align: 5,
                    x: wf / 2.0,
                    y: hf / 2.0 - if sub_t.is_some() { h2 as f64 } else { 0.0 },
                    outline: 1.0f64.max(h1 as f64 / 20.0),
                    outline_color: "000000".into(),
                    start: s,
                    end: e,
                    fade: Some(fade_ms),
                    ..Default::default()
                });
            } else {
                filters.push(drawing);
            }
            let (acc_w, acc_h) = ((base * 0.12) as i64, 2i64.max((base * 0.006) as i64));
            fill_box(
                &mut filters,
                Boxed {
                    colour: primary.clone(),
                    alpha: 1.0,
                    geo: format!(
                        "x=(iw-{acc_w})/2:y=(ih)/2+{}:w={acc_w}:h={acc_h}",
                        fdiv(title_h, 2)
                    ),
                    x: fdiv(w - acc_w, 2),
                    y: fdiv(h, 2) + fdiv(title_h, 2),
                    w: acc_w,
                    h: acc_h,
                    enable: en.clone(),
                    x_expr: None,
                },
            );
            if let Some(st) = &sub_t {
                let drawing = format!(
                    "drawtext={}:{fo}:fontsize={h2}:fontcolor={}{center}:x=(w-text_w)/2:y=(h-text_h)/2+{}:alpha='{fade_a}':{en}",
                    drawtext_text_opts(st),
                    ff_color(&primary, 1.0),
                    sub_y + fdiv(sub_extra, 2)
                );
                if ass {
                    elements.push(El {
                        text: st.clone(),
                        size: h2 as f64,
                        color: primary.clone(),
                        font: ass_font.clone(),
                        align: 5,
                        x: wf / 2.0,
                        y: hf / 2.0 + (sub_y + fdiv(sub_extra, 2)) as f64,
                        outline: 1.0f64.max(h2 as f64 / 20.0),
                        outline_color: "000000".into(),
                        start: s,
                        end: e,
                        fade: Some(fade_ms),
                        ..Default::default()
                    });
                } else {
                    filters.push(drawing);
                }
            }
        }
        "chapter" | "bug" => {
            let Some(tt) = title.take() else {
                die(format!("{template} needs --title"))
            };
            let chapter = template == "chapter";
            let pos = a.str("position").unwrap_or_else(|| {
                if chapter {
                    "bottom-left".into()
                } else {
                    "top-right".into()
                }
            });
            let fs = (base * if chapter { 0.04 } else { 0.032 }) as i64;
            let (padx, pady) = ((fs as f64 * 0.6) as i64, (fs as f64 * 0.35) as i64);
            let chip_t = wrapped(&tt, fs, chip_frac(m_left, m_right, padx));
            let xe = if pos.contains("left") {
                format!("{m_left}")
            } else {
                format!("w-text_w-{m_right}")
            };
            let ye = if pos.contains("top") {
                format!("{m_top}")
            } else {
                format!("h-text_h-{m_bottom}")
            };
            let box_color = if chapter {
                ff_color(&primary, 0.9)
            } else {
                ff_color(&bg, 0.7)
            };
            let txt_color = ff_color(if chapter { &bg } else { &text_c }, 1.0);
            let drawing = format!(
                "drawtext={}:{fo}:fontsize={fs}:fontcolor={txt_color}:x={xe}:y={ye}:box=1:boxcolor={box_color}:boxborderw={pady}|{padx}:alpha='{fade_a}':{en}",
                drawtext_text_opts(&chip_t)
            );
            if ass {
                let box_hex = if chapter { &primary } else { &bg };
                let (left, topp) = (pos.contains("left"), pos.contains("top"));
                elements.push(El {
                    text: chip_t.clone(),
                    size: fs as f64,
                    color: if chapter { bg.clone() } else { text_c.clone() },
                    font: ass_font.clone(),
                    align: corner_align(left, topp),
                    x: if left { m_left } else { w - m_right } as f64,
                    y: if topp { m_top } else { h - m_bottom } as f64,
                    boxed: true,
                    box_color: Some(box_hex.clone()),
                    box_alpha: if chapter { 0x19 } else { 0x4C },
                    outline: pady as f64,
                    outline_color: box_hex.clone(),
                    start: s,
                    end: e,
                    fade: Some(fade_ms),
                    ..Default::default()
                });
            } else {
                filters.push(drawing);
            }
        }
        "progress" => {
            let bh = 3i64.max((base * 0.008) as i64);
            fc.push(format!(
                "{}[pb]",
                layer_src(&mut converted, &primary, 1.0, w, bh, 0, 0)
            ));
            if draws_chroma(&[&bg], &meta) || line.is_some() || !overlay_format(&meta).is_empty() {
                fc.push(format!(
                    "{}[pbg]",
                    layer_src(&mut converted, &bg, 0.5, w, bh, 0, (h - bh).rem_euclid(2))
                ));
                fc.push(format!(
                    "[0:v][pbg]overlay={}:eof_action=pass[v1]",
                    layer_at("0", fdiv(h - bh, 2) * 2, &en)
                ));
            } else {
                fc.push(format!(
                    "[0:v]drawbox=x=0:y=ih-{bh}:w=iw:h={bh}:color={}:t=fill:{en}[v1]",
                    ff_color(&bg, 0.5)
                ));
            }
            fc.push(format!(
                "[v1][pb]overlay={}:eof_action=pass[vout]",
                layer_at(
                    &format!("-w+w*min(1,max(0,(t-{s:.3})/{:.3}))", e - s),
                    h - bh,
                    &en
                )
            ));
        }
        "sticker" => {
            let Some(tt) = text_arg.take() else {
                die("sticker needs --text")
            };
            let pos = a.str("position").unwrap_or_else(|| "top-right".into());
            let fs = (base * 0.05) as i64;
            let (padx, pady) = ((fs as f64 * 0.7) as i64, (fs as f64 * 0.45) as i64);
            let rise = (fs as f64 * 0.5) as i64;
            let pop_s = 0.25f64.min(fade_s);
            let pop = format!("max(0,min(1,(t-{s:.3})/{}))", g(pop_s));
            let xe = if pos.contains("left") {
                format!("{m_left}")
            } else {
                format!("w-text_w-{m_right}")
            };
            let ye = if pos.contains("top") {
                format!("{m_top}+{rise}*(1-{pop})")
            } else {
                format!("h-text_h-{m_bottom}+{rise}*(1-{pop})")
            };
            let alpha = format!("min({pop},{fade_a})");
            let sticker_text = wrapped(&tt, fs, chip_frac(m_left, m_right, padx));
            let drawing = format!(
                "drawtext={}:{fo}:fontsize={fs}:fontcolor={}:x={xe}:y='{ye}':box=1:boxcolor={}:boxborderw={pady}|{padx}:alpha='{alpha}':{en}",
                drawtext_text_opts(&sticker_text),
                ff_color(&bg, 1.0),
                ff_color(&primary, 0.95)
            );
            if ass {
                let (left, topp) = (pos.contains("left"), pos.contains("top"));
                let y_rest = if topp { m_top } else { h - m_bottom };
                let y_start = y_rest + rise;
                let xx = if left { m_left } else { w - m_right } as f64;
                let pop_ms = (pop_s * 1000.0).round_ties_even();
                elements.push(El {
                    text: sticker_text.clone(),
                    size: fs as f64,
                    color: bg.clone(),
                    font: ass_font.clone(),
                    align: corner_align(left, topp),
                    x: xx,
                    y: y_rest as f64,
                    boxed: true,
                    box_color: Some(primary.clone()),
                    box_alpha: 0x0D,
                    outline: pady as f64,
                    outline_color: primary.clone(),
                    start: s,
                    end: e,
                    fade: Some((pop_ms as i64, 250.min(fade_ms.1))),
                    move_: Some([xx, y_start as f64, xx, y_rest as f64, 0.0, pop_ms]),
                    ..Default::default()
                });
            } else {
                filters.push(drawing);
            }
        }
        "hook" => {
            let Some(tt) = title.take() else {
                die("hook needs --title")
            };
            let duration = a.float("duration").unwrap_or(3.0);
            if duration <= 0.0 {
                die(format!("--duration must be > 0, got {}", g(duration)));
            }
            let he = e.min(s + duration);
            let hen = format!(
                "enable='{}'",
                window_expr_checked(Some(s), Some(he), &meta, false)
            );
            let h1 = (base * 0.085) as i64;
            let bar_h = 3i64.max((base * 0.01) as i64);
            let hook_title = wrapped(&tt, h1, SAFE_WIDTH_FRACTION);
            let band_h = h.min(
                ((base * 0.30) as i64).max(block_h(&hook_title, h1) + (h1 as f64 * 0.7) as i64),
            );
            let y0 = fdiv(h - band_h, 2);
            fill_box(
                &mut filters,
                Boxed {
                    colour: bg.clone(),
                    alpha: 0.78,
                    geo: format!("x=0:y={y0}:w=iw:h={band_h}"),
                    x: 0,
                    y: y0,
                    w,
                    h: band_h,
                    enable: hen.clone(),
                    x_expr: None,
                },
            );
            let drawing = format!(
                "drawtext={}:{fo}:fontsize={h1}:fontcolor={}{center}:x=(w-text_w)/2:y=(h-text_h)/2:{hen}",
                drawtext_text_opts(&hook_title),
                ff_color(&text_c, 1.0)
            );
            if ass {
                elements.push(El {
                    text: hook_title.clone(),
                    size: h1 as f64,
                    color: text_c.clone(),
                    font: ass_font.clone(),
                    align: 5,
                    x: wf / 2.0,
                    y: hf / 2.0,
                    outline: 1.0f64.max(h1 as f64 / 20.0),
                    outline_color: "000000".into(),
                    start: s,
                    end: he,
                    ..Default::default()
                });
            } else {
                filters.push(drawing);
            }
            let span = 0.001f64.max(he - s);
            fill_box(
                &mut filters,
                Boxed {
                    colour: primary.clone(),
                    alpha: 1.0,
                    geo: format!("x=0:y=0:w='iw*max(0,1-(t-{s:.3})/{span:.3})':h={bar_h}"),
                    x: 0,
                    y: 0,
                    w,
                    h: bar_h,
                    enable: hen.clone(),
                    x_expr: Some(format!("'-W*min(1,max(0,(t-{s:.3})/{span:.3}))'")),
                },
            );
        }
        "meme" => {
            if top.is_none() && bottom.is_none() {
                die("meme needs --top and/or --bottom");
            }
            let fs = (base * 0.09) as i64;
            let bw = 2i64.max((fs as f64 / 12.0) as i64);
            let (white, black) = (ff_color("FFFFFF", 1.0), ff_color("000000", 1.0));
            for (text, y, is_top) in [
                (top.take(), format!("{m_top}"), true),
                (bottom.take(), format!("h-text_h-{m_bottom}"), false),
            ] {
                let Some(text) = text else { continue };
                let meme_line = wrapped(&text.to_uppercase(), fs, SAFE_WIDTH_FRACTION);
                let drawing = format!(
                    "drawtext={}:{fo}:fontsize={fs}:fontcolor={white}:borderw={bw}:bordercolor={black}{center}:x=(w-text_w)/2:y={y}:{en}",
                    drawtext_text_opts(&meme_line)
                );
                if ass {
                    elements.push(El {
                        text: meme_line.clone(),
                        size: fs as f64,
                        color: "FFFFFF".into(),
                        font: ass_font.clone(),
                        bold: true,
                        align: if is_top { 8 } else { 2 },
                        x: wf / 2.0,
                        y: if is_top { m_top } else { h - m_bottom } as f64,
                        outline: bw as f64,
                        outline_color: "000000".into(),
                        start: s,
                        end: e,
                        ..Default::default()
                    });
                } else {
                    filters.push(drawing);
                }
            }
        }
        "countdown" => {
            let n = a.int("count_from").unwrap_or(5) as i64;
            let seg = (e - s) / (n + 1) as f64;
            let fs = (base * 0.32) as i64;
            for k in (0..=n).rev() {
                let ks = s + (n - k) as f64 * seg;
                let ke = ks + seg;
                let pulse = format!("1-0.15*min(1,(t-{ks:.3})/{:.3})", seg * 0.5);
                let drawing = format!(
                    "drawtext=text='{k}':{fo}:fontsize={fs}:fontcolor={}:borderw={}:bordercolor={}:x=(w-text_w)/2:y=(h-text_h)/2:alpha='{pulse}':enable='{}'",
                    ff_color(&primary, 1.0),
                    2i64.max(fdiv(fs, 40)),
                    ff_color(&bg, 1.0),
                    window_expr_checked(Some(ks), Some(ke), &meta, k > 0)
                );
                if ass {
                    elements.push(El {
                        text: k.to_string(),
                        size: fs as f64,
                        color: primary.clone(),
                        font: ass_font.clone(),
                        align: 5,
                        x: wf / 2.0,
                        y: hf / 2.0,
                        outline: 2i64.max(fdiv(fs, 40)) as f64,
                        outline_color: bg.clone(),
                        start: ks,
                        end: ke,
                        scale_t: Some([0.0, seg * 500.0, 115.0]),
                        ..Default::default()
                    });
                } else {
                    filters.push(drawing);
                }
            }
        }
        _ => unreachable!(),
    }

    // FFmpeg 8.0, 8.0.1 and 8.1 draw the font's missing-glyph box at the end of every line but
    // the last of a multi-line drawtext (and widen text_w by it). Every template lays out the same
    // elements for libass, so an auto run whose labels came out multi-line is laid out again on
    // that route; a pinned drawtext run says so.
    if route == "drawtext" && drawtext_draws_newline_glyph() && pending_multiline() {
        if text_render == "auto" && !force_ass {
            info(
                "multi-line text: this ffmpeg's drawtext draws a box at each line break (FFmpeg 8.0-8.0.1 and 8.1.0; fixed in 8.0.2/8.1.1), so it is rendered through libass",
            );
            crate::state::st()
                .pending_files
                .retain(|(p, _)| !crate::os::basename(p).starts_with("t_"));
            return run(a, opts, true);
        }
        warn(
            "this ffmpeg's drawtext draws a box at each line break of a multi-line label (FFmpeg 8.0-8.0.1 and 8.1.0; fixed in 8.0.2/8.1.1): drop --text-render drawtext to render it through libass, or upgrade FFmpeg",
            "drawtext_newline_glyph",
            vec![("text_render", json!("drawtext"))],
        );
    }

    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| match line {
            Some(l) => default_output_ext(&input, "gfx", l.default_ext()),
            None => default_output(&input, "gfx"),
        });
    let guarded: Vec<String> = [brand_path.clone(), font_file.clone()]
        .into_iter()
        .flatten()
        .filter(|q| !q.is_empty())
        .collect();
    refuse_output_is_input(&output, &guarded, "the result would replace the source");
    let ass_fonts_dir = explicit_font
        .as_deref()
        .or(script_face.as_ref().map(|f| f.0.as_str()))
        .map(dir_of);
    let mut ass_path: Option<String> = None;
    let mut held: Vec<Held> = vec![];
    let mut head: Vec<String> = vec![];
    if ass {
        let scale_em = a.float("emoji_scale").unwrap_or(1.0);
        let share = emoji::em_share(font_used["file"].as_str());
        let mut pictures = Pictures::new(emoji_assets.as_deref());
        for (i, el) in elements.iter_mut().enumerate() {
            el.box_px = emoji::side(el.size, scale_em, share);
            if drawn.mode == Some("png") {
                let found = hold_emoji(
                    el,
                    format!("E{i}"),
                    &mut drawn,
                    &mut pictures,
                    (scale_em, share),
                    (s, e),
                );
                // a line that slides is three elements on one path, and its pictures are laid once
                let again = |h: &Held| h.slides.is_some() && held.iter().any(|o| o.text == h.text);
                held.extend(found.filter(|h| !again(h)));
            }
        }
        let count = held.iter().map(|h| h.pictures.len()).sum();
        emoji::refuse_too_many(count, a.int("emoji_max").unwrap_or(60));
        if let Some(support) = &drawn.support {
            support.say_missing(&drawn.missing);
        }
        let path = a
            .str("write_ass")
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| format!("{}_gfx.ass", splitext_root(&output)));
        require_filter("ass", "drawing this text through libass");
        let inputs: Vec<&str> = [
            Some(input.as_str()),
            brand_path.as_deref(),
            explicit_font.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter(|q| !q.is_empty())
        .collect();
        guard_sidecar(&path, &inputs, &[&output]);
        if crate::state::st().dry_run {
            info(&format!(
                "[dry-run] would write {path} ({} text elements)",
                elements.len()
            ));
        } else {
            let (top, events) = text_overlay_ass(&elements, w, h);
            let body = [&top[..], &events].concat().join("\n");
            crate::analysis::write_sidecar(&path, &format!("\u{feff}{body}\n"));
            head = top;
            info(&format!(
                "wrote {path} ({} text elements, rendered through libass)",
                elements.len()
            ));
        }
        ass_path = Some(path);
    }

    let as_layers = line.is_some()
        || !overlay_format(&meta).is_empty()
        || boxes.iter().any(|b| draws_chroma(&[&b.colour], &meta));
    let mut drawboxes = vec![];
    for b in &boxes {
        if as_layers {
            let src = layer_src(
                &mut converted,
                &b.colour,
                b.alpha,
                b.w,
                b.h,
                b.x.rem_euclid(2),
                b.y.rem_euclid(2),
            );
            let x = b
                .x_expr
                .clone()
                .unwrap_or_else(|| (b.x - b.x.rem_euclid(2)).to_string());
            layers.push((src, layer_at(&x, b.y - b.y.rem_euclid(2), &b.enable)));
        }
        drawboxes.push(format!(
            "drawbox={}:color={}:t=fill:{}",
            b.geo,
            ff_color(&b.colour, b.alpha),
            b.enable
        ));
    }
    let filters: Vec<String> = filters
        .into_iter()
        .map(|f| match f.strip_prefix(BOX) {
            Some(i) => {
                if as_layers {
                    String::new()
                } else {
                    drawboxes[i.parse::<usize>().unwrap()].clone()
                }
            }
            None => f,
        })
        .filter(|f| !f.is_empty())
        .collect();
    let base_label = if !layers.is_empty() || !converted.is_empty() {
        layer_base_chain(&meta)
    } else {
        String::new()
    };
    let text = if filters.is_empty() {
        String::new()
    } else {
        let chain = filters.join(",");
        let colours = find_colours(&chain);
        let colours: Vec<&str> = colours.iter().map(String::as_str).collect();
        drawn_chain_full(
            &chain,
            &meta,
            &colours,
            "null",
            &meta,
            "d",
            !base_label.is_empty(),
        )
    };
    if !layers.is_empty() {
        let mut cur = "0:v".to_string();
        for (k, (src, pos)) in layers.iter().enumerate() {
            fc.push(format!("{src}[gl{k}]"));
            fc.push(format!(
                "[{cur}][gl{k}]overlay={pos}:eof_action=pass[gv{k}]"
            ));
            cur = format!("gv{k}");
        }
        fc.push(format!("[{cur}]{TEXT}[vout]"));
    }
    let text_or_null = if text.is_empty() {
        "null"
    } else {
        text.as_str()
    };
    let mut fc: Vec<String> = fc.iter().map(|c| c.replace(TEXT, text_or_null)).collect();
    if !fc.is_empty() && !base_label.is_empty() {
        let mut n = vec![format!("[0:v]{base_label}null[gbase]")];
        n.extend(fc.iter().map(|c| c.replace("[0:v]", "[gbase]")));
        fc = n;
    }
    if !fc.is_empty() && !square.is_empty() {
        let mut n = vec![format!("[0:v]{square}[gsq]")];
        n.extend(fc.iter().map(|c| c.replace("[0:v]", "[gsq]")));
        fc = n;
    }
    // drawn on an alpha plane at 4:4:4, and otherwise as deep as the picture is
    let of = match line {
        Some(_) => ":format=yuv444".to_string(),
        None => overlay_format(&meta),
    };
    if !of.is_empty() {
        fc = fc
            .iter()
            .map(|c| c.replace(":eof_action=pass", &format!(":eof_action=pass{of}")))
            .collect();
    }
    let mut finish = String::new();
    let mut square = square;
    if let Some(l) = line {
        let first = alpha::source_format(&meta);
        if !fc.is_empty() {
            let mut n = vec![format!("[0:v]{first}[ka0]")];
            n.extend(fc.iter().map(|c| c.replace("[0:v]", "[ka0]")));
            fc = n;
        }
        square = match square.is_empty() {
            true => first,
            false => format!("{first},{square}"),
        };
        finish = alpha::finish_chain(l, a.str("alpha_mode").as_deref(), &meta, false);
    }

    let layers = emoji::laid(
        &held,
        &Script {
            head: &head,
            frame: (w, h),
            fonts_dir: ass_fonts_dir.as_deref(),
            shaping: false,
        },
    );
    let mut cmd = ffmpeg_base();
    if line.is_some() {
        cmd.extend(alpha::decoder_args(&meta, &input));
    }
    cmd.extend(["-i".into(), input.clone()]);
    let mut last = "vtxt";
    if let Some(path) = &ass_path {
        let mut chains: Vec<String> = if fc.is_empty() {
            vec![format!(
                "[0:v]{}{text_or_null}[vout]",
                if square.is_empty() {
                    String::new()
                } else {
                    format!("{square},")
                }
            )]
        } else {
            fc.clone()
        };
        let mut vf = format!("ass=filename={}", escape_filter_path(path));
        if let Some(d) = &ass_fonts_dir {
            vf.push_str(&format!(":fontsdir={}", escape_filter_path(d)));
        }
        if line.is_some() {
            vf.push_str(":alpha=1");
        }
        let mut colours: Vec<&str> = vec![];
        for el in &elements {
            colours.push(&el.color);
            colours.push(&el.outline_color);
            if let Some(b) = &el.box_color {
                colours.push(b);
            }
        }
        let vf = drawn_chain_full(
            &vf,
            &meta,
            &colours,
            "null",
            &meta,
            "d",
            !base_label.is_empty(),
        );
        chains.push(format!("[vout]{vf}[vtxt]"));
        let (laid, inputs) = emoji::filter_chain(
            &layers,
            &Onto {
                base: "vtxt",
                out: "vfinal",
                first_input: 1,
                to_yuv: &rgb_chain_to_bt709(&meta, "yuva420p"),
                base_chain: &layer_base_chain(&meta),
                overlay_opts: &of,
            },
        );
        cmd.extend(inputs.into_iter().flatten());
        if !laid.is_empty() {
            chains.extend(laid);
            last = "vfinal";
        }
        if !finish.is_empty() {
            chains.push(format!("[{last}]{finish}[ka_v]"));
            last = "ka_v";
        }
        cmd.extend([
            "-filter_complex".into(),
            cfr_at_input(&chains.join(";"), &meta, None, "[0:v]", None),
            "-map".into(),
            format!("[{last}]"),
            "-map".into(),
            format!("0:a:{audio_stream}?"),
        ]);
    } else if !fc.is_empty() {
        let mut out = "[vout]";
        if !finish.is_empty() {
            fc.push(format!("[vout]{finish}[ka_v]"));
            out = "[ka_v]";
        }
        cmd.extend([
            "-filter_complex".into(),
            cfr_at_input(&fc.join(";"), &meta, None, "[0:v]", None),
            "-map".into(),
            out.into(),
            "-map".into(),
            format!("0:a:{audio_stream}?"),
        ]);
    } else {
        let mut parts = vec![&square, &text, &finish];
        parts.retain(|p| !p.is_empty());
        let vf = match (square.is_empty(), finish.is_empty()) {
            (_, false) => parts
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(","),
            (true, _) => text.clone(),
            _ => format!("{square},{text}"),
        };
        cmd.extend([
            "-vf".into(),
            with_cfr(&vf, &meta, None),
            "-map".into(),
            "0:v:0".into(),
            "-map".into(),
            format!("0:a:{audio_stream}?"),
        ]);
    }
    match line {
        Some(l) => {
            cmd.extend(l.video_args());
            crate::gpu::note_alpha(l.name);
            cmd.extend(alpha::tag_args(&meta));
        }
        None => cmd.extend(video_args(&meta, crf, &preset)),
    }
    cmd.extend(cfr_args(&meta, None));
    match line {
        _ if !truthy(&meta["audio"]) => cmd.push("-an".into()),
        Some(l) => cmd.extend(l.audio_args()),
        None => cmd.extend(kept_audio_args(&meta, &output, audio_stream)),
    }
    let dropped = run_keeping_subtitles(cmd.clone(), &output);
    let r = probe(&output, Role::Output);
    info(&format!(
        "wrote {output} ({}, {template})",
        fmt_secs(r["duration"].as_f64())
    ));
    let font_used = if ass {
        libass_font_choice(&asked, font_file.as_deref(), &script_face, false)
    } else {
        font_used
    };
    record_font_choice(&font_used);
    let mut extra: Vec<(String, Value)> = vec![
        ("template".into(), json!(template)),
        ("dropped_non_av_streams".into(), json!(dropped)),
        ("text_renderer".into(), json!(route)),
        ("script".into(), json!(script)),
        ("font_used".into(), font_used),
    ];
    if let Some(p) = &ass_path {
        extra.push(("ass".into(), json!(p)));
    }
    if let Some(mode) = drawn.mode {
        extra.push((
            "emoji".into(),
            json!({
                "mode": mode,
                "count": clusters.len(),
                "clusters": drawn.names(ass),
                "assets": emoji_assets,
                "missing": drawn.missing,
                "overlays": layers.len(),
            }),
        ));
    }
    if !sliced.is_empty() {
        extra.push(("broken_inside_word".into(), json!(sliced.len())));
    }
    if !crate::state::st().dry_run {
        let span = if template == "hook" {
            e.min(s + a.float("duration").unwrap_or(3.0))
        } else {
            e
        } - s;
        let times: Vec<f64> = [0.2, 0.5, 0.8, 0.97].iter().map(|f| s + span * f).collect();
        extra.push((
            "placement".into(),
            measure_placement(&cmd, &meta, &r["video"], &times),
        ));
    }
    // what is drawn adds to the alpha
    let mode = a.str("alpha_mode");
    let done = Done {
        line,
        mode: mode.as_deref(),
        dropped: a.flag("drop_alpha"),
        composite: true,
        ..Default::default()
    };
    alpha::report(&done, src_alpha.as_ref(), &output, &mut extra);
    let _ = py_str;
    emit(&output, extra);
}
