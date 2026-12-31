//! multicam: a port of ffmpeg-skill's multicam.py. Two or more cameras (and an optional external
//! recorder) aligned to the first by sync.py's cross-correlation (crate::xcorr), optionally
//! drift-corrected, then cut between from a switch list on the reference timeline (or every N
//! seconds, or to the loudest camera); the sound from one input, ended with the reference to the
//! sample. --edl and --write-project record the cut decision beside the render.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::aligning::{Aligned, How, align};
use crate::analysis::{
    decode_pcm_mono, display_size, guard_sidecar, input_length, rms_envelope, square_pixels,
    square_pixels_note, write_sidecar,
};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_many};
use crate::color::mix_color_chains_line;
use crate::cutting::{file_origin, own_end, video_end};
use crate::decision::source_rate;
use crate::decision::{
    KEEP_TOP_BAND, X264_PRESETS, aac_args, av_trim, conform_output_t, conform_to_length,
    default_output_ext, fmt_secs, time_arg, truthy, video_args_mixed,
};
use crate::emit::{emit, emit_none};
use crate::probe::{Role, probe};
use crate::py::{g, repr, round_int};
use crate::runner::{ffmpeg_base, run_ffmpeg};
use crate::state::{DieOpts, die, die_with, info, note, parse_py_int, record_fallback, st, warn};
use crate::xcorr::{py_max, py_min, py_trunc};
use crate::{pretty, round_to};
use serde_json::{Map, Value, json};

