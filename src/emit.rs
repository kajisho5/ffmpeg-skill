//! The result document a writing tool prints (ffmpeg-skill's emit.emit()): the output verified
//! (it exists, is not empty, ffprobe reads a picture or sound from it), what it is ("wrote"), the
//! commands that made it, its probe and identity, the encoder it was made with, what the source
//! carried and the output kept (source_carry), the reports every tool gets (audio tracks left out,
//! HDR10 metadata lost, bit depth reduced), and the collector. --json-brief trims it.

use crate::pretty;
use crate::probe::{MEDIA_EXT, Role, STILL_EXT, output_failed, probe, size_said, track_layouts};
use crate::py::py_float;
use crate::runner::{ext_of, file_identity, realpath};
use crate::state::{merge_collector, st, warn};
use serde_json::{Map, Value, json};
use std::path::Path;

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn media_ext(p: &str) -> bool {
    let e = ext_of(p).to_lowercase();
    MEDIA_EXT.contains(&e.as_str()) && !e.is_empty()
}

/// verify_output: the success criterion of every writing tool; the probe (empty for non-media).
pub fn verify_output(path: &str) -> Value {
    if !Path::new(path).is_file() {
        output_failed(path, "not written");
    }
    if std::fs::metadata(path)
        .map(|m| m.len() == 0)
        .unwrap_or(true)
    {
        output_failed(path, "0 bytes");
    }
    if !media_ext(path) {
        return json!({});
    }
    let meta = probe(path, Role::Output);
    if !truthy(&meta["video"]) && !truthy(&meta["audio"]) {
        output_failed(path, "no video or audio stream");
    }
    meta
}

fn note_last_warning() {
    let mut s = st();
    if let Some(m) = s
        .warnings
        .last()
        .and_then(|w| w["message"].as_str())
        .map(str::to_string)
        && !s.notes.contains(&m)
    {
        s.notes.push(m);
    }
}

/// Two or more inputs of a kind: which one the output should be compared with is the tool's own
/// choice. A tool that measures the file it wrote probed it as an input too, and that is not a
/// second source.
fn several_sources(output: &str, sets: &[&std::collections::HashSet<String>]) -> bool {
    let own = realpath(output);
    sets.iter()
        .any(|set| set.iter().filter(|p| **p != own).count() > 1)
}

/// Whether a sound track of the one source is not in the output; said where the tool has not said it.
fn lost_audio_tracks(output: &str, meta: &Value) -> bool {
    let (first, many) = {
        let s = st();
        (
            s.first_input.clone(),
            several_sources(output, &[&s.audio_inputs]),
        )
    };
    let Some(first) = first else { return false };
    if first.audio_tracks < 2 || meta.as_object().is_none_or(|m| m.is_empty()) || many {
        return false;
    }
    let kept = meta["audio_streams"].as_array().map(Vec::len).unwrap_or(0);
    if kept == 0 || kept >= first.audio_tracks {
        return false;
    }
    if st()
        .warnings
        .iter()
        .any(|w| w["code"] == "audio_tracks_dropped")
    {
        return true;
    }
    let n = first.audio_tracks;
    warn(
        &format!(
            "the source has {n} audio tracks ({}); this output kept {kept} ({}) and left {} out (the tools write one audio track: the first, or --audio-stream N where a tool takes it)",
            first.layouts,
            track_layouts(&meta["audio_streams"]),
            n - kept
        ),
        "audio_tracks_dropped",
        vec![
            ("source", json!(n)),
            ("kept", json!(kept)),
            ("dropped", json!(n - kept)),
        ],
    );
    note_last_warning();
    true
}

/// Whether the one source's HDR10 numbers are not in the output.
fn lost_hdr10_metadata(output: &str, meta: &Value) -> bool {
    let (src, many) = {
        let s = st();
        (
            s.first_input.as_ref().map(|f| f.hdr10_static.clone()),
            several_sources(output, &[&s.video_inputs]),
        )
    };
    let v = &meta["video"];
    let Some(src) = src.filter(truthy) else {
        return false;
    };
    if v["color_transfer"] != "smpte2084" || many {
        return false;
    }
    let have = &v["hdr10_static"];
    let lost: Vec<&str> = ["mastering_display", "content_light"]
        .into_iter()
        .filter(|k| truthy(&src[*k]) && !truthy(&have[*k]))
        .collect();
    if lost.is_empty() {
        return false;
    }
    let names: Vec<&str> = lost
        .iter()
        .map(|k| {
            if *k == "mastering_display" {
                "mastering display"
            } else {
                "content light level"
            }
        })
        .collect();
    warn(
        &format!(
            "the source's HDR10 {} metadata did not come through to this output (the encoder or this FFmpeg build did not write it); players may tone-map it differently",
            names.join(" and ")
        ),
        "hdr10_metadata_dropped",
        vec![("dropped", json!(lost)), ("codec", v["codec"].clone())],
    );
    note_last_warning();
    true
}

/// Whether the output holds fewer bits a sample than the one source.
fn lost_bit_depth(output: &str, meta: &Value) -> bool {
    let mut s = st();
    let many = several_sources(output, &[&s.video_inputs]);
    let src = s.first_input.as_ref().and_then(|f| f.bit_depth);
    let out = meta["video"]["bit_depth"].as_i64();
    let ext = ext_of(output).to_lowercase();
    if let (Some(src), Some(out)) = (src, out)
        && src != 0
        && out != 0
        && out < src
        && src > 8
        && media_ext(output)
        && !STILL_EXT.contains(&ext.as_str())
        && !many
    {
        s.notes.push(format!(
            "the source picture is {src}-bit and this output is {out}-bit: the encoder writes {out} bits (a ProRes master, --codec prores where the tool offers it, keeps the depth)"
        ));
        return true;
    }
    false
}

