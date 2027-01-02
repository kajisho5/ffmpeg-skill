//! The pure decisions the re-encoding tools share (ffmpeg-skill's decision.py and color.py, the
//! parts deinterlace, denoise and proxy use): the encoder line for a source (x264 BT.709 for SDR,
//! x265 Main10 with the source's tags for HDR, --codec), the BT.709 matrix conversion of a BT.601
//! or RGB source, the constant-rate conform of a VFR source (and the timecode it relabels), the
//! default output name, and the small number formats.

use crate::clock::{TimeErr, fmt_smpte_time, parse_time, read_time};
use crate::py::{g, round_int};
use crate::runner::{ffmpeg_encoders, ffmpeg_version};
use crate::state::{die_hint, record_fallback, refuse, st, warn};
use serde_json::{Value, json};
use std::cell::RefCell;

pub const X264_PRESETS: [&str; 10] = [
    "ultrafast",
    "superfast",
    "veryfast",
    "faster",
    "fast",
    "medium",
    "slow",
    "slower",
    "veryslow",
    "placebo",
];

thread_local! {
    static MATRIX_FILTERS: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

/// Whether a -vf value is a matrix conversion an encoder line carries (run() folds it).
pub fn is_matrix_filter(v: &str) -> bool {
    MATRIX_FILTERS.with(|m| m.borrow().iter().any(|x| x == v))
}

fn matrix_vf(f: String) -> Vec<String> {
    MATRIX_FILTERS.with(|m| m.borrow_mut().push(f.clone()));
    vec!["-vf".into(), f]
}

fn video(meta: &Value) -> &Value {
    &meta["video"]
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v[k].as_str().filter(|x| !x.is_empty())
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub fn is_rgb(meta: &Value) -> bool {
    let p = video(meta)["pix_fmt"].as_str().unwrap_or("");
    [
        "rgb", "bgr", "argb", "abgr", "0rgb", "0bgr", "gbr", "x2rgb", "x2bgr", "pal8",
    ]
    .iter()
    .any(|x| p.starts_with(x))
}

pub fn sws_out_matrix(cs: &str) -> Option<&'static str> {
    Some(match cs {
        "bt2020nc" => "bt2020",
        "bt709" => "bt709",
        "smpte170m" | "bt470bg" => "bt601",
        "fcc" => "fcc",
        "smpte240m" => "smpte240m",
        _ => return None,
    })
}

/// The matrix tag a 10-bit line that keeps a BT.2020/HDR source writes.
pub fn hdr_line_matrix(v: &Value) -> String {
    let cs = s(v, "color_space");
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    let rgb = [
        "rgb", "bgr", "argb", "abgr", "0rgb", "0bgr", "gbr", "x2rgb", "x2bgr", "pal8",
    ]
    .iter()
    .any(|x| pix.starts_with(x));
    if rgb {
        return match cs {
            Some(c) if sws_out_matrix(c).is_some() => c.to_string(),
            _ => "bt2020nc".into(),
        };
    }
    cs.unwrap_or("bt2020nc").to_string()
}

pub fn source_transfer(v: &Value) -> String {
    match s(v, "color_transfer") {
        Some(t) => t.to_string(),
        None if truthy(&v["hdr"]) => "arib-std-b67".into(),
        None => "bt2020-10".into(),
    }
}

pub fn rgb_to_bt709_filter(pix: &str) -> String {
    format!("scale=out_color_matrix=bt709:out_range=tv,format={pix}")
}

const NON_BT709: [&str; 4] = ["smpte170m", "bt470bg", "fcc", "smpte240m"];

pub fn bt709_matrix_filter(meta: &Value) -> Option<String> {
    let v = video(meta);
    if truthy(&v["bt2020_or_hdr"]) && !is_rgb(meta) {
        return None;
    }
    if is_rgb(meta) {
        let pre = if v["pix_fmt"] == "pal8" {
            "format=rgb24,"
        } else {
            ""
        };
        return Some(format!("{pre}{}", rgb_to_bt709_filter("yuv444p")));
    }
    let matrix = s(v, "color_space")?;
    if !NON_BT709.contains(&matrix) {
        return None;
    }
    let (mut w, mut h) = (
        v["width"].as_i64().unwrap_or(0),
        v["height"].as_i64().unwrap_or(0),
    );
    if v["rotation"].as_i64().unwrap_or(0).rem_euclid(180) == 90 {
        (w, h) = (h, w);
    }
    let conv = format!(
        "colorspace=ispace={matrix}:iprimaries=bt709:itrc=bt709:space=bt709:primaries=bt709:trc=bt709"
    );
    if w % 2 != 0 || h % 2 != 0 {
        return Some(format!(
            "pad=ceil(iw/2)*2:ceil(ih/2)*2:0:0,{conv},crop=iw-{}:ih-{}:0:0:exact=1",
            w.rem_euclid(2),
            h.rem_euclid(2)
        ));
    }
    Some(conv)
}

fn bt709_line_filter(meta: &Value) -> Option<String> {
    let f = bt709_matrix_filter(meta);
    if truthy(&video(meta)["bt2020_or_hdr"]) && ffmpeg_version() >= (9, 0) {
        let parts: Vec<String> = f
            .into_iter()
            .chain(std::iter::once(
                "setparams=color_primaries=bt709:color_trc=bt709".to_string(),
            ))
            .collect();
        return Some(parts.join(","));
    }
    f
}

pub fn bt709_matrix_args(meta: &Value) -> Vec<String> {
    bt709_line_filter(meta).map(matrix_vf).unwrap_or_default()
}

pub fn hdr_rgb_matrix_args(meta: &Value) -> Vec<String> {
    hdr_rgb_matrix_filter(meta)
        .map(matrix_vf)
        .unwrap_or_default()
}

pub fn bt709_tag_args(encoder: &str) -> Vec<String> {
    if ffmpeg_version() < (7, 1) {
        return [
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
        ]
        .map(String::from)
        .to_vec();
    }
    let p = if encoder == "libx265" {
        "-x265-params"
    } else {
        "-x264-params"
    };
    vec![
        p.into(),
        "colorprim=bt709:transfer=bt709:colormatrix=bt709".into(),
    ]
}

fn sdr_bt709(encoder: &str) -> (String, Vec<String>) {
    if ffmpeg_version() < (7, 1) {
        return (String::new(), bt709_tag_args("libx264"));
    }
    match encoder {
        "libsvtav1" => (
            "color-primaries=1:transfer-characteristics=1:matrix-coefficients=1".into(),
            vec![],
        ),
        "libaom-av1" => (String::new(), vec![]),
        _ => (
            "colorprim=bt709:transfer=bt709:colormatrix=bt709".into(),
            vec![],
        ),
    }
}

/// _x264_raw(crf, preset, keep_bt709=False): no BT.709 tags.
fn x264_raw_untagged(crf: i64, preset: &str) -> Vec<String> {
    let mut a = x264_raw(crf, preset);
    let tags = bt709_tag_args("libx264").len();
    a.truncate(a.len() - tags);
    a
}

fn x264_raw(crf: i64, preset: &str) -> Vec<String> {
    let mut a: Vec<String> = [
        "-c:v",
        "libx264",
        "-preset",
        preset,
        "-crf",
        &crf.to_string(),
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
    ]
    .map(String::from)
    .to_vec();
    a.extend(bt709_tag_args("libx264"));
    a
}

fn hdr10_parts(v: &Value) -> (Value, Value) {
    if v["color_transfer"] != "smpte2084" {
        return (Value::Null, Value::Null);
    }
    let st = &v["hdr10_static"];
    (st["mastering_display"].clone(), st["content_light"].clone())
}

fn hdr10_x265_params(v: &Value) -> String {
    let (md, cl) = hdr10_parts(v);
    let mut out = String::new();
    if truthy(&md) {
        let c = |k: &str| round_int(md[k].as_f64().unwrap_or(0.0) * 50000.0);
        out += &format!(
            ":master-display=G({},{})B({},{})R({},{})WP({},{})L({},{})",
            c("green_x"),
            c("green_y"),
            c("blue_x"),
            c("blue_y"),
            c("red_x"),
            c("red_y"),
            c("white_point_x"),
            c("white_point_y"),
            round_int(md["max_luminance"].as_f64().unwrap_or(0.0) * 10000.0),
            round_int(md["min_luminance"].as_f64().unwrap_or(0.0) * 10000.0)
        );
    }
    if truthy(&cl) {
        out += &format!(":max-cll={},{}", cl["max_content"], cl["max_average"]);
    }
    out
}

fn hdr10_svtav1_params(v: &Value) -> String {
    let (md, cl) = hdr10_parts(v);
    let mut parts = vec![];
    if truthy(&md) {
        let f = |k: &str| {
            let t = format!("{:.5}", md[k].as_f64().unwrap_or(0.0));
            t.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        parts.push(format!(
            "mastering-display=G({},{})B({},{})R({},{})WP({},{})L({},{})",
            f("green_x"),
            f("green_y"),
            f("blue_x"),
            f("blue_y"),
            f("red_x"),
            f("red_y"),
            f("white_point_x"),
            f("white_point_y"),
            f("max_luminance"),
            f("min_luminance")
        ));
    }
    if truthy(&cl) {
        parts.push(format!(
            "content-light={},{}",
            cl["max_content"], cl["max_average"]
        ));
    }
    parts.join(":")
}

pub fn hdr_tag_args(v: &Value) -> Vec<String> {
    vec![
        "-colorspace".into(),
        hdr_line_matrix(v),
        "-color_primaries".into(),
        s(v, "color_primaries").unwrap_or("bt2020").into(),
        "-color_trc".into(),
        source_transfer(v),
    ]
}

fn x265_hdr_params(v: &Value) -> String {
    let cs = hdr_line_matrix(v);
    let prim = s(v, "color_primaries").unwrap_or("bt2020");
    let trc = source_transfer(v);
    if trc == "smpte2084" {
        format!(
            "log-level=error:colorprim={prim}:transfer={trc}:colormatrix={cs}:range=limited:hdr10-opt=1{}",
            hdr10_x265_params(v)
        )
    } else {
        format!("log-level=error:colorprim={prim}:transfer={trc}:colormatrix={cs}")
    }
}

fn clamped_crf(encoder: &str, value: i64, top: i64, requested: i64) -> i64 {
    if value <= top {
        return value;
    }
    warn(
        &format!(
            "{encoder}: CRF {value} (from {requested}) is above the encoder's maximum {top}; encoded at CRF {top}"
        ),
        "crf_clamped",
        vec![
            ("encoder", json!(encoder)),
            ("requested", json!(requested)),
            ("asked", json!(value)),
            ("used", json!(top)),
        ],
    );
    top
}

fn svt_preset(p: &str) -> i64 {
    match p {
        "ultrafast" => 12,
        "superfast" => 11,
        "veryfast" => 10,
        "faster" => 9,
        "fast" => 8,
        "medium" => 6,
        "slow" => 4,
        "slower" => 3,
        "veryslow" => 2,
        "placebo" => 1,
        _ => 6,
    }
}

/// decision.encoder_args: (--codec, --quality, --preset, source) as encoder options.
pub fn encoder_args(codec: &str, crf: i64, preset: &str, meta: &Value) -> Vec<String> {
    encoder_args_keep(codec, crf, preset, meta, true)
}

/// encoder_args(codec, crf, preset, meta, keep_bt709): with keep_bt709=False the SDR line carries
/// no BT.709 tags (color.py --retag's re-encode labels the frames itself).
fn encoder_args_keep(codec: &str, crf: i64, preset: &str, meta: &Value, keep: bool) -> Vec<String> {
    let cpu = cpu_encoder_args(codec, crf, preset, meta, keep);
    crate::gpu::or_chip(codec, crf, meta, keep, cpu)
}

/// x264_args(crf, preset): the SDR line, tagged BT.709 or not.
fn x264_line(crf: i64, preset: &str, keep: bool) -> Vec<String> {
    let cpu = match keep {
        true => x264_raw(crf, preset),
        false => x264_raw_untagged(crf, preset),
    };
    crate::gpu::or_chip("h264", crf, &Value::Null, keep, cpu)
}

/// _cpu_encoder_args(codec, crf, preset, meta, keep_bt709): a codec's line on the CPU.
pub fn cpu_encoder_args(
    codec: &str,
    crf: i64,
    preset: &str,
    meta: &Value,
    keep: bool,
) -> Vec<String> {
    let v = video(meta);
    let hdr = truthy(&v["bt2020_or_hdr"]);
    match codec {
        "h264" => {
            if hdr {
                let what = s(v, "hdr_format").unwrap_or("BT.2020");
                die_hint(
                    format!("--codec h264 cannot carry HDR ({what}): 8-bit H.264 is SDR only"),
                    "run ffmpeg-skill color --to-sdr first, or use --codec hevc / av1 / prores, which keep the source's HDR",
                );
            }
            if keep {
                x264_raw(crf, preset)
            } else {
                x264_raw_untagged(crf, preset)
            }
        }
        "hevc" => {
            if hdr {
                let mut a: Vec<String> = vec![
                    "-c:v".into(),
                    "libx265".into(),
                    "-preset".into(),
                    preset.into(),
                    "-crf".into(),
                    clamped_crf("libx265", crf + 2, 51, crf).to_string(),
                    "-pix_fmt".into(),
                    "yuv420p10le".into(),
                    "-tag:v".into(),
                    "hvc1".into(),
                    "-x265-params".into(),
                    x265_hdr_params(v),
                ];
                a.extend(hdr_tag_args(v));
                a.extend(["-movflags".into(), "+faststart".into()]);
                return a;
            }
            let (params, extra) = if keep {
                sdr_bt709("libx265")
            } else {
                (String::new(), vec![])
            };
            let mut a: Vec<String> = vec![
                "-c:v".into(),
                "libx265".into(),
                "-preset".into(),
                preset.into(),
                "-crf".into(),
                crf.to_string(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-tag:v".into(),
                "hvc1".into(),
                "-x265-params".into(),
                format!(
                    "log-level=error{}",
                    if params.is_empty() {
                        String::new()
                    } else {
                        format!(":{params}")
                    }
                ),
            ];
            a.extend(extra);
            a.extend(["-movflags".into(), "+faststart".into()]);
            a
        }
        "av1" => {
            let pix = if hdr { "yuv420p10le" } else { "yuv420p" };
            let encs = ffmpeg_encoders();
            let mut a: Vec<String>;
            // with a list that cannot be read, the encoder most builds have
            if encs.is_empty() || encs.contains("libsvtav1") {
                a = vec![
                    "-c:v".into(),
                    "libsvtav1".into(),
                    "-preset".into(),
                    svt_preset(preset).to_string(),
                    "-crf".into(),
                    clamped_crf("libsvtav1", crf, 63, crf).to_string(),
                    "-pix_fmt".into(),
                    pix.into(),
                ];
                if hdr {
                    let svt = hdr10_svtav1_params(v);
                    if !svt.is_empty() {
                        a.extend(["-svtav1-params".into(), svt]);
                    }
                    a.extend(hdr_tag_args(v));
                } else if keep {
                    let (params, extra) = sdr_bt709("libsvtav1");
                    if !params.is_empty() {
                        a.extend(["-svtav1-params".into(), params]);
                    }
                    a.extend(extra);
                }
            } else if encs.contains("libaom-av1") {
                // the slower AV1 encoder, with its own CRF scale and speed setting
                record_fallback(
                    "--codec av1: this ffmpeg build has no libsvtav1 (SVT-AV1), so libaom-av1 encodes instead (slower; -cpu-used 6, its own CRF scale)",
                    "av1_encoder_libaom",
                    vec![
                        ("wanted", json!("libsvtav1")),
                        ("used", json!("libaom-av1")),
                    ],
                );
                let crf = clamped_crf("libaom-av1", crf, 63, crf).to_string();
                a = [
                    "-c:v",
                    "libaom-av1",
                    "-crf",
                    &crf,
                    "-b:v",
                    "0",
                    "-cpu-used",
                    "6",
                    "-row-mt",
                    "1",
                    "-pix_fmt",
                    pix,
                ]
                .map(String::from)
                .to_vec();
                if hdr {
                    a.extend(hdr_tag_args(v));
                } else if keep {
                    a.extend(sdr_bt709("libaom-av1").1);
                }
            } else {
                refuse(
                    "missing_tool",
                    "encoder_missing",
                    "--codec av1 needs an AV1 encoder (libsvtav1 or libaom-av1) and this ffmpeg build has neither",
                    Some("install an ffmpeg built with SVT-AV1 (most distribution builds are), or use --codec hevc".into()),
                    json!({"codec": "av1", "encoders": ["libsvtav1", "libaom-av1"]}),
                );
            }
            a.extend(["-movflags".into(), "+faststart".into()]);
            a
        }
        "prores" => {
            if !ffmpeg_encoders().contains("prores_ks") {
                refuse(
                    "missing_tool",
                    "encoder_missing",
                    "--codec prores needs the prores_ks encoder and this ffmpeg build has none",
                    None,
                    json!({"codec": "prores", "encoders": ["prores_ks"]}),
                );
            }
            let mut a: Vec<String> = [
                "-c:v",
                "prores_ks",
                "-profile:v",
                "3",
                "-vendor",
                "apl0",
                "-pix_fmt",
                "yuv422p10le",
            ]
            .map(String::from)
            .to_vec();
            if hdr {
                a.extend(hdr_tag_args(v));
            }
            a
        }
        other => crate::state::die(format!(
            "unknown --codec {} (one of h264, hevc, av1, prores)",
            crate::py::repr(other)
        )),
    }
}

/// decision.video_args(meta, crf, preset): the encoder line that keeps what the source is.
pub fn video_args(meta: &Value, crf: i64, preset: &str) -> Vec<String> {
    let codec = st().codec.clone();
    let alpha = st().alpha_line.is_some();
    let v = video(meta);
    let mut fix = if crate::color::keeps_source_tags() {
        vec![]
    } else {
        bt709_matrix_args(meta)
    };
    let rgb_hdr = hdr_rgb_matrix_args(meta);
    fix = if alpha {
        fix
    } else if !rgb_hdr.is_empty() {
        rgb_hdr
    } else if truthy(&v["bt2020_or_hdr"]) {
        vec![]
    } else {
        fix
    };
    let mut line = if let Some(c) = codec {
        encoder_args(&c, crf, preset, meta)
    } else if !truthy(&v["bt2020_or_hdr"]) {
        x264_line(crf, preset, true)
    } else {
        encoder_args("hevc", crf, preset, meta)
    };
    line.extend(fix);
    line
}

/// decision.source_codec_video_args(meta, crf, preset, keep_hevc): video_args(), except that with
/// `keep_hevc` an SDR HEVC source re-encodes to HEVC (cut.py --keep-hevc, the default since 3.0.0).
pub fn source_codec_video_args(
    meta: &Value,
    crf: i64,
    preset: &str,
    keep_hevc: bool,
) -> Vec<String> {
    let v = video(meta);
    if keep_hevc
        && st().codec.is_none()
        && v["codec"].as_str() == Some("hevc")
        && !truthy(&v["bt2020_or_hdr"])
    {
        let mut a = encoder_args("hevc", crf, preset, meta);
        a.extend(bt709_matrix_args(meta));
        return a;
    }
    video_args(meta, crf, preset)
}

pub fn aac_args() -> Vec<String> {
    ["-c:a", "aac", "-b:a", "192k"].map(String::from).to_vec()
}

/// A frame rate --fps was given as: its value, and the exact text a filter or -r is written with.
#[derive(Clone, Debug)]
pub struct Rate {
    pub value: f64,
    pub text: String,
    /// numerator/denominator when it was given as a rational
    pub exact: Option<(i128, i128)>,
}

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// --fps as fps_value() reads it: Err(message) as argparse would print it after "argument --fps: ".
pub fn fps_value(value: &str) -> Result<Rate, String> {
    let bad =
        || format!("'{value}' is not a frame rate: give a number or a rational such as 30000/1001");
    let t = value.trim();
    if value.contains('/') {
        // Fraction("n/d"): optional sign, digits (underscores between them), whitespace around
        let (n, d) = t.split_once('/').ok_or_else(bad)?;
        let int = |x: &str, signed: bool| -> Option<i128> {
            let y = if signed {
                x.strip_prefix(['+', '-']).unwrap_or(x)
            } else {
                x
            };
            if y.is_empty()
                || !y.chars().all(|c| c.is_ascii_digit() || c == '_')
                || y.starts_with('_')
                || y.ends_with('_')
                || y.contains("__")
            {
                return None;
            }
            x.replace('_', "").parse::<i128>().ok()
        };
        let (Some(n), Some(d)) = (int(n.trim_end(), true), int(d.trim_start(), false)) else {
            return Err(bad());
        };
        if n.to_string().len() > 30 || d == 0 {
            return Err(bad());
        }
        let gg = gcd(n, d).max(1);
        let (n, d) = (n / gg, d / gg);
        let rate = n as f64 / d as f64;
        if !rate.is_finite() {
            return Err(format!("{} is not a finite number", crate::py::repr(value)));
        }
        return Ok(Rate {
            value: rate,
            text: format!("{n}/{d}"),
            exact: Some((n, d)),
        });
    }
    let rate = crate::state::parse_py_float(value).ok_or_else(bad)?;
    if !rate.is_finite() {
        return Err(format!("{} is not a finite number", crate::py::repr(value)));
    }
    Ok(Rate {
        value: rate,
        text: g(rate),
        exact: None,
    })
}

/// A rational (num, den) in lowest terms with a positive denominator.
pub type Frac = (i128, i128);

fn frac(n: i128, d: i128) -> Frac {
    let gg = gcd(n, d).max(1);
    let (n, d) = (n / gg, d / gg);
    if d < 0 { (-n, -d) } else { (n, d) }
}

/// Fraction(x) of a float, exactly.
pub fn frac_of_f64(x: f64) -> Frac {
    if x == 0.0 {
        return (0, 1);
    }
    let bits = x.to_bits();
    let sign = if bits >> 63 == 1 { -1i128 } else { 1 };
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let mant = (bits & ((1u64 << 52) - 1)) as i128;
    let (m, e) = if exp == 0 {
        (mant, -1074)
    } else {
        (mant | (1i128 << 52), exp - 1075)
    };
    if e >= 0 {
        frac(sign * (m << e.min(70)), 1)
    } else if -e <= 120 {
        frac(sign * m, 1i128 << (-e))
    } else {
        (0, 1)
    }
}

/// Fraction.limit_denominator (CPython 3.12).
pub fn limit_denominator(f: Frac, max_d: i128) -> Frac {
    if f.1 <= max_d {
        return f;
    }
    let (mut p0, mut q0, mut p1, mut q1) = (0i128, 1i128, 1i128, 0i128);
    let (mut n, mut d) = f;
    loop {
        let a = n.div_euclid(d);
        let q2 = q0 + a * q1;
        if q2 > max_d {
            break;
        }
        (p0, q0, p1, q1) = (p1, q1, p0 + a * p1, q2);
        (n, d) = (d, n - a * d);
    }
    let k = (max_d - q0).div_euclid(q1);
    if 2 * d * (q0 + k * q1) <= f.1 {
        frac(p1, q1)
    } else {
        frac(p0 + k * p1, q0 + k * q1)
    }
}

pub fn exact_rate(fps: f64) -> Frac {
    exact_rate_opt(fps).unwrap_or_else(|| {
        crate::state::die(format!(
            "frame rate {} is not usable for a timeline",
            crate::py_float(fps)
        ))
    })
}

/// timeline.exact_rate(fps): the NTSC rates exactly, any other limited to a denominator of 1001;
/// None where Python raises TimelineError (a rate that limits to 0 or below).
pub fn exact_rate_opt(fps: f64) -> Option<Frac> {
    for (approx, exact) in [
        (23.976, (24000, 1001)),
        (29.97, (30000, 1001)),
        (59.94, (60000, 1001)),
        (47.952, (48000, 1001)),
        (119.88, (120000, 1001)),
    ] {
        if (fps - approx).abs() < 0.01 {
            return Some(exact);
        }
    }
    let f = limit_denominator(frac_of_f64(fps), 1001);
    if f.0 <= 0 { None } else { Some(f) }
}

pub fn drop_frame(drop: bool, rate: Frac) -> bool {
    drop && rate.1 == 1001 && [30, 60].contains(&round_int(rate.0 as f64 / rate.1 as f64))
}

pub fn start_tc_frames(tc: &Value, rate: Frac) -> i128 {
    let value = tc["value"].as_str().unwrap_or("").trim().to_string();
    let parts: Vec<&str> = value.split([':', ';', '.']).collect();
    let sep_ok = value.len() >= 11
        && value.as_bytes()[2] == b':'
        && value.as_bytes()[5] == b':'
        && b":;.".contains(&value.as_bytes()[8]);
    if parts.len() != 4
        || !sep_ok
        || parts[..3].iter().any(|p| p.len() != 2)
        || !(2..=3).contains(&parts[3].len())
        || parts.iter().any(|p| !p.chars().all(|c| c.is_ascii_digit()))
    {
        return 0;
    }
    let nums: Vec<i128> = parts.iter().map(|p| p.parse().unwrap()).collect();
    let (h, mi, se, fr) = (nums[0], nums[1], nums[2], nums[3]);
    let nominal = round_int(rate.0 as f64 / rate.1 as f64) as i128;
    if mi > 59 || se > 59 || fr >= nominal {
        return 0;
    }
    let mut frames = ((h * 60 + mi) * 60 + se) * nominal + fr;
    if drop_frame(tc["drop_frame"].as_bool().unwrap_or(false), rate) {
        if se == 0 && mi % 10 != 0 && fr < nominal / 15 {
            return 0;
        }
        let minutes = h * 60 + mi;
        frames -= (nominal / 15) * (minutes - minutes / 10);
    }
    frames
}

pub fn tc_text(frames: i128, fps: i128) -> String {
    let (h, rem) = (frames.div_euclid(fps * 3600), frames.rem_euclid(fps * 3600));
    let (m, rem) = (rem.div_euclid(fps * 60), rem.rem_euclid(fps * 60));
    let (s, f) = (rem.div_euclid(fps), rem.rem_euclid(fps));
    format!("{h:02}:{m:02}:{s:02}:{f:02}")
}

pub fn tc_label(frames: i128, rate: Frac, drop: bool) -> String {
    let nominal = round_int(rate.0 as f64 / rate.1 as f64) as i128;
    if !drop_frame(drop, rate) {
        return if nominal >= 1 {
            tc_text(frames.rem_euclid(nominal * 86400), nominal)
        } else {
            tc_text(frames, nominal)
        };
    }
    let d = nominal / 15;
    let mut frames = frames.rem_euclid((nominal * 600 - d * 9) * 144);
    let (per_10, per_min) = (nominal * 600 - d * 9, nominal * 60 - d);
    let (tens, rem) = (frames.div_euclid(per_10), frames.rem_euclid(per_10));
    frames += d * 9 * tens
        + if rem > d {
            d * (rem - d).div_euclid(per_min)
        } else {
            0
        };
    let t = tc_text(frames, nominal);
    format!("{};{}", &t[..t.len() - 3], &t[t.len() - 2..])
}

/// timeline.output_timecode_args(meta, 0.0, rate): the start label of an output delivered at
/// another rate, counted at that rate.
fn output_timecode_args(meta: &Value, rate: f64) -> Vec<String> {
    output_timecode_args_at(meta, Some(0.0), Some(rate))
}

/// timeline.output_timecode_args(meta, first_frame, rate): the start label of the source frame
/// `first_frame` seconds after the source's first, counted at `rate` (None: the source's own);
/// `first_frame` None writes no label.
pub fn output_timecode_args_at(
    meta: &Value,
    first_frame: Option<f64>,
    rate: Option<f64>,
) -> Vec<String> {
    let tc = &meta["timecode"];
    let fps = video(meta)["fps"].as_f64();
    let Some(fps) = fps.filter(|f| *f != 0.0) else {
        return vec![];
    };
    if !truthy(&tc["value"]) {
        return vec![];
    }
    let Some(first_frame) = first_frame else {
        st().expected_timecode = Some(String::new());
        return vec![
            "-metadata:s:v:0".into(),
            "timecode=".into(),
            "-metadata".into(),
            "timecode=".into(),
        ];
    };
    let src = exact_rate(fps);
    let out = match rate.filter(|r| *r != 0.0) {
        Some(r) => exact_rate(r),
        None => src,
    };
    let drop = drop_frame(tc["drop_frame"].as_bool().unwrap_or(false), out);
    let nominal = round_int(out.0 as f64 / out.1 as f64) as i128;
    let mut label = String::new();
    if nominal >= 1 {
        let day = if drop {
            (nominal * 600 - (nominal / 15) * 9) * 144
        } else {
            nominal * 86400
        };
        // (start / src + first_frame) * out, rounded half up
        let start = start_tc_frames(tc, src);
        let ff = limit_denominator(frac_of_f64(first_frame), 1_000_000);
        let pos = frac(
            (start * src.1 * ff.1 + ff.0 * src.0) * out.0,
            src.0 * ff.1 * out.1,
        );
        let frames = (2 * pos.0 + pos.1).div_euclid(2 * pos.1);
        label = tc_label(frames.rem_euclid(day), out, drop);
    }
    st().expected_timecode = Some(label.clone());
    vec![
        "-metadata:s:v:0".into(),
        format!("timecode={label}"),
        "-metadata".into(),
        format!("timecode={label}"),
    ]
}

/// timeline.output_timecode_args(meta, first_frame, rate): the start label of the source frame an
/// output starts on, `first_frame` seconds after the source picture's first (None: no label at
/// all, a join), counted at `rate` when the output is delivered at another rate.
pub fn timecode_args(meta: &Value, first_frame: Option<f64>, rate: Option<f64>) -> Vec<String> {
    let tc = &meta["timecode"];
    let Some(fps) = video(meta)["fps"].as_f64().filter(|f| *f != 0.0) else {
        return vec![];
    };
    if !truthy(&tc["value"]) {
        return vec![];
    }
    let mut label = String::new();
    if let Some(ff) = first_frame {
        let src = exact_rate(fps);
        let out = match rate.filter(|r| *r != 0.0) {
            Some(r) => exact_rate(r),
            None => src,
        };
        let drop = drop_frame(tc["drop_frame"].as_bool().unwrap_or(false), out);
        let nominal = round_int(out.0 as f64 / out.1 as f64) as i128;
        if nominal >= 1 {
            let day = if drop {
                (nominal * 600 - (nominal / 15) * 9) * 144
            } else {
                nominal * 86400
            };
            let f = limit_denominator(frac_of_f64(ff), 1_000_000);
            let start = start_tc_frames(tc, src);
            // (start / src + f) * out, rounded half up
            let num = (start * src.1 * f.1 + f.0 * src.0) * out.0;
            let den = src.0 * f.1 * out.1;
            let frames = (2 * num + den).div_euclid(2 * den);
            label = tc_label(frames.rem_euclid(day), out, drop);
        }
    }
    st().expected_timecode = Some(label.clone());
    vec![
        "-metadata:s:v:0".into(),
        format!("timecode={label}"),
        "-metadata".into(),
        format!("timecode={label}"),
    ]
}

/// cfr_args(meta, fps): a constant output rate for a VFR source, or the --fps asked for.
pub fn cfr_args(meta: &Value, fps: Option<&Rate>) -> Vec<String> {
    let v = video(meta);
    if fps.is_none() && !truthy(&v["variable_frame_rate_suspected"]) {
        return vec![];
    }
    let src_fps = v["fps"].as_f64().filter(|f| *f != 0.0);
    let mut rate = fps
        .map(|r| r.value)
        .filter(|r| *r != 0.0)
        .or(src_fps)
        .unwrap_or(30.0);
    if (rate - rate.round_ties_even()).abs() < 0.02 {
        rate = rate.round_ties_even();
    }
    let relabel = match (fps, src_fps) {
        (Some(f), Some(sf)) if (f.value - sf).abs() > 0.01 => output_timecode_args(meta, rate),
        _ => vec![],
    };
    let text = match fps {
        Some(f) => f.text.clone(),
        None => g(rate),
    };
    let mut a = vec!["-fps_mode".into(), "cfr".into(), "-r".into(), text];
    a.extend(relabel);
    a
}

/// with_cfr(chain, meta, fps): the chain with the conform's fps filter last.
pub fn with_cfr(chain: &str, meta: &Value, fps: Option<&Rate>) -> String {
    let args = cfr_args(meta, fps);
    if args.is_empty() {
        return chain.to_string();
    }
    let r = &args[args.iter().position(|a| a == "-r").unwrap() + 1];
    let f = format!("fps={r}");
    if chain.contains(';') {
        format!("{f},{chain}")
    } else if chain.is_empty() {
        f
    } else {
        format!("{chain},{f}")
    }
}

/// <stem>_<suffix>.<ext>, .mp4 for a WebM source or one without an extension.
pub fn default_output(input: &str, suffix: &str) -> String {
    let ext = crate::os::path_suffix(input);
    let new_ext = match ext.trim_start_matches('.') {
        "" => "mp4",
        e if e.eq_ignore_ascii_case("webm") => "mp4",
        e => e,
    };
    default_output_ext(input, suffix, new_ext)
}

/// `12.345s`, or `?s` with no duration.
pub fn fmt_secs(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{x:.3}s"),
        None => "?s".into(),
    }
}

/// `n` rounded (halves to even), then up to even.
pub fn even(n: f64) -> i64 {
    let v = round_int(n);
    if v % 2 == 0 { v } else { v + 1 }
}

// ---- the time and frame helpers reverse, pad and background use --------------------------------

/// rate_text(fps): a rational --fps exactly (30000/1001), any other rate as `g`.
pub fn rate_text(fps: Option<&Rate>, default: f64) -> String {
    match fps {
        Some(r) => r.text.clone(),
        None => g(default),
    }
}

/// The source's own rate (`times` it) with its exact text: probe()'s `fps` is 29.97 for 30000/1001,
/// which a filter and -r read back as 2997/100. A variable-rate source has an average only.
pub fn source_rate(meta: &Value, times: i128) -> Rate {
    let v = video(meta);
    let fps = v["fps"].as_f64().filter(|f| *f != 0.0).unwrap_or(30.0);
    let keys: &[&str] = if truthy(&v["variable_frame_rate_suspected"]) {
        &[]
    } else {
        &["r_frame_rate", "avg_frame_rate"]
    };
    for key in keys {
        let Some((n, d)) = v[*key].as_str().and_then(|t| t.split_once('/')) else {
            continue;
        };
        let (Ok(n), Ok(d)) = (n.parse::<i128>(), d.parse::<i128>()) else {
            continue;
        };
        if d == 0 || (n as f64 / d as f64 - fps).abs() >= 0.001 {
            continue;
        }
        let gg = gcd(n * times, d).max(1);
        let (n, d) = (n * times / gg, d / gg);
        let text = if d == 1 {
            n.to_string()
        } else {
            format!("{n}/{d}")
        };
        if let Ok(rate) = fps_value(&text) {
            return rate;
        }
    }
    fps_value(&g(fps * times as f64)).expect("a source's rate")
}

/// decision.time_arg(value, flag, fps): parse_time() or a `kind: input` refusal naming the flag,
/// and the SMPTE hint die() adds when an hh:mm:ss:ff time reads past a timecoded source's end.
pub fn time_arg(value: &str, flag: &str, fps: Option<f64>) -> f64 {
    time_arg_in(value, flag, fps, None)
}

/// time_arg(value, flag, fps, source=meta): a time in another input than the first, whose SMPTE
/// hint is judged against that input's own timecode and length.
pub fn time_arg_in(value: &str, flag: &str, fps: Option<f64>, source: Option<&Value>) -> f64 {
    match read_time(value, fps) {
        Ok(t) => {
            // a point or a length is not before the start; an offset reads its sign first
            if t < 0.0 {
                crate::state::die(format!(
                    "{flag} {} is negative: a time or a length here is 0 or more",
                    crate::py::repr(value)
                ));
            }
            // `pad --start 1e9` would write black for days
            if t.abs() > 3.6e6 {
                crate::state::die(format!(
                    "{flag} {} is more than a thousand hours: no file here is that long",
                    crate::py::repr(value)
                ));
            }
            remember_smpte_hint(value, flag, fps, t, source);
            t
        }
        Err(TimeErr::MissingFps(e)) => {
            crate::state::die(format!("{flag} {}: {e}", crate::py::repr(value)))
        }
        Err(TimeErr::Bad(e) | TimeErr::Field(e)) => crate::state::die(format!(
            "{flag} {}: {e} (use seconds, mm:ss, hh:mm:ss.ms, or hh:mm:ss:ff at the source's fps or with an explicit @fps suffix)",
            crate::py::repr(value)
        )),
    }
}

/// decision.whole_numbers(text, sep, count, signed): `count` whole numbers written plainly and
/// split by `sep` (16:9, 4x3, -20,10), or None: no sign (but a leading '-' when `signed`), space or
/// underscore. A number past i128 is held at +-10^30, as py_int_clamped() holds it.
pub fn whole_numbers(text: &str, sep: char, count: usize, signed: bool) -> Option<Vec<i128>> {
    let parts: Vec<&str> = text.split(sep).collect();
    if parts.len() != count {
        return None;
    }
    parts
        .iter()
        .map(|p| {
            let digits = if signed {
                p.strip_prefix('-').unwrap_or(p)
            } else {
                p
            };
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            crate::py::py_int_clamped(p)
        })
        .collect()
}

/// decision.signed_time_arg(value, flag, fps): time_arg() for an offset that may be negative: one
/// leading '-'/'+' is the sign and the rest is an ordinary time.
pub fn signed_time_arg(value: &str, flag: &str, fps: Option<f64>) -> f64 {
    let t = crate::analysis::py_strip(value);
    let (sign, rest) = match t.chars().next() {
        Some('-') => (-1.0, crate::analysis::py_strip(&t[1..])),
        Some('+') => (1.0, crate::analysis::py_strip(&t[1..])),
        _ => (1.0, t),
    };
    if rest.is_empty() {
        crate::state::die(format!(
            "{flag} {}: not a time (use seconds, mm:ss, hh:mm:ss.ms, or hh:mm:ss:ff)",
            crate::py::repr(value)
        ));
    }
    sign * time_arg(rest, flag, fps)
}

/// emit.file_origin(meta): the container's start time, else its earliest stream's.
pub fn file_origin(meta: &Value) -> f64 {
    if let Some(s) = meta["start_time"].as_f64() {
        return s;
    }
    ["video", "audio"]
        .iter()
        .filter_map(|k| meta[*k]["start_time"].as_f64())
        .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.min(x))))
        .unwrap_or(0.0)
}

