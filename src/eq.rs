//! _common/eq.py: audio.py's typed parametric EQ. `--eq` bands and an `--eq-file` (bands, or a
//! curve on an octave or third-octave grid whose peaking gains are solved so the cascade meets each
//! centre's gain), checked before ffmpeg runs; the filter chain; the `eq_peak` verification step.

use crate::mixing::find_numbers;
use crate::py::{g, repr};
use crate::runner::{absent_word, require_tool, run_ffmpeg};
use crate::state::refuse;
use serde_json::{Map, Value, json};

const GAIN_RANGE: (f64, f64) = (-24.0, 24.0);
const Q_RANGE: (f64, f64) = (0.1, 20.0);
const MIN_FREQ: f64 = 20.0;
const MAX_FREQ: f64 = 20000.0;
const MAX_BANDS: usize = 31;
const NYQUIST_SHARE: f64 = 0.45;
const TYPES: [&str; 5] = ["peak", "lowshelf", "highshelf", "highpass", "lowpass"];
const FIT_ITERATIONS: usize = 40;
const FIT_STEP: f64 = 0.7;
const NEGLIGIBLE_DB: f64 = 0.005;
const FILE_MAX_BYTES: u64 = 1 << 20;
const FULL_SCALE_DBFS: f64 = -0.01;
/// DEFAULT_Q of a shelf or pass band, as written (not 1/sqrt(2) to the last digit)
#[allow(clippy::approx_constant)]
const SHELF_Q: f64 = 0.7071;
const BAND_HINT: &str = "TYPE:FREQ[:GAIN][:q=Q][:order=1|2], e.g. peak:1000:+3:q=1.0, lowshelf:120:-2, highshelf:8000:+1.5, highpass:40:order=1";
pub const OCTAVE: [f64; 10] = [
    31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const THIRD_OCTAVE: [f64; 30] = [
    25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0,
    630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0,
    10000.0, 12500.0, 16000.0, 20000.0,
];

fn default_q(kind: &str) -> f64 {
    if kind == "peak" { 1.0 } else { SHELF_Q }
}

fn filter_name(kind: &str) -> &'static str {
    match kind {
        "peak" => "equalizer",
        "lowshelf" => "lowshelf",
        "highshelf" => "highshelf",
        "highpass" => "highpass",
        _ => "lowpass",
    }
}

/// A grid centre as a JSON number the way Python holds it (63 an int, 31.5 a float).
fn centre_value(c: f64) -> Value {
    if c.fract() == 0.0 {
        json!(c as i64)
    } else {
        json!(c)
    }
}

/// repr() of a value read from JSON.
pub fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => match n.as_u64() {
                Some(u) => u.to_string(),
                None => crate::py_float(n.as_f64().unwrap_or(0.0)),
            },
        },
        Value::String(s) => repr(s),
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}: {}", repr(k), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// isinstance(v, (int, float)) and not bool and finite
fn isnum(v: &Value) -> bool {
    v.is_number() && v.as_f64().is_some_and(f64::is_finite)
}

/// Python's `v == n` for a JSON value (True == 1).
fn eq_num(v: &Value, n: f64) -> bool {
    match v {
        Value::Bool(b) => f64::from(u8::from(*b)) == n,
        Value::Number(x) => x.as_f64() == Some(n),
        _ => false,
    }
}

fn num(v: &Value) -> f64 {
    match v {
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => v.as_f64().unwrap_or(0.0),
    }
}

/// format(v, "g") of a JSON number (an int stays an int).
fn vg(v: &Value) -> String {
    match v.as_i64() {
        Some(i) if v.is_i64() || v.is_u64() => i.to_string(),
        _ => g(num(v)),
    }
}

fn band_invalid(label: &str, msg: String) -> ! {
    refuse(
        "input",
        "eq_band_invalid",
        msg,
        Some(BAND_HINT.into()),
        json!({"band": label}),
    )
}