/// What could be seen through in the source is filled in the output, and nobody asked for that.
fn lost_alpha(output: &str, meta: &Value) -> bool {
    let kept = truthy(&meta["video"]) && crate::alpha::in_file(meta, output);
    let mut s = st();
    let ext = ext_of(output).to_lowercase();
    if several_sources(output, &[&s.video_inputs])
        || !media_ext(output)
        || STILL_EXT.contains(&ext.as_str())
        || !truthy(&meta["video"])
        || !s.first_input.as_ref().is_some_and(|f| f.alpha)
        || kept
        // a run that writes it as a picture of its own has not lost it
        || s.commands.iter().any(|c| c.contains("alphaextract"))
        || s.notes
            .iter()
            .any(|n| n.contains("alpha") || n.contains("transparen"))
    {
        return false;
    }
    s.notes.push(
        "the source has an alpha channel and this output has none: what was transparent in it is filled (ffmpeg-skill export --preset prores4444 keeps it)"
            .into(),
    );
    true
}

const CARRY_CONTENT: [&str; 6] = [
    "subtitles",
    "chapters",
    "cover_art",
    "audio_channels",
    "attachments",
    "video_streams",
];
const CARRY_TAGS: [&str; 4] = ["data", "creation_time", "audio_language", "timecode"];

/// What the source had besides its picture and sound: what of it is in the output, and what is not.
#[derive(Default)]
struct Carried {
    kept: Vec<Value>,
    dropped: Vec<Value>,
}

impl Carried {
    /// `reason`: `container` (this kind of file does not hold it), `encode` (the new encode has not
    /// got it), `one_track` (one picture and one sound are written), `several_sources`, `not_carried`.
    fn lost(&mut self, item: &str, reason: &str) {
        if !self.dropped.iter().any(|d| d["item"] == item) {
            self.dropped.push(json!({"item": item, "reason": reason}));
        }
    }

    fn into_value(self) -> Option<Value> {
        (!self.kept.is_empty() || !self.dropped.is_empty())
            .then(|| json!({"kept": self.kept, "dropped": self.dropped}))
    }
}

fn carry_name(i: &str) -> &'static str {
    match i {
        "subtitles" => "subtitle track",
        "chapters" => "chapters",
        "cover_art" => "cover picture",
        "audio_channels" => "audio channels",
        "attachments" => "attached files (a subtitle track's fonts)",
        _ => "video streams",
    }
}

/// The subtitle track a result with several sources lost, which source_carry does not compare:
/// looked for in `shown`, the inputs whose picture the output shows.
fn report_lost_subtitles(output: &str, meta: &Value, shown: &[String]) {
    let ext = ext_of(output).to_lowercase();
    if !truthy(&meta["video"])
        || meta["subtitle_streams"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        || !media_ext(output)
        || STILL_EXT.contains(&ext.as_str())
    {
        return;
    }
    let lost: Vec<String> = {
        let s = st();
        let mut seen: Vec<&String> = vec![];
        for p in shown {
            if !seen.contains(&p) {
                seen.push(p);
            }
        }
        seen.into_iter()
            .filter(|p| {
                s.carry
                    .get(&realpath(p))
                    .is_some_and(|c| truthy(&c["subtitles"]))
            })
            .cloned()
            .collect()
    };
    if lost.is_empty() {
        return;
    }
    warn(
        &format!(
            "the subtitle track of {} is not in this output",
            lost.join(", ")
        ),
        "source_items_dropped",
        vec![("dropped", json!(["subtitles"])), ("paths", json!(lost))],
    );
    note_last_warning();
}

/// The one source against the output. `told`: the tool says that a subtitle or data stream is not in
/// it, so that is no news.
fn source_carry(output: &str, told: bool) -> Option<Carried> {
    let (first, src, out, expected, several) = {
        let s = st();
        let first = s.first_input.clone()?;
        let own = realpath(output);
        let several = several_sources(output, &[&s.video_inputs, &s.audio_inputs]);
        (
            first.clone(),
            s.carry.get(&realpath(&first.path)).cloned(),
            s.carry.get(&own).cloned(),
            s.expected_timecode.clone(),
            several,
        )
    };
    if several {
        return None;
    }
    let ext = ext_of(output).to_lowercase();
    if !media_ext(output) || STILL_EXT.contains(&ext.as_str()) {
        return None;
    }
    let (src, out) = (src?, out?);
    if realpath(&first.path) == realpath(output) {
        return None;
    }
    let n = |v: &Value, k: &str| v[k].as_i64().unwrap_or(0);
    let mut kept: Vec<&str> = vec![];
    let mut dropped: Vec<&str> = vec![];
    for item in CARRY_CONTENT.iter().chain(CARRY_TAGS.iter()) {
        if !truthy(&src[*item]) {
            continue;
        }
        if *item == "audio_channels" && n(&src, item) <= 2 {
            continue;
        }
        if *item == "video_streams" && n(&src, item) <= 1 {
            continue;
        }
        if [
            "subtitles",
            "timecode",
            "attachments",
            "video_streams",
            "data",
        ]
        .contains(item)
            && truthy(&src["has_video"])
            && !truthy(&out["has_video"])
        {
            continue;
        }
        if ["audio_channels", "audio_language"].contains(item) && !truthy(&out["has_audio"]) {
            continue;
        }
        if *item == "timecode" {
            let want = match &expected {
                None => src["timecode_value"].as_str().map(str::to_string),
                Some(w) => Some(w.clone()),
            };
            let ok = want
                .as_ref()
                .is_some_and(|w| !w.is_empty() && out["timecode_value"].as_str() == Some(w));
            if ok {
                kept.push(item)
            } else {
                dropped.push(item)
            }
            continue;
        }
        if n(&out, item) >= n(&src, item) {
            kept.push(item)
        } else {
            dropped.push(item)
        }
    }
    if kept.is_empty() && dropped.is_empty() {
        return None;
    }
    let od = out["duration"].as_f64().unwrap_or(0.0);
    let sd = src["duration"].as_f64().unwrap_or(0.0);
    if kept.contains(&"chapters") && st().time_mapped.is_none() && (od - sd).abs() > 0.1 {
        warn(
            &format!(
                "the output is {od:.2} s against the source's {sd:.2} s, and its chapters were carried at the source's times: the tool moved the picture in time without moving them"
            ),
            "chapters_not_retimed",
            vec![
                ("source_chapters", src["chapter_times"].clone()),
                ("output_chapters", out["chapter_times"].clone()),
            ],
        );
    }
    let mut said: Vec<&str> = vec![];
    let refused = refused_by_container();
    if told || !refused.is_empty() {
        said.push("subtitles");
    }
    let loud: Vec<&str> = dropped
        .iter()
        .copied()
        .filter(|i| CARRY_CONTENT.contains(i) && !said.contains(i))
        .collect();
    if !loud.is_empty() {
        let parts: Vec<String> = loud
            .iter()
            .map(|i| {
                if *i == "audio_channels" || *i == "video_streams" {
                    format!(
                        "{} of its {} {}",
                        n(&src, i) - n(&out, i),
                        n(&src, i),
                        carry_name(i)
                    )
                } else {
                    format!("its {}", carry_name(i))
                }
            })
            .collect();
        warn(
            &format!(
                "the source carried {} that this output does not have (source_carry lists everything kept and dropped)",
                parts.join(", ")
            ),
            "source_items_dropped",
            vec![("dropped", json!(loud))],
        );
        note_last_warning();
    }
    let mut carried = Carried {
        kept: kept.into_iter().map(Value::from).collect(),
        dropped: vec![],
    };
    let mkv = [".mkv", ".mka", ".webm"].contains(&ext.as_str());
    for item in dropped {
        let reason = match item {
            "video_streams" => "one_track",
            "audio_channels" => "encode",
            "attachments" if !mkv => "container",
            _ if refused.contains(&item) => "container",
            _ => "not_carried",
        };
        carried.lost(item, reason);
    }
    Some(carried)
}

/// The items an attempt to write the file failed over, which was then made without them.
fn refused_by_container() -> Vec<&'static str> {
    let s = st();
    let mut out = vec![];
    for w in &s.fallbacks {
        if w["code"] == "non_av_streams_dropped" {
            for kind in w["dropped"].as_array().into_iter().flatten() {
                out.push(if kind == "subtitle" {
                    "subtitles"
                } else {
                    "data"
                });
            }
        }
    }
    out
}

