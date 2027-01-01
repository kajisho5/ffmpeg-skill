//! The singing voice of a song, without the band. The models are the two halves of Spleeter (Deezer, MIT): one
//! says how loud the voice is in each tone of each moment, the other how loud the rest is, and the voice gets
//! its share of what is there.

use rten::{Model, RunOptions};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use std::f64::consts::PI;
use std::path::Path;

/// Samples a second of what goes in and comes out.
pub const RATE: usize = 44100;
pub const FILES: [&str; 2] = ["vocals.onnx", "accompaniment.onnx"];
const WIDE: usize = 4096;
const HOP: usize = 1024;
/// The tones the models know, from the lowest, and the moments they see at once.
const TONES: usize = 1024;
const MOMENTS: usize = 512;
/// Moments on both sides of a piece that are worked out and not used.
const BESIDE: usize = 32;

/// Turns a part of `re`, `im` into its tones, in place; the length is a power of two.
struct Turn {
    of: Vec<(f32, f32)>,
}

impl Turn {
    fn new() -> Turn {
        let angle = |k: usize| -2.0 * PI * k as f64 / WIDE as f64;
        let of = (0..WIDE / 2).map(|k| (angle(k).cos() as f32, angle(k).sin() as f32));
        Turn { of: of.collect() }
    }

    fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let n = re.len();
        let bits = n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            let step = n / 2 / half;
            for from in (0..n).step_by(2 * half) {
                for k in 0..half {
                    let (c, s) = self.of[k * step];
                    let (a, b) = (from + k, from + k + half);
                    let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    (re[b], im[b]) = (re[a] - x, im[a] - y);
                    (re[a], im[a]) = (re[a] + x, im[a] + y);
                }
            }
            half *= 2;
        }
    }
}

/// From [`RATE`] samples a second to the 16000 that [`crate::sung`] hears.
pub fn slower(x: &[f32]) -> Vec<f32> {
    // 160 samples come out for 441 that go in, so a sample lies at one of 160 places between two
    const OUT: usize = 160;
    const IN: usize = 441;
    const BESIDE: isize = 48;
    let weights: Vec<Vec<f32>> = (0..OUT)
        .map(|p| {
            let part = (p * IN % OUT) as f64 / OUT as f64;
            let at = |k: isize| {
                let d = k as f64 - part;
                // everything below 7.3 kHz, and nothing above 8
                let t = 2.0 * 7650.0 / RATE as f64;
                let wave = if d == 0.0 {
                    t
                } else {
                    (PI * t * d).sin() / (PI * d)
                };
                let fade = 0.5 + 0.5 * (PI * d / (BESIDE + 1) as f64).cos();
                (wave * fade) as f32
            };
            (-BESIDE..=BESIDE).map(at).collect()
        })
        .collect();
    (0..x.len() * OUT / IN)
        .map(|i| {
            let middle = (i * IN / OUT) as isize;
            let near = (middle - BESIDE..=middle + BESIDE).zip(&weights[i % OUT]);
            near.filter_map(|(k, w)| Some(x.get(usize::try_from(k).ok()?)? * w))
                .sum()
        })
        .collect()
}

pub struct Apart {
    models: [Model; 2],
    turn: Turn,
    window: Vec<f32>,
}

