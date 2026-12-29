use super::*;
use std::collections::BTreeMap;

fn counts(doc: &Value) -> Value {
    let current = doc.get("stream_counts");
    let measured = current.and_then(|s| s.get("subtitle"));
    let old = doc.get("subtitle_streams");
    let legacy = old.and_then(|s| s.as_u64().or_else(|| s.as_array().map(|v| v.len() as u64)));
    let subtitle = if current.is_some_and(|v| !v.is_object()) {
        None
    } else {
        match (old, measured) {
            (Some(_), Some(n)) if legacy != n.as_u64() => None,
            (_, Some(n)) => n.as_u64(),
            _ => legacy,
        }
    };
    json!({"data":ffskill::probe::data_count(doc),"subtitle":subtitle})
}

fn verdict(failed: bool, unknown: bool) -> &'static str {
    if failed {
        "FAIL"
    } else if unknown {
        "UNKNOWN"
    } else {
        "PASS"
    }
}

pub(super) fn streams(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        input: Value,
        output: Option<Value>,
    }
    let Request { input, output } = parse(doc)?;
    let input = counts(&input);
    let output = output.as_ref().map(counts);
    let mut lost = vec![];
    let mut unknown = false;
    for k in ["data", "subtitle"] {
        match (
            input[k].as_u64(),
            output.as_ref().and_then(|o| o[k].as_u64()),
        ) {
            (Some(a), Some(b)) if b < a => lost.push(k),
            (Some(_), Some(_)) => (),
            _ => unknown = true,
        }
    }
    Ok(
        json!({"input":input,"output":output,"lost":lost,"verdict":verdict(!lost.is_empty(),unknown)}),
    )
}

type Inventory = BTreeMap<String, String>;
pub(super) fn inventory(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        source: Inventory,
        copy: Inventory,
    }
    let Request { source, copy } = parse(doc)?;
    for (path, hash) in source.iter().chain(&copy) {
        check(
            !path.trim().is_empty()
                && hash.len() == 64
                && hash.bytes().all(|c| c.is_ascii_hexdigit()),
            "expected file name and SHA-256 hex digest",
        )?;
    }
    let mut missing = vec![];
    let mut changed = vec![];
    for (path, hash) in &source {
        match copy.get(path) {
            None => missing.push(path),
            Some(h) if !hash.eq_ignore_ascii_case(h) => changed.push(path),
            _ => (),
        }
    }
    let extra: Vec<_> = copy.keys().filter(|p| !source.contains_key(*p)).collect();
    Ok(
        json!({"verdict":verdict(!missing.is_empty()||!changed.is_empty()||!extra.is_empty(),source.is_empty()),"missing":missing,"changed":changed,"extra":extra}),
    )
}

pub(super) fn render(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        expected: Value,
        measured: Value,
    }
    let Request { expected, measured } = parse(doc)?;
    let wants = expected.as_object().ok_or("expected must be an object")?;
    check(
        !wants.is_empty() && measured.is_object(),
        "need requested and measured properties",
    )?;
    let mut missing = vec![];
    let mut mismatch = vec![];
    for (k, v) in wants {
        let valid = |v: &Value| match k.as_str() {
            "width" | "height" => v.as_u64().is_some_and(|n| n > 0),
            "fps" => v.as_f64().is_some_and(|n| n > 0.0),
            "alpha" | "audio" => v.is_boolean(),
            _ => false,
        };
        check(valid(v), "unsupported property or invalid expected value")?;
        let actual = &measured[k];
        if !valid(actual) {
            missing.push(k)
        } else if if k == "fps" {
            (actual.as_f64().unwrap() - v.as_f64().unwrap()).abs() > 0.0005
        } else {
            actual != v
        } {
            mismatch.push(k)
        }
    }
    Ok(
        json!({"verdict":verdict(!mismatch.is_empty(),!missing.is_empty()),"missing":missing,"mismatch":mismatch}),
    )
}

