//! render --export-timeline: a project's cut as an editor timeline (EDL, FCPXML, XMEML, OTIO), a port
//! of ffmpeg-skill's `_common/timeline.py`. Nothing is encoded: clips (in/out, speed), the
//! transition as a centred cross dissolve, the music bed, chapters as markers, and for XMEML the
//! image, logo and video overlays on their own tracks; everything else is named in `not_exported`.
//! Fractions are exact and held in 128 bits: a value whose arithmetic does not fit is refused.

use crate::analysis::display_size;
use crate::brand::{number_of, type_name};
use crate::clock::{TimeErr, read_time};
use crate::decision::{
    Frac, drop_frame, exact_rate_opt, frac_of_f64, frame_window, limit_denominator,
    start_tc_frames, stream_starts, tc_label, tc_text, truthy,
};
use crate::fitting::{aspect_ratio, frame_size, g_prec, json_repr};
use crate::platforms::{frame_and_safe, resolve};
use crate::py::{g, path_stem, round_int};
use crate::runner::{abspath, basename};
use crate::stage::py_text;
use crate::state::{die, parse_py_float, parse_py_int};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

pub type Res<T> = Result<T, String>;

const FCP_709: &str = "1-1-1 (Rec. 709)";

/// The format a file name asks for.
pub fn format_of(ext: &str) -> Option<&'static str> {
    Some(match ext {
        ".edl" => "edl",
        ".fcpxml" => "fcpxml",
        ".xml" => "xmeml",
        ".otio" => "otio",
        _ => return None,
    })
}

const NOT_EXPORTED: [(&str, &str); 11] = [
    (
        "silence",
        "the silence cut (ffmpeg-skill render measures it at render time; the timeline keeps the clips whole)",
    ),
    (
        "captions",
        "captions (burn them with ffmpeg-skill render, or import the .srt into the editor)",
    ),
    (
        "graphics",
        "graphics (titles, lower thirds, social templates)",
    ),
    (
        "overlays",
        "overlays (logos, images, text and video layers)",
    ),
    (
        "fit",
        "fit / reframe to the delivery aspect (set the sequence frame in the editor)",
    ),
    ("audiogram", "the audiogram picture"),
    ("loudness", "loudness normalisation"),
    (
        "export",
        "the export preset (the editor's own export decides the delivery)",
    ),
    ("check", "the platform check"),
    ("brand", "brand styles"),
    (
        "snap",
        "beat snapping (the timeline uses the project's in/out as written, before any snap)",
    ),
];

const AUDIO_NOT_EXPORTED: [&str; 20] = [
    "replace",
    "voice",
    "denoise",
    "duck",
    "duck_amount",
    "duck_threshold",
    "duck_attack",
    "duck_release",
    "gain",
    "stereo",
    "mono",
    "downmix",
    "stereo_widen",
    "effects",
    "effects_volume",
    "stems",
    "music_volume",
    "fade_in",
    "fade_out",
    "music_fade_out",
];

const OVERLAY_POS: [&str; 9] = [
    "top-left",
    "top",
    "top-right",
    "left",
    "center",
    "right",
    "bottom-left",
    "bottom",
    "bottom-right",
];

// ---- exact fractions ---------------------------------------------------------------------------

fn overflow() -> ! {
    die(
        "a time or a speed of this project is written too fine to be counted exactly: round it to a few decimals",
    )
}

fn mul(a: i128, b: i128) -> i128 {
    a.checked_mul(b).unwrap_or_else(|| overflow())
}

fn norm(n: i128, d: i128) -> Frac {
    let (mut a, mut b) = (n.abs(), d.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let k = a.max(1) * if d < 0 { -1 } else { 1 };
    (n / k, d / k)
}

fn fadd(a: Frac, b: Frac) -> Frac {
    let n = mul(a.0, b.1)
        .checked_add(mul(b.0, a.1))
        .unwrap_or_else(|| overflow());
    norm(n, mul(a.1, b.1))
}

fn fsub(a: Frac, b: Frac) -> Frac {
    fadd(a, (-b.0, b.1))
}

fn fmul(a: Frac, b: Frac) -> Frac {
    // reduced crosswise first, so a product that fits is not lost on the way
    let (x, y) = (norm(a.0, b.1), norm(b.0, a.1));
    norm(mul(x.0, y.0), mul(x.1, y.1))
}

fn fdiv(a: Frac, b: Frac) -> Frac {
    if b.0 == 0 {
        die("a speed or a frame rate in the timeline is 0");
    }
    fmul(a, norm(b.1, b.0))
}

fn int(n: i128) -> Frac {
    (n, 1)
}

fn floor(f: Frac) -> i128 {
    f.0.div_euclid(f.1)
}

/// floor(x + 1/2): how a count of frames is rounded here.
fn half_up(f: Frac) -> i128 {
    floor(fadd(f, (1, 2)))
}

fn ceil(f: Frac) -> i128 {
    -((-f.0).div_euclid(f.1))
}

fn gt(a: Frac, b: Frac) -> bool {
    mul(a.0, b.1) > mul(b.0, a.1)
}

fn float(f: Frac) -> f64 {
    f.0 as f64 / f.1 as f64
}

fn fabs(f: Frac) -> Frac {
    (f.0.abs(), f.1)
}

fn seconds_frac(x: f64) -> Frac {
    if x.abs() > 1e18 {
        overflow()
    }
    limit_denominator(frac_of_f64(x), 1_000_000)
}

// ---- reading the project -----------------------------------------------------------------------

fn exact_rate(fps: f64) -> Res<Frac> {
    exact_rate_opt(fps).ok_or_else(|| {
        format!(
            "frame rate {} is not usable for a timeline",
            crate::py_float(fps)
        )
    })
}

fn number(value: &Value, what: &str, low: Option<f64>, inclusive: bool) -> Res<f64> {
    let n = match value {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(s) => parse_py_float(s).unwrap_or(f64::NAN),
        _ => f64::NAN,
    };
    if !n.is_finite() {
        return Err(format!("{what}: {} is not a number", json_repr(value)));
    }
    if let Some(low) = low
        && (if inclusive { n < low } else { n <= low })
    {
        let word = if low == 0.0 && inclusive {
            "non-negative"
        } else {
            "positive"
        };
        return Err(format!("{what} must be {word}, got {}", json_repr(value)));
    }
    Ok(n)
}

fn seconds(value: &Value, what: &str, fps: Option<f64>) -> Res<f64> {
    match read_time(&py_text(value), fps) {
        Ok(s) if s.is_finite() => Ok(s),
        Ok(_) => Err(format!("{what}: {} is not a time", json_repr(value))),
        Err(TimeErr::MissingFps(m)) => Err(format!("{what}: {m}")),
        Err(TimeErr::Bad(m) | TimeErr::Field(m)) => Err(format!(
            "{what}: {m} (use seconds, mm:ss, hh:mm:ss.ms, or hh:mm:ss:ff at the source's fps or with an explicit @fps suffix)"
        )),
    }
}

fn picture(meta: &Value) -> Option<(i64, i64)> {
    if !truthy(&meta["video"]) {
        return None;
    }
    let (w, h) = display_size(&meta["video"]);
    (w != 0 && h != 0).then_some((w, h))
}

#[derive(Clone)]
struct Clip {
    index: usize,
    src: String,
    name: String,
    src_in: i128,
    speed: f64,
    in_seconds: Frac,
    rate: Frac,
    tc_start: i128,
    timecode: Value,
    drop: bool,
    length: i128,
    media_frames: i128,
    media_seconds: Frac,
    has_video: bool,
    has_audio: bool,
    picture: Option<(i64, i64)>,
    fps: Option<f64>,
    reframed: bool,
    trc: Value,
    trim_head: i128,
    trim_tail: i128,
    visible: i128,
    record_in: i128,
}

impl Clip {
    fn sp(&self) -> Frac {
        frac_of_f64(self.speed)
    }
    fn retimed(&self) -> bool {
        (self.speed - 1.0).abs() > 1e-6
    }
    fn tc_seconds(&self) -> Frac {
        fdiv(int(self.tc_start), self.rate)
    }
    /// The source frame its visible part starts on.
    fn visible_in(&self) -> i128 {
        self.src_in + half_up(fmul(int(self.trim_head), self.sp()))
    }
}

struct Music {
    src: String,
    name: String,
    length: i128,
    media_frames: i128,
}

/// A media file as XMEML's <file> states it: a clip's, an overlay's or the music's.
struct Media<'a> {
    src: &'a str,
    name: &'a str,
    rate: Frac,
    timecode: &'a Value,
    media_frames: i128,
    media_seconds: Option<Frac>,
    has_video: bool,
    has_audio: bool,
    picture: Option<(i64, i64)>,
}

struct Layer {
    src: String,
    name: String,
    start: i128,
    end: i128,
    source_in: i128,
    source_out: i128,
    media_frames: i128,
    media_seconds: Frac,
    rate: Frac,
    timecode: Value,
    has_audio: bool,
    picture: Option<(i64, i64)>,
    scale_pct: Option<f64>,
    center: Option<(f64, f64)>,
    opacity: f64,
}

