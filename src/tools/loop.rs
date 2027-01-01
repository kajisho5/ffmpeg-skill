//! loop: a port of ffmpeg-skill's loop.py. A clip repeated --times times or to --duration: the
//! repeats read through a concat list (both streams shifted by one constant, gaps in the sound
//! filled), a VFR source conformed, a sound that outlasts its picture bridged by the clip's own
//! rate; --crossfade makes one seamless repeat first (the tail faded over the head, picture and
//! sound, written lossless); --boomerang plays forward then backward through the loop filter. The
//! written file's first seam is measured (picture step against the typical step, sound level
//! step) and its length checked against the one asked.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{
    decode_gray_frames, decode_pcm_mono_at, input_length, own_length, refuse_still,
};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts};
use crate::decision::{
    HELD_FRAMES_WARN_BYTES, Rate, X264_PRESETS, aac_args, av_trim_fill, cfr_args, concat_list_line,
    default_output, fmt_secs, held_frames_bytes, length_output_t, stream_starts, time_arg, truthy,
    video_args, with_cfr,
};
use crate::emit::{emit, result_video};
use crate::probe::{Role, probe, size_said};
use crate::py::{g, py_str, repr, round_int};
use crate::round_to;
use crate::runner::{
    abspath, ffmpeg_base, make_temp_dir, refuse_output_is_input, remove_temp_dir, require_filter,
    require_tool, run_ffmpeg, run_quiet,
};
use crate::state::{die, die_hint, info, parse_py_float, st, warn};
use serde_json::{Value, json};

const TOOL: &str = "loop";
/// More repeats than anybody watches; each is a line of a list ffmpeg reads.
const MOST: f64 = 100_000.0;

