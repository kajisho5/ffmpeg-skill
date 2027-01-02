//! check: a port of ffmpeg-skill's check.py. The delivery rows (duration, aspect, resolution,
//! fps, vfr, video codec, pixel format, colour, file size, audio, sample rate, loudness and true
//! peak, a silent track, podcast channels and chapters, subtitles) against one platform's spec from
//! the shared table, judgement rows WARN without a named --platform, upload limits as guidance,
//! --content (contentcheck.rs), --compare with --expect-changed, --expect-audio-changed,
//! --expect-removed, --change-grid and --change-floor (changecheck.rs), --expect-identity, the PASS/WARN/FAIL table without --json and the result or failure document
//! with it. tests/compare.py runs both on the same inputs.
//!
//! --levels counts the luma and chroma outside a broadcaster's legal range (levels.rs).

use crate::analysis::{display_size, dry_run_input_pending, measure_loudness, own_length};
use crate::args::{Opt, Ty, Val, apply_common, common_plain, opt, parse};
use crate::changecheck::{self, Asked};
use crate::checkrows::{Rows, SHOWN};
use crate::contentcheck;
use crate::decision::truthy;
use crate::emit::emit_none;
use crate::levels::{component_depth, measure_signal_range};
use crate::probe::{Role, probe};
use crate::py::{g, py_str, repr};
use crate::round_to;
use crate::runner::file_identity;
use crate::state::{DieOpts, die, die_with, parse_py_int, st};
use serde_json::{Value, json};

const TOOL: &str = "check";
const SILENT_PEAK_DBFS: f64 = -50.0;
const TP_TOLERANCE_DB: f64 = 0.1;
const UPLOAD_LIMITS_AS_OF: &str = "2026-10-30";

const PLATFORM_CHOICES: [&str; 17] = [
    "broadcast",
    "custom",
    "facebook",
    "fb",
    "ig",
    "instagram",
    "linkedin",
    "podcast",
    "reels",
    "shorts",
    "tiktok",
    "twitter",
    "x",
    "youtube",
    "youtube-shorts",
    "yt",
    "yt-shorts",
];

/// What a place asks of a file. None: it asks nothing about that.
#[derive(Default)]
struct Spec {
    max_duration: Option<f64>,
    aspects: Option<Vec<String>>,
    min_side: Option<i64>,
    fps_max: Option<f64>,
    codecs: Option<&'static [&'static str]>,
    max_bytes: Option<i64>,
    lufs: Option<f64>,
    lufs_tol: f64,
    tp: Option<f64>,
    sdr_only: bool,
    preset: Option<&'static str>,
}

/// The loudness of a target the caller gives without a place, either side of it.
const LUFS_TOLERANCE: f64 = 2.0;

/// The table: length, shapes, the short side, frame rate, codecs, size in GiB, loudness and how far off
/// it may be, whether HDR is refused, the export preset.
fn spec_of(place: Option<&str>) -> Spec {
    type Row = (
        f64,
        &'static str,
        i64,
        &'static [&'static str],
        f64,
        f64,
        bool,
    );
    const H264: &[&str] = &["h264"];
    const BOTH: &[&str] = &["h264", "hevc"];
    let (length, aspects, side, codecs, gib, tolerance, sdr_only): Row = match place {
        Some("tiktok") => (600.0, "9:16 1:1", 1080, BOTH, 4.0, 2.0, true),
        Some("reels") => (90.0, "9:16 4:5 1:1", 1080, BOTH, 4.0, 2.0, true),
        Some("shorts") => (180.0, "9:16 1:1", 1080, BOTH, 256.0, 2.0, false),
        Some("youtube") => (
            43200.0,
            "16:9 9:16 1:1 4:3",
            720,
            &["h264", "hevc", "prores", "av1", "vp9"],
            256.0,
            2.0,
            false,
        ),
        Some("x") => (140.0, "16:9 1:1 9:16", 720, H264, 0.5, 3.0, true),
        Some("linkedin") => (600.0, "16:9 1:1 9:16 4:5", 720, H264, 5.0, 3.0, true),
        Some("facebook") => (14400.0, "16:9 1:1 9:16 4:5", 720, BOTH, 4.0, 3.0, true),
        Some("podcast") => {
            return Spec {
                lufs: Some(-16.0),
                lufs_tol: 1.0,
                tp: Some(-1.0),
                ..Spec::default()
            };
        }
        Some("broadcast") => {
            return Spec {
                aspects: Some(vec!["16:9".into()]),
                min_side: Some(1080),
                fps_max: Some(60.0),
                codecs: Some(&["prores", "dnxhd", "h264", "hevc", "mpeg2video"]),
                lufs: Some(-23.0),
                lufs_tol: 1.0,
                tp: Some(-1.0),
                preset: Some("prores"),
                ..Spec::default()
            };
        }
        _ => {
            return Spec {
                lufs_tol: LUFS_TOLERANCE,
                ..Spec::default()
            };
        }
    };
    let of = PLATFORM_CHOICES.iter().find(|p| Some(**p) == place);
    Spec {
        max_duration: Some(length),
        aspects: Some(aspects.split(' ').map(String::from).collect()),
        min_side: Some(side),
        fps_max: Some(60.0),
        codecs: Some(codecs),
        max_bytes: Some((gib * 1024.0 * 1024.0 * 1024.0) as i64),
        lufs: Some(-14.0),
        lufs_tol: tolerance,
        tp: Some(-1.0),
        sdr_only,
        preset: of.copied(),
    }
}