/// make_band(label, kind, freq, gain, q, order, rate)
pub fn make_band(
    label: &str,
    kind: &Value,
    freq: &Value,
    gain: &Value,
    q: &Value,
    order: &Value,
    rate: f64,
) -> Map<String, Value> {
    let k = kind.as_str().unwrap_or("");
    let passes = k == "highpass" || k == "lowpass";
    let known = kind.is_string() && TYPES.contains(&k);
    if !known
        || gain.is_null() != passes
        || (!order.is_null() && !passes)
        || (eq_num(order, 1.0) && !q.is_null())
    {
        band_invalid(
            label,
            format!(
                "{label}: {}",
                if !known {
                    format!("type {} is none of {}", py_repr(kind), TYPES.join(", "))
                } else {
                    "a pass band takes no gain, a peak or shelf band needs one, only a pass band has an order, and order 1 has no q".into()
                }
            ),
        );
    }
    let order_ok = order.is_null() || eq_num(order, 1.0) || eq_num(order, 2.0);
    if !isnum(freq) || ![gain, q].iter().all(|v| v.is_null() || isnum(v)) || !order_ok {
        band_invalid(
            label,
            format!("{label}: frequency, gain and q are finite numbers and order is 1 or 2"),
        );
    }
    let order_n: Option<i64> = if passes {
        Some(if order.is_null() {
            2
        } else {
            num(order) as i64
        })
    } else {
        None
    };
    let q_value = if q.is_null() {
        json!(default_q(k))
    } else {
        q.clone()
    };
    let top = MAX_FREQ.min(NYQUIST_SHARE * rate);
    for (key, v, (lo, hi)) in [
        ("freq_hz", freq, (MIN_FREQ, top)),
        ("gain_db", gain, GAIN_RANGE),
        ("q", &q_value, Q_RANGE),
    ] {
        if !v.is_null() && !(lo <= num(v) && num(v) <= hi) && !(key == "q" && order_n == Some(1)) {
            refuse(
                "input",
                "eq_out_of_range",
                format!(
                    "{label}: {key} {} is outside {}..{}{}",
                    vg(v),
                    g(lo),
                    g(hi),
                    if key == "freq_hz" {
                        format!(" (0.45 x the {} Hz sample rate, or 20 kHz)", g(rate))
                    } else {
                        String::new()
                    }
                ),
                None,
                json!({"band": label, "field": key, "value": v, "minimum": lo, "maximum": hi}),
            );
        }
    }
    let mut b = Map::new();
    b.insert("type".into(), json!(k));
    b.insert("freq_hz".into(), json!(num(freq)));
    b.insert(
        "gain_db".into(),
        if passes {
            Value::Null
        } else {
            json!(num(gain))
        },
    );
    b.insert(
        "q".into(),
        if order_n == Some(1) {
            Value::Null
        } else {
            json!(num(&q_value))
        },
    );
    if let Some(o) = order_n {
        b.insert("order".into(), json!(o));
    }
    b
}

/// parse_band(spec, rate): TYPE:FREQ[:GAIN][:q=Q][:order=N]
fn parse_band(spec: &str, rate: f64) -> Map<String, Value> {
    let ws = |c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c);
    let low = spec.trim_matches(ws).to_lowercase();
    let mut parts = low.split(':');
    let kind = parts.next().unwrap_or("").to_string();
    let rest: Vec<&str> = parts.collect();
    let fields: Vec<&str> = rest.iter().copied().filter(|r| !r.contains('=')).collect();
    let mut opts: Vec<(String, String)> = vec![];
    for r in rest.iter().filter(|r| r.contains('=')) {
        let (k, v) = r.split_once('=').unwrap();
        match opts.iter_mut().find(|(x, _)| x == k) {
            Some(e) => e.1 = v.to_string(),
            None => opts.push((k.to_string(), v.to_string())),
        }
    }
    let bad = || -> ! {
        band_invalid(
            spec,
            format!(
                "--eq {}: expected {}",
                repr(spec),
                BAND_HINT.split(',').next().unwrap()
            ),
        )
    };
    let numbers: Vec<f64> = fields
        .iter()
        .map(|x| crate::state::parse_py_float(x).unwrap_or_else(|| bad()))
        .collect();
    let fval = |x: f64| -> Value {
        serde_json::Number::from_f64(x).map_or(json!(x.to_string()), Value::Number)
    };
    let mut q = Value::Null;
    let mut order = Value::Null;
    for (k, v) in &opts {
        let f = crate::state::parse_py_float(v).unwrap_or_else(|| bad());
        match k.as_str() {
            "q" => q = fval(f),
            "order" => order = fval(f),
            _ => bad(),
        }
    }
    let want = if kind == "highpass" || kind == "lowpass" {
        1
    } else {
        2
    };
    if numbers.len() != want {
        bad();
    }
    make_band(
        &format!("--eq {spec}"),
        &json!(kind),
        &fval(numbers[0]),
        &numbers.get(1).map_or(Value::Null, |x| fval(*x)),
        &q,
        &order,
        rate,
    )
}