/// stream_starts(meta): where the video and the audio start on the graph's clock.
pub fn stream_starts(meta: &Value) -> (f64, f64) {
    let origin = file_origin(meta);
    let f = |k: &str| meta[k]["start_time"].as_f64().map_or(0.0, |s| s - origin);
    (f("video"), f("audio"))
}

pub const HELD_FRAMES_WARN_BYTES: i128 = 2 * 1024 * 1024 * 1024;

/// held_frames_bytes(v, frames)
pub fn held_frames_bytes(v: &Value, frames: f64) -> i128 {
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    let mut planes =
        if pix.contains("444") || ["gbr", "rgb", "bgr"].iter().any(|p| pix.starts_with(p)) {
            3.0
        } else if pix.contains("422") {
            2.0
        } else {
            1.5
        };
    if ["yuva", "gbra", "rgba", "bgra", "argb", "abgr", "ya"]
        .iter()
        .any(|p| pix.starts_with(p))
    {
        planes += 1.0;
    }
    let depth = if v["bit_depth"].as_i64().filter(|d| *d != 0).unwrap_or(8) > 8 {
        2.0
    } else {
        1.0
    };
    let w = v["width"].as_i64().unwrap_or(0) as f64;
    let h = v["height"].as_i64().unwrap_or(0) as f64;
    (w * h * planes * depth * frames.max(0.0)).trunc() as i128
}