/// (the last video encoder the commands name, or `copy`; its command line)
pub fn video_encoders(commands: &[String]) -> (Option<String>, Option<String>) {
    let (mut enc, mut line, mut copied) = (None, None, false);
    for c in commands {
        let words: Vec<&str> = c.split_whitespace().collect();
        for w in words.windows(2) {
            if ["-c:v", "-vcodec", "-codec:v"].contains(&w[0]) {
                if w[1] == "copy" {
                    copied = true;
                } else {
                    enc = Some(w[1].to_string());
                    line = Some(c.clone());
                }
            }
            if (w[0] == "-c" || w[0] == "-codec") && w[1] == "copy" {
                copied = true;
            }
        }
    }
    if enc.is_none() && copied {
        return (Some("copy".into()), None);
    }
    (enc, line)
}

fn option_value(line: &str, key: &str) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut found = None;
    for w in words.windows(2) {
        if w[0] == format!("-{key}") || w[0] == format!("-{key}:v") {
            found = Some(w[1].to_string());
            break;
        }
    }
    found
}

fn encoder_report(doc: &mut Map<String, Value>, extra: &[(String, Value)]) {
    let (commands, fast, gpu, dry) = {
        let s = st();
        (s.commands.clone(), s.fast, s.gpu.clone(), s.dry_run)
    };
    let (enc, line) = video_encoders(&commands);
    if let Some(enc) = &enc {
        doc.insert("encoder".into(), json!(enc));
        if enc != "copy" {
            let line = line.unwrap_or_default();
            let crf = option_value(&line, "crf");
            let preset = option_value(&line, "preset");
            let codec = match enc.as_str() {
                "libx264" => "h264".to_string(),
                "libx265" => "hevc".into(),
                "libsvtav1" | "libaom-av1" => "av1".into(),
                "prores_ks" => "prores".into(),
                e => e.split('_').next().unwrap_or(e).to_string(),
            };
            let crf = crf
                .filter(|c| !c.is_empty() && c.chars().all(|ch| ch.is_ascii_digit()))
                .and_then(|c| c.parse::<i64>().ok());
            doc.insert(
                "encode".into(),
                json!({"codec": codec, "crf": crf, "preset": preset, "hw": crate::gpu::family(enc).is_some(), "policy": gpu.policy()}),
            );
        }
    }
    // a rough copy is one whose encoder was hurried, not every run --fast was given to
    let hurried = doc.get("encode").and_then(|e| e["preset"].as_str());
    let hurried = hurried.is_some_and(|p| p == "veryfast" || p.parse::<u8>().is_ok());
    let rows = extra.iter().find(|(k, _)| k == "results");
    let rows = rows.and_then(|(_, all)| all.as_array());
    let in_steps = rows.is_some_and(|all| all.iter().any(|r| r["preview"] == true));
    if fast && (hurried || in_steps) {
        doc.insert("preview".into(), json!(true));
    }
    if gpu.concerned() {
        doc.insert("hw".into(), gpu.report(enc.as_deref(), dry));
    }
}

/// What the graphics chip's quality setting is worth, said with the result's notes.
fn chip_notes(doc: &mut Map<String, Value>) {
    let (commands, gpu) = {
        let s = st();
        (s.commands.clone(), s.gpu.clone())
    };
    let (enc, line) = video_encoders(&commands);
    let mut said = gpu.quality_notes(&enc.unwrap_or_default(), &line.unwrap_or_default());
    let notes = doc.get("notes").and_then(Value::as_array).cloned();
    let mut notes = notes.unwrap_or_default();
    said.retain(|n| !notes.contains(&json!(n)));
    if !said.is_empty() {
        notes.extend(said.into_iter().map(Value::String));
        doc.insert("notes".into(), Value::Array(notes));
    }
}

