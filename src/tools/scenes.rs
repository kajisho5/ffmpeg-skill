//! scenes: a port of ffmpeg-skill's scenes.py. Scene cuts from scdet (a one-frame spike that
//! stands out from its +-12-frame neighbourhood), each scene's audio RMS and peak from a 0.5 s
//! envelope, the loud moments, an audio-only file as one scene; --highlights ranked by audio or
//! duration with --target/--max-scene and the --edl it writes, --shots (static / pan / motion by
//! block matching), --audio-peaks in dBFS, --speech's zero-crossing ratio, and the --sheet contact
//! sheet. --beats measures the beat of the music (beats.rs), --find when a word or a phrase is said, in a
//! transcript (--words) or, without one, heard by the speech model of this machine. tests/compare.py
//! runs both on the same inputs.

use crate::analysis::{
    PROBED_AUDIO, PROBED_VIDEO, Reader, decode_gray_frames, decode_whole, default_font_file,
    detect_scenes, dry_run_input_pending, guard_sidecar, input_length, read_pcm_mono, rms,
    seek_args, square_pixels, write_sidecar,
};
use crate::args::{
    Opt, Parsed, Ty, Val, apply_common, choice, common_plain, opt, parse, refuse_unread,
};
use crate::beats;
use crate::decision::{escape_filter_path, is_rgb, truthy};
use crate::emit::{emit_none, print_json};
use crate::heard;
use crate::probe::{Role, probe};
use crate::py::{g, py_str, repr};
use crate::round_to;
use crate::runner::{ffmpeg_base, ffmpeg_filters, run_ffmpeg};
use crate::state::{DieOpts, die, die_with, info, note, parse_py_float, record_fallback, st};
use crate::tempo::Sample;
use crate::words;
use serde_json::{Value, json};

const TOOL: &str = "scenes";
const SHOT_FPS: f64 = 4.0;
const SHOT_W: usize = 48;
const SHOT_H: usize = 27;
const PEAK_STEP_S: f64 = 0.25;
const SPEECH_STEP_S: f64 = 1.0;
/// What the sound is decoded at to find its beat, its peaks and what is speech.
const BEAT_RATE: i64 = 22050;
const SHEET_SELECT_TERMS: usize = 64;
const MOTION_GRID: usize = 4;
const MOTION_SEARCH: i64 = 3;
const MOTION_STATIC_PX: f64 = 0.35;
const MOTION_PAN_SPREAD: f64 = 0.6;

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(
            &["--threshold"],
            "threshold",
            Ty::Float,
            "minimum scdet score for a cut, 0..100 (default 8)",
            Val::Float(8.0),
        ),
        opt(
            &["--ratio"],
            "ratio",
            Ty::Float,
            "a cut must exceed this multiple of the neighbouring frames' median score (default 3; lower = more cuts)",
            Val::Float(3.0),
        ),
        opt(
            &["--min-scene"],
            "min_scene",
            Ty::Seconds,
            "ignore cuts closer than this in seconds (default 1)",
            Val::Float(1.0),
        ),
        opt(
            &["--highlights"],
            "highlights",
            Ty::Int,
            "number of highlight ranges to propose",
            Val::Int(0),
        ),
        choice(&["--rank-by"], "rank_by", &["audio", "duration"], "audio"),
        opt(
            &["--target"],
            "target",
            Ty::Seconds,
            "with --highlights: total seconds the picks should add up to (trims long scenes)",
            Val::None,
        ),
        opt(
            &["--max-scene"],
            "max_scene",
            Ty::Seconds,
            "cap a highlight range at this many seconds (default 15)",
            Val::Float(15.0),
        ),
        opt(
            &["--edl"],
            "edl",
            Ty::Str,
            "write highlight ranges as START-END lines (ffmpeg-skill cut --segments format)",
            Val::None,
        ),
        opt(&["--beats"], "beats", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--beat-step"],
            "beat_step",
            Ty::Seconds,
            "envelope resolution in seconds for the onset pass with --beats (default 0.01)",
            Val::Float(0.01),
        ),
        opt(
            &["--beat-range"],
            "beat_range",
            Ty::Str,
            "tempo search range in BPM for --beats (default 60-200)",
            Val::Str("60-200".into()),
        ),
        opt(
            &["--min-confidence"],
            "min_confidence",
            Ty::Float,
            "with --beats: below this confidence the grid is still reported, marked usable: false (default 0.5)",
            Val::Float(0.5),
        ),
        opt(&["--shots"], "shots", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--audio-peaks"],
            "audio_peaks",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--speech"], "speech", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--sheet"],
            "sheet",
            Ty::Str,
            "write a contact sheet PNG with the first frame of every scene",
            Val::None,
        ),
        opt(
            &["--find"],
            "find",
            Ty::Str,
            "when a word or phrase is said, from --words; nothing else runs",
            Val::None,
        ),
        opt(
            &["--words"],
            "words",
            Ty::Str,
            "--find: whisper JSON with word timings, as ffmpeg-skill cut --words",
            Val::None,
        ),
        opt(
            &["--nth"],
            "nth",
            Ty::Int,
            "--find: only the N-th time (1 is the first)",
            Val::None,
        ),
        opt(
            &["--no-timecode"],
            "no_timecode",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
    ];
    o.extend(common_plain());
    o
}

