//! metadata: a port of ffmpeg-skill's metadata.py. Container chapters (a `TIME TITLE` file, or
//! --chapter TIME=TITLE) and title/artist/... tags written with every stream copied: chapters
//! checked in order and inside the file, written through an ffmetadata file, cleared with
//! --clear-chapters; a stream the output's container does not take as a copy refused before
//! ffmpeg runs, an MP4/MOV chapter track left out, an MP4 timecode track the muxer refuses copied
//! again without it.
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! --auto-chapters proposes the markers from measured pauses and scene cuts (placeholder titles),
//! with --chapters-out / --description-out beside them.

use crate::analysis::{
    detect_scenes, detect_silences, guard_sidecar, input_length, py_strip, read_text_or_die,
    refuse_still, write_sidecar,
};
use crate::args::{
    Opt, Ty, Val, apply_common, choice, common_plain, opt, parse_opts, refuse_unread,
};
use crate::decision::{default_output_ext, fmt_chapter_time, time_arg, truthy};
use crate::emit::emit;
use crate::os::path_join;
use crate::probe::{Role, probe, probe_read};
use crate::py::{g, path_suffix, py_str, repr, round_int};
use crate::round_to;
use crate::runner::{
    AUDIO_MEDIA_EXT, absent_word, abspath, carried_stream_maps, ext_of, fail, fail_if_classified,
    ffmpeg_base, make_temp_dir, refuse_output_is_input, remove_temp_dir, require_tool, run_ffmpeg,
    run_quiet, subtitle_codec_for, subtitle_container_holds,
};
use crate::state::{DieOpts, die, die_with, info, record_fallback, refuse, st};
use serde_json::{Value, json};
use std::path::Path;

const TOOL: &str = "metadata";
const CHAPTER_CONTAINERS: [&str; 7] = [".mp4", ".m4v", ".m4a", ".mov", ".mkv", ".mka", ".webm"];
const TAG_KEYS: [&str; 6] = ["title", "artist", "album", "comment", "date", "genre"];

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--chapters"], "chapters", Ty::Str, "", Val::None),
        opt(&["--chapter"], "chapter", Ty::Append, "", Val::None),
        opt(
            &["--clear-chapters"],
            "clear_chapters",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--auto-chapters"],
            "auto_chapters",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--min-chapter"],
            "min_chapter",
            Ty::Seconds,
            "shortest chapter in seconds (default 60, a long-form default: a 12-minute episode gets at most 12)",
            Val::Float(60.0),
        ),
        opt(
            &["--max-chapters"],
            "max_chapters",
            Ty::Int,
            "cap the number of markers (default 0 = no cap); the weakest evidence is dropped first",
            Val::Int(0),
        ),
        choice(
            &["--from"],
            "detect_from",
            &["silence", "scenes", "both"],
            "both",
        ),
        opt(
            &["--silence-threshold"],
            "silence_threshold",
            Ty::Float,
            "silence level in dBFS for --auto-chapters (default -35)",
            Val::Float(-35.0),
        ),
        opt(
            &["--min-silence", "--silence-min"],
            "silence_min",
            Ty::Seconds,
            "a pause must last this long to propose a chapter (default 1.5 -- deliberately longer than silence's 0.6: a chapter break is a long pause)",
            Val::Float(1.5),
        ),
        opt(
            &["--scene-threshold"],
            "scene_threshold",
            Ty::Float,
            "minimum scdet score for a scene cut with --auto-chapters (default 8, as ffmpeg-skill scenes)",
            Val::Float(8.0),
        ),
        opt(&["--chapters-out"], "chapters_out", Ty::Str, "", Val::None),
        opt(
            &["--description-out"],
            "description_out",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(&["--title"], "title", Ty::Str, "", Val::None),
        opt(&["--artist"], "artist", Ty::Str, "", Val::None),
        opt(&["--album"], "album", Ty::Str, "", Val::None),
        opt(&["--comment"], "comment", Ty::Str, "", Val::None),
        opt(&["--date"], "date", Ty::Str, "", Val::None),
        opt(&["--genre"], "genre", Ty::Str, "", Val::None),
    ];
    o.extend(common_plain());
    o
}

struct Chapter {
    start: f64,
    end: f64,
    title: String,
}

struct Stream {
    index: Value,
    kind: String,
    codec: String,
    tag: String,
}

