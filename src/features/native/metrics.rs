//! Recognition post-processing. These routines evaluate observations supplied
//! by the caller. An absent model cannot produce a synthetic observation.
use super::*;
use ffskill::round_to;
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

type Rect = [f64; 4];
fn iou([x, y, w, h]: Rect, [u, v, a, b]: Rect) -> f64 {
    let area = ((x + w).min(u + a) - x.max(u)).max(0.) * ((y + h).min(v + b) - y.max(v)).max(0.);
    area / (w * h + a * b - area)
}
pub(super) fn boxes(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        truth: Vec<Rect>,
        found: Vec<Rect>,
        threshold: f64,
    }
    let Request {
        truth,
        found,
        threshold,
    } = parse(doc)?;
    check(
        (0.0..=1.).contains(&threshold)
            && truth.len().saturating_mul(found.len()) <= 1_000_000
            && truth.iter().chain(&found).all(|r| {
                r[2] > 0. && r[3] > 0. && r.iter().all(|n| n.abs() <= 1e10) && r[2] * r[3] > 1e-20
            }),
        "invalid boxes, threshold or more than 1 million pairs",
    )?;
    let mut scores = vec![];
    for (i, &a) in truth.iter().enumerate() {
        for (j, &b) in found.iter().enumerate() {
            let score = iou(a, b);
            if score > 0. && score >= threshold {
                scores.push((score, i, j))
            }
        }
    }
    scores.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
    let (mut used, mut taken) = (vec![false; truth.len()], vec![false; found.len()]);
    let mut pairs = vec![];
    for (score, i, j) in scores {
        if !used[i] && !taken[j] {
            used[i] = true;
            taken[j] = true;
            pairs.push(json!({"truth":i,"found":j,"iou":round_to(score,4)}));
        }
    }
    let missed: Vec<_> = (0..truth.len()).filter(|i| !used[*i]).collect();
    let ratio = |n: usize| {
        if n == 0 {
            1.
        } else {
            pairs.len() as f64 / n as f64
        }
    };
    Ok(
        json!({"truth":truth.len(),"found":found.len(),"matched":pairs.len(),"recall":ratio(truth.len()),"precision":ratio(found.len()),"missed":missed,"pairs":pairs}),
    )
}
pub(super) fn cer(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        reference: String,
        hypothesis: String,
    }
    let req: Request = parse(doc)?;
    let normalize = |s: String| s.nfkc().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let (a, b) = (normalize(req.reference), normalize(req.hypothesis));
    check(
        a.len().saturating_mul(b.len()) <= 25_000_000 && b.len() <= 1_000_000,
        "text exceeds comparison budget",
    )?;
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diag = i;
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let dist = (diag + usize::from(ca != cb)).min(1 + row[j].min(row[j + 1]));
            diag = row[j + 1];
            row[j + 1] = dist;
        }
    }
    let errors = row[b.len()];
    let ratio = if a.is_empty() {
        f64::from(!b.is_empty())
    } else {
        errors as f64 / a.len() as f64
    };
    Ok(json!({"cer":ratio,"distance":errors}))
}