#[allow(clippy::too_many_arguments)]
fn block_match(
    prev: &[u8],
    cur: &[u8],
    w: i64,
    h: i64,
    cx: i64,
    cy: i64,
    half: i64,
    search: i64,
) -> (f64, f64) {
    let x0 = half.max((w - half - 1).min(cx));
    let y0 = half.max((h - half - 1).min(cy));
    let side = 2 * half + 1;
    let mut reference = Vec::with_capacity((side * side) as usize);
    for dy in -half..=half {
        for dx in -half..=half {
            reference.push(prev[((y0 + dy) * w + (x0 + dx)) as usize] as i64);
        }
    }
    let sad_at = |xx: i64, yy: i64| -> Option<i64> {
        if xx - half < 0 || xx + half >= w || yy - half < 0 || yy + half >= h {
            return None;
        }
        let mut sad = 0;
        for dy in -half..=half {
            let row = (yy + dy) * w;
            for dx in -half..=half {
                sad += (reference[((dy + half) * side + (dx + half)) as usize]
                    - cur[(row + xx + dx) as usize] as i64)
                    .abs();
            }
        }
        Some(sad)
    };
    let mut best_sad = sad_at(x0, y0).map(|s| s as f64).unwrap_or(f64::INFINITY);
    let mut best = (0.0, 0.0);
    for sy in -search..=search {
        for sx in -search..=search {
            if sx == 0 && sy == 0 {
                continue;
            }
            if let Some(sad) = sad_at(x0 + sx, y0 + sy)
                && (sad as f64) < best_sad
            {
                best_sad = sad as f64;
                best = (sx as f64, sy as f64);
            }
        }
    }
    best
}

/// decision.frame_flow(): (magnitude, agreement) between two grey frames.
fn frame_flow(prev: &[u8], cur: &[u8], w: usize, h: usize) -> (f64, f64) {
    let grid = MOTION_GRID;
    let half = (w.min(h) / (grid * 3)).max(1) as i64;
    let mut vecs = vec![];
    for gy in 0..grid {
        for gx in 0..grid {
            let cx = ((gx as f64 + 0.5) * w as f64 / grid as f64) as i64;
            let cy = ((gy as f64 + 0.5) * h as f64 / grid as f64) as i64;
            vecs.push(block_match(
                prev,
                cur,
                w as i64,
                h as i64,
                cx,
                cy,
                half,
                MOTION_SEARCH,
            ));
        }
    }
    let n = vecs.len() as f64;
    let mdx = vecs.iter().fold(0.0, |s, v| s + v.0) / n;
    let mdy = vecs.iter().fold(0.0, |s, v| s + v.1) / n;
    let magnitude = mdx.hypot(mdy);
    let mean_len = vecs.iter().fold(0.0, |s, v| s + v.0.hypot(v.1)) / n;
    let agreement = if mean_len > 1e-6 {
        magnitude / mean_len
    } else {
        1.0
    };
    (magnitude, agreement.min(1.0))
}

