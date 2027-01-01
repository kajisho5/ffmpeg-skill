//! loudness: a port of ffmpeg-skill's loudness.py. Two-pass EBU R128 normalisation: pass 1
//! measures the first audio track with loudnorm (under --dry-run too), pass 2 applies it in linear
//! mode where loudnorm can (restamped in dynamic mode), trimmed back to the input's sound length,
//! a late sound padded from 0 in a sound-only output, the picture copied beside it; the output is
//! measured after and re-encoded at a higher AAC rate, then a lower ceiling, while the encoder's
//! overshoot passes the true-peak ceiling. --measure-only answers the measurement, --versions
//! writes one file per target.
//! tests/compare.py runs both on the same inputs and compares the results.
//!
//! With --measure-only, --bands gives the level per band and --stereo-width how wide it is (bands.rs).

use crate::analysis::{dry_run_input_pending, loudnorm_pass, own_length, py_strip, sound_clock};
use crate::args::{Opt, Ty, Val, apply_common, common_plain, opt, parse_opts};
use crate::decision::{
    KEEP_TOP_BAND, LOSSLESS_AUDIO_EXT, PAD_SOUND_FROM_ZERO, audio_codec_for, audio_codec_of,
    default_output, late_sound_lead, time_arg, truthy,
};
use crate::emit::{emit, emit_none_with};
use crate::probe::{Role, probe};
use crate::py::{g, py_float, py_str, repr};
use crate::round_to;
use crate::runner::{
    classify_ffmpeg_failure, ext_of, ffmpeg_base, probed_maps, refuse_unwritten_output, run_ffmpeg,
    run_keeping_subtitles,
};
use crate::state::{DieOpts, die, die_hint, die_with, info, note, parse_py_float, refuse, st};
use serde_json::{Map, Value, json};

