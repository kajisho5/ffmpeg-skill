//! Hum and steady noise out of a sound. What stays the same under everything that happens is noise:
//! its spectrum is learned from how quiet each band ever gets, and a band that does not rise above
//! that is turned down, a hundred times a second (Ephraim and Malah's estimator). A hum is a line at
//! the mains' frequency and its multiples, and each line is cut out by itself.

use super::level::Sound;
use std::f64::consts::PI;

const RATE: f64 = 48000.0;
const N: usize = 2048;
const HOP: usize = N / 4;
const HALF: usize = N / 2;
/// No band is turned down further, by 20 dB: a voice in no room at all sounds dead.
const LEAST: f32 = 0.1;

type C = (f32, f32);

/// The Fourier transform of a power of two points, in place.
struct Fourier {
    turns: Vec<C>,
}

impl Fourier {
    fn new(n: usize) -> Fourier {
        let turn = |k: usize| {
            let a = -2.0 * PI * k as f64 / n as f64;
            (a.cos() as f32, a.sin() as f32)
        };
        Fourier {
            turns: (0..n / 2).map(turn).collect(),
        }
    }
    fn run(&self, x: &mut [C], back: bool) {
        let n = x.len();
        let bits = n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                x.swap(i, j);
            }
        }
        let mut long = 2;
        while long <= n {
            let (half, step) = (long / 2, n / long);
            for block in x.chunks_exact_mut(long) {
                let (a, b) = block.split_at_mut(half);
                for (k, (p, q)) in a.iter_mut().zip(b).enumerate() {
                    let (c, s) = self.turns[k * step];
                    let s = if back { -s } else { s };
                    let t = (q.0 * c - q.1 * s, q.0 * s + q.1 * c);
                    *q = (p.0 - t.0, p.1 - t.1);
                    *p = (p.0 + t.0, p.1 + t.1);
                }
            }
            long *= 2;
        }
    }
}

struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    fn of(b: [f64; 3], a: [f64; 3]) -> Biquad {
        Biquad {
            b: b.map(|v| v / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
        }
    }
    /// Takes out one frequency, `wide` Hz of it.
    fn notch(hz: f64, wide: f64) -> Biquad {
        let w = 2.0 * PI * hz / RATE;
        let alpha = w.sin() * wide / hz / 2.0;
        let c = -2.0 * w.cos();
        Biquad::of([1.0, c, 1.0], [1.0 + alpha, c, 1.0 - alpha])
    }
    /// Takes out what is below a voice.
    fn above(hz: f64) -> Biquad {
        let w = 2.0 * PI * hz / RATE;
        let (c, alpha) = (w.cos(), w.sin() / 2f64.sqrt());
        let b = (1.0 + c) / 2.0;
        Biquad::of([b, -2.0 * b, b], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
    }
}

/// `s` through the filters. They are run in on the first half second backwards, so nothing rings at
/// the beginning.
fn filtered(s: &mut Sound, filters: &[Biquad]) {
    let before: Vec<[f32; 2]> = s.iter().take(24000).rev().copied().collect();
    for side in 0..2 {
        let mut z = vec![[0f64; 2]; filters.len()];
        let mut one = |v: f32| {
            let mut x = v as f64;
            for (q, z) in filters.iter().zip(&mut z) {
                let y = q.b[0] * x + z[0];
                z[0] = q.b[1] * x - q.a[0] * y + z[1];
                z[1] = q.b[2] * x - q.a[1] * y;
                x = y;
            }
            x as f32
        };
        for f in &before {
            one(f[side]);
        }
        for f in s.iter_mut() {
            f[side] = one(f[side]);
        }
    }
}

/// Sixteen samples in one, both sides together: enough for what hums.
fn low(s: &Sound) -> Vec<f32> {
    const TAPS: usize = 96;
    let taps: Vec<f32> = (0..TAPS)
        .map(|i| {
            let x = i as f64 - (TAPS as f64 - 1.0) / 2.0;
            let sinc = (PI * x / 16.0).sin() / (PI * x / 16.0);
            let w = 0.5 - 0.5 * (2.0 * PI * (i as f64 + 0.5) / TAPS as f64).cos();
            (sinc * w / 16.0) as f32
        })
        .collect();
    s.windows(TAPS)
        .step_by(16)
        .map(|w| {
            w.iter()
                .zip(&taps)
                .map(|(f, t)| (f[0] + f[1]) / 2.0 * t)
                .sum()
        })
        .collect()
}

fn quantile(mut v: Vec<f32>, part: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((v.len() - 1) as f64 * part) as usize;
    *v.select_nth_unstable_by(i, f32::total_cmp).1
}

/// The lines of a hum that is there: multiples of the mains' 50 or 60 Hz that stand out all along.
fn hum(s: &Sound) -> Vec<f64> {
    const LONG: usize = 4096;
    let hz = RATE / 16.0 / LONG as f64;
    let x = low(s);
    if x.len() < LONG {
        return vec![];
    }
    let f = Fourier::new(LONG);
    let mut each: Vec<Vec<f32>> = vec![vec![]; (1300.0 / hz) as usize];
    // no more than a few hundred looks, spread over the whole
    let step = ((x.len() - LONG) / 400).max(LONG / 4);
    for from in (0..=x.len() - LONG).step_by(step) {
        let mut z: Vec<C> = x[from..from + LONG]
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / LONG as f64).cos();
                (v * w as f32 * 4.0 / LONG as f32, 0.0)
            })
            .collect();
        f.run(&mut z, false);
        for (k, e) in each.iter_mut().enumerate() {
            e.push(z[k].0 * z[k].0 + z[k].1 * z[k].1);
        }
    }
    // a voice comes and goes, a hum is there in the quiet as well
    let steady: Vec<f32> = each.into_iter().map(|e| quantile(e, 0.1)).collect();
    let bin = |f: f64| (f / hz).round() as usize;
    let mut found: (f64, Vec<f64>) = (0.0, vec![]);
    for base in [50.0, 60.0] {
        let mut lines = vec![];
        let mut sum = 0.0;
        for h in 1..=20 {
            let at = base * h as f64;
            let near = &steady[bin(at - 1.0)..=bin(at + 1.0)];
            let top = near.iter().copied().fold(0f32, f32::max);
            let around: Vec<f32> = steady[bin(at - 9.0)..bin(at - 3.5)]
                .iter()
                .chain(&steady[bin(at + 3.5)..bin(at + 9.0)])
                .copied()
                .collect();
            let over = 10.0 * (top / quantile(around, 0.5).max(1e-14)).log10();
            // over its surroundings, and loud enough for anybody to hear
            if over > 12.0 && top > 1e-8 {
                lines.push(at);
                sum += over as f64;
            }
        }
        // one line alone may be a tone; the mains hum at their own frequency or at twice that
        let hums = lines.len() >= 2 && lines[0] <= 2.0 * base
            || lines.len() == 1 && lines[0] <= 2.0 * base && sum > 20.0;
        if hums && sum > found.0 {
            found = (sum, lines);
        }
    }
    found.1
}