impl Apart {
    pub fn open(folder: &Path) -> Result<Apart, String> {
        let model =
            |name: &str| Model::load_file(folder.join(name)).map_err(|e| format!("{name}: {e}"));
        let window =
            (0..WIDE).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / WIDE as f64).cos()) as f32);
        Ok(Apart {
            models: [model(FILES[0])?, model(FILES[1])?],
            turn: Turn::new(),
            window: window.collect(),
        })
    }

    /// The voice in `left` and `right` ([`RATE`] samples a second), both sides in one channel. `told`: the
    /// seconds done.
    pub fn voice(
        &self,
        left: &[f32],
        right: &[f32],
        mut told: impl FnMut(f64),
        on: &RunOptions,
    ) -> Result<Vec<f32>, String> {
        let n = left.len().min(right.len());
        // a window's half before the first sample, so every sample lies under whole windows
        let moments = n.div_ceil(HOP) + WIDE / HOP;
        let start = |m: usize| (m * HOP) as isize - (WIDE - HOP) as isize;
        let mut out = vec![0f32; n];
        let mut weight = vec![0f32; n];
        let useful = MOMENTS - 2 * BESIDE;
        for from in (0..moments).step_by(useful) {
            // both sides at once: one is the real part, the other the imaginary
            let mut loud = vec![0f32; 2 * MOMENTS * TONES];
            let mut tones: Vec<(Vec<f32>, Vec<f32>)> = Vec::with_capacity(MOMENTS);
            for k in 0..MOMENTS {
                let m = (from + k) as isize - BESIDE as isize;
                let (mut re, mut im) = (vec![0f32; WIDE], vec![0f32; WIDE]);
                if m >= 0 && (m as usize) < moments {
                    let at = start(m as usize);
                    for i in 0..WIDE {
                        let s = at + i as isize;
                        if s >= 0 && (s as usize) < n {
                            re[i] = left[s as usize] * self.window[i];
                            im[i] = right[s as usize] * self.window[i];
                        }
                    }
                    self.turn.forward(&mut re, &mut im);
                    for f in 0..TONES {
                        let g = (WIDE - f) % WIDE;
                        let size = |a: f32, b: f32| (a * a + b * b).sqrt() / 2.0;
                        loud[k * TONES + f] = size(re[f] + re[g], im[f] - im[g]);
                        loud[(MOMENTS + k) * TONES + f] = size(im[f] + im[g], re[g] - re[f]);
                    }
                }
                tones.push((re, im));
            }
            let x = NdTensor::from_data([2, 1, MOMENTS, TONES], loud);
            let mut of = vec![];
            for m in &self.models {
                let y = m.run_one(x.view().into(), Some(on.clone()));
                let y: NdTensor<f32, 4> = y
                    .map_err(|e| format!("the voice of the song: {e}"))?
                    .try_into()
                    .map_err(|e| format!("the voice of the song: {e}"))?;
                of.push(y.to_vec());
            }
            for (k, (re, im)) in tones.iter_mut().enumerate().skip(BESIDE).take(useful) {
                let m = from + k - BESIDE;
                if m >= moments {
                    break;
                }
                // the sum of both sides, each with the share its voice has
                let (mut sum, mut more) = (vec![0f32; WIDE], vec![0f32; WIDE]);
                for f in 0..TONES {
                    let share = |side: usize| {
                        let i = (side * MOMENTS + k) * TONES + f;
                        let (v, a) = (of[0][i] * of[0][i], of[1][i] * of[1][i]);
                        (v + 5e-11) / (v + a + 1e-10)
                    };
                    let g = (WIDE - f) % WIDE;
                    let (l, r) = (share(0), share(1));
                    let a = l * (re[f] + re[g]) + r * (im[f] + im[g]);
                    let b = l * (im[f] - im[g]) + r * (re[g] - re[f]);
                    (sum[f], more[f]) = (a / 2.0, b / 2.0);
                    if f > 0 {
                        (sum[g], more[g]) = (a / 2.0, -b / 2.0);
                    }
                }
                // back into samples: the same turn with the imaginary part the other way round
                more.iter_mut().for_each(|x| *x = -*x);
                self.turn.forward(&mut sum, &mut more);
                let at = start(m);
                for i in 0..WIDE {
                    let s = at + i as isize;
                    if s >= 0 && (s as usize) < n {
                        out[s as usize] += sum[i] / WIDE as f32 / 2.0 * self.window[i];
                        weight[s as usize] += self.window[i] * self.window[i];
                    }
                }
            }
            told((((from + useful) * HOP).min(n)) as f64 / RATE as f64);
        }
        for (x, w) in out.iter_mut().zip(&weight) {
            *x /= w.max(1e-3);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_is_found_where_it_is() {
        let t = Turn::new();
        let tone = |i: usize| (2.0 * PI * 37.0 * i as f64 / WIDE as f64).cos() as f32;
        let (mut re, mut im): (Vec<f32>, Vec<f32>) =
            ((0..WIDE).map(tone).collect(), vec![0.0; WIDE]);
        t.forward(&mut re, &mut im);
        let size = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
        assert!((size(37) - WIDE as f32 / 2.0).abs() < 1.0);
        assert!(size(36) < 1.0 && size(38) < 1.0);
    }
}
