//! The beat of a piece of music, measured from how loud it is over time: when something sounds, how
//! often that comes back, and the even grid that catches most of it (_common.decision, beat_grid). It
//! is a measurement, not a statement about where a cut belongs, and no beat is made up: a point of the
//! grid with nothing in the sound beside it is counted as such.

use crate::round_to;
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
/// Half or double the tempo has to explain this much more of the onsets.
const OCTAVE_MARGIN: f64 = 1.2;
/// How far the best period stands above the others, in standard deviations: where it starts to count,
/// and over what range it reaches 1.
const Z_FLOOR: f64 = 2.0;
const Z_SPAN: f64 = 4.0;
/// Another tempo is told from this share of the strongest one's, and so many of them at most.
const ALTERNATIVE_MIN: f64 = 0.15;
const ALTERNATIVES_MAX: usize = 5;
/// Two tempos closer than this are one.
const SAME_TEMPO: f64 = 0.03;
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

/// How alike the onsets are to themselves some steps later, over the steps the tempo range allows.
struct Period {
    /// In steps; 0 is none.
    lag: usize,
    peak: f64,
    mean: f64,
    spread: f64,
    /// Every local peak: the lag, and how strong against the strongest, that one first.
    others: Vec<(f64, f64)>,
}

fn period(strength: &[f64], step: f64, (slow, fast): (f64, f64)) -> Period {
    let n = strength.len();
    let none = Period {
        lag: 0,
        peak: 0.0,
        mean: 0.0,
        spread: 0.0,
        others: vec![],
    };
    let step = step.max(1e-9);
    let first = whole(60.0 / fast / step).max(1);
    let last = whole(60.0 / slow / step).min(n.saturating_sub(1));
    if last < first {
        return none;
    }
    let mean = sum(strength.iter().copied()) / n as f64;
    let centred: Vec<f64> = strength.iter().map(|s| s - mean).collect();
    let at = |lag: usize| {
        let pairs = centred.iter().zip(&centred[lag..]);
        sum(pairs.map(|(a, b)| a * b)) / (n - lag) as f64
    };
    let values: Vec<f64> = (first..=last).map(at).collect();
    let best = values.iter().copied().fold(f64::MIN, f64::max);
    let mut others = vec![];
    if best > 0.0 {
        // three steps past each end: a slope that climbs out of the range is no peak at its edge
        let (from, to) = (first.saturating_sub(3).max(1), (n - 1).min(last + 3));
        let near: Vec<f64> = (from..=to)
            .map(|l| match (first..=last).contains(&l) {
                true => values[l - first],
                false => at(l),
            })
            .collect();
        // read over two steps to either side: a person's timing spreads one period over its neighbours
        let around = |lag: usize| {
            (lag.saturating_sub(2).max(from)..=(lag + 2).min(to))
                .map(move |k| (k, 3.0 - k.abs_diff(lag) as f64))
        };
        let smooth: Vec<f64> = (from..=to)
            .map(|lag| {
                sum(around(lag).map(|(k, w)| w * near[k - from])) / sum(around(lag).map(|x| x.1))
            })
            .collect();
        let of = |lag: usize| match (from..=to).contains(&lag) {
            true => smooth[lag - from],
            false => 0.0,
        };
        let top = (first..=last).map(of).fold(f64::MIN, f64::max);
        for lag in first..=last {
            let s = of(lag);
            if top > 0.0 && s >= ALTERNATIVE_MIN * top && of(lag - 1) < s && s >= of(lag + 1) {
                let mass = || around(lag).map(|(k, _)| (k as f64, near[k - from].max(0.0)));
                let centre = sum(mass().map(|(k, v)| k * v)) / sum(mass().map(|m| m.1));
                others.push((centre, s / top));
            }
        }
        others.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    let count = values.len() as f64;
    let mean_of = sum(values.iter().copied()) / count;
    let var = sum(values.iter().map(|v| (v - mean_of).powi(2))) / count;
    Period {
        lag: first + values.iter().position(|v| *v == best).unwrap_or(0),
        peak: best,
        mean: mean_of,
        spread: var.sqrt(),
        others,
    }
}

/// What sounds, and how strongly.
struct Onsets {
    times: Vec<f64>,
}

impl Onsets {
    /// How much of `weights` lands on the grid; `centred`: the less the further off its point it is.
    fn score(&self, weights: &[f64], interval: f64, phase: f64, centred: bool) -> f64 {
        if interval <= 0.0 {
            return 0.0;
        }
        let near = interval / ALIGN;
        let mut total = 0.0;
        for (t, w) in self.times.iter().zip(weights) {
            let off = (t - phase).rem_euclid(interval);
            let off = off.min(interval - off);
            if off <= near {
                total += if centred { w * (1.0 - off / near) } else { *w };
            }
        }
        total
    }

    /// Where the grid of this interval catches the most.
    fn phase(&self, weights: &[f64], interval: f64, step: f64, centred: bool) -> (f64, f64) {
        let steps = whole(interval / step).max(4);
        let mut best = (0.0, f64::MIN);
        for k in 0..steps {
            let phase = k as f64 * interval / steps as f64;
            let score = self.score(weights, interval, phase, centred);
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
fn sharpen(times: &[f64], step: f64, pcm: &[f64], rate: i64) -> Vec<f64> {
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
            so_far += x * x;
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
pub struct Ask<'a> {
    /// The envelope's real step in seconds.
    pub step: f64,
    /// The tempos looked for, in beats a minute.
    pub range: (f64, f64),
    pub min_confidence: f64,
    pub seconds: f64,
    /// The samples the envelope was made of, to place each onset exactly.
    pub pcm: Option<(&'a [f64], i64)>,
    /// Whether the other tempos in it are told as well.
    pub alternatives: bool,
}

/// beat_grid(): the grid as a result carries it.
pub fn grid(envelope: &[f64], ask: &Ask) -> Map<String, Value> {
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
        ("method", json!("rms-flux-autocorrelation")),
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
    if let Some((pcm, rate)) = ask.pcm.filter(|p| !p.0.is_empty() && p.1 != 0) {
        times = sharpen(&times, step, pcm, rate);
        out.insert("onset_refinement".into(), json!("pcm-window-ratio"));
    }
    let shown: Vec<f64> = times.iter().map(|t| round_to(*t, 4)).collect();
    out.insert("onsets".into(), json!(shown));
    if at.len() < 2 {
        return out;
    }
    let found = period(&strength, step, range);
    if found.lag == 0 || found.peak <= 0.0 {
        return out;
    }
    let onsets = Onsets { times };
    let loud: Vec<f64> = at.iter().map(|i| strength[*i]).collect();
    // the autocorrelation's own answer, unless half or double of it explains a fifth more
    let mut interval = found.lag as f64 * step;
    let (mut phase, mut score) = onsets.phase(&loud, interval, step, false);
    for other in [interval * 0.5, interval * 2.0] {
        if !(60.0 / fast <= other && other <= 60.0 / slow) {
            continue;
        }
        let (ph, sc) = onsets.phase(&loud, other, step, false);
        if sc > score * OCTAVE_MARGIN {
            (interval, phase, score) = (other, ph, sc);
        }
    }
    (interval, phase) = onsets.refine(&loud, interval, phase, range);
    let mut others: Vec<(f64, f64, f64)> = vec![];
    if ask.alternatives && !found.others.is_empty() {
        // the same tempo beside this grid, when what sounds there is at least half as strong
        let off = |t: f64| (t - phase + interval / 2.0).rem_euclid(interval) - interval / 2.0;
        let away: Vec<f64> = onsets
            .times
            .iter()
            .zip(&loud)
            .map(|(t, s)| {
                if off(*t).abs() > interval / 4.0 {
                    *s
                } else {
                    0.0
                }
            })
            .collect();
        let (beside, there) = onsets.phase(&away, interval, step, true);
        let here = onsets.score(&loud, interval, phase, true);
        let share = there / if here != 0.0 { here } else { 1.0 };
        if share >= 0.5 {
            others.push((60.0 / interval, beside, share.min(1.0)));
        }
        for (centre, relative) in &found.others {
            let lag = whole(*centre);
            // an onset counts by its strength times that of the strongest one a period away
            let weights: Vec<f64> = at
                .iter()
                .map(|&j| {
                    let n = strength.len();
                    let before = &strength
                        [(j + 1).saturating_sub(lag + 3)..(j + 3).saturating_sub(lag).min(n)];
                    let after = &strength[(j + lag - 2).min(n)..(j + lag + 3).min(n)];
                    strength[j] * before.iter().chain(after).copied().fold(0.0, f64::max)
                })
                .collect();
            if others.len() == ALTERNATIVES_MAX || weights.iter().filter(|w| **w > 0.0).count() < 4
            {
                continue;
            }
            let iv = (centre * step).max(60.0 / fast).min(60.0 / slow);
            let ph = onsets.phase(&weights, iv, step, true).0;
            let (iv, ph) = onsets.refine(&weights, iv, ph, range);
            let new = |known: f64| (iv / known - 1.0).abs() >= SAME_TEMPO;
            if new(interval) && others.iter().all(|o| new(60.0 / round_to(o.0, 2))) {
                others.push((60.0 / iv, ph, *relative));
            }
        }
        let mut told: Vec<(f64, f64, f64)> = others
            .iter()
            .map(|o| (round_to(o.0, 2), round_to(o.1, 4), round_to(o.2, 2)))
            .collect();
        told.sort_by(|a, b| b.2.total_cmp(&a.2));
        let told: Vec<Value> = told
            .iter()
            .map(|o| json!({"tempo_bpm": o.0, "phase": o.1, "strength": o.2}))
            .collect();
        out.insert("alternatives".into(), json!(told));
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
    let on = |o: &&f64| {
        let off = (**o - phase).rem_euclid(interval);
        off.min(interval - off) <= interval / ALIGN
    };
    let aligned = onsets.times.iter().filter(on).count() as f64 / onsets.times.len() as f64;
    let z = if found.spread > 0.0 {
        (found.peak - found.mean) / found.spread
    } else {
        0.0
    };
    let periodic = ((z - Z_FLOOR) / Z_SPAN).clamp(0.0, 1.0);
    let confidence = round_to(0.5 * periodic + 0.5 * aligned, 3);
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
