//! silence: a port of ffmpeg-skill's silence.py. Detects quiet stretches with silencedetect,
//! keeps a margin on each side of speech (--margin, --margin-lead, --margin-tail; none where a
//! silence opens or closes the sound), drops kept pieces shorter than --min-keep, puts each kept
//! bound on the picture's frame grid and re-cuts the kept ranges from the source as
//! `cut.py --segments --accurate` cuts them. --list prints the silences and the kept ranges and
//! writes no media; --edl and --timemap write the kept ranges and the source-to-output time map;
//! --audition writes a small clip of each join; --speech-aware keeps the breaths inside a
//! sentence. Every run measures the level at each cut (cut_points, cut_warnings), tells digital
//! silence from quiet sound, and with no silence found says what --threshold would find one.
//! --keep-moving leaves the silences in which the picture changes (moving.rs).
//! --filler takes the filler words out as well, and the sentence flags treat a pause after the end of
//! a sentence differently, both from measured words: a whisper JSON (--words), or what the speech
//! model of this machine hears (--transcribe, heard.rs; 4.x called a program somebody had installed).
//! --profile holds the edit to a pacing profile, --protect-ranges keeps what may not be cut, and
//! --extract-profile measures a profile from --references.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{
    PROBED_AUDIO, display_size, guard_sidecar, input_length, probe_soft, run_analysis, sound_clock,
    write_sidecar,
};
use crate::args::{
    Opt, Parsed, Ty, Val, apply_common, choice, common, opt, parse_opts, refuse_unread,
};
use crate::audition::{self, Audition, write_auditions, write_staged};
use crate::cutting::{self, is_audio_output, join_from_source, os_path_join, own_end};
use crate::decision::{
    X264_PRESETS, default_output, file_origin, fmt_secs, frame_rate, grid_at_or_after,
    stream_starts, truthy,
};
use crate::emit::{emit, emit_none, print_json};
use crate::probe::{Role, probe};
use crate::py::{g, repr};
use crate::round_to;
use crate::runner::{
    check_existing_output, check_output_path, make_temp_dir, refuse_output_is_input,
    refuse_unwritten_output, remove_temp_dir, require_tool, same_file,
};
use crate::state::{die, info, parse_py_float, refuse, st, warn};
use serde_json::{Map, Value, json};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

mod spoken;

const TOOL: &str = "silence";
const CUT_LEVEL_WINDOW: f64 = 0.05;
const CUT_SOUND_MARGIN_DB: f64 = 10.0;
const CUT_LEVEL_RATE: i64 = 8000;
const CUT_LEVEL_CHANNELS: usize = 2;
const DIGITAL_SILENCE_DB: f64 = -90.0;
const BREATH_FLOOR: f64 = 0.12;
const SOUND_EDGE: f64 = 0.05;
const INF: f64 = f64::INFINITY;

type Span = (f64, f64);

pub fn options() -> Vec<Opt> {
    let filler_langs = [
        "auto", "de", "en", "es", "fr", "it", "ja", "ko", "nl", "pl", "pt", "ru", "tr", "zh",
    ];
    let engines = [
        "auto",
        "parakeet-mlx",
        "parakeet.cpp",
        "whisper.cpp",
        "faster-whisper",
        "openai-whisper",
    ];
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--threshold"],
            "threshold",
            Ty::Float,
            "silence level in dBFS (default -35; use -40 to -45 for quiet rooms)",
            Val::Float(-35.0),
        ),
        opt(
            &["--min-silence", "--min-duration"],
            "min_silence",
            Ty::Seconds,
            "the min duration of a pause: only remove gaps at least this long in seconds (default 0.6)",
            Val::Float(0.6),
        ),
        opt(
            &["--margin", "--padding"],
            "margin",
            Ty::Seconds,
            "the padding: seconds of silence to keep on each side of speech (default 0.2; 0.15 before 2.22)",
            Val::Float(0.2),
        ),
        opt(
            &["--margin-lead"],
            "margin_lead",
            Ty::Seconds,
            "seconds of silence to keep before speech starts, when it should differ from --margin (default: --margin)",
            Val::None,
        ),
        opt(
            &["--margin-tail"],
            "margin_tail",
            Ty::Seconds,
            "seconds of silence to keep after speech ends, when it should differ from --margin (default: --margin); a speaker whose last syllable trails off needs more here than before the next word",
            Val::None,
        ),
        opt(
            &["--sentence-min-silence"],
            "sentence_min_silence",
            Ty::Seconds,
            "for a silence after a word that ends a sentence, remove it only when it is at least this long, instead of --min-silence. Needs --words or --transcribe: a sentence end is the transcript's punctuation",
            Val::None,
        ),
        opt(
            &["--sentence-margin-tail"],
            "sentence_margin_tail",
            Ty::Float,
            "for a silence after a word that ends a sentence, keep this much after the speech instead of --margin-tail. Needs --words or --transcribe",
            Val::None,
        ),
        opt(
            &["--min-keep"],
            "min_keep",
            Ty::Float,
            "drop kept pieces shorter than this (default 0.2)",
            Val::Float(0.2),
        ),
        opt(
            &["--speech-aware"],
            "speech_aware",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--list"], "list", Ty::Flag, "", Val::Bool(false)),
        opt(&["--edl"], "edl", Ty::Str, "", Val::None),
        opt(&["--timemap"], "timemap", Ty::Str, "", Val::None),
        opt(&["--audition"], "audition", Ty::Str, "", Val::None),
        opt(
            &["--audition-seconds"],
            "audition_seconds",
            Ty::Seconds,
            "--audition: seconds on each side of a join, 0.5..10 (default 2)",
            Val::None,
        ),
        opt(&["--filler"], "filler", Ty::Flag, "", Val::Bool(false)),
        Opt {
            choices: Some(filler_langs.to_vec()),
            ..opt(
                &["--filler-lang"],
                "filler_lang",
                Ty::Str,
                "",
                Val::Str("auto".into()),
            )
        },
        opt(&["--filler-words"], "filler_words", Ty::Str, "", Val::None),
        opt(&["--filler-extra"], "filler_extra", Ty::Str, "", Val::None),
        opt(&["--filler-keep"], "filler_keep", Ty::Str, "", Val::None),
        opt(
            &["--filler-pad"],
            "filler_pad",
            Ty::Seconds,
            "seconds trimmed either side of a filler word (default 0.02; 0 with --transcribe, whose words end where their sound does)",
            Val::None,
        ),
        opt(&["--words"], "words", Ty::Str, "", Val::None),
        opt(
            &["--transcribe"],
            "transcribe",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        Opt {
            choices: Some(engines.to_vec()),
            ..opt(&["--engine"], "engine", Ty::Str, "", Val::None)
        },
        opt(&["--model"], "model", Ty::Str, "", Val::None),
        opt(
            &["--filler-list"],
            "filler_list",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--max-cuts"],
            "max_cuts",
            Ty::Int,
            "refuse to render above this many removal ranges (default 400): that many cuts usually means --threshold, --min-silence or the filler list is catching speech. --list and --filler-list report them without the limit",
            Val::Int(400),
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--keep-moving"],
            "keep_moving",
            Ty::Flag,
            "leave a silence in when the picture changes in it: what a click shows on a screen recording. Somebody in front of a camera always moves, so there nearly every pause stays",
            Val::Bool(false),
        ),
        opt(&["--profile"], "profile", Ty::Str, "", Val::None),
        opt(
            &["--protect-ranges"],
            "protect_ranges",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(
            &["--extract-profile"],
            "extract_profile",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--references"], "references", Ty::Several, "", Val::None),
    ];
    o.extend(common(18));
    o
}

fn r3(x: f64) -> f64 {
    round_to(x, 3)
}

fn end_json(e: f64) -> Value {
    if e == INF { Value::Null } else { json!(r3(e)) }
}

fn sort_spans(v: &mut [Span]) {
    v.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    });
}