fn too_often(repeats: f64) -> ! {
    die_hint(
        format!(
            "{} repeats are more than the {} one run makes",
            crate::py::g(repeats),
            crate::py::g(MOST)
        ),
        "loop the clip once to a longer one, then loop that",
    )
}
const LOOP_FILTER_MAX_FRAMES: i64 = 32767;
const MAX_PLAUSIBLE_FPS: f64 = 240.0;
const SEAM_W: usize = 64;
const SEAM_H: usize = 36;

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--times", "--count"],
            "times",
            Ty::Int,
            "repeat the whole clip this many times (2 = original + 1 repeat)",
            Val::None,
        ),
        opt(&["--duration"], "duration", Ty::Str, "", Val::None),
        opt(
            &["--boomerang"],
            "boomerang",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--crossfade"], "crossfade", Ty::Str, "", Val::None),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// _fraction(text): "n/d" or a number as a rate, None outside (0, 240].
fn fraction(text: &str) -> Option<f64> {
    let (num, den) = match text.split_once('/') {
        Some((n, d)) => (n, d),
        None => (text, ""),
    };
    let n = parse_py_float(num)?;
    let d = if den.is_empty() {
        1.0
    } else {
        parse_py_float(den)?
    };
    if d == 0.0 {
        return None;
    }
    let value = n / d;
    (0.0 < value && value <= MAX_PLAUSIBLE_FPS).then_some(value)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// _nominal_rate(v): the source's frame rate as an exact fraction's text.
fn nominal_rate(v: &Value) -> String {
    let (r, avg) = (text(&v["r_frame_rate"]), text(&v["avg_frame_rate"]));
    let (r_val, avg_val) = (fraction(&r), fraction(&avg));
    if let Some(rv) = r_val {
        match avg_val {
            None => return r,
            Some(av) if (rv - av).abs() <= 0.01 * av => return r,
            _ => {}
        }
    }
    if avg_val.is_some() {
        return avg;
    }
    let nb = v["nb_frames"].as_f64().unwrap_or(0.0);
    let dur = nz(&v["duration"]).unwrap_or(f64::INFINITY);
    let counted = nb / dur;
    if 0.0 < counted && counted <= MAX_PLAUSIBLE_FPS {
        g(counted)
    } else {
        "30".into()
    }
}

fn nz(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| *x != 0.0)
}

/// _frame_count(v, rate, src_dur)
fn frame_count(v: &Value, rate: f64, src_dur: f64) -> i64 {
    match nz(&v["nb_frames"]) {
        Some(n) => n as i64,
        None => round_int(nz(&v["duration"]).unwrap_or(src_dur) * rate),
    }
}

/// _conformed_frames(v, rate, src_dur): the frames after fps=RATE.
fn conformed_frames(v: &Value, rate: f64, src_dur: f64) -> i64 {
    round_int(own_length(v).unwrap_or(src_dur) * rate)
}

/// How many frames there are on the way there.
fn there(v: &Value, rate: f64, src_dur: f64) -> i64 {
    match truthy(&v["variable_frame_rate_suspected"]) {
        true => conformed_frames(v, rate, src_dur),
        false => frame_count(v, rate, src_dur),
    }
}

fn boomerang_graph(meta: &Value, src_dur: f64, times: Option<i128>) -> String {
    let v = &meta["video"];
    let uneven = truthy(&v["variable_frame_rate_suspected"]);
    // the frames the filter gets: an uneven clip is put on the nominal rate first
    let counted = match uneven {
        true => fraction(&nominal_rate(v)),
        false => nz(&v["fps"]),
    };
    let frames = there(v, counted.unwrap_or(30.0), src_dur);
    if frames < 3 {
        die(format!(
            "--boomerang needs a clip of at least 3 frames, got {frames}"
        ));
    }
    let cycle = 2 * frames - 2;
    if cycle > LOOP_FILTER_MAX_FRAMES {
        die(format!(
            "--boomerang cycle is {cycle} frames; ffmpeg's loop filter holds at most {LOOP_FILTER_MAX_FRAMES} -- cut the clip shorter first (ffmpeg-skill cut)"
        ));
    }
    let held = held_frames_bytes(v, frames as f64);
    if held > HELD_FRAMES_WARN_BYTES {
        warn(
            &format!(
                "--boomerang holds about {:.1} GiB of decoded frames in memory ({frames} frames of {}x{}) -- cut the clip shorter first (ffmpeg-skill cut) if RAM is tight",
                held as f64 / (1024f64 * 1024.0 * 1024.0),
                py_str(&v["width"]),
                py_str(&v["height"])
            ),
            "memory_heavy",
            vec![("bytes", json!(held as i64))],
        );
    }
    let repeats = match times {
        None => -1,
        Some(t) => t - 1,
    };
    let rate = nominal_rate(v);
    // on one rate before it is turned round, or every picture would be shown equally long
    let steady = match uneven {
        true => format!("fps={rate},"),
        false => String::new(),
    };
    format!(
        "[0:v]{steady}split[f][r];[f]setpts=PTS-STARTPTS[fw];\
         [r]trim=start_frame=1,reverse,trim=start_frame=1,setpts=PTS-STARTPTS[bw];\
         [fw][bw]concat=n=2:v=1:a=0,loop=loop={repeats}:size={LOOP_FILTER_MAX_FRAMES},\
         setpts=N/(({rate})*TB),fps={rate}[v]"
    )
}

/// concat_first_frame(listfile): where the first frame sits on the concat list's clock.
fn concat_first_frame(listfile: &str) -> f64 {
    let cmd: Vec<String> = [
        require_tool("ffprobe").as_str(),
        "-v",
        "error",
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
        listfile,
        "-select_streams",
        "v:0",
        "-read_intervals",
        "%+#1",
        "-show_entries",
        "stream=start_time:format=start_time:frame=best_effort_timestamp_time",
        "-of",
        "json",
    ]
    .map(String::from)
    .to_vec();
    let out = run_quiet(cmd);
    let Ok(doc) = serde_json::from_str::<Value>(&out.stdout) else {
        return 0.0;
    };
    let num = |v: &Value| -> Option<f64> {
        match v {
            Value::String(s) => parse_py_float(s),
            Value::Number(n) => n.as_f64(),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            _ => None,
        }
    };
    let s0 = &doc["streams"][0];
    if !s0.is_object() {
        return 0.0;
    }
    let start = if truthy(&s0["start_time"]) {
        &s0["start_time"]
    } else {
        &doc["frames"][0]["best_effort_timestamp_time"]
    };
    match (num(start), num(&doc["format"]["start_time"])) {
        (Some(a), Some(b)) => a - b,
        _ => 0.0,
    }
}

fn seamless_unit_cmd(
    meta: &Value,
    src: &str,
    unit: &str,
    rate: &str,
    frames: i64,
    fade_frames: i64,
    has_audio: bool,
) -> Vec<String> {
    let fps = fraction(rate).unwrap_or(30.0);
    let fade = fade_frames as f64 / fps;
    let cut = (frames - fade_frames) as f64 / fps;
    let length = frames as f64 / fps;
    let keep = frames - fade_frames;
    let mut graph = format!(
        "[0:v:0]setpts=PTS-STARTPTS,fps={rate},split[vt][vb];\
         [vt]trim=start_frame={keep}:end_frame={frames},setpts=PTS-STARTPTS,fps={rate}[t];\
         [vb]trim=end_frame={keep},setpts=PTS-STARTPTS,fps={rate}[b];\
         [t][b]xfade=transition=fade:duration={fade:.6}:offset=0[v]"
    );
    let mut maps: Vec<String> = vec!["-map".into(), "[v]".into()];
    if has_audio {
        let v0 = stream_starts(meta).0;
        graph.push_str(&format!(
            ";[0:a:0]atrim=start={v0:.6},asetpts=PTS-{v0:.6}/TB,aresample=async=1:first_pts=0,\
             apad,atrim=end={length:.6},asplit=3[at][ah][ab];\
             [at]atrim=start={cut:.6},asetpts=PTS-STARTPTS,afade=t=out:d={fade:.6}:curve=tri[ta];\
             [ah]atrim=end={fade:.6},asetpts=PTS-STARTPTS,afade=t=in:d={fade:.6}:curve=tri[ha];\
             [ta][ha]amix=inputs=2:normalize=0:duration=longest[xa];\
             [ab]atrim=start={fade:.6}:end={cut:.6},asetpts=PTS-STARTPTS[ba];\
             [xa][ba]concat=n=2:v=0:a=1[a]"
        ));
        maps.extend(["-map", "[a]", "-c:a", "flac"].map(String::from));
    } else {
        maps.push("-an".into());
    }
    let mut cmd = ffmpeg_base();
    cmd.extend([
        "-i".into(),
        src.to_string(),
        "-filter_complex".into(),
        graph,
    ]);
    cmd.extend(maps);
    cmd.extend(["-c:v", "ffv1", "-fps_mode", "passthrough"].map(String::from));
    cmd.push(unit.to_string());
    cmd
}

/// Read by the list of files, this one would play what it does not play by itself: the pictures before the
/// beginning that a cut without encoding leaves behind an edit list, or the time before a clock that does not
/// start at 0.
fn own_clock(meta: &Value, path: &str) -> bool {
    if crate::probe::played(meta) != meta["duration"].as_f64() {
        return true;
    }
    let first = crate::runner::ffprobe_quiet(&[
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-read_intervals",
        "%+#1",
        "-show_entries",
        "packet=flags",
        "-of",
        "csv=p=0",
        path,
    ]);
    first.is_some_and(|o| o.stdout.lines().next().is_some_and(|f| f.contains('D')))
}

/// The clip as it plays, for the list of files to read.
fn plain_unit_cmd(src: &str, unit: &str, has_audio: bool) -> Vec<String> {
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i", src, "-map", "0:v:0"].map(String::from));
    cmd.extend(["-c:v", "ffv1", "-fps_mode", "passthrough"].map(String::from));
    if has_audio {
        cmd.extend(["-map", "0:a:0", "-c:a", "flac"].map(String::from));
    }
    cmd.push(unit.into());
    cmd
}

fn mean_step(a: &[u8], b: &[u8]) -> f64 {
    let s: i64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| (*x as i64 - *y as i64).abs())
        .sum();
    s as f64 / a.len().max(1) as f64
}

