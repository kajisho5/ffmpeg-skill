//! What join and audio share and no earlier port needed: a path the user may not read
//! (runner.path_denied), an audio output (decision.is_audio_output), a level read with volumedetect
//! (probe.measured_level_dbfs), Python's Fraction of a rate string, exact rational rounding, the
//! atempo chain led by its silence (decision.atempo_chain_with_lead), the stream signature a copy
//! join compares (probe.stream_signature / signatures_match) and the delivery of a file written
//! beside its output (runner.place_output with move=True).

use crate::analysis::run_analysis;
use crate::decision::{audio_codec_of, frac_of_f64};
use crate::runner::{ext_of, readable, require_tool};
use serde_json::{Map, Value};

/// runner.path_denied(path): a path that cannot be looked at or read for lack of permission.
pub fn path_denied(path: &str) -> bool {
    match std::fs::metadata(path) {
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
        Ok(m) => !m.is_dir() && !readable(path),
    }
}

/// decision.is_audio_output(path): an audio-only extension this skill writes.
pub fn is_audio_output(path: &str) -> bool {
    audio_codec_of(&ext_of(path).to_lowercase()).is_some()
}

/// decision.db_to_linear(db)
pub fn db_to_linear(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// The first number `-?[0-9.]+` after `label` and whitespace, followed by `suffix` (re.search).
pub fn search_number(text: &str, label: &str, suffix: &str) -> Option<f64> {
    let mut from = 0;
    while let Some(i) = text[from..].find(label) {
        let start = from + i + label.len();
        let rest = &text[start..];
        let t = rest.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
        let b = t.as_bytes();
        let mut j = usize::from(b.first() == Some(&b'-'));
        let k = j;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        if j > k
            && t[j..].starts_with(suffix)
            && let Ok(v) = t[..j].parse::<f64>()
        {
            return Some(v);
        }
        from = start;
    }
    None
}

/// probe.measured_level_dbfs(path, seconds, audio_stream): (mean, peak) dBFS, None if unmeasured.
pub fn measured_level_dbfs(
    path: &str,
    seconds: Option<f64>,
    audio_stream: Option<i64>,
) -> Option<(f64, f64)> {
    let mut cmd = vec![
        require_tool("ffmpeg"),
        "-hide_banner".into(),
        "-nostdin".into(),
    ];
    if let Some(s) = seconds {
        cmd.extend(["-t".into(), format!("{s:.0}")]);
    }
    cmd.extend(["-i".into(), path.into()]);
    cmd.extend([
        "-map".into(),
        format!("0:a:{}", audio_stream.unwrap_or(0)),
        "-vn".into(),
        "-af".into(),
        "volumedetect".into(),
        "-f".into(),
        "null".into(),
        "-".into(),
    ]);
    let out = run_analysis(cmd, false, false);
    let mean = search_number(&out.stderr, "mean_volume:", " dB")?;
    let peak = search_number(&out.stderr, "max_volume:", " dB")?;
    Some((mean, peak))
}

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// Fraction(text) of a rate string ("30000/1001", "30", "29.97"); None where Python raises.
pub fn fraction_of(text: &str) -> Option<(i128, i128)> {
    let t = text.trim();
    let norm = |n: i128, d: i128| -> Option<(i128, i128)> {
        if d == 0 {
            return None;
        }
        let g = gcd(n, d).max(1);
        let (n, d) = (n / g, d / g);
        Some(if d < 0 { (-n, -d) } else { (n, d) })
    };
    let int = |s: &str| -> Option<i128> {
        let s = s.trim();
        let body = s.strip_prefix(['+', '-']).unwrap_or(s);
        if body.is_empty() || !body.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s.parse::<i128>().ok()
    };
    if let Some((n, d)) = t.split_once('/') {
        if n.ends_with(char::is_whitespace) || d.starts_with(char::is_whitespace) {
            return None;
        }
        return norm(int(n)?, int(d)?);
    }
    if let Some(n) = int(t) {
        return norm(n, 1);
    }
    let lower = t.to_lowercase();
    if lower.contains("inf") || lower.contains("nan") || t.is_empty() {
        return None;
    }
    let f: f64 = t.parse().ok()?;
    // a decimal string is exact in Python: digits over a power of ten
    let (mant, exp) = match lower.split_once('e') {
        Some((m, e)) => (m.to_string(), e.parse::<i32>().ok()?),
        None => (lower.clone(), 0),
    };
    let (ip, fp) = mant.split_once('.').unwrap_or((&mant, ""));
    let neg = ip.starts_with('-');
    let digits = format!("{}{}", ip.trim_start_matches(['+', '-']), fp);
    let scale = fp.len() as i32 - exp;
    if digits.len() > 30 || scale.abs() > 30 {
        let (n, d) = frac_of_f64(f);
        return norm(n, d);
    }
    let mut n: i128 = digits.parse().ok()?;
    if neg {
        n = -n;
    }
    if scale >= 0 {
        norm(n, 10i128.pow(scale as u32))
    } else {
        norm(n * 10i128.pow((-scale) as u32), 1)
    }
}

/// round(Fraction(n, d)): halves to even, exactly.
pub fn round_frac(n: i128, d: i128) -> i128 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    let (q, r) = (n.div_euclid(d), n.rem_euclid(d));
    match (2 * r).cmp(&d) {
        std::cmp::Ordering::Less => q,
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => q + (q & 1),
    }
}

