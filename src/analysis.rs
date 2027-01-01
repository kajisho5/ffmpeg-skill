//! What the measuring tools share (ffmpeg-skill's `_common.probe` measurement helpers and
//! runner.run_analysis): an ffmpeg measurement run under --timeout and never recorded unless
//! asked, the picture decoded from a time on the file's clock (picture_seek), the frame a
//! non-square-pixel picture is measured in (display_size, square_pixels), the sound decoded to mono
//! PCM and its RMS envelope, a picture decoded to small grey frames, scdet's scene cuts, and the
//! guards of a side file a tool writes itself (guard_sidecar, write_sidecar).

use crate::bounds::{
    as_file, refuse_changed_output, refuse_input_outside, refuse_output_outside, remember,
};
use crate::decision::truthy;
use crate::probe::{Role, fraction, probe};
use crate::py::{cmdline, repr};
use crate::runner::{
    Lock, Output, capture_plain, check_output_path, fail, guard_input_names, limit_for, realpath,
    refuse_existing_outputs, refuse_url_media, require_tool, same_file, sibling_temp, timed_out,
};
use crate::state::{DieOpts, die_hint, die_with, parse_py_float, record_skip, refuse, st};
use serde_json::{Value, json};
use std::path::Path;

pub const PROBED_VIDEO: &str = "V:0";
pub const PROBED_AUDIO: &str = "a:0";

/// run_analysis(): an ffmpeg measurement (to `-f null`, a pipe): guarded like any input, under
/// --timeout, run under --dry-run too, listed in `commands` only with `record`; with `check` a
/// failure ends the run as kind ffmpeg.
pub fn run_analysis(cmd: Vec<String>, check: bool, record: bool) -> Output {
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    if record {
        st().commands.push(cmdline(&cmd));
    }
    let limit = limit_for(&cmd);
    let Some(out) = capture_plain(&cmd, limit, false) else {
        timed_out(&cmd, limit.unwrap_or(0.0))
    };
    if check && out.code != 0 {
        fail(&cmd, out.code, &out.stderr, None);
    }
    out
}

/// probe(path, required=False): {} for a path that is not there.
pub fn probe_soft(path: &str) -> Value {
    let p = Path::new(path);
    if !p.exists() {
        return json!({});
    }
    if p.is_dir() || (p.is_file() && p.metadata().map(|m| m.len() == 0).unwrap_or(false)) {
        return json!({});
    }
    probe(path, Role::Input)
}

