//! A picture's transparency: whether a file holds any, the lines that keep it (`--keep-alpha`,
//! `background --transparent`), and the `alpha` step of a result, which measures every frame's alpha
//! before and after and says whether it was kept.

use crate::args::Parsed;
use crate::color::carried_tag;
use crate::decision::{
    hdr_line_matrix, hdr_rgb_matrix_filter_alpha, is_rgb, rgb_to_bt709_filter, sws_out_matrix,
    truthy,
};
use crate::probe::{Role, probe};
use crate::py::py_str;
use crate::round_to;
use crate::runner::{
    capture_plain, ext_of, ffmpeg_decoders, ffmpeg_encoders, ffmpeg_version, guard_input_names,
    limit_for, probe_limit, refuse_url_media, require_tool, timed_out,
};
use crate::state::{DieOpts, die_with, note, st, warn};
use serde_json::{Map, Value, json};

/// A frame's mean alpha, 0..255, may differ by this much.
pub const TOLERANCE: f64 = 2.0;
/// A mean below this is one of a frame somebody can see through.
pub const OPAQUE: f64 = 254.5;
/// Alpha is measured on a copy of this size.
const MEASURED: (usize, usize) = (64, 36);

// ---- the lines that hold one --------------------------------------------------------------------

/// An encoder line whose picture keeps its alpha.
#[derive(Debug)]
pub struct Line {
    pub name: &'static str,
    video: &'static [&'static str],
    encoder: &'static str,
    pix_fmt: &'static str,
    /// The containers that hold it, the usual one first.
    exts: &'static [&'static str],
    audio: &'static [&'static str],
}

const PCM: &[&str] = &["-c:a", "pcm_s16le"];
/// What `--alpha-codec` names; the first is the usual one.
static LINES: [Line; 4] = [
    Line {
        name: "prores4444",
        video: &[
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
        encoder: "prores_ks",
        pix_fmt: "yuva444p10le",
        exts: &[".mov", ".mkv"],
        audio: PCM,
    },
    Line {
        name: "qtrle",
        video: &["-c:v", "qtrle", "-pix_fmt", "argb"],
        encoder: "qtrle",
        pix_fmt: "argb",
        exts: &[".mov"],
        audio: PCM,
    },
    Line {
        name: "png",
        video: &["-c:v", "png", "-pix_fmt", "rgba"],
        encoder: "png",
        pix_fmt: "rgba",
        exts: &[".mov", ".mkv"],
        audio: PCM,
    },
    Line {
        name: "vp9",
        video: &[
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
        encoder: "libvpx-vp9",
        pix_fmt: "yuva420p",
        exts: &[".webm", ".mkv"],
        audio: &["-c:a", "libopus", "-b:a", "128k"],
    },
];

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn video(meta: &Value) -> &Value {
    &meta["video"]
}

impl Line {
    fn named(name: &str) -> Option<&'static Line> {
        LINES.iter().find(|l| l.name == name)
    }

    /// The one this run writes.
    fn written() -> Option<&'static Line> {
        st().alpha_line
    }

    /// Whether it stores YUV: ProRes and VP9 do, the QuickTime Animation and PNG store RGB.
    fn yuv(&self) -> bool {
        self.pix_fmt.starts_with("yuv")
    }

    /// The extension of an output nobody named, without its dot.
    pub fn default_ext(&self) -> &'static str {
        &self.exts[0][1..]
    }

    pub fn video_args(&self) -> Vec<String> {
        strs(self.video)
    }

    pub fn audio_args(&self) -> Vec<String> {
        strs(self.audio)
    }

    /// From here on this run writes the line, where the ffmpeg of this machine can.
    fn begin(&'static self) -> &'static Line {
        let encoders = ffmpeg_encoders();
        if !encoders.is_empty() && !encoders.contains(self.encoder) {
            die_with(
                "missing_tool",
                format!(
                    "--alpha-codec {} needs the {} encoder and this ffmpeg build has none",
                    self.name, self.encoder
                ),
                DieOpts {
                    hint: Some("ffmpeg-skill doctor lists the encoders this build has; --alpha-codec prores4444 or png need only FFmpeg's own encoders".into()),
                    reason: Some("encoder_missing".into()),
                    details: Some(json!({"name": self.encoder})),
                    ..Default::default()
                },
            );
        }
        st().alpha_line = Some(self);
        self
    }
}

