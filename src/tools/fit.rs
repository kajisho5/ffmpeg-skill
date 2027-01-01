//! fit: a port of ffmpeg-skill's fit.py: a video fitted to a target duration (a retime of the
//! picture and the sound, or a trim from the start or the centre) and/or a frame (an aspect,
//! --width/--height: padded with a colour or a blurred copy, cropped at an anchor or along a
//! --crop-path, or over a blurred copy with --fit blur), rotated/flipped, zoomed in or out over
//! time, faded; --rect cuts an exact box (crop.py). Where the picture sits in the written frame is
//! measured, a crop that cuts something away is checked for luma motion/detail outside the kept
//! window, and a zoom is checked frame for frame. tests/compare.py runs both on the same inputs.

use crate::analysis::{
    display_size, input_length, own_length, picture_seek_kf, probe_soft, refuse_still,
    run_analysis, square_pixels, square_pixels_note,
};
use crate::args::{
    Opt, Ty, Val, apply_common, choice, common, opt, parse, refuse_unread, usage_error,
};
use crate::clock::ntsc_rate;
use crate::color::validate_color;
use crate::decision::source_rate;
use crate::decision::{
    X264_PRESETS, aac_args, atempo_chain, cfr_args, default_output, delivered_rate,
    escape_filter_path, exact_rate, fmt_secs, frame_durations, frame_rate, grid_at_or_after,
    length_output_t, line_matrix_filter, output_timecode_args_at, rate_text, stream_starts,
    time_arg, truthy, video_args,
};
use crate::emit::{emit, result_video};
use crate::fitting::{
    Geometry, RectCall, cfr_filter_seek, crop_rect, enlarge_args, frame_size, g_prec, json_repr,
    measure_picture, pad_filters, parse_aspect, percent0, rect_numbers, seek_margin,
    warn_mostly_cropped,
};
use crate::probe::{Role, probe, size_said};
use crate::py::{g, py_str, repr, round_int};
use crate::runner::{
    absent_word, ffmpeg_base, refuse_output_is_input, require_tool, run_ffmpeg,
    run_keeping_subtitles_relabel, run_quiet, with_mapped_chapters,
};
use crate::state::{die, info, note, refuse, st, warn};
use crate::{py_float, round_to};
use serde_json::{Map, Value, json};

const TOOL: &str = "fit";
const BLUR_DARKEN: f64 = 0.15;
const SPEED_WARN_FACTOR: f64 = 1.15;
const CROP_SAMPLES: usize = 9;
const CROP_SAMPLE_GAP: f64 = 0.2;
const CROP_SAMPLE_LONG: i64 = 160;
const CROP_DETAIL_MIN: i64 = 16;
const CROP_MOTION_MIN: i64 = 8;
const CROP_MOTION_FLOOR: f64 = 0.05;
const CROP_DETAIL_FLOOR: f64 = 0.05;
const CROP_MOTION_EXCESS_WARN: f64 = 0.15;
const CROP_DETAIL_EXCESS_WARN: f64 = 0.15;
const CROP_PATH_MAX_BYTES: u64 = 32 * 1024 * 1024;
const CROP_PATH_MAX_POINTS: usize = 100000;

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
        opt(&["--duration"], "duration", Ty::Str, "", Val::None),
        Opt {
            choices: Some(vec!["speed", "trim"]),
            ..opt(&["--method"], "method", Ty::Str, "", Val::None)
        },
        opt(
            &["--from-center"],
            "from_center",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--max-speed"],
            "max_speed",
            Ty::Float,
            "refuse speed factors above this, > 0 (default 4x)",
            Val::Float(4.0),
        ),
        choice(
            &["--smooth"],
            "smooth",
            &["none", "blend", "interpolate"],
            "none",
        ),
        opt(&["--aspect"], "aspect", Ty::Str, "", Val::None),
        choice(&["--fit"], "fit", &["pad", "crop", "blur"], "pad"),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width in px, 1..16384 (default: keep source width or the width implied by the aspect); with --height also given, both are used directly",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height in px, 1..16384 (default: keep source height or the height implied by the aspect); with --width also given, both are used directly",
            Val::None,
        ),
        opt(&["--rect"], "rect", Ty::Str, "", Val::None),
        opt(
            &["--pad-color"],
            "pad_color",
            Ty::Str,
            "",
            Val::Str("black".into()),
        ),
        choice(&["--pad-fill"], "pad_fill", &["color", "blur"], "color"),
        opt(
            &["--pad-blur"],
            "pad_blur",
            Ty::Int,
            "blur radius in pixels for --pad-fill blur, > 0 (default 20)",
            Val::Int(20),
        ),
        opt(
            &["--crop-x"],
            "crop_x",
            Ty::Float,
            "with --fit crop or --zoom, horizontal anchor 0=left, 0.5=centre (default), 1=right",
            Val::Float(0.5),
        ),
        opt(
            &["--crop-y"],
            "crop_y",
            Ty::Float,
            "with --fit crop or --zoom, vertical anchor 0=top, 0.5=centre (default), 1=bottom",
            Val::Float(0.5),
        ),
        opt(&["--crop-path"], "crop_path", Ty::Str, "", Val::None),
        Opt {
            choices: Some(vec!["step", "linear"]),
            ..opt(
                &["--crop-path-interp"],
                "crop_path_interp",
                Ty::Str,
                "",
                Val::None,
            )
        },
        Opt {
            choices: Some(vec!["in", "out"]),
            ..opt(&["--zoom"], "zoom", Ty::Str, "", Val::None)
        },
        opt(
            &["--zoom-amount"],
            "zoom_amount",
            Ty::Float,
            "end (in) or start (out) zoom, > 1 (default 1.3)",
            Val::None,
        ),
        opt(
            &["--zoom-start"],
            "zoom_start",
            Ty::Seconds,
            "output second the move starts (default 0)",
            Val::None,
        ),
        opt(
            &["--zoom-duration"],
            "zoom_duration",
            Ty::Seconds,
            "move length (default: to the end), end zoom held",
            Val::None,
        ),
        opt(
            &["--fade-in"],
            "fade_in",
            Ty::Seconds,
            "fade the picture and the sound in from black over this many seconds at the start",
            Val::Float(0.0),
        ),
        opt(
            &["--fade-out"],
            "fade_out",
            Ty::Seconds,
            "fade the picture and the sound out to black over this many seconds at the end",
            Val::Float(0.0),
        ),
        opt(
            &["--rotate"],
            "rotate",
            Ty::Int,
            "rotate the picture clockwise by this angle in degrees",
            Val::None,
        ),
        Opt {
            choices: Some(vec!["h", "v"]),
            ..opt(&["--flip"], "flip", Ty::Str, "", Val::None)
        },
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "force a constant output frame rate (recommended for VFR sources)",
            Val::None,
        ),
    ];
    o.extend(common(18));
    o
}

/// fit.picture_output_t(target, meta)
fn picture_output_t(target: f64, meta: &Value) -> String {
    let text = format!("{target:.3}");
    let rate = frame_rate(meta);
    if rate == 0.0 || truthy(&meta["video"]["variable_frame_rate_suspected"]) {
        return text;
    }
    let out = grid_at_or_after(target, stream_starts(meta).0, rate);
    let t: f64 = text.parse().unwrap();
    if out - 1.0 / rate + 1e-6 < t && t <= out + 1e-9 {
        return text;
    }
    format!("{:.6}", out - 0.5 / rate)
}

/// fit.zoom_filters(w, h, z0, z1, start, length, ax, ay, t0)
#[allow(clippy::too_many_arguments)]
fn zoom_filters(
    w: i64,
    h: i64,
    z0: f64,
    z1: f64,
    start: f64,
    length: f64,
    ax: f64,
    ay: f64,
    t0: f64,
) -> Vec<String> {
    let z = format!(
        "({}+({})*clip((t-{:.6})/{length:.6},0,1))",
        g(z0),
        g(z1 - z0),
        t0 + start
    );
    let sw_ = format!("({w}+4*round(({z}-1)*{w}/4))");
    let sh_ = format!("({h}+4*round(({z}-1)*{h}/4))");
    vec![
        format!("scale=w='{sw_}':h='{sh_}':eval=frame:flags=lanczos"),
        format!(
            "crop={w}:{h}:x='2*round(({sw_}-{w})*{}/2)':y='2*round(({sh_}-{h})*{}/2)'",
            g(ax),
            g(ay)
        ),
    ]
}

