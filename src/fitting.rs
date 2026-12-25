//! What fit and export share (ffmpeg-skill's `_common.decision` sizing helpers and fit.py's
//! picture measurement): the one aspect grammar, the frame fit.py sizes, the letterbox/pillarbox
//! step (a solid colour or a blurred copy of the frame), the warnings of a picture that is mostly
//! bars or mostly cropped away, the Lanczos enlarge, an fps filter placed in a graph, the seek
//! margin, and where the picture sits in the written frame (measure_picture).

use crate::analysis::display_size;
use crate::analysis::run_analysis;
use crate::color::drawn_chain_full;
use crate::decision::{Frac, boxblur_chroma_radius, truthy};
use crate::runner::require_tool;
use crate::state::{die, note, warn};
use serde_json::{Value, json};

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

fn frac(n: i128, d: i128) -> Frac {
    let g = gcd(n, d).max(1);
    let (n, d) = (n / g, d / g);
    if d < 0 { (-n, -d) } else { (n, d) }
}

/// decision.aspect_ratio(value): W:H as an exact ratio of two plain whole numbers above 0, None when it
/// is not one.
pub fn aspect_ratio(value: &str) -> Option<Frac> {
    let (w, h) = value.split_once(':')?;
    let side = |p: &str| {
        // no picture has a side of more digits than can be reckoned with here
        let plain = !p.is_empty() && p.len() <= 30 && p.bytes().all(|b| b.is_ascii_digit());
        let number = p.parse::<i128>().ok().filter(|_| plain);
        number.filter(|n| *n > 0)
    };
    Some(frac(side(w)?, side(h)?))
}

/// round(Fraction) halves to even.
fn round_frac(f: Frac) -> i128 {
    let (n, d) = f;
    let (q, r) = (n.div_euclid(d), n.rem_euclid(d));
    match (2 * r).cmp(&d) {
        std::cmp::Ordering::Less => q,
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => q + (q & 1),
    }
}

fn even_frac(f: Frac) -> i64 {
    let v = round_frac(f);
    (if v % 2 == 0 { v } else { v + 1 }) as i64
}

fn even(n: i64) -> i64 {
    if n % 2 == 0 { n } else { n + 1 }
}

/// even() for a side derived from an aspect: an extreme aspect derives a side that rounds to 0,
/// which is no frame.
fn even_positive(f: Frac) -> i64 {
    even_frac(f).max(2)
}

/// The frame for --aspect with no --width/--height: the standard canvas of the aspects people ask
/// for by name, else the source's long side and the other side from the aspect.
fn default_canvas(ratio: Frac, src_w: i64, src_h: i64) -> (i64, i64) {
    match ratio {
        (9, 16) => (1080, 1920),
        (16, 9) => (1920, 1080),
        (1, 1) => (1080, 1080),
        (4, 5) => (1080, 1350),
        _ => {
            let long = src_w.max(src_h);
            if ratio.0 >= ratio.1 {
                (
                    even(long),
                    even_positive(frac(long as i128 * ratio.1, ratio.0)),
                )
            } else {
                (
                    even_positive(frac(long as i128 * ratio.0, ratio.1)),
                    even(long),
                )
            }
        }
    }
}

/// decision.frame_size(ratio, width, height, src_w, src_h): the frame for an aspect and
/// --width/--height, one rule for fit, render's stages and the exported sequence.
pub fn frame_size(
    ratio: Option<Frac>,
    width: Option<i64>,
    height: Option<i64>,
    src_w: i64,
    src_h: i64,
) -> (i64, i64) {
    let width = width.filter(|w| *w != 0);
    let height = height.filter(|h| *h != 0);
    if let (Some(w), Some(h)) = (width, height) {
        return (even(w), even(h));
    }
    let nonzero = |r: Option<Frac>| r.filter(|r| r.0 != 0);
    let ratio = nonzero(ratio);
    let shape = ratio.or_else(|| nonzero((src_h != 0).then(|| frac(src_w as i128, src_h as i128))));
    if let Some(w) = width {
        let out_w = even(w);
        return (
            out_w,
            shape.map_or(w, |r| even_positive(frac(out_w as i128 * r.1, r.0))),
        );
    }
    if let Some(h) = height {
        let out_h = even(h);
        return (
            shape.map_or(h, |r| even_positive(frac(out_h as i128 * r.0, r.1))),
            out_h,
        );
    }
    if let Some(r) = ratio {
        return default_canvas(r, src_w, src_h);
    }
    if let Some(r) = shape {
        let out_h = even(src_h);
        return (even_positive(frac(out_h as i128 * r.0, r.1)), out_h);
    }
    (even(src_w), even(src_h))
}

