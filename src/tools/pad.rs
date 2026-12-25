//! pad: a port of ffmpeg-skill's pad.py. Seconds of solid colour and silence added before
//! (--start) and/or after (--end) a clip: tpad on the picture (whole frames ahead of the clip, the
//! sound delayed by the same length; a VFR source conformed first and padded in frames of its
//! delivered rate), a --color with chroma drawn in the BT.709 the output is tagged with, the
//! chapters moved with the picture, re-encoded on the encoder line that keeps what the source is.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use crate::color::{drawn_chain, validate_color};
use crate::decision::{
    X264_PRESETS, aac_args, cfr_args, cfr_filter, default_output, delivered_rate, fmt_secs,
    silence_filter, time_arg, tpad_length, video_args,
};
use crate::emit::emit;
use crate::probe::{Role, probe, size_said};
use crate::py::{g, py_str, round_int};
use crate::runner::{
    declare_time_map, ffmpeg_base, run_ffmpeg, run_keeping_subtitles, with_mapped_chapters,
};
use crate::state::{die, info, note, record_fallback};
use serde_json::json;

const TOOL: &str = "pad";
const EVEN_SCALE: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--start"], "start", Ty::Str, "", Val::Str("0".into())),
        opt(&["--end"], "end", Ty::Str, "", Val::Str("0".into())),
        opt(&["--color"], "color", Ty::Str, "", Val::Str("black".into())),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let color = a.str("color").unwrap();

    let start = time_arg(&a.str("start").unwrap(), "--start", None);
    let end = time_arg(&a.str("end").unwrap(), "--end", None);
    if start < 0.0 || end < 0.0 {
        die(format!(
            "--start/--end must be >= 0, got start={} end={}",
            g(start),
            g(end)
        ));
    }
    if start == 0.0 && end == 0.0 {
        die("--start and/or --end must be > 0 (nothing to pad)");
    }
    validate_color(&color, "--color");

    let meta = probe(&a.input, Role::Input);
    if meta["video"].is_null() {
        die("input has no video stream");
    }
    let has_audio = !meta["audio"].is_null();
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "pad"));

    let mut tpad = format!("tpad=start_duration={start:.3}:stop_duration={end:.3}:color=");
    let mut lead = tpad_length(start, &meta);
    let conform = cfr_filter(&meta, None);
    if !conform.is_empty() {
        let rate = delivered_rate(&meta).unwrap_or(0.0);
        let frames = round_int(start * rate);
        tpad = format!("tpad=start={frames}:stop_duration={end:.3}:color=");
        lead = frames as f64 / rate;
    }
    let mut vf = drawn_chain(
        &format!("{tpad}{color}"),
        &meta,
        &[&color],
        &format!("{tpad}black"),
    );
    if !conform.is_empty() {
        vf = format!("{conform},{vf}");
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), a.input.clone()]);
    if has_audio {
        let v = &meta["video"];
        let (w, h) = (
            v["width"].as_i64().unwrap_or(0),
            v["height"].as_i64().unwrap_or(0),
        );
        let even = if w % 2 != 0 || h % 2 != 0 {
            format!("{EVEN_SCALE},")
        } else {
            String::new()
        };
        if !even.is_empty() {
            record_fallback(
                &format!(
                    "{} is {}x{}: scaled to even dimensions first",
                    a.input,
                    py_str(&v["width"]),
                    py_str(&v["height"])
                ),
                "odd_dimensions_scaled_even",
                vec![("output", json!(output)), ("scale", json!(EVEN_SCALE))],
            );
        }
        if (lead - start).abs() > 1e-9 {
            note(format!(
                "--start {}: the picture can only be padded by whole frames, {lead:.6} s here; the sound is delayed by the same {lead:.6} s so the clip keeps its sync",
                g(start)
            ));
        }
        let af = silence_filter(meta["audio"]["sample_rate"].as_i64(), Some(lead), Some(end));
        cmd.extend([
            "-filter_complex".into(),
            format!("[0:v:0]{even}{vf}[v];[0:a:0]{af}[a]"),
            "-map".into(),
            "[v]".into(),
            "-map".into(),
            "[a]".into(),
        ]);
    } else {
        cmd.extend(["-vf".into(), vf, "-map".into(), "0:v:0".into()]);
    }
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(cfr_args(&meta, None));
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let dropped = if start > 0.0 {
        let mut cmd = with_mapped_chapters(cmd, &meta, |t| t + lead, None);
        cmd.push(output.clone());
        run_ffmpeg(cmd, true);
        crate::probe::other_streams(&meta)
    } else {
        declare_time_map("clipped");
        run_keeping_subtitles(cmd, &output)
    };

    let result = probe(&output, Role::Output);
    let v = &result["video"];
    info(&format!(
        "wrote {output} ({}, {}, +{}s start / +{}s end)",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        g(start),
        g(end)
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