// ---- crop_check ---------------------------------------------------------------------------------

type Pair = (Vec<u8>, Vec<u8>);
type Samples = (Vec<(f64, Pair)>, usize, usize);

/// fit.sample_crop_frames(path, orient, sw, sh, start, length)
fn sample_crop_frames(
    path: &str,
    orient: &[String],
    sw: i64,
    sh: i64,
    start: f64,
    length: f64,
) -> Option<Samples> {
    if sw == 0 || sh == 0 || length <= CROP_SAMPLE_GAP {
        return None;
    }
    let long = CROP_SAMPLE_LONG as f64;
    let (w, h) = if sw >= sh {
        (
            CROP_SAMPLE_LONG,
            2.max(round_int(long * sh as f64 / sw as f64 / 2.0) * 2),
        )
    } else {
        (
            2.max(round_int(long * sw as f64 / sh as f64 / 2.0) * 2),
            CROP_SAMPLE_LONG,
        )
    };
    let size = (w * h) as usize;
    let mut filters: Vec<String> = vec![format!("fps={}", g(1.0 / CROP_SAMPLE_GAP))];
    filters.extend(orient.iter().cloned());
    filters.push(format!("scale={w}:{h}:flags=area"));
    filters.push("format=gray".into());
    let last = start + (length - CROP_SAMPLE_GAP - 0.1).max(0.0);
    let mut frames = vec![];
    let mut previous: Option<String> = None;
    let meta = probe_soft(path);
    let ffmpeg = require_tool("ffmpeg");
    for i in 0..CROP_SAMPLES {
        let t = (start + length * (i as f64 + 0.5) / CROP_SAMPLES as f64).min(last);
        let seek = format!("{t:.6}");
        if previous.as_deref() == Some(seek.as_str()) {
            continue;
        }
        previous = Some(seek.clone());
        let at: f64 = seek.parse().unwrap();
        let (pre, head) = picture_seek_kf(&meta, at, 0.0, Some(start + length - at));
        let chain = head + &filters.join(",");
        let mut cmd: Vec<String> = [
            ffmpeg.as_str(),
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
        ]
        .map(String::from)
        .to_vec();
        cmd.extend(pre);
        cmd.extend(
            [
                "-i",
                path,
                "-map",
                "0:V:0",
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &chain,
                "-frames:v",
                "2",
                "-f",
                "rawvideo",
                "-",
            ]
            .map(String::from),
        );
        let out = run_analysis(cmd, false, false);
        if out.code == 0 && out.raw.len() == 2 * size {
            frames.push((at, (out.raw[..size].to_vec(), out.raw[size..].to_vec())));
        }
    }
    if frames.is_empty() {
        None
    } else {
        Some((frames, w as usize, h as usize))
    }
}

#[allow(clippy::manual_clamp)]
/// fit.crop_loss(frames, width, height, window, axis): a Map in the order Python builds it.
fn crop_loss(
    frames: &[&Pair],
    width: usize,
    height: usize,
    window: (f64, f64),
    axis: &str,
) -> Map<String, Value> {
    let n = 1.max(if axis == "x" { width } else { height });
    let size = width * height;
    let mut detail = vec![0i64; n];
    let mut motion = vec![0i64; n];
    let mut used = 0usize;
    for (a, b) in frames {
        if size == 0 || a.len() != size || b.len() != size {
            continue;
        }
        used += 1;
        for r in 0..height {
            let o = r * width;
            let row = &a[o..o + width];
            let other = &b[o..o + width];
            let below = (r + 1 < height).then(|| &a[o + width..o + 2 * width]);
            for c in 0..width {
                let v = row[c] as i64;
                let k = if axis == "x" { c } else { r };
                let mut s = 0;
                if c + 1 < width {
                    let gr = (row[c + 1] as i64 - v).abs();
                    if gr >= CROP_DETAIL_MIN {
                        s += gr;
                    }
                }
                if let Some(bl) = below {
                    let gr = (bl[c] as i64 - v).abs();
                    if gr >= CROP_DETAIL_MIN {
                        s += gr;
                    }
                }
                if s != 0 {
                    detail[k] += s;
                }
                let m = (other[c] as i64 - v).abs();
                if m >= CROP_MOTION_MIN {
                    motion[k] += m;
                }
            }
        }
    }
    let w0 = window.0.min(window.1).clamp(0.0, 1.0);
    let w1 = window.0.max(window.1).clamp(0.0, 1.0);
    let keep = w1 - w0;
    let discarded = 1.0 - keep;
    let nf = n as f64;
    let outside = |profile: &[i64]| -> Option<f64> {
        let total: i64 = profile.iter().sum();
        if total <= 0 {
            return None;
        }
        let mut lost = 0.0f64;
        for (k, e) in profile.iter().enumerate() {
            if *e != 0 {
                let inside = ((k as f64 + 1.0) / nf).min(w1) - (k as f64 / nf).max(w0);
                let inside = inside.max(0.0) * nf;
                lost += *e as f64 * (1.0 - inside);
            }
        }
        Some(lost / total as f64)
    };
    let pixels = used * size;
    let sum_m: i64 = motion.iter().sum();
    let sum_d: i64 = detail.iter().sum();
    let has_motion = pixels != 0 && sum_m as f64 / pixels as f64 >= CROP_MOTION_FLOOR;
    let has_detail = pixels != 0 && sum_d as f64 / pixels as f64 >= CROP_DETAIL_FLOOR;
    let (m_out, d_out) = (outside(&motion), outside(&detail));
    let mut check = Map::new();
    check.insert("axis".into(), json!(axis));
    check.insert("discarded_fraction".into(), json!(round_to(discarded, 4)));
    check.insert(
        "motion_outside".into(),
        json!(m_out.map(|x| round_to(x, 4))),
    );
    check.insert(
        "detail_outside".into(),
        json!(d_out.map(|x| round_to(x, 4))),
    );
    check.insert("centroid".into(), Value::Null);
    check.insert("suggested_anchor".into(), Value::Null);
    check.insert("samples".into(), json!(used));
    check.insert("basis".into(), json!("luma_motion_proxy"));
    check.insert("signal".into(), Value::Null);
    check.insert("verdict".into(), json!("unmeasured"));
    if !(has_motion || has_detail) {
        return check;
    }
    let profile = if has_motion { &motion } else { &detail };
    check.insert(
        "signal".into(),
        json!(if has_motion { "motion" } else { "detail" }),
    );
    let mut acc = 0.0f64;
    for (k, e) in profile.iter().enumerate() {
        acc += (k as f64 + 0.5) / nf * *e as f64;
    }
    let centroid = acc / profile.iter().sum::<i64>() as f64;
    check.insert("centroid".into(), json!(round_to(centroid, 4)));
    if discarded > 1e-9 {
        check.insert(
            "suggested_anchor".into(),
            json!(round_to(
                ((centroid - keep / 2.0) / discarded).max(0.0).min(1.0),
                2
            )),
        );
    }
    let review = if has_motion {
        m_out.unwrap_or(0.0) - discarded >= CROP_MOTION_EXCESS_WARN
    } else {
        d_out.unwrap_or(0.0) - discarded >= CROP_DETAIL_EXCESS_WARN
    };
    check.insert(
        "verdict".into(),
        json!(if review { "review" } else { "ok" }),
    );
    check
}

