//! export: a port of ffmpeg-skill's export.py: a delivery preset (youtube, youtube4k, reels,
//! tiktok, shorts, linkedin, facebook, x, youtube-hdr, youtube-av1, h265, prores, dnxhr-*, gif,
//! copy) scales/pads or crops to the preset's frame, limits the length where the platform does,
//! tags BT.709 and encodes; the platform's loudness is measured after the write and met with
//! loudness.py (--normalize, the default), and the written file is held to the preset's codec,
//! frame, rate, length and streams. Subtitle and data streams are kept where the container takes
//! them; --max-mb encodes in two passes to a size, --repair remuxes a damaged file.
//! tests/compare.py runs both on the same inputs.

use crate::alpha::{self, Stats};
use crate::analysis::{
    display_size, input_length, measure_loudness, own_length, py_splitlines, refuse_still,
    run_analysis, square_pixels, square_pixels_note,
};
use crate::args::{
    Opt, Ty, Val, apply_common, choice, common, opt, parse_optional_input, refuse_unread,
};
use crate::color::{bt709_label_filter, validate_color};
use crate::decision::{
    Rate, bt709_matrix_args, bt709_matrix_filter, bt709_tag_args, cfr_args, default_output,
    default_output_ext, encoder_args, fmt_secs, frac_of_f64, hdr_rgb_matrix_args,
    hdr_rgb_matrix_filter, hdr_tag_args, limit_denominator, truthy,
};
use crate::emit::{emit, stream_inventory_step};
use crate::fitting::{
    Geometry, chain_with_rate, enlarge_args, measure_picture, pad_filters, warn_mostly_cropped,
};
use crate::os::path_join;
use crate::platforms::resolve;
use crate::probe::{Role, probe, size_said};
use crate::py::{g, py_str, repr, round_int};
use crate::runner::{
    AUDIO_MEDIA_EXT, Output, carried_stream_maps, child_args, fail_if_classified, ffmpeg_base,
    ffmpeg_encoders, file_identity, make_temp_dir, probed_maps, remove_temp_dir, require_tool,
    run_ffmpeg, run_quiet, run_tool, subtitle_codec_for,
};
use crate::state::{
    DieOpts, die, die_hint, die_with, info, note, parse_py_float, record_fallback, record_skip,
    refuse, st, warn,
};
use crate::{compact, round_to};
use serde_json::{Map, Value, json};

const TOOL: &str = "export";
const MIB: f64 = 1024.0 * 1024.0;
const SIZE_HEADROOM: f64 = 0.97;
const SIZE_MIN_VIDEO_KBPS: f64 = 100.0;
const SIZE_MAX_VIDEO_KBPS: f64 = 400_000.0;
const TP_TOLERANCE_DB: f64 = 0.1;
const SILENT_PEAK_DBFS: f64 = -50.0;
const UPLOAD_LIMITS_AS_OF: &str = "2026-10-30";
const REPAIR_INPUT_ARGS: [&str; 4] = [
    "-fflags",
    "+genpts+discardcorrupt",
    "-err_detect",
    "ignore_err",
];

/// PRESET_CHOICES: every preset and every alias that names one, sorted.
const PRESET_CHOICES: [&str; 33] = [
    "copy",
    "dnxhr-444",
    "dnxhr-hq",
    "dnxhr-hqx",
    "dnxhr-lb",
    "dnxhr-sq",
    "facebook",
    "fb",
    "gif",
    "h265",
    "hap-alpha",
    "ig",
    "instagram",
    "key-fill",
    "linkedin",
    "png-sequence",
    "prores",
    "prores4444",
    "prores4444xq",
    "qtrle",
    "reels",
    "shorts",
    "tiktok",
    "twitter",
    "vp9-alpha",
    "x",
    "youtube",
    "youtube-av1",
    "youtube-hdr",
    "youtube-shorts",
    "youtube4k",
    "yt",
    "yt-shorts",
];

/// One preset of PRESETS.
struct Preset {
    w: Option<i64>,
    h: Option<i64>,
    max: Option<f64>,
    ext: Option<&'static str>,
    video: Vec<String>,
    audio: Vec<String>,
    desc: &'static str,
    intermediate: bool,
    codec: Option<&'static str>,
    hdr_only: bool,
    alpha: bool,
    keyfill: bool,
    sequence: bool,
    expect: Option<Vec<(&'static str, &'static str)>>,
}

fn sv(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

const H264_HIGH: [&str; 10] = [
    "-c:v",
    "libx264",
    "-preset",
    "slow",
    "-crf",
    "18",
    "-profile:v",
    "high",
    "-pix_fmt",
    "yuv420p",
];
const AAC_192: [&str; 6] = ["-c:a", "aac", "-b:a", "192k", "-ar", "48000"];
const AAC_128: [&str; 6] = ["-c:a", "aac", "-b:a", "128k", "-ar", "48000"];

fn social(crf: &str) -> Vec<String> {
    sv(&[
        "-c:v",
        "libx264",
        "-preset",
        "medium",
        "-crf",
        crf,
        "-profile:v",
        "high",
        "-pix_fmt",
        "yuv420p",
        "-r",
        "30",
    ])
}

fn base(
    w: Option<i64>,
    h: Option<i64>,
    max: Option<f64>,
    ext: Option<&'static str>,
    video: Vec<String>,
    audio: Vec<String>,
    desc: &'static str,
) -> Preset {
    Preset {
        w,
        h,
        max,
        ext,
        video,
        audio,
        desc,
        intermediate: false,
        alpha: false,
        keyfill: false,
        sequence: false,
        codec: None,
        hdr_only: false,
        expect: None,
    }
}

/// The non-alpha presets, in PRESETS' order, and the alpha ones' names and descriptions (--list).
fn presets() -> Vec<(&'static str, Option<Preset>, &'static str)> {
    let mp4 = Some("mp4");
    let mov = Some("mov");
    let mut out: Vec<(&'static str, Option<Preset>, &'static str)> = vec![];
    let mut add = |name: &'static str, p: Preset| {
        let d = p.desc;
        out.push((name, Some(p), d));
    };
    add(
        "youtube",
        base(
            Some(1920),
            Some(1080),
            None,
            mp4,
            sv(&H264_HIGH),
            sv(&AAC_192),
            "1080p H.264, AAC 192k",
        ),
    );
    add(
        "youtube4k",
        base(
            Some(3840),
            Some(2160),
            None,
            mp4,
            sv(&H264_HIGH),
            sv(&AAC_192),
            "2160p H.264, AAC 192k",
        ),
    );
    add(
        "reels",
        base(
            Some(1080),
            Some(1920),
            Some(90.0),
            mp4,
            social("20"),
            sv(&AAC_128),
            "9:16 1080x1920, 30fps, max 90s (Instagram Reels)",
        ),
    );
    add(
        "x",
        base(
            Some(1280),
            Some(720),
            Some(140.0),
            mp4,
            social("22"),
            sv(&["-c:a", "aac", "-b:a", "128k", "-ar", "44100"]),
            "720p H.264, max 140s (Twitter/X)",
        ),
    );
    add(
        "prores",
        Preset {
            intermediate: true,
            expect: Some(vec![
                ("codec", "prores"),
                ("profile", "HQ"),
                ("pix_fmt", "yuv422p10le"),
            ]),
            ..base(
                None,
                None,
                None,
                mov,
                sv(&[
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    "3",
                    "-vendor",
                    "apl0",
                    "-pix_fmt",
                    "yuv422p10le",
                ]),
                sv(&["-c:a", "pcm_s16le"]),
                "ProRes 422 HQ master, PCM audio, source resolution",
            )
        },
    );
    for (name, pix, desc, profile) in [
        (
            "dnxhr-lb",
            "yuv422p",
            "DNxHR LB master (8-bit 4:2:2, low bandwidth), PCM audio, source resolution",
            "DNXHR LB",
        ),
        (
            "dnxhr-sq",
            "yuv422p",
            "DNxHR SQ master (8-bit 4:2:2, standard), PCM audio, source resolution",
            "DNXHR SQ",
        ),
        (
            "dnxhr-hq",
            "yuv422p",
            "DNxHR HQ master (8-bit 4:2:2, high quality), PCM audio, source resolution",
            "DNXHR HQ",
        ),
        (
            "dnxhr-hqx",
            "yuv422p10le",
            "DNxHR HQX master (10-bit 4:2:2), PCM audio, source resolution",
            "DNXHR HQX",
        ),
        (
            "dnxhr-444",
            "yuv444p10le",
            "DNxHR 444 master (10-bit 4:4:4), PCM audio, source resolution",
            "DNXHR 444",
        ),
    ] {
        let prof: &'static str = match name {
            "dnxhr-lb" => "dnxhr_lb",
            "dnxhr-sq" => "dnxhr_sq",
            "dnxhr-hq" => "dnxhr_hq",
            "dnxhr-hqx" => "dnxhr_hqx",
            _ => "dnxhr_444",
        };
        add(
            name,
            Preset {
                intermediate: true,
                expect: Some(vec![
                    ("codec", "dnxhd"),
                    ("profile", profile),
                    ("pix_fmt", pix),
                ]),
                ..base(
                    None,
                    None,
                    None,
                    mov,
                    sv(&["-c:v", "dnxhd", "-profile:v", prof, "-pix_fmt", pix]),
                    sv(&["-c:a", "pcm_s16le"]),
                    desc,
                )
            },
        );
    }
    let alpha = |video: &[&str],
                 audio: &[&str],
                 ext: &'static str,
                 expect: Vec<(&'static str, &'static str)>,
                 desc: &'static str| Preset {
        intermediate: true,
        alpha: true,
        expect: if expect.is_empty() {
            None
        } else {
            Some(expect)
        },
        ..base(None, None, None, Some(ext), sv(video), sv(audio), desc)
    };
    let pcm: &[&str] = &["-c:a", "pcm_s16le"];
    for (name, p) in [
        (
            "prores4444",
            alpha(
                &[
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    "4",
                    "-vendor",
                    "apl0",
                    "-pix_fmt",
                    "yuva444p10le",
                    "-alpha_bits",
                    "16",
                ],
                pcm,
                "mov",
                vec![("codec", "prores"), ("profile", "4444")],
                "ProRes 4444 with alpha (16-bit alpha), PCM audio, source resolution",
            ),
        ),
        (
            "prores4444xq",
            alpha(
                &[
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    "5",
                    "-vendor",
                    "apl0",
                    "-pix_fmt",
                    "yuva444p10le",
                    "-alpha_bits",
                    "16",
                ],
                pcm,
                "mov",
                vec![("codec", "prores"), ("profile", "XQ")],
                "ProRes 4444 XQ with alpha (16-bit alpha), PCM audio, source resolution",
            ),
        ),
        (
            "qtrle",
            alpha(
                &["-c:v", "qtrle", "-pix_fmt", "argb"],
                pcm,
                "mov",
                vec![("codec", "qtrle"), ("pix_fmt", "argb")],
                "QuickTime Animation (lossless RGB + alpha), PCM audio",
            ),
        ),
        (
            "vp9-alpha",
            alpha(
                &[
                    "-c:v",
                    "libvpx-vp9",
                    "-pix_fmt",
                    "yuva420p",
                    "-crf",
                    "20",
                    "-b:v",
                    "0",
                    "-row-mt",
                    "1",
                ],
                &["-c:a", "libopus", "-b:a", "128k"],
                "webm",
                vec![("codec", "vp9")],
                "WebM VP9 with alpha (CRF 20), Opus audio, source resolution",
            ),
        ),
        (
            "hap-alpha",
            alpha(
                &["-c:v", "hap", "-format", "hap_alpha"],
                pcm,
                "mov",
                vec![("codec", "hap")],
                "HAP Alpha (needs an ffmpeg built with snappy; size a multiple of 4), PCM audio",
            ),
        ),
    ] {
        let d = p.desc;
        out.push((name, Some(p), d));
    }
    let kf = "fill + key pair (<out> and <out stem>_key.mov), ProRes 422 HQ, frame for frame, for a switcher's keyer";
    out.push((
        "key-fill",
        Some(Preset {
            keyfill: true,
            ..alpha(
                &[
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    "3",
                    "-vendor",
                    "apl0",
                    "-pix_fmt",
                    "yuv422p10le",
                ],
                pcm,
                "mov",
                vec![],
                kf,
            )
        }),
        kf,
    ));
    let ps = "numbered PNG frames with alpha (RGBA, 16-bit for a deeper source) in a new folder, with manifest.json";
    out.push((
        "png-sequence",
        Some(Preset {
            sequence: true,
            ext: None,
            ..alpha(&["-c:v", "png"], &[], "png", vec![], ps)
        }),
        ps,
    ));
    let mut add = |name: &'static str, p: Preset| {
        let d = p.desc;
        out.push((name, Some(p), d));
    };
    add(
        "h265",
        base(
            None,
            None,
            None,
            mp4,
            sv(&[
                "-c:v", "libx265", "-preset", "medium", "-crf", "24", "-pix_fmt", "yuv420p",
                "-tag:v", "hvc1",
            ]),
            sv(&["-c:a", "aac", "-b:a", "160k"]),
            "HEVC CRF 24, hvc1 tag, source resolution",
        ),
    );
    add(
        "gif",
        base(
            Some(480),
            None,
            None,
            Some("gif"),
            vec![],
            vec![],
            "480px palette GIF, 12fps",
        ),
    );
    add(
        "copy",
        base(
            None,
            None,
            None,
            None,
            sv(&["-c:v", "copy"]),
            sv(&["-c:a", "copy"]),
            "stream copy, no re-encode (source codecs/container/colour tags unchanged)",
        ),
    );
    add(
        "tiktok",
        base(
            Some(1080),
            Some(1920),
            Some(600.0),
            mp4,
            social("20"),
            sv(&AAC_128),
            "9:16 1080x1920, 30fps, max 600s (TikTok)",
        ),
    );
    add(
        "shorts",
        base(
            Some(1080),
            Some(1920),
            Some(180.0),
            mp4,
            social("20"),
            sv(&AAC_128),
            "9:16 1080x1920, 30fps, max 180s (YouTube Shorts)",
        ),
    );
    add(
        "linkedin",
        base(
            Some(1080),
            Some(1080),
            Some(600.0),
            mp4,
            social("20"),
            sv(&AAC_128),
            "1:1 1080x1080, 30fps, max 600s (LinkedIn)",
        ),
    );
    add(
        "facebook",
        base(
            Some(1920),
            Some(1080),
            Some(14400.0),
            mp4,
            social("21"),
            sv(&AAC_128),
            "16:9 1920x1080, 30fps, max 14400s (Facebook feed)",
        ),
    );
    add(
        "youtube-hdr",
        Preset {
            codec: Some("hevc"),
            hdr_only: true,
            ..base(
                None,
                None,
                None,
                mp4,
                vec![],
                sv(&AAC_192),
                "HEVC Main10, source HDR10/HLG tags kept, AAC 192k (refuses an SDR source)",
            )
        },
    );
    add(
        "youtube-av1",
        Preset {
            codec: Some("av1"),
            ..base(
                Some(1920),
                Some(1080),
                None,
                mp4,
                vec![],
                sv(&AAC_192),
                "1080p AV1 (libsvtav1, libaom fallback), AAC 192k",
            )
        },
    );
    out
}

