//! Pacing profiles: how long a pause may stay, measured from finished videos (`silence --extract-profile`)
//! or taken from a preset, and the pauses of a recording by such a profile. Times are milliseconds.

use crate::analysis::{detect_scenes, run_analysis};
use crate::decision::truthy;
use crate::probe::{Role, probe};
use crate::py::{path_name, py_str};
use crate::round_to;
use crate::runner::{make_temp_dir, remove_temp_dir, require_tool};
use crate::state::die;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const PRESETS: [&str; 3] = ["sns-short", "youtube-talk", "podcast-natural"];
const CONTRACT: &str = "pacing-profile@1";

fn preset(name: &str) -> Value {
    let (target, most, before, after, head, tail, flag) = match name {
        "sns-short" => (90, 180, 30, 60, 40, 70, 500),
        "podcast-natural" => (500, 950, 200, 300, 160, 350, 1600),
        _ => (240, 400, 80, 160, 60, 160, 900),
    };
    json!({
        "contract": CONTRACT,
        "silence_detection": {"noise_floor_db": -60, "noise_floor_offset_db": 12,
            "analysis_bandpass_hz": [120, 3800], "min_silence_detect_ms": 50},
        "pacing": {"max_keep_silence_ms": most, "target_keep_silence_ms": target,
            "pad_before_speech_ms": before, "pad_after_speech_ms": after, "trim_leading_max_ms": head,
            "trim_trailing_max_ms": tail, "flag_long_pause_above_ms": flag},
        "cut_rules": {"min_clip_frames": 2, "min_removed_frames": 2, "merge_gap_below_ms": 30,
            "frame_snap_mode": "inclusive_speech"},
        "audio_seam": {"seam_mode": "zero_cross_shift", "micro_fade_ms": 3, "zero_cross_search_ms": 3,
            "max_boundary_sample_delta": 0.08},
        "loudness": {"target_lufs": null, "true_peak_db": null, "lra_max": null},
        "video_rhythm": {"median_shot_ms": null, "min_shot_ms": null},
        "probe_meta": {"origin": name, "analysis_count": 0, "sample_names": [], "bgm_suspected": false,
            "confidence": "preset", "reasons": [], "warnings": []},
    })
}

/// A number, and one that can be counted with.
pub fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

