//! sync.py's measurement, shared with multicam.py (`from sync import measure_offset`): both tracks
//! decoded to mono 8 kHz PCM, reduced to a mean-removed loudness envelope, cross-correlated with
//! sync.py's own radix-2 FFT (coarse, 20 ms), then refined by direct correlation (1 ms). The
//! arithmetic is Python's, operation for operation: its complex product and quotient, its
//! summation order, so an offset and a confidence come out as the same doubles.

use crate::analysis::decode_pcm_mono_checked;
use crate::py::{g, round_int};
use crate::state::{DieOpts, die_with};

/// SR: the decode sample rate.
pub const SR: i64 = 8000;
const MIN_OVERLAP_FRACTION: f64 = 0.35;
const OVERLAP_WEIGHT_EXP: f64 = 0.5;

/// Python's max(a, b) of two floats: `b` only when it is greater.
pub fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// Python's min(a, b) of two floats: `b` only when it is smaller.
pub fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// Python's int(x) of a float: toward zero (a value no int holds saturates; the callers' ranges
/// keep them far inside).
pub fn py_trunc(x: f64) -> i64 {
    x as i64
}

/// sync.decode_mono(path, seconds, start)
pub fn decode_mono(path: &str, seconds: f64, start: f64) -> Vec<f64> {
    decode_pcm_mono_checked(path, SR, Some(seconds), start)
}

/// rms_envelope(samples, step, full_blocks_only=, remove_mean=)
pub fn rms_envelope_opts(
    samples: &[f64],
    step: i64,
    full_blocks_only: bool,
    remove_mean: bool,
) -> Vec<f64> {
    let step = step.max(1) as usize;
    let n = samples.len() as i64;
    let stop = if full_blocks_only {
        n - step as i64 + 1
    } else {
        n
    };
    let mut env = vec![];
    let mut i = 0i64;
    while i < stop.max(0) {
        let block = &samples[i as usize..(i as usize + step).min(samples.len())];
        let mut s = 0.0f64;
        for x in block {
            s += x * x;
        }
        env.push((s / block.len() as f64).sqrt());
        i += step as i64;
    }
    if remove_mean && !env.is_empty() {
        let mut total = 0.0f64;
        for e in &env {
            total += e;
        }
        let mean = total / env.len() as f64;
        env = env.iter().map(|e| e - mean).collect();
    }
    env
}

/// sync.envelope(): RMS per full block, mean-removed.
pub fn envelope(samples: &[f64], step: i64) -> Vec<f64> {
    rms_envelope_opts(samples, step, true, true)
}

#[derive(Clone, Copy)]
pub(crate) struct C {
    pub(crate) re: f64,
    pub(crate) im: f64,
}

impl C {
    /// _Py_c_prod
    pub(crate) fn mul(self, b: C) -> C {
        C {
            re: self.re * b.re - self.im * b.im,
            im: self.re * b.im + self.im * b.re,
        }
    }
    fn add(self, b: C) -> C {
        C {
            re: self.re + b.re,
            im: self.im + b.im,
        }
    }
    fn sub(self, b: C) -> C {
        C {
            re: self.re - b.re,
            im: self.im - b.im,
        }
    }
    fn conj(self) -> C {
        C {
            re: self.re,
            im: -self.im,
        }
    }
}

/// Power at each nonnegative frequency of a real, radix-two frame.
pub fn power_spectrum(frame: &[f64]) -> Vec<f64> {
    assert!(frame.len().is_power_of_two());
    fft(frame.iter().map(|&re| C { re, im: 0. }).collect())
        .into_iter()
        .take(frame.len() / 2 + 1)
        .map(|v| v.re * v.re + v.im * v.im)
        .collect()
}

/// sync.fft(): iterative radix-2 Cooley-Tukey, len a power of two.
pub(crate) fn fft(mut a: Vec<C>) -> Vec<C> {
    let n = a.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut length = 2usize;
    while length <= n {
        let ang = -2.0 * std::f64::consts::PI / length as f64;
        let wlen = C {
            re: ang.cos(),
            im: ang.sin(),
        };
        let half = length / 2;
        let mut i = 0;
        while i < n {
            let mut w = C { re: 1.0, im: 0.0 };
            for k in 0..half {
                let u = a[i + k];
                let v = a[i + k + half].mul(w);
                a[i + k] = u.add(v);
                a[i + k + half] = u.sub(v);
                w = w.mul(wlen);
            }
            i += length;
        }
        length <<= 1;
    }
    a
}

/// sync.ifft()'s real parts: conj, fft, conj / n (the quotient as _Py_c_quot takes it).
fn ifft_real(a: &[C]) -> Vec<f64> {
    let n = a.len() as f64;
    let out = fft(a.iter().map(|x| x.conj()).collect());
    out.iter()
        .map(|x| {
            let c = x.conj();
            let ratio = 0.0 / n;
            let denom = n + 0.0 * ratio;
            (c.re + c.im * ratio) / denom
        })
        .collect()
}

