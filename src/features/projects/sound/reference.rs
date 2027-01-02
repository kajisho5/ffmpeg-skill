//! Measure both signals, apply a relative spectral correction, then set the
//! integrated level. Always measure the actual encoded delivery as well.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    grid: String,
    max_band_gain_db: f64,
    loudness_target: String,
    target_lufs: Option<f64>,
    true_peak_db: f64,
    tolerance_lufs: f64,
}
fn read(path: &str, grid: Option<&str>) -> Answer {
    let mut args = vec![path.to_string(), "--measure-only".into()];
    if let Some(g) = grid {
        args.extend([format!("--bands={g}"), "--stereo-width".into()]);
    }
    let d = media::tool("loudness", &args)?;
    if !d["measured"]["lufs"].is_number() {
        return Err(format!("integrated loudness not measurable: {path}"));
    }
    Ok(d)
}
fn levels(d: &Value) -> Answer {
    let mut bands = json!({});
    for b in d["bands"]["levels"]
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or("missing band levels")?
    {
        let f = b["centre_hz"].as_f64().ok_or("missing band centre")?;
        bands[f.to_string()] = b["level_db"].clone();
    }
    Ok(bands)
}
fn report(d: &Value) -> Value {
    json!({"integrated_lufs":d["measured"]["lufs"],"true_peak_dbtp":d["measured"]["tp"],"loudness_range_lu":d["measured"]["lra"],"stereo_width":d["stereo_width"]})
}
pub(super) fn apply(inputs: &[String], out: &str, params: &Value) -> Answer {
    let [target, reference] = inputs else {
        return Err("MATCH_REFERENCE needs a target and reference".into());
    };
    let p = Params::deserialize(params).map_err(|e| e.to_string())?;
    let limit = p.true_peak_db;
    if !matches!(p.grid.as_str(), "octave" | "third_octave")
        || !(0.0..=24.).contains(&p.max_band_gain_db)
        || !(-20.0..=0.).contains(&limit)
        || !(0.0..=10.).contains(&p.tolerance_lufs)
    {
        return Err("invalid matching parameters".into());
    }
    let rate = media::tool("probe", std::slice::from_ref(target))?["audio"]["sample_rate"]
        .as_u64()
        .ok_or("unknown target sample rate")?;
    let r = read(reference, Some(&p.grid))?;
    let goal = match (p.loudness_target.as_str(), p.target_lufs) {
        ("reference", None) => r["measured"]["lufs"].as_f64().unwrap(),
        ("stated", Some(n)) if (-70.0..=-5.).contains(&n) => n,
        _ => return Err("ambiguous or missing loudness target".into()),
    };
    let before = read(target, Some(&p.grid))?;
    let eq = native::lookup("audio-production/match").unwrap().1(
        &json!({"grid":p.grid,"reference":levels(&r)?,"target":levels(&before)?,"target_rate":rate,"max_gain_db":p.max_band_gain_db}),
    )?;
    let stage = media::Stage::new(out)?;
    let mut path = target.clone();
    if eq["eq_file"]["gains_db"]
        .as_object()
        .is_some_and(|m| !m.is_empty())
    {
        let spec = stage.file("eq.json");
        files::own(&spec, eq["eq_file"].to_string()).map_err(|e| e.to_string())?;
        path = stage.file(&format!("equalised{BETWEEN_STEPS}"));
        audio(vec![target.clone(), "--eq-file".into(), spec], &path)?;
    }
    let adjusted = read(&path, None)?;
    let mut gain = goal - adjusted["measured"]["lufs"].as_f64().unwrap();
    let mut ceiling = limit - 0.1;
    let mut limit_on = adjusted["measured"]["tp"]
        .as_f64()
        .is_none_or(|x| x + gain > ceiling);
    let mut corrected = false;
    let mut attempts = vec![];
    for n in 0..4 {
        let dst = stage.file(&format!("master{n}.wav"));
        let mut args = vec![path.clone(), format!("--gain={gain:.3}")];
        if limit_on {
            args.extend([
                "--limit".into(),
                "--limit-mode=true-peak".into(),
                format!("--limit-ceiling={ceiling:.3}"),
            ]);
        }
        audio(args, &dst)?;
        let after = read(&dst, Some(&p.grid))?;
        let peak = after["measured"]["tp"]
            .as_f64()
            .ok_or("output true peak not measurable")?;
        let delta = goal - after["measured"]["lufs"].as_f64().unwrap();
        attempts.push(
            json!({"gain_db":gain,"limiter":limit_on,"lufs":after["measured"]["lufs"],"tp":peak}),
        );
        if peak > limit {
            ceiling = (ceiling - (peak - limit) - 0.1).max(-24.);
            limit_on = true;
        } else if delta.abs() <= p.tolerance_lufs {
            let mut reference = report(&r);
            reference["clipped"] = json!(r["measured"]["tp"].as_f64().is_some_and(|v| v >= 0.));
            files::put_new(&dst, out).map_err(|e| e.to_string())?;
            return Ok(
                json!({"measurements":{"reference":reference,"target_before":report(&before),"target_after":report(&after),"target_lufs":goal,"attempts":attempts,"bands":eq["rows"],"after_db":levels(&after)?,"eq":eq["eq_file"]}}),
            );
        } else if limit_on && !corrected {
            gain += delta;
            corrected = true;
        } else {
            break;
        }
    }
    Err(format!(
        "MATCH_REFERENCE outside loudness or true peak tolerance: {}",
        json!(attempts)
    ))
}
