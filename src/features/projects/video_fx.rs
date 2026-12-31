//! Translate video-editing-skill graph steps into existing tool calls.
use super::*;
pub(super) fn seconds(v: &Value) -> Result<f64, String> {
    let number = if let Some(s) = v.as_str() {
        let parse = |x: &str| x.parse::<f64>().map_err(|_| format!("invalid number {s}"));
        if let Some((a, b)) = s.split_once('/') {
            parse(a)? / parse(b)?
        } else {
            parse(s)?
        }
    } else {
        v.as_f64().ok_or("expected seconds or rational number")?
    };
    if number.is_finite() && number >= 0. {
        Ok(number)
    } else {
        Err("invalid time or factor".into())
    }
}
fn window(subject: &Value, scale: f64, w: u64, h: u64) -> Answer {
    fields(subject, "x y width height")?;
    if !(1.0 < scale && scale <= 4.) {
        return Err("scale outside (1,4]".into());
    }
    let axis = |a: &str, b: &str, size: u64| -> Result<(u64, u64), String> {
        let pos = subject[a]
            .as_u64()
            .filter(|v| *v < size)
            .ok_or("invalid subject coordinate")?;
        let win = (size as f64 / scale).floor() as u64 / 2 * 2;
        let len = subject[b]
            .as_u64()
            .filter(|v| *v > 0 && *v <= win && *v <= size - pos)
            .ok_or("subject outside frame or zoom window")?;
        let lo = (pos + len).saturating_sub(win);
        let hi = pos.min(size - win);
        let want =
            ((pos as f64 + (len as f64 - win as f64) / 2.).round_ties_even() as u64).clamp(lo, hi);
        let offset = [want - want % 2, want + want % 2]
            .into_iter()
            .find(|x| (lo..=hi).contains(x))
            .unwrap_or(want);
        Ok((offset, win))
    };
    let (x, width) = axis("x", "width", w)?;
    let (y, height) = axis("y", "height", h)?;
    Ok(json!({"x":x,"y":y,"width":width,"height":height}))
}
fn rule(v: &Value) -> Result<f64, String> {
    if v == "cut" {
        Ok(0.)
    } else if v == "keep" {
        Ok(1.)
    } else {
        fields(v, "speed")?;
        let f = seconds(&v["speed"])?;
        if !(0.25..=4.).contains(&f) || f == 1. {
            return Err("invalid speed".into());
        }
        Ok(f)
    }
}
// A zero factor means a cut. Merge adjoining intervals before cutting so
// there is no extra codec boundary between identical instructions.
pub(super) fn pieces(p: &Value, duration: f64) -> Result<Vec<(f64, f64, f64)>, String> {
    fields(p, "segments rules default output")?;
    let removed = match p.get("output") {
        None => false,
        Some(v) if v == "removed" => true,
        Some(v) if v == "result" => false,
        _ => return Err("invalid CONDENSE output".into()),
    };
    let default = p.get("default").map(rule).transpose()?.unwrap_or(1.);
    let rules = p["rules"]
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or("missing rules")?;
    for r in rules.values() {
        rule(r)?;
    }
    let mut spans = vec![];
    for s in p["segments"]
        .as_array()
        .filter(|l| !l.is_empty() && l.len() <= 5000)
        .ok_or("expected 1..5000 segments")?
    {
        fields(s, "start end label")?;
        let label = text(s, "label")?;
        spans.push((
            seconds(&s["start"])?,
            seconds(&s["end"])?,
            rule(rules.get(label).ok_or("missing label rule")?)?,
        ));
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut list: Vec<(f64, f64, f64)> = vec![];
    let mut push = |a, b, f| {
        if a < b {
            if let Some(last) = list.last_mut()
                && last.2 == f
            {
                last.1 = b;
            } else {
                list.push((a, b, f));
            }
        }
    };
    let mut cursor = 0.;
    for (a, b, f) in spans {
        if a < cursor || a >= b || b > duration {
            return Err("overlap or invalid segment bounds".into());
        }
        push(cursor, a, default);
        push(a, b, f);
        cursor = b;
    }
    push(cursor, duration, default);
    list.retain(|s| (s.2 == 0.) == removed);
    if removed {
        for item in &mut list {
            item.2 = 1.;
        }
    }
    if list.is_empty() || list.len() > 500 {
        return Err("CONDENSE needs 1..500 played ranges".into());
    }
    Ok(list)
}
fn sequence(src: &str, out: &str, p: &Value, punch: bool) -> Answer {
    let info = media::tool("probe", &[src.into()])?;
    let width = info["video"]["display_width"]
        .as_u64()
        .ok_or("unknown width")?;
    let height = info["video"]["display_height"]
        .as_u64()
        .ok_or("unknown height")?;
    let fps = info["video"]["fps"]
        .as_f64()
        .filter(|v| *v > 0.)
        .ok_or("unknown frame rate")?;
    let duration = info["duration"]
        .as_f64()
        .filter(|v| *v > 0.)
        .ok_or("unknown duration")?;
    let mut crop = None;
    let spans = if punch {
        fields(p, "start end scale subject")?;
        let (a, b) = (seconds(&p["start"])?, seconds(&p["end"])?);
        if a >= b || b > duration {
            return Err("invalid PUNCH_IN interval".into());
        }
        crop = Some(window(&p["subject"], seconds(&p["scale"])?, width, height)?);
        let mut spans = vec![];
        if a > 0. {
            spans.push((0., a, 1.));
        }
        spans.push((a, b, 0.));
        if b < duration - 0.5 / fps {
            spans.push((b, duration, 1.));
        }
        spans
    } else {
        pieces(p, duration)?
    };
    // On the frames of the source, once: cut one by one, every part was rounded up to a whole picture,
    // so frames came twice and the sound had a hole at each join.
    let origin = ffskill::decision::stream_starts(&info).0;
    let frame = |t: f64| {
        let on = origin + ((t - origin) * fps).round() / fps;
        if on < 0.5 / fps { 0. } else { on }
    };
    let asked = spans.clone();
    let spans: Vec<_> = spans
        .into_iter()
        .map(|(a, b, f)| {
            let end = if b >= duration - 0.5 / fps {
                b
            } else {
                frame(b)
            };
            (frame(a), end, f)
        })
        .filter(|(a, b, _)| b - a > 0.5 / fps)
        .collect();
    if spans.is_empty() {
        return Err("nothing is left that is as long as one frame".into());
    }
    // What was asked for and fell between two frames is not passed over in silence.
    let changed = |list: &[(f64, f64, f64)]| list.iter().filter(|s| s.2 != 1.).count();
    if changed(&spans) != changed(&asked) {
        let short = asked
            .iter()
            .filter(|s| s.2 != 1.)
            .min_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0)));
        let (a, b, _) = short.ok_or("missing range")?;
        return Err(format!("segment {a:.3}-{b:.3}s is shorter than one frame"));
    }
    // A picture that ends before its sound is held by the join below, and not by the cutter.
    let shown = origin + ffskill::analysis::own_length(&info["video"]).unwrap_or(duration - origin);
    let held = spans.last().is_some_and(|s| s.1 > shown + 1. / fps);
    if !punch && !held && spans.iter().all(|s| s.2 == 1.) {
        let kept: Vec<_> = spans
            .iter()
            .map(|(a, b, _)| format!("{a:.6}-{b:.6}"))
            .collect();
        let cut = media::tool(
            "cut",
            &[
                src.into(),
                "--segments".into(),
                kept.join(","),
                "--accurate".into(),
                "-o".into(),
                out.into(),
            ],
        )?;
        return Ok(json!({"result":cut,"measurements":{"window":null,"spans":spans}}));
    }
    let dir = media::Stage::new(out)?;
    let mut parts = vec![];
    for (i, &(a, b, f)) in spans.iter().enumerate() {
        let path = |key: &str| dir.file(&format!("{key}{i}{}", os::ext_of(out)));
        let part = path("cut");
        one_step(
            "video-editing",
            "trim",
            src,
            &part,
            json!({"start":a,"end":b,"precision":"frame"}),
        )?;
        if f == 0. {
            let cropped = path("crop");
            one_step(
                "video-editing",
                "crop",
                &part,
                &cropped,
                crop.clone().ok_or("missing crop")?,
            )?;
            let fitted = path("fit");
            one_step(
                "video-editing",
                "fill",
                &cropped,
                &fitted,
                json!({"width":width,"aspect":format!("{width}:{height}")}),
            )?;
            parts.push(fitted);
        } else if f != 1. {
            let fitted = path("speed");
            media::tool(
                "fit",
                &[
                    part,
                    "--duration".into(),
                    format!("{:.9}", (b - a) / f),
                    "--method=speed".into(),
                    "--max-speed=4".into(),
                    "-o".into(),
                    fitted.clone(),
                ],
            )?;
            parts.push(fitted);
        } else {
            parts.push(part)
        }
    }
    // Each part has the chapters of its own place, and a film made of them only those of the first.
    let chapters = info["chapters"].as_array().is_some_and(|c| !c.is_empty());
    let whole = if chapters {
        dir.file(&format!("whole{}", os::ext_of(out)))
    } else {
        out.to_string()
    };
    let lengths = if parts.len() == 1 {
        files::put_new(&parts[0], &whole).map_err(|e| e.to_string())?;
        let made = media::tool("probe", std::slice::from_ref(&whole))?;
        vec![
            made["video"]["duration"]
                .as_f64()
                .or(made["duration"].as_f64()),
        ]
    } else {
        let joined = media::run(
            "video-editing/concat",
            &json!({"inputs":parts,"output":whole,"params":{"transition":"none","width":width,"height":height,"fps":info["video"]["avg_frame_rate"]}}),
        )?;
        let report = &joined["result"];
        let rate = seconds(&report["frame_rate"])?;
        let frames = report["clip_frames"].as_array();
        let frames = frames.ok_or("missing join frame counts")?.iter();
        frames.map(|n| n.as_f64().map(|n| n / rate)).collect()
    };
    let played: Option<Vec<_>> = spans
        .iter()
        .zip(lengths)
        .map(|((a, b, _), long)| Some((*a, *b, long?)))
        .collect();
    let played = played.ok_or("a part was not measured")?;
    if chapters {
        let mut cmd = ffskill::runner::ffmpeg_base();
        cmd.extend(["-i".into(), whole]);
        let mut cmd =
            ffskill::runner::with_mapped_chapters(cmd, &info, |t| in_film(&played, t), None);
        for x in [
            "-map",
            "0:V",
            "-map",
            "0:a?",
            "-c",
            "copy",
            "-movflags",
            "+faststart",
        ] {
            cmd.push(x.into());
        }
        cmd.push(out.into());
        let made = ffskill::runner::run_ffmpeg_quiet(cmd);
        if made.code != 0 {
            return Err(format!(
                "the chapters were not written: {}",
                made.stderr.trim()
            ));
        }
    }
    Ok(json!({"measurements":{"window":crop,"spans":spans,"played":played}}))
}
/// Where a moment of the source is in the film; the next moment that is played, for one that is not.
fn in_film(played: &[(f64, f64, f64)], t: f64) -> f64 {
    let mut at = 0.;
    for &(a, b, long) in played {
        if t < b {
            return at + (t - a).max(0.) * long / (b - a);
        }
        at += long;
    }
    at
}
pub(super) fn render(k: &str, inputs: &[String], out: &str, p: &mut Value) -> Answer {
    let src = &inputs[0];
    match k {
        "CONCAT" => {
            fields(p, "transition width height fps mode pad_color")?;
            let tr = p
                .as_object_mut()
                .unwrap()
                .remove("transition")
                .unwrap_or(Value::Null);
            if tr.is_null() {
                p["transition"] = json!("none");
            } else {
                fields(&tr, "type duration")?;
                let kind = text(&tr, "type")?;
                let d = seconds(&tr["duration"])?;
                if !(0.01..=10.).contains(&d) || matches!(kind, "stinger" | "none") {
                    return Err("unsupported transition or duration".into());
                }
                p["transition"] = json!(kind);
                p["duration"] = json!(d);
            }
            p.as_object_mut()
                .unwrap()
                .entry("mode")
                .or_insert(json!("pad"));
            p.as_object_mut()
                .unwrap()
                .entry("pad_color")
                .or_insert(json!("black"));
            return media::run(
                "video-editing/concat",
                &json!({"inputs":inputs,"output":out,"params":p}),
            );
        }
        "PUNCH_IN" | "CONDENSE" => return sequence(src, out, p, k == "PUNCH_IN"),
        "OVERLAY" => {
            p["image"] = json!(inputs[1]);
            let map = p.as_object_mut().unwrap();
            map.entry("position").or_insert(json!("top-right"));
            map.entry("margin").or_insert(json!(24));
            if p["position"].is_object() {
                let pos = &p["position"];
                fields(pos, "x y")?;
                p["position"] = json!(format!(
                    "{},{}",
                    pos["x"].as_i64().ok_or("invalid x")?,
                    pos["y"].as_i64().ok_or("invalid y")?
                ));
            }
        }
        "IMAGE_INSERT" => {
            p.as_object_mut().unwrap().entry("fps").or_insert(json!(30));
        }
        "SPEED" => {
            p["factor"] = json!(seconds(&p["factor"])?);
        }
        "FILL" => anchor(p)?,
        _ => (),
    }
    one_step("video-editing", k, src, out, p.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipped_zoom() {
        let b = json!({"x":292,"y":7,"width":28,"height":22});
        assert_eq!(
            window(&b, 2., 320, 180).unwrap(),
            json!({"x":160,"y":0,"width":160,"height":90})
        );
        assert!(window(&b, 2., 318, 180).is_err());
    }
    #[test]
    fn condense() {
        let mut p = json!({"segments":[{"label":"skip","start":1,"end":2},{"label":"fast","start":2,"end":3}],"rules":{"skip":"cut","fast":{"speed":2}}});
        assert_eq!(
            pieces(&p, 4.).unwrap(),
            [(0., 1., 1.), (2., 3., 2.), (3., 4., 1.)]
        );
        p["output"] = json!("removed");
        assert_eq!(pieces(&p, 4.).unwrap(), [(1., 2., 1.)]);
        p["segments"][1]["start"] = json!(1.5);
        assert!(pieces(&p, 4.).is_err());
    }
}
