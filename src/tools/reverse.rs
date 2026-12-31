//! reverse: a port of ffmpeg-skill's reverse.py. The picture (and the sound, unless --no-audio)
//! played backwards with `reverse`/`areverse`: a VFR source conformed onto its delivered grid
//! first, both streams reversed about one end (the clip's one length, the last frame held and the
//! sound padded to it), chapters mirrored with the picture, re-encoded on the encoder line that
//! keeps what the source is, and a `memory_heavy` warning when the decoded frames reverse holds
//! pass 2 GiB. tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::PROBED_VIDEO;
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use crate::decision::{
    HELD_FRAMES_WARN_BYTES, X264_PRESETS, aac_args, av_clip_length, av_trim, cfr_args, cfr_filter,
    default_output, delivered_rate, fmt_secs, frame_durations, frame_rate, held_frames_bytes,
    stream_starts, video_args,
};
use crate::emit::emit;
use crate::probe::{Role, probe, size_said};
use crate::py::py_str;
use crate::runner::{ffmpeg_base, run_ffmpeg, with_mapped_chapters};
use crate::state::{die, info, warn};
use serde_json::json;

const TOOL: &str = "reverse";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--no-audio"], "no_audio", Ty::Flag, "", Val::Bool(false)),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// `x or y`: a JSON number that is not 0, else None.
fn nz(v: &serde_json::Value) -> Option<f64> {
    v.as_f64().filter(|x| *x != 0.0)
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();

    let mut meta = probe(&a.input, Role::Input);
    if meta["video"].is_null() {
        die("input has no video stream");
    }
    let has_audio = !meta["audio"].is_null() && !a.flag("no_audio");
    let span = has_audio
        .then(|| crate::decision::offset_span(&meta))
        .flatten();
    if span.is_none()
        && let Some(length) = crate::probe::played(&meta)
    {
        meta["duration"] = json!(length);
    }
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "reverse"));

    let v = &meta["video"];
    let vdur = nz(&v["duration"]).or(nz(&meta["duration"])).unwrap_or(0.0);
    let fr = frame_rate(&meta);
    let rate = delivered_rate(&meta)
        .filter(|r| *r != 0.0)
        .or(Some(fr).filter(|r| *r != 0.0))
        .or(nz(&v["fps"]))
        .unwrap_or(30.0);
    let frames = if let Some(span) = span {
        crate::decision::offset_frames(span, rate) as f64
    } else {
        nz(&v["nb_frames"]).unwrap_or_else(|| {
            vdur * (if fr != 0.0 {
                fr
            } else {
                nz(&v["fps"]).unwrap_or(30.0)
            })
        })
    };
    let held = held_frames_bytes(v, frames);
    if held > HELD_FRAMES_WARN_BYTES {
        warn(
            &format!(
                "reverse holds about {:.1} GiB of decoded frames in memory ({vdur:.0}s of {}x{}) -- cut the part to reverse first (ffmpeg-skill cut) if RAM is tight",
                held as f64 / (1024f64 * 1024.0 * 1024.0),
                py_str(&v["width"]),
                py_str(&v["height"])
            ),
            "memory_heavy",
            vec![
                ("duration", meta["duration"].clone()),
                ("bytes", json!(held as i64)),
            ],
        );
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), a.input.clone()]);
    let conform = cfr_filter(&meta, None);
    let reversed_conform = if conform.is_empty() {
        String::new()
    } else {
        format!("{conform}:round=down,settb=AVTB")
    };
    if has_audio {
        let graph = if let Some(span) = span {
            let (video, audio) = crate::decision::offset_filters(&meta, span, rate);
            format!(
                "[0:v:0]{video}reverse,{}[v];[0:a:0]{audio}areverse,asetpts=N/SR/TB[a]",
                frame_durations(&meta, rate)
            )
        } else {
            let length = av_clip_length(&meta, rate);
            let vlen = nz(&v["duration"]).unwrap_or(length);
            let end = (length * rate - 1e-6).ceil() / rate;
            let (vtrim, atrim) = av_trim(stream_starts(&meta).0, None, 0.0);
            let conform = if reversed_conform.is_empty() {
                String::new()
            } else {
                format!("{reversed_conform},")
            };
            let grid = rate.max(if fr != 0.0 { fr } else { rate });
            format!(
                "[0:v:0]tpad=stop_mode=clone:stop_duration={:.6},{vtrim},{conform}trim=end={:.6},reverse,{}[v];\
                 [0:a:0]{atrim},apad=whole_dur={end:.6},atrim=end={end:.6},areverse,asetpts=N/SR/TB[a]",
                (end - vlen).max(0.0) + 2.0 / rate,
                end - 0.5 / grid,
                frame_durations(&meta, rate)
            )
        };
        cmd.extend([
            "-filter_complex".into(),
            graph,
            "-map".into(),
            "[v]".into(),
            "-map".into(),
            "[a]".into(),
        ]);
    } else {
        cmd.extend([
            // the picture alone: with no -map ffmpeg also took a subtitle track, whose cues it left at
            // their forward times
            "-map".into(),
            format!("0:{PROBED_VIDEO}"),
            "-vf".into(),
            if reversed_conform.is_empty() {
                "reverse".into()
            } else {
                format!("{reversed_conform},reverse")
            },
        ]);
    }
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(cfr_args(&meta, None));
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let (length, origin) = if span.is_some() {
        (frames / rate, crate::decision::chapter_origin(&meta, rate))
    } else {
        (nz(&meta["duration"]).unwrap_or(vdur), 0.)
    };
    let mut cmd = with_mapped_chapters(cmd, &meta, |t| length - (t - origin), Some(length));
    cmd.push(output.clone());
    run_ffmpeg(cmd, true);

    let result = probe(&output, Role::Output);
    info(&format!(
        "wrote {output} ({}, {})",
        fmt_secs(result["duration"].as_f64()),
        size_said(&result["video"])
    ));
    emit(&output, vec![]);
}