fn brief(doc: &Map<String, Value>, meta: &Value) -> Value {
    let mut b = Map::new();
    // the full document's first lines in its order: what the file is, then what to do next
    for k in ["status", "wrote", "hint"] {
        if let Some(v) = doc.get(k).filter(|v| truthy(v)) {
            b.insert(k.into(), v.clone());
        }
    }
    b.insert("output".into(), doc["output"].clone());
    b.insert("dry_run".into(), doc["dry_run"].clone());
    b.insert(
        "verified".into(),
        doc.get("verified").cloned().unwrap_or(json!(false)),
    );
    let mut summary = Map::new();
    if let Some(d) = meta["duration"].as_f64() {
        summary.insert("duration_s".into(), json!(crate::round_to(d, 3)));
    }
    let (v, a) = (&meta["video"], &meta["audio"]);
    for (k, val) in [
        ("width", &v["display_width"]),
        ("height", &v["display_height"]),
        ("fps", &v["fps"]),
        ("vcodec", &v["codec"]),
        ("acodec", &a["codec"]),
        ("channels", &a["channels"]),
    ] {
        if !val.is_null() {
            summary.insert(k.into(), val.clone());
        }
    }
    let mut lufs = None;
    for key in ["result", "measured"] {
        if lufs.is_none()
            && let Some(src) = doc.get(key).and_then(Value::as_object)
        {
            lufs = src.get("lufs").and_then(Value::as_f64);
        }
    }
    if let Some(steps) = doc.get("verification").and_then(Value::as_array) {
        for step in steps {
            if lufs.is_none() && step["measured"].is_object() {
                lufs = step["measured"]["lufs"].as_f64();
            }
        }
    }
    if let Some(l) = lufs.filter(|l| l.is_finite()) {
        summary.insert("lufs".into(), json!(crate::round_to(l, 2)));
    }
    if !summary.is_empty() {
        b.insert("summary".into(), Value::Object(summary));
    }
    let commands = doc.get("commands").and_then(Value::as_array);
    b.insert("command_count".into(), json!(commands.map_or(0, Vec::len)));
    for (k, val) in doc {
        if !b.contains_key(k) && !["probe", "commands", "verification"].contains(&k.as_str()) {
            b.insert(k.clone(), val.clone());
        }
    }
    let failed: Vec<Value> = doc
        .get("verification")
        .and_then(Value::as_array)
        .map(|steps| steps.iter().filter(|s| s["ok"] != true).cloned().collect())
        .unwrap_or_default();
    if !failed.is_empty() {
        b.insert("verification".into(), Value::Array(failed));
    }
    Value::Object(b)
}

fn shown(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n
            .as_i64()
            .map(|i| i.to_string())
            .unwrap_or_else(|| py_float(n.as_f64().unwrap_or(0.0))),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => other.to_string(),
    }
}

/// emit.UNVERIFIED: what a tool's own checks cannot see in what it wrote (a result's `unverified`).
const UNVERIFIED: [(&str, &[&str]); 15] = [
    ("cut", &["picture_content"]),
    ("join", &["picture_content", "transition_look"]),
    ("fit", &["subject_framing"]),
    ("crop", &["subject_framing"]),
    ("caption", &["rendered_placement", "legibility"]),
    ("overlay", &["rendered_placement"]),
    ("graphics", &["rendered_placement"]),
    ("color", &["grade_look"]),
    ("export", &["picture_content"]),
    ("render", &["picture_content", "rendered_placement"]),
    ("silence", &["removed_span_content"]),
    ("audio", &["mix_balance"]),
    ("loudness", &["perceived_loudness"]),
    ("sync", &["lip_sync"]),
    ("multicam", &["lip_sync", "shot_choice"]),
];

/// The inputs whose picture the output shows: a tool's `picture_from`, else the first input.
fn picture_from(extra: &mut Vec<(String, Value)>) -> Vec<String> {
    let named = extra
        .iter()
        .position(|(k, _)| k == "picture_from")
        .map(|i| extra.remove(i).1);
    match named.as_ref().and_then(Value::as_array) {
        Some(a) if !a.is_empty() => a
            .iter()
            .filter_map(|p| p.as_str().map(str::to_string))
            .collect(),
        _ => st()
            .first_input
            .as_ref()
            .map(|f| vec![f.path.clone()])
            .unwrap_or_default(),
    }
}

/// What a tool says of the streams it left out: whether there were any, and export's list of them.
fn told_losses(extra: &mut Vec<(String, Value)>) -> (bool, Option<Value>) {
    let mut take = |key: &str| {
        let i = extra.iter().position(|(k, _)| k == key)?;
        Some(extra.remove(i).1)
    };
    let told = take("dropped_non_av_streams").is_some_and(|v| truthy(&v));
    (told, take("non_av_streams"))
}

/// What the source had and the written file has not, said for every tool. `told`: the tool left a subtitle
/// or data stream out; `streams`: export's list of them.
fn report_losses(
    compared: &str,
    found: &Value,
    (told, streams): (bool, Option<Value>),
    shown: &[String],
) -> Option<Value> {
    let tracks = lost_audio_tracks(compared, found);
    let hdr10 = lost_hdr10_metadata(compared, found);
    let depth = lost_bit_depth(compared, found);
    let clear = lost_alpha(compared, found);
    let one = source_carry(compared, told);
    if one.is_none() && !told && streams.is_none() {
        report_lost_subtitles(compared, found, shown);
    }
    let several = one.is_none();
    let mut carried = one.unwrap_or_default();
    if tracks {
        carried.lost("audio_tracks", "one_track");
    }
    if hdr10 {
        carried.lost("hdr10_metadata", "encode");
    }
    if depth {
        carried.lost("bit_depth", "encode");
    }
    if clear {
        carried.lost("alpha", "encode");
    }
    let gone = streams.map(|s| s["dropped"].clone());
    for d in gone.iter().filter_map(Value::as_array).flatten() {
        let item = if d["type"] == "subtitle" {
            "subtitles"
        } else {
            "data"
        };
        carried.lost(item, "container");
        let row = carried.dropped.iter_mut().find(|r| r["item"] == item)?;
        row["reason"] = json!("container");
        let mut stream = d.clone();
        if let Some(o) = stream.as_object_mut() {
            o.shift_remove("type");
            o.shift_remove("reason");
        }
        match row["streams"].as_array_mut() {
            Some(list) => list.push(stream),
            None => row["streams"] = json!([stream]),
        }
    }
    if told && several {
        let s = st();
        let sources = s.video_inputs.iter().chain(&s.audio_inputs);
        let own = realpath(compared);
        let had: Vec<&Value> = sources
            .filter(|p| **p != own)
            .filter_map(|p| s.carry.get(p))
            .collect();
        for item in ["subtitles", "data"] {
            if had.iter().any(|c| truthy(&c[item])) {
                carried.lost(item, "several_sources");
            }
        }
    }
    carried.into_value()
}