/// sync.cross_correlate(ref, other, max_lag): (best lag, confidence).
pub fn cross_correlate(r: &[f64], o: &[f64], max_lag: i64) -> (i64, f64) {
    let mut n = 1usize;
    while n < r.len() + o.len() {
        n <<= 1;
    }
    let pad = |v: &[f64]| -> Vec<C> {
        let mut out: Vec<C> = v.iter().map(|x| C { re: *x, im: 0.0 }).collect();
        out.resize(n, C { re: 0.0, im: 0.0 });
        out
    };
    let fa = fft(pad(r));
    let fb = fft(pad(o));
    let prod: Vec<C> = fa.iter().zip(&fb).map(|(x, y)| x.mul(y.conj())).collect();
    let corr = ifft_real(&prod);
    let prefix = |v: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0];
        let mut acc = 0.0f64;
        for x in v {
            acc += x * x;
            out.push(acc);
        }
        out
    };
    let (pr, po) = (prefix(r), prefix(o));
    let (lr, lo) = (r.len() as i64, o.len() as i64);
    let max_lag = max_lag.min(n as i64 / 2 - 1);
    let (mut best_lag, mut best_val, mut second) = (0i64, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let min_overlap = 10i64.max(py_trunc(MIN_OVERLAP_FRACTION * lr.min(lo) as f64));
    let mut scores: Vec<(f64, i64)> = vec![];
    let mut lag = -max_lag;
    while lag <= max_lag {
        let (r0, r1) = (0i64.max(lag), lr.min(lo + lag));
        if r1 - r0 < min_overlap {
            lag += 1;
            continue;
        }
        let e_ref = pr[r1 as usize] - pr[r0 as usize];
        let e_oth = po[(r1 - lag) as usize] - po[(r0 - lag) as usize];
        let denom = (e_ref * e_oth).sqrt();
        if denom <= 0.0 {
            lag += 1;
            continue;
        }
        let mut val = corr[lag.rem_euclid(n as i64) as usize] / denom;
        val *= ((r1 - r0) as f64 / lr.min(lo) as f64).powf(OVERLAP_WEIGHT_EXP);
        scores.push((val, lag));
        if val > best_val {
            best_val = val;
            best_lag = lag;
        }
        lag += 1;
    }
    let by_lag: std::collections::HashMap<i64, f64> =
        scores.iter().map(|(v, l)| (*l, *v)).collect();
    for (val, lag) in &scores {
        let left = by_lag.get(&(lag - 1)).copied().unwrap_or(f64::NEG_INFINITY);
        let right = by_lag.get(&(lag + 1)).copied().unwrap_or(f64::NEG_INFINITY);
        if (lag - best_lag).abs() > 5 && *val > second && *val >= left && *val >= right {
            second = *val;
        }
    }
    let mut conf = py_max(0.0, py_min(1.0, best_val));
    if second > f64::NEG_INFINITY && best_val > 0.0 {
        let margin = (best_val - second) / best_val;
        conf *= py_min(1.0, 0.5 + margin);
    }
    (best_lag, conf)
}

/// sync.refine(): direct correlation at fine resolution around a coarse estimate.
pub fn refine(
    ref_s: &[f64],
    oth_s: &[f64],
    coarse_offset: f64,
    fine_step: i64,
    window_s: f64,
) -> f64 {
    let ref_e = envelope(ref_s, fine_step);
    let oth_e = envelope(oth_s, fine_step);
    let centre = round_int(coarse_offset * SR as f64 / fine_step as f64);
    let span = py_trunc(window_s * SR as f64 / fine_step as f64);
    let (mut best_lag, mut best_val) = (centre, f64::NEG_INFINITY);
    for lag in centre - span..centre + span + 1 {
        let (lo, hi) = (
            0i64.max(lag),
            (ref_e.len() as i64).min(oth_e.len() as i64 + lag),
        );
        if hi - lo < 10 {
            continue;
        }
        let mut val = 0.0f64;
        for i in lo..hi {
            val += ref_e[i as usize] * oth_e[(i - lag) as usize];
        }
        val /= (hi - lo) as f64;
        if val > best_val {
            best_val = val;
            best_lag = lag;
        }
    }
    (best_lag * fine_step) as f64 / SR as f64
}

/// sync.measure_offset(): (offset seconds, confidence) for a window from `start` in both files.
pub fn measure_offset(
    ref_path: &str,
    oth_path: &str,
    start: f64,
    seconds: f64,
    step_ms: f64,
    max_offset: f64,
    fine_ms: f64,
) -> (f64, f64) {
    let ref_s = decode_mono(ref_path, seconds, start);
    let oth_s = decode_mono(oth_path, seconds, start);
    let step = 1i64.max(py_trunc(SR as f64 * step_ms / 1000.0));
    let r = envelope(&ref_s, step);
    let o = envelope(&oth_s, step);
    if r.len() < 10 || o.len() < 10 {
        let short: Vec<&str> = [(ref_path, &r), (oth_path, &o)]
            .iter()
            .filter(|(_, e)| e.len() < 10)
            .map(|(p, _)| *p)
            .collect();
        die_with(
            "input",
            format!(
                "not enough audio to analyse in {} (needs at least {} s of audio from {} s)",
                short.join(" and "),
                g(10.0 * step_ms / 1000.0),
                g(start)
            ),
            DieOpts::default(),
        );
    }
    let max_lag = py_trunc(max_offset * SR as f64 / step as f64);
    let (lag, score) = cross_correlate(&r, &o, max_lag);
    let mut offset = (lag * step) as f64 / SR as f64;
    if fine_ms != 0.0 && fine_ms < step_ms {
        offset = refine(
            &ref_s,
            &oth_s,
            offset,
            1i64.max(py_trunc(SR as f64 * fine_ms / 1000.0)),
            step_ms / 1000.0 * 2.0,
        );
    }
    (offset, py_max(0.0, py_min(1.0, score)))
}
