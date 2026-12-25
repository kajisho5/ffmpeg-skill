//! color: a port of ffmpeg-skill's color.py. HDR (PQ/HLG/Dolby Vision) or BT.2020 to SDR BT.709
//! (--to-sdr), a .cube LUT (--lut, optionally blended), typed primary correction (--correct:
//! exposure, white balance, three-way, levels, curves, each one filter option), an optional clamp
//! into a legal range measured back (--legalize), the colour tags rewritten without touching a
//! pixel (--retag, re-encoded with labelled frames where a copy cannot), and a Dolby Vision RPU
//! removed (--strip-dovi).
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! --keep-alpha grades the colour and leaves the alpha of the source as it is (`alpha.rs`).

use crate::alpha::{self, Done};
use crate::analysis::run_analysis;
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse, refuse_unread};
use crate::color::{bt2020_sdr_to_bt709_chain, hdr_to_sdr_chain, is_bt2020_sdr, keeps_source_tags};
use crate::decision::{
    X264_PRESETS, aac_args, cfr_args, cfr_at_input, default_output, default_output_ext,
    escape_filter_path, fmt_secs, is_rgb, rgb_to_bt709_filter, truthy, video_args_for_source,
    with_cfr, x264_args_untagged,
};
use crate::emit::emit;
use crate::levels::{LEGAL_RANGE_CHOICES, analyze_levels, legal_limits, measure_signal_range};
use crate::probe::{Role, probe, size_said};
use crate::py::{g, in_words, py_str};
use crate::runner::{
    absent_word, carried_stream_maps, ext_of, fail_if_classified, ffmpeg_base, require_tool,
    run_ffmpeg, run_keeping_subtitles, run_quiet,
};
use crate::state::{DieOpts, die, die_with, info, parse_py_float, refuse, st, warn};
use serde_json::{Value, json};

const TOOL: &str = "color";
const TONEMAPS: [&str; 6] = ["hable", "mobius", "reinhard", "clip", "linear", "gamma"];
const CURVES_PRESETS: [&str; 10] = [
    "color_negative",
    "cross_process",
    "darker",
    "increase_contrast",
    "lighter",
    "linear_contrast",
    "medium_contrast",
    "negative",
    "strong_contrast",
    "vintage",
];
// flag, default, lo, hi, unit
const CORRECTION: [(&str, f64, f64, f64, &str); 8] = [
    ("exposure", 0.0, -3.0, 3.0, "stops"),
    ("contrast", 1.0, 0.0, 2.0, "x"),
    ("saturation", 1.0, 0.0, 2.0, "x"),
    ("temperature", 6500.0, 2000.0, 12000.0, "K"),
    ("tint", 0.0, -1.0, 1.0, "x"),
    ("gamma", 1.0, 0.1, 10.0, "x"),
    ("lift", 0.0, -1.0, 1.0, "x"),
    ("gain", 0.0, -1.0, 1.0, "x"),
];
const LEVELS: [(&str, i128); 4] = [
    ("levels_in_black", 0),
    ("levels_in_white", 255),
    ("levels_out_black", 0),
    ("levels_out_white", 255),
];

fn fopt(name: &'static str, dest: &'static str, help: &'static str, default: f64) -> Opt {
    opt(&[name], dest, Ty::Float, help, Val::Float(default))
}

fn iopt(name: &'static str, dest: &'static str, help: &'static str, default: i128) -> Opt {
    opt(&[name], dest, Ty::Int, help, Val::Int(default))
}

