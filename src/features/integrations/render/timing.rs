//! Mirror calculateMetadata: round both ends before subtracting.
//! The renderer is not allowed to choose its own verification target.
use super::*;
fn expected(id: &str, t: &Value, opts: &Value, fps: f64) -> Result<Option<u64>, String> {
    if !matches!(
        id,
        "Captioned"
            | "PeakPulse"
            | "Titled"
            | "BeatMontage"
            | "Karaoke"
            | "Pip"
            | "Emphasis"
            | "KineticType"
            | "Visualizer"
            | "ThreeScene"
            | "Highlights"
            | "Jumpcut"
    ) {
        return Ok(None);
    }
    let source = &t["source"];
    if !source["fps"]
        .as_f64()
        .is_some_and(|f| (f - fps).abs() < 0.001)
    {
        return Err("timeline fps mismatch".into());
    }
    let duration = source["duration"]
        .as_f64()
        .filter(|s| *s > 0. && *s <= 86400.)
        .ok_or("invalid source duration")?;
    let frame = |t: f64| (t * fps + 0.5).floor() as u64;
    if matches!(id, "Jumpcut" | "Highlights") {
        let ranges = &t[if id == "Jumpcut" {
            "speech"
        } else {
            "highlights"
        }];
        if !ranges.is_null() {
            let mut n = 0;
            for span in ranges.as_array().ok_or("invalid ranges")? {
                let (start, end) = if id == "Jumpcut" {
                    (&span[0], &span[1])
                } else {
                    (&span["start"], &span["end"])
                };
                let (a, b) = start
                    .as_f64()
                    .zip(end.as_f64())
                    .filter(|(a, b)| *a >= 0. && b > a && *b <= duration + 1e-6)
                    .ok_or("invalid timeline range")?;
                n += (frame(b) - frame(a)).max(1);
            }
            if n > 0 {
                return Ok(Some(n));
            }
        }
    }
    if id == "Visualizer" && !opts["loopBars"].is_null() {
        let beats = &t["beats"];
        if beats["usable"] != true {
            return Err("unmeasured beat grid".into());
        }
        let mut times = vec![];
        for x in beats["times"].as_array().ok_or("missing beats")? {
            let v = x.as_f64().ok_or("invalid beat")?;
            if v < 0. || times.last().is_some_and(|a| v <= *a) {
                return Err("invalid beat order".into());
            }
            if v < duration {
                times.push(v)
            }
        }
        let per = opts
            .get("beatsPerBar")
            .map_or(Some(4), Value::as_u64)
            .filter(|v| *v > 0)
            .ok_or("invalid beatsPerBar")?;
        let bars = opts["loopBars"].as_u64().ok_or("invalid loopBars")?;
        let most = times.len().saturating_sub(2) as u64 / per;
        if most == 0 || bars > most {
            return Err("beat grid too short".into());
        }
        let k = ((if bars == 0 { most } else { bars }) * per) as usize;
        let middle = |i: usize| frame((times[i] + times[i + 1]) / 2.);
        return Ok(Some((middle(k) - middle(0)).max(1)));
    }
    Ok(Some(frame(duration).max(1)))
}
pub(super) fn verify(job: &Job, id: &str) -> Result<(), String> {
    let total = expected(
        id,
        job.timeline.as_ref().ok_or("missing timeline")?,
        job.options.as_ref().unwrap_or(&Value::Null),
        job.fps,
    )?;
    match job.frame_range {
        Some([a, b])
            if a <= b
                && b < 1_000_000_000
                && b - a + 1 == job.frames
                && total.is_none_or(|t| b < t) =>
        {
            Ok(())
        }
        None if total.is_none_or(|t| t == job.frames) => Ok(()),
        _ => Err(format!(
            "frame count or inclusive frame_range disagrees with timeline {total:?}"
        )),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_at_each_boundary() {
        let t = json!({"source":{"fps":25,"duration":4},"speech":[[0.02,0.08],[0.58,1.12]]});
        assert_eq!(
            expected("Jumpcut", &t, &Value::Null, 25.).unwrap(),
            // In JavaScript and the original adapter, 0.58 * 25 is just below 14.5.
            Some(15)
        );
        assert_eq!(
            expected("Captioned", &t, &Value::Null, 25.).unwrap(),
            Some(100)
        );
        assert!(expected("Jumpcut", &t, &Value::Null, 30.).is_err());
    }
    #[test]
    fn loops_need_measured_seams() {
        let t = json!({"source":{"fps":25,"duration":4},"beats":{"usable":true,"times":[0.,0.5,1.,1.5,2.,2.5]}});
        assert_eq!(
            expected("Visualizer", &t, &json!({"loopBars":1}), 25.).unwrap(),
            Some(50)
        );
        assert!(expected("Visualizer", &t, &json!({"loopBars":2}), 25.).is_err())
    }
}
