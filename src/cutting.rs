//! What a cut is made with: where a stream copy lands (the file's
//! origin, ffmpeg's seek shift, the keyframe a `-ss` lands on), the video packets a --segments
//! copy join is planned and checked against (read in windows around the segments), the join's
//! checks (packet counts, presentation steps, each part's sound against its picture by CRC32 of
//! its audio packets), the re-cut from the source through the concat filter (join_from_source, which
//! `silence` and the clips of `--audition` use too), the VFR guard's sampled frame timing and the
//! keyframes near a time.

use crate::analysis::{PROBED_AUDIO, PROBED_VIDEO, py_strip, sound_clock};
use crate::decision::{
    aac_args, audio_codec_for, audio_codec_of, cfr_args, concat_list_line, grid_at_or_after,
    source_codec_video_args, timecode_args, truthy,
};
use crate::runner::{
    ext_of, ffmpeg_base, require_tool, run_ffmpeg, run_quiet, with_mapped_chapters,
};
use crate::shared::{Held, Shared};
use crate::state::{die_with, info, parse_py_float, st};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

/// cut.JOIN_CHUNK: the most ranges one ffmpeg call re-cuts.
pub const JOIN_CHUNK: usize = 32;
/// cut.DTS_HEURISTIC: how much earlier ffmpeg's input seek asks a non-pts demuxer for.
pub const DTS_HEURISTIC: f64 = 3.0 / 23.0;
pub const PACKET_MARGIN: f64 = 10.0;
pub const PACKET_WIDENINGS: usize = 3;
pub const DTS_MARGIN: f64 = 1e-4;
pub const JOIN_STEP_SLACK: f64 = 0.001;
pub const COPY_DRIFT_WARN: f64 = 0.25;
pub const COPY_AUDIO_SLACK: f64 = 0.05;
const AUDIO_RUN: usize = 8;
const AUDIO_SKIP: f64 = 0.25;
const AUDIO_REACH: f64 = 2.0;
const AUDIO_SEARCH: f64 = 0.5;
const AUDIO_SYNC_LIMIT: f64 = 0.005;
pub const EDIT_LIST_EXTS: [&str; 3] = [".mp4", ".mov", ".m4v"];
pub const TS_EXTS: [&str; 3] = [".ts", ".m2ts", ".mts"];

/// cut.py's module state: the outputs whose re-encode dropped a subtitle/data stream, the
/// keyframes found near a cut the tolerance re-encoded, --keep-hevc and the declick fade.
pub struct Globals {
    pub dropped: Vec<String>,
    pub nearest: Vec<f64>,
    pub keep_hevc: bool,
    pub declick: f64,
}

static G: Shared<Globals> = Shared::new(Globals {
    dropped: vec![],
    nearest: vec![],
    keep_hevc: false,
    declick: 0.02,
});

#[track_caller]
pub fn g() -> Held<'static, Globals> {
    G.hold()
}

pub use crate::os::path_join as os_path_join;

/// decision.is_audio_output(path): an audio-only container this skill writes.
pub fn is_audio_output(path: &str) -> bool {
    audio_codec_of(&ext_of(path).to_lowercase()).is_some()
}