/// emit(output, **extra): the result on stdout, the document under --json. Keys of `extra` emit()
/// reads itself as Python's does: `expected_duration` (the "ASKED" miss in `wrote`), `hint`
/// (first), `verification` (the tool's own steps), `expect_streams` (the stream inventory and the
/// decode of every kept stream).
pub fn emit(output: &str, mut extra: Vec<(String, Value)>) {
    let dry = st().dry_run;
    let mut meta = json!({});
    let seen_in = picture_from(&mut extra);
    let told = told_losses(&mut extra);
    if !dry {
        meta = verify_output(output);
        if let Some(carry) = report_losses(output, &meta, told, &seen_in) {
            extra.push(("source_carry".into(), carry));
        }
    }
    let (as_json, brief_mode, commands) = {
        let s = st();
        (s.json, s.json_brief, s.commands.clone())
    };
    if !as_json {
        let plan = crate::planfile::write(Some(output), &extra);
        println!("{}", plan.as_deref().unwrap_or(output));
        crate::state::remove_temp_dirs();
        return;
    }
    const RESULT_FIELDS: [&str; 7] = [
        "status",
        "dry_run",
        "commands",
        "probe",
        "output_identity",
        "verified",
        "lossless",
    ];
    const OUTPUT_MEASUREMENTS: [&str; 12] = [
        "duration",
        "width",
        "height",
        "resolution",
        "fps",
        "size_bytes",
        "output_duration",
        "output_width",
        "output_height",
        "output_resolution",
        "output_fps",
        "output_size_bytes",
    ];
    extra.retain(|(k, _)| !RESULT_FIELDS.contains(&k.as_str()));
    if dry {
        for (k, v) in extra.iter_mut() {
            if OUTPUT_MEASUREMENTS.contains(&k.as_str()) {
                *v = Value::Null;
            }
        }
    }
    let get = |extra: &[(String, Value)], key: &str| -> Option<Value> {
        extra.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    };
    let probed = meta.as_object().is_some_and(|m| !m.is_empty()) && meta["dry_run"] != true;
    let mut doc = Map::new();
    doc.insert("status".into(), json!("completed"));
    if probed && let Some(got) = meta["duration"].as_f64() {
        let v = &meta["video"];
        let miss = match get(&extra, "expected_duration").and_then(|w| w.as_f64()) {
            Some(want) if (got - want).abs() > 0.04 => format!(
                " (ASKED {want:.3} s: {:.3} s {})",
                (got - want).abs(),
                if got > want { "longer" } else { "shorter" }
            ),
            _ => String::new(),
        };
        let shape = if truthy(v) {
            format!(", {}, {} fps", size_said(v), shown(&v["fps"]))
        } else {
            String::new()
        };
        let what = if truthy(v) && truthy(&meta["audio"]) {
            "picture and sound"
        } else if truthy(v) {
            "picture only"
        } else {
            "sound only"
        };
        doc.insert(
            "wrote".into(),
            json!(format!("{got:.3} s{miss}{shape}, {what}")),
        );
    }
    if let Some(h) = get(&extra, "hint")
        && truthy(&h)
    {
        doc.insert("hint".into(), h);
    }
    doc.insert("output".into(), json!(output));
    doc.insert("dry_run".into(), json!(dry));
    doc.insert("commands".into(), json!(commands));
    if probed {
        doc.insert("probe".into(), meta.clone());
    }
    if !dry && let Some(id) = file_identity(output) {
        doc.insert("output_identity".into(), id);
    }
    let take = |extra: &mut Vec<(String, Value)>, key: &str| -> Option<Value> {
        let i = extra.iter().position(|(k, _)| k == key)?;
        Some(extra.remove(i).1)
    };
    let expect_streams = take(&mut extra, "expect_streams");
    let stream_reference = take(&mut extra, "stream_reference");
    let stream_windows = take(&mut extra, "stream_windows");
    let own: Vec<Value> = match take(&mut extra, "verification") {
        Some(Value::Array(a)) => a,
        _ => vec![],
    };
    let mut steps: Vec<Value> = if probed {
        vec![json!({"step": "probe", "ok": true})]
    } else {
        vec![]
    };
    steps.extend(own.into_iter().filter(|s| s["step"] != "probe"));
    if probed && let Some(Value::Object(expect)) = expect_streams.as_ref().filter(|e| truthy(e)) {
        steps.push(stream_inventory_step(&meta, expect));
        let kept: Vec<&str> = ["video", "audio"]
            .into_iter()
            .filter(|k| expected_count(expect.get(*k).unwrap_or(&json!(0))) > 0)
            .collect();
        if let Some(Value::Array(refs)) = &stream_reference
            && kept.len() == 2
        {
            steps.push(stream_lengths_step(&meta, refs, stream_windows.as_ref()));
        }
        let present: Vec<&str> = kept.into_iter().filter(|k| truthy(&meta[*k])).collect();
        if !present.is_empty() {
            steps.push(decode_step(output, &meta, &present));
        }
    }
    // a tool that ran others (render) verified what its stages verified too
    let staged = st().stage_verification.clone();
    for s in &staged {
        if !steps.contains(s) {
            steps.push(s.clone());
        }
    }
    let non_media = !dry && !media_ext(output);
    if non_media {
        steps.insert(0, json!({"step": "exists", "ok": true}));
    }
    if dry {
        steps.clear();
    }
    let passed = !steps.is_empty() && steps.iter().all(|s| s["ok"] == true);
    let evidence = probed || non_media;
    doc.insert("verified".into(), json!(passed && evidence));
    let lossless = probed && {
        let s = st();
        s.stream_copy_outputs.contains(&realpath(output))
            && !s.encoded_media
            && s.stage_verification.is_empty()
    };
    doc.insert("lossless".into(), json!(lossless));
    let steps: Vec<Value> = steps.into_iter().map(told_step).collect();
    doc.insert("verification".into(), Value::Array(steps));
    if !dry && !extra.iter().any(|(k, _)| k == "unverified") {
        let tool = crate::args::tool();
        if let Some((_, list)) = UNVERIFIED.iter().find(|(t, _)| *t == tool) {
            let mut list: Vec<&str> = list.to_vec();
            let has = |k: &str| extra.iter().any(|(n, v)| n == k && truthy(v));
            if (tool == "export" || tool == "render") && (has("picture") || has("stage_pictures")) {
                list.push("subject_framing");
            }
            // #547: a measured box of what was drawn takes rendered_placement off the list
            let measured = extra
                .iter()
                .any(|(k, v)| k == "placement" && truthy(&v["measured"]));
            let list: Vec<&str> = list
                .iter()
                .copied()
                .filter(|p| !(measured && *p == "rendered_placement"))
                .collect();
            doc.insert("unverified".into(), json!(list));
        }
    }
    encoder_report(&mut doc, &extra);
    let plan = crate::planfile::write(Some(output), &extra);
    for (k, v) in extra {
        doc.insert(k, v);
    }
    chip_notes(&mut doc);
    merge_collector(&mut doc);
    if let Some(p) = plan {
        doc.insert("plan".into(), json!(p));
    }
    let out = if brief_mode {
        brief(&doc, if probed { &meta } else { &Value::Null })
    } else {
        Value::Object(doc)
    };
    println!("{}", pretty(&out));
    crate::state::remove_temp_dirs();
}