/// One complex number, with CPython's arithmetic.
#[derive(Clone, Copy)]
struct C(f64, f64);

impl C {
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn div(self, b: C) -> C {
        let (ar, ai) = (b.0.abs(), b.1.abs());
        if ar >= ai {
            let ratio = b.1 / b.0;
            let denom = b.0 + b.1 * ratio;
            C(
                (self.0 + self.1 * ratio) / denom,
                (self.1 - self.0 * ratio) / denom,
            )
        } else {
            let ratio = b.0 / b.1;
            let denom = b.0 * ratio + b.1;
            C(
                (self.0 * ratio + self.1) / denom,
                (self.1 * ratio - self.0) / denom,
            )
        }
    }
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
}

fn real(x: f64) -> C {
    C(x, 0.0)
}

/// peak_response_db(f, centre, gain, q, rate)
fn peak_response_db(f: f64, centre: f64, gain: f64, q: f64, rate: f64) -> f64 {
    let pi = std::f64::consts::PI;
    let w0 = 2.0 * pi * centre / rate;
    let amp = 10f64.powf(gain / 40.0);
    let alpha = w0.sin() / (2.0 * q);
    // cmath.exp(-2j * pi * f / rate)
    let z = C(-0.0 * pi * f / rate, -2.0 * pi * f / rate);
    let ex = z.0.exp();
    let e = C(ex * z.1.cos(), ex * z.1.sin());
    let k = real(2.0 * w0.cos());
    let top = real(1.0 + alpha * amp)
        .sub(k.mul(e))
        .add(real(1.0 - alpha * amp).mul(e).mul(e));
    let bottom = real(1.0 + alpha / amp)
        .sub(k.mul(e))
        .add(real(1.0 - alpha / amp).mul(e).mul(e));
    20.0 * top.div(bottom).abs().log10()
}

/// fit_gains(centres, targets, q, rate, half_width)
fn fit_gains(centres: &[f64], targets: &[f64], q: f64, rate: f64, half: f64) -> (Vec<f64>, f64) {
    let mut gains = targets.to_vec();
    let spots: Vec<f64> = [-0.8, -0.4, 0.0, 0.4, 0.8]
        .iter()
        .map(|k| 2f64.powf(half * k))
        .collect();
    let error = |i: usize, gains: &[f64]| -> f64 {
        let mut power = 0.0;
        for s in &spots {
            let mut sum = 0.0;
            for (c, gg) in centres.iter().zip(gains) {
                sum += peak_response_db(centres[i] * s, *c, *gg, q, rate);
            }
            power += 10f64.powf(sum / 10.0);
        }
        targets[i] - 10.0 * (power / spots.len() as f64).log10()
    };
    for _ in 0..FIT_ITERATIONS {
        for i in 0..centres.len() {
            let e = error(i, &gains);
            gains[i] += FIT_STEP * e;
        }
    }
    let worst = (0..centres.len())
        .map(|i| error(i, &gains).abs())
        .fold(f64::NEG_INFINITY, f64::max);
    (gains, worst)
}

type Asked = Vec<(String, Value)>;

fn file_invalid(msg: String, path: &str) -> ! {
    refuse("input", "eq_file_invalid", msg, None, json!({"path": path}))
}

