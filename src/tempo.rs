//! How fast a piece of music goes and where its beats lie. A sound that starts makes some band of frequencies
//! louder, whatever else is playing, so what starts is read band by band. How alike the music is to itself a beat
//! later is as high at two, three and four beats; how much of it swings at a frequency is as high at a half, a third
//! and a quarter of one. Only the beat itself has both. Half or double of it is a matter of taste: the one nearer to
//! 120 a minute is taken, and the other told.

use crate::xcorr::{C, fft};
use std::f64::consts::PI;

/// The bands in Hz, and the samples one look at them takes.
const EDGES: [f64; 8] = [30.0, 120.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];
const LOOK: usize = 1024;
/// The tempo most music is near to, and how far around it in octaves.
const USUAL: f64 = 120.0;
const AROUND: f64 = 0.9;
/// So much is read as one; longer music is read in pieces of it first. In seconds.
const PIECE_S: f64 = 30.0;
/// From one tempo to the next that is tried, as a share.
const FINE: f64 = 0.0005;
/// Two tempos closer than this are one, and one is told from this share of the best on.
const SAME: f64 = 0.03;
const TOLD_FROM: f64 = 0.15;
const TOLD_MAX: usize = 5;

/// One sample of a sound, as a number in [-1, 1).
pub trait Sample: Copy {
    fn value(self) -> f64;
}
impl Sample for f64 {
    fn value(self) -> f64 {
        self
    }
}
/// As it is decoded: a long piece of music takes a quarter of the memory.
impl Sample for i16 {
    fn value(self) -> f64 {
        self as f64 / 32768.0
    }
}

pub struct Tempo {
    /// From beat to beat, and the first, in seconds.
    pub interval: f64,
    pub phase: f64,
    /// How alike the music is to itself one, two, three and four beats later, up to 1.
    pub alike: f64,
    /// The share of all that starts within an eighth of a beat of the grid; a quarter is chance.
    pub near: f64,
    /// Other tempos: from beat to beat, the first, and how strong beside this one.
    pub others: Vec<(f64, f64, f64)>,
}

fn at(v: &[f64], x: f64) -> f64 {
    let (i, part) = (x.floor() as usize, x.fract());
    match v.get(i..i + 2) {
        Some(w) => w[0] + (w[1] - w[0]) * part,
        None => 0.0,
    }
}

fn spread(v: &[f64]) -> f64 {
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}

/// How loud each band is at every step.
fn bands<S: Sample>(pcm: &[S], rate: f64, step: usize) -> Vec<Vec<f64>> {
    let count = pcm.len() / step + 1;
    let window: Vec<f64> = (0..LOOK)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / (LOOK - 1) as f64).cos())
        .collect();
    let sample = |look: usize, i: usize| {
        let k = (look * step + i).checked_sub(LOOK / 2);
        k.and_then(|k| pcm.get(k)).map_or(0.0, |s| s.value()) * window[i]
    };
    let bin = |hz: f64| ((hz * LOOK as f64 / rate).ceil() as usize).min(LOOK / 2);
    let mut out = vec![vec![0.0; count]; EDGES.len() - 1];
    // two looks at once: one as the real part, one as the other
    for first in (0..count).step_by(2) {
        let both = (0..LOOK).map(|i| C {
            re: sample(first, i),
            im: if first + 1 < count {
                sample(first + 1, i)
            } else {
                0.0
            },
        });
        let s = fft(both.collect());
        for (b, e) in EDGES.windows(2).enumerate() {
            for k in bin(e[0]).max(1)..bin(e[1]) {
                let (p, q) = (s[k], s[LOOK - k]);
                let (re, im) = (p.re + q.re, p.im - q.im);
                out[b][first] += (re * re + im * im) / 4.0;
                if first + 1 < count {
                    let (re, im) = (p.im + q.im, q.re - p.re);
                    out[b][first + 1] += (re * re + im * im) / 4.0;
                }
            }
        }
    }
    out
}