/// PLATFORM_OF: the check.py platform a preset is measured against.
fn platform_of(preset: &str) -> Option<&'static str> {
    Some(match preset {
        "facebook" => "facebook",
        "linkedin" => "linkedin",
        "reels" => "reels",
        "shorts" => "shorts",
        "tiktok" => "tiktok",
        "x" => "x",
        "youtube" | "youtube4k" | "youtube-hdr" | "youtube-av1" => "youtube",
        _ => return None,
    })
}

const PLATFORM_PRESETS: &str =
    "facebook, linkedin, reels, shorts, tiktok, x, youtube, youtube-av1, youtube-hdr, youtube4k";

/// check.SPECS[platform]: (lufs, lufs_tol, tp, fps_max).
fn spec(platform: &str) -> (f64, f64, f64, f64) {
    match platform {
        "x" | "linkedin" | "facebook" => (-14.0, 3.0, -1.0, 60.0),
        _ => (-14.0, 2.0, -1.0, 60.0),
    }
}

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        Opt {
            choices: Some(PRESET_CHOICES.to_vec()),
            ..opt(&["--preset"], "preset", Ty::Str, "", Val::None)
        },
        choice(&["--fit"], "fit", &["pad", "crop"], "pad"),
        opt(
            &["--pad-color"],
            "pad_color",
            Ty::Str,
            "",
            Val::Str("black".into()),
        ),
        choice(&["--pad-fill"], "pad_fill", &["color", "blur"], "color"),
        opt(
            &["--pad-blur"],
            "pad_blur",
            Ty::Int,
            "blur radius in pixels for --pad-fill blur, > 0 (default 20)",
            Val::Int(20),
        ),
        opt(&["--no-scale"], "no_scale", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--allow-long"],
            "allow_long",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--crf"], "crf", Ty::Int, "override CRF", Val::None),
        opt(&["--repair"], "repair", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--duration"],
            "duration",
            Ty::Seconds,
            "keep only the first S seconds, > 0 (a preset's own maximum still applies)",
            Val::None,
        ),
        opt(
            &["--max-mb"],
            "max_mb",
            Ty::Float,
            "the max size of the file: fit it under MB megabytes (MiB), a two-pass x264 encode at the video bitrate the running time leaves after the audio, measured afterwards (H.264 presets; not with --crf or --hw)",
            Val::None,
        ),
        opt(
            &["--gif-fps"],
            "gif_fps",
            Ty::Fps,
            "",
            Val::Rate(Rate {
                value: 12.0,
                text: "12".into(),
                exact: None,
            }),
        ),
        choice(
            &["--gif-dither"],
            "gif_dither",
            &["bayer", "sierra2_4a", "floyd_steinberg", "none"],
            "bayer",
        ),
        opt(&["--gif-colors"], "gif_colors", Ty::Int, "", Val::Int(256)),
        opt(
            &["--normalize"],
            "normalize",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--no-normalize"],
            "no_normalize",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        Opt {
            choices: Some(vec!["straight", "premultiplied"]),
            ..opt(&["--alpha-mode"], "alpha_mode", Ty::Str, "", Val::None)
        },
        opt(&["--list"], "list", Ty::Flag, "", Val::Bool(false)),
    ];
    o.extend(
        common(18)
            .into_iter()
            .filter(|x| x.dest != "codec" && x.dest != "quality"),
    );
    o
}

/// A document key set in place (Python's `extra[key] = value` on an ordered dict).
fn set(extra: &mut Vec<(String, Value)>, key: &str, value: Value) {
    match extra.iter_mut().find(|(k, _)| k == key) {
        Some((_, v)) => *v = value,
        None => extra.push((key.into(), value)),
    }
}

fn get<'a>(extra: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    extra.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// extra.setdefault("verification", []).append(step)
fn append_step(extra: &mut Vec<(String, Value)>, step: Value) {
    if get(extra, "verification").is_none() {
        extra.push(("verification".into(), json!([])));
    }
    if let Some((_, Value::Array(a))) = extra.iter_mut().find(|(k, _)| k == "verification") {
        a.push(step);
    }
}

fn loudness_step(ok: bool, platform: &str, sp: (f64, f64, f64, f64), m: (f64, f64)) -> Value {
    let delta = |x: f64, t: f64| {
        if x.is_finite() {
            json!(round_to(x - t, 2))
        } else {
            Value::Null
        }
    };
    json!({"step": "loudness", "ok": ok, "platform": platform, "property": "loudness",
        "expected": {"lufs": sp.0 as i64, "tp_max": sp.2},
        "measured": {"lufs": finite(m.0), "tp": finite(m.1)},
        "delta": {"lufs": delta(m.0, sp.0), "tp": delta(m.1, sp.2)},
        "tolerance": {"lufs": sp.1, "tp": TP_TOLERANCE_DB}, "provenance": "specification"})
}

#[allow(clippy::too_many_arguments)]
fn loudness_unmeasured(
    extra: &mut Vec<(String, Value)>,
    notes: &mut Vec<String>,
    platform: &str,
    sp: (f64, f64, f64, f64),
    normalized: bool,
    tp: Option<f64>,
) {
    let code = if tp.is_some() {
        "too_short"
    } else {
        "unreadable"
    };
    set(
        extra,
        "loudness",
        json!({"lufs": null, "tp": tp, "target_lufs": sp.0 as i64, "target_tp": sp.2, "ok": null,
            "normalized": normalized, "unmeasured": {"lufs": code}}),
    );
    let why = if tp.is_some() {
        "the audio is shorter than one 400 ms loudness block, so it has a true peak but no integrated loudness"
    } else {
        "ffmpeg's loudnorm output did not parse"
    };
    set(
        extra,
        "verification",
        json!([{"step": "loudness", "ok": null, "platform": platform, "measured": null, "unmeasured": why}]),
    );
    let msg = format!(
        "the written file's loudness could not be measured{} ({why}), so {platform}'s {} LUFS / {} dBTP was not verified; run ffmpeg-skill check on the file",
        if normalized {
            " after it was levelled"
        } else {
            ""
        },
        g(sp.0),
        g(sp.2)
    );
    notes.push(msg.clone());
    warn(
        &msg,
        "loudness_not_measured",
        vec![
            ("platform", json!(platform)),
            ("normalized", json!(normalized)),
        ],
    );
}

/// A level as the document holds it: null for silence, which has none.
fn finite(f: f64) -> Value {
    json!(f.is_finite().then_some(f))
}

/// export._data_streams(path): the data streams ({index, codec}), attachments and an MP4/MOV
/// chapter track left out.
fn data_streams(path: &str) -> Vec<Value> {
    let cmd = sv(&[
        &require_tool("ffprobe"),
        "-v",
        "error",
        "-select_streams",
        "d",
        "-show_entries",
        "stream=codec_name,codec_tag_string:chapter=id",
        "-of",
        "json",
        path,
    ]);
    let out = run_quiet(cmd);
    let text = if out.stdout.is_empty() {
        "{}"
    } else {
        out.stdout.as_str()
    };
    let doc: Value = serde_json::from_str(text).unwrap_or_else(|_| {
        die_with(
            "ffmpeg",
            format!("ffprobe's data-stream list for {path} did not parse"),
            DieOpts::default(),
        )
    });
    let streams = doc["streams"].as_array().cloned().unwrap_or_default();
    let chapter_track = doc["chapters"].as_array().is_some_and(|c| !c.is_empty());
    streams
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            !(chapter_track
                && s["codec_tag_string"].as_str().unwrap_or("").to_lowercase() == "text")
        })
        .map(|(n, s)| {
            let codec = if truthy(&s["codec_name"]) {
                s["codec_name"].clone()
            } else {
                s["codec_tag_string"].clone()
            };
            json!({"index": n, "codec": codec})
        })
        .collect()
}

