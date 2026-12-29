//! video-editing CUT params. Keep times rational up to the six-place tool boundary.
//! Snapping to actual presentation frames belongs to the media engine.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    keep: Vec<Range>,
    #[serde(default)]
    precision: Precision,
}

#[derive(Default, Deserialize)]
enum Precision {
    #[default]
    #[serde(rename = "frame")]
    Frame,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Range {
    start: Time,
    end: Time,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Time {
    Number(serde_json::Number),
    Decimal(String),
    Seconds { seconds: String },
    Rational { rational: String },
    Frames { frames: u64, fps: String },
    Ticks { frames: u64, timebase: String },
}

fn fraction(s: &str) -> Option<(u128, u128)> {
    let (n, d) = s.split_once('/')?;
    let d = d.parse().ok()?;
    (d > 0).then_some((n.parse().ok()?, d))
}

fn decimal(s: &str) -> Option<(u128, u128)> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if frac.len() > 18 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let d = 10u128.pow(frac.len() as u32);
    Some((format!("{whole}{frac}").parse().ok()?, d))
}

impl Time {
    fn micros(&self) -> Option<u128> {
        let (n, d) = match self {
            Self::Number(n) => {
                decimal(&n.to_string()).or_else(|| decimal(&n.as_f64()?.to_string()))?
            }
            Self::Decimal(s) | Self::Seconds { seconds: s } => decimal(s)?,
            Self::Rational { rational } => fraction(rational)?,
            Self::Frames { frames, fps } => {
                let (rate, scale) = fraction(fps)?;
                if rate == 0 || rate / scale > 1000 || (rate / scale == 1000 && rate % scale != 0) {
                    return None;
                }
                (scale.checked_mul(*frames as u128)?, rate)
            }
            Self::Ticks { frames, timebase } => {
                let (tick, scale) = fraction(timebase)?;
                if tick == 0 {
                    return None;
                }
                (tick.checked_mul(*frames as u128)?, scale)
            }
        };
        let scaled = n.checked_mul(1_000_000)?;
        if n > d.saturating_mul(864_000) {
            return None;
        }
        let q = scaled / d;
        Some(q + u128::from(scaled % d >= d.div_ceil(2)))
    }
}

/// Produce the same ordered ranges as the existing --segments path. Never sort or merge.
pub fn segments(params: &str) -> Result<String, String> {
    let Params {
        keep,
        precision: Precision::Frame,
    } = serde_json::from_str(params).map_err(|e| format!("invalid CUT params: {e}"))?;
    if !(1..=500).contains(&keep.len()) {
        return Err("CUT needs 1 to 500 keep ranges".into());
    }
    let seconds = |us: u128| format!("{}.{:06}", us / 1_000_000, us % 1_000_000);
    let mut result = Vec::new();
    for (i, r) in keep.into_iter().enumerate() {
        let time = |t: Time, k: &str| {
            t.micros().ok_or_else(||format!("invalid keep[{i}].{k}: use non-negative decimal seconds or an exact rational time within ten days"))
        };
        let start = time(r.start, "start")?;
        let end = time(r.end, "end")?;
        if start >= end {
            return Err(format!(
                "keep[{i}]: start must precede end at microsecond precision"
            ));
        }
        result.push(format!("{}-{}", seconds(start), seconds(end)));
    }
    Ok(result.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_exact_times() {
        let a = segments(r#"{"keep":[{"start":0.000001,"end":1}]}"#).unwrap();
        assert_eq!(
            a,
            segments(r#"{"keep":[{"start":"0.000001","end":1}]}"#).unwrap()
        );
        let p = r#"{"keep":[{"start":{"frames":30,"fps":"30000/1001"},"end":2},{"start":{"rational":"1/2000000"},"end":{"frames":10,"timebase":"1/25"}}],"precision":"frame"}"#;
        assert_eq!(segments(p).unwrap(), "1.001000-2.000000,0.000001-0.400000");
    }
    #[test]
    fn rejects_instead_of_guessing() {
        for input in [
            r#"{"keep":[]}"#,
            r#"{"keep":[{"start":0,"end":1}],"precision":"smart"}"#,
            r#"{"keep":[{"start":0,"end":1}],"cmd":"x"}"#,
            r#"{"keep":[{"start":0,"end":1,"end":2}]}"#,
            r#"{"keep":[{"start":0,"end":0.0000001}]}"#,
            r#"{"keep":[{"start":0,"end":864001}]}"#,
            r#"{"keep":[{"start":1,"end":1}]}"#,
            r#"{"keep":[{"start":false,"end":1}]}"#,
            r#"{"keep":[{"start":0,"end":{"frames":1,"fps":"0/1"}}]}"#,
        ] {
            assert!(segments(input).is_err(), "{input}");
        }
        let p = serde_json::json!({"keep":vec![serde_json::json!({"start":0,"end":1});501]});
        assert!(segments(&p.to_string()).is_err());
    }
}