/// curve_bands(doc, label, rate)
fn curve_bands(doc: &Value, label: &str, rate: f64) -> (Vec<Map<String, Value>>, Value, Asked) {
    let grid = doc.get("grid").cloned().unwrap_or(Value::Null);
    let gains = doc.get("gains_db").cloned().unwrap_or(Value::Null);
    let gname = grid.as_str().unwrap_or("");
    let ok = (gname == "octave" || gname == "third_octave")
        && gains.as_object().is_some_and(|o| !o.is_empty());
    if !ok {
        refuse(
            "input",
            "eq_file_invalid",
            format!(
                "{label}: `grid` is octave or third_octave and `gains_db` maps centre Hz to dB"
            ),
            None,
            json!({"band": label}),
        );
    }
    let (nominal, per_octave): (&[f64], f64) = if gname == "octave" {
        (&OCTAVE, 1.0)
    } else {
        (&THIRD_OCTAVE, 3.0)
    };
    let mut asked: Vec<(f64, Value)> = vec![];
    for (key, gain) in gains.as_object().unwrap() {
        let parsed = crate::state::parse_py_float(key);
        let hit = parsed.and_then(|k| nominal.iter().copied().find(|c| (c - k).abs() < 1e-6));
        let Some(centre) = hit else {
            refuse(
                "input",
                "eq_grid_centre",
                format!(
                    "{label}: {} is no centre of the {gname} grid ({})",
                    repr(key),
                    nominal.iter().map(|c| g(*c)).collect::<Vec<_>>().join(", ")
                ),
                None,
                json!({"centre": key, "grid": gname}),
            );
        };
        match asked.iter_mut().find(|(c, _)| *c == centre) {
            Some(e) => e.1 = gain.clone(),
            None => asked.push((centre, gain.clone())),
        }
    }
    let get = |c: f64| asked.iter().find(|(x, _)| *x == c).map(|(_, v)| v.clone());
    let centres: Vec<f64> = nominal
        .iter()
        .copied()
        .filter(|c| {
            *c <= NYQUIST_SHARE * rate || get(*c).is_some_and(|v| crate::decision::truthy(&v))
        })
        .collect();
    let asked_full: Vec<(f64, Value)> = centres
        .iter()
        .map(|c| (*c, get(*c).unwrap_or(json!(0.0))))
        .collect();
    for (c, v) in &asked_full {
        make_band(
            &format!("{label} centre {}", g(*c)),
            &json!("peak"),
            &centre_value(*c),
            v,
            &Value::Null,
            &Value::Null,
            rate,
        );
    }
    let q = if gname == "octave" { 0.8 } else { 2.0 };
    let targets: Vec<f64> = asked_full.iter().map(|(_, v)| num(v)).collect();
    let (fitted, worst) = fit_gains(&centres, &targets, q, rate, 0.5 / per_octave);
    let mut bands = vec![];
    for ((c, v), gg) in asked_full.iter().zip(&fitted) {
        if gg.abs() < NEGLIGIBLE_DB {
            continue;
        }
        let mut b = make_band(
            &format!("{label} centre {} (fitted)", g(*c)),
            &json!("peak"),
            &centre_value(*c),
            &json!(gg),
            &json!(q),
            &Value::Null,
            rate,
        );
        b.insert("target_db".into(), v.clone());
        bands.push(b);
    }
    let info = json!({"grid": gname, "q": q, "max_fit_error_db": crate::round_to(worst, 3)});
    let asked_rows = asked_full
        .iter()
        .map(|(c, v)| (format!("{label} centre {}", g(*c)), v.clone()))
        .collect();
    (bands, info, asked_rows)
}

/// load_file(path, rate)
fn load_file(path: &str, rate: f64) -> (Vec<Map<String, Value>>, Option<Value>, Asked) {
    let label = format!("--eq-file {path}");
    let p = std::path::Path::new(path);
    if !p.is_file() || p.metadata().map(|m| m.len()).unwrap_or(0) > FILE_MAX_BYTES {
        file_invalid(
            format!(
                "{label}: {}",
                if p.is_file() {
                    "larger than 1 MB, which is more than a curve needs".to_string()
                } else if p.exists() {
                    "not a regular file".to_string()
                } else {
                    absent_word(path).to_string()
                }
            ),
            path,
        );
    }
    let doc = crate::pyjson::read_json(path)
        .unwrap_or_else(|e| file_invalid(format!("{label}: cannot be read as JSON: {e}"), path));
    let rows = if doc.is_object() {
        doc.get("bands").cloned().unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let curve = doc.is_object() && doc.get("grid").is_some();
    if curve && rows.is_null() {
        let (b, i, a) = curve_bands(&doc, &label, rate);
        return (b, Some(i), a);
    }
    let rows_ok = rows
        .as_array()
        .is_some_and(|r| !r.is_empty() && r.iter().all(Value::is_object));
    if curve || !rows_ok {
        file_invalid(
            format!(
                "{label}: expected {{\"grid\": ..., \"gains_db\": {{...}}}} or {{\"bands\": [{{type, freq_hz, gain_db, q}}, ...]}}"
            ),
            path,
        );
    }
    let field = |r: &Value, k: &str| r.get(k).cloned().unwrap_or(Value::Null);
    let bands = rows
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, r)| {
            make_band(
                &format!("{label} band {i}"),
                &field(r, "type"),
                &field(r, "freq_hz"),
                &field(r, "gain_db"),
                &field(r, "q"),
                &field(r, "order"),
                rate,
            )
        })
        .collect();
    (bands, None, vec![])
}