/// A check as the document holds it. One that could not be made is neither passed nor failed: `ok` is
/// null, and `unmeasured` says why.
fn told_step(mut s: Value) -> Value {
    let reason = s["reason"].as_str().unwrap_or("").to_string();
    let why = match reason.strip_prefix("not_measured") {
        Some(rest) => Some(rest.trim_start_matches([':', ' ']).to_string()),
        None if reason == "source_alpha_unmeasured" => {
            Some("the source's transparency could not be read".to_string())
        }
        None => None,
    };
    if let Some(why) = why
        && let Some(o) = s.as_object_mut()
    {
        o.shift_remove("reason");
        o.insert("ok".into(), Value::Null);
        o.entry("measured").or_insert(Value::Null);
        let why = match why.is_empty() {
            true => "FFmpeg gave no reading".to_string(),
            false => why,
        };
        o.insert("unmeasured".into(), json!(why));
    }
    if s["ok"] == false && !truthy(&s["attribution"]) {
        s["attribution"] = json!("unresolved");
    }
    s
}

/// emit._expected_count(want): a count, or true/false for "at least one" / "none".
fn expected_count(want: &Value) -> i64 {
    match want {
        Value::Bool(b) => i64::from(*b),
        v => v.as_f64().map(|f| f as i64).unwrap_or(0),
    }
}

/// emit.stream_inventory_step(meta, expect)
pub fn stream_inventory_step(meta: &Value, expect: &Map<String, Value>) -> Value {
    let counts: Map<String, Value> = match meta["stream_counts"].as_object() {
        Some(c) if !c.is_empty() => c.clone(),
        _ => expect
            .keys()
            .map(|k| (k.clone(), json!(i64::from(truthy(&meta[k.as_str()])))))
            .collect(),
    };
    let mut want = Map::new();
    let mut got = Map::new();
    let mut exp_b = Map::new();
    let mut got_b = Map::new();
    let mut missing = vec![];
    for (k, v) in expect {
        let w = expected_count(v);
        let g = if truthy(&meta[k.as_str()]) {
            counts.get(k).and_then(Value::as_i64).unwrap_or(0)
        } else {
            0
        };
        want.insert(k.clone(), json!(w));
        got.insert(k.clone(), json!(g));
        exp_b.insert(k.clone(), json!(w > 0));
        got_b.insert(k.clone(), json!(g > 0));
        if g < w {
            missing.push(k.clone());
        }
    }
    let mut step = json!({"step": "streams", "property": "stream_inventory", "expected": exp_b,
        "measured": got_b, "expected_count": want, "measured_count": got,
        "provenance": "input_premeasurement", "ok": missing.is_empty()});
    if !missing.is_empty() {
        step["missing"] = json!(missing);
    }
    step
}