fn resolve(name: &str) -> String {
    let key = name.trim().to_lowercase();
    match key.as_str() {
        "youtube-shorts" | "yt-shorts" => "shorts".into(),
        "yt" => "youtube".into(),
        "instagram" | "ig" => "reels".into(),
        "twitter" => "x".into(),
        "fb" => "facebook".into(),
        _ => key,
    }
}

fn upload_limit_note(platform: &str) -> String {
    format!(
        "the limit is this tool's table for {platform} as of {UPLOAD_LIMITS_AS_OF}; platforms change upload limits, so whoever uploads checks the current one"
    )
}

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        Opt {
            choices: Some(PLATFORM_CHOICES.to_vec()),
            ..opt(&["--platform"], "platform", Ty::Str, "", Val::None)
        },
        opt(
            &["--max-duration"],
            "max_duration",
            Ty::Seconds,
            "the caller's own maximum length in seconds: over it FAILs when a --platform is named, WARNs with none (the platform table's limit is guidance, WARN)",
            Val::None,
        ),
        opt(
            &["--aspect"],
            "aspect",
            Ty::Str,
            "override allowed aspect (e.g. 9:16 or 16:9,1:1)",
            Val::None,
        ),
        opt(
            &["--lufs"],
            "lufs",
            Ty::Float,
            "override loudness target, in LUFS (-14 for most platforms)",
            Val::None,
        ),
        opt(
            &["--tp"],
            "tp",
            Ty::Float,
            "override true-peak ceiling, in dBTP (-1 for most platforms)",
            Val::None,
        ),
        opt(
            &["--max-mb"],
            "max_mb",
            Ty::Float,
            "the caller's own maximum file size in MB: over it FAILs (the platform table's limit is guidance, WARN)",
            Val::None,
        ),
        opt(
            &["--no-loudness"],
            "no_loudness",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--content"], "content", Ty::Flag, "", Val::Bool(false)),
        Opt {
            choices: Some(vec!["bt709", "ebu-r103"]),
            ..opt(&["--levels"], "levels", Ty::Str, "", Val::None)
        },
        opt(
            &["--levels-window"],
            "levels_window",
            Ty::Seconds,
            "--levels: report the shares for every window of this many seconds too (default 10; 0 = the whole clip only)",
            Val::Float(10.0),
        ),
        opt(
            &["--levels-tolerance"],
            "levels_tolerance",
            Ty::Float,
            "--levels: the legal levels row FAILs when one frame has more than this percentage of its luma or of its chroma samples out of range (default %(default)g; 0 = any sample)",
            Val::Float(1.0),
        ),
        opt(&["--compare"], "compare", Ty::Str, "", Val::None),
        opt(
            &["--expect-changed"],
            "expect_changed",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--expect-audio-changed"],
            "expect_audio_changed",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--expect-removed"],
            "expect_removed",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--change-grid"],
            "change_grid",
            Ty::Int,
            "--expect-changed: the frame in N tiles across and N*9/16 down, 32, 64, 96 (default 32; 64 needs 1920 px across, 96 needs 2880): a finer grid finds a smaller change",
            Val::None,
        ),
        opt(
            &["--change-floor"],
            "change_floor",
            Ty::Int,
            "--expect-changed: a tile counts as changed when its largest channel difference is above N of 255 (default per --change-grid: 32: 24, 64: 32, 96: 48)",
            Val::None,
        ),
        opt(
            &["--expect-identity"],
            "expect_identity",
            Ty::Str,
            "",
            Val::None,
        ),
    ];
    o.extend(common_plain());
    o
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

fn aspect_name(w: i64, h: i64) -> String {
    let d = gcd(w, h).max(1);
    let (n, m) = if h < 0 {
        (-w / d, -h / d)
    } else {
        (w / d, h / d)
    };
    match known_aspect(n as f64 / m as f64) {
        Some(name) => name.into(),
        None => format!("{n}:{m}"),
    }
}

/// The name of a shape that has one.
fn known_aspect(f: f64) -> Option<&'static str> {
    [
        ("16:9", 16, 9),
        ("9:16", 9, 16),
        ("1:1", 1, 1),
        ("4:5", 4, 5),
        ("4:3", 4, 3),
        ("21:9", 7, 3),
    ]
    .into_iter()
    .find(|(_, w, h)| (f - f64::from(*w) / f64::from(*h)).abs() < 0.02)
    .map(|(name, ..)| name)
}

/// `16:9`, `1920:1080` or `1.91:1`: the two sides.
fn ratio(text: &str) -> Option<(f64, f64)> {
    let (w, h) = text.trim().split_once(':')?;
    let side = |t: &str| t.trim().parse::<f64>().ok();
    let good = |v: &f64| v.is_finite() && *v > 0.0;
    Some((side(w).filter(good)?, side(h).filter(good)?))
}

/// Whether a file of these sides, which [`aspect_name`] calls `has`, is what was asked for, however it is written.
fn same_aspect(asked: &str, has: &str, sides: (i64, i64)) -> bool {
    let Some((w, h)) = ratio(asked) else {
        return asked == has;
    };
    let asked = w / h;
    // two shapes of one name are the same, and any others that are as near as that
    known_aspect(asked).is_some_and(|name| name == has)
        || (asked - sides.0 as f64 / sides.1 as f64).abs() < 0.02
}

const YUV_PREFIXES: [&str; 12] = [
    "yuv", "yuvj", "nv", "p01", "p21", "p41", "y21", "uyvy", "yuyv", "ayuv", "vuya", "xv",
];