/// `{x:.0%}`
pub fn percent0(x: f64) -> String {
    format!("{:.0}%", x * 100.0)
}

/// decision.pad_filters(out_w, out_h, fill, color, blur, darken, meta, blank): the
/// letterbox/pillarbox step as one -vf segment.
#[allow(clippy::too_many_arguments)]
pub fn pad_filters(
    out_w: i64,
    out_h: i64,
    fill: &str,
    color: &str,
    blur: i64,
    darken: f64,
    meta: Option<&Value>,
    blank: bool,
) -> String {
    if fill == "blur" {
        // a 2 px side (an extreme --aspect) takes no radius at all
        let side = out_w.min(out_h);
        let radius = blur.min(((side - 1).div_euclid(2).min(1)).max(side.div_euclid(2) - 1));
        let chroma = boxblur_chroma_radius(radius);
        let bg = if blank {
            "drawbox=c=black:t=fill".to_string()
        } else {
            format!(
                "boxblur={radius}:2:{chroma}:2{}",
                if darken != 0.0 {
                    format!(",eq=brightness=-{}", crate::py::g(darken))
                } else {
                    String::new()
                }
            )
        };
        return format!(
            "split[__fitfg][__fitbg];[__fitbg]scale={out_w}:{out_h}:force_original_aspect_ratio=increase,crop={out_w}:{out_h},{bg}[__fitbgb];[__fitfg]scale={out_w}:{out_h}:force_original_aspect_ratio=decrease[__fitfgs];[__fitbgb][__fitfgs]overlay=(W-w)/2:(H-h)/2:format=auto"
        );
    }
    if let Some(m) = meta
        && !blank
    {
        let (d0, d1) = display_size(&m["video"]);
        if d0 != 0 && d1 != 0 {
            let (d0f, d1f) = (d0 as f64, d1 as f64);
            let part = (out_w as f64 / d0f).min(out_h as f64 / d1f).powi(2) * d0f * d1f
                / (out_w as f64 * out_h as f64);
            if part < 0.5 {
                warn(
                    &format!(
                        "the picture fills {} of the {out_w}x{out_h} frame and the rest is bars: the source is {d0}x{d1}, another shape. --fit crop fills the frame; a frame of the source's shape keeps all of it (export: reels, shorts and tiktok are 9:16, youtube and facebook 16:9)",
                        percent0(part)
                    ),
                    "picture_small_in_frame",
                    vec![
                        ("fraction", json!(crate::round_to(part, 3))),
                        ("source", json!(format!("{d0}x{d1}"))),
                        ("frame", json!(format!("{out_w}x{out_h}"))),
                    ],
                );
            }
        }
    }
    let pad = format!("pad={out_w}:{out_h}:(ow-iw)/2:(oh-ih)/2:color=");
    let scale = format!("scale={out_w}:{out_h}:force_original_aspect_ratio=decrease,");
    match meta {
        None => format!("{scale}{pad}{color}"),
        Some(m) => {
            scale
                + &drawn_chain_full(
                    &format!("{pad}{color}"),
                    m,
                    &[color],
                    &format!("{pad}black"),
                    m,
                    "pad",
                    false,
                )
        }
    }
}

/// decision.warn_mostly_cropped(video, out_w, out_h)
pub fn warn_mostly_cropped(video: &Value, out_w: i64, out_h: i64) {
    let (d0, d1) = display_size(video);
    if d0 == 0 || d1 == 0 || out_w == 0 || out_h == 0 {
        return;
    }
    let (w, h, a, b) = (out_w as f64, out_h as f64, d0 as f64, d1 as f64);
    let part = (w * b / (h * a)).min(h * a / (w * b));
    if part < 0.5 {
        warn(
            &format!(
                "the crop keeps {} of the picture: the source is {d0}x{d1} and the frame {out_w}x{out_h}, another shape. --fit pad keeps all of it with bars, --fit blur over a blurred copy",
                percent0(part)
            ),
            "picture_mostly_cropped",
            vec![
                ("fraction", json!(crate::round_to(part, 3))),
                ("source", json!(format!("{d0}x{d1}"))),
                ("frame", json!(format!("{out_w}x{out_h}"))),
            ],
        );
    }
}