/// The line of a tool that has no `--alpha-codec`: the one `output` is usual for, ProRes 4444 where nothing
/// was named.
pub fn for_output(flag: &str, output: Option<&str>) -> &'static Line {
    let codec = st().codec.clone();
    if let Some(codec) = codec {
        input(
            format!("{flag} transparent writes its own format; --codec {codec} cannot carry an alpha channel"),
            Some("drop --codec; the end of the output's name chooses: .mov (ProRes 4444) or .webm (VP9)".into()),
        );
    }
    let ext = output.map_or(String::new(), |o| ext_of(o).to_lowercase());
    let line = match ext.is_empty() {
        true => Some(&LINES[0]),
        false => LINES.iter().find(|l| l.exts.contains(&ext.as_str())),
    };
    line.unwrap_or_else(|| {
        input(
            format!("{flag} transparent needs a .mov, .webm or .mkv output; a {ext} file holds no transparency"),
            Some(format!("pass -o NAME.mov, or {flag} green for a green screen in any file")),
        )
    })
    .begin()
}

/// The `alpha` step of a file in which something was drawn on nothing.
pub fn drawn_on_nothing(output: &str) -> Value {
    let (written, plane, codec) = written_line(output);
    let read = stats(output, codec.as_deref());
    let drawn = |s: &Stats| s.per_frame.iter().any(|m| *m > 0.0);
    let reason = match &read {
        _ if !plane => Some("no_alpha_plane"),
        None => Some("not_measured: the transparency of the file could not be read"),
        Some(s) if !s.seen_through() => Some("opaque_everywhere"),
        Some(s) if !drawn(s) => Some("nothing_drawn"),
        _ => None,
    };
    let mut step = json!({"step": "alpha", "property": "drawn_on_nothing", "ok": reason.is_none(),
        "measured": mean_of(read.as_ref()), "written": written});
    if let Some(r) = reason {
        step["reason"] = json!(r);
    }
    step
}

/// check_alpha_args(): the line `flag` (`--keep-alpha`, `--transparent`) asks for, or None where it
/// was not given. The colour helpers read it from the state from now on, and keep the source's tags.
pub fn line(a: &Parsed, flag: &str, output: Option<&str>) -> Option<&'static Line> {
    let named = a.str("alpha_codec");
    if !a.flag(&flag[2..].replace('-', "_")) {
        if named.is_some() || a.str("alpha_mode").is_some() {
            input(
                format!("--alpha-codec and --alpha-mode apply with {flag}"),
                None,
            );
        }
        return None;
    }
    if flag == "--keep-alpha" && a.flag("drop_alpha") {
        input(
            "--keep-alpha and --drop-alpha ask for opposite things: give one".into(),
            None,
        );
    }
    let codec = st().codec.clone();
    if let Some(codec) = codec {
        input(
            format!(
                "{flag} writes its own alpha line (--alpha-codec); --codec {codec} cannot carry an alpha channel"
            ),
            Some(format!("drop --codec, or drop {flag}")),
        );
    }
    let line = named
        .as_deref()
        .map_or(Some(&LINES[0]), Line::named)
        .unwrap_or(&LINES[0]);
    if let Some(o) = output
        && !line.exts.contains(&ext_of(o).to_lowercase().as_str())
    {
        input(
            format!(
                "{flag} --alpha-codec {} needs a {} output; {o} cannot hold it",
                line.name,
                line.exts.join(" or ")
            ),
            Some(format!("pass -o NAME{}", line.exts[0])),
        );
    }
    Some(line.begin())
}

fn input(message: String, hint: Option<String>) -> ! {
    die_with(
        "input",
        message,
        DieOpts {
            hint,
            ..Default::default()
        },
    )
}

// ---- its colours --------------------------------------------------------------------------------

const TAGS: [(&str, &str, &str); 3] = [
    ("colorspace", "color_space", "-colorspace"),
    ("color_primaries", "color_primaries", "-color_primaries"),
    ("color_trc", "color_transfer", "-color_trc"),
];

/// swscale's name of a matrix that is no BT.2020.
fn matrix_of(space: Option<&str>) -> Option<&'static str> {
    space.filter(|s| *s != "bt2020nc").and_then(sws_out_matrix)
}

/// Whether an RGB source becomes BT.709 YUV on this line, `line` or the one being written.
pub fn rgb_to_bt709_line(meta: &Value, line: Option<&'static Line>) -> bool {
    let line = line.or_else(Line::written);
    line.is_some_and(Line::yuv) && is_rgb(meta) && !truthy(&video(meta)["bt2020_or_hdr"])
}

