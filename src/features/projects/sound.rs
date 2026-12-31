mod reference;
mod stages;
use super::*;
use ffskill::decision::{BETWEEN_STEPS, between_steps};
pub(super) fn render(k: &str, inputs: &[String], out: &str, p: &mut Value) -> Answer {
    match k {
        "MATCH_REFERENCE" => return reference::apply(inputs, out, p),
        "DYNAMICS" => return stages::dynamics(&inputs[0], out, p),
        "SILENCE_REMOVE" => return stages::silence(&inputs[0], out, p),
        "VERSION" => {
            p.as_object_mut().unwrap().remove("tolerance_lufs");
            return normalize(&inputs[0], out, p.clone());
        }
        "NORMALIZE" => return normalize(&inputs[0], out, p.clone()),
        "STEM" | "LANGUAGE" => {
            return mix(
                if k == "STEM" { "MIX" } else { "MIX_TRACKS" },
                inputs,
                out,
                p,
            );
        }
        "TRACK_SET" => {
            let dir = media::Stage::new(out)?;
            let meta = dir.file("empty.ffmeta");
            files::own(&meta, ";FFMETADATA1\n").map_err(|e| e.to_string())?;
            let mut args = vec![meta];
            let tags = p["languages"].as_array().ok_or("missing languages")?;
            for src in inputs {
                args.push(format!("--track={src}"));
            }
            for lang in tags {
                args.push(format!(
                    "--track-name={}",
                    lang["title"].as_str().unwrap_or("")
                ));
            }
            for lang in tags {
                args.push(format!("--track-lang={}", text(lang, "language")?));
            }
            audio(args, out)?;
            let probe = media::tool("probe", &[out.into()])?;
            if probe["stream_counts"]["audio"] != inputs.len() {
                return Err("track count changed".into());
            }
            for (i, lang) in tags.iter().enumerate() {
                if probe["audio_streams"][i]["language"] != lang["language"] {
                    return Err(format!("language tag missing for track {i}"));
                }
            }
            return Ok(json!({"probe":probe}));
        }
        _ => (),
    }
    if k == "CONCAT" {
        if inputs.len() > 32 {
            return Err("audio CONCAT limited to 32 inputs".into());
        }
        fields(p, "sample_rate channels crossfade")?;
        let xf = p
            .as_object_mut()
            .unwrap()
            .remove("crossfade")
            .unwrap_or(json!(0))
            .as_f64()
            .filter(|v| *v >= 0.)
            .ok_or("invalid crossfade")?;
        let mut args = inputs.to_vec();
        args.extend(["-o".into(), out.into()]);
        if xf > 0. {
            args.extend(["--transition=fade".into(), format!("--duration={xf}")]);
        } else {
            args.push("--transition=none".into());
        }
        for (key, flag) in [("sample_rate", "sample-rate"), ("channels", "channels")] {
            if let Some(n) = p.get(key) {
                args.push(format!(
                    "--{flag}={}",
                    n.as_u64().ok_or("expected integer")?
                ));
            }
        }
        return media::tool("join", &args);
    }
    if matches!(k, "MIX" | "MIX_TRACKS" | "MIX_AT" | "AUTOMIX") {
        return mix(k, inputs, out, p);
    }
    if k == "NOISE_REDUCTION" {
        expect(&p["mode"], "fft")?;
        p.as_object_mut().unwrap().remove("mode");
    }
    one_step("audio-production", k, &inputs[0], out, p.clone())
}

