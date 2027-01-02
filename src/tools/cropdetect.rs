//! cropdetect: a port of ffmpeg-skill's cropdetect.py. cropdetect over --samples windows spread
//! across the file (a window ffmpeg cannot decode skipped and reported), each reading rounded as
//! the filter's own round option does (a picture that fills the frame reported as the frame), the
//! most common rectangle reported with its share of the readings, in the frame a non-square-pixel
//! source is squared to; --motion-centre's per-second motion centroid from 64x36 grey frames.
//! tests/compare.py runs both on the same inputs.

use crate::analysis::{
    PROBED_VIDEO, chars_upto, decode_gray_frames, display_size, py_splitlines, py_strip,
    run_analysis, seek_args, square_pixels, square_pixels_note,
};
use crate::args::{Opt, Ty, Val, apply_common, common_plain, opt, parse};
use crate::emit::{emit_none, print_json};
use crate::probe::{Role, probe};
use crate::py::{g, round_int};
use crate::round_to;
use crate::runner::require_tool;
use crate::state::{DieOpts, die, die_with, info, note, st, warn};
use serde_json::{Value, json};

const TOOL: &str = "cropdetect";
const MOTION_CENTRE_FPS: f64 = 2.0;
const MC_W: usize = 64;
const MC_H: usize = 36;

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(
            &["--duration", "--seconds"],
            "seconds",
            Ty::Seconds,
            "total duration in seconds of the footage sampled across the file (default 10)",
            Val::Float(10.0),
        ),
        opt(
            &["--samples"],
            "samples",
            Ty::Int,
            "number of windows spread across the file, 1..100 (default 5)",
            Val::Int(5),
        ),
        opt(
            &["--limit"],
            "limit",
            Ty::Float,
            "black-pixel threshold, 0..1 (default ~0.094, cropdetect's own default)",
            Val::Float(0.0941176),
        ),
        opt(
            &["--round"],
            "round_to",
            Ty::Int,
            "a detected crop's width/height are rounded down to a multiple of this (default 16); a picture that reaches every edge is reported as the whole frame, unrounded",
            Val::Int(16),
        ),
        opt(
            &["--motion-centre"],
            "motion_centre",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
    ];
    o.extend(common_plain());
    o
}

type Rect = (i64, i64, i64, i64);

/// round_rect(): one reading as reported.
fn round_rect(rect: Rect, round_to: i64, full: (i64, i64)) -> Rect {
    let (w, h, x, y) = rect;
    let (fw, fh) = full;
    if fw != 0 && fh != 0 && x == 0 && y == 0 && w >= fw - fw % 2 && h >= fh - fh % 2 {
        return (fw, fh, 0, 0);
    }
    let r = if round_to <= 1 {
        16
    } else if round_to % 2 != 0 {
        round_to * 2
    } else {
        round_to
    };
    let (sw, sh) = (w.rem_euclid(r), h.rem_euclid(r));
    (
        w - sw,
        h - sh,
        x + ((sw.div_euclid(2) + 1) & !1),
        y + ((sh.div_euclid(2) + 1) & !1),
    )
}

/// Every `crop=W:H:X:Y` in the text, in order.
fn crop_readings(text: &str) -> Vec<Rect> {
    let mut out = vec![];
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(off) = text[i..].find("crop=") {
        let mut j = i + off + 5;
        let mut nums = vec![];
        for k in 0..4 {
            let s = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j == s {
                break;
            }
            match text[s..j].parse::<i64>() {
                Ok(n) => nums.push(n),
                Err(_) => break,
            }
            if k < 3 {
                if j < b.len() && b[j] == b':' {
                    j += 1;
                } else {
                    break;
                }
            }
        }
        if nums.len() == 4 {
            out.push((nums[0], nums[1], nums[2], nums[3]));
            i = j;
        } else {
            i += off + 1;
        }
    }
    out
}

fn window_start(i: i64, samples: i64, duration: f64, per_window: f64) -> f64 {
    let start = if duration <= 0.0 {
        0.0
    } else if samples > 1 {
        (duration - per_window) * i as f64 / (samples - 1).max(1) as f64
    } else {
        0.0
    };
    start.max(0.0)
}

