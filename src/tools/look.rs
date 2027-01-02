//! look: a port of ffmpeg-skill's look.py. A contact sheet (tiles sampled mid-slice, each stamped
//! with its time on the file's clock), single frames at --at times, or a --compare pair side by
//! side, as PNG; --safe shades what a platform's own UI covers, --guides outlines broadcast safe
//! areas, --ink measures the non-background pixels of each written picture. HDR and BT.2020 SDR
//! frames are converted for an SDR display, an untagged SDR picture labelled BT.709, a
//! non-square-pixel picture squared first. tests/compare.py runs both on the same inputs.

use crate::analysis::{
    PROBED_VIDEO, default_font_file, display_size, input_length, is_still_input, picture_seek,
    picture_seek_kf, run_analysis, square_pixels, square_pixels_note,
};
use crate::args::{Opt, Parsed, Ty, Val, apply_common, choice, common_plain, opt, parse, part_of};
use crate::color::{
    bt709_label_filter, bt2020_sdr_to_bt709_chain, hdr_to_sdr_chain, is_bt2020_sdr,
};
use crate::decision::{escape_filter_path, time_arg, truthy};
use crate::emit::emit;
use crate::platforms::{PLATFORM_CHOICES, frame_and_safe, resolve};
use crate::probe::{Role, probe};
use crate::py::{
    escape_drawtext, g, path_join, path_parent, path_stem, path_suffix, py_divmod, repr, round_int,
};
use crate::round_to;
use crate::runner::{
    ffmpeg_base, ffmpeg_filters, require_tool, run_ffmpeg, run_quiet, still_input_args,
};
use crate::state::{die, die_hint, info, note, record_fallback, st};
use crate::strip;
use serde_json::{Value, json};

mod lines;

const TOOL: &str = "look";
const IMAGE_EXTS: [&str; 4] = [".png", ".jpg", ".jpeg", ".webp"];
const FONT: &str = "fontcolor=white:fontsize=h/18:box=1:boxcolor=black@0.55:boxborderw=6:x=8:y=8";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--at"], "at", Ty::Append, "", Val::None),
        opt(&["--tiles"], "tiles", Ty::Str, "", Val::Str("4x3".into())),
        opt(
            &["--from"],
            "from",
            Ty::Str,
            "a sheet of what comes after this moment (default: the beginning)",
            Val::None,
        ),
        opt(
            &["--to"],
            "to",
            Ty::Str,
            "a sheet of what comes before this moment (default: the end)",
            Val::None,
        ),
        opt(
            &["--part"],
            "part",
            Ty::Str,
            "a sheet of one part: 2/4 is the second quarter, so several agents can look through a long video at the same time",
            Val::None,
        ),
        opt(
            &["--strip", "--timeline"],
            "strip",
            Ty::Flag,
            "the whole video, or the part, as one picture with time from left to right, and the moments at which something changes",
            Val::Bool(false),
        ),
        opt(
            &["--lines"],
            "lines",
            Ty::Optional("auto"),
            "one picture for every line that is spoken, with its words under it: of this subtitle file, or as they are heard (auto, the default; needs setup speech)",
            Val::None,
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "total width of the sheet / compare image in px, 2..16384 (default 1280); an --at frame is at most this wide and never enlarged",
            Val::Int(1280),
        ),
        opt(&["--compare"], "compare", Ty::Str, "", Val::None),
        opt(&["--compare-at"], "compare_at", Ty::Append, "", Val::None),
        opt(
            &["--no-timecode"],
            "no_timecode",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        {
            let mut c = choice(&["--safe"], "safe", &PLATFORM_CHOICES, "");
            c.default = Val::None;
            c
        },
        opt(&["--guides"], "guides", Ty::Str, "", Val::None),
        opt(&["--ink"], "ink", Ty::Flag, "", Val::Bool(false)),
    ];
    o.extend(common_plain());
    o
}

fn fmt_hms(sec: f64) -> String {
    let (h, rem) = py_divmod(sec, 3600.0);
    let (m, s) = py_divmod(rem, 60.0);
    format!("{:02}:{:02}:{s:06.3}", h as i64, m as i64)
}

fn timecode_filter(font_prefix: &str) -> String {
    format!("drawtext=text='%{{pts\\:hms}}':{font_prefix}{FONT}")
}

