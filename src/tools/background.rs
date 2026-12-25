//! background: a port of ffmpeg-skill's background.py. A silent clip of --duration at an exact
//! --width x --height made by ffmpeg's own sources: `color` for a solid --color, `gradients` for
//! a two-colour --gradient at --angle (drawn on a square canvas the frame's diagonal wide and
//! cropped from its middle, seed and speed pinned so it is static and reproducible); a colour with
//! chroma made in RGB and converted to the BT.709 the output is tagged with.
//! tests/compare.py runs both on the same arguments and compares the results.
//!
//! --transparent makes a canvas with nothing on it, in a line that holds an alpha plane, for
//! `graphics --keep-alpha` and `overlay --keep-alpha` to draw on.

use crate::alpha::{self, Alpha, Done};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts, refuse_unread};
use crate::color::{draws_chroma, rgb_chain_to_bt709, validate_color};
use crate::decision::{X264_PRESETS, fmt_secs, rate_text, time_arg, video_args};
use crate::emit::emit;
use crate::probe::{Role, probe, size_said};
use crate::py::g;
use crate::runner::{ffmpeg_base, run_ffmpeg};
use crate::state::{die, info};
use serde_json::Value;

const TOOL: &str = "background";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--duration"], "duration", Ty::Str, "", Val::None),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width in px (must be even); a size or resolution WxH is --width W --height H",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height in px (must be even)",
            Val::None,
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "frame rate: 30 or 30000/1001 (default 30)",
            Val::Float(30.0),
        ),
        opt(&["--color"], "color", Ty::Str, "", Val::Str("black".into())),
        opt(&["--gradient"], "gradient", Ty::Str, "", Val::None),
        opt(
            &["--angle"],
            "angle",
            Ty::Float,
            "gradient angle in degrees (with --gradient, default 0 = left to right)",
            Val::Float(0.0),
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--transparent"],
            "transparent",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        Opt {
            choices: Some(vec!["png", "prores4444", "qtrle", "vp9"]),
            ..opt(&["--alpha-codec"], "alpha_codec", Ty::Str, "", Val::None)
        },
        Opt {
            choices: Some(vec!["straight", "premultiplied"]),
            ..opt(&["--alpha-mode"], "alpha_mode", Ty::Str, "", Val::None)
        },
    ];
    o.extend(common(18));
    o
}

/// gradient_source(w, h, rate, c0, c1, angle)
fn gradient_source(w: i128, h: i128, rate: &str, c0: &str, c1: &str, angle: f64) -> String {
    let rad = angle.to_radians();
    let (c, s) = (rad.cos(), rad.sin());
    let (wf, hf) = (w as f64, h as f64);
    let side = 2 * ((wf.hypot(hf) + 4.0) / 2.0).ceil() as i128;
    let half = (wf * c.abs() + hf * s.abs()) / 2.0;
    let mid = side as f64 / 2.0;
    let r = |x: f64| x.round_ties_even() as i128;
    let (x0, y0, x1, y1) = (
        r(mid - half * c),
        r(mid - half * s),
        r(mid + half * c),
        r(mid + half * s),
    );
    format!(
        "gradients=size={side}x{side}:rate={rate}:c0={c0}:c1={c1}:x0={x0}:y0={y0}:x1={x1}:y1={y1}:seed=0:speed=1e-05,crop={w}:{h}:{}:{}",
        (side - w).div_euclid(2),
        (side - h).div_euclid(2)
    )
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(
        TOOL,
        &opts,
        false,
        &["output", "duration", "width", "height"],
    );
    crate::args::one_of(TOOL, &opts, &a, &["color", "gradient"], false);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let fps = a.rate("fps");
    let fps_value = fps.as_ref().map(|r| r.value).unwrap_or(30.0);
    let (width, height) = (a.int("width").unwrap(), a.int("height").unwrap());
    let output = a.str("output").unwrap();
    let gradient = a.str("gradient").filter(|s| !s.is_empty());
    let color = a.str("color").unwrap();

    let target = time_arg(&a.str("duration").unwrap(), "--duration", Some(fps_value));
    if target <= 0.0 {
        die("--duration must be > 0");
    }
    let rate = rate_text(fps.as_ref(), 30.0);
    if width <= 0 || height <= 0 {
        die(format!(
            "--width/--height must be > 0, got width={width} height={height}"
        ));
    }
    if width % 2 != 0 || height % 2 != 0 {
        die(format!(
            "--width/--height must be even (4:2:0 chroma), got width={width} height={height}"
        ));
    }
    let line = alpha::line(&a, "--transparent", Some(&output));
    let turned = gradient.is_some() && line.is_none();
    refuse_unread(&a, &opts, &[("angle", turned, "with --gradient")]);

    let mode = a.str("alpha_mode");
    let (mut src_filter, colours): (String, Vec<String>) = if let Some(l) = line {
        if gradient.is_some() || color != "black" {
            die(
                "--transparent writes a canvas with nothing on it: --color/--gradient do not apply",
            );
        }
        // black under it, which straight and multiplied colour agree on
        let finish = alpha::finish_chain(l, mode.as_deref(), &Value::Null, false);
        (
            format!("color=c=black@0:size={width}x{height}:rate={rate},format=rgba,{finish}"),
            vec![],
        )
    } else if let Some(gr) = &gradient {
        let parts: Vec<&str> = gr.split(':').collect();
        if parts.len() != 2 {
            die(format!("--gradient needs two colours as C1:C2, got '{gr}'"));
        }
        validate_color(parts[0], "--gradient");
        validate_color(parts[1], "--gradient");
        (
            gradient_source(
                width,
                height,
                &rate,
                parts[0],
                parts[1],
                a.float("angle").unwrap(),
            ),
            vec![parts[0].to_string(), parts[1].to_string()],
        )
    } else {
        validate_color(&color, "--color");
        (
            format!("color=c={color}:size={width}x{height}:rate={rate}"),
            vec![color.clone()],
        )
    };
    let cols: Vec<&str> = colours.iter().map(String::as_str).collect();
    if !cols.is_empty() && draws_chroma(&cols, &Value::Null) {
        src_filter += if gradient.is_none() {
            ",format=rgb24"
        } else {
            ""
        };
        src_filter += &rgb_chain_to_bt709(&Value::Null, "yuv420p");
    }

    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        src_filter,
        "-t".into(),
        format!("{target:.3}"),
    ]);
    if let Some(l) = line {
        crate::gpu::note_alpha(l.name);
    }
    cmd.extend(match line {
        Some(l) => l.video_args(),
        None => video_args(&Value::Null, crf, &preset),
    });
    cmd.extend(["-an".into(), output.clone()]);
    run_ffmpeg(cmd, true);

    let result = probe(&output, Role::Output);
    let v = &result["video"];
    info(&format!(
        "wrote {output} ({}, {}, {}fps)",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        g(v["fps"].as_f64().unwrap_or(0.0))
    ));
    let mut extra = vec![];
    if line.is_some() {
        // read back: every frame of it has to be one that nothing hides behind
        let counted = v["nb_frames"].as_i64().filter(|n| *n != 0);
        let frames = counted.unwrap_or((target * fps_value).round_ties_even() as i64);
        let clear = Alpha::clear(frames.max(0) as usize);
        let done = Done {
            line,
            mode: mode.as_deref(),
            provenance: "specification",
            ..Default::default()
        };
        alpha::report(&done, Some(&clear), &output, &mut extra);
    }
    emit(&output, extra);
}