/// frame_rate(meta): r_frame_rate, else fps; 0.0 when unknown.
pub fn frame_rate(meta: &Value) -> f64 {
    let v = video(meta);
    let r = v["r_frame_rate"].as_str().unwrap_or("");
    let (num, den) = match r.split_once('/') {
        Some((n, d)) => (n, d),
        None => (r, ""),
    };
    let parse = |s: &str| crate::state::parse_py_float(s);
    let rate = match (
        parse(num),
        if den.is_empty() {
            Some(1.0)
        } else {
            parse(den)
        },
    ) {
        (Some(n), Some(d)) if d != 0.0 => n / d,
        _ => 0.0,
    };
    if !(rate > 0.0 && rate <= 240.0) {
        return v["fps"].as_f64().unwrap_or(0.0);
    }
    rate
}

/// Fraction(str(x)) of an "n/d" or integer text, in lowest terms.
fn text_fraction(s: &str) -> Option<(i128, i128)> {
    let s = s.trim();
    let (n, d) = match s.split_once('/') {
        Some((n, d)) => (
            n.trim().parse::<i128>().ok()?,
            d.trim().parse::<i128>().ok()?,
        ),
        None => (s.parse::<i128>().ok()?, 1),
    };
    if d == 0 {
        return None;
    }
    let f = frac(n, d);
    Some(f)
}