/// What counts as a pause.
#[derive(Clone)]
pub struct Detection {
    floor: f64,
    offset: f64,
    band: (String, String),
    least: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Seam {
    Plain,
    Fade,
    Shift,
}

/// A profile as an edit reads it.
pub struct Profile {
    pub detection: Detection,
    pub max_keep: f64,
    pub target_keep: f64,
    pub pad_before: f64,
    pub pad_after: f64,
    pub trim_leading: f64,
    pub trim_trailing: f64,
    pub flag_above: f64,
    pub min_clip_frames: i64,
    pub min_removed_frames: i64,
    pub merge_below: f64,
    pub seam: Seam,
    pub fade_ms: f64,
    pub search_ms: f64,
    pub max_delta: f64,
}

/// Every group and field there has to be, of the kind it has in a preset.
fn check_shape(data: &Value) {
    let template = preset("youtube-talk");
    for (group, fields) in template.as_object().unwrap() {
        let Some(fields) = fields.as_object() else {
            continue;
        };
        if !data[group].is_object() {
            die(format!("missing profile group: {group}"));
        }
        for (field, usual) in fields {
            let Some(value) = data[group].get(field) else {
                if group == "probe_meta" && matches!(field.as_str(), "origin" | "warnings") {
                    continue;
                }
                die(format!("missing {group}.{field}"))
            };
            let below = number(value).is_some_and(|n| n < 0.0) && field != "noise_floor_db";
            if usual.is_number() && (number(value).is_none() || below) {
                die(format!("invalid {group}.{field}"));
            }
            if usual.is_null() && !value.is_null() && number(value).is_none() {
                die(format!("invalid measurement: {field}"));
            }
        }
    }
}

fn check_meta(meta: &Value) {
    let texts = |v: &Value| {
        let all = |a: &Vec<Value>| a.iter().all(Value::is_string);
        v.as_array().is_some_and(all)
    };
    let count = meta["analysis_count"].as_i64();
    let named = meta["sample_names"].as_array().map(|a| a.len() as i64);
    let sound = count.is_some_and(|c| c >= 0)
        && count == named
        && meta["bgm_suspected"].is_boolean()
        && meta["confidence"].is_string()
        && texts(&meta["sample_names"])
        && texts(&meta["reasons"])
        && (meta["origin"].is_null() || meta["origin"].is_string())
        && (meta.get("warnings").is_none() || texts(&meta["warnings"]));
    if !sound {
        die("invalid probe metadata");
    }
}

/// `--profile`: a preset's name, or a file.
pub fn read_profile(name: &str) -> Profile {
    let data = match PRESETS.contains(&name) {
        true => preset(name),
        false => crate::pyjson::read_json_said(name)
            .unwrap_or_else(|why| die(format!("--profile {name} {why}"))),
    };
    if data["contract"] != CONTRACT {
        die(format!("expected {CONTRACT}"));
    }
    check_shape(&data);
    check_meta(&data["probe_meta"]);
    profile_of(&data).unwrap_or_else(|| die("invalid timing, band, frame or seam policy"))
}

fn detection_of(d: &Value) -> Option<Detection> {
    let band = d["analysis_bandpass_hz"].as_array()?;
    let [low, high] = &band[..] else { return None };
    let (lo, hi) = (number(low)?, number(high)?);
    let own = Detection {
        floor: number(&d["noise_floor_db"])?,
        offset: number(&d["noise_floor_offset_db"])?,
        band: (py_str(low), py_str(high)),
        least: number(&d["min_silence_detect_ms"])?,
    };
    let sound = 0.0 < lo
        && lo < hi
        && hi < 4000.0
        && own.least >= 10.0
        && (-120.0..=0.0).contains(&own.floor)
        && (0.0..=60.0).contains(&own.offset);
    sound.then_some(own)
}

fn profile_of(data: &Value) -> Option<Profile> {
    let (timing, rules, seam) = (&data["pacing"], &data["cut_rules"], &data["audio_seam"]);
    let ms = |k: &str| number(&timing[k]);
    let own = Profile {
        detection: detection_of(&data["silence_detection"])?,
        max_keep: ms("max_keep_silence_ms")?,
        target_keep: ms("target_keep_silence_ms")?,
        pad_before: ms("pad_before_speech_ms")?,
        pad_after: ms("pad_after_speech_ms")?,
        trim_leading: ms("trim_leading_max_ms")?,
        trim_trailing: ms("trim_trailing_max_ms")?,
        flag_above: ms("flag_long_pause_above_ms")?,
        min_clip_frames: rules["min_clip_frames"].as_i64()?,
        min_removed_frames: rules["min_removed_frames"].as_i64()?,
        merge_below: number(&rules["merge_gap_below_ms"])?,
        seam: match seam["seam_mode"].as_str()? {
            "none" => Seam::Plain,
            "micro_fade" => Seam::Fade,
            "zero_cross_shift" => Seam::Shift,
            _ => return None,
        },
        fade_ms: number(&seam["micro_fade_ms"])?,
        search_ms: number(&seam["zero_cross_search_ms"])?,
        max_delta: number(&seam["max_boundary_sample_delta"])?,
    };
    let sound = own.fade_ms.max(own.search_ms) <= 50.0
        && own.max_delta <= 2.0
        && rules["frame_snap_mode"] == "inclusive_speech"
        && own.min_clip_frames >= 1
        && own.min_removed_frames >= 1
        && own.target_keep <= own.max_keep;
    sound.then_some(own)
}

// ---- the sound --------------------------------------------------------------------------------

/// The sound of a file decoded into one of the run's own, read back a stretch at a time.
pub struct Pcm {
    folder: String,
    file: RefCell<File>,
    /// Bytes of a sample.
    width: usize,
    pub samples: usize,
}

impl Pcm {
    /// The first sound of `path` through `filters`, as 16-bit samples or as 32-bit ones.
    pub fn decode(path: &str, filters: &str, wide: bool) -> Pcm {
        let folder = make_temp_dir("pacing-pcm-");
        let raw = crate::os::path_join(&folder, "samples.raw");
        let mut cmd = vec![require_tool("ffmpeg")];
        let more = ["-v", "error", "-nostdin", "-i", path, "-map", "0:a:0"];
        cmd.extend(more.map(String::from));
        if !filters.is_empty() {
            cmd.extend(["-af".into(), filters.into()]);
        }
        let format = if wide { "s32le" } else { "s16le" };
        cmd.extend(["-f".into(), format.into(), raw.clone()]);
        run_analysis(cmd, true, false);
        let width = if wide { 4 } else { 2 };
        let opened = File::open(&raw).and_then(|f| Ok((f.metadata()?.len(), f)));
        let Some((bytes, file)) = opened.ok().filter(|(n, _)| *n >= width as u64) else {
            die("audio decoded to zero samples")
        };
        Pcm {
            folder,
            file: RefCell::new(file),
            width,
            samples: bytes as usize / width,
        }
    }