fn shot_flow_label(path: &str, start: f64, end: f64) -> Value {
    let frames = decode_gray_frames(
        path,
        SHOT_FPS,
        SHOT_W,
        SHOT_H,
        start,
        Some((end - start).max(0.0)),
    );
    let flows: Vec<(f64, f64)> = frames
        .windows(2)
        .map(|f| frame_flow(&f[0], &f[1], SHOT_W, SHOT_H))
        .collect();
    let (label, mag) = if flows.is_empty() {
        ("static", 0.0)
    } else {
        let n = flows.len() as f64;
        let magnitude = flows.iter().fold(0.0, |s, f| s + f.0) / n;
        let agreement = flows.iter().fold(0.0, |s, f| s + f.1) / n;
        let label = if magnitude < MOTION_STATIC_PX {
            "static"
        } else if agreement >= MOTION_PAN_SPREAD {
            "pan"
        } else {
            "motion"
        };
        (label, round_to(magnitude, 3))
    };
    json!({"start": round_to(start, 3), "end": round_to(end, 3), "label": label, "flow_magnitude": mag})
}

fn audio_peaks_db(env: &[f64], step_s: f64) -> Vec<Value> {
    let mut peaks = vec![];
    for (i, &val) in env.iter().enumerate() {
        if val <= 1e-6 {
            continue;
        }
        if (i == 0 || env[i - 1] <= val) && (i == env.len() - 1 || env[i + 1] <= val) {
            let level = round_to(20.0 * val.log10(), 1);
            peaks.push(json!({"time": round_to(i as f64 * step_s, 2), "level": level}));
        }
    }
    peaks
}

/// How often the sound goes through zero.
fn crossings(block: &[f64]) -> f64 {
    let n = block
        .windows(2)
        .filter(|p| (p[0] >= 0.0) != (p[1] >= 0.0))
        .count();
    n as f64 / (block.len().saturating_sub(1)).max(1) as f64
}

fn speech_music_ratio(zcrs: &[f64], step_s: f64) -> Vec<Value> {
    if zcrs.is_empty() {
        return vec![];
    }
    let mut sorted = zcrs.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut med = sorted[sorted.len() / 2];
    if med == 0.0 {
        med = 1e-9;
    }
    zcrs.iter()
        .enumerate()
        .map(|(i, z)| json!({"time": round_to(i as f64 * step_s, 2), "speech_music_ratio": round_to(z / med, 3)}))
        .collect()
}

fn first_at(t: f64) -> String {
    let a = format!("{:.4}", (t - 0.0006).max(0.0));
    format!("gte(t\\,{a})*(isnan(prev_t)+lt(prev_t\\,{a}))")
}

fn balanced_sum(terms: &[String]) -> String {
    if terms.len() == 1 {
        return terms[0].clone();
    }
    let mid = terms.len() / 2;
    format!(
        "({}+{})",
        balanced_sum(&terms[..mid]),
        balanced_sum(&terms[mid..])
    )
}

fn sheet_graph(starts: &[f64], src: &str, thumb: &str, tile: &str) -> String {
    let starts: Vec<f64> = if starts.is_empty() {
        vec![0.0]
    } else {
        starts.to_vec()
    };
    let k = starts.len().div_ceil(SHEET_SELECT_TERMS).max(1);
    if k == 1 {
        let terms: Vec<String> = starts.iter().map(|t| first_at(*t)).collect();
        return format!(
            "{src}select='{}',{thumb},{tile}[sheet]",
            balanced_sum(&terms)
        );
    }
    let mut parts = vec![format!(
        "{src}split={k}{}",
        (0..k).map(|j| format!("[s{j}]")).collect::<String>()
    )];
    for j in 0..k {
        let terms: Vec<String> = starts
            .iter()
            .skip(j)
            .step_by(k)
            .map(|t| first_at(*t))
            .collect();
        parts.push(format!(
            "[s{j}]select='{}',{thumb}[t{j}]",
            balanced_sum(&terms)
        ));
    }
    parts.push(format!(
        "{}interleave=nb_inputs={k},{tile}[sheet]",
        (0..k).map(|j| format!("[t{j}]")).collect::<String>()
    ));
    parts.join(";")
}