fn py_ws(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// str.split(None, 1) of a stripped line.
fn split_first(line: &str) -> (String, Option<String>) {
    match line.find(py_ws) {
        None => (line.to_string(), None),
        Some(i) => {
            let rest = line[i..].trim_start_matches(py_ws);
            (
                line[..i].to_string(),
                (!rest.is_empty()).then(|| rest.to_string()),
            )
        }
    }
}

/// re.sub(r"^[-\u2013\u2014|:]\s+", "", title)
fn drop_separator(title: &str) -> String {
    let mut chars = title.chars();
    match chars.next() {
        Some('-' | '\u{2013}' | '\u{2014}' | '|' | ':') => {
            let rest = chars.as_str();
            let trimmed = rest.trim_start_matches(py_ws);
            if trimmed.len() < rest.len() {
                trimmed.to_string()
            } else {
                title.to_string()
            }
        }
        _ => title.to_string(),
    }
}

/// `TIME TITLE` per line of a file, or each --chapter TIME=TITLE; what is wrong names the line, or the
/// option as it was typed.
fn parse_chapters(path: Option<&str>, given: &[String], duration: f64) -> Vec<Chapter> {
    let lines: Vec<(String, String)> = match path {
        Some(path) => read_text_or_die(path, "--chapters")
            .split('\n')
            .enumerate()
            .map(|(n, raw)| (format!("{path}:{}", n + 1), py_strip(raw).to_string()))
            .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
            .collect(),
        None => given
            .iter()
            .map(|c| {
                let line = c.replacen('=', " ", 1);
                let line = match py_strip(&line) {
                    "" => "=",
                    l => l,
                };
                (format!("--chapter {c}"), line.to_string())
            })
            .collect(),
    };
    let mut entries: Vec<Chapter> = vec![];
    for (at, line) in &lines {
        let (head, rest) = split_first(line);
        let vtt_header = entries.is_empty() && line.to_uppercase().starts_with("WEBVTT");
        if vtt_header || rest.as_deref().is_some_and(|r| r.starts_with("-->")) {
            let what = if vtt_header {
                "a WebVTT header"
            } else {
                "a subtitle timing line"
            };
            let shown: String = line.chars().take(60).collect();
            die(format!(
                "{at}: `{shown}` is {what}, so this is an SRT/WebVTT subtitle file, not a chapter list (one chapter per line: `0:00 Intro`)"
            ));
        }
        let start = time_arg(&head, at, None);
        let mut title = rest
            .as_deref()
            .map(|r| drop_separator(py_strip(r)))
            .unwrap_or_default();
        if title.is_empty() {
            title = format!("Chapter {}", entries.len() + 1);
        }
        if title.contains('\0') {
            die(format!(
                "{at}: the chapter title holds a NUL character, which a chapter title cannot carry; remove it"
            ));
        }
        if let Some(prev) = entries.last()
            && start <= prev.start
        {
            die(format!(
                "{at}: chapter at {}s does not come after the previous one at {}s",
                g(start),
                g(prev.start)
            ));
        }
        if duration != 0.0 && start >= duration {
            die(format!(
                "{at}: chapter at {}s starts at or after the end of the file ({duration:.3}s)",
                g(start)
            ));
        }
        entries.push(Chapter {
            start,
            end: 0.0,
            title,
        });
    }
    if entries.is_empty() {
        die(format!(
            "{}: no chapters found (one per line: `0:00 Intro`)",
            path.unwrap_or("")
        ));
    }
    let starts: Vec<f64> = entries.iter().map(|e| e.start).collect();
    for (i, e) in entries.iter_mut().enumerate() {
        e.end = starts.get(i + 1).copied().unwrap_or(duration);
    }
    entries
}

fn ffmeta_escape(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if "=;#\\".contains(ch) {
            out.push('\\');
            out.push(ch);
        } else if ch == '\n' {
            out.push_str("\\\n");
        } else {
            out.push(ch);
        }
    }
    out
}

/// A title that goes into the command instead of the file of chapters.
fn last_backslash(c: &Chapter) -> bool {
    c.title.ends_with('\\')
}

fn write_ffmetadata(chapters: &[Chapter], path: &str) {
    let mut lines = vec![";FFMETADATA1".to_string()];
    for c in chapters {
        lines.extend([
            "[CHAPTER]".to_string(),
            "TIMEBASE=1/1000".to_string(),
            format!("START={}", (c.start * 1000.0).round_ties_even() as i64),
            format!("END={}", (c.end * 1000.0).round_ties_even() as i64),
            // ffmpeg reads a backslash at the end of a line as one more line of it: see `last_backslash`
            format!(
                "title={}",
                ffmeta_escape(if last_backslash(c) { "" } else { &c.title })
            ),
        ]);
    }
    crate::runner::write_own(path, &(lines.join("\n") + "\n"));
}

