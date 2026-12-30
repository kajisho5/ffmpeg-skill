//! The loudness of a sound (ITU-R BS.1770) and a limiter, worked out here instead of by starting
//! ffmpeg again and again: a minute of speech takes a few hundredths of a second.

use std::collections::VecDeque;

/// Two channels, one after the other in time, 48 kHz.
pub type Sound = Vec<[f32; 2]>;

const RATE: f64 = 48000.0;
const HOP: usize = (RATE * 0.1) as usize;
const REACH: usize = 12;
const AHEAD: usize = (RATE * 0.004) as usize;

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

/// Streaming ITU-R BS.1770 integrated loudness meter: holds one number per 100 ms instead of all samples.
pub struct Loudness {
    z: [[[f64; 2]; 2]; 2],
    parts: Vec<f64>,
    acc: f64,
    in_hop: usize,
}

impl Default for Loudness {
    fn default() -> Self {
        Self::new()
    }
}

impl Loudness {
    pub fn new() -> Self {
        Self {
            z: [[[0.0; 2]; 2]; 2],
            parts: Vec::new(),
            acc: 0.0,
            in_hop: 0,
        }
    }

    pub fn push(&mut self, block: &[[f32; 2]]) {
        for f in block {
            for side in 0..2 {
                let mut x = f[side] as f64;
                for (k, q) in WEIGHT.iter().enumerate() {
                    let y = q.b[0] * x + self.z[side][k][0];
                    self.z[side][k][0] = q.b[1] * x - q.a[0] * y + self.z[side][k][1];
                    self.z[side][k][1] = q.b[2] * x - q.a[1] * y;
                    x = y;
                }
                self.acc += x * x;
            }
            self.in_hop += 1;
            if self.in_hop == HOP {
                self.parts.push(self.acc);
                self.acc = 0.0;
                self.in_hop = 0;
            }
        }
    }

    pub fn finish(self) -> Option<f64> {
        // blocks of 400 ms, one every 100
        let blocks: Vec<f64> = self
            .parts
            .windows(4)
            .map(|w| w.iter().sum::<f64>() / (4 * HOP) as f64)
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
}

/// Integrated loudness in LUFS; None where nothing passes the gate.
pub fn loudness(s: &[[f32; 2]]) -> Option<f64> {
    let mut meter = Loudness::new();
    meter.push(s);
    meter.finish()
}

fn sinc_taps() -> [[f32; 2 * REACH]; 3] {
    let reach = REACH as isize;
    let mut taps = [[0f32; 2 * REACH]; 3];
    for (p_idx, row) in taps.iter_mut().enumerate() {
        let at = (p_idx + 1) as f64 / 4.0;
        let raw: Vec<f64> = (-reach + 1..=reach)
            .map(|k| {
                let x = std::f64::consts::PI * (k as f64 - at);
                let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                let w = (k as f64 - at) / reach as f64;
                sinc * (0.5 + 0.5 * (std::f64::consts::PI * w).cos())
            })
            .collect();
        let sum: f64 = raw.iter().sum();
        for (dst, v) in row.iter_mut().zip(raw) {
            *dst = (v / sum) as f32;
        }
    }
    taps
}

/// Four times oversampled true-peak scanner with a 12-sample lookahead window.
struct PeakWindow {
    taps: [[f32; 2 * REACH]; 3],
    buf: Vec<[f32; 2]>,
}

impl PeakWindow {
    fn new() -> Self {
        Self {
            taps: sinc_taps(),
            buf: Vec::new(),
        }
    }

    fn peak_at(&self, idx: usize) -> f32 {
        let here = self.buf[idx];
        let mut top = here[0].abs().max(here[1].abs());
        // only where the samples themselves come close can a peak between them matter
        let around = self.buf[idx - 2..=idx + 3]
            .iter()
            .fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
        if around > 0.25 {
            let window = &self.buf[idx - (REACH - 1)..=idx + REACH];
            for t in &self.taps {
                let mut sum = [0f32; 2];
                for (f, w) in window.iter().zip(t) {
                    sum[0] += f[0] * w;
                    sum[1] += f[1] * w;
                }
                top = top.max(sum[0].abs()).max(sum[1].abs());
            }
        }
        top
    }