/// frame_durations(meta, rate): an fps filter at the video's own rate.
pub fn frame_durations(meta: &Value, rate: f64) -> String {
    let q = text_fraction(video(meta)["r_frame_rate"].as_str().unwrap_or(""));
    if let Some((n, d)) = q
        && (n as f64 / d as f64 - rate).abs() < 1e-6
    {
        return format!("fps={n}/{d}");
    }
    format!("fps={rate:.6}")
}

/// av_trim(start, None): the video and audio filters that cut from `start` to the end.
pub fn av_trim(start: f64, end: Option<f64>, rate: f64) -> (String, String) {
    let half = if rate != 0.0 { 0.5 / rate } else { 0.0 };
    let vend = end
        .map(|e| format!(":end={:.6}", e - half))
        .unwrap_or_default();
    let aend = end.map(|e| format!(":end={e:.6}")).unwrap_or_default();
    (
        format!(
            "trim=start={:.6}{vend},setpts=PTS-{start:.6}/TB",
            start - half
        ),
        format!(
            "atrim=start={start:.6}{aend},asetpts=PTS-{start:.6}/TB,aresample=async=1:first_pts=0"
        ),
    )
}

/// Freeze and reverse operate on the file clock. When the tracks start
/// apart, fill the missing picture with the nearest frame and missing sound
/// with silence *before* splitting or reversing either stream. Less than a
/// frame is no such gap: the 21 ms of AAC priming in every ordinary Matroska
/// or TS file are silence, and what is seen and heard is already in step.
pub fn offset_span(meta: &Value) -> Option<f64> {
    let (v, a) = stream_starts(meta);
    let rate = delivered_rate(meta).unwrap_or_else(|| frame_rate(meta));
    if !truthy(&meta["audio"]) || (v - a).abs() * rate < 1. {
        return None;
    }
    // FFmpeg's Matroska muxer includes a positive start in the end
    // timestamp. Other formats report elapsed time. Negative AAC priming
    // is already included in the Matroska duration.
    let origin = if meta["format"]
        .as_str()
        .is_some_and(|f| f.split(',').any(|k| matches!(k, "matroska" | "webm")))
    {
        file_origin(meta).max(0.)
    } else {
        0.
    };
    let end = |track: &str, start: f64| {
        meta[track]["duration"]
            .as_f64()
            .filter(|d| *d > 0.)
            .map(|d| start + d)
            .or_else(|| {
                meta["duration"]
                    .as_f64()
                    .map(|d| d - origin)
                    .filter(|d| *d > 0.)
            })
            .unwrap_or_else(|| {
                crate::state::die(format!("cannot measure the end of offset {track}"))
            })
    };
    Some(end("video", v).max(end("audio", a)) + offset_lead(meta, rate).1)
}