/// export._run_keeping_non_av(cmd, output, sub_codecs, data): the stream types dropped.
fn run_keeping_non_av(
    cmd: &[String],
    output: &str,
    sub_codecs: &[&str],
    data: usize,
) -> Vec<&'static str> {
    let src = cmd
        .iter()
        .position(|a| a == "-i")
        .and_then(|i| cmd.get(i + 1))
        .cloned();
    let mut sub_args: Vec<String> = if sub_codecs.is_empty() {
        vec![]
    } else {
        sv(&["-map", "0:s"])
    };
    for (n, c) in sub_codecs.iter().enumerate() {
        sub_args.extend([format!("-c:s:{n}"), c.to_string()]);
    }
    if !sub_codecs.is_empty() {
        sub_args.extend(carried_stream_maps(src.as_deref(), output, false, true));
    }
    let mut data_args: Vec<String> = vec![];
    if data > 0 {
        data_args.extend(sv(&["-map", "0:d"]));
        data_args.extend(carried_stream_maps(src.as_deref(), output, true, false));
        data_args.extend(sv(&["-c:d", "copy"]));
    }
    let mut rungs: Vec<(Vec<String>, Vec<&'static str>)> = vec![];
    let mut both = sub_args.clone();
    both.extend(data_args.clone());
    rungs.push((both, vec![]));
    if !sub_codecs.is_empty() && data > 0 {
        rungs.push((sub_args.clone(), vec!["data"]));
    }
    let mut last: Vec<&'static str> = vec![];
    if !sub_codecs.is_empty() {
        last.push("subtitle");
    }
    if data > 0 {
        last.push("data");
    }
    rungs.push((vec![], last));
    for n in 0..rungs.len() {
        let mut c = cmd.to_vec();
        c.extend(rungs[n].0.iter().cloned());
        c.push(output.to_string());
        if n == rungs.len() - 1 {
            run_ffmpeg(c, true);
            return rungs[n].1.clone();
        }
        let attempt: Output = run_ffmpeg(c.clone(), false);
        if attempt.code == 0 {
            return rungs[n].1.clone();
        }
        fail_if_classified(&attempt, &c);
        let lines: Vec<String> = py_splitlines(&attempt.stderr)
            .iter()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let tail = lines[lines.len().saturating_sub(3)..].join(" | ");
        let chars: Vec<char> = tail.chars().collect();
        let error: String = chars[chars.len().saturating_sub(500)..].iter().collect();
        let going = rungs[n + 1].1.clone();
        let what: Vec<&str> = ["subtitle", "data"]
            .into_iter()
            .filter(|t| going.contains(t))
            .collect();
        let shown = if error.is_empty() {
            format!("ffmpeg exit {}", attempt.code)
        } else {
            error.clone()
        };
        record_fallback(
            &format!(
                "{} could not hold the source's {} stream(s) ({shown}); encoding again without them",
                crate::runner::basename(output),
                what.join(" and ")
            ),
            "non_av_streams_dropped",
            vec![
                ("output", json!(output)),
                ("returncode", json!(attempt.code)),
                ("error", json!(error)),
                ("dropped", json!(going)),
            ],
        );
    }
    vec![]
}

fn written_data_codec(n: usize, sources: &[Value], written: &[Value]) -> bool {
    let codec = &sources[n]["codec"];
    if !truthy(codec) {
        return false;
    }
    let rank = sources[..n].iter().filter(|s| &s["codec"] == codec).count();
    rank < written.iter().filter(|w| &w["codec"] == codec).count()
}

/// export._non_av_report(subs, sub_codecs, data, dropped, output, reason)
fn non_av_report(
    subs: &[Value],
    sub_codecs: &[&str],
    data: &[Value],
    dropped: &[&str],
    output: &str,
    reason: &str,
) -> Value {
    let dry = st().dry_run;
    let mut kept = vec![];
    let mut gone = vec![];
    let (mut written_subs, mut written_data) = (vec![], vec![]);
    if !dry && (!subs.is_empty() || !data.is_empty()) {
        written_subs = crate::probe::subtitles(&probe(output, Role::Output));
        written_data = data_streams(output);
    }
    for (kind, streams, written) in [
        ("subtitle", subs, &written_subs),
        ("data", data, &written_data),
    ] {
        for (n, s) in streams.iter().enumerate() {
            let mut row = Map::new();
            row.insert("type".into(), json!(kind));
            row.insert(
                "index".into(),
                if kind == "data" {
                    s.get("index").cloned().unwrap_or(json!(n))
                } else {
                    json!(n)
                },
            );
            row.insert(
                "codec".into(),
                s.get("codec").cloned().unwrap_or(Value::Null),
            );
            if kind == "subtitle" {
                row.insert(
                    "language".into(),
                    s.get("language").cloned().unwrap_or(Value::Null),
                );
            }
            if dry && !dropped.contains(&kind) {
                let planned = if kind == "subtitle" {
                    sub_codecs[n]
                } else {
                    "copy"
                };
                row.insert(
                    "output_codec".into(),
                    if planned == "copy" {
                        s.get("codec").cloned().unwrap_or(Value::Null)
                    } else {
                        json!(planned)
                    },
                );
                kept.push(Value::Object(row));
            } else if kind == "subtitle" && n < written.len() {
                row.insert(
                    "output_codec".into(),
                    written[n].get("codec").cloned().unwrap_or(Value::Null),
                );
                kept.push(Value::Object(row));
            } else if kind == "data" && written_data_codec(n, streams, written) {
                row.insert(
                    "output_codec".into(),
                    s.get("codec").cloned().unwrap_or(Value::Null),
                );
                kept.push(Value::Object(row));
            } else {
                row.insert(
                    "reason".into(),
                    json!(if dropped.contains(&kind) {
                        reason
                    } else {
                        "not_in_output"
                    }),
                );
                gone.push(Value::Object(row));
            }
        }
    }
    json!({"kept": kept, "dropped": gone})
}

fn timestamp_line(line: &str) -> bool {
    let low = line.to_lowercase();
    if low.contains("timestamp") {
        return true;
    }
    let chars: Vec<char> = low.chars().collect();
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    for w in ["dts", "pts"] {
        let wc: Vec<char> = w.chars().collect();
        for i in 0..chars.len().saturating_sub(2) {
            if chars[i..i + 3] == wc[..]
                && !word(if i == 0 { None } else { chars.get(i - 1) })
                && !word(chars.get(i + 3))
            {
                return true;
            }
        }
    }
    false
}

/// export.media_damage(path): timestamp warnings and other error lines of one full decode.
fn media_damage(path: &str) -> (i64, i64) {
    let cmd = sv(&[
        &require_tool("ffmpeg"),
        "-hide_banner",
        "-nostdin",
        "-v",
        "repeat+warning",
        "-i",
        path,
        "-map",
        "0:V:0?",
        "-map",
        "0:a:0?",
        "-f",
        "null",
        "-",
    ]);
    let out = run_analysis(cmd, false, true);
    let lines: Vec<&str> = py_splitlines(&out.stderr)
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let stamps = lines
        .iter()
        .filter(|l| timestamp_line(l) && !l.to_lowercase().contains("corrupt"))
        .count() as i64;
    (stamps, lines.len() as i64 - stamps)
}

/// Fraction(text) of an avg_frame_rate, 0 when it does not read.
fn text_fraction(s: &str) -> (i128, i128) {
    let t = s.trim();
    let (n, d) = match t.split_once('/') {
        Some((n, d)) => (n.trim().parse::<i128>(), d.trim().parse::<i128>()),
        None => (t.parse::<i128>(), Ok(1)),
    };
    match (n, d) {
        (Ok(n), Ok(d)) if d != 0 => {
            let gg = gcd(n, d).max(1);
            let (n, d) = (n / gg, d / gg);
            if d < 0 { (-n, -d) } else { (n, d) }
        }
        _ => (0, 1),
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// export._platform_rate_args(preset, meta)
fn platform_rate_args(preset: &str, meta: &Value) -> Vec<String> {
    let Some(platform) = platform_of(preset) else {
        return vec![];
    };
    let fps_max = spec(platform).3;
    let v = &meta["video"];
    let Some(src) = v["fps"].as_f64().filter(|f| *f != 0.0) else {
        return vec![];
    };
    if src <= fps_max + 0.01 {
        return vec![];
    }
    let mut exact = text_fraction(v["avg_frame_rate"].as_str().unwrap_or("0"));
    if exact.0 == 0 || (exact.0 as f64 / exact.1 as f64 - src).abs() > 0.01 {
        exact = limit_denominator(frac_of_f64(src), 1001);
    }
    let n = (exact.0 as f64 / exact.1 as f64 / (fps_max + 0.01)).ceil() as i128;
    let (rn, rd) = {
        let (a, b) = (exact.0, exact.1 * n);
        let gg = gcd(a, b).max(1);
        (a / gg, b / gg)
    };
    note(format!(
        "source is {} fps, above {platform}'s limit of {}: exported at {} fps, one source frame in {n}",
        g(src),
        g(fps_max),
        crate::fitting::g_prec(rn as f64 / rd as f64, 6)
    ));
    let text = if rd == 1 {
        rn.to_string()
    } else {
        format!("{rn}/{rd}")
    };
    sv(&["-fps_mode", "cfr", "-r", &text])
}

/// export.size_video_args(args, video, p, meta, has_audio)
#[allow(clippy::too_many_arguments)]
fn size_video_args(
    max_mb: f64,
    crf: Option<i128>,
    preset_name: &str,
    duration: Option<f64>,
    video: &[String],
    p: &Preset,
    meta: &Value,
    input: &str,
    has_audio: bool,
) -> Vec<String> {
    if crf.is_some() {
        die("--max-mb sets the bitrate from the size, --crf sets a quality: give one of them");
    }
    let enc = video
        .iter()
        .position(|a| a == "-c:v")
        .map(|i| video[i + 1].as_str());
    if enc != Some("libx264") || !video.iter().any(|a| a == "-crf") {
        die(format!(
            "--max-mb runs a two-pass x264 encode; --preset {preset_name} does not encode with x264{}",
            if st().gpu.on {
                " (--hw puts it on the GPU encoder, which takes no two-pass line here)"
            } else {
                ""
            }
        ));
    }
    if !max_mb.is_finite() || max_mb <= 0.0 {
        die(format!(
            "--max-mb must be a positive number of MiB, got {}",
            g(max_mb)
        ));
    }
    let mut dur = input_length(meta, input);
    dur = dur.min(duration.filter(|d| *d != 0.0).unwrap_or(dur));
    if dur <= 0.0 {
        die("--max-mb needs the source's duration, which it does not report");
    }
    let mut audio_kbps = 0.0;
    if has_audio && let Some(i) = p.audio.iter().position(|a| a == "-b:a") {
        audio_kbps = parse_py_float(p.audio[i + 1].trim_end_matches('k')).unwrap_or(0.0);
    }
    let video_kbps = max_mb * MIB * 8.0 * SIZE_HEADROOM / dur / 1000.0 - audio_kbps;
    if video_kbps > SIZE_MAX_VIDEO_KBPS {
        die_hint(
            format!(
                "--max-mb {} allows {:.0} Mb/s over {dur:.1}s, beyond any delivery bitrate; a limit that large constrains nothing",
                g(max_mb),
                video_kbps / 1000.0
            ),
            "drop --max-mb (the preset's quality setting applies)",
        );
    }
    if video_kbps < SIZE_MIN_VIDEO_KBPS {
        die_hint(
            format!(
                "--max-mb {} leaves {:.0} kb/s for the picture over {dur:.1}s (after {audio_kbps:.0} kb/s of audio); under {} kb/s it is not watchable",
                g(max_mb),
                video_kbps.max(0.0),
                SIZE_MIN_VIDEO_KBPS as i64
            ),
            "raise --max-mb, or cut the video shorter first",
        );
    }
    let mut out = video.to_vec();
    let i = out.iter().position(|a| a == "-crf").unwrap();
    out.splice(i..i + 2, ["-b:v".to_string(), format!("{video_kbps:.0}k")]);
    info(&format!(
        "--max-mb {}: {video_kbps:.0} kb/s video + {audio_kbps:.0} kb/s audio over {dur:.1}s, two-pass",
        g(max_mb)
    ));
    out
}

/// export._center_crop_geometry(sw, sh, w, h)
fn center_crop_geometry(sw: i64, sh: i64, w: i64, h: i64) -> (f64, Value) {
    let scaled_w = w.max((2 * h * sw + sh).div_euclid(2 * sh));
    let scaled_h = h.max((2 * w * sh + sw).div_euclid(2 * sw));
    let (mx, my) = (scaled_w - w, scaled_h - h);
    let (x, y) = (2 * mx.div_euclid(4), 2 * my.div_euclid(4));
    let r = |a: i64, b: i64, c: i64| round_int((a * b) as f64 / c as f64);
    (
        scaled_w as f64 / sw as f64,
        json!({"left": r(x, sw, scaled_w), "right": r(mx - x, sw, scaled_w),
            "top": r(y, sh, scaled_h), "bottom": r(my - y, sh, scaled_h)}),
    )
}

#[allow(clippy::too_many_arguments)]
fn verify_delivery(
    no_scale: bool,
    p: &Preset,
    source: &Value,
    output: &str,
    streams: &Map<String, Value>,
    encoder: Option<&str>,
    extra: &mut Vec<(String, Value)>,
) {
    if st().dry_run {
        return;
    }
    let written = probe(output, Role::Output);
    let video = &written["video"];
    if get(extra, "verification").is_none() {
        extra.push(("verification".into(), json!([])));
    }
    let mut codec: Option<String> = p.codec.map(String::from).or_else(|| {
        p.expect.as_ref().and_then(|e| {
            e.iter()
                .find(|(k, _)| *k == "codec")
                .map(|(_, v)| v.to_string())
        })
    });
    if codec.is_none() {
        codec = match encoder {
            Some("libx264") | Some("h264_videotoolbox") | Some("h264_nvenc") => Some("h264".into()),
            Some("libx265") | Some("hevc_videotoolbox") | Some("hevc_nvenc") => Some("hevc".into()),
            _ => None,
        };
    }
    if encoder == Some("copy") {
        codec = source["video"]["codec"].as_str().map(String::from);
    }
    let has_codec_step = get(extra, "verification")
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|s| s["step"] == "codec"));
    if let Some(c) = codec.filter(|c| !c.is_empty())
        && !has_codec_step
    {
        let measured = video["codec"].clone();
        append_step(
            extra,
            json!({"step": "codec", "property": "video_codec", "ok": measured == json!(c),
                "expected": c, "measured": measured, "provenance": "specification"}),
        );
    }
    if let (Some(w), Some(h)) = (p.w, p.h)
        && !no_scale
    {
        let measured = json!([video["width"], video["height"]]);
        append_step(
            extra,
            json!({"step": "frame_size", "property": "frame_size", "ok": measured == json!([w, h]),
                "expected": [w, h], "measured": measured, "provenance": "specification"}),
        );
    }
    if let Some(i) = p.video.iter().position(|a| a == "-r") {
        let expected: f64 = p.video[i + 1].parse().unwrap_or(0.0);
        let measured = video["fps"].as_f64();
        let tolerance = 0.005;
        append_step(
            extra,
            json!({"step": "frame_rate", "property": "fps",
                "ok": measured.is_some_and(|m| (m - expected).abs() <= tolerance),
                "expected": expected, "measured": measured, "tolerance": tolerance,
                "provenance": "specification"}),
        );
    }
    let inventory = stream_inventory_step(&written, streams);
    let hard = [
        "streams",
        "codec",
        "frame_size",
        "frame_rate",
        "duration",
        "file_size",
    ];
    let mut all: Vec<Value> = get(extra, "verification")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    all.push(inventory);
    let failed: Vec<String> = all
        .iter()
        .filter(|s| hard.contains(&s["step"].as_str().unwrap_or("")) && s["ok"] != true)
        .map(|s| s["step"].as_str().unwrap_or("").to_string())
        .collect();
    if !failed.is_empty() {
        let checked: Vec<Value> = all
            .into_iter()
            .map(|mut s| {
                if s["ok"] == false {
                    let a = if truthy(&s["attribution"]) {
                        s["attribution"].clone()
                    } else {
                        json!("unresolved")
                    };
                    s["attribution"] = a;
                }
                s
            })
            .collect();
        let mut details = extra.clone();
        set(&mut details, "verification", json!(checked));
        set(&mut details, "output", json!(output));
        set(&mut details, "probe", written.clone());
        set(&mut details, "verified", json!(false));
        set(&mut details, "dry_run", json!(false));
        set(
            &mut details,
            "output_identity",
            file_identity(output).unwrap_or(Value::Null),
        );
        die_with(
            "verification",
            format!(
                "export verification failed ({}); kept {output}",
                failed.join(", ")
            ),
            DieOpts {
                extra: details,
                ..Default::default()
            },
        );
    }
}