/// guide_boxes(names): the drawbox outlines and the fractions they stand for.
fn guide_boxes(names: &[String]) -> (Vec<String>, Vec<Value>) {
    let t = "max(1\\,ih/270)";
    let (mut boxes, mut described) = (vec![], vec![]);
    for name in names {
        let one = |f: f64, colour: &str| {
            let m = (1.0 - f) / 2.0;
            format!(
                "drawbox=x=iw*{}:y=ih*{}:w=iw*{}:h=ih*{}:color={colour}@0.9:t={t}",
                g(m),
                g(m),
                g(f),
                g(f)
            )
        };
        match name.as_str() {
            "action" => {
                boxes.push(one(0.93, "yellow"));
                described.push(json!({"guide": "action", "fraction": 0.93, "of": "frame"}));
            }
            "title" => {
                boxes.push(one(0.90, "cyan"));
                described.push(json!({"guide": "title", "fraction": 0.9, "of": "frame"}));
            }
            _ => {
                let w = "ih*4/3";
                boxes.push(format!(
                    "drawbox=x=(iw-{w})/2:y=0:w={w}:h=ih:color=white@0.9:t={t}"
                ));
                for (f, colour) in [(0.90, "yellow"), (0.80, "cyan")] {
                    let m = (1.0 - f) / 2.0;
                    boxes.push(format!(
                        "drawbox=x=(iw-{w})/2+{w}*{}:y=ih*{}:w={w}*{}:h=ih*{}:color={colour}@0.6:t={t}",
                        g(m),
                        g(m),
                        g(f),
                        g(f)
                    ));
                }
                described.push(json!({"guide": "4:3", "window": "centre 4:3 of the frame",
                                      "action": 0.9, "title": 0.8}));
            }
        }
    }
    (boxes, described)
}

fn refuse_past_end(t: &str, sec: f64, meta: &Value, path: &str, whose: &str) {
    if is_still_input(meta) && sec > 0.0 {
        let what = if whose.is_empty() {
            path.to_string()
        } else {
            format!("the {whose}")
        };
        die(format!(
            "--at {t} is beyond {what}, a still picture: it has one picture and no length of its own (--at 0 shows it)"
        ));
    }
    let dur = meta["duration"].as_f64().unwrap_or(0.0);
    if dur != 0.0 && sec > dur {
        let of = if whose.is_empty() {
            "the ".to_string()
        } else {
            format!("the {whose}'s ")
        };
        die(format!("--at {t} is beyond {of}duration ({dur:.2}s)"));
    }
}

fn seek(path: &str, sec: f64, meta: &Value) -> (Vec<String>, String) {
    if is_still_input(meta) {
        (vec![], String::new())
    } else {
        picture_seek(meta, on_screen(&pictures(path, meta, sec, sec), sec), None)
    }
}

/// When the pictures from `from` to `to` come up, and some before and after them.
fn pictures(path: &str, meta: &Value, from: f64, to: f64) -> Vec<f64> {
    let zero = meta["start_time"].as_f64().unwrap_or(0.0);
    // packets are not in the order of their pictures, and a stream without an index is entered a little late
    let (lo, hi) = ((zero + from - 10.0).max(0.0), zero + to + 10.0);
    let out = run_quiet(vec![
        require_tool("ffprobe"),
        "-v".into(),
        "error".into(),
        "-select_streams".into(),
        PROBED_VIDEO.into(),
        "-read_intervals".into(),
        format!("{lo:.6}%{hi:.6}"),
        "-show_entries".into(),
        "packet=pts_time".into(),
        "-of".into(),
        "csv=p=0".into(),
        path.into(),
    ]);
    let time = |l: &str| crate::state::parse_py_float(l.trim_matches(','));
    let mut all: Vec<f64> = out.stdout.split_whitespace().filter_map(time).collect();
    all.sort_by(f64::total_cmp);
    all.iter().map(|t| t - zero).collect()
}

/// The moment to ask FFmpeg for, which gives the next picture from there on. Of slides and screen recordings that
/// one may be seconds away: then it is the moment the picture that stands at `sec` came up.
fn on_screen(pictures: &[f64], sec: f64) -> f64 {
    let next = pictures.partition_point(|t| *t <= sec + 0.0005);
    let soon = pictures.get(next).is_some_and(|t| t - sec <= 0.05);
    match next.checked_sub(1).map(|i| pictures[i]) {
        Some(shown) if !soon && sec - shown > 0.0005 => (shown - 0.0005).max(0.0),
        _ => sec,
    }
}

fn half_height(half: i64, size: (i64, i64)) -> i64 {
    let (w, h) = size;
    let ratio = if w != 0 && h != 0 {
        h as f64 / w as f64
    } else {
        9.0 / 16.0
    };
    (round_int(half as f64 * ratio / 2.0) * 2).max(2)
}

fn png_size(path: &str) -> Option<(i64, i64)> {
    let out = run_analysis(
        vec![
            require_tool("ffprobe"),
            "-v".into(),
            "error".into(),
            "-select_streams".into(),
            "v:0".into(),
            "-show_entries".into(),
            "stream=width,height".into(),
            "-of".into(),
            "csv=p=0".into(),
            path.into(),
        ],
        false,
        false,
    );
    let parts: Vec<&str> = out.stdout.trim().split(',').collect();
    if parts.len() != 2 {
        return None;
    }
    let w = crate::state::parse_py_int(parts[0])?;
    let h = crate::state::parse_py_int(parts[1])?;
    Some((w as i64, h as i64))
}

fn png_pixels(path: &str, w: i64, h: i64) -> Option<Vec<u8>> {
    let out = run_analysis(
        vec![
            require_tool("ffmpeg"),
            "-v".into(),
            "error".into(),
            "-i".into(),
            path.into(),
            "-f".into(),
            "rawvideo".into(),
            "-pix_fmt".into(),
            "rgb24".into(),
            "-".into(),
        ],
        false,
        false,
    );
    (out.raw.len() as i64 >= w * h * 3).then_some(out.raw)
}

