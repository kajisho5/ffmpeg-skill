//! Where somebody only hesitates, by the sound. Whisper tells which "um" was one but not where it ends,
//! and an "um" cut a tenth of a second too late takes the next word's beginning with it. So the sound
//! is drawn as a map (a row for each 10 ms: how loud it is in 24 bands, and its pitch), a small net that
//! was taught with the talk of 54 people says of each row how much it is like an "um", the talk is cut
//! into pieces where its sound turns, and each piece is judged by three clues: what the net says, how
//! far it is from the beginning of the talk after a rest, and what whisper heard there.
//!
//! Taught and tried with English meetings only.

use crate::mel::{C, fft};

/// 326 numbers to 48, to 24, to one; a row for each cell, then what each adds.
static EAR: &[u8] = include_bytes!("../assets/hesitation/ear.bin");
const LAYERS: [(usize, usize); 3] = [(CLUES, 48), (48, 24), (24, 1)];
const BANDS: usize = 24;
/// Samples of a row at 16 kHz, and from one row to the next.
const ROW: usize = 400;
const HOP: usize = 160;
/// Samples a pitch is looked for in, and the periods it may have.
const LONG: usize = 640;
const PERIODS: std::ops::Range<usize> = 40..230;
/// The rows around one that the net sees with it.
const NEAR: [isize; 13] = [-40, -28, -18, -12, -8, -4, 0, 4, 8, 12, 18, 28, 40];
const APART: [isize; 4] = [2, 4, 8, 14];
const TONES: [isize; 5] = [-16, -8, 0, 8, 16];
const CLUES: usize = NEAR.len() * BANDS + APART.len() + 2 * TONES.len();

/// The map of a sound.
struct Map {
    bands: Vec<[f32; BANDS]>,
    /// How much the sound is like itself one period later, and that period.
    pitch: Vec<(f32, f32)>,
    /// Where it is loud enough to be the voice.
    voiced: Vec<bool>,
}

fn turns(n: usize) -> Vec<C> {
    let turn = |i: usize| 2.0 * std::f64::consts::PI * i as f64 / n as f64;
    (0..n)
        .map(|i| (turn(i).cos() as f32, -turn(i).sin() as f32))
        .collect()
}