/// What starts at every step: over all bands, and in the two lowest, where the drum and the bass are.
fn starts<S: Sample>(pcm: &[S], rate: f64, step: usize) -> (Vec<f64>, Vec<f64>) {
    let (mut all, mut low) = (vec![], vec![]);
    for (b, band) in bands(pcm, rate, step).iter().enumerate() {
        let quiet = band.iter().sum::<f64>() / band.len() as f64 * 1e-3 + 1e-12;
        let log: Vec<f64> = band.iter().map(|e| (e + quiet).ln()).collect();
        let mut rise = vec![0.0; log.len()];
        for (i, w) in log.windows(3).enumerate() {
            rise[i + 1] = (w[2] - w[0]).max(0.0);
        }
        let by = spread(&rise) + 1e-9;
        all.resize(rise.len(), 0.0);
        low.resize(rise.len(), 0.0);
        for (i, r) in rise.iter().enumerate() {
            all[i] += r / by;
            if b < 2 {
                low[i] += r / by;
            }
        }
    }
    // what stands out of the second around it
    let mut sums = vec![0.0];
    for x in &all {
        sums.push(sums[sums.len() - 1] + x);
    }
    let half = (0.5 * rate / step as f64) as usize;
    let mean = |i: usize| {
        let (a, b) = (i.saturating_sub(half), (i + half + 1).min(all.len()));
        (sums[b] - sums[a]) / (2 * half + 1) as f64
    };
    let out = (0..all.len()).map(|i| (all[i] - mean(i)).max(0.0));
    (out.collect(), low)
}

/// How much of `c` swings at this many cycles a step, over pieces that are each read as one.
fn swing(c: &[f64], cycles: f64, piece: usize) -> f64 {
    let turn = C {
        re: (2.0 * PI * cycles).cos(),
        im: -(2.0 * PI * cycles).sin(),
    };
    let one = |part: &[f64]| {
        let (mut w, mut re, mut im) = (C { re: 1.0, im: 0.0 }, 0.0, 0.0);
        for x in part {
            re += x * w.re;
            im += x * w.im;
            w = w.mul(turn);
        }
        re.hypot(im)
    };
    c.chunks(piece).map(one).sum()
}

/// The strength of every frequency, from pieces of the music: index i is i / `size` cycles a step.
fn spectrum(c: &[f64], piece: usize) -> (Vec<f64>, usize) {
    let piece = if c.len() * 2 <= piece * 3 {
        c.len()
    } else {
        piece
    };
    let size = (piece * 16).next_power_of_two();
    let mut out = vec![0.0; size / 2];
    let mut from = 0;
    loop {
        let part = &c[from..from + piece];
        let mut x: Vec<C> = part
            .iter()
            .enumerate()
            .map(|(i, v)| C {
                re: v * (0.5 - 0.5 * (2.0 * PI * i as f64 / (piece - 1) as f64).cos()),
                im: 0.0,
            })
            .collect();
        x.resize(size, C { re: 0.0, im: 0.0 });
        for (o, v) in out.iter_mut().zip(fft(x)) {
            *o += v.re.hypot(v.im);
        }
        if from + piece == c.len() {
            break;
        }
        from = (from + piece / 2).min(c.len() - piece);
    }
    (out, size)
}