fn window() -> Vec<f32> {
    (0..N)
        .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / N as f64).cos()) as f32)
        .collect()
}

/// Both sides of `s` from `at` on as one row of numbers, and how strong each band of them is.
fn bands(s: &Sound, at: isize, w: &[f32], f: &Fourier, z: &mut Vec<C>, power: &mut [f32]) {
    z.clear();
    z.extend(w.iter().enumerate().map(|(i, w)| {
        let j = at + i as isize;
        let v = usize::try_from(j).ok().and_then(|j| s.get(j));
        v.map_or((0.0, 0.0), |v| (v[0] * w, v[1] * w))
    }));
    f.run(z, false);
    let strong = |c: C| c.0 * c.0 + c.1 * c.1;
    for (k, p) in power.iter_mut().enumerate() {
        *p = (strong(z[k]) + strong(z[(N - k) % N])) / 2.0;
    }
}

/// What was learned of a sound's noise.
#[derive(Clone, Default)]
pub struct Noise {
    /// The lines that hum, in Hz.
    pub hum: Vec<f64>,
    /// How strong the noise is in each band; empty: there is none under something louder.
    floor: Vec<f32>,
}

impl Noise {
    fn filters(&self) -> Vec<Biquad> {
        let line = |hz: &f64| Biquad::notch(*hz, 4.0 + hz * 0.005);
        let mut all: Vec<Biquad> = self.hum.iter().map(line).collect();
        all.push(Biquad::above(70.0));
        all
    }