pub fn fin(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

/// emit.own_end(stream): where one probed stream ends on the file's own timestamps.
pub fn own_end(s: &Value) -> Option<f64> {
    if let Some(d) = fin(&s["duration"])
        && d > 0.0
    {
        return Some(fin(&s["start_time"]).unwrap_or(0.0) + d);
    }
    crate::analysis::own_length(s)?;
    fin(&s["tagged_duration"])
}

/// decision.seek_margin(meta, at): how far before `at` an input seek starts.
pub fn seek_margin(meta: &Value, at: f64) -> f64 {
    crate::decision::seek_margin(meta, at)
}

/// decision.graph_with_cfr(graph, label, meta): the conform's fps filter after `label`.
pub fn graph_with_cfr(graph: String, label: &str, meta: &Value) -> (String, String) {
    let args = cfr_args(meta, None);
    if args.is_empty() {
        return (graph, label.to_string());
    }
    let rate = &args[args.iter().position(|a| a == "-r").unwrap() + 1];
    let bare = label.trim_matches(|c| c == '[' || c == ']');
    (
        format!("{graph};[{bare}]fps={rate}[{bare}cfr]"),
        format!("[{bare}cfr]"),
    )
}

/// runner.segments_map(segments) applied to `t`.
pub fn segments_map(segments: &[(f64, f64)], t: f64) -> f64 {
    let mut sum = 0.0;
    for (s, e) in segments {
        let x = t - s;
        let x = if x > 0.0 { x } else { 0.0 };
        let len = e - s;
        sum += if len < x { len } else { x };
    }
    sum
}

/// cut._fraction_rate(text)
pub fn fraction_rate(text: &str) -> Option<f64> {
    let (num, den) = match text.split_once('/') {
        Some((n, d)) => (n, d),
        None => (text, ""),
    };
    let n = parse_py_float(num)?;
    let d = if den.is_empty() {
        1.0
    } else {
        parse_py_float(den)?
    };
    if d == 0.0 {
        return None;
    }
    Some(n / d)
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn ffprobe(args: &[&str]) -> crate::runner::Output {
    let mut cmd = vec![require_tool("ffprobe")];
    cmd.extend(strs(args));
    run_quiet(cmd)
}

/// A JSON number as a float (None for anything else, as isinstance(x, (int, float)) reads it).
pub fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

static ORIGINS: LazyLock<Mutex<HashMap<String, f64>>> = LazyLock::new(Default::default);

/// cut.file_origin(src): the file's format start_time as ffprobe prints it (0 when unread).
pub fn file_origin(src: &str) -> f64 {
    if let Some(v) = ORIGINS.lock().unwrap().get(src) {
        return *v;
    }
    let out = ffprobe(&[
        "-v",
        "error",
        "-show_entries",
        "format=start_time",
        "-of",
        "csv=p=0",
        src,
    ]);
    let t = py_strip(&out.stdout);
    let v = if t.is_empty() {
        0.0
    } else {
        parse_py_float(t).unwrap_or(0.0)
    };
    ORIGINS.lock().unwrap().insert(src.to_string(), v);
    v
}

/// cut.video_end(src, meta): where the video ends on the cut's clock.
pub fn video_end(src: &str, meta: &Value) -> Option<f64> {
    own_end(&meta["video"]).map(|e| e - file_origin(src))
}

/// cut.source_skew(src, meta, t)
pub fn source_skew(src: &str, meta: &Value, t: f64) -> f64 {
    let (v, a) = (&meta["video"], &meta["audio"]);
    let (Some(vs), Some(as_)) = (num(&v["start_time"]), num(&a["start_time"])) else {
        return 0.0;
    };
    let origin = file_origin(src);
    (as_ - origin).max(t) - (vs - origin).max(t)
}

static SEEK_SHIFTS: LazyLock<Mutex<HashMap<String, f64>>> = LazyLock::new(Default::default);

/// cut.seek_shift(src)
pub fn seek_shift(src: &str) -> f64 {
    if let Some(v) = SEEK_SHIFTS.lock().unwrap().get(src) {
        return *v;
    }
    let out = ffprobe(&[
        "-v",
        "error",
        "-show_entries",
        "format=format_name:stream=has_b_frames",
        "-of",
        "json",
        src,
    ]);
    let doc: Value = if out.code == 0 {
        serde_json::from_str(&out.stdout).unwrap_or(Value::Null)
    } else {
        json!({})
    };
    let (name, delay) = if doc.is_object() {
        let name = crate::py::py_str(&doc["format"]["format_name"]);
        let name = if truthy(&doc["format"]["format_name"]) {
            name
        } else {
            String::new()
        };
        let delay = doc["streams"].as_array().is_some_and(|a| {
            a.iter().any(|s| {
                let h = &s["has_b_frames"];
                h.as_i64().unwrap_or(0) > 0
            })
        });
        (name, delay)
    } else {
        (String::new(), false)
    };
    let by_pts = name.split(',').any(|n| n == "mov" || n == "mxf");
    let v = if by_pts || !delay { 0.0 } else { DTS_HEURISTIC };
    SEEK_SHIFTS.lock().unwrap().insert(src.to_string(), v);
    v
}

/// (keyframe pts, its dts, the first presented pts at or after t)
pub type Landing = Option<(f64, f64, Option<f64>)>;

static LANDINGS: LazyLock<Mutex<HashMap<(String, String), Landing>>> =
    LazyLock::new(Default::default);

fn val_float(v: &Value) -> Option<f64> {
    match v {
        Value::String(s) => parse_py_float(s),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

/// cut.seek_keyframe(src, t): the keyframe a stream copy starting at `-ss t` begins from.
pub fn seek_keyframe(src: &str, t: f64) -> Landing {
    let key = (src.to_string(), format!("{:.6}", crate::round_to(t, 6)));
    if let Some(v) = LANDINGS.lock().unwrap().get(&key) {
        return *v;
    }
    let origin = file_origin(src);
    let target = origin + t - seek_shift(src);
    let window = format!("{target:.6}%{:.6}", origin + t + 1.0);
    let out = ffprobe(&[
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,dts_time,flags",
        "-of",
        "json",
        "-read_intervals",
        &window,
        src,
    ]);
    let packets: Vec<Value> = if out.code == 0 {
        serde_json::from_str::<Value>(&out.stdout)
            .ok()
            .and_then(|d| d.get("packets").and_then(|p| p.as_array().cloned()))
            .unwrap_or_default()
    } else {
        vec![]
    };
    let mut landed: Option<(f64, f64)> = None;
    let mut pts_all = vec![];
    for p in &packets {
        let Some(pts) = val_float(&p["pts_time"]).map(|x| x - origin) else {
            continue;
        };
        if landed.is_none() {
            if !crate::py::py_str(&p["flags"]).contains('K') || p.get("flags").is_none() {
                continue;
            }
            let dts_raw = p.get("dts_time").unwrap_or(&p["pts_time"]);
            landed = Some(match val_float(dts_raw) {
                Some(d) => (pts, d - origin),
                None => (pts, pts),
            });
        }
        pts_all.push(pts);
    }
    let r = landed.map(|(kp, kd)| {
        let later = pts_all
            .iter()
            .copied()
            .filter(|x| *x >= t - 1e-6)
            .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.min(x))));
        (kp, kd, later)
    });
    LANDINGS.lock().unwrap().insert(key, r);
    r
}

/// cut.copy_presentation(t, key, edit_list, fps): (start_snapped, stored_preroll_seconds).
pub fn copy_presentation(
    t: f64,
    key: Landing,
    edit_list: bool,
    fps: Option<f64>,
) -> (bool, Option<f64>) {
    let frame = match fps.filter(|f| *f != 0.0) {
        Some(f) => 1.0 / f,
        None => 0.0,
    };
    let Some((k_pts, _, first)) = key else {
        return (true, None);
    };
    let Some(first) = first else {
        return (true, None);
    };
    if edit_list && k_pts <= t + 1e-6 {
        return (false, Some(crate::round_to((first - k_pts).max(0.0), 6)));
    }
    ((k_pts - t).abs() > frame + 1e-6, None)
}

/// cut.copied_lead(meta, start, end)
pub fn copied_lead(meta: &Value, start: f64, end: f64) -> Option<f64> {
    num(&meta["audio"]["start_time"])?;
    let lead = crate::decision::stream_starts(meta).1.min(end) - start;
    let fps = meta["video"]["fps"].as_f64().filter(|f| *f != 0.0);
    let least = fps.map_or(0.001, |f| 1.0 / f);
    (lead >= least).then(|| crate::round_to(lead, 6))
}

/// cut.av_skew(out_meta, edit_list_remedy, expected)
pub fn av_skew(out_meta: &Value, remedy: bool, expected: f64) -> (Option<f64>, Option<String>) {
    let (v, a) = (&out_meta["video"], &out_meta["audio"]);
    let (Some(vs), Some(as_)) = (num(&v["start_time"]), num(&a["start_time"])) else {
        return (None, None);
    };
    let skew = crate::round_to(as_ - vs, 6);
    let fps = v["fps"].as_f64().unwrap_or(0.0);
    let limit = (if fps != 0.0 { 2.0 / fps } else { 0.0 }).max(0.1);
    if (skew - expected).abs() <= limit {
        return (Some(skew), None);
    }
    let first = if skew > 0.0 { "audio" } else { "video" };
    let other = if first == "audio" { "video" } else { "audio" };
    let mut msg = format!("the {other} starts {:.3}s before the {first}", skew.abs());
    if expected.abs() > 1e-3 {
        msg.push_str(&format!(" ({:.3}s in the source there)", expected.abs()));
    }
    msg.push_str(": a stream copy began on packets the two streams do not share; re-run with --accurate for a cut whose picture and sound start together");
    if remedy {
        msg.push_str(
            ", or without --no-edit-list to keep the lossless copy and hide the keyframe's pre-roll",
        );
    }
    (Some(skew), Some(msg))
}

// ---- the video packets a --segments copy join is planned against ----------------------------

pub type Packet = (Option<f64>, Option<f64>, bool);
pub type Window = (Option<f64>, Option<f64>);

#[derive(Clone, Default)]
pub struct Packets {
    pub list: Vec<Packet>,
    pub breaks: HashSet<usize>,
    pub spans: Vec<(Option<f64>, Option<f64>, usize, usize)>,
}

fn packet_time(v: &str) -> Option<f64> {
    parse_py_float(v)
}

/// cut.packet_windows(segments, margin, total)
pub fn packet_windows(segments: &[(f64, f64)], margin: f64, total: Option<f64>) -> Vec<Window> {
    let mut spans: Vec<(f64, f64)> = segments
        .iter()
        .map(|(s, e)| (s - margin, e + margin))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut merged: Vec<(f64, f64)> = vec![];
    for (lo, hi) in spans {
        if let Some(last) = merged.last_mut()
            && lo <= last.1
        {
            last.1 = last.1.max(hi);
            continue;
        }
        merged.push((lo, hi));
    }
    merged
        .into_iter()
        .map(|(lo, hi)| {
            (
                if lo <= 0.0 {
                    None
                } else {
                    Some(crate::round_to(lo, 6))
                },
                match total {
                    Some(t) if t != 0.0 && hi >= t => None,
                    _ => Some(crate::round_to(hi, 6)),
                },
            )
        })
        .collect()
}

type PacketKey = (String, Vec<(Option<u64>, Option<u64>)>);
static PACKETS: LazyLock<Mutex<HashMap<PacketKey, Option<Packets>>>> =
    LazyLock::new(Default::default);

/// cut._read_packets(src, windows)
pub fn read_packets(src: &str, windows: &[Window]) -> Option<Packets> {
    let key: PacketKey = (
        src.to_string(),
        windows
            .iter()
            .map(|(a, b)| (a.map(f64::to_bits), b.map(f64::to_bits)))
            .collect(),
    );
    if let Some(v) = PACKETS.lock().unwrap().get(&key) {
        return v.clone();
    }
    let origin = file_origin(src);
    let mut p = Packets::default();
    let mut last_dts: Option<f64> = None;
    for (lo, hi) in windows {
        let (first, before) = (p.list.len(), last_dts);
        let mut args = strs(&[
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "packet=pts_time,dts_time,flags",
            "-of",
            "csv=p=0",
        ]);
        if lo.is_some() || hi.is_some() {
            args.push("-read_intervals".into());
            args.push(format!(
                "{}%{}",
                lo.map(|l| format!("{:.6}", origin + l)).unwrap_or_default(),
                hi.map(|h| format!("{:.6}", origin + h)).unwrap_or_default()
            ));
        }
        args.push(src.to_string());
        let mut cmd = vec![require_tool("ffprobe")];
        cmd.extend(args);
        let out = run_quiet(cmd);
        if out.code != 0 {
            PACKETS.lock().unwrap().insert(key, None);
            return None;
        }
        for line in out.stdout.split_whitespace() {
            let fields: Vec<&str> = line.split(',').collect();
            if fields.len() < 3 {
                continue;
            }
            let pts = packet_time(fields[0]).map(|x| x - origin);
            let dts = packet_time(fields[1]).map(|x| x - origin);
            if let (Some(b), Some(d)) = (before, dts)
                && d <= b + 1e-9
            {
                continue;
            }
            p.list.push((pts, dts, fields[2].contains('K')));
            if dts.is_some() {
                last_dts = dts;
            }
        }
        if hi.is_some() && p.list.len() > first {
            p.breaks.insert(p.list.len() - 1);
        }
        p.spans.push((*lo, *hi, first, p.list.len()));
    }
    let r = if p.list.is_empty() { None } else { Some(p) };
    PACKETS.lock().unwrap().insert(key, r.clone());
    r
}

/// cut._windows_cover(packets, segments)
fn windows_cover(p: &Packets, segments: &[(f64, f64)]) -> bool {
    for (s, e) in segments {
        let (s, e) = (*s, *e);
        let Some((lo, hi, i0, i1)) = p
            .spans
            .iter()
            .find(|(lo, hi, _, _)| lo.is_none_or(|l| l <= s) && hi.is_none_or(|h| h >= e))
        else {
            return false;
        };
        let part = &p.list[*i0..*i1];
        let keys: Vec<(f64, f64)> = part
            .iter()
            .filter_map(|(a, b, k)| match (a, b, k) {
                (Some(a), Some(b), true) => Some((*a, *b)),
                _ => None,
            })
            .collect();
        let landed: Vec<&(f64, f64)> = keys.iter().filter(|k| k.1 <= s + 1e-6).collect();
        if landed.is_empty() {
            if lo.is_none() {
                continue;
            }
            return false;
        }
        let k_dts = landed.iter().map(|k| k.1).fold(f64::NEG_INFINITY, f64::max);
        let later: Vec<&(f64, f64)> = keys.iter().filter(|k| k.1 > k_dts + 1e-9).collect();
        if later.is_empty() {
            if hi.is_none() {
                continue;
            }
            return false;
        }
        let after: Vec<&&(f64, f64)> = later.iter().filter(|k| k.0 >= e - 1e-6).collect();
        if hi.is_none() {
            continue;
        }
        if after.is_empty() {
            return false;
        }
        // min(after) compares the (pts, dts) tuples
        let m = after
            .iter()
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .unwrap();
        if !after.iter().any(|k| k.1 > m.1 + 1e-9) {
            return false;
        }
    }
    true
}

/// cut.video_packets(src, segments, tolerance, total)
pub fn video_packets(
    src: &str,
    segments: Option<&[(f64, f64)]>,
    tolerance: f64,
    total: Option<f64>,
) -> Option<Packets> {
    if let Some(segs) = segments.filter(|s| !s.is_empty()) {
        let mut margin = PACKET_MARGIN.max(2.0 * tolerance);
        for _ in 0..=PACKET_WIDENINGS {
            let windows = packet_windows(segs, margin, total);
            if windows == [(None, None)] {
                break;
            }
            let packets = read_packets(src, &windows)?;
            if windows_cover(&packets, segs) {
                return Some(packets);
            }
            margin *= 4.0;
        }
    }
    read_packets(src, &[(None, None)])
}

/// cut.gop_is_open(packets, i)
pub fn gop_is_open(p: &Packets, i: usize) -> bool {
    let Some(key) = p.list[i].0 else {
        return true;
    };
    if p.breaks.contains(&i) {
        return true;
    }
    for j in i + 1..p.list.len() {
        let (pts, dts, is_key) = p.list[j];
        if is_key {
            return false;
        }
        match (pts, dts) {
            (Some(pts), Some(_)) if pts >= key - 1e-6 && !p.breaks.contains(&j) => {}
            _ => return true,
        }
    }
    false
}

/// cut.reorders(packets)
pub fn reorders(p: &Packets) -> bool {
    let mut top: Option<f64> = None;
    for (i, (pts, _, _)) in p.list.iter().enumerate() {
        if let Some(pts) = pts {
            if let Some(t) = top
                && *pts < t - 1e-6
            {
                return true;
            }
            top = Some(top.map_or(*pts, |t| t.max(*pts)));
        }
        if p.breaks.contains(&i) {
            top = None;
        }
    }
    false
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub reason: Option<&'static str>,
    pub start: f64,
    pub t: f64,
    pub start_index: Option<usize>,
    pub start_pts: Option<f64>,
    pub end_index: Option<usize>,
    pub end_pts: Option<f64>,
    pub end_bound: Option<f64>,
}

/// cut.plan_part(packets, start, end, tolerance, vend, fps, snap_end, landing)
#[allow(clippy::too_many_arguments)]
pub fn plan_part(
    p: &Packets,
    start: f64,
    end: f64,
    tolerance: f64,
    vend: Option<f64>,
    fps: Option<f64>,
    snap_end: bool,
    landing: Landing,
) -> Plan {
    let frame = fps.filter(|f| *f != 0.0).map_or(0.001, |f| 1.0 / f);
    let keys: Vec<(usize, f64, f64)> = p
        .list
        .iter()
        .enumerate()
        .filter_map(|(i, (a, b, k))| match (a, b, k) {
            (Some(a), Some(b), true) => Some((i, *a, *b)),
            _ => None,
        })
        .collect();
    let measured: Vec<(usize, f64, f64)> = match landing {
        Some(l) => keys
            .iter()
            .copied()
            .filter(|k| (k.1 - l.0).abs() < 1e-5)
            .collect(),
        None => vec![],
    };
    let mut landed: Vec<(usize, f64, f64)> = if !measured.is_empty() {
        measured[..1].to_vec()
    } else {
        keys.iter()
            .copied()
            .filter(|k| k.2 <= start + 1e-6)
            .collect()
    };
    if landed.is_empty() && !keys.is_empty() && (p.spans.is_empty() || p.spans[0].0.is_none()) {
        landed = keys[..1].to_vec();
    }
    let mut plan = Plan {
        reason: None,
        start,
        t: end - start,
        start_index: None,
        start_pts: None,
        end_index: None,
        end_pts: None,
        end_bound: Some(end),
    };
    if landed.is_empty() {
        plan.reason = Some("tolerance");
        return plan;
    }
    // max() keeps the first of equal keys
    let mut best = landed[0];
    for k in &landed[1..] {
        if k.2 > best.2 {
            best = *k;
        }
    }
    let (si, s_pts, s_dts) = best;
    plan.start_index = Some(si);
    plan.start_pts = Some(s_pts);
    let within = |off: f64| tolerance < 0.0 || off < tolerance;
    if !within((s_pts - start).abs()) {
        plan.reason = Some("tolerance");
        return plan;
    }
    if let Some(v) = vend
        && end >= v - frame / 2.0
    {
        plan.end_bound = None;
        return plan;
    }
    if !snap_end {
        return plan;
    }
    let after: Vec<(usize, f64, f64)> = keys
        .iter()
        .copied()
        .filter(|k| k.2 > s_dts + 1e-9 && k.1 >= end - 1e-6)
        .collect();
    if after.is_empty() {
        return plan;
    }
    let mut m = after[0];
    for k in &after[1..] {
        if k.1 < m.1 {
            m = *k;
        }
    }
    let (ei, e_pts, e_dts) = m;
    if !within(e_pts - end) {
        plan.reason = Some("tolerance");
        return plan;
    }
    let t = e_dts - start - DTS_MARGIN;
    if t < 0.001 {
        plan.reason = Some("tolerance");
        return plan;
    }
    plan.t = t;
    plan.end_index = Some(ei);
    plan.end_pts = Some(e_pts);
    plan.end_bound = Some(e_pts);
    plan
}

/// cut.hidden_preroll_start(packets, plans, edit_listed)
pub fn hidden_preroll_start(plans: &[Plan], edit_listed: bool) -> Option<usize> {
    if !edit_listed {
        return None;
    }
    for (i, plan) in plans.iter().enumerate() {
        if i > 0
            && plan.reason.is_none()
            && let Some(sp) = plan.start_pts
            && sp < plan.start - DTS_MARGIN
        {
            return Some(i + 1);
        }
    }
    None
}

/// cut.open_join_key(packets, plans)
pub fn open_join_key(p: &Packets, plans: &[Plan]) -> Option<f64> {
    for (i, plan) in plans.iter().enumerate() {
        if plan.reason.is_some() {
            continue;
        }
        if i > 0 && gop_is_open(p, plan.start_index.unwrap()) {
            return plan.start_pts;
        }
        if let Some(ei) = plan.end_index
            && gop_is_open(p, ei)
        {
            return plan.end_pts;
        }
    }
    None
}

/// cut.stream_packet_times(path, stream, entry, limit)
pub fn stream_packet_times(path: &str, stream: &str, entry: &str) -> Vec<Option<f64>> {
    let sel = format!("{stream}:0");
    let ent = format!("packet={entry}");
    let out = ffprobe(&[
        "-v",
        "error",
        "-select_streams",
        &sel,
        "-show_entries",
        &ent,
        "-of",
        "csv=p=0",
        path,
    ]);
    if out.code != 0 {
        return vec![];
    }
    out.stdout
        .split_whitespace()
        .map(|l| packet_time(l.split(',').next().unwrap_or("")))
        .collect()
}

/// cut.expected_packets(packets, ranges)
pub fn expected_packets(p: &Packets, ranges: &[(Option<f64>, Option<f64>)]) -> usize {
    let mut n = 0;
    for (lo, hi) in ranges {
        let lo = lo.unwrap_or(f64::NAN);
        for (pts, _, _) in &p.list {
            if let Some(pts) = pts
                && *pts >= lo - 1e-6
                && hi.is_none_or(|h| *pts < h - 1e-6)
            {
                n += 1;
            }
        }
    }
    n
}

/// cut.check_join(out_pts, counts, fps, cfr, predicted)
pub fn check_join(
    out_pts: &[Option<f64>],
    counts: &[usize],
    fps: Option<f64>,
    cfr: bool,
    predicted: &[Option<f64>],
) -> Value {
    let expected: usize = counts.iter().sum();
    let mut pts: Vec<f64> = out_pts.iter().flatten().copied().collect();
    pts.sort_by(f64::total_cmp);
    let mut ok = out_pts.len() == expected && pts.len() == out_pts.len();
    let mut max_step: Option<f64> = None;
    if let Some(fps) = fps.filter(|f| cfr && *f != 0.0) {
        let frame = 1.0 / fps;
        let gaps: Vec<f64> = pts.windows(2).map(|w| w[1] - w[0]).collect();
        if !gaps.is_empty() {
            max_step = Some(crate::round_to(
                gaps.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                6,
            ));
            let mut joins: HashMap<usize, f64> = HashMap::new();
            if ok && !predicted.is_empty() {
                let mut at = 0;
                for (j, n) in counts[..counts.len().saturating_sub(1)].iter().enumerate() {
                    at += n;
                    if 0 < at
                        && at < pts.len()
                        && j < predicted.len()
                        && let Some(pv) = predicted[j]
                    {
                        joins.insert(at - 1, pv);
                    }
                }
            }
            ok = ok
                && gaps.iter().enumerate().all(|(i, g)| match joins.get(&i) {
                    Some(want) => (g - want).abs() <= JOIN_STEP_SLACK && *g > frame / 2.0,
                    None => frame / 2.0 < *g && *g < 1.5 * frame,
                });
        }
    }
    json!({"packets": out_pts.len(), "expected_packets": expected, "max_step_seconds": max_step, "ok": ok})
}

static CRC_TABLE: LazyLock<[u32; 256]> = LazyLock::new(|| {
    let mut t = [0u32; 256];
    for (i, slot) in t.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    t
});

/// zlib.crc32(data)
fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for b in data {
        c = CRC_TABLE[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// cut._adts_payload(data)
fn adts_payload(data: &str) -> Vec<u8> {
    let mut raw: Vec<u8> = vec![];
    for line in crate::analysis::py_splitlines(py_strip(data)) {
        let rest = line.split_once(':').map(|x| x.1).unwrap_or("");
        let hex: String = py_strip(rest)
            .split("  ")
            .next()
            .unwrap_or("")
            .replace(' ', "");
        let bytes = hex.as_bytes();
        let mut i = 0;
        while i + 1 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&hex[i..i + 2], 16) {
                raw.push(b);
            }
            i += 2;
        }
    }
    if raw.len() >= 7 && raw[0] == 0xFF && (raw[1] & 0xF6) == 0xF0 {
        let skip = if raw[1] & 1 != 0 { 7 } else { 9 };
        return raw[skip.min(raw.len())..].to_vec();
    }
    raw
}

/// cut.audio_packet_hashes(path, lo, hi, stream, strip_adts)
fn audio_packet_hashes(
    path: &str,
    lo: Option<f64>,
    hi: Option<f64>,
    stream: &str,
    strip_adts: bool,
) -> Vec<(f64, String)> {
    let mut args = strs(&["-v", "error", "-select_streams", stream]);
    if strip_adts {
        args.extend(strs(&[
            "-show_entries",
            "packet=pts_time,data",
            "-show_data",
            "-of",
            "json",
        ]));
    } else {
        args.extend(strs(&[
            "-show_entries",
            "packet=pts_time,data_hash",
            "-show_data_hash",
            "CRC32",
            "-of",
            "csv=p=0",
        ]));
    }
    if lo.is_some() || hi.is_some() {
        args.push("-read_intervals".into());
        args.push(format!(
            "{}%{}",
            lo.map(|l| format!("{l:.6}")).unwrap_or_default(),
            hi.map(|h| format!("{h:.6}")).unwrap_or_default()
        ));
    }
    args.push(path.to_string());
    let mut cmd = vec![require_tool("ffprobe")];
    cmd.extend(args);
    let out = run_quiet(cmd);
    let mut res = vec![];
    if out.code != 0 {
        return res;
    }
    if strip_adts {
        let Ok(doc) = serde_json::from_str::<Value>(&out.stdout) else {
            return res;
        };
        let packets = doc["packets"].as_array().cloned().unwrap_or_default();
        for p in packets {
            if !p.is_object() {
                continue;
            }
            let Some(pts) = val_float(&p["pts_time"]) else {
                continue;
            };
            if let Some(data) = p["data"].as_str().filter(|d| !d.is_empty()) {
                res.push((pts, format!("CRC32:{:08x}", crc32(&adts_payload(data)))));
            }
        }
        return res;
    }
    for line in out.stdout.split_whitespace() {
        let fields: Vec<&str> = line.split(',').collect();
        let pts = packet_time(fields[0]);
        let crc = fields[1..].iter().find(|f| f.starts_with("CRC32:"));
        if let (Some(pts), Some(crc)) = (pts, crc) {
            res.push((pts, crc.to_string()));
        }
    }
    res
}

/// cut.copied_audio_streams(meta, joined)
pub fn copied_audio_streams(meta: &Value, joined: &str) -> Vec<String> {
    let out = ffprobe(&[
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-show_entries",
        "stream=codec_name,channels,sample_rate",
        "-of",
        "json",
        joined,
    ]);
    let fallback = vec!["a:0".to_string()];
    if out.code != 0 {
        return fallback;
    }
    let Ok(doc) = serde_json::from_str::<Value>(&out.stdout) else {
        return fallback;
    };
    let st0 = doc["streams"]
        .as_array()
        .and_then(|a| a.first().cloned())
        .unwrap_or(json!({}));
    let int_of = |v: &Value| -> Option<i64> {
        match v {
            Value::Null => Some(0),
            Value::String(s) if s.is_empty() => Some(0),
            Value::String(s) => s.trim().parse().ok(),
            Value::Number(n) => n.as_i64(),
            _ => None,
        }
    };
    let (Some(ch), Some(sr)) = (int_of(&st0["channels"]), int_of(&st0["sample_rate"])) else {
        return fallback;
    };
    let codec = st0["codec_name"].clone();
    let found: Vec<String> = meta["audio_streams"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|s| {
                    s["codec"] == codec
                        && s["channels"].as_i64().unwrap_or(0) == ch
                        && s["sample_rate"].as_i64().unwrap_or(0) == sr
                })
                .map(|s| format!("a:{}", crate::py::py_str(&s["index"])))
                .collect()
        })
        .unwrap_or_default();
    if found.is_empty() { fallback } else { found }
}