/// non_av_streams(path): the subtitle, data and attachment streams, without an MP4/MOV chapter
/// track when the file has chapters.
fn non_av_streams(path: &str) -> Vec<Stream> {
    let cmd: Vec<String> = [
        require_tool("ffprobe").as_str(),
        "-v",
        "error",
        "-show_entries",
        "stream=index,codec_type,codec_name,codec_tag_string:chapter=id",
        "-of",
        "json",
        path,
    ]
    .map(String::from)
    .to_vec();
    let out = run_quiet(cmd.clone());
    if out.code != 0 {
        fail(&cmd, out.code, &out.stderr, None);
    }
    let Ok(doc) = serde_json::from_str::<Value>(&out.stdout) else {
        die_with(
            "ffmpeg",
            format!("ffprobe's stream list for {path} did not parse"),
            DieOpts::default(),
        )
    };
    let has_chapters = truthy(&doc["chapters"]);
    let mut streams = vec![];
    for s in doc["streams"].as_array().cloned().unwrap_or_default() {
        let tag = if truthy(&s["codec_tag_string"]) {
            py_str(&s["codec_tag_string"]).to_lowercase()
        } else {
            String::new()
        };
        let kind = s["codec_type"].as_str().unwrap_or("");
        if !["subtitle", "data", "attachment"].contains(&kind)
            || (has_chapters && kind == "data" && tag == "text")
        {
            continue;
        }
        let codec = if truthy(&s["codec_name"]) {
            py_str(&s["codec_name"])
        } else if !tag.is_empty() {
            tag.clone()
        } else {
            "unknown".into()
        };
        streams.push(Stream {
            index: s["index"].clone(),
            kind: kind.into(),
            codec,
            tag,
        });
    }
    streams
}

fn refuse_uncopyable_streams(streams: &[Stream], src: &str, output: &str) {
    let ext = path_suffix(output).to_lowercase();
    let ext = ext.trim_start_matches('.');
    let matroska = ["mkv", "mka", "mks"].contains(&ext);
    let mpeg4 = ["mp4", "m4v", "mov", "m4a"].contains(&ext);
    if !(mpeg4 || matroska || ext == "webm") {
        return;
    }
    let family = if matroska {
        "mkv"
    } else if ext == "m4a" {
        "mp4"
    } else {
        ext
    };
    let mut refused = vec![];
    for s in streams {
        let ok = match s.kind.as_str() {
            "subtitle" => {
                subtitle_container_holds(&s.codec, family)
                    && subtitle_codec_for(&s.codec, family) == "copy"
            }
            "data" => mpeg4,
            _ => matroska,
        };
        if !ok {
            refused.push(format!(
                "stream {} ({}, {})",
                py_str(&s.index),
                s.kind,
                s.codec
            ));
        }
    }
    if refused.is_empty() {
        return;
    }
    let src_ext = path_suffix(src).to_lowercase();
    let src_ext = if src_ext.is_empty() {
        "the source's own".to_string()
    } else {
        src_ext
    };
    die_with(
        "input",
        format!(
            "{output}: a .{ext} file does not hold {} of {src} as a copy, and ffmpeg-skill metadata copies every stream as it is; nothing was written",
            refused.join(", ")
        ),
        DieOpts {
            hint: Some(format!(
                "write a {src_ext} file (the default output keeps the source's container), or change the container first with ffmpeg-skill export --preset copy, which converts a text subtitle track and says which streams it left out"
            )),
            ..Default::default()
        },
    );
}

struct AutoOpts {
    detect_from: String,
    silence_threshold: f64,
    silence_min: f64,
    scene_threshold: f64,
    min_chapter: f64,
    max_chapters: i128,
}

/// _evidence_rank(ev): both detectors beat a silence, a silence beats a scene cut.
fn evidence_rank(ev: &Value) -> (i64, f64) {
    let tier = match ev["kind"].as_str().unwrap_or("") {
        "start" => 3,
        "silence+scene" => 2,
        "silence" => 1,
        _ => 0,
    };
    let num = |v: &Value| v.as_f64().filter(|x| *x != 0.0);
    let within = num(&ev["silence_length"])
        .or(num(&ev["score"]))
        .unwrap_or(0.0);
    (tier, within)
}

fn rank_cmp(a: &Value, b: &Value) -> std::cmp::Ordering {
    let (x, y) = (evidence_rank(a), evidence_rank(b));
    x.0.cmp(&y.0).then(x.1.total_cmp(&y.1))
}

