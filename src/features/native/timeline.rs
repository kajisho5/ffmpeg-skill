use super::*;

pub(super) fn ripple(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        rate: String,
        frames: u64,
        job: Value,
    }
    let Request { rate, frames, job } = parse(doc)?;
    editing::ripple::plan(&job.to_string(), &rate, frames)
}

pub(super) fn conform(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    struct Position {
        frame: u64,
    }
    #[derive(Deserialize)]
    struct Event {
        source_in: Position,
        source_out: Position,
        record_in: Position,
        record_out: Position,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        events: Vec<Event>,
        start_frame: u64,
        end_frame: u64,
    }
    let Request {
        events,
        start_frame,
        end_frame,
    } = parse(doc)?;
    check(start_frame < end_frame, "empty record window")?;
    let mut ranges = vec![];
    let mut record = 0u64;
    for e in events {
        let (start, end) = (e.source_in.frame, e.source_out.frame);
        let record_end = e.record_out.frame;
        check(
            start < end
                && record == e.record_in.frame
                && record_end.checked_sub(record) == Some(end - start),
            "need contiguous 1x record edits starting at zero",
        )?;
        let p = editing::placement::Placement {
            start,
            end,
            record,
            record_end,
        };
        if let Some((a, b)) = p.source_between(start_frame, end_frame) {
            ranges.push(json!({"source_in":a,"source_out":b,"record_in":record.max(start_frame),"record_out":end_frame.min(record_end)}));
        }
        record = record_end;
    }
    check(end_frame <= record, "window outside edit")?;
    Ok(json!({"ranges":ranges}))
}

// Half-open windows, shared boundaries rounded once (nearest, ties up).
pub(super) fn frames(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        fps: [u32; 2],
        intervals_ms: Vec<[u64; 2]>,
    }
    let Request {
        fps: [num, den],
        intervals_ms,
    } = parse(doc)?;
    check(num > 0 && den > 0, "invalid fps")?;
    let d = u128::from(den) * 1000;
    let at = |ms: u64| (u128::from(ms) * u128::from(num) + d / 2) / d;
    let mut sequences = vec![];
    for [start, end] in intervals_ms {
        let (from, to) = (at(start), at(end));
        check(from < to && to < 1 << 53, "empty or out-of-range sequence")?;
        sequences.push(json!({"from":from,"durationInFrames":to-from}));
    }
    Ok(json!({"sequences":sequences}))
}

pub(super) fn chapters(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Slide {
        index: u32,
        start: f64,
        end: f64,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        slides: Vec<Slide>,
        titles: Vec<String>,
        min_chapter: f64,
    }
    let Request {
        slides,
        titles,
        min_chapter,
    } = parse(doc)?;
    check(
        !slides.is_empty() && min_chapter >= 0.,
        "need slides and a nonnegative minimum",
    )?;
    let mut previous = 0.;
    let mut out: Vec<Value> = vec![];
    for s in slides {
        check(
            s.index > 0 && s.start >= previous && s.end > s.start,
            "invalid slide number or out-of-order slides",
        )?;
        previous = s.end;
        if let Some(last) = out.last_mut()
            && s.end - s.start < min_chapter
        {
            last["end"] = json!(s.end);
            last["slides"].as_array_mut().unwrap().push(json!(s.index));
        } else {
            let title = titles
                .get(s.index as usize - 1)
                .cloned()
                .unwrap_or_else(|| format!("Slide {}", s.index));
            let start = if out.is_empty() { 0. } else { s.start };
            out.push(json!({"start":start,"end":s.end,"title":title,"slides":[s.index]}));
        }
    }
    Ok(json!({"chapters":out}))
}

pub(super) fn highlights(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Observation {
        start: f64,
        end: f64,
        score: f64,
        reason: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        observations: Vec<Observation>,
        budget_seconds: f64,
    }
    let Request {
        mut observations,
        budget_seconds,
    } = parse(doc)?;
    check(budget_seconds > 0., "invalid duration budget")?;
    observations.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut clips: Vec<Observation> = vec![];
    let mut used = 0.;
    for o in observations {
        check(
            o.start >= 0. && o.end > o.start && !o.reason.trim().is_empty(),
            "invalid interval or missing evidence",
        )?;
        let n = o.end - o.start;
        if used + n <= budget_seconds && clips.iter().all(|p| o.end <= p.start || o.start >= p.end)
        {
            check(clips.len() < 1000, "too many selected clips")?;
            used += n;
            clips.push(o);
        }
    }
    clips.sort_by(|a, b| a.start.total_cmp(&b.start));
    let keep: Vec<_> = clips
        .iter()
        .map(|o| json!({"start":o.start,"end":o.end}))
        .collect();
    let evidence: Vec<_> = clips
        .iter()
        .map(|o| json!({"score":o.score,"reason":o.reason}))
        .collect();
    check(!keep.is_empty(), "no observed interval fits the budget")?;
    Ok(json!({"cut_params":{"keep":keep,"precision":"frame"},"evidence":evidence,"seconds":used}))
}

pub(super) fn cues(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cue {
        source: String,
        provenance: String,
        start: f64,
        end: f64,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        duration: f64,
        cues: Vec<Cue>,
    }
    let Request { duration, mut cues } = parse(doc)?;
    check(duration > 0., "invalid program duration")?;
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut mix = vec![];
    for c in cues {
        check(
            c.start >= 0. && c.end > c.start && c.end <= duration,
            "cue outside program",
        )?;
        check(
            !c.source.trim().is_empty() && !c.provenance.trim().is_empty(),
            "source and provenance required",
        )?;
        mix.push(json!({"source":c.source,"provenance":c.provenance,"offset":c.start,"duration":c.end-c.start}));
    }
    Ok(json!({"mix":mix}))
}