struct KeyFill<'a> {
    input: &'a str,
    p: &'a Preset,
    meta: &'a Value,
    output: &'a str,
    cmd: Vec<String>,
    vf: &'a [String],
    has_audio: bool,
    source_alpha: Option<&'a Stats>,
    notes: Vec<String>,
    subs: &'a [Value],
    data: &'a [Value],
    mode: &'a str,
    /// Only so much of it.
    seconds: Option<f64>,
}

/// runner._reserve(d, stem, ext, tag): `.<stem>.ffskill-<tag>-<pid><ext>` created exclusively.
fn reserve_tagged(path: &str, tag: &str) -> String {
    crate::files::reserve(path, Some(tag)).unwrap_or_else(|_| {
        let d = crate::runner::dirname(path);
        let dir = if d.is_empty() { ".".to_string() } else { d };
        refuse(
            "input",
            "output_dir_not_writable",
            format!("cannot create a temporary file in {}", repr(&dir)),
            None,
            json!({"output": path, "directory": dir}),
        )
    })
}

fn sha256_file(path: &str) -> String {
    crate::sha256::of_file(path).unwrap_or_else(|e| die(format!("could not read {path}: {e}")))
}

/// export._key_fill(): the fill and the key, one decode, both ProRes 422 HQ.
fn key_fill(k: &KeyFill) {
    let output = k.output;
    let ext = crate::runner::ext_of(&crate::runner::basename(output));
    let key = format!("{}_key.mov", &output[..output.len() - ext.len()]);
    crate::analysis::guard_sidecar(output, &[k.input], &[&key]);
    crate::analysis::guard_sidecar(&key, &[k.input], &[output]);
    if st().gpu.on {
        note(
            "--hw: --preset key-fill stays on prores_ks: one ffmpeg run writes the fill and the key as a pair, and VideoToolbox's ProRes encoder is not used for it",
        );
    }
    let mut fill_parts: Vec<String> = k.vf.to_vec();
    if k.mode == "premultiplied" {
        fill_parts.push("premultiply=inplace=1".into());
    }
    fill_parts.push("format=yuv422p10le".into());
    let mut key_parts: Vec<String> = k.vf.to_vec();
    key_parts.extend(sv(&[
        "alphaextract",
        "scale=in_range=pc:out_range=tv",
        "format=yuv422p10le",
    ]));
    let tc = k.meta["timecode"]["value"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(String::from);
    let tc_args: Vec<String> = tc
        .iter()
        .flat_map(|t| ["-timecode".to_string(), t.clone()])
        .collect();
    let conform = crate::decision::cfr_filter(k.meta, None);
    let mut cmd = k.cmd.clone();
    cmd.extend([
        "-filter_complex".into(),
        format!(
            "[0:V:0]{}{}split[f][k];[f]{}[fill];[k]{}[key]",
            k.seconds
                .map_or(String::new(), |d| format!("trim=end={d:.3},")),
            if conform.is_empty() {
                String::new()
            } else {
                format!("{conform},")
            },
            fill_parts.join(","),
            key_parts.join(",")
        ),
    ]);
    cmd.extend(sv(&["-map", "[fill]"]));
    if k.has_audio {
        cmd.extend(sv(&["-map", "0:a:0"]));
    }
    cmd.extend(k.p.video.iter().cloned());
    cmd.extend(tc_args.iter().cloned());
    cmd.extend(cfr_args(k.meta, None));
    let dry = st().dry_run;
    let (mut fill_tmp, mut key_tmp) = (None, None);
    if !dry {
        let f = reserve_tagged(output, "fill");
        let kt = reserve_tagged(&key, "key");
        st().temp_files.push(f.clone());
        st().temp_files.push(kt.clone());
        st().written.insert(crate::runner::realpath(&kt));
        fill_tmp = Some(f);
        key_tmp = Some(kt);
    }
    if k.has_audio {
        cmd.extend(k.p.audio.iter().cloned());
    } else {
        cmd.push("-an".into());
    }
    if let Some(d) = k.seconds {
        cmd.extend(["-t".into(), format!("{d:.3}")]);
    }
    cmd.push(fill_tmp.clone().unwrap_or_else(|| output.to_string()));
    cmd.extend(sv(&["-map", "[key]"]));
    cmd.extend(k.p.video.iter().cloned());
    cmd.extend(tc_args.iter().cloned());
    cmd.extend(cfr_args(k.meta, None));
    cmd.push("-an".into());
    cmd.push(key_tmp.clone().unwrap_or_else(|| key.clone()));
    let restore = |fill_tmp: &Option<String>, key_tmp: &Option<String>| {
        let mut s = st();
        for (tmp, fin) in [(fill_tmp, output), (key_tmp, key.as_str())] {
            if let Some(t) = tmp {
                for c in s.commands.iter_mut() {
                    *c = c.replace(t.as_str(), fin);
                }
            }
        }
    };
    let out = run_ffmpeg(cmd.clone(), false);
    if out.code != 0 {
        restore(&fill_tmp, &key_tmp);
        for t in [&fill_tmp, &key_tmp].into_iter().flatten() {
            let _ = std::fs::remove_file(t);
        }
        crate::runner::fail(&cmd, out.code, &out.stderr, None);
    }
    if let (Some(f), Some(kt)) = (&fill_tmp, &key_tmp) {
        // under both locks, and only while each is the file the output check decided about
        let _locks = (
            crate::runner::Lock::take(output),
            crate::runner::Lock::take(&key),
        );
        crate::bounds::refuse_changed_output(output, None);
        crate::bounds::refuse_changed_output(&key, None);
        for (from, to) in [(f, output), (kt, key.as_str())] {
            if let Err(e) = crate::files::put(from, to) {
                let _ = (std::fs::remove_file(f), std::fs::remove_file(kt));
                crate::files::not_placed(to, &e);
            }
        }
    }
    restore(&fill_tmp, &key_tmp);
    for p in [output, key.as_str()] {
        if std::path::Path::new(p).is_file() {
            crate::bounds::remember(p);
        }
    }
    let mut notes = k.notes.clone();
    let mut extra: Vec<(String, Value)> = vec![
        ("alpha_mode".into(), json!(k.mode)),
        ("key".into(), json!({"output": key})),
    ];
    let non_av = non_av_report(
        k.subs,
        &[],
        k.data,
        &["subtitle", "data"],
        output,
        "key_fill",
    );
    let n_dropped = non_av["dropped"].as_array().map_or(0, Vec::len);
    extra.push(("non_av_streams".into(), non_av));
    extra.push(("dropped_non_av_streams".into(), json!(n_dropped > 0)));
    if n_dropped > 0 {
        notes.push(format!(
            "a key/fill pair holds the picture and the sound only: the source's {n_dropped} subtitle/data stream(s) were not written; source_carry lists them"
        ));
    }
    if dry {
        if !notes.is_empty() {
            extra.push(("notes".into(), json!(notes)));
        }
        emit(output, extra);
        return;
    }
    let fill_m = probe(output, Role::Output);
    let key_m = probe(&key, Role::Output);
    let (fv, kv) = (&fill_m["video"], &key_m["video"]);
    let mut pair = Map::new();
    for f in ["width", "height", "nb_frames", "r_frame_rate"] {
        pair.insert(f.into(), json!([fv[f], kv[f]]));
    }
    pair.insert(
        "duration".into(),
        json!([
            round_to(own_length(fv).unwrap_or(0.0), 3),
            round_to(own_length(kv).unwrap_or(0.0), 3)
        ]),
    );
    let same = pair.values().all(|v| {
        let (a, b) = (&v[0], &v[1]);
        a == b && !a.is_null() && a.as_f64() != Some(0.0) && a != &json!(false)
    });
    let mut steps = vec![
        json!({"step": "key_fill_pair", "property": "frames_size_rate_length",
        "ok": same, "measured": pair}),
    ];
    let key_level = alpha::frame_means(&[], &key, "format=gray");
    let level = alpha::compare(key_level.as_ref(), k.source_alpha);
    steps.push(
        json!({"step": "key_level", "property": "key_mean_vs_source_alpha",
        "ok": level["ok"], "comparison": level,
        "expected": k.source_alpha.map(|s| round_to(s.mean, 2)),
        "measured": key_level.as_ref().map(|s| round_to(s.mean, 2)), "tolerance": alpha::TOLERANCE,
        "frames": {"expected": alpha::rounded(k.source_alpha), "measured": alpha::rounded(key_level.as_ref())},
        "provenance": "input_premeasurement"}),
    );
    set(
        &mut extra,
        "key",
        json!({"output": key, "identity": file_identity(&key), "sha256": sha256_file(&key),
            "timecode": tc}),
    );
    extra.push(("fill_sha256".into(), json!(sha256_file(output))));
    info(&format!(
        "wrote {output} (fill) and {key} (key), {}, {} frames each",
        size_said(fv),
        py_str(&fv["nb_frames"])
    ));
    let mut all: Vec<(String, Value)> = vec![
        ("verification".into(), json!(steps)),
        (
            "expect_streams".into(),
            json!({"video": 1, "audio": i64::from(k.has_audio)}),
        ),
    ];
    all.extend(extra);
    if !notes.is_empty() {
        all.push(("notes".into(), json!(notes)));
    }
    emit(output, all);
}

/// emit.json_text(v, indent=1): the manifest's text, non-ASCII as typed.
fn dump_indent1(v: &Value, level: usize, out: &mut String) {
    let pad = |n: usize| " ".repeat(n);
    match v {
        Value::Object(o) if !o.is_empty() => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "\n" });
                out.push_str(&pad(level + 1));
                out.push_str(&ascii_json(k));
                out.push_str(": ");
                dump_indent1(x, level + 1, out);
            }
            out.push('\n');
            out.push_str(&pad(level));
            out.push('}');
        }
        Value::Array(a) if !a.is_empty() => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "\n" });
                out.push_str(&pad(level + 1));
                dump_indent1(x, level + 1, out);
            }
            out.push('\n');
            out.push_str(&pad(level));
            out.push(']');
        }
        Value::String(s) => out.push_str(&ascii_json(s)),
        other => out.push_str(&compact(other)),
    }
}

