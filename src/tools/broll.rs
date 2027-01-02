//! broll: a port of ffmpeg-skill's broll.py. Cutaways to clip B over the A-roll, whose timeline
//! and length are kept: each window is whole frames of the A-roll (B cut from its first frame at
//! or after --from, scaled and padded to A's displayed frame, its matrix and range met with A's),
//! laid over A by a windowed overlay position; a still B-roll looped for its window. The sound is
//! A's copied (--audio a), or A's with each window muted to the sample and B's laid in (b), or
//! both mixed (mix), ended with the A-roll to the sample.
//! tests/compare.py runs both on the same inputs and compares the results.

use crate::analysis::{
    display_size, input_length, is_still_input, square_pixels, square_pixels_note,
};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts};
use crate::color::{
    as_limited, drawn_chain_full, draws_chroma, mix_color_chains_line, validate_color,
};
use crate::decision::{
    PAD_SOUND_FROM_ZERO, X264_PRESETS, aac_args, av_trim, cfr_args, cfr_at_input, conform_output_t,
    conform_to_length, default_output, fmt_secs, frame_durations, frame_rate, frame_window,
    grid_at_or_after, on_frame, overlay_format, silence_filter, stream_starts, time_arg_in, truthy,
    video_args_mixed, window_expr, windowed_overlay_x,
};
use crate::emit::emit;
use crate::probe::{Role, probe};
use crate::py::{g, py_str, round_int};
use crate::runner::{ffmpeg_base, run_ffmpeg, still_loop_args};
use crate::state::{DieOpts, die, die_with, info, note, record_fallback, st};
use serde_json::{Value, json};