/// Where the picture of such a file starts, on a whole frame, and how far everything moved to get there:
/// never back, which would cut off the beginning of the sound. 21 ms are half a frame at 24 fps, where
/// Matroska's whole milliseconds fell on either side in turn: a third of the frames was lost.
pub fn offset_lead(meta: &Value, rate: f64) -> (f64, f64) {
    let start = stream_starts(meta).0.max(0.);
    let lead = (start * rate - 1e-3).ceil().max(0.) / rate;
    (lead, (lead - start).max(0.))
}

pub fn offset_frames(span: f64, rate: f64) -> i64 {
    (span * rate - 1e-6).ceil().max(1.) as i64
}

/// Where the chapters of such a file count from: its clock, or its first moment when one of them would
/// be before that (FFmpeg moves the streams with -output_ts_offset, and not the chapters). They move
/// with the sound.
pub fn chapter_origin(meta: &Value, rate: f64) -> f64 {
    let origin = file_origin(meta);
    let moved = offset_lead(meta, rate).1;
    let before = |c: &Value| c["start"].as_f64().unwrap_or(0.) < origin - 1e-3;
    if meta["chapters"]
        .as_array()
        .is_some_and(|c| c.iter().any(before))
    {
        -moved
    } else {
        origin - moved
    }
}

