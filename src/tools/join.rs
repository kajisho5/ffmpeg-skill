//! join: a port of ffmpeg-skill's join.py. Clips joined end to end or through an xfade transition,
//! every one fitted to the first clip's frame (or --width/--height), conformed to one exact frame
//! rate, its sound resampled to one layout and padded or trimmed to the frames it holds (a J-cut
//! or an L-cut moves the sound against the picture at each boundary); audio-only inputs are joined
//! as audio (acrossfade or concat); --copy joins by the concat demuxer after checking the clips
//! match (stream layout, codec parameters, edit lists, picture against sound, AAC priming). Every
//! input is checked first (missing, empty, unreadable, silent), and --list reads the clips from a
//! file. tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{
    display_size, dry_run_input_pending, guard_sidecar, input_length, py_splitlines,
    read_text_or_die, refuse_still, run_analysis, square_pixels, square_pixels_note,
};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_star, usage_error};
use crate::color::{
    as_limited, drawn_chain_full, draws_chroma, mix_color_chains_line, validate_color,
};
use crate::decision::{
    X264_PRESETS, aac_args, audio_codec_for, av_clip_length, av_trim, concat_list_line,
    default_output, default_output_ext, exact_rate_opt, fmt_secs, stream_starts, truthy,
    video_args_mixed,
};
use crate::emit::emit;
use crate::mixing::{
    fraction_of, is_audio_output, measured_level_dbfs, path_denied, round_frac, signatures_match,
    stream_signature,
};
use crate::os::{dirname, isabs, path_join};
use crate::probe::{Role, probe};
use crate::py::{g, py_str, repr, round_int};
use crate::round_to;
use crate::runner::{
    AUDIO_MEDIA_EXT, abspath, basename, ext_of, ffmpeg_base, make_temp_dir, realpath,
    refuse_output_is_input, refuse_unwritten_output, remove_temp_dir, require_tool, run_ffmpeg,
    run_quiet,
};
use crate::runner::{place_output_move, sibling_temp};
use crate::state::{DieOpts, die, die_hint, die_with, info, note, refuse, st, warn};
use serde_json::{Map, Value, json};

const TOOL: &str = "join";
const TRANSITIONS: [&str; 16] = [
    "fade",
    "dissolve",
    "wipeleft",
    "wiperight",
    "wipeup",
    "wipedown",
    "slideleft",
    "slideright",
    "circleopen",
    "circleclose",
    "fadeblack",
    "fadewhite",
    "smoothleft",
    "smoothright",
    "radial",
    "none",
];
const DURATION_TOLERANCE_FRAMES: f64 = 1.5;
const DURATION_TOLERANCE_MIN: f64 = 0.05;
const MIN_SEGMENT_FRAMES: i64 = 2;
const MIN_AUDIO_SEGMENT: f64 = 0.05;
const JOIN_AUDIO_RATE: i128 = 48000;
const COPY_AV_GAP: f64 = 0.05;
const COPY_PREROLL_PACKETS: i64 = 300;
const SPAN_HEAD_PACKETS: i64 = 64;
const SPAN_TAIL_SECONDS: f64 = 10.0;
const AUDIO_CODEC_LIST: &str =
    ".wav, .flac, .mp3, .m4a, .aac, .ogg, .opus, .aif, .aiff, .caf, .mka";
const CONCAT_DIRECTIVES: [&str; 12] = [
    "inpoint",
    "outpoint",
    "duration",
    "stream",
    "exact_stream_id",
    "file_packet_metadata",
    "file_packet_meta",
    "option",
    "stream_meta",
    "stream_codec",
    "stream_extradata",
    "chapter",
];

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["--list"], "list", Ty::Str, "", Val::None),
        choice(&["--on-missing"], "on_missing", &["fail", "skip"], "fail"),
        choice(
            &["--on-silent"],
            "on_silent",
            &["warn", "fail", "skip"],
            "warn",
        ),
        opt(
            &["--allow-silent"],
            "allow_silent",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--silence-threshold"],
            "silence_threshold",
            Ty::Float,
            "peak level in dBFS at or below which an input counts as silent (default -50)",
            Val::Float(-50.0),
        ),
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        choice(&["--transition"], "transition", &TRANSITIONS, "none"),
        opt(
            &["--duration"],
            "duration",
            Ty::Seconds,
            "transition length in seconds (default 0.5; ignored with --transition none)",
            Val::None,
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width, > 0 (default: first clip); a size or resolution WxH is --width W --height H",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height, > 0 (default: first clip)",
            Val::None,
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "output frame rate (default: first clip)",
            Val::None,
        ),
        choice(&["--fit"], "fit", &["pad", "crop"], "pad"),
        opt(&["--copy"], "copy", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--audio-lead"],
            "audio_lead",
            Ty::Seconds,
            "J-cut: at each boundary the next clip's sound starts S seconds (0.001..600, whole frames) before its picture; sync is kept, so each boundary costs S seconds (needs --transition none; not with --copy or --audio-lag)",
            Val::None,
        ),
        opt(
            &["--audio-lag"],
            "audio_lag",
            Ty::Seconds,
            "L-cut: at each boundary the previous clip's sound runs S seconds (0.001..600, whole frames) past the picture change; sync is kept, so each boundary costs S seconds (needs --transition none; not with --copy or --audio-lead)",
            Val::None,
        ),
        opt(
            &["--pad-color"],
            "pad_color",
            Ty::Str,
            "",
            Val::Str("black".into()),
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--sample-rate"],
            "sample_rate",
            Ty::Int,
            "output sample rate in Hz, > 0 (default: first clip's)",
            Val::None,
        ),
        opt(
            &["--channels"],
            "channels",
            Ty::Int,
            "output channel count (default: the widest clip)",
            Val::None,
        ),
    ];
    o.extend(common(18));
    o
}

/// The run's input bookkeeping (join.py's STATE_* lists).
#[derive(Default)]
struct Book {
    skipped: Vec<Value>,
    pending: Vec<Value>,
    notes: Vec<String>,
    silent: Vec<Map<String, Value>>,
    short: Vec<Value>,
    dupes: Vec<Value>,
    kept: Vec<usize>,
}

impl Book {
    /// reported(): the bookkeeping both success documents carry.
    fn reported(&self) -> Vec<(String, Value)> {
        let mut out = vec![
            ("skipped".to_string(), json!(self.skipped)),
            ("pending".to_string(), json!(self.pending)),
            ("silent".to_string(), json!(self.silent)),
            ("short_segments".to_string(), json!(self.short)),
            ("duplicates".to_string(), json!(self.dupes)),
        ];
        if !self.notes.is_empty() {
            out.push(("notes".into(), json!(self.notes)));
        }
        out
    }

    /// unpending_length(durs, d)
    fn unpending_length(&self, durs: &[f64], d: f64) -> Option<f64> {
        if !self.pending.is_empty() {
            return None;
        }
        Some(round_to(
            durs.iter().sum::<f64>() - d * (durs.len() as f64 - 1.0),
            3,
        ))
    }

    /// overlap_report(durs, expected)
    fn overlap_report(&mut self, durs: &[f64], expected: Option<f64>) -> Vec<(String, Value)> {
        let Some(expected) = expected else {
            return vec![];
        };
        if !self.pending.is_empty() {
            return vec![];
        }
        let total = round_to(durs.iter().sum::<f64>(), 3);
        let shortening = round_to(total - expected, 3);
        if shortening > 0.0005 {
            self.notes.push(format!(
                "the transitions overlap the clips: {} of clips play as {} ({shortening:.3} s shorter)",
                fmt_secs(Some(total)),
                fmt_secs(Some(expected))
            ));
        }
        vec![
            ("inputs_duration".into(), json!(total)),
            ("transition_shortening".into(), json!(shortening)),
        ]
    }