fn copt(name: &'static str, dest: &'static str, choices: &[&'static str]) -> Opt {
    Opt {
        choices: Some(choices.to_vec()),
        ..opt(&[name], dest, Ty::Str, "", Val::None)
    }
}

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--to-sdr"], "to_sdr", Ty::Flag, "", Val::Bool(false)),
        opt(&["--lut"], "lut", Ty::Str, "", Val::None),
        copt(
            "--retag",
            "retag",
            &["bt709", "bt2020-pq", "bt2020-hlg", "bt601"],
        ),
        opt(
            &["--strip-dovi"],
            "strip_dovi",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--correct"], "correct", Ty::Flag, "", Val::Bool(false)),
        copt("--legalize", "legalize", &LEGAL_RANGE_CHOICES),
        choice(&["--tonemap"], "tonemap", &TONEMAPS, "hable"),
        fopt(
            "--peak",
            "peak",
            "the PQ source's peak luminance in nits, the level the tone map takes to SDR white (default 1000; an HLG source peaks at 1000 by definition, so it does not apply there)",
            1000.0,
        ),
        fopt(
            "--desat",
            "desat",
            "tonemap desaturation strength (default 0)",
            0.0,
        ),
        fopt(
            "--lut-strength",
            "lut_strength",
            "blend LUT result with the original, 0..1 (default 1)",
            1.0,
        ),
        opt(&["--force"], "force", Ty::Flag, "", Val::Bool(false)),
        fopt(
            "--exposure",
            "exposure",
            "--correct: exposure (brightness) in stops, -3..3 (default 0)",
            0.0,
        ),
        fopt(
            "--contrast",
            "contrast",
            "--correct: contrast, 0..2, 1=unchanged (default 1)",
            1.0,
        ),
        fopt(
            "--saturation",
            "saturation",
            "--correct: saturation, 0..2, 1=unchanged (default 1)",
            1.0,
        ),
        fopt(
            "--temperature",
            "temperature",
            "--correct: white-balance temperature in Kelvin, 2000..12000, 6500=unchanged (default 6500)",
            6500.0,
        ),
        fopt(
            "--tint",
            "tint",
            "--correct: green(-1)/magenta(+1) tint, 0=unchanged (default 0)",
            0.0,
        ),
        fopt(
            "--gamma",
            "gamma",
            "--correct: master gamma, the midtones' brightness (eq filter's own gamma), 0.1..10, 1=unchanged (default 1)",
            1.0,
        ),
        fopt(
            "--lift",
            "lift",
            "--correct: shadows lift (colorbalance rs/gs/bs), -1..1, 0=unchanged (default 0)",
            0.0,
        ),
        fopt(
            "--gain",
            "gain",
            "--correct: highlights gain (colorbalance rh/gh/bh), -1..1, 0=unchanged (default 0)",
            0.0,
        ),
        iopt(
            "--levels-in-black",
            "levels_in_black",
            "--correct: colorlevels input black point, 0..255 (default 0, unchanged)",
            0,
        ),
        iopt(
            "--levels-in-white",
            "levels_in_white",
            "--correct: colorlevels input white point, 0..255 (default 255, unchanged)",
            255,
        ),
        iopt(
            "--levels-out-black",
            "levels_out_black",
            "--correct: colorlevels output black point, 0..255 (default 0, unchanged)",
            0,
        ),
        iopt(
            "--levels-out-white",
            "levels_out_white",
            "--correct: colorlevels output white point, 0..255 (default 255, unchanged)",
            255,
        ),
        copt("--curves", "curves", &CURVES_PRESETS),
        iopt(
            "--audio-stream",
            "audio_stream",
            "which audio stream of the input to keep, 0-based in file order (ffmpeg-skill probe lists them under audio_streams) -- matters on a multi-track input (dubbed languages, M&E stems); default 0, the first track, same as leaving it unset always did. Only affects modes that re-encode audio (--to-sdr, --lut, --correct, and --retag's re-encode fallback) -- --strip-dovi and a successful --retag stream-copy all streams untouched, so the flag has nothing to select there.",
            0,
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--keep-alpha"],
            "keep_alpha",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--drop-alpha"],
            "drop_alpha",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        copt(
            "--alpha-codec",
            "alpha_codec",
            &["png", "prores4444", "qtrle", "vp9"],
        ),
        copt("--alpha-mode", "alpha_mode", &["straight", "premultiplied"]),
        copt(
            "--source-alpha-mode",
            "source_alpha_mode",
            &["straight", "premultiplied"],
        ),
    ];
    o.extend(common(18));
    o
}

fn ffmpeg_bsfs() -> Vec<String> {
    let tool = if st().dry_run { "ffprobe" } else { "ffmpeg" };
    let out = run_quiet(vec![
        require_tool(tool),
        "-hide_banner".into(),
        "-bsfs".into(),
    ]);
    out.stdout
        .lines()
        .filter_map(|l| {
            let t = l.trim();
            (!t.is_empty()
                && t.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
            .then(|| t.to_string())
        })
        .collect()
}

type Retag = (&'static str, [&'static str; 3], [i32; 3]);
const RETAG: [Retag; 4] = [
    ("bt709", ["bt709", "bt709", "bt709"], [1, 1, 1]),
    ("bt2020-pq", ["bt2020nc", "bt2020", "smpte2084"], [9, 9, 16]),
    (
        "bt2020-hlg",
        ["bt2020nc", "bt2020", "arib-std-b67"],
        [9, 9, 18],
    ),
    ("bt601", ["smpte170m", "smpte170m", "smpte170m"], [6, 6, 6]),
];

fn retag_bsf(meta: &Value, target: &str) -> Vec<String> {
    let v = &meta["video"];
    let codec = v["codec"].as_str().unwrap_or("");
    let bsf = match codec {
        "h264" => "h264_metadata",
        "hevc" => "hevc_metadata",
        "mpeg2video" => "mpeg2_metadata",
        "av1" => "av1_metadata",
        "vp9" => "vp9_metadata",
        _ => return vec![],
    };
    if !ffmpeg_bsfs().iter().any(|b| b == bsf) {
        return vec![];
    }
    let (_, names, [matrix, prim, trc]) = *RETAG.iter().find(|r| r.0 == target).unwrap();
    let rng = v["color_range"]
        .as_str()
        .filter(|r| *r == "tv" || *r == "pc");
    let range_opt = rng.map(|r| format!(":color_range={r}")).unwrap_or_default();
    let opts = if codec == "vp9" {
        let space = match names[0] {
            "bt709" => "bt709",
            "smpte170m" => "smpte170",
            _ => "bt2020",
        };
        format!("color_space={space}{range_opt}")
    } else if codec == "av1" {
        format!(
            "color_primaries={prim}:transfer_characteristics={trc}:matrix_coefficients={matrix}{range_opt}"
        )
    } else {
        let mut o = format!(
            "colour_primaries={prim}:transfer_characteristics={trc}:matrix_coefficients={matrix}"
        );
        if let Some(r) = rng
            && codec != "mpeg2video"
        {
            o.push_str(&format!(
                ":video_full_range_flag={}",
                if r == "pc" { 1 } else { 0 }
            ));
        }
        o
    };
    vec!["-bsf:v:0".into(), format!("{bsf}={opts}")]
}

fn retag_mismatch(output: &str, want: &[&str; 3]) -> Option<String> {
    let got = probe(output, Role::Output);
    let gv = &got["video"];
    let keys = ["color_space", "color_primaries", "color_transfer"];
    let stream: Vec<Value> = keys.iter().map(|k| gv[*k].clone()).collect();
    let proc = run_analysis(
        vec![
            require_tool("ffprobe"),
            "-v".into(),
            "error".into(),
            "-select_streams".into(),
            "v:0".into(),
            "-show_frames".into(),
            "-read_intervals".into(),
            "%+#1".into(),
            "-show_entries".into(),
            format!("frame={}", keys.join(",")),
            "-of".into(),
            "json".into(),
            output.into(),
        ],
        false,
        false,
    );
    let doc: Value = serde_json::from_str(if proc.stdout.is_empty() {
        "{}"
    } else {
        &proc.stdout
    })
    .unwrap_or(json!({}));
    let frames = match doc["frames"].as_array() {
        Some(f) if !f.is_empty() => f.clone(),
        _ => vec![json!({})],
    };
    let frame: Vec<Value> = keys.iter().map(|k| frames[0][*k].clone()).collect();
    let stream_ok = stream.iter().zip(want).all(|(s, w)| s.as_str() == Some(*w));
    let frame_ok = frame
        .iter()
        .zip(want)
        .all(|(f, w)| f.is_null() || f == "unknown" || f.as_str() == Some(*w));
    if stream_ok && frame_ok {
        return None;
    }
    let show = |l: &[Value]| l.iter().map(py_str).collect::<Vec<_>>().join("/");
    let shown = show(&stream);
    if frame.iter().all(Value::is_null) || frame == stream {
        Some(shown)
    } else {
        Some(format!("{shown} (decoded frames: {})", show(&frame)))
    }
}

struct Ctx {
    crf: i64,
    preset: String,
    audio_stream: i128,
}

fn movflags(cmd: &mut Vec<String>, output: &str) {
    if [".mp4", ".mov", ".m4v"].contains(&ext_of(output).to_lowercase().as_str()) {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
}

fn retag(
    input: &str,
    output_arg: Option<String>,
    target: &str,
    meta: &Value,
    has_audio: bool,
    c: &Ctx,
) {
    let names = RETAG.iter().find(|r| r.0 == target).unwrap().1;
    let output = output_arg.unwrap_or_else(|| default_output(input, "retag"));
    let tags = [
        "-colorspace",
        names[0],
        "-color_primaries",
        names[1],
        "-color_trc",
        names[2],
    ]
    .map(String::from);
    let bsf = retag_bsf(meta, target);
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), input.into(), "-map".into(), "0".into()]);
    cmd.extend(carried_stream_maps(Some(input), &output, true, false));
    cmd.extend(["-c".into(), "copy".into()]);
    cmd.extend(bsf);
    cmd.extend(tags);
    movflags(&mut cmd, &output);
    cmd.push(output.clone());
    let proc = run_ffmpeg(cmd.clone(), false);
    fail_if_classified(&proc, &cmd);
    let dry = st().dry_run;
    let mut notes: Vec<String> = vec![];
    let mut reencoded = proc.code != 0;
    if !reencoded && !dry {
        if let Some(wrong) = retag_mismatch(&output, &names) {
            reencoded = true;
            notes.push(format!(
                "a stream copy cannot rewrite the colour tags of {} here (the output still read {wrong}), so the video was re-encoded with the tags on its frames",
                py_str(&meta["video"]["codec"])
            ));
            info(&format!("note: {}", notes.last().unwrap()));
        }
    } else if reencoded {
        notes.push(
            "the stream copy failed, so the video was re-encoded with the tags on its frames"
                .into(),
        );
    }
    let mut dropped = false;
    if reencoded {
        info("re-encoding video/audio with the new tags (subtitles/data streams kept)");
        let label = [
            "-vf".to_string(),
            format!(
                "setparams=color_primaries={}:color_trc={}:colorspace={}",
                names[1], names[2], names[0]
            ),
        ];
        let mut enc = x264_args_untagged(c.crf, &c.preset);
        if has_audio {
            enc.extend(aac_args());
        }
        let amap = format!("0:a:{}?", c.audio_stream);
        let mut cmd = ffmpeg_base();
        cmd.extend(
            [
                "-i", input, "-map", "0:v:0", "-map", &amap, "-map", "0:s?", "-map", "0:d?",
            ]
            .map(String::from),
        );
        cmd.extend(carried_stream_maps(Some(input), &output, true, true));
        cmd.extend(label.clone());
        cmd.extend(enc.clone());
        cmd.extend(["-c:s", "copy", "-c:d", "copy"].map(String::from));
        cmd.push(output.clone());
        let proc2 = run_ffmpeg(cmd.clone(), false);
        fail_if_classified(&proc2, &cmd);
        if proc2.code != 0 {
            info("re-encode with subtitles/data streams kept also failed; dropping them");
            dropped = true;
            let mut cmd = ffmpeg_base();
            cmd.extend(["-i", input, "-map", "0:v:0", "-map", &amap].map(String::from));
            cmd.extend(label);
            cmd.extend(enc);
            cmd.push(output.clone());
            run_ffmpeg(cmd, true);
        }
        let wrong = if dry {
            None
        } else {
            retag_mismatch(&output, &names)
        };
        if let Some(w) = wrong {
            die_with(
                "verification",
                format!(
                    "--retag {target}: the re-encoded output still reads {w}, not {}",
                    names.join("/")
                ),
                DieOpts {
                    hint: Some(format!(
                        "the output was written to {output} but is not tagged as asked"
                    )),
                    ..Default::default()
                },
            );
        }
    }
    info(&format!("wrote {output} (tags -> {target})"));
    let check = if dry {
        json!([])
    } else {
        json!([{"step": "color_tags", "ok": true, "color_space": names[0],
                "color_primaries": names[1], "color_transfer": names[2]}])
    };
    let mut extra: Vec<(String, Value)> = vec![
        ("reencoded".into(), json!(reencoded)),
        ("dropped_non_av_streams".into(), json!(dropped)),
        ("verification".into(), check),
    ];
    if reencoded {
        // that re-encode is H.264, which holds no alpha
        let source = alpha::of_source(false, meta, input);
        alpha::report(&Done::default(), source.as_ref(), &output, &mut extra);
    }
    if !notes.is_empty() {
        extra.push(("notes".into(), json!(notes)));
    }
    emit(&output, extra);
}

