//! redact: a port of ffmpeg-skill's redact.py. One pixel rectangle of the displayed frame (a
//! non-square-pixel source squared first) blurred (boxblur, its chroma radius bounded by the
//! chroma plane's own size), pixelated (scaled down and up by nearest neighbour) or filled from
//! the picture around it (delogo, 8-bit YUV only, a 1 px ring inside the frame); the patch cut
//! exactly and put back at the even position before it, a VFR source (or --fps) conformed as it is
//! decoded, subtitle and data streams kept where the container takes them.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{display_size, square_pixels, square_pixels_note};
use crate::args::{
    Opt, Ty, Val, apply_common, choice, common, opt, parse, refuse_unread, replaced,
};
use crate::decision::{
    X264_PRESETS, aac_args, boxblur_chroma_radius, cfr_args, cfr_at_input, default_output,
    fmt_secs, overlay_format, truthy, video_args, with_cfr,
};
use crate::emit::{emit, result_video};
use crate::probe::{Role, probe, size_said};
use crate::runner::{ffmpeg_base, run_keeping_subtitles};
use crate::state::{die, info, note};
use serde_json::json;

mod hidden;
mod people;
mod spoken;

const TOOL: &str = "redact";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--rect"], "rect", Ty::Str, "", Val::None),
        opt(
            &["--x"],
            "x",
            Ty::Int,
            "left edge of the rectangle, in source pixels",
            Val::None,
        ),
        opt(
            &["--y"],
            "y",
            Ty::Int,
            "top edge of the rectangle, in source pixels",
            Val::None,
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "rectangle width in px (must be even)",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "rectangle height in px (must be even)",
            Val::None,
        ),
        opt(
            &["--faces"],
            "faces",
            Ty::Flag,
            "hide every face, and follow it wherever it goes",
            Val::Bool(false),
        ),
        opt(
            &["--except"],
            "except",
            Ty::Str,
            "with --faces: the faces that stay, by their number in --list-faces: 2 or 1,4-6 (with --thorough here, list them with --thorough too)",
            Val::None,
        ),
        opt(
            &["--list-faces"],
            "list_faces",
            Ty::Flag,
            "only write a picture with every face and its number",
            Val::Bool(false),
        ),
        opt(
            &["--words"],
            "words",
            Ty::Append,
            "words nobody is to hear: \"Ann Example,090\"; can be given again",
            Val::None,
        ),
        choice(
            &["--over-words"],
            "over_words",
            &["beep", "silence"],
            "beep",
        ),
        opt(
            &["--captions"],
            "captions",
            Ty::Str,
            "with --words: a subtitle file (.srt, .vtt) to write again with *** for these words",
            Val::None,
        ),
        opt(
            &["--thorough"],
            "thorough",
            Ty::Flag,
            "with --faces: look at pictures twice as large, for faces far away; takes about twice as long",
            Val::Bool(false),
        ),
        opt(
            &["--no-picture"],
            "no_picture",
            Ty::Flag,
            "with --faces: do not write the picture of what was hidden",
            Val::Bool(false),
        ),
        choice(
            &["--mode"],
            "mode",
            &["blur", "pixelate", "solid", "delogo"],
            "blur",
        ),
        opt(
            &["--blur-strength"],
            "blur_strength",
            Ty::Int,
            "box-blur radius in px, --mode blur only (default 20)",
            Val::Int(20),
        ),
        opt(
            &["--block-size"],
            "block_size",
            Ty::Int,
            "mosaic block size in px, --mode pixelate only (default 12)",
            Val::Int(12),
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

/// The four numbers of 4.x's `--rect`, as they were written.
fn rect_numbers(s: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = s.split([':', ',', 'x']).collect();
    let number = |p: &&str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    (parts.len() == 4 && parts.iter().all(number))
        .then(|| parts.iter().map(|p| p.to_string()).collect())
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    if let Some(rect) = a.str("rect") {
        let named = ["x", "y", "width", "height"];
        let own = named.iter().any(|d| a.given.contains(d));
        let words = rect_numbers(&rect).filter(|_| !own).map(|numbers| {
            let options = named.iter().map(|d| format!("--{d}"));
            let both = options.zip(numbers).flat_map(|(o, n)| [o, n]);
            both.collect::<Vec<String>>()
        });
        replaced(
            TOOL,
            &opts,
            "--rect",
            "four numbers do not say which is which: give --x --y --width --height (4.x read X:Y:W:H here, and W:H:X:Y in crop and fit)",
            words.as_deref(),
        );
    }
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    if hidden::asked(&a) {
        return hidden::main(&a, &opts, crf, &preset);
    }
    let mode = a.str("mode").unwrap();
    let fps = a.rate("fps");
    refuse_unread(
        &a,
        &opts,
        &[
            ("blur_strength", mode == "blur", "with --mode blur"),
            ("block_size", mode == "pixelate", "with --mode pixelate"),
            ("except", false, "with --faces"),
            ("thorough", false, "with --faces"),
            ("no_picture", false, "with --faces"),
            ("over_words", false, "with --words"),
            ("captions", false, "with --words"),
        ],
    );

    let num = |d: &str| a.int(d).map(|v| (v, v.to_string()));
    let (Some((x, xs)), Some((y, ys)), Some((w, ws)), Some((h, hs))) =
        (num("x"), num("y"), num("width"), num("height"))
    else {
        die(
            "give the rectangle: --x --y --width --height, in pixels of the picture as it is shown; or --faces, or --words",
        )
    };
    if x < 0 || y < 0 {
        die(format!("--x/--y must be >= 0, got x={xs} y={ys}"));
    }
    if w <= 0 || h <= 0 {
        die(format!(
            "--width/--height must be > 0, got width={ws} height={hs}"
        ));
    }
    if w % 2 != 0 || h % 2 != 0 {
        die(format!(
            "--width/--height must be even (4:2:0 chroma), got width={ws} height={hs}"
        ));
    }
    let blur_strength = a.int("blur_strength").unwrap_or(20);
    let block_size = a.int("block_size").unwrap_or(12);
    if blur_strength <= 0 {
        die(format!("--blur-strength must be > 0, got {blur_strength}"));
    }
    if block_size <= 1 {
        die(format!("--block-size must be > 1, got {block_size}"));
    }

    let meta = probe(&a.input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let (sw, sh) = display_size(&meta["video"]);
    let (sw, sh) = (sw as i128, sh as i128);
    let square = square_pixels(&meta["video"]);
    if let Some(n) = square_pixels_note(&meta["video"], "the input") {
        note(n);
    }
    if x + w > sw || y + h > sh {
        die(format!(
            "redaction rectangle ({xs},{ys},{ws}x{hs}) exceeds the source frame ({sw}x{sh})"
        ));
    }
    if mode == "delogo" {
        let v = &meta["video"];
        if truthy(&v["bt2020_or_hdr"])
            || v["bit_depth"].as_i64().filter(|d| *d != 0).unwrap_or(8) > 8
        {
            let what = v["pix_fmt"]
                .as_str()
                .filter(|p| !p.is_empty())
                .unwrap_or("not 8-bit");
            die(format!(
                "--mode delogo interpolates 8-bit YUV only (this source is {what}); ffmpeg-skill color --to-sdr first"
            ));
        }
        if x < 1 || y < 1 || x + w >= sw || y + h >= sh {
            die(format!(
                "--mode delogo needs a 1 px ring of picture around the rectangle ({x},{y},{w}x{h} in {sw}x{sh}); a logo on the frame edge is out of range"
            ));
        }
    }
    let has_audio = truthy(&meta["audio"]);
    let audio_stream = a.int("audio_stream").unwrap_or(0);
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
        .unwrap_or_else(|| default_output(&a.input, "redact"));
    let sq = if square.is_empty() {
        String::new()
    } else {
        format!("{square},")
    };
    let mut cmd = ffmpeg_base();
    if mode == "delogo" {
        cmd.extend([
            "-i".into(),
            a.input.clone(),
            "-vf".into(),
            with_cfr(
                &format!("{sq}delogo=x={x}:y={y}:w={w}:h={h}"),
                &meta,
                fps.as_ref(),
            ),
            "-map".into(),
            "0:v:0".into(),
        ]);
    } else {
        let crop = format!("crop={w}:{h}:{x}:{y}:exact=1");
        let (ox, oy) = (x % 2, y % 2);
        let mut region = if mode == "blur" {
            let radius = blur_strength.min(w.min(h) / 2 - 1).max(1);
            let chroma = boxblur_chroma_radius((radius / 2).max(1) as i64);
            format!("{crop},boxblur={radius}:{radius}:{chroma}:{radius}")
        } else if mode == "solid" {
            format!("{crop},drawbox=t=fill:c=black")
        } else {
            format!(
                "{crop},scale={}:{}:flags=neighbor,scale={w}:{h}:flags=neighbor",
                (w / block_size).max(1),
                (h / block_size).max(1)
            )
        };
        let deep = overlay_format(&meta);
        if ox != 0 || oy != 0 {
            region += &format!(
                ",format=yuva444p{},pad={}:{}:{ox}:{oy}:color=black@0",
                if deep.is_empty() { "" } else { "10le" },
                w + 2 * ox,
                h + 2 * oy
            );
        }
        let fc = format!(
            "[0:v]{sq}split=2[base][region];[region]{region}[patched];[base][patched]overlay={}:{}{deep}[out]",
            x - ox,
            y - oy
        );
        let fc = cfr_at_input(&fc, &meta, fps.as_ref(), "[0:v]", None);
        cmd.extend([
            "-i".into(),
            a.input.clone(),
            "-filter_complex".into(),
            fc,
            "-map".into(),
            "[out]".into(),
        ]);
    }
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
    let v = result_video(&output, &result);
    info(&format!(
        "wrote {output} ({}, {}, {mode} at x={x} y={y} {w}x{h})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v)
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