const TOOL: &str = "loudness";
const TP_TOLERANCE_DB: f64 = 0.1;
const AUDIO_LENGTH_TOLERANCE: f64 = 0.03;
const LUFS_TOLERANCE: f64 = 1.0;
/// loudnorm takes no true peak below this.
const LOWEST_CEILING: f64 = -9.0;
const STAT_KEYS: [&str; 5] = [
    "input_i",
    "input_tp",
    "input_lra",
    "input_thresh",
    "target_offset",
];
const VERSION_TARGETS: [(&str, f64, f64); 3] = [
    ("streaming", -14.0, -1.0),
    ("ebu-r128", -23.0, -1.0),
    ("broadcast-jp", -24.0, -1.0),
];

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["-I", "--lufs", "--target"],
            "lufs",
            Ty::Float,
            "integrated loudness target in LUFS (default -14)",
            Val::Float(-14.0),
        ),
        opt(
            &["--tp", "--true-peak"],
            "tp",
            Ty::Float,
            "true peak ceiling in dBTP (default -1)",
            Val::Float(-1.0),
        ),
        opt(
            &["--lra"],
            "lra",
            Ty::Float,
            "loudness range target in LU (default 11)",
            Val::Float(11.0),
        ),
        opt(
            &["--measure-only"],
            "measure_only",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        Opt {
            choices: Some(vec!["octave", "third_octave"]),
            ..opt(&["--bands"], "bands", Ty::Str, "", Val::None)
        },
        opt(
            &["--stereo-width"],
            "stereo_width",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--per-channel"],
            "per_channel",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--start"], "start", Ty::Str, "", Val::None),
        opt(&["--end"], "end", Ty::Str, "", Val::None),
        opt(
            &["--audio-bitrate"],
            "audio_bitrate",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(&["--versions"], "versions", Ty::Str, "", Val::None),
        opt(
            &["--sample-rate"],
            "sample_rate",
            Ty::Int,
            "output sample rate (default: 48000; loudnorm upsamples internally to 192k)",
            Val::None,
        ),
    ];
    o.extend(common_plain());
    o
}

struct Args {
    input: String,
    lra: f64,
    sample_rate: Option<i128>,
    audio_bitrate: Option<String>,
}

fn parse_versions(text: &str) -> Vec<(String, f64, f64)> {
    let mut out: Vec<(String, f64, f64)> = vec![];
    for item in text.split(',').map(py_strip) {
        if item.is_empty() {
            continue;
        }
        let (label, lufs, tp) = if let Some((n, l, t)) =
            VERSION_TARGETS.iter().find(|(n, _, _)| *n == item)
        {
            (n.to_string(), *l, *t)
        } else {
            let parts: Vec<&str> = item.split('/').collect();
            let parsed = if parts.len() == 2 {
                parse_py_float(parts[0]).zip(parse_py_float(parts[1]))
            } else {
                None
            };
            let Some((lufs, tp)) = parsed else {
                die(format!(
                    "--versions item {} is neither a named target (streaming, ebu-r128, broadcast-jp) nor LUFS/TP such as -16/-1.5",
                    repr(item)
                ))
            };
            if !((-70.0..=-5.0).contains(&lufs) && (-9.0..=0.0).contains(&tp)) {
                die(format!(
                    "--versions item {}: LUFS must be -70..-5 and TP -9..0 (loudnorm's ranges)",
                    repr(item)
                ));
            }
            let label = format!("{}lufs{}tp", g(lufs), g(tp))
                .replace('-', "m")
                .replace('.', "_");
            (label, lufs, tp)
        };
        if out.iter().any(|(l, _, _)| *l == label) {
            die(format!("--versions names {} twice", repr(&label)));
        }
        out.push((label, lufs, tp));
    }
    if out.is_empty() {
        die("--versions is empty");
    }
    out
}

fn audio_length(meta: &Value) -> Option<f64> {
    own_length(&meta["audio"])
}

fn bad_stat(v: &Value) -> bool {
    v.is_null() || ["-inf", "inf", "nan"].contains(&v.as_str().unwrap_or(""))
}

/// float(x) of a loudnorm value (a string, as it prints them).
fn fl(v: &Value) -> f64 {
    match v {
        Value::String(s) => parse_py_float(s).unwrap_or(f64::NAN),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

fn get<'a>(m: &'a Map<String, Value>, k: &str) -> &'a Value {
    m.get(k).unwrap_or(&Value::Null)
}

/// measure(path, I, tp, lra): pass 1, with its silent and too-short answers.
pub fn measure(path: &str, i: f64, tp: f64, lra: f64) -> Map<String, Value> {
    if dry_run_input_pending(path) {
        return json!({"input_i": "-20.0", "input_tp": "-3.0", "input_lra": "8.0", "input_thresh": "-30.0",
                      "target_offset": "0.0", "silent": false, "placeholder": true})
        .as_object()
        .unwrap()
        .clone();
    }
    let (out, found) = loudnorm_pass(path, i, tp, lra);
    let Some(Value::Object(mut data)) = found.filter(|_| out.code == 0) else {
        let t: Vec<char> = py_strip(&out.stderr).chars().collect();
        let tail: String = t[t.len().saturating_sub(1500)..].iter().collect();
        let cls = classify_ffmpeg_failure(&out.stderr);
        die_with(
            "ffmpeg",
            format!("loudness measurement failed:\n{tail}"),
            DieOpts {
                hint: cls.as_ref().map(|c| c.1.clone()),
                reason: cls.as_ref().map(|c| c.0.clone()),
                details: cls.map(|c| c.2),
                ..Default::default()
            },
        )
    };
    data.insert("too_short".into(), json!(false));
    for k in STAT_KEYS {
        if bad_stat(get(&data, k)) {
            let too_short = !bad_stat(get(&data, "input_tp"))
                && audio_length(&probe(path, Role::Input)).is_some_and(|l| 0.0 < l && l < 0.4);
            data.insert("too_short".into(), json!(too_short));
            data.insert("silent".into(), json!(!too_short));
            return data;
        }
    }
    data.insert("silent".into(), json!(false));
    data
}

/// loudnorm_mode(stats, lufs, tp, lra): the mode loudnorm runs pass 2 in, by its own rule.
fn loudnorm_mode(stats: &Map<String, Value>, lufs: f64, tp: f64, lra: f64) -> &'static str {
    let mut vals = vec![];
    for k in ["input_i", "input_tp", "input_lra", "input_thresh"] {
        let v = match stats.get(k) {
            Some(Value::String(s)) => parse_py_float(s),
            Some(Value::Number(n)) => n.as_f64(),
            Some(Value::Bool(b)) => Some(f64::from(u8::from(*b))),
            _ => None,
        };
        match v {
            Some(v) => vals.push(v),
            None => return "dynamic",
        }
    }
    let (mi, mtp, mlra, mth) = (vals[0], vals[1], vals[2], vals[3]);
    if mtp == 99.0 || mth == -70.0 || mlra == 0.0 || mi == 0.0 {
        return "dynamic";
    }
    if mtp + (lufs - mi) <= tp && mlra <= lra {
        "linear"
    } else {
        "dynamic"
    }
}