/// levels_row(): the share of luma and chroma outside the standard's legal range, in every picture.
fn levels_row(
    input: &str,
    v: &Value,
    (standard, window, tolerance): (&str, f64, f64),
    notes: &mut Vec<String>,
    row: &mut Rows,
) -> Option<Value> {
    if !truthy(v) {
        return None;
    }
    let expect = format!(
        "every frame <= {}% of luma and of chroma samples outside {standard}",
        g(tolerance)
    );
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    if !YUV_PREFIXES.iter().any(|p| pix.starts_with(p)) {
        row.add(
            "legal levels",
            "WARN",
            json!(format!(
                "not measured: {} is not a Y'CbCr picture",
                if pix.is_empty() { "unknown" } else { pix }
            )),
            &expect,
            "legal levels are measured on the Y'CbCr file a broadcaster receives: check the encoded delivery, not an RGB master",
            "an RGB or grey picture has no luma and chroma codes to count",
        );
        return None;
    }
    let depth = component_depth(pix);
    let Some(doc) = measure_signal_range(input, standard, window, depth) else {
        row.add(
            "legal levels",
            "WARN",
            json!("could not measure"),
            &expect,
            "re-run ffmpeg-skill check --levels, or ffmpeg-skill look the picture",
            "the decode failed or stopped part-way, so the signal range of the whole file is unknown",
        );
        return None;
    };
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let (share, worst) = (&doc["out_of_range_pct"], &doc["worst_frame"]);
    let over = f(&worst["y_pct"]) > tolerance || f(&worst["chroma_pct"]) > tolerance;
    let at = worst["time"].as_f64();
    let at = at.map_or(String::new(), |t| format!(" at {t:.2}s"));
    let span = |p: &str| format!("{}-{}", py_str(&doc["min"][p]), py_str(&doc["max"][p]));
    let value = format!(
        "luma {:.3}%, chroma {:.3}% out of range (worst frame{at}: luma {:.3}%, chroma {:.3}%); Y {}, U {}, V {}",
        f(&share["y"]),
        f(&share["chroma"]),
        f(&worst["y_pct"]),
        f(&worst["chroma_pct"]),
        span("y"),
        span("u"),
        span("v")
    );
    if v["color_range"] == "pc" || pix.starts_with("yuvj") {
        notes.push("--levels: the picture is tagged full range (0-255 codes by design), so it was counted against the limited-range limits a broadcast file uses; convert it to limited range before judging the row".into());
    }
    let fix = format!(
        "ffmpeg-skill color {input} --legalize {standard} (clamps after the 4:2:0 conversion and measures the result), or pull the highlights and shadows in with a soft clip in the grade and check again"
    );
    row.add(
        "legal levels",
        if over { "FAIL" } else { "PASS" },
        value,
        &expect,
        &fix,
        "a broadcaster's QC rejects or clips a picture whose levels leave the legal range",
    );
    let worst = f(&worst["y_pct"]).max(f(&worst["chroma_pct"]));
    row.measured(worst, json!({"max": tolerance}), "% of a frame's samples");
    Some(doc)
}

const REMUX: &str = "remux the file (ffmpeg-skill export --preset copy) so the container states its length, then check again";

