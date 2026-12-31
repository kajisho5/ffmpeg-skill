//! freeze: a port of ffmpeg-skill's freeze.py. One frame held for --hold seconds: at the clip's
//! end (--mode extend, or --at at the end) the last frame cloned by tpad and the sound padded; at
//! the start the first frame cloned ahead and the sound delayed; inside the clip the timeline split
//! at the first frame at or after --at, that frame cloned to whole frames as a segment of its own,
//! the picture regridded by frame count and the sound padded by the held frames' length, chapters
//! after the freeze moved by it. A VFR source is conformed to its delivered grid as it is decoded.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{input_length, refuse_still};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts};
use crate::decision::{
    X264_PRESETS, aac_args, av_trim, cfr_args, cfr_at_input, cfr_filter, default_output,
    delivered_rate, fmt_secs, frame_durations, frame_rate, grid_at_or_after, grid_fraction,
    offset_filters, offset_span, on_frame, silence_filter, stream_starts, time_arg, tpad_length,
    truthy, video_args, with_cfr,
};
use crate::emit::{emit, result_video};
use crate::probe::{Role, probe, size_said};
use crate::py::{g, round_int};
use crate::runner::{ffmpeg_base, run_ffmpeg, run_keeping_subtitles, with_mapped_chapters};
use crate::state::{die, info};
use serde_json::json;

const TOOL: &str = "freeze";

