//! insert: a port of ffmpeg-skill's insert.py. A still image made into a silent clip of
//! --duration at --fps: scaled to cover the --width x --height frame (or the image's own size,
//! evened) and centre-cropped, or with --zoom a Ken Burns zoompan over an upscaled copy (--pan
//! drifting the window); a non-square-pixel image squared first, its RGB or BT.601 pixels
//! converted to the BT.709 the SDR line is tagged with.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{display_size, square_pixels, square_pixels_note};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts};
use crate::decision::{
    X264_PRESETS, default_output_ext, even, fmt_secs, rate_text, time_arg, truthy,
    video_args_for_source,
};
use crate::emit::{emit, result_video};
use crate::probe::{Role, probe, size_said};
use crate::py::{g, py_float, round_int};
use crate::runner::{ffmpeg_base, run_ffmpeg, still_input_args};
use crate::state::{die, info, note};

const TOOL: &str = "insert";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--duration"], "duration", Ty::Str, "", Val::None),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width in px, > 0; with --height also given, both are used directly (a size or resolution WxH is --width W --height H)",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height in px, > 0; with --width also given, both are used directly",
            Val::None,
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "output frame rate (default 30)",
            Val::Float(30.0),
        ),
        Opt {
            choices: Some(vec!["in", "out"]),
            ..opt(&["--zoom"], "zoom", Ty::Str, "", Val::None)
        },
        opt(
            &["--zoom-amount"],
            "zoom_amount",
            Ty::Float,
            "end (zoom in) or start (zoom out) zoom factor, > 1.0 (default 1.3)",
            Val::Float(1.3),
        ),
        Opt {
            choices: Some(vec!["left", "right", "up", "down"]),
            ..opt(&["--pan"], "pan", Ty::Str, "", Val::None)
        },
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &["duration"]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let rate = a.rate("fps");
    let fps = rate.as_ref().map(|r| r.value).unwrap_or(30.0);
    let rate_s = rate_text(rate.as_ref(), 30.0);
    let zoom = a.str("zoom");
    let pan = a.str("pan");
    let amount = a.float("zoom_amount").unwrap_or(1.3);

    let target = time_arg(&a.str("duration").unwrap(), "--duration", Some(fps));
    if target <= 0.0 {
        die("--duration must be > 0");
    }
    if format!("{target:.3}") == "0.000" {
        // the -t below: 0.000 wrote a file with no stream at all
        die(format!(
            "--duration {} is 0.000 s to the millisecond, which holds no frame; one frame at {} fps is {:.3} s",
            a.str("duration").unwrap(),
            g(fps),
            1.0 / fps
        ));
    }
    if amount <= 1.0 {
        die(format!(
            "--zoom-amount must be > 1.0, got {}",
            py_float(amount)
        ));
    }
    if pan.is_some() && zoom.is_none() {
        die("--pan needs --zoom in|out");
    }

    let meta = probe(&a.input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no image/video stream");
    }
    // a dry run's pending input (an earlier stage's output) is the probe stub: nothing to judge
    if !truthy(&meta["dry_run"])
        && (meta["duration"].as_f64().unwrap_or(0.0) > 0.5 || truthy(&meta["audio"]))
    {
        die(format!(
            "{} is a video, not a still image; ffmpeg-skill insert animates a still (Ken Burns). For a clip use ffmpeg-skill broll (cutaway) or ffmpeg-skill cut or join",
            a.input
        ));
    }
    let (sw, sh) = display_size(&meta["video"]);
    let square = square_pixels(&meta["video"]);
    if let Some(n) = square_pixels_note(&meta["video"], "the input") {
        note(n);
    }
    let ratio = if sh != 0 { sw as f64 / sh as f64 } else { 1.0 };
    if sh == 0 {
        note(format!(
            "{} does not exist yet, so the planned frame is a placeholder: a real run sizes it from that still",
            a.input
        ));
    }
    let (width, height) = (
        a.int("width").filter(|w| *w != 0),
        a.int("height").filter(|h| *h != 0),
    );
    let (out_w, out_h) = match (width, height) {
        (Some(w), Some(h)) => (even(w as f64), even(h as f64)),
        (Some(w), None) => {
            let w = even(w as f64);
            (w, even(w as f64 / ratio))
        }
        (None, Some(h)) => {
            let h = even(h as f64);
            (even(h as f64 * ratio), h)
        }
        (None, None) => (even(sw as f64), even(sh as f64)),
    };

    let mut vf: Vec<String> = if let Some(z) = &zoom {
        let frames = round_int(target * fps).max(1);
        // a length that is no whole number of frames takes one more; the zoom would begin again on it
        let held = frames.max((target * fps - 1e-6).ceil() as _);
        let step = format!("{:.8}", (amount - 1.0) / frames as f64);
        let zexpr = if z == "in" {
            format!("if(eq(on,0),1,min(zoom+{step},{}))", g(amount))
        } else {
            format!("if(eq(on,0),{},max(zoom-{step},1))", g(amount))
        };
        let pan_x = match pan.as_deref() {
            Some("left") => format!("(iw-iw/zoom)*(1-on/{frames})"),
            Some("right") => format!("(iw-iw/zoom)*on/{frames}"),
            _ => "iw/2-(iw/zoom/2)".into(),
        };
        let pan_y = match pan.as_deref() {
            Some("up") => format!("(ih-ih/zoom)*(1-on/{frames})"),
            Some("down") => format!("(ih-ih/zoom)*on/{frames}"),
            _ => "ih/2-(ih/zoom/2)".into(),
        };
        let upscale = ((amount * 2.0).ceil() as i64).max(2);
        vec![
            format!(
                "scale={}:{}:force_original_aspect_ratio=increase",
                out_w * upscale,
                out_h * upscale
            ),
            format!("crop={}:{}", out_w * upscale, out_h * upscale),
            format!(
                "zoompan=z='{zexpr}':x='{pan_x}':y='{pan_y}':d={held}:s={out_w}x{out_h}:fps={rate_s}"
            ),
            "setsar=1".into(),
        ]
    } else {
        vec![
            format!("scale={out_w}:{out_h}:force_original_aspect_ratio=increase"),
            format!("crop={out_w}:{out_h}"),
            "setsar=1".into(),
            format!("fps={rate_s}"),
        ]
    };
    if !square.is_empty() {
        vf.insert(0, square);
    }
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output_ext(&a.input, "insert", "mp4"));
    let mut cmd = ffmpeg_base();
    cmd.extend(["-loop".into(), "1".into()]);
    cmd.extend(still_input_args(&a.input));
    cmd.extend([
        "-i".into(),
        a.input.clone(),
        "-t".into(),
        format!("{target:.3}"),
        "-vf".into(),
        vf.join(","),
    ]);
    cmd.extend(video_args_for_source(crf, &preset, &meta));
    cmd.extend(["-an".into(), output.clone()]);
    run_ffmpeg(cmd, true);

    let result = probe(&output, Role::Output);
    let v = result_video(&output, &result);
    let out_fps = v["fps"].as_f64().map_or_else(|| "?".into(), g);
    info(&format!(
        "wrote {output} ({}, {}, {}fps)",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        out_fps
    ));
    emit(&output, vec![]);
}