/// decision.atempo_chain_with_lead(stages, sample_rate): the stages led by silence, trimmed after.
pub fn atempo_chain_with_lead(stages: &[String], sample_rate: i64) -> String {
    let lead = crate::decision::atempo_lead(sample_rate);
    let chain = stages
        .iter()
        .map(|v| format!("atempo={v}"))
        .collect::<Vec<_>>()
        .join(",");
    if lead == 0 {
        return chain;
    }
    let (mut total, mut product, mut widest) = (0.0f64, 1.0f64, 1.0f64);
    for v in stages {
        total += lead as f64 * product;
        product *= v.parse::<f64>().unwrap_or(1.0);
        widest = widest.max(product);
    }
    let extra = crate::py::round_int(2.0 * lead as f64 * widest);
    let cut = crate::py::round_int(extra as f64 / product);
    format!(
        "adelay={}S:all=1,{chain},atrim=start_sample={cut},asetpts=PTS-{cut}/SR/TB",
        crate::py::round_int(total) + extra
    )
}

/// probe._SIG_FIELDS: the codec parameters a stream-copy join needs identical.
fn sig_fields(kind: &str) -> &'static [&'static str] {
    match kind {
        "video" => &[
            "codec_name",
            "profile",
            "pix_fmt",
            "width",
            "height",
            "r_frame_rate",
            "time_base",
            "sample_aspect_ratio",
            "color_space",
            "color_range",
            "color_transfer",
            "color_primaries",
        ],
        "audio" => &[
            "codec_name",
            "profile",
            "sample_rate",
            "channels",
            "time_base",
        ],
        _ => &["codec_name"],
    }
}

/// probe.stream_signature(doc): each stream's type, codec parameters, rotation and extradata hash.
pub fn stream_signature(doc: &Value) -> Vec<Map<String, Value>> {
    let mut sig = vec![];
    for s in doc["streams"].as_array().cloned().unwrap_or_default() {
        let kind = s["codec_type"].as_str().unwrap_or("").to_string();
        let mut e = Map::new();
        e.insert("type".into(), s["codec_type"].clone());
        e.insert("extradata_hash".into(), s["extradata_hash"].clone());
        for f in sig_fields(&kind) {
            e.insert((*f).into(), s[*f].clone());
        }
        if kind == "video" {
            let rot = s["side_data_list"]
                .as_array()
                .and_then(|l| l.iter().find(|sd| sd.get("rotation").is_some()))
                .map(|sd| sd["rotation"].clone())
                .unwrap_or(Value::Null);
            e.insert("rotation".into(), rot);
        }
        sig.push(e);
    }
    sig
}

const IN_BAND_CONFIG: [&str; 4] = ["mp3", "mp2", "vp8", "vp9"];
const TS_EXTS: [&str; 3] = [".ts", ".m2ts", ".mts"];

/// probe.signatures_match([a, b], ext)
pub fn signatures_match(a: &[Map<String, Value>], b: &[Map<String, Value>], ext: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for (x, y) in a.iter().zip(b) {
        let strip = |m: &Map<String, Value>| -> Map<String, Value> {
            m.iter()
                .filter(|(k, _)| *k != "extradata_hash")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        if strip(x) != strip(y) {
            return false;
        }
        let truthy = |v: Option<&Value>| crate::decision::truthy(v.unwrap_or(&Value::Null));
        let (ha, hb) = (x.get("extradata_hash"), y.get("extradata_hash"));
        if truthy(ha) || truthy(hb) {
            if ha != hb {
                return false;
            }
        } else {
            let codec = x
                .get("codec_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !(codec.starts_with("pcm_")
                || IN_BAND_CONFIG.contains(&codec.as_str())
                || TS_EXTS.contains(&ext.to_lowercase().as_str()))
            {
                return false;
            }
        }
    }
    true
}

/// format(x, ".{prec}g"): `prec` significant digits, trailing zeros dropped.
pub fn fmt_g(x: f64, prec: usize) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let p = prec.max(1);
    let s = format!("{x:.*e}", p - 1);
    let (m, e) = s.split_once('e').unwrap();
    let exp: i32 = e.parse().unwrap();
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if exp >= -4 && exp < p as i32 {
        let decimals = (p as i32 - 1 - exp).max(0) as usize;
        strip(&format!("{x:.decimals$}"))
    } else {
        format!(
            "{}e{}{:02}",
            strip(m),
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    }
}

/// re.findall(r"LABEL\s*(-?[\d.]+|-inf)", text): each number (or -inf) after `label`.
pub fn find_numbers(text: &str, label: &str, allow_inf: bool) -> Vec<String> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = text[from..].find(label) {
        let start = from + i + label.len();
        let t = text[start..].trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
        let b = t.as_bytes();
        let mut j = usize::from(b.first() == Some(&b'-'));
        let k = j;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        if j > k {
            out.push(t[..j].to_string());
        } else if allow_inf && t.starts_with("-inf") {
            out.push("-inf".into());
        }
        from = start;
    }
    out
}

/// emit.own_end(stream): where one probed stream ends on the file's own timestamps.
pub fn own_end(s: &Value) -> Option<f64> {
    let fin = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    if let Some(d) = fin(&s["duration"])
        && d > 0.0
    {
        return Some(fin(&s["start_time"]).unwrap_or(0.0) + d);
    }
    crate::analysis::own_length(s)?;
    fin(&s["tagged_duration"])
}
