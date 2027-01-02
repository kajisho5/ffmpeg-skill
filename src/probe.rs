//! probe(): one media file described the way ffmpeg-skill's _common.probe.probe() describes it --
//! the container, the picture, the sound, subtitles, chapters, tags and timecode, from one ffprobe
//! call plus the reads it adds where they apply (an HDR10 stream's first frame, a still's EXIF
//! rotation, the packet ends of NUT, FLV and MPEG-TS). The probe tool prints it; the writing tools
//! read their input with it and verify their output with it.

use crate::py::py_str;
use crate::runner::{
    basename, ext_of, missing_tool, readable, realpath, require_tool, run_quiet, which,
};
use crate::state::{DieOpts, FirstInput, die, die_with, note, refuse, st};
use serde_json::{Map, Value, json};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// a file the tool reads: recorded as an input
    Input,
    /// a file this run wrote: a read failure is an output-verification failure
    Output,
    /// an input read without recording it (role="inspect": no source-carry inventory)
    Inspect,
}

pub const STILL_EXT: [&str; 10] = [
    ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".gif", ".avif", ".heic",
];

/// The media extensions every writing tool's output is probed for (probe.MEDIA_EXT).
pub const MEDIA_EXT: [&str; 42] = [
    ".mp4", ".mov", ".mkv", ".webm", ".m4v", ".avi", ".ts", ".mts", ".m2ts", ".m2t", ".mxf",
    ".3gp", ".3g2", ".wmv", ".asf", ".mpg", ".mpeg", ".vob", ".flv", ".f4v", ".ogv", ".nut", ".dv",
    ".y4m", ".gif", ".png", ".jpg", ".jpeg", ".webp", ".wav", ".flac", ".mp3", ".m4a", ".aac",
    ".ogg", ".opus", ".aif", ".aiff", ".caf", ".mka", ".wma", "",
];

pub fn is_media_ext(path: &str) -> bool {
    let e = ext_of(path).to_lowercase();
    !e.is_empty() && MEDIA_EXT.contains(&e.as_str())
}

/// "mono, stereo": the channel layout of each of probe()'s audio_streams, in file order.
pub fn track_layouts(streams: &Value) -> String {
    let layout = |s: &Value| match (s["channel_layout"].as_str(), s["channels"].as_i64()) {
        (Some(l), _) if !l.is_empty() => l.to_string(),
        (_, Some(1)) => "mono".to_string(),
        (_, Some(n)) if n != 0 => format!("{n} channels"),
        _ => "? channels".to_string(),
    };
    let all = streams.as_array().map(Vec::as_slice).unwrap_or(&[]);
    all.iter().map(layout).collect::<Vec<_>>().join(", ")
}

/// ffprobe's words for a picture stored as two fields. "progressive", "unknown" and none at all
/// are whole frames as far as the file says.
const INTERLACED_ORDERS: [&str; 4] = ["tt", "bb", "tb", "bt"];

/// What is said of a file marked interlaced: by the tool asked about the file itself and, for every
/// other tool, by the runner when a command encodes its picture.
pub fn interlaced_advice(path: &str) -> String {
    format!(
        "{} is marked interlaced: encoded as it is, its two fields become one frame, with comb lines where something moves. Run ffmpeg-skill deinterlace on it first.",
        basename(path)
    )
}

/// Whether a probed picture is marked interlaced.
pub fn interlaced(video: &Value) -> bool {
    let order = video["field_order"].as_str();
    order.is_some_and(|f| INTERLACED_ORDERS.contains(&f))
}

/// probe(..., advise_deinterlace=True): the file is what was asked about, so it is said here.
pub fn advise_if_interlaced(path: &str, meta: &Value) {
    if interlaced(&meta["video"]) {
        let real = realpath(path);
        st().interlaced_inputs.retain(|(p, _)| *p != real);
        note(interlaced_advice(path));
    }
}

fn ffprobe(args: &[&str]) -> (bool, String, String) {
    let mut cmd = vec![require_tool("ffprobe")];
    cmd.extend(args.iter().map(|s| s.to_string()));
    let o = run_quiet(cmd);
    (o.ok(), o.stdout, o.stderr)
}