pub fn offset_filters(meta: &Value, span: f64, rate: f64) -> (String, String) {
    let frames = offset_frames(span, rate);
    // The sound moves by what the picture moved to get there.
    let (lead, moved) = offset_lead(meta, rate);
    let end = frames as f64 / rate;
    let grid = frame_durations(meta, rate);
    (
        format!(
            "setpts=PTS-STARTPTS+{lead:.6}/TB,{grid}:start_time=0,tpad=stop_mode=clone:stop={frames},trim=end_frame={frames},settb=AVTB,setpts=PTS-STARTPTS,"
        ),
        format!(
            "asetpts=PTS+{moved:.6}/TB,aresample=async=1:first_pts=0,apad=whole_dur={end:.6},atrim=end={end:.6},asetpts=N/SR/TB,"
        ),
    )
}

/// av_clip_length(meta, fps)
pub fn av_clip_length(meta: &Value, fps: f64) -> f64 {
    let v = meta["video"]["duration"].as_f64().filter(|d| *d != 0.0);
    let Some(v) = v else {
        let path = meta["file"].as_str().unwrap_or("the input").to_string();
        return crate::analysis::input_length(meta, &path);
    };
    let mut a = meta["audio"]["duration"].as_f64().filter(|d| *d != 0.0);
    if let Some(x) = a {
        let (v0, a0) = stream_starts(meta);
        a = Some(x + a0 - v0);
    }
    if let Some(a) = a
        && a != 0.0
        && fps != 0.0
        && a > v + 1.0 / fps
    {
        return a;
    }
    v
}

/// cfr_filter(meta, fps) without a seek: the fps filter on cfr_args()'s grid, or "".
pub fn cfr_filter(meta: &Value, fps: Option<&Rate>) -> String {
    let args = cfr_args(meta, fps);
    if args.is_empty() {
        return String::new();
    }
    format!(
        "fps={}",
        args[args.iter().position(|a| a == "-r").unwrap() + 1]
    )
}

/// delivered_rate(meta): the -r cfr_args(meta) forces, or None.
pub fn delivered_rate(meta: &Value) -> Option<f64> {
    let args = cfr_args(meta, None);
    args.last().and_then(|t| crate::state::parse_py_float(t))
}

/// silence_filter(rate, lead, tail)
pub fn silence_filter(rate: Option<i64>, lead: Option<f64>, tail: Option<f64>) -> String {
    let amounts: Vec<f64> = [lead, tail].into_iter().flatten().collect();
    if let Some(rate) = rate.filter(|r| *r != 0) {
        let r = rate as f64;
        if amounts
            .iter()
            .any(|v| round_int(v * r) != round_int(crate::round_to(*v, 3) * r))
        {
            let mut parts = vec![format!("aformat=sample_rates={rate}")];
            if let Some(l) = lead.filter(|l| *l != 0.0) {
                parts.push(format!("adelay={}S:all=1", round_int(l * r)));
            }
            if let Some(t) = tail.filter(|t| *t != 0.0) {
                parts.push(format!("apad=pad_len={}", round_int(t * r)));
            }
            return parts.join(",");
        }
    }
    let mut parts = vec![];
    if let Some(l) = lead {
        parts.push(format!("adelay={}:all=1", round_int(l * 1000.0)));
    }
    if let Some(t) = tail {
        parts.push(format!("apad=pad_dur={t:.3}"));
    }
    parts.join(",")
}

fn too_long(seconds: f64) -> ! {
    crate::state::die(format!(
        "{} s of still picture are more than can be counted in frames",
        crate::py::g(seconds)
    ))
}

/// tpad_length(seconds, meta): how long tpad=start_duration={seconds:.3f} really pads.
pub fn tpad_length(seconds: f64, meta: &Value) -> f64 {
    let v = video(meta);
    let rate = frame_rate(meta);
    if rate == 0.0 || truthy(&v["variable_frame_rate_suspected"]) {
        return seconds;
    }
    let exact = match text_fraction(v["r_frame_rate"].as_str().unwrap_or("")) {
        Some((n, d)) if (n as f64 / d as f64 - rate).abs() <= 1e-6 => (n, d),
        _ => limit_denominator(frac_of_f64(rate), 1001),
    };
    // Fraction(f"{seconds:.3f}"): thousandths, exactly
    let text = format!("{seconds:.3}");
    let neg = text.starts_with('-');
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    let Ok(m) = digits.parse::<i128>() else {
        too_long(seconds);
    };
    let m = if neg { -m } else { m };
    // floor(m/1000 * n/d + 1/2)
    let (num, den) = (
        m.checked_mul(exact.0)
            .and_then(|x| x.checked_mul(2))
            .and_then(|x| x.checked_add(1000 * exact.1))
            .unwrap_or_else(|| too_long(seconds)),
        2000 * exact.1,
    );
    let frames = num.div_euclid(den);
    // float(Fraction(frames) / exact), correctly rounded
    let q = frac(frames * exact.1, exact.0);
    q.0 as f64 / q.1 as f64
}

/// decision._remember_smpte_hint(): an hh:mm:ss:ff time past the end of a source that carries a
/// start timecode was likely typed off that timecode; the hint names the frame it would be.
fn remember_smpte_hint(
    value: &str,
    flag: &str,
    fps: Option<f64>,
    seconds: f64,
    source: Option<&Value>,
) {
    let tc = match source {
        Some(m) => m["timecode"]["value"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|own| (own.to_string(), m["duration"].as_f64())),
        None => st().source_timecode.clone(),
    };
    let Some((start_tc, duration)) = tc else {
        return;
    };
    let stripped = value.trim();
    let text = if value.contains('@') {
        stripped.rsplit_once('@').map(|x| x.0).unwrap_or("")
    } else {
        stripped
    };
    if text.split(':').count() != 4 {
        return;
    }
    let mut rate = fps;
    if value.contains('@') {
        match crate::state::parse_py_float(value.rsplit_once('@').unwrap().1) {
            Some(r) => rate = Some(r),
            None => return,
        }
    }
    // re.sub(r"[;.](\d+)$", r":\1", start_tc)
    let tc = {
        let digits = start_tc.len()
            - start_tc
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .len();
        let cut = start_tc.len() - digits;
        if digits > 0 && cut > 0 && matches!(&start_tc[cut - 1..cut], ";" | ".") {
            format!("{}:{}", &start_tc[..cut - 1], &start_tc[cut..])
        } else {
            start_tc.clone()
        }
    };
    let Ok(start) = parse_time(&tc, rate, true) else {
        return;
    };
    let Some(duration) = duration.filter(|d| *d != 0.0) else {
        return;
    };
    if seconds <= duration || seconds < start {
        return;
    }
    let within = seconds - start;
    let place = if within <= duration {
        format!(
            "{flag} {text} is {} from the file's start",
            fmt_smpte_time(within, rate.unwrap_or(0.0))
        )
    } else {
        format!("{flag} {text} is past the end of this {duration:.3} s file even so")
    };
    let prefix = format!(
        "hh:mm:ss:ff times count from the file's first frame (00:00:00:00), not from the source's start timecode {start_tc}: "
    );
    let mut s = st();
    let before = match &s.smpte_hint {
        Some(h) if h.starts_with(&prefix) => format!("{}; ", &h[prefix.len()..]),
        _ => String::new(),
    };
    s.smpte_hint = Some(format!("{prefix}{before}{place}"));
}

// ---- the frame-grid and retiming helpers speedramp, freeze and redact use ----------------------

/// on_frame(t, v0, rate): a time written in milliseconds is the frame it reads back to (#653).
pub fn on_frame(t: f64, v0: f64, rate: f64) -> f64 {
    if rate == 0.0 {
        return t;
    }
    let n = round_int((t - v0) * rate);
    if n < 0 {
        return t;
    }
    let gt = v0 + n as f64 / rate;
    if (gt - t).abs() <= 0.0005 { gt } else { t }
}

/// grid_at_or_after(t, v0, rate): the first frame at or after `t` on a grid from `v0`.
pub fn grid_at_or_after(t: f64, v0: f64, rate: f64) -> f64 {
    if rate == 0.0 {
        return t;
    }
    v0 + ((t - v0) * rate - 1e-6).ceil() / rate
}

/// conform_filter(samples, rate): pad or trim to exactly `samples`.
pub fn conform_filter(samples: i64, rate: i64) -> String {
    let head = if rate != 0 {
        format!("aformat=sample_rates={rate},")
    } else {
        String::new()
    };
    format!("{head}apad=whole_len={samples},atrim=end_sample={samples}")
}

/// atempo_lead(sample_rate): the samples atempo leaves out at the start (half its window).
pub fn atempo_lead(sample_rate: i64) -> i64 {
    let window = sample_rate.div_euclid(24);
    if window < 1 {
        return 0;
    }
    let pot = 1i64 << (63 - window.leading_zeros());
    (if pot < window { pot * 2 } else { pot }) / 2
}