    fn push(&mut self, block: &[[f32; 2]], mut emit: impl FnMut([f32; 2], f32)) {
        if block.is_empty() {
            return;
        }
        if self.buf.is_empty() {
            self.buf.resize(REACH - 1, block[0]);
        }
        self.buf.extend_from_slice(block);
        let end = self.buf.len().saturating_sub(REACH);
        if end > REACH - 1 {
            for idx in REACH - 1..end {
                emit(self.buf[idx], self.peak_at(idx));
            }
            self.buf.drain(..end - (REACH - 1));
        }
    }

    fn finish(mut self, mut emit: impl FnMut([f32; 2], f32)) {
        let Some(&last) = self.buf.last() else {
            return;
        };
        let target = self.buf.len();
        self.buf.resize(target + REACH, last);
        for idx in REACH - 1..target {
            emit(self.buf[idx], self.peak_at(idx));
        }
    }
}

/// Streaming true peak meter in dBTP.
pub struct TruePeak {
    window: PeakWindow,
    max: f32,
}

impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
}

impl TruePeak {
    pub fn new() -> Self {
        Self {
            window: PeakWindow::new(),
            max: 1e-9,
        }
    }

    pub fn push(&mut self, block: &[[f32; 2]]) {
        let max = &mut self.max;
        self.window.push(block, |_, p| {
            if p > *max {
                *max = p;
            }
        });
    }

    pub fn finish(mut self) -> f64 {
        let max = &mut self.max;
        self.window.finish(|_, p| {
            if p > *max {
                *max = p;
            }
        });
        20.0 * (*max as f64).log10()
    }
}

/// True peak in dBTP.
pub fn true_peak(s: &[[f32; 2]]) -> f64 {
    let mut meter = TruePeak::new();
    meter.push(s);
    meter.finish()
}

/// Streaming lookahead limiter: O(1) memory, identical samples to [`limited`].
pub struct Limiter {
    g: f32,
    top: f32,
    back: f32,
    window: PeakWindow,
    scaled: Vec<[f32; 2]>,
    pending: VecDeque<[f32; 2]>,
    min_q: VecDeque<(u64, f32)>,
    seen: u64,
    emitted: u64,
    hold: f32,
    hist: Vec<f32>,
    hist_pos: usize,
    sum: f32,
}

impl Limiter {
    pub fn new(gain: f64, ceiling: f64) -> Self {
        Self {
            g: 10f64.powf(gain / 20.0) as f32,
            top: 10f64.powf(ceiling / 20.0) as f32,
            back: (-1.0 / (RATE * 0.06)).exp() as f32,
            window: PeakWindow::new(),
            scaled: Vec::new(),
            pending: VecDeque::with_capacity(AHEAD + 2),
            min_q: VecDeque::with_capacity(AHEAD + 2),
            seen: 0,
            emitted: 0,
            hold: 1.0,
            hist: vec![1.0; AHEAD + 1],
            hist_pos: 0,
            sum: AHEAD as f32 + 1.0,
        }
    }

    fn step_sample(
        pending: &mut VecDeque<[f32; 2]>,
        min_q: &mut VecDeque<(u64, f32)>,
        emitted: &mut u64,
        hold: &mut f32,
        back: f32,
        hist: &mut [f32],
        hist_pos: &mut usize,
        sum: &mut f32,
        emit: &mut impl FnMut([f32; 2]),
    ) {
        let Some(sample) = pending.pop_front() else {
            return;
        };
        let idx = *emitted;
        *emitted += 1;
        while min_q.front().is_some_and(|(i, _)| *i < idx) {
            min_q.pop_front();
        }
        let least = min_q.front().map_or(1.0, |(_, v)| *v);
        *hold = if least < *hold {
            least
        } else {
            1.0 - (1.0 - *hold) * back
        };
        *hold = (*hold).min(least);
        let old = hist[*hist_pos];
        hist[*hist_pos] = *hold;
        *hist_pos = (*hist_pos + 1) % hist.len();
        *sum += *hold - old;
        let k = (*sum / (AHEAD as f32 + 1.0)).min(1.0);
        emit([sample[0] * k, sample[1] * k]);
    }

