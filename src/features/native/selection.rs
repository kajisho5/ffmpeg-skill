//! Turn transcript selections into the windows consumed by editing::ripple.
//! Word ranges include both ends, unlike frame intervals.
pub(super) mod search;
use super::*;
use ffskill::round_to;
use std::collections::BTreeSet;
#[derive(Deserialize)]
struct Transcript {
    duration: Option<f64>,
    language: Option<String>,
    segments: Vec<Segment>,
}
#[derive(Deserialize)]
struct Segment {
    id: String,
    start: f64,
    end: f64,
    text: String,
    speaker_id: Option<String>,
    words: Option<Vec<Word>>,
}
#[derive(Deserialize)]
struct Word {
    index: Option<usize>,
    start: f64,
    end: f64,
    text: String,
    speaker_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    transcript: Transcript,
    mode: String,
    overlap: Option<String>,
    #[serde(default)]
    words: Vec<[usize; 2]>,
    #[serde(default)]
    segments: Vec<String>,
}
struct Unit {
    pos: usize,
    segment: usize,
    word: Word,
    removed: bool,
}
fn t(v: f64) -> f64 {
    round_to(v, 6)
}
fn span(
    run: &[Unit],
    window: [f64; 2],
    previous: Option<f64>,
    next: Option<f64>,
    doc: &Transcript,
    duration: f64,
    i: usize,
) -> Value {
    let lo = t(previous.unwrap_or(0.));
    let hi = t(next.unwrap_or(duration));
    let mut speakers = vec![];
    let mut speech = 0.;
    for u in run {
        speech += u.word.end - u.word.start;
        if let Some(s) = &u.word.speaker_id
            && !speakers.contains(&s)
        {
            speakers.push(s);
        }
    }
    let mut units: Vec<_> = run.iter().collect();
    units.sort_by_key(|u| u.pos);
    let mut indices: Vec<[usize; 2]> = vec![];
    let mut segments = vec![];
    for u in &units {
        let id = &doc.segments[u.segment].id;
        if segments.last() != Some(&id) {
            segments.push(id);
        }
        if let Some(k) = u.word.index {
            if let Some(last) = indices.last_mut()
                && k == last[1] + 1
            {
                last[1] = k
            } else {
                indices.push([k, k])
            }
        }
    }
    let spaced = units
        .iter()
        .any(|u| u.word.text.starts_with(char::is_whitespace));
    let joiner = if spaced
        || matches!(
            doc.language.as_deref(),
            Some("ja" | "zh" | "yue" | "th" | "lo" | "km" | "my" | "bo")
        ) {
        ""
    } else {
        " "
    };
    let text = units
        .iter()
        .map(|u| {
            if spaced {
                u.word.text.as_str()
            } else {
                u.word.text.trim()
            }
        })
        .collect::<Vec<_>>()
        .join(joiner);
    let (a, b) = (t(window[0]), t(window[1]));
    json!({"start":a,"end":b,"in":{"lo":lo,"hi":a,"after_kept":previous.is_some()},"out":{"lo":b,"hi":hi,"before_kept":next.is_some()},"id":format!("r{i}"),"word_ranges":indices,"units":run.len(),"segment_ids":segments,"speaker_ids":speakers,"text":text.trim(),"speech_seconds":t(speech),"most_seconds":t(hi-lo)})
}
pub(super) fn select(doc: &Value) -> Answer {
    let Request {
        mut transcript,
        mode,
        overlap,
        mut words,
        segments,
    } = parse(doc)?;
    let include = overlap.as_deref() == Some("include");
    check(
        matches!(mode.as_str(), "remove" | "keep")
            && (include || matches!(overlap.as_deref(), None | Some("refuse"))),
        "expected remove/keep and refuse/include",
    )?;
    let keep = mode == "keep";
    words.sort_unstable();
    check(
        words.iter().all(|[a, b]| a <= b) && words.windows(2).all(|w| w[0][1] < w[1][0]),
        "invalid or overlapping word ranges",
    )?;
    let mut ids = BTreeSet::new();
    let mut selected: BTreeSet<_> = segments.iter().collect();
    check(
        selected.len() == segments.len() && !(words.is_empty() && selected.is_empty()),
        "empty or duplicate selection",
    )?;
    let mut units = vec![];
    let mut index = 0;
    let mut end = 0f64;
    for (segment, s) in transcript.segments.iter_mut().enumerate() {
        check(
            !s.id.is_empty() && ids.insert(s.id.clone()),
            "duplicate segment id",
        )?;
        let whole = selected.remove(&s.id);
        let mut list = s.words.take().unwrap_or_default();
        let timed = !list.is_empty();
        if !timed {
            list.push(Word {
                index: None,
                start: s.start,
                end: s.end,
                text: s.text.clone(),
                speaker_id: s.speaker_id.clone(),
            })
        }
        for mut word in list {
            check(
                word.start >= 0. && word.end > word.start && word.end <= 1e9,
                "invalid unit time",
            )?;
            end = end.max(word.end);
            let mut hit = whole;
            if timed {
                check(
                    word.index.is_none_or(|i| i == index),
                    "expected contiguous global word indices",
                )?;
                word.index = Some(index);
                word.speaker_id = word.speaker_id.or_else(|| s.speaker_id.clone());
                let i = words.partition_point(|r| r[1] < index);
                hit |= words.get(i).is_some_and(|r| r[0] <= index);
                index += 1;
            }
            units.push(Unit {
                pos: units.len(),
                segment,
                word,
                removed: hit != keep,
            });
        }
    }
    let duration = transcript.duration.unwrap_or(end);
    check(
        duration >= end
            && duration <= 1e9
            && selected.is_empty()
            && words.last().is_none_or(|r| r[1] < index),
        "duration, segment or word outside transcript",
    )?;
    units.sort_by(|a, b| {
        a.word
            .start
            .total_cmp(&b.word.start)
            .then(a.word.end.total_cmp(&b.word.end))
    });
    // The closure of overlaps is a connected component on the time line.
    let mut included = vec![];
    let mut i = 0;
    while i < units.len() {
        let mut j = i + 1;
        let mut limit = units[i].word.end;
        while j < units.len() && units[j].word.start < limit {
            limit = limit.max(units[j].word.end);
            j += 1
        }
        if units[i..j].iter().any(|u| u.removed) {
            for u in &mut units[i..j] {
                if !u.removed {
                    check(include, "selection overlaps kept speech")?;
                    included.push(u.pos);
                    u.removed = true;
                }
            }
        }
        i = j;
    }
    check(
        units.iter().any(|u| !u.removed),
        "selection removes all speech",
    )?;
    let mut spans = vec![];
    let mut prev = None::<f64>;
    if keep && !units[0].removed && units[0].word.start > 0. {
        spans.push(span(
            &[],
            [0., 0.],
            None,
            Some(units[0].word.start),
            &transcript,
            duration,
            1,
        ));
    }
    let mut i = 0;
    while i < units.len() {
        let u = &units[i];
        if !u.removed {
            prev = Some(prev.unwrap_or(0.).max(u.word.end));
            i += 1;
            continue;
        }
        let a = i;
        let mut e = u.word.end;
        while i < units.len() && units[i].removed {
            e = e.max(units[i].word.end);
            i += 1
        }
        let next = units.get(i).map(|u| u.word.start);
        spans.push(span(
            &units[a..i],
            [u.word.start, e],
            prev,
            next,
            &transcript,
            duration,
            spans.len() + 1,
        ));
    }
    if keep && prev == Some(end) && end < duration {
        spans.push(span(
            &[],
            [duration, duration],
            prev,
            None,
            &transcript,
            duration,
            spans.len() + 1,
        ));
    }
    check(
        !spans.is_empty() && spans.len() <= 5000,
        "expected 1..5000 removal spans",
    )?;
    Ok(json!({"spans":spans,"included_positions":included,"applied":false}))
}