fn ascii_json(s: &str) -> String {
    let mut o = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{8}' => o.push_str("\\b"),
            '\u{c}' => o.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    o.push_str(&format!("\\u{:04x}", u));
                }
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// export._png_sequence(): every frame as <stem>_000001.png ... in a new folder, with
/// manifest.json beside them.
#[allow(clippy::too_many_arguments)]
fn png_sequence(
    input: &str,
    meta: &Value,
    output: &str,
    cmd: Vec<String>,
    vf: &[String],
    source_alpha: Option<&Stats>,
    mut notes: Vec<String>,
    mode: &str,
) {
    use std::path::Path;
    let op = Path::new(output);
    let exists = op.symlink_metadata().is_ok();
    let empty_dir = op.is_dir()
        && !op
            .symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        && std::fs::read_dir(op)
            .map(|mut d| d.next().is_none())
            .unwrap_or(false);
    if exists && !empty_dir {
        refuse(
            "input",
            "output_exists",
            format!(
                "output {} exists and is not an empty folder: --preset png-sequence writes a new folder",
                repr(output)
            ),
            Some("name a folder that does not exist yet, or an empty one".into()),
            json!({"outputs": [{"path": output}]}),
        );
    }
    let abs = crate::runner::abspath(output);
    let parent = crate::runner::dirname(&abs);
    if !Path::new(&parent).is_dir() {
        refuse(
            "input",
            "output_dir_missing",
            format!(
                "output directory {} does not exist; create it first",
                repr(&parent)
            ),
            None,
            json!({"output": output}),
        );
    }
    if abs.contains('%') {
        refuse(
            "input",
            "output_extension_unsupported",
            format!(
                "output {}: a PNG sequence's folder path cannot hold a %",
                repr(output)
            ),
            None,
            json!({"output": output}),
        );
    }
    let v = &meta["video"];
    let pixf = v["pix_fmt"].as_str().unwrap_or("");
    let deep = pixf
        .strip_suffix("le")
        .or_else(|| pixf.strip_suffix("be"))
        .is_some_and(|b| {
            b.ends_with("64")
                || ["p9", "p10", "p11", "p12", "p13", "p14", "p15", "p16"]
                    .iter()
                    .any(|x| b.ends_with(x))
        });
    let pix = if deep { "rgba64be" } else { "rgba" };
    let stem: String = crate::py::path_stem(input)
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let conform = crate::decision::cfr_filter(meta, None);
    let mut parts: Vec<String> = vec![];
    if !conform.is_empty() {
        parts.push(conform);
    }
    parts.extend(vf.iter().cloned());
    if mode == "premultiplied" {
        parts.push("premultiply=inplace=1".into());
    }
    parts.push(format!("format={pix}"));
    let chain = parts.join(",");
    let tail = sv(&[
        "-map",
        "0:V:0",
        "-vf",
        &chain,
        "-c:v",
        "png",
        "-pix_fmt",
        pix,
        "-an",
        "-start_number",
        "1",
    ]);
    let pattern_name = format!("{stem}_%06d.png");
    if st().dry_run {
        let mut c = cmd.clone();
        c.extend(tail);
        c.push(crate::py::path_join(output, &pattern_name));
        // recorded as a run would write it: with the rewrites of the input names it applies
        let line = crate::py::cmdline(&crate::runner::guard_input_names(c));
        st().commands.push(line.clone());
        info(&format!("[dry-run] $ {line}"));
        crate::emit::emit_none(vec![
            ("outputs".into(), json!([output])),
            ("alpha_mode".into(), json!(mode)),
            (
                "sequence".into(),
                json!({"pix_fmt": pix, "pattern": pattern_name}),
            ),
        ]);
        return;
    }
    let prefix = format!(".{}.ffskill-", crate::runner::basename(&abs));
    let stage = crate::runner::make_dir_in(&parent, &prefix).unwrap_or_else(|e| {
        let why = crate::pyjson::os_error(&e, &parent);
        die_with(
            "output",
            format!("the folder of the output takes no new file: {why}"),
            DieOpts::default(),
        )
    });
    st().temp_dirs.push(stage.clone());
    st().written.insert(crate::runner::realpath(&stage));
    let restore = |stage: &str| {
        let mut s = st();
        for c in s.commands.iter_mut() {
            *c = c.replace(stage, output);
        }
    };
    let pattern = path_join(&stage, &pattern_name);
    let mut c = cmd.clone();
    c.extend(tail);
    c.push(pattern.clone());
    let out = run_ffmpeg(c.clone(), false);
    if out.code != 0 {
        restore(&stage);
        let _ = std::fs::remove_dir_all(&stage);
        crate::runner::fail(&c, out.code, &out.stderr, None);
    }
    let mut frames: Vec<String> = std::fs::read_dir(&stage)
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    let head = format!("{stem}_");
    frames.retain(|f| {
        f.strip_prefix(&head)
            .and_then(|r| r.strip_suffix(".png"))
            .is_some_and(|n| n.len() == 6 && n.chars().all(|c| c.is_ascii_digit()))
    });
    frames.sort();
    let conform = crate::decision::cfr_filter(meta, None);
    let fps = if let Some(rate) = conform.strip_prefix("fps=") {
        rate.to_string()
    } else if truthy(&v["r_frame_rate"]) {
        py_str(&v["r_frame_rate"])
    } else if truthy(&v["fps"]) {
        py_str(&v["fps"])
    } else {
        String::new()
    };
    let written_alpha = alpha::frame_means(
        &[
            "-f",
            "image2",
            "-pattern_type",
            "sequence",
            "-start_number",
            "1",
            "-framerate",
            if fps.is_empty() { "25" } else { &fps },
        ],
        &pattern,
        "format=rgba,alphaextract",
    );
    let cmp = alpha::compare(written_alpha.as_ref(), source_alpha);
    let steps = vec![
        json!({"step": "frames", "property": "frame_count",
            "ok": source_alpha.is_some_and(|s| frames.len() == s.per_frame.len()),
            "expected": source_alpha.map(|s| s.per_frame.len()), "measured": frames.len(),
            "provenance": "input_premeasurement"}),
        json!({"step": "alpha", "property": "alpha_mean", "ok": cmp["ok"], "comparison": cmp,
            "expected": source_alpha.map(|s| round_to(s.mean, 2)),
            "measured": written_alpha.as_ref().map(|s| round_to(s.mean, 2)),
            "tolerance": alpha::TOLERANCE, "provenance": "input_premeasurement"}),
    ];
    let files: Vec<Value> = frames
        .iter()
        .map(|f| json!({"name": f, "sha256": sha256_file(&path_join(&stage, f))}))
        .collect();
    let rate = if fps.is_empty() {
        Value::Null
    } else {
        json!(fps)
    };
    let manifest = json!({"frames": frames.len(), "rate": rate,
        "start_timecode": meta["timecode"]["value"], "pix_fmt": pix, "alpha_mode": mode,
        "width": v["width"], "height": v["height"], "files": files});
    let mut text = String::new();
    dump_indent1(&manifest, 0, &mut text);
    text.push('\n');
    crate::files::own_text(&path_join(&stage, "manifest.json"), text);
    if Path::new(output).is_dir() {
        let _ = std::fs::remove_dir(output);
    }
    if let Err(e) = crate::files::put(&stage, output) {
        crate::files::not_placed(output, &e);
    }
    restore(&stage);
    st().temp_dirs.retain(|d| d != &stage);
    let failed: Vec<&str> = steps
        .iter()
        .filter(|s| s["ok"] != true)
        .map(|s| s["step"].as_str().unwrap_or(""))
        .collect();
    if !failed.is_empty() {
        die_with(
            "verification",
            format!(
                "png-sequence verification failed ({}); kept {output}",
                failed.join(", ")
            ),
            DieOpts {
                extra: vec![
                    ("output".into(), json!(output)),
                    ("verification".into(), json!(steps)),
                ],
                ..Default::default()
            },
        );
    }
    info(&format!("wrote {output} ({} frames, {pix})", frames.len()));
    if truthy(&meta["audio"]) {
        notes.push(
            "a PNG sequence holds the picture only: the source's sound was not written".into(),
        );
    }
    let manifest_path = crate::py::path_join(output, "manifest.json");
    let mut extra: Vec<(String, Value)> = vec![
        ("outputs".into(), json!([output])),
        ("alpha_mode".into(), json!(mode)),
        (
            "sequence".into(),
            json!({"frames": manifest["frames"], "rate": manifest["rate"],
                "start_timecode": manifest["start_timecode"], "pix_fmt": pix,
                "width": manifest["width"], "height": manifest["height"]}),
        ),
        ("manifest".into(), json!(manifest_path)),
        ("verification".into(), json!(steps)),
    ];
    if !notes.is_empty() {
        extra.push(("notes".into(), json!(notes)));
    }
    crate::emit::emit_none_with(extra, std::slice::from_ref(&manifest_path));
}

