//! Approved speaker labels are attached to positions by the editor. No
//! label, face size or voice alone establishes where somebody sits.
use super::wish::{self, See, View, Wish};
use super::work::{Timing, Work};
use ffskill::state::die;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    clock: Clock,
    speakers: BTreeMap<String, String>,
    turns: Option<Vec<Turn>>,
    diarization: Option<String>,
    #[serde(default)]
    minimum: f64,
    #[serde(default)]
    min_confidence: f64,
    #[serde(default)]
    fallback: Fallback,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Clock {
    Source,
    Output,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Fallback {
    #[default]
    Wide,
    Hold,
    Review,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    speaker_id: Option<String>,
    start: f64,
    end: f64,
    confidence: Option<f64>,
    focus: Option<String>,
}

#[derive(Default)]
pub struct Switches {
    pub views: Vec<View>,
    pub report: Vec<Value>,
}

fn target(value: &str) -> See {
    match value {
        "wide" | "all" => See::All,
        _ => See::At(
            wish::focus(value)
                .unwrap_or_else(|| die(format!("--speaker-plan: invalid position {value}"))),
        ),
    }
}

// Read saved CLI output only. No worker is launched, including through MCP.
fn suggestions(path: &str) -> (Vec<Turn>, &'static str) {
    let text = ffskill::analysis::read_text_or_die(path, "--speaker-plan diarization");
    let doc: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| die(format!("--speaker-plan: {path}: {e}")));
    if doc["status"] != "completed" || doc["operation"] != "diarization/infer" {
        die(format!(
            "--speaker-plan: expected completed diarization/infer output in {path}"
        ));
    }
    let (key, rows) = crate::features::diarization_turns(&doc["result"])
        .unwrap_or_else(|e| die(format!("--speaker-plan: {path}: {e}")));
    if rows.len() > 10000 {
        die("--speaker-plan: expected at most 10000 turns");
    }
    let turns = rows
        .iter()
        .map(|r| Turn {
            start: r[0].as_f64().unwrap(),
            end: r[1].as_f64().unwrap(),
            speaker_id: Some(r[2].as_str().unwrap().to_owned()),
            confidence: None,
            focus: None,
        })
        .collect();
    (turns, key)
}