/// cut.check_join_audio(src, joined, starts, counts, out_pts, streams, strip_adts)
pub fn check_join_audio(
    src: &str,
    joined: &str,
    starts: &[f64],
    counts: &[usize],
    out_pts: &[Option<f64>],
    streams: &[String],
    strip_adts: bool,
) -> (Value, usize, bool) {
    let out_a = audio_packet_hashes(joined, None, None, "a:0", false);
    let mut vpts: Vec<f64> = out_pts.iter().flatten().copied().collect();
    vpts.sort_by(f64::total_cmp);
    if out_a.is_empty() || vpts.len() != counts.iter().sum::<usize>() {
        return (Value::Null, 0, true);
    }
    let origin = file_origin(src);
    let mut offsets: Vec<Option<f64>> = vec![];
    for stream in streams {
        offsets = vec![];
        let mut first = 0;
        for (k, n) in starts.iter().zip(counts) {
            let v_out = vpts[first];
            let nxt = if first + n < vpts.len() {
                vpts[first + n]
            } else {
                f64::INFINITY
            };
            first += n;
            let vshift = v_out - (k + origin);
            let lo = k + origin - 1.0;
            let src_a = audio_packet_hashes(
                src,
                if lo <= origin { None } else { Some(lo) },
                Some(k + origin + AUDIO_REACH + 2.0 * AUDIO_SEARCH),
                stream,
                strip_adts,
            );
            let mut by_hash: HashMap<&str, Vec<usize>> = HashMap::new();
            for (j, (_, crc)) in src_a.iter().enumerate() {
                by_hash.entry(crc.as_str()).or_default().push(j);
            }
            let mut found: Option<f64> = None;
            for (m, (p, crc)) in out_a.iter().enumerate() {
                if *p < v_out + AUDIO_SKIP {
                    continue;
                }
                if *p > v_out + AUDIO_REACH
                    || m + AUDIO_RUN > out_a.len()
                    || out_a[m + AUDIO_RUN - 1].0 >= nxt
                {
                    break;
                }
                let run_: Vec<&str> = out_a[m..m + AUDIO_RUN]
                    .iter()
                    .map(|(_, h)| h.as_str())
                    .collect();
                let hits: Vec<usize> = by_hash
                    .get(crc.as_str())
                    .map(|v| {
                        v.iter()
                            .copied()
                            .filter(|j| {
                                (src_a[*j].0 - (p - vshift)).abs() <= AUDIO_SEARCH
                                    && src_a[*j..(j + AUDIO_RUN).min(src_a.len())]
                                        .iter()
                                        .map(|(_, h)| h.as_str())
                                        .collect::<Vec<_>>()
                                        == run_
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if hits.len() == 1 {
                    found = Some((p - src_a[hits[0]].0) - vshift);
                    break;
                }
            }
            offsets.push(found.map(|f| crate::round_to(f * 1000.0, 2) + 0.0));
        }
        if offsets.iter().any(Option::is_some) {
            break;
        }
    }
    let measured: Vec<f64> = offsets.iter().flatten().copied().collect();
    let ok = measured
        .iter()
        .all(|o| o.abs() <= AUDIO_SYNC_LIMIT * 1000.0);
    (json!(offsets), measured.len(), ok)
}

// ---- the parts of a copy join, and the re-cut from the source ------------------------------

static PARTS: LazyLock<Mutex<HashMap<String, Option<Value>>>> = LazyLock::new(Default::default);

/// cut._part_probe(path)
fn part_probe(path: &str) -> Option<Value> {
    if let Some(v) = PARTS.lock().unwrap().get(path) {
        return v.clone();
    }
    let out = ffprobe(&[
        "-v",
        "error",
        "-show_data_hash",
        "sha256",
        "-show_streams",
        "-show_format",
        "-of",
        "json",
        path,
    ]);
    let doc = if out.code == 0 {
        serde_json::from_str::<Value>(&out.stdout).ok()
    } else {
        None
    };
    let doc = doc.filter(|d| d.is_object() && d["streams"].is_array());
    PARTS.lock().unwrap().insert(path.to_string(), doc.clone());
    doc
}

pub type Signature = Option<Vec<Map<String, Value>>>;

/// probe.stream_signature(doc) of one part (cut.join_signature); None when ffprobe cannot read it.
pub fn join_signature(path: &str) -> Signature {
    let doc = part_probe(path)?;
    let streams = doc["streams"].as_array()?.clone();
    let mut sig = vec![];
    for s in &streams {
        let kind = s["codec_type"].as_str();
        let mut entry = Map::new();
        entry.insert("type".into(), s["codec_type"].clone());
        entry.insert("extradata_hash".into(), s["extradata_hash"].clone());
        let fields: &[&str] = match kind {
            Some("video") => &[
                "codec_name",
                "profile",
                "pix_fmt",
                "width",
                "height",
                "r_frame_rate",
                "time_base",
                "sample_aspect_ratio",
                "color_space",
                "color_range",
                "color_transfer",
                "color_primaries",
            ],
            Some("audio") => &[
                "codec_name",
                "profile",
                "sample_rate",
                "channels",
                "time_base",
            ],
            _ => &["codec_name"],
        };
        for f in fields {
            entry.insert((*f).into(), s[*f].clone());
        }
        if kind == Some("video") {
            let rot = s["side_data_list"]
                .as_array()
                .and_then(|l| {
                    l.iter()
                        .find(|sd| sd.get("rotation").is_some())
                        .map(|sd| sd["rotation"].clone())
                })
                .unwrap_or(Value::Null);
            entry.insert("rotation".into(), rot);
        }
        sig.push(entry);
    }
    Some(sig)
}

/// probe.signatures_match(sigs, ext)
pub fn signatures_match(sigs: &[Signature], ext: &str) -> bool {
    if sigs.is_empty() || sigs.iter().any(|s| s.is_none()) {
        return false;
    }
    let first = sigs[0].as_ref().unwrap();
    for sig in &sigs[1..] {
        let sig = sig.as_ref().unwrap();
        if sig.len() != first.len() {
            return false;
        }
        for (a, b) in first.iter().zip(sig) {
            let strip = |m: &Map<String, Value>| {
                let mut m = m.clone();
                m.remove("extradata_hash");
                m
            };
            if strip(a) != strip(b) {
                return false;
            }
            let (ha, hb) = (&a["extradata_hash"], &b["extradata_hash"]);
            if truthy(ha) || truthy(hb) {
                if ha != hb {
                    return false;
                }
            } else {
                let codec = a["codec_name"].as_str().unwrap_or("");
                if !(codec.starts_with("pcm_")
                    || ["mp3", "mp2", "vp8", "vp9"].contains(&codec)
                    || TS_EXTS.contains(&ext.to_lowercase().as_str()))
                {
                    return false;
                }
            }
        }
    }
    true
}

/// cut.predicted_join_steps(parts)
pub fn predicted_join_steps(parts: &[String]) -> Vec<Option<f64>> {
    let times = |path: &str| -> Option<(f64, f64, f64, f64)> {
        let doc = part_probe(path);
        let pts: Vec<f64> = stream_packet_times(path, "v", "pts_time")
            .into_iter()
            .flatten()
            .collect();
        let fmt = doc
            .as_ref()
            .map(|d| d["format"].clone())
            .unwrap_or(json!({}));
        let c_start = val_float(&fmt["start_time"])?;
        let c_dur = val_float(&fmt["duration"])?;
        if pts.is_empty() {
            return None;
        }
        let lo = pts.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = pts.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Some((c_start, c_start + c_dur, lo, hi))
    };
    let spans: Vec<_> = parts.iter().map(|p| times(p)).collect();
    spans
        .windows(2)
        .map(|w| match (w[0], w[1]) {
            (Some(a), Some(b)) => Some((a.1 - a.3) + (b.2 - b.0)),
            _ => None,
        })
        .collect()
}

/// Pictures at `rate` from `seek` on, the first one there held back to it.
pub fn fps_from(rate: &str, seek: f64) -> String {
    format!("setpts=PTS-{seek:.6}/TB,fps={rate}:start_time=0,settb=AVTB,setpts=PTS+{seek:.6}/TB")
}

/// decision.cfr_filter(meta, seek=seek)
pub fn cfr_filter_seek(meta: &Value, seek: f64) -> String {
    let args = cfr_args(meta, None);
    if args.is_empty() {
        return String::new();
    }
    let rate = &args[args.iter().position(|a| a == "-r").unwrap() + 1];
    if seek > 0.0 {
        return fps_from(rate, seek);
    }
    format!("fps={rate}")
}

/// cut.encode_args(meta, dst, crf, preset)
pub fn encode_args(meta: &Value, dst: &str, crf: i64, preset: &str) -> Vec<String> {
    if is_audio_output(dst) || !truthy(&meta["video"]) {
        let mut a = vec!["-vn".to_string()];
        a.extend(audio_codec_for(dst, None));
        return a;
    }
    let mut a = video_encode_args(meta, crf, preset);
    a.extend(aac_args());
    a
}

/// cut.video_encode_args(meta, crf, preset)
pub fn video_encode_args(meta: &Value, crf: i64, preset: &str) -> Vec<String> {
    let keep = g().keep_hevc;
    let mut a = source_codec_video_args(meta, crf, preset, keep);
    a.extend(cfr_args(meta, None));
    a
}

struct Chunk<'a> {
    src: &'a str,
    meta: &'a Value,
    crf: i64,
    preset: &'a str,
    has_v: bool,
    vend: Option<f64>,
    hold: &'a [usize],
    total: Option<usize>,
    low: Option<i64>,
}

/// cut._join_chunk(): `segments` re-cut into one file through the concat filter; the codec
/// arguments it encoded with.
fn join_chunk(
    c: &Chunk,
    segments: &[(f64, f64)],
    dst: &str,
    intermediate: bool,
    first: usize,
) -> Vec<String> {
    let meta = c.meta;
    let has_a = truthy(&meta["audio"]);
    let has_v = c.has_v;
    let clock = !has_v && truthy(&meta["start_time"]);
    let declick = g().declick;
    let mut cmd = ffmpeg_base();
    if clock {
        cmd.push("-copyts".into());
    }
    let mut graph: Vec<String> = vec![];
    let mut pads = String::new();
    let video = &meta["video"];
    let rate_arg = if has_v {
        video["r_frame_rate"].as_str().filter(|s| !s.is_empty())
    } else {
        None
    };
    let fps = video["fps"].as_f64().unwrap_or(0.0);
    let rate = match rate_arg {
        Some(r) => fraction_rate(r).unwrap_or(fps),
        None => fps,
    };
    let v0 = if has_v && rate != 0.0 {
        video["start_time"].as_f64().unwrap_or(0.0) - file_origin(c.src)
    } else {
        0.0
    };
    let count = c.total.unwrap_or(segments.len());
    for (i, (s, e)) in segments.iter().enumerate() {
        let (s, e) = (*s, *e);
        let d = e - s;
        let m = seek_margin(meta, s);
        cmd.extend(crate::decision::seek_args(meta, s - m));
        cmd.extend([
            "-t".into(),
            format!("{:.6}", m + d + 1.0),
            "-reinit_filter".into(),
            "0".into(),
            "-i".into(),
            c.src.to_string(),
        ]);
        let (mut a, mut b, mut half) = (m, m + d, 0.0);
        if has_v && rate != 0.0 {
            a = m + (grid_at_or_after(s, v0, rate) - s);
            b = m + (grid_at_or_after(e, v0, rate) - s);
            half = 0.5 / rate;
        }
        if has_v {
            let pad = if c.hold.contains(&(first + i)) {
                format!(
                    "tpad=stop_mode=clone:stop_duration={:.6},",
                    e - c.vend.unwrap_or(0.0) + 1.0
                )
            } else {
                String::new()
            };
            // A part from before the first picture holds that picture here: left to the end of the
            // chain, the gap came back as a picture too many behind the last part.
            let lead = match rate_arg {
                Some(r) if rate != 0.0 && v0 - s > half => format!(
                    ",fps={r}:start_time=0,trim=end_frame={}",
                    ((b - a) * rate).round()
                ),
                _ => String::new(),
            };
            graph.push(format!(
                "[{i}:{PROBED_VIDEO}]{pad}trim=start={:.6}:end={:.6},setpts=PTS-{a:.6}/TB{lead}[v{i}]",
                a - half,
                b - half
            ));
            pads.push_str(&format!("[v{i}]"));
        }
        if has_a {
            let n = first + i;
            let fade = declick.min((b - a) / 2.0);
            let mut fades = String::new();
            if fade > 0.0 && n > 0 {
                fades.push_str(&format!(",afade=t=in:st=0:d={fade:.6}"));
            }
            if fade > 0.0 && (n as i64) < count as i64 - 1 {
                fades.push_str(&format!(",afade=t=out:st={:.6}:d={fade:.6}", b - a - fade));
            }
            let head = if clock {
                format!("{},", sound_clock(meta, s - m, true))
            } else {
                String::new()
            };
            graph.push(format!(
                "[{i}:{PROBED_AUDIO}]{head}atrim=start={a:.6}:end={b:.6},asetpts=PTS-{a:.6}/TB,aresample=async=1:first_pts=0{fades}[a{i}]"
            ));
            pads.push_str(&format!("[a{i}]"));
        }
    }
    let outs = format!(
        "{}{}",
        if has_v { "[v]" } else { "" },
        if has_a { "[a]" } else { "" }
    );
    graph.push(format!(
        "{pads}concat=n={}:v={}:a={}{outs}",
        segments.len(),
        i32::from(has_v),
        i32::from(has_a)
    ));
    let joined = graph.join(";");
    let (mut fc, mut vpad) = if has_v {
        let (g, l) = graph_with_cfr(joined, "[v]", meta);
        (g, Some(l))
    } else {
        (joined, None)
    };
    if let (Some(low), Some(pad)) = (c.low, &vpad) {
        fc = format!("{fc};{pad}scale=-2:{low}[vlow]");
        vpad = Some("[vlow]".into());
    }
    cmd.extend(["-filter_complex".into(), fc]);
    for pad in [vpad, has_a.then(|| "[a]".to_string())]
        .into_iter()
        .flatten()
    {
        cmd.extend(["-map".into(), pad]);
    }
    let codec = if intermediate {
        let mut a = if has_v {
            video_encode_args(meta, c.crf, c.preset)
        } else {
            vec!["-vn".into()]
        };
        a.extend(["-c:a".into(), "pcm_s24le".into()]);
        a
    } else {
        encode_args(meta, dst, c.crf, c.preset)
    };
    let rate_out: Vec<String> = match rate_arg {
        Some(r) if has_v && rate != 0.0 && !codec.iter().any(|x| x == "-r") => {
            vec!["-r".into(), r.to_string()]
        }
        _ => vec![],
    };
    if !intermediate {
        cmd = with_mapped_chapters(cmd, meta, |t| segments_map(segments, t), None);
    }
    cmd.extend(["-sn".into(), "-dn".into()]);
    cmd.extend(codec.clone());
    cmd.extend(rate_out);
    if !intermediate && has_v {
        cmd.extend(timecode_args(meta, None, None));
    }
    cmd.push(dst.to_string());
    run_ffmpeg(cmd, true);
    codec
}

/// cut.join_from_source(src, segments, dst, meta, crf, preset, tmp, low): every segment re-cut from
/// the source and encoded once; at `low` lines for a clip somebody only listens to.
#[allow(clippy::too_many_arguments)]
pub fn join_from_source(
    src: &str,
    segments: &[(f64, f64)],
    dst: &str,
    meta: &Value,
    crf: i64,
    preset: &str,
    tmp: &str,
    low: Option<i64>,
) {
    if crate::probe::other_streams(meta) {
        g().dropped.push(dst.to_string());
    }
    let has_v = truthy(&meta["video"]) && !is_audio_output(dst);
    let vend = if has_v { video_end(src, meta) } else { None };
    let n = segments.len();
    let hold: Vec<usize> = segments[..n.saturating_sub(1)]
        .iter()
        .enumerate()
        .filter(|(_, (_, e))| vend.is_some_and(|v| *e > v + 1e-6))
        .map(|(k, _)| k)
        .collect();
    let mut c = Chunk {
        src,
        meta,
        crf,
        preset,
        has_v,
        vend,
        hold: &hold,
        total: None,
        low,
    };
    if n <= JOIN_CHUNK {
        join_chunk(&c, segments, dst, false, 0);
        return;
    }
    c.total = Some(n);
    c.low = None;
    let ext = {
        let e = ext_of(dst).to_lowercase();
        if e.is_empty() { ".mp4".to_string() } else { e }
    };
    let mut tag: Vec<String> = vec![];
    let mut encode = || {
        let mut chunks: Vec<String> = vec![];
        for k in (0..n).step_by(JOIN_CHUNK) {
            let chunk = os_path_join(tmp, &format!("chunk{:03}.mkv", k / JOIN_CHUNK));
            let args = join_chunk(&c, &segments[k..(k + JOIN_CHUNK).min(n)], &chunk, true, k);
            if let Some(i) = args.iter().position(|a| a == "-tag:v") {
                tag = args[i..(i + 2).min(args.len())].to_vec();
            }
            chunks.push(chunk);
        }
        chunks
    };
    let alike = |chunks: &[String]| {
        let signed = || chunks.iter().map(|p| join_signature(p)).collect::<Vec<_>>();
        st().dry_run || signatures_match(&signed(), ".mkv")
    };
    let mut chunks = encode();
    if st().gpu.on && !alike(&chunks) {
        // the chip refused one of them, and that one was encoded on the CPU
        info(
            "the GPU refused part of this join and the chunks came out mixed; re-encoding every chunk on the CPU",
        );
        {
            let mut s = st();
            s.gpu.notes.push(
                "the --segments join fell back to the CPU for every chunk after the GPU refused one".into(),
            );
            s.gpu.on = false;
        }
        chunks = encode();
        st().gpu.on = true;
    }
    if !alike(&chunks) {
        die_with(
            "ffmpeg",
            format!(
                "the re-encoded chunks of this join came out with different stream parameters, so they cannot be joined safely; cut at most {JOIN_CHUNK} segments per run and join the results with ffmpeg-skill join"
            ),
            Default::default(),
        );
    }
    let listfile = os_path_join(tmp, "chunks.txt");
    let body: String = chunks.iter().map(|p| concat_list_line(p) + "\n").collect();
    crate::files::own_text(&listfile, body);
    let audio: Vec<String> = if !truthy(&meta["audio"]) {
        vec![]
    } else if has_v {
        aac_args()
    } else {
        audio_codec_for(dst, None)
    };
    let mut base = ffmpeg_base();
    base.extend(strs(&["-f", "concat", "-safe", "0", "-i", &listfile]));
    let mut cmd = with_mapped_chapters(base, meta, |t| segments_map(segments, t), None);
    let movie = EDIT_LIST_EXTS.contains(&ext.as_str());
    if has_v {
        cmd.extend(["-c:v".into(), "copy".into()]);
        if movie {
            cmd.extend(tag);
        }
    } else {
        cmd.push("-vn".into());
    }
    cmd.extend(audio);
    if movie && has_v {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
    if has_v {
        cmd.extend(timecode_args(meta, None, None));
    }
    cmd.push(dst.to_string());
    run_ffmpeg(cmd, true);
}

// ---- the VFR guard and the keyframes near a time -----------------------------------------------

const TIMING_WINDOWS: i64 = 5;
const TIMING_WINDOW_SECONDS: f64 = 6.0;
const TIMING_MIN_DELTAS: usize = 20;

fn fraction_of(text: &str) -> Option<f64> {
    let (n, d) = crate::probe::fraction(text)?;
    if d == 0 {
        return None;
    }
    Some(n as f64 / d as f64)
}

fn timing_window_starts(duration: f64, start: f64) -> Vec<f64> {
    let n = 1.max(TIMING_WINDOWS.min((duration / TIMING_WINDOW_SECONDS).floor() as i64));
    let span = duration - TIMING_WINDOW_SECONDS;
    (0..n)
        .map(|i| {
            crate::round_to(
                start
                    + if n > 1 {
                        span * i as f64 / (n - 1) as f64
                    } else {
                        0.0
                    },
                3,
            )
        })
        .collect()
}

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

fn classify_frame_timing(windows: &[Vec<i64>], time_base: Option<&str>) -> Value {
    let mut result = json!({"measured": "inconclusive", "windows": windows.len(), "deltas": 0});
    let tick = time_base.and_then(fraction_of);
    let Some(tick) = tick.filter(|t| *t > 0.0) else {
        return result;
    };
    let mut per_window: Vec<Vec<f64>> = vec![];
    for (i, pts) in windows.iter().enumerate() {
        let mut vals: Vec<f64> = pts.iter().map(|p| *p as f64).collect();
        vals.sort_by(f64::total_cmp);
        let deltas: Vec<f64> = vals
            .windows(2)
            .filter(|w| w[1] != w[0])
            .map(|w| (w[1] - w[0]) * tick)
            .collect();
        per_window.push(if i == 0 {
            deltas.get(1..).map(<[f64]>::to_vec).unwrap_or_default()
        } else {
            deltas
        });
    }
    let per_window: Vec<Vec<f64>> = per_window.into_iter().filter(|d| !d.is_empty()).collect();
    let total: usize = per_window.iter().map(Vec::len).sum();
    result["deltas"] = json!(total);
    if total < TIMING_MIN_DELTAS {
        return result;
    }
    let medians: Vec<f64> = per_window.iter().map(|d| median(d)).collect();
    let lo = medians.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = medians.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let tol = (0.001f64.max(tick + 1e-6)).min(lo / 2.0);
    let steady = per_window
        .iter()
        .zip(&medians)
        .all(|(d, m)| d.iter().all(|x| (x - m).abs() <= tol));
    result["measured"] = json!(if steady && hi - lo <= tol {
        "sampled_cfr"
    } else {
        "vfr"
    });
    result
}

/// probe.measure_frame_timing(path, duration, start)
pub fn measure_frame_timing(path: &str, duration: f64, start: f64) -> Value {
    let mut windows: Vec<Vec<i64>> = vec![];
    let mut time_base: Option<String> = None;
    for (i, t) in timing_window_starts(duration, start)
        .into_iter()
        .enumerate()
    {
        let iv = format!(
            "{}%{:.3}",
            if i > 0 {
                crate::py_float(t)
            } else {
                String::new()
            },
            t + TIMING_WINDOW_SECONDS
        );
        let out = ffprobe(&[
            "-v",
            "error",
            "-select_streams",
            "V:0",
            "-show_packets",
            "-show_entries",
            "packet=pts,dts,flags:stream=time_base",
            "-of",
            "json",
            "-read_intervals",
            &iv,
            path,
        ]);
        let doc: Option<Value> = if out.code == 0 {
            serde_json::from_str::<Value>(&out.stdout).ok()
        } else {
            None
        };
        let Some(doc) = doc.filter(Value::is_object) else {
            return json!({"measured": "inconclusive", "windows": windows.len(), "deltas": 0});
        };
        if time_base.is_none() {
            let tb = &doc["streams"][0]["time_base"];
            if truthy(tb) {
                time_base = Some(crate::py::py_str(tb));
            }
        }
        let tick = time_base.as_deref().and_then(fraction_of).unwrap_or(0.0);
        let packets = doc["packets"].as_array().cloned().unwrap_or_default();
        let mut floor = t - 1e-6;
        if i > 0
            && let Some(key) = packets.iter().find_map(|p| {
                (crate::py::py_str(&p["flags"]).contains('K') && p.get("flags").is_some())
                    .then(|| p["pts"].as_i64())
                    .flatten()
            })
        {
            floor = floor.max(key as f64 * tick - 1e-6);
        }
        // complete_pts(packets)
        let dts: Vec<i64> = packets.iter().filter_map(|p| p["dts"].as_i64()).collect();
        let pts: Vec<i64> = if dts.is_empty() {
            packets.iter().filter_map(|p| p["pts"].as_i64()).collect()
        } else {
            let top = *dts.iter().max().unwrap();
            packets
                .iter()
                .filter_map(|p| p["pts"].as_i64())
                .filter(|t| *t <= top)
                .collect()
        };
        windows.push(
            pts.into_iter()
                .filter(|p| *p as f64 * tick >= floor)
                .collect(),
        );
    }
    classify_frame_timing(&windows, time_base.as_deref())
}

/// probe.keyframe_times(path, lo, hi, stream): the keyframes of a stream from lo to hi on the file's
/// clock, ascending; the read starts at the keyframe at or before lo. None where ffprobe cannot say.
pub fn keyframe_times(path: &str, lo: f64, hi: f64, stream: &str) -> Option<Vec<f64>> {
    // an interval's end is not read, so it is asked a little past
    let iv = format!("{:.6}%{:.6}", lo.max(0.0), hi + 0.01);
    let out = ffprobe(&[
        "-v",
        "error",
        "-select_streams",
        stream,
        "-skip_frame",
        "nokey",
        "-read_intervals",
        &iv,
        "-show_entries",
        "frame=key_frame,pts_time",
        "-of",
        "csv=p=0",
        path,
    ]);
    if out.code != 0 {
        return None;
    }
    // the VP9 decoder skips nothing: what is no keyframe is left out here
    let read = |l: &str| parse_py_float(py_strip(l).strip_prefix("1,")?.trim_end_matches(','));
    let mut keys: Vec<f64> = out.stdout.lines().filter_map(read).collect();
    keys.retain(|k| *k <= hi + 1e-6);
    keys.sort_by(f64::total_cmp);
    keys.dedup();
    Some(keys)
}

/// probe.keyframes_near(path, t, window=5): keyframe times within 5 s of `t`, to the ms.
pub fn keyframes_near(path: &str, t: f64) -> Vec<f64> {
    let read = keyframe_times(path, t - 5.0, t + 5.0, "v:0").unwrap_or_default();
    let mut r: Vec<f64> = read.into_iter().map(|k| crate::round_to(k, 3)).collect();
    r.dedup();
    r
}