/// decision.enlarge_args(meta, w, h): Lanczos for a frame larger than the picture.
pub fn enlarge_args(meta: &Value, w: Option<i64>, h: Option<i64>) -> Vec<String> {
    let (Some(w), Some(h)) = (w.filter(|w| *w != 0), h.filter(|h| *h != 0)) else {
        return vec![];
    };
    let (d0, d1) = display_size(&meta["video"]);
    if d0 != 0 && d1 != 0 && (w > d0 || h > d1) {
        return vec!["-sws_flags".into(), "lanczos".into()];
    }
    vec![]
}

/// decision.chain_with_rate(chain, rate_filter): last in a plain chain, first in a graph.
pub fn chain_with_rate(chain: &str, rate_filter: &str) -> String {
    if rate_filter.is_empty() {
        return chain.to_string();
    }
    if chain.contains(';') {
        return format!("{rate_filter},{chain}");
    }
    if chain.is_empty() {
        return rate_filter.to_string();
    }
    format!("{chain},{rate_filter}")
}

/// decision.seek_margin(meta, at): how far before `at` an input seek starts.
pub fn seek_margin(meta: &Value, at: f64) -> f64 {
    let fmt = meta["format"].as_str().unwrap_or("");
    let by_timestamp = fmt.split(',').any(|f| f == "mpegts" || f == "mpeg");
    (if by_timestamp { 10.0f64 } else { 1.0 }).min(at).max(0.0)
}

/// placement.bbox(diff, W, H): (x, y, width, height) of the nonzero bytes, None when all are zero.
pub fn bbox(diff: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut left, mut right, mut top, mut bottom) = (w, None::<usize>, None::<usize>, 0usize);
    for r in 0..h {
        let row = &diff[r * w..(r + 1) * w];
        if let Some(first) = row.iter().position(|b| *b != 0) {
            let last = row.iter().rposition(|b| *b != 0).unwrap();
            left = left.min(first);
            right = Some(right.map_or(last, |x: usize| x.max(last)));
            top = top.or(Some(r));
            bottom = r;
        }
    }
    let top = top?;
    let right = right.unwrap();
    Some((left, top, right + 1 - left, bottom - top + 1))
}

fn picture_rows(
    meta: &Value,
    chain: &str,
    colour: &str,
    sw: i64,
    sh: i64,
    size: usize,
    out_pix: Option<&str>,
) -> Option<Vec<u8>> {
    let pix = meta["video"]["pix_fmt"].as_str().filter(|p| !p.is_empty());
    let src = format!(
        "color=c={colour}:s={sw}x{sh}:r=1:d=1{}",
        pix.map(|p| format!(",format={p}")).unwrap_or_default()
    );
    let vf = format!(
        "{chain}{},format=gray",
        out_pix.map(|p| format!(",format={p}")).unwrap_or_default()
    );
    let cmd: Vec<String> = [
        require_tool("ffmpeg").as_str(),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-filter_threads",
        "1",
        "-f",
        "lavfi",
        "-i",
        &src,
        "-vf",
        &vf,
        "-frames:v",
        "1",
        "-f",
        "rawvideo",
        "-",
    ]
    .map(String::from)
    .to_vec();
    let out = run_analysis(cmd, false, false);
    (out.code == 0 && out.raw.len() == size).then_some(out.raw)
}

/// The frame's filters for the picture measurement: the filters, the crop's scale (None: the
/// picture's own width over the source's), the source pixels a crop leaves out on each side.
pub struct Geometry {
    pub filters: Vec<String>,
    pub crop_scale: Option<f64>,
    pub cropped: Option<Value>,
}