pub fn main() {
    let opts = options();
    let mut a = parse_optional_input(TOOL, &opts);
    let one = ["normalize", "no_normalize"];
    crate::args::one_of(TOOL, &opts, &a, &one, false);
    apply_common(TOOL, &opts, &mut a);
    let mut preset_name = a.str("preset");
    let table = presets();
    if let Some(pn) = &preset_name
        && !table.iter().any(|(n, _, _)| n == pn)
    {
        preset_name = resolve(Some(pn));
    }
    if a.flag("list") {
        let rows: Vec<String> = table
            .iter()
            .map(|(name, _, desc)| format!("{name:10} {desc}"))
            .collect();
        if st().json {
            crate::emit::emit_none(vec![("notes".into(), json!(rows))]);
        } else {
            println!("{}", rows.join("\n"));
        }
        crate::state::leave();
    }
    let input = a.input.clone();
    let Some(preset_name) = preset_name.filter(|_| !input.is_empty()) else {
        die("input and --preset are required (or use --list)")
    };
    let pad_color = a.str("pad_color").unwrap();
    validate_color(&pad_color, "--pad-color");
    let (normalize_flag, no_normalize) = (a.flag("normalize"), a.flag("no_normalize"));
    let platform = platform_of(&preset_name);
    if (normalize_flag || no_normalize) && platform.is_none() {
        let flag = if normalize_flag {
            "--normalize"
        } else {
            "--no-normalize"
        };
        die_hint(
            format!(
                "{flag} applies to the platform presets ({PLATFORM_PRESETS}); --preset {preset_name} has no loudness spec to meet"
            ),
            format!("drop {flag}, or run ffmpeg-skill loudness with your own target"),
        );
    }
    let normalize = platform.is_some() && !no_normalize;
    let entry = table
        .into_iter()
        .find(|(n, _, _)| *n == preset_name)
        .unwrap();
    let fit = a.str("fit").unwrap();
    let pad_fill = a.str("pad_fill").unwrap();
    let pad_blur = a.int("pad_blur").unwrap_or(20) as i64;
    let no_scale = a.flag("no_scale");
    let crf = a.int("crf");
    let repair = a.flag("repair");
    let duration = a.float("duration");
    let max_mb = a.float("max_mb");
    let (pw, ph, pmax) = match &entry.1 {
        Some(p) => (p.w, p.h, p.max),
        None => (None, None, None),
    };
    let framed = pw.is_some() && ph.is_some() && !no_scale;
    let padded = framed && fit != "crop";
    let sized_by =
        format!("with a --preset that has a frame size ({preset_name} has none, or --no-scale)");
    let takes_crf = entry
        .1
        .as_ref()
        .is_some_and(|p| p.codec.is_some() || p.video.iter().any(|v| v == "-crf"));
    let crf_need = format!("with a preset whose encoder takes a CRF ({preset_name} has none)");
    let of_gif = preset_name == "gif";
    refuse_unread(
        &a,
        &opts,
        &[
            ("fit", framed, &sized_by),
            (
                "pad_color",
                padded,
                "with --fit pad and a preset frame size",
            ),
            ("pad_fill", padded, "with --fit pad and a preset frame size"),
            (
                "pad_blur",
                padded && pad_fill == "blur",
                "with --pad-fill blur and a preset frame size",
            ),
            ("crf", takes_crf, &crf_need),
            ("gif_fps", of_gif, "with --preset gif"),
            ("gif_dither", of_gif, "with --preset gif"),
            ("gif_colors", of_gif, "with --preset gif"),
        ],
    );
    let p = entry.1.unwrap();
    // the scale is the preset's encoder's: libvpx-vp9 and AV1 count 0..63, x264 and x265 0..51
    let vp9 = p.video.iter().any(|v| v == "libvpx-vp9");
    let crf_top = if p.codec == Some("av1") || vp9 {
        63
    } else {
        51
    };
    if let Some(c) = crf
        && !(0..=crf_top).contains(&c)
    {
        die(format!(
            "--crf must be between 0 and {crf_top} for --preset {preset_name}, got {c}"
        ));
    }
    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    refuse_still(
        &meta,
        &input,
        "a delivery is a clip with a length, and a still has none",
    );
    let mut notes: Vec<String> = vec![];
    let v = &meta["video"];
    let hdr = truthy(&v["bt2020_or_hdr"]);
    if p.hdr_only && !hdr {
        let transfer = if truthy(&v["color_transfer"]) {
            py_str(&v["color_transfer"])
        } else {
            "untagged".into()
        };
        die_hint(
            format!(
                "--preset {preset_name} delivers HDR and this source is SDR ({}, {transfer})",
                py_str(&v["codec"])
            ),
            "use --preset youtube for an SDR delivery; there is no way to invent HDR range from an SDR master",
        );
    }
    if hdr && !p.intermediate && preset_name != "copy" && preset_name != "youtube-hdr" {
        let kind = if truthy(&v["hdr"]) {
            "HDR"
        } else {
            "wide-gamut SDR, not HDR"
        };
        notes.push(format!(
            "source is {kind} ({}). This preset outputs SDR BT.709 tags without converting it; run ffmpeg-skill color --to-sdr first for correct colours.",
            py_str(&v["hdr_format"])
        ));
        warn(
            notes.last().unwrap(),
            "colour_not_converted",
            vec![
                ("preset", json!(preset_name)),
                ("hdr_format", v["hdr_format"].clone()),
            ],
        );
    }
    let has_audio = truthy(&meta["audio"]);
    let dry = st().dry_run;
    let alpha_mode = a.str("alpha_mode");
    let mut source_alpha: Option<Stats> = None;
    let mut dec_args: Vec<String> = vec![];
    if p.alpha {
        let encoder = p.video[p.video.iter().position(|x| x == "-c:v").unwrap() + 1].clone();
        let encoders = ffmpeg_encoders();
        if !encoders.is_empty() && !encoders.contains(&encoder) {
            die_with(
                "missing_tool",
                format!(
                    "--preset {preset_name} needs the {encoder} encoder and this ffmpeg build has none{}",
                    if encoder == "hap" {
                        " (HAP needs an ffmpeg built with snappy)"
                    } else {
                        ""
                    }
                ),
                DieOpts {
                    hint: Some("ffmpeg-skill doctor lists the encoders this build has".into()),
                    reason: Some("encoder_missing".into()),
                    details: Some(json!({"name": encoder})),
                    ..Default::default()
                },
            );
        }
        let (vw, vh) = (
            v["width"].as_i64().unwrap_or(0),
            v["height"].as_i64().unwrap_or(0),
        );
        if encoder == "hap" && (vw % 4 != 0 || vh % 4 != 0) {
            die_hint(
                format!(
                    "--preset hap-alpha needs a width and height that are multiples of 4 (HAP's texture blocks); this source is {}x{}",
                    py_str(&v["width"]),
                    py_str(&v["height"])
                ),
                "crop or pad it first (ffmpeg-skill fit --rect, ffmpeg-skill pad)",
            );
        }
        let pix = v["pix_fmt"].as_str().unwrap_or("");
        let has_alpha_plane = alpha::in_pixels(pix) || alpha::in_vp9(&input);
        dec_args = alpha::decoder_args(&meta, &input);
        if !dry {
            // of the frames that are written: only so long, and at the rate they are written at
            let mut before = duration
                .filter(|d| *d != 0.0)
                .map_or(String::new(), |d| format!("trim=end={d:.3},"));
            let conform = crate::decision::cfr_filter(&meta, None);
            if !conform.is_empty() {
                before += &format!("{conform},");
            }
            source_alpha = alpha::stats_after(&input, v["codec"].as_str(), &before);
        }
        if !has_alpha_plane && (dry || source_alpha.as_ref().is_none_or(|s| !s.seen_through())) {
            die(format!(
                "--preset {preset_name} keeps an alpha channel and this source has none ({}, fully opaque): use prores or dnxhr-* for an opaque master",
                py_str(&v["pix_fmt"])
            ));
        }
    } else if alpha_mode.is_some() {
        die(
            "--alpha-mode applies only to the alpha presets (prores4444, prores4444xq, qtrle, vp9-alpha, hap-alpha, png-sequence)",
        );
    }
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| {
            if p.sequence {
                let d = default_output_ext(&input, &preset_name, "png");
                return crate::py::path_with_suffix(&d, "");
            }
            let ext = p.ext.map(String::from).unwrap_or_else(|| {
                crate::runner::ext_of(&crate::runner::basename(&input))
                    .trim_start_matches('.')
                    .to_string()
            });
            if ext.is_empty() {
                default_output(&input, &preset_name)
            } else {
                default_output_ext(&input, &preset_name, &ext)
            }
        });
    let out_ext = crate::runner::ext_of(&crate::runner::basename(&output))
        .trim_start_matches('.')
        .to_lowercase();
    if (preset_name == "copy" || preset_name == "gif")
        && AUDIO_MEDIA_EXT.contains(&format!(".{out_ext}").as_str())
    {
        refuse(
            "input",
            "output_extension_audio_only",
            format!(
                "output {}: .{out_ext} holds sound only, and --preset {preset_name} writes a picture",
                repr(&output)
            ),
            Some(
                "name a video file for this preset, or extract the sound with ffmpeg-skill cut or ffmpeg-skill audio"
                    .into(),
            ),
            json!({"output": output, "extension": format!(".{out_ext}"),
                "encoders": if preset_name == "gif" { json!(["gif"]) } else { json!([]) }}),
        );
    }

    let mut vf: Vec<String> = vec![];
    let mut picture_filters: Vec<String> = vec![];
    let gif = preset_name == "gif";
    let gif_label = if gif { bt709_label_filter(&meta) } else { None };
    if let Some(w) = p.w
        && !no_scale
    {
        if let Some(h) = p.h {
            if fit == "crop" {
                warn_mostly_cropped(&meta["video"], w, h);
                picture_filters = vec![
                    format!("scale={w}:{h}:force_original_aspect_ratio=increase"),
                    format!("crop={w}:{h}"),
                ];
                vf.extend(picture_filters.iter().cloned());
            } else {
                vf.push(pad_filters(
                    w,
                    h,
                    &pad_fill,
                    &pad_color,
                    pad_blur,
                    0.0,
                    if gif { None } else { Some(&meta) },
                    false,
                ));
                if !dry {
                    picture_filters = vec![pad_filters(
                        w,
                        h,
                        &pad_fill,
                        &pad_color,
                        pad_blur,
                        0.0,
                        Some(&meta),
                        true,
                    )];
                }
            }
            vf.push("setsar=1".into());
        } else {
            vf.push(format!("scale={w}:-2"));
        }
        let sq = square_pixels(&meta["video"]);
        if !sq.is_empty() {
            vf.insert(0, sq);
            if let Some(n) = square_pixels_note(&meta["video"], "the input") {
                note(n);
            }
        }
    }
    if repair && preset_name != "copy" {
        die(
            "--repair is a remux: use it with --preset copy (a re-encoding preset already rebuilds every frame)",
        );
    }
    if max_mb.is_some() && gif {
        die(
            "--max-mb runs a two-pass x264 encode; --preset gif does not encode with x264 (shorten or shrink the GIF instead)",
        );
    }
    if max_mb.is_some() && p.sequence {
        die(
            "--max-mb runs a two-pass x264 encode; --preset png-sequence writes PNG frames, which have no size target",
        );
    }
    if max_mb.is_some() && p.keyfill {
        die(
            "--max-mb runs a two-pass x264 encode; --preset key-fill writes ProRes (a fill and a key), which has no size target",
        );
    }
    let mut cmd = ffmpeg_base();
    if repair {
        cmd.extend(sv(&REPAIR_INPUT_ARGS));
    }
    cmd.extend(dec_args.iter().cloned());
    if let Some(d) = duration.filter(|d| *d != 0.0 && (gif || p.sequence)) {
        cmd.extend(["-t".into(), format!("{d:.3}")]);
    }
    cmd.extend(["-i".into(), input.clone()]);
    let subs: Vec<Value> = crate::probe::subtitles(&meta);
    let data: Vec<Value> = if truthy(&meta["stream_counts"]["data"]) {
        data_streams(&input)
    } else {
        vec![]
    };
    let sub_codecs: Vec<&str> = subs
        .iter()
        .map(|s| subtitle_codec_for(s["codec"].as_str().unwrap_or(""), &out_ext))
        .collect();
    if !gif && !p.keyfill && !p.sequence {
        cmd.extend(probed_maps(&meta));
    }

    if gif {
        let mut parts: Vec<String> = gif_label.into_iter().collect();
        let rate = a.rate("gif_fps").unwrap().text;
        parts.push(format!("fps={rate}"));
        parts.extend(vf.iter().cloned());
        // one entry of the palette is the transparent one that unchanged pixels are written with;
        // palettegen refuses a palette of two unless both are colours
        let size = match a.int("gif_colors").unwrap_or(256) {
            256 => String::new(),
            2 => ":max_colors=2:reserve_transparent=0".into(),
            n => format!(":max_colors={n}"),
        };
        let dither = match a.str("gif_dither").as_deref() {
            None | Some("bayer") => "bayer:bayer_scale=5".to_string(),
            Some(d) => d.into(),
        };
        let fc = format!(
            "[0:V:0]{},split[a][b];[a]palettegen=stats_mode=diff{size}[p];[b][p]paletteuse=dither={dither}:diff_mode=rectangle",
            parts.join(",")
        );
        cmd.extend([
            "-filter_complex".into(),
            fc,
            "-loop".into(),
            "0".into(),
            output.clone(),
        ]);
        run_ffmpeg(cmd, true);
        info(&format!("wrote {output}"));
        let non_av = non_av_report(&subs, &[], &data, &["subtitle", "data"], &output, "gif");
        let n_dropped = non_av["dropped"].as_array().map_or(0, Vec::len);
        if n_dropped > 0 {
            notes.push(format!(
                "a GIF holds no subtitle or data stream: the source's {n_dropped} were not written"
            ));
        }
        let mut extra = vec![
            ("non_av_streams".to_string(), non_av),
            ("dropped_non_av_streams".to_string(), json!(n_dropped > 0)),
        ];
        if !notes.is_empty() {
            extra.push(("notes".into(), json!(notes)));
        }
        emit(&output, extra);
        return;
    }

    let mode = alpha_mode.clone().unwrap_or_else(|| "straight".into());
    if p.keyfill {
        key_fill(&KeyFill {
            input: &input,
            p: &p,
            meta: &meta,
            output: &output,
            cmd,
            vf: &vf,
            has_audio,
            source_alpha: source_alpha.as_ref(),
            notes,
            subs: &subs,
            data: &data,
            mode: &mode,
            seconds: duration.filter(|d| *d != 0.0),
        });
        return;
    }
    if p.sequence {
        png_sequence(
            &input,
            &meta,
            &output,
            cmd,
            &vf,
            source_alpha.as_ref(),
            notes,
            &mode,
        );
        return;
    }
    if p.alpha && alpha_mode.as_deref() == Some("premultiplied") {
        vf.push("premultiply=inplace=1".into());
    }
    if !vf.is_empty() {
        cmd.extend(["-vf".into(), vf.join(",")]);
    }
    let mut video = p.video.clone();
    if let Some(codec) = p.codec {
        let q = crf
            .map(|c| c as i64)
            .unwrap_or(if codec == "hevc" { 20 } else { 32 });
        video = encoder_args(
            codec,
            q,
            if st().fast { "veryfast" } else { "medium" },
            &meta,
        );
        let as_built = video.clone();
        crate::gpu::without_movflags(&mut video);
        crate::gpu::line_changed(&as_built, &video);
    }
    if let Some(c) = crf
        && p.codec.is_none() // else the encoder's own line took it, an HDR one's two more kept
        && let Some(i) = video.iter().position(|a| a == "-crf")
    {
        video[i + 1] = c.to_string();
    }
    if st().fast
        && p.codec.is_none()
        && let Some(i) = video.iter().position(|a| a == "-preset")
    {
        video[i + 1] = "veryfast".into();
    }
    let tag_bt709 = !p.intermediate && p.codec.is_none();
    let master = video.iter().any(|a| a == "prores_ks");
    if p.alpha && master && st().gpu.on {
        note(format!(
            "--hw: --preset {preset_name} stays on prores_ks: VideoToolbox's ProRes encoder writes 422 HQ, without the alpha this preset keeps"
        ));
    } else if p.codec.is_none() {
        video = crate::gpu::or_chip_for_preset(video, &meta, tag_bt709);
    }
    if let Some(mb) = max_mb {
        video = size_video_args(
            mb,
            crf,
            &preset_name,
            duration,
            &video,
            &p,
            &meta,
            &input,
            has_audio,
        );
    }
    cmd.extend(video.iter().cloned());
    cmd.extend(if no_scale {
        vec![]
    } else {
        enlarge_args(&meta, p.w, p.h)
    });
    let encoder_name = video
        .iter()
        .position(|a| a == "-c:v")
        .map(|i| video[i + 1].clone());
    if preset_name != "copy" {
        let mut rate_args: Vec<String> = vec![];
        if !video.iter().any(|a| a == "-r") {
            rate_args = platform_rate_args(&preset_name, &meta);
            if rate_args.is_empty() {
                rate_args = cfr_args(&meta, None);
            }
            cmd.extend(rate_args.iter().cloned());
        }
        let rate_f = if let Some(i) = video.iter().position(|a| a == "-r") {
            format!("fps={}", video[i + 1])
        } else if let Some(i) = rate_args.iter().position(|a| a == "-r") {
            format!("fps={}", rate_args[i + 1])
        } else {
            String::new()
        };
        if !rate_f.is_empty() {
            if let Some(i) = cmd.iter().position(|a| a == "-vf") {
                cmd[i + 1] = chain_with_rate(&cmd[i + 1], &rate_f);
            } else {
                cmd.extend(["-vf".into(), rate_f]);
            }
        }
        if tag_bt709
            && let Some(e) = &encoder_name
            && crate::gpu::family(e).is_none()
        {
            cmd.extend(bt709_tag_args(e));
        }
        if !p.intermediate && !(p.codec.is_some() && hdr) {
            cmd.extend(bt709_matrix_args(&meta));
        }
        let yuva = video
            .iter()
            .position(|a| a == "-pix_fmt")
            .is_some_and(|i| video[i + 1].starts_with("yuva"));
        let master = p.intermediate && hdr && (yuva || !p.alpha);
        if master {
            cmd.extend(hdr_tag_args(&meta["video"]));
        }
        if p.codec.is_some() || master {
            let mut m = hdr_rgb_matrix_args(&meta);
            if yuva && let Some(last) = m.last_mut() {
                *last = last.replace("format=yuv444p10le", "format=yuva444p10le");
            }
            cmd.extend(m);
        }
    }
    if out_ext == "mp4" {
        cmd.extend(sv(&["-movflags", "+faststart"]));
    }
    if repair {
        cmd.extend(sv(&["-avoid_negative_ts", "make_zero"]));
    }
    if has_audio {
        cmd.extend(p.audio.iter().cloned());
    } else {
        cmd.push("-an".into());
    }
    if let Some(d) = duration.filter(|d| *d != 0.0) {
        cmd.extend(["-t".into(), format!("{d:.3}")]);
    }
    let damage_before = if repair && !dry {
        Some(media_damage(&input))
    } else {
        None
    };
    let passdir = make_temp_dir("ffskill_2pass_");
    if max_mb.is_some() {
        let log = path_join(&passdir, "x264");
        let mut first = cmd.clone();
        first.extend(sv(&[
            "-pass",
            "1",
            "-passlogfile",
            &log,
            "-an",
            "-sn",
            "-dn",
            "-f",
            "null",
            "-",
        ]));
        run_ffmpeg(first, true);
        cmd.extend(sv(&["-pass", "2", "-passlogfile", &log]));
    }
    let dropped: Vec<&str> = if !subs.is_empty() || !data.is_empty() {
        run_keeping_non_av(&cmd, &output, &sub_codecs, data.len())
    } else {
        let mut c = cmd.clone();
        c.push(output.clone());
        run_ffmpeg(c, true);
        vec![]
    };
    remove_temp_dir(&passdir);
    let result = probe(&output, Role::Output);
    let rv = &result["video"];
    if truthy(rv) {
        info(&format!(
            "wrote {output} ({}, {}, {})",
            fmt_secs(result["duration"].as_f64()),
            size_said(rv),
            py_str(&rv["codec"])
        ));
    }
    let mut extra: Vec<(String, Value)> = vec![];
    let encoder = encoder_name.clone();
    if let Some(expect) = &p.expect
        && !dry
        && encoder.as_deref()
            == p.video
                .iter()
                .position(|a| a == "-c:v")
                .map(|i| p.video[i + 1].as_str())
    {
        let mut measured = Map::new();
        let mut want = Map::new();
        for (k, val) in expect {
            measured.insert(k.to_string(), rv[*k].clone());
            want.insert(k.to_string(), json!(val));
        }
        let ok = measured == want;
        append_step(
            &mut extra,
            json!({"step": "codec", "property": "codec_profile_pix_fmt", "ok": ok,
                "expected": want, "measured": measured, "provenance": "specification"}),
        );
    }
    if p.alpha {
        set(
            &mut extra,
            "alpha_mode",
            json!(alpha_mode.clone().unwrap_or_else(|| "straight".into())),
        );
        if !dry {
            let written_alpha = alpha::stats(&output, rv["codec"].as_str());
            let cmp = alpha::compare(written_alpha.as_ref(), source_alpha.as_ref());
            append_step(
                &mut extra,
                json!({"step": "alpha", "property": "alpha_mean", "ok": cmp["ok"], "comparison": cmp,
                    "expected": source_alpha.as_ref().map(|s| round_to(s.mean, 2)),
                    "measured": written_alpha.as_ref().map(|s| round_to(s.mean, 2)),
                    "tolerance": alpha::TOLERANCE,
                    "frames": {"expected": alpha::rounded(source_alpha.as_ref()), "measured": alpha::rounded(written_alpha.as_ref())},
                    "provenance": "input_premeasurement"}),
            );
        }
    }
    if let Some(platform) = platform
        && has_audio
        && !dry
    {
        let sp = spec(platform);
        let mut m = measure_loudness(&output);
        let written_audio = probe(&output, Role::Output)["audio"].clone();
        if let Some((lufs, tp)) = m
            && !lufs.is_finite()
            && tp.is_finite()
            && tp > SILENT_PEAK_DBFS
            && own_length(&written_audio).is_some_and(|l| 0.0 < l && l < 0.4)
        {
            loudness_unmeasured(&mut extra, &mut notes, platform, sp, false, Some(tp));
            m = None;
        } else if m.is_none() {
            loudness_unmeasured(&mut extra, &mut notes, platform, sp, false, None);
        }
        if let Some((lufs, tp)) = m {
            let ok = (lufs - sp.0).abs() <= sp.1 && tp <= sp.2 + TP_TOLERANCE_DB;
            set(
                &mut extra,
                "loudness",
                json!({"lufs": finite(lufs), "tp": finite(tp), "target_lufs": sp.0 as i64, "target_tp": sp.2, "ok": ok, "normalized": false}),
            );
            set(
                &mut extra,
                "verification",
                json!([loudness_step(ok, platform, sp, (lufs, tp))]),
            );
            if !lufs.is_finite() {
                if let Some((_, l)) = extra.iter_mut().find(|(k, _)| k == "loudness") {
                    l["silent"] = json!(true);
                }
                notes.push(format!(
                    "output audio is silent ({platform} expects {} LUFS); check the source's audio or give the export a real track (ffmpeg-skill audio --replace)",
                    g(sp.0)
                ));
                warn(
                    notes.last().unwrap(),
                    "output_audio_silent",
                    vec![("platform", json!(platform))],
                );
            } else if !ok && normalize {
                info(&format!(
                    "loudness {lufs:.1} LUFS / {tp:+.1} dBTP is outside {platform}'s spec; normalising to {} LUFS / {} dBTP",
                    g(sp.0),
                    g(sp.2)
                ));
                let parent = crate::py::path_parent(&output);
                let stem = crate::py::path_stem(&output);
                let suffix = crate::py::path_suffix(&output);
                let name = format!(".{stem}.normalize-{}{suffix}", std::process::id());
                let tmp = crate::py::path_with_name(&output, &name);
                let _ = parent;
                // whatever ends this run takes it along
                st().temp_files.push(tmp.clone());
                let mut targs: Vec<String> = vec![
                    output.clone(),
                    "-I".into(),
                    g(sp.0),
                    "--tp".into(),
                    g(sp.2),
                    "-o".into(),
                    tmp.clone(),
                    "--json".into(),
                ];
                if max_mb.is_some()
                    && let Some(i) = p.audio.iter().position(|a| a == "-b:a")
                {
                    targs.extend(["--audio-bitrate".into(), p.audio[i + 1].clone()]);
                }
                targs.extend(child_args());
                let (rc, stdout, stderr) = run_tool("loudness", &targs);
                let child: Value = serde_json::from_str(&stdout).unwrap_or(json!({}));
                let child = if child.is_object() { child } else { json!({}) };
                if let Some(cs) = child["commands"].as_array() {
                    let mut s = st();
                    for c in cs {
                        s.commands
                            .push(c.as_str().map(String::from).unwrap_or_else(|| compact(c)));
                    }
                }
                if rc != 0 || child["status"] != "completed" {
                    let err = child["error"].clone();
                    let _ = std::fs::remove_file(&tmp);
                    let tail: String = {
                        let t = stderr.trim();
                        let c: Vec<char> = t.chars().collect();
                        c[c.len().saturating_sub(300)..].iter().collect()
                    };
                    let why = if truthy(&err["message"]) {
                        py_str(&err["message"])
                    } else {
                        tail
                    }
                    .replace("; nothing was written", "");
                    let kept = if std::path::Path::new(&output).is_file() {
                        format!(
                            "{output} had already been written by this run and is kept, without the step that was stopped (pass --overwrite to make it again)"
                        )
                    } else {
                        "nothing was written".into()
                    };
                    let code = if rc != 0 {
                        let c = child["exit_code"]
                            .as_i64()
                            .filter(|c| *c != 0)
                            .unwrap_or(rc as i64);
                        if c < 0 { 128 - c } else { c }
                    } else {
                        1
                    };
                    let kind = if truthy(&err["kind"]) {
                        py_str(&err["kind"])
                    } else {
                        "ffmpeg".into()
                    };
                    die_with(
                        &kind,
                        format!("the sound could not be levelled: {why} ({kept})"),
                        DieOpts {
                            hint: err["hint"].as_str().map(String::from),
                            code: Some(code as i32),
                            extra: vec![("output".into(), json!(output))],
                            ..Default::default()
                        },
                    );
                }
                let lock = crate::runner::Lock::take(&output);
                crate::bounds::refuse_changed_output(&output, Some(&tmp));
                if let Err(e) = crate::files::put(&tmp, &output) {
                    let _ = std::fs::remove_file(&tmp);
                    die_with(
                        "output",
                        format!(
                            "the levelled file cannot take the place of {output}, which stays as it was: {}",
                            crate::os::strerror(&e)
                        ),
                        Default::default(),
                    );
                }
                st().temp_files.retain(|t| t != &tmp);
                drop(lock);
                m = measure_loudness(&output);
                let ok2;
                match m {
                    None => {
                        loudness_unmeasured(&mut extra, &mut notes, platform, sp, true, None);
                        ok2 = true;
                    }
                    Some((l2, t2)) => {
                        ok2 = (l2 - sp.0).abs() <= sp.1 && t2 <= sp.2 + TP_TOLERANCE_DB;
                        set(
                            &mut extra,
                            "loudness",
                            json!({"lufs": l2, "tp": t2, "target_lufs": sp.0 as i64, "target_tp": sp.2, "ok": ok2, "normalized": true}),
                        );
                        set(
                            &mut extra,
                            "verification",
                            json!([loudness_step(ok2, platform, sp, (l2, t2))]),
                        );
                    }
                }
                if !ok2 {
                    let (l2, t2) = m.unwrap();
                    let why = child["result"]["note"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("the encoder overshoots the ceiling")
                        .to_string();
                    notes.push(format!(
                        "loudness is still {l2:.1} LUFS / {t2:+.1} dBTP after ffmpeg-skill loudness (target {} LUFS / {} dBTP): {why}",
                        g(sp.0),
                        g(sp.2)
                    ));
                    warn(
                        notes.last().unwrap(),
                        "loudness_outside_spec",
                        vec![
                            ("platform", json!(platform)),
                            ("lufs", json!(l2)),
                            ("tp", json!(t2)),
                            ("normalized", json!(true)),
                        ],
                    );
                }
            } else if !ok {
                notes.push(format!(
                    "loudness {lufs:.1} LUFS / {tp:+.1} dBTP is outside {platform}'s {} LUFS / {} dBTP; run ffmpeg-skill loudness -I {} --tp {} on this file, or export with --normalize",
                    g(sp.0),
                    g(sp.2),
                    g(sp.0),
                    g(sp.2)
                ));
                warn(
                    notes.last().unwrap(),
                    "loudness_outside_spec",
                    vec![
                        ("platform", json!(platform)),
                        ("lufs", json!(lufs)),
                        ("tp", json!(tp)),
                        ("normalized", json!(false)),
                    ],
                );
            }
        }
        if let Some((l, t)) = m {
            let normalized = get(&extra, "loudness").is_some_and(|x| x["normalized"] == true);
            let correction = if normalized {
                "after correction"
            } else {
                "without export correction"
            };
            info(&format!(
                "loudness measured {correction}: {l:.1} LUFS / {t:+.1} dBTP (target {} LUFS / {} dBTP)",
                g(sp.0),
                g(sp.2)
            ));
        }
    } else if let Some(platform) = platform
        && !has_audio
        && !dry
    {
        record_skip(
            &format!(
                "no loudness check against {platform}'s spec: the source has no audio, so the export has none"
            ),
            "loudness_no_audio",
            vec![("platform", json!(platform))],
        );
    } else if let Some(platform) = platform
        && has_audio
        && normalize
    {
        let sp = spec(platform);
        notes.push(format!(
            "[dry-run] ffmpeg-skill loudness -I {} --tp {} would run on the written file if it misses {platform}'s spec",
            g(sp.0),
            g(sp.2)
        ));
    }
    if let Some(m) = pmax {
        let long = match dry {
            true => meta["duration"].as_f64().map(|d| match duration {
                Some(asked) if asked != 0.0 => d.min(asked),
                _ => d,
            }),
            false => probe(&output, Role::Output)["duration"].as_f64(),
        };
        if !dry && long.is_none_or(|l| l <= m) {
            let mut step = json!({"step": "duration", "property": "duration", "ok": long.is_some(),
                "expected": {"max": m}});
            match long {
                Some(l) => {
                    step["measured"] = json!(round_to(l, 3));
                    step["delta"] = json!(round_to(l - m, 3));
                    step["tolerance"] = json!(0.0);
                    step["provenance"] = json!("specification");
                }
                None => {
                    step["reason"] = json!("not_measured: the written file reports no duration");
                }
            }
            append_step(&mut extra, step);
        }
        // the end of a video is the caller's to give up, and the platform's number changes: said, not cut
        if let Some(long) = long.filter(|l| *l > m) {
            let (long, over) = (round_to(long, 3), round_to(long - m, 3));
            notes.push(format!(
                "{} is {} s over the {} s {preset_name} takes (this tool's table as of {UPLOAD_LIMITS_AS_OF}; platforms change it): choose what to keep with ffmpeg-skill cut, or keep the first {} s with --duration {}",
                if dry { "the video" } else { "the file" },
                g(over),
                g(m),
                g(m),
                g(m)
            ));
            warn(
                notes.last().unwrap(),
                "length_over_limit",
                vec![
                    ("platform", json!(preset_name)),
                    ("duration", json!(long)),
                    ("limit", json!(m)),
                    ("over", json!(over)),
                ],
            );
        }
    }
    if let Some((before_ts, before_err)) = damage_before {
        let (after_ts, after_err) = media_damage(&output);
        extra.push((
            "repair".into(),
            json!({"before": {"timestamp_warnings": before_ts, "decode_errors": before_err},
                "after": {"timestamp_warnings": after_ts, "decode_errors": after_err}}),
        ));
        append_step(
            &mut extra,
            json!({"step": "repair", "property": "timestamp_warnings", "ok": after_ts <= before_ts,
                "expected": {"max": before_ts}, "measured": after_ts, "provenance": "input_premeasurement"}),
        );
        if after_err != 0 {
            notes.push(format!(
                "--repair: {after_err} decode error(s) remain: a remux drops corrupt packets and rewrites timestamps but cannot rebuild a damaged frame; a re-encoding preset decodes past them"
            ));
            warn(
                notes.last().unwrap(),
                "repair_incomplete",
                vec![
                    ("timestamp_warnings", json!(after_ts)),
                    ("decode_errors", json!(after_err)),
                ],
            );
        }
    }
    if let Some(mb) = max_mb
        && !dry
    {
        let limit = (mb * MIB) as i64;
        let size = std::fs::metadata(&output)
            .map(|m| m.len() as i64)
            .unwrap_or(0);
        append_step(
            &mut extra,
            json!({"step": "file_size", "property": "size_bytes", "ok": size <= limit,
                "expected": {"max": limit}, "measured": size, "delta": size - limit, "tolerance": 0,
                "provenance": "user_specified"}),
        );
        if size > limit {
            notes.push(format!(
                "--max-mb {}: the file is {:.2} MiB, over the limit; the encoder overshot its target bitrate on this content: export again with a lower --max-mb",
                g(mb),
                size as f64 / MIB
            ));
            warn(
                notes.last().unwrap(),
                "size_over_limit",
                vec![("size", json!(size)), ("limit", json!(limit))],
            );
        }
    }
    let non_av = non_av_report(&subs, &sub_codecs, &data, &dropped, &output, "write_failed");
    let gone = non_av["dropped"].as_array().cloned().unwrap_or_default();
    if !gone.is_empty() {
        let mut why: Vec<String> = gone
            .iter()
            .map(|d| format!("{}: {}", py_str(&d["type"]), py_str(&d["reason"])))
            .collect();
        why.sort();
        why.dedup();
        notes.push(format!(
            "{} subtitle/data stream(s) of the source are not in {} ({}); source_carry lists them",
            gone.len(),
            crate::runner::basename(&output),
            why.join(", ")
        ));
    }
    extra.push(("non_av_streams".into(), non_av));
    extra.push(("dropped_non_av_streams".into(), json!(!gone.is_empty())));
    if !picture_filters.is_empty() && !dry {
        let (sw, sh) = display_size(&meta["video"]);
        let (mut scale, mut cropped) = (None, None);
        if fit == "crop" && sw != 0 && sh != 0 {
            let (s, c) = center_crop_geometry(sw, sh, p.w.unwrap(), p.h.unwrap());
            scale = Some(s);
            cropped = Some(c);
        }
        let written_video = probe(&output, Role::Output)["video"].clone();
        let matrix = if p.codec.is_some() {
            hdr_rgb_matrix_filter(&meta)
        } else {
            None
        };
        let matrix = matrix.or_else(|| bt709_matrix_filter(&meta));
        let pic = measure_picture(
            &Geometry {
                filters: picture_filters.clone(),
                crop_scale: scale,
                cropped,
            },
            &meta,
            sw,
            sh,
            &written_video,
            true,
            matrix.as_deref(),
        );
        extra.push(("picture".into(), pic));
    }
    if !notes.is_empty() {
        set(&mut extra, "notes", json!(notes));
    }
    let mut streams = Map::new();
    streams.insert("video".into(), json!(1));
    streams.insert("audio".into(), json!(i64::from(has_audio)));
    verify_delivery(
        no_scale,
        &p,
        &meta,
        &output,
        &streams,
        encoder.as_deref(),
        &mut extra,
    );
    extra.push(("expect_streams".into(), Value::Object(streams)));
    extra.push(("stream_reference".into(), json!([meta])));
    emit(&output, extra);
}
