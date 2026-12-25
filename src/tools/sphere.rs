//! sphere: a port of ffmpeg-skill's sphere.py. A flat (rectilinear) viewport out of a 360 video
//! with v360: --yaw/--pitch/--roll aim it, --h-fov/--v-fov size it (the vertical one follows from
//! the other three for square pixels unless given), a VFR source (or --fps) conformed, re-encoded
//! on the encoder line that keeps what the source is, the chosen sound track re-encoded to AAC,
//! subtitle and data streams kept where the container takes them. tests/compare.py runs both on
//! the same inputs and compares the results.

use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use crate::decision::{
    X264_PRESETS, aac_args, cfr_args, default_output, fmt_secs, video_args, with_cfr,
};
use crate::emit::emit;
use crate::probe::{Role, probe, size_said};
use crate::py::g;
use crate::runner::{ffmpeg_base, run_keeping_subtitles};
use crate::state::{die, die_hint, info, note};
use serde_json::json;

const TOOL: &str = "sphere";

const INPUT_PROJECTIONS: [&str; 8] = [
    "equirect",
    "fisheye",
    "dfisheye",
    "c3x2",
    "c6x1",
    "barrel",
    "cylindrical",
    "hequirect",
];
const INTERP_METHODS: [&str; 7] = [
    "nearest", "linear", "cubic", "lanczos", "spline16", "gaussian", "mitchell",
];

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--audio-stream"],
            "audio_stream",
            Ty::Int,
            "which audio stream of the input to keep, 0-based in file order (ffmpeg-skill probe lists them under audio_streams) -- matters on a multi-track input (dubbed languages, M&E stems); default 0, the first track",
            Val::Int(0),
        ),
        choice(
            &["--input-projection"],
            "input_projection",
            &INPUT_PROJECTIONS,
            "equirect",
        ),
        choice(&["--stereo"], "stereo", &["mono", "sbs", "tb"], "mono"),
        opt(
            &["--yaw"],
            "yaw",
            Ty::Float,
            "left/right rotation in degrees, -180..180 (default 0, straight ahead)",
            Val::Float(0.0),
        ),
        opt(
            &["--pitch"],
            "pitch",
            Ty::Float,
            "up/down rotation in degrees, -180..180 (default 0, level)",
            Val::Float(0.0),
        ),
        opt(
            &["--roll"],
            "roll",
            Ty::Float,
            "tilt/roll rotation in degrees, -180..180 (default 0)",
            Val::Float(0.0),
        ),
        opt(
            &["--h-fov", "--fov"],
            "h_fov",
            Ty::Float,
            "output horizontal field of view in degrees, 1..170 (default 90)",
            Val::Float(90.0),
        ),
        opt(
            &["--v-fov"],
            "v_fov",
            Ty::Float,
            "output vertical field of view in degrees, 1..170 (default: the one that keeps pixels square at --h-fov and --width/--height, 58.7 at the defaults)",
            Val::None,
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "output width in px, must be even (default 1920); a size or resolution WxH is --width W --height H",
            Val::Int(1920),
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "output height in px, must be even (default 1080)",
            Val::Int(1080),
        ),
        choice(&["--interp"], "interp", &INTERP_METHODS, "lanczos"),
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
    let fps = a.rate("fps");
    let audio_stream = a.int("audio_stream").unwrap_or(0);
    let (width, height) = (a.int("width").unwrap(), a.int("height").unwrap());
    let (yaw, pitch, roll) = (
        a.float("yaw").unwrap(),
        a.float("pitch").unwrap(),
        a.float("roll").unwrap(),
    );
    let h_fov = a.float("h_fov").unwrap();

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
    let square_v = (2.0 * ((h_fov.to_radians() / 2.0).tan() * height as f64 / width as f64).atan())
        .to_degrees();
    let v_fov = match a.float("v_fov") {
        None => {
            if !(1.0..=170.0).contains(&square_v) {
                die_hint(
                    format!(
                        "--h-fov {} at {width}x{height} needs a vertical field of view of {square_v:.1} degrees for square pixels, outside 1..170",
                        g(h_fov)
                    ),
                    "give --v-fov, or a lower --h-fov",
                );
            }
            crate::round_to(square_v, 4)
        }
        Some(v) => {
            let stretch = (v.to_radians() / 2.0).tan() / (square_v.to_radians() / 2.0).tan();
            if (stretch - 1.0).abs() > 0.005 {
                note(format!(
                    "--h-fov {} / --v-fov {} at {width}x{height} is not square-pixel: the view is {} {:.1} % vertically (--v-fov {square_v:.2} keeps it square; omit --v-fov to get it)",
                    g(h_fov),
                    g(v),
                    if stretch > 1.0 {
                        "squashed"
                    } else {
                        "stretched"
                    },
                    (stretch - 1.0).abs() * 100.0
                ));
            }
            v
        }
    };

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
        .unwrap_or_else(|| default_output(&a.input, "view"));

    let stereo = match a.str("stereo").unwrap().as_str() {
        "sbs" => "sbs",
        "tb" => "tb",
        _ => "2d",
    };
    let v360 = format!(
        "v360=input={}:output=rectilinear:in_stereo={stereo}:out_stereo=2d:yaw={}:pitch={}:roll={}:h_fov={}:v_fov={}:w={width}:h={height}:interp={}",
        a.str("input_projection").unwrap(),
        g(yaw),
        g(pitch),
        g(roll),
        g(h_fov),
        g(v_fov),
        a.str("interp").unwrap()
    );
    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-i".into(),
        a.input.clone(),
        "-vf".into(),
        with_cfr(&v360, &meta, fps.as_ref()),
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
        "wrote {output} ({}, {}, yaw={} pitch={})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        g(yaw),
        g(pitch)
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
