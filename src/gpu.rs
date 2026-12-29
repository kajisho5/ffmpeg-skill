//! Encoding on the graphics chip: who asks for it (`--hw`, `--no-hw`, $FFMPEG_SKILL_HW, the house's
//! settings, a render or a batch for its steps), the encoder line that does it (VideoToolbox on Apple
//! Silicon, NVENC off macOS), the way back to the CPU where the chip refuses, and what a result says of it.

use crate::args::{Opt, Parsed, Val};
use crate::decision::{X264_PRESETS, bt709_tag_args, hdr_tag_args, truthy};
use crate::runner::ffmpeg_encoders;
use crate::state::{refuse, st};
use serde_json::{Map, Value, json};

const ENV: &str = "FFMPEG_SKILL_HW";
/// Set by a render or a batch for its steps: its own command line asked, not the machine's default.
const FORCED: &str = "_FFMPEG_SKILL_HW_EXPLICIT";
const HOUSE: &str = "FFMPEG_SKILL_ENCODE";
const ON: [&str; 4] = ["1", "true", "yes", "on"];
const OFF: [&str; 4] = ["0", "false", "no", "off"];

const BY_DEFAULT: &str = "the GPU encoder chosen by FFMPEG_SKILL_HW=1 (machine default; larger files than x264/x265 at matched quality: ~1.1-3.5x on VideoToolbox); rerun with --no-hw for a final deliverable";
const NOT_FOR_DELIVERY: &str = "FFMPEG_SKILL_HW=1 is not applied to export's delivery presets (a delivered file is where VideoToolbox's larger files cost most)";

/// The house's encoder settings, $FFMPEG_SKILL_ENCODE: `codec=h264,quality=18,preset=medium,hw=0,locked`.
#[derive(Default, Clone, Debug)]
struct House {
    codec: Option<String>,
    quality: Option<i64>,
    preset: Option<String>,
    hw: Option<bool>,
    locked: bool,
    /// What it decided in this call.
    applied: Vec<&'static str>,
}

/// What a step of this run, a tool of its own, said of the chip.
#[derive(Clone, Debug)]
struct Step {
    requested: bool,
    source: Value,
    fell_back: bool,
    quality: Option<String>,
}

#[derive(Default, Clone, Debug)]
pub struct Gpu {
    /// The encodes of this run go to the chip where it can take them.
    pub on: bool,
    /// Who asked: "flag" or "env".
    pub source: Option<&'static str>,
    pub notes: Vec<String>,
    /// Each line for the chip with the CPU's it stands in for.
    swaps: Vec<(Vec<String>, Vec<String>)>,
    fell_back: bool,
    retried: bool,
    /// $FFMPEG_SKILL_HW asked, and this tool's delivery presets do not take it.
    env_ignored: bool,
    steps: Vec<Step>,
    /// The CPU's encoders this build lacks, whose encodes ran on the chip unasked.
    unasked: Vec<String>,
    /// What the steps of this run are told in place of what the environment says: on or off, and
    /// whether a command line said so.
    told: Option<(bool, bool)>,
    house: Option<House>,
}

/// What the environment asks for, and whether a render's or a batch's command line put it there.
fn environment() -> (bool, bool) {
    let told = st().gpu.told;
    told.unwrap_or_else(|| {
        let word = std::env::var(ENV).unwrap_or_default();
        let on = ON.contains(&word.trim().to_lowercase().as_str());
        (on, std::env::var(FORCED).is_ok_and(|v| v == "1"))
    })
}

/// The variables a step of this run is started with.
pub fn child_env() -> Vec<(&'static str, String)> {
    let Some((on, forced)) = st().gpu.told else {
        return vec![];
    };
    let mut env = vec![(ENV, String::from(if on { "1" } else { "0" }))];
    if forced {
        env.push((FORCED, "1".into()));
    }
    env
}

fn house_words() -> String {
    std::env::var(HOUSE).unwrap_or_default().trim().to_string()
}

/// The same as a word at the end of a batch's key; nothing where every step encodes on the CPU.
pub fn cache_word() -> String {
    let (on, forced, house) = cache_facts();
    // the variable alone leaves export's delivery presets on the CPU; --hw puts them on the chip
    let chip = match (on, forced) {
        (false, _) => "",
        (true, true) => ":hw",
        (true, false) => ":hw-env",
    };
    match house.is_empty() {
        true => chip.into(),
        false => format!("{chip}:encode={house}"),
    }
}