    fn bytes(&self, first: usize, end: usize) -> Vec<u8> {
        let end = end.min(self.samples);
        let first = first.min(end);
        let mut raw = vec![0u8; (end - first) * self.width];
        let mut file = self.file.borrow_mut();
        let read = file
            .seek(SeekFrom::Start((first * self.width) as u64))
            .and_then(|_| file.read_exact(&mut raw));
        if let Err(e) = read {
            crate::runner::no_room(&e);
        }
        raw
    }

    /// The samples from `first` up to `end`, those of the channels in turn.
    pub fn read(&self, first: usize, end: usize) -> Vec<i32> {
        let raw = self.bytes(first, end);
        match self.width {
            4 => raw
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| i32::from_le_bytes(*b))
                .collect(),
            _ => raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b).into())
                .collect(),
        }
    }

    pub fn digest(&self) -> String {
        let mut sum = crate::sha256::Sha256::default();
        for first in (0..self.samples).step_by(1 << 20) {
            sum.update(&self.bytes(first, first + (1 << 20)));
        }
        sum.hex()
    }
}

impl Drop for Pcm {
    fn drop(&mut self) {
        remove_temp_dir(&self.folder);
    }
}

/// How loud each 10 ms of the voice's band is, in dB of full scale (the loudest channel), and the length.
pub fn envelope(path: &str, d: &Detection, alignment: &str) -> (Vec<f64>, f64) {
    let meta = probe(path, Role::Input);
    if !truthy(&meta["audio"]) {
        die("a pacing measurement requires audio");
    }
    let channels = meta["audio"]["channels"].as_i64().unwrap_or(1).max(1) as usize;
    let band = format!(
        "highpass=f={},lowpass=f={},aresample=8000",
        d.band.0, d.band.1
    );
    let filters = match alignment.is_empty() {
        true => band,
        false => format!("{alignment},{band}"),
    };
    let pcm = Pcm::decode(path, &filters, false);
    let step = 80 * channels;
    let mut levels = vec![];
    for first in (0..pcm.samples).step_by(step * 1000) {
        for window in pcm.read(first, first + step * 1000).chunks(step) {
            let square = |x: &i32| i64::from(*x) * i64::from(*x);
            let of = |c: usize| {
                window
                    .iter()
                    .skip(c)
                    .step_by(channels)
                    .map(square)
                    .sum::<i64>()
            };
            let loudest = (0..channels).map(of).max().unwrap_or(0) as f64;
            let power = loudest / (window.len() as f64 / channels as f64 * 1_073_741_824.0);
            levels.push(10.0 * power.max(1e-12).log10());
        }
    }
    (levels, pcm.samples as f64 / channels as f64 / 8.0)
}

/// The stretches under the threshold: every one at the start or the end, and those long enough between.
pub fn pauses(levels: &[f64], duration: f64, d: &Detection) -> Vec<(f64, f64)> {
    let threshold = (d.floor + d.offset).min(-20.0);
    let mut found = vec![];
    let mut since = None;
    for i in 0..=levels.len() {
        let at = i as f64 * 10.0;
        if levels.get(i).is_some_and(|l| *l <= threshold) {
            since = since.or(Some(at));
        } else if let Some(start) = since.take() {
            let end = at.min(duration);
            if start == 0.0 || end == duration || end - start >= d.least {
                found.push((start, end));
            }
        }
    }
    found
}