type Turn = (f64, f64, String);
/// Integrate over runs of constant active speakers instead of expanding
/// every 10 ms interval. Multiplicities collapse duplicate overlapping turns.
pub(super) fn der(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        reference: Vec<Turn>,
        hypothesis: Vec<Turn>,
        step: f64,
    }
    let Request {
        reference,
        hypothesis,
        step,
    } = parse(doc)?;
    check((0.000001..=10.).contains(&step), "invalid step")?;
    let empty_reference = reference.is_empty();
    let mut events = vec![];
    let mut labels = BTreeMap::new();
    for (side, turns) in [reference, hypothesis].into_iter().enumerate() {
        for (start, end, speaker) in turns {
            check(
                start >= 0. && start < end && end <= 1e7 && !speaker.is_empty(),
                "invalid turn",
            )?;
            let next = labels.len();
            let id = *labels.entry((side, speaker)).or_insert(next);
            check(labels.len() <= 256, "too many speakers")?;
            for (time, diff) in [(start, 1), (end, -1)] {
                events.push(((time / step).round_ties_even() as u64, side, id, diff));
            }
        }
    }
    events.sort_unstable();
    let mut active = [BTreeMap::<usize, i32>::new(), BTreeMap::new()];
    let (mut last, mut total, mut missed, mut alarm, mut common) = (0, 0, 0, 0, 0);
    let mut co = BTreeMap::new();
    let mut cost = 0;
    for (t, side, id, diff) in events {
        if t > last {
            let dt = t - last;
            let (a, b) = (active[0].len() as u64, active[1].len() as u64);
            total += dt * a;
            missed += dt * a.saturating_sub(b);
            alarm += dt * b.saturating_sub(a);
            common += dt * a.min(b);
            cost += a * b;
            check(cost <= 5_000_000, "too many overlapping speaker pairs")?;
            for &i in active[0].keys() {
                for &j in active[1].keys() {
                    *co.entry((i, j)).or_insert(0u64) += dt
                }
            }
            last = t;
        }
        let count = active[side].entry(id).or_default();
        *count += diff;
        if *count == 0 {
            active[side].remove(&id);
        }
    }
    let refs: BTreeSet<_> = co.keys().map(|p| p.0).collect();
    let hyps: BTreeSet<_> = co.keys().map(|p| p.1).collect();
    let n = refs.len().max(hyps.len());
    let mut weights = vec![vec![0; n]; n];
    for (i, a) in refs.iter().enumerate() {
        for (j, b) in hyps.iter().enumerate() {
            weights[i][j] = co.get(&(*a, *b)).copied().unwrap_or(0);
        }
    }
    let correct = assignment(&weights);
    let confusion = common - correct;
    let secs = |n: u64| n as f64 * step;
    // One tick is an arbitrary denominator when there was no reference speech.
    let mut report = json!({"der":null, "missed":secs(missed),"false_alarm":secs(alarm),
        "confusion":secs(confusion),"reference_speech":secs(total)});
    if total == 0 {
        report["reason"] = json!(if empty_reference {
            "empty_reference"
        } else {
            "reference_below_resolution"
        });
    } else {
        report["der"] = json!((missed + alarm + confusion) as f64 / total as f64);
    }
    Ok(report)
}

pub(super) fn decide(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        scores: BTreeMap<u32, f64>,
        min_score: f64,
        min_margin: f64,
    }
    let Request {
        scores,
        min_score,
        min_margin,
    } = parse(doc)?;
    check(
        !scores.is_empty()
            && scores
                .values()
                .chain([&min_score])
                .all(|x| (-1.0..=1.).contains(x))
            && (0.0..=2.).contains(&min_margin),
        "expected page similarities and thresholds",
    )?;
    let mut ranked: Vec<_> = scores.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (page, best) = ranked[0];
    let margin = best - ranked.get(1).map_or(-1., |p| p.1);
    let reason = if best < min_score {
        Some("below_min_score")
    } else if margin < min_margin {
        Some("ambiguous")
    } else {
        None
    };
    let candidates: Vec<_> = ranked
        .iter()
        .take(3)
        .map(|(page, v)| json!({"page":page,"score":round_to(*v,3)}))
        .collect();
    Ok(
        json!({"page":reason.is_none().then_some(page),"confidence":round_to(best,3),"margin":round_to(margin,3),"reason":reason,"candidates":candidates}),
    )
}

// Hungarian assignment on negated overlap ticks, padded with silent speakers.
// Turn and step bounds keep even the sum of all overlaps within i64.
fn assignment(weights: &[Vec<u64>]) -> u64 {
    let n = weights.len();
    let (mut u, mut v) = (vec![0i64; n + 1], vec![0i64; n + 1]);
    let (mut matched, mut prev) = (vec![0usize; n + 1], vec![0usize; n + 1]);
    for row in 1..=n {
        matched[0] = row;
        let mut j = 0;
        let mut dist = vec![i64::MAX; n + 1];
        let mut done = vec![false; n + 1];
        while matched[j] != 0 {
            done[j] = true;
            let i = matched[j];
            let (mut delta, mut next) = (i64::MAX, 0);
            for k in 1..=n {
                if done[k] {
                    continue;
                }
                let cost = -(weights[i - 1][k - 1] as i64) - u[i] - v[k];
                if cost < dist[k] {
                    dist[k] = cost;
                    prev[k] = j;
                }
                if dist[k] < delta {
                    delta = dist[k];
                    next = k;
                }
            }
            for k in 0..=n {
                if done[k] {
                    u[matched[k]] += delta;
                    v[k] -= delta;
                } else {
                    dist[k] -= delta;
                }
            }
            j = next;
        }
        while j != 0 {
            matched[j] = matched[prev[j]];
            j = prev[j];
        }
    }
    v[0] as u64
}

#[test]
fn assignment_can_trade_the_largest_pair_for_two_better_matches() {
    let mut w = vec![vec![0; 8]; 8];
    w[0][0] = 5;
    w[0][1] = 4;
    w[1][0] = 4;
    for (i, row) in w.iter_mut().enumerate().skip(2) {
        row[i] = 1;
    }
    assert_eq!(assignment(&w), 14);
    assert_eq!(assignment(&[]), 0);
}