    /// Listen to `s`: ideally all of the file it is from, with its pauses.
    pub fn learn(s: &Sound) -> Noise {
        let mut noise = Noise {
            hum: hum(s),
            floor: vec![],
        };
        if s.len() < 12 * N {
            return noise;
        }
        let mut s = s.clone();
        filtered(&mut s, &noise.filters());
        let (w, f) = (window(), Fourier::new(N));
        let (mut z, mut p) = (vec![], vec![0f32; HALF + 1]);
        // how often each band is how strong, to half a dB: eight looks in a row are one
        const STEPS: usize = 400;
        let mut often = vec![[0u32; STEPS]; HALF + 1];
        let step =
            |v: f32| ((10.0 * v.max(1e-15).log10() + 150.0) * 2.0).clamp(0.0, 399.0) as usize;
        let mut whole = vec![];
        let far = (s.len() / 4000).max(8 * HOP);
        for from in (0..s.len() - 8 * HOP - N).step_by(far) {
            let mut mean = vec![0f32; HALF + 1];
            for i in 0..8 {
                bands(&s, (from + i * HOP) as isize, &w, &f, &mut z, &mut p);
                for (m, p) in mean.iter_mut().zip(&p) {
                    *m += p / 8.0;
                }
            }
            let sum: f32 = mean.iter().sum();
            // a hole in the sound is no quiet moment of its room
            if sum < 1e-7 {
                continue;
            }
            whole.push(sum);
            for (o, m) in often.iter_mut().zip(&mean) {
                o[step(*m)] += 1;
            }
        }
        if whole.len() < 8 {
            return noise;
        }
        let tenth = (whole.len() / 10) as u32;
        let floor: Vec<f32> = often
            .iter()
            .map(|o| {
                let mut n = 0;
                let quiet = o.iter().position(|c| {
                    n += c;
                    n > tenth
                });
                // the quietest tenth of a steady noise is this much below its middle
                10f32.powf((quiet.unwrap_or(0) as f32 / 2.0 - 150.0 + 3.0) / 10.0)
            })
            .collect();
        // where nothing is ever louder than what stays, that is the sound itself
        let loud = quantile(whole, 0.9);
        if loud > 4.0 * floor.iter().sum::<f32>() {
            noise.floor = floor;
        }
        noise
    }

    /// Take it out of `s`, which may be a part of what it was learned from. How loud the quiet moments
    /// were without the hum, and how loud they are, in dB; None where the noise was left alone.
    pub fn out_of(&self, s: &mut Sound) -> Option<(f64, f64)> {
        filtered(s, &self.filters());
        if self.floor.is_empty() || s.is_empty() {
            return None;
        }
        let before = quiet(s);
        let (w, f) = (window(), Fourier::new(N));
        let mut out = vec![[0f32; 2]; s.len()];
        let (mut z, mut p) = (vec![], vec![0f32; HALF + 1]);
        let mut left = vec![0f32; HALF + 1];
        let mut gain = vec![1f32; HALF + 1];
        // two windows over each other four times add up to 1.5
        let scale = 1.0 / (1.5 * N as f32);
        let mut at = -((N - HOP) as isize);
        while at < s.len() as isize {
            bands(s, at, &w, &f, &mut z, &mut p);
            for k in 0..=HALF {
                let floor = self.floor[k].max(1e-14);
                let now = (p[k] / floor).min(1e4);
                let rises = 0.97 * left[k] / floor + 0.03 * (now - 1.0).max(0.0);
                let rises = rises.max(0.003);
                let part = rises / (1.0 + rises);
                let g = (part * (0.5 * tail(part * now)).exp()).clamp(LEAST, 1.0);
                left[k] = g * g * p[k];
                gain[k] = g;
            }
            let near = |k: usize| {
                let (a, b) = (gain[k.saturating_sub(1)], gain[(k + 1).min(HALF)]);
                0.5 * gain[k] + 0.25 * (a + b)
            };
            for (k, c) in z.iter_mut().enumerate() {
                let g = near(k.min(N - k));
                *c = (c.0 * g, c.1 * g);
            }
            f.run(&mut z, true);
            for (i, (c, w)) in z.iter().zip(&w).enumerate() {
                if let Some(o) = usize::try_from(at + i as isize)
                    .ok()
                    .and_then(|j| out.get_mut(j))
                {
                    o[0] += c.0 * w * scale;
                    o[1] += c.1 * w * scale;
                }
            }
            at += HOP as isize;
        }
        *s = out;
        Some((before?, quiet(s).unwrap_or(-100.0)))
    }
}

/// The exponential integral E1.
fn tail(v: f32) -> f32 {
    if v < 1.0 {
        let v = v.max(1e-8);
        -v.ln() - std::f32::consts::EULER_GAMMA + v - v * v / 4.0 + v * v * v / 18.0
            - v * v * v * v / 96.0
    } else {
        (-v).exp() / v * (v * v + 2.334_733 * v + 0.250_621) / (v * v + 3.330_657 * v + 1.681_534)
    }
}