// ---- a profile from finished videos -----------------------------------------------------------

/// Whole numbers written as such: 880, not 880.0.
pub fn plain(v: Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e15) {
            Some(whole) => json!(whole as i64),
            None => Value::Number(n),
        },
        Value::Array(a) => a.into_iter().map(plain).collect(),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, plain(v))).collect()),
        other => other,
    }
}

fn sorted(values: &[f64]) -> Vec<f64> {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    v
}

fn quantile(values: &[f64], fraction: f64) -> f64 {
    let v = sorted(values);
    let at = (v.len() - 1) as f64 * fraction;
    let (low, high) = (at as usize, at.ceil() as usize);
    v[low] + (v[high] - v[low]) * (at - low as f64)
}

fn median(values: &[f64]) -> f64 {
    let v = sorted(values);
    let half = v.len() / 2;
    match v.len() % 2 {
        1 => v[half],
        _ => (v[half - 1] + v[half]) / 2.0,
    }
}

fn some(values: &[f64], f: impl Fn(&[f64]) -> f64) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    json!(f(values))
}

fn stats(values: &[f64]) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    let v = sorted(values);
    json!({"median": median(values), "p95": quantile(values, 0.95), "range": [v[0], v[v.len() - 1]]})
}

/// One finished video: what it was measured at, and why its sound may hold music.
fn sample(path: &str) -> (Map<String, Value>, Value, Vec<&'static str>) {
    let usual = preset("youtube-talk");
    let mut detection = detection_of(&usual["silence_detection"]).unwrap();
    let (levels, duration) = envelope(path, &detection, "");
    let floor = quantile(&levels, 0.1);
    detection.floor = floor;
    detection.offset = ((quantile(&levels, 0.75) - floor) / 3.0).clamp(6.0, 18.0);
    let spans = pauses(&levels, duration, &detection);
    let inside = spans.iter().filter(|(a, b)| *a > 0.0 && *b < duration);
    let inside: Vec<f64> = inside.map(|(a, b)| b - a).collect();
    let low = spans.iter().map(|(a, b)| b - a).sum::<f64>() / duration;
    let mut flags = vec![];
    if low < 0.02 {
        flags.push("below-threshold windows cover less than 2%");
    }
    if floor > -38.0 {
        flags.push("10th-percentile RMS above -38 dBFS");
    }
    let loudness = crate::tools::loudness::measure(path, -16.0, -1.0, 7.0);
    let meta = probe(path, Role::Input);
    let mut shots = vec![];
    if truthy(&meta["video"]) {
        let own = number(&meta["video"]["duration"]).filter(|d| *d != 0.0);
        let length = own.or(number(&meta["duration"])).unwrap_or(0.0);
        let mut cuts = detect_scenes(path, 10.0, 0.0, length, 3.0);
        cuts.push(length);
        let lengths = cuts.windows(2).filter(|w| w[1] > w[0]);
        shots = lengths.map(|w| (w[1] - w[0]) * 1000.0).collect();
    }
    let leading = spans
        .first()
        .filter(|(a, _)| *a == 0.0)
        .map_or(0.0, |s| s.1);
    let trailing = spans.last().filter(|(_, b)| *b == duration);
    let loud = |k: &str| {
        let said = loudness.get(k).map(py_str).unwrap_or_default();
        crate::state::parse_py_float(&said).filter(|n| n.is_finite())
    };
    let row = json!({
        "noise_floor_db": floor, "noise_floor_offset_db": detection.offset,
        "target_keep_silence_ms": some(&inside, median),
        "max_keep_silence_ms": some(&inside, |v| quantile(v, 0.95)),
        "trim_leading_max_ms": leading, "trim_trailing_max_ms": trailing.map_or(0.0, |s| duration - s.0),
        "median_shot_ms": some(&shots, median),
        "min_shot_ms": some(&shots, |v| sorted(v)[0]),
        "target_lufs": loud("input_i"), "true_peak_db": loud("input_tp"), "lra_max": loud("input_lra"),
    });
    let about = json!({"name": path_name(path), "measurements": row, "interior_pauses": stats(&inside),
        "below_threshold_fraction": low, "bgm_reasons": flags});
    (row.as_object().cloned().unwrap_or_default(), about, flags)
}