/// `of` each number up to `n`, shared out among the processor's cores.
fn each<T: Send>(n: usize, of: impl Fn(std::ops::Range<usize>) -> Vec<T> + Sync) -> Vec<T> {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    // an even number, as two rows share one transform
    let part = (n.div_ceil(cores.min(8)).max(500) + 1) & !1;
    let of = &of;
    std::thread::scope(|s| {
        let parts: Vec<_> = (0..n)
            .step_by(part)
            .map(|a| s.spawn(move || of(a..(a + part).min(n))))
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// A triangle for each band: the first bin of 257 it covers, and its weights.
fn filters() -> Vec<(usize, Vec<f32>)> {
    let mel = |f: f64| 2595.0 * (1.0 + f / 700.0).log10();
    let (low, high) = (mel(80.0), mel(7600.0));
    let edge = |i: usize| {
        let m = low + (high - low) * i as f64 / (BANDS + 1) as f64;
        700.0 * (10f64.powf(m / 2595.0) - 1.0)
    };
    (0..BANDS)
        .map(|b| {
            let (from, top, to) = (edge(b), edge(b + 1), edge(b + 2));
            let weight = |k: usize| {
                let f = k as f64 * 16000.0 / 512.0;
                ((f - from) / (top - from)).min((to - f) / (to - top))
            };
            let first = (0..257).find(|k| weight(*k) > 0.0).unwrap_or(0);
            let all = (first..257).map(weight).take_while(|w| *w > 0.0);
            (first, all.map(|w| w as f32).collect())
        })
        .collect()
}

fn bands(pcm: &[f32], rows: usize) -> Vec<[f32; BANDS]> {
    const N: usize = 512;
    let (turns, filters) = (turns(N), filters());
    let window: Vec<f32> = (0..ROW)
        .map(|i| {
            let round = 2.0 * std::f64::consts::PI * i as f64 / (ROW - 1) as f64;
            (0.5 - 0.5 * round.cos()) as f32
        })
        .collect();
    each(rows, |part| {
        let (mut frame, mut out) = (vec![(0f32, 0f32); N], vec![(0f32, 0f32); N]);
        part.map(|t| {
            for ((f, x), w) in frame.iter_mut().zip(&pcm[t * HOP..][..ROW]).zip(&window) {
                *f = (x * w, 0.0);
            }
            fft(&frame, 0, 1, &mut out, &turns);
            std::array::from_fn(|b| {
                let (from, weights) = &filters[b];
                let power = out[*from..].iter().map(|s| s.0 * s.0 + s.1 * s.1);
                let sum: f32 = weights.iter().zip(power).map(|(w, p)| w * p).sum();
                (sum + 1e-7).ln()
            })
        })
        .collect()
    })
}

fn pitch(pcm: &[f32], rows: usize) -> Vec<(f32, f32)> {
    // long enough that no period looked for meets the sound's other end
    const N: usize = 1024;
    let turns = turns(N);
    let tone = |like: &dyn Fn(usize) -> f32| {
        let whole = like(0) + 1e-6;
        let mut best = (f32::MIN, 0);
        for k in PERIODS {
            let l = like(k) / whole;
            if l > best.0 {
                best = (l, k);
            }
        }
        (best.0, (PERIODS.end as f32 / best.1 as f32).log2())
    };
    each(rows, |part| {
        let (mut two, mut out) = (vec![(0f32, 0f32); N], vec![(0f32, 0f32); N]);
        let sample = |t: usize, i: usize| pcm.get(t * HOP + i).copied().unwrap_or(0.0);
        let mut tones = Vec::with_capacity(part.len());
        for t in part.clone().step_by(2) {
            // two rows at once, as the two halves of one number: both are real
            let mean = |t: usize| (0..LONG).map(|i| sample(t, i)).sum::<f32>() / LONG as f32;
            let means = (mean(t), mean(t + 1));
            for (i, v) in two.iter_mut().enumerate() {
                *v = if i < LONG {
                    (sample(t, i) - means.0, sample(t + 1, i) - means.1)
                } else {
                    (0.0, 0.0)
                };
            }
            fft(&two, 0, 1, &mut out, &turns);
            for k in 0..N {
                let (z, y) = (out[k], out[(N - k) % N]);
                let a = ((z.0 + y.0) / 2.0, (z.1 - y.1) / 2.0);
                let b = ((z.1 + y.1) / 2.0, (y.0 - z.0) / 2.0);
                two[k] = (a.0 * a.0 + a.1 * a.1, b.0 * b.0 + b.1 * b.1);
            }
            fft(&two, 0, 1, &mut out, &turns);
            tones.push(tone(&|k| out[k].0));
            if t + 1 < part.end {
                tones.push(tone(&|k| out[k].1));
            }
        }
        tones
    })
}

impl Map {
    fn of(pcm: &[f32]) -> Option<Map> {
        let rows = (pcm.len().checked_sub(ROW)?) / HOP + 1;
        let mut bands = bands(pcm, rows);
        let loud: Vec<f32> = bands
            .iter()
            .map(|r| r.iter().copied().fold(f32::MIN, f32::max))
            .collect();
        let mut order = loud.clone();
        order.sort_by(f32::total_cmp);
        let at = 0.98 * (rows - 1) as f64;
        let (low, high) = (order[at.floor() as usize], order[at.ceil() as usize]);
        let least = low + (high - low) * at.fract() as f32 - 6.0;
        let voiced: Vec<bool> = loud.iter().map(|l| *l > least).collect();
        // the room and the microphone are the same all through: only what differs from the usual tells
        let known = voiced.iter().filter(|v| **v).count();
        let mut usual = [0f64; BANDS];
        for (r, v) in bands.iter().zip(&voiced) {
            if *v || known <= 50 {
                for (u, x) in usual.iter_mut().zip(r) {
                    *u += *x as f64;
                }
            }
        }
        let n = if known > 50 { known } else { rows } as f64;
        for r in &mut bands {
            for (x, u) in r.iter_mut().zip(&usual) {
                *x = (*x - (u / n) as f32) / 3.0;
            }
        }
        let pitch = pitch(pcm, rows);
        Some(Map {
            bands,
            pitch,
            voiced,
        })
    }

    /// The row `by` rows from `t`, or the last one there is on that side.
    fn near(&self, t: usize, by: isize) -> usize {
        t.saturating_add_signed(by).min(self.bands.len() - 1)
    }

    fn clues(&self, t: usize, out: &mut Vec<f32>) {
        out.clear();
        for by in NEAR {
            out.extend(self.bands[self.near(t, by)]);
        }
        for by in APART {
            let (a, b) = (
                &self.bands[self.near(t, by)],
                &self.bands[self.near(t, -by)],
            );
            let off: f32 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
            out.push((off / BANDS as f32).sqrt());
        }
        for by in TONES {
            let p = self.pitch[self.near(t, by)];
            out.extend([p.0, p.1]);
        }
    }

    /// How much each row is like an "um", evened out over five of them.
    fn like(&self) -> Vec<f32> {
        let net: Vec<f32> = EAR
            .as_chunks()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let raw: Vec<f32> = each(self.bands.len(), |part| {
            let (mut now, mut next) = (Vec::with_capacity(CLUES), Vec::with_capacity(48));
            part.map(|t| {
                if !self.voiced[t] {
                    return 0.0;
                }
                self.clues(t, &mut now);
                let mut at = 0;
                for (i, (from, to)) in LAYERS.into_iter().enumerate() {
                    let (cells, adds) = net[at..at + (from + 1) * to].split_at(from * to);
                    at += (from + 1) * to;
                    next.clear();
                    next.extend(cells.chunks_exact(from).zip(adds).map(|(cell, add)| {
                        let v = times(cell, &now) + add;
                        if i + 1 < LAYERS.len() { v.max(0.0) } else { v }
                    }));
                    std::mem::swap(&mut now, &mut next);
                }
                chance(now[0])
            })
            .collect()
        });
        (0..raw.len())
            .map(|t| {
                raw[t.saturating_sub(2)..(t + 3).min(raw.len())]
                    .iter()
                    .sum::<f32>()
                    / 5.0
            })
            .collect()
    }

    /// How much the sound changes at each row: the four from it on against the four before.
    fn changes(&self) -> Vec<f32> {
        (0..self.bands.len())
            .map(|t| {
                let mut off = [0f32; BANDS];
                for k in 0..4isize {
                    let after = &self.bands[self.near(t, k + 1)];
                    let before = &self.bands[self.near(t, -k)];
                    for ((o, a), b) in off.iter_mut().zip(after).zip(before) {
                        *o += a - b;
                    }
                }
                (off.iter().map(|o| o * o).sum::<f32>() / BANDS as f32).sqrt() / 4.0
            })
            .collect()
    }

    /// The talk between two rests, first and last-plus-one row; a rest under 80 ms is none.
    fn talk(&self) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = vec![];
        for t in (0..self.voiced.len()).filter(|t| self.voiced[*t]) {
            match out.last_mut() {
                Some(o) if t < o.1 + 8 => o.1 = t + 1,
                _ => out.push((t, t + 1)),
            }
        }
        out
    }
}

/// The sum of the products, eight at a time.
fn times(a: &[f32], b: &[f32]) -> f32 {
    let ((a8, a), (b8, b)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let rest: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let mut sums = [0f32; 8];
    for (x, y) in a8.iter().zip(b8) {
        for ((s, x), y) in sums.iter_mut().zip(x).zip(y) {
            *s += x * y;
        }
    }
    rest + sums.iter().sum::<f32>()
}

fn chance(v: f32) -> f32 {
    1.0 / (1.0 + (-v).exp())
}

/// `t` in seconds as a row, never past the last.
fn row(t: f64, rows: usize) -> usize {
    ((t.max(0.0) * 100.0) as usize).min(rows)
}

/// How much of the rows `from..to` is marked.
fn share(marked: &[bool], from: usize, to: usize) -> f32 {
    marked[from..to].iter().filter(|m| **m).count() as f32 / (to - from) as f32
}

/// The stretches of `pcm` (16 kHz, one channel) in which somebody only hesitates, in seconds. `ums`
/// and `words`: where whisper heard an "um" and where a word. No heard word is cut into.
pub fn hesitating(pcm: &[f32], ums: &[(f64, f64)], words: &[(f64, f64)]) -> Vec<(f64, f64)> {
    /// The least a piece is worth to be an "um", and what each clue adds to that: chosen with the
    /// recordings the net was taught with, not with those it is tried on.
    const LEAST: f32 = 0.4;
    let Some(map) = Map::of(pcm) else {
        return vec![];
    };
    let rows = map.bands.len();
    let (like, changes) = (map.like(), map.changes());
    let mark = |spans: &[(f64, f64)], more: usize| {
        let mut m = vec![false; rows];
        for s in spans {
            let (a, b) = (row(s.0, rows), (row(s.1, rows) + more).min(rows));
            m[a..b.max(a)].fill(true);
        }
        m
    };
    let (um, word) = (mark(ums, 0), mark(words, 1));
    let mut out: Vec<(f64, f64)> = vec![];
    let (mut begun, mut before) = (0, None);
    for (a, b) in map.talk() {
        if before.is_none_or(|e| a > e + 50) {
            begun = a;
        }
        before = Some(b);
        for (s, t) in pieces(&changes, a, b) {
            let near = &like[s..t];
            let mean = near.iter().sum::<f32>() / near.len() as f32;
            let most = near.iter().copied().fold(0.0, f32::max);
            let first = if s == begun { 1.0 } else { 0.0 };
            let since = (s - begun).min(300) as f32 / 300.0;
            let worth = 3.516 * mean
                + 2.041 * most
                + 0.729 * first
                + 0.384 * since
                + 3.462 * share(&um, s, t)
                - 0.970 * share(&word, s, t)
                - 4.951;
            if chance(worth) < LEAST {
                continue;
            }
            let (from, to) = (s as f64 / 100.0, t as f64 / 100.0);
            match out.last_mut() {
                Some(o) if from - o.1 < 0.06 => o.1 = to,
                _ => out.push((from, to)),
            }
        }
    }
    sparing(out, words)
}

/// The same stretches without what belongs to a heard word, in any language. What is left under a tenth
/// of a second is nobody hesitating.
pub fn sparing(ums: Vec<(f64, f64)>, words: &[(f64, f64)]) -> Vec<(f64, f64)> {
    const SHORTEST: f64 = 0.1;
    let mut out = ums;
    for w in words {
        let kept = whole(*w);
        out = out
            .into_iter()
            .flat_map(|u| {
                if u.1 <= kept.0 || kept.1 <= u.0 {
                    vec![u]
                } else {
                    vec![(u.0, kept.0), (kept.1, u.1)]
                }
            })
            .filter(|u| u.1 - u.0 >= SHORTEST)
            .collect();
    }
    out.retain(|u| u.1 - u.0 >= SHORTEST);
    out
}

/// What of a heard word is never cut. A word begins up to a tenth of a second before whisper says so, and
/// its end dies away after; a word that seems long has swallowed the "um" beside it, and nothing is
/// added to it.
fn whole((a, b): (f64, f64)) -> (f64, f64) {
    const LONG: f64 = 0.6;
    if b - a < LONG {
        (a - 0.1, b + 0.08)
    } else {
        (a, b)
    }
}

/// The talk `a..b` cut where its sound turns.
fn pieces(changes: &[f32], a: usize, b: usize) -> Vec<(usize, usize)> {
    const TURN: f32 = 0.16;
    let mut cuts = vec![a];
    let mut i = a + 6;
    while i + 5 < b {
        let around = &changes[(i - 5).max(a)..(i + 6).min(changes.len())];
        if changes[i] > TURN && around.iter().all(|c| *c <= changes[i]) {
            cuts.push(i);
            i += 6;
        } else {
            i += 1;
        }
    }
    cuts.push(b);
    cuts.windows(2)
        .map(|w| (w[0], w[1]))
        .filter(|w| w.1 - w.0 >= 4)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_net_is_as_long_as_its_layers() {
        let cells: usize = LAYERS.iter().map(|(a, b)| (a + 1) * b).sum();
        assert_eq!(EAR.len(), 4 * cells);
    }

    #[test]
    fn a_tone_has_the_pitch_it_has() {
        let pcm: Vec<f32> = (0..16000)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI / 100.0).sin())
            .collect();
        for (like, period) in &pitch(&pcm, 90)[..90] {
            assert!(*like > 0.7, "{like}");
            assert!((230.0 / period.exp2() - 100.0).abs() < 1.5, "{period}");
        }
    }

    #[test]
    fn nothing_and_silence_hold_no_hesitating() {
        assert!(hesitating(&[], &[], &[]).is_empty());
        assert!(hesitating(&[0.0; 399], &[], &[]).is_empty());
        assert!(hesitating(&vec![0.0; 48000], &[], &[]).is_empty());
    }

    #[test]
    fn a_heard_word_is_not_cut_into() {
        // a steady hum of a second that whisper calls an "um", with a word in it
        let hum: Vec<f32> = (0..32000)
            .map(|i| {
                let on = (8000..24000).contains(&i);
                let t = i as f32 * 2.0 * std::f32::consts::PI / 16000.0;
                if on {
                    (0..12)
                        .map(|k| (t * 120.0 * (k + 1) as f32).sin() / (k + 1) as f32)
                        .sum::<f32>()
                        * 0.1
                } else {
                    0.0
                }
            })
            .collect();
        let all = hesitating(&hum, &[(0.5, 1.5)], &[]);
        assert_eq!(all.len(), 1, "{all:?}");
        let around = hesitating(&hum, &[(0.5, 1.5)], &[(0.9, 1.1)]);
        assert!(
            around.iter().all(|u| u.1 <= 0.801 || u.0 >= 1.179),
            "{around:?}"
        );
    }

    #[test]
    fn a_word_that_swallowed_the_um_beside_it_gets_nothing_more() {
        let um = vec![(1.0, 2.0)];
        // a short word: a tenth of a second before it and what dies away after it are its own
        assert_eq!(
            sparing(um.clone(), &[(2.05, 2.3)]),
            [(1.0, 1.9499999999999997)]
        );
        assert_eq!(sparing(um.clone(), &[(0.7, 0.95)]), [(1.03, 2.0)]);
        // a long one ends where whisper says
        assert_eq!(sparing(um.clone(), &[(0.2, 1.1)]), [(1.1, 2.0)]);
        assert!(sparing(um, &[(0.9, 1.4), (1.5, 2.1)]).is_empty());
    }
}