/// Python's max(a, b): `a` unless `b` is greater.
fn pmax(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// Python's min(a, b): `a` unless `b` is smaller.
fn pmin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// merge_spans(spans): sorted and coalesced.
fn merge_spans(spans: &[Span]) -> Vec<Span> {
    let mut sorted = spans.to_vec();
    sort_spans(&mut sorted);
    let mut out: Vec<Span> = vec![];
    for (s, e) in sorted {
        if let Some(last) = out.last_mut()
            && s <= last.1
        {
            last.1 = pmax(last.1, e);
            continue;
        }
        out.push((s, e));
    }
    out
}

/// speech_aware_silences(): (sentence-boundary silences, breaths kept).
fn speech_aware_silences(path: &str, threshold: f64, min_silence: f64) -> (Vec<Span>, Vec<Span>) {
    let floor = pmin(BREATH_FLOOR, min_silence);
    let fine = crate::analysis::detect_silences(path, threshold, floor);
    let (mut boundaries, mut breaths) = (vec![], vec![]);
    for (s, e) in fine {
        let length = if e != INF { e - s } else { INF };
        if length >= min_silence {
            boundaries.push((s, e));
        } else {
            breaths.push((s, e));
        }
    }
    (boundaries, breaths)
}

/// sound_span(meta, duration): where the sound starts and ends on the file's clock.
fn sound_span(meta: &Value, duration: f64) -> Span {
    let a0 = stream_starts(meta).1;
    let end = own_end(&meta["audio"]);
    (
        a0,
        match end {
            Some(e) => e - file_origin(meta),
            None => duration,
        },
    )
}

/// inside_margin(): each silence with a margin kept on both sides.
fn inside_margin(
    silences: &[Span],
    duration: f64,
    margin: f64,
    lead: f64,
    sound: Span,
) -> Vec<Span> {
    let mut out = vec![];
    for &(s, e) in silences {
        let opens = s <= sound.0 + SOUND_EDGE;
        let closes = e == INF || e >= sound.1 - SOUND_EDGE;
        let a = if opens { 0.0 } else { s + margin };
        let b = if closes {
            duration
        } else {
            pmin(duration, e - lead)
        };
        if b > a {
            out.push((a, b));
        }
    }
    out
}

/// keep_ranges(silences, duration, margin=0, min_keep)
fn keep_ranges(silences: &[Span], duration: f64, min_keep: f64) -> Vec<Span> {
    let margin = 0.0;
    let mut sorted = silences.to_vec();
    sort_spans(&mut sorted);
    let mut keeps = vec![];
    let mut cursor = 0.0;
    for (s, e) in sorted {
        if e != INF && e - margin <= s + margin {
            continue;
        }
        let s_adj = pmax(cursor, s + margin);
        if s_adj - cursor >= min_keep {
            keeps.push((cursor, s_adj));
        }
        cursor = pmax(
            cursor,
            if e != INF {
                pmin(duration, e - margin)
            } else {
                duration
            },
        );
    }
    if duration - cursor >= min_keep {
        keeps.push((cursor, duration));
    }
    keeps
}

/// rendered_ranges(): with a picture, each bound on its nearest frame time.
fn rendered_ranges(keeps: &[Span], meta: &Value, duration: f64, video_out: bool) -> Vec<Span> {
    let rate = if video_out { frame_rate(meta) } else { 0.0 };
    if rate == 0.0 {
        return keeps.to_vec();
    }
    let v0 = stream_starts(meta).0;
    let snap = |t: f64| -> f64 {
        let t = v0 + ((t - v0) * rate).round_ties_even() / rate;
        pmin(
            if t >= 0.0 {
                t
            } else {
                grid_at_or_after(0.0, v0, rate)
            },
            duration,
        )
    };
    keeps
        .iter()
        .map(|&(s, e)| (snap(s), snap(e)))
        .filter(|(a, b)| b > a)
        .collect()
}

fn edl_time(t: f64, on_frames: bool) -> String {
    if on_frames {
        format!("{:.3}", (t * 1000.0 + 1e-6).floor() / 1000.0)
    } else {
        format!("{t:.3}")
    }
}

struct TimeMap {
    kept: Vec<Value>,
    removed: Vec<Value>,
}

impl TimeMap {
    fn json(&self) -> Value {
        json!({"kept": self.kept, "removed": self.removed})
    }
}

fn time_map(keeps: &[Span], duration: f64) -> TimeMap {
    let (mut kept, mut removed) = (vec![], vec![]);
    let (mut out, mut prev) = (0.0, 0.0);
    for &(s, e) in keeps {
        if s - prev > 0.0005 {
            removed.push(
                json!({"source_start": r3(prev), "source_end": r3(s), "output_time": r3(out)}),
            );
        }
        kept.push(json!({"source_start": r3(s), "source_end": r3(e),
                         "output_start": r3(out), "output_end": r3(out + (e - s))}));
        out += e - s;
        prev = e;
    }
    if duration - prev > 0.0005 {
        removed.push(
            json!({"source_start": r3(prev), "source_end": r3(duration), "output_time": r3(out)}),
        );
    }
    TimeMap { kept, removed }
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn write_time_map(path: &str, tm: &TimeMap) {
    let text = if crate::runner::ext_of(path).to_lowercase() == ".csv" {
        let mut rows = vec!["type,source_start,source_end,output_start,output_end".to_string()];
        for k in &tm.kept {
            rows.push(format!(
                "kept,{:.3},{:.3},{:.3},{:.3}",
                f(&k["source_start"]),
                f(&k["source_end"]),
                f(&k["output_start"]),
                f(&k["output_end"])
            ));
        }
        for r in &tm.removed {
            rows.push(format!(
                "removed,{:.3},{:.3},{:.3},{:.3}",
                f(&r["source_start"]),
                f(&r["source_end"]),
                f(&r["output_time"]),
                f(&r["output_time"])
            ));
        }
        rows.join("\n") + "\n"
    } else {
        crate::pretty(&tm.json()) + "\n"
    };
    write_staged(path, &text);
}

/// cut_levels(): the RMS level around every cut, in dBFS; None when the decode fails.
fn cut_levels(path: &str, tm: &TimeMap, duration: f64, fillers: &[Span]) -> Option<Vec<Value>> {
    let on_word = |t: f64| {
        let w = CUT_LEVEL_WINDOW;
        fillers.iter().any(|(s, e)| s - w <= t && t <= e + w)
    };
    let mut points: Vec<(f64, f64, &str)> = vec![];
    for r in &tm.removed {
        for (t, edge) in [(f(&r["source_start"]), "out"), (f(&r["source_end"]), "in")] {
            if (edge == "out" && t <= 0.0005) || (edge == "in" && t >= duration - 0.0005) {
                continue;
            }
            points.push((t, f(&r["output_time"]), edge));
        }
    }
    if points.is_empty() {
        return Some(vec![]);
    }
    let channels = CUT_LEVEL_CHANNELS;
    let half = (CUT_LEVEL_WINDOW * CUT_LEVEL_RATE as f64) as i64;
    let frame = 2 * channels;
    let tmp = make_temp_dir("silence-levels-");
    let raw = crate::os::path_join(&tmp, "pcm.s16le");
    let cmd: Vec<String> = vec![
        require_tool("ffmpeg"),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-copyts".into(),
        "-i".into(),
        path.to_string(),
        "-map".into(),
        format!("0:{PROBED_AUDIO}"),
        "-vn".into(),
        "-af".into(),
        sound_clock(&probe_soft(path), 0.0, true),
        "-ac".into(),
        channels.to_string(),
        "-ar".into(),
        CUT_LEVEL_RATE.to_string(),
        "-f".into(),
        "s16le".into(),
        "-y".into(),
        raw.clone(),
    ];
    let out = run_analysis(cmd, false, false);
    let mut file = std::fs::File::open(&raw).ok();
    let size = file.as_ref().and_then(|f| f.metadata().ok());
    let size = size.map_or(0, |m| m.len());
    if out.code != 0 || size == 0 {
        remove_temp_dir(&tmp);
        return None;
    }
    let mut res = vec![];
    for (t, ot, edge) in points {
        let first = 0i64.max((t * CUT_LEVEL_RATE as f64).round_ties_even() as i64 - half) as usize;
        // only what stands around the cut is read: the sound of a long recording is large
        let mut data = vec![];
        let read = file.as_mut().map(|f| {
            f.seek(SeekFrom::Start((first * frame) as u64))?;
            f.take(2 * half as u64 * frame as u64)
                .read_to_end(&mut data)
        });
        if !matches!(read, Some(Ok(_))) {
            remove_temp_dir(&tmp);
            return None;
        }
        let chunk = &data[..];
        let chunk = &chunk[..chunk.len() / frame * frame];
        let block: Vec<i64> = chunk
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as i64)
            .collect();
        let mut level = Value::Null;
        if !block.is_empty() {
            let n = block.len() / channels;
            let mut peak: Option<f64> = None;
            for c in 0..channels {
                let sum: i64 = block.iter().skip(c).step_by(channels).map(|x| x * x).sum();
                let v = (sum as f64 / n as f64).sqrt();
                peak = Some(match peak {
                    Some(p) => pmax(p, v),
                    None => v,
                });
            }
            let peak = peak.unwrap() / 32768.0;
            if peak > 0.0 {
                level = json!(round_to(20.0 * peak.log10(), 1));
            }
        }
        let mut entry =
            json!({"source_time": r3(t), "output_time": r3(ot), "edge": edge, "rms_dbfs": level});
        if on_word(t) {
            entry["filler"] = json!(true);
        }
        res.push(entry);
    }
    remove_temp_dir(&tmp);
    Some(res)
}

/// silence_kinds(): which silences are digital silence and which quiet sound.
fn silence_kinds(
    path: &str,
    silences: &[Span],
    duration: f64,
    threshold: f64,
) -> Vec<(String, Value)> {
    if silences.is_empty() || st().dry_run {
        return vec![];
    }
    let digital: Vec<Span> = crate::analysis::detect_silences(path, DIGITAL_SILENCE_DB, 0.02)
        .into_iter()
        .map(|(s, e)| (s, if e == INF { duration } else { e }))
        .collect();
    let mut labels = vec![];
    let (mut dn, mut ds, mut bn, mut bs) = (0i64, 0.0f64, 0i64, 0.0f64);
    for &(s, e) in silences {
        let e = if e == INF { duration } else { e };
        let span = pmax(e - s, 1e-9);
        let mut covered = 0.0;
        for &(a, b) in &digital {
            covered += pmax(0.0, pmin(e, b) - pmax(s, a));
        }
        if covered / span >= 0.99 {
            labels.push("digital");
            dn += 1;
            ds += e - s;
        } else {
            labels.push("below_threshold");
            bn += 1;
            bs += e - s;
        }
    }
    vec![
        ("silence_kinds".into(), json!(labels)),
        (
            "silence_breakdown".into(),
            json!({"digital": {"count": dn, "seconds": r3(ds), "level_db": DIGITAL_SILENCE_DB},
                   "below_threshold": {"count": bn, "seconds": r3(bs), "level_db": threshold}}),
        ),
    ]
}

/// The quietest stretch's peak, for the hint of a run that found no silence.
fn no_silence_hint(input: &str, meta: &Value, threshold: f64, min_silence: f64) -> String {
    let cmd: Vec<String> = [
        require_tool("ffmpeg").as_str(),
        "-hide_banner",
        "-nostdin",
        "-i",
        input,
        "-map",
        &format!("0:{PROBED_AUDIO}"),
        "-vn",
        "-af",
        "asetnsamples=n=1024,astats=metadata=1:reset=1,ametadata=print:key=lavfi.astats.Overall.Peak_level:file=-",
        "-f",
        "null",
        "-",
    ]
    .map(String::from)
    .to_vec();
    let found = run_analysis(cmd, false, false);
    let mut peaks: Vec<f64> = vec![];
    for line in crate::analysis::py_splitlines(&found.stdout) {
        if line.contains("Peak_level=") {
            let part = line.split('=').nth(1).unwrap_or("");
            peaks.extend(parse_py_float(part.trim()));
        }
    }
    let rate = meta["audio"]["sample_rate"]
        .as_f64()
        .filter(|r| *r != 0.0)
        .unwrap_or(48000.0);
    let x = min_silence * rate / 1024.0;
    let k = (x.ceil() as i64).max(1) as usize;
    let mut quiet = INF;
    let mut any = false;
    if peaks.len() >= k {
        for i in 0..=(peaks.len() - k) {
            let mut m = peaks[i];
            for p in &peaks[i + 1..i + k] {
                m = pmax(m, *p);
            }
            if !any {
                quiet = m;
                any = true;
            } else {
                quiet = pmin(quiet, m);
            }
        }
    }
    let head = format!(
        "no passage sits below {} dBFS for {}s; ",
        g(threshold),
        g(min_silence)
    );
    if quiet.is_finite() {
        let suggest = (-5i64).min((quiet + 3.0).ceil() as i64);
        format!(
            "{head}the quietest {}s peaks at {quiet:.1} dBFS. --threshold {suggest} takes the pauses at that level (see them with --list); if that is speech, there are no pauses to cut",
            g(min_silence)
        )
    } else {
        format!("{head}try a higher --threshold (e.g. -25) or a shorter --min-silence")
    }
}

fn audition_plan(
    held: &[Span],
    tm: &TimeMap,
    seconds: f64,
    fps: f64,
    adir: &str,
    ext: &str,
) -> Vec<Audition> {
    let mut out: Vec<Audition> = vec![];
    for k in 0..held.len().saturating_sub(1) {
        let ((s0, e0), (s1, e1)) = (held[k], held[k + 1]);
        if s1 - e0 <= 0.0005 {
            continue;
        }
        let (mut lead, mut tail) = (pmin(seconds, e0 - s0), pmin(seconds, e1 - s1));
        if fps != 0.0 {
            lead = (lead * fps + 1e-6).floor() / fps;
            tail = (tail * fps + 1e-6).floor() / fps;
        }
        let n = out.len();
        let source = vec![(e0 - lead, e0), (s1, s1 + tail)];
        let mut entry = Map::new();
        entry.insert("cut_index".into(), json!(n));
        entry.insert("source_out".into(), json!(r3(e0)));
        entry.insert("source_in".into(), json!(r3(s1)));
        entry.insert("output_t".into(), tm.kept[k]["output_end"].clone());
        entry.insert(
            "clip".into(),
            json!(os_path_join(adir, &format!("cut_{n:03}{ext}"))),
        );
        entry.insert(
            "clip_source".into(),
            json!(
                source
                    .iter()
                    .map(|(a, b)| json!([a, b]))
                    .collect::<Vec<_>>()
            ),
        );
        entry.insert("join_at".into(), json!(r3(lead)));
        entry.insert("duration".into(), Value::Null);
        entry.insert("audio".into(), Value::Null);
        out.push(Audition { entry, source });
    }
    out
}

fn arg_str(a: &Parsed, k: &str) -> Option<String> {
    a.str(k).filter(|s| !s.is_empty())
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &[]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let input = a.input.clone();
    let output_arg = a.str("output");
    let edl = a.str("edl");
    let timemap = a.str("timemap");
    let audition = a.str("audition");
    let audition_seconds = a.float("audition_seconds");
    let words = arg_str(&a, "words");
    let filler_words = arg_str(&a, "filler_words");
    let list = a.flag("list");
    let filler = a.flag("filler");
    let filler_list = a.flag("filler_list");
    let transcribe = a.flag("transcribe");
    let speech_aware = a.flag("speech_aware");
    let keep_moving = a.flag("keep_moving");
    let threshold = a.float("threshold").unwrap();
    let min_silence = a.float("min_silence").unwrap();
    let margin = a.float("margin").unwrap();
    let min_keep = a.float("min_keep").unwrap();
    let max_cuts = a.int("max_cuts").unwrap();
    let pacing = a.flag("extract_profile")
        || !a.list("references").is_empty()
        || arg_str(&a, "profile").is_some()
        || arg_str(&a, "protect_ranges").is_some();

    if audition_seconds.is_some() && audition.as_deref().is_none_or(str::is_empty) {
        die("--audition-seconds sizes the --audition clips: pass --audition DIR as well");
    }
    let audition = audition.filter(|s| !s.is_empty());
    if audition.is_some() && (filler_list || pacing) {
        die(
            "--audition writes clips of the cut's joins; --filler-list, --profile, --protect-ranges and --extract-profile make no such cut here",
        );
    }
    if keep_moving && pacing {
        die(
            "--keep-moving keeps silences of a cut by --threshold; --profile, --protect-ranges and --extract-profile find their own pauses",
        );
    }
    if let Some(d) = &audition
        && !Path::new(d).is_dir()
    {
        refuse(
            "input",
            "output_dir_missing",
            format!(
                "--audition {} is not an existing directory; create it first (this tool never creates directories)",
                repr(d)
            ),
            None,
            json!({"output": d, "directory": d}),
        );
    }
    if pacing {
        return crate::pacing_cut::cut(&a);
    }
    let timemap = timemap.filter(|s| !s.is_empty());
    let edl = edl.filter(|s| !s.is_empty());
    let mut side_inputs: Vec<String> = vec![input.clone()];
    side_inputs.extend(words.iter().cloned());
    side_inputs.extend(filler_words.iter().cloned());
    if let Some(tmap) = &timemap {
        let ext = crate::runner::ext_of(tmap).to_lowercase();
        if ext != ".json" && ext != ".csv" {
            die(format!("--timemap must end in .json or .csv: {tmap}"));
        }
        check_output_path(std::slice::from_ref(tmap));
        refuse_output_is_input(tmap, &side_inputs, "the result would replace the source");
        for (flag, other) in [("-o", &output_arg), ("--edl", &edl)] {
            if let Some(o) = other
                && !o.is_empty()
                && same_file(o, tmap)
            {
                refuse(
                    "input",
                    "timemap_path_taken",
                    format!(
                        "--timemap {tmap} is the same file as {flag}; give the map its own path"
                    ),
                    None,
                    json!({"timemap": tmap, "flag": flag, "path": o}),
                );
            }
        }
        check_existing_output(std::slice::from_ref(tmap));
    }
    let media_out: Option<String> = if list || filler_list {
        None
    } else {
        Some(
            output_arg
                .clone()
                .filter(|o| !o.is_empty())
                .unwrap_or_else(|| default_output(&input, "tight")),
        )
    };
    let word_inputs: Vec<&str> = [words.as_deref(), filler_words.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let mut guard_inputs: Vec<&str> = vec![&input];
    guard_inputs.extend(word_inputs.iter().copied());
    if let Some(e) = &edl {
        guard_sidecar(e, &guard_inputs, &[media_out.as_deref().unwrap_or("")]);
    }
    if let Some(m) = &media_out {
        let wi: Vec<String> = word_inputs.iter().map(|s| s.to_string()).collect();
        refuse_output_is_input(m, &wi, "the result would replace the source");
        refuse_unwritten_output(m);
    }

    if !margin.is_finite() || margin < 0.0 {
        die(format!(
            "--margin must be a finite number of seconds, 0 or more (got {})",
            g(margin)
        ));
    }
    if min_silence < 0.0 {
        die(format!(
            "--min-silence must be 0 or more seconds, got {}",
            g(min_silence)
        ));
    }
    for (flag, dest) in [
        ("--margin-lead", "margin_lead"),
        ("--margin-tail", "margin_tail"),
    ] {
        if let Some(v) = a.float(dest)
            && (!v.is_finite() || v < 0.0)
        {
            die(format!(
                "{flag} must be a finite number of seconds, 0 or more (got {})",
                g(v)
            ));
        }
    }
    let tail = a.float("margin_tail").unwrap_or(margin);
    let lead = a.float("margin_lead").unwrap_or(margin);
    let by_sentence =
        a.float("sentence_min_silence").is_some() || a.float("sentence_margin_tail").is_some();
    for (flag, dest) in [
        ("--sentence-min-silence", "sentence_min_silence"),
        ("--sentence-margin-tail", "sentence_margin_tail"),
    ] {
        if let Some(v) = a.float(dest)
            && (!v.is_finite() || v < 0.0)
        {
            die(format!(
                "{flag} must be a finite number of seconds, 0 or more (got {})",
                g(v)
            ));
        }
    }
    if by_sentence && speech_aware {
        die(
            "--speech-aware and the sentence flags answer the same question two ways: --speech-aware takes a pause of --min-silence or longer as a sentence boundary, --sentence-min-silence and --sentence-margin-tail take the transcript's punctuation. Pass one of them.",
        );
    }
    if by_sentence && words.is_none() && !transcribe {
        die(
            "--sentence-min-silence and --sentence-margin-tail need word timings: pass --words transcript.json (a whisper JSON with word timestamps) or --transcribe. A sentence end is read from the transcript's punctuation; a pause's length does not say where one is.",
        );
    }
    if a.float("filler_pad").unwrap_or(0.0) < 0.0 {
        die(
            "--filler-pad cannot be negative: a negative pad turns each word's span inside out (end before start) and the span is then silently dropped, so nothing is removed",
        );
    }
    if max_cuts < 1 {
        die("--max-cuts must be at least 1");
    }
    let asr = transcribe && (filler || by_sentence) && words.is_none();
    let mut reads: Vec<(&str, bool, &str)> = vec![
        (
            "words",
            filler || by_sentence,
            "with --filler or a --sentence-* flag",
        ),
        (
            "transcribe",
            (filler || by_sentence) && words.is_none(),
            "with --filler or a --sentence-* flag, and without --words (which it would replace)",
        ),
        (
            "keep_moving",
            !filler || speech_aware || by_sentence,
            "where silences are taken out (--filler alone takes none)",
        ),
        ("engine", asr, "with --transcribe"),
        ("model", asr, "with --transcribe"),
    ];
    for d in [
        "filler_lang",
        "filler_words",
        "filler_extra",
        "filler_keep",
        "filler_pad",
        "filler_list",
    ] {
        reads.push((d, filler, "with --filler"));
    }
    refuse_unread(&a, &opts, &reads);
    let meta = probe(&input, Role::Input);
    if !truthy(&meta["audio"]) {
        die("input has no audio stream to analyse");
    }
    if keep_moving && !truthy(&meta["video"]) {
        die("--keep-moving looks at the picture, and this input has none");
    }
    let duration = input_length(&meta, &input);
    let sound = sound_span(&meta, duration);
    let sentence_min = a.float("sentence_min_silence").unwrap_or(min_silence);
    let sentence_tail = a.float("sentence_margin_tail").unwrap_or(tail);
    // --filler alone takes no pause out
    let filler_only = filler && !speech_aware && !by_sentence;
    let mut breaths: Vec<Span> = vec![];
    let mut silences: Vec<Span> = if speech_aware {
        let (s, b) = speech_aware_silences(&input, threshold, min_silence);
        breaths = b;
        s
    } else if filler_only {
        vec![]
    } else {
        let least = if by_sentence {
            pmin(min_silence, sentence_min)
        } else {
            min_silence
        };
        crate::analysis::detect_silences(&input, threshold, least)
    };
    let (fillers, said) = filler.then(|| spoken::fillers(&a, &input, &meta)).unzip();
    let filler_spans = fillers.as_ref().map_or(&[][..], |x| &x.spans[..]);
    let mut positions: Vec<&str> = vec![];
    let mut sentence = None;
    if by_sentence {
        let said = spoken::for_sentences(&a, &input, said);
        let ends = said.words.iter().filter(|w| spoken::ends_sentence(&w.word));
        let marked = ends.count();
        let found = spoken::positions(&silences, &said.words, duration);
        let long = |((s, e), at): &(&Span, &str)| {
            let least = if *at == "sentence_end" {
                sentence_min
            } else {
                min_silence
            };
            (if *e == INF { duration } else { *e }) - s >= least
        };
        (silences, positions) = silences.iter().zip(found).filter(long).unzip();
        sentence = Some(json!({
            "min_silence": sentence_min, "margin_tail": sentence_tail, "source": said.source,
            "word_timings": said.words.len(), "sentence_end_words": marked,
            "silences": positions.iter().filter(|p| **p == "sentence_end").count(),
        }));
        if marked == 0 {
            warn(
                "the transcript has no sentence-final punctuation, so no silence was taken as a sentence end: every silence used --min-silence and --margin-tail",
                "sentence_ends_not_found",
                vec![],
            );
        }
    }
    // each silence and what goes of it: the margins stay
    let own = |(i, span): (usize, &Span)| {
        let tail = if positions.get(i) == Some(&"sentence_end") {
            sentence_tail
        } else {
            tail
        };
        let goes = inside_margin(&[*span], duration, tail, lead, sound);
        goes.first().map(|q| (*span, *q))
    };
    let mut cuts: Vec<(Span, Span)> = silences.iter().enumerate().filter_map(own).collect();
    let mut moved = vec![];
    if keep_moving && Path::new(&input).exists() {
        let whole = |(s, q): &(Span, Span)| (pmin(s.0, q.0), pmax(pmin(s.1, duration), q.1));
        let found = crate::moving::moving(&input, &cuts.iter().map(whole).collect::<Vec<_>>())
            .unwrap_or_else(|| die("--keep-moving: the picture of this input could not be read"));
        let mut stays = found.iter().map(Option::is_some);
        cuts.retain(|_| stays.next() != Some(true));
        moved = found.into_iter().flatten().collect();
    }
    let quiet: Vec<Span> = cuts.iter().map(|c| c.1).collect();
    let video_out = truthy(&meta["video"]) && !is_audio_output(output_arg.as_deref().unwrap_or(""));
    let kept_of = |out: &[Span]| {
        let keeps = keep_ranges(&merge_spans(out), duration, min_keep);
        let held = rendered_ranges(&keeps, &meta, duration, video_out);
        let kept: f64 = held.iter().fold(0.0, |acc, (s, e)| acc + (e - s));
        (keeps, held, kept)
    };
    let (keeps, held, kept) = kept_of(&[&quiet[..], filler_spans].concat());
    let removed = pmax(0.0, duration - kept);
    let silence_only = if filler {
        pmax(0.0, duration - kept_of(&quiet).2)
    } else {
        removed
    };
    let kinds = silence_kinds(&input, &silences, duration, threshold);
    let mut summary = Map::new();
    summary.insert(
        "silences".into(),
        json!(
            silences
                .iter()
                .map(|(s, e)| json!([r3(*s), end_json(*e)]))
                .collect::<Vec<_>>()
        ),
    );
    summary.insert(
        "keep".into(),
        json!(
            held.iter()
                .map(|(s, e)| json!([r3(*s), r3(*e)]))
                .collect::<Vec<_>>()
        ),
    );
    summary.insert("input_duration".into(), json!(r3(duration)));
    summary.insert("kept_duration".into(), json!(r3(kept)));
    summary.insert("removed_seconds".into(), json!(r3(silence_only)));
    if !filler_only {
        summary.insert("margins".into(), json!({"lead": lead, "tail": tail}));
    }
    if keep_moving {
        let one = |m: &crate::moving::Moving| json!({"start": r3(m.from), "end": r3(m.to), "changes_at": r3(m.at), "changed_part": r3(m.part)});
        summary.insert(
            "kept_moving".into(),
            json!(moved.iter().map(one).collect::<Vec<_>>()),
        );
        info(&format!(
            "--keep-moving: {} silence(s) stay, the picture changes in them",
            moved.len()
        ));
    }
    if let Some(s) = sentence {
        summary.insert("silence_positions".into(), json!(positions));
        summary.insert("sentence".into(), s);
    }
    for (k, v) in kinds {
        summary.insert(k, v);
    }
    if speech_aware {
        let secs: f64 = breaths
            .iter()
            .filter(|(_, e)| *e != INF)
            .fold(0.0, |acc, (s, e)| acc + (e - s));
        summary.insert(
            "speech_aware".into(),
            json!({"min_silence": min_silence, "floor": pmin(BREATH_FLOOR, min_silence),
                   "breaths_kept": breaths.len(), "breaths_kept_seconds": r3(secs),
                   "breaths": breaths.iter().map(|(s, e)| json!([r3(*s), end_json(*e)])).collect::<Vec<_>>()}),
        );
        info(&format!(
            "--speech-aware: {} breath(s) kept ({:.2}s), {} sentence-boundary silence(s) cut",
            breaths.len(),
            r3(secs),
            silences.len()
        ));
    }
    if let Some(x) = &fillers {
        summary.insert("filler".into(), Value::Object(x.block.clone()));
        summary.insert("removed_seconds_total".into(), json!(r3(removed)));
        info(&format!(
            "--filler: {} filler word(s), {:.2}s, from {} word timings ({}, list {})",
            x.block["removed_count"],
            f(&x.block["removed_seconds"]),
            x.block["word_timings"],
            x.block["lang"].as_str().unwrap_or(""),
            x.block["list"].as_str().unwrap_or("")
        ));
        for w in x.block["warnings"].as_array().into_iter().flatten() {
            warn(w.as_str().unwrap_or(""), "filler_removal_caution", vec![]);
        }
    }
    if filler_only {
        info(&format!(
            "--filler only (no --speech-aware): skipping generic silence detection, keeping {} range(s): {kept:.2}s of {duration:.2}s (removing {removed:.2}s, filler only)",
            keeps.len()
        ));
    } else {
        info(&format!(
            "{} silences, keeping {} ranges: {kept:.2}s of {duration:.2}s (removing {removed:.2}s)",
            silences.len(),
            keeps.len()
        ));
    }
    let dry = st().dry_run;
    let input_pending = dry && !Path::new(&input).exists();
    if silences.is_empty() && !filler_only && !input_pending {
        let hint = no_silence_hint(&input, &meta, threshold, min_silence);
        info(&format!("hint: {hint}"));
        summary.insert("hint".into(), json!(hint));
    }

    let tm = time_map(&held, duration);
    let cuts = tm.removed.len() as i128;
    if cuts > max_cuts && !(list || filler_list) {
        die(format!(
            "{cuts} removal ranges is above --max-cuts {max_cuts}: that many cuts usually means --threshold, --min-silence or the filler list is catching speech. Check them with --list, then raise --max-cuts if you mean it, or use --min-silence/--filler-pad to merge the short ones."
        ));
    }
    // the joins sit in the quiet that --margin keeps, but the next word begins where a filler ended
    let soft = fillers.as_ref().is_some_and(|x| x.heard);
    cutting::g().declick = if soft { 0.008 } else { 0.0 };
    let mut auditions: Vec<Audition> = vec![];
    let mut audition_doc: Option<(Map<String, Value>, String, Option<i64>)> = None;
    if let Some(adir) = &audition {
        let ext = if video_out { ".mp4" } else { ".m4a" };
        let secs = audition_seconds.filter(|s| *s != 0.0).unwrap_or(2.0);
        auditions = audition_plan(
            &held,
            &tm,
            secs,
            if video_out { frame_rate(&meta) } else { 0.0 },
            adir,
            ext,
        );
        let index = os_path_join(adir, "index.json");
        if auditions.len() as i128 > max_cuts {
            die(format!(
                "{} audition clips is above --max-cuts {max_cuts}; check the cuts with --list, then raise --max-cuts if you mean it",
                auditions.len()
            ));
        }
        let sides: Vec<&str> = [media_out.as_deref(), edl.as_deref(), timemap.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        if let Some(m) = &media_out {
            check_existing_output(std::slice::from_ref(m));
        }
        let mut paths = vec![index.clone()];
        paths.extend(
            auditions
                .iter()
                .map(|c| c.entry["clip"].as_str().unwrap().to_string()),
        );
        for p in &paths {
            guard_sidecar(p, &guard_inputs, &sides);
        }
        let low = if video_out {
            let h = audition::HEIGHT.min(display_size(&meta["video"]).1) / 2 * 2;
            (h != 0).then_some(h)
        } else {
            None
        };
        let mut doc = Map::new();
        doc.insert("dir".into(), json!(adir));
        doc.insert("index".into(), json!(index));
        doc.insert("seconds".into(), json!(secs));
        doc.insert("height".into(), json!(low));
        doc.insert("count".into(), json!(auditions.len()));
        audition_doc = Some((doc, index, low));
    }
    let audition_summary =
        |summary: &mut Map<String, Value>, auditions: &[Audition], doc: &Map<String, Value>| {
            let mut d = doc.clone();
            d.insert(
                "cuts".into(),
                json!(
                    auditions
                        .iter()
                        .map(|c| Value::Object(c.entry.clone()))
                        .collect::<Vec<_>>()
                ),
            );
            summary.insert("audition".into(), Value::Object(d));
        };
    if let Some((doc, _, _)) = &audition_doc {
        audition_summary(&mut summary, &auditions, doc);
    }
    let finish_auditions = |summary: &mut Map<String, Value>, auditions: &mut Vec<Audition>| {
        if let Some((doc, index, low)) = &audition_doc {
            let mut index_doc = Map::new();
            index_doc.insert("source".into(), json!(input));
            for (k, v) in doc {
                if k != "index" {
                    index_doc.insert(k.clone(), v.clone());
                }
            }
            write_auditions(&input, auditions, index, &meta, *low, &index_doc);
            audition_summary(summary, auditions, doc);
        }
    };

    // false: not measured (a dry run over a pending input); None: the decode failed
    if !input_pending {
        match cut_levels(&input, &tm, duration, filler_spans) {
            None => {
                warn(
                    "could not decode the source to measure the level at each cut; cut_points and cut_warnings are null (unmeasured, not silent): listen at the cuts",
                    "cut_levels_unmeasured",
                    vec![],
                );
                summary.insert("cut_points".into(), Value::Null);
                summary.insert("cut_warnings".into(), Value::Null);
            }
            Some(points) => {
                let near: Vec<Value> = points
                    .iter()
                    .filter(|c| {
                        c.get("filler").is_none()
                            && c["rms_dbfs"]
                                .as_f64()
                                .is_some_and(|r| r > threshold - CUT_SOUND_MARGIN_DB)
                    })
                    .cloned()
                    .collect();
                summary.insert("cut_points".into(), json!(points));
                summary.insert("cut_warnings".into(), json!(near));
                if !near.is_empty() {
                    let mut where_: Vec<String> = near
                        .iter()
                        .take(5)
                        .map(|c| format!("{:.2}s", f(&c["source_time"])))
                        .collect();
                    let mut w = where_.join(", ");
                    if near.len() > 5 {
                        w.push_str(", ...");
                    }
                    where_.clear();
                    warn(
                        &format!(
                            "{} cut point(s) sit within {} dB of --threshold ({w}): a breath or a word's weak tail may be cut; listen there, or lower --threshold / raise --margin (--margin-tail for an `out` edge, --margin-lead for an `in` edge)",
                            near.len(),
                            g(CUT_SOUND_MARGIN_DB)
                        ),
                        "cut_near_sound",
                        vec![("cuts", json!(near.len()))],
                    );
                }
            }
        }
    }

    let finish_time_map = |summary: &mut Map<String, Value>| {
        if let Some(tmap) = &timemap {
            if !st().dry_run {
                write_time_map(tmap, &tm);
                info(&format!("wrote {tmap}"));
            }
            summary.insert("timemap".into(), json!(tmap));
        }
    };
    let finish_edl = || {
        if let Some(e) = &edl {
            if !st().dry_run {
                let on_frames = video_out && frame_rate(&meta) != 0.0;
                let text: String = held
                    .iter()
                    .map(|(s, en)| {
                        format!("{}-{}\n", edl_time(*s, on_frames), edl_time(*en, on_frames))
                    })
                    .collect();
                write_sidecar(e, &text);
            }
            info(&format!("wrote {e}"));
        }
    };

    if list || filler_list {
        finish_auditions(&mut summary, &mut auditions);
        finish_edl();
        finish_time_map(&mut summary);
        if st().json {
            emit_none(summary.into_iter().collect());
        } else {
            print_json(&Value::Object(summary));
        }
        return;
    }
    if keeps.is_empty() || held.is_empty() {
        let level = std::path::Path::new(&input)
            .exists()
            .then(|| crate::mixing::measured_level_dbfs(&input, None, None))
            .flatten();
        let Some((_, peak)) = level else {
            die(format!(
                "nothing would be kept: the sound of {input} could not be measured"
            ));
        };
        if filler_only || peak > threshold {
            die(format!(
                "nothing would be kept: every piece left is shorter than --min-keep {} s; see what is removed with --list",
                g(min_keep)
            ));
        }
        die(format!(
            "nothing would be kept: all of the sound is under --threshold {} dBFS{}",
            g(threshold),
            if peak > -90.0 {
                format!(
                    " (it peaks at {peak:.1}); lower it (e.g. {})",
                    g((peak - 20.0).floor())
                )
            } else {
                "; the track is silent".to_string()
            }
        ));
    }
    if removed < 0.05 {
        let what = match (filler_only, filler) {
            (true, _) => "filler",
            (_, true) => "silence or filler",
            _ => "silence",
        };
        info(&format!(
            "no removable {what} found; output would equal the input"
        ));
    }
    let output = media_out.unwrap();
    refuse_output_is_input(
        &output,
        std::slice::from_ref(&input),
        "the result would replace the source",
    );
    finish_auditions(&mut summary, &mut auditions);
    let tmp = make_temp_dir("ffskill_silence_");
    join_from_source(&input, &held, &output, &meta, crf, &preset, &tmp, None);
    remove_temp_dir(&tmp);
    let r = probe(&output, Role::Output);
    info(&format!(
        "wrote {output} ({}, expected ~{kept:.3}s)",
        fmt_secs(r["duration"].as_f64())
    ));
    finish_edl();
    finish_time_map(&mut summary);
    emit(&output, summary.into_iter().collect());
}