/// build(specs, path, max_gain, rate): (bands as applied, curve info or None).
pub fn build(
    specs: &[String],
    path: Option<&str>,
    max_gain: Option<f64>,
    rate: f64,
) -> (Vec<Map<String, Value>>, Option<Value>) {
    let (bands, curve, asked) = if !specs.is_empty() {
        (
            specs.iter().map(|s| parse_band(s, rate)).collect(),
            None,
            vec![],
        )
    } else {
        load_file(path.unwrap_or(""), rate)
    };
    if bands.len() > MAX_BANDS {
        refuse(
            "input",
            "eq_out_of_range",
            format!("{} bands: at most {MAX_BANDS}", bands.len()),
            None,
            json!({"band": "--eq", "field": "bands", "value": bands.len(), "minimum": 1, "maximum": MAX_BANDS}),
        );
    }
    let mut rows: Asked = asked;
    for b in &bands {
        rows.push((
            format!(
                "{} {} Hz{}",
                b["type"].as_str().unwrap_or(""),
                g(num(&b["freq_hz"])),
                if curve.is_some() { " (fitted)" } else { "" }
            ),
            b["gain_db"].clone(),
        ));
    }
    if let Some(mg) = max_gain {
        for (label, gain) in rows {
            if !gain.is_null() && num(&gain).abs() > mg + 1e-9 {
                let gtext = vg(&gain);
                refuse(
                    "input",
                    "eq_over_max_gain",
                    format!(
                        "{label}: {}{gtext} dB is beyond --eq-max-gain {}",
                        if gtext.starts_with('-') { "" } else { "+" },
                        g(mg)
                    ),
                    Some("lower the gain or raise --eq-max-gain; nothing is clamped".into()),
                    json!({"band": label, "gain_db": gain, "max_gain_db": mg}),
                );
            }
        }
    }
    (bands, curve)
}

/// ffmpeg_filter(b)
fn ffmpeg_filter(b: &Map<String, Value>) -> String {
    let mut opts = vec![format!("f={}", g(num(&b["freq_hz"])))];
    if !b["q"].is_null() {
        opts.push(format!("t=q:w={}", g(num(&b["q"]))));
    }
    if !b["gain_db"].is_null() {
        opts.push(format!("g={}", g(num(&b["gain_db"]))));
    }
    if let Some(o) = b.get("order") {
        opts.push(format!("p={o}"));
    }
    format!(
        "{}={}",
        filter_name(b["type"].as_str().unwrap_or("")),
        opts.join(":")
    )
}

/// chain(bands): the stage for the graph; "" for no bands.
pub fn chain(bands: &[Map<String, Value>]) -> String {
    if bands.is_empty() {
        return String::new();
    }
    format!(
        "aformat=sample_fmts=dblp,{}",
        bands
            .iter()
            .map(ffmpeg_filter)
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// boosts(bands): a band that can raise the level.
pub fn boosts(bands: &[Map<String, Value>]) -> bool {
    bands.iter().any(|b| {
        let gain = b["gain_db"].as_f64();
        gain.unwrap_or(0.0) > 0.0
            || (gain.is_none() && b["q"].as_f64().unwrap_or(0.0) > SHELF_Q + 1e-3)
    })
}

/// peak_step(path): the written audio's sample peak against full scale.
pub fn peak_step(path: &str) -> Value {
    let cmd: Vec<String> = [
        require_tool("ffmpeg").as_str(),
        "-hide_banner",
        "-nostats",
        "-i",
        path,
        "-map",
        "0:a:0",
        "-af",
        "astats=measure_perchannel=none:measure_overall=Peak_level",
        "-f",
        "null",
        "-",
    ]
    .map(String::from)
    .to_vec();
    let out = run_ffmpeg(cmd, false);
    let found = find_numbers(&out.stderr, "Peak level dB:", true);
    let mut step =
        json!({"step": "eq_peak", "expected": format!("below {} dBFS", g(FULL_SCALE_DBFS))});
    let Some(last) = found.last().filter(|_| out.code == 0) else {
        step["measured"] = Value::Null;
        step["ok"] = json!(false);
        step["reason"] = json!("not_measured");
        return step;
    };
    if last == "-inf" {
        step["measured"] = Value::Null;
        step["ok"] = json!(true);
        step["reason"] = json!("silent");
        return step;
    }
    let peak: f64 = last.parse().unwrap_or(0.0);
    step["measured"] = json!(peak);
    step["ok"] = json!(peak < FULL_SCALE_DBFS);
    if peak >= FULL_SCALE_DBFS {
        step["reason"] = json!("clipped");
    }
    step
}