pub struct Timeline<'a> {
    name: String,
    rate: Frac,
    pub rate_source: String,
    width: i64,
    height: i64,
    fit: String,
    reframed: Vec<String>,
    clips: Vec<Clip>,
    transition: String,
    d: i128,
    music: Option<Music>,
    markers: Vec<(i128, String)>,
    total: i128,
    notes: Vec<String>,
    not_exported: Vec<String>,
    overlays_in: Value,
    probes: &'a HashMap<String, Value>,
    rel: &'a dyn Fn(&str) -> String,
    brand: Option<&'a Value>,
    template_platform: String,
}

fn side(v: &Value, key: &str) -> Res<Option<i64>> {
    if v.is_null() {
        return Ok(None);
    }
    let n = number(v, &format!("frame.{key}"), None, true)?.trunc();
    if n > 1e9 {
        die(format!(
            "frame.{key} is {n:e} pixels, more than any picture has"
        ));
    }
    Ok(Some(n as i64))
}

/// timeline.build(): the editor-neutral timeline, every time in frames at its rate.
pub fn build<'a>(
    proj: &Value,
    probes: &'a HashMap<String, Value>,
    rel: &'a dyn Fn(&str) -> String,
    brand: Option<&'a Value>,
) -> Res<Timeline<'a>> {
    let none = vec![];
    let clips_in = proj["clips"].as_array().unwrap_or(&none);
    if clips_in.is_empty() {
        return Err("project.clips is empty".into());
    }
    let src_of = |c: &Value| rel(&py_text(&c["src"]));
    let frame = &proj["frame"];
    let first = &probes[&src_of(&clips_in[0])];
    let frame_fps = match &frame["fps"] {
        Value::Null => None,
        v => Some(number(v, "frame.fps", Some(0.0), false)?),
    };
    let fps = frame_fps
        .or(first["video"]["fps"].as_f64())
        .filter(|f| *f != 0.0);
    let Some(fps) = fps else {
        return Err(
            "no frame rate: the first clip has no video stream and project.frame.fps is not set"
                .into(),
        );
    };
    let rate = exact_rate(fps)?;
    let aspect = &frame["aspect"];
    let ratio = if truthy(aspect) {
        let r = aspect_ratio(&py_text(aspect));
        if r.is_none() {
            return Err(format!(
                "frame.aspect {}: use W:H with whole numbers, like 16:9 (ffmpeg-skill fit refuses it too)",
                json_repr(aspect)
            ));
        }
        r
    } else {
        None
    };
    let (want_w, want_h) = (
        side(&frame["width"], "width")?,
        side(&frame["height"], "height")?,
    );
    if want_w.is_some_and(|w| w <= 0) || want_h.is_some_and(|h| h <= 0) {
        return Err(format!(
            "frame width/height must be positive, got {} x {}",
            crate::fitting::json_said(&frame["width"]),
            crate::fitting::json_said(&frame["height"])
        ));
    }
    let (src_w, src_h) = picture(first).unwrap_or((1920, 1080));
    let fit = if truthy(&frame["fit"]) {
        py_text(&frame["fit"])
    } else {
        "pad".into()
    };
    let (width, height) = if ratio.is_none()
        && want_w.is_none()
        && want_h.is_none()
        && !(fit == "crop" && clips_in.len() > 1)
    {
        (src_w, src_h)
    } else {
        frame_size(ratio, want_w, want_h, src_w, src_h)
    };
    if !["pad", "crop", "blur"].contains(&fit.as_str()) {
        return Err(format!(
            "frame.fit {}: use pad, crop or blur (fit's --fit)",
            json_repr(&frame["fit"])
        ));
    }
    let fr = |s: f64| half_up(fmul(seconds_frac(s), rate));

    let trans = &proj["transition"];
    let t_type = if clips_in.len() > 1 {
        trans.get("type").map_or("fade".into(), py_text)
    } else {
        "none".to_string()
    };
    let d = if t_type == "none" {
        0
    } else {
        let v = trans.get("duration").cloned().unwrap_or(json!(0.5));
        fr(number(&v, "transition.duration", Some(0.0), true)?)
    };
    let mut notes: Vec<String> = vec![];
    if d != 0 && t_type != "fade" {
        notes.push(format!("transition \"{t_type}\" is exported as a cross dissolve: editors do not share xfade's other patterns"));
    }

    let mut clips: Vec<Clip> = vec![];
    let mut reframed: Vec<String> = vec![];
    for (i, c) in clips_in.iter().enumerate() {
        let src = src_of(c);
        let name = basename(&src);
        let meta = &probes[&src];
        let dur = meta["duration"].as_f64().unwrap_or(0.0);
        let clip_fps = meta["video"]["fps"].as_f64();
        let start = match &c["in"] {
            Value::Null => 0.0,
            v => seconds(v, &format!("clips[{i}].in"), clip_fps)?,
        };
        if start < 0.0 {
            return Err(format!(
                "clips[{i}].in must not be negative, got {}",
                json_repr(&c["in"])
            ));
        }
        let mut end = match &c["out"] {
            Value::Null => dur,
            v => seconds(v, &format!("clips[{i}].out"), clip_fps)?,
        };
        if dur > 0.0 && start >= dur {
            return Err(format!(
                "clips[{i}].in ({}s) is at or past the end of {name} ({dur:.3}s)",
                g(start)
            ));
        }
        if dur > 0.0 {
            if end > dur + 1e-6 {
                notes.push(format!(
                    "clips[{i}].out ({}s) is past the end of {name} ({dur:.3}s): the clip ends at the media's end, as the render cuts it",
                    g(end)
                ));
            }
            end = end.min(dur);
        }
        if end <= start {
            return Err(format!(
                "clip {i}: out ({}) is not after in ({})",
                g(end),
                g(start)
            ));
        }
        let speed = match &c["speed"] {
            Value::Null => 1.0,
            v => number(v, &format!("clips[{i}].speed"), Some(0.0), true)?,
        };
        let speed = if speed == 0.0 { 1.0 } else { speed };
        if !(1e-6..=1e9).contains(&speed) {
            overflow()
        }
        let pic = picture(meta);
        let reframe = pic.is_some_and(|(w, h)| {
            gt(
                fabs(fsub(
                    norm(w as i128, h as i128),
                    norm(width as i128, height as i128),
                )),
                (1, 100),
            )
        });
        if reframe && !reframed.contains(&name) {
            reframed.push(name.clone());
        }
        let (src_in, src_out) = (fr(start), fr(end));
        let clip_rate = match clip_fps.filter(|f| *f != 0.0) {
            Some(f) => exact_rate(f)?,
            None => rate,
        };
        let tc = meta["timecode"].clone();
        clips.push(Clip {
            index: i,
            src: abspath(&src),
            name,
            src_in,
            speed,
            in_seconds: seconds_frac(start),
            rate: clip_rate,
            tc_start: start_tc_frames(&tc, clip_rate),
            drop: drop_frame(truthy(&tc["drop_frame"]), clip_rate),
            timecode: tc,
            length: half_up(fdiv(int(src_out - src_in), frac_of_f64(speed))),
            media_frames: fr(dur),
            media_seconds: seconds_frac(dur),
            has_video: truthy(&meta["video"]),
            has_audio: truthy(&meta["audio"]),
            picture: pic,
            fps: clip_fps.filter(|f| *f != 0.0),
            reframed: reframe,
            trc: meta["video"]["color_transfer"].clone(),
            trim_head: 0,
            trim_tail: 0,
            visible: 0,
            record_in: 0,
        });
    }

    let (half_a, half_b) = (d.div_euclid(2), d - d.div_euclid(2));
    let last = clips.len() - 1;
    let mut pos = 0;
    let shorter = |c: &Clip| {
        format!(
            "clip {} ({}) is shorter than its transitions",
            c.index, c.name
        )
    };
    for (i, c) in clips.iter_mut().enumerate() {
        c.trim_head = if i > 0 { half_b } else { 0 };
        c.trim_tail = if i < last { half_a } else { 0 };
        c.visible = c.length - c.trim_head - c.trim_tail;
        if c.visible <= 0 {
            return Err(shorter(c));
        }
        c.record_in = pos;
        pos += c.visible;
    }
    let total = pos;
    let mut previous_end = 0;
    for i in 0..last {
        let start = clips[i + 1].record_in - clips[i + 1].trim_head;
        let end = start + d;
        if d != 0 && (start < 0 || end > total || start < previous_end) {
            let c = if start < 0 {
                &clips[0]
            } else if end > total {
                &clips[last]
            } else {
                &clips[i]
            };
            return Err(shorter(c));
        }
        previous_end = end;
    }

    let audio = &proj["audio"];
    let mut music = None;
    if truthy(&audio["music"]) {
        let msrc = rel(&py_text(&audio["music"]));
        let mmeta = &probes[&msrc];
        if !truthy(&mmeta["audio"]) {
            return Err(format!("music {} has no audio stream", basename(&msrc)));
        }
        let frames = fr(mmeta["duration"].as_f64().unwrap_or(0.0));
        if frames.min(total) > 0 {
            music = Some(Music {
                src: abspath(&msrc),
                name: basename(&msrc),
                length: frames.min(total),
                media_frames: frames,
            });
        }
        if truthy(&audio["music_loop"]) {
            notes.push(
                "music_loop is not exported: the bed plays once, up to the timeline's length"
                    .into(),
            );
        }
    }

    let mut markers = vec![];
    match &proj["chapters"] {
        Value::Array(chapters) => {
            let total_s = fdiv(int(total), rate);
            let mut previous: Option<f64> = None;
            for (j, ch) in chapters.iter().enumerate() {
                let at_v = ch.get("at").cloned().unwrap_or(json!(0));
                let at = seconds(&at_v, &format!("chapters[{j}].at"), None)?;
                if at < 0.0 {
                    return Err(format!(
                        "chapters[{j}].at must not be negative, got {}",
                        json_repr(&ch["at"])
                    ));
                }
                if let Some(p) = previous
                    && at <= p
                {
                    return Err(format!(
                        "chapters[{j}]: the chapter at {}s does not come after the previous one at {}s (ffmpeg-skill metadata refuses it too)",
                        g(at),
                        g(p)
                    ));
                }
                if at > 1e18 || !gt(total_s, frac_of_f64(at)) {
                    return Err(format!(
                        "chapters[{j}]: the chapter at {}s starts at or after the end of the timeline ({:.3}s); ffmpeg-skill metadata refuses it too",
                        g(at),
                        float(total_s)
                    ));
                }
                previous = Some(at);
                let title = if truthy(&ch["title"]) {
                    py_text(&ch["title"])
                } else {
                    String::new()
                };
                markers.push((fr(at).min(total - 1), title));
            }
        }
        v if truthy(v) => notes.push(
            "chapters given as a file are not exported as markers; write them inline as [{at, title}]"
                .into(),
        ),
        _ => {}
    }

    let mut not_exported: Vec<String> = NOT_EXPORTED
        .iter()
        .filter(|(k, _)| truthy(&proj[*k]))
        .map(|(_, t)| t.to_string())
        .collect();
    let mut dropped: Vec<&str> = AUDIO_NOT_EXPORTED
        .iter()
        .chain(["music_loop"].iter())
        .copied()
        // not in (None, False, "", 0): an empty object or list is one it names
        .filter(|k| match &audio[*k] {
            Value::Array(_) | Value::Object(_) => true,
            v => truthy(v),
        })
        .collect();
    dropped.sort();
    if !dropped.is_empty() {
        not_exported.push(format!("audio processing: {}", dropped.join(", ")));
    }
    let output = if truthy(&proj["output"]) {
        py_text(&proj["output"])
    } else {
        "timeline".into()
    };
    Ok(Timeline {
        name: path_stem(&output),
        rate,
        rate_source: if frame_fps.is_some() {
            "frame.fps".into()
        } else {
            format!("the first clip {}", clips[0].name)
        },
        width,
        height,
        fit,
        reframed,
        clips,
        transition: if d != 0 { t_type } else { "none".into() },
        d,
        music,
        markers,
        total,
        notes,
        not_exported,
        overlays_in: proj["overlays"].clone(),
        probes,
        rel,
        brand,
        template_platform: proj["platform"].as_str().unwrap_or("").to_string(),
    })
}