/// refuse_bad_cube(path): a .cube with no complete 3D LUT.
fn refuse_bad_cube(path: &str) {
    if ext_of(path).to_lowercase() != ".cube" {
        return;
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            let strerror = crate::os::strerror(&e);
            die(format!("--lut: cannot read {path}: {strerror}"));
        }
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let (mut size, mut rows, mut one_d) = (0u128, 0u128, false);
    for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() || words[0].starts_with('#') {
            continue;
        }
        if words[0] == "LUT_3D_SIZE"
            && words.len() > 1
            && words[1].chars().all(|c| c.is_ascii_digit())
        {
            size = words[1].parse().unwrap_or(u128::MAX);
        } else if words[0] == "LUT_1D_SIZE" {
            one_d = true;
        } else if words.len() >= 3
            && words[..3].concat().is_ascii()
            && words[..3].iter().all(|w| parse_py_float(w).is_some())
        {
            rows += 1;
        }
    }
    let needed = size.saturating_pow(3);
    if size < 2 || rows < needed {
        let what = if one_d && size < 2 {
            "it is a 1D LUT (LUT_1D_SIZE), and --lut applies a 3D one".to_string()
        } else if size < 2 {
            "it has no LUT_3D_SIZE line".to_string()
        } else {
            format!(
                "it has {rows} rows of three numbers, and a LUT_3D_SIZE {size} table has {needed}"
            )
        };
        die_with(
            "input",
            format!("--lut {path} is not a complete 3D .cube LUT: {what}"),
            DieOpts {
                hint: Some("a .cube file is plain text with a LUT_3D_SIZE line and size^3 rows of three numbers; export it again from the grading tool".into()),
                ..Default::default()
            },
        );
    }
}

