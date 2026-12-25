//! probe: a port of ffmpeg-skill's probe.py. One media file (or several) described as JSON: the
//! container, the picture, the sound, subtitles, chapters, tags and timecode, read with one
//! ffprobe call, plus the reads probe.py adds where they apply (an HDR10 stream's first frame, a
//! still's EXIF rotation, the packet ends of NUT, FLV and MPEG-TS). --field prints one value,
//! --compact one line per file, --analyze adds the picture's levels, --keyframes-near the points a
//! stream copy can start at. tests/compare.py checks it against probe.py.

use crate::args::{Opt, Ty, Val, apply_common, common_plain, opt, parse_many, refuse_unread};
use crate::cutting::keyframe_times;
use crate::decision::{time_arg, truthy};
use crate::py::g;
use crate::state::{DieOpts, die, die_with, st};
use crate::{compact, pretty, round_to};
use serde_json::{Value, json};

const TOOL: &str = "probe";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["--compact"], "compact", Ty::Flag, "", Val::Bool(false)),
        opt(&["--field"], "field", Ty::Str, "", Val::None),
        opt(&["--analyze"], "analyze", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--keyframes-near"],
            "keyframes_near",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(
            &["--keyframe-window"],
            "keyframe_window",
            Ty::Seconds,
            "--keyframes-near: seconds either side of each time to read (default 5)",
            Val::Float(5.0),
        ),
    ];
    o.extend(common_plain());
    o
}

/// One file, a pending input's stand-in said as what it is: nothing measured.
fn probe(path: &str) -> Value {
    let mut r = crate::probe::probe(path, crate::probe::Role::Input);
    crate::probe::advise_if_interlaced(path, &r);
    if r["dry_run"] == true {
        for key in [
            "duration",
            "size_bytes",
            "video",
            "audio",
            "audio_streams",
            "subtitle_streams",
        ] {
            r[key] = Value::Null;
        }
    }
    r
}

/// A document of several files, or of one: its own keys beside `status`.
fn completed(mut results: Vec<Value>) -> Value {
    let mut doc = json!({"status": "completed"});
    if results.len() != 1 {
        doc["files"] = Value::Array(results);
        return doc;
    }
    for (k, v) in results.remove(0).as_object().into_iter().flatten() {
        doc[k] = v.clone();
    }
    doc
}

fn compact_line(r: &Value) -> String {
    let file = r["file"].as_str().unwrap_or("");
    if r["dry_run"] == true {
        return format!("{file}: not measured (pending input)");
    }
    let s = crate::py::in_words;
    let mut line = match r["duration"].as_f64() {
        Some(d) => format!("{file}: {d:.3}s"),
        None => format!("{file}: ?s"),
    };
    let v = &r["video"];
    if v.is_object() {
        line += &format!(
            " | {}x{} @ {}fps {} {}",
            s(&v["display_width"]),
            s(&v["display_height"]),
            s(&v["fps"]),
            s(&v["codec"]),
            s(&v["pix_fmt"])
        );
        if v["display_width"] != v["width"] {
            line += &format!(" (stored {}x{})", s(&v["width"]), s(&v["height"]));
        }
        if v["variable_frame_rate_suspected"] == true {
            line += " (VFR?)";
        }
        if crate::probe::interlaced(v) {
            line += " (interlaced)";
        }
        if v["bt2020_or_hdr"] == true {
            line += &format!(" [{}]", s(&v["hdr_format"]));
        }
        if r["levels"]["looks_like_log"] == true {
            line += " [Log?]";
        }
    } else {
        line += " | no video";
    }
    let au = &r["audio"];
    if au.is_object() {
        line += &format!(
            " | audio {} {}ch {}Hz",
            s(&au["codec"]),
            s(&au["channels"]),
            s(&au["sample_rate"])
        );
    } else {
        line += " | no audio";
    }
    for k in r["keyframes"].as_array().into_iter().flatten() {
        let near = |side: &str| k[side].as_f64().map_or("-".into(), g);
        let within = k["keyframes"].as_array().map_or(0, Vec::len);
        line += &format!(
            " | keyframes near {}s: {}/{} ({within} within {}s)",
            g(k["at"].as_f64().unwrap_or(0.0)),
            near("before"),
            near("after"),
            g(k["window"].as_f64().unwrap_or(0.0))
        );
    }
    line
}

