//! sound-design-skill shaping.py / pcm.py (ADR-011). Compute in source
//! frames, cut and join with the existing tools, remeasure the encoded wrap.
use super::*;
use ffskill::round_to as round;
use std::f64::consts::{SQRT_2, TAU};

fn blocks(x: &[f64], d: usize) -> Vec<f64> {
    x.chunks_exact(d)
        .map(|b| b.iter().sum::<f64>() / d as f64)
        .collect()
}
fn bands(x: &[f64], rate: usize) -> Vec<(usize, f64)> {
    let d = (rate / 12000).max(1);
    let y = blocks(x, d);
    let r = rate as f64 / d as f64;
    let mut n = 512;
    while n > y.len() && n > 16 {
        n /= 2
    }
    let mut power = vec![0.; n / 2 + 1];
    let mut frame = vec![0.; n];
    let count = (y.len() / n).max(1);
    for start in (0..count * n).step_by(n) {
        for (i, z) in frame.iter_mut().enumerate() {
            *z = y.get(start + i).copied().unwrap_or(0.)
                * (0.5 - 0.5 * (TAU * i as f64 / (n - 1) as f64).cos())
        }
        for (sum, v) in power.iter_mut().zip(ffskill::xcorr::power_spectrum(&frame)) {
            *sum += v
        }
    }
    let mut out = Vec::new();
    for hz in [63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000] {
        let hi = hz as f64 * SQRT_2;
        if hi >= r / 2. {
            break;
        }
        let bin = |f: f64| (f * n as f64 / r).round() as usize;
        let a = bin(hz as f64 / SQRT_2).max(1);
        let b = bin(hi).min(n / 2).max(a + 1);
        out.push((
            hz,
            round(
                10. * (power[a..b].iter().sum::<f64>() / (count * n) as f64 + 1e-18).log10(),
                2,
            ),
        ))
    }
    out
}
fn seam(x: &[f64], rate: usize, i: usize, w: usize) -> Value {
    if i < w || i > x.len().saturating_sub(w) {
        return json!({"sample":i,"passed":false,"reasons":["not enough samples on both sides"]});
    }
    let mut near = 0f64;
    let mut around = vec![];
    let radius = rate / 1000;
    for k in i.saturating_sub(rate / 20).max(2)..(i + rate / 20).min(x.len()) {
        let diff = (x[k] - 2. * x[k - 1] + x[k - 2]).abs();
        if k.abs_diff(i) <= radius {
            near = near.max(diff)
        } else if k.abs_diff(i) > radius * 2 {
            around.push(diff)
        }
    }
    around.sort_unstable_by(f64::total_cmp);
    let p = (0.99 * around.len().saturating_sub(1) as f64).round() as usize;
    let click = round(
        near / around.get(p).copied().unwrap_or_default().max(1e-4),
        3,
    );
    let before = &x[i - w..i];
    let after = &x[i..i + w];
    let db = |y: &[f64]| {
        20. * (y.iter().map(|s| s * s).sum::<f64>() / y.len() as f64)
            .sqrt()
            .max(1e-9)
            .log10()
    };
    let (a, b) = (db(before), db(after));
    let (aa, bb) = (bands(before, rate), bands(after, rate));
    let top = aa
        .iter()
        .chain(bb.iter())
        .map(|p| p.1)
        .fold(-180., f64::max);
    let mut spectrum = 0f64;
    let mut used = vec![];
    for ((hz, left), (_, right)) in aa.into_iter().zip(bb) {
        if left.max(right) >= top - 30. {
            used.push(hz.to_string());
            spectrum = spectrum.max((left - right).abs())
        }
    }
    let spectrum = round(spectrum, 3);
    let delta = round((a - b).abs(), 3);
    let silent = a < -60. && b < -60.;
    let mut reasons = vec![];
    if !silent {
        if click > 3. {
            reasons.push("click")
        }
        if delta > 1.5 {
            reasons.push("level")
        }
        if spectrum > 6. {
            reasons.push("spectrum")
        }
    }
    json!({"sample":i,"time":round(i as f64/rate as f64,6),"passed":reasons.is_empty(),"reasons":reasons,"silent":silent,"level_before_dbfs":round(a,2),"level_after_dbfs":round(b,2),"level_delta_db":delta,"spectrum_delta_db":spectrum,"bands_compared":used,"click_ratio":click})
}
fn ncc(x: &[f64], i: usize, n: usize) -> f64 {
    let (mut ab, mut aa, mut bb) = (0., 0., 0.);
    for (a, b) in x[..n].iter().zip(&x[i..i + n]) {
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    let den = (aa * bb).sqrt();
    if den > 1e-12 { ab / den } else { 0. }
}
fn closest(scores: Vec<(usize, f64)>, target: usize) -> usize {
    let top = scores.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    scores
        .into_iter()
        .filter(|p| p.1 >= top - 0.02)
        .min_by_key(|p| p.0.abs_diff(target))
        .unwrap()
        .0
}
fn point(
    x: &[f64],
    rate: usize,
    target: usize,
    search: usize,
    fade: usize,
) -> Result<usize, String> {
    let lo = (2 * fade + 1).max(target.saturating_sub(search));
    let hi = (target + search).min(x.len().saturating_sub(fade + 1));
    if lo > hi {
        return Err("source too short for loop and crossfade".into());
    }
    if lo == hi {
        return Ok(lo);
    }
    let d = rate / 2000;
    let y = blocks(x, d);
    let best = closest(
        (lo / d..=hi / d)
            .map(|k| (k * d, ncc(&y, k, fade / d)))
            .collect(),
        target,
    );
    Ok(closest(
        (lo.max(best.saturating_sub(d))..=hi.min(best + d))
            .map(|k| (k, ncc(x, k, fade.min(4096))))
            .collect(),
        best,
    ))
}
fn read(src: &str, channel: Option<usize>) -> Result<(Vec<f64>, usize, Value), String> {
    let info = tool("probe", &[src.into()])?;
    let stream = &info["audio_streams"][0];
    let rate = stream["sample_rate"].as_u64().unwrap_or(0) as usize;
    if !(8000..=96000).contains(&rate)
        || info["stream_counts"]["audio"] != 1
        || info["stream_counts"]["video"] != 0
        || !matches!(stream["channels"].as_u64(), Some(1 | 2))
        || !stream["codec"]
            .as_str()
            .is_some_and(|s| s.starts_with("pcm_"))
        || !src.to_ascii_lowercase().ends_with(".wav")
    {
        return Err("requires mono or stereo PCM WAV at 8–96 kHz".into());
    }
    const MAX: usize = 32000000;
    if !info["duration"]
        .as_f64()
        .is_some_and(|d| d > 0. && d * rate as f64 <= MAX as f64)
    {
        return Err("need a measured duration of at most 32 million samples per channel".into());
    }
    let samples = ffskill::analysis::decode_channel(
        src,
        rate as i64,
        Some((MAX + rate) as f64 / rate as f64),
        0.,
        channel,
    )?;
    if samples.is_empty() || samples.len() > MAX || !samples.iter().all(|v| v.is_finite()) {
        return Err("cannot decode PCM within sample budget".into());
    }
    Ok((samples, rate, info))
}
fn stereo(left: Value, right: Value) -> Value {
    let mut result = if left["passed"] == false {
        left.clone()
    } else {
        right.clone()
    };
    result["channels"] = json!([left, right]);
    result
}
fn seconds(p: &Map<String, Value>, k: &str, default: f64, lo: f64, hi: f64) -> Result<f64, String> {
    p.get(k)
        .map_or(Some(default), Value::as_f64)
        .filter(|v| (lo..=hi).contains(v))
        .ok_or_else(|| format!("{k} requires {lo}..{hi} seconds"))
}
pub(super) fn inspect(src: &str, p: Map<String, Value>) -> Answer {
    let window = seconds(&p, "window", 1., 0.05, 5.)?;
    let times = p["seams"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 128)
        .ok_or("provide 1..128 seam times")?;
    let (x, rate, info) = read(src, Some(0))?;
    let w = (window * rate as f64) as usize;
    let mut rows = vec![];
    for t in times {
        let s = t
            .as_f64()
            .filter(|n| *n >= 0. && *n <= x.len() as f64 / rate as f64)
            .ok_or("time outside source")?;
        rows.push(seam(
            &x,
            rate,
            (s * rate as f64).round_ties_even() as usize,
            w,
        ))
    }
    if info["audio_streams"][0]["channels"] == 2 {
        let (right, r, _) = read(src, Some(1))?;
        if r != rate || right.len() != x.len() {
            return Err("channel length changed".into());
        }
        for row in &mut rows {
            let i = row["sample"].as_u64().unwrap() as usize;
            *row = stereo(row.take(), seam(&right, rate, i, w));
        }
    }
    Ok(json!({"tool":"pcm","passed":rows.iter().all(|v|v["passed"]==true),"seams":rows}))
}
pub(super) fn render(src: &str, out: &str, p: Map<String, Value>) -> Answer {
    if !out.to_ascii_lowercase().ends_with(".wav") || std::path::Path::new(out).exists() {
        return Err(format!("expected new WAV: {out}"));
    }
    let duration = seconds(&p, "duration", 0., 1., 600.)?;
    let search = seconds(&p, "search", 1., 0., 10.)?;
    let crossfade = seconds(&p, "crossfade", 0.25, 0.01, 2f64.min(duration / 4.))?;
    let (x, r, source) = read(src, None)?;
    let frames = |t: f64| (t * r as f64).round_ties_even() as usize;
    let sec = |n: usize| n as f64 / r as f64;
    let f = frames(crossfade);
    let n = point(&x, r, frames(duration), frames(search), f)?;
    let similarity = round(ncc(&x, n, f), 4);
    drop(x);
    let stage = Stage::new(out)?;
    let (a, b, joined, tmp) = (
        stage.file("a.wav"),
        stage.file("b.wav"),
        stage.file("joined.wav"),
        stage.file("loop.wav"),
    );
    let cut = |src: &str, out: &str, start: usize, len: usize| {
        tool(
            "cut",
            &[
                src.into(),
                format!("--start={:.9}", sec(start)),
                format!("--duration={:.9}", sec(len)),
                "--accurate".into(),
                format!("--output={out}"),
            ],
        )
    };
    cut(src, &a, n - 2 * f, 3 * f)?;
    cut(src, &b, 0, n)?;
    // Two places of one sound add up like strangers unless they match: straight ramps dip by 3 dB then.
    let curve = if similarity < 0.5 { "qsin" } else { "tri" };
    let codec = tool("probe", std::slice::from_ref(&a))?["audio_streams"][0]["codec"].clone();
    let mut cmd = ffskill::runner::ffmpeg_base();
    cmd.extend(["-i".into(), a, "-i".into(), b, "-filter_complex".into()]);
    cmd.push(format!("[0:a][1:a]acrossfade=ns={f}:c1={curve}:c2={curve}"));
    cmd.extend([
        "-c:a".into(),
        codec.as_str().unwrap_or("pcm_s24le").into(),
        joined.clone(),
    ]);
    let made = ffskill::runner::run_ffmpeg_quiet(cmd);
    if made.code != 0 {
        return Err(format!("the loop was not joined: {}", made.stderr.trim()));
    }
    cut(&joined, &tmp, 2 * f, n)?;
    let (y, rate, mut info) = read(&tmp, Some(0))?;
    if r != rate
        || y.len() != n
        || source["audio_streams"][0]["channels"] != info["audio_streams"][0]["channels"]
    {
        return Err(format!(
            "loop format or length changed: expected {n} frames at {r}, measured {} at {rate}",
            y.len()
        ));
    }
    let w = r.min(n / 2);
    let wrap = |v: &[f64]| seam(&[&v[n - w..], &v[..w]].concat(), r, w, w);
    let mut report = wrap(&y);
    if info["audio_streams"][0]["channels"] == 2 {
        let (right, rate, _) = read(&tmp, Some(1))?;
        if rate != r || right.len() != n {
            return Err("channel length changed".into());
        }
        report = stereo(report, wrap(&right));
    }
    report["sample"] = json!(n);
    report["time"] = json!(round(sec(n), 6));
    if report["passed"] != true {
        return Err(format!("loop wrap failed: {report}"));
    }
    let hash = digest(&tmp)?;
    let original = digest(src)?;
    files::put_new(&tmp, out).map_err(|e| format!("{out}: {e}"))?;
    info["file"] = json!(out);
    Ok(
        json!({"tool":"pcm","output":out,"probe":info,"sha256":hash,"source_sha256":original,"seam":report,"loop":{"length":round(sec(n),6),"frames":n,"requested":duration,"search":search,"crossfade":round(sec(f),6),"similarity":similarity}}),
    )
}
