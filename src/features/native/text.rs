use super::*;
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;

pub(super) fn ttml(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cue {
        start_ms: u64,
        end_ms: u64,
        text: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        language: String,
        cues: Vec<Cue>,
    }
    let Request { language, cues } = parse(doc)?;
    check(
        language
            .split('-')
            .all(|s| !s.is_empty() && s.len() <= 8 && s.bytes().all(|b| b.is_ascii_alphanumeric())),
        "invalid language tag",
    )?;
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><tt xmlns="http://www.w3.org/ns/ttml" xml:lang="{language}"><body><div>"#
    );
    for Cue {
        start_ms,
        end_ms,
        text,
    } in cues
    {
        check(start_ms < end_ms && !text.trim().is_empty(), "invalid cue")?;
        check(
            text.chars().all(|c| {
                matches!(c, '\t' | '\n' | '\r') || c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')
            }),
            "invalid XML character",
        )?;
        let text = text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace("\r\n", "\n")
            .replace(['\r', '\n'], "<br/>");
        xml.push_str(&format!(
            r#"<p begin="{start_ms}ms" end="{end_ms}ms">{text}</p>"#
        ));
    }
    xml.push_str("</div></body></tt>");
    Ok(json!({"ttml":xml}))
}

fn interval(item: &Value) -> Result<(f64, f64), String> {
    let s = item["start"].as_f64().ok_or("missing start")?;
    let e = item["end"].as_f64().ok_or("missing end")?;
    // ASR can emit a word with a timestamp but no measurable duration.
    check(s >= 0. && e >= s, "invalid interval")?;
    Ok((s, e))
}

pub(super) fn find(doc: &Value) -> Answer {
    if doc.get("phrase").is_some() {
        return super::selection::search::find(doc);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        words: Vec<Value>,
        query: String,
    }
    let Request { words, query } = parse(doc)?;
    let normalize = |s: &str| s.trim().nfkc().collect::<String>().to_lowercase();
    let terms: Vec<_> = query.split_whitespace().map(normalize).collect();
    check(
        !terms.is_empty() && terms.len() <= 256,
        "expected 1 to 256 terms",
    )?;
    let mut tokens = vec![];
    let mut prev = 0.;
    for w in &words {
        let (s, _) = interval(w)?;
        check(s >= prev, "unordered words")?;
        prev = s;
        tokens.push(normalize(w["text"].as_str().ok_or("missing word text")?));
    }
    let mut hits = vec![];
    for (i, t) in tokens.windows(terms.len()).enumerate() {
        if t == terms {
            let j = i + t.len();
            let end = words[i..j]
                .iter()
                .filter_map(|w| w["end"].as_f64())
                .reduce(f64::max);
            hits.push(json!({"from":i,"to_exclusive":j,"start":words[i]["start"],"end":end}));
        }
    }
    Ok(json!({"matches":hits}))
}

pub(super) fn assign(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        words: Vec<Value>,
        turns: Vec<Value>,
        one_speaker_per_utterance: Option<bool>,
    }
    let Request {
        mut words,
        turns,
        one_speaker_per_utterance,
    } = parse(doc)?;
    let mut ordered = vec![];
    for turn in &turns {
        let (s, e) = interval(turn)?;
        check(e > s, "empty speaker turn")?;
        let id = turn["speaker_id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("missing speaker_id")?;
        ordered.push((s, e, id));
    }
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
    if one_speaker_per_utterance == Some(true) {
        // Only apply when the caller knows that contiguous speech is by one speaker.
        // Retain all gaps, including tiny gaps, as unlabelled time.
        check(
            ordered.windows(2).all(|w| w[0].1 <= w[1].0),
            "utterance mode requires exclusive turns",
        )?;
        let mut i = 0;
        while i < ordered.len() {
            let mut j = i + 1;
            while j < ordered.len() && ordered[j].0 == ordered[j - 1].1 {
                j += 1
            }
            let mut durations = BTreeMap::new();
            for &(a, b, id) in &ordered[i..j] {
                *durations.entry(id).or_insert(0.) += b - a;
            }
            let best = durations.values().copied().fold(0., f64::max);
            let mut winners = durations.into_iter().filter(|(_, d)| best - d <= 1e-9);
            if let Some((id, _)) = winners.next()
                && winners.next().is_none()
            {
                for row in &mut ordered[i..j] {
                    row.2 = id;
                }
            }
            i = j;
        }
    }
    let mut pending = ordered.into_iter().peekable();
    let mut active = vec![];
    let mut prev = 0.;
    for w in &mut words {
        let (start, end) = interval(w)?;
        check(
            start >= prev && w["speaker_id"].is_null(),
            "need ordered words without existing speaker labels",
        )?;
        prev = start;
        while let Some(t) = pending.next_if(|t| t.0 < end) {
            active.push(t)
        }
        active.retain(|t| t.1 > start);
        // Active turns are sorted by start. Count each instant once per
        // speaker, including when two overlapping analysis windows agree.
        let mut scores = BTreeMap::new();
        let mut covered = BTreeMap::new();
        for &(a, b, id) in &active {
            let through = covered.entry(id).or_insert(start);
            let until = end.min(b);
            *scores.entry(id).or_insert(0.) += (until - through.max(a)).max(0.);
            *through = through.max(until);
        }
        let best = scores.values().copied().fold(0., f64::max);
        let mut winners = scores.iter().filter(|(_, v)| best - **v <= 1e-9);
        let speaker = winners
            .next()
            .filter(|_| best > 1e-9 && winners.next().is_none())
            .map(|p| p.0);
        w["speaker_id"] = json!(speaker);
    }
    Ok(json!({"words":words}))
}

mod compose;
mod lines;
pub(super) fn generate(doc: &Value) -> Answer {
    compose::generate(doc)
}

#[cfg(test)]
mod word_tests {
    use super::*;
    #[test]
    fn unknown_duration_and_utterance_labels() {
        let mut doc = json!({"words":[{"start":0,"end":0.1},{"start":0.5,"end":0.5},{"start":1,"end":1.2}],
            "turns":[{"start":0,"end":0.2,"speaker_id":"a"},{"start":0.2,"end":1,"speaker_id":"b"},{"start":1.1,"end":2,"speaker_id":"a"}]});
        let original = assign(&doc).unwrap();
        assert_eq!(original["words"][0]["speaker_id"], "a");
        assert!(original["words"][1]["speaker_id"].is_null());
        doc["one_speaker_per_utterance"] = json!(true);
        let merged = assign(&doc).unwrap();
        assert_eq!(merged["words"][0]["speaker_id"], "b");
        assert_eq!(merged["words"][2]["speaker_id"], "a");
        assert!(merged["words"][1]["speaker_id"].is_null());
        doc["turns"][1]["start"] = json!(0.1);
        assert!(assign(&doc).is_err());
        doc["turns"][1]["end"] = json!(0.1);
        assert!(assign(&doc).is_err());
    }
}
