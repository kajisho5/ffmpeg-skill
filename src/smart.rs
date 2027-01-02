//! cut --smart: a cut that encodes only the broken groups of pictures at each cut point (_smartcut).
//!
//! A segment of a progressive H.264 source is split at its keyframes: from its first picture to the
//! first keyframe after it (encoded again), the whole groups up to the last keyframe before its end
//! (copied), and from there to its last picture (encoded again). What is encoded again is matched to
//! the source, every part is MPEG-TS, where each keyframe carries its own settings, and the sound is cut
//! from the source on the same clock and encoded once.
//!
//! What was written is checked before it takes its place: every picture on the grid, every copied
//! packet as it is in the source, the pictures decoded from the output the ones that went in, and the
//! stream's settings the source's. Where any of it does not hold, the whole cut is encoded instead,
//! with the reason.

use crate::color::carried_tags;
use crate::cutting::{self as c, Packets};
use crate::decision::{aac_args, concat_list_line, seek_args, seek_margin, truthy};
use crate::round_to;
use crate::runner::{
    Output, ext_of, fail_if_classified, ffmpeg_base, require_tool, run_ffmpeg, run_ffmpeg_quiet,
    run_quiet,
};
use crate::state::{parse_py_float, st};
use serde_json::{Map, Value, json};

const MATCHED: [&str; 12] = [
    "codec_name",
    "profile",
    "level",
    "pix_fmt",
    "width",
    "height",
    "sample_aspect_ratio",
    "has_b_frames",
    "color_space",
    "color_range",
    "color_transfer",
    "color_primaries",
];
const EXTS: [&str; 4] = [".mp4", ".mov", ".m4v", ".mkv"];
/// So many pictures of a copied part are decoded and compared; all of an encoded one.
const DECODED_AT_MOST: usize = 300;
/// A seek lands on a keyframe from a little after it, and a copy stops a little before the next.
const SEEK_PAST: f64 = 0.0001;
const DTS_MARGIN: f64 = 0.0001;

/// Why the whole cut is encoded instead, and that in one word.
pub struct Fallback {
    pub reason: String,
    pub code: &'static str,
}

fn give_up<T>(reason: impl Into<String>, code: &'static str) -> Result<T, Fallback> {
    Err(Fallback {
        reason: reason.into(),
        code,
    })
}

/// What ffprobe says of the first picture stream.
pub fn params(path: &str) -> Option<Value> {
    let fields = format!("{},field_order,time_base,r_frame_rate", MATCHED.join(","));
    let cmd = [
        &require_tool("ffprobe"),
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        &format!("stream={fields}"),
        "-of",
        "json",
        path,
    ];
    let out = run_quiet(cmd.map(String::from).to_vec());
    let doc: Value = serde_json::from_str(&out.stdout).ok()?;
    let stream = doc["streams"].get(0)?.clone();
    (out.code == 0).then_some(stream)
}

fn profile(name: &str) -> Option<&'static str> {
    Some(match name {
        "Constrained Baseline" | "Baseline" => "baseline",
        "Main" => "main",
        "High" => "high",
        _ => return None,
    })
}

fn shown(v: &Value) -> String {
    crate::py::py_str(v)
}

/// The settings two streams do not share, as `field one/other`.
fn differences(want: &Value, got: &Value) -> Vec<String> {
    let plain = |field: &str, v: &Value| -> Value {
        match (field, v.as_str()) {
            ("profile", Some(p)) => json!(profile(p).unwrap_or(p)),
            ("sample_aspect_ratio", None | Some("0:1" | "N/A")) => json!("1:1"),
            _ => v.clone(),
        }
    };
    let differ = |f: &&&str| plain(f, &want[**f]) != plain(f, &got[**f]);
    let told = |f: &&str| format!("{f} {}/{}", shown(&want[*f]), shown(&got[*f]));
    MATCHED.iter().filter(differ).map(told).collect()
}

fn whole(v: &Value) -> i64 {
    match v {
        Value::String(s) => s.parse().unwrap_or(0),
        v => v.as_i64().unwrap_or(0),
    }
}

