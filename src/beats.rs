//! The beat of a piece of music, measured from how loud it is over time: when something sounds, how
//! often that comes back, and the even grid that catches most of it (_common.decision, beat_grid). It
//! is a measurement, not a statement about where a cut belongs, and no beat is made up: a point of the
//! grid with nothing in the sound beside it is counted as such.

use crate::round_to;
use crate::tempo::{self, Sample};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// A peak stands out from median + this many median deviations of the second around it.
const ONSET_K: f64 = 1.5;
const WINDOW_S: f64 = 1.0;
/// Two onsets closer than this are one.
const REFRACTORY_S: f64 = 0.06;
/// An onset supports a grid point from as near as interval / 4, and lies on it from interval / 8.
const SUPPORT: f64 = 4.0;
const ALIGN: f64 = 8.0;
/// Below it a tool that changes a file refuses to move anything.
pub const MIN_CONFIDENCE: f64 = 0.5;
/// How quickly likeness makes sure: 0.145 of it is MIN_CONFIDENCE.
const SURE: f64 = 4.78;
/// What lies near any grid by chance, and how much more makes it one that holds.
const CHANCE: f64 = 0.25;
const HOLDS: f64 = 0.08;
/// A grid point this little before 0 is the beat at 0.
const ZERO_TOL_S: f64 = 0.01;
/// The latest time within this of the best log ratio is where a sound starts.
const REFINE_TOL_NATS: f64 = 1.0;

/// Python's sum() of floats: with what each addition loses added at the end.
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut hi, mut lo) = (0f64, 0f64);
    for x in values {
        let t = hi + x;
        lo += if hi.abs() >= x.abs() {
            (hi - t) + x
        } else {
            (x - t) + hi
        };
        hi = t;
    }
    if lo != 0.0 && lo.is_finite() {
        hi + lo
    } else {
        hi
    }
}

fn whole(x: f64) -> usize {
    x.round_ties_even().max(0.0) as usize
}

/// How much louder each step is than the one before, on a log scale: a quiet verse counts as a chorus.
fn onset_strength(envelope: &[f64]) -> Vec<f64> {
    let log: Vec<f64> = envelope.iter().map(|e| (e.max(0.0) + 1e-9).ln()).collect();
    let rise = |w: &[f64]| (w[1] - w[0]).max(0.0);
    let mut out = vec![0.0];
    out.extend(log.windows(2).map(rise));
    out
}

fn pick_onsets(strength: &[f64], step: f64) -> Vec<usize> {
    let n = strength.len();
    let half = whole(WINDOW_S / step.max(1e-9)).max(1);
    let apart = whole(REFRACTORY_S / step.max(1e-9)).max(1);
    let mut out: Vec<usize> = vec![];
    for i in 1..n.saturating_sub(1) {
        let s = strength[i];
        if s <= 0.0 || s < strength[i - 1] || s < strength[i + 1] {
            continue;
        }
        let mut near = strength[i.saturating_sub(half)..n.min(i + half + 1)].to_vec();
        near.sort_by(f64::total_cmp);
        let middle = near[near.len() / 2];
        for x in &mut near {
            *x = (*x - middle).abs();
        }
        near.sort_by(f64::total_cmp);
        if s < middle + ONSET_K * near[near.len() / 2] || s <= middle {
            continue;
        }
        match out.last_mut() {
            Some(last) if i - *last < apart => {
                if s > strength[*last] {
                    *last = i;
                }
            }
            _ => out.push(i),
        }
    }
    out
}

/// What sounds, and how strongly.
struct Onsets {
    times: Vec<f64>,
}

impl Onsets {
    /// How much of `weights` lands on the grid, the less the further off its point it is.
    fn score(&self, weights: &[f64], interval: f64, phase: f64) -> f64 {
        if interval <= 0.0 {
            return 0.0;
        }
        let near = interval / ALIGN;
        let mut total = 0.0;
        for (t, w) in self.times.iter().zip(weights) {
            let off = (t - phase).rem_euclid(interval);
            let off = off.min(interval - off);
            if off <= near {
                total += w * (1.0 - off / near);
            }
        }
        total
    }

    /// Where the grid of this interval catches the most.
    fn phase(&self, weights: &[f64], interval: f64, step: f64) -> (f64, f64) {
        let steps = whole(interval / step).max(4);
        let mut best = (0.0, f64::MIN);
        for k in 0..steps {
            let phase = k as f64 * interval / steps as f64;
            let score = self.score(weights, interval, phase);
            if score > best.1 {
                best = (phase, score);
            }
        }
        best
    }