/// What the steps that made one file said of the chip: the file's own `hw`, and the notes on its quality.
pub fn of_steps(
    docs: &[(String, Value)],
    encoder: Option<&str>,
    dry: bool,
) -> Option<(Value, Vec<String>)> {
    let mut g = Gpu::default();
    for (name, doc) in docs {
        g.absorb(name, doc);
    }
    if g.steps.is_empty() {
        return None;
    }
    let mut quality: Vec<String> = vec![];
    for note in g.steps.iter().filter_map(|s| s.quality.clone()) {
        if !quality.contains(&note) {
            quality.push(note);
        }
    }
    Some((g.report(encoder, dry), quality))
}

/// The part of a cache's key the steps' encoders hang on: a file of the chip is not the CPU's bytes.
pub fn cache_facts() -> (bool, bool, String) {
    let (on, forced) = environment();
    (on, forced, house_words())
}

fn read_house(text: &str) -> House {
    let mut house = House::default();
    for item in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (key, value) = item.split_once('=').unwrap_or((item, ""));
        let (key, value) = (key.trim().to_lowercase(), value.trim().to_lowercase());
        let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
        match key.as_str() {
            "locked" if value.is_empty() => house.locked = true,
            "codec" if crate::args::CODECS.contains(&value.as_str()) => house.codec = Some(value),
            "preset" if X264_PRESETS.contains(&value.as_str()) => house.preset = Some(value),
            "quality" if digits => house.quality = Some(value.parse().unwrap_or(i64::MAX)),
            "hw" if ON.contains(&value.as_str()) => house.hw = Some(true),
            "hw" if OFF.contains(&value.as_str()) => house.hw = Some(false),
            _ => refuse(
                "input",
                "encode_policy",
                format!(
                    "${HOUSE}: {} is not codec=h264|hevc|av1|prores, quality=N, preset=<x264 preset>, hw=0|1 or locked",
                    crate::py::repr(item)
                ),
                Some(format!("fix or unset ${HOUSE}")),
                json!({"entry": item}),
            ),
        }
    }
    house
}

/// The house's settings where this call says nothing; with `locked`, a call that says otherwise is refused.
fn keep_house(p: &mut Parsed, opts: &[Opt], takes_env: bool) -> Option<House> {
    let takes = |key: &str| {
        let own = |o: &&Opt| o.dest == key;
        opts.iter().find(own).is_some_and(|o| {
            key != "preset" || o.choices.as_deref().is_some_and(|c| c == X264_PRESETS)
        })
    };
    let text = house_words();
    if text.is_empty()
        || !["codec", "quality", "preset", "hw"]
            .iter()
            .any(|k| takes(k))
    {
        return None;
    }
    let mut house = read_house(&text);
    let hint = Some(format!("leave the flag out, or change ${HOUSE}"));
    let settings: Vec<(&'static str, Val)> = [
        ("codec", house.codec.clone().map(Val::Str)),
        ("quality", house.quality.map(|q| Val::Int(q.into()))),
        ("preset", house.preset.clone().map(Val::Str)),
        ("hw", house.hw.map(Val::Bool)),
    ]
    .into_iter()
    .filter_map(|(k, v)| Some((k, v?)))
    .filter(|(k, _)| takes(k))
    .collect();
    for (key, own) in settings {
        let given = p.given.contains(&key) || (key == "hw" && p.given.contains(&"no_hw"));
        if given {
            // --no-hw is the other of the pair: what `hw` holds is what was asked for
            let (asked, want) = (p.get(key).json(), own.json());
            if house.locked && asked != want {
                let flag = match (key, p.flag("hw")) {
                    ("hw", true) => "--hw".to_string(),
                    ("hw", false) => "--no-hw".to_string(),
                    _ => format!("--{key} {}", crate::py::py_str(&asked)),
                };
                let kept = match own {
                    Val::Bool(on) => i64::from(on).to_string(),
                    _ => crate::py::py_str(&want),
                };
                refuse(
                    "input",
                    "encode_policy",
                    format!("{flag} is not the house setting {key}={kept} (${HOUSE} is locked)"),
                    hint,
                    json!({"key": key, "asked": asked, "policy": want}),
                );
            }
            continue;
        }
        if let Val::Bool(on) = own {
            // a render or a batch that was asked on its own command line chose for its steps
            if !environment().1 {
                st().gpu.told = Some((on, false));
            }
            if !takes_env {
                continue;
            }
        } else {
            p.vals.insert(key, own);
        }
        house.applied.push(key);
    }
    if let Some(preset) = house.preset.as_ref().filter(|_| house.locked && st().fast) {
        refuse(
            "input",
            "encode_policy",
            format!("--fast replaces the house preset {preset} (${HOUSE} is locked)"),
            Some(format!("leave --fast out, or take preset out of ${HOUSE}")),
            json!({"key": "fast", "asked": true, "policy": preset}),
        );
    }
    Some(house)
}

