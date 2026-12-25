//! deinterlace: a port of ffmpeg-skill's deinterlace.py. yadif over the picture (--mode frame
//! keeps the rate, --mode field doubles it), re-encoded on the encoder line that keeps what the
//! source is, the sound re-encoded to AAC, subtitle and data streams kept where the container
//! takes them, and the result verified and reported as deinterlace.py reports it.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use crate::decision::source_rate;
use crate::decision::{
    X264_PRESETS, aac_args, cfr_args, default_output, fmt_secs, video_args, with_cfr,
};
use crate::emit::emit;
use crate::probe::{Role, probe, size_said};
use crate::py::g;
use crate::runner::{ffmpeg_base, run_keeping_subtitles};
use crate::state::{die, info};
use serde_json::json;

const TOOL: &str = "deinterlace";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        choice(&["--mode"], "mode", &["frame", "field"], "frame"),
        choice(&["--parity"], "parity", &["auto", "tff", "bff"], "auto"),
        opt(
            &["--only-interlaced"],
            "only_interlaced",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--audio-stream"],
            "audio_stream",
            Ty::Int,
            "which audio stream of the input to keep, 0-based in file order (default 0)",
            Val::Int(0),
        ),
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
    let mode = a.str("mode").unwrap();
    let parity = a.str("parity").unwrap();
    let audio_stream = a.int("audio_stream").unwrap_or(0);

    let meta = probe(&a.input, Role::Input);
    if meta["video"].is_null() {
        die("input has no video stream");
    }
    let has_audio = !meta["audio"].is_null();
    let n_audio = meta["audio_streams"].as_array().map(Vec::len).unwrap_or(0) as i128;
    if n_audio > 0 && !(0..n_audio).contains(&audio_stream) {
        die(format!(
            "--audio-stream {audio_stream}: input has {n_audio} audio stream(s), 0..{}",
            n_audio - 1
        ));
    }
    if audio_stream != 0 && n_audio == 0 {
        die("--audio-stream needs an input with audio streams");
    }
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "deint"));

    let m = if mode == "field" { 1 } else { 0 };
    let p = match parity.as_str() {
        "tff" => 0,
        "bff" => 1,
        _ => -1,
    };
    let mut vf = format!(
        "yadif=mode={m}:parity={p}:deint={}",
        if a.flag("only_interlaced") { 1 } else { 0 }
    );
    let rate_args: Vec<String> = if mode == "field" {
        let r = source_rate(&meta, 2).text;
        vf += &format!(",fps={r}");
        vec!["-fps_mode".into(), "cfr".into(), "-r".into(), r]
    } else {
        vf = with_cfr(&vf, &meta, None);
        cfr_args(&meta, None)
    };
    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-i".into(),
        a.input.clone(),
        "-vf".into(),
        vf,
        "-map".into(),
        "0:v:0".into(),
    ]);
    if has_audio {
        cmd.extend(["-map".into(), format!("0:a:{audio_stream}?")]);
    }
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(rate_args);
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let dropped = run_keeping_subtitles(cmd, &output);

    let result = probe(&output, Role::Output);
    let v = &result["video"];
    info(&format!(
        "wrote {output} ({}, {}, {}fps, mode={mode})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        g(v["fps"].as_f64().unwrap_or(0.0))
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
