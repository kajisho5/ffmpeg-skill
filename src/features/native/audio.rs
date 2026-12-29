use super::*;
use std::collections::BTreeMap;

type Levels = BTreeMap<String, Option<f64>>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Match {
    reference: Levels,
    target: Levels,
    grid: String,
    max_gain_db: f64,
    target_rate: u32,
}

fn db(v: f64) -> f64 {
    (v * 100.).round_ties_even() / 100.
}

pub(super) fn match_eq(doc: &Value) -> Answer {
    let Match {
        reference,
        target,
        grid,
        max_gain_db: limit,
        target_rate: rate,
    } = parse(doc)?;
    check(
        matches!(grid.as_str(), "octave" | "third_octave")
            && rate > 0
            && (0.0..=24.).contains(&limit),
        "invalid EQ grid, sample rate or gain limit",
    )?;
    let centres: &[f64] = if grid == "octave" {
        &ffskill::eq::OCTAVE
    } else {
        &ffskill::eq::THIRD_OCTAVE
    };
    let mut bands = vec![];
    let mut top = [f64::NEG_INFINITY; 2];
    let mut levels = [vec![], vec![]];
    for (i, map) in [reference, target].into_iter().enumerate() {
        for (key, level) in map {
            let hz: f64 = key.parse().map_err(|_| "invalid center frequency")?;
            check(centres.contains(&hz), "invalid center frequency")?;
            if let Some(v) = level {
                check(v.abs() < 1e4, "invalid band level")?;
                top[i] = top[i].max(v);
            }
            bands.push(hz);
            levels[i].push((hz, level));
        }
        levels[i].sort_by(|a, b| a.0.total_cmp(&b.0));
        check(
            !levels[i].windows(2).any(|p| p[0].0 == p[1].0),
            "duplicate frequency",
        )?;
    }
    check(!bands.is_empty(), "no bands supplied")?;
    bands.sort_by(f64::total_cmp);
    bands.dedup();
    let mut rows = vec![];
    let mut matched = vec![];
    for hz in bands {
        let [r, t] = levels.each_ref().map(|l| {
            l.binary_search_by(|p| p.0.total_cmp(&hz))
                .ok()
                .and_then(|j| l[j].1)
        });
        let reason = match (r, t) {
            (None, _) => {
                Some("no level in the reference (left out at Nyquist, or silent)".to_owned())
            }
            (_, None) => Some("no level in the target (left out at Nyquist, or silent)".to_owned()),
            (Some(a), Some(b)) if a < top[0] - 60. || b < top[1] - 60. => Some(format!(
                "more than 60 dB below the loudest band of the {}",
                if a < top[0] - 60. {
                    "reference"
                } else {
                    "target"
                }
            )),
            _ if hz > 0.45 * f64::from(rate) => Some(format!(
                "centre above 0.45 x the target's sample rate ({rate} Hz)"
            )),
            (Some(a), Some(b)) => {
                matched.push((rows.len(), a - b));
                None
            }
        };
        let mut row = json!({"centre_hz":hz,"reference_db":r,"target_db":t,"matched":reason.is_none(),"gain_db":0.0,"limited":false});
        if let Some(reason) = reason {
            row["reason"] = json!(reason)
        }
        rows.push(row);
    }
    let mean = matched.iter().map(|x| x.1).sum::<f64>() / matched.len().max(1) as f64;
    let mut gains = json!({});
    for (i, &(idx, d)) in matched.iter().enumerate() {
        let rel = |i: usize| matched[i].1 - mean;
        let g = if grid == "third_octave" {
            (rel(i.saturating_sub(1)) + 2. * rel(i) + rel((i + 1).min(matched.len() - 1))) / 4.
        } else {
            rel(i)
        };
        let row = &mut rows[idx];
        row["difference_db"] = json!(db(d));
        row["asked_db"] = json!(db(g));
        row["limited"] = json!(g.abs() > limit);
        let mut gain = db(g.clamp(-limit, limit));
        if gain.abs() > limit {
            gain = gain.signum() * (limit * 100.).floor() / 100.;
            row["limited"] = json!(true);
        }
        row["gain_db"] = json!(gain);
        if gain != 0. {
            gains[row["centre_hz"].as_f64().unwrap().to_string()] = json!(gain)
        }
    }
    Ok(json!({"rows":rows,"eq_file":{"grid":grid,"gains_db":gains}}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Audio {
    samples: u64,
    rate: u32,
    channels: u16,
}
impl Audio {
    fn seconds(&self) -> Result<f64, String> {
        check(
            self.rate > 0 && self.samples > 0 && self.channels > 0,
            "need decoded sample count per channel, rate and channels",
        )?;
        Ok(self.samples as f64 / f64::from(self.rate))
    }
}
pub(super) fn duration(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        source: Audio,
        output: Audio,
        tolerance_ms: f64,
    }
    let Request {
        source,
        output,
        tolerance_ms,
    } = parse(doc)?;
    check(tolerance_ms >= 0., "negative tolerance")?;
    let delta_ms = 1000. * (output.seconds()? - source.seconds()?);
    let ok = delta_ms.abs() <= tolerance_ms + 1e-9 && output.channels == source.channels;
    Ok(json!({"delta_ms":delta_ms,"verdict":if ok {"PASS"} else {"FAIL"}}))
}

pub(super) fn fit(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        start: f64,
        end: f64,
        take_seconds: f64,
        cloned_voice: bool,
        consent: bool,
        disclosure: bool,
    }
    let r: Request = parse(doc)?;
    check(
        !r.cloned_voice || (r.consent && r.disclosure),
        "cloned voice requires consent and disclosure",
    )?;
    let slot = r.end - r.start;
    let factor = r.take_seconds / slot;
    check(
        r.start >= 0. && slot > 0. && factor > 0. && factor.is_finite(),
        "invalid take or slot",
    )?;
    Ok(
        json!({"start":r.start,"duration":slot,"tempo_factor":factor,"needs_review":!(0.8..=1.25).contains(&factor)}),
    )
}