/// apply_common(): what this call asks for. A tool that takes --codec follows the machine's default; an
/// export's delivery preset does not; a render and a batch, which encode nothing, tell their steps.
pub fn begin(p: &mut Parsed, opts: &[Opt]) {
    let has = |key: &str| opts.iter().any(|o| o.dest == key);
    let steps = matches!(crate::args::tool().as_str(), "render" | "batch");
    let takes_env = has("codec") && !steps;
    st().gpu = Gpu::default();
    let house = keep_house(p, opts, takes_env);
    let (env, forced) = environment();
    let mut s = st();
    let g = &mut s.gpu;
    g.house = house;
    if p.flag("hw") || p.flag("no_hw") {
        (g.on, g.source) = (p.flag("hw"), Some("flag"));
        if steps {
            g.told = Some((g.on, true));
        }
    } else if has("hw") && forced {
        (g.on, g.source) = (env, Some("flag"));
    } else if has("hw") && takes_env && env {
        (g.on, g.source) = (true, Some("env"));
    } else {
        g.env_ignored = has("hw") && env && !takes_env && !steps;
    }
}

/// The CRF scale brought to VideoToolbox's 1..100, by an approximate fit of SSIM.
fn vt_quality(codec: &str, crf: i64, hdr: bool) -> i64 {
    let (base, slope) = match (hdr, codec) {
        (true, _) => (63.0, 1.6),
        (false, "h264") => (75.0, 2.2),
        _ => (78.0, 2.0),
    };
    crate::py::round_int(base - slope * (crf - 18) as f64).clamp(1, 100)
}

fn own(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

/// Neither encoder writes the colour tags of its frames itself on every FFmpeg.
fn bt709_in_stream(codec: &str) -> Vec<String> {
    vec![
        "-bsf:v".into(),
        format!(
            "{codec}_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1"
        ),
    ]
}

fn nvenc_line(codec: &str, crf: i64, bt709: bool) -> Vec<String> {
    let cq = (crf + 1).min(51).to_string();
    let name = format!("{codec}_nvenc");
    let mut a = own(&[
        "-c:v", &name, "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", &cq, "-b:v", "0",
        "-pix_fmt", "yuv420p",
    ]);
    a.extend(match codec {
        "h264" => own(&["-profile:v", "high"]),
        _ => own(&["-tag:v", "hvc1"]),
    });
    a.extend(own(&["-movflags", "+faststart"]));
    if bt709 {
        a.extend(bt709_in_stream(codec));
    }
    a
}

fn videotoolbox_line(codec: &str, crf: i64, v: &Value, bt709: bool) -> Vec<String> {
    let hdr = truthy(&v["bt2020_or_hdr"]);
    let name = format!("{codec}_videotoolbox");
    if codec == "prores" {
        let mut a = own(&["-c:v", &name, "-profile:v", "hq", "-pix_fmt", "p210le"]);
        if hdr {
            a.extend(hdr_tag_args(v));
        }
        return a;
    }
    let q = vt_quality(codec, crf, hdr && codec == "hevc").to_string();
    let mut a = own(&["-c:v", &name, "-q:v", &q]);
    let faststart = own(&["-movflags", "+faststart"]);
    if codec == "h264" {
        a.extend(own(&["-profile:v", "high", "-pix_fmt", "yuv420p"]));
    } else if hdr {
        a.extend(own(&[
            "-profile:v",
            "main10",
            "-pix_fmt",
            "p010le",
            "-tag:v",
            "hvc1",
        ]));
        a.extend(hdr_tag_args(v));
        a.extend(faststart);
        return a;
    } else {
        a.extend(own(&["-pix_fmt", "yuv420p", "-tag:v", "hvc1"]));
    }
    a.extend(faststart);
    if bt709 {
        a.extend(bt709_in_stream(codec));
    }
    a
}

/// Off macOS the chip is asked through NVENC.
const NVENC: bool = !cfg!(target_os = "macos");

/// The chip's line for a codec; None, with a note of the reason, where the CPU keeps the job.
fn chip_line(codec: &str, crf: i64, meta: &Value, bt709: bool) -> Option<Vec<String>> {
    let v = &meta["video"];
    let hdr = truthy(&v["bt2020_or_hdr"]);
    let (family, codecs): (&str, &[&str]) = match NVENC {
        true => ("NVENC", &["h264", "hevc"]),
        false => ("VideoToolbox", &["h264", "hevc", "prores"]),
    };
    let name = format!("{codec}_{}", family.to_lowercase());
    let have = ffmpeg_encoders();
    let why = if !codecs.contains(&codec) {
        format!("no {family} encoder for {codec}")
    } else if NVENC && hdr {
        "NVENC writes 8-bit SDR here: an HDR or BT.2020 source keeps the CPU line".into()
    } else if !NVENC && !crate::os::apple_silicon() {
        "VideoToolbox constant-quality encoding needs Apple Silicon".into()
    } else if have.is_empty() {
        format!(
            "{name} could not be confirmed (this ffmpeg build's encoder list could not be read)"
        )
    } else if !have.contains(&name) {
        format!("this ffmpeg build has no {name}")
    } else {
        return Some(match NVENC {
            true => nvenc_line(codec, crf, bt709),
            false => videotoolbox_line(codec, crf, v, bt709),
        });
    };
    say(format!("{why}; encoded on the CPU"));
    None
}

fn say(note: String) {
    let mut s = st();
    if !s.gpu.notes.contains(&note) {
        s.gpu.notes.push(note);
    }
}

fn after<'a>(line: &'a [String], option: &str) -> Option<&'a str> {
    let at = line.iter().position(|a| a == option)?;
    line.get(at + 1).map(String::as_str)
}