/// How long the file is, how it is shaped, and the picture's other facts.
fn picture_rows(r: &mut Rows, spec: &Spec, place: Option<&str>, meta: &Value) {
    let length = meta["duration"].as_f64();
    let expected = spec.max_duration.map(|m| format!("<= {}s", g(m)));
    match (length, spec.max_duration) {
        (None, limit) => r.add(
            "duration",
            if limit.is_some() { "FAIL" } else { "WARN" },
            "could not measure",
            expected.as_deref().unwrap_or("a length the file states"),
            REMUX,
            "the file does not state its length, so whether it is within the limit is unknown",
        ),
        (Some(d), Some(m)) => r.add(
            "duration",
            if d <= m { "PASS" } else { "FAIL" },
            format!("{d:.2}s"),
            &format!("<= {}s", g(m)),
            "choose what to keep with ffmpeg-skill cut, or explicitly retime with ffmpeg-skill fit --duration N --method speed",
            "",
        ),
        (Some(d), None) => r.show("duration", format!("{d:.2}s")),
    }
    let limit = spec.max_duration.map(|m| json!({"max": m}));
    r.measured(json!(length), json!(limit), "s");

    let v = &meta["video"];
    if !truthy(v) {
        if !matches!(place, None | Some("podcast")) {
            r.add("video", "FAIL", "none", "video stream", "", "");
        }
        return;
    }
    let whole = |k: &str| v[k].as_i64().unwrap_or(0);
    let (mut w, mut h) = (whole("width"), whole("height"));
    let turned = v["rotation"].as_f64().map(f64::abs);
    if turned.is_some_and(|t| t == 90.0 || t == 270.0) {
        (w, h) = (h, w);
    }
    let shown = display_size(v);
    let sides = match shown {
        (a, b) if a != 0 && b != 0 => (a, b),
        _ => (w, h),
    };
    let aspect = aspect_name(sides.0, sides.1);
    let allowed = spec.aspects.as_ref().filter(|x| !x.is_empty());
    match allowed {
        Some(list) => r.add(
            "aspect",
            if list.iter().any(|x| same_aspect(x, &aspect, sides)) { "PASS" } else { "FAIL" },
            aspect.clone(),
            &list.join("/"),
            &format!("ffmpeg-skill fit --aspect {} --fit pad (keeps everything, adds bars) or crop (fills the frame, loses the edges: check the subject with ffmpeg-skill look)", list[0]),
            "",
        ),
        None => r.show("aspect", aspect.clone()),
    }
    let limit = allowed.map(|list| json!({"one_of": list}));
    r.measured(aspect, json!(limit), "");

    let size = match shown == (w, h) {
        true => format!("{w}x{h}"),
        false => format!("{w}x{h} ({}x{} as displayed)", shown.0, shown.1),
    };
    let short = w.min(h);
    match spec.min_side {
        Some(least) => r.add(
            "resolution",
            if short >= least { "PASS" } else { "WARN" },
            size,
            &format!("short side >= {least}"),
            "upscaling will not add detail; re-export from the master",
            "",
        ),
        None => r.show("resolution", size),
    }
    let limit = spec.min_side.map(|m| json!({"min": m}));
    r.measured(short, json!(limit), "px on the short side");

    let fps = v["fps"].as_f64().filter(|f| *f != 0.0);
    match (fps, spec.fps_max) {
        (None, Some(m)) => r.add(
            "fps",
            "WARN",
            "could not measure",
            &format!("<= {}", g(m)),
            "re-encode at a fixed rate (ffmpeg-skill fit --fps N)",
            "the stream states no frame rate, so whether it is within the limit is unknown",
        ),
        (Some(f), Some(m)) => r.add(
            "fps",
            if f <= m + 0.01 { "PASS" } else { "FAIL" },
            g(f),
            &format!("<= {}", g(m)),
            "ffmpeg-skill fit --fps 30 (drops half the frames of 60 fps motion; fine for talking heads, visible on sports/gaming)",
            "",
        ),
        (f, None) => r.show("fps", f.map_or("not stated".into(), g)),
    }
    let limit = spec.fps_max.map(|m| json!({"max": m}));
    r.measured(json!(fps), json!(limit), "fps");

    let varies = truthy(&v["variable_frame_rate_suspected"]);
    let rate = if varies { "variable" } else { "constant" };
    r.add(
        "vfr",
        if varies { "WARN" } else { "PASS" },
        rate,
        "constant",
        "ffmpeg-skill fit --fps N (any re-encode conforms it)",
        "",
    );
    r.measured(rate, json!({"one_of": ["constant"]}), "");

    match spec.codecs {
        Some(codecs) => r.add(
            "video codec",
            match v["codec"].as_str().is_some_and(|c| codecs.contains(&c)) {
                true => "PASS",
                false => "FAIL",
            },
            v["codec"].clone(),
            &codecs.join("/"),
            &format!(
                "ffmpeg-skill export --preset {}",
                spec.preset.unwrap_or("youtube")
            ),
            "the platform's player may refuse to decode this codec at all, not just look worse",
        ),
        None => r.show("video codec", v["codec"].clone()),
    }
    let limit = spec.codecs.map(|c| json!({"one_of": c}));
    r.measured(v["codec"].clone(), json!(limit), "");

    if matches!(
        place,
        Some("reels" | "tiktok" | "x" | "linkedin" | "facebook")
    ) {
        let pf = v["pix_fmt"].as_str().unwrap_or("");
        r.add(
            "pixel format",
            if pf == "yuv420p" { "PASS" } else { "FAIL" },
            pf,
            "yuv420p (8-bit 4:2:0)",
            "export preset re-encodes to yuv420p",
            "QuickTime and iOS commonly reject video that isn't 8-bit 4:2:0",
        );
        r.measured(pf, json!({"one_of": ["yuv420p"]}), "");
    }
    colour_row(r, spec, place, v);
}

fn colour_row(r: &mut Rows, spec: &Spec, place: Option<&str>, v: &Value) {
    let hdr = truthy(&v["bt2020_or_hdr"]);
    let (primaries, transfer, matrix) = (
        &v["color_primaries"],
        &v["color_transfer"],
        &v["color_space"],
    );
    let measured = json!({"primaries": primaries, "transfer": transfer, "matrix": matrix, "hdr": v["hdr_format"]});
    if spec.sdr_only && hdr {
        r.add(
            "colour",
            "FAIL",
            v["hdr_format"].clone(),
            "SDR BT.709",
            "ffmpeg-skill color --to-sdr",
            "a platform or player without HDR support will show this washed-out, too dark, or with wrong colours -- not a rendering glitch, a colour space mismatch",
        );
        return r.measured(measured, Value::Null, "");
    }
    let tag = |t: &Value| t.as_str().unwrap_or("untagged").to_string();
    let untagged = !truthy(primaries) && !truthy(transfer);
    let matrix_709 = matrix.is_null() || matrix == "bt709";
    let pair = match untagged {
        true => "untagged".to_string(),
        false => format!("{}/{}", tag(primaries), tag(transfer)),
    };
    let said = if hdr {
        format!("{pair} ({})", tag(&v["hdr_format"]))
    } else if untagged && truthy(matrix) {
        format!("{} matrix, primaries/transfer untagged", tag(matrix))
    } else if matrix.is_null() || matrix == primaries {
        pair
    } else {
        format!("{pair}, {} matrix", tag(matrix))
    };
    let deep = v["bit_depth"].as_i64().unwrap_or(8) > 8;
    let expected = "bt709/bt709 tagged (or HDR)";
    let tagged = primaries == "bt709" && transfer == "bt709" && matrix_709;
    if matches!(place, None | Some("podcast")) {
        r.show("colour", said);
    } else if hdr || tagged {
        r.add("colour", "PASS", said, expected, "", "");
    } else if untagged && matrix_709 && !deep {
        let said = format!("{said} (players assume bt709)");
        r.add("colour", "PASS", said, expected, "", "");
    } else if matrix == "smpte170m" || matrix == "bt470bg" {
        r.add(
            "colour",
            "WARN",
            said,
            expected,
            "ffmpeg-skill export (any re-encode here converts the BT.601 matrix to BT.709); ffmpeg-skill color --retag bt709 only relabels it: right only if the pixels really are BT.709",
            "a player that honours the BT.601 tag and one that ignores it on HD video (decoding it as BT.709) show different colours",
        );
    } else {
        r.add(
            "colour",
            "WARN",
            said,
            expected,
            "ffmpeg-skill color --retag bt709 when the picture really is 709; ffmpeg-skill color --to-sdr when it is HDR",
            "",
        );
    }
    r.measured(measured, Value::Null, "");
}

