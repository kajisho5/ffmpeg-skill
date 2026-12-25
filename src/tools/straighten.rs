//! straighten: a port of ffmpeg-skill's straighten.py. The picture turned by a small angle with
//! the rotate filter: --fit crop scales it up just enough that no corner shows (the window kept
//! at the displayed frame's even size), --fit pad keeps the whole picture and fills the corners
//! with --fill-color (drawn in the BT.709 the output is tagged with). Non-square pixels are
//! squared first, a VFR source (or --fps) conformed, the result re-encoded on the encoder line
//! that keeps what the source is, the chosen sound track re-encoded to AAC, subtitle and data
//! streams kept where the container takes them. tests/compare.py runs both on the same inputs.

use crate::analysis::{display_size, square_pixels, square_pixels_note};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts, refuse_unread};
use crate::color::{drawn_chain, validate_color};
use crate::decision::{
    X264_PRESETS, aac_args, cfr_args, default_output, fmt_secs, video_args, with_cfr,
};
use crate::emit::emit;
use crate::probe::{Role, probe, size_said};
use crate::py::g;
use crate::runner::{ffmpeg_base, run_keeping_subtitles};
use crate::state::{die, info, note};
use serde_json::json;

const TOOL: &str = "straighten";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--angle", "--degrees"],
            "degrees",
            Ty::Float,
            "rotation angle in degrees, -45..45, positive = clockwise",
            Val::None,
        ),
        choice(&["--fit"], "fit", &["crop", "pad"], "crop"),
        opt(
            &["--pad-color", "--fill-color"],
            "fill_color",
            Ty::Str,
            "corner fill colour with --fit pad (default black)",
            Val::Str("black".into()),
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
    let mut a = parse_opts(TOOL, &opts, true, &["degrees"]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let fps = a.rate("fps");
    let audio_stream = a.int("audio_stream").unwrap_or(0);
    let degrees = a.float("degrees").unwrap();
    let fit = a.str("fit").unwrap();
    let fill = a.str("fill_color").unwrap();

    if degrees == 0.0 {
        die("--degrees must be nonzero (nothing to straighten)");
    }
    validate_color(&fill, "--fill-color");
    refuse_unread(&a, &opts, &[("fill_color", fit == "pad", "with --fit pad")]);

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
        .unwrap_or_else(|| default_output(&a.input, "straighten"));

    let radians = degrees.to_radians();
    let mut rotate = if fit == "pad" {
        let geometry = format!("ow=trunc(rotw({radians:.8})/2)*2:oh=trunc(roth({radians:.8})/2)*2");
        drawn_chain(
            &format!("rotate={radians:.8}:fillcolor={fill}:{geometry}"),
            &meta,
            &[&fill],
            &format!("rotate={radians:.8}:fillcolor=black:{geometry}"),
        )
    } else {
        let (dw, dh) = display_size(&meta["video"]);
        let aspect = if dw != 0 && dh != 0 {
            (dw as f64 / dh as f64).max(dh as f64 / dw as f64)
        } else {
            1.0
        };
        let s = radians.cos().abs() + aspect * radians.sin().abs();
        let (cw, ch) = if dw != 0 && dh != 0 {
            (dw / 2 * 2, dh / 2 * 2)
        } else {
            (0, 0)
        };
        if cw != 0 && ch != 0 {
            let up = |c: i64| c + ((0f64.max(c as f64 * s - c as f64)) / 4.0).ceil() as i64 * 4;
            let (sw, sh) = (up(cw), up(ch));
            format!("scale={sw}:{sh},setsar=1,rotate={radians:.8},crop={cw}:{ch},setsar=1")
        } else {
            format!(
                "scale=iw*{s:.8}:ih*{s:.8},rotate={radians:.8},crop=trunc(iw/{s:.8}/2)*2:trunc(ih/{s:.8}/2)*2"
            )
        }
    };
    let square = square_pixels(&meta["video"]);
    if !square.is_empty() {
        rotate = format!("{square},{rotate}");
        if let Some(n) = square_pixels_note(&meta["video"], "the input") {
            note(n);
        }
    }
    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-i".into(),
        a.input.clone(),
        "-vf".into(),
        with_cfr(&rotate, &meta, fps.as_ref()),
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
        "wrote {output} ({}, {}, degrees={}, fit={fit})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        g(degrees)
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