/// The VideoToolbox encoder that runs unasked: on Apple Silicon, where this build lacks the CPU's.
fn in_place_of(cpu: &str) -> Option<&'static str> {
    let vt = match cpu {
        "libx264" => "h264_videotoolbox",
        "libx265" => "hevc_videotoolbox",
        _ => return None,
    };
    let asked = {
        let s = st();
        s.gpu.on || s.gpu.source == Some("flag")
    };
    if NVENC || asked || !crate::os::apple_silicon() {
        return None;
    }
    let have = ffmpeg_encoders();
    (!have.is_empty() && !have.contains(cpu) && have.contains(vt)).then_some(vt)
}

/// `chip` in place of `cpu`, remembered for the way back, or noted where nobody asked for it.
fn stands_in(chip: Vec<String>, cpu: Vec<String>, unasked: Option<&str>) -> Vec<String> {
    match unasked {
        Some(vt) => {
            let lacks = after(&cpu, "-c:v").unwrap_or("").to_string();
            say(format!(
                "{lacks} is not in this ffmpeg build, so this encode ran on {vt} (VideoToolbox) instead"
            ));
            let mut s = st();
            if !s.gpu.unasked.contains(&lacks) {
                s.gpu.unasked.push(lacks);
            }
        }
        None => st().gpu.swaps.push((chip.clone(), cpu)),
    }
    chip
}

/// An encoder line of the CPU, or the chip's in its place where that was asked for.
pub fn or_chip(codec: &str, crf: i64, meta: &Value, bt709: bool, cpu: Vec<String>) -> Vec<String> {
    let unasked = in_place_of(after(&cpu, "-c:v").unwrap_or(""));
    if !st().gpu.on && unasked.is_none() {
        return cpu;
    }
    match chip_line(codec, crf, meta, bt709) {
        Some(chip) => stands_in(chip, cpu, unasked),
        None => cpu,
    }
}

/// The same for the fixed line of a delivery preset: its codec, its CRF and its rate are kept.
pub fn or_chip_for_preset(video: Vec<String>, meta: &Value, bt709: bool) -> Vec<String> {
    let encoder = after(&video, "-c:v").unwrap_or("").to_string();
    let codec = match encoder.as_str() {
        "libx264" => "h264",
        "libx265" => "hevc",
        "prores_ks" => "prores",
        _ => return video,
    };
    let unasked = in_place_of(&encoder);
    if !st().gpu.on && unasked.is_none() {
        return video;
    }
    let crf = after(&video, "-crf").and_then(|c| c.parse().ok());
    let source = if codec == "prores" {
        meta
    } else {
        &Value::Null
    };
    let Some(mut chip) = chip_line(codec, crf.unwrap_or(18), source, bt709) else {
        return video;
    };
    without_movflags(&mut chip);
    if let Some(rate) = after(&video, "-r") {
        chip.extend(own(&["-r", rate]));
    }
    let mut cpu = video;
    if bt709 && unasked.is_none() {
        cpu.extend(bt709_tag_args(&encoder));
    }
    stands_in(chip, cpu, unasked)
}