/// How an RGB source of BT.2020 or HDR becomes the YUV of the line being written.
fn hdr_rgb_line(meta: &Value) -> Option<String> {
    Line::written()
        .filter(|l| l.yuv())
        .and_then(|_| hdr_rgb_matrix_filter_alpha(meta))
}

/// What a source is made before anything is drawn on it: 4:4:4 with its alpha plane.
pub fn source_format(meta: &Value) -> String {
    if rgb_to_bt709_line(meta, None) {
        let palette = video(meta)["pix_fmt"] == "pal8";
        let first = if palette { "format=rgba," } else { "" };
        return format!("{first}{}", rgb_to_bt709_filter("yuva444p"));
    }
    hdr_rgb_line(meta).unwrap_or_else(|| "format=yuva444p".into())
}

/// Whether the line being written stores RGB.
pub fn rgb_line() -> bool {
    Line::written().is_some_and(|l| !l.yuv())
}

/// The matrix of a YUV source, said in front of the conversion to the RGB of the line.
pub fn matrix_label(meta: &Value) -> String {
    if !rgb_line() || is_rgb(meta) {
        return String::new();
    }
    let tags = source_tags(meta, false);
    let space = tags.iter().find(|t| t.0 == "colorspace");
    space.map_or(String::new(), |t| format!(",setparams=colorspace={}", t.1))
}

/// The source's own colour tags, `(parameter, value, option)`, as options or as `setparams` spells them.
fn source_tags(meta: &Value, as_options: bool) -> Vec<(&'static str, String, &'static str)> {
    let v = video(meta);
    let to_709 = rgb_to_bt709_line(meta, None);
    let matrix = match (to_709, hdr_rgb_line(meta)) {
        (true, _) => Some("bt709".to_string()),
        (_, Some(_)) => Some(hdr_line_matrix(v)),
        _ => None,
    };
    let value = |param: &str, key: &str, option: &str| {
        let made = matrix.clone().filter(|_| param == "colorspace");
        made.or_else(|| carried_tag(option, v[key].as_str(), as_options))
            .or_else(|| to_709.then(|| "bt709".into()))
    };
    TAGS.iter()
        .filter_map(|(param, key, option)| Some((*param, value(param, key, option)?, *option)))
        .collect()
}

/// The end of a graph on `line`: its colours said, multiplied by the alpha where that was asked for,
/// in the line's own format. `wide`: at 16 bits a channel.
pub fn finish_chain(line: &Line, mode: Option<&str>, meta: &Value, wide: bool) -> String {
    let tags = source_tags(meta, false);
    let named: Vec<String> = tags.iter().map(|t| format!("{}={}", t.0, t.1)).collect();
    let label = match named.is_empty() {
        true => String::new(),
        false => format!("setparams={},", named.join(":")),
    };
    let pix = line.pix_fmt;
    let rgb = if wide { "gbrap16le" } else { "gbrap" };
    let space = tags.iter().find(|t| t.0 == "colorspace");
    let multiplied = match (
        mode == Some("premultiplied"),
        matrix_of(space.map(|t| t.1.as_str())).filter(|_| line.yuv()),
    ) {
        (false, _) => String::new(),
        (true, None) => format!("format={rgb},premultiply=inplace=1,"),
        (true, Some(m)) => format!(
            "scale=in_color_matrix={m},format={rgb},premultiply=inplace=1,scale=out_color_matrix={m},"
        ),
    };
    format!("{label}{multiplied}format={pix}")
}

/// A colour stored multiplied by its alpha, made straight in front of a grade.
pub fn unpremultiply_leg(meta: &Value) -> String {
    let mode = if ffmpeg_version() >= (9, 0) {
        "setparams=alpha_mode=premultiplied,"
    } else {
        ""
    };
    let v = video(meta);
    let matrix = matrix_of(v["color_space"].as_str()).filter(|_| !is_rgb(meta));
    let scaled =
        |way: &str| matrix.map_or(String::new(), |m| format!("scale={way}_color_matrix={m},"));
    format!(
        "{}format=gbrapf32le,{mode}unpremultiply=inplace=1,{}format={},",
        scaled("in"),
        scaled("out"),
        py_str(&v["pix_fmt"])
    )
}