fn size_row(r: &mut Rows, spec: &Spec, meta: &Value) {
    let bytes = meta["size_bytes"].as_i64();
    let mib = |b: i64| b as f64 / 1024.0 / 1024.0;
    let limit = spec.max_bytes;
    match (bytes, limit) {
        (None, Some(m)) => r.add(
            "file size",
            "FAIL",
            "could not measure",
            &format!("<= {:.0} MB", mib(m)),
            "",
            "the file's size could not be read, so whether it is within the limit is unknown",
        ),
        (Some(b), Some(m)) => r.add(
            "file size",
            if b <= m { "PASS" } else { "FAIL" },
            format!("{:.1} MB", mib(b)),
            &format!("<= {:.0} MB", mib(m)),
            "ffmpeg-skill export --crf 24 or lower resolution",
            "",
        ),
        (b, None) => r.show(
            "file size",
            b.map_or("not stated".into(), |b| format!("{:.1} MB", mib(b))),
        ),
    }
    let limit = limit.map(|m| json!({"max": m}));
    r.measured(json!(bytes), json!(limit), "bytes");
}

/// The tracks: which sound there is, chapters and subtitles.
fn track_rows(r: &mut Rows, place: Option<&str>, meta: &Value) {
    let au = &meta["audio"];
    let podcast = place == Some("podcast");
    if truthy(au) {
        let n = au["channels"].as_i64().unwrap_or(0);
        let said = format!(
            "{} {}ch {}Hz",
            py_str(&au["codec"]),
            py_str(&au["channels"]),
            py_str(&au["sample_rate"])
        );
        match place {
            Some(_) => r.add("audio", "PASS", said, "present", "", ""),
            None => r.show("audio", said),
        }
        if podcast {
            r.add(
                "channels",
                if n == 1 || n == 2 { "PASS" } else { "WARN" },
                format!("{n}ch"),
                "1 (mono) or 2 (stereo)",
                "ffmpeg-skill audio --downmix (5.1/7.1 to stereo with the ITU-R BS.775 weights) or ffmpeg-skill audio --mono",
                "podcast players downmix 5.1 unpredictably",
            );
            r.measured(n, json!({"max": 2}), "channels");
        }
    }
    if podcast {
        let n = meta["chapters"].as_array().map_or(0, Vec::len);
        let said = if n > 0 { n.to_string() } else { "none".into() };
        r.show("chapters", said);
        r.measured(n, Value::Null, "chapters");
    }
    let subs = crate::probe::subtitles(meta);
    if subs.is_empty() {
        r.show("subtitles", "none");
    } else {
        let bare = subs.iter().filter(|s| !truthy(&s["language"]));
        let bare: Vec<String> = bare.map(|s| py_str(&s["index"])).collect();
        let listed = subs.iter().map(|s| match truthy(&s["language"]) {
            true => py_str(&s["language"]),
            false => "untagged".into(),
        });
        let listed: Vec<String> = listed.collect();
        r.add(
            "subtitles",
            if bare.is_empty() { "PASS" } else { "WARN" },
            format!("{} ({})", subs.len(), listed.join(", ")),
            "every track tagged with its language",
            "ffmpeg-skill caption video.mp4 --mode mux --srt subs.srt:en -o video_subs.mkv, or re-mux with `--srt file:lang` per track",
            &format!("stream(s) {} carry no language tag: a player lists them by number and the viewer has to guess", bare.join(", ")),
        );
    }
    r.measured(subs.len(), Value::Null, "tracks");
}