fn reframe_note(tl: &Timeline, fmt: &str) -> Vec<String> {
    if tl.reframed.is_empty() {
        return vec![];
    }
    let names = tl.reframed.join(", ");
    let size = format!("{}x{}", tl.width, tl.height);
    if fmt == "fcpxml" {
        if tl.fit != "blur" {
            return vec![];
        }
        return vec![format!(
            "frame.fit blur's blurred background behind {names}: the FCPXML fits the picture into {size} (adjust-conform fit), leaving bars where the render blurs"
        )];
    }
    vec![format!(
        "the reframe to {size} (frame.fit {}) of {names}: set the clips' spatial conform in the editor (fit = pad, fill = crop)",
        tl.fit
    )]
}

// ---- EDL ---------------------------------------------------------------------------------------

/// Caller text on one line: a line break or another control character becomes a space.
pub fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{7f}' => ' ',
            c if (c as u32) < 32 => ' ',
            c => c,
        })
        .collect()
}

fn to_edl(tl: &Timeline) -> Res<String> {
    let fps = round_int(float(tl.rate)) as i128;
    let hour = fps * 3600;
    let clips = &tl.clips;
    let starts: Vec<i128> = clips.iter().map(|c| c.record_in - c.trim_head).collect();
    let ends: Vec<i128> = starts[1..].iter().copied().chain([tl.total]).collect();
    let events = clips.len() + usize::from(tl.music.is_some());
    if events > 999 {
        return Err(format!(
            "an EDL numbers its events in three digits (at most 999); this timeline has {events} -- export .fcpxml, .xml or .otio, or split the project"
        ));
    }
    if hour + tl.total > fps * 86400 {
        return Err(format!(
            "the timeline ({:.0}s) runs past 24:00:00:00 when the EDL's record starts at 01:00:00:00 -- export .fcpxml, .xml or .otio, or split the project",
            float(fdiv(int(tl.total), tl.rate))
        ));
    }
    if fps < 1 {
        return Err(format!(
            "an EDL counts whole frames a second, and this timeline has {} -- export .fcpxml, .xml or .otio",
            crate::py::g(float(tl.rate))
        ));
    }
    let tc = |f: i128| tc_text(f, fps);
    let mut lines = vec![
        format!("TITLE: {}", one_line(&tl.name)),
        "FCM: NON-DROP FRAME".into(),
        String::new(),
    ];
    let mut prev_end = String::new();
    let src_tc = |c: &Clip, frames: i128| {
        let s = fadd(c.in_seconds, fdiv(int(frames), tl.rate));
        tc_label(half_up(fmul(s, c.rate)) + c.tc_start, c.rate, c.drop)
    };
    let mut n = 0;
    for (i, c) in clips.iter().enumerate() {
        n += 1;
        let chan = match (c.has_audio, c.has_video) {
            (true, true) => "B",
            (_, true) => "V",
            _ => "A",
        };
        let (rec_in, rec_out) = (hour + starts[i], hour + ends[i]);
        let s_in = src_tc(c, 0);
        let s_out = src_tc(c, half_up(fmul(int(ends[i] - starts[i]), c.sp())));
        if i > 0 && tl.d != 0 {
            lines.push(format!(
                "{n:03}  AX       {chan:<5} C        {prev_end} {prev_end} {} {}",
                tc(rec_in),
                tc(rec_in)
            ));
            lines.push(format!(
                "{n:03}  AX       {chan:<5} D    {:03} {s_in} {s_out} {} {}",
                tl.d,
                tc(rec_in),
                tc(rec_out)
            ));
            lines.push(format!(
                "* FROM CLIP NAME: {}",
                one_line(&clips[i - 1].name)
            ));
            lines.push(format!("* TO CLIP NAME: {}", one_line(&c.name)));
        } else {
            lines.push(format!(
                "{n:03}  AX       {chan:<5} C        {s_in} {s_out} {} {}",
                tc(rec_in),
                tc(rec_out)
            ));
            lines.push(format!("* FROM CLIP NAME: {}", one_line(&c.name)));
        }
        lines.push(format!("* SOURCE FILE: {}", one_line(&c.src)));
        if c.retimed() {
            let own = round_int(float(c.rate)) as f64;
            lines.push(format!(
                "M2   AX       {:05.1}                {s_in}",
                own * c.speed
            ));
        }
        lines.push(String::new());
        prev_end = s_out;
    }
    if let Some(m) = &tl.music {
        n += 1;
        lines.push(format!(
            "{n:03}  AX       A2    C        {} {} {} {}",
            tc(0),
            tc(m.length),
            tc(hour),
            tc(hour + m.length)
        ));
        lines.push(format!("* FROM CLIP NAME: {}", one_line(&m.name)));
        lines.push(format!("* SOURCE FILE: {}", one_line(&m.src)));
        lines.push(String::new());
    }
    for (at, title) in &tl.markers {
        lines.push(format!(
            "* LOC: {} WHITE   {}",
            tc(hour + at),
            one_line(title)
        ));
    }
    Ok(lines.join("\n").trim_end_matches('\n').to_string() + "\n")
}

// ---- FCPXML ------------------------------------------------------------------------------------

fn ts(v: Frac) -> String {
    if v.1 == 1 {
        format!("{}s", v.0)
    } else {
        format!("{}/{}s", v.0, v.1)
    }
}

/// Path(path).as_uri()
fn url(path: &str) -> String {
    crate::os::HERE.uri(&abspath(path))
}