/// A graded picture and the alpha it came with, put together at 16 bits a channel.
pub fn wide_merge_leg(line: &'static Line, meta: &Value) -> String {
    let matrix = match rgb_to_bt709_line(meta, Some(line)) {
        true => Some("bt709"),
        false => matrix_of(video(meta)["color_space"].as_str()),
    };
    let scaled = matrix.map_or(String::new(), |m| format!("scale=in_color_matrix={m},"));
    format!(
        "[ka_g]{scaled}format=gbrp16le[ka_rgb];[ka_a]alphaextract,format=gray16le[ka_m];[ka_rgb][ka_m]mergeplanes=map1p=1:map2p=2:map3s=1:format=gbrap16le"
    )
}

/// The source's colour tags for the line's encoder.
pub fn tag_args(meta: &Value) -> Vec<String> {
    let tags = source_tags(meta, true).into_iter();
    tags.flat_map(|(_, value, option)| [option.to_string(), value])
        .collect()
}

// ---- whether a file holds one, and how much -----------------------------------------------------

/// A pixel format with an alpha plane.
pub fn in_pixels(pix: &str) -> bool {
    let with = ["yuva", "gbrap", "rgba", "bgra", "argb", "abgr"];
    with.iter().any(|p| pix.starts_with(p))
        || pix.starts_with("ya") && pix.as_bytes().get(2).is_some_and(u8::is_ascii_digit)
}

/// A VP9 stream stored with an alpha layer (ALPHA_MODE=1).
pub fn in_vp9(path: &str) -> bool {
    let mut cmd = vec![require_tool("ffprobe")];
    cmd.extend(strs(&[
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=codec_name:stream_tags",
        "-of",
        "json",
        path,
    ]));
    let Some(out) = capture_plain(&cmd, Some(probe_limit()), false) else {
        return false;
    };
    let doc: Value = serde_json::from_str(&out.stdout).unwrap_or(Value::Null);
    let s = &doc["streams"][0];
    let marked =
        |(k, v): (&String, &Value)| k.to_lowercase() == "alpha_mode" && py_str(v).trim() == "1";
    s["codec_name"] == "vp9" && s["tags"].as_object().is_some_and(|t| t.iter().any(marked))
}

/// has_alpha_plane(meta, path)
pub fn in_file(meta: &Value, path: &str) -> bool {
    let v = video(meta);
    let pix = v["pix_fmt"].as_str().unwrap_or("");
    in_pixels(pix) || pix == "pal8" || v["codec"] == "vp9" && in_vp9(path)
}

fn vp9_can_be_read() -> bool {
    let d = ffmpeg_decoders();
    d.is_empty() || d.contains("libvpx-vp9")
}

fn no_vp9_decoder(path: &str) -> ! {
    die_with(
        "missing_tool",
        format!(
            "{path} is VP9 with an alpha layer, and this ffmpeg build has no libvpx-vp9 decoder to read it (FFmpeg's own VP9 decoder drops the alpha)"
        ),
        DieOpts {
            hint: Some(
                "use an ffmpeg built with libvpx, or a ProRes 4444 / qtrle / PNG source".into(),
            ),
            reason: Some("decoder_missing".into()),
            details: Some(json!({"name": "libvpx-vp9"})),
            ..Default::default()
        },
    )
}

/// The decoder that reads the alpha layer of a VP9 stream, in front of its `-i`.
pub fn decoder_args(meta: &Value, path: &str) -> Vec<String> {
    if video(meta)["codec"] != "vp9" || !in_vp9(path) {
        return vec![];
    }
    if !vp9_can_be_read() {
        no_vp9_decoder(path);
    }
    strs(&["-c:v", "libvpx-vp9"])
}

/// The alpha of every frame of a file.
#[derive(Clone)]
pub struct Stats {
    pub mean: f64,
    pub min: f64,
    pub per_frame: Vec<f64>,
}

impl Stats {
    pub fn seen_through(&self) -> bool {
        self.min < OPAQUE
    }
}

/// None when no frame can be read.
pub fn stats(path: &str, codec: Option<&str>) -> Option<Stats> {
    stats_after(path, codec, "")
}

/// [`stats`] of what is left after `before`, filters that end in a comma.
pub fn stats_after(path: &str, codec: Option<&str>, before: &str) -> Option<Stats> {
    let vp9 = codec == Some("vp9") && vp9_can_be_read();
    let decoder: &[&str] = if vp9 { &["-c:v", "libvpx-vp9"] } else { &[] };
    frame_means(decoder, path, &format!("{before}format=rgba,alphaextract"))
}

