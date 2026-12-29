//! Project parameters differ from the flat audio tool flags. Silence ranges
//! are observations supplied by the caller. Never run a new detector on them.
use super::*;

pub(super) fn dynamics(input: &str, out: &str, p: &Value) -> Answer {
    fields(p, "gate compressor limiter audio_stream")?;
    let mut options = json!({});
    if let Some(n) = p.get("audio_stream") {
        options["audio_stream"] = json!(n.as_u64().ok_or("invalid audio_stream")?);
    }
    for (stage, flag, prefix, allowed) in [
        (
            "gate",
            "gate",
            "gate",
            "threshold_db ratio attack_ms release_ms range_db knee_db",
        ),
        (
            "compressor",
            "compress",
            "comp",
            "threshold_db ratio attack_ms release_ms makeup_db knee_db",
        ),
        (
            "limiter",
            "limit",
            "limit",
            "ceiling_db attack_ms release_ms",
        ),
    ] {
        let Some(set) = p.get(stage) else { continue };
        fields(set, allowed)?;
        options[flag] = json!(true);
        for (name, value) in set.as_object().unwrap() {
            let x = value
                .as_f64()
                .ok_or_else(|| format!("invalid {stage}.{name}"))?;
            let key = name
                .strip_suffix("_db")
                .or_else(|| name.strip_suffix("_ms"))
                .unwrap_or(name);
            // The audio tool enforces each filter's range. Preserve the
            // project adapter's three-decimal formatting at the boundary.
            options[format!("{prefix}_{key}")] = json!(format!("{x:.3}"));
        }
    }
    one_step("audio-production", "dynamics", input, out, options)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    start: f64,
    end: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Silence {
    ranges: Vec<Span>,
    #[serde(default)]
    margin: f64,
    #[serde(default)]
    min_duration: f64,
    threshold_db: Option<f64>,
}
pub(super) fn silence(input: &str, out: &str, p: &Value) -> Answer {
    const EPS: f64 = 1e-6;
    let s = Silence::deserialize(p).map_err(|e| e.to_string())?;
    if !(0.0..=10.).contains(&s.margin)
        || !(0.0..=86400.).contains(&s.min_duration)
        || s.threshold_db.is_some_and(|x| !(-120.0..=0.).contains(&x))
        || s.ranges.is_empty()
    {
        return Err("invalid silence parameters".into());
    }
    let duration = media::tool("probe", &[input.into()])?["duration"]
        .as_f64()
        .filter(|t| *t > 0.)
        .ok_or("missing audio duration")?;
    let mut remove = vec![];
    let mut prev = 0.;
    for Span { start, end } in s.ranges {
        if start < prev || end <= start || end > duration + EPS {
            return Err("unordered or out-of-bounds silence range".into());
        }
        prev = end;
        let (a, b) = (start + s.margin, end - s.margin);
        if b - a > EPS && b - a + EPS >= s.min_duration {
            remove.push(json!({"start":a,"end":b}));
        }
    }
    let mut result = if remove.is_empty() {
        one_step(
            "audio-production",
            "trim",
            input,
            out,
            json!({"start":0,"end":duration}),
        )?
    } else {
        let rounded: Vec<_> = remove
            .iter()
            .map(|r| {
                let ms = |key: &str| (r[key].as_f64().unwrap() * 1000.).round_ties_even() / 1000.;
                json!({"start":ms("start"),"end":ms("end")})
            })
            .collect();
        one_step(
            "audio-production",
            "cut",
            input,
            out,
            json!({"remove":rounded}),
        )?
    };
    result["measurements"] = json!({"effective_ranges":remove,"threshold_db":s.threshold_db});
    Ok(result)
}