/// For each time from the file's start, the picture's keyframes within `window` of it and the nearest
/// on either side, on the same clock. A read that fails is an error, not an empty neighbourhood.
fn keyframes(r: &Value, times: &[f64], window: f64) -> Value {
    let path = r["file"].as_str().unwrap_or("");
    let origin = r["start_time"].as_f64().unwrap_or(0.0);
    let near = |t: &f64| {
        let t = *t;
        let read = keyframe_times(path, origin + t - window, origin + t + window, "V:0");
        let Some(read) = read else {
            die_with(
                "ffmpeg",
                format!(
                    "ffprobe could not read the keyframes of {path} around {}s",
                    g(t)
                ),
                DieOpts::default(),
            )
        };
        // the read starts at the keyframe before the window, which may lie outside it
        let mut keys: Vec<f64> = read.iter().map(|k| round_to(k - origin, 6)).collect();
        keys.retain(|k| t - window - 1e-6 <= *k && *k <= t + window + 1e-6);
        let before = keys.iter().rev().find(|k| **k <= t + 1e-6);
        let after = keys.iter().find(|k| **k >= t - 1e-6);
        json!({"at": t, "window": window, "keyframes": keys, "before": before, "after": after})
    };
    times.iter().map(near).collect()
}

/// The picture's levels; of an HDR stream they are its code values, and no word on Log.
fn levels(r: &Value) -> Value {
    let mut found = crate::levels::analyze_levels(r["file"].as_str().unwrap_or(""));
    let v = &r["video"];
    if truthy(&v["hdr"]) && found["error"].is_null() {
        let named = [&v["color_transfer"], &v["hdr_format"]];
        let name = named.into_iter().find(|n| truthy(n));
        let name = name.map_or("HDR".into(), crate::py::py_str);
        found["looks_like_log"] = Value::Null;
        found["reason"] = json!(format!(
            "not_measured: the stream is tagged HDR ({name}), and the Log guess is made for an SDR-tagged picture"
        ));
        found["note"] = json!(format!(
            "the stream is tagged HDR ({name}): these are its code values on an 8-bit scale, not display-referred SDR levels, and whether it looks like Log was not judged"
        ));
    }
    found
}

/// One field of each file, a line each: a text as itself and nothing where there is none; under --json
/// every line is JSON.
fn print_field(results: &[Value], field: &str) {
    let as_json = st().json;
    for r in results {
        let mut at = Some(r);
        for key in field.split('.') {
            at = at.and_then(|v| v.as_object()).and_then(|o| o.get(key));
        }
        match at.unwrap_or(&Value::Null) {
            Value::String(s) if !as_json => println!("{s}"),
            Value::Null if !as_json => println!(),
            other => println!("{}", compact(other)),
        }
    }
}

pub fn main() {
    let opts = options();
    let mut a = parse_many(TOOL, &opts, "inputs", &[]);
    apply_common(TOOL, &opts, &mut a);
    let near = a.str("keyframes_near");
    let asks = near.as_ref().is_some_and(|n| !n.is_empty());
    refuse_unread(
        &a,
        &opts,
        &[("keyframe_window", asks, "with --keyframes-near")],
    );
    let window = a.float("keyframe_window").unwrap_or(5.0);
    if !window.is_finite() || window <= 0.0 {
        die(format!(
            "--keyframe-window must be a positive, finite number of seconds, got {}",
            g(window)
        ));
    }
    let near: Option<Vec<String>> = near.map(|n| {
        let times = n.split(',').map(str::trim).filter(|t| !t.is_empty());
        times.map(String::from).collect()
    });
    if near.as_ref().is_some_and(Vec::is_empty) {
        die("--keyframes-near takes one or more times (e.g. 12.4,47), got none");
    }
    let mut results: Vec<Value> = a.inputs.iter().map(|p| probe(p)).collect();
    for r in results.iter_mut() {
        if let Some(near) = &near {
            let fps = r["video"]["fps"].as_f64();
            let read = |t: &String| time_arg(t, "--keyframes-near", fps);
            let times: Vec<f64> = near.iter().map(read).collect();
            if r["dry_run"] != true {
                r["keyframes"] = match truthy(&r["video"]) {
                    true => keyframes(r, &times, window),
                    false => json!([]),
                };
            }
        }
    }
    if a.flag("analyze") {
        for r in results.iter_mut().filter(|r| truthy(&r["video"])) {
            r["levels"] = levels(r);
        }
    }
    if let Some(field) = a.str("field") {
        print_field(&results, &field);
    } else if a.flag("compact") && !st().json {
        results.iter().for_each(|r| println!("{}", compact_line(r)));
    } else {
        println!("{}", pretty(&completed(results)));
    }
}