fn kbps(value: &str) -> i64 {
    let low = value.to_lowercase();
    let v = low.trim_end_matches('k');
    match parse_py_float(v) {
        Some(f) if f.is_finite() => {
            if low.ends_with('k') {
                f.trunc() as i64
            } else {
                (f.trunc() as i64).div_euclid(1000)
            }
        }
        _ => 0,
    }
}

/// What was measured, in numbers: null where there is none, for a silent track, one shorter than a
/// loudness block, and an input a dry run did not find.
fn numbers(stats: &Map<String, Value>) -> Map<String, Value> {
    let known = !truthy(get(stats, "placeholder")) && !silent(stats);
    let short = truthy(get(stats, "too_short"));
    let number = |k: &str| {
        let v = fl(get(stats, k));
        (known && v.is_finite() && !(short && k != "input_tp")).then_some(v)
    };
    let mut m = Map::new();
    m.insert("lufs".into(), json!(number("input_i")));
    m.insert("tp".into(), json!(number("input_tp")));
    m.insert("lra".into(), json!(number("input_lra")));
    m.insert("silent".into(), json!(silent(stats)));
    if short {
        m.insert("too_short".into(), json!(true));
    }
    m
}

fn silent(a: &Map<String, Value>) -> bool {
    truthy(get(a, "silent"))
}

/// Whether the format can hold sound at this rate: Opus and MP3 know only some, the others take any.
fn writes(ext: &str, rate: i64) -> bool {
    let codec = audio_codec_of(ext).unwrap_or_default();
    let is = |name: &str| codec.iter().any(|c| c == name);
    !(is("libopus") && ![8000, 12000, 16000, 24000, 48000].contains(&rate)
        || is("libmp3lame") && rate > 48000)
}

