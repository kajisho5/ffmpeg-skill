//! speedramp: a port of ffmpeg-skill's speedramp.py. A clip played at a constant speed per
//! --segment START-END:FACTOR (or one --speed span, the rest at 1x): every bound a frame time,
//! both streams of a segment cut on it and shifted by one constant, the picture retimed by setpts
//! and laid on the output's grid by frame count, the sound by atempo (led by the samples it drops)
//! and conformed to its sample count, the segments joined by one concat per stream, chapters moved
//! with the ramp. tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{input_length, refuse_still};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use crate::decision::cfr_args;
use crate::decision::{
    X264_PRESETS, aac_args, atempo_chain, av_trim, conform_filter, default_output, delivered_rate,
    fmt_secs, frame_durations, frame_rate, grid_at_or_after, grid_fraction, on_frame,
    stream_starts, time_arg, truthy, video_args,
};
use crate::emit::{emit, result_video};
use crate::probe::{Role, probe, size_said};
use crate::py::{g, py_float, repr, round_int};
use crate::runner::{ffmpeg_base, run_ffmpeg, with_mapped_chapters};
use crate::state::{die, info, note};
use serde_json::json;

const TOOL: &str = "speedramp";
const MAX_SPEED: f64 = 20.0;
const MIN_SPEED: f64 = 0.05;

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--segment"], "segments", Ty::Append, "", Val::None),
        opt(&["--speed"], "speed", Ty::Str, "", Val::None),
        opt(&["--start"], "start", Ty::Str, "", Val::None),
        opt(&["--end"], "end", Ty::Str, "", Val::None),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// parse_segment(raw): (start, end, factor) of START-END:FACTOR.
fn parse_segment(raw: &str) -> (f64, f64, f64) {
    let bad = || -> ! {
        die(format!(
            "--segment must look like START-END:FACTOR, got '{raw}'"
        ))
    };
    let Some((span, factor_s)) = raw.rsplit_once(':') else {
        bad()
    };
    let Some((start_s, end_s)) = span.rsplit_once('-') else {
        bad()
    };
    let factor_s = factor_s.trim_end_matches(['x', 'X']);
    let Some(factor) = crate::state::parse_py_float(factor_s) else {
        bad()
    };
    let start = time_arg(start_s, &format!("--segment {} start", repr(raw)), None);
    let end = time_arg(end_s, &format!("--segment {} end", repr(raw)), None);
    if end <= start {
        die(format!("--segment {raw}: END must be after START"));
    }
    if !(MIN_SPEED..=MAX_SPEED).contains(&factor) {
        die(format!(
            "--segment {raw}: FACTOR must be {}..{}",
            py_float(MIN_SPEED),
            py_float(MAX_SPEED)
        ));
    }
    (start, end, factor)
}