/// atempo_chain(factor, sample_rate): atempo stages for any factor, led by the samples they drop.
pub fn atempo_chain(factor: f64, sample_rate: i64) -> String {
    let mut stages: Vec<String> = vec![];
    let mut remaining = factor;
    while remaining < 0.5 {
        stages.push("0.5".into());
        remaining /= 0.5;
    }
    while remaining > 100.0 {
        stages.push("100.0".into());
        remaining /= 100.0;
    }
    stages.push(format!("{remaining:.6}"));
    let lead = atempo_lead(sample_rate);
    let chain = stages
        .iter()
        .map(|v| format!("atempo={v}"))
        .collect::<Vec<_>>()
        .join(",");
    if lead == 0 {
        return chain;
    }
    let (mut total, mut product, mut widest) = (0.0f64, 1.0f64, 1.0f64);
    for v in &stages {
        total += lead as f64 * product;
        product *= v.parse::<f64>().unwrap_or(1.0);
        widest = widest.max(product);
    }
    let extra = round_int(2.0 * lead as f64 * widest);
    let cut = round_int(extra as f64 / product);
    format!(
        "adelay={}S:all=1,{chain},atrim=start_sample={cut},asetpts=PTS-{cut}/SR/TB",
        round_int(total) + extra
    )
}

/// cfr_at_input(graph, meta, fps, src, origin): the graph with cfr_filter() on its main picture
/// as it is decoded (moved to start at 0 first, on a microsecond base, with `origin`).
pub fn cfr_at_input(
    graph: &str,
    meta: &Value,
    fps: Option<&Rate>,
    src: &str,
    origin: Option<f64>,
) -> String {
    let mut f = cfr_filter(meta, fps);
    if f.is_empty() {
        return graph.to_string();
    }
    debug_assert_eq!(graph.matches(src).count(), 1, "{graph} reads {src} once");
    if let Some(o) = origin {
        f = if o != 0.0 {
            format!("setpts=PTS-{o:.6}/TB,{f},settb=AVTB")
        } else {
            format!("{f},settb=AVTB")
        };
    }
    format!("{src}{f}[cfrin];{}", graph.replace(src, "[cfrin]"))
}

/// The q of `setpts=N*q.den/(q.num*TB)` a graph regrids with: frame_durations()'s rational, or
/// Fraction(rate).limit_denominator(1001).
pub fn grid_fraction(grid: &str, rate: f64) -> (i128, i128) {
    match grid.strip_prefix("fps=") {
        Some(r) if r.contains('/') => text_fraction(r).unwrap_or((0, 1)),
        _ => limit_denominator(frac_of_f64(rate), 1001),
    }
}

/// boxblur_chroma_radius(want): the chroma radius as an expression on the chroma plane's size.
pub fn boxblur_chroma_radius(want: i64) -> String {
    format!("max(0\\,min({want}\\,floor((min(cw\\,ch)-1)/2)))")
}

/// overlay_format(meta): ":format=yuvNNNp10" for an overlay over a deep picture on a deep line.
pub fn overlay_format(meta: &Value) -> String {
    let v = video(meta);
    // a line with an alpha plane keeps the format its tool chose
    if st().alpha_line.is_some() || v["bit_depth"].as_i64().filter(|d| *d != 0).unwrap_or(8) <= 8 {
        return String::new();
    }
    if !(truthy(&v["bt2020_or_hdr"]) || crate::color::keeps_source_tags()) {
        return String::new();
    }
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    let sub = if pix.contains("444") {
        "444"
    } else if pix.contains("422") {
        "422"
    } else {
        "420"
    };
    format!(":format=yuv{sub}p10")
}

/// matrix_chain(meta, line_meta) for a line that is not BT.2020/HDR (line_meta None or SDR): the
/// conversion one mixed source's chain starts with ("<filter>,"), or "".
pub fn matrix_chain(meta: &Value) -> String {
    if crate::color::keeps_source_tags() {
        return String::new();
    }
    bt709_line_filter(meta).map(|f| f + ",").unwrap_or_default()
}

/// conform_to_length(length, rate): pad or trim a track to `length` s, to the sample.
pub fn conform_to_length(length: f64, rate: i64) -> String {
    conform_filter((length * rate as f64).round_ties_even() as i64, rate)
        + &format!(",atrim=end={:.6}", length + 0.5 / rate as f64)
}

/// conform_output_t(length, rate): the output -t beside conform_to_length().
pub fn conform_output_t(length: f64, rate: i64) -> String {
    format!("{:.6}", length + 0.5 / rate as f64)
}

/// hdr_rgb_matrix_filter(meta): an RGB source that probes BT.2020/HDR made YUV with its line's matrix.
pub fn hdr_rgb_matrix_filter(meta: &Value) -> Option<String> {
    let v = video(meta);
    if !truthy(&v["bt2020_or_hdr"]) || !is_rgb(meta) {
        return None;
    }
    let m = sws_out_matrix(&hdr_line_matrix(v))?;
    let pre = if v["pix_fmt"] == "pal8" {
        "format=rgb24,"
    } else {
        ""
    };
    Some(format!(
        "{pre}scale=out_color_matrix={m}:out_range=tv,format=yuv444p10le"
    ))
}

/// The same for a line that holds an alpha plane.
pub fn hdr_rgb_matrix_filter_alpha(meta: &Value) -> Option<String> {
    hdr_rgb_matrix_filter(meta).map(|f| f.replace("format=yuv444p10le", "format=yuva444p10le"))
}

/// line_matrix_filter(meta): the conversion video_args(meta)'s line ends with, as a filter.
pub fn line_matrix_filter(meta: &Value) -> Option<String> {
    if st().alpha_line.is_some() {
        return None;
    }
    hdr_rgb_matrix_filter(meta).or_else(|| {
        if crate::color::keeps_source_tags() || truthy(&video(meta)["bt2020_or_hdr"]) {
            None
        } else {
            bt709_matrix_filter(meta)
        }
    })
}

/// video_args(None, crf, preset, source=meta): the SDR line (or --codec's, for no source), with
/// the conversion of the source's RGB or non-BT.709 pixels to the BT.709 it is tagged with.
pub fn video_args_for_source(crf: i64, preset: &str, source: &Value) -> Vec<String> {
    let codec = st().codec.clone();
    let fix = if crate::color::keeps_source_tags() {
        vec![]
    } else {
        bt709_matrix_args(source)
    };
    let mut line = match codec {
        Some(c) => encoder_args(&c, crf, preset, &Value::Null),
        None => x264_line(crf, preset, true),
    };
    line.extend(fix);
    line
}

/// default_output(input, suffix, ext): <stem>_<suffix>.<ext>.
pub fn default_output_ext(input: &str, suffix: &str, ext: &str) -> String {
    let name = format!("{}_{suffix}.{ext}", crate::os::path_stem(input));
    crate::runner::file_arg(&crate::os::path_with_name(input, &name))
}

/// decision.escape_filter_path(): a file's path as a filter option's value.
pub fn escape_filter_path(path: &str) -> String {
    crate::planfile::reads(path);
    let written = crate::os::HERE.filter_path(path);
    crate::sandbox::named(&written, path);
    written
}

// ---- the helpers sequence, broll, loop, loudness and metadata use -------------------------------

/// PAD_SOUND_FROM_ZERO: pad a sound that starts late with silence from 0, in even blocks.
pub const PAD_SOUND_FROM_ZERO: &str = "aresample=async=1:first_pts=0,asetnsamples=n=4096:p=0";
/// KEEP_TOP_BAND: a sample-rate change that keeps the top of the audio band (#842).
pub const KEEP_TOP_BAND: &str = "filter_size=128:cutoff=0.995";
/// LOSSLESS_AUDIO_EXT: the audio extensions whose codec takes no bitrate.
pub const LOSSLESS_AUDIO_EXT: [&str; 6] = [".wav", ".flac", ".aif", ".aiff", ".caf", ".mka"];

/// decision.AUDIO_CODECS[ext]: the codec an audio extension is written with.
pub fn audio_codec_of(ext: &str) -> Option<Vec<String>> {
    let v: &[&str] = match ext {
        ".wav" => &["-c:a", "pcm_s16le"],
        ".flac" => &["-c:a", "flac"],
        ".mp3" => &["-c:a", "libmp3lame", "-q:a", "0"],
        ".m4a" | ".aac" => &["-c:a", "aac", "-b:a", "256k"],
        ".ogg" => &["-c:a", "libvorbis", "-q:a", "6"],
        ".opus" => &["-c:a", "libopus", "-b:a", "128k"],
        ".aif" | ".aiff" | ".caf" => &["-c:a", "pcm_s16be"],
        ".mka" => &["-c:a", "flac"],
        _ => return None,
    };
    Some(v.iter().map(|s| s.to_string()).collect())
}

/// The name of a project's sound between two steps, in its private stage folder.
pub const BETWEEN_STEPS: &str = ".between.wav";
/// Sound between two steps is floating point: sixteen bits would cut off what a later step turns down.
pub fn between_steps(path: &str) -> bool {
    path.ends_with(BETWEEN_STEPS)
        && crate::os::basename(&crate::os::dirname(path)).starts_with(".ffskill-")
}