/// How loud the quiet moments are, in dB; None where there is not even that.
fn quiet(s: &Sound) -> Option<f64> {
    let all: Vec<f32> = s
        .as_chunks::<4800>()
        .0
        .iter()
        .map(|c| c.iter().map(|f| f[0] * f[0] + f[1] * f[1]).sum::<f32>() / 9600.0)
        .filter(|p| *p > 1e-10)
        .collect();
    (!all.is_empty()).then(|| 10.0 * (quantile(all, 0.1) as f64).log10())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steady noise, `tone` at `level` for the first two of every three seconds, and a hum.
    fn sound(noise: f32, (tone, level): (f64, f64), hum: f64, seconds: usize) -> Sound {
        let mut seed = 1u32;
        (0..seconds * 48000)
            .map(|i| {
                let t = i as f64 / RATE;
                let mut sum = 0.0;
                for _ in 0..4 {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    sum += (seed >> 8) as f32 / 8388608.0 - 1.0;
                }
                let on = if t % 3.0 < 2.0 { level } else { 0.0 };
                let v = on * (2.0 * PI * tone * t).sin()
                    + hum * ((2.0 * PI * 50.0 * t).sin() + 0.5 * (2.0 * PI * 150.0 * t).sin());
                let v = v as f32 + sum * noise;
                [v, v]
            })
            .collect()
    }

    /// How strong one frequency is between two seconds, in dB.
    fn at(s: &Sound, hz: f64, from: usize, to: usize) -> f64 {
        let part = &s[from * 48000..to * 48000];
        let sum = |g: fn(f64) -> f64| {
            let one = |(i, f): (usize, &[f32; 2])| f[0] as f64 * g(2.0 * PI * hz * i as f64 / RATE);
            part.iter().enumerate().map(one).sum::<f64>()
        };
        let (a, b) = (sum(f64::cos), sum(f64::sin));
        20.0 * (2.0 * (a * a + b * b).sqrt() / part.len() as f64)
            .max(1e-9)
            .log10()
    }

    #[test]
    fn a_transform_there_and_back_is_what_it_was() {
        let f = Fourier::new(64);
        let x: Vec<C> = (0..64)
            .map(|i| ((i * 7 % 13) as f32, (i * 5 % 11) as f32))
            .collect();
        let mut y = x.clone();
        f.run(&mut y, false);
        let sum = x.iter().fold((0.0, 0.0), |s, v| (s.0 + v.0, s.1 + v.1));
        assert!((y[0].0 - sum.0).abs() < 1e-3 && (y[0].1 - sum.1).abs() < 1e-3);
        f.run(&mut y, true);
        for (a, b) in x.iter().zip(&y) {
            assert!((a.0 - b.0 / 64.0).abs() < 1e-3 && (a.1 - b.1 / 64.0).abs() < 1e-3);
        }
    }

    #[test]
    fn noise_goes_down_and_what_rises_above_it_stays() {
        let mut s = sound(0.01, (440.0, 0.1), 0.0, 12);
        let tone = at(&s, 440.0, 3, 5);
        let noise = Noise::learn(&s);
        assert!(noise.hum.is_empty(), "{:?}", noise.hum);
        let (before, after) = noise.out_of(&mut s).unwrap();
        assert!(before - after > 15.0, "{before} {after}");
        assert!(
            (at(&s, 440.0, 3, 5) - tone).abs() < 0.5,
            "{} {tone}",
            at(&s, 440.0, 3, 5)
        );
    }

    #[test]
    fn a_hum_is_cut_out_and_a_voice_is_none() {
        let mut s = sound(0.0005, (440.0, 0.03), 0.1, 9);
        let noise = Noise::learn(&s);
        assert_eq!(noise.hum, [50.0, 150.0]);
        let tone = at(&s, 440.0, 3, 5);
        noise.out_of(&mut s);
        assert!(at(&s, 50.0, 1, 8) < -70.0, "{}", at(&s, 50.0, 1, 8));
        assert!((at(&s, 440.0, 3, 5) - tone).abs() < 0.5);
        // a tone that comes and goes is no hum, at a multiple of the mains' too
        let mut s = sound(0.0005, (100.0, 0.0), 0.0, 12);
        for (i, f) in s.iter_mut().enumerate().filter(|(i, _)| i % 144000 < 48000) {
            let v = (0.1 * (2.0 * PI * 100.0 * i as f64 / RATE).sin()) as f32;
            *f = [f[0] + v, f[1] + v];
        }
        assert!(Noise::learn(&s).hum.is_empty());
    }

    #[test]
    fn a_sound_that_never_changes_is_not_taken_for_noise() {
        let mut s: Sound = (0..48000 * 5)
            .map(|i| [(0.1 * (2.0 * PI * 330.0 * i as f64 / RATE).sin()) as f32; 2])
            .collect();
        let before = at(&s, 330.0, 1, 4);
        Noise::learn(&s).out_of(&mut s);
        assert!((at(&s, 330.0, 1, 4) - before).abs() < 0.5);
    }
}
