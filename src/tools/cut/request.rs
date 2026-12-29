//! Compatibility boundary for a single video-editing frame CUT.
//! The normal CLI and the translated request share the entire cut pipeline.
use crate::args::{Parsed, Val};
use crate::state::die;
use serde_json::Value;

// A nominal average rate alone cannot exclude missing frames or irregular PTS.
// Sort into presentation order (B frames can arrive in decode order).
fn check_clock(path: &str, meta: &Value) -> Result<(), String> {
    let rate = crate::decision::frame_rate(meta);
    let mut times = crate::cutting::stream_packet_times(path, "V", "pts_time");
    if rate <= 0.0
        || times.is_empty()
        || Some(times.len() as u64) != meta["video"]["nb_frames"].as_u64()
    {
        return Err(format!(
            "{path}: cannot confirm the video frame count from timestamps"
        ));
    }
    times.sort_unstable_by(|a, b| a.unwrap_or(f64::NAN).total_cmp(&b.unwrap_or(f64::NAN)));
    for (i, t) in times.iter().enumerate() {
        if !t.is_some_and(|pts| (pts - i as f64 / rate).abs() <= 0.000501) {
            return Err(format!(
                "{path}: missing or irregular video timestamp at frame {i}"
            ));
        }
    }
    Ok(())
}

pub(super) fn ripple(a: &Parsed, meta: &Value) -> Value {
    use std::io::Read;
    let path = &a.str("ripple").unwrap();
    if meta["stream_counts"]["subtitle"] != 0 || crate::probe::data_count(meta) != Some(0) {
        die(
            "--ripple requires measured zero embedded subtitle and data streams; give external text in the job",
        );
    }
    let video = &meta["video"];
    if video["variable_frame_rate_suspected"] != false
        || video["r_frame_rate"] != video["avg_frame_rate"]
        || crate::decision::stream_starts(meta).0.abs() > 0.000001
    {
        die("--ripple needs constant-rate video starting at the source origin");
    }
    let rate = video["r_frame_rate"].as_str().unwrap_or_default();
    let frames = video["nb_frames"]
        .as_u64()
        .unwrap_or_else(|| die("--ripple needs a measured source frame count"));
    crate::bounds::refuse_input_outside(path);
    const LIMIT: u64 = 64 * 1024 * 1024;
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LIMIT) {
        die(format!(
            "--ripple: {path} must be a regular file up to 64 MiB"
        ))
    }
    let file = std::fs::File::open(path)
        .unwrap_or_else(|e| die(format!("--ripple: cannot open {path}: {e}")));
    let mut raw = String::new();
    file.take(LIMIT + 1)
        .read_to_string(&mut raw)
        .unwrap_or_else(|e| die(format!("--ripple: cannot read {path}: {e}")));
    if raw.len() as u64 > LIMIT {
        die("--ripple job exceeds 64 MiB")
    }
    crate::planfile::reads(path);
    check_clock(&a.input, meta).unwrap_or_else(|e| die(e));
    editing::ripple::plan(raw.trim_start_matches('\u{feff}'), rate, frames)
        .unwrap_or_else(|e| die(format!("--ripple {path}: {e}")))
}

pub(super) fn verify_ripple(plan: &Value, result: &Value, output: &str) -> Result<(), String> {
    let video = &result["video"];
    if video["nb_frames"] != plan["record"]["frames"]
        || video["avg_frame_rate"] != plan["rate"]
        || video["variable_frame_rate_suspected"] != false
    {
        return Err(format!(
            "ripple expected {} frames at {}, measured {} at {}",
            plan["record"]["frames"], plan["rate"], video["nb_frames"], video["avg_frame_rate"]
        ));
    }
    check_clock(output, result)
}

pub(super) fn apply(a: &mut Parsed, ripple: Option<&Value>) -> bool {
    let (flag, params) = if let Some(plan) = ripple {
        ("ripple", plan["cut_params"].to_string())
    } else if let Some(params) = a.str("cut_params") {
        ("cut_params", params)
    } else {
        return false;
    };
    let name = flag.replace('_', "-");
    if a.given.iter().filter(|&&k| k == flag).count() != 1 {
        die(format!("--{name} must be given exactly once"));
    }
    for &key in &a.given {
        if key != flag
            && !matches!(
                key,
                "output"
                    | "json"
                    | "dry_run"
                    | "overwrite"
                    | "timeout"
                    | "no_keep_hevc"
                    | "preset"
                    | "quality"
                    | "crf"
                    | "no_hw"
            )
        {
            die(format!(
                "--{name} cannot be combined with --{}",
                key.replace('_', "-")
            ));
        }
    }
    let spec = editing::cut::segments(&params).unwrap_or_else(|e| die(e));
    a.vals.insert("segments", Val::Str(spec));
    a.vals.insert("accurate", Val::Bool(true));
    a.vals.insert("no_keep_hevc", Val::Bool(true));
    true
}

pub(super) fn check_input(meta: &Value, output: &str, total: f64, segments: &[(f64, f64)]) {
    if total <= 0.0 || !crate::decision::truthy(&meta["video"]) {
        die("--cut-params requires video with a measured duration");
    }
    let counts = &meta["stream_counts"];
    if crate::cutting::is_audio_output(output)
        || counts["video"] != 1
        || !matches!(counts["audio"].as_u64(), Some(0 | 1))
    {
        die("--cut-params requires one video stream, at most one audio stream and a video output");
    }
    if segments.iter().any(|&(_, end)| end > total + 0.1) {
        die(format!("CUT end is beyond the input duration {total:.6}s"));
    }
}

pub(super) fn verify_streams(input: &Value, result: &Value) -> Result<(), String> {
    for kind in ["video", "audio", "subtitle", "data"] {
        let count = |doc: &Value| {
            if kind == "data" {
                crate::probe::data_count(doc)
            } else {
                doc["stream_counts"][kind].as_u64()
            }
        };
        match (count(input), count(result)) {
            (Some(a), Some(b)) if a == b => (),
            (Some(a), Some(b)) => {
                return Err(format!("CUT {kind} stream count changed from {a} to {b}"));
            }
            _ => return Err(format!("CUT {kind} stream count was not measured")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_lost_or_unmeasured_data() {
        let mut before = json!({"stream_counts":{"video":1,"audio":0,"subtitle":0}});
        let mut after = before.clone();
        before["data_streams"] = json!(1);
        assert!(
            verify_streams(&before, &after)
                .unwrap_err()
                .contains("not measured")
        );
        after["stream_counts"]["data"] = json!(0);
        assert!(
            verify_streams(&before, &after)
                .unwrap_err()
                .contains("from 1 to 0")
        );
        after["stream_counts"]["data"] = json!(1);
        assert!(verify_streams(&before, &after).is_ok());
    }
}