/// fit.check_crop(path, orient, sw, sh, window, start, length, speed, output_video)
#[allow(clippy::too_many_arguments)]
fn check_crop(
    path: &str,
    orient: &[String],
    sw: i64,
    sh: i64,
    window: (&str, f64, f64),
    start: f64,
    length: f64,
    speed: f64,
    output_video: &Value,
) -> Value {
    let (axis, w0, w1) = window;
    let fps = output_video["fps"].as_f64().filter(|f| *f != 0.0);
    let video_length = own_length(output_video).filter(|l| *l != 0.0);
    let last_seek = match (fps, video_length) {
        (Some(f), Some(l)) if !truthy(&output_video["variable_frame_rate_suspected"]) => {
            Some(l - 1.0 / ntsc_rate(f))
        }
        _ => None,
    };
    let got = sample_crop_frames(path, orient, sw, sh, start, length);
    let (samples, fw, fh) = got.unwrap_or((vec![], 1, 1));
    let pairs: Vec<&Pair> = samples.iter().map(|(_, p)| p).collect();
    let mut check = crop_loss(&pairs, fw, fh, (w0, w1), axis);
    let mut points: Vec<Value> = vec![];
    for (source_time, pair) in &samples {
        let sample = crop_loss(&[pair], fw, fh, (w0, w1), axis);
        if sample["verdict"] != "review" {
            continue;
        }
        let estimate = round_to(((source_time - start) / speed).max(0.0), 6);
        let mut point = Map::new();
        for key in [
            "signal",
            "motion_outside",
            "detail_outside",
            "centroid",
            "suggested_anchor",
        ] {
            point.insert(key.into(), sample[key].clone());
        }
        point.insert("source_time".into(), json!(source_time));
        point.insert(
            "output_time_estimate".into(),
            match last_seek {
                Some(ls) if estimate <= ls => json!(estimate),
                _ => Value::Null,
            },
        );
        points.push(Value::Object(point));
    }
    check.insert(
        "kept".into(),
        json!({"start": round_to(w0, 6), "end": round_to(w1, 6)}),
    );
    check.insert("review_points".into(), json!(points));
    let aggregate_review = check["verdict"] == "review";
    if !points.is_empty() {
        check.insert("verdict".into(), json!("review"));
    }
    if check["verdict"] == "unmeasured" {
        let reason = if check["samples"] == 0 {
            "no sample gave two frames"
        } else {
            "the sampled frames have no luma motion or detail"
        };
        note(format!("crop check: not measured: {reason}"));
        return Value::Object(check);
    }
    if check["verdict"] == "review" {
        let mut advice;
        if aggregate_review {
            let signal = check["signal"].as_str().unwrap_or("").to_string();
            let share = check[&format!("{signal}_outside")].as_f64().unwrap_or(0.0);
            advice = format!(
                "{} of the sampled luma {signal} lies outside the kept window.",
                percent0(share)
            );
            let df = check["discarded_fraction"].as_f64().unwrap_or(0.0);
            let in_use = (df != 0.0).then(|| round_to(w0 / df, 2));
            if let Some(sa) = check["suggested_anchor"].as_f64()
                && Some(sa) != in_use
            {
                advice.push_str(&format!(
                    " --crop-{axis} {} centres the window on the aggregate signal.",
                    g(sa)
                ));
            }
        } else {
            advice = "Some samples have substantial luma motion or detail outside the kept window."
                .into();
        }
        if !points.is_empty() {
            advice.push_str(&format!(
                " Inspect {} flagged point(s) in crop_check.review_points.",
                points.len()
            ));
        }
        let data: Vec<(&str, Value)> = check
            .iter()
            .filter(|(k, _)| *k != "verdict")
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        warn(
            &format!(
                "--fit crop ({axis} axis): {advice} --fit pad or --fit blur keeps the whole frame."
            ),
            "crop_content_off_centre",
            data,
        );
    }
    Value::Object(check)
}

// ---- zoom check ---------------------------------------------------------------------------------

/// probe.presentation_times(path, start)
fn presentation_times(path: &str, start: f64) -> Vec<f64> {
    let cmd: Vec<String> = [
        require_tool("ffprobe").as_str(),
        "-v",
        "error",
        "-select_streams",
        "V:0",
        "-show_entries",
        "packet=pts_time",
        "-of",
        "csv=p=0",
        path,
    ]
    .map(String::from)
    .to_vec();
    let out = run_quiet(cmd);
    if out.code != 0 {
        return vec![];
    }
    let mut times = vec![];
    for line in out.stdout.split_whitespace() {
        match crate::state::parse_py_float(line.split(',').next().unwrap_or("")) {
            Some(t) => times.push(t),
            None => return vec![],
        }
    }
    let mut kept: Vec<f64> = times.into_iter().filter(|t| *t >= start - 1e-6).collect();
    kept.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    kept
}

/// fit.check_zoom(source, meta, output, out_video)
fn check_zoom(source: &str, meta: &Value, output: &str, out_video: &Value) -> Value {
    let v = &meta["video"];
    let src = presentation_times(source, v["start_time"].as_f64().unwrap_or(0.0));
    let out = presentation_times(output, out_video["start_time"].as_f64().unwrap_or(0.0));
    let rate = frame_rate(meta);
    if src.is_empty() || out.is_empty() || rate == 0.0 {
        note(
            "zoom: frames not measured: the frame times of the source or the output could not be read",
        );
        return json!({"measured": false, "reason": "the frame times of the source or the output could not be read"});
    }
    let drift = out
        .iter()
        .zip(&src)
        .map(|(o, s)| ((o - out[0]) - (s - src[0])).abs())
        .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))
        .unwrap_or(0.0);
    let (l0, l1) = (own_length(v), own_length(out_video));
    let fps_of = |x: &Value| exact_rate(x["fps"].as_f64().unwrap_or(0.0));
    let same = [
        ("frames", out.len() == src.len()),
        ("timestamps", out.len() == src.len() && drift <= 0.5 / rate),
        (
            "duration",
            matches!((l0, l1), (Some(a), Some(b)) if (b - a).abs() <= 1.0 / rate),
        ),
        ("fps", fps_of(out_video) == fps_of(v)),
    ];
    let mut check = Map::new();
    check.insert("measured".into(), json!(true));
    check.insert("source_frames".into(), json!(src.len()));
    check.insert("output_frames".into(), json!(out.len()));
    check.insert("max_timestamp_drift".into(), json!(round_to(drift, 6)));
    check.insert("source_duration".into(), json!(l0));
    check.insert("output_duration".into(), json!(l1));
    check.insert("source_fps".into(), v["fps"].clone());
    check.insert("output_fps".into(), out_video["fps"].clone());
    for (k, ok) in same {
        check.insert(format!("{k}_match"), json!(ok));
    }
    if !same.iter().all(|(_, ok)| *ok) {
        let bad: Vec<&str> = same.iter().filter(|(_, ok)| !ok).map(|(k, _)| *k).collect();
        note(format!(
            "zoom: the output's {} differ from the source's",
            bad.join(", ")
        ));
    }
    Value::Object(check)
}

// ---- --crop-path --------------------------------------------------------------------------------