#[allow(clippy::too_many_arguments)]
fn detect(
    path: &str,
    seconds: f64,
    samples: i64,
    limit: f64,
    round: i64,
    duration: f64,
    failed: &mut Vec<Value>,
    square: &str,
    full: (i64, i64),
) -> Vec<Rect> {
    let ffmpeg = require_tool("ffmpeg");
    let per_window = (seconds / samples.max(1) as f64).max(0.5);
    let mut rects = vec![];
    let mut last_error = String::new();
    for i in 0..samples {
        let start = window_start(i, samples, duration, per_window);
        let (pre, head) = seek_args(path, round_to(start, 3), Some(round_to(per_window, 3)));
        let mut cmd: Vec<String> = vec![ffmpeg.clone(), "-hide_banner".into(), "-nostdin".into()];
        cmd.extend(pre);
        let sq = if square.is_empty() {
            String::new()
        } else {
            format!("{square},")
        };
        cmd.extend([
            "-i".into(),
            path.to_string(),
            "-map".into(),
            format!("0:{PROBED_VIDEO}"),
            "-vf".into(),
            format!("{head}{sq}cropdetect=limit={}:round=2:reset=1", g(limit)),
            "-f".into(),
            "null".into(),
            "-".into(),
        ]);
        let out = run_analysis(cmd, false, false);
        if out.code != 0 {
            let stripped = py_strip(&out.stderr);
            let lines = py_splitlines(stripped);
            last_error = lines.last().map(|s| s.to_string()).unwrap_or("?".into());
            failed.push(
                json!({"start": round_to(start, 3), "seconds": round_to(per_window, 3),
                               "error": chars_upto(&last_error, 300)}),
            );
            continue;
        }
        for r in crop_readings(&out.stderr) {
            rects.push(round_rect(r, round, full));
        }
    }
    if !failed.is_empty() && failed.len() as i64 == samples {
        die_with(
            "ffmpeg",
            format!(
                "cropdetect could not decode any of the {samples} sampled windows: {}",
                chars_upto(&last_error, 300)
            ),
            DieOpts::default(),
        );
    }
    rects
}