/// qc-skill rules.match_cuts. Nearest-unused detection, earlier on ties.
pub(super) fn cuts(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        expected: Vec<f64>,
        detected: Option<Vec<f64>>,
        fps: f64,
        window_sec: f64,
    }
    let Request {
        mut expected,
        detected,
        fps,
        window_sec,
    } = parse(doc)?;
    check(
        fps > 0.
            && fps <= 1000.
            && window_sec >= 0.
            && expected.iter().all(|v| (0.0..1e9).contains(v)),
        "invalid cut times or rate",
    )?;
    let Some(detected) = detected else {
        return Ok(json!({"verdict":"UNKNOWN","reason":"no measurement"}));
    };
    check(
        detected.iter().all(|v| (0.0..1e9).contains(v))
            && detected.windows(2).all(|v| v[0] <= v[1])
            && expected.len().saturating_mul(detected.len()) <= 20_000_000,
        "expected ordered detections within comparison budget",
    )?;
    expected.sort_by(f64::total_cmp);
    let mut used = vec![false; detected.len()];
    let mut missing = vec![];
    let mut matched = vec![];
    let mut max = 0f64;
    for e in expected {
        let mut best = None;
        let mut diff = f64::INFINITY;
        for (i, d) in detected.iter().enumerate() {
            let dist = (e - d).abs();
            if !used[i] && dist <= window_sec + 1e-9 && dist < diff - 1e-12 {
                best = Some(i);
                diff = dist
            }
        }
        if let Some(i) = best {
            used[i] = true;
            let err = ffskill::round_to(diff * fps, 3);
            max = max.max(err);
            matched.push(json!({"expected":e,"detected":detected[i],"error_frames":err}));
        } else {
            missing.push(e)
        }
    }
    let extra: Vec<_> = detected
        .into_iter()
        .zip(used)
        .filter_map(|(t, u)| (!u).then_some(t))
        .collect();
    Ok(
        json!({"verdict":verdict(!missing.is_empty()||!extra.is_empty(),false),"matched":matched,"missing":missing,"extra":extra,"max_error_frames":max}),
    )
}
/// Assign by word midpoint. The latest-starting active cue takes the word.
pub(super) fn sync(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cue {
        index: u64,
        start: f64,
        end: f64,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        cues: Vec<Cue>,
        words: Vec<Value>,
    }
    let Request { cues, words } = parse(doc)?;
    let mut groups = BTreeMap::new();
    let mut reach = Vec::with_capacity(cues.len());
    let mut last = 0f64;
    let mut end = 0f64;
    for c in &cues {
        check(
            c.start >= last && c.start < c.end && groups.insert(c.index, Vec::new()).is_none(),
            "expected ordered cues with distinct indices",
        )?;
        last = c.start;
        end = end.max(c.end);
        reach.push(end)
    }
    let mut unassigned = vec![];
    let mut iterations = 0;
    for w in words {
        let a = w["start"].as_f64().ok_or("missing word start")?;
        let b = w["end"].as_f64().ok_or("missing word end")?;
        check(a >= 0. && b >= a && w["position"].is_u64(), "invalid word")?;
        let mid = (a + b) / 2.;
        let mut j = cues.partition_point(|c| c.start <= mid);
        let mut found = None;
        while j > 0 && reach[j - 1] > mid {
            iterations += 1;
            check(iterations <= 10_000_000, "too many overlapping cues")?;
            j -= 1;
            if cues[j].end > mid {
                found = Some(cues[j].index);
                break;
            }
        }
        if let Some(i) = found {
            groups.get_mut(&i).unwrap().push(w)
        } else {
            unassigned.push(w)
        }
    }
    for words in groups.values_mut() {
        words.sort_by_key(|w| w["position"].as_u64())
    }
    Ok(json!({"groups":groups,"unassigned":unassigned}))
}

pub(super) fn budget(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Budget {
        max_analysis_calls: Option<u64>,
        timeout: Option<f64>,
        max_total_seconds: Option<f64>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        budget: Budget,
        elapsed: Vec<f64>,
        request_timeout: Option<f64>,
    }
    let Request {
        budget,
        elapsed,
        request_timeout,
    } = parse(doc)?;
    check(
        [budget.timeout, budget.max_total_seconds, request_timeout]
            .into_iter()
            .flatten()
            .all(|t| t > 0.)
            && elapsed.iter().all(|t| (0.0..1e9).contains(t)),
        "invalid timing budget",
    )?;
    let seconds = elapsed.iter().sum::<f64>();
    let calls = elapsed.len() as u64;
    let allowed = budget.max_analysis_calls.is_none_or(|n| calls < n)
        && budget.max_total_seconds.is_none_or(|s| seconds < s);
    let left = budget.max_total_seconds.map(|s| (s - seconds).max(0.001));
    let timeout = [request_timeout, budget.timeout, left]
        .into_iter()
        .flatten()
        .reduce(f64::min);
    Ok(
        json!({"allowed":allowed,"effective_timeout":allowed.then_some(timeout),"calls":calls,"seconds":ffskill::round_to(seconds,3)}),
    )
}