/// The mean of every frame's grey after `chain`. `reading`: the options in front of its `-i`.
pub fn frame_means(reading: &[&str], path: &str, chain: &str) -> Option<Stats> {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(strs(&["-hide_banner", "-loglevel", "error", "-nostdin"]));
    cmd.extend(strs(reading));
    let (w, h) = MEASURED;
    let chain = format!("{chain},scale={w}:{h}:flags=area,format=gray");
    cmd.extend(strs(&[
        "-i", path, "-map", "0:v:0", "-vf", &chain, "-f", "rawvideo", "-",
    ]));
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    let limit = limit_for(&cmd);
    let Some(out) = capture_plain(&cmd, limit, false) else {
        timed_out(&cmd, limit.unwrap_or(0.0))
    };
    let size = w * h;
    let mean = |frame: &[u8]| frame.iter().map(|b| u64::from(*b)).sum::<u64>() as f64 / size as f64;
    let per_frame: Vec<f64> = out.raw.chunks_exact(size).map(mean).collect();
    if out.code != 0 || per_frame.is_empty() {
        return None;
    }
    Some(Stats {
        mean: per_frame.iter().sum::<f64>() / per_frame.len() as f64,
        min: per_frame.iter().copied().fold(f64::INFINITY, f64::min),
        per_frame,
    })
}

/// A measurement as a result has it.
pub fn rounded(s: Option<&Stats>) -> Value {
    s.map_or(Value::Null, |s| {
        json!({"mean": round_to(s.mean, 2), "min": round_to(s.min, 2), "frames": s.per_frame.len()})
    })
}

fn mean_of(s: Option<&Stats>) -> Value {
    s.map_or(Value::Null, |s| json!(round_to(s.mean, 2)))
}

fn compared(ok: bool, paired: Option<bool>, delta: Option<f64>, frame: Option<usize>) -> Value {
    json!({"ok": ok, "paired": paired, "worst_delta": delta.map(|d| round_to(d, 2)), "worst_frame": frame})
}

/// The first of the largest.
fn worst(of: &[f64]) -> usize {
    (1..of.len()).fold(0, |w, i| if of[i] > of[w] { i } else { w })
}

/// Whether two files have the same alpha, frame by frame where both have as many.
pub fn compare(written: Option<&Stats>, source: Option<&Stats>) -> Value {
    let (Some(w), Some(s)) = (written, source) else {
        return compared(false, None, None, None);
    };
    if w.per_frame.len() == s.per_frame.len() {
        let pairs = w.per_frame.iter().zip(&s.per_frame);
        let deltas: Vec<f64> = pairs.map(|(a, b)| (a - b).abs()).collect();
        let k = worst(&deltas);
        return compared(deltas[k] <= TOLERANCE, Some(true), Some(deltas[k]), Some(k));
    }
    let delta = (w.mean - s.mean).abs().max((w.min - s.min).abs());
    compared(delta <= TOLERANCE, Some(false), Some(delta), None)
}

// ---- what became of it --------------------------------------------------------------------------

/// A source that holds an alpha plane.
pub enum Alpha {
    Is(Stats),
    /// No frame of it could be read.
    Unmeasured,
}

impl Alpha {
    /// A picture of so many frames with nothing on it.
    pub fn clear(frames: usize) -> Alpha {
        Alpha::Is(Stats {
            mean: 0.0,
            min: 0.0,
            per_frame: vec![0.0; frames],
        })
    }

    fn stats(&self) -> Option<&Stats> {
        match self {
            Alpha::Is(s) => Some(s),
            Alpha::Unmeasured => None,
        }
    }
}

/// source_alpha(): the source's alpha before the run, None where it holds none. `keep`: it is to be
/// kept, so that there has to be one.
pub fn of_source(keep: bool, meta: &Value, path: &str) -> Option<Alpha> {
    let dry = st().dry_run;
    if dry && crate::analysis::dry_run_input_pending(path) {
        return None;
    }
    let plane = in_file(meta, path);
    let codec = video(meta)["codec"].as_str();
    if plane && codec == Some("vp9") && !vp9_can_be_read() {
        no_vp9_decoder(path);
    }
    if keep && !plane {
        input(
            format!(
                "--keep-alpha keeps the source's alpha channel and {path} has none ({}, fully opaque)",
                py_str(&video(meta)["pix_fmt"])
            ),
            Some("ffmpeg-skill background --transparent makes a transparent canvas to draw on; drop --keep-alpha for an opaque output".into()),
        );
    }
    if !plane || dry {
        return None;
    }
    Some(stats(path, codec).map_or(Alpha::Unmeasured, Alpha::Is))
}

