//! What the speech model listens to: the log-mel picture of a sound, 80 or 128 bands high and one
//! column for every 10 ms, made the way whisper's own code makes it.

const N_FFT: usize = 400;
/// Samples per column at 16 kHz.
pub const HOP: usize = 160;
/// Columns in the 30 s the model always looks at.
pub const COLUMNS: usize = 3000;

fn to_mel(hz: f64) -> f64 {
    if hz < 1000.0 {
        hz * 3.0 / 200.0
    } else {
        15.0 + (hz / 1000.0).ln() * 27.0 / 6.4f64.ln()
    }
}

fn to_hz(mel: f64) -> f64 {
    if mel < 15.0 {
        mel * 200.0 / 3.0
    } else {
        1000.0 * ((mel - 15.0) * 6.4f64.ln() / 27.0).exp()
    }
}

/// One triangle per band (librosa's slaney filters): the first bin it covers and its weights.
fn filters(bands: usize) -> Vec<(usize, Vec<f32>)> {
    let top = to_mel(8000.0);
    let hz: Vec<f64> = (0..bands + 2)
        .map(|i| to_hz(top * i as f64 / (bands + 1) as f64))
        .collect();
    (0..bands)
        .map(|m| {
            let area = 2.0 / (hz[m + 2] - hz[m]);
            let all: Vec<f32> = (0..=N_FFT / 2)
                .map(|k| {
                    let f = k as f64 * 40.0;
                    let up = (f - hz[m]) / (hz[m + 1] - hz[m]);
                    let down = (hz[m + 2] - f) / (hz[m + 2] - hz[m + 1]);
                    (up.min(down).max(0.0) * area) as f32
                })
                .collect();
            let from = all.iter().position(|w| *w > 0.0).unwrap_or(0);
            let to = all.iter().rposition(|w| *w > 0.0).map_or(from, |i| i + 1);
            (from, all[from..to].to_vec())
        })
        .collect()
}

pub(crate) type C = (f32, f32);

/// The transform of `x[from], x[from + step], ...` (as many as `out` holds) into `out`: evens and odds down
/// to an odd number of points, which are summed as they stand. `turns` goes once round for all of `x`.
pub(crate) fn fft(x: &[C], from: usize, step: usize, out: &mut [C], turns: &[C]) {
    let n = out.len();
    if n % 2 == 1 {
        for (k, o) in out.iter_mut().enumerate() {
            let mut sum = (0f32, 0f32);
            for j in 0..n {
                let (v, t) = (x[from + j * step], turns[(j * k * step) % turns.len()]);
                sum.0 += v.0 * t.0 - v.1 * t.1;
                sum.1 += v.0 * t.1 + v.1 * t.0;
            }
            *o = sum;
        }
        return;
    }
    let half = n / 2;
    let (even, odd) = out.split_at_mut(half);
    fft(x, from, step * 2, even, turns);
    fft(x, from + step, step * 2, odd, turns);
    for k in 0..half {
        let t = turns[k * step];
        let q = (
            odd[k].0 * t.0 - odd[k].1 * t.1,
            odd[k].0 * t.1 + odd[k].1 * t.0,
        );
        let e = even[k];
        even[k] = (e.0 + q.0, e.1 + q.1);
        odd[k] = (e.0 - q.0, e.1 - q.1);
    }
}

/// The first 30 s of `pcm` (16 kHz, one channel; shorter is followed by silence), `bands` rows of
/// [`COLUMNS`] values one after the other.
pub fn log_mel(pcm: &[f32], bands: usize) -> Vec<f32> {
    let mut sound = pcm[..pcm.len().min(COLUMNS * HOP)].to_vec();
    sound.resize(COLUMNS * HOP, 0.0);
    let pad = N_FFT / 2;
    // mirrored past both ends, as torch.stft(center=True) does
    let mut padded = Vec::with_capacity(sound.len() + N_FFT);
    padded.extend((1..=pad).rev().map(|i| sound[i]));
    padded.extend_from_slice(&sound);
    padded.extend((0..pad).map(|i| sound[sound.len() - 2 - i]));
    let turn = |i: usize| 2.0 * std::f64::consts::PI * i as f64 / N_FFT as f64;
    let window: Vec<f32> = (0..N_FFT)
        .map(|i| (0.5 - 0.5 * turn(i).cos()) as f32)
        .collect();
    let turns: Vec<C> = (0..N_FFT)
        .map(|i| (turn(i).cos() as f32, -turn(i).sin() as f32))
        .collect();
    let filters = filters(bands);
    let mut out = vec![0f32; bands * COLUMNS];
    let mut frame = vec![(0f32, 0f32); N_FFT];
    let mut spectrum = vec![(0f32, 0f32); N_FFT];
    let mut power = vec![0f32; N_FFT / 2 + 1];
    for t in 0..COLUMNS {
        for (i, f) in frame.iter_mut().enumerate() {
            *f = (padded[t * HOP + i] * window[i], 0.0);
        }
        fft(&frame, 0, 1, &mut spectrum, &turns);
        for (p, s) in power.iter_mut().zip(&spectrum) {
            *p = s.0 * s.0 + s.1 * s.1;
        }
        for (band, (from, weights)) in filters.iter().enumerate() {
            let sum: f32 = weights
                .iter()
                .zip(&power[*from..])
                .map(|(w, p)| w * p)
                .sum();
            out[band * COLUMNS + t] = sum.max(1e-10).log10();
        }
    }
    let least = out.iter().copied().fold(f32::MIN, f32::max) - 8.0;
    for v in &mut out {
        *v = (v.max(least) + 4.0) / 4.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lights_its_own_band_only_while_it_sounds() {
        let pcm: Vec<f32> = (0..16000)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 1000.0 / 16000.0).sin() * 0.5)
            .collect();
        let m = log_mel(&pcm, 80);
        let at = |band: usize, t: usize| m[band * COLUMNS + t];
        let loudest = (0..80)
            .max_by(|a, b| at(*a, 50).total_cmp(&at(*b, 50)))
            .unwrap();
        // 1 kHz is 15 mel of 45.2 in all, 81 steps
        assert!((25..=28).contains(&loudest), "{loudest}");
        assert!(at(loudest, 50) > at(loudest, 500) + 1.0);
    }
}