/// dry_run_input_pending(): under --dry-run an input an earlier stage would write is not there yet;
/// the measurement is skipped and the skip recorded.
pub fn dry_run_input_pending(path: &str) -> bool {
    if st().dry_run && !Path::new(path).exists() {
        record_skip(
            &format!(
                "[dry-run] {path} does not exist yet (an earlier dry-run stage would write it); measurement skipped"
            ),
            "measurement_input_pending",
            vec![("path", json!(path))],
        );
        return true;
    }
    false
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// decision.picture_seek(meta, at, seconds=...): the input options and the filter head of a
/// picture decode from `at` on the file's clock, the seek 1 s early (10 s on MPEG-TS/PS).
pub fn picture_seek(meta: &Value, at: f64, seconds: Option<f64>) -> (Vec<String>, String) {
    picture_seek_kf(meta, at, 1.0, seconds)
}

/// picture_seek(meta, at, keyframe_seek, seconds): the seek `keyframe_seek` early on a demuxer
/// that seeks to keyframes (10 s on MPEG-TS/PS whatever it is).
pub fn picture_seek_kf(
    meta: &Value,
    at: f64,
    keyframe_seek: f64,
    seconds: Option<f64>,
) -> (Vec<String>, String) {
    let fmt = meta["format"].as_str().unwrap_or("");
    let by_timestamp = fmt.split(',').any(|f| f == "mpegts" || f == "mpeg");
    let m = (if by_timestamp { 10.0 } else { keyframe_seek })
        .min(at)
        .max(0.0);
    let zero = num(&meta["start_time"]).unwrap_or(0.0);
    let trim = if at > 0.0 || seconds.is_some() {
        let end = seconds
            .map(|s| format!(":end={:.6}", at + s))
            .unwrap_or_default();
        format!("trim=start={at:.6}{end},")
    } else {
        String::new()
    };
    let mut pre = vec!["-copyts".to_string()];
    if at > 0.0 {
        pre.push("-ss".into());
        pre.push(format!("{:.6}", at - m));
    }
    (pre, format!("setpts=PTS{:+.6}/TB,{trim}", -zero))
}

/// probe.is_still_input(meta): one picture read by an image demuxer.
pub fn is_still_input(meta: &Value) -> bool {
    let fmt = meta["format"].as_str().unwrap_or("");
    !truthy(&meta["dry_run"]) && (fmt == "image2" || fmt.ends_with("_pipe"))
}

/// fonts._GENERIC_FAMILIES
const GENERIC: [&str; 9] = [
    "sans",
    "sansserif",
    "serif",
    "mono",
    "monospace",
    "cursive",
    "fantasy",
    "systemui",
    "emoji",
];

/// A name that is no family but a kind of one: any font answers to it. An empty name is one, too.
pub fn generic_family(name: &str) -> bool {
    GENERIC.contains(&family_key(name).as_str())
}

/// fonts._family_key()
pub fn family_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// fonts.resolve_font(): (file, its first family) that fc-match (the Fonts folder on Windows)
/// resolves `name` to, and whether that family is not the one asked for; None when nothing resolved.
pub fn resolve_font(name: &str) -> Option<(String, Option<String>, bool)> {
    if crate::os::WINDOWS {
        return crate::os::windows_font(name, &GENERIC);
    }
    let exe = crate::runner::which("fc-match")?;
    let out = std::process::Command::new(exe)
        .args(["--format=%{file}\n%{family}\n", name])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let lines = py_splitlines(&text);
    let path = lines.first().map(|l| l.trim()).unwrap_or("").to_string();
    if path.is_empty() || !Path::new(&path).exists() {
        return None;
    }
    let families: Vec<String> = lines
        .get(1)
        .map(|l| {
            l.split(',')
                .map(|f| f.trim().to_string())
                .filter(|f| !f.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let key = family_key;
    let wanted = key(name);
    let met = wanted.is_empty()
        || GENERIC.contains(&wanted.as_str())
        || families.is_empty()
        || families.iter().any(|f| {
            let k = key(f);
            !k.is_empty() && (wanted.starts_with(&k) || k.starts_with(&wanted))
        });
    Some((path, families.first().cloned(), !met))
}

/// fonts.default_font_file(name): the file the family resolves to.
pub fn default_font_file(name: &str) -> Option<String> {
    resolve_font(name).map(|r| r.0)
}

/// seek_args(path, at, seconds)
pub fn seek_args(path: &str, at: f64, seconds: Option<f64>) -> (Vec<String>, String) {
    picture_seek(&probe_soft(path), at, seconds)
}

/// (w, h, SAR as num/den) of the frame the graph receives: rotation applied.
fn square_size(video: &Value) -> (i64, i64, (i64, i64)) {
    let w = video["width"].as_i64().unwrap_or(0);
    let h = video["height"].as_i64().unwrap_or(0);
    let sar = fraction(
        &video["sample_aspect_ratio"]
            .as_str()
            .unwrap_or("")
            .replace(':', "/"),
    )
    .unwrap_or((1, 1));
    let rot = video["rotation"].as_f64();
    if matches!(rot, Some(r) if [90.0, -90.0, 270.0, -270.0].contains(&r)) {
        (h, w, (sar.1, sar.0))
    } else {
        (w, h, sar)
    }
}

/// round(n / d) of a positive fraction, halves to even (Fraction.__round__).
fn round_frac(n: i128, d: i128) -> i128 {
    let (q, r) = (n.div_euclid(d), n.rem_euclid(d));
    match (2 * r).cmp(&d) {
        std::cmp::Ordering::Less => q,
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => q + (q & 1),
    }
}

/// display_size(): the displayed frame in square pixels (0x0 when unknown).
pub fn display_size(video: &Value) -> (i64, i64) {
    let (mut w, h, (sn, sd)) = square_size(video);
    if w != 0 && h != 0 && sn != sd {
        w = (round_frac(w as i128 * sn as i128, 2 * sd as i128) as i64 * 2).max(2);
    }
    (w, h)
}

/// square_pixels(): "scale=W:H,setsar=1" for a non-square-pixel picture, else "".
pub fn square_pixels(video: &Value) -> String {
    let (w, h, (sn, sd)) = square_size(video);
    if w == 0 || h == 0 || sn == sd {
        return String::new();
    }
    let (dw, dh) = display_size(video);
    format!("scale={dw}:{dh},setsar=1")
}

/// square_pixels_note(video, what)
pub fn square_pixels_note(video: &Value, what: &str) -> Option<String> {
    if square_pixels(video).is_empty() {
        return None;
    }
    let (w, h, _) = square_size(video);
    let (dw, dh) = display_size(video);
    Some(format!(
        "{what} stores non-square pixels (SAR {}): its {w}x{h} picture was scaled to {dw}x{dh} square pixels, its display aspect",
        crate::py::py_str(&video["sample_aspect_ratio"])
    ))
}

/// decode_pcm_mono(path, rate, check=False): the first audio track as mono samples in [-1, 1) on
/// the file's clock; [] when it cannot be decoded.
pub fn decode_pcm_mono(path: &str, rate: i64) -> Vec<f64> {
    decode_pcm_mono_at(path, rate, None, 0.0)
}

/// decode_pcm_mono(path, rate, seconds=, start=): a file that cannot be decoded ends the run.
pub fn decode_pcm_mono_checked(
    path: &str,
    rate: i64,
    seconds: Option<f64>,
    start: f64,
) -> Vec<f64> {
    decoded(path, rate, seconds, start).unwrap_or_else(|stderr| undecoded(path, &stderr))
}

fn undecoded(path: &str, stderr: &str) -> ! {
    let err = stderr.trim();
    let mut opts = DieOpts::default();
    if let Some((reason, hint, details)) = crate::runner::classify_ffmpeg_failure(err) {
        (opts.reason, opts.hint, opts.details) = (Some(reason), Some(hint), Some(details));
    }
    die_with(
        "ffmpeg",
        format!("could not decode audio from {path}:\n{err}"),
        opts,
    )
}

/// The whole sound as it is decoded, two bytes a sample; a file that cannot be decoded ends the run.
pub fn decode_whole(path: &str, track: &str, rate: i64) -> Vec<i16> {
    let mut all = vec![];
    let ran = stream_pcm(path, track, rate, |piece| all.extend_from_slice(piece));
    match ran {
        Ok(()) => all,
        Err(stderr) => undecoded(path, &stderr),
    }
}

/// decode_pcm_mono(path, rate, seconds=, start=, check=False)
pub fn decode_pcm_mono_at(path: &str, rate: i64, seconds: Option<f64>, start: f64) -> Vec<f64> {
    decoded(path, rate, seconds, start).unwrap_or_default()
}

/// The samples, or what ffmpeg says when there are none.
fn decoded(path: &str, rate: i64, seconds: Option<f64>, start: f64) -> Result<Vec<f64>, String> {
    decode_channel(path, rate, seconds, start, None)
}

pub fn decode_channel(
    path: &str,
    rate: i64,
    seconds: Option<f64>,
    start: f64,
    channel: Option<usize>,
) -> Result<Vec<f64>, String> {
    let out = run_analysis(
        pcm_call(path, PROBED_AUDIO, rate, seconds, start, channel),
        false,
        false,
    );
    if out.code != 0 || out.raw.is_empty() {
        return Err(out.stderr);
    }
    let samples = out.raw.as_chunks::<2>().0.iter();
    Ok(samples
        .map(|b| i16::from_le_bytes(*b) as f64 / 32768.0)
        .collect())
}

/// A length of a block in samples, and what is done with every block.
pub type Reader<'a> = (usize, &'a mut dyn FnMut(&[f64]));

/// What [`decode_pcm_mono`] gives, handed over in blocks, so that a long recording is never held whole. Each
/// of `readers` is a block length in samples and what is done with every block; the last may be shorter.
/// False when the file cannot be decoded: what was handed over is then no measurement.
pub fn read_pcm_mono(path: &str, rate: i64, readers: &mut [Reader]) -> bool {
    let mut held: Vec<Vec<f64>> = readers.iter().map(|_| vec![]).collect();
    let ran = stream_pcm(path, PROBED_AUDIO, rate, |piece| {
        let samples: Vec<f64> = piece.iter().map(|s| *s as f64 / 32768.0).collect();
        for ((step, each), held) in readers.iter_mut().zip(&mut held) {
            held.extend_from_slice(&samples);
            let whole = held.len() / *step * *step;
            held[..whole].chunks(*step).for_each(&mut **each);
            held.drain(..whole);
        }
    });
    for ((_, each), held) in readers.iter_mut().zip(&held) {
        if !held.is_empty() {
            each(held);
        }
    }
    ran.is_ok()
}

/// An audio track as mono samples, a piece at a time, or what ffmpeg says when there are none.
fn stream_pcm(
    path: &str,
    track: &str,
    rate: i64,
    mut each: impl FnMut(&[i16]),
) -> Result<(), String> {
    let cmd = guard_input_names(pcm_call(path, track, rate, None, 0.0, None));
    refuse_url_media(&cmd);
    let limit = limit_for(&cmd);
    let mut any = false;
    let ran = crate::runner::stream_whole(&cmd, 1 << 16, limit, |piece| {
        any = true;
        let samples = piece.as_chunks::<2>().0.iter();
        let samples: Vec<i16> = samples.map(|b| i16::from_le_bytes(*b)).collect();
        each(&samples);
        true
    });
    let Some(out) = ran else {
        timed_out(&cmd, limit.unwrap_or(0.0))
    };
    if out.code == 0 && any {
        Ok(())
    } else {
        Err(out.stderr)
    }
}

/// The call that decodes an audio track (`a:0`) to mono samples on the clock of the file.
fn pcm_call(
    path: &str,
    track: &str,
    rate: i64,
    seconds: Option<f64>,
    start: f64,
    channel: Option<usize>,
) -> Vec<String> {
    crate::planfile::reads(path);
    let ffmpeg = require_tool("ffmpeg");
    let pan = channel
        .map(|n| format!(",pan=mono|c0=c{n}"))
        .unwrap_or_default();
    let origin = num(&probe_soft(path)["start_time"]).unwrap_or(0.0) + start;
    let mut cmd: Vec<String> = [
        ffmpeg.as_str(),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-copyts",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if start != 0.0 {
        cmd.extend(["-ss".to_string(), format!("{start:.3}")]);
    }
    cmd.extend(["-i".to_string(), path.to_string()]);
    if let Some(t) = seconds {
        cmd.extend(["-t".to_string(), format!("{t:.3}")]);
    }
    cmd.extend(
        [
            "-map",
            &format!("0:{track}"),
            "-vn",
            "-af",
            &format!("asetpts=PTS-{origin:.6}/TB,aresample=async=1:first_pts=0{pan}"),
            "-ac",
            "1",
            "-ar",
            &rate.to_string(),
            "-f",
            "s16le",
            "-",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    cmd
}

/// rms_envelope(samples, step): RMS per block of `step` samples, the short tail block kept.
pub fn rms_envelope(samples: &[f64], step: usize) -> Vec<f64> {
    let step = step.max(1);
    samples.chunks(step).map(rms).collect()
}

pub fn rms(block: &[f64]) -> f64 {
    (block.iter().fold(0.0, |s, x| s + x * x) / block.len() as f64).sqrt()
}

/// decode_gray_frames(path, fps, w, h, start=, seconds=, check=False): 8-bit grey frames.
pub fn decode_gray_frames(
    path: &str,
    fps: f64,
    width: usize,
    height: usize,
    start: f64,
    seconds: Option<f64>,
) -> Vec<Vec<u8>> {
    let ffmpeg = require_tool("ffmpeg");
    let (pre, head) = seek_args(path, start, seconds.map(|s| s.max(0.0)));
    let mut cmd: Vec<String> = vec![
        ffmpeg,
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
    ];
    cmd.extend(pre);
    cmd.extend([
        "-i".into(),
        path.to_string(),
        "-map".into(),
        format!("0:{PROBED_VIDEO}"),
        "-vf".into(),
        format!(
            "{head}fps={},scale={width}:{height}:flags=area,format=gray",
            crate::py::g(fps)
        ),
        "-f".into(),
        "rawvideo".into(),
        "-".into(),
    ]);
    let out = run_analysis(cmd, false, false);
    if out.code != 0 || out.raw.is_empty() {
        return vec![];
    }
    out.raw
        .chunks_exact(width * height)
        .map(<[u8]>::to_vec)
        .collect()
}

/// `frame:(\d+)\s+pts:\d+\s+pts_time:([0-9.]+)` at the start of a line.
fn score_line(line: &str) -> Option<(i64, f64)> {
    let rest = line.strip_prefix("frame:")?;
    let n_end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if n_end == 0 {
        return None;
    }
    let frame: i64 = rest[..n_end].parse().ok()?;
    let rest = &rest[n_end..];
    let t = rest.trim_start_matches(char::is_whitespace);
    if t.len() == rest.len() {
        return None;
    }
    let rest = t.strip_prefix("pts:")?;
    let d = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if d == 0 {
        return None;
    }
    let rest = &rest[d..];
    let t = rest.trim_start_matches(char::is_whitespace);
    if t.len() == rest.len() {
        return None;
    }
    let rest = t.strip_prefix("pts_time:")?;
    let e = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    if e == 0 {
        return None;
    }
    let time: f64 = rest[..e].parse().ok()?;
    Some((frame, time))
}

/// detect_scenes(path, threshold, min_len, duration, ratio): the cut times, 0.0 first.
pub fn detect_scenes(
    path: &str,
    threshold: f64,
    min_len: f64,
    duration: f64,
    ratio: f64,
) -> Vec<f64> {
    let ffmpeg = require_tool("ffmpeg");
    let (pre, head) = seek_args(path, 0.0, None);
    let mut cmd: Vec<String> = vec![ffmpeg, "-hide_banner".into(), "-nostdin".into()];
    cmd.extend(pre);
    cmd.extend([
        "-i".into(),
        path.to_string(),
        "-map".into(),
        format!("0:{PROBED_VIDEO}"),
        "-an".into(),
        "-vf".into(),
        format!("{head}scale=320:-2,scdet=threshold=0,metadata=print:file=-"),
        "-f".into(),
        "null".into(),
        "-".into(),
    ]);
    let out = run_analysis(cmd, true, false);
    let mut by_frame: std::collections::BTreeMap<i64, (f64, f64)> = Default::default();
    let mut cur: Option<(i64, f64)> = None;
    for line in py_splitlines(&out.stdout) {
        if let Some(m) = score_line(line) {
            cur = Some(m);
            continue;
        }
        if let (Some(v), Some(c)) = (line.strip_prefix("lavfi.scd.score="), cur)
            && let Some(s) = parse_py_float(v)
        {
            by_frame.insert(c.0, (c.1, s));
        }
    }
    let mut cuts = vec![0.0];
    let Some((&last, _)) = by_frame.iter().next_back() else {
        return cuts;
    };
    let n = (last + 1).max(0) as usize;
    let times: Vec<f64> = (0..n)
        .map(|i| by_frame.get(&(i as i64)).map(|x| x.0).unwrap_or(-1.0))
        .collect();
    let scores: Vec<f64> = (0..n)
        .map(|i| by_frame.get(&(i as i64)).map(|x| x.1).unwrap_or(0.0))
        .collect();
    let w = 12;
    for (i, &sc) in scores.iter().enumerate() {
        if sc < threshold {
            continue;
        }
        let lo = i.saturating_sub(w);
        let hi = (i + w + 1).min(scores.len());
        let mut neigh: Vec<f64> = scores[lo..i]
            .iter()
            .chain(&scores[i + 1..hi])
            .copied()
            .collect();
        neigh.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med = neigh.get(neigh.len() / 2).copied().unwrap_or(0.0);
        if sc < ratio * med.max(0.5) {
            continue;
        }
        let j0 = i.saturating_sub(2);
        let j1 = (i + 3).min(scores.len());
        if (j0..j1).any(|j| j != i && scores[j] > sc) {
            continue;
        }
        let t = times[i];
        if t - cuts.last().unwrap() >= min_len {
            cuts.push(t);
        }
    }
    if duration - cuts.last().unwrap() < min_len && cuts.len() > 1 {
        cuts.pop();
    }
    cuts
}

/// str.splitlines(): every line break Python knows, the breaks dropped.
pub fn py_splitlines(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let brk = matches!(
            c,
            '\n' | '\r'
                | '\x0b'
                | '\x0c'
                | '\x1c'
                | '\x1d'
                | '\x1e'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );
        if brk {
            out.push(&s[start..i]);
            let mut next = i + c.len_utf8();
            if c == '\r'
                && let Some(&(j, '\n')) = it.peek()
            {
                it.next();
                next = j + 1;
            }
            start = next;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// str.strip(): Python's whitespace, which includes the separators \x1c-\x1f.
pub fn py_strip(s: &str) -> &str {
    let ws = |c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c);
    s.trim_matches(ws)
}

/// The first `n` characters (a Python slice [:n]).
pub fn chars_upto(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// emit.input_length(): an input's length; an unread one is refused.
pub fn input_length(meta: &Value, path: &str) -> f64 {
    let length = crate::probe::played(meta);
    let fmt = meta["format"].as_str().unwrap_or("");
    let still = fmt == "image2" || fmt.ends_with("_pipe");
    if length.is_none() && !truthy(&meta["dry_run"]) && !still {
        die_hint(
            format!(
                "the length of {path} could not be read: neither its container nor its streams state one, and this operation is computed from the input's length"
            ),
            "remux the file so its container states a length (ffmpeg-skill export INPUT --preset copy -o remuxed.mkv), then run this on the remux",
        );
    }
    length.unwrap_or(0.0)
}

/// emit.own_length(): one probed stream's own length.
pub fn own_length(s: &Value) -> Option<f64> {
    let fin = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    if let Some(d) = fin(&s["duration"])
        && d > 0.0
    {
        return Some(d);
    }
    let tagged = fin(&s["tagged_duration"])?;
    let length = tagged - fin(&s["start_time"]).unwrap_or(0.0).max(0.0);
    (length > 0.0).then_some(length)
}

/// runner.guard_sidecar(path, *inputs, siblings=...): the output guards of a side file a tool
/// writes itself, before anything runs.
pub fn guard_sidecar(path: &str, inputs: &[&str], siblings: &[&str]) {
    if path.is_empty() {
        return;
    }
    for other in siblings {
        if !other.is_empty() && same_file(other, path) {
            refuse(
                "input",
                "output_path_taken",
                format!(
                    "{} is also another file this run writes ({}); give each its own path",
                    repr(path),
                    repr(other)
                ),
                None,
                json!({"output": path, "other": other}),
            );
        }
    }
    check_output_path(&[path.to_string()]);
    if path != "/dev/null" {
        // "-" and "pipe:1" are files of that name here, not ffmpeg's stdout
        refuse_output_outside(&as_file(path));
    }
    let real = realpath(path);
    for inp in inputs.iter().filter(|i| !i.is_empty()) {
        if same_file(inp, path) {
            refuse(
                "input",
                "output_is_input",
                format!(
                    "refusing to run: output {} is the same file as input {} (the result would replace the source) -- choose a different --output/-o path",
                    repr(path),
                    repr(inp)
                ),
                None,
                json!({"output": path, "input": inp, "resolved": real}),
            );
        }
    }
    refuse_existing_outputs(&[path.to_string()]);
}

/// runner.write_sidecar(): the text written under the path's output lock, the file counted as this
/// run's own: an existing one in place, a new one linked into place, so one that appeared since the
/// output check is not written over.
pub fn write_sidecar(path: &str, text: &str) {
    {
        let _lock = Lock::take(path);
        refuse_changed_output(path, None);
        let tmp = sibling_temp(path, "side");
        let there = Path::new(path).exists();
        let wrote = crate::files::own(&tmp, crate::os::text_mode(text)).and_then(|_| {
            if there {
                return crate::files::renew(&tmp, path);
            }
            crate::files::put_new(&tmp, path).or_else(|_| {
                refuse_changed_output(path, Some(&tmp));
                crate::files::put(&tmp, path)
            })
        });
        let _ = std::fs::remove_file(&tmp);
        if let Err(e) = wrote {
            crate::state::die_with(
                "output",
                format!("could not write {path}: {e}"),
                Default::default(),
            );
        }
    }
    remember(path);
}

/// emit.refuse_still(meta, path, why): a still picture where a clip with a length is needed.
pub fn refuse_still(meta: &Value, path: &str, why: &str) {
    let fmt = meta["format"].as_str().unwrap_or("");
    if truthy(&meta["dry_run"]) || !(fmt == "image2" || fmt.ends_with("_pipe")) {
        return;
    }
    die_hint(
        format!("{path} is a still picture (one image, no length of its own): {why}"),
        "make a clip of the still first (ffmpeg-skill insert STILL --duration SECONDS), then run this on that clip",
    );
}

/// runner.normalize_text(): no leading BOM, every line end `\n` (`\r*\n` and a lone `\r`).
pub fn normalize_text(text: &str) -> String {
    let t = text.trim_start_matches('\u{feff}');
    let mut out = String::with_capacity(t.len());
    let mut pending_cr = 0usize;
    for c in t.chars() {
        match c {
            '\r' => pending_cr += 1,
            '\n' => {
                pending_cr = 0;
                out.push('\n');
            }
            c => {
                for _ in 0..pending_cr {
                    out.push('\n');
                }
                pending_cr = 0;
                out.push(c);
            }
        }
    }
    for _ in 0..pending_cr {
        out.push('\n');
    }
    out
}

/// runner.read_text_or_die(path, flag): a caller's UTF-8 text file, or a `kind: input` refusal
/// naming the flag.
pub fn read_text_or_die(path: &str, flag: &str) -> String {
    refuse_input_outside(path);
    let p = Path::new(path);
    if p.is_dir() {
        crate::state::die(format!("{flag}: {path} is a directory, not a text file"));
    }
    let bytes = match std::fs::read(p) {
        Ok(b) => {
            crate::planfile::reads(path);
            b
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            crate::state::die(format!("{flag}: {path} does not exist"))
        }
        Err(e) => {
            let strerror = crate::os::strerror(&e);
            crate::state::die(format!("{flag}: cannot read {path}: {strerror}"))
        }
    };
    match String::from_utf8(bytes) {
        Ok(t) => normalize_text(&t),
        Err(e) => {
            let err = e.utf8_error();
            let at = err.valid_up_to();
            let b = e.as_bytes()[at];
            let reason = match err.error_len() {
                None => "unexpected end of data",
                Some(_) if !(0xc2..=0xf4).contains(&b) => "invalid start byte",
                Some(_) => "invalid continuation byte",
            };
            crate::state::die(format!(
                "{flag}: {path} is not UTF-8 text ({reason} at byte {at}); save it as UTF-8"
            ))
        }
    }
}

/// probe.sound_clock(meta, start, pad): a sound-only decode's filter on the file's clock.
pub fn sound_clock(meta: &Value, start: f64, pad: bool) -> String {
    let s = meta["start_time"].as_f64().unwrap_or(0.0) + start;
    let mut f = format!("asetpts=PTS-{s:.6}/TB");
    if pad {
        f.push_str(",aresample=async=1:first_pts=0");
    }
    f
}

/// re.search(r"\{[^{}]*\"input_i\"[^{}]*\}", stderr): the loudnorm summary.
pub fn loudnorm_json(stderr: &str) -> Option<Value> {
    let b = stderr.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'{' && b[j] != b'}' {
                j += 1;
            }
            if j < b.len() && b[j] == b'}' && stderr[i..j].contains("\"input_i\"") {
                return serde_json::from_str(&stderr[i..=j]).ok();
            }
            i = j;
            continue;
        }
        i += 1;
    }
    None
}

/// The integrated loudness and the true peak of a file's first audio track, -inf for silence; None
/// where FFmpeg measured nothing.
pub fn measure_loudness(path: &str) -> Option<(f64, f64)> {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(["-hide_banner", "-nostdin", "-i"].map(String::from));
    cmd.push(path.to_string());
    cmd.extend(["-map", "0:a:0", "-vn", "-af"].map(String::from));
    cmd.push("loudnorm=I=-14:TP=-1:LRA=11:print_format=json".into());
    cmd.extend(["-f", "null", "-"].map(String::from));
    let found = loudnorm_json(&run_analysis(cmd, false, true).stderr)?;
    let number = |k: &str| match &found[k] {
        Value::String(s) => crate::state::parse_py_float(s),
        v => v.as_f64(),
    };
    Some((number("input_i")?, number("input_tp")?))
}

/// loudness.py's measuring pass: the first audio track through loudnorm at I/TP/LRA (written as
/// Python's str() of a float), listed in `commands` with `record`; the run and the summary it
/// printed, if any.
pub fn loudnorm_pass(path: &str, i: f64, tp: f64, lra: f64) -> (Output, Option<Value>) {
    use crate::py::py_float;
    let cmd = vec![
        require_tool("ffmpeg"),
        "-hide_banner".into(),
        "-nostdin".into(),
        "-i".into(),
        path.to_string(),
        "-map".into(),
        format!("0:{PROBED_AUDIO}"),
        "-vn".into(),
        "-af".into(),
        format!(
            "aresample=192000:async=1:min_hard_comp=0.01:{},loudnorm=I={}:TP={}:LRA={}:print_format=json",
            crate::decision::KEEP_TOP_BAND,
            py_float(i),
            py_float(tp),
            py_float(lra)
        ),
        "-f".into(),
        "null".into(),
        "-".into(),
    ];
    let out = run_analysis(cmd, false, true);
    let found = loudnorm_json(&out.stderr);
    (out, found)
}

/// probe.detect_silences(path, threshold, min_silence): (start, end) of each silence, the end
/// infinite for one that runs to the end; listed in `commands`.
pub fn detect_silences(path: &str, threshold: f64, min_silence: f64) -> Vec<(f64, f64)> {
    if dry_run_input_pending(path) {
        return vec![];
    }
    let ffmpeg = require_tool("ffmpeg");
    let cmd: Vec<String> = vec![
        ffmpeg,
        "-hide_banner".into(),
        "-nostdin".into(),
        "-copyts".into(),
        "-i".into(),
        path.to_string(),
        "-map".into(),
        format!("0:{PROBED_AUDIO}"),
        "-vn".into(),
        "-af".into(),
        format!(
            "{},silencedetect=noise={}dB:d={}",
            sound_clock(&probe_soft(path), 0.0, true),
            crate::py::py_float(threshold),
            crate::py::py_float(min_silence)
        ),
        "-f".into(),
        "null".into(),
        "-".into(),
    ];
    let out = run_analysis(cmd, false, true);
    if out.code != 0 {
        let t: Vec<char> = py_strip(&out.stderr).chars().collect();
        let tail: String = t[t.len().saturating_sub(800)..].iter().collect();
        let cls = crate::runner::classify_ffmpeg_failure(&out.stderr);
        crate::state::die_with(
            "ffmpeg",
            format!("silencedetect failed:\n{tail}"),
            crate::state::DieOpts {
                hint: cls.as_ref().map(|c| c.1.clone()),
                reason: cls.as_ref().map(|c| c.0.clone()),
                details: cls.map(|c| c.2),
                ..Default::default()
            },
        );
    }
    // SIL_RE.findall(r"silence_(start|end): ([0-9.]+)")
    let mut silences = vec![];
    let mut start: Option<f64> = None;
    let s = &out.stderr;
    let mut i = 0;
    while let Some(p) = s[i..].find("silence_") {
        let at = i + p + "silence_".len();
        i = at;
        let rest = &s[at..];
        let (kind, rest) = if let Some(r) = rest.strip_prefix("start: ") {
            ("start", r)
        } else if let Some(r) = rest.strip_prefix("end: ") {
            ("end", r)
        } else {
            continue;
        };
        let n = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        if n == 0 {
            continue;
        }
        let Some(val) = parse_py_float(&rest[..n]) else {
            continue;
        };
        i = s.len() - rest.len() + n;
        if kind == "start" {
            start = Some(val);
        } else if let Some(st0) = start.take() {
            silences.push((st0, val));
        }
    }
    if let Some(st0) = start {
        silences.push((st0, f64::INFINITY));
    }
    silences
}

/// probe.measured_level_dbfs(path, seconds=None, audio_stream=N): volumedetect's peak, None if
/// unreadable.
pub fn measured_peak_dbfs(path: &str, audio_stream: i64) -> Option<f64> {
    let ffmpeg = require_tool("ffmpeg");
    let map = format!("0:a:{audio_stream}");
    let cmd: Vec<String> = [
        ffmpeg.as_str(),
        "-hide_banner",
        "-nostdin",
        "-i",
        path,
        "-map",
        &map,
        "-vn",
        "-af",
        "volumedetect",
        "-f",
        "null",
        "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = run_analysis(cmd, false, false);
    let read = |key: &str| -> Option<f64> {
        let i = out.stderr.find(key)?;
        let rest = out.stderr[i + key.len()..].trim_start();
        let n = rest
            .char_indices()
            .take_while(|(j, c)| c.is_ascii_digit() || *c == '.' || (*j == 0 && *c == '-'))
            .count();
        let (num, tail) = rest.split_at(n);
        if num.is_empty() || num == "-" || !tail.starts_with(" dB") {
            return None;
        }
        parse_py_float(num)
    };
    read("mean_volume:")?;
    read("max_volume:")
}