const TOOL: &str = "multicam";
const ENERGY_WINDOW_S: f64 = 0.25;
const ENERGY_RATE: i64 = 8000;

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--switch"], "switch", Ty::Str, "", Val::None),
        opt(
            &["--auto", "--every", "--switch-every"],
            "auto",
            Ty::Seconds,
            "no switch list: next camera every N seconds, > 0",
            Val::None,
        ),
        opt(
            &["--min-shot"],
            "min_shot",
            Ty::Seconds,
            "--switch energy: never cut to a new camera for less than this many seconds (default 1.5)",
            Val::Float(1.5),
        ),
        opt(&["--edl"], "edl", Ty::Str, "", Val::None),
        opt(
            &["--write-project"],
            "write_project",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(
            &["--audio"],
            "audio",
            Ty::Int,
            "input index to take audio from (default 0 = reference)",
            Val::Int(0),
        ),
        opt(
            &["--offsets-only"],
            "offsets_only",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--max-offset"],
            "max_offset",
            Ty::Seconds,
            "largest offset searched in seconds, > 0 (default 30)",
            Val::Float(30.0),
        ),
        opt(
            &["--analyze-seconds"],
            "analyze_seconds",
            Ty::Seconds,
            "seconds of audio read per file, > 0 (default 120, at most 900)",
            Val::Float(120.0),
        ),
        opt(
            &["--fix-drift"],
            "fix_drift",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width, > 0 (default: reference)",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height, > 0 (default: reference)",
            Val::None,
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "output fps (default: reference)",
            Val::None,
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// Seconds. A picture that is there for less is a flash.
const BRIEF: f64 = 0.25;
type Cut = (f64, f64, usize);

fn parse_switch(spec: &str, n: usize) -> Vec<Cut> {
    let mut out: Vec<Cut> = vec![];
    for raw in spec.split(',') {
        let raw = raw.trim_matches(|c: char| c.is_whitespace());
        if raw.is_empty() {
            continue;
        }
        let bad = || -> ! { die(format!("bad switch entry '{raw}' (want START-END:CAM)")) };
        let Some((rng, cam)) = raw.rsplit_once(':') else {
            bad()
        };
        let Some((a, b)) = rng.rsplit_once('-') else {
            bad()
        };
        let Some(c) = parse_py_int(cam) else { bad() };
        let s = time_arg(a, &format!("--switch {} start", repr(raw)), None);
        let e = time_arg(b, &format!("--switch {} end", repr(raw)), None);
        if !(0 <= c && c < n as i128) {
            die(format!(
                "camera {c} does not exist (inputs are 0..{})",
                n as i64 - 1
            ));
        }
        if e <= s {
            die(format!("switch entry '{raw}': end must be after start"));
        }
        if round_to(e, 3) <= round_to(s, 3) {
            die_with(
                "input",
                format!(
                    "switch entry '{raw}': shorter than a millisecond, the precision the cut list is written in"
                ),
                DieOpts::default(),
            );
        }
        out.push((s, e, c as usize));
    }
    out.sort_by(|x, y| {
        x.0.partial_cmp(&y.0)
            .unwrap()
            .then(x.1.partial_cmp(&y.1).unwrap())
            .then(x.2.cmp(&y.2))
    });
    for w in out.windows(2) {
        let ((s0, e0, _), (s1, e1, _)) = (w[0], w[1]);
        if s1 < e0 {
            die(format!(
                "--switch ranges overlap: {}-{} and {}-{} (on the reference timeline each moment has one camera)",
                fmt_secs(Some(s0)),
                fmt_secs(Some(e0)),
                fmt_secs(Some(s1)),
                fmt_secs(Some(e1))
            ));
        }
    }
    out
}

fn energy_switch(
    inputs: &[String],
    metas: &[Value],
    offsets: &[f64],
    ratios: &[f64],
    ref_dur: f64,
    min_shot: f64,
) -> Vec<Cut> {
    let window_s = ENERGY_WINDOW_S;
    let candidates: Vec<usize> = (0..metas.len())
        .filter(|c| truthy(&metas[*c]["video"]))
        .collect();
    if candidates.is_empty() {
        die("no input has video; --switch energy needs at least one camera with a picture");
    }
    let step = 1i64.max(py_trunc(ENERGY_RATE as f64 * window_s));
    let mut envs: std::collections::HashMap<usize, Vec<f64>> = Default::default();
    for &c in &candidates {
        let samples = decode_pcm_mono(&inputs[c], ENERGY_RATE);
        envs.insert(
            c,
            if samples.is_empty() {
                vec![]
            } else {
                rms_envelope(&samples, step as usize)
            },
        );
    }
    let n_windows = 1i64.max((ref_dur / window_s).ceil() as i64);
    let mut winners: Vec<usize> = vec![];
    for i in 0..n_windows {
        let t = i as f64 * window_s;
        let (mut best_c, mut best_v) = (candidates[0], -1.0f64);
        for &c in &candidates {
            let src_t = (t - offsets[c]) * ratios[c];
            let idx = py_trunc(src_t / window_s);
            let env = &envs[&c];
            let val = if 0 <= idx && (idx as usize) < env.len() {
                env[idx as usize]
            } else {
                -1.0
            };
            if val > best_v {
                best_v = val;
                best_c = c;
            }
        }
        winners.push(best_c);
    }
    let mut runs: Vec<(f64, f64, usize)> = vec![];
    for (i, c) in winners.iter().enumerate() {
        let t0 = i as f64 * window_s;
        let t1 = py_min(ref_dur, (i + 1) as f64 * window_s);
        match runs.last_mut() {
            Some(last) if last.2 == *c => last.1 = t1,
            _ => runs.push((t0, t1, *c)),
        }
    }
    let mut changed = true;
    while changed && runs.len() > 1 {
        changed = false;
        for i in 0..runs.len() {
            let r = runs[i];
            if r.1 - r.0 < min_shot {
                if i + 1 < runs.len() {
                    runs[i + 1].0 = r.0;
                } else {
                    runs[i - 1].1 = r.1;
                }
                runs.remove(i);
                changed = true;
                break;
            }
        }
    }
    runs
}

pub fn main() {
    let opts = options();
    let mut p = parse_many(TOOL, &opts, "inputs", &[]);
    p.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut p);
    let crf = p.int("crf").unwrap_or(18) as i64;
    let preset = p.str("preset").unwrap();
    let inputs = p.inputs.clone();
    let in_refs: Vec<&str> = inputs.iter().map(String::as_str).collect();
    let output_arg = p.str("output").filter(|o| !o.is_empty());
    let edl = p.str("edl").filter(|o| !o.is_empty());
    let write_project = p.str("write_project").filter(|o| !o.is_empty());
    let offsets_only = p.flag("offsets_only");
    let fix_drift = p.flag("fix_drift");
    let analyze_seconds = p.float("analyze_seconds").unwrap();
    let max_offset = p.float("max_offset").unwrap();
    let audio = p.int("audio").unwrap_or(0);
    let default_media = || default_output_ext(&inputs[0], "multicam", "mp4");
    if !offsets_only {
        let media_out = output_arg.clone().unwrap_or_else(default_media);
        guard_sidecar(
            edl.as_deref().unwrap_or(""),
            &in_refs,
            &[write_project.as_deref().unwrap_or(""), &media_out],
        );
        guard_sidecar(
            write_project.as_deref().unwrap_or(""),
            &in_refs,
            &[&media_out],
        );
        if edl.is_some() || write_project.is_some() {
            guard_sidecar(&media_out, &in_refs, &[]);
        }
    }
    if analyze_seconds > 900.0 {
        die(format!(
            "--analyze-seconds {}: the window is decoded into memory; 900 s is the ceiling",
            g(analyze_seconds)
        ));
    }
    if !(0 <= audio && audio < inputs.len() as i128) {
        die(format!(
            "--audio {audio}: inputs are numbered 0..{}",
            inputs.len() as i64 - 1
        ));
    }
    let audio = audio as usize;
    let n = inputs.len();
    if n < 2 {
        die("give at least two inputs");
    }
    let metas: Vec<Value> = inputs.iter().map(|i| probe(i, Role::Input)).collect();
    for (path, m) in inputs.iter().zip(&metas) {
        if !truthy(&m["audio"]) {
            die(format!("{path} has no audio to align with"));
        }
    }
    if !truthy(&metas[0]["video"]) {
        die("the reference (first input) must have video");
    }

    let how = How {
        analyze_seconds,
        step_ms: 20.0,
        fine_ms: 1.0,
        max_offset,
        drift_window: fix_drift.then_some(60.0),
    };
    let measured: Vec<Aligned> = inputs[1..]
        .iter()
        .map(|path| {
            let m = align(&inputs[0], path, &how);
            let drift = match (&m.drift, m.skipped) {
                (Some(d), _) => format!(", drift {:+.0} ppm", (d.ratio - 1.0) * 1e6),
                (None, Some(why)) => format!(", drift not measured ({why})"),
                _ => String::new(),
            };
            info(&format!(
                "{path}: offset {:+.3}s (confidence {:.2}){drift}",
                m.offset, m.score
            ));
            if m.score < 0.1 {
                warn(
                    &format!(
                        "{path} has low correlation confidence ({:.2}); check that it shares an audio event with the reference before trusting this offset",
                        m.score
                    ),
                    "sync_low_confidence",
                    vec![
                        ("path", json!(path)),
                        ("confidence", json!(round_to(m.score, 3))),
                    ],
                );
            }
            m
        })
        .collect();
    let own = |first: f64, of: fn(&Aligned) -> f64| -> Vec<f64> {
        std::iter::once(first)
            .chain(measured.iter().map(of))
            .collect()
    };
    let offsets = own(0.0, |m| m.offset);
    let ratios = own(1.0, Aligned::ratio);
    let told = inputs[1..].iter().zip(&measured);
    let told: Vec<Value> = told.map(|(p, m)| m.to_json(p, fix_drift)).collect();
    let report: Vec<(String, Value)> = vec![
        ("inputs".into(), json!(inputs)),
        ("reference".into(), json!(inputs[0])),
        ("sources".into(), Value::Array(told)),
    ];
    if offsets_only {
        emit_none(report);
        if !st().json {
            for (path, m) in inputs[1..].iter().zip(&measured) {
                println!(
                    "{path}: {:+.3}s (confidence {:.2})",
                    m.offset,
                    m.confidence()
                );
            }
        }
        return;
    }

    let min_shot = p.float("min_shot").unwrap();
    if min_shot <= 0.0 {
        die(format!("--min-shot must be positive, got {}", g(min_shot)));
    }
    let ref_dur = input_length(&metas[0], metas[0]["file"].as_str().unwrap_or("the input"));
    let mut switch = p.str("switch");
    let energy_mode = switch.as_deref() == Some("energy");
    let mut auto = p.float("auto");
    // `--switch 4` can only mean every four seconds
    let every = switch.as_deref().and_then(|s| {
        let t = s.trim().trim_end_matches('s').trim_end();
        t.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
    });
    if every.is_some() {
        (switch, auto) = (None, every);
    }
    let cuts: Vec<Cut> = if energy_mode {
        energy_switch(&inputs, &metas, &offsets, &ratios, ref_dur, min_shot)
    } else if let Some(spec) = switch.as_deref().filter(|s| !s.is_empty()) {
        parse_switch(spec, n)
    } else if let Some(step) = auto.filter(|a| *a != 0.0) {
        let cams: Vec<usize> = (0..n).filter(|i| truthy(&metas[*i]["video"])).collect();
        let (mut cuts, mut t, mut k) = (vec![], 0.0f64, 0usize);
        while t < ref_dur {
            cuts.push((t, py_min(ref_dur, t + step), cams[k % cams.len()]));
            t += step;
            k += 1;
        }
        // a clip a little longer than a multiple of N ended on a flash of the next camera: a last shot much
        // shorter than the others stays on the one before it
        if let [.., before, last] = cuts.as_mut_slice()
            && last.1 - last.0 < py_min(min_shot, step / 2.0)
        {
            before.1 = last.1;
            cuts.pop();
        }
        cuts
    } else {
        die("give --switch or --auto (or --offsets-only)");
    };
    // a camera that begins inside its shot is shown for no less than this
    let least = match auto.filter(|a| *a != 0.0) {
        _ if energy_mode => min_shot,
        Some(step) if switch.as_deref().is_none_or(str::is_empty) => py_min(min_shot, step / 2.0),
        _ => BRIEF,
    };
    let mut filled: Vec<Cut> = vec![];
    let mut cursor = 0.0f64;
    for (s, e, c) in cuts {
        let (s, e) = (py_max(0.0, s), py_min(ref_dur, e));
        if s > cursor {
            filled.push((cursor, s, 0));
        }
        if e > s {
            filled.push((s, e, c));
        }
        cursor = py_max(cursor, e);
    }
    if cursor < ref_dur {
        filled.push((cursor, ref_dur, 0));
    }
    let mut whole: Vec<Cut> = vec![];
    let mut carry: Option<f64> = None;
    for (mut s, e, c) in filled {
        if let Some(cv) = carry.take() {
            s = cv;
        }
        if round_to(e, 3) <= round_to(s, 3) {
            if let Some(last) = whole.last_mut() {
                last.1 = e;
            } else {
                carry = Some(s);
            }
            continue;
        }
        whole.push((s, e, c));
    }
    let filled = whole;
    for &(_, _, c) in &filled {
        if !truthy(&metas[c]["video"]) {
            die(format!(
                "camera {c} ({}) has no video; it can only be used with --audio",
                inputs[c]
            ));
        }
    }

    let v0 = &metas[0]["video"];
    let w = p
        .int("width")
        .filter(|w| *w != 0)
        .map(|w| w as i64)
        .unwrap_or(display_size(v0).0);
    let h = p
        .int("height")
        .filter(|h| *h != 0)
        .map(|h| h as i64)
        .unwrap_or(display_size(v0).1);
    let (w, h) = if w % 2 != 0 || h % 2 != 0 {
        // every camera is fitted to this frame, which 4:2:0 cannot hold at an odd size
        let (ew, eh) = ((w - w % 2).max(2), (h - h % 2).max(2));
        record_fallback(
            &format!("the frame is {w}x{h}, which 4:2:0 cannot hold: {ew}x{eh}"),
            "odd_dimensions_scaled_even",
            vec![(
                "output",
                json!(
                    p.str("output")
                        .filter(|o| !o.is_empty())
                        .unwrap_or_else(|| default_output_ext(&inputs[0], "multicam", "mp4"))
                ),
            )],
        );
        (ew, eh)
    } else {
        (w, h)
    };
    let fps_val = p
        .rate("fps")
        .map(|r| r.value)
        .filter(|f| *f != 0.0)
        .or(v0["fps"].as_f64().filter(|f| *f != 0.0))
        .unwrap_or(30.0);
    let fps_text = if (fps_val - fps_val.round_ties_even()).abs() < 0.02 {
        round_int(fps_val).to_string()
    } else {
        p.rate("fps")
            .filter(|r| r.value != 0.0)
            .unwrap_or_else(|| source_rate(&metas[0], 1))
            .text
    };
    // the rate that is written, which a measured 29.985 is not: frames counted by that one run ahead of the sound
    let rate = match fps_text.split_once('/') {
        Some((n, d)) => n.parse::<f64>().unwrap_or(fps_val) / d.parse::<f64>().unwrap_or(1.0),
        None => fps_text.parse().unwrap_or(fps_val),
    };
    let pixfmt = if truthy(&v0["bt2020_or_hdr"]) {
        "yuv420p10le"
    } else {
        "yuv420p"
    };
    let geo = format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,format={pixfmt}"
    );
    for (path, m) in inputs.iter().zip(&metas) {
        if !square_pixels(&m["video"]).is_empty()
            && let Some(nt) = square_pixels_note(&m["video"], path)
        {
            note(nt);
        }
    }
    let mut cmd = ffmpeg_base();
    for path in &inputs {
        cmd.extend(["-i".into(), path.clone()]);
    }
    let mut parts: Vec<String> = vec![];
    let mut labels: Vec<String> = vec![];
    let mut project_clips: Vec<Value> = vec![];
    let convert = mix_color_chains_line(&metas, &metas[0], false);
    let mut rendered: Vec<Cut> = vec![];
    // where each picture ends on the reference's clock: a camera that stopped has nothing more to show
    let ends: Vec<f64> = (0..n)
        .map(|c| {
            video_end(&inputs[c], &metas[c])
                .or(metas[c]["duration"].as_f64())
                .map_or(f64::INFINITY, |end| end / ratios[c] + offsets[c])
        })
        .collect();
    let firsts: Vec<f64> = inputs
        .iter()
        .zip(&metas)
        .map(|(p, m)| {
            m["video"]["start_time"]
                .as_f64()
                .map_or(0.0, |t| t - file_origin(p))
        })
        .collect();
    for (path, m) in inputs.iter().zip(&metas) {
        if let (Some(v), Some(a)) = (own_end(&m["video"]), own_end(&m["audio"]))
            && a - v > 0.1
        {
            note(format!(
                "the picture of {path} ends {:.2} s before its sound: if the camera lost frames on the way, the lips are off after that place, look at the shots of it",
                a - v
            ));
        }
    }
    let frame = 1.0 / rate;
    // where each picture begins on the reference's clock, which is after its sound in some files
    let begins: Vec<f64> = (0..n).map(|c| offsets[c] + firsts[c] / ratios[c]).collect();
    let late = |s: f64, e: f64, c: usize, shown: usize| {
        let instead = if shown == c {
            "its first picture stands in".to_string()
        } else {
            format!("using camera {shown}")
        };
        record_fallback(
            &format!(
                "camera {c} has not started at reference {s:.2}s; {instead} for that range ({s:.3}-{e:.3}s)"
            ),
            "camera_not_started",
            vec![
                ("start", json!(round_to(s, 3))),
                ("end", json!(round_to(e, 3))),
                ("requested_camera", json!(c)),
                ("camera", json!(shown)),
                ("starts_at", json!(round_to(begins[c], 3))),
            ],
        );
    };
    let mut shots: Vec<Cut> = vec![];
    for &(mut s, e, c) in &filled {
        // A camera that began late is shown from where it began, on a frame of the film. Until then it is camera 0,
        // but not for a flash: the shot before goes on for that long, and at the start the first picture stands in.
        if c != 0 && begins[c] - s >= frame {
            let from = (begins[c] * rate - 1e-6).ceil() / rate;
            if py_min(e, ends[c]) - from < py_max(least, frame) {
                late(s, e, c, 0);
                shots.push((s, e, 0));
                continue;
            }
            match shots.last_mut() {
                None if from - s < BRIEF => late(s, from, c, c),
                Some(before)
                    if from - s < BRIEF && (before.2 == 0 || from <= ends[before.2] + frame) =>
                {
                    late(s, from, c, before.2);
                    before.1 = from;
                    s = from;
                }
                _ => {
                    late(s, from, c, 0);
                    shots.push((s, from, 0));
                    s = from;
                }
            }
        }
        if c == 0 || e <= ends[c] + frame {
            shots.push((s, e, c));
            continue;
        }
        // on a frame of the film, and not for less than one
        let end = (ends[c] * rate + 1e-6).floor() / rate;
        let from = if end - s < frame { s } else { end };
        record_fallback(
            &format!(
                "the picture of camera {c} ends at reference {:.2}s; using camera 0 for that range ({from:.3}-{e:.3}s)",
                ends[c]
            ),
            "camera_ended",
            vec![
                ("start", json!(round_to(from, 3))),
                ("end", json!(round_to(e, 3))),
                ("requested_camera", json!(c)),
                ("camera", json!(0)),
                ("ends_at", json!(round_to(ends[c], 3))),
            ],
        );
        if from > s {
            shots.push((s, from, c));
        }
        shots.push((from, e, 0));
    }
    // Each shot fills its own frames and no others. One that has none belongs to the shot before it; at the
    // start there is none, and the next one keeps its own beginning, which is what its camera is asked for.
    let frames = |s: f64, e: f64| round_int(e * rate) - round_int(s * rate);
    let mut whole: Vec<Cut> = vec![];
    for (s, e, c) in shots {
        match whole.last_mut() {
            Some(last) if frames(s, e) < 1 => last.1 = e,
            Some(last) if frames(last.0, last.1) < 1 => *last = (s, e, c),
            _ => whole.push((s, e, c)),
        }
    }
    let shots = whole;
    for (i, &(s, e, c0)) in shots.iter().enumerate() {
        let mut c = c0;
        let mut src_s = (s - offsets[c]) * ratios[c];
        let mut src_e = (e - offsets[c]) * ratios[c];
        if src_e <= firsts[c] {
            late(s, e, c, 0);
            c = 0;
            src_s = s;
            src_e = e;
        }
        rendered.push((s, e, c));
        // Where the picture of camera 0 is over there is no other to take: its last one stays. It is repeated before
        // `fps`, which otherwise lets go of it when it takes fewer pictures than the camera has.
        let own = metas[c]["video"]["fps"].as_f64().filter(|f| *f > 0.0);
        let own = own.map_or(frame, |f| frame.max(1.0 / f));
        let (mut show, mut stay) = (src_s, String::new());
        let (begins_after, goes_past) = (s > ends[c] - 0.5 * own, e > ends[c] + frame);
        if c == 0 && (begins_after || goes_past) {
            stay = format!("tpad=stop_mode=clone:stop_duration={:.4},", 2.0 * own);
            if begins_after {
                show = ends[c];
            }
            if goes_past {
                note(format!(
                    "the picture of camera 0 ends at {:.2}s: its last picture stays from {:.2} to {e:.2}s",
                    ends[c],
                    s.max(ends[c])
                ));
            }
        }
        let sqp = square_pixels(&metas[c]["video"]);
        let sq = if sqp.is_empty() {
            String::new()
        } else {
            format!("{sqp},")
        };
        // That holds whatever its camera left out: one that began or ended in a gap was shorter or longer than its
        // place, and every shot after it was off. What came before the shot goes to `fps` too, which keeps the last
        // picture of it for a shot that begins, or lies, in a gap.
        let retime = if (ratios[c] - 1.0).abs() > 1e-7 {
            format!("(PTS-{show:.4}/TB)/{:.9}", ratios[c])
        } else {
            format!("PTS-{show:.4}/TB")
        };
        parts.push(format!(
            "[{c}:v]trim=end={src_e:.4},{stay}setpts={retime},fps={fps_text}:start_time=0,{}{sq}{geo},tpad=stop_mode=clone:stop=-1,trim=end_frame={}[v{i}]",
            convert[c],
            frames(s, e).max(1)
        ));
        labels.push(format!("[v{i}]"));
        // a project has no picture that stands: camera 0 keeps the place there, or less than a frame more at the end
        let waits = src_s <= -frame * ratios[c];
        if waits {
            project_clips.push(json!({
                "src": inputs[0],
                "in": round_to(s, 3),
                "out": round_to(s - src_s / ratios[c], 3),
            }));
        }
        let mut clip = Map::new();
        clip.insert("src".into(), json!(inputs[c]));
        clip.insert("in".into(), json!(round_to(src_s.max(0.0), 3)));
        let more = if waits { 0.0 } else { py_max(0.0, -src_s) };
        clip.insert("out".into(), json!(round_to(src_e + more, 3)));
        if (ratios[c] - 1.0).abs() > 1e-7 {
            clip.insert("speed".into(), json!(round_to(ratios[c], 9)));
        }
        project_clips.push(Value::Object(clip));
    }
    parts.push(format!(
        "{}concat=n={}:v=1:a=0[vout]",
        labels.join(""),
        rendered.len()
    ));
    let a = audio;
    let a_start = if offsets[a] < 0.0 { -offsets[a] } else { 0.0 };
    let mut afx = vec![av_trim(a_start, None, 0.0).1];
    if (ratios[a] - 1.0).abs() > 1e-7 {
        let sr = metas[a]["audio"]["sample_rate"]
            .as_i64()
            .filter(|r| *r != 0)
            .unwrap_or(48000);
        afx.push(format!("asetrate={:.6}", sr as f64 * ratios[a]));
        afx.push(format!("aresample={sr}:{KEEP_TOP_BAND}"));
    }
    if offsets[a] > 0.0 {
        afx.push(format!("adelay={}:all=1", round_int(offsets[a] * 1000.0)));
    }
    let conformed = ref_dur > 0.0;
    afx.push(if conformed {
        conform_to_length(ref_dur, 48000)
    } else {
        format!("atrim=0:{ref_dur:.3}")
    });
    afx.push("aformat=sample_rates=48000:channel_layouts=stereo".into());
    parts.push(format!("[{a}:a]{}[aout]", afx.join(",")));

    let output = output_arg.unwrap_or_else(default_media);
    cmd.extend([
        "-filter_complex".into(),
        parts.join(";"),
        "-map".into(),
        "[vout]".into(),
        "-map".into(),
        "[aout]".into(),
    ]);
    cmd.extend(video_args_mixed(&metas[0], crf, &preset));
    cmd.extend(aac_args());
    cmd.extend([
        "-t".into(),
        if conformed {
            conform_output_t(ref_dur, 48000)
        } else {
            format!("{ref_dur:.3}")
        },
        output.clone(),
    ]);

    let project = write_project.as_ref().map(|_| {
        let cwd = crate::os::getcwd();
        let rebase = |v: &str| -> String {
            if !v.is_empty() && !crate::os::isabs(v) && !v.contains("://") {
                crate::os::path_child(&cwd, v)
            } else {
                v.to_string()
            }
        };
        let clips: Vec<Value> = project_clips
            .iter()
            .map(|c| {
                let mut c = c.clone();
                let src = c["src"].as_str().unwrap_or("").to_string();
                c["src"] = json!(rebase(&src));
                c
            })
            .collect();
        json!({
            "output": rebase(&default_output_ext(&inputs[0], "multicam_project", "mp4")),
            "clips": clips,
            "transition": {"type": "none"},
        })
    });

    run_ffmpeg(cmd, true);
    let dry = st().dry_run;
    if let Some(path) = &edl {
        if !dry {
            let text: String = rendered
                .iter()
                .map(|(s, e, _)| format!("{s:.3}-{e:.3}\n"))
                .collect();
            write_sidecar(path, &text);
        }
        info(&format!("wrote {path}"));
    }
    if let (Some(path), Some(proj)) = (&write_project, &project) {
        if !dry {
            write_sidecar(path, &(pretty(proj) + "\n"));
        }
        info(&format!("wrote {path}"));
    }
    let r = probe(&output, Role::Output);
    info(&format!(
        "wrote {output} ({}, {} cuts, audio from input {a})",
        fmt_secs(r["duration"].as_f64()),
        rendered.len()
    ));
    let mut extra: Vec<(String, Value)> = vec![(
        "cuts".into(),
        json!(
            rendered
                .iter()
                .map(|(s, e, c)| json!([round_to(*s, 3), round_to(*e, 3), c]))
                .collect::<Vec<Value>>()
        ),
    )];
    extra.push((
        "picture_from".into(),
        json!(
            rendered
                .iter()
                .map(|(_, _, c)| &inputs[*c])
                .collect::<Vec<_>>()
        ),
    ));
    extra.extend(report);
    if energy_mode {
        extra.push(("switch_mode".into(), json!("energy")));
        extra.push(("min_shot".into(), json!(min_shot)));
    }
    emit(&output, extra);
}