/// Pictures a second, as a fraction in its lowest terms.
fn rate(params: &Value) -> Option<(i64, i64)> {
    let text = params["r_frame_rate"].as_str()?;
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    let (n, d): (i64, i64) = (n.trim().parse().ok()?, d.trim().parse().ok()?);
    let (mut a, mut b) = (n.abs(), d.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (n > 0 && d > 0).then(|| (n / a, d / a))
}

/// Why this source or this file cannot be cut so.
pub fn ineligible(params: Option<&Value>, meta: &Value, ext: &str) -> Option<Fallback> {
    let Some(p) = params else {
        return give_up::<()>(
            "the source's video stream parameters could not be read",
            "params_unreadable",
        )
        .err();
    };
    let field = |k: &str| shown(&p[k]);
    let (reason, code) = if !EXTS.contains(&ext) {
        (
            format!("--smart writes {}; {ext} is not one", EXTS.join(", ")),
            "container",
        )
    } else if p["codec_name"] != "h264" {
        (
            format!(
                "--smart matches the source with libx264, so it takes H.264; this source is {}",
                field("codec_name")
            ),
            "codec",
        )
    } else if !["yuv420p", "yuvj420p"].contains(&field("pix_fmt").as_str()) {
        (
            format!(
                "--smart encodes 8-bit 4:2:0; this source is {}",
                field("pix_fmt")
            ),
            "pix_fmt",
        )
    } else if profile(&field("profile")).is_none() {
        (
            format!(
                "H.264 profile {} cannot be matched by libx264 here",
                field("profile")
            ),
            "profile",
        )
    } else if !(p["field_order"].is_null()
        || p["field_order"] == "progressive"
        || p["field_order"] == "unknown")
    {
        (
            format!("the source is interlaced ({})", field("field_order")),
            "interlaced",
        )
    } else if whole(&p["has_b_frames"]) > 2 {
        (
            format!(
                "a reorder depth of {} frames cannot be matched",
                field("has_b_frames")
            ),
            "reorder_depth",
        )
    } else if rate(p).is_none() {
        ("the source states no frame rate".to_string(), "frame_rate")
    } else if truthy(&meta["video"]["bt2020_or_hdr"]) {
        (
            "an HDR or BT.2020 source is encoded on the 10-bit HEVC line, not matched".to_string(),
            "hdr",
        )
    } else {
        return None;
    };
    Some(Fallback { reason, code })
}

/// libx264, set as the source was: profile, level, format, reorder depth and colour.
fn x264(p: &Value, crf: i64, preset: &str) -> Vec<String> {
    let level = whole(&p["level"]);
    let reorder = match whole(&p["has_b_frames"]) {
        0 => "bframes=0",
        1 => "bframes=3:b-pyramid=none",
        _ => "bframes=3:b-pyramid=normal",
    };
    let mut args = [
        "-c:v",
        "libx264",
        "-preset",
        preset,
        "-crf",
        &crf.to_string(),
        "-profile:v",
        profile(&shown(&p["profile"])).unwrap_or("high"),
        "-pix_fmt",
        &shown(&p["pix_fmt"]),
        "-x264-params",
        &format!("{reorder}:open-gop=0"),
    ]
    .map(String::from)
    .to_vec();
    if level != 0 {
        args.extend([
            "-level:v".into(),
            format!("{}.{}", level.div_euclid(10), level.rem_euclid(10)),
        ]);
    }
    args.extend(carried_tags(&[
        ("-colorspace", p["color_space"].as_str()),
        ("-color_primaries", p["color_primaries"].as_str()),
        ("-color_trc", p["color_transfer"].as_str()),
    ]));
    if let Some(range) = p["color_range"].as_str().filter(|r| *r != "unknown") {
        args.extend(["-color_range".into(), range.into()]);
    }
    args
}

/// One stretch of a segment, on the source's clock.
#[derive(Clone)]
struct Part {
    segment: usize,
    copied: bool,
    start: f64,
    /// Where the next picture is that no longer belongs to it; none runs to the end.
    end: Option<f64>,
    frames: Option<usize>,
    /// The decoding times of its keyframe's successor, where a copy stops.
    stops: Option<f64>,
    path: String,
    seek: f64,
    long: Option<f64>,
}

impl Part {
    fn new(copied: bool, start: f64, end: Option<f64>, frames: Option<usize>) -> Part {
        Part {
            segment: 0,
            copied,
            start,
            end,
            frames,
            stops: None,
            path: String::new(),
            seek: 0.0,
            long: None,
        }
    }
}

/// plan_segment(): a segment's parts, from the source's packets.
fn plan(p: &Packets, (s, e): (f64, f64), vend: Option<f64>) -> Result<Vec<Part>, Fallback> {
    let mut frames: Vec<f64> = p.list.iter().filter_map(|x| x.0).collect();
    frames.sort_by(f64::total_cmp);
    let between = |lo: f64, hi: Option<f64>| {
        let inside = |t: &&f64| **t >= lo - 1e-6 && hi.is_none_or(|hi| **t < hi - 1e-6);
        frames.iter().filter(inside).copied().collect::<Vec<f64>>()
    };
    let inside = between(s, Some(e));
    let (Some(&first), Some(&last)) = (inside.first(), inside.last()) else {
        return give_up(
            format!("no frame of the source lies in {s:.3}-{e:.3}s"),
            "no_frames",
        );
    };
    let to_end = vend.is_some_and(|v| e >= v - 1e-6);
    let bound = match to_end {
        true => None,
        false => frames.iter().find(|t| **t >= e - 1e-6).copied(),
    };
    if bound.is_none() && !to_end {
        return give_up(format!("the frames after {e:.3}s were not read"), "packets");
    }
    let whole = |end| vec![Part::new(false, first, end, Some(inside.len()))];
    // (its place in the packets, when it is shown, when it is decoded)
    let keys: Vec<(usize, f64, f64)> = p
        .list
        .iter()
        .enumerate()
        .filter_map(|(i, x)| Some((i, x.0?, x.1.filter(|_| x.2)?)))
        .collect();
    let from = keys.iter().find(|k| k.1 >= first - 1e-6);
    let Some(&(i, shown, decoded)) = from.filter(|k| k.1 <= last + 1e-6) else {
        return Ok(whole(bound));
    };
    if c::gop_is_open(p, i) {
        return give_up(
            format!(
                "the keyframe at {shown:.3}s opens its GOP (frames decoded after it are shown before it), so a copy cannot start there"
            ),
            "open_gop",
        );
    }
    let stop = keys
        .iter()
        .rfind(|k| !to_end && k.2 > decoded + 1e-9 && bound.is_none_or(|b| k.1 <= b + 1e-6));
    if let Some(k) = stop.filter(|k| c::gop_is_open(p, k.0)) {
        return give_up(
            format!(
                "the keyframe at {:.3}s opens its GOP, so the copy cannot stop there",
                k.1
            ),
            "open_gop",
        );
    }
    if stop.is_none() && !to_end {
        return Ok(whole(bound));
    }
    let mut parts = vec![];
    if first < shown - 1e-6 {
        let n = between(first, Some(shown)).len();
        parts.push(Part::new(false, first, Some(shown), Some(n)));
    }
    let mut copy = Part::new(true, shown, stop.map(|k| k.1), None);
    copy.stops = stop.map(|k| k.2);
    parts.push(copy);
    if let Some(k) = stop.filter(|k| bound.is_none_or(|b| k.1 < b - 1e-6)) {
        let n = between(k.1, bound).len();
        if n > 0 {
            parts.push(Part::new(false, k.1, bound, Some(n)));
        }
    }
    Ok(parts)
}

fn lines(text: &str) -> Vec<&str> {
    let lines = text.lines().map(str::trim);
    lines.filter(|l| !l.is_empty()).collect()
}

/// (size, hash) of every packet or picture framemd5 lists.
fn hashes(cmd: Vec<String>, of: &str, code: &'static str) -> Result<Vec<(i64, String)>, Fallback> {
    let out = run_ffmpeg_quiet(cmd.clone());
    fail_if_classified(&out, &cmd);
    if out.code != 0 {
        let last = lines(&out.stderr).last().map(|l| l.to_string());
        return give_up(
            format!(
                "the check could not hash {of}: {}",
                last.unwrap_or_else(|| format!("exit code {}", out.code))
            ),
            code,
        );
    }
    let row = |line: &str| {
        let columns: Vec<&str> = line.split(',').map(str::trim).collect();
        Some((columns.get(4)?.parse().ok()?, columns.get(5)?.to_string()))
    };
    let rows = out.stdout.lines().filter(|l| !l.starts_with('#'));
    Ok(rows.filter_map(row).collect())
}

fn quietly() -> Vec<String> {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(["-hide_banner", "-loglevel", "error", "-nostdin"].map(String::from));
    cmd
}

/// Every packet of the picture without what a change of settings adds to it.
fn packet_hashes(
    path: &str,
    within: Option<(f64, Option<f64>)>,
) -> Result<Vec<(i64, String)>, Fallback> {
    let mut cmd = quietly();
    if let Some((seek, _)) = within {
        cmd.extend(["-ss".into(), format!("{seek:.6}")]);
    }
    cmd.extend(["-i".into(), path.into()]);
    if let Some(long) = within.and_then(|w| w.1) {
        cmd.extend(["-t".into(), format!("{long:.6}")]);
    }
    cmd.extend(
        [
            "-map",
            "0:v:0",
            "-c",
            "copy",
            "-bsf:v",
            "h264_mp4toannexb,filter_units=remove_types=7|8|9",
            "-f",
            "framemd5",
            "-",
        ]
        .map(String::from),
    );
    hashes(cmd, path, "packets")
}

/// `count` decoded pictures from `at` on.
fn frame_hashes(path: &str, at: Option<f64>, count: usize) -> Result<Vec<(i64, String)>, Fallback> {
    let mut cmd = quietly();
    if let Some(at) = at.filter(|a| *a > 0.0) {
        cmd.extend(["-ss".into(), format!("{at:.6}")]);
    }
    cmd.extend(["-i".into(), path.into()]);
    cmd.extend(
        [
            "-map",
            "0:v:0",
            "-frames:v",
            &count.to_string(),
            "-flags:v",
            "+bitexact",
            "-fflags",
            "+bitexact",
            "-f",
            "framemd5",
            "-",
        ]
        .map(String::from),
    );
    hashes(cmd, path, "decode")
}

/// When each picture is shown, in order.
fn picture_times(path: &str) -> Vec<f64> {
    let cmd = [
        &require_tool("ffprobe"),
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time",
        "-of",
        "csv=p=0",
        path,
    ];
    let out = run_quiet(cmd.map(String::from).to_vec());
    let time = |l: &str| parse_py_float(l.trim_matches(','));
    let mut times: Vec<f64> = out.stdout.split_whitespace().filter_map(time).collect();
    times.sort_by(f64::total_cmp);
    times
}

fn write(cmd: Vec<String>, what: &str) -> Result<(), Fallback> {
    let out: Output = run_ffmpeg(cmd.clone(), false);
    fail_if_classified(&out, &cmd);
    if out.code == 0 {
        return Ok(());
    }
    let said = lines(&out.stderr);
    let why = said.iter().find(|l| l.contains("rror")).or(said.last());
    let why = why.map_or_else(|| format!("exit code {}", out.code), |l| l.to_string());
    give_up(format!("ffmpeg could not write {what}: {why}"), "encode")
}

/// What the cut is made of and with.
pub struct Job<'a> {
    pub src: &'a str,
    pub segments: &'a [(f64, f64)],
    pub dst: &'a str,
    pub meta: &'a Value,
    pub params: &'a Value,
    pub packets: &'a Packets,
    pub crf: i64,
    pub preset: &'a str,
    pub tmp: &'a str,
    /// Where the picture ends.
    pub vend: Option<f64>,
    pub declick: f64,
}