fn rms_db(block: &[f64]) -> Option<f64> {
    if block.is_empty() {
        return None;
    }
    let mut sum = 0.0;
    for x in block {
        sum += x * x;
    }
    let rms = (sum / block.len() as f64).sqrt();
    Some(if rms > 1e-6 {
        20.0 * rms.log10()
    } else {
        -120.0
    })
}

fn measure_seam(output: &str, unit: f64, out_dur: f64, fps: f64, has_audio: bool) -> Value {
    let half = (unit / 2.0).min(0.5);
    let between = out_dur - unit > 1.5 / fps;
    let (frames, at, pair_ok) = if between {
        let frames = decode_gray_frames(output, fps, SEAM_W, SEAM_H, unit - half, Some(2.0 * half));
        let at = round_int(half * fps);
        let ok = 0 < at && (at as usize) < frames.len();
        (frames, at.max(0) as usize, ok)
    } else {
        let head = decode_gray_frames(output, fps, SEAM_W, SEAM_H, 0.0, Some(half));
        let tail = decode_gray_frames(output, fps, SEAM_W, SEAM_H, (out_dur - half).max(0.0), None);
        let ok = !tail.is_empty() && !head.is_empty();
        let at = tail.len();
        let mut frames = tail;
        frames.extend(head);
        (frames, at, ok)
    };
    let mut seam = json!({"at": if between { "between_repeats" } else { "end_to_start" },
                          "time": if between { json!(round_to(unit, 3)) } else { Value::Null }});
    if pair_ok {
        let mut steps: Vec<f64> = (1..frames.len())
            .filter(|i| *i != at)
            .map(|i| mean_step(&frames[i - 1], &frames[i]))
            .collect();
        seam["video_step"] = json!(round_to(mean_step(&frames[at - 1], &frames[at]), 2));
        steps.sort_by(|a, b| a.total_cmp(b));
        seam["video_typical_step"] = if steps.is_empty() {
            Value::Null
        } else {
            json!(round_to(steps[steps.len() / 2], 2))
        };
    } else {
        seam["video_step"] = Value::Null;
        seam["video_typical_step"] = Value::Null;
    }
    if has_audio {
        let (rate, win) = (48000i64, 0.02f64);
        let (before, after) = if between {
            let pcm = decode_pcm_mono_at(output, rate, Some(2.0 * win), unit - win);
            let k = ((rate as f64 * win) as usize).min(pcm.len());
            (pcm[..k].to_vec(), pcm[k..].to_vec())
        } else {
            let after = decode_pcm_mono_at(output, rate, Some(win), 0.0);
            let before = decode_pcm_mono_at(output, rate, None, (out_dur - win).max(0.0));
            (before, after)
        };
        seam["audio_level_step_db"] = match (rms_db(&after), rms_db(&before)) {
            (Some(a), Some(b)) => json!(round_to(a - b, 1)),
            _ => Value::Null,
        };
    }
    seam
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &[]);
    crate::args::one_of(TOOL, &opts, &a, &["times", "duration"], true);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let boomerang = a.flag("boomerang");
    let times = a.int("times");
    let input = a.input.clone();

    let meta = probe(&input, Role::Input);
    if !truthy(&meta["video"]) {
        die("input has no video stream");
    }
    refuse_still(
        &meta,
        &input,
        "a loop repeats a clip's length, and a still has none",
    );
    let src_dur = input_length(&meta, &input);
    if src_dur <= 0.0 {
        die("input has no measurable duration to loop");
    }
    let has_audio = truthy(&meta["audio"]) && !boomerang;
    let mut notes: Vec<String> = vec![];
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| default_output(&input, "loop"));
    refuse_output_is_input(
        &output,
        std::slice::from_ref(&input),
        "the result would replace the source",
    );

    let v = &meta["video"];
    let rate = nominal_rate(v);
    let fps = fraction(&rate).unwrap_or(30.0);
    let mut unit = src_dur;
    let mut fade_frames = 0i64;
    if let Some(cf) = a.str("crossfade") {
        if boomerang {
            die(
                "--crossfade and --boomerang cannot be combined: a boomerang's turnarounds already meet matching frames",
            );
        }
        let frames = conformed_frames(v, fps, src_dur);
        require_filter("xfade", "--crossfade");
        let fade = time_arg(&cf, "--crossfade", v["fps"].as_f64());
        let scaled = fade * fps;
        if !scaled.is_finite() {
            die(format!(
                "--crossfade must be a finite number of seconds, got {}",
                repr(&cf)
            ));
        }
        // round() is a Python int of any size: compared and divided as one before it is used
        let ff = scaled.round_ties_even();
        if ff < 1.0 {
            die(format!(
                "--crossfade {} is shorter than one frame ({:.3}s at {} fps)",
                repr(&cf),
                1.0 / fps,
                g(fps)
            ));
        }
        if 2.0 * ff > frames as f64 {
            die(format!(
                "--crossfade ({:.3}s) must be at most half the clip ({:.3}s): the fade lays the clip's end over its start, and the two must not overlap",
                ff / fps,
                frames as f64 / fps
            ));
        }
        fade_frames = ff as i64;
        unit = (frames - fade_frames) as f64 / fps;
    }

    let (target, stream_loop): (Option<f64>, i128) = match times {
        Some(t) => {
            let least = if boomerang || fade_frames != 0 { 1 } else { 2 };
            if t < least {
                die(if least == 1 {
                    format!("--times must be >= 1, got {t}")
                } else {
                    format!(
                        "--times must be >= 2 (1 is just the original clip; with --crossfade, 1 writes one seamless loop), got {t}"
                    )
                });
            }
            (None, t - 1)
        }
        None => {
            let d = a.str("duration").unwrap_or_default();
            let target = time_arg(&d, "--duration", v["fps"].as_f64());
            if target <= unit {
                die(format!(
                    "--duration ({}s) must be longer than one repeat ({unit:.3}s) -- use ffmpeg-skill cut to trim instead",
                    g(target)
                ));
            }
            let n = (target / unit).ceil() - 1.0;
            if n > MOST {
                too_often(n);
            }
            (Some(target), n as i128)
        }
    };
    if !boomerang && (stream_loop + 1) as f64 > MOST {
        too_often((stream_loop + 1) as f64);
    }

    let vfr = truthy(&v["variable_frame_rate_suspected"]);
    let conform_rate = Rate {
        value: fps,
        text: g(fps),
        exact: None,
    };
    let conform = (fade_frames != 0 && vfr).then_some(&conform_rate);
    let forced_rate = cfr_args(&meta, conform);
    let mut workdir = None;
    let mut cmd;
    if boomerang {
        cmd = ffmpeg_base();
        cmd.extend([
            "-i".into(),
            input.clone(),
            "-filter_complex".into(),
            boomerang_graph(&meta, src_dur, times),
            "-map".into(),
            "[v]".into(),
        ]);
        if truthy(&meta["audio"]) {
            notes.push(
                "audio dropped: a boomerang plays half its sound backwards -- add a bed with ffmpeg-skill audio"
                    .into(),
            );
        }
    } else {
        let dir = make_temp_dir("ffskill_loop_");
        let listfile = crate::os::path_join(&dir, "loop.txt");
        let mut repeat = abspath(&input);
        if fade_frames != 0 {
            repeat = crate::os::path_join(&dir, "unit.mkv");
            run_ffmpeg(
                seamless_unit_cmd(
                    &meta,
                    &input,
                    &repeat,
                    &rate,
                    conformed_frames(v, fps, src_dur),
                    fade_frames,
                    has_audio,
                ),
                true,
            );
        } else if own_clock(&meta, &input) {
            repeat = crate::os::path_join(&dir, "unit.mkv");
            run_ffmpeg(plain_unit_cmd(&input, &repeat, has_audio), true);
        }
        let line = concat_list_line(&repeat) + "\n";
        crate::runner::write_own(&listfile, &line.repeat((stream_loop + 1) as usize));
        let (vtrim, atrim) = av_trim_fill(concat_first_frame(&listfile), None, 0.0);
        let mut vtrim = with_cfr(&vtrim, &meta, conform);
        cmd = ffmpeg_base();
        cmd.extend(["-f", "concat", "-safe", "0", "-i", &listfile].map(String::from));
        let v_end = stream_starts(&meta).0 + v["duration"].as_f64().unwrap_or(0.0);
        if has_audio && forced_rate.is_empty() && fade_frames == 0 && src_dur - v_end > 0.5 / fps {
            vtrim.push_str(&format!(",fps={rate}"));
        }
        if has_audio {
            cmd.extend([
                "-filter_complex".into(),
                format!("[0:v:0]{vtrim}[v];[0:a:0]{atrim}[a]"),
                "-map".into(),
                "[v]".into(),
                "-map".into(),
                "[a]".into(),
            ]);
        } else {
            cmd.extend(["-map".into(), "0:v:0".into(), "-vf".into(), vtrim]);
        }
        workdir = Some(dir);
    }
    if let Some(t) = target {
        let sr = if has_audio {
            meta["audio"]["sample_rate"].as_i64()
        } else {
            None
        };
        cmd.extend(["-t".into(), length_output_t(t, sr, true)]);
    }
    cmd.extend(video_args(&meta, crf, &preset));
    if boomerang {
        cmd.extend(["-fps_mode".into(), "passthrough".into()]);
    } else {
        cmd.extend(forced_rate.clone());
    }
    if has_audio {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    cmd.push(output.clone());
    run_ffmpeg(cmd, true);
    if let Some(d) = workdir {
        remove_temp_dir(&d);
    }

    let mut extra: Vec<(String, Value)> = vec![("boomerang".into(), json!(boomerang))];
    if fade_frames != 0 {
        extra.push((
            "crossfade".into(),
            json!(round_to(fade_frames as f64 / fps, 6)),
        ));
    }
    let requested = match target {
        Some(t) => t,
        None => {
            let t = times.unwrap_or(0) as f64;
            if boomerang {
                t * (2 * there(v, fps, src_dur) - 2) as f64 / fps
            } else {
                t * unit
            }
        }
    };
    if st().dry_run {
        let mut all = vec![(
            "expected_duration".to_string(),
            json!(round_to(requested, 3)),
        )];
        all.extend(extra);
        if !notes.is_empty() {
            all.push(("notes".into(), json!(notes)));
        }
        emit(&output, all);
        return;
    }
    let result = probe(&output, Role::Output);
    let rv = result_video(&output, &result);
    let out_dur = result["duration"].as_f64().unwrap_or(0.0);
    let tolerance = 1.5 / fps;
    let verification = json!([{"step": "duration", "requested": round_to(requested, 3),
        "measured": round_to(out_dur, 3), "tolerance": round_to(tolerance, 3),
        "ok": (out_dur - requested).abs() <= tolerance}]);
    if !boomerang {
        extra.push((
            "seam".into(),
            measure_seam(&output, unit, out_dur, fps, has_audio),
        ));
    }
    info(&format!(
        "wrote {output} ({}, {}, source {src_dur:.3}s {})",
        fmt_secs(result["duration"].as_f64()),
        size_said(rv),
        if boomerang { "boomeranged" } else { "looped" }
    ));
    for n in &notes {
        info(n);
    }
    let mut all = vec![
        (
            "expected_duration".to_string(),
            json!(round_to(requested, 3)),
        ),
        ("verification".into(), verification),
        (
            "expect_streams".into(),
            json!({"video": 1, "audio": i64::from(has_audio)}),
        ),
    ];
    all.extend(extra);
    if !notes.is_empty() {
        all.push(("notes".into(), json!(notes)));
    }
    emit(&output, all);
}