    pub fn push(&mut self, block: &[[f32; 2]], mut emit: impl FnMut([f32; 2])) {
        if block.is_empty() {
            return;
        }
        self.scaled.clear();
        self.scaled
            .extend(block.iter().map(|f| [f[0] * self.g, f[1] * self.g]));
        let top = self.top;
        let back = self.back;
        let pending = &mut self.pending;
        let min_q = &mut self.min_q;
        let seen = &mut self.seen;
        let emitted = &mut self.emitted;
        let hold = &mut self.hold;
        let hist = &mut self.hist;
        let hist_pos = &mut self.hist_pos;
        let sum = &mut self.sum;
        self.window.push(&self.scaled, |sample, p| {
            let need = if p > top { top / p } else { 1.0 };
            let i = *seen;
            *seen += 1;
            pending.push_back(sample);
            while min_q.back().is_some_and(|(_, v)| *v >= need) {
                min_q.pop_back();
            }
            min_q.push_back((i, need));
            if pending.len() > AHEAD {
                Self::step_sample(
                    pending, min_q, emitted, hold, back, hist, hist_pos, sum, &mut emit,
                );
            }
        });
    }

    pub fn finish(mut self, mut emit: impl FnMut([f32; 2])) {
        let top = self.top;
        let back = self.back;
        let pending = &mut self.pending;
        let min_q = &mut self.min_q;
        let seen = &mut self.seen;
        let emitted = &mut self.emitted;
        let hold = &mut self.hold;
        let hist = &mut self.hist;
        let hist_pos = &mut self.hist_pos;
        let sum = &mut self.sum;
        self.window.finish(|sample, p| {
            let need = if p > top { top / p } else { 1.0 };
            let i = *seen;
            *seen += 1;
            pending.push_back(sample);
            while min_q.back().is_some_and(|(_, v)| *v >= need) {
                min_q.pop_back();
            }
            min_q.push_back((i, need));
            if pending.len() > AHEAD {
                Self::step_sample(
                    pending, min_q, emitted, hold, back, hist, hist_pos, sum, &mut emit,
                );
            }
        });
        while !pending.is_empty() {
            Self::step_sample(
                pending, min_q, emitted, hold, back, hist, hist_pos, sum, &mut emit,
            );
        }
    }
}

/// `s` made louder by `gain` dB with no point above `ceiling` dBTP: it turns down 4 ms before a peak
/// and comes back within about a tenth of a second.
pub fn limited(s: &[[f32; 2]], gain: f64, ceiling: f64) -> Sound {
    let mut out = Vec::with_capacity(s.len());
    let mut limiter = Limiter::new(gain, ceiling);
    limiter.push(s, |f| out.push(f));
    limiter.finish(|f| out.push(f));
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

    #[test]
    fn streaming_meters_and_limiter_match_whole_buffer_across_uneven_blocks() {
        let mut s = tone(440.0, 0.25, 1.2);
        for f in &mut s[12000..13500] {
            f[0] *= 3.8;
            f[1] *= 3.4;
        }
        for f in &mut s[35000..36000] {
            f[0] = 0.0;
            f[1] = 0.0;
        }

        let whole_lufs = loudness(&s);
        let whole_peak = true_peak(&s);
        let whole_lim = limited(&s, 5.5, -1.5);

        // Push in uneven block sizes that cross hop, lookahead, and sinc boundaries.
        let sizes = [1, 7, 13, 191, 192, 193, 4799, 4800, 4801, 113];
        let mut meter_l = Loudness::new();
        let mut meter_p = TruePeak::new();
        let mut limiter = Limiter::new(5.5, -1.5);
        let mut streamed_lim = Vec::with_capacity(s.len());

        let mut pos = 0;
        let mut step = 0;
        while pos < s.len() {
            let take = sizes[step % sizes.len()].min(s.len() - pos);
            let block = &s[pos..pos + take];
            meter_l.push(block);
            meter_p.push(block);
            limiter.push(block, |f| streamed_lim.push(f));
            pos += take;
            step += 1;
        }
        limiter.finish(|f| streamed_lim.push(f));

        let streamed_lufs = meter_l.finish();
        let streamed_peak = meter_p.finish();

        assert_eq!(whole_lufs.is_some(), streamed_lufs.is_some());
        assert!(
            (whole_lufs.unwrap() - streamed_lufs.unwrap()).abs() < 1e-12,
            "loudness differed: {whole_lufs:?} vs {streamed_lufs:?}"
        );
        assert!(
            (whole_peak - streamed_peak).abs() < 1e-12,
            "true_peak differed: {whole_peak} vs {streamed_peak}"
        );
        assert_eq!(whole_lim.len(), streamed_lim.len());
        for (i, (a, b)) in whole_lim.iter().zip(&streamed_lim).enumerate() {
            assert!(
                (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
                "sample {i} differed: {a:?} vs {b:?}"
            );
        }
    }
}