    /// The grid moved onto its strongest onsets by least squares: the tempo stays inside its range and
    /// never turns into half or double, and fewer than four points on the grid change nothing.
    fn refine(
        &self,
        weights: &[f64],
        interval: f64,
        phase: f64,
        (slow, fast): (f64, f64),
    ) -> (f64, f64) {
        let (mut iv, mut ph) = (interval, phase);
        for _ in 0..3 {
            let near = iv / ALIGN;
            let mut place: HashMap<i64, usize> = HashMap::new();
            let mut best: Vec<(f64, f64, f64)> = vec![];
            for (t, w) in self.times.iter().zip(weights) {
                let k = ((t - ph) / iv).round_ties_even();
                if (t - (ph + k * iv)).abs() > near {
                    continue;
                }
                match place.get(&(k as i64)) {
                    Some(&i) if *w > best[i].2 => best[i] = (k, *t, *w),
                    Some(_) => {}
                    None => {
                        place.insert(k as i64, best.len());
                        best.push((k, *t, *w));
                    }
                }
            }
            if best.len() < 4 {
                break;
            }
            for b in &mut best {
                b.2 = b.2.max(1e-9).powi(2);
            }
            let over =
                |f: &dyn Fn(f64, f64, f64) -> f64| sum(best.iter().map(|b| f(b.0, b.1, b.2)));
            let all = over(&|_, _, w| w);
            let (mk, mt) = (over(&|k, _, w| w * k) / all, over(&|_, t, w| w * t) / all);
            let sxx = over(&|k, _, w| w * (k - mk).powi(2));
            if sxx <= 0.0 {
                break;
            }
            let fit = over(&|k, t, w| w * (k - mk) * (t - mt)) / sxx;
            if (fit - interval).abs() > interval / ALIGN {
                break;
            }
            let fit = fit.max(60.0 / fast).min(60.0 / slow);
            let at = mt - fit * mk;
            let still = (fit - iv).abs() < 1e-9 && (at - ph).abs() < 1e-7;
            (iv, ph) = (fit, at);
            if still {
                break;
            }
        }
        (iv, ph.rem_euclid(iv))
    }
}

/// refine_onset_times(): each onset at the sample where its sound starts. An envelope knows it to one
/// step only; the rise from the step before a moment to the step after it is largest where a sound
/// starts, and out of silence the latest of the moments that are about as good is the right one.
fn sharpen<S: Sample>(times: &[f64], step: f64, pcm: &[S], rate: i64) -> Vec<f64> {
    let w = whole(step * rate as f64).max(1);
    let hop = whole(rate as f64 * 0.00025).max(1);
    let one = |t: &f64| {
        let centre = whole(t * rate as f64);
        if centre < 2 * w || centre + 3 * w > pcm.len() {
            return *t;
        }
        let (lo, hi, base) = (centre - w, centre + 2 * w, centre - 2 * w);
        let mut energy = vec![0.0];
        let mut so_far = 0.0;
        for x in &pcm[base..pcm.len().min(hi + w + 1)] {
            so_far += x.value() * x.value();
            energy.push(so_far);
        }
        let scored: Vec<(f64, usize)> = (lo..=hi)
            .step_by(hop)
            .map(|c| {
                let k = c - base;
                let before = (energy[k] - energy[k - w]) / w as f64;
                let after = (energy[k + w] - energy[k]) / w as f64;
                ((after + 1e-12).ln() - (before + 1e-12).ln(), c)
            })
            .collect();
        let best = scored.iter().map(|s| s.0).fold(f64::MIN, f64::max);
        let good = scored.iter().filter(|s| s.0 >= best - REFINE_TOL_NATS);
        good.map(|s| s.1).max().unwrap_or(centre) as f64 / rate as f64
    };
    times.iter().map(one).collect()
}

/// What to measure in, and what counts.
pub struct Ask<'a, S> {
    /// The envelope's real step in seconds.
    pub step: f64,
    /// The tempos looked for, in beats a minute.
    pub range: (f64, f64),
    pub min_confidence: f64,
    pub seconds: f64,
    /// The samples the envelope was made of, and how many a second.
    pub pcm: &'a [S],
    pub rate: i64,
    /// Whether the other tempos in it are told as well.
    pub alternatives: bool,
}