/// emit.stream_lengths_step(meta, references, windows=...): where the picture and the sound of
/// the output end against each other, allowing the gap the inputs already had.
fn stream_lengths_step(meta: &Value, references: &[Value], windows: Option<&Value>) -> Value {
    const TOLERANCE: f64 = 0.25;
    let kinds = ["video", "audio"];
    let lengths: Vec<Option<f64>> = kinds
        .iter()
        .map(|k| crate::analysis::own_length(&meta[*k]))
        .collect();
    let mut step = json!({"step": "stream_lengths", "property": "stream_end",
        "measured": {"video": lengths[0], "audio": lengths[1]},
        "tolerance": TOLERANCE, "provenance": "input_premeasurement"});
    let unknown: Vec<&str> = kinds
        .iter()
        .zip(&lengths)
        .filter(|(_, l)| l.is_none())
        .map(|(k, _)| *k)
        .collect();
    if !unknown.is_empty() {
        step["ok"] = json!(false);
        step["reason"] = json!(format!(
            "not_measured: no length for the {} stream",
            unknown.join(" and ")
        ));
        return step;
    }
    let mut allowed = [0.0f64; 2];
    let mut unread_input = false;
    for r in references {
        if !kinds.iter().all(|k| truthy(&r[*k])) {
            continue;
        }
        let ends: Vec<Option<f64>> = kinds.iter().map(|k| stream_end(r, k)).collect();
        if ends.iter().any(Option::is_none) {
            unread_input = true;
            continue;
        }
        let origin = crate::decision::file_origin(r);
        let rel: Vec<f64> = ends.iter().map(|e| e.unwrap() - origin).collect();
        let spans: Vec<(f64, f64)> = match windows.and_then(Value::as_array) {
            Some(w) if !w.is_empty() => w
                .iter()
                .map(|p| (p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0)))
                .collect(),
            _ => vec![(0.0, rel[0].max(rel[1]))],
        };
        for (s, e) in spans {
            let inside: Vec<f64> = rel.iter().map(|x| s.max(e.min(*x))).collect();
            let top = inside[0].max(inside[1]);
            for i in 0..2 {
                allowed[i] += top - inside[i];
            }
        }
    }
    let ends: Vec<f64> = kinds
        .iter()
        .map(|k| stream_end(meta, k).unwrap_or(0.0))
        .collect();
    let last = ends[0].max(ends[1]);
    let raw: Vec<f64> = ends.iter().map(|e| last - e).collect();
    let short: Vec<&str> = (0..2)
        .filter(|i| raw[*i] > allowed[*i] + TOLERANCE)
        .map(|i| kinds[i])
        .collect();
    let r3 = |x: f64| crate::round_to(x, 3);
    step["ends"] = json!({"video": r3(ends[0]), "audio": r3(ends[1])});
    step["shortfall"] = json!({"video": r3(raw[0]), "audio": r3(raw[1])});
    step["input_shortfall"] = json!({"video": r3(allowed[0]), "audio": r3(allowed[1])});
    step["ok"] = json!(short.is_empty());
    if !short.is_empty() && unread_input {
        step["input_shortfall"] = Value::Null;
        step["reason"] = json!(format!(
            "not_measured: an input's stream length cannot be read, so whether the {} gap was already in the input is unknown",
            short.join(" and ")
        ));
    } else if !short.is_empty() {
        step["short"] = json!(short);
    }
    step
}