/// What a tool did about the alpha of its source.
pub struct Done<'a> {
    /// The line that was written, None for an opaque one.
    pub line: Option<&'static Line>,
    pub mode: Option<&'a str>,
    pub source_mode: Option<&'a str>,
    /// `--drop-alpha`
    pub dropped: bool,
    /// Something was drawn on top, which can only add to the alpha.
    pub composite: bool,
    /// Where the alpha it is measured against comes from.
    pub provenance: &'a str,
}

impl Default for Done<'_> {
    fn default() -> Self {
        Done {
            line: None,
            mode: None,
            source_mode: None,
            dropped: false,
            composite: false,
            provenance: "input_premeasurement",
        }
    }
}

fn step_of(pairs: Vec<(&str, Value)>) -> Map<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.into(), v)).collect()
}

/// What a file that was written stores, and its alpha.
fn written_line(output: &str) -> (Value, bool, Option<String>) {
    let meta = probe(output, Role::Output);
    let v = video(&meta);
    let plane = in_file(&meta, output);
    let line = json!({"codec": v["codec"], "pix_fmt": v["pix_fmt"], "alpha_plane": plane});
    (line, plane, v["codec"].as_str().map(String::from))
}

/// The `alpha` step of a run that was to keep it.
fn kept_step(output: &str, source: Option<&Alpha>, done: &Done) -> Map<String, Value> {
    let unmeasured = matches!(source, Some(Alpha::Unmeasured));
    let source = source.and_then(Alpha::stats);
    let (line, plane, codec) = written_line(output);
    let written = stats(output, codec.as_deref());
    let written = written.as_ref();
    let mut step = step_of(vec![
        ("step", json!("alpha")),
        ("property", json!("alpha_mean")),
        ("tolerance", json!(TOLERANCE)),
        ("expected", mean_of(source)),
        ("measured", mean_of(written)),
        (
            "frames",
            json!({"expected": rounded(source), "measured": rounded(written)}),
        ),
        ("written", line),
        ("provenance", json!(done.provenance)),
    ]);
    if unmeasured {
        step.insert("reason".into(), json!("source_alpha_unmeasured"));
    }
    if !done.composite {
        let same = compare(written, source);
        step.insert("ok".into(), json!(same["ok"] == true && plane));
        step.insert("comparison".into(), same);
        return step;
    }
    step.insert("property".into(), json!("alpha_at_least_source"));
    let (Some(w), Some(s)) = (written, source) else {
        step.insert("ok".into(), json!(false));
        step.insert("comparison".into(), compared(false, None, None, None));
        return step;
    };
    let below;
    let opaque;
    let mut found = if w.per_frame.len() == s.per_frame.len() {
        let pairs = || w.per_frame.iter().zip(&s.per_frame);
        let missing: Vec<f64> = pairs().map(|(a, b)| b - a).collect();
        let k = worst(&missing);
        below = missing[k] > TOLERANCE;
        opaque = s.seen_through()
            && pairs()
                .filter(|(_, b)| **b < OPAQUE)
                .all(|(a, _)| *a >= OPAQUE);
        json!({"paired": true, "worst_delta": round_to(missing[k].max(0.0), 2), "worst_frame": k})
    } else {
        below = w.min < s.min - TOLERANCE;
        opaque = !w.seen_through() && s.seen_through();
        json!({"paired": false, "worst_delta": round_to((s.min - w.min).max(0.0), 2), "worst_frame": null})
    };
    let ok = plane && !below && !opaque;
    found["ok"] = json!(ok);
    let reason = match (opaque, below, plane) {
        (true, ..) => Some("opaque_everywhere"),
        (_, true, _) => Some("alpha_below_source"),
        (.., false) => Some("no_alpha_plane"),
        _ => None,
    };
    if let Some(r) = reason {
        step.insert("reason".into(), json!(r));
    }
    step.insert("comparison".into(), found);
    step.insert("ok".into(), json!(ok));
    step
}