mod samples;
pub(super) use samples::peak;
use serde::Deserialize;
#[derive(Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
struct Level {
    gain_db: f64,
    mute: bool,
    pan: Option<f64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Duck {
    input: usize,
    amount_db: f64,
    threshold_db: Option<f64>,
    attack_ms: Option<f64>,
    release_ms: Option<f64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mix {
    levels: Option<Vec<Level>>,
    duck: Option<Duck>,
    starts: Option<Vec<f64>>,
}
/// loudnorm takes no sound above 0 LUFS, which a mix between two steps can be: turn it down first.
fn normalize(input: &str, out: &str, p: Value) -> Answer {
    const PEAK_DB: f64 = -12.;
    let peak = if between_steps(input) {
        peak(input).map_err(|e| e.to_string())?
    } else {
        0.
    };
    if peak <= 1. {
        return one_step("audio-production", "normalize", input, out, p);
    }
    let stage = media::Stage::new(out)?;
    let lower = stage.file(&format!("lower{BETWEEN_STEPS}"));
    let gain = PEAK_DB - 20. * peak.log10();
    audio(vec![input.into(), format!("--gain={gain:.6}")], &lower)?;
    one_step("audio-production", "normalize", &lower, out, p)
}
fn audio(mut args: Vec<String>, out: &str) -> Result<(), String> {
    args.extend(["-o".into(), out.into()]);
    media::tool("audio", &args)?;
    Ok(())
}
fn mix(kind: &str, inputs: &[String], out: &str, params: &Value) -> Answer {
    let count = inputs.len();
    if !(2..=8).contains(&count) {
        return Err("mix requires 2..8 inputs".into());
    }
    let stage = media::Stage::new(out)?;
    let info = inputs
        .iter()
        .map(|src| media::tool("probe", std::slice::from_ref(src)))
        .collect::<Result<Vec<_>, _>>()?;
    let duration = info[0]["duration"]
        .as_f64()
        .filter(|v| *v > 0.)
        .ok_or("unknown programme duration")?;
    let mut channels = vec![];
    for item in &info {
        if item["stream_counts"]["audio"] != 1 || item["stream_counts"]["video"] != 0 {
            return Err("mix requires audio-only tracks with one stream".into());
        }
        channels.push(
            item["audio"]["channels"]
                .as_u64()
                .filter(|c| *c != 0)
                .ok_or("unknown channel layout")?,
        );
    }
    if kind == "AUTOMIX" {
        let mut mono = vec![];
        for (i, src) in inputs.iter().enumerate() {
            let path = stage.file(&format!("input{i}{BETWEEN_STEPS}"));
            let mut args = vec![src.clone()];
            match channels[i] {
                1 => (),
                2 => args.push("--mono".into()),
                _ => return Err("AUTOMIX needs mono or stereo sources".into()),
            }
            audio(args, &path)?;
            mono.push(path);
        }
        return samples::automix(&mono, out, params);
    }
    let m = Mix::deserialize(params).map_err(|e| e.to_string())?;
    let levels = m.levels.unwrap_or_else(|| vec![Level::default(); count]);
    if levels.len() != count
        || levels.iter().all(|x| x.mute)
        || levels
            .iter()
            .any(|x| x.gain_db.abs() > 60. || x.pan.is_some_and(|v| v.abs() > 1.))
    {
        return Err("invalid levels, all inputs muted or input count mismatch".into());
    }
    let pan = levels.iter().any(|v| v.pan.is_some());
    if pan && kind == "MIX"
        || m.starts.is_some() && kind != "MIX_AT"
        || m.duck.is_some() && kind != "MIX"
    {
        return Err("unsupported mix settings".into());
    }
    let starts = m.starts.unwrap_or_else(|| vec![0.; count]);
    if starts.len() != count
        || starts[0] != 0.
        || starts
            .iter()
            .zip(&levels)
            .any(|(s, l)| !(0.0..=86400.).contains(s) || !l.mute && *s >= duration)
    {
        return Err("invalid starts or start outside programme".into());
    }
    let mut order: Vec<_> = (0..count).collect();
    let mut duck_args = vec![];
    if let Some(d) = m.duck {
        if d.input == 0
            || d.input >= count
            || levels[0].mute
            || levels[d.input].mute
            || !(0.0..=60.).contains(&d.amount_db)
        {
            return Err("invalid duck settings".into());
        }
        order.remove(d.input);
        order.insert(1, d.input);
        duck_args.extend(["--duck".into(), format!("--duck-amount={}", d.amount_db)]);
        for (arg, val, min, max) in [
            ("threshold", d.threshold_db, -60., 0.),
            ("attack", d.attack_ms, 0.01, 2000.),
            ("release", d.release_ms, 0.01, 9000.),
        ] {
            if let Some(x) = val {
                if !(min..=max).contains(&x) {
                    return Err(format!("invalid duck {arg}"));
                }
                duck_args.push(format!("--duck-{arg}={x}"));
            }
        }
    }
    let mut live = vec![];
    for i in order {
        let l = &levels[i];
        if l.mute {
            continue;
        }
        if l.pan.is_some() && channels[i] != 1 || pan && channels[i] > 2 {
            return Err(format!("invalid pan for input {i}"));
        }
        let mut path = inputs[i].clone();
        let pos = (pan && channels[i] == 1).then_some(l.pan.unwrap_or(0.));
        if starts[i] > 0. || pos.is_some() {
            let tmp = stage.file(&format!("input{i}{BETWEEN_STEPS}"));
            audio(vec![path], &tmp)?;
            path = stage.file(&format!("placed{i}{BETWEEN_STEPS}"));
            samples::place(&tmp, &path, starts[i], pos).map_err(|e| e.to_string())?;
        }
        live.push((path, l.gain_db));
    }
    let (mut head, mut gain) = live.remove(0);
    if levels[0].mute {
        let mut args = vec![inputs[0].clone(), "--replace".into(), head];
        if gain != 0. {
            args.push(format!("--gain={gain}"));
        }
        head = if live.is_empty() {
            out.into()
        } else {
            stage.file(&format!("head{BETWEEN_STEPS}"))
        };
        audio(args, &head)?;
        gain = 0.;
    } else if live.is_empty() {
        audio(vec![head.clone(), format!("--gain={gain}")], out)?;
    }
    let n = live.len();
    for (j, (bed, amount)) in live.into_iter().enumerate() {
        let dst = if j + 1 == n {
            out.into()
        } else {
            stage.file(&format!("fold{j}{BETWEEN_STEPS}"))
        };
        let mut args = vec![
            head,
            "--music".into(),
            bed,
            format!("--music-volume={amount}"),
        ];
        if j == 0 {
            args.append(&mut duck_args);
            if gain != 0. {
                args.push(format!("--gain={gain}"));
            }
        }
        audio(args, &dst)?;
        head = dst;
    }
    Ok(json!({"measurements":{"starts":starts,"inputs":count,"duration":duration}}))
}