fn bt709_label_filter(meta: &Value) -> Option<String> {
    let v = &meta["video"];
    let cs = v["color_space"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown");
    if !truthy(&v["pix_fmt"])
        || truthy(&v["bt2020_or_hdr"])
        || is_rgb(meta)
        || !["unknown", "unspecified"].contains(&cs)
    {
        return None;
    }
    Some(format!(
        "setparams=colorspace=bt709{}",
        if v["color_range"] == "pc" {
            ""
        } else {
            ":range=tv"
        }
    ))
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn numbers(part: &[i16]) -> Vec<f64> {
    part.iter().map(|s| s.value()).collect()
}

/// `LO-HI` in beats a minute.
fn beat_range(text: &str) -> (f64, f64) {
    let plain = text.replace(' ', "");
    let ends = plain.split_once('-');
    let ends = ends.and_then(|(a, b)| Some((parse_py_float(a)?, parse_py_float(b)?)));
    let Some((lo, hi)) = ends else {
        die(format!(
            "--beat-range: expected LO-HI in BPM (e.g. 60-200), got {}",
            repr(text)
        ));
    };
    if !(0.0 < lo && lo < hi) {
        die(format!(
            "--beat-range {text}: LO must be above 0 and below HI"
        ));
    }
    (lo, hi)
}

/// find_run(): when a word or a phrase is said, from a transcript, or heard here where none is given.
fn find(a: &Parsed, input: &str) -> Vec<(String, Value)> {
    let given = |k: &str| a.str(k).is_some_and(|s| !s.is_empty());
    let others: Vec<&str> = [
        ("--highlights", a.int("highlights").unwrap_or(0) != 0),
        ("--edl", given("edl")),
        ("--target", a.float("target").is_some()),
        ("--sheet", given("sheet")),
        ("--beats", a.flag("beats")),
        ("--shots", a.flag("shots")),
        ("--audio-peaks", a.flag("audio_peaks")),
        ("--speech", a.flag("speech")),
    ]
    .iter()
    .filter(|o| o.1)
    .map(|o| o.0)
    .collect();
    let Some(text) = a.str("find").filter(|_| others.is_empty()) else {
        die(if others.is_empty() {
            "--words (a transcript with word timings) and --nth (which time) go with --find, the word or phrase to look for".to_string()
        } else {
            format!(
                "--find answers from what is said alone: run {} separately",
                others.join(", ")
            )
        });
    };
    let nth = a.int("nth");
    if let Some(n) = nth.filter(|n| *n < 1) {
        die(format!(
            "--nth counts from 1 (the first time it is said), got {n}"
        ));
    }
    let meta = probe(input, Role::Input);
    let file = a.str("words").filter(|w| !w.is_empty());
    let (said, source, heard) = match &file {
        Some(path) => (words::read_timed(path, "--words"), path.clone(), None),
        None => {
            if !truthy(&meta["audio"]) {
                die(format!(
                    "--find looks for what is said, and {input} has no sound; or name a transcript with --words"
                ));
            }
            let ask = heard::Ask {
                within: None,
                names: &[],
                otherwise: "pass a transcript with word timings as --words",
                ..Default::default()
            };
            let h = heard::words(input, &ask);
            (h.timed(), "what is said".to_string(), Some(h.facts()))
        }
    };
    let found = words::find(&said, &text);
    let count = found.len();
    let nth_of = |n: i128| found.iter().skip(n as usize - 1).take(1).cloned().collect();
    let picked: Vec<Value> = nth.map_or_else(|| found.clone(), nth_of);
    if picked.is_empty() {
        note(format!(
            "--find {}: {}",
            repr(&text),
            match nth.filter(|_| count > 0) {
                Some(n) => format!("said {count} time(s), so there is no --nth {n}"),
                None => format!("not said in {source}"),
            }
        ));
    }
    info(&format!("--find {}: said {count} time(s)", repr(&text)));
    let mut out = json!({"text": text, "words_file": file, "count": count, "nth": nth.map(|n| n as i64), "matches": picked});
    if let Some(facts) = heard {
        out["transcription"] = facts;
    }
    vec![("file".into(), json!(input)), ("find".into(), out)]
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let input = a.input.clone();
    let highlights = a.int("highlights").unwrap_or(0);
    let sheet = a.str("sheet").filter(|s| !s.is_empty());
    let beats = a.flag("beats");
    if a.str("find").is_some()
        || a.str("words").is_some_and(|w| !w.is_empty())
        || a.int("nth").is_some()
    {
        let result = find(&a, &input);
        if st().json {
            emit_none(result);
        } else {
            print_json(&Value::Object(result.into_iter().collect()));
        }
        return;
    }
    refuse_unread(
        &a,
        &opts,
        &[
            ("beat_step", beats, "with --beats"),
            ("min_confidence", beats, "with --beats"),
            ("beat_range", beats, "with --beats"),
            ("no_timecode", sheet.is_some(), "with --sheet"),
            ("rank_by", highlights != 0, "with --highlights N"),
            ("edl", highlights != 0, "with --highlights N"),
            ("target", highlights != 0, "with --highlights N"),
            ("max_scene", highlights != 0, "with --highlights N"),
        ],
    );
    let target = a.float("target");
    let max_scene = a.float("max_scene").unwrap_or(15.0);
    if highlights < 0 {
        die(format!(
            "--highlights must be 0 or more (the number of ranges to propose), got {highlights}"
        ));
    }
    if let Some(t) = target
        && t <= 0.0
    {
        die(format!(
            "--target must be more than 0 seconds, got {}",
            g(t)
        ));
    }
    if max_scene <= 0.0 {
        die(format!(
            "--max-scene must be more than 0 seconds, got {}",
            g(max_scene)
        ));
    }
    let edl = a.str("edl");
    if highlights != 0 {
        guard_sidecar(
            edl.as_deref().unwrap_or(""),
            &[&input],
            &[sheet.as_deref().unwrap_or("")],
        );
    }
    let meta = probe(&input, Role::Input);
    let pending = dry_run_input_pending(&input);
    let audio_only = !truthy(&meta["video"]);
    let shots_on = a.flag("shots");
    if audio_only {
        if !truthy(&meta["audio"]) {
            die("input has no video or audio stream");
        }
        let picture: Vec<&str> = [("--sheet", sheet.is_some()), ("--shots", shots_on)]
            .iter()
            .filter(|x| x.1)
            .map(|x| x.0)
            .collect();
        if !picture.is_empty() {
            die(format!(
                "{} need{} a video stream; this file is audio-only (input has no video stream). --beats, --audio-peaks, --speech and --highlights measure the sound alone.",
                picture.join(" and "),
                if picture.len() == 1 { "s" } else { "" }
            ));
        }
    }
    let beat_step = a.float("beat_step").unwrap_or(0.01);
    let range = beats.then(|| beat_range(&a.str("beat_range").unwrap_or_default()));
    if beats {
        if !truthy(&meta["audio"]) {
            die("--beats needs an audio stream; this file has none");
        }
        if beat_step <= 0.0 {
            die("--beat-step must be greater than 0");
        }
    }
    let dur = input_length(&meta, &input);
    let cuts = if audio_only || pending {
        vec![0.0]
    } else {
        detect_scenes(
            &input,
            a.float("threshold").unwrap_or(8.0),
            a.float("min_scene").unwrap_or(1.0),
            dur,
            a.float("ratio").unwrap_or(3.0),
        )
    };
    let has_audio = truthy(&meta["audio"]) && !pending;
    let mut bounds = cuts.clone();
    bounds.push(dur);
    let step_s = 0.5;
    let peaks_db = a.flag("audio_peaks");
    let speech = a.flag("speech");
    // Only the beats look at the whole sound at once. Everything else is a number for each window of it.
    let fine: Option<Vec<i16>> =
        (beats && has_audio).then(|| decode_whole(&input, PROBED_AUDIO, BEAT_RATE));
    let (mut env, mut peak_env, mut zcrs) = (vec![], vec![], vec![]);
    if has_audio {
        let rate = if peaks_db || speech || beats {
            BEAT_RATE
        } else {
            8000
        };
        let window = |s: f64| ((rate as f64 * s) as usize).max(1);
        let speech_window = window(SPEECH_STEP_S);
        let (mut a, mut b, mut c) = (
            |x: &[f64]| env.push(rms(x)),
            |x: &[f64]| peak_env.push(rms(x)),
            |x: &[f64]| {
                if x.len() == speech_window {
                    zcrs.push(crossings(x));
                }
            },
        );
        let mut readers: [Reader; 3] = [
            (window(step_s), &mut a),
            (window(PEAK_STEP_S), &mut b),
            (speech_window, &mut c),
        ];
        let read = match &fine {
            Some(all) => {
                for (step, each) in &mut readers {
                    all.chunks(*step).for_each(|part| each(&numbers(part)));
                }
                true
            }
            None => read_pcm_mono(&input, rate, &mut readers),
        };
        if !read {
            (env, peak_env, zcrs) = (vec![], vec![], vec![]);
        }
    }

    let mut scenes: Vec<Value> = vec![];
    for w in bounds.windows(2) {
        let (s, e) = (w[0], w[1]);
        if e - s <= 0.05 {
            continue;
        }
        let seg: &[f64] = if env.is_empty() {
            &[]
        } else {
            let lo = (s / step_s) as usize;
            let hi = (lo + 1).max((e / step_s) as usize);
            let (lo, hi) = (lo.min(env.len()), hi.min(env.len()));
            if lo < hi { &env[lo..hi] } else { &[] }
        };
        // null where there is no sound at all, which is not the same as silence
        let heard = !seg.is_empty();
        let energy = heard.then(|| seg.iter().sum::<f64>() / seg.len() as f64);
        let peak = seg.iter().copied().reduce(|m, x| if x > m { x } else { m });
        scenes.push(
            json!({"index": scenes.len(), "start": round_to(s, 3), "end": round_to(e, 3),
                           "duration": round_to(e - s, 3), "audio_rms": energy.map(|e| round_to(e, 4)),
                           "audio_peak": peak.map(|p| round_to(p, 4))}),
        );
    }
    let mut peaks: Vec<(f64, f64)> = vec![];
    if !env.is_empty() {
        let thr = if env.len() > 10 {
            let mut sorted = env.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            sorted[(env.len() as f64 * 0.9) as usize]
        } else {
            env.iter()
                .copied()
                .fold(env[0], |m, x| if x > m { x } else { m })
        };
        for (i, &val) in env.iter().enumerate() {
            if val >= thr
                && val > 0.02
                && (i == 0 || env[i - 1] < val)
                && (i == env.len() - 1 || env[i + 1] <= val)
            {
                peaks.push((round_to(i as f64 * step_s, 2), round_to(val, 4)));
            }
        }
        peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        peaks.truncate(20);
        peaks.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    }
    let mut result: Vec<(String, Value)> = vec![
        ("file".into(), json!(input)),
        ("duration".into(), json!(round_to(dur, 3))),
        ("scene_count".into(), json!(scenes.len())),
        ("scenes".into(), json!(scenes)),
        (
            "audio_peaks".into(),
            json!(
                peaks
                    .iter()
                    .map(|(t, r)| json!({"time": t, "rms": r}))
                    .collect::<Vec<_>>()
            ),
        ),
    ];
    if audio_only {
        result.push(("audio_only".into(), json!(true)));
    }
    info(&format!(
        "{} scenes, {} audio peaks over {:.1}s",
        scenes.len(),
        peaks.len(),
        dur
    ));

    if shots_on {
        let shots: Vec<Value> = bounds
            .windows(2)
            .filter(|w| w[1] - w[0] > 0.05)
            .map(|w| shot_flow_label(&input, w[0], w[1]))
            .collect();
        let mut counts: Vec<(String, usize)> = vec![];
        for sh in &shots {
            let l = sh["label"].as_str().unwrap().to_string();
            match counts.iter_mut().find(|c| c.0 == l) {
                Some(c) => c.1 += 1,
                None => counts.push((l, 1)),
            }
        }
        counts.sort();
        info(&format!(
            "--shots: {} shots ({})",
            shots.len(),
            counts
                .iter()
                .map(|(k, v)| format!("{v} {k}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        result.push(("shots".into(), json!(shots)));
    }

    if peaks_db {
        if !has_audio {
            result.push(("audio_peaks_db".into(), json!([])));
            info("--audio-peaks: no audio stream, nothing to measure");
        } else {
            let p = audio_peaks_db(&peak_env, PEAK_STEP_S);
            info(&format!("--audio-peaks: {} peaks", p.len()));
            result.push(("audio_peaks_db".into(), json!(p)));
        }
    }
    if speech {
        if !has_audio {
            result.push(("speech".into(), json!([])));
            info("--speech: no audio stream, nothing to measure");
        } else {
            let s = speech_music_ratio(&zcrs, SPEECH_STEP_S);
            info(&format!("--speech: {} one-second windows", s.len()));
            result.push(("speech".into(), json!(s)));
        }
    }

    if let Some(range) = range {
        let block = ((BEAT_RATE as f64 * beat_step).round_ties_even() as usize).max(1);
        let pcm = fine.as_deref().unwrap_or(&[]);
        let least = a.float("min_confidence").unwrap_or(beats::MIN_CONFIDENCE);
        let loud: Vec<f64> = pcm.chunks(block).map(|part| rms(&numbers(part))).collect();
        let mut grid = beats::grid(
            &loud,
            &beats::Ask {
                step: block as f64 / BEAT_RATE as f64,
                range,
                min_confidence: least,
                seconds: dur,
                pcm,
                rate: BEAT_RATE,
                alternatives: true,
            },
        );
        let points = grid.shift_remove("beats").unwrap_or_default();
        let count = |v: &Value| v.as_array().map_or(0, Vec::len);
        let onsets = count(&grid["onsets"]);
        grid.insert("onsets".into(), json!(onsets));
        let sure = f(&grid["confidence"]);
        if pending {
            info("--beats: [dry-run] the input does not exist yet, nothing measured");
        } else if grid["tempo_bpm"].is_null() {
            info(&format!(
                "--beats: no steady pulse in this audio (confidence {sure:.2}) -- speech, ambience or rubato has no tempo to measure"
            ));
        } else {
            info(&format!(
                "--beats: {:.1} BPM, {} beats, confidence {sure:.2} ({} of {} grid points have a measured onset){}",
                f(&grid["tempo_bpm"]),
                count(&points),
                grid["supported"],
                count(&points),
                if grid["usable"] == true {
                    String::new()
                } else {
                    format!(
                        " -- below --min-confidence {}, usable: false",
                        py_str(&json!(least))
                    )
                }
            ));
            let others = grid["alternatives"].as_array().into_iter().flatten();
            let others: Vec<String> = others
                .map(|o| {
                    let [bpm, phase, strength] =
                        ["tempo_bpm", "phase", "strength"].map(|k| g(f(&o[k])));
                    format!("{bpm} BPM from {phase} s ({strength})")
                })
                .collect();
            if !others.is_empty() {
                info(&format!(
                    "--beats: also measured, by strength: {}",
                    others.join(", ")
                ));
            }
        }
        result.push(("beats".into(), points));
        result.push(("beat_grid".into(), Value::Object(grid)));
    }

    let mut picks: Vec<(f64, f64)> = vec![];
    if highlights != 0 {
        let rank_by = a.str("rank_by").unwrap_or("audio".into());
        let mut ranked: Vec<&Value> = scenes.iter().collect();
        let key = |sc: &Value| -> f64 {
            if rank_by == "duration" {
                sc["duration"].as_f64().unwrap()
            } else {
                sc["audio_rms"].as_f64().unwrap_or(0.0)
            }
        };
        ranked.sort_by(|x, y| {
            key(y)
                .partial_cmp(&key(x))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    x["start"]
                        .as_f64()
                        .unwrap()
                        .partial_cmp(&y["start"].as_f64().unwrap())
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        ranked.truncate(highlights.max(0) as usize);
        let mut empty: Vec<(f64, f64)> = vec![];
        let per = match target {
            Some(t) => t / ranked.len().max(1) as f64,
            None => max_scene,
        };
        for sc in &ranked {
            let (start, end, duration) = (
                sc["start"].as_f64().unwrap(),
                sc["end"].as_f64().unwrap(),
                sc["duration"].as_f64().unwrap(),
            );
            let length = duration.min(per).min(max_scene);
            let mut best_s = start;
            if !env.is_empty() && length < duration {
                let mut best = -1.0;
                let win = ((length / step_s) as usize).max(1);
                let latest = end - length;
                let mut starts = vec![start];
                let lo = (start / step_s - 1e-9).ceil() as i64;
                let hi = (latest / step_s + 1e-9).floor() as i64;
                for i in lo..=hi {
                    let t = i as f64 * step_s;
                    if start < t && t <= latest {
                        starts.push(t);
                    }
                }
                for t in starts {
                    let i = (t / step_s + 1e-9) as usize;
                    let val = if i < env.len() {
                        env[i..(i + win).min(env.len())]
                            .iter()
                            .fold(0.0, |s, x| s + x)
                    } else {
                        0.0
                    };
                    if val > best {
                        best = val;
                        best_s = t;
                    }
                }
            }
            let pick_s = (best_s * 100.0 - 1e-6).ceil() as i64 as f64 / 100.0;
            let pick_e = (end.min(pick_s + length) * 100.0 + 1e-6).floor() as i64 as f64 / 100.0;
            if pick_e <= pick_s {
                empty.push((start, end));
                continue;
            }
            picks.push((pick_s, pick_e));
        }
        if !empty.is_empty() && picks.is_empty() {
            die_with(
                "input",
                format!(
                    "--highlights found no range of at least 0.01 s, the precision the ranges are written in (each pick is at most {} s, or its scene is shorter)",
                    g(per.min(max_scene))
                ),
                DieOpts {
                    hint: Some("raise --target (or drop it), or lower --highlights".into()),
                    ..Default::default()
                },
            );
        }
        for (s, e) in &empty {
            note(format!(
                "--highlights: the scene {s:.3}-{e:.3}s holds no range of at least 0.01 s and has no pick"
            ));
        }
        picks.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        let total = round_to(picks.iter().fold(0.0, |s, (a, b)| s + (b - a)), 2);
        result.push((
            "highlights".into(),
            json!(
                picks
                    .iter()
                    .map(|(s, e)| json!({"start": s, "end": e, "duration": round_to(e - s, 2)}))
                    .collect::<Vec<_>>()
            ),
        ));
        result.push(("highlights_total".into(), json!(total)));
        result.push(("highlights_rank_by".into(), json!(rank_by)));
        info(&format!(
            "proposed {} highlight ranges totalling {total:.1}s",
            picks.len()
        ));
    }

    if let Some(sheet) = &sheet {
        let n = scenes.len();
        let cols = 4.min(n.max(1));
        let rows = n.div_ceil(cols).max(1);
        let tile_w = 1280 / cols / 2 * 2;
        let mut no_timecode = a.flag("no_timecode");
        let filters = ffmpeg_filters();
        if !no_timecode && !filters.is_empty() && !filters.contains("drawtext") {
            no_timecode = true;
            record_fallback(
                "this ffmpeg build has no drawtext filter, so the --sheet has no timecode stamps (the same as --no-timecode)",
                "scenes_sheet_no_drawtext",
                vec![],
            );
            note(format!(
                "--sheet without timecode stamps: this ffmpeg build has no drawtext filter ({})",
                crate::os::filter_missing_hint("drawtext")
            ));
        }
        let mut stamp = String::new();
        if !no_timecode {
            let font_prefix = default_font_file("DejaVu Sans")
                .map(|f| format!("fontfile={}:", escape_filter_path(&f)))
                .unwrap_or_default();
            stamp = format!(
                ",drawtext=text='%{{pts\\:hms}}':{font_prefix}fontcolor=white:fontsize=h/14:box=1:boxcolor=black@0.55:boxborderw=4:x=6:y=6"
            );
        }
        let lab = bt709_label_filter(&meta)
            .map(|l| format!("{l},"))
            .unwrap_or_default();
        let square = square_pixels(&meta["video"]);
        let square = if square.is_empty() {
            square
        } else {
            format!("{square},")
        };
        let thumb = format!("{lab}{square}scale={tile_w}:-2{stamp}");
        let (pre, head) = seek_args(&input, 0.0, None);
        let starts: Vec<f64> = scenes
            .iter()
            .map(|s| s["start"].as_f64().unwrap())
            .collect();
        let graph = sheet_graph(
            &starts,
            &format!("[0:{PROBED_VIDEO}]{head}"),
            &thumb,
            &format!("tile={cols}x{rows}:padding=2:margin=2:color=0x202020"),
        );
        let mut cmd = ffmpeg_base();
        cmd.extend(pre);
        cmd.extend(
            [
                "-i",
                &input,
                "-filter_complex",
                &graph,
                "-map",
                "[sheet]",
                "-an",
                "-frames:v",
                "1",
                "-fps_mode",
                "vfr",
                "-update",
                "1",
                sheet,
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        run_ffmpeg(cmd, true);
        info(&format!("wrote {sheet}"));
        result.push(("sheet".into(), json!(sheet)));
    }

    if highlights != 0
        && let Some(edl) = &edl
    {
        if !st().dry_run {
            let text: String = picks
                .iter()
                .map(|(s, e)| format!("{s:.2}-{e:.2}\n"))
                .collect();
            write_sidecar(edl, &text);
        }
        info(&format!("wrote {edl}"));
    }

    if st().json {
        emit_none(result);
    } else {
        print_json(&Value::Object(result.into_iter().collect()));
    }
}
