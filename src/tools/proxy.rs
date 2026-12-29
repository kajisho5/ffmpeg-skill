//! proxy: a port of ffmpeg-skill's proxy.py. A small, low-bitrate stand-in for a video: scaled to
//! --width (or --height, or --scale), never wider than the source and never under 2 px, square
//! pixels first, re-encoded at a proxy-grade --quality with the fastest preset on the encoder line
//! that keeps the source's dynamic range, the sound (or none, --no-audio) at 96k AAC, and the
//! result verified and reported as proxy.py reports it. tests/compare.py runs both on the same
//! inputs and compares the results.

use crate::args::{Opt, Ty, Val, apply_common, common, opt, parse};
use crate::decision::{cfr_args, default_output, even, fmt_secs, video_args, with_cfr};
use crate::emit::emit;
use crate::probe::{Role, fraction, probe, size_said};
use crate::py::{py_float, py_str};
use crate::runner::{ffmpeg_base, run_keeping_subtitles};
use crate::state::{die, info, note};
use serde_json::{Value, json};

const TOOL: &str = "proxy";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width in px, 1..16384, height follows the source aspect (default 640)",
            Val::Int(640),
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height in px, 2..16384, instead of --width: the width follows the source aspect",
            Val::None,
        ),
        opt(
            &["--scale"],
            "scale",
            Ty::Float,
            "scale factor applied to the source dimensions instead of --width (0 < scale <= 1)",
            Val::None,
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "force a constant output frame rate",
            Val::None,
        ),
        opt(
            &["--x264-single-thread"],
            "x264_single_thread",
            Ty::Flag,
            "use one encoding thread for repeatable libx264 proxies (other encoders unchanged)",
            Val::Bool(false),
        ),
        opt(&["--no-audio"], "no_audio", Ty::Flag, "", Val::Bool(false)),
    ];
    o.extend(common(30));
    o
}

/// (width, height, SAR as num/den) of the frame the graph receives: rotation applied.
fn square_size(v: &Value) -> (i64, i64, (i64, i64)) {
    let (mut w, mut h) = (
        v["width"].as_i64().unwrap_or(0),
        v["height"].as_i64().unwrap_or(0),
    );
    let mut sar = fraction(
        &v["sample_aspect_ratio"]
            .as_str()
            .unwrap_or("")
            .replace(':', "/"),
    )
    .unwrap_or((1, 1));
    if [90, -90, 270, -270].contains(&v["rotation"].as_i64().unwrap_or(0)) {
        (w, h, sar) = (h, w, (sar.1, sar.0));
    }
    (w, h, sar)
}

/// round(Fraction(n, d)) with halves to even, as Python rounds a Fraction.
fn round_frac(n: i128, d: i128) -> i128 {
    let (q, r) = (n.div_euclid(d), n.rem_euclid(d));
    match (2 * r).cmp(&d) {
        std::cmp::Ordering::Less => q,
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => {
            if q % 2 == 0 {
                q
            } else {
                q + 1
            }
        }
    }
}

/// The displayed frame in square pixels (probe.display_size).
fn display_size(v: &Value) -> (i64, i64) {
    let (mut w, h, sar) = square_size(v);
    if w != 0 && h != 0 && sar != (1, 1) {
        w = (round_frac(w as i128 * sar.0 as i128, 2 * sar.1 as i128) as i64 * 2).max(2);
    }
    (w, h)
}

fn square_pixels(v: &Value) -> String {
    let (w, h, sar) = square_size(v);
    if w == 0 || h == 0 || sar == (1, 1) {
        return String::new();
    }
    let (dw, dh) = display_size(v);
    format!("scale={dw}:{dh},setsar=1")
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(30));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(30) as i64;
    let fps = a.rate("fps");

    if let Some(s) = a.float("scale")
        && !(0.0 < s && s <= 1.0)
    {
        die(format!("--scale must be > 0 and <= 1, got {}", py_float(s)));
    }
    let meta = probe(&a.input, Role::Input);
    if meta["video"].is_null() {
        die("input has no video stream");
    }
    let v = &meta["video"];
    let (sw, sh) = display_size(v);
    let square = square_pixels(v);
    if !square.is_empty() {
        let (w, h, _) = square_size(v);
        let (dw, dh) = display_size(v);
        note(format!(
            "the input stores non-square pixels (SAR {}): its {w}x{h} picture was scaled to {dw}x{dh} square pixels, its display aspect",
            py_str(&v["sample_aspect_ratio"])
        ));
    }
    let has_audio = !meta["audio"].is_null() && !a.flag("no_audio");

    let height = a.int("height").filter(|h| *h != 0);
    let asked = if let Some(s) = a.float("scale") {
        even(sw as f64 * s)
    } else if let (Some(h), true) = (height, sh != 0) {
        even(h as f64 * sw as f64 / sh as f64)
    } else {
        even(a.int("width").unwrap_or(640) as f64)
    };
    let ceiling = if sw != 0 { (sw - sw % 2).max(2) } else { asked };
    let out_w = asked.min(ceiling).max(2);
    if out_w != asked {
        let why = if asked > ceiling {
            format!("the source is {sw}px wide and a proxy is not upscaled")
        } else {
            "2px is the smallest width".to_string()
        };
        note(format!("proxy width {out_w}px, not {asked}px: {why}"));
    }
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "proxy"));

    let chain = format!(
        "{}scale={out_w}:-2",
        if square.is_empty() {
            String::new()
        } else {
            format!("{square},")
        }
    );
    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-i".into(),
        a.input.clone(),
        "-vf".into(),
        with_cfr(&chain, &meta, fps.as_ref()),
    ]);
    let encoder = video_args(&meta, crf, "veryfast");
    // Even with identical scaled frames, concurrent x264 frame encoding can
    // change a chroma sample. Limit only the output encoder for ingest.
    let single =
        a.flag("x264_single_thread") && encoder.windows(2).any(|pair| pair == ["-c:v", "libx264"]);
    cmd.extend(encoder);
    if single {
        cmd.extend(["-threads:v".into(), "1".into()]);
    }
    cmd.extend(cfr_args(&meta, fps.as_ref()));
    cmd.extend(["-map".into(), "0:v:0".into()]);
    if has_audio {
        cmd.extend(["-map", "0:a:0", "-c:a", "aac", "-b:a", "96k"].map(String::from));
    } else {
        cmd.push("-an".into());
    }
    let dropped = run_keeping_subtitles(cmd, &output);

    // proxy.py reads its output back as an output (ffmpeg-skill #927), so emit()'s reports that
    // compare the output with the source fire
    let result = probe(&output, Role::Output);
    let rv = &result["video"];
    info(&format!(
        "wrote {output} ({}, {}, {}, crf {crf})",
        fmt_secs(result["duration"].as_f64()),
        size_said(rv),
        py_str(&rv["codec"])
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