/// A line without its -movflags: export writes its own.
pub fn without_movflags(line: &mut Vec<String>) {
    while let Some(i) = line.iter().position(|a| a == "-movflags") {
        line.drain(i..(i + 2).min(line.len()));
    }
}

/// The last line for the chip was changed after it was made: the way back is found by the new one.
pub fn line_changed(before: &[String], now: &[String]) {
    if let Some((chip, cpu)) = st().gpu.swaps.last_mut().filter(|(c, _)| c == before) {
        *chip = now.to_vec();
        without_movflags(cpu);
    }
}

/// The chip's family an encoder is of.
pub fn family(encoder: &str) -> Option<&'static str> {
    match encoder.rsplit('_').next() {
        Some("videotoolbox") => Some("VideoToolbox"),
        Some("nvenc") => Some("NVENC"),
        _ => None,
    }
}

/// The picture's encoder in a command, its last where it names several.
fn encoder_of(cmd: &[String]) -> Option<&str> {
    let named = |w: &&[String]| matches!(w[0].as_str(), "-c:v" | "-vcodec" | "-codec:v");
    cmd.windows(2).rfind(named).map(|w| w[1].as_str())
}

/// The command with every line for the chip put back to the CPU's; None where it holds none.
pub fn on_cpu(cmd: &[String]) -> Option<Vec<String>> {
    let swaps = st().gpu.swaps.clone();
    let mut out = cmd.to_vec();
    for (chip, cpu) in swaps {
        let at = out.windows(chip.len()).position(|w| w == chip);
        if let Some(i) = at {
            out.splice(i..i + chip.len(), cpu);
        }
    }
    (out != cmd).then_some(out)
}

const ENCODERS: [&str; 5] = [
    "h264_videotoolbox",
    "hevc_videotoolbox",
    "prores_videotoolbox",
    "h264_nvenc",
    "hevc_nvenc",
];
/// What the encoder says itself when it gets no session of the chip.
const NO_SESSION: [&str; 8] = [
    "create compression session",
    "prepare encoder",
    "encode frame",
    "encoding frame",
    "nvenc api version",
    "openencodesessionex failed",
    "no capable devices found",
    "cannot load libcuda",
];
/// What it says of an option it leaves out, and goes on.
const GOES_ON: [&str; 7] = [
    "profile/level",
    "entropy",
    "frames_before",
    "frames_after",
    "realtime",
    "pixel aspect",
    "aspect ratio",
];

/// `[h264_nvenc @ 0x55...]`: a line the encoder wrote itself.
fn says_the_encoder(line: &str) -> bool {
    ENCODERS.iter().any(|e| {
        let at = line.find(&format!("[{e} @ "));
        at.is_some_and(|i| line[i..].contains(']'))
    })
}

/// `[vost#0:0/...`: a line about one stream of the output.
fn names_a_stream(line: &str) -> bool {
    line.match_indices("ost#").any(|(i, _)| {
        let before = &line.as_bytes()[..i];
        let numbers = line[i + 4..].split(|c: char| !c.is_ascii_digit() && c != ':');
        let numbers = numbers.take(1).any(|n| {
            let mut parts = n.split(':');
            let mut digits = || parts.next().is_some_and(|p| !p.is_empty());
            digits() && digits()
        });
        numbers && matches!(before, [.., b'[', kind] if kind.is_ascii_lowercase())
    })
}

/// The error of the chip in what ffmpeg wrote: its encoder could not be opened, or got no session. None
/// where it names none: the cause is elsewhere, and the CPU would meet it too.
fn refusal(stderr: &str) -> Option<String> {
    let holds = |line: &str, words: &[&str]| {
        let low = line.to_lowercase();
        words.iter().any(|w| low.contains(w))
    };
    let lines: Vec<&str> = stderr.lines().map(str::trim).collect();
    let its_own = || lines.iter().copied().filter(|l| says_the_encoder(l));
    let fatal = its_own().rfind(|l| !holds(l, &GOES_ON));
    let not_opened = || {
        lines.iter().copied().find_map(|l| {
            if !l.contains("Error while opening encoder") {
                None
            } else if holds(l, &ENCODERS) {
                Some(fatal.unwrap_or(l))
            } else {
                fatal.filter(|_| !names_a_stream(l))
            }
        })
    };
    let found = its_own()
        .find(|l| holds(l, &NO_SESSION))
        .or_else(not_opened)?;
    // the address an encoder's context was at says nothing
    let mut said = String::new();
    for (k, part) in found.split(" @ 0x").enumerate() {
        let part = match k {
            0 => part,
            _ => part.trim_start_matches(|c: char| c.is_ascii_hexdigit()),
        };
        said.push_str(part);
    }
    Some(said.chars().take(200).collect())
}