fn motion_centre(
    path: &str,
    seconds: f64,
    samples: i64,
    duration: f64,
    sw: i64,
    sh: i64,
) -> Vec<Value> {
    let per_window = (seconds / samples.max(1) as f64).max(0.5);
    let cell = 8usize;
    let (cw, ch) = (MC_W as f64 / cell as f64, MC_H as f64 / cell as f64);
    let mut out: Vec<(f64, Value)> = vec![];
    for i in 0..samples {
        let start = window_start(i, samples, duration, per_window);
        let frames =
            decode_gray_frames(path, MOTION_CENTRE_FPS, MC_W, MC_H, start, Some(per_window));
        for k in 0..frames.len().saturating_sub(1) {
            let (prev, cur) = (&frames[k], &frames[k + 1]);
            let (mut wsum, mut wx, mut wy) = (0.0f64, 0.0f64, 0.0f64);
            for gy in 0..cell {
                for gx in 0..cell {
                    let (x0, x1) = ((gx as f64 * cw) as usize, ((gx + 1) as f64 * cw) as usize);
                    let (y0, y1) = ((gy as f64 * ch) as usize, ((gy + 1) as f64 * ch) as usize);
                    let mut diff: i64 = 0;
                    for y in y0..y1 {
                        let row = y * MC_W;
                        for x in x0..x1 {
                            diff += (prev[row + x] as i64 - cur[row + x] as i64).abs();
                        }
                    }
                    let cx = (gx as f64 + 0.5) / cell as f64;
                    let cy = (gy as f64 + 0.5) / cell as f64;
                    wsum += diff as f64;
                    wx += diff as f64 * cx;
                    wy += diff as f64 * cy;
                }
            }
            let t = start + (k + 1) as f64 / MOTION_CENTRE_FPS;
            let time = round_to(t, 2);
            if wsum <= 0.0 {
                out.push((
                    time,
                    json!({"time": time, "x": null, "y": null, "x_frac": null, "y_frac": null, "motion": 0.0}),
                ));
                continue;
            }
            let (xf, yf) = (wx / wsum, wy / wsum);
            out.push((
                time,
                json!({"time": time, "x": round_int(xf * sw as f64), "y": round_int(yf * sh as f64),
                       "x_frac": round_to(xf, 3), "y_frac": round_to(yf, 3),
                       "motion": round_to(wsum / (MC_W * MC_H) as f64, 2)}),
            ));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out.into_iter().map(|x| x.1).collect()
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let seconds = a.float("seconds").unwrap_or(10.0);
    let samples = a.int("samples").unwrap_or(5) as i64;
    let limit_arg = a.float("limit").unwrap_or(0.0941176);
    let round = a.int("round_to").unwrap_or(16) as i64;
    if seconds <= 0.0 {
        die(format!("--seconds must be > 0, got {}", g(seconds)));
    }
    if round <= 0 {
        die(format!("--round must be > 0, got {round}"));
    }
    let meta = probe(&a.input, Role::Input);
    let v = meta["video"].clone();
    if !crate::decision::truthy(&v) {
        die("input has no video stream");
    }
    let (sw, sh) = display_size(&v);
    if let Some(n) = square_pixels_note(&v, "the input") {
        note(n);
    }
    let duration = meta["duration"]
        .as_f64()
        .filter(|d| *d != 0.0)
        .unwrap_or(0.0);
    // windows that overlap would count the same seconds twice and three times: a clip shorter than
    // the footage asked for is read once from end to end, in as many windows as fit
    let length = (seconds / samples.max(1) as f64).max(0.5);
    let (mut windows, mut sampled) = (samples, length * samples as f64);
    if 0.0 < duration && duration < sampled {
        windows = ((duration / length + 1e-6) as i64).max(1);
        sampled = duration;
    }
    let mut failed: Vec<Value> = vec![];
    let limit = if limit_arg < 1.0 {
        limit_arg
    } else {
        let depth = v["bit_depth"].as_i64().filter(|d| *d != 0).unwrap_or(8);
        ((1i64 << depth) - 1) as f64
    };
    // an earlier stage's output a dry run did not write: measured by the real run
    let pending = crate::analysis::dry_run_input_pending(&a.input);
    let rects = if pending {
        vec![]
    } else {
        detect(
            &a.input,
            sampled,
            windows,
            limit,
            round,
            duration,
            &mut failed,
            &square_pixels(&v),
            (sw, sh),
        )
    };
    let mut result: Vec<(String, Value)> = vec![
        ("file".into(), json!(a.input)),
        ("source_width".into(), json!(sw)),
        ("source_height".into(), json!(sh)),
        ("windows".into(), json!(windows)),
        ("windows_failed".into(), json!(failed.len())),
    ];
    if !failed.is_empty() {
        let starts: Vec<Value> = failed.iter().map(|f| f["start"].clone()).collect();
        warn(
            &format!(
                "cropdetect could not decode {} of {windows} sampled windows; the crop rests on the other {}: {}",
                failed.len(),
                windows - failed.len() as i64,
                failed.last().unwrap()["error"].as_str().unwrap_or("")
            ),
            "cropdetect_windows_failed",
            vec![
                ("failed", json!(failed.len())),
                ("windows", json!(windows)),
                ("starts", json!(starts)),
            ],
        );
    }
    if rects.is_empty() {
        result.push(("crop".into(), Value::Null));
        if !pending {
            info(
                "no crop bars detected (cropdetect produced no readings -- try --limit higher, or the source may already be full-frame)",
            );
        }
    } else {
        // Counter.most_common(1): the highest count, the first seen among equals
        let mut seen: Vec<(Rect, usize)> = vec![];
        for r in &rects {
            match seen.iter_mut().find(|(x, _)| x == r) {
                Some(e) => e.1 += 1,
                None => seen.push((*r, 1)),
            }
        }
        let mut best = seen[0];
        for e in &seen[1..] {
            if e.1 > best.1 {
                best = *e;
            }
        }
        let ((w, h, x, y), count) = best;
        let confidence = round_to(count as f64 / rects.len() as f64, 3);
        result.push((
            "crop".into(),
            json!({"width": w, "height": h, "x": x, "y": y}),
        ));
        result.push(("confidence".into(), json!(confidence)));
        if (w, h) == (sw, sh) {
            info(&format!(
                "no bars detected: full {sw}x{sh} frame is already content"
            ));
        } else {
            info(&format!(
                "detected crop={w}:{h}:{x}:{y} (source {sw}x{sh}, confidence {:.0}%) -- ffmpeg-skill fit {} --rect {w}:{h}:{x}:{y}",
                confidence * 100.0,
                crate::py::shell_quote(&a.input)
            ));
        }
    }
    if a.flag("motion_centre") && !pending {
        let centre = motion_centre(&a.input, sampled, windows, duration, sw, sh);
        let n = centre.len();
        result.push(("motion_centre".into(), Value::Array(centre)));
        info(&format!("--motion-centre: {n} measured points"));
    }
    if st().json {
        emit_none(result);
    } else {
        print_json(&Value::Object(result.into_iter().collect()));
    }
}