/// decision.propose_chapters(duration, silences, scene_cuts, ...): `{at, evidence, title}`.
fn propose_chapters(
    duration: f64,
    silences: &[(f64, f64)],
    cuts: &[f64],
    min_chapter: f64,
    max_chapters: i128,
    source: &str,
) -> Vec<Value> {
    let min_chapter = min_chapter.max(0.0);
    let mut candidates: Vec<Value> = vec![];
    if source == "silence" || source == "both" {
        for (start, end) in silences {
            if end.is_infinite() {
                continue;
            }
            candidates.push(json!({"at": end, "evidence": {"kind": "silence",
                "silence": [round_to(*start, 3), round_to(*end, 3)],
                "silence_length": round_to(end - start, 3)}}));
        }
    }
    if source == "scenes" || source == "both" {
        for cut in cuts {
            if *cut <= 0.0 {
                continue;
            }
            candidates.push(
                json!({"at": cut, "evidence": {"kind": "scene", "scene_at": round_to(*cut, 3)}}),
            );
        }
    }
    let at = |c: &Value| c["at"].as_f64().unwrap_or(0.0);
    candidates.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let mut merged: Vec<Value> = vec![];
    for cand in candidates {
        if let Some(prior) = merged.last_mut() {
            let (pk, ck) = (
                prior["evidence"]["kind"].as_str().unwrap_or("").to_string(),
                cand["evidence"]["kind"].as_str().unwrap_or("").to_string(),
            );
            let pair = (pk == "silence" && ck == "scene") || (pk == "scene" && ck == "silence");
            if (at(&cand) - at(prior)).abs() <= 1.0 && pair {
                let mut ev = prior["evidence"].clone();
                if let (Some(e), Some(c)) = (ev.as_object_mut(), cand["evidence"].as_object()) {
                    for (k, v) in c {
                        e.insert(k.clone(), v.clone());
                    }
                }
                ev["kind"] = json!("silence+scene");
                if pk != "silence" {
                    prior["at"] = cand["at"].clone();
                }
                prior["evidence"] = ev;
                continue;
            }
        }
        merged.push(cand);
    }
    let mut kept: Vec<Value> = vec![json!({"at": 0.0, "evidence": {"kind": "start"}})];
    for cand in merged {
        if duration != 0.0 && at(&cand) >= duration - min_chapter {
            continue;
        }
        let last = kept.last().unwrap();
        if at(&cand) - at(last) < min_chapter {
            if last["evidence"]["kind"] != "start"
                && rank_cmp(&cand["evidence"], &last["evidence"]).is_gt()
                && (kept.len() < 2 || at(&cand) - at(&kept[kept.len() - 2]) >= min_chapter)
            {
                *kept.last_mut().unwrap() = cand;
            }
            continue;
        }
        kept.push(cand);
    }
    if max_chapters != 0 && kept.len() as i128 > max_chapters {
        let mut order: Vec<usize> = (1..kept.len()).collect();
        order.sort_by(|x, y| {
            rank_cmp(&kept[*x]["evidence"], &kept[*y]["evidence"])
                .then((-at(&kept[*x])).total_cmp(&-at(&kept[*y])))
        });
        let drop: Vec<usize> = order[..(kept.len() - max_chapters as usize)].to_vec();
        kept = kept
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !drop.contains(i))
            .map(|(_, c)| c)
            .collect();
    }
    for (n, c) in kept.iter_mut().enumerate() {
        c["at"] = json!(round_to(at(c), 3));
        c["title"] = json!(format!("Chapter {}", n + 1));
    }
    kept
}