/// The `alpha` step of a run nobody told to keep the alpha its source uses.
fn lost_step(output: &str, source: &Alpha) -> Map<String, Value> {
    let (line, plane, codec) = written_line(output);
    let written = if plane {
        stats(output, codec.as_deref())
    } else {
        None
    };
    let written = written.as_ref();
    let same = compare(written, source.stats());
    let ok = same["ok"] == true;
    let mut step = step_of(vec![
        ("step", json!("alpha")),
        ("property", json!("alpha_mean")),
        ("ok", json!(ok)),
        ("comparison", same),
        ("tolerance", json!(TOLERANCE)),
        ("expected", mean_of(source.stats())),
        (
            "measured",
            written.map_or(json!(255.0), |w| json!(round_to(w.mean, 2))),
        ),
        (
            "frames",
            json!({"expected": rounded(source.stats()), "measured": rounded(written)}),
        ),
        ("written", line),
        ("provenance", json!("input_premeasurement")),
    ]);
    if !ok {
        let unread = matches!(source, Alpha::Unmeasured) && plane;
        let reason = if unread {
            "source_alpha_unmeasured"
        } else {
            "alpha_dropped"
        };
        step.insert("reason".into(), json!(reason));
        step.insert("attribution".into(), json!("artifact"));
        step.insert(
            "hint".into(),
            json!("pass --keep-alpha to write an alpha line, or --drop-alpha when an opaque output is wanted"),
        );
    }
    step
}

/// report(): what a result says about the alpha, and the `alpha` step among its checks.
pub fn report(done: &Done, source: Option<&Alpha>, output: &str, extra: &mut Vec<(String, Value)>) {
    let measured = !output.is_empty() && !st().dry_run;
    let verified = |step: Map<String, Value>, extra: &mut Vec<(String, Value)>| match extra
        .iter_mut()
        .find(|(k, _)| k == "verification")
    {
        Some((_, Value::Array(all))) => all.push(Value::Object(step)),
        _ => extra.push(("verification".into(), json!([step]))),
    };
    if let Some(line) = done.line {
        extra.push(("alpha_mode".into(), json!(done.mode.unwrap_or("straight"))));
        extra.push(("alpha_codec".into(), json!(line.name)));
        if let Some(m) = done.source_mode {
            extra.push(("source_alpha_mode".into(), json!(m)));
        }
        if measured {
            let mut step = kept_step(output, source, done);
            if let Some(m) = done.source_mode {
                step.insert("source_alpha_mode".into(), json!(m));
            }
            verified(step, extra);
        }
        return;
    }
    let used = |s: &&Alpha| s.stats().is_none_or(Stats::seen_through);
    let Some(source) = source.filter(used).filter(|_| measured) else {
        return;
    };
    if done.dropped {
        note("the source's alpha channel was dropped (--drop-alpha): the output is opaque");
        extra.push(("alpha_dropped".into(), json!(true)));
        return;
    }
    let step = lost_step(output, source);
    let ok = step["ok"] == true;
    verified(step, extra);
    if !ok {
        extra.push(("alpha_dropped".into(), json!(true)));
        warn(
            "the source has an alpha channel and this output does not keep it: pass --keep-alpha to keep it, or --drop-alpha when an opaque output is wanted",
            "alpha_dropped",
            vec![],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(frames: &[f64]) -> Stats {
        Stats {
            mean: frames.iter().sum::<f64>() / frames.len() as f64,
            min: frames.iter().copied().fold(f64::INFINITY, f64::min),
            per_frame: frames.to_vec(),
        }
    }

    #[test]
    fn a_format_with_an_alpha_plane() {
        assert!(
            ["yuva420p", "gbrap16le", "ya8", "rgba64be", "argb"]
                .iter()
                .all(|p| in_pixels(p))
        );
        assert!(
            ["yuv420p", "gbrp", "yaml", "ya", "rgb24", ""]
                .iter()
                .all(|p| !in_pixels(p))
        );
    }

    #[test]
    fn frames_are_compared_one_by_one_where_there_are_as_many() {
        let (a, b) = (of(&[10.0, 20.0, 30.0]), of(&[10.0, 26.0, 31.0]));
        assert_eq!(
            compare(Some(&a), Some(&b)),
            json!({"ok": false, "paired": true, "worst_delta": 6.0, "worst_frame": 1})
        );
        let c = of(&[10.0, 21.0, 30.0, 20.0]);
        assert_eq!(compare(Some(&a), Some(&c))["paired"], false);
        assert_eq!(compare(Some(&a), None)["ok"], false);
    }
}
