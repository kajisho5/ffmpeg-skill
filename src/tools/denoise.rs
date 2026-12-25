//! denoise: a port of ffmpeg-skill's denoise.py. hqdn3d over the picture at a tested strength
//! (low/medium/high) or the four values given, a VFR source (or --fps) conformed to a constant
//! rate, re-encoded on the encoder line that keeps what the source is, the sound re-encoded to
//! AAC, subtitle and data streams kept where the container takes them, and the result verified
//! and reported as denoise.py reports it. tests/compare.py runs both on the same inputs.

use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use crate::decision::{
    X264_PRESETS, aac_args, cfr_args, default_output, fmt_secs, video_args, with_cfr,
};
use crate::emit::emit;
use crate::probe::{Role, probe, size_said};
use crate::py::g;
use crate::runner::{ffmpeg_base, run_keeping_subtitles};
use crate::state::{die, info};
use serde_json::json;

const TOOL: &str = "denoise";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        choice(
            &["--strength"],
            "strength",
            &["low", "medium", "high"],
            "medium",
        ),
        opt(
            &["--luma-spatial"],
            "luma_spatial",
            Ty::Float,
            "spatial luma denoising strength (default from --strength)",
            Val::None,
        ),
        opt(
            &["--chroma-spatial"],
            "chroma_spatial",
            Ty::Float,
            "spatial chroma denoising strength (default from --strength)",
            Val::None,
        ),
        opt(
            &["--luma-temporal"],
            "luma_temporal",
            Ty::Float,
            "temporal luma denoising strength (default from --strength)",
            Val::None,
        ),
        opt(
            &["--chroma-temporal"],
            "chroma_temporal",
            Ty::Float,
            "temporal chroma denoising strength (default from --strength)",
            Val::None,
        ),
        opt(
            &["--audio-stream"],
            "audio_stream",
            Ty::Int,
            "which audio stream of the input to keep, 0-based in file order (default 0)",
            Val::Int(0),
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "force a constant output frame rate (recommended for VFR sources)",
            Val::None,
        ),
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
    let strength = a.str("strength").unwrap();
    let fps = a.rate("fps");
    let audio_stream = a.int("audio_stream").unwrap_or(0);

    let (ls, cs, lt, ct) = match strength.as_str() {
        "low" => (2.0, 1.5, 3.0, 2.25),
        "high" => (8.0, 6.0, 10.0, 7.5),
        _ => (4.0, 3.0, 6.0, 4.5),
    };
    let ls = a.float("luma_spatial").unwrap_or(ls);
    let cs = a.float("chroma_spatial").unwrap_or(cs);
    let lt = a.float("luma_temporal").unwrap_or(lt);
    let ct = a.float("chroma_temporal").unwrap_or(ct);
    for (name, val) in [
        ("--luma-spatial", ls),
        ("--chroma-spatial", cs),
        ("--luma-temporal", lt),
        ("--chroma-temporal", ct),
    ] {
        if val < 0.0 {
            die(format!("{name} must be >= 0, got {}", g(val)));
        }
    }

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
        .unwrap_or_else(|| default_output(&a.input, "denoise"));

    let vf = format!("hqdn3d={}:{}:{}:{}", g(ls), g(cs), g(lt), g(ct));
    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-i".into(),
        a.input.clone(),
        "-vf".into(),
        with_cfr(&vf, &meta, fps.as_ref()),
        "-map".into(),
        "0:v:0".into(),
    ]);
    if has_audio {
        cmd.extend(["-map".into(), format!("0:a:{audio_stream}?")]);
    }
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(cfr_args(&meta, fps.as_ref()));
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let dropped = run_keeping_subtitles(cmd, &output);

    let result = probe(&output, Role::Output);
    let v = &result["video"];
    info(&format!(
        "wrote {output} ({}, {}, strength={strength})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v)
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