/// beat_grid(): the grid as a result carries it.
pub fn grid<S: Sample>(envelope: &[f64], ask: &Ask<S>) -> Map<String, Value> {
    let step = ask.step;
    let (slow, fast) = (ask.range.0.min(ask.range.1), ask.range.0.max(ask.range.1));
    let range = (slow, fast);
    let mut out = Map::new();
    for (k, v) in [
        ("beats", json!([])),
        ("supported_beats", json!([])),
        ("tempo_bpm", Value::Null),
        ("interval", Value::Null),
        ("confidence", json!(0.0)),
        ("onsets", json!([])),
        ("phase", json!(0.0)),
        ("supported", json!(0)),
        ("unsupported", json!(0)),
        ("usable", json!(false)),
        ("method", json!("band-flux")),
        ("step_s", json!(step)),
        ("range_bpm", json!([slow, fast])),
        ("onset_refinement", Value::Null),
    ] {
        out.insert(k.into(), v);
    }
    if ask.alternatives {
        out.insert("alternatives".into(), json!([]));
    }
    if envelope.len() < 4 || step <= 0.0 {
        return out;
    }
    let total = if ask.seconds != 0.0 {
        ask.seconds
    } else {
        envelope.len() as f64 * step
    };
    let strength = onset_strength(envelope);
    if strength.iter().all(|s| *s == 0.0) {
        return out;
    }
    let at = pick_onsets(&strength, step);
    let mut times: Vec<f64> = at.iter().map(|i| *i as f64 * step).collect();
    times = sharpen(&times, step, ask.pcm, ask.rate);
    out.insert("onset_refinement".into(), json!("pcm-window-ratio"));
    let shown: Vec<f64> = times.iter().map(|t| round_to(*t, 4)).collect();
    out.insert("onsets".into(), json!(shown));
    if at.len() < 2 {
        return out;
    }
    let block = whole(step * ask.rate as f64).max(1);
    let Some(found) = tempo::of(ask.pcm, ask.rate as f64, block, range) else {
        return out;
    };
    let onsets = Onsets { times };
    let loud: Vec<f64> = at.iter().map(|i| strength[*i]).collect();
    // onto the onsets, whose places are known better than to a step: a touch, and no other tempo
    let (mut interval, mut phase) = (found.interval, found.phase);
    let (finer, beside) = onsets.refine(&loud, interval, phase, range);
    let moved = (beside - phase + finer / 2.0).rem_euclid(finer) - finer / 2.0;
    if (finer / interval - 1.0).abs() * total <= interval / ALIGN && moved.abs() <= interval / ALIGN
    {
        (interval, phase) = (finer, beside);
    }
    if ask.alternatives {
        // the same tempo beside this grid, when what sounds there is at least half as strong
        let off = |t: f64| (t - phase + interval / 2.0).rem_euclid(interval) - interval / 2.0;
        let away = onsets.times.iter().zip(&loud);
        let away: Vec<f64> = away
            .map(|(t, s)| match off(*t).abs() > interval / 4.0 {
                true => *s,
                false => 0.0,
            })
            .collect();
        let (beside, there) = onsets.phase(&away, interval, step);
        let here = onsets.score(&loud, interval, phase);
        let share = there / if here != 0.0 { here } else { 1.0 };
        let mut others = found.others;
        if share >= 0.5 {
            others.push((interval, beside, share.min(1.0)));
        }
        others.sort_by(|a, b| b.2.total_cmp(&a.2));
        let told = others.iter().map(|(interval, phase, share)| {
            json!({"tempo_bpm": round_to(60.0 / interval, 2), "phase": round_to(*phase, 4), "strength": round_to(*share, 2)})
        });
        out.insert("alternatives".into(), told.collect());
    }
    let mut beats: Vec<f64> = vec![];
    let mut n = if phase - interval >= -ZERO_TOL_S {
        -1
    } else {
        0
    };
    loop {
        let t = phase + n as f64 * interval;
        if t > total + 1e-9 {
            break;
        }
        beats.push(round_to(t.max(0.0), 4));
        n += 1;
    }
    let near = |b: &&f64| {
        let reach = interval / SUPPORT;
        onsets.times.iter().any(|o| (**b - o).abs() <= reach)
    };
    let supported: Vec<f64> = beats.iter().filter(near).copied().collect();
    // Music is alike to itself a beat later, talk and noise are not: over 60 songs with a known beat it was 0.17 at the
    // least, over talk, noise and playing without a beat 0.12 at the most (2026-12-26). And the grid has to hold to the end.
    let holds = ((found.near - CHANCE) / HOLDS).clamp(0.0, 1.0);
    let confidence = round_to((1.0 - (-SURE * found.alike).exp()).max(0.0) * holds, 3);
    for (k, v) in [
        ("unsupported", json!(beats.len() - supported.len())),
        ("supported", json!(supported.len())),
        ("beats", json!(beats)),
        ("supported_beats", json!(supported)),
        ("interval", json!(round_to(interval, 6))),
        ("tempo_bpm", json!(round_to(60.0 / interval, 2))),
        ("phase", json!(round_to(phase, 4))),
        ("confidence", json!(confidence)),
        ("usable", json!(confidence >= ask.min_confidence)),
    ] {
        out.insert(k.into(), v);
    }
    out
}

/// A point and where it goes.
pub struct Snap {
    pub from: f64,
    pub to: f64,
    /// Which beat it went to; none was near enough otherwise, and it stays.
    pub beat: Option<usize>,
}

/// snap_points(): each point at the nearest beat within `tolerance` seconds. None is added.
pub fn snap(points: &[f64], beats: &[f64], tolerance: f64) -> Vec<Snap> {
    let mut grid = beats.to_vec();
    grid.sort_by(f64::total_cmp);
    let one = |&from: &f64| {
        let mut best: Option<(usize, f64)> = None;
        for (i, b) in grid.iter().enumerate() {
            let away = (b - from).abs();
            if best.is_none_or(|x| away < x.1) {
                best = Some((i, away));
            }
        }
        let beat = best.filter(|b| b.1 <= tolerance).map(|b| b.0);
        Snap {
            from,
            to: beat.map_or(from, |i| grid[i]),
            beat,
        }
    };
    points.iter().map(one).collect()
}