/// `rate`: samples a second of `pcm`; `step`: samples from one look to the next; `range`: beats a minute.
pub fn of<S: Sample>(pcm: &[S], rate: f64, step: usize, (slow, fast): (f64, f64)) -> Option<Tempo> {
    let dt = step as f64 / rate;
    let (e, low) = starts(pcm, rate, step);
    let n = e.len();
    let mean = e.iter().sum::<f64>() / n as f64;
    let c: Vec<f64> = e.iter().map(|x| x - mean).collect();
    let square = c.iter().map(|x| x * x).sum::<f64>() / n as f64;
    if n < 100 || square <= 1e-12 {
        return None;
    }
    let far = ((4.0 * 60.0 / slow / dt) as usize + 3).min(n - 1);
    let again: Vec<f64> = (0..=far)
        .map(|lag| {
            let pairs = c.iter().zip(&c[lag..]);
            pairs.map(|(a, b)| a * b).sum::<f64>() / (n - lag) as f64 / square
        })
        .collect();
    let piece = (PIECE_S / dt) as usize;
    let (s, size) = spectrum(&c, piece);
    let top = s.iter().copied().fold(0.0, f64::max);
    let tried = ((fast / slow).ln() / FINE) as usize + 1;
    let hz: Vec<f64> = (0..tried)
        .map(|i| slow / 60.0 * (i as f64 * FINE).exp())
        .collect();
    let alike = |hz: f64| {
        let period = 1.0 / hz / dt;
        let parts = [(1.0, 1.0), (2.0, 0.8), (3.0, 0.4), (4.0, 0.8)];
        parts
            .iter()
            .map(|(k, w)| w * at(&again, k * period))
            .sum::<f64>()
            / 3.0
    };
    let score: Vec<f64> = hz
        .iter()
        .map(|hz| {
            let parts = [(1.0, 1.0), (2.0, 0.5), (3.0, 0.33), (4.0, 0.25)];
            let swings = parts
                .iter()
                .map(|(k, w)| w * at(&s, k * hz * dt * size as f64));
            let usual = (-0.5 * ((hz * 60.0 / USUAL).log2() / AROUND).powi(2)).exp();
            alike(*hz).max(0.0) * swings.sum::<f64>() / top * usual
        })
        .collect();
    let best = (0..tried).max_by(|a, b| score[*a].total_cmp(&score[*b]))?;
    if score[best] <= 0.0 {
        return None;
    }

    // the longer the music, the finer its tempo is known
    let mut beat = hz[best] * dt;
    let mut length = piece.min(n);
    let mut reach = (0.006 * beat).min(0.75 / length as f64);
    loop {
        let steps = 40;
        let near = (0..=steps).map(|i| beat + reach * (2.0 * i as f64 / steps as f64 - 1.0));
        let of = |x: f64| swing(&c, x, length) + 0.5 * swing(&c, 2.0 * x, length);
        beat = near
            .map(|x| (of(x), x))
            .max_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        if length >= n {
            break;
        }
        reach = 0.75 / length as f64;
        length = (length * 2).min(n);
    }
    let within = |x: f64| x.clamp(slow / 60.0 * dt, fast / 60.0 * dt);
    let beat = within(beat);

    let heavy: Vec<f64> = e.iter().zip(&low).map(|(a, b)| a + b).collect();
    let smooth: Vec<f64> = (0..n)
        .map(|i| {
            let near = [(-2, 0.25), (-1, 0.5), (0, 1.0), (1, 0.5), (2, 0.25)];
            let of = |(d, w): (isize, f64)| {
                let k = i.checked_add_signed(d);
                w * k.and_then(|k| heavy.get(k)).copied().unwrap_or(0.0)
            };
            near.into_iter().map(of).sum()
        })
        .collect();
    // where the grid of this tempo catches most, in steps
    let phase = |period: f64| {
        let places = (0..(2.0 * period).ceil() as usize).map(|i| i as f64 / 2.0);
        let of = |p: f64| {
            let beats = ((n as f64 - 2.0 - p) / period).floor().max(0.0) as usize + 1;
            let sum: f64 = (0..beats).map(|k| at(&smooth, p + k as f64 * period)).sum();
            sum / beats as f64
        };
        places
            .map(|p| (of(p), p))
            .fold((f64::MIN, 0.0), |a, b| if b.0 > a.0 { b } else { a })
            .1
    };
    let period = 1.0 / beat;
    let from = phase(period);
    let on = |i: &usize| {
        let off = (*i as f64 - from).rem_euclid(period);
        off.min(period - off) <= period / 8.0
    };
    let mut peaks: Vec<usize> = (1..tried - 1)
        .filter(|&i| score[i] > score[i - 1] && score[i] >= score[i + 1])
        .filter(|&i| score[i] >= TOLD_FROM * score[best])
        .collect();
    peaks.sort_by(|a, b| score[*b].total_cmp(&score[*a]));
    let mut others: Vec<(f64, f64, f64)> = vec![];
    for i in peaks {
        let period = 1.0 / hz[i];
        let new = |known: f64| (period / known - 1.0).abs() >= SAME;
        if others.len() < TOLD_MAX && new(dt / beat) && others.iter().all(|o| new(o.0)) {
            others.push((period, phase(period / dt) * dt, score[i] / score[best]));
        }
    }
    Some(Tempo {
        interval: period * dt,
        phase: from * dt,
        alike: alike(beat / dt),
        near: (0..n).filter(on).map(|i| e[i]).sum::<f64>() / e.iter().sum::<f64>(),
        others,
    })
}
