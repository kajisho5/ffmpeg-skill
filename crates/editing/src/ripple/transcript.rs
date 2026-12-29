//! Word ownership is decided on the source clock, before clipping either edge.
use super::{Tick, Timeline};
use serde_json::{Value, json};

fn interval(v: &Value, tl: &Timeline) -> Result<(Tick, Tick), String> {
    let start = tl.clock.time(&v["start"])?;
    let end = tl.clock.time(&v["end"])?;
    if start > end || end > tl.clock.total * tl.clock.frame + tl.clock.second / 1000 {
        return Err("reversed transcript interval or time beyond source".into());
    }
    Ok((start, end))
}

fn position(tl: &Timeline, t: Tick) -> Value {
    json!(super::round(tl.map(t) * 1_000_000, tl.clock.second) as f64 / 1_000_000.0)
}

pub(super) fn retime(mut doc: Value, tl: &Timeline) -> Result<Value, String> {
    let joiner = match doc["language"].as_str() {
        Some("ja" | "zh" | "yue" | "th" | "lo" | "km" | "my" | "bo") => "",
        _ => " ",
    };
    let segments = doc
        .get_mut("segments")
        .ok_or("transcript requires segments")?
        .take();
    let Value::Array(segments) = segments else {
        return Err("transcript requires segments".into());
    };
    let (mut removed, mut shortened, mut dropped, mut index) = (0, 0, 0, 0);
    let mut out = vec![];
    for (i, mut seg) in segments.into_iter().enumerate() {
        let (a, b) = interval(&seg, tl).map_err(|e| format!("segments[{i}]: {e}"))?;
        if !seg["words"].is_null() && !seg["words"].is_array() {
            return Err(format!("segments[{i}].words must be an array or null"));
        }
        if let Some(words) = seg["words"].as_array_mut().filter(|w| !w.is_empty()) {
            let count = words.len();
            let mut kept = vec![];
            for (j, mut word) in words.drain(..).enumerate() {
                let (s, e) =
                    interval(&word, tl).map_err(|e| format!("segments[{i}].words[{j}]: {e}"))?;
                if !word["text"].is_string() {
                    return Err(format!("segments[{i}].words[{j}] needs text"));
                }
                if !tl.keeps_middle(s, e) {
                    removed += 1;
                    continue;
                }
                word["start"] = position(tl, s);
                word["end"] = position(tl, e);
                if word.get("index").is_some() {
                    word["index"] = json!(index)
                }
                index += 1;
                kept.push(word);
            }
            if kept.is_empty() {
                dropped += 1;
                continue;
            }
            if count != kept.len() {
                shortened += 1;
                let tokens: Vec<_> = kept.iter().map(|v| v["text"].as_str().unwrap()).collect();
                let text = if tokens.iter().any(|t| t.starts_with(char::is_whitespace)) {
                    tokens.concat().trim().to_owned()
                } else {
                    tokens
                        .iter()
                        .map(|s| s.trim())
                        .collect::<Vec<_>>()
                        .join(joiner)
                };
                seg["text"] = json!(text);
                seg["raw_text"] = json!(text);
            }
            seg["start"] = kept[0]["start"].clone();
            seg["end"] = kept.last().unwrap()["end"].clone();
            seg["words"] = Value::Array(kept);
        } else {
            if !tl.keeps_middle(a, b) {
                dropped += 1;
                continue;
            }
            seg["start"] = position(tl, a);
            seg["end"] = position(tl, b);
        }
        if seg["end"].as_f64() <= seg["start"].as_f64() {
            return Err(format!(
                "segments[{i}] has no positive duration after ripple"
            ));
        }
        out.push(seg);
    }
    doc["segments"] = Value::Array(out);
    doc["duration"] = position(tl, tl.clock.total * tl.clock.frame);
    if doc["source"].get("media_duration").is_some() {
        doc["source"]["media_duration"] = doc["duration"].clone()
    }
    let id = doc["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .unwrap_or("transcript");
    doc["id"] = json!(format!("{id}.rippled"));
    if doc["warnings"].is_null() {
        doc["warnings"] = json!([])
    }
    doc["warnings"].as_array_mut().ok_or("transcript warnings must be an array")?.push(json!(format!(
        "retimed by video-editing-skill ripple (ripple@1) to the cut programme: {removed} word(s) and {dropped} segment(s) removed; source identity fields describe the uncut source")));
    Ok(
        json!({"document":doc,"counts":{"words_removed":removed,"segments_removed":dropped,"segments_shortened":shortened}}),
    )
}