/// measure_ink(png, box): the non-background pixels of the picture (or of the box in it).
fn measure_ink(path: &str, bx: Option<(i64, i64, i64, i64)>) -> Value {
    let none = json!({"has_ink": null, "bbox": null, "ink_fraction": null, "row_bands": []});
    let Some((full_w, full_h)) = png_size(path) else {
        return none;
    };
    let Some(data) = png_pixels(path, full_w, full_h) else {
        return none;
    };
    let (bx, by, bw, bh) = match bx {
        Some((x, y, w, h)) => {
            let (x, y) = (x.max(0), y.max(0));
            (x, y, w.min(full_w - x), h.min(full_h - y))
        }
        None => (0, 0, full_w, full_h),
    };
    if bw <= 0 || bh <= 0 {
        return none;
    }
    let px = |x: i64, y: i64| -> [i64; 3] {
        let off = (((by + y) * full_w + (bx + x)) * 3) as usize;
        [data[off] as i64, data[off + 1] as i64, data[off + 2] as i64]
    };
    let margin = ((bw.min(bh) as f64 * 0.03) as i64).max(1);
    let mut border = vec![];
    let sx = (bw / 40).max(1);
    let mut x = 0;
    while x < bw {
        border.push(px(x, 0));
        border.push(px(x, bh - 1));
        x += sx;
    }
    let sy = (bh / 40).max(1);
    let mut y = 0;
    while y < bh {
        border.push(px(0, y));
        border.push(px(bw - 1, y));
        y += sy;
    }
    if border.is_empty() {
        border.push(px(0, 0));
    }
    let bg: Vec<i64> = (0..3)
        .map(|i| {
            let mut c: Vec<i64> = border.iter().map(|p| p[i]).collect();
            c.sort();
            c[c.len() / 2]
        })
        .collect();
    let threshold = 28;
    let mut lit_rows = vec![];
    let (mut min_x, mut min_y, mut max_x, mut max_y) =
        (None::<i64>, None::<i64>, None::<i64>, None::<i64>);
    let mut ink: i64 = 0;
    for y in 0..bh {
        let mut row_lit = false;
        for x in 0..bw {
            let p = px(x, y);
            if (p[0] - bg[0]).abs() > threshold
                || (p[1] - bg[1]).abs() > threshold
                || (p[2] - bg[2]).abs() > threshold
            {
                row_lit = true;
                ink += 1;
                min_x = Some(min_x.map_or(x, |m| m.min(x)));
                max_x = Some(max_x.map_or(x, |m| m.max(x)));
                min_y = Some(min_y.map_or(y, |m| m.min(y)));
                max_y = Some(max_y.map_or(y, |m| m.max(y)));
            }
        }
        if row_lit {
            lit_rows.push(y);
        }
    }
    let mut bands: Vec<[i64; 2]> = vec![];
    for y in lit_rows {
        match bands.last_mut() {
            Some(b) if y - b[1] <= margin => b[1] = y,
            _ => bands.push([y, y]),
        }
    }
    let has = min_x.is_some();
    json!({
        "has_ink": has,
        "bbox": if has { json!([min_x, min_y, max_x, max_y]) } else { Value::Null },
        "ink_fraction": round_to(ink as f64 / (bw * bh) as f64, 4),
        "row_bands": bands,
    })
}

/// display_conversion(meta, what): the chain that shows the frames on an SDR BT.709 display.
fn display_conversion(meta: &Value, what: &str) -> String {
    let v = &meta["video"];
    if !truthy(&v["bt2020_or_hdr"]) {
        return String::new();
    }
    if is_bt2020_sdr(v) {
        info(&format!(
            "BT.2020 SDR {what}: frames are converted to BT.709 for display"
        ));
        return bt2020_sdr_to_bt709_chain(v);
    }
    info(&format!(
        "HDR {what}: frames are tone-mapped to SDR for display"
    ));
    let mut v2 = v.clone();
    if !truthy(&v["color_transfer"]) {
        v2["color_transfer"] = json!("arib-std-b67");
    }
    hdr_to_sdr_chain(&v2, "hable", 1000.0, 0.0)
}

fn comma(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("{s},")
    }
}

/// The stretch the sheet shows, from and to in seconds: `--from` and `--to`, or a `--part` of all of it.
fn stretch(a: &Parsed, seconds: f64, fps: f64) -> (f64, f64) {
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let at = |flag: &str, t: String| time_arg(&t, flag, Some(fps).filter(|f| *f > 0.0));
    let from = text("from").map_or(0.0, |t| at("--from", t));
    let to = text("to").map_or(seconds, |t| at("--to", t)).min(seconds);
    if from >= to {
        die_hint(
            format!(
                "there is nothing between {from:.2} s and {to:.2} s: the video is {seconds:.2} s long"
            ),
            "--from 1:00 --to 2:00",
        );
    }
    let Some(part) = text("part") else {
        return (from, to);
    };
    let (k, n) = part_of(&part);
    let each = (to - from) / n as f64;
    let end = if k == n { to } else { from + each * k as f64 };
    (from + each * (k - 1) as f64, end)
}