/// decision.description_block(chapters): `00:00 Chapter 1` per line.
fn description_block(chapters: &[Value]) -> String {
    chapters
        .iter()
        .map(|c| {
            format!(
                "{} {}",
                fmt_chapter_time(c["at"].as_f64().unwrap_or(0.0)),
                py_str(&c["title"])
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// propose(): measure the structure, then hand it to the pure proposer.
fn propose(
    opt: &AutoOpts,
    input: &str,
    meta: &Value,
    duration: f64,
    notes: &mut Vec<String>,
) -> (Vec<Chapter>, Value) {
    let mut source = opt.detect_from.clone();
    let (has_audio, has_video) = (truthy(&meta["audio"]), truthy(&meta["video"]));
    if !has_audio && (source == "silence" || source == "both") {
        if source == "silence" {
            die("--from silence needs an input with an audio stream; use --from scenes");
        }
        source = "scenes".into();
        notes.push(
            "no audio stream: the markers come from scene changes alone (--from scenes)".into(),
        );
    }
    if !has_video && (source == "scenes" || source == "both") {
        if source == "scenes" {
            die("--from scenes needs an input with a video stream; use --from silence");
        }
        source = "silence".into();
        notes.push(
            "no video stream: the markers come from the pauses alone (--from silence)".into(),
        );
    }
    let silences = if source == "silence" || source == "both" {
        detect_silences(input, opt.silence_threshold, opt.silence_min)
    } else {
        vec![]
    };
    let cuts = if source == "scenes" || source == "both" {
        detect_scenes(input, opt.scene_threshold, 1.0, duration, 3.0)
    } else {
        vec![]
    };
    if source == "both" {
        notes.push("measured in 2 passes (silencedetect and scdet each decode the file once); --from silence is the cheap path".into());
    }
    let proposed = propose_chapters(
        duration,
        &silences,
        &cuts,
        opt.min_chapter,
        opt.max_chapters,
        &source,
    );
    if proposed.len() == 1 {
        let mut tries: Vec<String> = vec![];
        let shorter_silence = round_to(opt.silence_min / 2.0, 2);
        if shorter_silence >= 0.1 && shorter_silence < opt.silence_min {
            tries.push(format!("--silence-min {}", g(shorter_silence)));
        }
        let shorter_chapter = round_to(opt.min_chapter / 2.0, 2).max(1.0);
        if shorter_chapter < opt.min_chapter {
            tries.push(format!("--min-chapter {}", g(shorter_chapter)));
        }
        if opt.detect_from != "both" && has_audio && has_video {
            tries.push("--from both".into());
        }
        notes.push(format!(
            "no pause longer than {}s and no scene change far enough apart to start a chapter: the file gets one marker at 0:00{}",
            g(opt.silence_min),
            if tries.is_empty() {
                ", and the thresholds are already as low as this tool will suggest".to_string()
            } else {
                format!(". Try {}", tries.join(" or "))
            }
        ));
    }
    let total = silences.len() + cuts.iter().filter(|c| **c > 0.0).count();
    let label = match source.as_str() {
        "silence" => "silence",
        "scenes" => "scenes",
        _ => "silence+scenes",
    };
    let auto = json!({"source": label, "min_chapter": opt.min_chapter, "max_chapters": opt.max_chapters as i64,
        "proposed": total, "kept": proposed.len(), "titles": "placeholder",
        "chapters": proposed, "description_block": description_block(&proposed)});
    let starts: Vec<f64> = proposed
        .iter()
        .map(|c| c["at"].as_f64().unwrap_or(0.0))
        .collect();
    let entries: Vec<Chapter> = proposed
        .iter()
        .enumerate()
        .map(|(i, c)| Chapter {
            start: starts[i],
            end: starts.get(i + 1).copied().unwrap_or(duration),
            title: py_str(&c["title"]),
        })
        .collect();
    info(&format!(
        "proposed {} chapters from {label} (titles are placeholders: Chapter 1..{})",
        entries.len(),
        entries.len()
    ));
    (entries, auto)
}

/// write_proposal(): --chapters-out / --description-out.
fn write_proposal(
    chapters_out: Option<&str>,
    description_out: Option<&str>,
    chapters: Vec<Value>,
) -> Value {
    let mut files = json!({"chapters": null, "description": null});
    let dry = st().dry_run;
    if let Some(path) = chapters_out {
        let body = chapters
            .iter()
            .map(|c| {
                // to the millisecond, as the markers are written: --chapters reads this file back
                let ms = round_int(c["at"].as_f64().unwrap_or(0.0) * 1000.0);
                let part = match ms.rem_euclid(1000) {
                    0 => String::new(),
                    r => format!(".{r:03}"),
                };
                let whole = fmt_chapter_time(ms.div_euclid(1000) as f64);
                format!("{whole}{part} {}", py_str(&c["title"]))
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        if dry {
            info(&format!(
                "[dry-run] would write {path} ({} chapters)",
                chapters.len()
            ));
        } else {
            write_sidecar(path, &body);
            info(&format!("wrote {path} ({} chapters)", chapters.len()));
        }
        files["chapters"] = json!(path);
    }
    if let Some(path) = description_out {
        let body = description_block(&chapters) + "\n";
        if dry {
            info(&format!("[dry-run] would write {path}"));
        } else {
            write_sidecar(path, &body);
            info(&format!("wrote {path}"));
        }
        files["description"] = json!(path);
    }
    files
}

/// Read the muxer's own format keys. A normalized probe omits AVI's product
/// field, so it cannot establish whether the requested album was stored.
fn verify_tags(
    path: &str,
    requested: &[(&str, String)],
    aliases: &mut serde_json::Map<String, Value>,
    comments: &mut serde_json::Map<String, Value>,
) -> Option<(String, DieOpts)> {
    let (code, text, _) = probe_read(path);
    let raw = serde_json::from_str::<Value>(&text).ok();
    let unmeasured = || {
        (
            "could not verify the written format tags".into(),
            DieOpts {
                reason: Some("metadata_unmeasured".into()),
                ..Default::default()
            },
        )
    };
    let Some(doc) = raw.filter(|v| code == 0 && v["format"].is_object()) else {
        return Some(unmeasured());
    };
    let format = &doc["format"];
    // Ogg stores comments on each logical stream. A title on one track
    // cannot prove a write (or deletion) on the others.
    let ogg = format["format_name"] == "ogg";
    let scopes: Vec<&Value> = if ogg {
        doc["streams"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| {
                matches!(v["codec_type"].as_str(), Some("audio" | "video"))
                    && v["disposition"]["attached_pic"] != 1
            })
            .collect()
    } else {
        vec![format]
    };
    if scopes.is_empty() {
        return Some(unmeasured());
    }
    let avi = format["format_name"] == "avi";
    let mut failed = vec![];
    let mut names = vec![];
    for scope in scopes {
        let tags = scope["tags"].as_object();
        for &(key, ref wanted) in requested {
            let read = |name: &str| {
                tags?
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(name))
                    .map(|(_, v)| v)
            };
            let mut actual = read(key);
            let mut stored = key;
            if avi
                && key == "album"
                && actual.is_none()
                && let Some(value) = read("product")
            {
                actual = Some(value);
                stored = "product";
                aliases.insert(key.into(), json!(stored));
            }
            if actual.and_then(Value::as_str).unwrap_or_default() != wanted {
                if !names.contains(&key) {
                    names.push(key);
                }
                let mut mismatch =
                    json!({"tag": key, "stored_as":stored, "requested":wanted, "actual":actual});
                if ogg {
                    mismatch["stream"] = scope["index"].clone();
                }
                failed.push(mismatch);
            } else if ogg && !wanted.is_empty() {
                comments.insert(key.into(), actual.cloned().unwrap_or_default());
            }
        }
    }
    (!failed.is_empty()).then(|| {
        (
            format!(
                "output did not retain the requested metadata: {}",
                names.join(", ")
            ),
            DieOpts {
                reason: Some("metadata_mismatch".into()),
                details: Some(json!({"mismatches":failed, "aliases":aliases})),
                hint: Some("choose a container that supports these tags".into()),
                ..Default::default()
            },
        )
    })
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &[]);
    apply_common(TOOL, &opts, &mut a);
    let input = a.input.clone();
    let auto = a.flag("auto_chapters");
    let chapters_out = a.str("chapters_out").filter(|c| !c.is_empty());
    let description_out = a.str("description_out").filter(|c| !c.is_empty());
    let video_out_default = || {
        let suffix = path_suffix(&input);
        let own = suffix.trim_start_matches('.');
        default_output_ext(&input, "meta", if own.is_empty() { "mp4" } else { own })
    };
    if auto {
        let video_out = a
            .str("output")
            .filter(|o| !o.is_empty())
            .unwrap_or_else(video_out_default);
        guard_sidecar(
            chapters_out.as_deref().unwrap_or(""),
            &[&input],
            &[description_out.as_deref().unwrap_or(""), &video_out],
        );
        guard_sidecar(
            description_out.as_deref().unwrap_or(""),
            &[&input],
            &[&video_out],
        );
    }
    let src = a.str("detect_from").unwrap_or("both".into());
    let mut reads: Vec<(&str, bool, &str)> = [
        "chapters_out",
        "description_out",
        "detect_from",
        "min_chapter",
        "max_chapters",
    ]
    .iter()
    .map(|d| (*d, auto, "with --auto-chapters"))
    .collect();
    for d in ["silence_threshold", "silence_min"] {
        reads.push((
            d,
            auto && src != "scenes",
            "with --auto-chapters --from silence or both",
        ));
    }
    reads.push((
        "scene_threshold",
        auto && src != "silence",
        "with --auto-chapters --from scenes or both",
    ));
    refuse_unread(&a, &opts, &reads);
    let clear = a.flag("clear_chapters");
    let chapters_file = a.str("chapters").filter(|c| !c.is_empty());
    let listed = a.list("chapter");
    let ways: Vec<&str> = [
        ("--chapters", chapters_file.is_some()),
        ("--chapter", !listed.is_empty()),
        ("--auto-chapters", auto),
        ("--clear-chapters", clear),
    ]
    .iter()
    .filter(|w| w.1)
    .map(|w| w.0)
    .collect();
    if ways.len() > 1 {
        die(format!(
            "{} exclude each other: each says which chapters the output gets, so give one",
            ways.join(" and ")
        ));
    }
    let min_chapter = a.float("min_chapter").unwrap_or(60.0);
    if min_chapter <= 0.0 {
        die(format!("--min-chapter must be > 0, got {}", g(min_chapter)));
    }
    let max_chapters = a.int("max_chapters").unwrap_or(0);
    if max_chapters < 0 {
        die(format!(
            "--max-chapters must be >= 0 (0 = no cap), got {max_chapters}"
        ));
    }
    let silence_min = a.float("silence_min").unwrap_or(1.5);
    if silence_min < 0.0 {
        die(format!(
            "--silence-min must be 0 or more seconds, got {}",
            g(silence_min)
        ));
    }
    let tags: Vec<(&str, String)> = TAG_KEYS
        .iter()
        .filter_map(|k| a.str(k).map(|v| (*k, v)))
        .collect();
    if ways.is_empty() && tags.is_empty() {
        die(
            "nothing to write: give --chapters FILE, --auto-chapters, --clear-chapters and/or --title/--artist/...",
        );
    }
    if let Some(c) = &chapters_file
        && !Path::new(c).exists()
    {
        die(format!("chapters file {}: {c}", absent_word(c)));
    }

    let meta = probe(&input, Role::Input);
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(video_out_default);
    if abspath(&output) == abspath(&input) {
        die(
            "output must differ from the input (ffmpeg-skill metadata never rewrites a file in place)",
        );
    }
    if let Some(c) = &chapters_file {
        refuse_output_is_input(
            &output,
            std::slice::from_ref(c),
            "the chapter file would be replaced by the output",
        );
    }
    let out_ext = path_suffix(&output).to_lowercase();
    if !ways.is_empty() && !CHAPTER_CONTAINERS.contains(&out_ext.as_str()) {
        let mut sorted = CHAPTER_CONTAINERS.to_vec();
        sorted.sort();
        die(format!(
            "{} container cannot hold chapter markers; write to one of {} (the streams are copied, so choose the matching family: .mp4/.mov/.m4a for MPEG-4, .mkv/.mka/.webm for Matroska)",
            if out_ext.is_empty() { "this" } else { &out_ext },
            sorted.join(", ")
        ));
    }
    let timed = !ways.is_empty() && !clear;
    if timed {
        refuse_still(
            &meta,
            &input,
            "chapters are times in a clip, and a still has none",
        );
    }
    let duration = if timed {
        input_length(&meta, &input)
    } else {
        meta["duration"].as_f64().unwrap_or(0.0)
    };
    let mut chapters = (chapters_file.is_some() || !listed.is_empty())
        .then(|| parse_chapters(chapters_file.as_deref(), &listed, duration));
    let mut notes: Vec<String> = vec![];
    let mut proposal: Option<Value> = None;
    if auto {
        let opt = AutoOpts {
            detect_from: src.clone(),
            silence_threshold: a.float("silence_threshold").unwrap_or(-35.0),
            silence_min,
            scene_threshold: a.float("scene_threshold").unwrap_or(8.0),
            min_chapter,
            max_chapters,
        };
        let (entries, auto_doc) = propose(&opt, &input, &meta, duration, &mut notes);
        chapters = Some(entries);
        proposal = Some(auto_doc);
    }

    let dry_meta = truthy(&meta["dry_run"]);
    let pending_sound =
        dry_meta && AUDIO_MEDIA_EXT.contains(&ext_of(&input).to_lowercase().as_str());
    if AUDIO_MEDIA_EXT.contains(&out_ext.as_str()) && truthy(&meta["video"]) && !pending_sound {
        refuse(
            "input",
            "output_extension_audio_only",
            format!(
                "output {}: {out_ext} holds sound only, and ffmpeg-skill metadata copies every stream of {input}, its picture ({}) included",
                repr(&output),
                py_str(&meta["video"]["codec"])
            ),
            Some("name a video file of the source's container; for the sound alone, ffmpeg-skill cut or ffmpeg-skill audio with an audio extension extracts it".into()),
            json!({"output": output, "extension": out_ext, "encoders": []}),
        );
    }
    let streams = if dry_meta {
        vec![]
    } else {
        non_av_streams(&input)
    };
    refuse_uncopyable_streams(&streams, &input, &output);

    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), input.clone()]);
    let mut tmpdir = None;
    let map_chapters = match &chapters {
        Some(list) => {
            let dir = make_temp_dir("ffskill_meta_");
            let ffmeta = path_join(&dir, "chapters.ffmeta");
            write_ffmetadata(list, &ffmeta);
            cmd.extend(["-i".into(), ffmeta]);
            tmpdir = Some(dir);
            "1"
        }
        None if clear => "-1",
        None => "0",
    };
    cmd.extend(
        [
            "-map",
            "0",
            "-map_metadata",
            "0",
            "-map_chapters",
            map_chapters,
        ]
        .map(String::from),
    );
    cmd.extend(carried_stream_maps(Some(&input), &output, true, false));
    let mut tail: Vec<String> = vec![];
    for (i, c) in chapters.iter().flatten().enumerate() {
        if last_backslash(c) {
            tail.extend([format!("-metadata:c:{i}"), format!("title={}", c.title)]);
        }
    }
    for (k, v) in &tags {
        tail.extend(["-metadata".into(), format!("{k}={v}")]);
        // Existing per-stream comments otherwise override the new global
        // value, including an explicit deletion.
        if matches!(
            out_ext.as_str(),
            ".ogg" | ".opus" | ".oga" | ".ogv" | ".spx" | ".ogx"
        ) {
            tail.extend(["-metadata:s".into(), format!("{k}={v}")]);
        }
    }
    tail.extend(["-c".into(), "copy".into()]);
    if [".mp4", ".mov", ".m4v", ".m4a"].contains(&out_ext.as_str()) {
        tail.extend(["-movflags".into(), "+faststart".into()]);
    }
    tail.push(output.clone());
    let mut aliases = serde_json::Map::new();
    let mut comments = serde_json::Map::new();
    let mut write = |cmd, check| {
        if tags.is_empty() {
            run_ffmpeg(cmd, check)
        } else {
            crate::runner::run_ffmpeg_inspected(cmd, check, &mut |file| {
                verify_tags(file, &tags, &mut aliases, &mut comments)
            })
        }
    };
    let timecode: Vec<&Stream> = streams
        .iter()
        .filter(|s| s.kind == "data" && s.tag == "tmcd")
        .collect();
    if !timecode.is_empty() && [".mp4", ".m4v"].contains(&out_ext.as_str()) {
        let mut first = cmd.clone();
        first.extend(tail.clone());
        let attempt = write(first.clone(), false);
        if attempt.code != 0 {
            fail_if_classified(&attempt, &first);
            let lines: Vec<&str> = attempt
                .stderr
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            let joined = lines[lines.len().saturating_sub(3)..].join(" | ");
            let chars: Vec<char> = joined.chars().collect();
            let error: String = chars[chars.len().saturating_sub(500)..].iter().collect();
            let name = crate::runner::basename(&output);
            record_fallback(
                &format!(
                    "the timecode track could not be copied into {name} ({}); copying again without it, the muxer writes it from the picture's timecode tag",
                    if error.is_empty() {
                        format!("ffmpeg exit {}", attempt.code)
                    } else {
                        error.clone()
                    }
                ),
                "non_av_streams_dropped",
                vec![
                    ("output", json!(output)),
                    ("returncode", json!(attempt.code)),
                    ("error", json!(error)),
                    ("dropped", json!(["data"])),
                ],
            );
            for s in &timecode {
                cmd.extend(["-map".into(), format!("-0:{}", py_str(&s.index))]);
            }
            let mut again = cmd.clone();
            again.extend(tail[..tail.len() - 1].iter().cloned());
            if out_ext == ".m4v" {
                again.extend(["-write_tmcd".into(), "1".into()]);
            }
            again.push(output.clone());
            write(again, true);
        }
    } else {
        cmd.extend(tail);
        write(cmd, true);
    }
    if let Some(d) = tmpdir {
        remove_temp_dir(&d);
    }

    let result = probe(&output, Role::Output);
    let written = result["chapters"].as_array().cloned().unwrap_or_default();
    let dry = st().dry_run;
    if let Some(list) = &chapters
        && !dry
        && written.len() != list.len()
    {
        die_with(
            "output",
            format!(
                "wrote {} chapters but {} were asked for",
                written.len(),
                list.len()
            ),
            DieOpts::default(),
        );
    }
    if clear && !dry && !written.is_empty() {
        die_with(
            "output",
            format!("{} chapters survived --clear-chapters", written.len()),
            DieOpts::default(),
        );
    }
    let mut names: Vec<_> = tags
        .iter()
        .map(|&(k, ref v)| {
            if v.is_empty() {
                format!("{k} removed")
            } else if let Some(other) = aliases.get(k).and_then(Value::as_str) {
                format!("{k} as {other}")
            } else {
                k.to_owned()
            }
        })
        .collect();
    names.sort();
    info(&format!(
        "wrote {output} ({} chapters, tags: {}, streams copied)",
        written.len(),
        if names.is_empty() {
            "unchanged".to_string()
        } else {
            names.join(", ")
        }
    ));
    let mut extra_keys: Vec<(String, Value)> = vec![];
    if !aliases.is_empty() {
        extra_keys.push(("tag_aliases".into(), Value::Object(aliases)));
    }
    if let Some(mut doc) = proposal {
        let files = write_proposal(
            chapters_out.as_deref(),
            description_out.as_deref(),
            doc["chapters"].as_array().cloned().unwrap_or_default(),
        );
        doc["files"] = files;
        extra_keys.push(("auto_chapters".into(), doc));
    }
    if !notes.is_empty() {
        extra_keys.push(("notes".into(), json!(notes)));
    }
    let tags_out = if !comments.is_empty() {
        Value::Object(comments)
    } else if truthy(&result["tags"]) {
        result["tags"].clone()
    } else {
        json!({})
    };
    emit(
        &output,
        vec![
            ("chapters".into(), Value::Array(written)),
            ("tags".into(), tags_out),
            ("streams_copied".into(), json!(true)),
        ]
        .into_iter()
        .chain(extra_keys)
        .collect(),
    );
}