/// A format whose start ffmpeg works out anew from the streams it is to read.
fn by_timestamp(meta: &Value) -> bool {
    let format = meta["format"].as_str().unwrap_or("");
    format.split(',').any(|f| matches!(f, "mpegts" | "mpeg"))
}

fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// execute(): the parts, the join and its checks. The document a result carries as `smart`.
pub fn cut(j: &Job) -> Result<Map<String, Value>, Fallback> {
    let (num, den) = rate(j.params).unwrap_or((30, 1));
    let frame = den as f64 / num as f64;
    let half = frame / 2.0;
    let encoder = x264(j.params, j.crf, j.preset);
    let dry = st().dry_run;
    let sound = truthy(&j.meta["audio"]);
    let reach = seek_margin(j.meta, f64::INFINITY);
    let mut plans: Vec<Vec<Part>> = vec![];
    for segment in j.segments {
        plans.push(plan(j.packets, *segment, j.vend)?);
    }
    for (i, (segment, parts)) in j.segments.iter().zip(&plans).enumerate() {
        let late = parts[0].start - segment.0;
        if sound && late > frame + 1e-6 {
            return give_up(
                format!(
                    "the picture of segment {} starts {late:.3}s after it does, and the sound before it is kept only by a full re-encode",
                    i + 1
                ),
                "av_offset",
            );
        }
    }
    let mut parts: Vec<Part> = vec![];
    for (segment, planned) in plans.iter().enumerate() {
        for part in planned {
            let mut part = part.clone();
            part.segment = segment;
            part.path = crate::os::path_join(j.tmp, &format!("part{:03}.ts", parts.len()));
            let start = part.start;
            if part.copied {
                part.seek = start + SEEK_PAST;
                if !dry {
                    let landed = c::seek_keyframe(j.src, part.seek);
                    if landed.is_none_or(|l| (l.0 - start).abs() > 0.0001) {
                        return give_up(
                            format!(
                                "a stream copy from the keyframe at {start:.3}s lands at {}",
                                landed.map_or("an unreadable place".to_string(), |l| format!(
                                    "{:.3}s",
                                    l.0
                                ))
                            ),
                            "seek",
                        );
                    }
                }
                part.long = part.stops.map(|d| d - part.seek - DTS_MARGIN);
                let mut cmd = ffmpeg_base();
                cmd.extend(["-ss".into(), format!("{:.6}", part.seek)]);
                cmd.extend(["-i".into(), j.src.into()]);
                if let Some(t) = part.long {
                    cmd.extend(["-t".into(), format!("{t:.6}")]);
                }
                cmd.extend(strs(&[
                    "-map", "0:v:0", "-an", "-sn", "-dn", "-c", "copy", "-f", "mpegts",
                ]));
                cmd.push(part.path.clone());
                write(cmd, &format!("the copied part from {start:.3}s"))?;
            } else {
                let n = part.frames.unwrap_or(0);
                let m = reach.min(start);
                // such a file begins, for ffmpeg, with the first stream that is taken: here the picture
                let late = if by_timestamp(j.meta) {
                    crate::decision::late_picture(j.meta)
                } else {
                    0.0
                };
                let trim = format!(
                    "trim=start={:.6}:end={:.6},setpts=PTS-STARTPTS",
                    m - half - late,
                    m + n as f64 * frame - half - late
                );
                let mut cmd = ffmpeg_base();
                cmd.extend(["-ss".into(), format!("{:.6}", start - m)]);
                cmd.extend(["-i".into(), j.src.into()]);
                cmd.extend(strs(&["-map", "0:v:0", "-an", "-sn", "-dn", "-vf", &trim]));
                cmd.extend(strs(&[
                    "-frames:v",
                    &n.to_string(),
                    "-fps_mode",
                    "passthrough",
                ]));
                cmd.extend(encoder.iter().cloned());
                cmd.extend(strs(&["-f", "mpegts", &part.path]));
                write(cmd, &format!("the re-encoded part from {start:.3}s"))?;
            }
            if !dry {
                let written = picture_times(&part.path).len();
                if part.copied {
                    let expected = part.end.map(|e| {
                        ((e - start) * (num as f64 / den as f64)).round_ties_even() as usize
                    });
                    if let Some(n) = expected.filter(|n| *n != written) {
                        return give_up(
                            format!(
                                "the copy from {start:.3}s holds {written} frames where the source has {n}"
                            ),
                            "copy_count",
                        );
                    }
                    part.frames = Some(written);
                } else {
                    let n = part.frames.unwrap_or(0);
                    if written != n {
                        return give_up(
                            format!(
                                "the re-encode from {start:.3}s holds {written} frames, not {n}"
                            ),
                            "encode_count",
                        );
                    }
                    let differ = differences(j.params, &params(&part.path).unwrap_or(Value::Null));
                    if !differ.is_empty() {
                        return give_up(
                            format!(
                                "the re-encoded part does not match the source: {}",
                                differ.join(", ")
                            ),
                            "params_mismatch",
                        );
                    }
                }
            }
            parts.push(part);
        }
    }
    let list = crate::os::path_join(j.tmp, "smart.txt");
    let mut text = String::new();
    for p in &parts {
        text.push_str(&concat_list_line(&p.path));
        text.push('\n');
        if let Some(n) = p.frames.filter(|n| *n > 0) {
            let long = (n as i64 * den) as f64 / num as f64;
            text.push_str(&format!("duration {long:.9}\n"));
        }
    }
    if let Err(e) = crate::files::own(&list, text) {
        return give_up(
            format!("the list of the parts could not be written: {e}"),
            "encode",
        );
    }
    let mut cmd = ffmpeg_base();
    cmd.extend(strs(&["-f", "concat", "-safe", "0", "-i", &list]));
    if sound {
        let (mut graph, mut pads): (Vec<String>, String) = (vec![], String::new());
        let count = j.segments.len();
        for (i, (s, e)) in j.segments.iter().enumerate() {
            let first = plans[i][0].start;
            let end = plans[i][plans[i].len() - 1].end.unwrap_or(*e);
            let m = seek_margin(j.meta, *s);
            cmd.extend(seek_args(j.meta, s - m));
            cmd.extend(["-t".into(), format!("{:.6}", m + (end - s) + 1.0)]);
            cmd.extend(["-i".into(), j.src.into()]);
            let (a, b) = (m + (first - s), m + (end - s));
            let fade = j.declick.min((b - a) / 2.0);
            let mut fades = String::new();
            if fade > 0.0 && i > 0 {
                fades.push_str(&format!(",afade=t=in:st=0:d={fade:.6}"));
            }
            if fade > 0.0 && i + 1 < count {
                fades.push_str(&format!(",afade=t=out:st={:.6}:d={fade:.6}", b - a - fade));
            }
            graph.push(format!(
                "[{}:a:0]atrim=start={a:.6}:end={b:.6},asetpts=PTS-{a:.6}/TB,aresample=async=1:first_pts=0,apad=whole_dur={:.6}{fades}[a{i}]",
                i + 1,
                b - a
            ));
            pads.push_str(&format!("[a{i}]"));
        }
        graph.push(format!("{pads}concat=n={count}:v=0:a=1[a]"));
        cmd.extend(["-filter_complex".into(), graph.join(";")]);
        cmd.extend(strs(&["-map", "0:v:0", "-map", "[a]"]));
        cmd.extend(aac_args());
    } else {
        cmd.extend(strs(&["-map", "0:v:0"]));
    }
    cmd.extend(strs(&[
        "-c:v",
        "copy",
        "-bsf:v",
        "filter_units=remove_types=9",
        "-sn",
        "-dn",
    ]));
    if [".mp4", ".mov", ".m4v"].contains(&ext_of(j.dst).to_lowercase().as_str()) {
        let base = j.params["time_base"].as_str().unwrap_or("");
        if let Some(scale) = base.strip_prefix("1/") {
            cmd.extend(strs(&["-video_track_timescale", scale]));
        }
        cmd.extend(strs(&["-tag:v", "avc1", "-movflags", "+faststart"]));
    }
    cmd.push(j.dst.into());
    write(cmd, "the joined parts")?;
    let count = |copied: bool| -> usize {
        let of = parts.iter().filter(|p| p.copied == copied);
        of.map(|p| p.frames.unwrap_or(0)).sum()
    };
    let told = |p: &Part| {
        json!({"segment": p.segment + 1, "kind": if p.copied { "copy" } else { "reencode" },
               "start": round_to(p.start, 6), "end": p.end.map(|e| round_to(e, 6)), "frames": p.frames})
    };
    let mut doc = Map::new();
    doc.insert("applied".into(), json!(true));
    doc.insert("parts".into(), parts.iter().map(told).collect());
    doc.insert("reencoded_frames".into(), json!(count(false)));
    doc.insert("copied_frames".into(), json!(count(true)));
    let matched = MATCHED.map(|f| (f.to_string(), j.params[f].clone()));
    doc.insert(
        "matched".into(),
        Value::Object(matched.into_iter().collect()),
    );
    doc.insert("encoder".into(), json!(encoder));
    if dry {
        doc.insert("checks".into(), Value::Null);
        return Ok(doc);
    }
    let checks = verify(j, &parts, frame)?;
    let base = checks["time_base"].clone();
    doc.insert("checks".into(), checks);
    doc.insert("time_base".into(), base);
    Ok(doc)
}