const TOOL: &str = "broll";
const MIX_RATE: i64 = 48000;

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--insert", "--broll"],
            "insert",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(&["--at", "--start"], "at", Ty::Append, "", Val::None),
        opt(&["--duration"], "duration", Ty::Append, "", Val::None),
        opt(&["--end"], "end", Ty::Append, "", Val::None),
        opt(&["--from"], "from_", Ty::Append, "", Val::None),
        choice(&["--audio"], "audio", &["a", "b", "mix"], "a"),
        opt(
            &["--pad-color"],
            "pad_color",
            Ty::Str,
            "",
            Val::Str("black".into()),
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

struct Cut {
    path: String,
    at: f64,
    length: f64,
    from: f64,
    has_audio: bool,
    meta: Value,
    first: f64,
    rate: f64,
    on: Option<f64>,
    span: Option<f64>,
    s0: i64,
    sn: i64,
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &["insert", "at"]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let audio = a.str("audio").unwrap();
    let pad_color = a.str("pad_color").unwrap_or("black".into());
    validate_color(&pad_color, "--pad-color");
    let inserts = a.list("insert");
    let ats = a.list("at");
    let durations = a.list("duration");
    let ends = a.list("end");
    let froms = a.list("from_");
    let input = a.input.clone();
    let output_arg = a.str("output").filter(|o| !o.is_empty());

    let n = inserts.len();
    if ats.len() != n {
        die(format!(
            "{n} --insert but {} --at: give one --at per --insert",
            ats.len()
        ));
    }
    for (name, values) in [
        ("--duration", &durations),
        ("--end", &ends),
        ("--from", &froms),
    ] {
        if !values.is_empty() && values.len() != 1 && values.len() != n {
            die(format!(
                "{name} given {} times for {n} cutaways: give it once per --insert, or once for all, or not at all",
                values.len()
            ));
        }
    }
    if !durations.is_empty() && !ends.is_empty() {
        die("--duration and --end exclude each other");
    }

    let meta_a = probe(&input, Role::Input);
    if !truthy(&meta_a["video"]) {
        die("A-roll has no video stream");
    }
    // -t 0.000 wrote no stream
    crate::analysis::refuse_still(
        &meta_a,
        &input,
        "the output is as long as the A-roll, and a still has no length",
    );
    let dur_a = input_length(&meta_a, &input);
    let (mut w, mut h) = display_size(&meta_a["video"]);
    let mut a_chain = square_pixels(&meta_a["video"]);
    if !a_chain.is_empty()
        && let Some(n) = square_pixels_note(&meta_a["video"], "the A-roll")
    {
        note(n);
    }
    if (w % 2 != 0 || h % 2 != 0) && w != 0 && h != 0 {
        let (ew, eh) = ((w - w % 2).max(2), (h - h % 2).max(2));
        record_fallback(
            &format!("the A-roll is {w}x{h}, which 4:2:0 cannot hold: scaled to {ew}x{eh}"),
            "odd_dimensions_scaled_even",
            vec![
                (
                    "output",
                    json!(
                        output_arg
                            .clone()
                            .unwrap_or_else(|| default_output(&input, "broll"))
                    ),
                ),
                ("scale", json!(format!("scale={ew}:{eh}"))),
            ],
        );
        a_chain = if a_chain.is_empty() {
            format!("scale={ew}:{eh},setsar=1")
        } else {
            format!("{a_chain},scale={ew}:{eh},setsar=1")
        };
        (w, h) = (ew, eh);
    }
    let fps = meta_a["video"]["fps"]
        .as_f64()
        .filter(|f| *f != 0.0)
        .unwrap_or(30.0);
    let grid = frame_window(Some(0.0), None, &meta_a, false).is_some();
    let (rate_a, v0a) = (frame_rate(&meta_a), stream_starts(&meta_a).0);
    let mut fps_filter = frame_durations(&meta_a, rate_a);
    if fps_filter.ends_with("/1") {
        fps_filter.truncate(fps_filter.len() - 2);
    }
    let has_audio_a = truthy(&meta_a["audio"]);

    let per = |values: &[String], i: usize, default: &str| -> String {
        if values.is_empty() {
            default.to_string()
        } else if values.len() == n {
            values[i].clone()
        } else {
            values[0].clone()
        }
    };

    let mut cuts: Vec<Cut> = vec![];
    for (i, path) in inserts.iter().enumerate() {
        let meta_b = probe(path, Role::Input);
        if !truthy(&meta_b["video"]) {
            die(format!("{path} has no video stream"));
        }
        let at = time_arg_in(&ats[i], "--at", Some(fps), Some(&meta_a));
        let start_b = time_arg_in(&per(&froms, i, "0"), "--from", Some(fps), Some(&meta_b));
        let length = if !ends.is_empty() {
            let end = time_arg_in(&per(&ends, i, "0"), "--end", Some(fps), Some(&meta_a));
            end - at
        } else {
            time_arg_in(
                &per(&durations, i, "4"),
                "--duration",
                Some(fps),
                Some(&meta_a),
            )
        };
        if length <= 0.0 {
            die(format!(
                "cutaway {}: length must be > 0 (at {}s, got {}s)",
                i + 1,
                g(at),
                g(length)
            ));
        }
        if dur_a != 0.0 && at >= dur_a {
            die(format!(
                "cutaway {}: --at {}s is past the end of the A-roll ({dur_a:.3}s)",
                i + 1,
                g(at)
            ));
        }
        if dur_a != 0.0 && at + length > dur_a + 0.01 {
            die(format!(
                "cutaway {}: {}s + {}s runs past the end of the A-roll ({dur_a:.3}s)",
                i + 1,
                g(at),
                g(length)
            ));
        }
        let dur_b = if is_still_input(&meta_b) {
            None
        } else {
            Some(input_length(&meta_b, path))
        };
        if let Some(db) = dur_b.filter(|d| *d != 0.0)
            && start_b + length > db + 0.01
            && !st().dry_run
        {
            die(format!(
                "cutaway {}: {path} has only {:.3}s from {}s, {}s asked for",
                i + 1,
                db - start_b,
                g(start_b),
                g(length)
            ));
        }
        let (v0b, rate_b) = (stream_starts(&meta_b).0, frame_rate(&meta_b));
        let first = v0b.max(grid_at_or_after(start_b, v0b, rate_b));
        let (mut on, mut span) = (None, None);
        if grid {
            let o = grid_at_or_after(on_frame(at, v0a, rate_a), v0a, rate_a);
            let sp = grid_at_or_after(on_frame(at + length, v0a, rate_a), v0a, rate_a) - o;
            if round_int(sp * rate_a) < 1 {
                die(format!(
                    "cutaway {}: no frame of the A-roll starts between {}s and {}s (its frames are {:.4}s apart): nothing would be shown",
                    i + 1,
                    g(at),
                    g(at + length),
                    1.0 / rate_a
                ));
            }
            on = Some(o);
            span = Some(sp);
        }
        cuts.push(Cut {
            path: path.clone(),
            at,
            length,
            from: start_b,
            has_audio: truthy(&meta_b["audio"]),
            meta: meta_b,
            first,
            rate: rate_b,
            on,
            span,
            s0: 0,
            sn: 0,
        });
    }
    let mut order: Vec<usize> = (0..cuts.len()).collect();
    order.sort_by(|x, y| cuts[*x].at.total_cmp(&cuts[*y].at));
    for pair in order.windows(2) {
        let (prev, k) = (pair[0], pair[1]);
        let end_prev = cuts[prev].at + cuts[prev].length;
        if cuts[k].at < end_prev {
            die(format!(
                "cutaway {} at {}s overlaps cutaway {} ({}s to {}s)",
                k + 1,
                g(cuts[k].at),
                prev + 1,
                g(cuts[prev].at),
                g(end_prev)
            ));
        }
    }
    if audio != "a" && !cuts.iter().all(|c| c.has_audio) {
        die("--audio b/mix needs audio on every B-roll clip");
    }

    let output = output_arg.unwrap_or_else(|| default_output(&input, "broll"));
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), input.clone()]);
    for c in &cuts {
        if is_still_input(&c.meta) {
            let frame_b = if c.rate != 0.0 { 1.0 / c.rate } else { 0.04 };
            cmd.extend(still_loop_args(
                &c.path,
                c.from.max(c.first) + c.length.max(c.span.unwrap_or(0.0)) + 2.0 * frame_b,
            ));
        }
        cmd.extend(["-i".into(), c.path.clone()]);
    }

    let mut parts: Vec<String> = vec![];
    let mut cur = "[0:v]".to_string();
    let mut metas = vec![meta_a.clone()];
    metas.extend(cuts.iter().map(|c| c.meta.clone()));
    let convert = mix_color_chains_line(
        &metas,
        &meta_a,
        draws_chroma(&[pad_color.as_str()], &meta_a),
    );
    if !convert[0].is_empty() || !a_chain.is_empty() {
        parts.push(format!(
            "[0:v]{}{}[a709]",
            convert[0],
            if a_chain.is_empty() { "null" } else { &a_chain }
        ));
        cur = "[a709]".into();
    }
    let pad = format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=");
    let pix = if truthy(&meta_a["video"]["bt2020_or_hdr"]) {
        "yuv420p10le"
    } else {
        "yuv420p"
    };
    for (i, c) in cuts.iter().enumerate() {
        let geo = format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease,{}",
            drawn_chain_full(
                &format!("{pad}{pad_color}"),
                &as_limited(&c.meta),
                &[pad_color.as_str()],
                &format!("{pad}black"),
                &meta_a,
                &format!("pad{i}"),
                true,
            )
        );
        let sq = square_pixels(&c.meta["video"]);
        let b_sq = if sq.is_empty() {
            String::new()
        } else {
            format!("{sq},")
        };
        let window = match (c.on, c.span) {
            (Some(on), Some(span)) => {
                let half_b = if c.rate != 0.0 { 0.5 / c.rate } else { 0.0 };
                parts.push(format!(
                    "[{}:v]trim=start={:.6}:end={:.6},setpts=PTS-STARTPTS+{:.6}/TB,{}{b_sq}{geo},setsar=1,{fps_filter},format={pix}[b{i}]",
                    i + 1,
                    (c.first - half_b).max(0.0),
                    (c.first + span).max(c.first + 2.0 * half_b) - half_b,
                    (on * rate_a + 1e-6).floor() / rate_a,
                    convert[i + 1]
                ));
                window_expr(Some(on), Some(on + span), &meta_a, true)
            }
            _ => {
                parts.push(format!(
                    "[{}:v]trim=start={:.3}:duration={:.3},setpts=PTS-STARTPTS+{:.3}/TB,{}{b_sq}{geo},setsar=1,fps={},format={pix}[b{i}]",
                    i + 1,
                    c.from,
                    c.length,
                    c.at,
                    convert[i + 1],
                    g(fps)
                ));
                window_expr(Some(c.at), Some(c.at + c.length), &Value::Null, false)
            }
        };
        parts.push(format!(
            "{cur}[b{i}]overlay={}:0{}:eof_action=repeat[v{i}]",
            windowed_overlay_x("0", &window),
            overlay_format(&meta_a)
        ));
        cur = format!("[v{i}]");
    }
    let vout = cur;

    let mut aout: Option<String> = None;
    if has_audio_a || audio != "a" {
        if audio == "a" {
            aout = has_audio_a.then(|| "0:a:0".to_string());
        } else {
            let mut layers: Vec<String> = vec![];
            for c in cuts.iter_mut() {
                c.s0 = round_int(c.on.unwrap_or(c.at) * MIX_RATE as f64);
                let len = match (c.on, c.span) {
                    (Some(_), Some(span)) => span,
                    _ => c.length,
                };
                c.sn = round_int(len * MIX_RATE as f64);
            }
            let aa = &meta_a["audio"];
            let mut layout = "stereo".to_string();
            if has_audio_a && aa["channels"].as_i64().unwrap_or(0) > 2 {
                layout = match aa["channel_layout"].as_str() {
                    Some(l) if !l.is_empty() && l != "unknown" => l.to_string(),
                    _ => format!("{}c", py_str(&aa["channels"])),
                };
            }
            let m = MIX_RATE as f64;
            if has_audio_a {
                let gate = if audio == "b" {
                    let terms: Vec<String> = cuts
                        .iter()
                        .map(|c| {
                            format!(
                                "between(t,{:.9},{:.9})",
                                (c.s0 as f64 - 0.5) / m,
                                ((c.s0 + c.sn) as f64 - 0.5) / m
                            )
                        })
                        .collect();
                    format!(",aeval='val(ch)*not({})':c=same", terms.join("+"))
                } else {
                    String::new()
                };
                // amix begins with its first input: what is laid over it is timed from 0, so it has to begin there
                let from_zero = if stream_starts(&meta_a).1 > 0.001 {
                    format!(",{PAD_SOUND_FROM_ZERO}")
                } else {
                    String::new()
                };
                parts.push(format!(
                    "[0:a:0]aformat=sample_rates=48000:channel_layouts={layout}{from_zero}{gate}[a0]"
                ));
                layers.push("[a0]".into());
            }
            for (i, c) in cuts.iter().enumerate() {
                let length = match (c.on, c.span) {
                    (Some(_), Some(span)) => span,
                    _ => c.length,
                };
                let lead = c.s0 as f64 / m;
                let mut delay = silence_filter(Some(MIX_RATE), Some(lead), None);
                // `adelay=MS|MS` names two channels: in a surround mix every other one, the centre a
                // voice goes to among them, would be heard at the start of the film
                if !delay.contains("S:") && layout == "stereo" {
                    let ms = round_int(lead * 1000.0);
                    delay = format!("adelay={ms}|{ms}");
                }
                let exact = if audio == "b" {
                    format!("apad=whole_len={},atrim=end_sample={},", c.sn, c.sn)
                } else {
                    String::new()
                };
                parts.push(format!(
                    "[{}:a:0]{},aformat=sample_rates=48000:channel_layouts={layout},{exact}{delay}[ab{i}]",
                    i + 1,
                    av_trim(c.first, Some(c.first + length), 0.0).1
                ));
                layers.push(format!("[ab{i}]"));
            }
            let tail = if dur_a > 0.0 {
                conform_to_length(dur_a, MIX_RATE)
            } else {
                format!("atrim=duration={dur_a:.3}")
            };
            parts.push(format!(
                "{}amix=inputs={}:normalize=0:dropout_transition=0,{tail}[aout]",
                layers.join(""),
                layers.len()
            ));
            aout = Some("[aout]".into());
        }
    }

    let graph = cfr_at_input(&parts.join(";"), &meta_a, None, "[0:v]", None);
    cmd.extend(["-filter_complex".into(), graph, "-map".into(), vout]);
    if let Some(ao) = &aout {
        cmd.extend(["-map".into(), ao.clone()]);
    }
    cmd.extend(video_args_mixed(&meta_a, crf, &preset));
    cmd.extend(cfr_args(&meta_a, None));
    match aout.as_deref() {
        Some("0:a:0") => cmd.extend(["-c:a".into(), "copy".into()]),
        Some(_) => cmd.extend(aac_args()),
        None => cmd.push("-an".into()),
    }
    let t = if aout.as_deref() == Some("[aout]") && dur_a > 0.0 {
        conform_output_t(dur_a, MIX_RATE)
    } else {
        format!("{dur_a:.3}")
    };
    cmd.extend(["-t".into(), t, output.clone()]);
    run_ffmpeg(cmd, true);

    let result = probe(&output, Role::Output);
    let got = result["duration"].as_f64();
    if !st().dry_run && dur_a != 0.0 && (got.unwrap_or(0.0) - dur_a).abs() > 0.1f64.max(1.5 / fps) {
        die_with(
            "output",
            format!(
                "output is {} but the A-roll is {dur_a:.3}s -- a cutaway must not change the length",
                fmt_secs(got)
            ),
            DieOpts::default(),
        );
    }
    let shown = got.unwrap_or(0.0);
    info(&format!(
        "wrote {output} ({shown:.3}s, {} cutaway(s), audio={audio})",
        cuts.len()
    ));
    let list: Vec<Value> = cuts
        .iter()
        .map(|c| json!({"insert": c.path, "at": c.at, "end": c.at + c.length, "from": c.from}))
        .collect();
    emit(
        &output,
        vec![
            ("cutaways".into(), Value::Array(list)),
            ("audio".into(), json!(audio)),
            (
                "dropped_non_av_streams".into(),
                json!(crate::probe::other_streams(&meta_a)),
            ),
        ],
    );
}