/// fit.measure_picture(geometry, meta, sw, sh, out_video, sized, matrix_filter): where the
/// picture sits in the written frame, measured on one white and one black frame.
pub fn measure_picture(
    geometry: &Geometry,
    meta: &Value,
    sw: i64,
    sh: i64,
    out_video: &Value,
    sized: bool,
    matrix_filter: Option<&str>,
) -> Value {
    let fw = out_video["width"].as_i64().unwrap_or(0);
    let fh = out_video["height"].as_i64().unwrap_or(0);
    let mut why: Option<String> = None;
    let mut rows: Option<(Vec<u8>, Vec<u8>)> = None;
    if !(sw != 0 && sh != 0 && fw != 0 && fh != 0) {
        why = Some("the source or the written frame has no size".into());
    } else {
        let mut parts: Vec<String> = matrix_filter
            .map(|m| vec![m.to_string()])
            .unwrap_or_default();
        parts.extend(geometry.filters.iter().cloned());
        let chain = parts.join(",");
        let out_pix = out_video["pix_fmt"].as_str().filter(|p| !p.is_empty());
        let size = (fw * fh) as usize;
        let white = picture_rows(meta, &chain, "white", sw, sh, size, out_pix);
        let black = if white.is_some() {
            picture_rows(meta, &chain, "black", sw, sh, size, out_pix)
        } else {
            None
        };
        match (white, black) {
            (Some(w), Some(b)) => rows = Some((w, b)),
            _ => {
                why = Some(format!(
                    "ffmpeg did not give one {fw}x{fh} frame of the frame's filters (the written frame's size)"
                ))
            }
        }
    }
    if let Some(why) = why {
        note(format!("picture: not measured: {why}"));
        return json!({"measured": false, "reason": why});
    }
    let (white, black) = rows.unwrap();
    let diff: Vec<u8> = white.iter().zip(&black).map(|(a, b)| a ^ b).collect();
    let Some((x, y, w, h)) = bbox(&diff, fw as usize, fh as usize) else {
        note("picture: not measured: no pixel of the frame changed with the picture");
        return json!({"measured": false, "reason": "no pixel of the frame changed with the picture"});
    };
    let scale = geometry.crop_scale.unwrap_or(w as f64 / sw as f64);
    let pic = json!({"measured": true, "x": x, "y": y, "width": w, "height": h,
        "frame_width": fw, "frame_height": fh,
        "frame_share": crate::round_to((w * h) as f64 / (fw * fh) as f64, 4),
        "scale": crate::round_to(scale, 4),
        "cropped": geometry.cropped.clone().filter(truthy)
            .unwrap_or_else(|| json!({"left": 0, "right": 0, "top": 0, "bottom": 0}))});
    if scale < 1.0 && !sized {
        note(format!(
            "picture: scaled to {:.1}% of the source's width ({w}x{h} in a {fw}x{fh} frame): give --width/--height for a larger frame",
            scale * 100.0
        ));
    }
    pic
}

/// fit.parse_aspect(value): the ratio, or the die() fit.py gives a bad one.
pub fn parse_aspect(value: &str) -> Frac {
    aspect_ratio(value).unwrap_or_else(|| die(format!("bad aspect '{value}', use W:H like 16:9")))
}

/// format(x, ".{p}g")
pub fn g_prec(x: f64, p: usize) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let p = p.max(1);
    if x == 0.0 {
        return if x.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let s = format!("{x:.*e}", p - 1);
    let (m, e) = s.split_once('e').unwrap();
    let exp: i32 = e.parse().unwrap();
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if exp >= -4 && exp < p as i32 {
        let decimals = (p as i32 - 1 - exp).max(0) as usize;
        strip(&format!("{x:.decimals$}"))
    } else {
        format!(
            "{}e{}{:02}",
            strip(m),
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    }
}

/// decision.cfr_filter(meta, None, seek): the conform's fps filter, its grid laid from an
/// output-side seek when there is one.
pub fn cfr_filter_seek(meta: &Value, seek: f64) -> String {
    let args = crate::decision::cfr_args(meta, None);
    if args.is_empty() {
        return String::new();
    }
    let rate = &args[args.iter().position(|a| a == "-r").unwrap() + 1];
    if seek > 0.0 {
        return format!(
            "setpts=PTS-{seek:.6}/TB,fps={rate}:start_time=0,settb=AVTB,setpts=PTS+{seek:.6}/TB"
        );
    }
    format!("fps={rate}")
}

/// repr() of a JSON value as Python prints the dict/list json.loads made of it.
/// [`json_repr`] for a sentence: a value that is not there, and yes and no, in JSON's own words.
pub fn json_said(v: &Value) -> String {
    match v {
        Value::Null => "nothing".into(),
        Value::Bool(b) => b.to_string(),
        other => json_repr(other),
    }
}

pub fn json_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => i.to_string(),
            (_, Some(u)) => u.to_string(),
            _ => crate::py_float(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => crate::py::repr(s),
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(json_repr).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}: {}", crate::py::repr(k), json_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

// ---- fit.crop_rect(): crop.py, and fit.py --rect ------------------------------------------------

/// A whole number as (value, the text Python's int prints): past 30 digits the value is held at
/// 10^30 (keeping its parity), which every comparison with a frame's size reads the same.
pub type Num = (i128, String);

pub fn big(digits: &str) -> Num {
    let d = digits.trim_start_matches('0');
    let text = if d.is_empty() { "0" } else { d };
    let v = if text.len() > 30 {
        10i128.pow(30) + i128::from(text.ends_with(['1', '3', '5', '7', '9']))
    } else {
        text.parse().unwrap()
    };
    (v, text.to_string())
}

/// The numbers of a --rect: W:H:X:Y or W:H, and the same as image programs write it, WxH+X+Y or WxH.
pub fn rect_numbers(s: &str) -> Option<Vec<Num>> {
    let sized = s.replacen(['x', 'X'], ":", 1);
    let sized = match s.contains(':') {
        true => s.to_string(),
        false => sized.replace('+', ":"),
    };
    let parts: Vec<&str> = sized.split(':').collect();
    if !(parts.len() == 2 || parts.len() == 4)
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(parts.iter().map(|p| big(p)).collect())
}

fn shown(v: &Option<Num>) -> String {
    v.as_ref().map(|n| n.1.clone()).unwrap_or("None".into())
}

/// The call of fit.crop_rect(): the box, and the run's own settings.
pub struct RectCall<'a> {
    pub input: &'a str,
    pub output: Option<String>,
    pub suffix: &'a str,
    pub crf: i64,
    pub preset: &'a str,
    pub fps: Option<crate::decision::Rate>,
}