/// What the name of a sheet says about the part it shows: each has a file of its own, as they may be made at
/// the same time.
fn part_name(a: &Parsed, whole: bool, (from, to): (f64, f64)) -> String {
    match a.str("part").filter(|p| !p.is_empty()) {
        Some(p) => {
            let (k, n) = part_of(&p);
            format!("_{k}of{n}")
        }
        None if !whole => format!("_{}-{}s", g(from.round()), g(to.round())),
        None => String::new(),
    }
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let input = a.input.clone();
    let output = a.str("output").filter(|o| !o.is_empty());
    let at = a.list("at");
    let at_given = matches!(a.get("at"), Val::List(_));
    let compare = a.str("compare").filter(|c| !c.is_empty());
    let compare_at = a.list("compare_at");
    let width = a.int("width").unwrap_or(1280);
    if !compare_at.is_empty() && compare.is_none() {
        die("--compare-at needs --compare FILE");
    }
    if compare.is_some() && at.is_empty() {
        die("--compare needs --at TIME");
    }
    if !compare_at.is_empty() && compare_at.len() != at.len() {
        die("give one --compare-at TIME per --at TIME");
    }
    let said = a.str("lines");
    if said.is_some() {
        let other = [
            ("--at", !at.is_empty()),
            ("--compare", compare.is_some()),
            ("--strip", a.flag("strip")),
            ("--ink", a.flag("ink")),
        ];
        if let Some((o, _)) = other.iter().find(|o| o.1) {
            die(format!("--lines makes a sheet of its own: drop {o}"));
        }
    }
    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let stem = path_stem(&input);
    let outdir = path_parent(output.as_deref().unwrap_or(&input));
    let mut no_timecode = a.flag("no_timecode");
    let mut changes: Vec<f64> = vec![];
    let filters = ffmpeg_filters();
    if !no_timecode && !filters.is_empty() && !filters.contains("drawtext") {
        no_timecode = true;
        record_fallback(
            "this ffmpeg build has no drawtext filter, so the sheet has no timecode stamps (the same as --no-timecode)",
            "look_no_drawtext",
            vec![],
        );
        note(format!(
            "no timecode stamps: this ffmpeg build has no drawtext filter ({})",
            crate::os::filter_missing_hint("drawtext")
        ));
    }
    let (font_prefix, mut tc) = if no_timecode {
        (String::new(), String::new())
    } else {
        let fp = default_font_file("DejaVu Sans")
            .map(|f| format!("fontfile={}:", escape_filter_path(&f)))
            .unwrap_or_default();
        let tc = format!(",{}", timecode_filter(&fp));
        (fp, tc)
    };
    let mut safe_filter = String::new();
    let mut safe = resolve(a.str("safe").as_deref());
    if let Some(s) = &safe
        && frame_and_safe(s).is_none_or(|f| f.0.is_none())
    {
        info(&format!(
            "--safe {s}: this destination has no frame and no app chrome; nothing to shade"
        ));
        safe = None;
    }
    if let Some(s) = &safe {
        let (frame, z) = frame_and_safe(s).unwrap();
        let (fw, fh) = frame.unwrap();
        let (dw, dh) = display_size(&meta["video"]);
        if dw != 0 && dh != 0 && (dw as f64 / dh as f64 - fw as f64 / fh as f64).abs() > 0.02 {
            info(&format!(
                "--safe {s}: this source is {dw}x{dh}, not {s}'s {fw}x{fh} -- the zones are drawn as fractions of the frame you gave, so reframe first (ffmpeg-skill fit --aspect) to see what the app really covers"
            ));
        }
        let mut boxes = vec![];
        for (edge, frac) in [
            ("top", z.top),
            ("bottom", z.bottom),
            ("left", z.left),
            ("right", z.right),
        ] {
            if frac <= 0.0 {
                continue;
            }
            let f = g(frac);
            boxes.push(match edge {
                "top" => format!("drawbox=x=0:y=0:w=iw:h=ih*{f}:color=red@0.35:t=fill"),
                "bottom" => {
                    format!("drawbox=x=0:y=ih*(1-{f}):w=iw:h=ih*{f}:color=red@0.35:t=fill")
                }
                "left" => format!("drawbox=x=0:y=0:w=iw*{f}:h=ih:color=red@0.20:t=fill"),
                _ => format!("drawbox=x=iw*(1-{f}):y=0:w=iw*{f}:h=ih:color=red@0.20:t=fill"),
            });
        }
        if !boxes.is_empty() {
            safe_filter = format!(",{}", boxes.join(","));
        }
        info(&format!(
            "--safe {s}: shaded top {:.0}% / bottom {:.0}% / left {:.0}% / right {:.0}% of the frame -- keep text out of those",
            z.top * 100.0,
            z.bottom * 100.0,
            z.left * 100.0,
            z.right * 100.0
        ));
    }
    let mut guides: Option<Vec<Value>> = None;
    if let Some(gtext) = a.str("guides").filter(|s| !s.is_empty()) {
        let names: Vec<String> = gtext
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let bad = names
            .iter()
            .any(|n| !["action", "title", "4:3"].contains(&n.as_str()));
        if bad || names.is_empty() {
            die(format!(
                "--guides takes action, title and 4:3, got {}",
                repr(&gtext)
            ));
        }
        let (dw, dh) = display_size(&meta["video"]);
        if names.iter().any(|n| n == "4:3")
            && dw != 0
            && dh != 0
            && (dw as f64 / dh as f64) < 4.0 / 3.0 + 0.01
        {
            die(format!(
                "--guides 4:3 draws the 4:3 centre cut of a wider frame; this source is {dw}x{dh}"
            ));
        }
        let mut uniq: Vec<String> = vec![];
        for n in names {
            if !uniq.contains(&n) {
                uniq.push(n);
            }
        }
        let (boxes, described) = guide_boxes(&uniq);
        safe_filter += &format!(",{}", boxes.join(","));
        guides = Some(described);
    }
    tc = format!("{safe_filter}{tc}");
    let marks = tc.clone();
    let tm = display_conversion(&meta, "source");
    if !tm.is_empty() {
        tc = format!(",{tm}{tc}");
    }
    let mut outputs: Vec<String> = vec![];
    let mut spoken = None;
    let mut comparisons: Vec<Value> = vec![];
    let lab = comma(&bt709_label_filter(&meta).unwrap_or_default());
    let square = square_pixels(&meta["video"]);
    let sq = comma(&square);
    if !square.is_empty()
        && let Some(n) = square_pixels_note(&meta["video"], "the input")
    {
        note(n);
    }
    let stamp_of = |sec: f64| -> String {
        if no_timecode {
            String::new()
        } else {
            format!(
                ",drawtext=text='{}':{font_prefix}{FONT}",
                escape_drawtext(&fmt_hms(sec))
            )
        }
    };
    let one_named = |n_at: usize| -> bool {
        output.is_some()
            && n_at == 1
            && IMAGE_EXTS.contains(
                &path_suffix(output.as_deref().unwrap())
                    .to_lowercase()
                    .as_str(),
            )
    };
    let stem_part = output
        .as_deref()
        .map(path_stem)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| stem.clone());
    let tc_filter = format!(",{}", timecode_filter(&font_prefix));
    let mut sheet_grid = (0i128, 0i128, 0i64);
    if let Some(compare) = &compare {
        let cmeta = probe(compare, Role::Input);
        if !truthy(&cmeta["video"]) {
            die("--compare input has no video stream");
        }
        if guides
            .as_ref()
            .is_some_and(|gs| gs.iter().any(|g| g["guide"] == "4:3"))
        {
            let (cw, ch) = display_size(&cmeta["video"]);
            if cw != 0 && ch != 0 && (cw as f64 / ch as f64) < 4.0 / 3.0 + 0.01 {
                die(format!(
                    "--guides 4:3 draws the 4:3 centre cut of a wider frame; the --compare clip is {cw}x{ch}"
                ));
            }
        }
        let tm2 = display_conversion(&cmeta, "--compare clip");
        let lab2 = comma(&bt709_label_filter(&cmeta).unwrap_or_default());
        let csq = comma(&square_pixels(&cmeta["video"]));
        let mut pairs = vec![];
        for (idx, t) in at.iter().enumerate() {
            let sec = time_arg(t, "--at", meta["video"]["fps"].as_f64());
            refuse_past_end(t, sec, &meta, &input, "");
            let comparison = if compare_at.is_empty() {
                t.clone()
            } else {
                compare_at[idx].clone()
            };
            let compare_sec = if compare_at.is_empty() {
                sec
            } else {
                time_arg(&comparison, "--compare-at", cmeta["video"]["fps"].as_f64())
            };
            refuse_past_end(&comparison, compare_sec, &cmeta, compare, "--compare clip");
            pairs.push((sec, compare_sec));
        }
        for (idx, (sec, compare_sec)) in pairs.into_iter().enumerate() {
            let out = if one_named(at.len()) {
                output.clone().unwrap()
            } else {
                path_join(
                    &outdir,
                    &format!("{stem_part}_vs_{}_{idx}_{sec:.3}s.png", path_stem(compare)),
                )
            };
            let half = width.div_euclid(2) as i64;
            let pre = marks.replace(&tc_filter, "");
            let box_h = half_height(half, display_size(&meta["video"]))
                .max(half_height(half, display_size(&cmeta["video"])));
            let fit = |conv: &str, at: f64| -> String {
                let conv = if conv.is_empty() {
                    String::new()
                } else {
                    format!(",{conv}")
                };
                format!(
                    "scale={half}:{box_h}:force_original_aspect_ratio=decrease{conv}{pre},pad={half}:{box_h}:(ow-iw)/2:(oh-ih)/2:color=0x202020,setsar=1{},setpts=PTS-STARTPTS",
                    stamp_of(at)
                )
            };
            let ((seek1, trim1), (seek2, trim2)) =
                (seek(&input, sec, &meta), seek(compare, compare_sec, &cmeta));
            let fc = format!(
                "[0:{PROBED_VIDEO}]{trim1}{lab}{sq}{}[a];[1:{PROBED_VIDEO}]{trim2}{lab2}{csq}{}[b];[a][b]hstack=inputs=2[out]",
                fit(&tm, sec),
                fit(&tm2, compare_sec)
            );
            let mut cmd = ffmpeg_base();
            cmd.extend(seek1);
            cmd.extend(still_input_args(&input));
            cmd.extend(["-i".into(), input.clone()]);
            cmd.extend(seek2);
            cmd.extend(still_input_args(compare));
            cmd.extend(["-i".into(), compare.clone()]);
            cmd.extend(
                [
                    "-filter_complex",
                    &fc,
                    "-map",
                    "[out]",
                    "-frames:v",
                    "1",
                    "-update",
                    "1",
                    &out,
                ]
                .map(String::from),
            );
            run_ffmpeg(cmd, true);
            outputs.push(out.clone());
            comparisons
                .push(json!({"output": out, "input_seek": sec, "compare_seek": compare_sec}));
        }
    } else if !at.is_empty() {
        for t in &at {
            let sec = time_arg(t, "--at", meta["video"]["fps"].as_f64());
            refuse_past_end(t, sec, &meta, &input, "");
            let out = if one_named(at.len()) {
                output.clone().unwrap()
            } else {
                path_join(&outdir, &format!("{stem_part}_{sec:.3}s.png"))
            };
            let (pre, trim) = seek(&input, sec, &meta);
            let vf = format!(
                "{trim}{lab}{sq}scale='min({width},iw)':-2{}{}",
                tc.replace(&tc_filter, ""),
                stamp_of(sec)
            );
            let mut cmd = ffmpeg_base();
            cmd.extend(pre);
            cmd.extend(still_input_args(&input));
            cmd.extend(
                [
                    "-i",
                    &input,
                    "-map",
                    &format!("0:{PROBED_VIDEO}"),
                    "-vf",
                    &vf,
                    "-frames:v",
                    "1",
                    "-update",
                    "1",
                    &out,
                ]
                .map(String::from),
            );
            run_ffmpeg(cmd, true);
            outputs.push(out);
        }
    } else if let Some(said) = &said {
        let file = meta["file"].as_str().unwrap_or("the input").to_string();
        let long = input_length(&meta, &file);
        if long == 0.0 {
            die("--lines needs a video of a known length");
        }
        let fps = meta["video"]["fps"].as_f64().unwrap_or(0.0);
        let within = stretch(&a, long, fps);
        let tiles = a.str("tiles").filter(|_| a.given.contains(&"tiles"));
        let grid = tiles.map(|t| {
            match crate::decision::whole_numbers(&t.to_lowercase(), 'x', 2, false).as_deref() {
                Some([c, r]) if (1..=40).contains(c) && (1..=200).contains(r) => {
                    (*c as usize, *r as usize)
                }
                _ => die(format!("--tiles must look like 4x3, got {t}")),
            }
        });
        crate::runner::require_filter("ass", "writing the lines under their pictures");
        let most = grid.map(|g| g.0 * g.1);
        let found = lines::of(&input, said, truthy(&meta["audio"]), within, most);
        let size = display_size(&meta["video"]);
        let sheet = lines::Sheet::of(found.all.len(), width as i64, size, grid.map(|g| g.0));
        let out = match &output {
            Some(o) if IMAGE_EXTS.contains(&path_suffix(o).to_lowercase().as_str()) => o.clone(),
            _ => {
                let whole = within.0 == 0.0 && within.1 == long;
                let of = part_name(&a, whole, within);
                path_join(&outdir, &format!("{stem_part}_lines{of}.png"))
            }
        };
        let frame = if fps > 0.0 { 1.0 / fps } else { 0.04 };
        // the sound may go on when the picture is over: what is said then is shown by the last one
        let origin = meta["start_time"].as_f64().unwrap_or(0.0);
        let over = crate::cutting::own_end(&meta["video"]).map(|e| e - origin);
        let seen = (
            within.0,
            over.filter(|e| *e > 0.0)
                .map_or(within.1, |e| e.min(within.1)),
        );
        let times = match fps < 20.0 {
            true => pictures(&input, &meta, within.0, within.1),
            false => vec![],
        };
        let at: Vec<f64> = found
            .all
            .iter()
            .map(|l| on_screen(&times, lines::Lines::at(l, seen, frame)))
            .collect();
        let large = (at.len() as i64 * size.0 * size.1) as f64 / (1920.0 * 1080.0);
        let (wide, high) = sheet.tile;
        let marked = tc.replace(&tc_filter, "");
        let (mut graph, mut each) = (String::new(), String::new());
        let mut cmd = ffmpeg_base();
        for (i, sec) in at.iter().enumerate() {
            let (pre, trim) = picture_seek(&meta, *sec, None);
            if large > 12.0 {
                cmd.extend(["-threads", "1"].map(String::from));
            }
            cmd.extend(pre);
            cmd.extend(["-i".into(), input.clone()]);
            graph += &format!(
                "[{i}:{PROBED_VIDEO}]{trim}{lab}{sq}scale={wide}:{high}{marked}{},pad=iw:ih+{}:0:0:0x07111C,setsar=1,trim=end_frame=1,setpts=0[t{i}];",
                stamp_of(*sec),
                sheet.under()
            );
            each += &format!("[t{i}]");
        }
        graph += &format!(
            "{each}concat=n={}:v=1:a=0,tile={}x{}:padding=2:margin=2:color=0x202020,format=rgb24,{}[sheet]",
            at.len(),
            sheet.cols,
            sheet.rows,
            sheet.words(&found)
        );
        cmd.extend(["-filter_complex", &graph, "-map", "[sheet]"].map(String::from));
        cmd.extend(["-frames:v", "1", "-update", "1", &out].map(String::from));
        run_ffmpeg(cmd, true);
        outputs.push(out);
        info(&format!(
            "{} lines of {}, a picture for each",
            at.len(),
            found.from
        ));
        if let Some((from, n)) = found.left {
            note(format!(
                "{n} more lines have no room on this sheet: the next one is --from {from:.3}"
            ));
        }
        spoken = Some((found.facts(&at), found.left));
    } else if a.flag("strip") {
        let file = meta["file"].as_str().unwrap_or("the input").to_string();
        let long = input_length(&meta, &file);
        let fps = meta["video"]["fps"].as_f64().unwrap_or(0.0);
        if long == 0.0 {
            die("--strip needs a video of a known length");
        }
        let (from, to) = stretch(&a, long, fps);
        let shape = strip::Shape::of(to - from, (width.max(200) / 2 * 2) as usize);
        let out = match &output {
            Some(o) if IMAGE_EXTS.contains(&path_suffix(o).to_lowercase().as_str()) => o.clone(),
            _ => path_join(&outdir, &format!("{stem_part}_strip.png")),
        };
        let mut cmd = ffmpeg_base();
        // key pictures alone are enough where there are more of them than columns need
        if to - from > 300.0 {
            cmd.extend(["-skip_frame", "nokey"].map(String::from));
        }
        let (pre, trim) = picture_seek(&meta, from, None);
        cmd.extend(pre);
        cmd.extend([
            "-t".into(),
            format!("{:.6}", to - from),
            "-i".into(),
            input.clone(),
        ]);
        let font = if no_timecode {
            String::new()
        } else {
            format!("{font_prefix} ").trim().into()
        };
        let vf = format!(
            "{trim}{lab}tpad=stop_mode=clone:stop_duration=60,{}",
            shape.filters(from, &font)
        );
        let map = format!("0:{PROBED_VIDEO}");
        cmd.extend(
            [
                "-map",
                &map,
                "-vf",
                &vf,
                "-frames:v",
                "1",
                "-update",
                "1",
                &out,
            ]
            .map(String::from),
        );
        run_ffmpeg(cmd, true);
        if !st().dry_run {
            let high = (shape.rows * (strip::HIGH + strip::UNDER)) as i64;
            if let Some(rgb) = png_pixels(&out, shape.wide as i64, high) {
                changes = shape.changes(&rgb, from);
            }
            let said: Vec<String> = changes.iter().take(40).map(|t| strip::said(*t)).collect();
            info(&match said.len() {
                0 => "nothing changes all at once".to_string(),
                _ => format!(
                    "something changes at {}{}",
                    said.join(", "),
                    if changes.len() > 40 { ", ..." } else { "" }
                ),
            });
        }
        outputs.push(out);
    } else {
        let tiles = a.str("tiles").unwrap_or_default();
        let lower = tiles.to_lowercase();
        let Some(parsed) = crate::decision::whole_numbers(&lower, 'x', 2, false) else {
            die(format!("--tiles must look like 4x3, got {tiles}"))
        };
        let (mut cols, mut rows) = (parsed[0], parsed[1]);
        if cols < 1 || rows < 1 {
            die(format!(
                "--tiles must be COLSxROWS with both at least 1 (like 4x3), got {tiles}"
            ));
        }
        let mut n = cols.saturating_mul(rows);
        let file = meta["file"].as_str().unwrap_or("the input").to_string();
        let dur = input_length(&meta, &file);
        if dur == 0.0 {
            die("cannot build a contact sheet without a known duration");
        }
        let fps = meta["video"]["fps"].as_f64().unwrap_or(0.0);
        let (from, to) = stretch(&a, dur, fps);
        let whole = from == 0.0 && to == dur;
        let dur = to - from;
        let frames_avail = match (fps * dur).trunc() as i128 {
            0 => 1,
            f => f,
        };
        if n > frames_avail {
            cols = cols.min(frames_avail);
            rows = 1;
            n = cols * rows;
            info(&format!(
                "only {frames_avail} frame(s) available; sheet reduced to {cols}x{rows}"
            ));
        }
        let step = dur / n as f64;
        let tile_w = ((width.div_euclid(cols)).div_euclid(2) * 2).max(2) as i64;
        let out = if output.is_some()
            && IMAGE_EXTS.contains(
                &path_suffix(output.as_deref().unwrap())
                    .to_lowercase()
                    .as_str(),
            ) {
            output.clone().unwrap()
        } else {
            let of = part_name(&a, whole, (from, to));
            path_join(&outdir, &format!("{stem_part}_sheet{of}.png"))
        };
        let tile = format!("tile={cols}x{rows}:padding=2:margin=2:color=0x202020");
        let mut cmd = ffmpeg_base();
        // Opened once for each tile, a long video is not read in between. Every opening takes memory, the
        // more the larger the picture is: `large` counts them as pictures of 1920x1080.
        let (w, h) = display_size(&meta["video"]);
        let large = n as f64 * (w * h) as f64 / (1920.0 * 1080.0);
        if !whole || frames_avail > 100 * n && large <= 50.0 {
            let (mut graph, mut each) = (String::new(), String::new());
            // at an ordinary rate the next picture is as good
            let slow = fps < 20.0;
            let times = if slow {
                pictures(&input, &meta, from, to)
            } else {
                vec![]
            };
            for i in 0..n {
                let sec = on_screen(&times, from + step * (i as f64 + 0.5));
                let (pre, trim) = picture_seek(&meta, sec, None);
                if large > 12.0 {
                    cmd.extend(["-threads", "1"].map(String::from));
                }
                cmd.extend(pre);
                cmd.extend(["-i".into(), input.clone()]);
                graph += &format!(
                    "[{i}:{PROBED_VIDEO}]{trim}{lab}{sq}scale={tile_w}:-2{tc},trim=end_frame=1,setpts=0[t{i}];"
                );
                each += &format!("[t{i}]");
            }
            graph += &format!("{each}concat=n={n}:v=1:a=0,{tile}[sheet]");
            cmd.extend(["-filter_complex", &graph, "-map", "[sheet]"].map(String::from));
        } else {
            let seek_at = if frames_avail < 4 { 0.0 } else { step / 2.0 };
            let (pre, head) = picture_seek_kf(&meta, seek_at, 0.0, None);
            let vf = format!(
                "{head}select='isnan(prev_selected_t)+gte(t-prev_selected_t\\,{:.6})',{lab}{sq}scale={tile_w}:-2{tc},{tile}",
                step * 0.98
            );
            cmd.extend(pre);
            cmd.extend(still_input_args(&input));
            let map = format!("0:{PROBED_VIDEO}");
            cmd.extend(["-i", &input, "-map", &map, "-vf", &vf].map(String::from));
        }
        cmd.extend(["-frames:v", "1", "-update", "1", &out].map(String::from));
        run_ffmpeg(cmd, true);
        outputs.push(out);
        info(&format!("contact sheet: {n} frames every {step:.2}s"));
        sheet_grid = (cols, rows, tile_w);
    }
    let dry = st().dry_run;
    for o in &outputs {
        if dry || std::path::Path::new(o).exists() {
            info(&format!("wrote {o}"));
        }
    }
    let mut ink: Option<Value> = None;
    if a.flag("ink") && !dry {
        if !outputs.is_empty() && !at_given && compare.is_none() {
            let sheet = &outputs[0];
            if let Some((full_w, full_h)) = png_size(sheet) {
                let (cols, rows, tile_w) = sheet_grid;
                let (margin, padding) = (2i64, 2i64);
                let th = if rows != 0 {
                    (full_h - 2 * margin - (rows as i64 - 1) * padding).div_euclid(rows as i64)
                } else {
                    full_h
                };
                let _ = full_w;
                let mut tiles = vec![];
                for r in 0..rows as i64 {
                    for c in 0..cols as i64 {
                        let bx = margin + c * (tile_w + padding);
                        let by = margin + r * (th + padding);
                        tiles.push(measure_ink(sheet, Some((bx, by, tile_w, th))));
                    }
                }
                ink = Some(json!({"tiles": tiles}));
            }
        } else {
            ink = Some(
                json!({"frames": outputs.iter().map(|o| measure_ink(o, None)).collect::<Vec<_>>()}),
            );
        }
    }
    let mut extra: Vec<(String, Value)> = vec![("outputs".into(), json!(outputs))];
    if a.flag("strip") {
        let all: Vec<Value> = changes.iter().map(|t| crate::cache::short(*t)).collect();
        extra.push(("changes".into(), json!(all)));
    }
    if let Some((lines, left)) = spoken {
        extra.push(("lines".into(), lines));
        if let Some((from, n)) = left {
            extra.push((
                "lines_left".into(),
                json!({"count": n, "from": round_to(from, 3)}),
            ));
        }
    }
    if let Some(i) = ink {
        extra.push(("ink".into(), i));
    }
    if let Some(gs) = guides.filter(|g| !g.is_empty()) {
        extra.push(("guides".into(), json!(gs)));
    }
    if !comparisons.is_empty() {
        extra.push(("comparisons".into(), json!(comparisons)));
    }
    if outputs.len() == 1 {
        emit(&outputs[0].clone(), extra);
    } else {
        let there = |o: &String| json!({"step": "picture", "file": o, "ok": std::fs::metadata(o).is_ok_and(|m| m.len() > 0)});
        let steps: Vec<Value> = outputs.iter().map(there).collect();
        extra.push(("verification".into(), json!(steps)));
        crate::emit::emit_none_with(extra, &outputs);
        if !st().json {
            for o in &outputs {
                println!("{o}");
            }
        }
    }
}