/// audio_codec_for(output, bitrate): a codec the output's container holds, at `bitrate` if given.
pub fn audio_codec_for(output: &str, bitrate: Option<&str>) -> Vec<String> {
    if between_steps(output) {
        // Past 4 GB a plain WAV cannot say how long it is.
        return ["-c:a", "pcm_f32le", "-rf64", "auto"]
            .map(String::from)
            .into();
    }
    let ext = crate::runner::ext_of(output).to_lowercase();
    let Some(mut args) = audio_codec_of(&ext) else {
        return vec![
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            bitrate.unwrap_or("192k").into(),
        ];
    };
    let Some(b) = bitrate else { return args };
    if LOSSLESS_AUDIO_EXT.contains(&ext.as_str()) {
        return args;
    }
    for flag in ["-b:a", "-q:a"] {
        if let Some(i) = args.iter().position(|a| a == flag) {
            args.drain(i..i + 2);
        }
    }
    args.extend(["-b:a".to_string(), b.to_string()]);
    args
}

/// late_sound_lead(meta): how long after the file's origin the sound starts (0 below 0.5 ms).
pub fn late_sound_lead(meta: &Value) -> f64 {
    let lead = stream_starts(meta).1;
    if lead > 0.0005 { lead } else { 0.0 }
}

/// av_trim(start, end, rate, fill_gaps=True): every later gap in the sound filled with silence.
pub fn av_trim_fill(start: f64, end: Option<f64>, rate: f64) -> (String, String) {
    let (v, a) = av_trim(start, end, rate);
    (
        v,
        a.replace(
            "aresample=async=1:first_pts=0",
            "aresample=async=1:min_hard_comp=0.001:first_pts=0",
        ),
    )
}

/// frame_window(start, end, meta, half_open): the two times a filter compares `t` with.
#[allow(clippy::type_complexity)]
pub fn frame_window(
    start: Option<f64>,
    end: Option<f64>,
    meta: &Value,
    half_open: bool,
) -> Option<(Option<f64>, Option<f64>)> {
    let rate = frame_rate(meta);
    if rate == 0.0 || truthy(&video(meta)["variable_frame_rate_suspected"]) {
        return None;
    }
    let (v0, half) = (stream_starts(meta).0, 0.5 / rate);
    let lo = start.map(|s| grid_at_or_after(s, v0, rate) - half);
    let hi = end.map(|e| {
        if half_open {
            grid_at_or_after(e, v0, rate) - half
        } else {
            v0 + ((e - v0) * rate + 1e-6).floor() / rate + half
        }
    });
    Some((lo, hi))
}

/// window_expr(start, end, meta, half_open): `between(t,LO,HI)` or `gte(t,LO)`.
pub fn window_expr(start: Option<f64>, end: Option<f64>, meta: &Value, half_open: bool) -> String {
    match frame_window(start, end, meta, half_open) {
        None => {
            let lo = start.map(|s| format!("{s:.3}")).unwrap_or("0".into());
            match end {
                None => format!("gte(t,{lo})"),
                Some(e) => format!("between(t,{lo},{e:.3})"),
            }
        }
        Some((lo, hi)) => {
            let lo = lo.map(|s| format!("{s:.6}")).unwrap_or("0".into());
            match hi {
                None => format!("gte(t,{lo})"),
                Some(h) => format!("between(t,{lo},{h:.6})"),
            }
        }
    }
}

/// windowed_overlay_x(x, window)
pub fn windowed_overlay_x(x: &str, window: &str) -> String {
    format!("'if({window},{x},-w)'")
}

/// length_output_t(length, rate, runs_on): the output -t that leaves the sound's end to the sample.
pub fn length_output_t(length: f64, rate: Option<i64>, runs_on: bool) -> String {
    let text = format!("{length:.3}");
    if let Some(rate) = rate.filter(|r| *r != 0) {
        let rate = rate as i128;
        let names = |micro: i128| (micro * rate + 500_000).div_euclid(1_000_000);
        let micro_text = round_int(text.parse::<f64>().unwrap_or(length) * 1_000_000.0) as i128;
        let written = names(micro_text);
        let asked = round_int(length * rate as f64) as i128;
        if written < asked || (runs_on && written != asked) {
            let mut micro = round_int(length * 1_000_000.0) as i128;
            while names(micro) < asked {
                micro += 1;
            }
            while names(micro) > asked {
                micro -= 1;
            }
            return format!(
                "{}.{:06}",
                micro.div_euclid(1_000_000),
                micro.rem_euclid(1_000_000)
            );
        }
    }
    text
}

/// fmt_chapter_time(t): `00:00`, `03:12`, `1:02:03`, rounded down to the second.
pub fn fmt_chapter_time(t: f64) -> String {
    let total = if t > 0.0 { t as i64 } else { 0 };
    let (h, rem) = (total / 3600, total % 3600);
    let (m, sec) = (rem / 60, rem % 60);
    if h != 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m:02}:{sec:02}")
    }
}

/// concat_list_line(path): one `file '...'` line for the concat demuxer.
pub fn concat_list_line(path: &str) -> String {
    if path.contains('\n') || path.contains('\r') {
        refuse(
            "input",
            "media_path_has_line_break",
            format!(
                "{} contains a line break, which ffmpeg's concat list cannot hold (each line is a directive of its own); rename the file",
                crate::py::repr(path)
            ),
            None,
            json!({"path": path}),
        );
    }
    crate::bounds::refuse_input_outside(path);
    // the demuxer reads a backslash as an escape: on Windows it is a separator, written `/`
    let path = if crate::os::WINDOWS {
        path.replace('\\', "/")
    } else {
        path.to_string()
    };
    format!("file '{}'", path.replace('\'', "'\\''"))
}

/// video_args(meta, crf, preset, convert_matrix=False): the line for a graph that converts each
/// mixed source itself.
pub fn video_args_mixed(meta: &Value, crf: i64, preset: &str) -> Vec<String> {
    let v = video(meta);
    let codec = st().codec.clone();
    if let Some(c) = codec {
        return encoder_args(&c, crf, preset, meta);
    }
    if !truthy(&v["bt2020_or_hdr"]) {
        x264_line(crf, preset, true)
    } else {
        encoder_args("hevc", crf, preset, meta)
    }
}

/// matrix_chain(meta, line_meta) for any line: on a BT.2020/HDR line an RGB HDR source is made YUV
/// with that line's matrix.
pub fn matrix_chain_line(meta: &Value, line: &Value) -> String {
    let lv = video(line);
    if truthy(&lv["bt2020_or_hdr"]) && st().alpha_line.is_none() {
        let v = video(meta);
        if !truthy(&v["bt2020_or_hdr"]) || !is_rgb(meta) {
            return String::new();
        }
        let Some(m) = sws_out_matrix(&hdr_line_matrix(lv)) else {
            return String::new();
        };
        let pre = if v["pix_fmt"] == "pal8" {
            "format=rgb24,"
        } else {
            ""
        };
        return format!("{pre}scale=out_color_matrix={m}:out_range=tv,format=yuv444p10le,");
    }
    matrix_chain(meta)
}

/// decision.seek_margin(meta, at): how far before `at` an input seek starts, the decode dropping
/// the rest: 10 s on a demuxer that seeks by timestamp (MPEG-TS/PS), else 1 s.
pub fn seek_margin(meta: &Value, at: f64) -> f64 {
    let fmt = meta["format"].as_str().unwrap_or("");
    let by_timestamp = fmt.split(',').any(|f| f == "mpegts" || f == "mpeg");
    let m = if by_timestamp { 10.0 } else { 1.0 };
    let low = if at < m { at } else { m };
    if at - low < late_picture(meta) {
        return at.max(0.0);
    }
    if low > 0.0 { low } else { 0.0 }
}

/// When the first picture comes, if that is after the start of the file. An input seek to any place
/// before it lands on that picture, and the sound up to there is never read.
pub fn late_picture(meta: &Value) -> f64 {
    let at = stream_starts(meta).0;
    if at > 0.001 { at } else { 0.0 }
}

/// The input seek to `to`: none to the start of a file whose picture comes late.
pub fn seek_args(meta: &Value, to: f64) -> Vec<String> {
    if to <= 0.0 && late_picture(meta) > 0.0 {
        return vec![];
    }
    vec!["-ss".into(), format!("{to:.6}")]
}

/// x264_args(crf, preset, keep_bt709=False): the SDR line with no BT.709 tags and no matrix
/// conversion.
pub fn x264_args_untagged(crf: i64, preset: &str) -> Vec<String> {
    let codec = st().codec.clone();
    match codec {
        Some(c) if c != "h264" => encoder_args_keep(&c, crf, preset, &Value::Null, false),
        _ => x264_line(crf, preset, false),
    }
}

/// decision.number(value, spec): `text`, a number formatted for an option, with no negative zero:
/// a "-" before digits that are all 0 (above the exponent) is written as `zero`, the format of 0.0.
pub fn no_negative_zero(text: String, zero: &str) -> String {
    let mantissa = text.split('e').next().unwrap_or("");
    if text.starts_with('-') && !mantissa.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        zero.to_string()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limit_denominator_matches_python() {
        assert_eq!(limit_denominator(frac_of_f64(25.0), 1001), (25, 1));
        assert_eq!(limit_denominator(frac_of_f64(12.5), 1001), (25, 2));
        assert_eq!(
            limit_denominator(frac_of_f64(std::f64::consts::PI), 1000),
            (355, 113)
        );
    }
    #[test]
    fn labels() {
        assert_eq!(tc_label(90000 * 25 / 25, (25, 1), false), "01:00:00:00");
        assert_eq!(tc_label(107892, (30000, 1001), true), "01:00:00;00");
    }
}
