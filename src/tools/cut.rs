//! cut: a port of ffmpeg-skill's cut.py. One span (--start/--end/--duration) or several
//! (--segments, or what --remove leaves), cut by stream copy where the keyframes allow it and
//! re-encoded where they do not (--tolerance), always under --accurate, a VFR source (the
//! --vfr-guard), --codec, or an audio output whose codec the sound cannot be copied into. A
//! single .mp4/.mov copy keeps its edit list (--no-edit-list shifts it to zero instead); a
//! --segments copy join is planned from the source's own packets (where each part's seek lands,
//! its end keyframe, open GOPs, hidden pre-roll), joined by the concat demuxer and measured
//! (packet count, every presentation step, each part's sound against its picture), and re-cut
//! from the source in one re-encode when any of that fails. The result says how exact the cut
//! is (precision, mode, reencode_reason, where the copy landed) and what the written file holds.
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! --word-segments cuts by the number of a word in a transcript (--words), its start measured in the
//! sound with --onset-search; --snap beats moves every in and out point to the nearest beat of the music
//! that something in the sound supports (beats.rs); --smart encodes only the broken groups of pictures at
//! each cut point (smart.rs); --audition writes a small clip of each join, cut from the written cut.

use crate::analysis::{
    decode_pcm_mono, dry_run_input_pending, guard_sidecar, refuse_still, rms_envelope, sound_clock,
};
use crate::args::{
    Opt, Parsed, Ty, Val, apply_common, choice, common, opt, parse_opts, refuse_unread,
};
use crate::audition::{self, Audition, write_auditions};
use crate::beats;
use crate::cutting::{
    self as c, COPY_AUDIO_SLACK, COPY_DRIFT_WARN, EDIT_LIST_EXTS, Landing, Plan, TS_EXTS,
    is_audio_output, num, os_path_join,
};
use crate::decision::{
    PAD_SOUND_FROM_ZERO, X264_PRESETS, audio_codec_for, default_output, delivered_rate, fmt_secs,
    frame_rate, grid_at_or_after, on_frame, stream_starts, time_arg, timecode_args, truthy,
};
use crate::emit::emit;
use crate::probe::{Role, probe};
use crate::py::{g, py_str, repr};
use crate::pyjson::parse_written;
use crate::round_to;
use crate::runner::{
    check_existing_output, classify_ffmpeg_failure, declare_time_map, ext_of, fail_if_classified,
    ffmpeg_base, make_temp_dir, place_output_move, refuse_output_is_input, refuse_unwritten_output,
    remove_temp_dir, run_ffmpeg, sibling_temp, subtitle_codec_for, subtitle_container_holds,
    with_mapped_chapters,
};
use crate::smart::{self, Fallback};
use crate::state::{DieOpts, die, die_hint, die_with, info, record_fallback, refuse, st, warn};
use crate::words;
use serde_json::{Map, Value, json};

mod request;