/// Why the chip refused a command that can be put back to the CPU, and the command that does.
pub fn way_back(cmd: &[String], stderr: &str) -> Option<(String, Vec<String>)> {
    let cpu = on_cpu(cmd)?;
    let why = refusal(stderr)?;
    let family = encoder_of(cmd).and_then(family).unwrap_or("VideoToolbox");
    Some((format!("{family} refused the encode: {why}"), cpu))
}

/// How the CPU's turn went, in place of what was said of it before.
pub fn retried(reason: &str, ok: bool) {
    let mut s = st();
    let g = &mut s.gpu;
    g.notes.retain(|n| !n.starts_with(reason));
    let went = match ok {
        true => "; re-encoded on the CPU",
        false => "; the CPU retry failed too",
    };
    g.notes.push(format!("{reason}{went}"));
    g.fell_back |= ok;
    g.retried = true;
}

/// What a failed command's message and document add of the encoder it ran.
pub fn of_failure(cmd: &[String], stderr: &str) -> Option<(String, Vec<(String, Value)>)> {
    let (g, dry) = {
        let s = st();
        (s.gpu.clone(), s.dry_run)
    };
    let encoder = encoder_of(cmd).filter(|_| g.on || !g.unasked.is_empty())?;
    let on_chip = family(encoder);
    let asked = g
        .swaps
        .iter()
        .find_map(|(c, _)| encoder_of(c).and_then(family));
    let name = on_chip.or(asked).unwrap_or("VideoToolbox");
    let why = on_chip.and_then(|_| refusal(stderr));
    let what = match (on_chip, &why) {
        (None, _) if g.retried => {
            format!(" (video encoder {encoder}, the CPU retry after {name} refused the job)")
        }
        (Some(_), None) => format!(
            " (video encoder {encoder}; not retried on the CPU: ffmpeg reported no {name} error)"
        ),
        _ => format!(" (video encoder {encoder})"),
    };
    let mut report = g.report(Some(encoder), dry);
    if on_chip.is_some() {
        let because = match why {
            None => "ffmpeg reported no encoder-open or compression-session error, so the cause is not the GPU (see the message)".to_string(),
            Some(w) => format!("{name} refused it ({w}) and no CPU encoder line was recorded to retry with"),
        };
        let notes = report["notes"].as_array_mut();
        notes.into_iter().for_each(|n| {
            n.push(json!(format!(
                "the {name} encode failed and was not retried on the CPU: {because}"
            )))
        });
    }
    let extra = vec![
        ("encoder".to_string(), json!(encoder)),
        ("hw".to_string(), report),
    ];
    Some((what, extra))
}

fn number_after(line: &str, option: &str) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    let found = words.windows(2).find(|w| w[0] == option);
    let digits = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    found
        .filter(|w| digits(w[1]))
        .map_or_else(String::new, |w| format!(" {option} {}", w[1]))
}

/// What the chip's quality setting is worth beside the CPU's.
fn quality_note(encoder: &str, line: &str, no_cpu_encoder: bool) -> Option<String> {
    let family = family(encoder)?;
    if family == "NVENC" {
        return Some(format!(
            "{encoder}{} is not CRF-equivalent: --quality (or the preset's CRF) is set as NVENC's constant quality at CRF+1, so size and detail differ from the x264/x265 encode (one clip measured: 1.28x the bytes at SSIM 0.990 against 0.988); `verified` covers the output's measured properties, not quality parity with the CPU encode; --no-hw for the CRF encode",
            number_after(line, "-cq")
        ));
    }
    if encoder == "prores_videotoolbox" {
        return Some("prores_videotoolbox is not prores_ks: the same 422 HQ profile from a different encoder, so size and detail differ from the CPU encode; `verified` covers the output's measured properties, not parity with the CPU encode; --no-hw for prores_ks".into());
    }
    let way = if no_cpu_encoder {
        ""
    } else {
        "; --no-hw for the CRF encode"
    };
    Some(format!(
        "{encoder}{} is not CRF-equivalent: --quality (or the preset's CRF) is mapped to -q:v by an approximate SSIM fit, so size and detail differ from the x264/x265 encode (~1.1-3.5x the bytes at matched SSIM); `verified` covers the output's measured properties, not quality parity with the CPU encode{way}",
        number_after(line, "-q:v")
    ))
}