/// fit.crop_rect(args, w, h, x, y, suffix): an exact box of the source's displayed frame, no
/// scaling; x/y None: centred.
pub fn crop_rect(c: &RectCall, w: Num, h: Num, x: Option<Num>, y: Option<Num>) -> ! {
    use crate::analysis::{square_pixels, square_pixels_note};
    use crate::decision::{aac_args, cfr_args, default_output, fmt_secs, video_args, with_cfr};
    use crate::probe::{Role, probe};
    use crate::runner::{ffmpeg_base, probed_maps, run_keeping_subtitles};
    if x.as_ref().map_or(0, |n| n.0) < 0 || y.as_ref().map_or(0, |n| n.0) < 0 {
        die(format!(
            "--x/--y must be >= 0, got x={} y={}",
            shown(&x),
            shown(&y)
        ));
    }
    let ((wv, ws), (hv, hs)) = (w, h);
    if wv <= 0 || hv <= 0 {
        die(format!(
            "--width/--height must be > 0, got width={ws} height={hs}"
        ));
    }
    if wv % 2 != 0 || hv % 2 != 0 {
        die(format!(
            "--width/--height must be even (4:2:0 chroma), got width={ws} height={hs}"
        ));
    }
    let meta = probe(c.input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let (sw, sh) = display_size(&meta["video"]);
    let (sw, sh) = (sw as i128, sh as i128);
    let ((xv, xs), (yv, ys)) = match (x, y) {
        (Some(x), Some(y)) => (x, y),
        _ => {
            if ws.len() > 30 || hs.len() > 30 {
                die(format!(
                    "a box of {ws}x{hs} is larger than the picture ({sw}x{sh})"
                ));
            }
            let (cx, cy) = ((sw - wv).div_euclid(2), (sh - hv).div_euclid(2));
            ((cx, cx.to_string()), (cy, cy.to_string()))
        }
    };
    if xv < 0 || yv < 0 || xv + wv > sw || yv + hv > sh {
        die(format!(
            "crop rectangle ({xs},{ys},{ws}x{hs}) exceeds the source frame ({sw}x{sh})"
        ));
    }
    let output = c
        .output
        .clone()
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(c.input, c.suffix));
    let mut vf = vec![
        format!("crop={wv}:{hv}:{xv}:{yv}:exact=1"),
        "setsar=1".into(),
    ];
    let square = square_pixels(&meta["video"]);
    if !square.is_empty() {
        vf.insert(0, square);
        if let Some(n) = square_pixels_note(&meta["video"], "the input") {
            note(n);
        }
    }
    let fps = c.fps.as_ref();
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), c.input.to_string()]);
    cmd.extend(probed_maps(&meta));
    cmd.extend(["-vf".into(), with_cfr(&vf.join(","), &meta, fps)]);
    cmd.extend(video_args(&meta, c.crf, c.preset));
    cmd.extend(cfr_args(&meta, fps));
    if truthy(&meta["audio"]) {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let dropped = run_keeping_subtitles(cmd, &output);
    let result = probe(&output, Role::Output);
    let v = crate::emit::result_video(&output, &result);
    crate::state::info(&format!(
        "wrote {output} ({}, {}x{})",
        fmt_secs(result["duration"].as_f64()),
        crate::py::py_str(&v["width"]),
        crate::py::py_str(&v["height"])
    ));
    crate::emit::emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
    crate::state::leave()
}