/// _xml_escape(_xml_text(s), {'"': "&quot;"})
fn q(s: &str) -> String {
    let clean: String = s
        .chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' => c,
            '\u{fffe}' | '\u{ffff}' => ' ',
            c if (c as u32) < 32 => ' ',
            c => c,
        })
        .collect();
    clean
        .replace('&', "&amp;")
        .replace('>', "&gt;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

struct Fcp {
    res: Vec<String>,
    ids: Vec<(String, String)>,
}

impl Fcp {
    fn id(&self, key: &str) -> Option<String> {
        self.ids.iter().find(|(k, _)| k == key).map(|x| x.1.clone())
    }
    fn fmt(&mut self, w: i64, h: i64, fd: &str, color: &str) -> String {
        let key = format!("format {w} {h} {fd} {color}");
        if let Some(id) = self.id(&key) {
            return id;
        }
        let id = format!("r{}", self.ids.len() + 1);
        self.ids.push((key, id.clone()));
        self.res.push(format!(
            "    <format id=\"{id}\" frameDuration=\"{fd}\" width=\"{w}\" height=\"{h}\" colorSpace=\"{color}\"/>"
        ));
        id
    }
    #[allow(clippy::too_many_arguments)]
    fn asset(
        &mut self,
        path: &str,
        name: &str,
        duration: String,
        video: bool,
        audio: bool,
        format: &str,
        start: Frac,
    ) -> String {
        let key = format!("asset {path}");
        if let Some(id) = self.id(&key) {
            return id;
        }
        let id = format!("r{}", self.ids.len() + 1);
        self.ids.push((key, id.clone()));
        self.res.push(format!(
            "    <asset id=\"{id}\" name=\"{}\" start=\"{}\" duration=\"{duration}\" hasVideo=\"{}\" hasAudio=\"{}\"{} audioSources=\"1\" audioChannels=\"2\">\n      <media-rep kind=\"original-media\" src=\"{}\"/>\n    </asset>",
            q(name),
            ts(start),
            u8::from(video),
            u8::from(audio),
            if video { format!(" format=\"{format}\"") } else { String::new() },
            q(&url(path))
        ));
        id
    }
}

fn to_fcpxml(tl: &Timeline) -> Res<String> {
    let rate = tl.rate;
    let t = |frames: i128| ts(fdiv(int(frames), rate));
    let fd = t(1);
    let mut f = Fcp {
        res: vec![],
        ids: vec![],
    };
    let seq_fmt = f.fmt(tl.width, tl.height, &fd, FCP_709);
    let mut spine: Vec<String> = vec![];
    for (i, c) in tl.clips.iter().enumerate() {
        let cid = match c.picture.filter(|_| c.has_video) {
            None => seq_fmt.clone(),
            Some((w, h)) => {
                let own = match c.fps {
                    Some(fps) => ts(fdiv(int(1), exact_rate(fps)?)),
                    None => fd.clone(),
                };
                let color = match c.trc.as_str() {
                    Some("smpte2084") => "9-16-9 (Rec. 2020 PQ)",
                    Some("arib-std-b67") => "9-18-9 (Rec. 2020 HLG)",
                    _ => FCP_709,
                };
                f.fmt(w, h, &own, color)
            }
        };
        let base = c.tc_seconds();
        let rid = f.asset(
            &c.src,
            &c.name,
            t(c.media_frames),
            c.has_video,
            c.has_audio,
            &cid,
            base,
        );
        if i > 0 && tl.d != 0 {
            spine.push(format!(
                "        <transition name=\"Cross Dissolve\" offset=\"{}\" duration=\"{}\"/>",
                t(c.record_in - c.trim_head),
                t(tl.d)
            ));
        }
        let src_start = c.visible_in();
        let at = |frames: i128| fadd(base, fdiv(int(frames), rate));
        let mut inner: Vec<String> = vec![];
        let (start_attr, local0) = if c.retimed() {
            inner.push("          <timeMap>".into());
            inner.push(format!(
                "            <timept time=\"0s\" value=\"{}\" interp=\"linear\"/>",
                ts(at(src_start))
            ));
            inner.push(format!(
                "            <timept time=\"{}\" value=\"{}\" interp=\"linear\"/>",
                t(c.visible),
                ts(at(src_start + half_up(fmul(int(c.visible), c.sp()))))
            ));
            inner.push("          </timeMap>".into());
            ("0s".to_string(), int(0))
        } else {
            (ts(at(src_start)), at(src_start))
        };
        if c.reframed {
            inner.push(format!(
                "          <adjust-conform type=\"{}\"/>",
                if tl.fit == "crop" { "fill" } else { "fit" }
            ));
        }
        if i == 0
            && let Some(m) = &tl.music
        {
            let mid = f.asset(&m.src, &m.name, t(m.media_frames), false, true, "", int(0));
            inner.push(format!(
                "          <asset-clip ref=\"{mid}\" lane=\"-1\" offset=\"{}\" name=\"{}\" start=\"0s\" duration=\"{}\" audioRole=\"music\"/>",
                ts(local0),
                q(&m.name),
                t(m.length)
            ));
        }
        for (mk, title) in &tl.markers {
            if c.record_in <= *mk && *mk < c.record_in + c.visible {
                inner.push(format!(
                    "          <chapter-marker start=\"{}\" duration=\"{fd}\" value=\"{}\"/>",
                    ts(fadd(local0, fdiv(int(mk - c.record_in), rate))),
                    q(title)
                ));
            }
        }
        let head = format!(
            "        <asset-clip ref=\"{rid}\" offset=\"{}\" name=\"{}\" start=\"{start_attr}\" duration=\"{}\" format=\"{cid}\" tcFormat=\"{}\"",
            t(c.record_in),
            q(&c.name),
            t(c.visible),
            if c.drop { "DF" } else { "NDF" }
        );
        spine.push(if inner.is_empty() {
            format!("{head}/>")
        } else {
            format!("{head}>\n{}\n        </asset-clip>", inner.join("\n"))
        });
    }
    let mut out = vec![
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_string(),
        "<!DOCTYPE fcpxml>".into(),
        "<fcpxml version=\"1.10\">".into(),
        "  <resources>".into(),
    ];
    out.extend(f.res);
    out.extend([
        "  </resources>".into(),
        "  <library>".into(),
        format!("    <event name=\"{}\">", q(&tl.name)),
        format!("      <project name=\"{}\">", q(&tl.name)),
        format!("        <sequence format=\"{seq_fmt}\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\">", t(tl.total)),
        "      <spine>".into(),
    ]);
    out.extend(spine);
    out.extend(
        [
            "      </spine>",
            "        </sequence>",
            "      </project>",
            "    </event>",
            "  </library>",
            "</fcpxml>",
        ]
        .map(String::from),
    );
    Ok(out.join("\n") + "\n")
}

// ---- XMEML -------------------------------------------------------------------------------------

fn xmeml_overlays(tl: &Timeline) -> Res<(Vec<Layer>, Vec<String>, Vec<String>)> {
    let (mut exported, mut not_exported, mut notes) = (vec![], vec![], vec![]);
    if !truthy(&tl.overlays_in) {
        return Ok((exported, not_exported, notes));
    }
    let Value::Array(list) = &tl.overlays_in else {
        return Err(format!(
            "overlays: must be a list of objects [{{...}}], got {}",
            type_name(&tl.overlays_in)
        ));
    };
    let (rate, total) = (tl.rate, tl.total);
    let (fw, fh) = (tl.width as f64, tl.height as f64);
    let rf = float(rate);
    let total_s = float(fdiv(int(total), rate));
    let brand_logo = tl.brand.map(|b| &b["logo"]).filter(|l| truthy(l));
    for (i, ov) in list.iter().enumerate() {
        if !ov.is_object() {
            return Err(format!(
                "overlays[{i}]: must be an object {{...}}, got {}",
                type_name(ov)
            ));
        }
        let path_of = |key: &str| match &ov[key] {
            Value::String(s) => Ok((tl.rel)(s)),
            _ => Err(format!("overlays[{i}].{key}: must be a file path")),
        };
        let (kind, resolved) = if truthy(&ov["logo"]) {
            match brand_logo {
                None => {
                    return Err(format!(
                        "overlays[{i}]: logo needs a brand.json with a 'logo' entry"
                    ));
                }
                Some(l) => ("logo", py_text(l)),
            }
        } else if truthy(&ov["image"]) {
            ("image", path_of("image")?)
        } else if truthy(&ov["text"]) {
            not_exported.push(format!(
                "overlays[{i}]: text overlay (burn it with ffmpeg-skill render, or add a title in the editor)"
            ));
            continue;
        } else if truthy(&ov["video"]) {
            ("video", path_of("video")?)
        } else {
            return Err(format!("overlays[{i}] needs logo, image, text or video"));
        };
        let path = abspath(&resolved);
        let name = basename(&path);
        let Some(meta) = tl.probes.get(&resolved).or_else(|| tl.probes.get(&path)) else {
            return Err(format!("overlays[{i}].{kind}: missing probe for {name}"));
        };
        if !meta["video"].is_object() {
            return Err(format!("overlays[{i}].{kind} ({name}) has no video stream"));
        }
        let is_video = kind == "video";
        let fmt_name = meta["format"].as_str().unwrap_or("");
        if !is_video && !fmt_name.is_empty() && fmt_name != "image2" && !fmt_name.ends_with("_pipe")
        {
            return Err(format!(
                "overlays[{i}].{kind} ({name}) is not a still image (use \"video\" for a moving layer)"
            ));
        }
        let given = |key: &str| Some(&ov[key]).filter(|v| !v.is_null());
        let start_s = match given("start") {
            Some(v) => seconds(v, &format!("overlays[{i}].start"), Some(rf))?,
            None => 0.0,
        };
        if start_s < 0.0 {
            return Err(format!(
                "overlays[{i}].start must not be negative, got {}",
                json_repr(&ov["start"])
            ));
        }
        if start_s > 1e18 || !gt(fdiv(int(total), rate), frac_of_f64(start_s)) {
            return Err(format!(
                "overlays[{i}].start ({}s) is at or after the end of the timeline ({total_s:.3}s)",
                g(start_s)
            ));
        }
        let mut end_s = None;
        if let Some(v) = given("end") {
            let e = seconds(v, &format!("overlays[{i}].end"), Some(rf))?;
            if e <= start_s {
                return Err(format!(
                    "overlays[{i}]: end ({}) is not after start ({})",
                    g(e),
                    g(start_s)
                ));
            }
            if e > total_s + 1e-6 {
                notes.push(format!("overlays[{i}].end ({}s) is past the end of the timeline ({total_s:.3}s): the overlay ends with the timeline", g(e)));
            }
            end_s = Some(e);
        }
        let (lo, hi) = frame_window(Some(start_s), end_s, &json!({"video": {"fps": rf}}), false)
            .unwrap_or((Some(0.0), None));
        let mut start_frame = round_int(lo.unwrap_or(0.0) * rf + 0.5) as i128;
        let mut end_frame = match hi {
            None => total,
            Some(h) => (round_int(h * rf + 0.5) as i128).min(total),
        };
        if end_frame <= start_frame {
            return Err(format!(
                "overlays[{i}] ({name}) is shorter than one frame on the sequence grid"
            ));
        }
        let mut source_in = 0;
        let nz = |v: &Value| v.as_f64().filter(|x| *x != 0.0);
        let dur = if is_video {
            nz(&meta["video"]["duration"])
                .or(nz(&meta["duration"]))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let media_frames = if dur > 0.0 {
            half_up(fmul(seconds_frac(dur), rate))
        } else {
            0
        };
        if is_video {
            let origin = (stream_starts(meta).0 * rf - 1e-6).ceil() as i128;
            start_frame = start_frame.max(origin);
            source_in = start_frame - origin;
            if dur > 0.0 && end_frame > origin + media_frames {
                end_frame = origin + media_frames;
                notes.push(format!("overlays[{i}] ({name}) ends at frame {end_frame}: the video layer is {dur:.3}s long"));
            }
        }
        let clip_len = end_frame - start_frame;
        let num = |key: &str, low: Option<f64>, default: f64| match given(key) {
            Some(v) => number(v, &format!("overlays[{i}].{key}"), low, true),
            None => Ok(default),
        };
        let fade = num("fade", Some(0.0), 0.0)?;
        let mut dropped: Vec<&str> = vec![];
        if truthy(&ov["chromakey"]) {
            dropped.push("chromakey");
        }
        if fade > 0.0 {
            dropped.push("fade");
        }
        let given_opacity = num("opacity", Some(0.0), 1.0)?;
        let given_margin = num("margin", None, 24.0)?.trunc();
        // decision.layer_defaults(): overlay.py's own reading of the brand
        let b = |key: &str| tl.brand.map(|b| &b[key]);
        let own_number = |key: &str| tl.brand.map(|b| number_of(b, &b[key], key));
        let logo = kind == "logo";
        let own = b("logo_position").filter(|_| logo);
        let raw_pos = given("position")
            .or(own)
            .map_or("top-right".into(), py_text);
        let raw_opacity = if logo && given("opacity").is_none() {
            own_number("logo_opacity").unwrap_or(1.0)
        } else {
            given_opacity
        };
        let raw_scale = match given("scale") {
            Some(v) => Some(v.clone()),
            None if logo => Some(json!(own_number("logo_scale").unwrap_or(160.0) as i64)),
            None => None,
        };
        let margin = match own_number("safe_margin") {
            Some(m) if given("margin").is_none() => m.trunc(),
            _ => given_margin,
        };
        let platform_margins = given("margin").is_none() && margin == 24.0;
        let opacity = number(
            &json!(raw_opacity),
            &format!("overlays[{i}].opacity"),
            Some(0.0),
            true,
        )?;
        if opacity > 1.0 {
            return Err(format!(
                "overlays[{i}].opacity must be within 0..1, got {}",
                crate::py_float(raw_opacity)
            ));
        }
        let scale_w = match &raw_scale {
            Some(v) => Some(number(v, &format!("overlays[{i}].scale"), Some(1.0), true)?),
            None => None,
        };
        let pos = raw_pos;
        let mut xy = None;
        if !OVERLAY_POS.contains(&pos.as_str()) {
            let parts: Vec<Option<i128>> = pos.split(',').map(parse_py_int).collect();
            xy = match parts[..] {
                [Some(x), Some(y)] => Some((x as f64, y as f64)),
                _ => {
                    return Err(format!(
                        "overlays[{i}].position {}: use X,Y in pixels or one of {}",
                        crate::py::repr(&pos),
                        OVERLAY_POS.join(", ")
                    ));
                }
            };
        }
        let mut edges: Option<(i64, i64, i64, i64)> = None;
        let own_platform = given("platform");
        if own_platform.is_some() || !tl.template_platform.is_empty() {
            let asked = own_platform.map_or(tl.template_platform.clone(), py_text);
            let asked = own_platform
                .filter(|v| !truthy(v))
                .map_or(asked, |_| String::new());
            let plat = resolve(Some(&asked)).unwrap_or_default();
            let known = frame_and_safe(&plat);
            if own_platform.is_some() && known.is_none() {
                return Err(format!(
                    "overlays[{i}].platform {}: unknown platform",
                    json_repr(&ov["platform"])
                ));
            }
            if known.is_some_and(|k| k.0.is_some()) && platform_margins {
                edges = Some(crate::layers::safe_margins_px(&plat, tl.width, tl.height));
            }
        }
        let pic = picture(meta);
        let mut scale_pct = None;
        let mut center = None;
        if let Some((iw, ih)) = pic {
            let (iw, ih) = (iw as f64, ih as f64);
            let (lw, lh) = match scale_w {
                Some(s) => {
                    scale_pct = Some(100.0 * s / iw);
                    (s, ih * s / iw)
                }
                None => (iw, ih),
            };
            let (x, y) = match xy {
                Some((x, y)) => (
                    if x < 0.0 { fw - lw + x } else { x },
                    if y < 0.0 { fh - lh + y } else { y },
                ),
                None => {
                    let (mt, mb, ml, mr) = match edges {
                        Some((a, b, c, d)) => (a as f64, b as f64, c as f64, d as f64),
                        None => (margin, margin, margin, margin),
                    };
                    (
                        if pos.contains("left") {
                            ml
                        } else if pos.contains("right") {
                            fw - lw - mr
                        } else {
                            (fw - lw) / 2.0
                        },
                        if pos.contains("top") {
                            mt
                        } else if pos.contains("bottom") {
                            fh - lh - mb
                        } else {
                            (fh - lh) / 2.0
                        },
                    )
                }
            };
            let z = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
            center = Some((z((x + lw / 2.0) / fw - 0.5), z((y + lh / 2.0) / fh - 0.5)));
        } else {
            if scale_w.is_some() {
                dropped.push("scale");
            }
            if pos == "center" {
                center = Some((0.0, 0.0));
            } else {
                dropped.push("position");
                if margin != 24.0 || edges.is_some() {
                    dropped.push("margin");
                }
            }
        }
        if clip_len <= 0 {
            not_exported.push(format!("overlays[{i}] ({name}): no video frames in the requested window (the editor cannot carry a held last frame)"));
            continue;
        }
        if !dropped.is_empty() {
            not_exported.push(format!("overlays[{i}] ({name}): {}", dropped.join(", ")));
        }
        let ov_fps = if is_video {
            nz(&meta["video"]["fps"])
        } else {
            None
        };
        exported.push(Layer {
            src: path,
            name,
            start: start_frame,
            end: end_frame,
            source_in,
            source_out: source_in + clip_len,
            media_frames,
            media_seconds: seconds_frac(dur),
            rate: match ov_fps {
                Some(f) => exact_rate(f)?,
                None => rate,
            },
            timecode: if is_video {
                meta["timecode"].clone()
            } else {
                Value::Null
            },
            has_audio: is_video && truthy(&meta["audio"]),
            picture: pic,
            scale_pct,
            center,
            opacity,
        });
    }
    Ok((exported, not_exported, notes))
}

/// The rate a <rate> element can state: a whole one or an NTSC one.
fn statable(v: Frac) -> bool {
    v.1 == 1 || (v.1 == 1001 && v.0 % 1000 == 0)
}

fn rate_xml(v: Frac, pad: &str) -> Vec<String> {
    let ntsc = v.1 == 1001;
    vec![
        format!("{pad}<rate>"),
        format!(
            "{pad}  <timebase>{}</timebase>",
            if ntsc { v.0 / 1000 } else { v.0 }
        ),
        format!(
            "{pad}  <ntsc>{}</ntsc>",
            if ntsc { "TRUE" } else { "FALSE" }
        ),
        format!("{pad}</rate>"),
    ]
}

/// The nearest whole or NTSC rate of a file, or why XMEML cannot state it.
fn file_rate(value: Frac, name: &str) -> Res<Frac> {
    let nominal = round_int(float(value)) as i128;
    let mut candidates = vec![];
    if nominal > 0 {
        candidates.push(int(nominal));
        if [24, 30, 60, 48, 120].contains(&nominal) {
            candidates.push(norm(nominal * 1000, 1001));
        }
    }
    let away = |v: Frac| fabs(fsub(v, value));
    let mut own = None;
    for c in candidates {
        if own.is_none_or(|o| gt(away(o), away(c))) {
            own = Some(c);
        }
    }
    match own {
        Some(o) if gt(o, fmul(away(o), int(1000))) => Ok(o),
        _ => Err(format!(
            "XMEML cannot state frame rate {} for {name}; export .fcpxml or .otio instead",
            g(float(value))
        )),
    }
}

struct Files {
    ids: Vec<String>,
    written: Vec<String>,
    unknown: HashMap<String, i128>,
    rate: Frac,
}

impl Files {
    fn xml(&mut self, m: &Media, pad: &str) -> Res<Vec<String>> {
        let at = self.ids.iter().position(|p| p == m.src).unwrap_or_else(|| {
            self.ids.push(m.src.to_string());
            self.ids.len() - 1
        });
        let fid = format!("file-{}", at + 1);
        if self.written.iter().any(|p| p == m.src) {
            return Ok(vec![format!("{pad}<file id=\"{fid}\"/>")]);
        }
        self.written.push(m.src.to_string());
        let own = file_rate(m.rate, m.name)?;
        let tc = start_tc_frames(m.timecode, own);
        let drop = drop_frame(truthy(&m.timecode["drop_frame"]), own);
        let duration = if m.media_frames != 0 {
            let s = m
                .media_seconds
                .unwrap_or_else(|| fdiv(int(m.media_frames), self.rate));
            half_up(fmul(s, own))
        } else {
            self.unknown.get(m.src).copied().unwrap_or(0)
        };
        let u = url(m.src);
        let pathurl = match u.strip_prefix("file:///") {
            Some(rest) => format!("file://localhost/{rest}"),
            None => u,
        };
        let mut out = vec![
            format!("{pad}<file id=\"{fid}\">"),
            format!("{pad}  <name>{}</name>", q(m.name)),
            format!("{pad}  <pathurl>{}</pathurl>", q(&pathurl)),
            format!("{pad}  <duration>{duration}</duration>"),
        ];
        out.extend(rate_xml(own, &format!("{pad}  ")));
        out.push(format!("{pad}  <timecode>"));
        out.extend(rate_xml(own, &format!("{pad}    ")));
        out.extend([
            format!("{pad}    <string>{}</string>", tc_label(tc, own, drop)),
            format!("{pad}    <frame>{tc}</frame>"),
            format!(
                "{pad}    <displayformat>{}</displayformat>",
                if drop { "DF" } else { "NDF" }
            ),
            format!("{pad}  </timecode>"),
            format!("{pad}  <media>"),
        ]);
        if m.has_video {
            match m.picture {
                Some((w, h)) => out.extend([
                    format!("{pad}    <video>"),
                    format!("{pad}      <samplecharacteristics>"),
                    format!("{pad}        <width>{w}</width>"),
                    format!("{pad}        <height>{h}</height>"),
                    format!("{pad}      </samplecharacteristics>"),
                    format!("{pad}    </video>"),
                ]),
                None => out.push(format!("{pad}    <video/>")),
            }
        }
        if m.has_audio {
            out.push(format!("{pad}    <audio/>"));
        }
        out.extend([format!("{pad}  </media>"), format!("{pad}</file>")]);
        Ok(out)
    }
}

fn overlay_filters(ov: &Layer, pad: &str) -> Vec<String> {
    let mut motion: Vec<String> = vec![];
    if let Some(s) = ov.scale_pct {
        motion.extend(
            [
                "    <parameter>".to_string(),
                "      <parameterid>scale</parameterid>".into(),
                "      <name>Scale</name>".into(),
                "      <valuemin>0</valuemin>".into(),
                "      <valuemax>10000</valuemax>".into(),
                format!("      <value>{}</value>", g_prec(s, 10)),
                "    </parameter>".into(),
            ]
            .map(|l| format!("{pad}{l}")),
        );
    }
    if let Some((x, y)) = ov.center {
        motion.extend(
            [
                "    <parameter>".to_string(),
                "      <parameterid>center</parameterid>".into(),
                "      <name>Center</name>".into(),
                "      <value>".into(),
                format!("        <horiz>{}</horiz>", g_prec(x, 10)),
                format!("        <vert>{}</vert>", g_prec(y, 10)),
                "      </value>".into(),
                "    </parameter>".into(),
            ]
            .map(|l| format!("{pad}{l}")),
        );
    }
    let mut out: Vec<String> = vec![];
    if !motion.is_empty() {
        out.extend(
            [
                "<filter>",
                "  <effect>",
                "    <name>Basic Motion</name>",
                "    <effectid>basic</effectid>",
                "    <effectcategory>motion</effectcategory>",
                "    <effecttype>motion</effecttype>",
                "    <mediatype>video</mediatype>",
            ]
            .map(|l| format!("{pad}{l}")),
        );
        out.extend(motion);
        out.extend(["  </effect>", "</filter>"].map(|l| format!("{pad}{l}")));
    }
    if (ov.opacity - 1.0).abs() > 1e-6 {
        out.extend(
            [
                "<filter>".to_string(),
                "  <effect>".into(),
                "    <name>Opacity</name>".into(),
                "    <effectid>opacity</effectid>".into(),
                "    <effectcategory>motion</effectcategory>".into(),
                "    <effecttype>motion</effecttype>".into(),
                "    <mediatype>video</mediatype>".into(),
                "    <parameter>".into(),
                "      <parameterid>opacity</parameterid>".into(),
                "      <name>opacity</name>".into(),
                "      <valuemin>0</valuemin>".into(),
                "      <valuemax>100</valuemax>".into(),
                format!("      <value>{}</value>", g_prec(ov.opacity * 100.0, 10)),
                "    </parameter>".into(),
                "  </effect>".into(),
                "</filter>".into(),
            ]
            .map(|l| format!("{pad}{l}")),
        );
    }
    out
}

fn speed_xml(c: &Clip, media: &str, pad: &str) -> Res<Vec<String>> {
    if !c.retimed() {
        return Ok(vec![]);
    }
    if c.speed > 100.0 {
        return Err(format!(
            "XMEML cannot state {}x speed for {} (maximum 100x); export .fcpxml or .otio instead",
            g(c.speed),
            c.name
        ));
    }
    Ok([
        "<filter>".to_string(),
        "  <effect>".into(),
        "    <name>Time Remap</name>".into(),
        "    <effectid>timeremap</effectid>".into(),
        "    <effectcategory>motion</effectcategory>".into(),
        "    <effecttype>motion</effecttype>".into(),
        format!("    <mediatype>{media}</mediatype>"),
        "    <parameter>".into(),
        "      <parameterid>variablespeed</parameterid>".into(),
        "      <name>variable speed</name>".into(),
        "      <value>0</value>".into(),
        "    </parameter>".into(),
        "    <parameter>".into(),
        "      <parameterid>speed</parameterid>".into(),
        "      <name>speed</name>".into(),
        "      <valuemin>0</valuemin>".into(),
        "      <valuemax>10000</valuemax>".into(),
        format!("      <value>{}</value>", g_prec(c.speed * 100.0, 10)),
        "    </parameter>".into(),
        "    <parameter>".into(),
        "      <parameterid>reverse</parameterid>".into(),
        "      <name>reverse</name>".into(),
        "      <value>FALSE</value>".into(),
        "    </parameter>".into(),
        "    <parameter>".into(),
        "      <parameterid>frameblending</parameterid>".into(),
        "      <name>frame blending</name>".into(),
        "      <value>FALSE</value>".into(),
        "    </parameter>".into(),
        "  </effect>".into(),
        "</filter>".into(),
    ]
    .iter()
    .map(|l| format!("{pad}{l}"))
    .collect())
}

fn transition_xml(start: i128, d: i128, media: &str, pad: &str) -> Vec<String> {
    let (name, id) = if media == "video" {
        ("Cross Dissolve", "Cross Dissolve")
    } else {
        ("Cross Fade (+3dB)", "KGAudioTransCrossFade3dB")
    };
    [
        "<transitionitem>".to_string(),
        format!("  <start>{start}</start>"),
        format!("  <end>{}</end>", start + d),
        "  <alignment>center</alignment>".into(),
        "  <effect>".into(),
        format!("    <name>{name}</name>"),
        format!("    <effectid>{id}</effectid>"),
        "    <effectcategory>Dissolve</effectcategory>".into(),
        "    <effecttype>transition</effecttype>".into(),
        format!("    <mediatype>{media}</mediatype>"),
        "  </effect>".into(),
        "</transitionitem>".into(),
    ]
    .iter()
    .map(|l| format!("{pad}{l}"))
    .collect()
}

/// (in, out, media duration) of a clip on the speed-adjusted sequence timebase.
fn source_window(c: &Clip) -> (i128, i128, i128) {
    let mut source_in = half_up(fdiv(int(c.visible_in()), c.sp()));
    let mut source_out = source_in + c.visible;
    let media = if c.media_frames != 0 {
        half_up(fdiv(int(c.media_frames), c.sp()))
    } else {
        source_out
    };
    if c.media_frames != 0 && source_out > media {
        source_in -= source_out - media;
        source_out = media;
    }
    (source_in, source_out, media)
}

const AUDIO_SOURCE: [&str; 4] = [
    "        <sourcetrack>",
    "          <mediatype>audio</mediatype>",
    "          <trackindex>1</trackindex>",
    "        </sourcetrack>",
];

fn to_xmeml(tl: &mut Timeline) -> Res<String> {
    let (rate, d) = (tl.rate, tl.d);
    let (overlays, _, overlay_notes) = xmeml_overlays(tl)?;
    let clips = tl.clips.clone();
    let mut files = Files {
        ids: vec![],
        written: vec![],
        unknown: HashMap::new(),
        rate,
    };
    let mut unknown = |src: &str, end: i128| {
        let v = files.unknown.entry(src.to_string()).or_insert(0);
        *v = (*v).max(end);
    };
    for c in clips.iter().filter(|c| c.media_frames == 0) {
        let out = fmul(int(source_window(c).1), c.sp());
        unknown(
            &c.src,
            ceil(fdiv(fmul(out, file_rate(c.rate, &c.name)?), rate)),
        );
    }
    for ov in overlays.iter().filter(|o| o.media_frames == 0) {
        unknown(
            &ov.src,
            ceil(fdiv(
                fmul(int(ov.source_out), file_rate(ov.rate, &ov.name)?),
                rate,
            )),
        );
    }
    if !statable(rate) {
        return Err(format!(
            "XMEML cannot state the sequence rate {} (from {}; set {}, for example 30 or 29.97, or export .fcpxml or .otio)",
            g(float(rate)),
            tl.rate_source,
            if tl.rate_source == "fit.fps" {
                "fit.fps"
            } else {
                "frame.fps"
            }
        ));
    }
    let clip_rate = rate_xml(rate, "        ");
    let (mut video, mut audio): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for (i, c) in clips.iter().enumerate() {
        let (start, end) = (c.record_in, c.record_in + c.visible);
        let (source_in, source_out, media_duration) = source_window(c);
        let requested = fadd(fmul(c.in_seconds, rate), fmul(int(c.trim_head), c.sp()));
        let moved = fsub(fmul(int(source_in), c.sp()), requested);
        let shift = fdiv(fmul(moved, file_rate(c.rate, &c.name)?), rate);
        if c.retimed() && gt(fabs(shift), (1, 2)) {
            tl.notes.push(format!(
                "clips[{}] ({}) at {}x: XMEML states its start on the {}x frame grid, {} source frames {} the project's in point; .fcpxml and .otio avoid this additional speed-grid rounding",
                c.index,
                c.name,
                g(c.speed),
                g(c.speed),
                g(float(shift).abs()),
                if moved.0 > 0 { "after" } else { "before" }
            ));
        }
        let (vid, aud) = (
            format!("clipitem-v-{}", i + 1),
            format!("clipitem-a-{}", i + 1),
        );
        let count = |f: &dyn Fn(&Clip) -> bool| clips[..=i].iter().filter(|x| f(x)).count();
        let (vi, ai) = (count(&|x| x.has_video), count(&|x| x.has_audio));
        let link = |id: &str, media: &str, index: usize| {
            vec![
                "        <link>".to_string(),
                format!("          <linkclipref>{id}</linkclipref>"),
                format!("          <mediatype>{media}</mediatype>"),
                "          <trackindex>1</trackindex>".into(),
                format!("          <clipindex>{index}</clipindex>"),
                "        </link>".into(),
            ]
        };
        let links = if c.has_video && c.has_audio {
            [link(&vid, "video", vi), link(&aud, "audio", ai)].concat()
        } else {
            vec![]
        };
        let media = Media {
            src: &c.src,
            name: &c.name,
            rate: c.rate,
            timecode: &c.timecode,
            media_frames: c.media_frames,
            media_seconds: Some(c.media_seconds),
            has_video: c.has_video,
            has_audio: c.has_audio,
            picture: c.picture,
        };
        let next = clips.get(i + 1).filter(|_| d != 0);
        for (has, id, kind, list) in [
            (c.has_video, &vid, "video", &mut video),
            (c.has_audio, &aud, "audio", &mut audio),
        ] {
            if has {
                list.push(format!("      <clipitem id=\"{id}\">"));
                list.push(format!("        <name>{}</name>", q(&c.name)));
                list.push(format!("        <duration>{media_duration}</duration>"));
                list.extend(clip_rate.clone());
                if kind == "audio" {
                    list.extend(AUDIO_SOURCE.map(String::from));
                }
                list.extend([
                    format!("        <start>{start}</start>"),
                    format!("        <end>{end}</end>"),
                    format!("        <in>{source_in}</in>"),
                    format!("        <out>{source_out}</out>"),
                ]);
                list.extend(files.xml(&media, "        ")?);
                list.extend(speed_xml(c, kind, "        ")?);
                list.extend(links.clone());
                list.push("      </clipitem>".into());
            }
            let Some(n) = next else { continue };
            let (own, other) = if kind == "video" {
                (c.has_video, n.has_video)
            } else {
                (c.has_audio, n.has_audio)
            };
            if own && other {
                list.extend(transition_xml(n.record_in - n.trim_head, d, kind, "      "));
            } else if own != other && kind == "video" {
                let shown = |x: &Clip| {
                    format!(
                        "{}{}",
                        x.name,
                        if x.has_video { "" } else { ", no picture" }
                    )
                };
                tl.notes.push(format!(
                    "no dissolve is written between clips[{}] ({}) and clips[{}] ({}); the picture handles it would use are left out",
                    c.index,
                    shown(c),
                    n.index,
                    shown(n)
                ));
            } else if own != other && c.has_video && n.has_video {
                let (sound, silent) = if c.has_audio { (c, n) } else { (n, c) };
                tl.notes.push(format!(
                    "the sound of clips[{}] ({}) is cut, not faded, at its dissolve with clips[{}] ({}), which has no sound",
                    sound.index, sound.name, silent.index, silent.name
                ));
            }
        }
    }
    let mut overlay_tracks: Vec<String> = vec![];
    for (n, ov) in overlays.iter().enumerate() {
        overlay_tracks.extend([
            "    <track>".to_string(),
            format!("      <clipitem id=\"clipitem-overlay-{}\">", n + 1),
            format!("        <name>{}</name>", q(&ov.name)),
            format!(
                "        <duration>{}</duration>",
                if ov.media_frames != 0 {
                    ov.media_frames
                } else {
                    ov.source_out
                }
            ),
        ]);
        overlay_tracks.extend(clip_rate.clone());
        overlay_tracks.extend([
            format!("        <start>{}</start>", ov.start),
            format!("        <end>{}</end>", ov.end),
            format!("        <in>{}</in>", ov.source_in),
            format!("        <out>{}</out>", ov.source_out),
        ]);
        overlay_tracks.extend(files.xml(
            &Media {
                src: &ov.src,
                name: &ov.name,
                rate: ov.rate,
                timecode: &ov.timecode,
                media_frames: ov.media_frames,
                media_seconds: Some(ov.media_seconds),
                has_video: true,
                has_audio: ov.has_audio,
                picture: ov.picture,
            },
            "        ",
        )?);
        overlay_tracks.extend(overlay_filters(ov, "        "));
        overlay_tracks.extend(["      </clipitem>".into(), "    </track>".into()]);
    }
    for note in overlay_notes {
        if !tl.notes.contains(&note) {
            tl.notes.push(note);
        }
    }
    let mut audio_tracks = vec!["    <audio>".to_string(), "    <track>".into()];
    audio_tracks.extend(audio);
    audio_tracks.push("    </track>".into());
    if let Some(m) = &tl.music {
        audio_tracks.extend([
            "    <track>".to_string(),
            "      <clipitem id=\"clipitem-music-1\">".into(),
            format!("        <name>{}</name>", q(&m.name)),
            format!("        <duration>{}</duration>", m.media_frames),
        ]);
        audio_tracks.extend(clip_rate.clone());
        audio_tracks.extend(AUDIO_SOURCE.map(String::from));
        audio_tracks.extend([
            "        <start>0</start>".to_string(),
            format!("        <end>{}</end>", m.length),
            "        <in>0</in>".into(),
            format!("        <out>{}</out>", m.length),
        ]);
        audio_tracks.extend(files.xml(
            &Media {
                src: &m.src,
                name: &m.name,
                rate,
                timecode: &Value::Null,
                media_frames: m.media_frames,
                media_seconds: None,
                has_video: false,
                has_audio: true,
                picture: None,
            },
            "        ",
        )?);
        audio_tracks.extend(["      </clipitem>".into(), "    </track>".into()]);
    }
    audio_tracks.push("    </audio>".into());
    let mut out = vec![
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_string(),
        "<!DOCTYPE xmeml>".into(),
        "<xmeml version=\"5\">".into(),
        "  <sequence id=\"sequence-1\">".into(),
        format!("  <name>{}</name>", q(&tl.name)),
        format!("  <duration>{}</duration>", tl.total),
    ];
    out.extend(rate_xml(rate, "  "));
    out.push("  <timecode>".into());
    out.extend(rate_xml(rate, "    "));
    out.extend(
        [
            "    <string>00:00:00:00</string>",
            "    <frame>0</frame>",
            "    <displayformat>NDF</displayformat>",
            "  </timecode>",
            "  <media>",
            "    <video>",
            "      <format>",
            "        <samplecharacteristics>",
        ]
        .map(String::from),
    );
    out.extend(rate_xml(rate, "          "));
    out.extend([
        format!("          <width>{}</width>", tl.width),
        format!("          <height>{}</height>", tl.height),
        "        </samplecharacteristics>".into(),
        "      </format>".into(),
        "    <track>".into(),
    ]);
    out.extend(video);
    out.push("    </track>".into());
    out.extend(overlay_tracks);
    out.push("    </video>".into());
    out.extend(audio_tracks);
    out.push("  </media>".into());
    for (at, title) in &tl.markers {
        out.extend([
            "  <marker>".to_string(),
            format!("    <name>{}</name>", q(title)),
            format!("    <in>{at}</in>"),
            "    <out>-1</out>".into(),
            "  </marker>".into(),
        ]);
    }
    out.extend(["  </sequence>".into(), "</xmeml>".into()]);
    Ok(out.join("\n") + "\n")
}

// ---- OTIO --------------------------------------------------------------------------------------

fn rt(v: f64, rate: Frac) -> Value {
    json!({"OTIO_SCHEMA": "RationalTime.1", "rate": float(rate), "value": v})
}

fn range(start: f64, dur: i128, rate: Frac) -> Value {
    json!({"OTIO_SCHEMA": "TimeRange.1", "start_time": rt(start, rate), "duration": rt(dur as f64, rate)})
}

fn otio_clip(name: &str, src: &str, source: Value, available: Value, effects: Value) -> Value {
    json!({"OTIO_SCHEMA": "Clip.2", "name": name, "metadata": {}, "enabled": true,
        "source_range": source, "effects": effects, "markers": [],
        "media_references": {"DEFAULT_MEDIA": {
            "OTIO_SCHEMA": "ExternalReference.1", "name": name, "metadata": {},
            "target_url": url(src), "available_range": available, "available_image_bounds": null}},
        "active_media_reference_key": "DEFAULT_MEDIA"})
}

fn to_otio(tl: &Timeline) -> Res<String> {
    let rate = tl.rate;
    let mut video: Vec<Value> = vec![];
    for (i, c) in tl.clips.iter().enumerate() {
        if i > 0 && tl.d != 0 {
            video.push(
                json!({"OTIO_SCHEMA": "Transition.1", "name": "Cross Dissolve", "metadata": {},
                "transition_type": "SMPTE_Dissolve", "in_offset": rt(c.trim_head as f64, rate),
                "out_offset": rt(tl.clips[i - 1].trim_tail as f64, rate)}),
            );
        }
        let base = fmul(c.tc_seconds(), rate);
        let effects = if c.retimed() {
            json!([{"OTIO_SCHEMA": "LinearTimeWarp.1", "name": "speed", "metadata": {},
                "effect_name": "LinearTimeWarp", "time_scalar": c.speed}])
        } else {
            json!([])
        };
        video.push(otio_clip(
            &c.name,
            &c.src,
            range(float(fadd(base, int(c.visible_in()))), c.visible, rate),
            range(float(base), c.media_frames, rate),
            effects,
        ));
    }
    let track = |name: &str, kind: &str, children: Vec<Value>| {
        json!({"OTIO_SCHEMA": "Track.1", "name": name, "kind": kind, "metadata": {}, "enabled": true,
            "source_range": null, "effects": [], "markers": [], "children": children})
    };
    let mut tracks = vec![track("V1", "Video", video)];
    if let Some(m) = &tl.music {
        tracks.push(track(
            "Music",
            "Audio",
            vec![otio_clip(
                &m.name,
                &m.src,
                range(0.0, m.length, rate),
                range(0.0, m.media_frames, rate),
                json!([]),
            )],
        ));
    }
    let markers: Vec<Value> = tl
        .markers
        .iter()
        .map(|(at, title)| {
            json!({"OTIO_SCHEMA": "Marker.2", "name": title, "metadata": {}, "color": "RED",
                "comment": "", "marked_range": range(*at as f64, 0, rate)})
        })
        .collect();
    let doc = json!({"OTIO_SCHEMA": "Timeline.1", "name": tl.name, "metadata": {},
        "global_start_time": rt(0.0, rate),
        "tracks": {"OTIO_SCHEMA": "Stack.1", "name": "tracks", "metadata": {}, "enabled": true,
            "source_range": null, "effects": [], "markers": markers, "children": tracks}});
    Ok(crate::pretty(&doc) + "\n")
}

/// WRITERS[fmt](tl): the file's text, or what its format cannot hold.
pub fn write(tl: &mut Timeline, fmt: &str) -> Res<String> {
    match fmt {
        "edl" => to_edl(tl),
        "fcpxml" => to_fcpxml(tl),
        "xmeml" => to_xmeml(tl),
        _ => to_otio(tl),
    }
}

/// parses(path, fmt): the written file reads back as what it claims to be (its root element, its
/// OTIO schema, its title and a numbered event); why not is recorded as timeline_parse_failed.
pub fn parses(path: &str, fmt: &str) -> bool {
    // written in text mode, so read back in it: CR LF on Windows
    let text = std::fs::read_to_string(path).map(|t| t.replace("\r\n", "\n"));
    let why = match text {
        Err(e) => Some(format!("OSError: {}", crate::pyjson::os_error(&e, path))),
        Ok(text) => match fmt {
            "edl" if !text.starts_with("TITLE:") => Some("the first line is not TITLE:".into()),
            "edl" => (!text
                .lines()
                .any(|l| l.len() >= 3 && l.as_bytes()[..3].iter().all(u8::is_ascii_digit)))
            .then(|| "no numbered event line".to_string()),
            "otio" => match serde_json::from_str::<Value>(&text) {
                Ok(d) if d["OTIO_SCHEMA"] == "Timeline.1" => None,
                Ok(d) => Some(format!(
                    "OTIO_SCHEMA is {}, not 'Timeline.1'",
                    json_repr(&d["OTIO_SCHEMA"])
                )),
                Err(e) => Some(format!("JSONDecodeError: {e}")),
            },
            // every name in it was escaped by q(): the root element and its end are what is left
            _ => (!text.contains(&format!("\n<{fmt} version="))
                || !text.ends_with(&format!("</{fmt}>\n")))
            .then(|| format!("ParseError: the root element is not <{fmt}>")),
        },
    };
    if let Some(why) = &why {
        crate::state::warn(
            &format!("{path} does not read back as {fmt}: {why}"),
            "timeline_parse_failed",
            vec![
                ("path", json!(path)),
                ("format", json!(fmt)),
                ("error", json!(why)),
            ],
        );
    }
    why.is_none()
}

/// summary(tl, fmt): the `timeline` of the result document.
pub fn summary(tl: &Timeline, fmt: &str) -> Res<Map<String, Value>> {
    let rate = tl.rate;
    let mut not_exported = tl.not_exported.clone();
    if fmt == "xmeml" && truthy(&tl.overlays_in) {
        let dropped = xmeml_overlays(tl)?.1;
        let all = NOT_EXPORTED[3].1;
        match not_exported.iter().position(|x| x == all) {
            Some(i) => {
                not_exported.splice(i..=i, dropped);
            }
            None => not_exported.extend(dropped),
        }
    }
    not_exported.extend(reframe_note(tl, fmt));
    let v = json!({"format": fmt,
        "rate": if rate.1 != 1 { format!("{}/{}", rate.0, rate.1) } else { rate.0.to_string() },
        "duration": crate::round_to(float(fdiv(int(tl.total), rate)), 3),
        "frames": tl.total as i64, "clips": tl.clips.len(), "transition": tl.transition,
        "transition_frames": tl.d as i64, "music": tl.music.is_some(), "markers": tl.markers.len(),
        "notes": tl.notes, "not_exported": not_exported});
    Ok(v.as_object().unwrap().clone())
}