pub fn to_float(v: &Value) -> Option<f64> {
    match v {
        Value::String(s) => s.trim().parse::<f64>().ok(),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

pub fn to_int(v: &Value) -> Option<i64> {
    match v {
        Value::String(s) => s.trim().parse::<i64>().ok(),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// "30000/1001" as (num, den) in lowest terms, positive; None for 0/0, 0, a negative or junk.
pub fn fraction(v: &str) -> Option<(i64, i64)> {
    if v.is_empty() || v == "0/0" || v == "0" {
        return None;
    }
    let (n, d) = match v.split_once('/') {
        Some((n, d)) => (n.trim().parse::<i64>().ok()?, d.trim().parse::<i64>().ok()?),
        None => (v.trim().parse::<i64>().ok()?, 1),
    };
    if d == 0 {
        return None;
    }
    let g = gcd(n, d).max(1);
    let (n, d) = if d < 0 {
        (-n / g, -d / g)
    } else {
        (n / g, d / g)
    };
    (n > 0).then_some((n, d))
}

pub fn sar_string(v: Option<&str>) -> String {
    match fraction(&v.unwrap_or("").replace(':', "/")) {
        Some((n, d)) => format!("{n}:{d}"),
        None => "1:1".into(),
    }
}

pub fn aspect_string(w: Option<i64>, h: Option<i64>) -> Value {
    match (w, h) {
        (Some(w), Some(h)) if w != 0 && h != 0 => {
            let g = gcd(w, h);
            json!(format!("{}:{}", w / g, h / g))
        }
        _ => Value::Null,
    }
}

pub fn bit_depth(pix: &str) -> i64 {
    let s = pix
        .strip_suffix("le")
        .or_else(|| pix.strip_suffix("be"))
        .unwrap_or(pix);
    let digits: String = s
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    // the number that ends the name, one or two digits (rgb24's 24, yuv420p10le's 10)
    let digits = if digits.len() > 2 {
        digits[digits.len() - 2..].to_string()
    } else {
        digits
    };
    let Ok(n) = digits.parse::<i64>() else {
        return 8;
    };
    match n {
        24 | 32 => 8,
        48 | 64 => 16,
        8..=16 => n,
        _ => 8,
    }
}

/// A Matroska DURATION tag ("00:00:04.008000000") in seconds.
pub fn tag_seconds(v: &Value) -> Value {
    let Some(s) = v.as_str() else {
        return Value::Null;
    };
    if s.contains('-') {
        return Value::Null;
    }
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return Value::Null;
    }
    let (Ok(h), Ok(m), Ok(sec)) = (
        parts[0].trim().parse::<i64>(),
        parts[1].trim().parse::<i64>(),
        parts[2].trim().parse::<f64>(),
    ) else {
        return Value::Null;
    };
    let t = (h * 3600 + m * 60) as f64 + sec;
    if t.is_finite() && t >= 0.0 {
        json!(t)
    } else {
        Value::Null
    }
}

fn tag<'a>(entry: &'a Value, key: &str) -> Option<&'a Value> {
    entry["tags"]
        .as_object()?
        .iter()
        .find(|(k, _)| k.to_lowercase() == key)
        .map(|(_, v)| v)
}

fn nominal_fps(video: Option<&Value>) -> Option<i64> {
    for key in ["avg_frame_rate", "r_frame_rate"] {
        let s = video.and_then(|v| v[key].as_str()).unwrap_or("");
        let (n, d) = s.split_once('/').unwrap_or((s, ""));
        let (Ok(n), Ok(d)) = (
            n.parse::<f64>(),
            if d.is_empty() {
                Ok(1.0)
            } else {
                d.parse::<f64>()
            },
        ) else {
            continue;
        };
        if d == 0.0 {
            continue;
        }
        let rate = n / d;
        if rate > 0.0 && rate <= 240.0 {
            return Some(rate.round_ties_even() as i64);
        }
    }
    None
}

/// HH:MM:SS[:;.]FF with minutes and seconds under 60: (frames, separator).
fn timecode_parts(s: &str) -> Option<(i64, char)> {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| {
        b.get(r.clone())
            .is_some_and(|x| x.iter().all(u8::is_ascii_digit))
    };
    if !(b.len() == 11 || b.len() == 12)
        || !digits(0..2)
        || b[2] != b':'
        || !digits(3..5)
        || b[5] != b':'
        || !digits(6..8)
    {
        return None;
    }
    if b[3] > b'5' || b[6] > b'5' || !matches!(b[8], b':' | b';' | b'.') || !digits(9..b.len()) {
        return None;
    }
    Some((s[9..].parse().ok()?, b[8] as char))
}

pub fn start_timecode(streams: &[Value], fmt: &Value, video: Option<&Value>) -> Value {
    let mut candidates: Vec<(&Value, String)> = vec![];
    if let Some(v) = video {
        candidates.push((v, format!("stream:{}", v["index"])));
    }
    for s in streams {
        if s["codec_type"] == "data"
            && s["codec_tag_string"].as_str().unwrap_or("").to_lowercase() == "tmcd"
        {
            candidates.push((s, format!("stream:{}", s["index"])));
        }
    }
    candidates.push((fmt, "format".into()));
    let nominal = nominal_fps(video);
    for (entry, source) in candidates {
        if let Some(value) = tag(entry, "timecode").and_then(Value::as_str) {
            let t = value.trim();
            if let Some((frames, sep)) = timecode_parts(t)
                && !nominal.is_some_and(|n| frames >= n)
            {
                return json!({"value": t, "drop_frame": sep == ';' || sep == '.', "source": source});
            }
        }
    }
    json!({"value": null, "drop_frame": null, "source": null})
}

fn ratio(v: &Value) -> Option<f64> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let (n, d) = s.split_once('/').unwrap_or((&s, "1"));
    let (n, d) = (n.trim().parse::<f64>().ok()?, d.trim().parse::<f64>().ok()?);
    (d != 0.0 && n / d >= 0.0).then_some(n / d)
}