    /// note_short_segments(paths, metas, minimum, unit)
    fn note_short_segments(&mut self, paths: &[String], metas: &[Value], minimum: f64, unit: &str) {
        let kept: Vec<usize> = if self.kept.is_empty() {
            (0..paths.len()).collect()
        } else {
            self.kept.clone()
        };
        for ((p, m), k) in paths.iter().zip(metas).zip(kept) {
            let dur = m["duration"].as_f64().unwrap_or(0.0);
            if truthy(&m["dry_run"]) || dur >= minimum {
                continue;
            }
            self.short
                .push(json!({"index": k, "path": p, "duration": round_to(dur, 4)}));
        }
        if !self.short.is_empty() {
            let listing = self
                .short
                .iter()
                .map(|s| {
                    format!(
                        "{} ({}s)",
                        s["path"].as_str().unwrap_or(""),
                        g(s["duration"].as_f64().unwrap_or(0.0))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let n = self.short.len();
            warn(
                &format!("{n} input(s) shorter than {unit}: {listing}"),
                "short_inputs",
                vec![("count", json!(n))],
            );
            self.notes.push(format!(
                "{n} input(s) are shorter than {unit} and were joined anyway: {listing}"
            ));
        }
    }

    /// place_silent(lens, d): where each joined silent input sits in the output.
    fn place_silent(&mut self, lens: &[f64], d: f64) {
        for sil in self.silent.iter_mut() {
            let idx = sil["index"].as_u64().unwrap_or(0) as usize;
            let Some(k) = self.kept.iter().position(|x| *x == idx) else {
                continue;
            };
            if k >= lens.len() {
                continue;
            }
            let at = lens[..k].iter().sum::<f64>() - k as f64 * d;
            sil.insert("at".into(), json!(round_to(at, 3)));
            sil.insert("end".into(), json!(round_to(at + lens[k], 3)));
        }
    }
}

fn expected_text(expected: Option<f64>) -> String {
    match expected {
        Some(e) => format!("expected ~{e:.3}s"),
        None => "expected length unknown until the pending inputs exist".into(),
    }
}

/// The parsed call, as join.py's functions read it.
struct Call {
    inputs: Vec<String>,
    list: Option<String>,
    output: Option<String>,
    transition: String,
    duration: f64,
    width: i128,
    height: i128,
    fps: Option<f64>,
    fit: String,
    copy: bool,
    audio_lead: Option<f64>,
    audio_lag: Option<f64>,
    pad_color: String,
    crf: i64,
    preset: String,
    sample_rate: Option<i128>,
    channels: Option<i128>,
    quality_given: bool,
}

fn layout_of(channels: i128) -> Option<&'static str> {
    match channels {
        1 => Some("mono"),
        2 => Some("stereo"),
        6 => Some("5.1"),
        8 => Some("7.1"),
        _ => None,
    }
}

fn refuse_list_as_output(c: &Call, output: &str) {
    if let Some(l) = &c.list
        && !l.is_empty()
    {
        refuse_output_is_input(
            output,
            std::slice::from_ref(l),
            "the clip list would be replaced by the join",
        );
    }
}

/// os.path.join(base, line) for a relative line, the line as it is when absolute.
fn joined_path(base: &str, line: &str) -> String {
    if isabs(line) {
        line.to_string()
    } else {
        path_join(base, line)
    }
}

/// read_list(path): one segment per line, relative to the list file's own folder.
fn read_list(path: &str) -> Vec<String> {
    let text = read_text_or_die(path, "--list");
    let base = dirname(&abspath(path));
    let mut entries = vec![];
    let mut ffconcat = false;
    let py_ws = |c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c);
    for raw in text.split('\n') {
        let mut line = raw.trim_matches(py_ws).to_string();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tab_directive = line.starts_with("file\t")
            && (ffconcat || !std::path::Path::new(&joined_path(&base, &line)).is_file());
        let words: Vec<&str> = line.split(py_ws).filter(|w| !w.is_empty()).collect();
        if line.starts_with("file ") || tab_directive {
            line = line[5..].trim_matches(py_ws).to_string();
            let cs: Vec<char> = line.chars().collect();
            if cs.len() >= 2 && cs[0] == cs[cs.len() - 1] && (cs[0] == '\'' || cs[0] == '"') {
                let inner: String = cs[1..cs.len() - 1].iter().collect();
                line = inner.replace("'\\''", "'");
            }
        } else if words[0] == "ffconcat" && words.get(1) == Some(&"version") {
            ffconcat = true;
            continue;
        } else if CONCAT_DIRECTIVES.contains(&words[0])
            && std::fs::symlink_metadata(joined_path(&base, &line)).is_err()
            && std::fs::metadata(joined_path(&base, &line)).is_err()
        {
            die_with(
                "input",
                format!(
                    "--list {path}: `{line}` is an ffmpeg concat directive, which ffmpeg-skill join does not apply: the list is read for its `file` lines only"
                ),
                DieOpts {
                    hint: Some("trim a clip with ffmpeg-skill cut first and list the cut file (inpoint/outpoint/duration), or remove the line".into()),
                    ..Default::default()
                },
            );
        }
        entries.push(joined_path(&base, &line));
    }
    if entries.is_empty() {
        die_with(
            "input",
            format!("--list {path} names no segments (empty, or only blank lines and comments)"),
            DieOpts {
                hint: Some("check the step that writes the list: it produced no files".into()),
                ..Default::default()
            },
        );
    }
    entries
}

/// preflight(paths, audible): every problem with every input, and the pending ones.
fn preflight(paths: &[String], audible: &mut Vec<usize>) -> (Vec<Value>, Vec<Value>) {
    let ffprobe = require_tool("ffprobe");
    let mut problems = vec![];
    let mut pending = vec![];
    for (i, p) in paths.iter().enumerate() {
        if dry_run_input_pending(p) {
            pending.push(json!({"index": i, "path": p}));
            continue;
        }
        let path = std::path::Path::new(p);
        if path_denied(p) || !path.exists() {
            let why = if path_denied(p) {
                "permission denied"
            } else {
                "missing"
            };
            problems.push(json!({"index": i, "path": p, "reason": why}));
            continue;
        }
        if path.is_dir() {
            problems.push(json!({"index": i, "path": p, "reason": "a directory, not a file"}));
            continue;
        }
        if path.metadata().map(|m| m.len() == 0).unwrap_or(false) {
            problems.push(json!({"index": i, "path": p, "reason": "empty (0 bytes)"}));
            continue;
        }
        let out = run_quiet(
            [
                ffprobe.as_str(),
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type",
                "-of",
                "csv=p=0",
                p,
            ]
            .map(String::from)
            .to_vec(),
        );
        let kinds: Vec<&str> = py_splitlines(&out.stdout)
            .into_iter()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if out.code != 0 || !kinds.iter().any(|k| *k == "audio" || *k == "video") {
            let err = out.stderr.trim();
            let lines = py_splitlines(err);
            let first = lines.last().copied().unwrap_or("no audio or video stream");
            problems.push(json!({"index": i, "path": p, "reason": format!("unreadable: {first}")}));
        } else if kinds.contains(&"audio") {
            audible.push(i);
        }
    }
    (problems, pending)
}

/// The inputs `--allow-silent` names: each by its path as it was given, or by the number the result has
/// for it, counted from 0. With each, whether it was a number.
fn allowed_silent(values: &[String], inputs: &[String]) -> Vec<(usize, bool)> {
    let same = |a: &str, b: &str| a == b || realpath(a) == realpath(b);
    let mut out = vec![];
    for value in values {
        let by_path = |t: &str| {
            let hits = inputs.iter().enumerate().filter(|(_, p)| same(p, t));
            hits.map(|(i, _)| (i, false)).collect::<Vec<_>>()
        };
        let whole = by_path(value); // a path may hold a comma
        if !whole.is_empty() {
            out.extend(whole);
            continue;
        }
        for t in value.split(',').map(str::trim) {
            let paths = by_path(t);
            let digits = !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
            let number = digits.then(|| t.parse::<usize>().ok()).flatten();
            match number.filter(|i| *i < inputs.len()) {
                _ if !paths.is_empty() => out.extend(paths),
                Some(i) => out.push((i, true)),
                None => die(format!(
                    "--allow-silent {}: no input of this call; give a clip's path, or the number the result has for it (0..{})",
                    repr(t),
                    inputs.len().saturating_sub(1)
                )),
            }
        }
    }
    out
}

/// find_duplicates(paths)
fn find_duplicates(paths: &[String]) -> Vec<(String, Vec<usize>)> {
    let mut seen: Vec<(String, Vec<usize>)> = vec![];
    for (i, p) in paths.iter().enumerate() {
        let r = realpath(p);
        match seen.iter_mut().find(|(k, _)| *k == r) {
            Some((_, v)) => v.push(i),
            None => seen.push((r, vec![i])),
        }
    }
    seen.into_iter()
        .filter(|(_, ix)| ix.len() > 1)
        .map(|(_, ix)| (paths[ix[0]].clone(), ix))
        .collect()
}

pub fn main() {
    let opts = options();
    let mut a = parse_star(TOOL, &opts, "inputs", &[]);
    if let Some(ch) = a.int("channels")
        && ![1, 2, 6, 8].contains(&ch)
    {
        usage_error(
            TOOL,
            &format!("argument --channels: invalid choice: {ch} (choose from 1, 2, 6, 8)"),
        );
    }
    let argv: Vec<String> = crate::args::argv();
    let quality_given = argv
        .iter()
        .any(|x| x == "--quality" || x.starts_with("--quality="));
    let transition_given = argv
        .iter()
        .any(|x| x == "--transition" || x.starts_with("--transition="));
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let mut book = Book::default();
    let duration = a.float("duration");
    if let Some(d) = duration
        && !transition_given
    {
        die_with(
            "input",
            format!(
                "--duration {} is a transition's length, and this join has none (--transition none, the default)",
                g(d)
            ),
            DieOpts {
                hint: Some("--transition fade --duration S crossfades; without --duration the clips play end to end".into()),
                ..Default::default()
            },
        );
    }
    let transition = a.str("transition").unwrap();
    if let Some(d) = duration
        && transition == "none"
        && d > 0.0
    {
        book.notes.push(format!(
            "--duration {} is a transition's length and this join has none (--transition none): it is ignored",
            g(d)
        ));
    }
    let mut c = Call {
        inputs: a.inputs.clone(),
        list: a.str("list"),
        output: a.str("output").filter(|o| !o.is_empty()),
        transition,
        duration: duration.unwrap_or(0.5),
        width: a.int("width").unwrap_or(0),
        height: a.int("height").unwrap_or(0),
        fps: a.rate("fps").map(|r| r.value),
        fit: a.str("fit").unwrap(),
        copy: a.flag("copy"),
        audio_lead: a.float("audio_lead"),
        audio_lag: a.float("audio_lag"),
        pad_color: a.str("pad_color").unwrap(),
        crf: a.int("crf").unwrap_or(18) as i64,
        preset: a.str("preset").unwrap(),
        sample_rate: a.int("sample_rate"),
        channels: a.int("channels"),
        quality_given,
    };
    c.sample_rate
        .into_iter()
        .filter(|r| *r != 0)
        .for_each(super::audio::sample_rate_in_range);
    let cut_flag = if c.audio_lead.is_some() {
        Some("--audio-lead")
    } else if c.audio_lag.is_some() {
        Some("--audio-lag")
    } else {
        None
    };
    let hint = || {
        Some(
            "a J-cut or an L-cut is a plain cut: --transition none, no --copy, one of the two flags"
                .to_string(),
        )
    };
    if c.audio_lead.is_some() && c.audio_lag.is_some() {
        refuse(
            "input",
            "audio_cut_both_flags",
            "--audio-lead and --audio-lag are two different cuts: give one",
            hint(),
            json!({}),
        );
    }
    if let Some(f) = cut_flag
        && c.transition != "none"
    {
        refuse(
            "input",
            "audio_cut_transition",
            format!(
                "{f} needs --transition none: a transition already overlaps the picture of the two clips"
            ),
            hint(),
            json!({}),
        );
    }
    if let Some(f) = cut_flag
        && c.copy
    {
        refuse(
            "input",
            "audio_cut_copy",
            format!(
                "{f} cuts picture and sound at different times, which a stream copy cannot do: drop --copy"
            ),
            hint(),
            json!({}),
        );
    }
    let cut_s = c.audio_lead.or(c.audio_lag);

    if let Some(l) = c.list.clone().filter(|l| !l.is_empty()) {
        if !c.inputs.is_empty() {
            die("give the clips either as arguments or with --list, not both");
        }
        c.inputs = read_list(&l);
    }
    if c.inputs.is_empty() {
        die("give at least two clips (or --list FILE)");
    }
    let threshold = a.float("silence_threshold").unwrap_or(-50.0);
    if threshold >= 0.0 {
        die(format!(
            "--silence-threshold is a peak level in dBFS and must be negative, got {}",
            g(threshold)
        ));
    }
    let orig_inputs = c.inputs.clone();
    let mut audible = vec![];
    let (problems, pending) = preflight(&c.inputs, &mut audible);
    let named = allowed_silent(&a.list("allow_silent"), &c.inputs);
    let allowed: Vec<usize> = named.iter().map(|(i, _)| *i).collect();
    // find_silent()
    let mut found: Vec<Map<String, Value>> = vec![];
    if st().dry_run {
        if !audible.is_empty() {
            book.notes.push("silence is not measured under --dry-run; a real run measures every input with audio for --on-silent".into());
        }
    } else {
        for &i in &audible {
            if let Some((_, peak)) = measured_level_dbfs(&c.inputs[i], Some(86400.0), None)
                && peak <= threshold
            {
                let mut m = Map::new();
                m.insert("index".into(), json!(i));
                m.insert("path".into(), json!(c.inputs[i]));
                m.insert("peak_db".into(), json!(peak));
                found.push(m);
            }
        }
    }
    let idx_of = |m: &Map<String, Value>| m["index"].as_u64().unwrap_or(0) as usize;
    // 4.x counted from 1 here and from 0 in its results: a number that names a clip with sound is a
    // number that means another clip
    if let Some((i, _)) = named.iter().find(|(i, number)| {
        *number && !st().dry_run && audible.contains(i) && !found.iter().any(|m| idx_of(m) == *i)
    }) {
        let silent: Vec<&str> = found.iter().filter_map(|m| m["path"].as_str()).collect();
        die_hint(
            format!(
                "--allow-silent {i}: {} is not silent; inputs are counted from 0, as in the result",
                c.inputs[*i]
            ),
            match silent[..] {
                [] => "no input is silent: leave --allow-silent out".to_string(),
                _ => format!(
                    "silent here: --allow-silent {}",
                    silent.join(" --allow-silent ")
                ),
            },
        );
    }
    let intended: Vec<Map<String, Value>> = found
        .iter()
        .filter(|s| allowed.contains(&idx_of(s)))
        .map(|s| {
            let mut s = s.clone();
            s.insert("intended".into(), json!(true));
            s
        })
        .collect();
    let silent: Vec<Map<String, Value>> = found
        .iter()
        .filter(|s| !allowed.contains(&idx_of(s)))
        .cloned()
        .collect();
    let silent_problems: Vec<Value> = silent
        .iter()
        .map(|s| {
            json!({"index": s["index"], "path": s["path"],
                "reason": format!("silent (peak {:.1} dBFS)", s["peak_db"].as_f64().unwrap_or(0.0))})
        })
        .collect();
    let on_missing = a.str("on_missing").unwrap();
    let on_silent = a.str("on_silent").unwrap();
    let by_index = |v: &mut Vec<Value>| v.sort_by_key(|p| p["index"].as_u64().unwrap_or(0));
    let mut refused: Vec<Value> = vec![];
    if on_missing == "fail" {
        refused.extend(problems.iter().cloned());
    }
    if on_silent == "fail" {
        refused.extend(silent_problems.iter().cloned());
    }
    by_index(&mut refused);
    if !refused.is_empty() {
        let listing = refused
            .iter()
            .map(|p| {
                format!(
                    "{}: {}",
                    p["path"].as_str().unwrap_or(""),
                    p["reason"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let mut ways = vec![];
        if on_missing == "fail" && !problems.is_empty() {
            ways.push("--on-missing skip");
        }
        if on_silent == "fail" && !silent.is_empty() {
            ways.push("--on-silent skip (or warn)");
        }
        die_with(
            "input",
            format!(
                "{} of {} inputs cannot be joined: {listing}",
                refused.len(),
                c.inputs.len()
            ),
            DieOpts {
                hint: Some(format!(
                    "fix or regenerate them, or pass {} to join the rest",
                    ways.join(" and ")
                )),
                extra: vec![("problems".into(), json!(refused))],
                ..Default::default()
            },
        );
    }
    let mut dropped: Vec<Value> = vec![];
    if on_missing == "skip" {
        dropped.extend(problems.iter().cloned());
    }
    if on_silent == "skip" {
        dropped.extend(silent_problems.iter().cloned());
    }
    by_index(&mut dropped);
    let mut skipped: Vec<Value> = vec![];
    if !dropped.is_empty() {
        let bad: Vec<u64> = dropped
            .iter()
            .map(|p| p["index"].as_u64().unwrap_or(0))
            .collect();
        skipped = dropped.clone();
        c.inputs = c
            .inputs
            .iter()
            .enumerate()
            .filter(|(i, _)| !bad.contains(&(*i as u64)))
            .map(|(_, p)| p.clone())
            .collect();
        for p in &dropped {
            info(&format!(
                "skipping {}: {}",
                p["path"].as_str().unwrap_or(""),
                p["reason"].as_str().unwrap_or("")
            ));
        }
    }
    let mut sil = intended.clone();
    if on_silent == "warn" {
        sil.extend(silent.iter().cloned());
    }
    sil.sort_by_key(idx_of);
    book.silent = sil;
    if !silent.is_empty() && on_silent == "warn" {
        let listing = silent
            .iter()
            .map(|s| {
                format!(
                    "{} (peak {:.1} dBFS)",
                    s["path"].as_str().unwrap_or(""),
                    s["peak_db"].as_f64().unwrap_or(0.0)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        warn(
            &format!(
                "{} input(s) silent at or below {} dBFS, joined anyway: {listing}",
                silent.len(),
                g(threshold)
            ),
            "silent_inputs",
            vec![("count", json!(silent.len()))],
        );
        book.notes.push(format!(
            "{} input(s) have no audible sound (peak at or below {} dBFS) and were joined anyway: {listing}; pass --on-silent fail or skip to refuse or drop them",
            silent.len(),
            g(threshold)
        ));
    }
    book.skipped = skipped.clone();
    let skipped_idx: Vec<usize> = skipped
        .iter()
        .map(|p| p["index"].as_u64().unwrap_or(0) as usize)
        .collect();
    book.kept = (0..c.inputs.len() + skipped.len())
        .filter(|i| !skipped_idx.contains(i))
        .collect();
    let mut dupes = vec![];
    for (path, ix) in find_duplicates(&orig_inputs) {
        let kept: Vec<usize> = ix.into_iter().filter(|i| book.kept.contains(i)).collect();
        if kept.len() > 1 {
            dupes.push((path, kept));
        }
    }
    book.dupes = dupes
        .iter()
        .map(|(p, ix)| json!({"path": p, "indices": ix}))
        .collect();
    if !dupes.is_empty() {
        let listing = dupes
            .iter()
            .map(|(p, ix)| format!("{p}, {} times", ix.len()))
            .collect::<Vec<_>>()
            .join("; ");
        warn(
            &format!("input(s) listed more than once: {listing}"),
            "duplicate_inputs",
            vec![("count", json!(dupes.len()))],
        );
        book.notes.push(format!(
            "{} input(s) are listed more than once and joined each time: {listing}; fine if the repeat is intended",
            dupes.len()
        ));
    }
    book.pending = pending.clone();
    if !pending.is_empty() {
        let left = c.inputs.len() as i64 - pending.len() as i64;
        let then = if on_missing == "fail" {
            "refuses the join if one is still missing".to_string()
        } else if left >= 2 {
            "skips one that is still missing".to_string()
        } else {
            format!(
                "skips one that is still missing and refuses the join if that leaves fewer than two inputs (only {left} exist{} now)",
                if left == 1 { "s" } else { "" }
            )
        };
        book.notes.push(format!(
            "{} of {} inputs do not exist yet and were planned on as an earlier step's output: {}; a real run {then}",
            pending.len(),
            c.inputs.len() + skipped.len(),
            pending
                .iter()
                .map(|p| p["path"].as_str().unwrap_or(""))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if c.inputs.len() < 2 {
        die_with(
            "input",
            if skipped.is_empty() {
                "give at least two clips".to_string()
            } else {
                format!(
                    "only {} usable input(s) left after skipping {}; nothing to join",
                    c.inputs.len(),
                    skipped.len()
                )
            },
            DieOpts {
                extra: vec![("skipped".into(), json!(skipped))],
                ..Default::default()
            },
        );
    }
    validate_color(&c.pad_color, "--pad-color");
    let metas: Vec<Value> = c.inputs.iter().map(|p| probe(p, Role::Input)).collect();
    for (p, m) in c.inputs.iter().zip(&metas) {
        input_length(m, p);
        refuse_still(
            m,
            p,
            "a join places each clip by its length, and a still has none",
        );
    }
    let dry = |m: &Value| truthy(&m["dry_run"]);
    let pictured: Vec<bool> = c
        .inputs
        .iter()
        .zip(&metas)
        .map(|(p, m)| {
            if dry(m) {
                !AUDIO_MEDIA_EXT.contains(&ext_of(p).to_lowercase().as_str())
            } else {
                truthy(&m["video"])
            }
        })
        .collect();
    if metas.iter().all(dry) {
        book.notes.push(format!(
            "no input exists yet: {} join was planned from the file extensions",
            if pictured.iter().any(|x| *x) {
                "a video"
            } else {
                "an audio"
            }
        ));
    }
    if !pictured.iter().any(|x| *x) {
        for (p, m) in c.inputs.iter().zip(&metas) {
            if !truthy(&m["audio"]) {
                die(format!("{p} has neither a video nor an audio stream"));
            }
        }
        if let Some(f) = cut_flag {
            die(format!(
                "{f} moves the sound against a picture, and these clips have none"
            ));
        }
        if c.copy {
            die(
                "--copy joins video clips; an audio-only join resamples every clip to one format, which a copy cannot do",
            );
        }
        return join_audio(&c, &metas, &mut book);
    }
    for ((p, m), pic) in c.inputs.iter().zip(&metas).zip(&pictured) {
        if !pic {
            let measured: Vec<&String> = c
                .inputs
                .iter()
                .zip(&metas)
                .filter(|(_, mm)| truthy(&mm["video"]) && !dry(mm))
                .map(|(q, _)| q)
                .collect();
            let planned: Vec<&String> = c
                .inputs
                .iter()
                .zip(&metas)
                .zip(&pictured)
                .filter(|((_, mm), pc)| **pc && dry(mm))
                .map(|((q, _), _)| q)
                .collect();
            let other = if let Some(q) = measured.first() {
                format!("{q} has one")
            } else if let Some(q) = planned.first() {
                format!(
                    "{q}, which does not exist yet, is expected to have one (its extension is not an audio one)"
                )
            } else {
                String::new()
            };
            let head = if dry(m) {
                format!(
                    "{p} does not exist yet, and its audio extension says it will have no video stream"
                )
            } else {
                format!("{p} has no video stream")
            };
            die(if other.is_empty() {
                head
            } else {
                format!("{head} while {other}; join audio with audio or give every clip a picture")
            });
        }
    }
    if c.copy {
        return join_copy(&c, &metas, &mut book);
    }
    join_video(&c, &metas, &mut book, cut_flag, cut_s);
}

/// join_audio(args, metas): audio-only inputs, one rate and layout, acrossfade or concat.
fn join_audio(c: &Call, metas: &[Value], book: &mut Book) {
    let n = c.inputs.len();
    let durs: Vec<f64> = metas
        .iter()
        .map(|m| m["duration"].as_f64().unwrap_or(0.0))
        .collect();
    let d = if c.transition != "none" {
        c.duration
    } else {
        0.0
    };
    book.place_silent(&durs, d);
    book.note_short_segments(&c.inputs, metas, MIN_AUDIO_SEGMENT, "0.05s");
    let dry = st().dry_run;
    for (p, dur) in c.inputs.iter().zip(&durs) {
        if d != 0.0 && *dur <= d * 2.0 && !dry {
            die(format!(
                "{p} is only {dur:.2}s, too short for a {d:.2}s crossfade; shorten --duration"
            ));
        }
    }
    let real: Vec<&Value> = metas.iter().filter(|m| !truthy(&m["dry_run"])).collect();
    let known: Vec<&Value> = if real.is_empty() {
        metas.iter().collect()
    } else {
        real
    };
    let nz = |v: &Value, dflt: i128| -> i128 {
        match v.as_i64() {
            Some(x) if x != 0 => x as i128,
            _ => dflt,
        }
    };
    let rates: Vec<i128> = known
        .iter()
        .map(|m| nz(&m["audio"]["sample_rate"], 48000))
        .collect();
    let chans: Vec<i128> = known
        .iter()
        .map(|m| nz(&m["audio"]["channels"], 2))
        .collect();
    let rate = c.sample_rate.filter(|r| *r != 0).unwrap_or(rates[0]);
    let channels = c
        .channels
        .filter(|r| *r != 0)
        .unwrap_or_else(|| *chans.iter().max().unwrap());
    let Some(layout) = layout_of(channels) else {
        die(format!(
            "{channels}-channel output has no standard layout here (1, 2, 6 or 8); pass --channels"
        ))
    };
    let distinct = |v: &[i128]| v.iter().any(|x| *x != v[0]);
    if distinct(&rates) {
        info(&format!(
            "sample rates differ ({} Hz); resampling every clip to {rate} Hz",
            rates
                .iter()
                .map(|r| r.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if distinct(&chans) {
        info(&format!(
            "channel counts differ ({}); every clip becomes {layout}",
            chans
                .iter()
                .map(|r| r.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let output = c
        .output
        .clone()
        .unwrap_or_else(|| default_output(&c.inputs[0], "joined"));
    refuse_list_as_output(c, &output);
    if !is_audio_output(&output) {
        refuse_unwritten_output(&output);
        die(format!(
            "audio-only inputs cannot fill a video container: give -o an audio extension ({AUDIO_CODEC_LIST}), not {output}"
        ));
    }
    let mut cmd = ffmpeg_base();
    for p in &c.inputs {
        cmd.extend(["-i".into(), p.clone()]);
    }
    let mut parts: Vec<String> = (0..n)
        .map(|i| {
            format!(
                "[{i}:a:0]aformat=sample_rates={rate}:channel_layouts={layout},asetpts=PTS-STARTPTS[a{i}]"
            )
        })
        .collect();
    if c.transition == "none" {
        parts.push(format!(
            "{}concat=n={n}:v=0:a=1[aout]",
            (0..n).map(|i| format!("[a{i}]")).collect::<String>()
        ));
    } else {
        let mut prev = "a0".to_string();
        for i in 1..n {
            let out = if i < n - 1 {
                format!("ax{i}")
            } else {
                "aout".into()
            };
            parts.push(format!(
                "[{prev}][a{i}]acrossfade=d={}:c1=tri:c2=tri[{out}]",
                g(d)
            ));
            prev = out;
        }
    }
    cmd.extend([
        "-filter_complex".into(),
        parts.join(";"),
        "-map".into(),
        "[aout]".into(),
        "-vn".into(),
    ]);
    cmd.extend(audio_codec_for(&output, None));
    cmd.push(output.clone());
    run_ffmpeg(cmd, true);
    let expected = book.unpending_length(&durs, d);
    let r = probe(&output, Role::Output);
    let au = r["audio"].clone();
    if !dry {
        if truthy(&r["video"]) {
            die(format!("{output} unexpectedly contains a video stream"));
        }
        if au["sample_rate"].as_i64().map(i128::from) != Some(rate)
            || au["channels"].as_i64().map(i128::from) != Some(channels)
        {
            die(format!(
                "{output} is {} Hz {} ch, expected {rate} Hz {channels} ch",
                py_str(&au["sample_rate"]),
                py_str(&au["channels"])
            ));
        }
    }
    info(&format!(
        "wrote {output} ({}, {}, audio {} {channels}ch {rate}Hz, {n} clips, {})",
        fmt_secs(r["duration"].as_f64()),
        expected_text(expected),
        crate::py::in_words(&au["codec"]),
        if d != 0.0 { "crossfade" } else { "butt join" }
    ));
    let overlap = book.overlap_report(&durs, expected);
    let mut extra: Vec<(String, Value)> = vec![("mode".into(), json!("audio"))];
    extra.extend(overlap);
    extra.extend(book.reported());
    extra.extend([
        ("clips".to_string(), json!(n)),
        (
            "transition".into(),
            json!(if d != 0.0 {
                c.transition.as_str()
            } else {
                "none"
            }),
        ),
        ("expected_duration".into(), json!(expected)),
        ("sample_rate".into(), json!(rate)),
        ("channels".into(), json!(channels)),
        ("video".into(), json!(false)),
        ("expect_streams".into(), json!({"audio": 1})),
    ]);
    emit(&output, extra);
}

/// output_rate(fps, first, asked): the join's frame rate as an exact fraction.
fn output_rate(fps: f64, first: &Value, asked: bool) -> (i128, i128) {
    if !asked {
        for key in ["r_frame_rate", "avg_frame_rate"] {
            let text = match &first[key] {
                Value::String(s) if !s.is_empty() => s.clone(),
                _ => String::new(),
            };
            let Some(q) = fraction_of(&text) else {
                continue;
            };
            let qf = q.0 as f64 / q.1 as f64;
            if q.0 > 0
                && q.0 <= 240 * q.1
                && ((qf - fps).abs() < 1e-3 || short_last_frame(first, q))
            {
                return q;
            }
        }
    }
    exact_rate_opt(fps).unwrap_or((30, 1))
}

/// short_last_frame(video, q)
fn short_last_frame(v: &Value, q: (i128, i128)) -> bool {
    let nb = v["nb_frames"].as_f64().unwrap_or(0.0);
    let dur = v["duration"].as_f64().unwrap_or(0.0);
    if nb == 0.0 || nb < 2.0 || dur == 0.0 || q.0 <= 0 {
        return false;
    }
    let step = q.1 as f64 / q.0 as f64;
    (dur - (nb - 1.0) * step).abs() < 0.25 * step && (dur - nb * step).abs() > 0.25 * step
}

/// with_whole_picture(meta, q)
fn with_whole_picture(meta: &Value, q: (i128, i128)) -> Value {
    // Matroska tells the length of a stream in a tag. The length of the whole file has the priming of
    // AAC in it, and gave the clip a frame more than it has.
    let mut known = meta.clone();
    for stream in ["video", "audio"] {
        if meta[stream]["duration"].is_null()
            && let Some(own) = crate::analysis::own_length(&meta[stream])
        {
            known[stream]["duration"] = json!(own);
        }
    }
    let meta = &known;
    let v = &meta["video"];
    let text = match &v["r_frame_rate"] {
        Value::String(s) if !s.is_empty() => s.clone(),
        _ => String::new(),
    };
    let mut own = fraction_of(&text).unwrap_or(q);
    if !(own.0 > 0 && own.0 <= 240 * own.1) {
        own = q;
    }
    if !short_last_frame(v, own) {
        return meta.clone();
    }
    let nb = v["nb_frames"].as_i64().unwrap_or(0) as i128;
    // float(Fraction(nb) / own)
    let dur = (nb * own.1) as f64 / own.0 as f64;
    let mut m = meta.clone();
    m["video"]["duration"] = json!(dur);
    m
}

/// clip_frames(meta, length, q)
fn clip_frames(meta: &Value, length: f64, q: (i128, i128)) -> i64 {
    let exact = length * q.0 as f64 / q.1 as f64;
    let vlen = meta["video"]["duration"].as_f64().unwrap_or(0.0);
    let frames = if vlen != 0.0 && length > vlen {
        (exact - 0.01).ceil() as i64
    } else {
        round_int(exact)
    };
    if truthy(&meta["dry_run"]) {
        frames
    } else {
        frames.max(1)
    }
}

/// frame_time(frames, q): the time of frame `frames`, rounded down to the microsecond.
fn frame_time(frames: i64, q: (i128, i128)) -> String {
    let us = (frames as i128 * q.1 * 1_000_000).div_euclid(q.0);
    let text = format!(
        "{}.{:06}",
        us.div_euclid(1_000_000),
        us.rem_euclid(1_000_000)
    );
    let t = text.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() {
        "0".into()
    } else {
        t.to_string()
    }
}

/// decision.warn_mostly_cropped(video, out_w, out_h)
fn warn_mostly_cropped(video: &Value, w: i64, h: i64) {
    let (d0, d1) = display_size(video);
    if d0 == 0 || d1 == 0 || w == 0 || h == 0 {
        return;
    }
    let (w, h, d0, d1) = (w as f64, h as f64, d0 as f64, d1 as f64);
    let part = (w * d1 / (h * d0)).min(h * d0 / (w * d1));
    if part < 0.5 {
        warn(
            &format!(
                "the crop keeps {:.0}% of the picture: the source is {}x{} and the frame {}x{}, another shape. --fit pad keeps all of it with bars, --fit blur over a blurred copy",
                part * 100.0,
                d0 as i64,
                d1 as i64,
                w as i64,
                h as i64
            ),
            "picture_mostly_cropped",
            vec![
                ("fraction", json!(round_to(part, 3))),
                ("source", json!(format!("{}x{}", d0 as i64, d1 as i64))),
                ("frame", json!(format!("{}x{}", w as i64, h as i64))),
            ],
        );
    }
}

fn join_video(
    c: &Call,
    metas: &[Value],
    book: &mut Book,
    cut_flag: Option<&str>,
    cut_s: Option<f64>,
) {
    let first = &metas[0]["video"];
    let (fw, fh) = display_size(first);
    let (mut w, mut h): (i64, i64) = if c.width != 0 && c.height != 0 {
        (c.width as i64, c.height as i64)
    } else if c.width != 0 {
        let w = c.width as i64;
        (
            w,
            if fw != 0 {
                round_int(w as f64 * fh as f64 / fw as f64)
            } else {
                w
            },
        )
    } else if c.height != 0 {
        let h = c.height as i64;
        (
            if fh != 0 {
                round_int(h as f64 * fw as f64 / fh as f64)
            } else {
                h
            },
            h,
        )
    } else {
        (fw, fh)
    };
    let mut fps = c
        .fps
        .or_else(|| first["fps"].as_f64().filter(|f| *f != 0.0))
        .unwrap_or(30.0);
    if (fps - fps.round_ties_even()).abs() < 0.02 {
        fps = fps.round_ties_even();
    }
    let rate_q = output_rate(fps, first, c.fps.is_some());
    let fps = rate_q.0 as f64 / rate_q.1 as f64;
    w -= w.rem_euclid(2);
    h -= h.rem_euclid(2);
    book.note_short_segments(
        &c.inputs,
        metas,
        MIN_SEGMENT_FRAMES as f64 / fps,
        &format!("{MIN_SEGMENT_FRAMES} frames at {} fps", g(fps)),
    );
    let durs: Vec<f64> = metas
        .iter()
        .map(|m| m["duration"].as_f64().unwrap_or(0.0))
        .collect();
    let mut d = if c.transition != "none" {
        c.duration
    } else {
        0.0
    };
    let lmetas: Vec<Value> = metas
        .iter()
        .map(|m| with_whole_picture(m, rate_q))
        .collect();
    let frames: Vec<i64> = lmetas
        .iter()
        .map(|m| clip_frames(m, av_clip_length(m, fps), rate_q))
        .collect();
    let tframes: i64 = if c.transition != "none" {
        round_int(d * fps).max(1)
    } else {
        0
    };
    d = tframes as f64 / fps;
    let lens: Vec<f64> = frames.iter().map(|f| *f as f64 / fps).collect();
    let cut_f: i64 = match cut_s {
        Some(s) if s != 0.0 => round_int(s * fps),
        _ => 0,
    };
    if let Some(s) = cut_s.filter(|s| *s != 0.0)
        && (cut_f < 1 || frames.iter().any(|nf| 0 < *nf && *nf <= cut_f))
    {
        refuse(
            "input",
            "audio_cut_too_long",
            format!(
                "{} {} is not between one frame ({:.3} s) and the length of the shortest clip ({:.3} s): it takes that much of a clip",
                cut_flag.unwrap_or(""),
                g(s),
                1.0 / fps,
                *frames.iter().min().unwrap() as f64 / fps
            ),
            Some("give a shorter value".into()),
            json!({"frames": frames}),
        );
    }
    book.place_silent(&lens, d);
    let dry = st().dry_run;
    for (p, nf) in c.inputs.iter().zip(&frames) {
        if d != 0.0 && *nf <= tframes * 2 && !dry {
            die(format!(
                "{p} is only {:.2}s, too short for a {d:.2}s transition; shorten --duration",
                *nf as f64 / fps
            ));
        }
    }
    let at = |frame: i64| -> i64 {
        round_frac(frame as i128 * JOIN_AUDIO_RATE * rate_q.1, rate_q.0) as i64
    };
    let mut starts = vec![];
    let mut start = 0i64;
    for nf in &frames {
        starts.push(start);
        start += nf - tframes;
    }
    let samples: Vec<i64> = starts
        .iter()
        .zip(&frames)
        .map(|(s0, nf)| at(s0 + nf) - at(*s0))
        .collect();
    let overlaps: Vec<i64> = starts.iter().map(|s0| at(s0 + tframes) - at(*s0)).collect();

    let mut cmd = ffmpeg_base();
    let mut extra_inputs: Vec<String> = vec![];
    let mut parts: Vec<String> = vec![];
    let n = c.inputs.len();
    for p in &c.inputs {
        cmd.extend(["-i".into(), p.clone()]);
    }
    let mut audio_src: Vec<String> = vec![];
    let mut added = 0;
    for (i, m) in metas.iter().enumerate() {
        if truthy(&m["audio"]) {
            audio_src.push(format!("{i}:a:0"));
        } else {
            let idx = n + added;
            extra_inputs.extend([
                "-f".into(),
                "lavfi".into(),
                "-t".into(),
                format!("{:.3}", durs[i]),
                "-i".into(),
                "anullsrc=r=48000:cl=stereo".into(),
            ]);
            audio_src.push(format!("{idx}:a:0"));
            added += 1;
        }
    }
    cmd.extend(extra_inputs);
    let hdr_meta = metas.iter().find(|m| truthy(&m["video"]["bt2020_or_hdr"]));
    let pixfmt = if hdr_meta.is_some() {
        "yuv420p10le"
    } else {
        "yuv420p"
    };
    let line = hdr_meta.unwrap_or(&metas[0]);
    let chroma_pad = c.fit != "crop" && draws_chroma(&[c.pad_color.as_str()], line);
    let convert = mix_color_chains_line(metas, line, chroma_pad);
    for (p, m) in c.inputs.iter().zip(metas) {
        if let Some(text) = square_pixels_note(&m["video"], p) {
            note(text);
        }
    }
    let geo = |i: usize| -> String {
        let sq = square_pixels(&metas[i]["video"]);
        let sq = if sq.is_empty() {
            String::new()
        } else {
            format!("{sq},")
        };
        if c.fit == "crop" {
            warn_mostly_cropped(&metas[i]["video"], w, h);
            return format!("{sq}scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}");
        }
        let pad = format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=");
        format!(
            "{sq}scale={w}:{h}:force_original_aspect_ratio=decrease,{}",
            drawn_chain_full(
                &format!("{pad}{}", c.pad_color),
                &as_limited(&metas[i]),
                &[c.pad_color.as_str()],
                &format!("{pad}black"),
                line,
                &format!("pad{i}"),
                true,
            )
        )
    };
    let real: Vec<&Value> = metas.iter().filter(|m| !truthy(&m["dry_run"])).collect();
    let known: Vec<&Value> = if real.is_empty() {
        metas.iter().collect()
    } else {
        real
    };
    let chans: Vec<i128> = known
        .iter()
        .map(|m| match m["audio"]["channels"].as_i64() {
            Some(x) if x != 0 => x as i128,
            _ => 2,
        })
        .collect();
    let channels = c
        .channels
        .filter(|x| *x != 0)
        .unwrap_or_else(|| *chans.iter().max().unwrap());
    let Some(layout) = layout_of(channels) else {
        die(format!(
            "{channels}-channel output has no standard layout here (1, 2, 6 or 8); pass --channels"
        ))
    };
    if chans.iter().any(|x| *x != chans[0]) {
        info(&format!(
            "channel counts differ ({}); every clip becomes {layout}",
            chans
                .iter()
                .map(|r| r.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for i in 0..n {
        parts.push(format!(
            "[{i}:v]{}{},setsar=1,setpts=PTS-STARTPTS,fps={}/{},format={pixfmt}[v{i}]",
            convert[i],
            geo(i),
            rate_q.0,
            rate_q.1
        ));
        let shift = if truthy(&metas[i]["audio"]) {
            format!("{},", av_trim(stream_starts(&metas[i]).0, None, 0.0).1)
        } else {
            String::new()
        };
        parts.push(format!(
            "[{}]{shift}aformat=sample_rates=48000:channel_layouts={layout},asetpts=PTS-STARTPTS[a{i}]",
            audio_src[i]
        ));
    }
    let lead_given = c.audio_lead.is_some() && cut_f != 0;
    let lag_given = c.audio_lag.is_some() && cut_f != 0;
    for i in 0..n {
        let vlen = lmetas[i]["video"]["duration"]
            .as_f64()
            .filter(|x| *x != 0.0)
            .unwrap_or(lens[i]);
        let have = round_int(vlen * fps);
        let hold = if frames[i] > have {
            format!("tpad=stop_mode=clone:stop={},", frames[i] - have + 1)
        } else {
            String::new()
        };
        let last = i < n - 1;
        let vs = if lead_given && i != 0 { cut_f } else { 0 };
        let ve = frames[i] - if lag_given && last { cut_f } else { 0 };
        let a0 = if lag_given && i != 0 { at(cut_f) } else { 0 };
        let a1 = samples[i] - if lead_given && last { at(cut_f) } else { 0 };
        parts.push(format!(
            "[v{i}]{hold}trim={}end_frame={ve}{}[vp{i}]",
            if vs != 0 {
                format!("start_frame={vs}:")
            } else {
                String::new()
            },
            if vs != 0 { ",setpts=PTS-STARTPTS" } else { "" }
        ));
        parts.push(format!(
            "[a{i}]apad=whole_len={},atrim={}end_sample={a1}{}[ap{i}]",
            samples[i],
            if a0 != 0 {
                format!("start_sample={a0}:")
            } else {
                String::new()
            },
            if a0 != 0 { ",asetpts=PTS-STARTPTS" } else { "" }
        ));
    }
    if cut_f != 0 {
        parts.push(format!(
            "{}concat=n={n}:v=1:a=0[vout]",
            (0..n).map(|i| format!("[vp{i}]")).collect::<String>()
        ));
        parts.push(format!(
            "{}concat=n={n}:v=0:a=1[aout]",
            (0..n).map(|i| format!("[ap{i}]")).collect::<String>()
        ));
    } else if c.transition == "none" {
        parts.push(format!(
            "{}concat=n={n}:v=1:a=1[vout][aout]",
            (0..n)
                .map(|i| format!("[vp{i}][ap{i}]"))
                .collect::<String>()
        ));
    } else {
        let (mut vprev, mut aprev) = ("vp0".to_string(), "ap0".to_string());
        let mut start = 0i64;
        for i in 1..n {
            start += frames[i - 1] - tframes;
            let vout = if i < n - 1 {
                format!("vx{i}")
            } else {
                "vout".into()
            };
            let aout = if i < n - 1 {
                format!("ax{i}")
            } else {
                "aout".into()
            };
            parts.push(format!(
                "[{vprev}][vp{i}]xfade=transition={}:duration={}:offset={}[{vout}]",
                c.transition,
                frame_time(tframes, rate_q),
                frame_time(start, rate_q)
            ));
            parts.push(format!(
                "[{aprev}][ap{i}]acrossfade=ns={}:c1=tri:c2=tri[{aout}]",
                overlaps[i]
            ));
            vprev = vout;
            aprev = aout;
        }
    }
    let pending_any = |ms: &[Value]| ms.iter().any(|m| truthy(&m["dry_run"]));
    if truthy(&metas[0]["dry_run"]) && !(c.width != 0 && c.height != 0 && c.fps.is_some()) {
        book.notes.push(format!(
            "the first input is pending, so the planned frame and rate ({w}x{h} @ {}fps) are placeholders: a real run takes them from that file",
            g(fps)
        ));
    }
    if d != 0.0 && pending_any(&metas[..metas.len() - 1]) {
        book.notes.push("the planned xfade offsets count each pending input as 0 s long: a real run offsets by its measured length".into());
    } else if d == 0.0 && pending_any(metas) {
        book.notes.push("the planned trim lengths count each pending input as 0 s long: a real run trims or holds it to its measured length".into());
    }
    let output = c
        .output
        .clone()
        .unwrap_or_else(|| default_output_ext(&c.inputs[0], "joined", "mp4"));
    refuse_list_as_output(c, &output);
    cmd.extend([
        "-filter_complex".into(),
        parts.join(";"),
        "-map".into(),
        "[vout]".into(),
        "-map".into(),
        "[aout]".into(),
    ]);
    cmd.extend(["-fps_mode".into(), "passthrough".into()]);
    cmd.extend(video_args_mixed(
        hdr_meta.unwrap_or(&metas[0]),
        c.crf,
        &c.preset,
    ));
    cmd.extend(aac_args());
    if let Some(r) = c.sample_rate.filter(|r| *r != 0) {
        cmd.extend(["-ar".into(), r.to_string()]);
    }
    cmd.push(output.clone());
    run_ffmpeg(cmd, true);
    let mut expected = book.unpending_length(&lens, d);
    if let Some(e) = expected
        && cut_f != 0
    {
        expected = Some(round_to(e - (cut_f * (n as i64 - 1)) as f64 / fps, 3));
    }
    let r = probe(&output, Role::Output);
    let measured = r["video"]["duration"]
        .as_f64()
        .filter(|x| *x != 0.0)
        .or_else(|| r["duration"].as_f64());
    let mut verification = vec![];
    if let (Some(e), Some(m)) = (expected, measured)
        && !dry
    {
        let tol = (DURATION_TOLERANCE_FRAMES / fps).max(DURATION_TOLERANCE_MIN);
        verification.push(json!({"step": "duration", "property": "video_duration",
            "ok": (m - e).abs() <= tol, "measured": round_to(m, 3), "expected": e,
            "delta": round_to(m - e, 3), "tolerance": round_to(tol, 3),
            "provenance": "input_premeasurement", "inputs_total": round_to(lens.iter().sum::<f64>(), 3)}));
    }
    let substituted: Vec<String> = c
        .inputs
        .iter()
        .zip(metas)
        .filter(|(_, m)| !truthy(&m["audio"]))
        .map(|(p, _)| p.clone())
        .collect();
    if !substituted.is_empty() {
        book.notes.push(format!(
            "{} clip(s) had no audio stream; their span of the join is generated silence: {}",
            substituted.len(),
            substituted
                .iter()
                .map(|p| basename(p))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    info(&format!(
        "wrote {output} ({}, {}, {w}x{h} @ {}fps, {n} clips, {})",
        fmt_secs(measured),
        expected_text(expected),
        g(fps),
        c.transition
    ));
    let overlap = if cut_f != 0 {
        vec![]
    } else {
        book.overlap_report(&lens, expected)
    };
    let mut extra: Vec<(String, Value)> = vec![("mode".into(), json!("video"))];
    extra.extend(overlap);
    extra.extend(book.reported());
    extra.extend([
        ("clips".to_string(), json!(n)),
        ("transition".into(), json!(c.transition)),
        ("expected_duration".into(), json!(expected)),
        (
            "frame_rate".into(),
            json!(format!("{}/{}", rate_q.0, rate_q.1)),
        ),
        ("clip_frames".into(), json!(frames)),
        ("transition_frames".into(), json!(tframes)),
    ]);
    if cut_f != 0 && c.audio_lead.is_some() {
        extra.push(("audio_lead_seconds".into(), json!(cut_f as f64 / fps)));
    }
    if cut_f != 0 && c.audio_lag.is_some() {
        extra.push(("audio_lag_seconds".into(), json!(cut_f as f64 / fps)));
    }
    extra.extend([
        ("verification".to_string(), json!(verification)),
        ("expect_streams".into(), json!({"video": 1, "audio": 1})),
        ("stream_reference".into(), json!(metas)),
        ("audio_substituted".into(), json!(substituted)),
        (
            "dropped_non_av_streams".into(),
            json!(metas.iter().any(crate::probe::other_streams)),
        ),
    ]);
    emit(&output, extra);
}

// ---- --copy ------------------------------------------------------------------------------------

fn ffprobe_cmd(args: &[&str]) -> Vec<String> {
    let mut cmd = vec![require_tool("ffprobe")];
    cmd.extend(args.iter().map(|s| s.to_string()));
    cmd
}

/// _copy_doc(path): the first video and audio stream with extradata hashes, and the layout.
fn copy_doc(path: &str) -> Option<Value> {
    let out = run_quiet(ffprobe_cmd(&[
        "-v",
        "error",
        "-show_data_hash",
        "sha256",
        "-show_streams",
        "-show_format",
        "-of",
        "json",
        path,
    ]));
    if out.code != 0 {
        return None;
    }
    let mut doc: Value = serde_json::from_str(&out.stdout).ok()?;
    if !doc.is_object() {
        return None;
    }
    let every: Vec<Value> = doc["streams"].as_array().cloned().unwrap_or_default();
    let attached = |s: &Value| truthy(&s["disposition"]["attached_pic"]);
    let streams: Vec<&Value> = every.iter().filter(|s| !attached(s)).collect();
    let keep: Vec<Value> = ["video", "audio"]
        .iter()
        .filter_map(|k| {
            streams
                .iter()
                .find(|s| s["codec_type"] == *k)
                .map(|s| (*s).clone())
        })
        .collect();
    let indices: Vec<Value> = keep.iter().map(|s| s["index"].clone()).collect();
    doc["streams"] = json!(keep);
    doc["layout"] = json!({"streams": every.len(), "indices": indices});
    Some(doc)
}

/// _video_packets(path, limit): the flags of the first video stream's packets.
fn video_packets(path: &str, limit: Option<i64>) -> Vec<String> {
    let mut args = vec![
        "-v",
        "error",
        "-select_streams",
        "V:0",
        "-show_entries",
        "packet=flags",
        "-of",
        "csv=p=0",
    ];
    let iv;
    if let Some(l) = limit {
        iv = format!("%+#{l}");
        args.extend(["-read_intervals", iv.as_str()]);
    }
    args.push(path);
    let out = run_quiet(ffprobe_cmd(&args));
    if out.code != 0 {
        return vec![];
    }
    out.stdout.split_whitespace().map(String::from).collect()
}

/// _aac_priming_seconds(path, sample_rate)
fn aac_priming_seconds(path: &str, sample_rate: i64) -> Option<f64> {
    let out = run_quiet(ffprobe_cmd(&[
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-read_intervals",
        "%+#1",
        "-show_entries",
        "packet=pts:packet_side_data=skip_samples",
        "-of",
        "json",
        path,
    ]));
    if out.code != 0 || sample_rate == 0 {
        return None;
    }
    let doc: Value = serde_json::from_str(if out.stdout.is_empty() {
        "{}"
    } else {
        &out.stdout
    })
    .ok()?;
    let packet = doc.get("packets")?.as_array()?.first()?.clone();
    let mut total: i64 = 0;
    if let Some(list) = packet.get("side_data_list") {
        for side in list.as_array()? {
            match side.get("skip_samples") {
                None => {}
                Some(v) => total += v.as_i64()?,
            }
        }
    }
    Some(total as f64 / sample_rate as f64)
}

/// _decoded_audio_seconds(path)
fn decoded_audio_seconds(path: &str) -> Option<f64> {
    let mut cmd = ffmpeg_base();
    cmd.extend(
        [
            "-v", "error", "-i", path, "-map", "0:a:0", "-ac", "1", "-ar", "8000", "-f", "u8", "-",
        ]
        .map(String::from),
    );
    let out = run_analysis(cmd, false, false);
    if out.code == 0 {
        Some(out.raw.len() as f64 / 8000.0)
    } else {
        None
    }
}

/// _stream_span(path, kind, duration, start)
fn stream_span(path: &str, kind: &str, duration: f64, start: f64) -> Option<(f64, f64)> {
    let sel = format!("{kind}:0");
    let mut args = vec![
        "-v",
        "error",
        "-select_streams",
        sel.as_str(),
        "-show_entries",
        "packet=pts_time,dts_time,duration_time",
        "-of",
        "json",
    ];
    let iv;
    if duration > 3.0 * SPAN_TAIL_SECONDS {
        iv = format!(
            "%+#{SPAN_HEAD_PACKETS},{:.3}%",
            start + duration - SPAN_TAIL_SECONDS
        );
        args.extend(["-read_intervals", iv.as_str()]);
    }
    args.push(path);
    let out = run_quiet(ffprobe_cmd(&args));
    let packets: Vec<Value> = if out.code == 0 {
        let doc: Value = serde_json::from_str(if out.stdout.is_empty() {
            "{}"
        } else {
            &out.stdout
        })
        .ok()?;
        doc["packets"].as_array().cloned().unwrap_or_default()
    } else {
        vec![]
    };
    let num = |v: &Value| -> Option<f64> {
        match v {
            Value::String(s) => crate::state::parse_py_float(s),
            Value::Number(n) => n.as_f64(),
            _ => None,
        }
    };
    let mut times = vec![];
    for pkt in &packets {
        let t = match pkt.get("pts_time") {
            Some(v) => num(v)?,
            None => num(pkt.get("dts_time")?)?,
        };
        let d = match pkt.get("duration_time") {
            Some(v) if truthy(v) => num(v).unwrap_or(0.0),
            _ => 0.0,
        };
        times.push((t, t + d));
    }
    if times.is_empty() {
        return None;
    }
    let first = times.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
    let last = times.iter().map(|x| x.1).fold(f64::NEG_INFINITY, f64::max);
    if duration > 3.0 * SPAN_TAIL_SECONDS
        && (packets.len() as i64 <= SPAN_HEAD_PACKETS
            || last < start + duration - SPAN_TAIL_SECONDS)
    {
        return stream_span(path, kind, 0.0, start);
    }
    Some((first, last))
}

fn copy_mismatch(msg: String, hint: &str, details: Value) -> ! {
    refuse(
        "input",
        "join_copy_mismatch",
        msg,
        Some(hint.to_string()),
        details,
    )
}

/// join_copy(args, metas): the concat demuxer with -c copy, checked before and measured after.
fn join_copy(c: &Call, metas: &[Value], book: &mut Book) {
    if c.transition != "none" {
        die(
            "--copy joins without a transition: pass --transition none (a transition re-encodes the frames it blends)",
        );
    }
    if c.width != 0 || c.height != 0 || c.fps.is_some() {
        die(
            "--copy keeps every clip's own frame and rate: --width, --height and --fps need a re-encode, so drop --copy",
        );
    }
    if c.sample_rate.is_some_and(|x| x != 0) || c.channels.is_some_and(|x| x != 0) {
        die(
            "--copy keeps every clip's own sound: --sample-rate and --channels need a re-encode, so drop --copy",
        );
    }
    let mut encoder = vec![];
    if st().codec.is_some() {
        encoder.push("--codec");
    }
    let on_chip = {
        let s = st();
        s.gpu.on && s.gpu.source == Some("flag")
    };
    if on_chip {
        encoder.push("--hw");
    }
    if c.quality_given {
        encoder.push("--quality");
    }
    if !encoder.is_empty() {
        die(format!(
            "--copy keeps every clip's own encoding: {} choose(s) an encode, so drop --copy",
            encoder.join(", ")
        ));
    }
    let output = c.output.clone().unwrap_or_else(|| {
        let ext = ext_of(&c.inputs[0]);
        let ext = ext.trim_start_matches('.');
        default_output_ext(
            &c.inputs[0],
            "joined",
            if ext.is_empty() { "mp4" } else { ext },
        )
    });
    let inputs_ref: Vec<&str> = c.inputs.iter().map(String::as_str).collect();
    guard_sidecar(&output, &inputs_ref, &[]);
    refuse_list_as_output(c, &output);
    let ext = ext_of(&output).to_lowercase();
    let mov_output = [".mp4", ".mov", ".m4v"].contains(&ext.as_str());
    let n = c.inputs.len();
    let pending = metas.iter().any(|m| truthy(&m["dry_run"]));
    if pending {
        book.notes.push("--copy: an input does not exist yet, so whether the clips match is checked when a real run has them".into());
    } else {
        let docs: Vec<Option<Value>> = c.inputs.iter().map(|p| copy_doc(p)).collect();
        let unreadable: Vec<&str> = c
            .inputs
            .iter()
            .zip(&docs)
            .filter(|(_, d)| d.is_none())
            .map(|(p, _)| p.as_str())
            .collect();
        if !unreadable.is_empty() {
            die(format!(
                "--copy: could not read the streams of {}",
                unreadable.join(", ")
            ));
        }
        let docs: Vec<Value> = docs.into_iter().map(Option::unwrap).collect();
        let moved: Vec<Value> = c
            .inputs
            .iter()
            .zip(&docs)
            .enumerate()
            .filter(|(i, (_, d))| *i != 0 && d["layout"] != docs[0]["layout"])
            .map(|(i, (p, d))| {
                json!({"index": i, "path": p, "differs": {"stream_layout": [docs[0]["layout"], d["layout"]]}})
            })
            .collect();
        if !moved.is_empty() {
            copy_mismatch(
                format!(
                    "--copy: {} lay(s) out their streams differently from {} (count or order, cover art included); the concat demuxer maps streams by position",
                    moved
                        .iter()
                        .map(|m| m["path"].as_str().unwrap_or("").to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                    c.inputs[0]
                ),
                "drop --copy to re-encode them to one layout",
                json!({"clips": moved}),
            );
        }
        let sigs: Vec<Vec<Map<String, Value>>> = docs.iter().map(stream_signature).collect();
        let mut mismatched: Vec<(usize, String, Map<String, Value>)> = vec![];
        for (i, (p, sig)) in c.inputs.iter().zip(&sigs).enumerate() {
            if i == 0 || signatures_match(&sigs[0], sig, &ext) {
                continue;
            }
            let mut differs = Map::new();
            if sig.len() == sigs[0].len() {
                for (a, b) in sigs[0].iter().zip(sig) {
                    for (k, av) in a {
                        let bv = b.get(k).cloned().unwrap_or(Value::Null);
                        if k != "extradata_hash" && *av != bv {
                            differs.insert(k.clone(), json!([av, bv]));
                        }
                    }
                }
            } else {
                differs.insert("streams".into(), json!([sigs[0].len(), sig.len()]));
            }
            mismatched.push((i, p.clone(), differs));
        }
        if !mismatched.is_empty() {
            let listing = mismatched
                .iter()
                .map(|(_, p, d)| {
                    let body = d
                        .iter()
                        .map(|(k, v)| format!("{k} {} (not {})", py_str(&v[1]), py_str(&v[0])))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!(
                        "{p}: {}",
                        if body.is_empty() {
                            "codec configuration (extradata) differs".to_string()
                        } else {
                            body
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            let clips: Vec<Value> = mismatched
                .iter()
                .map(|(i, p, d)| json!({"index": i, "path": p, "differs": d}))
                .collect();
            copy_mismatch(
                format!(
                    "--copy: {} clip(s) do not match the first one: {listing}",
                    mismatched.len()
                ),
                "drop --copy to re-encode them to one format",
                json!({"clips": clips}),
            );
        }
        let hidden: Vec<&String> = c
            .inputs
            .iter()
            .filter(|p| {
                video_packets(p, Some(COPY_PREROLL_PACKETS))
                    .concat()
                    .contains('D')
            })
            .collect();
        if !hidden.is_empty() {
            copy_mismatch(
                format!(
                    "--copy: {} hide(s) frames before their start (an edit list), which a copy join would show",
                    hidden
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "drop --copy, or re-cut those clips with ffmpeg-skill cut --accurate",
                json!({"clips": hidden.iter().map(|p| json!({"path": p, "differs": {"edit_list": true}})).collect::<Vec<_>>()}),
            );
        }
        let mut gaps: Vec<(String, [f64; 2], [f64; 2])> = vec![];
        for (p, m) in c.inputs.iter().zip(metas) {
            if !(truthy(&m["video"]) && truthy(&m["audio"])) {
                continue;
            }
            let length = m["duration"].as_f64().unwrap_or(0.0);
            let origin = m["start_time"].as_f64().unwrap_or(0.0);
            let spans = (
                stream_span(p, "V", length, origin),
                stream_span(p, "a", length, origin),
            );
            let (Some((vb, ve)), Some((ab, ae))) = spans else {
                copy_mismatch(
                    format!(
                        "--copy: could not measure where picture and sound start and end in {p} (a packet without a time), so a gap at the join could not be ruled out"
                    ),
                    "drop --copy to re-encode the join",
                    json!({"clips": [{"path": p, "differs": {"av_span": "unmeasured"}}]}),
                );
            };
            if (vb - ab).abs() > COPY_AV_GAP || (ve - ae).abs() > COPY_AV_GAP {
                gaps.push((
                    p.clone(),
                    [round_to(vb, 3), round_to(ve, 3)],
                    [round_to(ab, 3), round_to(ae, 3)],
                ));
            }
        }
        if !gaps.is_empty() {
            let span = |x: &[f64; 2]| format!("{:.3}-{:.3}s", x[0], x[1]);
            let listing = gaps
                .iter()
                .map(|(p, v, a)| format!("{p} (video {}, audio {})", span(v), span(a)))
                .collect::<Vec<_>>()
                .join("; ");
            copy_mismatch(
                format!(
                    "--copy: picture and sound start or end more than {:.0} ms apart in {listing}; a copy join would leave that gap at the next clip",
                    COPY_AV_GAP * 1000.0
                ),
                "drop --copy, which trims both streams to one length",
                json!({"clips": gaps.iter().map(|(p, v, a)| json!({"path": p, "differs": {"video_span": v, "audio_span": a}})).collect::<Vec<_>>()}),
            );
        }
        if metas[0]["audio"]["codec"] == "aac" && n > 1 {
            let mut drift = 0.0f64;
            let mut at: Vec<f64> = vec![];
            let mut rows: Vec<Value> = vec![];
            for (index, (path, meta)) in c.inputs.iter().zip(metas).enumerate() {
                let priming = if index == 0 {
                    Some(0.0)
                } else {
                    aac_priming_seconds(path, meta["audio"]["sample_rate"].as_i64().unwrap_or(0))
                };
                let decoded = decoded_audio_seconds(path);
                let v_span = stream_span(
                    path,
                    "V",
                    meta["duration"].as_f64().unwrap_or(0.0),
                    meta["start_time"].as_f64().unwrap_or(0.0),
                );
                let (Some(priming), Some(decoded), Some(v_span)) = (priming, decoded, v_span)
                else {
                    copy_mismatch(
                        format!(
                            "--copy: could not measure the AAC priming or sound length of {path}, so the delay a copy join adds at its seams is unknown"
                        ),
                        "drop --copy to re-encode the join",
                        json!({"clips": [{"index": index, "path": path, "differs": {"aac_drift_ms": null}}]}),
                    );
                };
                drift += priming;
                at.push(drift);
                rows.push(json!({"index": index, "path": path, "differs": {
                    "aac_priming_ms": round_to(priming * 1000.0, 3),
                    "sound_delay_ms": round_to(drift * 1000.0, 3)}}));
                drift += decoded - (v_span.1 - v_span.0);
            }
            let mut wi = 0;
            for (i, x) in at.iter().enumerate() {
                if x.abs() > at[wi].abs() {
                    wi = i;
                }
            }
            let worst = at[wi];
            if worst.abs() > COPY_AV_GAP {
                let side = if worst > 0.0 { "behind" } else { "ahead of" };
                refuse(
                    "input",
                    "join_copy_mismatch",
                    format!(
                        "--copy: a copy join would put the sound {:.0} ms {side} the picture by clip {} (AAC priming played at each seam, plus the difference between each clip's sound and its picture)",
                        worst.abs() * 1000.0,
                        wi + 1
                    ),
                    Some(
                        "drop --copy, which decodes each clip and trims its sound to its picture"
                            .into(),
                    ),
                    json!({"aac_drift_ms": round_to(worst * 1000.0, 3), "tolerance_ms": COPY_AV_GAP * 1000.0, "clips": rows}),
                );
            }
        }
    }
    let fps = metas[0]["video"]["fps"]
        .as_f64()
        .filter(|x| *x != 0.0)
        .unwrap_or(30.0);
    book.note_short_segments(
        &c.inputs,
        metas,
        MIN_SEGMENT_FRAMES as f64 / fps,
        &format!("{MIN_SEGMENT_FRAMES} frames at {} fps", g(fps)),
    );
    let durs: Vec<f64> = metas
        .iter()
        .map(|m| m["duration"].as_f64().unwrap_or(0.0))
        .collect();
    book.place_silent(&durs, 0.0);
    let tmp = make_temp_dir("ffskill_join_");
    let listfile = crate::os::path_join(&tmp, "list.txt");
    let text: String = c
        .inputs
        .iter()
        .map(|p| concat_list_line(&abspath(p)) + "\n")
        .collect();
    crate::runner::write_own(&listfile, &text);
    let dry = st().dry_run;
    let joined = if dry {
        output.clone()
    } else {
        sibling_temp(&output, "join")
    };
    if !dry {
        st().temp_files.push(joined.clone());
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(
        [
            "-f", "concat", "-safe", "0", "-i", &listfile, "-map", "0:V:0", "-map", "0:a:0?", "-c",
            "copy",
        ]
        .map(String::from),
    );
    if mov_output {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
    cmd.push(joined.clone());
    run_ffmpeg(cmd, true);
    let mut verification: Vec<Value> = vec![];
    if !dry {
        let want: usize = c.inputs.iter().map(|p| video_packets(p, None).len()).sum();
        let got = video_packets(&joined, None).len();
        verification.push(json!({"step": "join", "property": "video_packets",
            "ok": got == want && want > 0, "measured": got, "expected": want,
            "provenance": "input_premeasurement"}));
        let r = probe(&joined, Role::Output);
        let measured = r["video"]["duration"]
            .as_f64()
            .filter(|x| *x != 0.0)
            .or_else(|| r["duration"].as_f64());
        let expected = round_to(durs.iter().sum::<f64>(), 3);
        let tol = round_to(n as f64 * COPY_AV_GAP + 1.0 / fps, 3);
        verification.push(json!({"step": "join", "property": "video_duration",
            "ok": measured.is_some_and(|m| (m - expected).abs() <= tol),
            "measured": measured.map(|m| round_to(m, 3)), "expected": expected,
            "tolerance": tol, "provenance": "input_premeasurement"}));
        let bad: Vec<&Value> = verification.iter().filter(|v| v["ok"] != true).collect();
        if !bad.is_empty() {
            die_with(
                "verification",
                format!(
                    "--copy: the joined file does not hold the clips it was given: {}",
                    bad.iter()
                        .map(|v| format!(
                            "{} {} (expected {})",
                            v["property"].as_str().unwrap_or(""),
                            py_str(&v["measured"]),
                            py_str(&v["expected"])
                        ))
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
                DieOpts {
                    hint: Some("drop --copy to re-encode the join".into()),
                    extra: vec![("verification".into(), json!(verification))],
                    ..Default::default()
                },
            );
        }
        place_output_move(&joined, &output);
        st().temp_files.retain(|f| f != &joined);
    }
    remove_temp_dir(&tmp);
    let r = probe(&output, Role::Output);
    info(&format!(
        "wrote {output} ({}, {n} clips, stream copy)",
        fmt_secs(r["duration"].as_f64())
    ));
    let mut extra: Vec<(String, Value)> = vec![("mode".into(), json!("copy"))];
    extra.extend(book.reported());
    extra.extend([
        ("clips".to_string(), json!(n)),
        ("transition".into(), json!("none")),
        ("reencoded".into(), json!(false)),
        ("verification".into(), json!(verification)),
        (
            "expect_streams".into(),
            json!({"video": 1, "audio": i64::from(metas.iter().all(|m| truthy(&m["audio"])))}),
        ),
        ("stream_reference".into(), json!(metas)),
        (
            "dropped_non_av_streams".into(),
            json!(metas.iter().any(crate::probe::other_streams)),
        ),
    ]);
    emit(&output, extra);
}
