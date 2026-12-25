//! The loudness of a sound (ITU-R BS.1770) and a limiter, worked out here instead of by starting
//! ffmpeg again and again: a minute of speech takes a few hundredths of a second.

/// Two channels, one after the other in time, 48 kHz.
pub type Sound = Vec<[f32; 2]>;

const RATE: f64 = 48000.0;

struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

/// The two filters of the K weighting at 48 kHz.
const WEIGHT: [Biquad; 2] = [
    Biquad {
        b: [1.53512485958697, -2.69169618940638, 1.19839281085285],
        a: [-1.69065929318241, 0.73248077421585],
    },
    Biquad {
        b: [1.0, -2.0, 1.0],
        a: [-1.99004745483398, 0.99007225036621],
    },
];

/// Integrated loudness in LUFS; None where nothing passes the gate.
pub fn loudness(s: &[[f32; 2]]) -> Option<f64> {
    let hop = (RATE * 0.1) as usize;
    let mut parts: Vec<f64> = vec![0.0; s.len() / hop];
    for side in 0..2 {
        let mut z = [[0f64; 2]; 2];
        for (i, f) in s.iter().enumerate() {
            let mut x = f[side] as f64;
            for (k, q) in WEIGHT.iter().enumerate() {
                let y = q.b[0] * x + z[k][0];
                z[k][0] = q.b[1] * x - q.a[0] * y + z[k][1];
                z[k][1] = q.b[2] * x - q.a[1] * y;
                x = y;
            }
            if let Some(p) = parts.get_mut(i / hop) {
                *p += x * x;
            }
        }
    }
    // blocks of 400 ms, one every 100
    let blocks: Vec<f64> = parts
        .windows(4)
        .map(|w| w.iter().sum::<f64>() / (4 * hop) as f64)
        .collect();
    let lufs = |p: f64| -0.691 + 10.0 * p.log10();
    let mean = |least: f64| {
        let loud: Vec<f64> = blocks
            .iter()
            .copied()
            .filter(|p| *p > 0.0 && lufs(*p) > least)
            .collect();
        (!loud.is_empty()).then(|| loud.iter().sum::<f64>() / loud.len() as f64)
    };
    Some(lufs(mean(lufs(mean(-70.0)?) - 10.0)?))
}

/// The highest point the sound reaches between its samples as well as on them, for each sample, as
/// a part of full scale: four times oversampled.
fn peaks(s: &[[f32; 2]]) -> Vec<f32> {
    // a windowed sinc, 12 samples to either side
    const REACH: isize = 12;
    let taps: Vec<Vec<f32>> = (1..4)
        .map(|p| {
            let at = p as f64 / 4.0;
            let raw: Vec<f64> = (-REACH + 1..=REACH)
                .map(|k| {
                    let x = std::f64::consts::PI * (k as f64 - at);
                    let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                    let w = (k as f64 - at) / REACH as f64;
                    sinc * (0.5 + 0.5 * (std::f64::consts::PI * w).cos())
                })
                .collect();
            let sum: f64 = raw.iter().sum();
            raw.iter().map(|v| (v / sum) as f32).collect()
        })
        .collect();
    let n = s.len() as isize;
    (0..n)
        .map(|i| {
            let near = |j: isize| s[j.clamp(0, n - 1) as usize];
            let here = near(i);
            let mut top = here[0].abs().max(here[1].abs());
            // only where the samples themselves come close can a peak between them matter
            let around = (-2..=3)
                .map(|k| near(i + k))
                .fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
            if around > 0.25 {
                for t in &taps {
                    let mut sum = [0f32; 2];
                    for (k, w) in t.iter().enumerate() {
                        let f = near(i - REACH + 1 + k as isize);
                        sum[0] += f[0] * w;
                        sum[1] += f[1] * w;
                    }
                    top = top.max(sum[0].abs()).max(sum[1].abs());
                }
            }
            top
        })
        .collect()
}