/// A run of filters that take RGB between two matching conversions, or their matrices would differ.
/// `rgb_in`: the picture comes in as RGB, so the way in has no matrix.
fn rgb_stage(filters: &[String], out_fmt: &str, matrix: &str, rgb_in: bool) -> String {
    let way_in = match rgb_in {
        true => String::new(),
        false => format!("scale=in_color_matrix={matrix},"),
    };
    format!(
        "{way_in}format=gbrpf32le,{},scale=out_color_matrix={matrix},format={out_fmt}",
        filters.join(",")
    )
}

/// More checks for a result that may have some.
fn verified(extra: &mut Vec<(String, Value)>, steps: Value) {
    match extra.iter_mut().find(|(k, _)| k == "verification") {
        Some((_, Value::Array(all))) => all.extend(steps.as_array().cloned().unwrap_or_default()),
        _ => extra.push(("verification".into(), steps)),
    }
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    let modes = ["to_sdr", "lut", "retag", "strip_dovi", "correct"];
    crate::args::one_of(TOOL, &opts, &a, &modes, true);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let to_sdr = a.flag("to_sdr");
    let lut = a.str("lut");
    let retag_to = a.str("retag");
    let strip_dovi = a.flag("strip_dovi");
    let correct = a.flag("correct");
    refuse_unread(
        &a,
        &opts,
        &[
            ("tonemap", to_sdr, "with --to-sdr"),
            ("peak", to_sdr, "with --to-sdr"),
            ("desat", to_sdr, "with --to-sdr"),
            ("lut_strength", lut.is_some(), "with --lut FILE"),
        ],
    );
    let peak = a.float("peak").unwrap();
    let desat = a.float("desat").unwrap();
    if peak <= 0.0 {
        die(format!("--peak must be more than 0 nits, got {}", g(peak)));
    }
    if desat < 0.0 {
        die(format!("--desat must be 0 or more, got {}", g(desat)));
    }
    let input = a.input.clone();
    let output_arg = a.str("output").filter(|o| !o.is_empty());
    let ctx = Ctx {
        crf: a.int("crf").unwrap_or(18) as i64,
        preset: a.str("preset").unwrap(),
        audio_stream: a.int("audio_stream").unwrap(),
    };
    let legalize = a.str("legalize");
    let keep_alpha = a.flag("keep_alpha");
    let drop_alpha = a.flag("drop_alpha");
    let codec = st().codec.clone();

    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let v = meta["video"].clone();
    let has_audio = truthy(&meta["audio"]);
    let audio_streams = meta["audio_streams"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !audio_streams.is_empty()
        && !(0 <= ctx.audio_stream && ctx.audio_stream < audio_streams.len() as i128)
    {
        die(format!(
            "--audio-stream {}: input has {} audio stream(s), 0..{}",
            ctx.audio_stream,
            audio_streams.len(),
            audio_streams.len() as i64 - 1
        ));
    }
    if ctx.audio_stream != 0 && audio_streams.is_empty() {
        die("--audio-stream needs an input with audio streams");
    }
    if legalize.is_some() && (strip_dovi || retag_to.is_some()) {
        die(format!(
            "--legalize changes pixels, so it needs a mode that re-encodes (--to-sdr, --lut or --correct); {} is a stream copy",
            if strip_dovi {
                "--strip-dovi"
            } else {
                "--retag"
            }
        ));
    }
    if legalize.is_some() && !matches!(codec.as_deref(), None | Some("h264")) {
        die(format!(
            "--legalize clamps the 8-bit 4:2:0 picture the H.264 line encodes; --codec {} converts it again after the clamp (another depth or chroma format), which can move samples back out of range. Leave --codec unset, or run ffmpeg-skill check --levels on that encode",
            codec.as_deref().unwrap_or("")
        ));
    }
    if legalize.is_some() && keep_alpha {
        die_with(
            "input",
            "--legalize clamps the 8-bit 4:2:0 picture the H.264 line encodes; --keep-alpha grades at 4:4:4 and its --alpha-codec converts the picture again after the clamp (10-bit, RGB or yuva420p), which can move samples back out of range",
            DieOpts {
                hint: Some("legalize the opaque delivery (--drop-alpha, or no alpha flag), or run ffmpeg-skill check --levels on the alpha master".into()),
                ..Default::default()
            },
        );
    }
    if keep_alpha && !(correct || lut.is_some()) {
        die(
            "--keep-alpha applies to --correct and --lut (--retag and --strip-dovi copy the stream, alpha included)",
        );
    }
    if drop_alpha && !(correct || lut.is_some() || to_sdr) {
        die(
            "--drop-alpha applies to the re-encodes (--correct, --lut, --to-sdr); --retag and --strip-dovi copy the stream, alpha included",
        );
    }
    let line = alpha::line(&a, "--keep-alpha", output_arg.as_deref());
    let source_mode = a.str("source_alpha_mode");
    if source_mode.is_some() && line.is_none() {
        refuse(
            "input",
            "source_alpha_mode_needs_keep_alpha",
            "--source-alpha-mode applies with --keep-alpha: without it the alpha is not kept and there is no colour to divide it from",
            Some("add --keep-alpha".into()),
            json!({}),
        );
    }
    let multiplied = source_mode.as_deref() == Some("premultiplied");
    // multiplied in, multiplied out, unless --alpha-mode straight asks otherwise
    let alpha_mode = a
        .str("alpha_mode")
        .or_else(|| multiplied.then(|| "premultiplied".into()));
    let src_alpha = (correct || lut.is_some() || to_sdr)
        .then(|| alpha::of_source(keep_alpha, &meta, &input))
        .flatten();
    // a line with an alpha plane is graded at 4:4:4
    let out_fmt = if line.is_some() { "yuv444p" } else { "yuv420p" };
    let named = |suffix: &str| match line {
        Some(l) => default_output_ext(&input, suffix, l.default_ext()),
        None => default_output(&input, suffix),
    };

    if strip_dovi {
        let output = output_arg.unwrap_or_else(|| default_output(&input, "nodv"));
        if v["codec"] != "hevc" {
            die("--strip-dovi only applies to HEVC (Dolby Vision) streams");
        }
        if !truthy(&v["dolby_vision"]) {
            warn(
                "no Dolby Vision metadata detected; removing unregistered SEI anyway",
                "dovi_not_detected",
                vec![],
            );
        }
        let mut cmd = ffmpeg_base();
        cmd.extend(["-i".into(), input.clone(), "-map".into(), "0".into()]);
        cmd.extend(carried_stream_maps(Some(&input), &output, true, false));
        cmd.extend(
            [
                "-c",
                "copy",
                "-bsf:v",
                "filter_units=remove_types=62",
                "-tag:v",
                "hvc1",
            ]
            .map(String::from),
        );
        movflags(&mut cmd, &output);
        cmd.push(output.clone());
        run_ffmpeg(cmd, true);
        let r = probe(&output, Role::Output);
        info(&format!(
            "wrote {output} (dolby_vision={})",
            in_words(&crate::emit::result_video(&output, &r)["dolby_vision"])
        ));
        emit(&output, vec![]);
        return;
    }
    if let Some(target) = &retag_to {
        retag(&input, output_arg, target, &meta, has_audio, &ctx);
        return;
    }

    let dry = st().dry_run;
    let mut measurements: Option<Value> = None;
    let mut sdr_extra: Vec<(String, Value)> = vec![];
    let force = a.flag("force");
    let (mut vf, output, tag);
    if to_sdr {
        if !truthy(&v["bt2020_or_hdr"]) && !force {
            die(format!(
                "{input} is not tagged as HDR (transfer={}, primaries={}). Use --force to tone-map anyway.",
                in_words(&v["color_transfer"]),
                in_words(&v["color_primaries"])
            ));
        }
        let (sdr_path, sdr_note);
        if is_bt2020_sdr(&v) {
            vf = bt2020_sdr_to_bt709_chain(&v);
            sdr_path = "gamut";
            sdr_note = format!(
                "BT.2020 primaries on an SDR transfer ({}): converted the gamut to BT.709 without a tone map (--tonemap/--peak/--desat do not apply)",
                py_str(&v["color_transfer"])
            );
        } else {
            let tonemap = a.str("tonemap").unwrap();
            vf = hdr_to_sdr_chain(&v, &tonemap, peak, desat);
            sdr_path = "tonemap";
            let read_as = match v["hdr_format"].as_str().filter(|s| !s.is_empty()) {
                Some(h) => h.to_string(),
                None => format!(
                    "a non-HDR input read as transfer {}, primaries {} (--force)",
                    v["color_transfer"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("smpte2084 (untagged, taken as PQ)"),
                    v["color_primaries"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("bt2020 (untagged)")
                ),
            };
            sdr_note = format!("tone-mapped {read_as} to SDR BT.709 with {tonemap}");
        }
        info(&format!("note: {sdr_note}"));
        sdr_extra = vec![
            ("sdr_path".into(), json!(sdr_path)),
            ("notes".into(), json!([sdr_note])),
        ];
        output = output_arg.unwrap_or_else(|| default_output(&input, "sdr"));
        tag = "sdr";
    } else if correct {
        if truthy(&v["bt2020_or_hdr"]) && !force {
            die(format!(
                "{input} is HDR ({}); --correct works on SDR pixels and would tag PQ/HLG data as BT.709 without a tone map. Run --to-sdr first, or --force to grade the raw values anyway",
                py_str(&v["hdr_format"])
            ));
        }
        let fv = |k: &str| a.float(k).unwrap();
        let iv = |k: &str| a.int(k).unwrap();
        let identity = CORRECTION.iter().all(|(k, d, ..)| fv(k) == *d)
            && LEVELS.iter().all(|(k, d)| iv(k) == *d)
            && a.str("curves").is_none();
        vf = if legalize.is_some() && identity {
            String::new()
        } else {
            correction_chain(&fv, &iv, a.str("curves"), out_fmt, working_matrix(&meta))
        };
        output = output_arg.unwrap_or_else(|| named("correct"));
        tag = "correct";
        measurements = if dry {
            None
        } else {
            Some(json!({"input": analyze_levels(&input)}))
        };
    } else {
        let lut = lut.unwrap();
        if truthy(&v["bt2020_or_hdr"]) && !force {
            die(format!(
                "{input} is HDR ({}); a LUT made for SDR applied to PQ/HLG pixels gives a wrong picture tagged BT.709. Run --to-sdr first (or chain it), or --force if the LUT expects HDR input",
                py_str(&v["hdr_format"])
            ));
        }
        if !std::path::Path::new(&lut).exists() {
            die(format!("LUT {}: {lut}", absent_word(&lut)));
        }
        crate::bounds::refuse_input_outside(&lut);
        refuse_bad_cube(&lut);
        let strength = a.float("lut_strength").unwrap();
        if !(0.0..=1.0).contains(&strength) {
            die(format!("--lut-strength {} is outside 0..1", g(strength)));
        }
        let lut3d = format!("lut3d=file={}:interp=tetrahedral", escape_filter_path(&lut));
        let (to_rgb, to_yuv) = lut_legs(&meta, out_fmt);
        vf = if strength == 0.0 && alpha::rgb_to_bt709_line(&meta, None) {
            let palette = v["pix_fmt"] == "pal8";
            let first = if palette { "format=rgb24," } else { "" };
            format!("{first}{}", rgb_to_bt709_filter(out_fmt))
        } else if strength == 0.0 {
            format!("format={out_fmt}")
        } else if strength < 1.0 {
            format!(
                "{to_rgb},split[o][g];[g]{lut3d}[g2];[o][g2]blend=all_mode=normal:all_opacity={},{to_yuv}",
                g(strength)
            )
        } else {
            format!("{to_rgb},{lut3d},{to_yuv}")
        };
        output = output_arg.unwrap_or_else(|| named("lut"));
        tag = "lut";
    }

    if let Some(standard) = &legalize {
        let full =
            v["color_range"] == "pc" || v["pix_fmt"].as_str().unwrap_or("").starts_with("yuvj");
        let ((ylo, yhi), (clo, chi)) = legal_limits(standard, 8);
        vf = format!(
            "{}{}format=yuv420p,lutyuv=y='clip(val\\,{ylo}\\,{yhi})':u='clip(val\\,{clo}\\,{chi})':v='clip(val\\,{clo}\\,{chi})'",
            if vf.is_empty() {
                String::new()
            } else {
                format!("{vf},")
            },
            if full { "scale=out_range=tv," } else { "" }
        );
    }
    let mut cmd = ffmpeg_base();
    let sound = format!("0:a:{}?", ctx.audio_stream);
    if let Some(line) = line {
        // the grade works on the colour alone: the alpha is split off, kept as it is and put back
        let straight = match multiplied {
            true => alpha::unpremultiply_leg(&meta),
            false => String::new(),
        };
        let merge = match multiplied && line.name == "prores4444" {
            true => alpha::wide_merge_leg(line, &meta),
            false => "[ka_a]alphaextract[ka_m];[ka_g][ka_m]alphamerge".into(),
        };
        let graph = format!(
            "[0:v]split[ka_c][ka_a];[ka_c]{straight}{vf}{}[ka_g];{merge},{}[ka_v]",
            alpha::matrix_label(&meta),
            alpha::finish_chain(line, alpha_mode.as_deref(), &meta, multiplied)
        );
        cmd.extend(alpha::decoder_args(&meta, &input));
        cmd.extend(["-i".into(), input.clone(), "-filter_complex".into()]);
        cmd.push(cfr_at_input(&graph, &meta, None, "[0:v]", None));
        cmd.extend(["-map", "[ka_v]", "-map", &sound].map(String::from));
        cmd.extend(line.video_args());
        crate::gpu::note_alpha(line.name);
        cmd.extend(alpha::tag_args(&meta));
        cmd.extend(cfr_args(&meta, None));
        if has_audio {
            cmd.extend(line.audio_args());
        }
    } else {
        cmd.extend(["-i".into(), input.clone()]);
        cmd.extend(["-vf".into(), with_cfr(&vf, &meta, None)]);
        cmd.extend(["-map", "0:v:0", "-map", &sound].map(String::from));
        cmd.extend(video_args_for_source(
            ctx.crf,
            &ctx.preset,
            if to_sdr { &Value::Null } else { &meta },
        ));
        cmd.extend(cfr_args(&meta, None));
        if has_audio {
            cmd.extend(aac_args());
        }
    }
    let dropped = run_keeping_subtitles(cmd, &output);
    let r = probe(&output, Role::Output);
    let rv = crate::emit::result_video(&output, &r);
    info(&format!(
        "wrote {output} ({}, {}, {}/{}, {tag})",
        fmt_secs(r["duration"].as_f64()),
        size_said(rv),
        in_words(&rv["color_transfer"]),
        in_words(&rv["color_primaries"])
    ));
    let mut extra: Vec<(String, Value)> = vec![("dropped_non_av_streams".into(), json!(dropped))];
    extra.extend(sdr_extra);
    if let Some(mut m) = measurements {
        m["output"] = analyze_levels(&output);
        extra.push(("measurements".into(), m));
    }
    let done = Done {
        line,
        mode: alpha_mode.as_deref(),
        source_mode: source_mode.as_deref(),
        dropped: drop_alpha,
        ..Default::default()
    };
    alpha::report(&done, src_alpha.as_ref(), &output, &mut extra);
    if let Some(standard) = &legalize
        && !dry
    {
        let (doc, check) = legalize_report(standard, &output);
        extra.push(("legalize".into(), doc));
        verified(&mut extra, check);
    }
    emit(&output, extra);
}

/// working_matrix(): the matrix of the YUV that the grade of an RGB source writes on a line with an
/// alpha plane; None everywhere else. A line that stores RGB takes the grade's own YUV back by FFmpeg's
/// BT.601.
fn working_matrix(meta: &Value) -> Option<&'static str> {
    if alpha::rgb_to_bt709_line(meta, None) {
        return Some("bt709");
    }
    (alpha::rgb_line() && is_rgb(meta)).then_some("bt601")
}

/// lut_legs(): to RGB and back to YUV around a LUT, in the matrix the picture has there.
fn lut_legs(meta: &Value, out_fmt: &str) -> (String, String) {
    let own = working_matrix(meta).filter(|_| keeps_source_tags());
    let kept = match meta["video"]["color_space"].as_str() {
        _ if !keeps_source_tags() => "bt709",
        Some("smpte170m" | "bt470bg") => "bt601",
        Some("smpte240m") => "smpte240m",
        Some("fcc") => "fcc",
        _ => "bt709",
    };
    let matrix = own.unwrap_or(kept);
    // a picture that is RGB already has no matrix to name on the way in
    let to_rgb = match own {
        Some(_) => "format=gbrpf32le".to_string(),
        None => format!("scale=in_color_matrix={matrix},format=gbrpf32le"),
    };
    let to_yuv = format!("scale=out_color_matrix={matrix}:out_range=tv,format={out_fmt}");
    (to_rgb, to_yuv)
}

/// correction_chain(args, out_fmt, matrix, rgb_in): the always-present stages, then colorlevels
/// and curves when asked for. `own`: [`working_matrix`].
fn correction_chain(
    fv: &dyn Fn(&str) -> f64,
    iv: &dyn Fn(&str) -> i128,
    curves: Option<String>,
    out_fmt: &str,
    own: Option<&str>,
) -> String {
    let matrix = own.unwrap_or("bt601");
    let mut vals = std::collections::HashMap::new();
    for (k, _, lo, hi, unit) in CORRECTION {
        let x = fv(k);
        if !(lo <= x && x <= hi) {
            die(format!(
                "--{k} {} is outside {}..{} {unit} (the safe range this tool guarantees)",
                g(x),
                g(lo),
                g(hi)
            ));
        }
        vals.insert(k, x);
    }
    let mut lv = std::collections::HashMap::new();
    for (k, _) in LEVELS {
        let x = iv(k);
        if !(0..=255).contains(&x) {
            die(format!(
                "--{} {x} is outside 0..255 (8-bit units, scaled to colorlevels' own 0..1 range)",
                k.replace('_', "-")
            ));
        }
        lv.insert(k, x);
    }
    let (ib, iw, ob, ow) = (
        lv["levels_in_black"],
        lv["levels_in_white"],
        lv["levels_out_black"],
        lv["levels_out_white"],
    );
    if ib >= iw {
        die(format!(
            "--levels-in-black {ib} must be less than --levels-in-white {iw}"
        ));
    }
    if ob >= ow {
        die(format!(
            "--levels-out-black {ob} must be less than --levels-out-white {ow}"
        ));
    }
    let tint = vals["tint"];
    let (gm, rm, bm) = (-tint, tint / 2.0, tint / 2.0);
    let num = |v: f64| crate::decision::no_negative_zero(g(v), "0");
    let (l, gn) = (num(vals["lift"]), num(vals["gain"]));
    let mut rgb = vec![format!("exposure=exposure={}", num(vals["exposure"]))];
    if vals["temperature"] != 6500.0 {
        rgb.push(format!(
            "colortemperature=temperature={}",
            g(vals["temperature"])
        ));
    }
    rgb.push(format!(
        "colorbalance=rs={l}:gs={l}:bs={l}:rm={}:gm={}:bm={}:rh={gn}:gh={gn}:bh={gn}",
        num(rm),
        num(gm),
        num(bm)
    ));
    let mut terms = vec![
        rgb_stage(&rgb, out_fmt, matrix, own.is_some()),
        format!(
            "eq=contrast={}:saturation={}:gamma={}",
            g(vals["contrast"]),
            g(vals["saturation"]),
            g(vals["gamma"])
        ),
    ];
    let mut rgb2: Vec<String> = vec![];
    if (ib, iw, ob, ow) != (0, 255, 0, 255) {
        let (rimin, rimax) = (g(ib as f64 / 255.0), g(iw as f64 / 255.0));
        let (romin, romax) = (g(ob as f64 / 255.0), g(ow as f64 / 255.0));
        rgb2.push(format!(
            "colorlevels=rimin={rimin}:gimin={rimin}:bimin={rimin}:rimax={rimax}:gimax={rimax}:bimax={rimax}:romin={romin}:gomin={romin}:bomin={romin}:romax={romax}:gomax={romax}:bomax={romax}"
        ));
    }
    if let Some(c) = curves {
        rgb2.push(format!("curves=preset={c}"));
    }
    if !rgb2.is_empty() {
        terms.push(rgb_stage(&rgb2, out_fmt, matrix, false));
    }
    terms.join(",")
}

/// legalize_report(standard, output): the written file measured against `standard`.
fn legalize_report(standard: &str, output: &str) -> (Value, Value) {
    let Some(doc) = measure_signal_range(output, standard, 0.0, 8) else {
        return (
            json!({"standard": standard, "output": null}),
            json!([{"step": "legal_levels", "ok": false, "reason": "the written file did not decode for the measurement"}]),
        );
    };
    let worst = doc["worst_frame"].clone();
    let (wy, wc) = (
        worst["y_pct"].as_f64().unwrap_or(0.0),
        worst["chroma_pct"].as_f64().unwrap_or(0.0),
    );
    let ok = wy <= 1.0 && wc <= 1.0;
    let pct = doc["out_of_range_pct"].clone();
    let (py, pc) = (
        pct["y"].as_f64().unwrap_or(0.0),
        pct["chroma"].as_f64().unwrap_or(0.0),
    );
    if py != 0.0 || pc != 0.0 {
        warn(
            &format!(
                "--legalize {standard}: the encoded file still has {py:.4}% of luma and {pc:.4}% of chroma samples out of range (the encoder's error around clamped areas; worst frame {wy:.4}% / {wc:.4}%)"
            ),
            "legalize_residual",
            vec![],
        );
    }
    (
        json!({"standard": standard, "reference": doc["reference"], "legal": doc["legal"], "output": doc}),
        json!([{"step": "legal_levels", "ok": ok, "standard": standard, "out_of_range_pct": pct,
                "worst_frame": worst, "tolerance_pct": 1.0}]),
    )
}