/// `--extract-profile`: a profile with the pauses, loudness and shots of these videos.
pub fn extract(paths: &[String]) -> Value {
    let mut profile = preset("youtube-talk");
    let (mut rows, mut samples, mut reasons) = (Map::new(), vec![], vec![]);
    for path in paths {
        let (row, about, flags) = sample(path);
        for (key, value) in row.into_iter().filter(|(_, v)| !v.is_null()) {
            let all = rows.entry(key).or_insert_with(|| json!([]));
            all.as_array_mut().unwrap().push(value);
        }
        reasons.extend(flags.iter().map(|f| format!("{}: {f}", path_name(path))));
        samples.push(about);
    }
    let measured = |key: &str| -> Option<Vec<f64>> {
        let all = rows.get(key)?.as_array()?;
        Some(all.iter().filter_map(Value::as_f64).collect())
    };
    for group in ["silence_detection", "pacing", "loudness", "video_rhythm"] {
        for (key, value) in profile[group].as_object_mut().unwrap() {
            if let Some(all) = measured(key) {
                *value = json!(round_to(median(&all), 4));
            }
        }
    }
    let pacing = &mut profile["pacing"];
    let target = number(&pacing["target_keep_silence_ms"]).unwrap_or(0.0);
    let most = number(&pacing["max_keep_silence_ms"]).unwrap_or(0.0);
    pacing["pad_before_speech_ms"] = json!(target / 3.0);
    pacing["pad_after_speech_ms"] = json!(target * 2.0 / 3.0);
    pacing["flag_long_pause_above_ms"] = json!(most.max(2.0 * target));
    let suspected = !reasons.is_empty();
    let kept = ["target_keep_silence_ms", "max_keep_silence_ms"];
    let fallback: Vec<&str> = kept
        .into_iter()
        .filter(|k| !rows.contains_key(*k))
        .collect();
    let between: Map<String, Value> = rows
        .keys()
        .map(|k| (k.clone(), stats(&measured(k).unwrap_or_default())))
        .collect();
    let warnings = match suspected {
        true => vec![
            "Possible music bed: use an isolated voice track, a preset or a reviewed threshold.",
        ],
        false => vec![],
    };
    let low = suspected || !rows.contains_key("target_keep_silence_ms");
    profile["probe_meta"] = json!({
        "origin": "references", "analysis_count": paths.len(),
        "sample_names": paths.iter().map(|p| path_name(p)).collect::<Vec<_>>(),
        "bgm_suspected": suspected, "confidence": if low { "low" } else { "measured" },
        "reasons": reasons, "warnings": warnings, "samples": samples, "between_files": between,
        "policy_fields": ["analysis_bandpass_hz", "min_silence_detect_ms", "pad_before_speech_ms",
            "pad_after_speech_ms", "flag_long_pause_above_ms", "cut_rules", "audio_seam"],
        "fallback_fields": fallback,
    });
    plain(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_is_a_profile() {
        for name in PRESETS {
            check_shape(&preset(name));
            check_meta(&preset(name)["probe_meta"]);
            assert!(profile_of(&preset(name)).is_some());
        }
    }

    #[test]
    fn a_pause_at_an_end_counts_however_short() {
        let d = detection_of(&preset("sns-short")["silence_detection"]).unwrap();
        // 20 ms of nothing, speech, 20 ms, speech, 60 ms, speech, 10 ms
        let mut levels = vec![-90.0; 2];
        for (n, level) in [
            (3, -10.0),
            (2, -90.0),
            (3, -10.0),
            (6, -90.0),
            (3, -10.0),
            (1, -90.0),
        ] {
            levels.extend(vec![level; n]);
        }
        let found = pauses(&levels, 199.0, &d);
        assert_eq!(found, [(0.0, 20.0), (100.0, 160.0), (190.0, 199.0)]);
    }

    #[test]
    fn the_middle_of_measurements() {
        assert_eq!(median(&[3.0, 1.0, 2.0, 10.0]), 2.5);
        assert_eq!(quantile(&[1.0, 2.0, 3.0, 4.0, 5.0], 0.95), 4.8);
    }
}