/// _normalize(): one normalised file at `lufs` / `tp_max`, measured after; emit()'s keys for it.
fn normalize(
    args: &Args,
    meta: &Value,
    stats: &Map<String, Value>,
    lufs: f64,
    tp_max: f64,
    output: &str,
) -> Vec<(String, Value)> {
    let ext = ext_of(output).to_lowercase();
    let bitrate_pinned = args.audio_bitrate.is_some();
    let codec = audio_codec_of(&ext).unwrap_or_default();
    let asked = args.sample_rate.map(|s| s as i64).filter(|s| *s != 0);
    let sr: i64 = asked
        .or_else(|| {
            let own = meta["audio"]["sample_rate"].as_i64();
            own.filter(|s| *s != 0 && writes(&ext, *s))
        })
        .unwrap_or(48000);
    let aac_ext = codec.iter().any(|c| c == "aac");
    let own_rate = if aac_ext {
        codec
            .iter()
            .position(|c| c == "-b:a")
            .map(|i| codec[i + 1].clone())
    } else {
        None
    };
    let mut bitrate = args
        .audio_bitrate
        .clone()
        .filter(|b| !b.is_empty())
        .or(own_rate.clone())
        .unwrap_or("192k".into());
    let audio_ext = audio_codec_of(&ext).is_some();
    let in_audio = audio_length(meta);
    let sound_only = audio_ext || !truthy(&meta["video"]);
    let lead = if sound_only {
        late_sound_lead(meta)
    } else {
        0.0
    };
    let clock = sound_only && truthy(&meta["start_time"]);
    let mut dropped = false;
    let lra = args.lra;
    let mut encode = |tp: f64, bitrate: &str| {
        let s = |k: &str| py_str(get(stats, k));
        // loudnorm takes no reading above 0 LUFS: such a sound is turned down first
        let hot = s("input_i").parse::<f64>().unwrap_or(0.0);
        let down = if hot > 0.0 { hot.ceil() + 1.0 } else { 0.0 };
        let first = match down > 0.0 {
            true => format!("volume=-{down}dB,"),
            false => String::new(),
        };
        let less = |k: &str| match down > 0.0 {
            true => format!("{:.2}", s(k).parse::<f64>().unwrap_or(0.0) - down),
            false => s(k),
        };
        let mut af = format!(
            "{first}aresample=192000:async=1:min_hard_comp=0.01:{KEEP_TOP_BAND},loudnorm=I={}:TP={}:LRA={}\
             :measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true:print_format=summary",
            py_float(lufs),
            py_float(tp),
            py_float(lra),
            less("input_i"),
            less("input_tp"),
            s("input_lra"),
            less("input_thresh"),
            s("target_offset")
        );
        if loudnorm_mode(stats, lufs, tp, lra) == "dynamic" {
            af.push_str(",asetpts=N/SR/TB+STARTPTS");
        }
        if let Some(l) = in_audio {
            let pad = if clock { lead } else { 0.0 };
            af.push_str(&format!(",atrim=duration={:.6}", l + pad));
        }
        if lead != 0.0 {
            af.push_str(&format!(",{PAD_SOUND_FROM_ZERO}"));
        }
        af.push_str(&format!(",aresample={sr}:{KEEP_TOP_BAND}"));
        let mut cmd = ffmpeg_base();
        if clock {
            cmd.push("-copyts".into());
        }
        cmd.extend([
            "-i".into(),
            args.input.clone(),
            "-af".into(),
            if clock {
                format!("{},{af}", sound_clock(meta, 0.0, true))
            } else {
                af
            },
            "-ar".into(),
            sr.to_string(),
        ]);
        if audio_ext || !truthy(&meta["video"]) {
            cmd.extend(["-map".into(), "0:a:0".into(), "-vn".into()]);
            let pass = !audio_ext || bitrate_pinned || own_rate.is_some();
            cmd.extend(audio_codec_for(
                output,
                if pass { Some(bitrate) } else { None },
            ));
            cmd.push(output.to_string());
            run_ffmpeg(cmd, true);
        } else {
            cmd.extend(probed_maps(meta));
            cmd.extend([
                "-c:v".into(),
                "copy".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                bitrate.to_string(),
            ]);
            if [".mp4", ".mov", ".m4v"].contains(&ext.as_str()) {
                cmd.extend(["-movflags".into(), "+faststart".into()]);
            }
            dropped = run_keeping_subtitles(cmd, output);
        }
    };
    encode(tp_max, &bitrate.clone());
    if st().dry_run {
        let stands_in = truthy(get(stats, "placeholder"));
        if stands_in {
            note(
                "the measured_* values and the offset in the planned command are stand-ins: a real run measures them from the input",
            );
        }
        return vec![
            ("measured".into(), Value::Object(numbers(stats))),
            (
                "result".into(),
                json!({"lufs": null, "tp": null, "lra": null,
                    "loudnorm_mode": (!stands_in).then(|| loudnorm_mode(stats, lufs, tp_max, lra))}),
            ),
        ];
    }
    let mut after = measure(output, lufs, tp_max, lra);
    let (mut ceiling, mut rounds) = (tp_max, 0);
    let mut steps: Vec<&str> = if bitrate_pinned || (audio_ext && !aac_ext) {
        vec![]
    } else {
        ["256k", "320k"]
            .into_iter()
            .filter(|b| kbps(b) > kbps(&bitrate))
            .collect()
    };
    while !silent(&after) && fl(get(&after, "input_tp")) > tp_max + TP_TOLERANCE_DB && rounds < 5 {
        rounds += 1;
        let overshoot = fl(get(&after, "input_tp")) - tp_max;
        if !steps.is_empty() {
            bitrate = steps.remove(0).to_string();
            info(&format!(
                "true peak {:.2} dBTP exceeds the requested {} dBTP after encoding (codec overshoot); re-encoding at {bitrate}",
                fl(get(&after, "input_tp")),
                g(tp_max)
            ));
        } else {
            if ceiling <= LOWEST_CEILING {
                rounds -= 1;
                break;
            }
            ceiling = (ceiling - overshoot - 0.2).max(LOWEST_CEILING);
            info(&format!(
                "true peak {:.2} dBTP exceeds the requested {} dBTP after encoding (codec overshoot); re-encoding with the loudnorm ceiling at {ceiling:.2} dBTP",
                fl(get(&after, "input_tp")),
                g(tp_max)
            ));
        }
        crate::runner::make_again(output);
        encode(ceiling, &bitrate.clone());
        after = measure(output, lufs, tp_max, lra);
    }
    if !silent(&after) {
        info(&format!(
            "result:   {:.1} LUFS, TP {:.1} dBTP (target {} LUFS, TP <= {})",
            fl(get(&after, "input_i")),
            fl(get(&after, "input_tp")),
            py_float(lufs),
            g(tp_max)
        ));
    }
    let mut result = numbers(&after);
    result.insert("tp_ceiling_used".into(), json!(round_to(ceiling, 2)));
    if !audio_ext || aac_ext || bitrate_pinned {
        result.insert("audio_bitrate_used".into(), json!(bitrate));
    }
    result.insert("encodes".into(), json!(rounds + 1));
    let mode = loudnorm_mode(stats, lufs, ceiling, lra);
    result.insert("loudnorm_mode".into(), json!(mode));
    let too_short = truthy(get(&after, "too_short"));
    let out_i = fl(get(&after, "input_i"));
    let out_tp = fl(get(&after, "input_tp"));
    if !silent(&after) && !too_short && (out_i - lufs).abs() > LUFS_TOLERANCE {
        let off = out_i - lufs;
        let note = if mode == "dynamic" {
            format!(
                "integrated loudness is {off:+.1} LU from the target because loudnorm could not apply one linear gain (the input's true peak {:.1} dBTP plus the gain would pass the {ceiling:.2} dBTP ceiling, or its range {:.1} LU is outside 0 < LRA <= --lra {}) and fell back to dynamic mode, which compresses the range; a lower -I, a higher --tp or a wider --lra keeps it linear",
                fl(get(stats, "input_tp")),
                fl(get(stats, "input_lra")),
                g(lra)
            )
        } else {
            format!(
                "integrated loudness is {off:+.1} LU from the target because the true-peak ceiling had to absorb the encoder's overshoot; a lossless delivery (wav/flac) or a pinned higher --audio-bitrate keeps both"
            )
        };
        result.insert("note".into(), json!(note));
    }
    if !silent(&after) && out_tp > tp_max + TP_TOLERANCE_DB {
        die_with(
            "verification",
            format!(
                "true peak is still {out_tp:.2} dBTP after {} encodes (requested <= {}); the encoder overshoots more than the loudnorm ceiling can absorb at this bitrate",
                rounds + 1,
                g(tp_max)
            ),
            DieOpts {
                hint: Some("raise --audio-bitrate (e.g. 256k) or deliver a lossless format (wav/flac) and let the platform encode".into()),
                extra: vec![
                    ("output".into(), json!(output)),
                    ("result".into(), Value::Object(result)),
                ],
                ..Default::default()
            },
        );
    }
    let mut verification: Vec<Value> = if silent(&after) || too_short {
        vec![
            json!({"step": "loudness", "property": "loudness", "ok": null,
            "expected": {"lufs": lufs, "tp_max": tp_max}, "measured": null,
            "unmeasured": format!("the output has no integrated loudness ({})",
                if silent(&after) { "silent" } else { "shorter than one 400 ms block" }),
            "provenance": "user_specified"}),
        ]
    } else {
        vec![json!({"step": "loudness",
            "ok": (out_i - lufs).abs() <= LUFS_TOLERANCE && out_tp <= tp_max + TP_TOLERANCE_DB,
            "property": "loudness", "expected": {"lufs": lufs, "tp_max": tp_max},
            "measured": {"lufs": out_i, "tp": out_tp},
            "delta": {"lufs": round_to(out_i - lufs, 2), "tp": round_to(out_tp - tp_max, 2)},
            "tolerance": {"lufs": LUFS_TOLERANCE, "tp": TP_TOLERANCE_DB}, "provenance": "user_specified"})]
    };
    let written = probe(output, Role::Output);
    let out_audio = audio_length(&written);
    match (in_audio, out_audio) {
        (Some(ia), Some(oa)) => {
            // an .mp3 states its length with what the encoder put before and after the sound: up to three frames
            let frames = if ext == ".mp3" { 3.0 * 1152.0 } else { 1024.0 };
            let tol = (frames / sr as f64).max(AUDIO_LENGTH_TOLERANCE);
            let want = ia + lead;
            verification.push(json!({"step": "duration", "property": "audio_duration",
                "ok": (oa - want).abs() <= tol, "expected": round_to(want, 3), "measured": round_to(oa, 3),
                "delta": round_to(oa - want, 3), "tolerance": round_to(tol, 3),
                "provenance": "input_premeasurement"}));
        }
        _ => verification.push(
            json!({"step": "duration", "property": "audio_duration", "ok": null, "measured": null,
            "unmeasured": format!("the {} reports no duration",
                if in_audio.is_none() { "input" } else { "output" })}),
        ),
    }
    vec![
        ("result".into(), Value::Object(result)),
        ("dropped_non_av_streams".into(), json!(dropped)),
        ("measured".into(), Value::Object(numbers(stats))),
        (
            "targets".into(),
            json!({"lufs": lufs, "tp": tp_max, "lra": lra}),
        ),
        ("verification".into(), Value::Array(verification)),
    ]
}

