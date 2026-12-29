//! Expand audio sets into ordinary producers with stable `op:id.member`
//! references. Mixing, probing and staging are shared with the other steps.
use super::*;

fn indexes(
    d: &Value,
    count: usize,
    seen: &mut BTreeSet<usize>,
    lower: usize,
) -> Result<Vec<usize>, String> {
    array(d, "inputs")?
        .iter()
        .map(|v| {
            let i = v
                .as_u64()
                .filter(|&v| v < count as u64 && v >= lower as u64)
                .ok_or("invalid member index")? as usize;
            if !seen.insert(i) {
                return Err(format!("input {i} belongs to multiple groups"));
            }
            Ok(i)
        })
        .collect()
}
pub(super) fn expand(step: Step, plan: &mut Vec<Step>) -> Result<(), String> {
    let p = &step.params;
    let key = step.kind.as_str();
    let n = step.refs.len();
    if key == "LOUDNESS_SET" && p.get("versions").is_some() {
        fields(p, "versions tolerance_lufs")?;
        let tol = p["tolerance_lufs"]
            .as_f64()
            .filter(|v| (0.0..=10.).contains(v))
            .ok_or("need tolerance_lufs 0..10")?;
        let versions = array(p, "versions")?;
        if n != 1 || versions.len() > 8 {
            return Err("expected one master and 1..8 versions".into());
        }
        for v in versions {
            fields(
                v,
                "version_id profile target_lufs true_peak_db loudness_range_lu sample_rate",
            )?;
            let id = format!("{}.{}", step.id, text(v, "version_id")?);
            let mut params = v.clone();
            let map = params.as_object_mut().unwrap();
            map.remove("version_id");
            if let Some(profile) = map.remove("profile") {
                if map.contains_key("target_lufs") || map.contains_key("true_peak_db") {
                    return Err("ambiguous loudness target".into());
                }
                let (target, peak) = match profile.as_str() {
                    Some("ebu_r128") => (-23, -1),
                    Some("atsc_a85") => (-24, -2),
                    Some("arib_tr_b32") => (-24, -1),
                    _ => return Err("unknown loudness profile".into()),
                };
                params["target_lufs"] = json!(target);
                params["true_peak_db"] = json!(peak);
            }
            params["tolerance_lufs"] = json!(tol);
            plan.push(Step {
                id,
                kind: "VERSION".into(),
                refs: step.refs.clone(),
                params,
            });
        }
        return Ok(());
    }
    let stems = key == "STEMS";
    if !stems && !(key == "MIX_TRACKS" && p.get("languages").is_some()) {
        plan.push(step);
        return Ok(());
    }
    fields(
        p,
        if stems {
            "levels stems"
        } else {
            "levels languages"
        },
    )?;
    let groups = array(p, if stems { "stems" } else { "languages" })?;
    if !(2..=8).contains(&n) || groups.len() > 8 {
        return Err("expected 2..8 inputs and at most 8 groups".into());
    }
    let levels = match p.get("levels") {
        None => vec![json!({}); n],
        Some(v) => v
            .as_array()
            .filter(|a| a.len() == n)
            .ok_or("level count differs from input count")?
            .clone(),
    };
    let mut seen = BTreeSet::new();
    let mut parts = vec![];
    for group in groups {
        let field = if stems { "stem_id" } else { "language_id" };
        fields(
            group,
            if stems {
                "stem_id inputs role"
            } else {
                "language_id inputs language title"
            },
        )?;
        let id = format!("{}.{}", step.id, text(group, field)?);
        let members = indexes(group, n, &mut seen, usize::from(!stems))?;
        parts.push((id, members));
    }
    if stems {
        if seen.len() != n {
            return Err("every input must be in a stem".into());
        }
        for v in &levels {
            fields(v, "gain_db mute")?;
            if v.get("mute").is_some_and(|m| m != false) {
                return Err("a stem cannot mute an input".into());
            }
        }
        for ((id, members), group) in parts.into_iter().zip(groups) {
            if group.get("role").is_some_and(|v| {
                !matches!(v.as_str(), Some("dialogue" | "music" | "effects" | "other"))
            }) {
                return Err("unsupported stem role".into());
            }
            let mut l = levels.clone();
            for (i, val) in l.iter_mut().enumerate() {
                val["mute"] = json!(!members.contains(&i));
            }
            plan.push(Step {
                id,
                kind: "STEM".into(),
                refs: step.refs.clone(),
                params: json!({"levels":l}),
            });
        }
    } else {
        let mut refs = vec![];
        for ((id, members), group) in parts.into_iter().zip(groups) {
            let tag = text(group, "language")?;
            if tag.len() != 3 || !tag.bytes().all(|c| c.is_ascii_lowercase()) {
                return Err("need three lowercase ISO 639-2 letters".into());
            }
            if group.get("title").is_some() && text(group, "title")?.chars().count() > 64 {
                return Err("track title too long".into());
            }
            let indexes: Vec<_> = (0..n)
                .filter(|i| !seen.contains(i))
                .chain(members)
                .collect();
            let l: Vec<_> = indexes.iter().map(|&i| &levels[i]).collect();
            refs.push(id.clone());
            plan.push(Step {
                id,
                kind: "LANGUAGE".into(),
                refs: indexes.iter().map(|&i| step.refs[i].clone()).collect(),
                params: json!({"levels":l}),
            });
        }
        plan.push(Step {
            id: step.id,
            kind: "TRACK_SET".into(),
            refs,
            params: p.clone(),
        });
    }
    Ok(())
}

pub(super) fn measure(path: &str, p: &Value) -> Answer {
    let info = media::tool("loudness", &[path.into(), "--measure-only".into()])?;
    let value = |obj: &Value, k: &str| {
        obj[k]
            .as_f64()
            .ok_or_else(|| format!("missing loudness value {k}"))
    };
    let m = &info["measured"];
    if (value(m, "lufs")? - value(p, "target_lufs")?).abs() > value(p, "tolerance_lufs")?
        || value(m, "tp")? > value(p, "true_peak_db")?
    {
        return Err(format!("loudness or true peak outside tolerance: {m}"));
    }
    Ok(m.clone())
}