/// Its rate, its loudness and its peak, and a track with nothing in it.
fn sound_rows(
    r: &mut Rows,
    spec: &Spec,
    place: Option<&str>,
    input: &str,
    meta: &Value,
    ask: bool,
) {
    let au = &meta["audio"];
    if !truthy(au) {
        return match place {
            Some("podcast") => r.add(
                "audio",
                "FAIL",
                "none",
                "audio stream",
                "ffmpeg-skill audio --replace",
                "",
            ),
            Some(_) => r.add(
                "audio",
                "WARN",
                "none",
                "audio stream",
                "ffmpeg-skill audio --replace (silent uploads are often rejected)",
                "",
            ),
            None => r.show("audio", "none"),
        };
    }
    let rate = au["sample_rate"].as_i64().filter(|x| *x != 0);
    if let Some(sr) = rate.filter(|sr| *sr != 44100 && *sr != 48000) {
        r.add(
            "sample rate",
            "WARN",
            sr,
            "44100 or 48000",
            "ffmpeg-skill loudness --sample-rate 48000",
            "",
        );
        r.measured(sr, json!({"one_of": [44100, 48000]}), "Hz");
    }
    let pending = dry_run_input_pending(input);
    let heard = if ask && !pending {
        measure_loudness(input)
    } else {
        None
    };
    let peak = match heard {
        Some((_, tp)) => Some(tp),
        None if pending => None,
        None => crate::analysis::measured_peak_dbfs(input, 0),
    };
    let empty = peak.filter(|p| *p <= SILENT_PEAK_DBFS);
    if let (Some(peak), Some(row)) = (empty, r.find("audio")) {
        let said = row["value"].as_str().unwrap_or("").to_string();
        let wanted = place.is_some() || spec.lufs.is_some() || spec.tp.is_some();
        let peak = match peak.is_finite() {
            true => format!("peak {peak:.1} dB"),
            false => "not one sample above zero".into(),
        };
        row["status"] = json!(if wanted { "FAIL" } else { "WARN" });
        row["value"] = json!(format!("{said}, silent ({peak})"));
        row["expected"] = json!(format!("present, peak above {} dBFS", g(SILENT_PEAK_DBFS)));
        row["fix"] =
            json!("ffmpeg-skill audio --replace with the real track, or re-export from the master");
        row["reason"] = json!("the audio track exists but carries no sound: viewers hear nothing");
        row["basis"] = json!("requirement");
    }
    if !ask {
        return;
    }
    let (lufs, tp) = (heard.map(|h| h.0), heard.map(|h| h.1));
    let level = lufs.filter(|l| l.is_finite());
    let limit = spec.lufs.map(
        |t| json!({"min": round_to(t - spec.lufs_tol, 2), "max": round_to(t + spec.lufs_tol, 2)}),
    );
    let brief = own_length(au).or(meta["duration"].as_f64());
    let brief = brief.is_some_and(|x| 0.0 < x && x < 0.4);
    let said = match lufs {
        None => "could not measure".to_string(),
        Some(l) if l.is_finite() => format!("{l:.1} LUFS"),
        Some(_) if brief && empty.is_none() => {
            "could not measure (shorter than one 400 ms loudness block)".into()
        }
        Some(_) => "silent".into(),
    };
    match spec.lufs {
        None => r.show("loudness", said),
        Some(target) => {
            let expected = format!("{} ± {} LUFS", g(target), g(spec.lufs_tol));
            let (status, fix, reason) = match lufs {
                None => (
                    "WARN",
                    "re-run ffmpeg-skill check, or verify loudness manually".to_string(),
                    "ffmpeg's loudness measurement didn't produce a readable result -- this was not actually checked",
                ),
                Some(l) if !l.is_finite() && brief && empty.is_none() => (
                    "WARN",
                    String::new(),
                    "integrated loudness is gated over 400 ms blocks; a clip this short has none",
                ),
                Some(l) => (
                    if (l - target).abs() <= spec.lufs_tol {
                        "PASS"
                    } else {
                        "FAIL"
                    },
                    format!(
                        "ffmpeg-skill loudness -I {} for speech or music; leave ambience/near-silence (<= -40 LUFS) alone and say so",
                        g(target)
                    ),
                    match place {
                        Some(_) => {
                            "the platform will auto-normalise it to its own target anyway, which can pump or duck the mix in ways you did not choose"
                        }
                        None => "",
                    },
                ),
            };
            r.add("loudness", status, said, &expected, &fix, reason);
        }
    }
    r.measured(json!(level), json!(limit), "LUFS");
    let top = tp.filter(|t| t.is_finite());
    let said = match tp {
        None => "could not measure".to_string(),
        Some(t) if t.is_finite() => format!("{t:.1} dBTP"),
        Some(_) => "silent".into(),
    };
    match (spec.tp, tp) {
        (None, _) => r.show("true peak", said),
        (Some(limit), None) => r.add(
            "true peak",
            "WARN",
            said,
            &format!("<= {} dBTP", g(limit)),
            "re-run ffmpeg-skill check, or verify true peak manually",
            "ffmpeg's loudness measurement didn't produce a readable result -- this was not actually checked",
        ),
        (Some(limit), Some(t)) => r.add(
            "true peak",
            if t <= limit + TP_TOLERANCE_DB { "PASS" } else { "FAIL" },
            said,
            &format!("<= {} dBTP (+{} dB tolerance)", g(limit), g(TP_TOLERANCE_DB)),
            &format!("ffmpeg-skill loudness --tp {}", g(limit)),
            "",
        ),
    }
    let limit = spec.tp.map(|m| json!({"max": m}));
    r.measured(json!(top), json!(limit), "dBTP");
}

/// "0 failed" is easily read as "ready to be shown", and no row of this looks at the picture as a person does.
const NOT_CHECKED: &str = "what the picture shows, such as the same words twice, a logo or a face cut off: `ffmpeg-skill look FILE` makes a sheet of it to look at";