fn refuse_too_short(stats: &Map<String, Value>) -> ! {
    refuse(
        "input",
        "audio_too_short",
        format!(
            "input audio peaks at {} dBTP but is shorter than one 400 ms loudness block, so it has no integrated loudness to normalise from (this is not silence)",
            py_str(get(stats, "input_tp"))
        ),
        None,
        json!({"tp": fl(get(stats, "input_tp"))}),
    )
}

fn versions(args: &Args, meta: &Value, plan: &[(String, f64, f64)]) {
    let mut list: Vec<Value> = vec![];
    let mut steps: Vec<Value> = vec![];
    let mut dropped = false;
    for (label, lufs, tp) in plan {
        let out = default_output(&args.input, &format!("loudnorm_{label}"));
        let stats = measure(&args.input, *lufs, *tp, args.lra);
        if truthy(get(&stats, "too_short")) {
            refuse_too_short(&stats);
        }
        if silent(&stats) {
            die(
                "input audio is silent; loudness normalisation is meaningless (use ffmpeg-skill audio --replace to add a track)",
            );
        }
        let doc = normalize(args, meta, &stats, *lufs, *tp, &out);
        crate::runner::settled(&out);
        let field = |k: &str| doc.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        dropped = dropped || field("dropped_non_av_streams").is_some_and(|v| truthy(&v));
        let mut v = json!({"target": label, "output": out,
                           "targets": {"lufs": lufs, "tp": tp, "lra": args.lra}});
        if let Some(r) = field("result") {
            v["result"] = r;
        }
        list.push(v);
        if let Some(Value::Array(s)) = field("verification") {
            for mut step in s {
                step["version"] = json!(label);
                steps.push(step);
            }
        }
    }
    let outputs: Vec<String> = list
        .iter()
        .map(|v| v["output"].as_str().unwrap_or("").to_string())
        .collect();
    let mut extra = vec![
        ("versions".to_string(), Value::Array(list)),
        ("outputs".to_string(), json!(outputs)),
        ("dropped_non_av_streams".to_string(), json!(dropped)),
    ];
    if !steps.is_empty() {
        extra.push(("verification".into(), Value::Array(steps)));
    }
    let as_json = st().json;
    emit_none_with(extra, &outputs);
    if !as_json && !crate::planfile::asked() {
        println!("{}", outputs.join("\n"));
    }
}