/// emit._framecrc_frames(proc, since)
fn framecrc_frames(stdout: &str, since: Option<f64>) -> i64 {
    let mut tb: Vec<(String, f64)> = vec![];
    let mut n = 0;
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("#tb ") {
            if let Some((idx, frac)) = rest.split_once(':')
                && let Some((num, den)) = frac.trim().split_once('/')
            {
                let v = num.trim().parse::<f64>().unwrap_or(0.0)
                    / den.trim().parse::<f64>().unwrap_or(1.0);
                tb.push((idx.trim().to_string(), v));
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            let cols: Vec<&str> = line.split(',').map(str::trim).collect();
            match since {
                None => n += 1,
                Some(t) => {
                    if cols.len() > 3
                        && let Some((_, base)) = tb.iter().rev().find(|(i, _)| i == cols[0])
                    {
                        let pts = cols[2].parse::<f64>().unwrap_or(0.0);
                        let dur = cols[3].parse::<f64>().unwrap_or(0.0);
                        if (pts + dur) * base > t + 1e-6 {
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    n
}

/// emit.stream_end(meta, kind): own_end() of one stream.
fn stream_end(meta: &Value, kind: &str) -> Option<f64> {
    let s = &meta[kind];
    let fin = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    if let Some(d) = fin(&s["duration"])
        && d > 0.0
    {
        return Some(fin(&s["start_time"]).unwrap_or(0.0) + d);
    }
    crate::analysis::own_length(s)?;
    fin(&s["tagged_duration"])
}

/// emit.decode_step(path, meta, kinds): decode each kept stream's first and last second.
fn decode_step(path: &str, meta: &Value, kinds: &[&str]) -> Value {
    let ffmpeg = crate::runner::require_tool("ffmpeg");
    let window = 1.0f64;
    let mut frames = Map::new();
    let mut unmeasured: Vec<&str> = vec![];
    let origin = crate::decision::file_origin(meta);
    for kind in kinds {
        let sel: Vec<String> = [
            "-map",
            if *kind == "video" { "0:V:0" } else { "0:a:0" },
            "-f",
            "framecrc",
            "-",
        ]
        .map(String::from)
        .to_vec();
        let base: Vec<String> = [&ffmpeg as &str, "-hide_banner", "-nostdin", "-v", "error"]
            .map(String::from)
            .to_vec();
        let start = meta[*kind]["start_time"]
            .as_f64()
            .filter(|x| *x != 0.0)
            .unwrap_or(origin);
        let head_from = (start - origin).max(0.0);
        let mut cmd = base.clone();
        // a seek to the very start of a file whose picture comes late gives nothing before that picture: where that
        // is a good part of what is read here, the file is read from its first byte
        if head_from > 0.0 || crate::decision::late_picture(meta) < 0.1 {
            cmd.extend(["-ss".into(), format!("{head_from:.3}")]);
        }
        cmd.extend(["-i".into(), path.into(), "-t".into(), crate::py::g(window)]);
        cmd.extend(sel.clone());
        let head = crate::analysis::run_analysis(cmd, false, false);
        let mut f = Map::new();
        f.insert(
            "head".into(),
            json!(if head.code == 0 {
                framecrc_frames(&head.stdout, None)
            } else {
                0
            }),
        );
        let Some(end) = stream_end(meta, kind) else {
            f.insert("tail".into(), json!(0));
            frames.insert(kind.to_string(), Value::Object(f));
            unmeasured.push(kind);
            continue;
        };
        let tail_frames = |from: f64| -> i64 {
            let mut cmd = base.clone();
            cmd.extend([
                "-copyts".into(),
                "-ss".into(),
                format!("{from:.3}"),
                "-t".into(),
                crate::py::g(end - origin - from + 1.0),
                "-i".into(),
                path.into(),
            ]);
            cmd.extend(sel.clone());
            let p = crate::analysis::run_analysis(cmd, false, false);
            if p.code == 0 {
                framecrc_frames(&p.stdout, Some(end - window))
            } else {
                0
            }
        };
        let tail_from = (end - origin - window - 10.0).max(0.0);
        let mut tail = tail_frames(tail_from);
        if tail == 0 && tail_from > 0.0 {
            tail = tail_frames((end - origin - window - 60.0).max(0.0));
        }
        f.insert("tail".into(), json!(tail));
        frames.insert(kind.to_string(), Value::Object(f));
    }
    let bad: Vec<&str> = kinds
        .iter()
        .copied()
        .filter(|k| {
            frames[*k]
                .as_object()
                .is_some_and(|f| f.values().any(|v| v.as_i64() == Some(0)))
        })
        .collect();
    let mut step = json!({"step": "decode", "property": "decodable", "frames": frames,
        "window": window, "ok": bad.is_empty()});
    if !bad.is_empty() {
        step["undecodable"] = json!(
            bad.iter()
                .filter(|k| !unmeasured.contains(k))
                .collect::<Vec<_>>()
        );
    }
    if !unmeasured.is_empty() {
        step["reason"] = json!(format!(
            "not_measured: no end time for the {} stream",
            unmeasured.join(" and ")
        ));
    }
    step
}

/// emit(None, **extra): the document of a tool that writes no single output (an analysis tool,
/// check). Without --json it prints nothing: such a tool printed its own text already.
pub fn emit_none(extra: Vec<(String, Value)>) {
    emit_none_with(extra, &[])
}

/// emit.\_verified_artifact(path): a file this run left, with something in it (a media file
/// that probes with a picture or a sound).
fn verified_artifact(path: &str) -> bool {
    let Some(id) = file_identity(path) else {
        return false;
    };
    if id["size"].as_i64().unwrap_or(0) == 0 {
        return false;
    }
    if !media_ext(path) {
        return true;
    }
    let meta = crate::analysis::probe_soft(path);
    truthy(&meta["video"]) || truthy(&meta["audio"])
}

/// emit(None, verification_paths=..., **extra): `extra`'s `verification` steps are the run's own
/// checks (a failed one attributed "unresolved"), and `verified` is true when every one passed and
/// every file of `verification_paths` is there with something in it.
pub fn emit_none_with(mut extra: Vec<(String, Value)>, verification_paths: &[String]) {
    // a tool that writes a file per target has no single output: its first file is compared with
    // the source, all are made alike
    let seen_in = picture_from(&mut extra);
    let told = told_losses(&mut extra);
    let first = extra
        .iter()
        .find(|(k, _)| k == "outputs")
        .and_then(|(_, v)| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find(|p| media_ext(p))
        .map(str::to_string);
    if let Some(compared) = first
        && !st().dry_run
    {
        let found = probe(&compared, Role::Output);
        if let Some(carry) = report_losses(&compared, &found, told, &seen_in) {
            extra.push(("source_carry".into(), carry));
        }
    }
    let (as_json, brief_mode, dry, commands) = {
        let s = st();
        (s.json, s.json_brief, s.dry_run, s.commands.clone())
    };
    if !as_json {
        if let Some(plan) = crate::planfile::write(None, &extra) {
            println!("{plan}");
        }
        return;
    }
    const RESULT_FIELDS: [&str; 7] = [
        "status",
        "dry_run",
        "commands",
        "probe",
        "output_identity",
        "verified",
        "lossless",
    ];
    extra.retain(|(k, _)| !RESULT_FIELDS.contains(&k.as_str()));
    let own: Vec<Value> = match extra.iter().position(|(k, _)| k == "verification") {
        Some(i) => match extra.remove(i).1 {
            Value::Array(a) => a,
            _ => vec![],
        },
        None => vec![],
    };
    let mut steps: Vec<Value> = own.into_iter().filter(|s| s["step"] != "probe").collect();
    for s in &st().stage_verification {
        if !steps.contains(s) {
            steps.push(s.clone());
        }
    }
    if dry {
        steps.clear();
    }
    let passed = !steps.is_empty() && steps.iter().all(|s| s["ok"] == true);
    let mut evidence = false;
    if passed && !verification_paths.is_empty() {
        let mut seen: Vec<&String> = vec![];
        for p in verification_paths {
            if !seen.contains(&p) {
                seen.push(p);
            }
        }
        evidence = seen.iter().all(|p| verified_artifact(p));
    }
    let steps: Vec<Value> = steps.into_iter().map(told_step).collect();
    let mut doc = Map::new();
    doc.insert("status".into(), json!("completed"));
    if let Some((_, h)) = extra.iter().find(|(k, _)| k == "hint")
        && truthy(h)
    {
        doc.insert("hint".into(), h.clone());
    }
    doc.insert("output".into(), Value::Null);
    doc.insert("dry_run".into(), json!(dry));
    doc.insert("commands".into(), json!(commands));
    doc.insert("verified".into(), json!(passed && evidence));
    doc.insert("lossless".into(), json!(false));
    doc.insert("verification".into(), Value::Array(steps));
    encoder_report(&mut doc, &extra);
    let plan = crate::planfile::write(None, &extra);
    for (k, v) in extra {
        doc.insert(k, v);
    }
    chip_notes(&mut doc);
    merge_collector(&mut doc);
    if let Some(p) = plan {
        doc.insert("plan".into(), json!(p));
    }
    let out = if brief_mode {
        brief(&doc, &Value::Null)
    } else {
        Value::Object(doc)
    };
    println!("{}", pretty(&out));
}

/// print_json(): the document on stdout, indented, as json.dumps(indent=2) writes it.
pub fn print_json(v: &Value) {
    println!("{}", pretty(v));
}

/// The picture of a file this run wrote; one that holds none was shorter than a frame.
pub fn result_video<'a>(output: &str, result: &'a Value) -> &'a Value {
    let v = &result["video"];
    if v.is_null() {
        let why = "it holds no picture: what was asked for is shorter than one frame";
        crate::probe::output_failed(output, why);
    }
    v
}