/// The table a reader gets without --json.
fn print_table(input: &str, place: Option<&str>, r: &Rows, notes: &[String], pictures: bool) {
    let text = |x: &Value, k: &str| py_str(&x[k]);
    let name = |x: &Value| text(x, "check").chars().count();
    let width = r.rows.iter().map(name).max().unwrap_or(0);
    println!(
        "{input}{}",
        place.map_or(String::new(), |p| format!(" — {p}"))
    );
    for x in &r.rows {
        let (status, name, value) = (text(x, "status"), text(x, "check"), text(x, "value"));
        let mark = if status == SHOWN { "" } else { &status };
        let mut line = format!("  {mark:<4} {name:<width$}  {value}");
        if status != SHOWN {
            line.push_str(&format!("  (expected {})", text(x, "expected")));
        }
        if status == "WARN" || status == "FAIL" {
            if x["basis"] == "guidance" {
                line.push_str("  [guidance]");
            }
            if truthy(&x["reason"]) {
                line.push_str(&format!("  ({})", text(x, "reason")));
            }
            if truthy(&x["fix"]) {
                line.push_str(&format!("  -> {}", text(x, "fix")));
            }
        }
        println!("{line}");
    }
    println!(
        "  {} checks, {} failed, {} warnings",
        r.held(),
        r.with("FAIL").len(),
        r.with("WARN").len()
    );
    if pictures {
        println!("  not checked: {}", NOT_CHECKED.replace("FILE", input));
    }
    for n in notes {
        println!("  note: {n}");
    }
}