fn print_measured(mut measured: Value, more: Vec<(String, Value)>) {
    if st().json {
        let mut doc = vec![("measured".to_string(), measured)];
        doc.extend(more);
        emit_none_with(doc, &[]);
    } else {
        if let Some(m) = measured.as_object_mut() {
            m.extend(more);
        }
        println!("{}", crate::pretty(&measured));
    }
}

pub fn main() {
    let opts = options();
    let mut a = parse_opts(TOOL, &opts, true, &[]);
    apply_common(TOOL, &opts, &mut a);
    let lufs = a.float("lufs").unwrap_or(-14.0);
    let tp = a.float("tp").unwrap_or(-1.0);
    let lra = a.float("lra").unwrap_or(11.0);
    let measure_only = a.flag("measure_only");
    let bands = a.str("bands");
    let stereo_width = a.flag("stereo_width");
    let per_channel = a.flag("per_channel");
    let output_arg = a.str("output").filter(|o| !o.is_empty());
    let args = Args {
        input: a.input.clone(),
        lra,
        sample_rate: a.int("sample_rate"),
        audio_bitrate: a.str("audio_bitrate"),
    };
    let plan = a.str("versions").map(|v| parse_versions(&v));
    for (flag, value, lo, hi, unit) in [
        ("-I/--lufs", lufs, -70.0, -5.0, "LUFS"),
        ("--tp", tp, -9.0, 0.0, "dBTP"),
        ("--lra", lra, 1.0, 50.0, "LU"),
    ] {
        if !(lo <= value && value <= hi) {
            die(format!(
                "{flag} must be {}..{} {unit} (loudnorm's range), got {}",
                g(lo),
                g(hi),
                g(value)
            ));
        }
    }
    if let Some(s) = args.sample_rate
        && s <= 0
    {
        die(format!(
            "--sample-rate must be a positive number of Hz, got {s}"
        ));
    }
    let given = args.sample_rate.into_iter();
    given.for_each(super::audio::sample_rate_in_range);
    let ext = ext_of(output_arg.as_deref().unwrap_or(&args.input)).to_lowercase();
    if let Some(rate) = args.sample_rate.map(|s| s as i64)
        && !measure_only
        && !writes(&ext, rate)
    {
        die_hint(
            format!("--sample-rate {rate}: a {ext} file cannot have it"),
            "--sample-rate 48000",
        );
    }
    if plan.is_some() && output_arg.is_some() {
        die(
            "--versions writes one file per target, named <name>_loudnorm_<target>.<ext>; it does not take -o",
        );
    }

    let meta = probe(&args.input, Role::Input);
    if !truthy(&meta["audio"]) {
        die("input has no audio stream");
    }
    let asked = bands.is_some() || stereo_width;
    let start_s = a.str("start").filter(|s| !s.is_empty());
    let end_s = a.str("end").filter(|s| !s.is_empty());
    for (flag, given, needs) in [
        ("--bands/--stereo-width", asked, measure_only),
        ("--per-channel", per_channel, bands.is_some()),
        ("--start/--end", start_s.is_some() || end_s.is_some(), asked),
    ] {
        if given && !needs {
            let bands_flag = flag.starts_with("--bands");
            let owner = if bands_flag {
                "--measure-only"
            } else {
                "--bands"
            };
            let or = if bands_flag || flag == "--per-channel" {
                ""
            } else {
                " or --stereo-width"
            };
            die(format!(
                "{flag} belongs to {owner}{or}; this run does not take it"
            ));
        }
    }
    let start = start_s
        .as_ref()
        .map(|s| time_arg(s, "--start", None))
        .unwrap_or(0.0);
    let end = end_s.as_ref().map(|s| time_arg(s, "--end", None));
    // a negative is time_arg's refusal
    if let Some(e) = end.filter(|e| *e <= start) {
        die(format!(
            "--end must be after --start and after 0 (got --start {} s and --end {} s)",
            g(start),
            g(e)
        ));
    }
    let mut more = vec![];
    if asked && !dry_run_input_pending(&args.input) {
        let ask = crate::bands::Ask {
            grid: bands.as_deref(),
            stereo: stereo_width,
            per_channel,
            start,
            end,
        };
        more = crate::bands::measure(&args.input, &ask, &meta);
    }
    let default_out = default_output(&args.input, "loudnorm");
    let target = output_arg.clone().unwrap_or(default_out.clone());
    let out_ext = ext_of(&target).to_lowercase();
    if !measure_only {
        refuse_unwritten_output(&target);
    }
    if args.audio_bitrate.is_some()
        && !measure_only
        && LOSSLESS_AUDIO_EXT.contains(&out_ext.as_str())
    {
        die(format!(
            "--audio-bitrate has no effect on a lossless {out_ext} output; drop it, or write a lossy one (.m4a, .mp3, ...)"
        ));
    }
    if let Some(plan) = plan.as_ref().filter(|_| !measure_only) {
        versions(&args, &meta, plan);
        return;
    }

    let stats = measure(&args.input, lufs, tp, lra);
    if truthy(get(&stats, "too_short")) {
        info(&format!(
            "audio is shorter than one 400 ms loudness block: no integrated loudness (true peak {} dBTP)",
            py_str(get(&stats, "input_tp"))
        ));
        if measure_only {
            print_measured(Value::Object(numbers(&stats)), more);
            return;
        }
        refuse_too_short(&stats);
    }
    if silent(&stats) {
        info("audio is silent; nothing to normalise");
        if measure_only {
            print_measured(Value::Object(numbers(&stats)), more);
            return;
        }
        die(
            "input audio is silent; loudness normalisation is meaningless (use ffmpeg-skill audio --replace to add a track)",
        );
    }
    if !truthy(get(&stats, "placeholder")) {
        info(&format!(
            "measured: {:.1} LUFS, TP {:.1} dBTP, LRA {:.1} LU",
            fl(get(&stats, "input_i")),
            fl(get(&stats, "input_tp")),
            fl(get(&stats, "input_lra"))
        ));
    }
    if measure_only {
        print_measured(Value::Object(numbers(&stats)), more);
        return;
    }
    let doc = normalize(&args, &meta, &stats, lufs, tp, &target);
    emit(&target, doc);
}