pub struct Placement {
    v0: f64,
    pub rate: f64,
    conform: String,
    pub cut_at: f64,
    pub holds_end: bool,
    pub at_start: bool,
    pub duration: f64,
}
pub fn placement(meta: &serde_json::Value, dur: f64, at: f64, hold: f64, mode: &str) -> Placement {
    let fps = meta["video"]["fps"]
        .as_f64()
        .filter(|f| *f != 0.)
        .unwrap_or(30.);
    let span = offset_span(meta);
    let v0 = if span.is_some() {
        0.
    } else {
        stream_starts(meta).0
    };
    let mut rate = Some(frame_rate(meta)).filter(|r| *r != 0.0).unwrap_or(fps);
    let conform = cfr_filter(meta, None);
    if !conform.is_empty() {
        rate = delivered_rate(meta).filter(|r| *r != 0.0).unwrap_or(rate);
    }
    let cut_at = grid_at_or_after(on_frame(at, v0, rate), v0, rate);
    let vend = span.unwrap_or_else(|| {
        v0 + meta["video"]["duration"]
            .as_f64()
            .filter(|d| *d != 0.0)
            .unwrap_or(dur - v0)
    });
    let holds_end = mode == "extend" || cut_at >= vend - 0.5 / rate;
    let at_start = at == 0.0 || cut_at <= v0 + 1e-6;

    let duration = if span.is_some() {
        round_int(hold * rate).max(1) as f64 / rate
    } else if holds_end || (at_start && conform.is_empty()) {
        tpad_length(hold, meta)
    } else {
        round_int(hold * rate).max(1) as f64 / rate
    };
    Placement {
        v0,
        rate,
        conform,
        cut_at,
        holds_end,
        at_start,
        duration,
    }
}

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--at"], "at", Ty::Str, "", Val::None),
        opt(
            &["--duration", "--hold"],
            "hold",
            Ty::Seconds,
            "the duration of the freeze: how long it lasts, in seconds",
            Val::None,
        ),
        choice(&["--mode"], "mode", &["insert", "extend"], "insert"),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &["hold"]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let mode = a.str("mode").unwrap();
    let hold = a.float("hold").unwrap();

    if hold <= 0.0 {
        die(format!("--hold must be > 0, got {}", g(hold)));
    }

    let meta = probe(&a.input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    let file = meta["file"].as_str().unwrap_or("the input").to_string();
    let span = offset_span(&meta);
    let dur = span.unwrap_or_else(|| input_length(&meta, &file));
    let vfps = meta["video"]["fps"].as_f64();

    let at = match a.str("at") {
        Some(t) => time_arg(&t, "--at", vfps),
        None => dur,
    };
    if at < 0.0 || at > dur {
        refuse_still(
            &meta,
            &a.input,
            &format!("--at {} is past its one frame, which --at 0 holds", g(at)),
        );
        die(format!("--at {} is outside the clip (0..{dur:.3})", g(at)));
    }
    if mode == "extend" && at < dur - 0.01 {
        die(format!(
            "--mode extend needs --at at or after the clip's end ({dur:.3}), got {}",
            g(at)
        ));
    }
    let has_audio = truthy(&meta["audio"]);
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&a.input, "freeze"));
    let sample_rate = meta["audio"]["sample_rate"].as_i64();

    let Placement {
        v0,
        rate,
        conform,
        cut_at,
        holds_end,
        at_start,
        duration,
    } = placement(&meta, dur, at, hold, &mode);
    let mut lead = 0.0;
    let mut actual_hold = 0.0;
    let mut cmd = ffmpeg_base();
    let (video, audio) = span
        .map(|s| offset_filters(&meta, s, rate))
        .unwrap_or_default();
    // Chained tpad filters can give the cloned frames duplicate timestamps.
    // So they are numbered again, on a clock with one tick for a frame.
    let pad = |side: &str| {
        let steady = frame_durations(&meta, rate);
        format!(
            "{video}tpad={side}_mode=clone:{side}={},settb=1/({}),setpts=N,{steady}",
            round_int(duration * rate),
            steady.trim_start_matches("fps=")
        )
    };
    if span.is_some() && (holds_end || at_start) {
        // Independent -vf and -af graphs can stall each other on FFmpeg 8.0
        // when one stream is padded. Schedule both on one graph instead.
        let (side, sound) = if holds_end {
            ("stop", silence_filter(sample_rate, None, Some(duration)))
        } else {
            lead = duration;
            ("start", silence_filter(sample_rate, Some(lead), None))
        };
        cmd.extend([
            "-i".into(),
            a.input.clone(),
            "-filter_complex".into(),
            format!("[0:v:0]{}[v];[0:a:0]{audio}{sound}[a]", pad(side)),
            "-map".into(),
            "[v]".into(),
            "-map".into(),
            "[a]".into(),
        ]);
    } else if holds_end {
        let vf = with_cfr(
            &format!("tpad=stop_mode=clone:stop_duration={hold:.3}"),
            &meta,
            None,
        );
        cmd.extend([
            "-i".into(),
            a.input.clone(),
            "-vf".into(),
            vf,
            "-map".into(),
            "0:v:0".into(),
        ]);
        if has_audio {
            cmd.extend([
                "-map".into(),
                "0:a:0?".into(),
                "-af".into(),
                silence_filter(sample_rate, None, Some(hold)),
            ]);
        }
    } else if at_start {
        let mut vf = format!("tpad=start_mode=clone:start_duration={hold:.3}");
        lead = tpad_length(hold, &meta);
        if !conform.is_empty() {
            let n = round_int(hold * rate).max(1);
            vf = format!("{conform},tpad=start_mode=clone:start={n}");
            lead = n as f64 / rate;
        }
        cmd.extend([
            "-i".into(),
            a.input.clone(),
            "-vf".into(),
            vf,
            "-map".into(),
            "0:v:0".into(),
        ]);
        if has_audio {
            cmd.extend([
                "-map".into(),
                "0:a:0?".into(),
                "-af".into(),
                silence_filter(sample_rate, Some(lead), None),
            ]);
        }
    } else {
        let n = round_int(hold * rate).max(1);
        actual_hold = n as f64 / rate;
        let vo = if conform.is_empty() { 0.0 } else { v0 };
        let head_v = av_trim(v0 - vo, Some(cut_at - vo), rate).0;
        let head_a = av_trim(v0, Some(cut_at), rate).1;
        let tail_v = av_trim(cut_at - vo, None, rate).0;
        let tail_a = av_trim(cut_at, None, rate).1;
        let half = 0.5 / rate;
        let hold_v = format!(
            "trim=start={:.6},trim=end_frame=1,tpad=stop_mode=clone:stop={},setpts=PTS-STARTPTS",
            cut_at - vo - half,
            n - 1
        );
        let grid_rate = delivered_rate(&meta).filter(|r| *r != 0.0).unwrap_or(rate);
        let grid = frame_durations(&meta, grid_rate);
        let q = grid_fraction(&grid, grid_rate);
        let vf = format!(
            "[0:v]{video}split=3[a][b][c];[a]{head_v}[head];[b]{hold_v}[hold];[c]{tail_v}[tail];\
             [head][hold][tail]concat=n=3:v=1:a=0,setpts=N*{}/({}*TB),{grid}[outv]",
            q.1, q.0
        );
        let vf = if span.is_some() {
            vf
        } else {
            cfr_at_input(&vf, &meta, None, "[0:v]", Some(v0))
        };
        if has_audio {
            let af = format!(
                "[0:a]{audio}asplit[aa][ab];[aa]{head_a}[ahead];[ab]{tail_a}[atail];\
                 [ahead]apad=pad_dur={actual_hold:.6}[afrozen];[afrozen][atail]concat=n=2:v=0:a=1[outa]"
            );
            cmd.extend([
                "-i".into(),
                a.input.clone(),
                "-filter_complex".into(),
                format!("{vf};{af}"),
                "-map".into(),
                "[outv]".into(),
                "-map".into(),
                "[outa]".into(),
            ]);
        } else {
            cmd.extend([
                "-i".into(),
                a.input.clone(),
                "-filter_complex".into(),
                vf,
                "-map".into(),
                "[outv]".into(),
            ]);
        }
    }
    cmd.extend(video_args(&meta, crf, &preset));
    cmd.extend(cfr_args(&meta, None));
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    let origin = span.map_or(0., |_| crate::decision::chapter_origin(&meta, rate));
    let dropped = if !holds_end {
        let moved = if at_start { lead } else { actual_hold };
        let mut cmd = with_mapped_chapters(
            cmd,
            &meta,
            |t| {
                let t = t - origin;
                if t >= cut_at - 1e-6 { t + moved } else { t }
            },
            None,
        );
        cmd.push(output.clone());
        run_ffmpeg(cmd, true);
        crate::probe::other_streams(&meta)
    } else {
        // Nothing before the hold moves, but the chapters of a file with an offset go with its sound.
        let cmd = match span {
            Some(_) if origin != 0. => with_mapped_chapters(cmd, &meta, |t| t - origin, None),
            _ => cmd,
        };
        run_keeping_subtitles(cmd, &output)
    };

    let result = probe(&output, Role::Output);
    let v = result_video(&output, &result);
    info(&format!(
        "wrote {output} ({}, {}, froze {}s at {}s, mode={mode})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        g(hold),
        g(at)
    ));
    emit(
        &output,
        vec![("dropped_non_av_streams".into(), json!(dropped))],
    );
}