const TOOL: &str = "cut";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--start"], "start", Ty::Str, "", Val::None),
        opt(&["--end"], "end", Ty::Str, "", Val::None),
        opt(&["--duration"], "duration", Ty::Str, "", Val::None),
        opt(
            &["--ripple"],
            "ripple",
            Ty::Str,
            "JSON job file with source spans to remove and optional transcript and SRT/VTT text. Use --json for retimed text and --dry-run to plan.",
            Val::None,
        ),
        opt(
            &["--cut-params"],
            "cut_params",
            Ty::Str,
            "video-editing CUT params as JSON: keep ranges in order, frame precision only (decimal seconds or rational times)",
            Val::None,
        ),
        opt(&["--segments"], "segments", Ty::Str, "", Val::None),
        opt(&["--remove"], "remove", Ty::Str, "", Val::None),
        opt(&["--smart"], "smart", Ty::Flag, "", Val::Bool(false)),
        opt(&["--accurate"], "accurate", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--edit-list"],
            "edit_list",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--no-edit-list"],
            "no_edit_list",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--keep-hevc"],
            "keep_hevc",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--no-keep-hevc"],
            "no_keep_hevc",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        choice(
            &["--vfr-guard"],
            "vfr_guard",
            &["average", "sampled", "off"],
            "sampled",
        ),
        opt(
            &["--tolerance"],
            "tolerance",
            Ty::Seconds,
            "max seconds a lossless cut may deviate before re-encoding kicks in (default 0.5, -1 = never for a keyframe snap; a --segments join is still re-cut for open GOPs, a later B-frame .mp4/.mov segment starting between keyframes, or a failed join check)",
            Val::Float(0.5),
        ),
        opt(
            &["--declick-ms"],
            "declick_ms",
            Ty::Float,
            "--segments: fade the sound this many ms on each side of every join the re-encode makes, so butted cuts do not click (default %(default)g; a stream-copy join is not faded)",
            Val::Float(20.0),
        ),
        opt(
            &["--no-declick"],
            "no_declick",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        choice(&["--snap"], "snap", &["none", "beats"], "none"),
        opt(
            &["--snap-tolerance"],
            "snap_tolerance",
            Ty::Seconds,
            "most seconds a point may move with --snap beats (default 0.12, about a quarter of a beat at 120 BPM)",
            Val::Float(0.12),
        ),
        opt(&["--snap-source"], "snap_source", Ty::Str, "", Val::None),
        opt(
            &["--min-confidence"],
            "min_confidence",
            Ty::Float,
            "refuse to snap below this measured beat confidence (default 0.5)",
            Val::Float(beats::MIN_CONFIDENCE),
        ),
        opt(&["--words"], "words", Ty::Str, "", Val::None),
        opt(
            &["--word-segments"],
            "word_segments",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(
            &["--onset-search"],
            "onset_search",
            Ty::Seconds,
            "start each range at the sound's measured rise within this many seconds of the word's time",
            Val::None,
        ),
        opt(
            &["--margin"],
            "margin",
            Ty::Float,
            "--word-segments: kept before and after the words (default 0)",
            Val::None,
        ),
        opt(
            &["--margin-lead"],
            "margin_lead",
            Ty::Float,
            "--word-segments: kept before (default --margin)",
            Val::None,
        ),
        opt(
            &["--margin-tail"],
            "margin_tail",
            Ty::Float,
            "--word-segments: kept after (default --margin)",
            Val::None,
        ),
        opt(&["--audition"], "audition", Ty::Str, "", Val::None),
        opt(
            &["--audition-seconds"],
            "audition_seconds",
            Ty::Seconds,
            "--audition: seconds on each side of a join, 0.5..10 (default 2)",
            Val::None,
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// One segment's outcome (cut._outcome).
#[derive(Clone, Debug)]
struct Outcome {
    reencoded: bool,
    reasons: Vec<String>,
    precision: &'static str,
    start_snapped: Option<bool>,
    edit_list: bool,
    stored_preroll: Option<f64>,
    notes: Vec<String>,
    landed_pts: Option<f64>,
    length_unjudged: bool,
    audio_lead: Option<f64>,
}

const LOSSLESS_AUDIO: [&str; 6] = [
    "pcm_s16le",
    "pcm_s16be",
    "pcm_s24le",
    "pcm_s32le",
    "pcm_f32le",
    "flac",
];

/// cut.precision_of(meta, dst, reencoded)
fn precision_of(meta: &Value, dst: &str, reencoded: bool) -> &'static str {
    if !reencoded {
        return "packet";
    }
    if is_audio_output(dst) || !truthy(&meta["video"]) {
        let codec = audio_codec_for(dst, None)[1].clone();
        return if LOSSLESS_AUDIO.contains(&codec.as_str()) {
            "sample"
        } else {
            "codec_frame"
        };
    }
    "frame"
}

fn outcome(meta: &Value, dst: &str, reencoded: bool, reasons: Vec<String>) -> Outcome {
    Outcome {
        reencoded,
        reasons,
        precision: precision_of(meta, dst, reencoded),
        start_snapped: Some(false),
        edit_list: false,
        stored_preroll: None,
        notes: vec![],
        landed_pts: None,
        length_unjudged: false,
        audio_lead: None,
    }
}

const PRECISION_ORDER: [&str; 4] = ["packet", "codec_frame", "frame", "sample"];

/// cut._with_notes(outcome, notes)
fn with_notes(mut o: Outcome, notes: &[String]) -> Outcome {
    let mut n = notes.to_vec();
    n.extend(o.notes);
    o.notes = n;
    o
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// cut.copy_args(meta, dst)
fn copy_args(meta: &Value, dst: &str) -> Vec<String> {
    if is_audio_output(dst) && truthy(&meta["video"]) {
        return strs(&["-vn", "-c:a", "copy"]);
    }
    let mut a = strs(&["-c", "copy"]);
    if EDIT_LIST_EXTS.contains(&ext_of(dst).to_lowercase().as_str()) {
        a.extend(strs(&["-movflags", "+faststart"]));
    }
    a
}

/// cut.stream_maps(meta, dst, copy)
fn stream_maps(meta: &Value, dst: &str, copy: bool) -> Vec<String> {
    let audio_only = is_audio_output(dst) || !truthy(&meta["video"]);
    let counts = &meta["stream_counts"];
    let several =
        counts["video"].as_i64().unwrap_or(0) > 1 || counts["audio"].as_i64().unwrap_or(0) > 1;
    if copy && !several {
        return vec![];
    }
    let mut maps = vec![];
    if !audio_only && truthy(&meta["video"]) {
        maps.extend(strs(&["-map", "0:V:0"]));
    }
    if truthy(&meta["audio"]) {
        maps.extend(strs(&["-map", "0:a:0"]));
    }
    let subs = crate::probe::subtitles(meta);
    if copy && !audio_only && !subs.is_empty() {
        let codec = subs[0]["codec"].as_str().unwrap_or("").to_string();
        let ext = ext_of(dst).trim_start_matches('.').to_lowercase();
        if subtitle_container_holds(&codec, &ext) && subtitle_codec_for(&codec, &ext) == "copy" {
            maps.extend(strs(&["-map", "0:s:0"]));
        } else {
            c::g().dropped.push(dst.to_string());
        }
    }
    maps
}

/// cut.first_frame_from(src, meta, start, reencode, edit_list)
fn first_frame_from(
    src: &str,
    meta: &Value,
    start: f64,
    reencode: bool,
    edit_list: bool,
) -> Option<f64> {
    let (v0, rate) = (stream_starts(meta).0, frame_rate(meta));
    if reencode {
        return Some(grid_at_or_after(start.max(v0), v0, rate) - v0);
    }
    let (k0, _, k2) = c::seek_keyframe(src, start)?;
    if edit_list && k0 <= start + 1e-6 {
        return k2.map(|k| k - v0);
    }
    Some(k0 - v0)
}

struct Cfg<'a> {
    src: &'a str,
    meta: &'a Value,
    crf: i64,
    preset: &'a str,
    tolerance: f64,
}

fn retry(
    cf: &Cfg,
    start: f64,
    end: f64,
    dst: &str,
    reasons: &[String],
    why: &str,
    el: bool,
) -> Outcome {
    let mut r = reasons.to_vec();
    r.push(why.into());
    crate::runner::make_again(dst);
    cut_one(cf, start, end, dst, true, &r, el, None)
}

/// cut.cut_one(): cut one segment and return its outcome.
#[allow(clippy::too_many_arguments)]
fn cut_one(
    cf: &Cfg,
    start: f64,
    end: f64,
    dst: &str,
    mut reencode: bool,
    given: &[String],
    edit_list_ok: bool,
    copy_t: Option<f64>,
) -> Outcome {
    let (src, meta, tolerance) = (cf.src, cf.meta, cf.tolerance);
    let mut reasons: Vec<String> = given.to_vec();
    let dur = end - start;
    let audio_only = is_audio_output(dst) || !truthy(&meta["video"]);
    let dry = st().dry_run;
    let audio = &meta["audio"];
    let src_codec = if audio.is_object() {
        audio.get("codec").map(py_str).unwrap_or_default()
    } else {
        String::new()
    };
    if !reencode
        && audio_only
        && audio_codec_for(dst, None)[1].starts_with("pcm")
        && !src_codec.starts_with("pcm")
    {
        info(&format!(
            "{} packets cannot be copied into a PCM container; decoding to PCM",
            py_str(&audio["codec"])
        ));
        reencode = true;
        reasons.push("pcm_container".into());
    }
    let mut edit_list = false;
    let mut notes: Vec<String> = vec![];
    // the copy keeps the pictures from the keyframe on behind an edit list, and AV1 decoders show them
    if !reencode
        && !audio_only
        && tolerance >= 0.0
        && EDIT_LIST_EXTS.contains(&ext_of(dst).to_lowercase().as_str())
        && py_str(&meta["video"]["codec"]) == "av1"
        && start - crate::decision::stream_starts(meta).0 > 0.002
        && c::keyframes_near(src, start + crate::decision::file_origin(meta))
            .iter()
            .all(|k| (k - crate::decision::file_origin(meta) - start).abs() > 0.002)
    {
        info(&format!(
            "{start:.3}s is not a keyframe, and an AV1 copy would show the pictures before it; re-encoding this segment"
        ));
        reencode = true;
        reasons.push("av1_preroll".into());
    }
    let ext = ext_of(dst).to_lowercase();
    if reencode && ext == ".wma" {
        if let Some(last) = given.last()
            && (last == "stream_lost" || last == "tolerance")
            && !dry
            && std::path::Path::new(dst).is_file()
        {
            let _ = std::fs::remove_file(dst);
        }
        if reasons.iter().any(|r| r == "tolerance") {
            info(&format!(
                "the stream copy into {dst} is re-encoded for its length, and a .wma cannot be encoded; --tolerance -1 keeps the copy as it lands"
            ));
        }
        refuse_unwritten_output(dst);
    }
    let mut cmd: Vec<String> = ffmpeg_base();
    if reencode {
        if audio_only {
            let clock = truthy(&meta["start_time"]);
            if clock {
                cmd.push("-copyts".into());
            }
            cmd.extend([
                "-ss".into(),
                format!("{start:.6}"),
                "-i".into(),
                src.to_string(),
                "-t".into(),
                format!("{dur:.6}"),
            ]);
            cmd.extend(stream_maps(meta, dst, false));
            let pad = if audio_codec_for(dst, None)[1] == "flac" {
                PAD_SOUND_FROM_ZERO
            } else {
                "aresample=async=1:first_pts=0"
            };
            let head = if clock {
                format!("{},", sound_clock(meta, start, true))
            } else {
                String::new()
            };
            cmd.extend(["-af".into(), format!("{head}atrim=end={dur:.6},{pad}")]);
        } else {
            let m = c::seek_margin(meta, start);
            cmd.extend(crate::decision::seek_args(meta, start - m));
            cmd.extend([
                "-i".into(),
                src.to_string(),
                "-ss".into(),
                format!("{m:.6}"),
                "-t".into(),
                format!("{dur:.6}"),
            ]);
            cmd.extend(stream_maps(meta, dst, false));
            if !c::cfr_filter_seek(meta, 0.0).is_empty() {
                cmd.extend(["-vf".into(), c::cfr_filter_seek(meta, m)]);
            } else if start < crate::decision::late_picture(meta)
                && let Some(rate) = meta["video"]["r_frame_rate"].as_str()
            {
                // FFmpeg 9 leaves a hole before the first picture, where 6 to 8 hold it.
                let hold = c::fps_from(rate, m);
                cmd.extend(["-vf".into(), hold]);
            }
        }
        cmd.extend(strs(&["-sn", "-dn"]));
        if crate::probe::other_streams(meta) {
            c::g().dropped.push(dst.to_string());
        }
        cmd.extend(c::encode_args(meta, dst, cf.crf, cf.preset));
        if audio_only {
            cmd.extend(strs(&["-avoid_negative_ts", "make_zero"]));
        }
    } else if audio_only {
        cmd.extend([
            "-i".into(),
            src.to_string(),
            "-ss".into(),
            format!("{start:.6}"),
            "-t".into(),
            format!("{dur:.6}"),
        ]);
        cmd.extend(stream_maps(meta, dst, true));
        cmd.extend(copy_args(meta, dst));
        cmd.extend(strs(&["-avoid_negative_ts", "make_zero"]));
    } else {
        edit_list = (edit_list_ok || copy_t.is_some()) && EDIT_LIST_EXTS.contains(&ext.as_str());
        cmd.extend([
            "-ss".into(),
            format!("{start:.6}"),
            "-i".into(),
            src.to_string(),
            "-t".into(),
            format!("{:.6}", copy_t.unwrap_or(dur)),
        ]);
        cmd.extend(stream_maps(meta, dst, true));
        cmd.extend(copy_args(meta, dst));
        if !edit_list {
            cmd.extend(strs(&["-avoid_negative_ts", "make_zero"]));
        }
    }
    cmd.push(dst.to_string());
    if !audio_only && truthy(&meta["timecode"]["value"]) {
        let ff = first_frame_from(src, meta, start, reencode, edit_list && copy_t.is_none());
        let rate = if reencode { delivered_rate(meta) } else { None };
        let tc = timecode_args(meta, ff, rate);
        let at = cmd.len() - 1;
        cmd.splice(at..at, tc);
    }
    let shown = cmd.clone();
    let proc = run_ffmpeg(cmd, false);
    if proc.code != 0 {
        if !reencode {
            fail_if_classified(&proc, &shown);
            info("stream copy failed, falling back to re-encode");
            return retry(cf, start, end, dst, &reasons, "copy_failed", edit_list_ok);
        }
        let mut opts = DieOpts::default();
        if let Some((reason, hint, details)) = classify_ffmpeg_failure(&proc.stderr) {
            opts.hint = Some(hint);
            opts.reason = Some(reason);
            opts.details = Some(details);
        }
        die_with(
            "ffmpeg",
            format!(
                "ffmpeg failed:\n{}",
                crate::analysis::py_strip(&proc.stderr)
            ),
            opts,
        );
    }
    let out_meta = (!reencode && !dry && copy_t.is_none()).then(|| probe(dst, Role::Output));
    if let Some(om) = &out_meta {
        let lost: Vec<&str> = ["video", "audio"]
            .into_iter()
            .filter(|k| truthy(&meta[*k]) && !truthy(&om[*k]) && !(*k == "video" && audio_only))
            .collect();
        if !lost.is_empty() {
            info(&format!(
                "the stream copy wrote no {} stream (no keyframe to start it from); re-encoding this segment",
                lost.join(" or ")
            ));
            let o = retry(cf, start, end, dst, &reasons, "stream_lost", edit_list_ok);
            return with_notes(o, &notes);
        }
    }
    if let Some(om) = &out_meta
        && tolerance >= 0.0
    {
        let mut got = om["duration"].as_f64().unwrap_or(0.0);
        let vdur = om["video"]["duration"].as_f64().filter(|x| *x != 0.0);
        let fps = meta["video"]["fps"].as_f64().filter(|x| *x != 0.0);
        if edit_list
            && !audio_only
            && let (Some(vdur), Some(fps)) = (vdur, fps)
            && (got - vdur).abs() > 1.0 / fps
        {
            let msg = format!(
                "the container is {got:.3}s but its video {vdur:.3}s; the cut was judged by the video"
            );
            info(&msg);
            notes.push(msg);
            got = vdur;
        }
        if (got - dur).abs() >= tolerance
            && edit_list
            && c::copy_presentation(start, c::seek_keyframe(src, start), true, fps)
                .1
                .is_some()
        {
            info(&format!(
                "the stream copy starts where asked but its end landed {:+.2}s from the requested length (> {tolerance:.2}s tolerance); re-encoding this segment for accuracy",
                got - dur
            ));
            let o = retry(cf, start, end, dst, &reasons, "tolerance", edit_list_ok);
            return with_notes(o, &notes);
        }
        if (got - dur).abs() >= tolerance {
            let near = c::keyframes_near(src, start);
            let mut alt = String::new();
            if !near.is_empty() {
                let mut closest = near[0];
                for k in &near[1..] {
                    if (k - start).abs() < (closest - start).abs() {
                        closest = *k;
                    }
                }
                alt = format!(
                    "; for a lossless cut move --start to a keyframe (nearest: {closest:.3}s"
                );
                if near.len() > 1 {
                    let others: Vec<String> = near
                        .iter()
                        .filter(|k| **k != closest)
                        .map(|k| format!("{k:.3}"))
                        .collect();
                    alt.push_str(&format!(", others within 5 s: {}", others.join(", ")));
                }
                alt.push(')');
                let mut gl = c::g();
                for k in near {
                    if !gl.nearest.contains(&k) {
                        gl.nearest.push(k);
                    }
                }
            }
            info(&format!(
                "stream copy landed on a keyframe {:.2}s away from the requested cut (> {tolerance:.2}s tolerance); re-encoding this segment for accuracy{alt}",
                (got - dur).abs()
            ));
            let o = retry(cf, start, end, dst, &reasons, "tolerance", edit_list_ok);
            return with_notes(o, &notes);
        }
    }
    if audio_only && !reencode {
        let pending = dry && copy_t.is_none() && tolerance >= 0.0;
        if pending && ext == ".wma" {
            notes.push("a run judges the copy by its written length: one that comes out --tolerance or more off is refused (output_extension_unsupported), since a .wma cannot be encoded; --tolerance -1 keeps the copy as it lands".into());
        }
        let lead = c::copied_lead(meta, start, end).filter(|l| *l != 0.0);
        if let Some(lead) = lead {
            let unsure = dry && 0.0 <= tolerance && tolerance <= lead;
            notes.push(format!(
                "the sound starts {lead:.3}s after {start:.3}s in the source; a stream copy cannot add silence, so the extraction starts with the sound, {lead:.3}s early against the picture (--accurate pads it from the start{}",
                if unsure {
                    "; a run re-encodes and pads it instead when the copy comes out --tolerance or more short)"
                } else {
                    ")"
                }
            ));
        }
        let mut o = outcome(meta, dst, false, reasons);
        o.notes = notes;
        o.audio_lead = lead;
        o.length_unjudged = pending;
        return o;
    }
    if reencode {
        return outcome(meta, dst, true, reasons);
    }
    if dry {
        let mut o = outcome(meta, dst, false, reasons);
        o.edit_list = edit_list && edit_list_ok;
        o.start_snapped = None;
        o.length_unjudged = copy_t.is_none() && tolerance >= 0.0;
        return o;
    }
    let fps = meta["video"]["fps"].as_f64().filter(|x| *x != 0.0);
    let shown_el = edit_list && edit_list_ok;
    let key = c::seek_keyframe(src, start);
    let (snapped, stored) = c::copy_presentation(start, key, shown_el, fps);
    let mut o = outcome(meta, dst, false, reasons);
    o.edit_list = shown_el;
    o.notes = notes;
    o.landed_pts = key.map(|k| k.0);
    o.start_snapped = Some(snapped);
    o.stored_preroll = stored;
    o
}

/// cut.keep_ranges_after_removing(removed, total, fps, picture, dropped)
fn keep_ranges_after_removing(
    removed: &[(f64, f64)],
    total: f64,
    fps: Option<f64>,
    picture: Option<(f64, f64)>,
    dropped: &mut Vec<(f64, f64)>,
) -> Vec<(f64, f64)> {
    let least = fps.filter(|f| *f != 0.0).map_or(0.01, |f| 1.0 / f);
    let mut keep: Vec<(f64, f64)> = vec![];
    let mut add = |a: f64, b: f64, keep: &mut Vec<(f64, f64)>| {
        if b - a < least {
            return;
        }
        if let Some((p0, p1)) = picture
            && b.min(p1) - a.max(p0) < least - 1e-6
        {
            dropped.push((a, b));
            return;
        }
        keep.push((a, b));
    };
    let outside: Vec<&(f64, f64)> = removed
        .iter()
        .filter(|(s, e)| total.min(*e) <= total.min(0.0f64.max(*s)))
        .collect();
    if !outside.is_empty() {
        let list: Vec<String> = outside
            .iter()
            .map(|(s, e)| format!("{}-{}", g(*s), g(*e)))
            .collect();
        die(format!(
            "--remove {} lies outside the file (0-{total:.3}s), so it removes nothing; check the units (seconds, mm:ss)",
            list.join(", ")
        ));
    }
    let mut clamped: Vec<(f64, f64)> = removed
        .iter()
        .map(|(s, e)| (total.min(0.0f64.max(*s)), total.min(*e)))
        .collect();
    clamped.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut cursor = 0.0f64;
    for (s, e) in clamped {
        if e <= cursor {
            continue;
        }
        add(cursor, s, &mut keep);
        cursor = cursor.max(e);
    }
    add(cursor, total, &mut keep);
    if keep.is_empty() {
        if !dropped.is_empty() {
            let (p0, p1) = picture.unwrap_or((0.0, 0.0));
            let list: Vec<String> = dropped
                .iter()
                .map(|(a, b)| format!("{a:.3}-{b:.3}s"))
                .collect();
            die(format!(
                "--remove leaves only sound with no picture ({}, outside the video's {p0:.3}-{p1:.3}s); nothing with a picture would be left to keep. Write the sound out with an audio -o (e.g. -o part.wav) instead",
                list.join(", ")
            ));
        }
        die(format!(
            "--remove drops the whole file ({total:.3}s); nothing would be left to keep"
        ));
    }
    keep
}

/// cut.parse_segments(spec, fps, clamp)
fn parse_segments(spec: &str, fps: Option<f64>, clamp: bool) -> Vec<(f64, f64)> {
    let mut segs = vec![];
    for raw in spec.split(',') {
        let raw = crate::analysis::py_strip(raw);
        if raw.is_empty() {
            continue;
        }
        if !raw.contains('-') {
            die(format!(
                "segment '{raw}' must look like START-END (e.g. 0:05-0:12)"
            ));
        }
        let (a, b) = raw.rsplit_once('-').unwrap();
        let start = if clamp {
            crate::decision::signed_time_arg(a, "--remove", fps)
        } else {
            time_arg(a, "--segments", fps)
        };
        let end = time_arg(b, "--segments", fps);
        if end <= start {
            die(format!("segment '{raw}': end must be after start"));
        }
        segs.push((start, end));
    }
    if segs.is_empty() {
        die("no segments given");
    }
    segs
}

fn add_nearest(ks: Vec<f64>) {
    let mut gl = c::g();
    for k in ks {
        if !gl.nearest.contains(&k) {
            gl.nearest.push(k);
        }
    }
}

/// What a beat is measured at, as in scenes --beats.
const BEAT_RATE: i64 = 22050;

/// _grid_from_source(): the grid a document of `scenes --beats --json` carries, or the one measured in a
/// media file.
fn beat_grid_of(path: &str, least: f64, named: bool) -> Map<String, Value> {
    let again = "regenerate it with `ffmpeg-skill scenes MUSIC --beats --json`";
    let doc = std::fs::read(path)
        .ok()
        .and_then(|b| String::from_utf8(b).ok());
    let doc = doc.and_then(|t| match parse_written(&t) {
        Ok(v) => Some(v),
        Err(e) if e.starts_with("nested") => die(format!("--snap-source {path}: {e}")),
        Err(_) => None,
    });
    if let Some(doc) = doc {
        let Some(doc) = doc.as_object() else {
            die(format!(
                "--snap-source {path}: this JSON is not a document of ffmpeg-skill scenes (it is {}, not an object with beat_grid) -- produce one with `ffmpeg-skill scenes MUSIC --beats --json`",
                match doc {
                    Value::Array(_) => "a list",
                    Value::String(_) => "a text",
                    Value::Null => "nothing",
                    Value::Bool(_) => "true or false",
                    _ => "a number",
                }
            ));
        };
        let none = Value::Null;
        let points = doc.get("beats").filter(|b| truthy(b)).unwrap_or(&none);
        let Some(grid) = doc.get("beat_grid").filter(|g| truthy(g)) else {
            die(format!(
                "--snap-source {path}: this JSON has no beat_grid -- produce one with `ffmpeg-skill scenes MUSIC --beats --json`"
            ));
        };
        let (Some(grid), true) = (grid.as_object(), points.is_null() || points.is_array()) else {
            die(format!(
                "--snap-source {path}: beat_grid must be an object and beats a list ({again})"
            ));
        };
        let mut grid = grid.clone();
        let number = |v: Option<&Value>| match v {
            None | Some(Value::Null) => Some(None),
            Some(v) => crate::captions::py_float(v).map(Some),
        };
        let sure = grid.get("confidence").filter(|c| truthy(c));
        let (Some(tempo), Some(sure)) = (number(grid.get("tempo_bpm")), number(sure)) else {
            die(format!(
                "--snap-source {path}: beat_grid.tempo_bpm and .confidence must be numbers ({again})"
            ));
        };
        if points.is_array() && tempo.is_none() {
            die(format!(
                "--snap-source {path}: this document lists beats but no tempo_bpm, so no grid was actually measured in it. Regenerate it with `ffmpeg-skill scenes MUSIC --beats --json`."
            ));
        }
        let supported = grid.get("supported_beats").filter(|s| !s.is_null());
        let supported = supported.or(doc.get("supported_beats")).cloned();
        grid.insert("supported_beats".into(), supported.unwrap_or(Value::Null));
        grid.insert("beats".into(), points.clone());
        grid.insert("tempo_bpm".into(), json!(tempo));
        grid.insert("confidence".into(), json!(sure.unwrap_or(0.0)));
        return grid;
    }
    let pcm = decode_pcm_mono(path, BEAT_RATE);
    if pcm.is_empty() && named {
        die_hint(
            format!(
                "--snap-source {path}: no audio could be decoded from it, and it is not a document of ffmpeg-skill scenes --beats --json, so no beat grid was measured"
            ),
            "pass the music bed (a media file with sound) or the JSON `ffmpeg-skill scenes MUSIC --beats --json` prints",
        );
    }
    let block = (BEAT_RATE as f64 * 0.01).round_ties_even() as usize;
    let ask = beats::Ask {
        step: block as f64 / BEAT_RATE as f64,
        range: (60.0, 200.0),
        min_confidence: least,
        seconds: 0.0,
        pcm: &pcm,
        rate: BEAT_RATE,
        alternatives: false,
    };
    beats::grid(&rms_envelope(&pcm, block), &ask)
}

/// snap_segments(): every in and out point at the nearest beat something in the sound supports. No
/// segment is added, and one that would vanish stays where it was.
fn snap_segments(
    a: &Parsed,
    input: &str,
    segments: &mut [(f64, f64)],
    meta: &Value,
    total: f64,
) -> Value {
    let named = a.str("snap_source").filter(|s| !s.is_empty());
    let source = named.as_deref().unwrap_or(input);
    let least = a.float("min_confidence").unwrap_or(beats::MIN_CONFIDENCE);
    let tolerance = a.float("snap_tolerance").unwrap_or(0.12);
    if named.is_none() && !truthy(&meta["audio"]) {
        die(
            "--snap beats needs audio to measure a beat in; this file has none. Cut without it (--snap none), or pass --snap-source with the music bed.",
        );
    }
    if let [(s, e)] = segments
        && s.abs() < 1e-6
        && (total == 0.0 || (*e - total).abs() < 1e-6)
    {
        die(
            "--snap beats has no in or out point to move: this run copies the whole file. Give --start/--end (or --segments), or drop --snap.",
        );
    }
    if least <= 0.0 {
        die(
            "--min-confidence must be greater than 0: at 0 every grid is 'reliable', including one measured from noise, which is exactly what --snap beats must not cut to. Use --snap none if you do not want the points moved at all.",
        );
    }
    let grid = beat_grid_of(source, least, named.is_some());
    let sure = grid["confidence"].as_f64().unwrap_or(0.0);
    let count = grid["beats"].as_array().map_or(0, Vec::len);
    if sure < least || count == 0 {
        die(format!(
            "no reliable beat grid in this audio (confidence {sure:.2}, needs {least:.2}): cutting to invented beats would move your in/out points to times nothing in the audio supports. Re-run with --snap none, or pass --snap-source from a music bed."
        ));
    }
    let Some(supported) = grid["supported_beats"].as_array() else {
        die(format!(
            "--snap-source {source}: this document does not say which grid points a measured onset supports, so there is no way to tell a beat from a gap in it. Regenerate it with `ffmpeg-skill scenes MUSIC --beats --json`."
        ));
    };
    let supported: Vec<f64> = supported.iter().filter_map(Value::as_f64).collect();
    if supported.is_empty() {
        die(format!(
            "no measured onset supports any point of this beat grid (confidence {sure:.2}): the grid is regular but nothing in the audio marks it, so every move would be to an invented time. Re-run with --snap none, or pass --snap-source from a music bed."
        ));
    }
    let points: Vec<f64> = segments.iter().flat_map(|(s, e)| [*s, *e]).collect();
    let mut moved = beats::snap(&points, &supported, tolerance);
    for (pair, segment) in moved.chunks_mut(2).zip(segments.iter_mut()) {
        if pair[1].to <= pair[0].to {
            for p in pair.iter_mut() {
                (p.to, p.beat) = (p.from, None);
            }
        }
        *segment = (pair[0].to, pair[1].to);
    }
    let gone = moved.iter().filter(|m| m.beat.is_some()).count();
    for m in moved.iter().filter(|m| m.beat.is_some()) {
        let off = round_to(m.to - m.from, 6) * 1000.0;
        info(&format!(
            "--snap beats: {:.3}s -> {:.3}s ({}{:.0} ms)",
            m.from,
            m.to,
            if off < 0.0 { "-" } else { "+" },
            off.abs()
        ));
    }
    info(&format!(
        "--snap beats: {:.1} BPM, confidence {sure:.2}; {gone} of {} point(s) moved, within {tolerance:.3}s, onto {} of {count} grid point(s) a measured onset supports",
        grid["tempo_bpm"].as_f64().unwrap_or(0.0),
        moved.len(),
        supported.len()
    ));
    let told: Vec<Value> = moved
        .iter()
        .map(|m| {
            json!({"from": m.from, "to": m.to, "delta": round_to(m.to - m.from, 6),
                   "snapped": m.beat.is_some(), "beat_index": m.beat})
        })
        .collect();
    json!({"mode": "beats", "tolerance": tolerance, "confidence": sure, "tempo_bpm": grid["tempo_bpm"],
           "grid": "supported", "grid_points": supported.len(), "moved": told, "snapped": gone,
           "unchanged": moved.len() - gone, "source": named.as_deref().unwrap_or("measured")})
}

struct SmartJob<'a> {
    input: &'a str,
    segments: &'a [(f64, f64)],
    output: &'a str,
    ext: &'a str,
    meta: &'a Value,
    crf: i64,
    preset: &'a str,
    forced: &'a [String],
    hold_needed: bool,
    total: f64,
}

/// run_smart(): the keyframe-aware cut, written beside the output and moved into place once checked; or
/// why the whole cut has to be encoded.
fn run_smart(j: &SmartJob) -> Result<Map<String, Value>, Fallback> {
    let no = |reason: &str, code| {
        Err(Fallback {
            reason: reason.into(),
            code,
        })
    };
    // an existing output is refused before the parts are made, not at the end
    check_existing_output(&[j.output.to_string()]);
    if !truthy(&j.meta["video"]) || is_audio_output(j.output) {
        return no(
            "the cut has no picture to copy (an audio output or an audio-only source)",
            "no_video",
        );
    }
    if dry_run_input_pending(j.input) {
        return no(
            "the input does not exist yet, so its keyframes cannot be read",
            "pending_input",
        );
    }
    for why in j.forced {
        match why.as_str() {
            "vfr" | "vfr_inconclusive" => {
                return no(
                    "the source's frame timing is variable or could not be measured; a copy of it cannot be placed frame-accurately",
                    "vfr",
                );
            }
            "codec" => {
                return no(
                    "--codec asks for another codec, so nothing can be copied",
                    "codec",
                );
            }
            _ => {}
        }
    }
    if j.hold_needed {
        return no(
            "a segment runs past the end of the video, and only a re-encode can hold its last frame",
            "hold",
        );
    }
    if truthy(&j.meta["audio"]) && j.segments.len() > c::JOIN_CHUNK {
        return no(
            &format!(
                "{} segments with sound: the smart join takes at most {}, the full re-encode joins them in chunks",
                j.segments.len(),
                c::JOIN_CHUNK
            ),
            "segments",
        );
    }
    let params = smart::params(j.input);
    if let Some(why) = smart::ineligible(params.as_ref(), j.meta, j.ext) {
        return Err(why);
    }
    let total = Some(j.total).filter(|t| *t != 0.0);
    let packets = c::video_packets(j.input, Some(j.segments), 0.5, total);
    let Some(packets) = packets.filter(|p| !p.list.is_empty()) else {
        return no("the source's video packets could not be read", "packets");
    };
    let dry = st().dry_run;
    let tmp = make_temp_dir("ffskill_cut_");
    let dst = match dry {
        true => j.output.to_string(),
        false => sibling_temp(j.output, "smart"),
    };
    if !dry {
        st().temp_files.push(dst.clone());
    }
    let done = smart::cut(&smart::Job {
        src: j.input,
        segments: j.segments,
        dst: &dst,
        meta: j.meta,
        params: params.as_ref().unwrap(),
        packets: &packets,
        crf: j.crf,
        preset: j.preset,
        tmp: &tmp,
        vend: c::video_end(j.input, j.meta),
        declick: c::g().declick,
    });
    if !dry {
        if done.is_ok() {
            place_output_move(&dst, j.output);
        }
        // `dst` is the file beside the output here, and gone when it was moved
        let _ = std::fs::remove_file(&dst);
        st().temp_files.retain(|x| *x != dst);
    }
    remove_temp_dir(&tmp);
    if done.is_ok() && crate::probe::other_streams(j.meta) {
        c::g().dropped.push(j.output.to_string());
    }
    done
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &[]);
    for group in [
        ["edit_list", "no_edit_list"],
        ["keep_hevc", "no_keep_hevc"],
        ["declick_ms", "no_declick"],
    ] {
        crate::args::one_of(TOOL, &opts, &a, &group, false);
    }
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let ripple_meta = a.str("ripple").map(|_| probe(&a.input, Role::Input));
    let ripple = ripple_meta.as_ref().map(|meta| request::ripple(&a, meta));
    let typed = request::apply(&mut a, ripple.as_ref());
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let s = |k: &str| a.str(k);
    let input = a.input.clone();
    c::g().keep_hevc = !a.flag("no_keep_hevc");
    let tolerance = a.float("tolerance").unwrap_or(0.5);
    let vfr_guard = s("vfr_guard").unwrap();
    let mut accurate = a.flag("accurate");

    let meta = ripple_meta.unwrap_or_else(|| probe(&input, Role::Input));
    refuse_still(
        &meta,
        &input,
        "ffmpeg-skill cut keeps a stretch of a clip's time, and a still has none",
    );
    let total = meta["duration"].as_f64().unwrap_or(0.0);
    if a.flag("smart") && accurate {
        die(
            "--smart re-encodes only the partial GOPs at each cut and copies the rest; --accurate re-encodes all of it: choose one",
        );
    }
    let mut forced: Vec<String> = if accurate {
        vec!["requested".into()]
    } else {
        vec![]
    };
    let codec = st().codec.clone();
    if let Some(codec) = codec {
        if !accurate {
            info(&format!(
                "--codec {codec} asks for a re-encode; the lossless copy path keeps the source codec, switching to --accurate"
            ));
        }
        accurate = true;
        forced.push("codec".into());
    }
    let video = meta["video"].clone();
    let fps = video["fps"].as_f64();
    let fps_nz = fps.filter(|f| *f != 0.0);
    let mut remove_notes: Vec<String> = vec![];
    let word_given = [
        "words",
        "word_segments",
        "onset_search",
        "margin",
        "margin_lead",
        "margin_tail",
    ]
    .iter()
    .any(|k| !matches!(a.get(k), Val::None));
    let mut segments_spec = s("segments");
    let (start_s, end_s, dur_s) = (s("start"), s("end"), s("duration"));
    let nonempty = |v: &Option<String>| v.as_deref().is_some_and(|x| !x.is_empty());
    let out_arg = s("output").filter(|o| !o.is_empty());
    let out_for_check = out_arg.clone().unwrap_or_default();
    let grid_rate =
        if is_audio_output(&out_for_check) || truthy(&video["variable_frame_rate_suspected"]) {
            0.0
        } else {
            frame_rate(&meta)
        };
    let mut word_ranges = vec![];
    if word_given {
        if !(nonempty(&s("words")) && nonempty(&s("word_segments"))) {
            die(
                "--words (the transcript) and --word-segments (which of its words to keep) go together, and are what --onset-search, --margin, --margin-lead and --margin-tail act on",
            );
        }
        if nonempty(&s("remove"))
            || nonempty(&segments_spec)
            || nonempty(&end_s)
            || nonempty(&dur_s)
            || start_s.is_some()
        {
            die(
                "--word-segments names what to keep by word: it does not combine with --segments, --remove, --start, --end or --duration",
            );
        }
        for (flag, dest) in [
            ("--onset-search", "onset_search"),
            ("--margin", "margin"),
            ("--margin-lead", "margin_lead"),
            ("--margin-tail", "margin_tail"),
        ] {
            if let Some(v) = a.float(dest)
                && !(v.is_finite() && v >= 0.0)
            {
                die(format!(
                    "{flag} must be a finite number of seconds, 0 or more (got {})",
                    g(v)
                ));
            }
        }
        if let Some(os) = a.float("onset_search")
            && !(truthy(&meta["audio"]) && os > 0.0)
        {
            die(format!(
                "--onset-search measures the sound ({input} has {}) and looks more than 0 seconds either side",
                if truthy(&meta["audio"]) {
                    "some"
                } else {
                    "none"
                }
            ));
        }
        let said = words::read_timed(&s("words").unwrap(), "--words");
        let ranges = words::ranges(&s("word_segments").unwrap(), said.len());
        let margin = a.float("margin").unwrap_or(0.0);
        let room = words::Room {
            lead: a.float("margin_lead").unwrap_or(margin),
            tail: a.float("margin_tail").unwrap_or(margin),
            search: a.float("onset_search"),
            first: stream_starts(&meta).0,
            rate: grid_rate,
            total,
        };
        word_ranges = words::plan_ranges(&input, &said, &ranges, &room);
        let spec = word_ranges
            .iter()
            .map(|(_, (s, e))| format!("{s:.6}-{e:.6}"));
        segments_spec = Some(spec.collect::<Vec<_>>().join(","));
    }
    if nonempty(&s("remove")) {
        if nonempty(&segments_spec) || nonempty(&end_s) || nonempty(&dur_s) || start_s.is_some() {
            die(
                "--remove names what to drop from the whole file: it does not combine with --segments, --start, --end or --duration",
            );
        }
        if s("snap").as_deref() == Some("beats") {
            die(
                "--remove drops exactly the ranges given: --snap beats would move the kept edges, possibly into them; snap the ranges first (ffmpeg-skill scenes --beats) or cut with --segments --snap beats",
            );
        }
        if total == 0.0 {
            let pending = dry_run_input_pending(&input);
            die(format!(
                "--remove needs the input's duration, which {input} does not report{}",
                if pending {
                    " yet (it is an earlier step's output)"
                } else {
                    ""
                }
            ));
        }
        let mut picture = None;
        if fps_nz.is_some()
            && !is_audio_output(&out_for_check)
            && !dry_run_input_pending(&input)
            && let Some(vend) = c::video_end(&input, &meta)
        {
            picture = Some((
                num(&video["start_time"]).unwrap_or(0.0) - c::file_origin(&input),
                vend,
            ));
        }
        let mut sound_only: Vec<(f64, f64)> = vec![];
        let removed = parse_segments(&s("remove").unwrap(), fps, true);
        let kept = keep_ranges_after_removing(&removed, total, fps, picture, &mut sound_only);
        segments_spec = Some(
            kept.iter()
                .map(|(s, e)| format!("{s:.6}-{e:.6}"))
                .collect::<Vec<_>>()
                .join(","),
        );
        for (x, y) in sound_only {
            let (p0, p1) = picture.unwrap();
            remove_notes.push(format!(
                "--remove left {x:.3}-{y:.3}s, which holds sound but no frame of the picture (the video runs {p0:.3}-{p1:.3}s); it is not kept"
            ));
            info(remove_notes.last().unwrap());
        }
    } else if nonempty(&segments_spec)
        && (nonempty(&end_s) || nonempty(&dur_s) || start_s.is_some())
    {
        die(
            "--segments names every range to keep: it does not combine with --start, --end or --duration (give the one range as --segments A-B, or drop --segments)",
        );
    }
    let joins = nonempty(&segments_spec) || nonempty(&s("remove"));
    let mut segments: Vec<(f64, f64)> = if nonempty(&segments_spec) {
        parse_segments(segments_spec.as_deref().unwrap(), fps, false)
    } else {
        let st_txt = start_s
            .clone()
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| "0".into());
        let start = time_arg(&st_txt, "--start", fps);
        if nonempty(&end_s) && nonempty(&dur_s) {
            die("use --end or --duration, not both");
        }
        let end = if nonempty(&end_s) {
            time_arg(end_s.as_deref().unwrap(), "--end", fps)
        } else if nonempty(&dur_s) {
            start + time_arg(dur_s.as_deref().unwrap(), "--duration", fps)
        } else {
            total
        };
        if end <= start {
            die("end must be after start");
        }
        vec![(start, end)]
    };
    let snapping = s("snap").as_deref() == Some("beats");
    let mut snap_result = Value::Null;
    if snapping {
        snap_result = snap_segments(&a, &input, &mut segments, &meta, total);
    }
    if typed && !dry_run_input_pending(&input) {
        request::check_input(&meta, &out_for_check, total, &segments);
    }
    for (s0, _) in &segments {
        if total != 0.0 && *s0 >= total {
            die(format!(
                "segment start {s0:.3}s is beyond the media duration {total:.3}s"
            ));
        }
    }
    let requested: Vec<(f64, f64)> = segments
        .iter()
        .map(|(s0, e)| (*s0, if total != 0.0 { e.min(total) } else { *e }))
        .collect();
    let v0 = stream_starts(&meta).0;
    let cap = if total != 0.0 { total } else { f64::INFINITY };
    segments = requested
        .iter()
        .map(|(s0, e)| {
            (
                on_frame(*s0, v0, grid_rate),
                on_frame(*e, v0, grid_rate).min(cap),
            )
        })
        .collect();
    if segments.len() == 1 {
        declare_time_map("input seek");
    }
    if let Some(vf) = fps_nz
        && !is_audio_output(&out_for_check)
    {
        let frame = 1.0 / vf;
        let ve = if dry_run_input_pending(&input) {
            None
        } else {
            c::video_end(&input, &meta)
        };
        let vend = ve.filter(|v| *v != 0.0).unwrap_or(total);
        for (s0, e) in &segments {
            let top = if vend != 0.0 { e.min(vend) } else { *e };
            if top - s0 < frame - 1e-6 {
                die(format!(
                    "segment {s0:.3}-{e:.3}s is shorter than one frame ({frame:.4}s at {} fps){}; give every segment at least one frame",
                    g(vf),
                    if vend != 0.0 && *e > vend {
                        " inside the video stream"
                    } else {
                        ""
                    }
                ));
            }
        }
    }
    let output = out_arg
        .clone()
        .unwrap_or_else(|| default_output(&input, "cut"));
    let mut others = vec![input.clone()];
    for k in ["snap_source", "words", "ripple"] {
        if let Some(p) = s(k).filter(|p| !p.is_empty()) {
            others.push(p);
        }
    }
    refuse_output_is_input(&output, &others, "the result would replace the source");
    let ext = {
        let e = ext_of(&output).to_lowercase();
        if e.is_empty() { ".mp4".to_string() } else { e }
    };
    if ripple.is_some() && !EDIT_LIST_EXTS.contains(&ext.as_str()) {
        die("--ripple needs MP4, MOV or M4V output with a verifiable frame count");
    }
    if a.float("audition_seconds").is_some() && !nonempty(&s("audition")) {
        die("--audition-seconds sizes the --audition clips: pass --audition DIR as well");
    }
    // These two are measured after the encode, and a cut that is not what was asked must not cost
    // the file that was there: it is made beside it and takes its place once it holds.
    let (dest, output) =
        if typed && !st().dry_run && a.flag("overwrite") && std::path::Path::new(&output).is_file()
        {
            let beside = sibling_temp(&output, "cut");
            st().temp_files.push(beside.clone());
            (Some(output), beside)
        } else {
            (None, output)
        };
    let adir = s("audition").filter(|d| !d.is_empty());
    let mut clips: Vec<String> = vec![];
    if let Some(dir) = &adir {
        if segments.len() < 2 {
            die(
                "--audition writes a clip of each join, and one range has none: keep two or more with --segments, --remove or --word-segments",
            );
        }
        if !std::path::Path::new(dir).is_dir() {
            refuse(
                "input",
                "output_dir_missing",
                format!(
                    "--audition {} is not an existing directory; create it first (this tool never creates directories)",
                    repr(dir)
                ),
                None,
                json!({"output": dir, "directory": dir}),
            );
        }
        let ext = match truthy(&video) && !is_audio_output(&output) {
            true => ".mp4",
            false => ".m4a",
        };
        clips = (0..segments.len() - 1)
            .map(|k| os_path_join(dir, &format!("cut_{k:03}{ext}")))
            .collect();
        let from: Vec<&str> = others.iter().map(String::as_str).collect();
        guard_sidecar(&os_path_join(dir, "index.json"), &from, &[&output]);
        for clip in &clips {
            guard_sidecar(clip, &from, &[&output]);
        }
    }
    let mut join_notes: Vec<String> = remove_notes.clone();
    let mut hold_needed = false;
    let vend_multi = if segments.len() > 1
        && fps_nz.is_some()
        && !is_audio_output(&output)
        && !dry_run_input_pending(&input)
    {
        c::video_end(&input, &meta)
    } else {
        None
    };
    if let Some(vend) = vend_multi {
        let frame = 1.0 / fps_nz.unwrap();
        let n = segments.len();
        for (i, seg) in segments.iter_mut().enumerate().take(n - 1) {
            let (s0, e) = *seg;
            if e <= vend + 1e-6 {
                continue;
            }
            if e - vend <= frame + 1e-6 {
                *seg = (s0, vend);
                join_notes.push(format!(
                    "segment {} ends with the video at {vend:.3}s: the {:.0} ms of sound after its last frame is trimmed",
                    i + 1,
                    (e - vend) * 1000.0
                ));
            } else {
                hold_needed = true;
                join_notes.push(format!(
                    "segment {} runs {:.3}s past the end of the video; its last frame is held for the sound, which a stream-copy join cannot do, so every segment was re-cut",
                    i + 1,
                    e - vend
                ));
            }
        }
    }
    for n in &join_notes {
        info(n);
    }

    // the VFR guard
    let mut vfr_check: Option<Value> = None;
    let mut vfr_notes: Vec<String> = vec![];
    let could_copy = truthy(&video)
        && !accurate
        && !hold_needed
        && !is_audio_output(&output)
        && !dry_run_input_pending(&input);
    let sample_timing = || -> Value {
        let m = c::measure_frame_timing(&input, total, num(&video["start_time"]).unwrap_or(0.0));
        let mut d = serde_json::Map::new();
        d.insert("heuristic".into(), json!(true));
        if let Value::Object(mm) = m {
            for (k, v) in mm {
                d.insert(k, v);
            }
        }
        d.insert("method".into(), json!("sampled"));
        d.insert("guard".into(), json!(vfr_guard));
        Value::Object(d)
    };
    if vfr_guard == "average" {
        if truthy(&video["variable_frame_rate_suspected"]) && !accurate {
            info(
                "source looks variable-frame-rate; lossless cuts on VFR are unreliable, switching to --accurate",
            );
            if could_copy {
                let vc = sample_timing();
                if vc["measured"] == "sampled_cfr" {
                    vfr_notes.push("the nominal and average frame rates differ, so the source was taken for VFR and re-encoded, but its sampled frame timing is constant: --vfr-guard sampled keeps the lossless copy".into());
                    info(vfr_notes.last().unwrap());
                }
                vfr_check = Some(vc);
            }
            accurate = true;
            forced.push("vfr".into());
        }
    } else if could_copy {
        let vc = sample_timing();
        let measured = vc["measured"].as_str().unwrap_or("").to_string();
        let what = if measured == "vfr" {
            "the sampled frame timing is variable"
        } else {
            "the frame timing could not be measured"
        };
        if measured != "sampled_cfr" && vfr_guard == "off" {
            vfr_notes.push(format!(
                "{what}; --vfr-guard off skipped the re-encode that forces, so a stream copy of this source may land off its frames"
            ));
            info(vfr_notes.last().unwrap());
        } else if measured != "sampled_cfr" {
            info(&format!(
                "{what}; lossless cuts on VFR are unreliable, switching to --accurate (--vfr-guard off keeps the copy)"
            ));
            accurate = true;
            forced.push(
                if measured == "vfr" {
                    "vfr"
                } else {
                    "vfr_inconclusive"
                }
                .into(),
            );
        }
        vfr_check = Some(vc);
    }

    let declick_ms = a.float("declick_ms").unwrap_or(20.0);
    if !declick_ms.is_finite() || declick_ms < 0.0 {
        die(format!(
            "--declick-ms must be a finite number of ms, 0 or more, got {}",
            g(declick_ms)
        ));
    }
    let beats = s("snap").as_deref() == Some("beats");
    let joined_need = "where pieces are joined (--segments, --remove, --word-segments)";
    refuse_unread(
        &a,
        &opts,
        &[
            ("snap_source", beats, "with --snap beats"),
            ("snap_tolerance", beats, "with --snap beats"),
            ("min_confidence", beats, "with --snap beats"),
            ("declick_ms", joins, joined_need),
            ("no_declick", joins, joined_need),
        ],
    );
    let declick = if a.flag("no_declick") {
        0.0
    } else {
        declick_ms / 1000.0
    };
    c::g().declick = declick;
    let mut smart_doc: Option<Map<String, Value>> = None;
    if a.flag("smart") {
        let job = SmartJob {
            input: &input,
            segments: &segments,
            output: &output,
            ext: &ext,
            meta: &meta,
            crf,
            preset: &preset,
            forced: &forced,
            hold_needed,
            total,
        };
        smart_doc = Some(match run_smart(&job) {
            Ok(doc) => doc,
            Err(f) => {
                record_fallback(
                    &format!("--smart: {}; re-encoding the whole cut instead", f.reason),
                    "smart_fallback",
                    vec![("reason_code", json!(f.code))],
                );
                join_notes.push(format!(
                    "--smart fell back to a full re-encode: {}",
                    f.reason
                ));
                accurate = true;
                forced.push("smart_fallback".into());
                let doc = json!({"applied": false, "reason": f.reason, "reason_code": f.code});
                doc.as_object().cloned().unwrap_or_default()
            }
        });
    }
    let applied = smart_doc.as_ref().filter(|d| d["applied"] == true);

    let cf = Cfg {
        src: &input,
        meta: &meta,
        crf,
        preset: &preset,
        tolerance,
    };
    let mut outcomes: Vec<Outcome> = vec![];
    let mut join_reencoded = false;
    let mut join_check: Option<Value> = None;
    let mut plans: Option<Vec<Plan>> = None;
    let mut packets: Option<c::Packets> = None;
    let dry = st().dry_run;
    if let Some(doc) = applied {
        let again = doc["reencoded_frames"] != 0 || truthy(&meta["audio"]);
        let reasons = if again {
            vec!["smart".to_string()]
        } else {
            vec![]
        };
        outcomes = segments
            .iter()
            .map(|_| outcome(&meta, &output, again, reasons.clone()))
            .collect();
    } else if segments.len() == 1 {
        outcomes.push(cut_one(
            &cf,
            segments[0].0,
            segments[0].1,
            &output,
            accurate,
            &[],
            !a.flag("no_edit_list"),
            None,
        ));
    } else if hold_needed || accurate {
        let tmp = make_temp_dir("ffskill_cut_");
        c::join_from_source(&input, &segments, &output, &meta, crf, &preset, &tmp, None);
        remove_temp_dir(&tmp);
        join_reencoded = hold_needed;
        outcomes = segments
            .iter()
            .map(|_| outcome(&meta, &output, true, vec![]))
            .collect();
    } else {
        let tmp = make_temp_dir("ffskill_cut_");
        let mut temps: Vec<String> = vec![];
        let join_video =
            truthy(&video) && !is_audio_output(&output) && !dry_run_input_pending(&input);
        let landings: Option<Vec<Landing>> = join_video.then(|| {
            segments
                .iter()
                .map(|(s0, _)| c::seek_keyframe(&input, *s0))
                .collect()
        });
        if let Some(ls) = &landings {
            let spans: Vec<(f64, f64)> = segments
                .iter()
                .zip(ls)
                .map(|((s0, e), k)| (k.map_or(*s0, |k| s0.min(k.0)), *e))
                .collect();
            packets = c::video_packets(
                &input,
                Some(&spans),
                tolerance,
                Some(total).filter(|t| *t != 0.0),
            );
        }
        let snap_end =
            packets.as_ref().is_some_and(c::reorders) && EDIT_LIST_EXTS.contains(&ext.as_str());
        if let (Some(p), Some(ls)) = (&packets, &landings) {
            let ve = c::video_end(&input, &meta);
            plans = Some(
                segments
                    .iter()
                    .zip(ls)
                    .map(|((s0, e), k)| c::plan_part(p, *s0, *e, tolerance, ve, fps, snap_end, *k))
                    .collect(),
            );
        }
        let open_key = match (&packets, &plans) {
            (Some(p), Some(pl)) => c::open_join_key(p, pl),
            _ => None,
        };
        let preroll = plans
            .as_ref()
            .and_then(|pl| c::hidden_preroll_start(pl, snap_end));
        let mut recut: Option<String> = None;
        if join_video && packets.is_none() {
            recut = Some("the source's video packets could not be read, so a stream-copy join could not be checked; every segment was re-cut from the source".into());
        } else if let Some(k) = open_key {
            recut = Some(format!(
                "the source uses open GOPs: frames before the keyframe at {k:.3}s decode after it, so a stream-copy join would drop them; every segment was re-cut from the source"
            ));
        } else if let Some(pr) = preroll
            && !plans.as_ref().unwrap().iter().any(|p| p.reason.is_some())
        {
            recut = Some(format!(
                "segment {pr} starts between keyframes of a source whose frames reorder: its copy would hide the frames before its start, which a stream-copy join cannot do; every segment was re-cut from the source"
            ));
        }
        let mut compatible = false;
        if let Some(r) = &recut {
            info(r);
            join_notes.push(r.clone());
        } else if let Some(pl) = plans
            .as_ref()
            .filter(|pl| pl.iter().any(|p| p.reason.is_some()))
        {
            let late: Vec<String> = pl
                .iter()
                .enumerate()
                .filter(|(_, p)| p.reason.is_some())
                .map(|(i, _)| (i + 1).to_string())
                .collect();
            for ((s0, _), p) in segments.iter().zip(pl) {
                if p.reason.is_some() {
                    add_nearest(c::keyframes_near(&input, *s0));
                }
            }
            let many = late.len() > 1;
            info(&format!(
                "segment{} {} {} no keyframe within {tolerance:.2}s of {} start or end to copy from; re-cutting every segment from the source into one re-encode",
                if many { "s" } else { "" },
                late.join(", "),
                if many { "have" } else { "has" },
                if many { "their" } else { "its" }
            ));
            recut = Some("tolerance".into());
        }
        if recut.is_some() {
            outcomes = (0..segments.len())
                .map(|i| {
                    let tol = plans.as_ref().is_some_and(|pl| pl[i].reason.is_some());
                    let why = if tol {
                        vec!["tolerance".into()]
                    } else {
                        vec![]
                    };
                    outcome(&meta, &output, true, why)
                })
                .collect();
        } else {
            let mut parts: Vec<String> = vec![];
            for (i, (s0, e)) in segments.iter().enumerate() {
                let part = c::os_path_join(&tmp, &format!("part{i:03}{ext}"));
                let copy_t = plans.as_ref().filter(|_| snap_end).map(|pl| pl[i].t);
                outcomes.push(cut_one(&cf, *s0, *e, &part, false, &[], false, copy_t));
                parts.push(part);
            }
            compatible = !(join_video && outcomes.iter().any(|o| o.reencoded))
                && (dry || {
                    let sigs: Vec<_> = parts.iter().map(|p| c::join_signature(p)).collect();
                    c::signatures_match(&sigs, &ext)
                });
            if compatible {
                let listfile = c::os_path_join(&tmp, "list.txt");
                let body: String = parts
                    .iter()
                    .map(|p| crate::decision::concat_list_line(p) + "\n")
                    .collect();
                crate::files::own_text(&listfile, body);
                let checked = plans.is_some() && !dry;
                let joined = if checked {
                    sibling_temp(&output, "join")
                } else {
                    output.clone()
                };
                if checked {
                    temps.push(joined.clone());
                    st().temp_files.push(joined.clone());
                }
                let mut base = ffmpeg_base();
                base.extend(strs(&["-f", "concat", "-safe", "0", "-i", &listfile]));
                let mut cmd =
                    with_mapped_chapters(base, &meta, |t| c::segments_map(&segments, t), None);
                cmd.extend(strs(&["-c", "copy"]));
                if EDIT_LIST_EXTS.contains(&ext.as_str()) {
                    cmd.extend(strs(&["-movflags", "+faststart"]));
                }
                if !is_audio_output(&output) {
                    cmd.extend(timecode_args(&meta, None, None));
                }
                cmd.push(joined.clone());
                let shown = cmd.clone();
                let proc = run_ffmpeg(cmd, false);
                fail_if_classified(&proc, &shown);
                if proc.code != 0 {
                    info(
                        "concat with stream copy failed; re-cutting every segment from the source into one re-encode",
                    );
                    compatible = false;
                } else if checked {
                    let pl = plans.as_ref().unwrap();
                    let p = packets.as_ref().unwrap();
                    let cfr = match &vfr_check {
                        Some(vc) => vc["measured"] == "sampled_cfr",
                        None => vfr_guard == "average",
                    };
                    let counts: Vec<usize> = pl
                        .iter()
                        .map(|x| c::expected_packets(p, &[(x.start_pts, x.end_bound)]))
                        .collect();
                    let out_pts = c::stream_packet_times(&joined, "v", "pts_time");
                    let predicted = c::predicted_join_steps(&parts);
                    let mut jc = c::check_join(&out_pts, &counts, fps, cfr, &predicted);
                    let video_ok = jc["ok"] == true;
                    let (offsets, checked_n, audio_ok) = if video_ok && truthy(&meta["audio"]) {
                        let fmt = py_str(&meta["format"]);
                        let strip = fmt.split(',').any(|f| f == "mpegts")
                            && !TS_EXTS.contains(&ext.as_str());
                        let starts: Vec<f64> = pl.iter().map(|x| x.start_pts.unwrap()).collect();
                        let streams = c::copied_audio_streams(&meta, &joined);
                        c::check_join_audio(
                            &input, &joined, &starts, &counts, &out_pts, &streams, strip,
                        )
                    } else {
                        (Value::Null, 0, true)
                    };
                    jc["ok"] = json!(video_ok && audio_ok);
                    jc["audio_offset_ms"] = offsets;
                    jc["audio_parts_checked"] = json!(checked_n);
                    if jc["ok"] != true {
                        let why = if video_ok {
                            let all = jc["audio_offset_ms"].as_array().unwrap().clone();
                            let offs: Vec<f64> = all.iter().filter_map(Value::as_f64).collect();
                            let mut off = offs[0];
                            for o in &offs[1..] {
                                if o.abs() > off.abs() {
                                    off = *o;
                                }
                            }
                            let idx = all.iter().position(|v| v.as_f64() == Some(off)).unwrap();
                            format!(
                                "segment {}'s sound is {:.1} ms {} against its picture",
                                idx + 1,
                                off.abs(),
                                if off > 0.0 { "late" } else { "early" }
                            )
                        } else {
                            let step = jc["max_step_seconds"].as_f64();
                            format!(
                                "{} video packets where the segments hold {} in the source{}",
                                py_str(&jc["packets"]),
                                py_str(&jc["expected_packets"]),
                                step.map(|x| format!(", largest step {x:.3}s"))
                                    .unwrap_or_default()
                            )
                        };
                        let msg = format!(
                            "the stream-copy join was checked and failed: {why}; every segment was re-cut from the source"
                        );
                        info(&msg);
                        join_notes.push(msg);
                        compatible = false;
                    } else {
                        place_output_move(&joined, &output);
                    }
                    join_check = Some(jc);
                }
            } else {
                info(
                    "the cut parts cannot be joined by stream copy (a segment re-encoded, or the parts differ in codec parameters); re-cutting every segment from the source into one re-encode",
                );
            }
        }
        if !compatible {
            c::join_from_source(&input, &segments, &output, &meta, crf, &preset, &tmp, None);
            join_reencoded = true;
            outcomes = outcomes
                .iter()
                .map(|o| outcome(&meta, &output, true, o.reasons.clone()))
                .collect();
        }
        for t in &temps {
            let _ = std::fs::remove_file(t);
            st().temp_files.retain(|x| x != t);
        }
        remove_temp_dir(&tmp);
    }

    let result = probe(&output, Role::Output);
    if typed
        && !dry
        && let Err(reason) = request::verify_streams(&meta, &result)
    {
        die_with("verification", reason, DieOpts::default());
    }
    if !dry
        && let Some(plan) = &ripple
        && let Err(reason) = request::verify_ripple(plan, &result, &output)
    {
        die_with("verification", reason, DieOpts::default());
    }
    let (output, result) = match dest {
        Some(dest) => {
            place_output_move(&output, &dest);
            st().temp_files.retain(|f| *f != output);
            for o in &mut outcomes {
                *o = outcome(&meta, &dest, o.reencoded, o.reasons.clone());
            }
            let placed = probe(&dest, Role::Output);
            (dest, placed)
        }
        None => (output, result),
    };
    let expected: f64 = requested.iter().map(|(s0, e)| e - s0).sum();
    let reencoded = join_reencoded || outcomes.iter().any(|o| o.reencoded);
    // report_precision
    let snaps: Vec<Option<bool>> = outcomes.iter().map(|o| o.start_snapped).collect();
    let start_snapped: Option<bool> = if snaps.contains(&Some(true)) {
        Some(true)
    } else if snaps.iter().any(Option::is_none) {
        None
    } else {
        Some(false)
    };
    let least = outcomes
        .iter()
        .map(|o| o.precision)
        .min_by_key(|p| PRECISION_ORDER.iter().position(|x| x == p).unwrap())
        .unwrap();
    let segment_precision: Value = if outcomes.len() > 1 {
        json!(outcomes.iter().map(|o| o.precision).collect::<Vec<_>>())
    } else {
        Value::Null
    };
    let precision = least;
    let mut reencode_reason: Vec<String> = vec![];
    if reencoded {
        let mut all: Vec<String> = forced.clone();
        for o in &outcomes {
            all.extend(o.reasons.iter().cloned());
        }
        if join_reencoded {
            all.push("concat_fallback".into());
        }
        for r in all {
            if !reencode_reason.contains(&r) {
                reencode_reason.push(r);
            }
        }
    }
    let got = result["duration"].as_f64();
    let error_ms = match got {
        Some(gv) if !dry => Some(round_to((gv - expected) * 1000.0, 3)),
        _ => None,
    };
    let mode = if applied.is_some() {
        "smart"
    } else if !reencoded {
        "copy"
    } else if accurate {
        "accurate"
    } else {
        "hybrid"
    };
    let mut notes: Vec<String> = vfr_notes.clone();
    notes.extend(join_notes.iter().cloned());
    for o in &outcomes {
        notes.extend(o.notes.iter().cloned());
    }
    let mut verification: Vec<Value> = applied.map(smart::steps).unwrap_or_default();
    if !dry && mode == "copy" && requested.len() > 1 {
        let mut tol = if tolerance >= 0.0 {
            expected.min(tolerance)
        } else {
            expected
        };
        if let Some(f) = fps_nz
            && truthy(&result["video"])
        {
            tol = tol.max(1.0 / f);
        }
        let delta = got.map(|gv| gv - expected);
        let ok = delta.is_some_and(|d| d.abs() <= tol + 1e-6);
        verification.push(
            json!({"step": "cut_total_duration", "property": "output_duration",
            "expected": round_to(expected, 6), "measured": got.map(|x| round_to(x, 6)),
            "delta": delta.map(|x| round_to(x, 6)), "tolerance": round_to(tol, 6),
            "provenance": "user_specified", "ok": ok}),
        );
        if !ok {
            let message = format!(
                "stream-copy total duration: wrote {}, requested {expected:.3}s (tolerance {tol:.3}s); use --accurate to re-encode the cut",
                fmt_secs(got)
            );
            notes.push(message.clone());
            info(&message);
        }
    }
    // copy_landing: where the copied video can land, from the source's keyframes
    let land: Option<(Vec<(f64, f64)>, f64)> = if dry || mode != "copy" || !truthy(&result["video"])
    {
        None
    } else {
        let vend = c::video_end(&input, &meta);
        let (spans, pk): (Vec<c::Window>, Option<c::Packets>) = match &plans {
            Some(pl) => (
                pl.iter()
                    .map(|p| {
                        (
                            p.start_pts,
                            if p.end_bound.is_none() {
                                vend
                            } else {
                                p.end_bound
                            },
                        )
                    })
                    .collect(),
                packets.clone(),
            ),
            None => {
                let (s0, e) = segments[0];
                let key = c::seek_keyframe(&input, s0);
                let hidden = key.is_some_and(|k| outcomes[0].edit_list && k.0 <= s0 + 1e-6);
                let sp = match key {
                    Some(k) => vec![(if hidden { k.2 } else { Some(k.0) }, Some(e))],
                    None => vec![],
                };
                let w = c::packet_windows(&[(s0, s0 + 2.0)], 0.0, None);
                (sp, c::read_packets(&input, &w))
            }
        };
        if let Some(f) = fps_nz
            && !spans.is_empty()
            && !spans.iter().any(|(x, y)| x.is_none() || y.is_none())
        {
            let reorder = pk
                .as_ref()
                .map(|p| {
                    p.list
                        .iter()
                        .filter_map(|(pt, dt, _)| Some((*pt)? - (*dt)?))
                        .fold(0.0f64, f64::max)
                })
                .unwrap_or(0.0);
            Some((
                spans
                    .iter()
                    .map(|(x, y)| (x.unwrap(), y.unwrap()))
                    .collect(),
                1.0 / f + reorder,
            ))
        } else {
            None
        }
    };
    let snapped_segments: Value = match &land {
        Some((sp, _)) => json!(
            sp.iter()
                .map(|(i, o)| vec![round_to(*i, 6), round_to(*o, 6)])
                .collect::<Vec<_>>()
        ),
        None => Value::Null,
    };
    if land.is_none() && mode == "copy" && !dry && truthy(&result["video"]) {
        notes.push("the keyframes this copy could land on could not be read, so its length was not checked against them".into());
    }
    if let Some((sp, slack)) = &land {
        let vmeasured = result["video"]["duration"].as_f64().filter(|x| *x != 0.0);
        let want: f64 = sp.iter().map(|(i, o)| o - i).sum();
        let tol = sp.len() as f64 * slack
            + if vmeasured.is_some() {
                0.0
            } else {
                COPY_AUDIO_SLACK
            };
        let measured = vmeasured.or(got);
        let delta = measured.map(|m| m - want);
        let ok = delta.is_some_and(|d| d.abs() <= tol + 1e-6);
        verification.push(json!({"step": "copy_span", "property": "output_duration", "expected": round_to(want, 6),
            "measured": measured.map(|m| round_to(m, 6)), "delta": delta.map(|d| round_to(d, 6)),
            "tolerance": round_to(tol, 6), "provenance": "input_premeasurement", "ok": ok}));
        if !ok {
            let message = format!(
                "the stream copy's picture is {} where its keyframes allow {want:.3}s (tolerance {tol:.3}s); use --accurate to re-encode the cut",
                fmt_secs(measured)
            );
            notes.push(message.clone());
            info(&message);
        }
    }
    let drift = match &land {
        Some((sp, _)) => sp
            .iter()
            .zip(&requested)
            .map(|((i, o), (s0, e))| (i - s0).abs().max((o - e).abs()))
            .fold(f64::NEG_INFINITY, f64::max),
        None => 0.0,
    };
    if drift > COPY_DRIFT_WARN {
        let message = format!(
            "the stream copy lands up to {drift:.3}s from the requested cut (snapped_segments against requested_*); --accurate re-encodes it on the frame"
        );
        notes.push(message.clone());
        warn(
            &message,
            "copy_drift_large",
            vec![
                ("seconds", json!(round_to(drift, 6))),
                ("threshold", json!(COPY_DRIFT_WARN)),
            ],
        );
    }
    let mut auditioned = Value::Null;
    if let Some(dir) = &adir {
        let spans = land.as_ref().map_or(&segments, |l| &l.0);
        let seconds = a.float("audition_seconds").filter(|s| *s != 0.0);
        let seconds = seconds.unwrap_or(2.0);
        let picture = clips[0].ends_with(".mp4");
        let rate = match picture && !truthy(&video["variable_frame_rate_suspected"]) {
            true => frame_rate(&meta),
            false => 0.0,
        };
        let shown = if truthy(&result["video"]) {
            &result["video"]
        } else {
            &video
        };
        let height = shown["height"].as_i64().unwrap_or(0);
        let height = Some(audition::HEIGHT.min(height) / 2 * 2).filter(|h| picture && *h != 0);
        let index = os_path_join(dir, "index.json");
        let mut doc = Map::new();
        for (k, v) in [
            ("dir", json!(dir)),
            ("index", json!(index)),
            ("seconds", json!(seconds)),
            ("path", json!(mode)),
            ("made_from", json!(output)),
            ("height", json!(height)),
            ("count", json!(clips.len())),
        ] {
            doc.insert(k.into(), v);
        }
        let mut at = 0.0;
        let mut cuts: Vec<Audition> = vec![];
        for (k, clip) in clips.iter().enumerate() {
            let ((a0, b0), (a1, b1)) = (spans[k], spans[k + 1]);
            at += b0 - a0;
            let [lead, tail] = [b0 - a0, b1 - a1].map(|long| {
                let long = seconds.min(long);
                match rate != 0.0 {
                    true => (long * rate + 1e-6).floor() / rate,
                    false => long,
                }
            });
            let entry = json!({"cut_index": k, "source_out": round_to(b0, 3), "source_in": round_to(a1, 3),
                "output_t": round_to(at, 3), "clip": clip, "clip_source": [[at - lead, at + tail]],
                "join_at": round_to(lead, 3), "duration": null, "audio": null});
            cuts.push(Audition {
                entry: entry.as_object().cloned().unwrap_or_default(),
                source: vec![(at - lead, at + tail)],
            });
        }
        let mut commands = None;
        if !dry {
            let first = st().commands.len();
            let mut index_doc = Map::new();
            index_doc.insert("source".into(), json!(output));
            index_doc.extend(
                doc.iter()
                    .filter(|(k, _)| *k != "index")
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            // what is heard at a join is the cut's own sound
            c::g().declick = 0.0;
            write_auditions(&output, &mut cuts, &index, &result, height, &index_doc);
            commands = Some(st().commands.split_off(first));
        }
        let entries: Vec<Value> = cuts.into_iter().map(|c| Value::Object(c.entry)).collect();
        doc.insert("cuts".into(), json!(entries));
        if let Some(commands) = commands {
            doc.insert("commands".into(), json!(commands));
        }
        auditioned = Value::Object(doc);
    }
    // possible_reencode_reason
    let possible: Vec<String> = if dry && mode == "smart" {
        strs(&["smart_fallback"])
    } else if !dry || mode != "copy" {
        vec![]
    } else {
        let mut p = strs(&["copy_failed", "stream_lost"]);
        if outcomes.iter().any(|o| o.length_unjudged) {
            p.push("tolerance".into());
        }
        if segments.len() > 1 {
            p.push("concat_fallback".into());
        }
        p
    };
    if mode == "smart" && !possible.is_empty() {
        notes.push("planned as a smart cut: a real run checks the written cut against the source and re-encodes the whole cut instead (mode accurate, reencode_reason smart_fallback) when a check fails".into());
    } else if !possible.is_empty() {
        let mut why = format!(
            "planned as a stream copy: a real run may re-encode it instead (mode hybrid, reencode_reason {})",
            possible.join(", ")
        );
        if possible.iter().any(|x| x == "tolerance") {
            why.push_str(&format!(
                "; where the copy lands is measured only from the written file, and a copy that lands {tolerance:.2}s (--tolerance) or more from the requested cut is re-encoded"
            ));
        }
        notes.push(why);
    }
    let single = (outcomes.len() == 1).then(|| outcomes[0].clone());
    let stored = single.as_ref().and_then(|o| o.stored_preroll);
    if single.as_ref().is_some_and(|o| o.edit_list)
        && let Some(stv) = stored.filter(|x| *x != 0.0)
    {
        notes.push(format!(
            "{stv:.3}s of pre-roll is stored, hidden by the MP4 edit list; a player or tool that ignores edit lists will show it"
        ));
    }
    let mut end_snaps: Value = Value::Null;
    if let Some(jc) = &join_check
        && jc["ok"] == true
        && !join_reencoded
    {
        let pl = plans.as_ref().unwrap();
        end_snaps = json!(
            outcomes
                .iter()
                .zip(pl)
                .zip(&segments)
                .map(|((o, p), (_, e))| match p.end_pts {
                    Some(ep) if !o.reencoded => json!(round_to(ep - e, 3) + 0.0),
                    _ => Value::Null,
                })
                .collect::<Vec<_>>()
        );
    }
    let remedy = single.as_ref().is_some_and(|o| {
        !reencoded
            && !o.edit_list
            && o.start_snapped == Some(true)
            && EDIT_LIST_EXTS.contains(&ext.as_str())
            && !is_audio_output(&output)
    });
    let at = match outcomes.first() {
        Some(o) if !reencoded && !o.edit_list && o.landed_pts.is_some() => o.landed_pts.unwrap(),
        _ => segments[0].0,
    };
    let (skew, mut skew_note) = if dry {
        (None, None)
    } else {
        c::av_skew(&result, remedy, c::source_skew(&input, &meta, at))
    };
    if reencoded {
        skew_note = None;
    }
    if let Some(n) = &skew_note {
        info(n);
        notes.push(n.clone());
    }
    info(&format!(
        "wrote {output} ({}, expected ~{expected:.3}s, {}, {precision} precision)",
        fmt_secs(got),
        if reencoded {
            "re-encoded"
        } else {
            "lossless stream copy"
        }
    ));
    let expect_streams = json!({"video": i64::from(truthy(&meta["video"]) && !is_audio_output(&output)),
                                "audio": i64::from(truthy(&meta["audio"]))});
    let src_audio = meta["audio_streams"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let out_audio_n = if !dry {
        result["audio_streams"].as_array().map_or(0, Vec::len)
    } else {
        src_audio.len().min(1)
    };
    let dropped_audio: i64 = if src_audio.is_empty() {
        0
    } else {
        src_audio.len() as i64 - out_audio_n as i64
    };
    if dropped_audio > 0 {
        let first_audio = json!(src_audio.iter().take(1).collect::<Vec<_>>());
        let msg = format!(
            "the source has {} audio tracks ({}); this cut kept {out_audio_n} ({}) and left {dropped_audio} out (cut writes one audio track, the first, on a stream copy as on a re-encode)",
            src_audio.len(),
            crate::probe::track_layouts(&meta["audio_streams"]),
            crate::probe::track_layouts(if st().dry_run {
                &first_audio
            } else {
                &result["audio_streams"]
            })
        );
        warn(
            &msg,
            "audio_tracks_dropped",
            vec![
                ("source", json!(src_audio.len())),
                ("kept", json!(out_audio_n)),
                ("dropped", json!(dropped_audio)),
            ],
        );
        notes.push(msg);
    }
    let leads: Vec<(usize, f64)> = outcomes
        .iter()
        .enumerate()
        .filter_map(|(i, o)| o.audio_lead.map(|l| (i + 1, l)))
        .collect();
    if !leads.is_empty() {
        let where_ = if outcomes.len() > 1 {
            format!(
                " (segment{} {})",
                if leads.len() > 1 { "s" } else { "" },
                leads
                    .iter()
                    .map(|(i, _)| i.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else {
            String::new()
        };
        let sum: f64 = leads.iter().map(|(_, s0)| s0).sum();
        warn(
            &format!(
                "the stream copy left out {sum:.3}s of silence before the sound{where_}, so the sound is early against the source's picture; --accurate keeps it"
            ),
            "audio_lead_dropped",
            vec![
                ("seconds", json!(round_to(sum, 6))),
                (
                    "segments",
                    json!(
                        leads
                            .iter()
                            .map(|(i, s0)| json!({"index": i, "seconds": s0}))
                            .collect::<Vec<_>>()
                    ),
                ),
            ],
        );
    }
    let (nearest_found, dropped_non_av) = {
        let gl = c::g();
        (gl.nearest.clone(), !gl.dropped.is_empty())
    };
    let mut nearest = nearest_found.clone();
    nearest.sort_by(f64::total_cmp);
    let lossless_alternative = if mode == "hybrid"
        && !nearest_found.is_empty()
        && segments.len() == 1
    {
        let s0 = segments[0].0;
        let mut best = nearest_found[0];
        for k in &nearest_found[1..] {
            if (k - s0).abs() < (best - s0).abs() {
                best = *k;
            }
        }
        json!(format!(
            "--start {best:.3} lands on a keyframe: stream copy with no re-encode, {:.2}s off the requested start",
            (best - s0).abs()
        ))
    } else {
        Value::Null
    };
    let r6 = |x: f64| round_to(x, 6);
    let one = requested.len() == 1;
    let mut extra: Vec<(String, Value)> = vec![
        ("expected_duration".into(), json!(r6(expected))),
        ("precision".into(), json!(precision)),
        ("reencoded".into(), json!(reencoded)),
        ("expect_streams".into(), expect_streams),
        ("stream_reference".into(), json!([meta.clone()])),
        (
            "stream_windows".into(),
            json!(
                requested
                    .iter()
                    .map(|(s0, e)| vec![*s0, *e])
                    .collect::<Vec<_>>()
            ),
        ),
        ("dropped_non_av_streams".into(), json!(dropped_non_av)),
        ("dropped_audio_streams".into(), json!(dropped_audio.max(0))),
        (
            "requested_start".into(),
            if one {
                json!(r6(requested[0].0))
            } else {
                Value::Null
            },
        ),
        (
            "requested_end".into(),
            if one {
                json!(r6(requested[0].1))
            } else {
                Value::Null
            },
        ),
        (
            "requested_segments".into(),
            if one {
                Value::Null
            } else {
                json!(
                    requested
                        .iter()
                        .map(|(s0, e)| vec![r6(*s0), r6(*e)])
                        .collect::<Vec<_>>()
                )
            },
        ),
        ("snapped_segments".into(), snapped_segments),
        (
            "word_segments".into(),
            if word_ranges.is_empty() {
                Value::Null
            } else {
                let cut = |((mut doc, _), (s, e)): ((Map<String, Value>, _), &(f64, f64))| {
                    doc.insert("cut".into(), json!([r6(*s), r6(*e)]));
                    Value::Object(doc)
                };
                json!(
                    word_ranges
                        .into_iter()
                        .zip(&segments)
                        .map(cut)
                        .collect::<Vec<_>>()
                )
            },
        ),
        (
            "duration_delta_seconds".into(),
            json!(error_ms.map(|e| r6(e / 1000.0))),
        ),
        ("mode".into(), json!(mode)),
        ("possible_reencode_reason".into(), json!(possible)),
        ("start_snapped".into(), json!(start_snapped)),
        ("reencode_reason".into(), json!(reencode_reason)),
        ("segment_precision".into(), segment_precision),
        (
            "edit_list".into(),
            json!(single.as_ref().is_some_and(|o| o.edit_list)),
        ),
        ("stored_preroll_seconds".into(), json!(stored)),
        ("av_start_skew_seconds".into(), json!(skew)),
        (
            "join_check".into(),
            join_check.clone().unwrap_or(Value::Null),
        ),
        ("segment_end_snap_seconds".into(), end_snaps),
        (
            "declick_ms".into(),
            if segments.len() > 1
                && truthy(&meta["audio"])
                && (join_reencoded || accurate || mode == "smart")
            {
                json!(declick * 1000.0)
            } else {
                Value::Null
            },
        ),
        ("notes".into(), json!(notes)),
    ];
    if let Some(vc) = vfr_check {
        extra.push(("vfr_check".into(), vc));
    }
    extra.push((
        "nearest_keyframes".into(),
        if nearest.is_empty() {
            Value::Null
        } else {
            json!(nearest)
        },
    ));
    extra.push(("lossless_alternative".into(), lossless_alternative));
    extra.push(("snap".into(), snap_result));
    if let Some(doc) = smart_doc {
        extra.push(("smart".into(), Value::Object(doc)));
    }
    if let Some(plan) = ripple {
        extra.push(("ripple".into(), plan));
    }
    extra.push(("verification".into(), json!(verification)));
    extra.push(("audition".into(), auditioned));
    emit(&output, extra);
}