/// verify(): what was written against the source, before it takes the output's place.
fn verify(j: &Job, parts: &[Part], frame: f64) -> Result<Value, Fallback> {
    let half = frame / 2.0;
    let times = picture_times(j.dst);
    let expected: usize = parts.iter().map(|p| p.frames.unwrap_or(0)).sum();
    if times.len() != expected {
        return give_up(
            format!(
                "the output holds {} frames where the parts hold {expected}",
                times.len()
            ),
            "frames",
        );
    }
    let off = |(i, t): (usize, &f64)| (t - times[0] - i as f64 * frame).abs();
    let worst = times.iter().enumerate().map(off).fold(0.0, f64::max);
    if worst >= half {
        let at = times.iter().enumerate().position(|x| off(x) >= half);
        let at = at.unwrap_or(0);
        return give_up(
            format!(
                "frame {at} of the output is presented at {:.6}s, off the {frame:.6}s grid (a gap or a repeated frame at a join)",
                times[at] - times[0]
            ),
            "frames",
        );
    }
    let packets = packet_hashes(j.dst, None)?;
    if packets.len() != expected {
        return give_up(
            format!(
                "the output holds {} video packets where the parts hold {expected}",
                packets.len()
            ),
            "packets",
        );
    }
    let origin = c::file_origin(j.dst);
    let (mut at, mut copied, mut decoded) = (0, 0, 0);
    for p in parts {
        let n = p.frames.unwrap_or(0);
        let here = times[at] - origin - half;
        let (many, want) = if p.copied {
            let source = packet_hashes(j.src, Some((p.seek, p.long)))?;
            let written = &packets[at..at + n];
            if source != written {
                let bad = source.iter().zip(written).position(|(a, b)| a != b);
                return give_up(
                    format!(
                        "copied packet {} of the part from {:.3}s differs from the source's",
                        bad.unwrap_or(source.len().min(n)),
                        p.start
                    ),
                    "packets",
                );
            }
            copied += n;
            let many = n.min(DECODED_AT_MOST);
            (many, frame_hashes(j.src, Some(p.start - half), many)?)
        } else {
            (n, frame_hashes(&p.path, None, n)?)
        };
        let got = frame_hashes(j.dst, Some(here), many)?;
        if want.len() != many || want != got {
            return give_up(
                format!(
                    "the frames decoded from the output's {} part at {:.3}s differ from the {}",
                    if p.copied { "copy" } else { "reencode" },
                    times[at] - times[0],
                    if p.copied { "source" } else { "encoded part" }
                ),
                "decode",
            );
        }
        decoded += many;
        at += n;
    }
    let out = params(j.dst).unwrap_or(Value::Null);
    let base = match ext_of(j.dst).to_lowercase() == ".mkv" {
        true => json!("1/1000"),
        false => j.params["time_base"].clone(),
    };
    if out["time_base"] != base {
        return give_up(
            format!(
                "the output's time base is {}, where {} was expected (the source's is {})",
                shown(&out["time_base"]),
                shown(&base),
                shown(&j.params["time_base"])
            ),
            "time_base",
        );
    }
    let differ = differences(j.params, &out);
    if !differ.is_empty() {
        return give_up(
            format!(
                "the output's stream does not match the source: {}",
                differ.join(", ")
            ),
            "params_mismatch",
        );
    }
    Ok(
        json!({"frames": expected, "grid_worst_seconds": round_to(worst, 6), "copied_packets_equal": copied,
              "frames_decoded_equal": decoded, "time_base": out["time_base"]}),
    )
}

/// The checks as steps of a result's `verification`.
pub fn steps(doc: &Map<String, Value>) -> Vec<Value> {
    let c = &doc["checks"];
    if c.is_null() {
        return vec![];
    }
    vec![
        json!({"step": "smart_frames", "ok": true, "frames": c["frames"], "grid_worst_seconds": c["grid_worst_seconds"]}),
        json!({"step": "smart_packets", "ok": true, "copied_packets_equal": c["copied_packets_equal"]}),
        json!({"step": "smart_decode", "ok": true, "frames_decoded_equal": c["frames_decoded_equal"]}),
        json!({"step": "smart_params", "ok": true, "time_base": c["time_base"]}),
    ]
}