fn hdr10_parts(sides: &[Value]) -> Map<String, Value> {
    let mut out = Map::new();
    for sd in sides {
        let kind = sd["side_data_type"].as_str().unwrap_or("");
        if kind == "Mastering display metadata" && !out.contains_key("mastering_display") {
            let keys = [
                "red_x",
                "red_y",
                "green_x",
                "green_y",
                "blue_x",
                "blue_y",
                "white_point_x",
                "white_point_y",
                "min_luminance",
                "max_luminance",
            ];
            let vals: Vec<Option<f64>> = keys.iter().map(|k| ratio(&sd[*k])).collect();
            if vals.iter().all(Option::is_some) {
                let m: Map<String, Value> = keys
                    .iter()
                    .zip(vals)
                    .map(|(k, v)| (k.to_string(), json!(v.unwrap())))
                    .collect();
                out.insert("mastering_display".into(), Value::Object(m));
            }
        } else if kind == "Content light level metadata"
            && !out.contains_key("content_light")
            && let (Some(mc), Some(ma)) = (to_int(&sd["max_content"]), to_int(&sd["max_average"]))
        {
            out.insert(
                "content_light".into(),
                json!({"max_content": mc, "max_average": ma}),
            );
        }
    }
    out
}

fn hdr10_static(path: &str, stream: &Value) -> Value {
    let mut out = hdr10_parts(
        stream["side_data_list"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    );
    if out.len() < 2 {
        let (ok, so, _) = ffprobe(&[
            "-v",
            "error",
            "-select_streams",
            "V:0",
            "-read_intervals",
            "%+#1",
            "-show_frames",
            "-show_entries",
            "frame=side_data_list",
            "-of",
            "json",
            path,
        ]);
        let frames: Value = if ok {
            serde_json::from_str(&so).unwrap_or(json!({}))
        } else {
            json!({})
        };
        let sides = frames["frames"][0]["side_data_list"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for (k, v) in hdr10_parts(&sides) {
            out.entry(k).or_insert(v);
        }
    }
    if out.is_empty() {
        Value::Null
    } else {
        Value::Object(out)
    }
}

pub fn is_still(fmt: &Value) -> bool {
    let name = fmt["format_name"].as_str().unwrap_or("");
    name == "image2" || name.ends_with("_pipe")
}

fn still_rotation(path: &str) -> i64 {
    let (_, so, _) = ffprobe(&[
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-read_intervals",
        "%+#1",
        "-show_entries",
        "frame_side_data=rotation",
        "-of",
        "json",
        path,
    ]);
    let doc: Value = serde_json::from_str(&so).unwrap_or(json!({}));
    for sd in doc["frames"][0]["side_data_list"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        if let Some(r) = to_float(&sd["rotation"]) {
            return r.round_ties_even() as i64;
        }
    }
    0
}

/// How long a file plays. FFmpeg writes a Matroska file's length as the moment it ends, a start above 0 with it, and
/// other programs without: where that can make a difference the end is looked up.
pub fn played(meta: &Value) -> Option<f64> {
    let stated = meta["duration"].as_f64()?;
    let start = crate::decision::file_origin(meta);
    let format = meta["format"].as_str().unwrap_or("");
    if start < 0.1 || !format.split(',').any(|f| matches!(f, "matroska" | "webm")) {
        return Some(stated);
    }
    let path = meta["file"].as_str().unwrap_or("");
    let ends = packet_ends(path, &json!({"duration": stated.to_string()}));
    let last = ends.iter().map(|e| e.1).fold(f64::NEG_INFINITY, f64::max);
    let real = crate::round_to(last - start, 6);
    Some(if real > 0.0 && real < stated {
        real
    } else {
        stated
    })
}

/// Where each stream's packets end in the file's last 10 s, by stream index.
fn packet_ends(path: &str, fmt: &Value) -> Vec<(i64, f64)> {
    let start = to_float(&fmt["start_time"]).unwrap_or(0.0);
    let Some(length) = to_float(&fmt["duration"]) else {
        return vec![];
    };
    let from = format!("{:.3}%", (start + length - 10.0).max(0.0));
    let (ok, so, _) = ffprobe(&[
        "-v",
        "error",
        "-read_intervals",
        &from,
        "-show_entries",
        "packet=stream_index,pts_time,duration_time",
        "-of",
        "csv=p=0",
        path,
    ]);
    let mut ends: Vec<(i64, f64)> = vec![];
    if !ok {
        return ends;
    }
    for line in so.lines() {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 3 {
            continue;
        }
        let (Ok(index), Ok(pts)) = (f[0].parse::<i64>(), f[1].parse::<f64>()) else {
            continue;
        };
        let dur = if f[2].is_empty() || f[2] == "N/A" {
            0.0
        } else {
            match f[2].parse::<f64>() {
                Ok(d) => d,
                Err(_) => continue,
            }
        };
        let end = pts + dur;
        if !end.is_finite() {
            continue;
        }
        match ends.iter_mut().find(|(i, _)| *i == index) {
            Some(e) => e.1 = e.1.max(end),
            None => ends.push((index, end)),
        }
    }
    ends
}

fn details(pairs: &[(&str, Value)]) -> Option<Map<String, Value>> {
    Some(
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
    )
}

/// _output_failed: the written file is not usable (a 0-byte file is removed): kind output.
pub fn output_failed(path: &str, why: &str) -> ! {
    let mut why = why.to_string();
    if let Ok(m) = std::fs::metadata(path)
        && m.len() == 0
        && std::fs::remove_file(path).is_ok()
    {
        why.push_str(" (empty file removed)");
    }
    die_with(
        "output",
        format!("output verification failed: {path}: {why}"),
        DieOpts::default(),
    )
}

/// A file the user may not reach or read (refuse_denied_input).
pub fn refuse_denied_input(path: &str) {
    let denied = match std::fs::metadata(path) {
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
        Ok(m) => !m.is_dir() && !readable(path),
    };
    if denied {
        refuse(
            "input",
            "input_permission_denied",
            format!("input cannot be read: permission denied: {path}"),
            Some("the file, or a directory on the way to it, is not readable by the user this runs as: change its permissions or copy it somewhere readable".into()),
            json!({"path": path}),
        );
    }
}

/// Whether a file holds more than picture and sound: subtitles, data, attached files.
pub fn other_streams(meta: &Value) -> bool {
    !subtitles(meta).is_empty() || meta["stream_counts"]["data"].as_u64().unwrap_or(0) > 0
}

/// A file's subtitle streams, in its own order.
pub fn subtitles(meta: &Value) -> Vec<Value> {
    meta["subtitle_streams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The dry-run stand-in for a file not written yet: every measurement 0, "not measured".
fn dry_run_stub(path: &str) -> Value {
    json!({"file": path, "dry_run": true, "format": null, "duration": 0.0, "size_bytes": 0, "bitrate": null,
           "video": {"codec": null, "width": 0, "height": 0, "fps": 0.0, "pix_fmt": null, "hdr": false, "bt2020_or_hdr": false,
                     "color_transfer": null, "color_primaries": null, "rotation": 0, "variable_frame_rate_suspected": false, "field_order": null},
           "audio": {"codec": null, "channels": 0, "sample_rate": 0}, "audio_streams": [], "subtitle_streams": []})
}

/// What makes a file the one that was read before.
fn same_file(path: &str) -> Option<(String, u64, u64, i128)> {
    let m = std::fs::metadata(path).ok()?;
    let id = crate::os::file_id(path).map_or(0, |id| id.1);
    Some((realpath(path), id, m.len(), crate::os::mtime_ns(&m)))
}

/// The answer to a smaller question about a file whose whole answer is known already, so that ffprobe is not started
/// for it: `-show_entries` of streams, format and chapters, as JSON or a single column. None: ask it.
pub fn known(cmd: &[String]) -> Option<String> {
    let (mut select, mut entries, mut form, mut path) = (None, None, None, None);
    let mut words = cmd[1..].iter().map(String::as_str);
    while let Some(w) = words.next() {
        match w {
            "-v" | "-protocol_whitelist" => drop(words.next()),
            "-select_streams" => select = words.next(),
            "-show_entries" => entries = words.next(),
            "-of" | "-print_format" => form = words.next(),
            _ if w.starts_with('-') || path.is_some() => return None,
            _ => path = Some(w.strip_prefix("file:").unwrap_or(w)),
        }
    }
    let key = same_file(path?)?;
    let doc: Value = serde_json::from_str(st().probe_reads.get(&key)?).ok()?;
    let asked: Vec<(&str, Vec<&str>)> = entries?
        .split(':')
        .map(|e| e.split_once('=').map(|(s, k)| (s, k.split(',').collect())))
        .collect::<Option<_>>()?;
    let chosen = |streams: &[Value]| -> Option<Vec<Value>> {
        let Some(s) = select else {
            return Some(streams.to_vec());
        };
        let (kind, nth) = s.split_once(':').map_or((s, None), |(k, n)| (k, Some(n)));
        let kind = match kind {
            "v" => "video",
            "a" => "audio",
            "s" => "subtitle",
            _ => return None,
        };
        let of = streams.iter().filter(|s| s["codec_type"] == kind).cloned();
        Some(match nth {
            Some(n) => of.skip(n.parse().ok()?).take(1).collect(),
            None => of.collect(),
        })
    };
    let only = |v: &Value, keys: &[&str]| -> Map<String, Value> {
        let all = v.as_object().into_iter().flatten();
        let all = all.filter(|(k, _)| keys.contains(&k.as_str()));
        all.map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    let mut out = Map::new();
    for (section, keys) in &asked {
        let many = |l: Vec<Value>| -> Value { l.iter().map(|v| only(v, keys)).collect() };
        let list = |name: &str| doc[name].as_array().cloned().unwrap_or_default();
        let (name, said) = match *section {
            "stream" => ("streams", many(chosen(&list("streams"))?)),
            "chapter" => ("chapters", many(list("chapters"))),
            "format" => ("format", Value::Object(only(&doc["format"], keys))),
            _ => return None,
        };
        out.insert(name.into(), said);
    }
    match form? {
        "json" => Some(Value::Object(out).to_string()),
        "csv=p=0" => {
            let [(_, keys)] = &asked[..] else {
                return None;
            };
            let [key] = keys[..] else { return None };
            let said = out.values().next()?;
            let rows = said
                .as_array()
                .cloned()
                .unwrap_or_else(|| vec![said.clone()]);
            let plain = |v: &Value| {
                let t = v[key]
                    .as_str()
                    .map(String::from)
                    .or_else(|| Some(v[key].as_i64()?.to_string()))?;
                (!t.contains([',', '"', '\n'])).then(|| t + "\n")
            };
            rows.iter().map(plain).collect()
        }
        _ => None,
    }
}

/// ffprobe's -show_format -show_streams -show_chapters for a file, kept while the file is the same.
pub fn probe_read(path: &str) -> (i64, String, String) {
    let key = same_file(path);
    if let Some(k) = &key
        && let Some(out) = st().probe_reads.get(k).cloned()
    {
        return (0, out, String::new());
    }
    let new = st().ffmpeg_version.is_none();
    let exe = match new {
        true => which("ffprobe").unwrap_or_else(|| missing_tool("ffprobe")),
        false => require_tool("ffprobe"),
    };
    let mut cmd = vec![exe];
    cmd.extend(["-v", "error", "-print_format", "json"].map(String::from));
    if new {
        cmd.push("-show_program_version".into());
    }
    cmd.extend(["-show_format", "-show_streams", "-show_chapters", path].map(String::from));
    let mut o = run_quiet(cmd);
    if new {
        crate::runner::version_said(&o.stdout);
        require_tool("ffprobe");
        // of the file only, as it is when ffprobe was known already
        if let Some(a) = o.stdout.find("\"program_version\"")
            && let Some(b) = o.stdout[a..].find("},")
        {
            o.stdout.replace_range(a..a + b + 2, "");
        }
    }
    if let Some(k) = key
        && o.ok()
        && !o.stdout.trim().is_empty()
    {
        st().probe_reads.insert(k, o.stdout.clone());
    }
    (o.code, o.stdout, o.stderr)
}

fn refuse_not_media(path: &str, se: &str) -> ! {
    // ffprobe's own lines, without their "[demuxer @ 0x...]" prefixes, each once
    let mut lines: Vec<String> = vec![];
    for ln in se.trim().lines() {
        let mut s = ln.to_string();
        while let Some(open) = s.find('[') {
            let Some(close) = s[open..].find(']') else {
                break;
            };
            let inner = &s[open + 1..open + close];
            if !inner.contains(" @ ") {
                break;
            }
            let rest = s[open + close + 1..].trim_start().to_string();
            s = format!("{}{}", &s[..open], rest);
        }
        let s = s.trim().to_string();
        if !s.is_empty() && !lines.contains(&s) {
            lines.push(s);
        }
    }
    let detail = if lines.is_empty() {
        "ffprobe gave no reason".to_string()
    } else {
        lines.join("; ")
    };
    refuse(
        "input",
        "input_not_media",
        format!("ffprobe failed on {path}: not a media file ffprobe can read ({detail})"),
        Some("pass a video, audio or picture file; a recording or a copy that was cut short reads this way too (\"moov atom not found\") and has to be copied again from its source".into()),
        json!({"path": path}),
    )
}

/// _common.probe.probe(path, role): the description every tool reads, or the run's end.
pub fn probe(path: &str, role: Role) -> Value {
    probe_stream(path, role, 0)
}

/// probe(path, role, audio_stream=N): `audio` is the Nth audio stream (None past the last).
pub fn probe_stream(path: &str, role: Role, audio_stream: i64) -> Value {
    let p = Path::new(path);
    let dry = st().dry_run;
    if !p.exists() || (role == Role::Output && dry) {
        if role == Role::Output && !dry {
            output_failed(path, "not written");
        }
        if role != Role::Output {
            refuse_denied_input(path);
        }
        if dry {
            return dry_run_stub(path);
        }
        die(format!("input not found: {path}"));
    }
    if role != Role::Output {
        if p.is_dir() {
            refuse(
                "input",
                "input_is_directory",
                format!("input is a directory, not a file: {path}"),
                Some(
                    "pass one media file; ffmpeg-skill verify and ffmpeg-skill batch take a folder"
                        .into(),
                ),
                json!({"path": path}),
            );
        }
        if p.is_file() {
            refuse_denied_input(path);
            if p.metadata().map(|m| m.len() == 0).unwrap_or(false) {
                refuse(
                    "input",
                    "input_empty",
                    format!("input is empty (0 bytes): {path}"),
                    Some("the step that should have written it wrote nothing: record, download or render it again".into()),
                    json!({"path": path}),
                );
            }
        }
    }
    let (code, so, se) = probe_read(path);
    if code != 0 {
        if role == Role::Output {
            output_failed(path, &format!("ffprobe cannot read it:\n{}", se.trim()));
        }
        refuse_not_media(path, &se);
    }
    if role == Role::Input {
        crate::planfile::reads(path);
    }
    if so.trim().is_empty() {
        let mut msg = format!(
            "ffprobe printed no output for {path}: its JSON could not be read (a decoding or pipe failure, not a measurement)"
        );
        if !se.trim().is_empty() {
            msg.push_str(&format!("\n{}", se.trim()));
        }
        if role == Role::Output {
            output_failed(path, &msg);
        }
        die(msg);
    }
    let raw: Value = match serde_json::from_str(&so) {
        Ok(v) => v,
        Err(e) => {
            if role == Role::Output {
                output_failed(path, &format!("ffprobe printed unreadable JSON: {e}"));
            }
            die_with(
                "ffmpeg",
                format!("ffprobe printed unreadable JSON for {path}: {e}"),
                DieOpts::default(),
            )
        }
    };
    let fmt = raw["format"].clone();
    let streams: Vec<Value> = raw["streams"].as_array().cloned().unwrap_or_default();
    let attached = |s: &Value| s["disposition"]["attached_pic"].as_i64().unwrap_or(0) != 0;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && !attached(s));
    let audios: Vec<&Value> = streams
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .collect();
    let audio = usize::try_from(audio_stream)
        .ok()
        .and_then(|i| audios.get(i).copied());
    let subs: Vec<&Value> = streams
        .iter()
        .filter(|s| s["codec_type"] == "subtitle")
        .collect();
    let data = streams
        .iter()
        .filter(|s| s["codec_type"] == "data" || s["codec_type"] == "attachment")
        .count();
    // verify_output()'s rule, before a tool's own line reads the probe
    if role == Role::Output && video.is_none() && audios.is_empty() && is_media_ext(path) {
        output_failed(path, "no video or audio stream");
    }

    let mut duration = to_float(&fmt["duration"]);
    if duration.is_none() {
        duration = video.and_then(|v| to_float(&v["duration"]));
    }
    if duration.is_none() {
        duration = audio.and_then(|v| to_float(&v["duration"]));
    }
    if let Some(d) = duration
        && d != 0.0
    {
        let mut s = st();
        if s.duration_hint.is_none() {
            s.duration_hint = Some(d);
        }
    }
    let keep = ["title", "artist", "album", "comment", "date", "genre"];
    let tags: Map<String, Value> = fmt["tags"]
        .as_object()
        .map(|t| {
            t.iter()
                .filter(|(k, _)| keep.contains(&k.to_lowercase().as_str()))
                .map(|(k, v)| (k.to_lowercase(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
    let raw_chapters = raw["chapters"].as_array().cloned().unwrap_or_default();
    let chapters: Vec<Value> = raw_chapters.iter().enumerate().map(|(n, ch)| {
        json!({"index": n, "start": to_float(&ch["start_time"]), "end": to_float(&ch["end_time"]), "title": ch["tags"]["title"]})
    }).collect();
    let mut out = json!({
        "file": path,
        "format": fmt["format_name"],
        "duration": duration,
        "start_time": to_float(&fmt["start_time"]),
        "size_bytes": to_int(&fmt["size"]),
        "bitrate": to_int(&fmt["bit_rate"]),
        "video": null,
        "audio": null,
        "audio_streams": audios.iter().enumerate().map(|(n, s)| json!({
            "index": n, "codec": s["codec_name"], "channels": to_int(&s["channels"]), "channel_layout": s["channel_layout"],
            "sample_rate": to_int(&s["sample_rate"]), "language": s["tags"]["language"], "title": s["tags"]["title"]})).collect::<Vec<_>>(),
        "subtitle_streams": subs.iter().enumerate().map(|(n, s)| json!({
            "index": n, "codec": s["codec_name"], "language": s["tags"]["language"], "title": s["tags"]["title"],
            "default": s["disposition"]["default"].as_i64().unwrap_or(0) != 0})).collect::<Vec<_>>(),
        "stream_counts": {"video": streams.iter().filter(|s| s["codec_type"] == "video" && !attached(s)).count(),
            "audio": audios.len(), "subtitle": subs.len(), "data": data},
        "chapters": chapters,
        "tags": tags,
        "timecode": start_timecode(&streams, &fmt, video),
    });
    if let Some(v) = video {
        let r_rate = fraction(v["r_frame_rate"].as_str().unwrap_or(""));
        let avg_rate = fraction(v["avg_frame_rate"].as_str().unwrap_or(""));
        let fl = |f: (i64, i64)| f.0 as f64 / f.1 as f64;
        let fps = avg_rate.or(r_rate).map(fl);
        let vfr = matches!((r_rate, avg_rate), (Some(r), Some(a)) if (fl(r) - fl(a)).abs() > 0.01);
        let (w, h) = (to_int(&v["width"]), to_int(&v["height"]));
        if !(w.unwrap_or(0) != 0 && h.unwrap_or(0) != 0) && is_still(&fmt) {
            let mut msg = format!(
                "{path} is not a picture ffmpeg can decode: its image demuxer ({}) found a {} stream with no frame size",
                fmt["format_name"].as_str().unwrap_or("None"),
                v["codec_name"].as_str().unwrap_or("picture")
            );
            if !se.trim().is_empty() {
                msg.push_str(&format!("\n{}", se.trim()));
            }
            if role == Role::Output {
                output_failed(path, &msg);
            }
            refuse(
                "input",
                "still_unreadable",
                msg,
                None,
                Value::Object(
                    details(&[
                        ("path", json!(path)),
                        ("format", fmt["format_name"].clone()),
                        ("codec", v["codec_name"].clone()),
                    ])
                    .unwrap(),
                ),
            );
        }
        let mut rotation = 0i64;
        for sd in v["side_data_list"].as_array().cloned().unwrap_or_default() {
            if let Some(r) = to_float(&sd["rotation"]) {
                rotation = r.round_ties_even() as i64;
            }
        }
        if let Some(r) = v["tags"]["rotate"]
            .as_str()
            .and_then(|s| s.trim().parse::<i64>().ok())
        {
            rotation = r;
        }
        if rotation == 0 && is_still(&fmt) {
            rotation = still_rotation(path);
        }
        let pix = v["pix_fmt"].as_str().unwrap_or("");
        let trc = v["color_transfer"].as_str().unwrap_or("");
        let prim = v["color_primaries"].as_str().unwrap_or("");
        let mut hdr = trc == "smpte2084" || trc == "arib-std-b67" || prim == "bt2020";
        let mut dovi = Value::Null;
        for sd in v["side_data_list"].as_array().cloned().unwrap_or_default() {
            if sd.get("dv_profile").is_some() || sd["side_data_type"].to_string().contains("DOVI") {
                dovi = json!({"profile": sd["dv_profile"], "level": sd["dv_level"], "bl_compatibility_id": sd["dv_bl_signal_compatibility_id"]});
            }
        }
        if !dovi.is_null() {
            hdr = true;
        }
        let hdr_signal = trc == "smpte2084" || trc == "arib-std-b67" || !dovi.is_null();
        let hdr_format = if !dovi.is_null() {
            json!(match &dovi["profile"] {
                Value::Null => "Dolby Vision".to_string(),
                p => format!(
                    "Dolby Vision profile {}",
                    p.as_str().map(str::to_string).unwrap_or(p.to_string())
                ),
            })
        } else if trc == "smpte2084" {
            json!("HDR10/PQ")
        } else if trc == "arib-std-b67" {
            json!("HLG")
        } else if hdr {
            json!("BT.2020 SDR")
        } else {
            Value::Null
        };
        out["video"] = json!({
            "codec": v["codec_name"], "profile": v["profile"], "width": w, "height": h,
            "display_width": null, "display_height": null, "display_aspect": null,
            "sample_aspect_ratio": sar_string(v["sample_aspect_ratio"].as_str()),
            "fps": fps.map(|f| crate::round_to(f, 3)),
            "r_frame_rate": v["r_frame_rate"], "avg_frame_rate": v["avg_frame_rate"],
            "variable_frame_rate_suspected": vfr,
            "pix_fmt": v["pix_fmt"], "bit_depth": bit_depth(pix),
            "field_order": v["field_order"],
            "hdr": hdr_signal, "bt2020_or_hdr": hdr,
            "hdr_format": hdr_format, "dolby_vision": dovi,
            "hdr10_static": if trc == "smpte2084" { hdr10_static(path, v) } else { Value::Null },
            "color_space": v["color_space"], "color_primaries": v["color_primaries"],
            "color_transfer": v["color_transfer"], "color_range": v["color_range"],
            "rotation": rotation, "nb_frames": to_int(&v["nb_frames"]),
            "duration": to_float(&v["duration"]), "tagged_duration": tag_seconds(&v["tags"]["DURATION"]),
            "start_time": to_float(&v["start_time"]), "bitrate": to_int(&v["bit_rate"]),
        });
        // what a player shows: a phone held upright stores its picture lying down
        let (dw, dh) = crate::analysis::display_size(&out["video"]);
        if dw != 0 && dh != 0 {
            let turned = rotation.rem_euclid(180) == 90;
            let stated = v["display_aspect_ratio"].as_str().filter(|s| !s.is_empty());
            let shown = &mut out["video"];
            shown["display_width"] = json!(dw);
            shown["display_height"] = json!(dh);
            shown["display_aspect"] = match stated.and_then(|s| s.split_once(':')) {
                Some((a, b)) if turned => json!(format!("{b}:{a}")),
                Some((a, b)) => json!(format!("{a}:{b}")),
                None => aspect_string(Some(dw), Some(dh)),
            };
        }
    }
    if let Some(au) = audio {
        out["audio"] = json!({
            "codec": au["codec_name"], "channels": to_int(&au["channels"]), "channel_layout": au["channel_layout"],
            "sample_rate": to_int(&au["sample_rate"]), "bitrate": to_int(&au["bit_rate"]),
            "duration": to_float(&au["duration"]), "start_time": to_float(&au["start_time"]),
            "tagged_duration": tag_seconds(&au["tags"]["DURATION"]),
        });
    }
    if matches!(fmt["format_name"].as_str(), Some("nut" | "flv" | "mpegts")) {
        // NUT and FLV state no stream length, MPEG-TS one from a PES timestamp before the sound's end
        let ends = packet_ends(path, &fmt);
        for (key, s) in [("video", video), ("audio", audio)] {
            let start = to_float(&out[key]["start_time"]);
            if let (Some(s), Some(start)) = (s, start) {
                let idx = s["index"].as_i64().unwrap_or(-1);
                if let Some(&(_, end)) = ends.iter().find(|(i, _)| *i == idx)
                    && end > start
                {
                    out[key]["duration"] = json!(crate::round_to(end - start, 6));
                }
            }
        }
        let any_length = streams
            .iter()
            .any(|s| to_float(&s["duration"]).is_some_and(|d| d != 0.0));
        if !ends.is_empty() && !any_length {
            let last = ends.iter().map(|e| e.1).fold(f64::NEG_INFINITY, f64::max);
            out["duration"] = json!(crate::round_to(
                last - to_float(&fmt["start_time"]).unwrap_or(0.0),
                6
            ));
        }
    }
    let real = realpath(path);
    if role == Role::Input {
        let mut s = st();
        if out["video"]["codec"].is_string()
            && !STILL_EXT.contains(&ext_of(path).to_lowercase().as_str())
        {
            s.video_inputs.insert(real.clone());
        }
        if out["audio_streams"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            s.audio_inputs.insert(real.clone());
        }
        if let Some(tc) = out["timecode"]["value"].as_str()
            && !tc.is_empty()
            && s.source_timecode.is_none()
        {
            s.source_timecode = Some((tc.to_string(), duration));
        }
        if interlaced(&out["video"]) && !s.interlaced_inputs.iter().any(|(p, _)| *p == real) {
            s.interlaced_inputs
                .push((real.clone(), interlaced_advice(path)));
        }
        if s.first_input.is_none() {
            s.first_input = Some(FirstInput {
                path: path.to_string(),
                audio_tracks: out["audio_streams"].as_array().map(Vec::len).unwrap_or(0),
                hdr10_static: out["video"]["hdr10_static"].clone(),
                bit_depth: out["video"]["bit_depth"].as_i64(),
                // FFmpeg reads every GIF as if it had one
                alpha: out["video"]["codec"] != "gif"
                    && crate::alpha::in_pixels(out["video"]["pix_fmt"].as_str().unwrap_or("")),
                layouts: track_layouts(&out["audio_streams"]),
            });
        }
    }
    let lang = audio
        .and_then(|a| a["tags"]["language"].as_str())
        .filter(|l| !l.is_empty() && l.to_lowercase() != "und");
    let chapter_times: Vec<Value> = raw_chapters
        .iter()
        .map(|c| {
            json!([
                crate::round_to(to_float(&c["start_time"]).unwrap_or(0.0), 2),
                crate::round_to(to_float(&c["end_time"]).unwrap_or(0.0), 2)
            ])
        })
        .collect();
    let carry = json!({
        "subtitles": subs.len(),
        "chapters": raw_chapters.len(),
        "data": streams.iter().filter(|s| s["codec_type"] == "data" && s["codec_tag_string"] != "tmcd" && s["codec_tag_string"] != "text").count(),
        "cover_art": streams.iter().filter(|s| s["codec_type"] == "video" && attached(s)).count(),
        "attachments": streams.iter().filter(|s| s["codec_type"] == "attachment").count(),
        "video_streams": streams.iter().filter(|s| s["codec_type"] == "video" && !attached(s)).count(),
        "creation_time": if fmt["tags"].as_object().is_some_and(|t| t.keys().any(|k| k.to_lowercase() == "creation_time")) { 1 } else { 0 },
        "audio_language": if lang.is_some() { 1 } else { 0 },
        "timecode": if out["timecode"]["value"].is_string() { 1 } else { 0 },
        "timecode_value": out["timecode"]["value"],
        "audio_channels": audio.and_then(|a| to_int(&a["channels"])).unwrap_or(0),
        "has_video": video.is_some(), "has_audio": audio.is_some(),
        "duration": out["duration"],
        "chapter_times": chapter_times,
    });
    if role != Role::Inspect {
        st().carry.insert(real, carry);
    }
    crate::stage::planned_input(path, role, out)
}

/// A picture's size as a player shows it, and beside it the stored one where that is another (a turned
/// phone clip, pixels that are not square).
pub fn size_said(video: &Value) -> String {
    let side = |k: &str| py_str(&video[k]);
    let shown = format!("{}x{}", side("display_width"), side("display_height"));
    let stored = format!("{}x{}", side("width"), side("height"));
    match shown == stored || video["display_width"].is_null() {
        true => stored,
        false => format!("{shown} (stored {stored})"),
    }
}

/// Counts from the legacy and current probe formats. Absence, a malformed value
/// and conflicting measurements cannot certify stream retention.
pub fn data_count(meta: &Value) -> Option<u64> {
    let current = match meta.get("stream_counts") {
        Some(counts) => counts.as_object()?.get("data"),
        None => None,
    };
    match (meta.get("data_streams"), current) {
        (Some(a), Some(b)) if a == b => a.as_u64(),
        (Some(a), None) | (None, Some(a)) => a.as_u64(),
        _ => None,
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;

    #[test]
    fn distinguish_loss_from_an_unknown_count() {
        let before = json!({"data_streams":1});
        let after = json!({"stream_counts":{"data":0}});
        assert_eq!(data_count(&before).zip(data_count(&after)), Some((1, 0)));
        for invalid in [
            json!({}),
            json!({"data_streams":false}),
            json!({"data_streams":null}),
            json!({"data_streams":1, "stream_counts":{"data":0}}),
        ] {
            assert_eq!(data_count(&invalid), None);
        }
    }
}