/// re.fullmatch(r"\d+(\.\d*)?|\.\d+", s)
fn plain_factor(s: &str) -> bool {
    let digits = |x: &str| x.chars().all(|c| c.is_ascii_digit());
    match s.split_once('.') {
        None => !s.is_empty() && digits(s),
        Some((a, b)) => digits(a) && digits(b) && (!a.is_empty() || !b.is_empty()),
    }
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let raw_segments = a.list("segments");
    let speed = a.str("speed");
    let speed = speed.map(|s| s.trim_end_matches(['x', 'X']).to_string());
    let start_arg = a.str("start").filter(|s| !s.is_empty());
    let end_arg = a.str("end").filter(|s| !s.is_empty());

    if !raw_segments.is_empty() == speed.is_some() {
        die(
            "give the ramp as --segment START-END:FACTOR (repeatable) or as one span, --speed FACTOR [--start TIME] [--end TIME]; one of the two",
        );
    }
    if speed.is_none() && (start_arg.is_some() || end_arg.is_some()) {
        die(
            "--start and --end are the span of --speed; with --segment each START-END is in the segment",
        );
    }
    let mut segments: Vec<(f64, f64, f64)> =
        raw_segments.iter().map(|s| parse_segment(s)).collect();
    segments.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    let meta = probe(&a.input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    refuse_still(
        &meta,
        &a.input,
        "--segment ranges are times in a clip, and a still has none",
    );
    let file = meta["file"].as_str().unwrap_or("the input").to_string();
    let dur = input_length(&meta, &file);
    if let Some(speed) = &speed {
        if !plain_factor(speed) {
            die(format!(
                "--speed takes one FACTOR, got {}; several spans are --segment START-END:FACTOR, repeated",
                repr(speed)
            ));
        }
        let sa = time_arg(start_arg.as_deref().unwrap_or("0"), "--start", None);
        let sb = match &end_arg {
            Some(e) => time_arg(e, "--end", None),
            None => dur,
        };
        segments = [(0.0, sa, "1"), (sa, sb, speed.as_str()), (sb, dur, "1")]
            .iter()
            .filter(|(x, y, f)| y - x > 1e-3 || *f != "1")
            .map(|(x, y, f)| parse_segment(&format!("{x:.9}-{y:.9}:{f}")))
            .collect();
        if segments.is_empty() {
            // --speed 1 over a clip of no length (a dry run's pending input)
            die(format!(
                "--speed {speed} from {} to {} leaves no span of the clip (0..{dur:.3}) to ramp",
                g(sa),
                g(sb)
            ));
        }
    }
    if segments.is_empty() {
        die("no segment was given");
    }
    if (segments[0].0 - 0.0).abs() > 0.01 {
        die(format!(
            "segments must start at 0, first segment starts at {}",
            g(segments[0].0)
        ));
    }
    let last = segments[segments.len() - 1];
    if (last.1 - dur).abs() > 0.5 {
        die(format!(
            "segments must cover the whole clip (0..{dur:.3}), last segment ends at {}",
            g(last.1)
        ));
    }
    for i in 0..segments.len() - 1 {
        if (segments[i].1 - segments[i + 1].0).abs() > 0.01 {
            die(format!(
                "segments must be contiguous with no gap/overlap: segment {i} ends at {}, segment {} starts at {}",
                g(segments[i].1),
                i + 1,
                g(segments[i + 1].0)
            ));
        }
    }
    let has_audio = truthy(&meta["audio"]);
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "ramp"));

    let last_runs_to_eof = (last.1 - dur).abs() <= 0.05;
    if dur - last.1 > 0.05 {
        note(format!(
            "the last segment ends at {} s: the last {:.3} s of the clip are not in the output (end it at {dur:.3} to keep them)",
            g(last.1),
            dur - last.1
        ));
    }
    let v0 = stream_starts(&meta).0;
    let rate = frame_rate(&meta);
    let out_rate = delivered_rate(&meta).filter(|r| *r != 0.0).unwrap_or(rate);
    let srate = meta["audio"]["sample_rate"].as_i64().unwrap_or(0);
    let mut bounds = vec![v0];
    for (_, end, _) in &segments[..segments.len() - 1] {
        bounds.push(grid_at_or_after(on_frame(*end, v0, rate), v0, rate));
    }
    let mut retimed = 0.0;
    let (mut vparts, mut aparts) = (vec![], vec![]);
    let n = segments.len();
    for (i, (start, end, factor)) in segments.iter().copied().enumerate() {
        let to_eof = i == n - 1 && last_runs_to_eof;
        let seg_end = if to_eof {
            None
        } else if i + 1 < bounds.len() {
            Some(bounds[i + 1])
        } else {
            Some(grid_at_or_after(on_frame(end, v0, rate), v0, rate))
        };
        if let Some(e) = seg_end
            && e <= bounds[i] + 1e-6
        {
            die(format!(
                "--segment {}-{}:{} holds no frame: both ends fall on the frame at {:.3}s; widen it or merge it into a neighbour",
                g(start),
                g(end),
                g(factor),
                bounds[i]
            ));
        }
        let (vtrim, atrim) = av_trim(bounds[i], seg_end, rate);
        let mut vchain = format!(
            "[0:v]{vtrim},setpts=PTS/{factor:.6},{}",
            frame_durations(&meta, out_rate)
        );
        let mut achain = if factor == 1.0 {
            format!("[0:a]{atrim}")
        } else {
            // the times after a change of tempo do not always rise where the clock of the file is a rough one
            let steady = match crate::decision::seek_margin(&meta, 20.0) > 1.0 {
                true => ",asetpts=N/SR/TB",
                false => "",
            };
            format!("[0:a]{atrim},{}{steady}", atempo_chain(factor, srate))
        };
        if out_rate != 0.0 {
            let first = round_int(retimed * out_rate);
            let shift = first as f64 / out_rate - retimed;
            vchain = format!(
                "[0:v]{vtrim},setpts=PTS/{factor:.6}{:+.6}/TB,{}:start_time=0",
                -shift,
                frame_durations(&meta, out_rate)
            );
            if let Some(e) = seg_end {
                let after = retimed + (e - bounds[i]) / factor;
                vchain += &format!(
                    ",tpad=stop=2:stop_mode=clone,trim=end_frame={}",
                    round_int(after * out_rate) - first
                );
                if srate != 0 {
                    achain += &format!(
                        ",{}",
                        conform_filter(
                            round_int(after * srate as f64) - round_int(retimed * srate as f64),
                            srate
                        )
                    );
                }
                retimed = after;
            }
        }
        vparts.push(format!("{vchain}[v{i}]"));
        if has_audio {
            aparts.push(format!("{achain}[a{i}]"));
        }
    }
    let mut regrid = String::new();
    if out_rate != 0.0 {
        let grid = frame_durations(&meta, out_rate);
        let q = grid_fraction(&grid, out_rate);
        regrid = format!(",setpts=N*{}/({}*TB),{grid}", q.1, q.0);
    }
    let labels = |p: &str| (0..n).map(|i| format!("[{p}{i}]")).collect::<String>();
    let mut fc = format!(
        "{};{}concat=n={n}:v=1:a=0{regrid}[outv]",
        vparts.join(";"),
        labels("v")
    );
    let mut maps: Vec<String> = vec!["-map".into(), "[outv]".into()];
    if has_audio {
        fc += &format!(
            ";{};{}concat=n={n}:v=0:a=1[outa]",
            aparts.join(";"),
            labels("a")
        );
        maps.extend(["-map".into(), "[outa]".into()]);
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), a.input.clone(), "-filter_complex".into(), fc]);
    cmd.extend(maps);
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(cfr_args(&meta, None));
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let mut edges = bounds.clone();
    edges.push(f64::INFINITY);
    let factors: Vec<f64> = segments.iter().map(|s| s.2).collect();
    let ramped = |t: f64| {
        factors.iter().enumerate().fold(0.0, |acc, (i, f)| {
            acc + (t.min(edges[i + 1]) - edges[i]).max(0.0) / f
        }) - v0
    };
    let mut cmd = with_mapped_chapters(cmd, &meta, ramped, None);
    cmd.push(output.clone());
    run_ffmpeg(cmd, true);

    let result = probe(&output, Role::Output);
    let v = result_video(&output, &result);
    info(&format!(
        "wrote {output} ({}, {}, {n} speed segments)",
        fmt_secs(result["duration"].as_f64()),
        size_said(v)
    ));
    emit(
        &output,
        vec![(
            "dropped_non_av_streams".into(),
            json!(crate::probe::other_streams(&meta)),
        )],
    );
}