/// (the last encoder a document's commands name, its command line)
fn ran(doc: &Value) -> (String, String) {
    let lines: Vec<String> = doc["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .map(crate::py::py_str)
        .collect();
    let (encoder, line) = crate::emit::video_encoders(&lines);
    (encoder.unwrap_or_default(), line.unwrap_or_default())
}

/// The notes of a step's document that are about the chip alone: its `hw` says them.
fn notes_of_chip(doc: &Value) -> Vec<String> {
    let said = doc["hw"]["notes"].as_array().into_iter().flatten();
    let mut out: Vec<String> = said.map(crate::py::py_str).collect();
    let (encoder, line) = ran(doc);
    out.extend(
        [false, true]
            .iter()
            .filter_map(|b| quality_note(&encoder, &line, *b)),
    );
    out
}

/// Whether a step's note is one its `hw` says as well.
pub fn is_of_chip(doc: &Value, note: &str) -> bool {
    let own = notes_of_chip(doc);
    note.ends_with(BY_DEFAULT)
        || own
            .iter()
            .any(|h| h == note || note.ends_with(&format!(": {h}")))
}

impl Gpu {
    /// Limit only x264, including a saved CPU retry if the chip refuses a proxy.
    pub(crate) fn single_thread_x264(&mut self, line: &mut Vec<String>) {
        let cpu = match self.swaps.last_mut() {
            Some((chip, cpu)) if line.starts_with(chip) => cpu,
            _ => line,
        };
        if encoder_of(cpu) == Some("libx264") {
            cpu.extend(own(&["-threads:v", "1"]));
        }
    }

    /// Whether a result has anything to say of the chip.
    pub fn concerned(&self) -> bool {
        self.on || self.env_ignored || !self.steps.is_empty() || !self.unasked.is_empty()
    }

    /// `hw` of a result: asked for or not and by whom, used or not, fallen back or not, and why.
    pub fn report(&self, encoder: Option<&str>, dry: bool) -> Value {
        let requested = self.on || self.steps.iter().any(|s| s.requested);
        let of_step = self.steps.iter().find(|s| s.requested).map(|s| &s.source);
        let mut source = match self.on {
            true => json!(self.source),
            false => of_step.cloned().unwrap_or_default(),
        };
        if !requested && self.env_ignored {
            source = json!("env");
        }
        if !requested && !self.unasked.is_empty() {
            source = json!("auto");
        }
        if !truthy(&source) {
            let any = self.steps.iter().map(|s| &s.source).find(|s| truthy(s));
            source = any.cloned().unwrap_or_default();
        }
        let on_chip = encoder.is_some_and(|e| family(e).is_some());
        let mut notes = self.notes.clone();
        if on_chip && source == "env" && !notes.iter().any(|n| n.ends_with(BY_DEFAULT)) {
            notes.push(BY_DEFAULT.into());
        }
        if self.env_ignored && !on_chip && encoder.is_some_and(|e| e != "copy") {
            let way = match !NVENC && crate::os::apple_silicon() {
                true => "; pass --hw to put this export on the GPU",
                false => "",
            };
            notes.push(format!("{NOT_FOR_DELIVERY}{way}"));
        }
        json!({
            "requested": requested, "source": source,
            "used": encoder.filter(|_| !dry).map(|_| on_chip),
            "fallback": self.fell_back || self.steps.iter().any(|s| s.fell_back), "notes": notes,
        })
    }

    /// What a step said of the chip, taken into this run's own.
    pub fn absorb(&mut self, step: &str, doc: &Value) {
        let hw = &doc["hw"];
        if !hw.is_object() {
            return;
        }
        for note in hw["notes"].as_array().into_iter().flatten() {
            let note = crate::py::py_str(note);
            let said = |n: &String| *n == note || n.ends_with(&format!(": {note}"));
            if !self.notes.iter().any(said) {
                self.notes.push(format!("{step}: {note}"));
            }
        }
        let (encoder, line) = ran(doc);
        let quality = truthy(&hw["used"])
            .then(|| quality_note(&encoder, &line, hw["source"] == "auto"))
            .flatten();
        self.steps.push(Step {
            requested: truthy(&hw["requested"]),
            source: hw["source"].clone(),
            fell_back: truthy(&hw["fallback"]),
            quality,
        });
    }

    /// The notes of the result itself: how the chip's quality compares, once for each way it is said.
    pub fn quality_notes(&self, encoder: &str, line: &str) -> Vec<String> {
        let cpu = match encoder {
            "h264_videotoolbox" => "libx264",
            "hevc_videotoolbox" => "libx265",
            _ => "",
        };
        let unasked = self.unasked.iter().any(|u| u == cpu);
        let mut out: Vec<String> = quality_note(encoder, line, unasked).into_iter().collect();
        for note in self.steps.iter().filter_map(|s| s.quality.clone()) {
            if !out.contains(&note) {
                out.push(note);
            }
        }
        out
    }

    /// `encode.policy`: the house's settings and which of them decided here.
    pub fn policy(&self) -> Value {
        match &self.house {
            Some(h) => json!({"locked": h.locked, "applied": h.applied}),
            None => Value::Null,
        }
    }
}

/// The document of a run ffmpeg ended: the encoder it was on, and what became of the chip.
pub fn on_failure(doc: &mut Map<String, Value>, commands: &[String]) {
    let (g, dry) = {
        let s = st();
        (s.gpu.clone(), s.dry_run)
    };
    if doc.contains_key("hw") || !g.concerned() {
        return;
    }
    let named = doc.get("encoder").and_then(Value::as_str).map(String::from);
    let encoder = named.or_else(|| crate::emit::video_encoders(commands).0);
    if let Some(e) = encoder.as_ref().filter(|_| !doc.contains_key("encoder")) {
        doc.insert("encoder".into(), json!(e));
    }
    doc.insert("hw".into(), g.report(encoder.as_deref(), dry));
}

/// `--hw` asked, and the line with an alpha plane is the CPU's: no encoder of the chip keeps it.
pub fn note_alpha(name: &str) {
    if st().gpu.on {
        crate::state::note(format!(
            "--hw: --alpha-codec {name} stays on the CPU (no VideoToolbox encoder writes it with its alpha)"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeatable_proxies_limit_the_saved_x264_retry_only() {
        for (chip, cpu) in [
            ("h264_nvenc", "libx264"),
            ("h264_videotoolbox", "libx264"),
            ("hevc_nvenc", "libx265"),
        ] {
            let mut gpu = Gpu::default();
            let mut line = own(&["-c:v", chip]);
            gpu.swaps.push((line.clone(), own(&["-c:v", cpu])));
            line.extend(own(&["-colorspace", "bt709"]));
            let original = line.clone();
            gpu.single_thread_x264(&mut line);
            assert_eq!(line, original);
            assert_eq!(
                after(&gpu.swaps[0].1, "-threads:v"),
                (cpu == "libx264").then_some("1")
            );
        }
    }

    #[test]
    fn the_chip_refuses_in_its_own_words_or_not_at_all() {
        let nvenc = "[h264_nvenc @ 0x55d0c0ffee] Cannot load libcuda.so.1\n[vost#0:0/h264_nvenc @ 0x55d1] Error while opening encoder - maybe incorrect parameters";
        assert_eq!(
            refusal(nvenc).unwrap(),
            "[h264_nvenc] Cannot load libcuda.so.1"
        );
        // an option the encoder leaves out is no refusal, and the sound's encoder is not the chip's
        let sound = "[h264_videotoolbox @ 0x7f] Profile/level not supported\n[aost#0:1/aac @ 0x7f] Error while opening encoder";
        assert_eq!(refusal(sound), None);
        let old = "[h264_videotoolbox @ 0x7f] Error: cannot do it\nError while opening encoder for output stream #0:0";
        assert_eq!(
            refusal(old).unwrap(),
            "[h264_videotoolbox] Error: cannot do it"
        );
        assert_eq!(refusal("out.mp4: No space left on device"), None);
    }

    #[test]
    fn the_quality_of_each_encoder_follows_the_crf() {
        assert_eq!(vt_quality("h264", 18, false), 75);
        assert_eq!(vt_quality("h264", 23, false), 64);
        assert_eq!(vt_quality("hevc", 28, true), 47);
        assert_eq!(vt_quality("h264", 51, false), 2);
        let line = nvenc_line("hevc", 51, true).join(" ");
        assert!(line.contains("-cq 51 ") && line.contains("-tag:v hvc1"));
    }

    #[test]
    fn the_house_says_what_a_call_does_not() {
        let house = read_house(" codec=HEVC, quality=20 ,hw=off,locked");
        assert_eq!(house.codec.as_deref(), Some("hevc"));
        assert_eq!((house.quality, house.hw), (Some(20), Some(false)));
        assert!(house.locked && house.preset.is_none());
    }
}