/// SIZE:MTIME_NS as `--expect-identity` takes it.
fn identity_asked(text: &str) -> (i128, i128) {
    let read = |(size, time): (&str, &str)| Some((parse_py_int(size)?, parse_py_int(time)?));
    text.split_once(':').and_then(read).unwrap_or_else(|| {
        die(format!(
            "--expect-identity takes SIZE:MTIME_NS from a tool's output_identity, got {}",
            repr(text)
        ))
    })
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let input = a.input.clone();
    // `custom` was 4.x's word for no place at all
    let place = a.str("platform").map(|p| resolve(&p));
    let place = place.filter(|p| !p.is_empty() && p != "custom");
    let place = place.as_deref();
    let mut spec = spec_of(place);
    let aspect = a.str("aspect").filter(|s| !s.is_empty());
    let own = |d: &str| a.float(d);
    let stated = aspect.is_some()
        || a.str("levels").is_some()
        || ["max_duration", "lufs", "tp", "max_mb"]
            .iter()
            .any(|d| own(d).is_some());
    let mut guidance = vec![];
    match own("max_duration") {
        Some(m) => spec.max_duration = Some(m).filter(|m| *m != 0.0),
        None if spec.max_duration.is_some() => guidance.push("duration"),
        None => {}
    }
    match own("max_mb") {
        Some(m) => spec.max_bytes = Some((m * 1024.0 * 1024.0) as i64).filter(|b| *b != 0),
        None if spec.max_bytes.is_some() => guidance.push("file size"),
        None => {}
    }
    if let Some(list) = &aspect {
        if let Some(bad) = list.split(',').find(|x| ratio(x).is_none()) {
            crate::args::usage_error(
                TOOL,
                &format!(
                    "--aspect {:?} is no shape: write 9:16, or 16:9,1:1",
                    bad.trim()
                ),
            );
        }
        spec.aspects = Some(list.split(',').map(|x| x.trim().to_string()).collect());
    }
    spec.lufs = own("lufs").or(spec.lufs);
    spec.tp = own("tp").or(spec.tp);
    let window = own("levels_window").unwrap_or(10.0);
    let tolerance = own("levels_tolerance").unwrap_or(1.0);
    if window < 0.0 {
        die(format!(
            "--levels-window {}: a window is 0 (the whole clip only) or a number of seconds",
            g(window)
        ));
    }
    if !(0.0..=100.0).contains(&tolerance) {
        die(format!(
            "--levels-tolerance {} is outside 0..100 (percent of a frame's samples)",
            g(tolerance)
        ));
    }
    let ask = Asked::read(
        a.str("compare"),
        &a.list("expect_changed"),
        &a.list("expect_audio_changed"),
        &a.list("expect_removed"),
        a.int("change_grid"),
        a.int("change_floor"),
    );
    let expected_identity = a.str("expect_identity").map(|e| identity_asked(&e));

    let identity_before = if dry_run_input_pending(&input) {
        None
    } else {
        file_identity(&input)
    };
    if identity_before.is_none() && st().dry_run && !std::path::Path::new(&input).exists() {
        return emit_none(vec![
            ("platform".into(), json!(place)),
            ("checks".into(), json!([])),
            ("failed".into(), json!(0)),
            ("warnings".into(), json!(0)),
            ("ok".into(), json!(false)),
            (
                "notes".into(),
                json!([format!(
                    "[dry-run] {input} does not exist yet, so nothing was checked"
                )]),
            ),
        ]);
    }
    let meta = probe(&input, Role::Input);
    crate::probe::advise_if_interlaced(&input, &meta);
    let mut r = Rows::new(guidance, upload_limit_note(place.unwrap_or_default()));
    picture_rows(&mut r, &spec, place, &meta);
    size_row(&mut r, &spec, &meta);
    track_rows(&mut r, place, &meta);
    sound_rows(&mut r, &spec, place, &input, &meta, !a.flag("no_loudness"));

    if !dry_run_input_pending(&input) && crate::dark::all_black(&input, &meta) {
        r.add(
            "picture",
            if place.is_some() { "FAIL" } else { "WARN" },
            json!("black all the way"),
            "something to see",
            "look at the file this was made from: ffmpeg-skill look FILE. Nothing that changes the sound, the size or the loudness gives it a picture",
            "whoever opens it sees a black picture",
        );
    }
    let mut notes: Vec<String> = vec![];
    if place.is_none() && !stated {
        notes.push("no place and no limit was named, so the file is only described; name a --platform, or what you ask of it: --max-duration, --aspect, --lufs, --tp, --max-mb".into());
    }
    // YouTube makes a Short of what is upright or square and lasts three minutes at most
    let (wide, high) = display_size(&meta["video"]);
    let brief = meta["duration"]
        .as_f64()
        .is_some_and(|d| d > 0.0 && d <= 180.0);
    if place == Some("youtube") && wide > 0 && high >= wide && brief {
        notes.push("YouTube makes a Short of this one, which has rules of its own: ask with --platform shorts".into());
    }
    if a.flag("content") {
        let length = meta["duration"].as_f64().unwrap_or(0.0);
        contentcheck::rows(&input, &meta, length, &mut r);
    }
    let mut levels = None;
    if let Some(standard) = a.str("levels").filter(|_| !dry_run_input_pending(&input)) {
        let ask = (standard.as_str(), window, tolerance);
        levels = levels_row(&input, &meta["video"], ask, &mut notes, &mut r);
    }
    // Platform defaults can be advisory. An explicit requirement must
    // have its own measured result or fail with the reason it is missing.
    for (name, expected, audio) in [
        ("aspect", aspect.clone(), false),
        ("legal levels", a.str("levels"), false),
        (
            "loudness",
            own("lufs").map(|v| format!("{} LUFS", g(v))),
            true,
        ),
        (
            "true peak",
            own("tp").map(|v| format!("<= {} dBTP", g(v))),
            true,
        ),
    ] {
        let Some(expected) = expected else { continue };
        if let Some(row) = r.find(name) {
            if row["status"] == "WARN" && row["measured"].is_null() {
                row["status"] = json!("FAIL");
            }
            continue;
        }
        let reason = if audio && !truthy(&meta["audio"]) {
            "the input has no audio stream"
        } else if audio && a.flag("no_loudness") {
            "--no-loudness disables the requested measurement"
        } else if !audio && !truthy(&meta["video"]) {
            "the input has no video stream"
        } else {
            "the requested measurement is unavailable"
        };
        r.add(name, "FAIL", "not measured", &expected, "", reason);
    }
    // each asks for itself, so a dry run's skipped measurement is said once a row
    let there = |asked: bool| asked && !dry_run_input_pending(&ask.reference);
    let (mut scope, mut audio_scope) = (None, None);
    if there(!ask.reference.is_empty()) {
        changecheck::similarity(&input, &ask.reference, &meta, &mut notes, &mut r);
    }
    if there(ask.picture.is_some()) {
        scope = changecheck::picture_scope(&input, &ask, &meta, &mut notes, &mut r);
    }
    if there(ask.sound.is_some()) {
        audio_scope = changecheck::sound_scope(&input, &ask, &meta, &mut notes, &mut r);
    }

    let pending = dry_run_input_pending(&input);
    let identity = if pending { None } else { file_identity(&input) };
    let changed = identity.is_some() && identity != identity_before;
    if changed && expected_identity.is_none() {
        notes.push("the file changed while it was being checked: input_identity is the file as it was at the end, and the rows may describe an earlier one; check it again".into());
    }
    if let Some((size, mtime_ns)) = expected_identity.filter(|_| !pending) {
        let is = |id: &Value| {
            id["size"].as_i64().map(i128::from) == Some(size)
                && id["mtime_ns"].as_i64().map(i128::from) == Some(mtime_ns)
        };
        let same = !changed && identity.as_ref().is_some_and(is);
        let said = match &identity {
            Some(id) => format!("{}:{}", id["size"], id["mtime_ns"]),
            None => "no regular file at this path".into(),
        };
        r.add(
            "identity",
            if same { "PASS" } else { "FAIL" },
            said.clone(),
            &format!("{size}:{mtime_ns}"),
            "re-run the tool that writes this file and check what it reports, not what the path holds",
            match changed {
                true => "the file changed while it was being checked",
                false => "the file at this path is not the one the run being checked wrote",
            },
        );
        r.measured(
            said,
            json!({"one_of": [format!("{size}:{mtime_ns}")]}),
            "size:mtime_ns",
        );
    }

    let pictures = truthy(&meta["video"]);
    if !st().json {
        print_table(&input, place, &r, &notes, pictures);
    }
    let failed = r.with("FAIL");
    let mut doc: Vec<(String, Value)> = vec![
        ("platform".into(), json!(place)),
        ("checks".into(), json!(r.rows)),
        ("failed".into(), json!(failed.len())),
        ("warnings".into(), json!(r.with("WARN").len())),
        ("ok".into(), json!(failed.is_empty())),
    ];
    if pictures {
        let what = NOT_CHECKED.replace("FILE", &input);
        doc.push(("not_checked".into(), json!([what])));
    }
    if !notes.is_empty() {
        doc.push(("notes".into(), json!(notes)));
    }
    for (key, more) in [
        ("levels", levels),
        ("change_scope", scope),
        ("audio_change_scope", audio_scope),
        ("input_identity", identity),
    ] {
        if let Some(d) = more {
            doc.push((key.into(), d));
        }
    }
    if failed.is_empty() {
        return emit_none(doc);
    }
    let dry = st().dry_run;
    let mut top: Vec<(String, Value)> = vec![
        ("output".into(), Value::Null),
        ("dry_run".into(), json!(dry)),
    ];
    top.extend(doc);
    die_with(
        "verification",
        format!(
            "{} of {} {}checks failed: {}",
            failed.len(),
            r.held(),
            place.map_or(String::new(), |p| format!("{p} ")),
            failed.join(", ")
        ),
        DieOpts {
            extra: top,
            ..Default::default()
        },
    );
}