pub fn read(path: &str, w: &Wish, work: &Work) -> Switches {
    let text = ffskill::analysis::read_text_or_die(path, "--speaker-plan");
    let plan: Plan =
        serde_json::from_str(&text).unwrap_or_else(|e| die(format!("--speaker-plan {path}: {e}")));
    let (turns, evidence) = match (plan.turns, plan.diarization) {
        (Some(turns), None) => (turns, "turns"),
        (None, Some(file)) => suggestions(&file),
        _ => die("--speaker-plan: give exactly one of turns or diarization"),
    };
    let prob = |p: f64| (0.0..=1.).contains(&p);
    if !prob(plan.min_confidence) || plan.minimum < 0. || turns.len() > 10000 {
        die(
            "--speaker-plan: expected min_confidence in 0..1, nonnegative minimum and at most 10000 turns",
        );
    }
    for (id, value) in &plan.speakers {
        if id.trim().is_empty() {
            die("--speaker-plan: empty speaker label");
        }
        target(value);
    }
    let frame = |t: f64| {
        ((t * work.frame.rate.0 as f64 / work.frame.rate.1 as f64).round() as u64)
            .min(work.frame.frames)
    };
    let mut out = Switches::default();
    let mut events: BTreeMap<u64, Vec<(usize, bool)>> = BTreeMap::new();
    events.entry(0).or_default();
    events.entry(work.frame.frames).or_default();
    let parts = matches!(plan.clock, Clock::Source).then(|| work.source_clock(w.speed));
    for (i, t) in turns.iter().enumerate() {
        if t.start < 0. || t.end <= t.start || t.confidence.is_some_and(|x| !prob(x)) {
            die(format!(
                "--speaker-plan: invalid interval or confidence at turn {}",
                i + 1
            ));
        }
        if let Some(f) = &t.focus {
            target(f);
        }
        let ranges = match &parts {
            Some(p) => Timing::across(p, t.start, t.end),
            None => vec![(t.start, t.end)],
        };
        let mut kept = false;
        for (a, b) in ranges {
            let (a, b) = (frame(a), frame(b));
            if b <= a {
                continue;
            }
            events.entry(a).or_default().push((i, true));
            events.entry(b).or_default().push((i, false));
            kept = true;
        }
        if !kept {
            out.report.push(json!({"turn":i+1,"reason":"outside_edit"}));
        }
    }
    // A timed --focus always wins, including a wide override across several turns.
    for v in &w.views {
        events.entry(frame(v.from)).or_default();
        if let Some(t) = v.to {
            events.entry(frame(t)).or_default();
        }
    }
    let mut active = BTreeSet::<usize>::new();
    struct Span<'a> {
        start: u64,
        end: u64,
        until: u64,
        label: Option<&'a str>,
        choice: Option<(String, See)>,
        reason: &'static str,
    }
    let mut spans = vec![];
    let mut events = events.into_iter().peekable();
    while let Some((a, changes)) = events.next() {
        let Some(&(b, _)) = events.peek() else {
            break;
        };
        for (i, on) in changes {
            if on {
                active.insert(i);
            } else {
                active.remove(&i);
            }
        }

        let manual = w
            .views
            .iter()
            .rev()
            .find(|v| frame(v.from) <= a && v.to.is_none_or(|t| frame(t) >= b));
        let mut requested = None;
        let mut label = None;
        let mut reason = match active.len() {
            0 => "silence",
            1 => {
                let t = &turns[*active.first().unwrap()];
                label = t.speaker_id.as_deref();
                if t.confidence.unwrap_or(0.) < plan.min_confidence {
                    "low_confidence"
                } else if let Some(pos) = t
                    .focus
                    .as_ref()
                    .or_else(|| label.and_then(|id| plan.speakers.get(id)))
                {
                    requested = Some(pos.as_str());
                    if t.focus.is_some() {
                        "anchor"
                    } else {
                        "mapped"
                    }
                } else {
                    "unknown"
                }
            }
            _ => "overlap",
        };
        let choice = if let Some(v) = manual {
            reason = "manual";
            Some((v.said.clone(), v.see))
        } else if let Some(pos) = requested {
            Some((pos.to_owned(), target(pos)))
        } else {
            match plan.fallback {
                Fallback::Hold => None,
                Fallback::Review if !ffskill::state::st().dry_run => die(format!(
                    "--speaker-plan: {reason} at {:.3}s needs --focus or an explicit fallback",
                    work.frame.seconds(a)
                )),
                _ => Some(("wide".into(), See::All)),
            }
        };
        spans.push(Span {
            start: a,
            end: b,
            until: b,
            label,
            choice,
            reason,
        });
    }
    // Look ahead once. Adjacent turns on the same view form one requested
    // shot even when evidence or speaker labels change at the boundary.
    for i in (1..spans.len()).rev() {
        if let (Some((_, a)), Some((_, b))) = (&spans[i - 1].choice, &spans[i].choice)
            && a == b
        {
            spans[i - 1].until = spans[i].until;
        }
    }
    let mut last = ("wide".to_owned(), See::All);
    let minimum =
        (plan.minimum * work.frame.rate.0 as f64 / work.frame.rate.1 as f64 - 1e-9).ceil() as u64;
    let mut unlocked = 0;
    for span in spans {
        let mut emit = |a: u64, b: u64, choice: &(String, See), reason: &str| {
            if a >= b {
                return;
            }
            let (from, to) = (work.frame.seconds(a), work.frame.seconds(b));
            let (said, see) = choice;
            out.report.push(
                json!({"from":from,"to":to,"speaker_id":span.label,"evidence":evidence,"focus":said,"reason":reason,
                "review":!matches!(reason,"mapped"|"anchor"|"manual")}),
            );
            match out.views.last_mut() {
                Some(prev) if prev.see == *see => prev.to = Some(to),
                _ => out.views.push(View {
                    said: said.clone(),
                    see: *see,
                    from,
                    to: Some(to),
                }),
            }
        };
        let choice = span.choice.unwrap_or_else(|| last.clone());
        let mut start = span.start;
        if choice.1 != last.1 {
            // A pause or an overlap too short for a shot of its own does not leave the speaker, or
            // the wide view would hold on into the next words.
            if span.reason != "manual" && span.until - span.start < minimum {
                emit(span.start, span.end, &last, "minimum");
                continue;
            }
            if matches!(span.reason, "mapped" | "anchor") {
                start = start.max(unlocked);
                if start >= span.end || span.until.saturating_sub(start) < minimum {
                    emit(span.start, span.end, &last, "minimum");
                    continue;
                }
                emit(span.start, start, &last, "minimum");
            }
            unlocked = start.saturating_add(minimum);
        }
        emit(start, span.end, &choice, span.reason);
        last = choice;
    }
    out
}