struct CropPath {
    schema: String,
    width: i64,
    height: i64,
    points: Vec<(f64, i64, i64, bool)>,
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

/// fit.load_crop_path(path, sw, sh)
fn load_crop_path(path: &str, sw: i64, sh: i64) -> CropPath {
    let bad = |msg: String, reason: &str, details: Vec<(&str, Value)>| -> ! {
        let mut d = Map::new();
        d.insert("path".into(), json!(path));
        for (k, v) in details {
            d.insert(k.into(), v);
        }
        refuse(
            "input",
            reason,
            format!("--crop-path {path}: {msg}"),
            None,
            Value::Object(d),
        )
    };
    let inv = "crop_path_invalid";
    let win = "crop_path_window";
    let p = std::path::Path::new(path);
    if !p.is_file() {
        bad(
            if p.exists() {
                "not a regular file".into()
            } else {
                absent_word(path).into()
            },
            inv,
            vec![],
        );
    }
    if p.metadata().map(|m| m.len()).unwrap_or(0) > CROP_PATH_MAX_BYTES {
        bad(
            format!(
                "larger than {} MB, which is more than a path needs",
                CROP_PATH_MAX_BYTES >> 20
            ),
            inv,
            vec![],
        );
    }
    crate::bounds::refuse_input_outside(path);
    let doc = crate::pyjson::read_json_said(path).unwrap_or_else(|e| bad(e, inv, vec![]));
    let Some(obj) = doc.as_object() else {
        bad(
            "must be a JSON object holding `windows` (detection-skill/reframe@1) or `points`"
                .into(),
            inv,
            vec![],
        )
    };
    let reframe = obj.contains_key("windows");
    let schema = if reframe {
        let s = &doc["schema"];
        if truthy(s) {
            py_str(s)
        } else {
            "detection-skill/reframe@1".into()
        }
    } else {
        "plain".into()
    };
    if reframe && !schema.starts_with("detection-skill/reframe@1") {
        bad(
            format!("schema {} is not detection-skill/reframe@1", repr(&schema)),
            inv,
            vec![],
        );
    }
    let key = if reframe { "windows" } else { "points" };
    let rows = match &doc[key] {
        Value::Array(a) if !a.is_empty() => a.clone(),
        _ => bad(
            format!("`{key}` is empty or not a list: a path needs at least one point"),
            inv,
            vec![],
        ),
    };
    if rows.len() > CROP_PATH_MAX_POINTS {
        bad(
            format!(
                "{} points, more than the {CROP_PATH_MAX_POINTS} this tool takes",
                rows.len()
            ),
            inv,
            vec![],
        );
    }
    let size: &Value = if doc["window"].is_object() {
        &doc["window"]
    } else if reframe && rows[0].is_object() {
        &rows[0]
    } else {
        &doc
    };
    let whole = |v: &Value, what: &str| -> i64 {
        match num(v) {
            Some(f) if f.fract() == 0.0 => f as i64,
            _ => bad(
                format!(
                    "{what} must be a whole number of pixels, got {}",
                    json_repr(v)
                ),
                inv,
                vec![],
            ),
        }
    };
    let w = whole(&size["width"], "window width");
    let h = whole(&size["height"], "window height");
    if w <= 0 || h <= 0 || w % 2 != 0 || h % 2 != 0 {
        bad(
            format!(
                "the window is {w}x{h}: width and height must be even and positive (4:2:0 chroma)"
            ),
            win,
            vec![("width", json!(w)), ("height", json!(h))],
        );
    }
    if reframe && !doc["frame_size"].is_null() && sw != 0 && sh != 0 {
        let fs = &doc["frame_size"];
        let got: Option<(Value, Value)> = match fs {
            Value::Object(o) => Some((
                o.get("width").cloned().unwrap_or(Value::Null),
                o.get("height").cloned().unwrap_or(Value::Null),
            )),
            Value::Array(a) if a.len() == 2 => Some((a[0].clone(), a[1].clone())),
            _ => None,
        };
        let matches = got.as_ref().is_some_and(|(a, b)| {
            a.as_f64() == Some(sw as f64)
                && b.as_f64() == Some(sh as f64)
                && !a.is_boolean()
                && !b.is_boolean()
        });
        if !matches {
            let shown = match &got {
                Some((a, b)) => format!("({}, {})", json_repr(a), json_repr(b)),
                None => "None".into(),
            };
            let as_json = match &got {
                Some((a, b)) => json!([a, b]),
                None => Value::Null,
            };
            bad(
                format!(
                    "frame_size {shown} is not the input's displayed frame, {sw}x{sh}: it was made for another picture"
                ),
                win,
                vec![("frame_size", as_json), ("frame", json!([sw, sh]))],
            );
        }
    }
    let mut points = vec![];
    let mut last_t: Option<f64> = None;
    let mut shot: Value = Value::Null;
    for (i, row) in rows.iter().enumerate() {
        if !row.is_object()
            || ["t", "x", "y"]
                .iter()
                .any(|k| num(&row[*k]).is_none() || row[*k].is_boolean())
        {
            let r: String = json_repr(row).chars().take(80).collect();
            bad(
                format!("entry {i} needs numeric t, x and y, got {r}"),
                inv,
                vec![],
            );
        }
        let t = num(&row["t"]).unwrap();
        let x = whole(&row["x"], &format!("entry {i} x"));
        let y = whole(&row["y"], &format!("entry {i} y"));
        if t < 0.0 || last_t.is_some_and(|l| t < l) {
            let why = if t < 0.0 {
                "before 0".to_string()
            } else {
                format!("before the entry before it ({})", g(last_t.unwrap()))
            };
            bad(
                format!(
                    "entry {i} has t {}, {why}: times must not decrease (equal times are a jump)",
                    g(t)
                ),
                inv,
                vec![("t", json!(t))],
            );
        }
        if x % 2 != 0 || y % 2 != 0 {
            bad(
                format!("entry {i} is at x {x}, y {y}: both must be even (4:2:0 chroma)"),
                win,
                vec![("x", json!(x)), ("y", json!(y))],
            );
        }
        if sw != 0 && sh != 0 && (x < 0 || y < 0 || x + w > sw || y + h > sh) {
            bad(
                format!(
                    "entry {i}: the {w}x{h} window at x {x}, y {y} is outside the {sw}x{sh} frame"
                ),
                win,
                vec![("x", json!(x)), ("y", json!(y)), ("frame", json!([sw, sh]))],
            );
        }
        if reframe {
            let rw = row.get("width").cloned().unwrap_or(json!(w));
            let rh = row.get("height").cloned().unwrap_or(json!(h));
            let same = |a: &Value, b: i64| a.as_f64() == Some(b as f64) && !a.is_boolean();
            if !(same(&rw, w) && same(&rh, h)) {
                bad(
                    format!(
                        "entry {i} is {}x{}, not the document's one window size {w}x{h}",
                        json_repr(row.get("width").unwrap_or(&Value::Null)),
                        json_repr(row.get("height").unwrap_or(&Value::Null))
                    ),
                    win,
                    vec![],
                );
            }
        }
        let row_shot = row.get("shot").cloned().unwrap_or(Value::Null);
        let cut = reframe && !shot.is_null() && row_shot != shot;
        shot = row_shot;
        last_t = Some(t);
        points.push((t, x, y, cut));
    }
    CropPath {
        schema,
        width: w,
        height: h,
        points,
    }
}

/// fit.crop_path_commands(points, interp): the sendcmd file that moves crop's x and y.
fn crop_path_commands(points: &[(f64, i64, i64, bool)], interp: &str) -> String {
    let mut lines = vec![];
    for (i, (t, x, y, _)) in points.iter().enumerate() {
        let nxt = points.get(i + 1);
        if nxt.is_some_and(|n| n.0 == *t) {
            continue;
        }
        let mut parts = vec![];
        for (axis, v, to) in [("x", *x, nxt.map(|n| n.1)), ("y", *y, nxt.map(|n| n.2))] {
            let slide =
                interp == "linear" && nxt.is_some_and(|n| !n.3) && to.is_some_and(|to| to != v);
            if slide {
                let n = nxt.unwrap();
                let slope = (to.unwrap() - v) as f64 / (n.0 - t);
                parts.push(format!(
                    "crop {axis} '2*round(({v}+({})*(t-{t:.6}))/2)'",
                    g_prec(slope, 9)
                ));
            } else {
                parts.push(format!("crop {axis} {v}"));
            }
        }
        lines.push(format!("{t:.6} {};", parts.join(", ")));
    }
    lines.join("\n") + "\n"
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    if let Some(r) = a.int("rotate")
        && ![90, 180, 270].contains(&r)
    {
        usage_error(
            TOOL,
            &format!("argument --rotate: invalid choice: {r} (choose from 90, 180, 270)"),
        );
    }
    a.vals.insert("crf", Val::Int(18));
    let anchors_given: Vec<String> = ["x", "y"]
        .iter()
        .filter(|k| {
            a.given
                .contains(&if **k == "x" { "crop_x" } else { "crop_y" })
        })
        .map(|k| format!("--crop-{k}"))
        .collect();
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let fps = a.rate("fps");
    let input = a.input.clone();
    let duration = a.str("duration").filter(|d| !d.is_empty());
    let method_opt = a.str("method");
    let from_center = a.flag("from_center");
    let max_speed = a.float("max_speed").unwrap_or(4.0);
    let smooth = a.str("smooth").unwrap();
    let aspect = a.str("aspect").filter(|s| !s.is_empty());
    let fit = a.str("fit").unwrap();
    let width = a.int("width").map(|w| w as i64);
    let height = a.int("height").map(|h| h as i64);
    let pad_color = a.str("pad_color").unwrap();
    let pad_fill = a.str("pad_fill").unwrap();
    let pad_blur = a.int("pad_blur").unwrap_or(20) as i64;
    let crop_x = a.float("crop_x").unwrap_or(0.5);
    let crop_y = a.float("crop_y").unwrap_or(0.5);
    let crop_path = a.str("crop_path").filter(|s| !s.is_empty());
    let zoom = a.str("zoom");
    let zoom_amount = a.float("zoom_amount");
    let zoom_start = a.float("zoom_start");
    let zoom_duration = a.float("zoom_duration");
    let fade_in = a.float("fade_in").unwrap_or(0.0);
    let fade_out = a.float("fade_out").unwrap_or(0.0);
    let rotate = a.int("rotate");
    let flip = a.str("flip");
    let audio_stream = a.int("audio_stream").unwrap_or(0);

    if let Some(rect) = a.str("rect") {
        let defaults: Vec<(&str, bool)> = vec![
            ("duration", a.str("duration").is_none()),
            ("method", method_opt.is_none()),
            ("from_center", !from_center),
            ("smooth", smooth == "none"),
            ("aspect", a.str("aspect").is_none()),
            ("fit", fit == "pad" || fit == "crop"), // --fit crop is what --rect does
            ("width", width.is_none()),
            ("height", height.is_none()),
            ("crop_x", crop_x == 0.5),
            ("crop_y", crop_y == 0.5),
            ("zoom", zoom.is_none()),
            ("fade_in", fade_in == 0.0),
            ("fade_out", fade_out == 0.0),
            ("rotate", rotate.is_none()),
            ("flip", flip.is_none()),
            ("audio_stream", audio_stream == 0),
            ("max_speed", max_speed == 4.0),
            ("pad_color", pad_color == "black"),
            ("pad_fill", pad_fill == "color"),
            ("pad_blur", pad_blur == 20),
            ("crop_path", a.str("crop_path").is_none()),
            ("crop_path_interp", a.str("crop_path_interp").is_none()),
        ];
        if let Some((k, _)) = defaults.iter().find(|(_, d)| !d) {
            die(format!(
                "--rect cuts the box and nothing else; run --{} as a second ffmpeg-skill fit step",
                k.replace('_', "-")
            ));
        }
        let Some(nums) = rect_numbers(&rect) else {
            die(format!(
                "give the box as --rect W:H:X:Y or W:H (centred), whole pixels, got {}",
                repr(&rect)
            ))
        };
        let mut it = nums.into_iter();
        let (w, h) = (it.next().unwrap(), it.next().unwrap());
        let (x, y) = (it.next(), it.next());
        crop_rect(
            &RectCall {
                input: &input,
                output: a.str("output"),
                suffix: "fit",
                crf,
                preset: &preset,
                fps,
            },
            w,
            h,
            x,
            y,
        );
    }
    let sized = aspect.is_some() || width.is_some() || height.is_some();
    let speed = duration.is_some() && method_opt.as_deref() != Some("trim");
    let trim = method_opt.as_deref() == Some("trim");
    let pad = sized && fit != "crop";
    let crop = (sized && fit == "crop") || zoom.is_some() || crop_path.is_some();
    let mut reads: Vec<(&str, bool, &str)> = vec![
        ("method", duration.is_some(), "with --duration"),
        (
            "from_center",
            duration.is_some() && trim,
            "with --duration --method trim",
        ),
        ("fit", sized, "with --aspect or --width/--height"),
        ("pad_color", pad, "with --fit pad or blur and a new size"),
        (
            "pad_fill",
            pad && fit == "pad",
            "with --fit pad and a new size",
        ),
        ("crop_path_interp", crop_path.is_some(), "with --crop-path"),
        (
            "pad_blur",
            pad && (fit == "blur" || pad_fill == "blur"),
            "with --fit blur, or --pad-fill blur, and a new size",
        ),
        ("max_speed", speed, "with --duration (--method speed)"),
        ("smooth", speed, "with --duration (--method speed)"),
        ("crop_x", crop, "with --fit crop and a new size, or --zoom"),
        ("crop_y", crop, "with --fit crop and a new size, or --zoom"),
    ];
    for k in ["zoom_amount", "zoom_start", "zoom_duration"] {
        reads.push((k, zoom.is_some(), "with --zoom in|out"));
    }
    refuse_unread(&a, &opts, &reads);
    let method_given = method_opt.is_some();
    let method = method_opt.unwrap_or_else(|| "speed".into());

    if duration.is_none()
        && aspect.is_none()
        && width.is_none()
        && height.is_none()
        && fps.is_none()
        && rotate.is_none()
        && flip.is_none()
        && !(fade_in != 0.0 || fade_out != 0.0)
        && zoom.is_none()
    {
        die(
            "nothing to do: give --duration, --aspect, --width/--height, --rotate/--flip, --zoom and/or --fps",
        );
    }
    if let Some(z) = zoom_amount
        && z <= 1.0
    {
        die(format!("--zoom-amount must be > 1.0, got {}", g(z)));
    }
    if let Some(z) = zoom_duration
        && z <= 0.0
    {
        die(format!("--zoom-duration must be > 0, got {}", g(z)));
    }
    if !(0.0..=1.0).contains(&crop_x) {
        die(format!("--crop-x must be 0..1, got {}", py_float(crop_x)));
    }
    if !(0.0..=1.0).contains(&crop_y) {
        die(format!("--crop-y must be 0..1, got {}", py_float(crop_y)));
    }
    validate_color(&pad_color, "--pad-color");
    if crop_path.is_some() {
        if fit != "crop" || aspect.is_none() {
            die(
                "--crop-path moves the window of --fit crop for an --aspect: give --fit crop and --aspect (the window's shape)",
            );
        }
        let mut clash = anchors_given.clone();
        for (k, on) in [
            ("duration", duration.is_some()),
            ("zoom", zoom.is_some()),
            ("rotate", rotate.is_some()),
            ("flip", flip.is_some()),
        ] {
            if on {
                clash.push(format!("--{k}"));
            }
        }
        if let Some(c) = clash.first() {
            die(format!(
                "--crop-path places the window itself and takes no {c}; run {c} as a second ffmpeg-skill fit step"
            ));
        }
    }

    // the length decides the retime a plan holds, so the source is bound before it is measured
    if crate::planfile::asked() && duration.is_some() && std::path::Path::new(&input).is_file() {
        let source = crate::stagecache::fingerprint(&input, false).unwrap_or_else(|e| {
            let why = crate::pyjson::os_error(&e, &input);
            die(format!(
                "cannot fingerprint the source for the duration plan: {why}"
            ))
        });
        crate::planfile::measures(source);
    }
    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    if zoom.is_some() {
        refuse_still(
            &meta,
            &input,
            "--zoom moves over the input's length, and a still has none",
        );
    }
    let audio_streams: Vec<Value> = meta["audio_streams"]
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
    let mut src_dur = meta["duration"]
        .as_f64()
        .filter(|d| *d != 0.0)
        .unwrap_or(0.0);
    let (mut sw, mut sh) = display_size(&meta["video"]);
    if matches!(rotate, Some(90) | Some(270)) {
        (sw, sh) = (sh, sw);
    }
    let has_audio = truthy(&meta["audio"]);
    let dry = st().dry_run;

    let mut vf: Vec<String> = vec![];
    let mut af: Vec<String> = vec![];
    let mut pre_input: Vec<String> = vec![];
    let mut post: Vec<String> = vec![];
    let mut factor = 1.0f64;
    let mut retimed = false;
    let mut extra: Vec<(String, Value)> = vec![];
    let mut tc_first: Option<f64> = None;
    let mut regridded = false;
    let mut out_seek = 0.0f64;
    let mut kept: Option<(f64, f64)> = None;
    let mut target = 0.0f64;

    match rotate {
        Some(90) => vf.push("transpose=1".into()),
        Some(270) => vf.push("transpose=2".into()),
        Some(180) => vf.push("transpose=2,transpose=2".into()),
        _ => {}
    }
    match flip.as_deref() {
        Some("h") => vf.push("hflip".into()),
        Some("v") => vf.push("vflip".into()),
        _ => {}
    }
    let orient = vf.clone();

    if let Some(d) = &duration {
        target = time_arg(d, "--duration", meta["video"]["fps"].as_f64());
        if target <= 0.0 {
            die("target duration must be > 0");
        }
        refuse_still(
            &meta,
            &input,
            "--duration retimes or trims the input's length, and a still has none",
        );
        src_dur = if dry {
            meta["duration"]
                .as_f64()
                .filter(|d| *d != 0.0)
                .unwrap_or(0.0)
        } else {
            input_length(&meta, &input)
        };
        let length_unknown = dry && src_dur <= 0.0;
        let rate: Option<i64> = if has_audio && n_audio > 0 {
            audio_streams[audio_stream as usize]["sample_rate"]
                .as_i64()
                .filter(|r| *r != 0)
        } else {
            None
        };
        if method == "speed" {
            factor = if length_unknown {
                1.0
            } else {
                src_dur / target
            };
            if factor > max_speed || factor < 1.0 / max_speed {
                die(format!(
                    "required speed factor {factor:.2}x exceeds --max-speed {}x; use --method trim or raise the limit",
                    py_float(max_speed)
                ));
            }
            if factor > SPEED_WARN_FACTOR || factor < 1.0 / SPEED_WARN_FACTOR {
                let change = vec![
                    ("factor", json!(round_to(factor, 3))),
                    ("threshold", json!(SPEED_WARN_FACTOR)),
                    ("source_duration", json!(round_to(src_dur, 3))),
                    ("target_duration", json!(round_to(target, 3))),
                ];
                if !method_given && !(factor < 1.0 && smooth != "none") {
                    let mut d = Map::new();
                    for (k, v) in &change {
                        d.insert(k.to_string(), v.clone());
                    }
                    refuse(
                        "input",
                        "fit_method_required",
                        format!(
                            "--duration {} would retime the entire clip at {factor:.2}x. Choose how to reach the target.",
                            g(target)
                        ),
                        Some("pass --method speed to retime, --method trim to keep the start, or select what to keep with ffmpeg-skill cut --segments or ffmpeg-skill silence".into()),
                        Value::Object(d),
                    );
                }
                warn(
                    &format!(
                        "speed {factor:.2}x: retiming the entire picture and sound to {target:.2}s"
                    ),
                    "large_speed_change",
                    change,
                );
            }
            retimed = (factor - 1.0).abs() > 1e-4;
            if retimed {
                vf.push(format!("setpts={:.8}*PTS", 1.0 / factor));
                let src_fps = meta["video"]["fps"]
                    .as_f64()
                    .filter(|f| *f != 0.0)
                    .unwrap_or(30.0);
                if factor < 1.0 && smooth == "interpolate" {
                    let r = fps
                        .as_ref()
                        .filter(|r| r.value != 0.0)
                        .map_or_else(|| source_rate(&meta, 1).text, |r| r.text.clone());
                    vf.push(format!(
                        "minterpolate=fps={r}:mi_mode=mci:mc_mode=aobmc:me_mode=bidir:vsbmc=1"
                    ));
                } else if factor < 1.0 && smooth == "blend" {
                    vf.push(format!("fps={}", source_rate(&meta, 1).text));
                    vf.push("tblend=all_mode=average".into());
                } else if fps.is_none() {
                    let fr = frame_rate(&meta);
                    let r = delivered_rate(&meta)
                        .filter(|r| *r != 0.0)
                        .unwrap_or(if fr != 0.0 { fr } else { src_fps });
                    vf.push(frame_durations(&meta, r));
                    regridded = true;
                }
                if has_audio {
                    // atempo leaves the time before a sound that starts late as long as it was.
                    if stream_starts(&meta).1 > 1e-3 {
                        af.push("aresample=async=1:first_pts=0".into());
                    }
                    af.push(atempo_chain(factor, rate.unwrap_or(0)));
                }
            }
            let t = if !af.is_empty() {
                format!("{target:.3}")
            } else if rate.is_some() {
                length_output_t(target, rate, true)
            } else if retimed || fps.is_some() || has_audio {
                format!("{target:.3}")
            } else {
                picture_output_t(target, &meta)
            };
            post.extend(["-t".into(), t]);
            st().duration_hint = Some(target);
        } else if target < src_dur {
            let start = if from_center {
                (src_dur - target) / 2.0
            } else {
                0.0
            };
            kept = Some((start, target));
            let m = seek_margin(&meta, round_to(start, 3));
            if round_to(start, 3) - m > 0.0
                || (round_to(start, 3) > 0.0 && crate::decision::late_picture(&meta) == 0.0)
            {
                pre_input.extend(["-ss".into(), format!("{:.3}", start - m)]);
            }
            let keep = if rate.is_none() && fps.is_none() && !from_center {
                picture_output_t(target, &meta)
            } else {
                length_output_t(target, rate, true)
            };
            if m > 0.0 {
                post.extend(["-ss".into(), format!("{m:.3}")]);
            }
            post.extend(["-t".into(), keep]);
            out_seek = if m > 0.0 { round_to(m, 3) } else { 0.0 };
            let (v0, fr) = (stream_starts(&meta).0, frame_rate(&meta));
            tc_first = Some(grid_at_or_after(round_to(start, 3).max(v0), v0, fr) - v0);
        } else if !length_unknown {
            info(&format!(
                "source ({src_dur:.2}s) is already shorter than {target:.2}s; trim does nothing"
            ));
        }
        let speed_unknown = length_unknown && method == "speed";
        extra.push((
            "timing".into(),
            json!({
                "method": method,
                "source_duration": if length_unknown { Value::Null } else { json!(src_dur) },
                "target_duration": target,
                "speed_factor": if speed_unknown { Value::Null } else { json!(factor) },
                "retimed": if speed_unknown { Value::Null } else { json!(retimed) },
            }),
        ));
    }

    if let Some(r) = &fps {
        vf.push(format!("fps={}", rate_text(Some(r), 0.0)));
    } else if truthy(&meta["video"]["variable_frame_rate_suspected"]) {
        info("source looks variable-frame-rate; conforming to constant fps automatically");
        if !regridded {
            vf.push(cfr_filter_seek(&meta, out_seek));
        }
    }

    let mut geometry: Option<Geometry> = None;
    let mut crop_window: Option<(&str, f64, f64)> = None;
    let (mut out_w, mut out_h) = (0i64, 0i64);
    if sized {
        let ratio = aspect.as_deref().map(parse_aspect);
        (out_w, out_h) = frame_size(ratio, width, height, sw, sh);
        post.extend(enlarge_args(&meta, Some(out_w), Some(out_h)));
        if aspect.is_some()
            && width.is_none()
            && height.is_none()
            && sw != 0
            && sh != 0
            && out_w * out_h < sw * sh
        {
            warn(
                &format!(
                    "the delivered frame is {out_w}x{out_h}, smaller than the source frame {sw}x{sh}: give --width/--height for a larger frame"
                ),
                "frame_smaller_than_source",
                vec![
                    ("source", json!(format!("{sw}x{sh}"))),
                    ("frame", json!(format!("{out_w}x{out_h}"))),
                ],
            );
        }
        if let Some(cp_path) = &crop_path {
            let ratio = parse_aspect(aspect.as_deref().unwrap());
            let cp = load_crop_path(cp_path, sw, sh);
            let (ww, wh) = (cp.width, cp.height);
            if ratio.0 == 0 {
                die("--aspect of 0 is no shape for --crop-path's window");
            }
            let (rn, rd) = ratio;
            let off_h = ((wh as i128) * rn - (ww as i128) * rd).abs() > rn;
            let off_w = ((ww as i128) * rd - (wh as i128) * rn).abs() > rd;
            if off_h && off_w {
                let n = ww as i128 * rd;
                let (q, r) = (n.div_euclid(rn), n.rem_euclid(rn));
                let rounded = match (2 * r).cmp(&rn) {
                    std::cmp::Ordering::Less => q,
                    std::cmp::Ordering::Greater => q + 1,
                    std::cmp::Ordering::Equal => q + (q & 1),
                };
                refuse(
                    "input",
                    "crop_path_window",
                    format!(
                        "--crop-path {cp_path}: the {ww}x{wh} window is not --aspect {} (a {ww}x{rounded} window is)",
                        aspect.as_deref().unwrap()
                    ),
                    None,
                    json!({"path": cp_path, "width": ww, "height": wh, "aspect": aspect}),
                );
            }
            let interp = a.str("crop_path_interp").unwrap_or_else(|| "linear".into());
            let first = cp.points[0];
            let last = *cp.points.last().unwrap();
            let fr = frame_rate(&meta);
            let tick = 1.0 / if fr != 0.0 { fr } else { 1000.0 };
            if first.0 > tick {
                note(format!(
                    "--crop-path: the first point is at {}s, so the window holds it from 0 to {}s",
                    g(first.0),
                    g(first.0)
                ));
            }
            if src_dur != 0.0 && last.0 < src_dur - tick {
                note(format!(
                    "--crop-path: the last point is at {}s, so the window holds it from {}s to the clip's end ({src_dur:.3}s)",
                    g(last.0),
                    g(last.0)
                ));
            }
            let cmd_file = crate::os::mkstemp("ffskill_croppath_", ".cmd")
                .unwrap_or_else(|e| crate::runner::no_room(&e));
            st().temp_files.push(cmd_file.clone());
            crate::files::own_text(&cmd_file, crop_path_commands(&cp.points, &interp));
            vf.push(format!("sendcmd=f={}", escape_filter_path(&cmd_file)));
            vf.push(format!("crop={ww}:{wh}:{}:{}", first.1, first.2));
            if (ww, wh) != (out_w, out_h) {
                vf.push(format!("scale={out_w}:{out_h}"));
            }
            extra.push((
                "crop_path".into(),
                json!({"source": cp_path, "schema": cp.schema, "points": cp.points.len(),
                    "interpolation": interp, "window": {"width": ww, "height": wh},
                    "first_t": first.0, "last_t": last.0, "clamped_points": 0}),
            ));
        } else if fit == "crop" && sw != 0 && sh != 0 {
            warn_mostly_cropped(&meta["video"], out_w, out_h);
            let sc_w = out_w.max((2 * out_h * sw + sh).div_euclid(2 * sh));
            let sc_h = out_h.max((2 * out_w * sh + sw).div_euclid(2 * sw));
            let m4 = |sc: i64, o: i64| -(-(sc - o)).div_euclid(4) * 4;
            let (mx, my) = (m4(sc_w, out_w), m4(sc_h, out_h));
            let off = |m: i64, f: f64| ((m as f64 * f / 2.0 + 0.5) as i64) * 2;
            let (ox, oy) = (off(mx, crop_x), off(my, crop_y));
            for (axis, m, f, got) in [("x", mx, crop_x, ox), ("y", my, crop_y, oy)] {
                if (m as f64 * f - got as f64).abs() > 1e-9 {
                    note(format!(
                        "--crop-{axis} {}: crop offset {got}px, not {}px: the offset is kept even (4:2:0 chroma), on a {m}px margin",
                        g(f),
                        g(m as f64 * f)
                    ));
                }
            }
            vf.push(format!("scale={}:{}", out_w + mx, out_h + my));
            vf.push(format!("crop={out_w}:{out_h}:{ox}:{oy}"));
            let kx = sw as f64 / (out_w + mx) as f64;
            let ky = sh as f64 / (out_h + my) as f64;
            geometry = Some(Geometry {
                filters: vf[vf.len() - 2..].to_vec(),
                crop_scale: Some((out_w + mx) as f64 / sw as f64),
                cropped: Some(
                    json!({"left": round_int(ox as f64 * kx), "right": round_int((mx - ox) as f64 * kx),
                    "top": round_int(oy as f64 * ky), "bottom": round_int((my - oy) as f64 * ky)}),
                ),
            });
            extra.push((
                "crop".into(),
                json!({"x": round_int(ox as f64 * kx), "y": round_int(oy as f64 * ky),
                    "width": round_int(out_w as f64 * kx), "height": round_int(out_h as f64 * ky),
                    "source_width": sw, "source_height": sh,
                    "scaled": {"x": ox, "y": oy, "width": out_w, "height": out_h,
                        "frame_width": out_w + mx, "frame_height": out_h + my}}),
            ));
            let rel_x = mx as f64 / (out_w + mx) as f64;
            let rel_y = my as f64 / (out_h + my) as f64;
            if rel_x > 0.0 || rel_y > 0.0 {
                crop_window = Some(if rel_x >= rel_y {
                    (
                        "x",
                        ox as f64 / (out_w + mx) as f64,
                        (ox + out_w) as f64 / (out_w + mx) as f64,
                    )
                } else {
                    (
                        "y",
                        oy as f64 / (out_h + my) as f64,
                        (oy + out_h) as f64 / (out_h + my) as f64,
                    )
                });
            }
        } else if fit == "crop" {
            vf.push(format!(
                "scale={out_w}:{out_h}:force_original_aspect_ratio=increase"
            ));
            vf.push(format!(
                "crop={out_w}:{out_h}:(in_w-out_w)*{}:(in_h-out_h)*{}",
                g(crop_x),
                g(crop_y)
            ));
        } else if fit == "blur" {
            let darken = if truthy(&meta["video"]["bt2020_or_hdr"]) {
                0.0
            } else {
                BLUR_DARKEN
            };
            if darken == 0.0 {
                info(
                    "--fit blur: HDR source, so the blurred background is not dimmed (an eq on PQ/HLG code values is not the -15% dim it is on SDR); run ffmpeg-skill color --to-sdr first for the SDR look",
                );
            }
            vf.push(pad_filters(
                out_w, out_h, "blur", &pad_color, pad_blur, darken, None, false,
            ));
            geometry = Some(Geometry {
                filters: vec![pad_filters(
                    out_w, out_h, "blur", &pad_color, pad_blur, darken, None, true,
                )],
                crop_scale: None,
                cropped: None,
            });
        } else {
            vf.push(pad_filters(
                out_w,
                out_h,
                &pad_fill,
                &pad_color,
                pad_blur,
                0.0,
                Some(&meta),
                false,
            ));
            geometry = Some(Geometry {
                filters: vec![pad_filters(
                    out_w,
                    out_h,
                    &pad_fill,
                    &pad_color,
                    pad_blur,
                    0.0,
                    Some(&meta),
                    true,
                )],
                crop_scale: None,
                cropped: None,
            });
        }
        if fit != "crop" && sw != 0 && sh != 0 {
            let over = fit == "blur" || pad_fill == "blur";
            let pf: String = if over {
                meta["video"]["pix_fmt"].as_str().unwrap_or("").to_string()
            } else if st().codec.as_deref() == Some("prores") {
                "yuv422".into()
            } else {
                "yuv420".into()
            };
            let hs = i64::from(
                ["420", "422", "411", "nv", "p01"]
                    .iter()
                    .any(|k| pf.contains(k)),
            );
            let vs = i64::from(
                ["420", "nv12", "nv21", "p01"]
                    .iter()
                    .any(|k| pf.contains(k)),
            );
            let mut pw = out_w.min((2 * out_h * sw + sh).div_euclid(2 * sh));
            let mut ph = out_h.min((2 * out_w * sh + sw).div_euclid(2 * sw));
            if !over {
                pw = pw >> hs << hs;
                ph = ph >> vs << vs;
            }
            extra.push((
                "placed".into(),
                json!({"x": (out_w - pw).div_euclid(2) >> hs << hs, "y": (out_h - ph).div_euclid(2) >> vs << vs,
                    "width": pw, "height": ph, "frame_width": out_w, "frame_height": out_h,
                    "scale": round_to(pw as f64 / sw as f64, 6), "source_width": sw, "source_height": sh}),
            ));
        }
        vf.push("setsar=1".into());
        let sq = square_pixels(&meta["video"]);
        if !sq.is_empty() {
            vf.insert(0, sq);
            if let Some(n) = square_pixels_note(&meta["video"], "the input") {
                note(n);
            }
        }
    }

    let total = if duration.is_some() && method == "trim" {
        target.min(src_dur)
    } else if duration.is_some() {
        target
    } else {
        src_dur
    };
    if let Some(z) = &zoom {
        let amount = zoom_amount.filter(|x| *x != 0.0).unwrap_or(1.3);
        let z_start = zoom_start.filter(|x| *x != 0.0).unwrap_or(0.0);
        let z_len = zoom_duration.unwrap_or(total - z_start);
        if total > 0.0 && z_start >= total {
            die(format!(
                "--zoom-start {} is at or past the output's end ({}s)",
                g(z_start),
                g(total)
            ));
        }
        let fr = frame_rate(&meta);
        if total > 0.0 && z_start + z_len > total + 0.5 / if fr != 0.0 { fr } else { 1000.0 } {
            die(format!(
                "--zoom-start {} --zoom-duration {} ends at {}s, past the output's end ({}s)",
                g(z_start),
                g(z_len),
                g(z_start + z_len),
                g(total)
            ));
        }
        let (zw, zh) = if sized { (out_w, out_h) } else { (sw, sh) };
        if zw == 0 || zh == 0 {
            die("--zoom needs the input's frame size; the input is not there yet");
        }
        if zw.max(zh) as f64 * amount > 16384.0 {
            die(format!(
                "--zoom-amount {} scales the {zw}x{zh} frame past 16384 px; at most {:.2} here",
                g(amount),
                16384.0 / zw.max(zh) as f64
            ));
        }
        if !sized {
            let sq = square_pixels(&meta["video"]);
            if !sq.is_empty() {
                vf.insert(0, sq);
                if let Some(n) = square_pixels_note(&meta["video"], "the input") {
                    note(n);
                }
            }
        }
        let (z0, z1) = if z == "in" {
            (1.0, amount)
        } else {
            (amount, 1.0)
        };
        vf.extend(zoom_filters(
            zw,
            zh,
            z0,
            z1,
            z_start,
            z_len.max(1e-6),
            crop_x,
            crop_y,
            out_seek,
        ));
        extra.push((
            "zoom".into(),
            json!({"direction": z, "from": z0, "to": z1, "start": round_to(z_start, 6),
                "end": round_to(z_start + z_len, 6), "anchor": {"x": crop_x, "y": crop_y},
                "frame": {"width": zw, "height": zh}}),
        ));
    }

    for (kind, secs, at) in [
        ("in", fade_in, out_seek),
        ("out", fade_out, out_seek + (total - fade_out).max(0.0)),
    ] {
        if secs > 0.0 && total > 0.0 {
            // a picture that comes later than the sound comes up from its own beginning
            let late = crate::decision::late_picture(&meta) - kept.map_or(0.0, |k| k.0);
            let seen = if kind == "in" {
                at + late.max(0.0) / factor
            } else {
                at
            };
            vf.push(format!(
                "fade=t={kind}:st={:.3}:d={}",
                seen.max(0.0),
                g(secs)
            ));
            if has_audio {
                af.push(format!(
                    "afade=t={kind}:st={:.3}:d={}",
                    at.max(0.0),
                    g(secs)
                ));
            }
        }
    }

    let out_rate = fps
        .as_ref()
        .map(|r| r.value)
        .filter(|r| *r != 0.0)
        .or_else(|| delivered_rate(&meta).filter(|r| *r != 0.0));
    let src_fps = meta["video"]["fps"].as_f64().filter(|f| *f != 0.0);
    let rate_changed = match (out_rate, src_fps) {
        (Some(o), Some(s)) => exact_rate(o) != exact_rate(s),
        _ => false,
    };
    let relabel = tc_first.is_some() || rate_changed;
    if relabel {
        post.extend(output_timecode_args_at(
            &meta,
            Some(tc_first.filter(|t| *t != 0.0).unwrap_or(0.0)),
            out_rate,
        ));
    }

    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&input, "fit"));
    if let Some(cp) = &crop_path {
        refuse_output_is_input(
            &output,
            std::slice::from_ref(cp),
            "the path would be replaced by the video",
        );
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(pre_input.iter().cloned());
    cmd.extend(["-i".into(), input.clone()]);
    if !vf.is_empty() {
        cmd.extend(["-vf".into(), vf.join(",")]);
    }
    if !af.is_empty() {
        cmd.extend(["-af".into(), af.join(",")]);
    }
    cmd.extend(["-map".into(), "0:v:0".into()]);
    if has_audio {
        cmd.extend(["-map".into(), format!("0:a:{audio_stream}")]);
    }
    cmd.extend(video_args(&meta, crf, &preset));
    if fps.is_none() {
        cmd.extend(cfr_args(&meta, None));
    }
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    cmd.extend(post);
    if retimed || kept.is_some() {
        let chap_lead = if kept.is_some() { out_seek } else { 0.0 };
        let k0 = kept.map(|k| k.0).unwrap_or(0.0);
        let f = factor;
        cmd = with_mapped_chapters(
            cmd,
            &meta,
            move |t| if retimed { t / f } else { t - k0 + chap_lead },
            kept.map(|_| target + chap_lead),
        );
    }
    let dropped = if retimed || out_seek > 0.0 {
        let mut c = cmd.clone();
        c.push(output.clone());
        run_ffmpeg(c, true);
        crate::probe::other_streams(&meta)
    } else {
        run_keeping_subtitles_relabel(cmd, &output, relabel)
    };

    let result = probe(&output, Role::Output);
    let v = result_video(&output, &result);
    let mut msg = format!(
        "wrote {output} ({}, {})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v)
    );
    if retimed {
        msg.push_str(&format!(", speed {factor:.3}x"));
    }
    info(&msg);
    if let Some(geo) = &geometry
        && !dry
    {
        let pic = measure_picture(
            geo,
            &meta,
            sw,
            sh,
            &result["video"],
            width.is_some() || height.is_some(),
            line_matrix_filter(&meta).as_deref(),
        );
        extra.push(("picture".into(), pic));
    }
    if let Some(window) = crop_window
        && !dry
    {
        let (k0, klen) = kept.unwrap_or((
            0.0,
            if src_dur != 0.0 {
                src_dur
            } else {
                meta["duration"].as_f64().unwrap_or(0.0)
            },
        ));
        let speed = if (factor - 1.0).abs() > 1e-4 {
            factor
        } else {
            1.0
        };
        let check = check_crop(
            &input,
            &orient,
            sw,
            sh,
            window,
            k0,
            klen,
            speed,
            &result["video"],
        );
        extra.push(("crop_check".into(), check));
    }
    if zoom.is_some() && !dry {
        let timed = retimed
            || kept.is_some()
            || fps.is_some()
            || truthy(&meta["video"]["variable_frame_rate_suspected"]);
        let check = if timed {
            json!({"measured": false, "reason": "the run also trims, retimes or regrids the picture"})
        } else {
            check_zoom(&input, &meta, &output, &result["video"])
        };
        if let Some((_, z)) = extra.iter_mut().find(|(k, _)| k == "zoom") {
            z["check"] = check;
        }
    }
    let mut all = vec![("dropped_non_av_streams".to_string(), json!(dropped))];
    all.extend(extra);
    emit(&output, all);
}