/// True peak in dBTP.
pub fn true_peak(s: &[[f32; 2]]) -> f64 {
    20.0 * (peaks(s).into_iter().fold(1e-9, f32::max) as f64).log10()
}

/// `s` made louder by `gain` dB with no point above `ceiling` dBTP: it turns down 4 ms before a peak
/// and comes back within about a tenth of a second.
pub fn limited(s: &[[f32; 2]], gain: f64, ceiling: f64) -> Sound {
    let g = 10f64.powf(gain / 20.0) as f32;
    let top = 10f64.powf(ceiling / 20.0) as f32;
    let loud: Sound = s.iter().map(|f| [f[0] * g, f[1] * g]).collect();
    let ahead = (RATE * 0.004) as usize;
    let back = (-1.0 / (RATE * 0.06)).exp() as f32;
    let need: Vec<f32> = peaks(&loud)
        .into_iter()
        .map(|p| if p > top { top / p } else { 1.0 })
        .collect();
    // the least of the next 4 ms, then smoothed over the same 4 ms: never late, never sudden
    let n = need.len();
    let mut least = vec![1f32; n];
    let mut queue: std::collections::VecDeque<usize> = Default::default();
    for i in (0..n).rev() {
        while queue.back().is_some_and(|j| need[*j] >= need[i]) {
            queue.pop_back();
        }
        queue.push_back(i);
        while queue.front().is_some_and(|j| *j > i + ahead) {
            queue.pop_front();
        }
        least[i] = queue.front().map_or(1.0, |j| need[*j]);
    }
    let mut hold = 1f32;
    for v in &mut least {
        hold = if *v < hold {
            *v
        } else {
            1.0 - (1.0 - hold) * back
        };
        hold = hold.min(*v);
        *v = hold;
    }
    let mut sum: f32 = ahead as f32 + 1.0;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        sum += least[i] - if i > ahead { least[i - ahead - 1] } else { 1.0 };
        let k = (sum / (ahead as f32 + 1.0)).min(1.0);
        out.push([loud[i][0] * k, loud[i][1] * k]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, level: f64, seconds: f64) -> Sound {
        (0..(RATE * seconds) as usize)
            .map(|i| {
                let v = (level * (2.0 * std::f64::consts::PI * hz * i as f64 / RATE).sin()) as f32;
                [v, v]
            })
            .collect()
    }

    #[test]
    fn a_reference_tone_measures_what_the_standard_says() {
        // EBU Tech 3341, case 1: a stereo 1 kHz sine at -23 dBFS is -23.0 LUFS
        let l = loudness(&tone(1000.0, 10f64.powf(-23.0 / 20.0), 20.0)).unwrap();
        assert!((l + 23.0).abs() < 0.1, "{l}");
        assert_eq!(loudness(&vec![[0.0, 0.0]; 96000]), None);
    }

    #[test]
    fn a_peak_between_two_samples_is_found() {
        // 12 kHz, sampled 45 degrees off its top: every sample is at 0.707, the wave at 1
        let s: Sound = (0..4800)
            .map(|i| {
                let v = (std::f64::consts::PI * (i as f64 / 2.0 + 0.25)).sin() as f32;
                [v, v]
            })
            .collect();
        let p = true_peak(&s);
        // four times oversampled is within half a dB
        assert!(p.abs() < 0.5, "{p}");
    }

    #[test]
    fn nothing_passes_the_ceiling_and_the_quiet_parts_are_left_alone() {
        let mut s = tone(200.0, 0.1, 1.0);
        for f in &mut s[24000..24480] {
            f[0] *= 9.0;
            f[1] *= 9.0;
        }
        let out = limited(&s, 6.0, -2.0);
        assert!(true_peak(&out) <= -1.9, "{}", true_peak(&out));
        assert!((out[2000][0] - s[2000][0] * 1.9953).abs() < 1e-3);
    }
}
