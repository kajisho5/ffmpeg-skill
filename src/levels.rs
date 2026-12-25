//! The picture-level measurements of `_common.probe`: signalstats' luma/saturation summary and
//! its Log guess (analyze_levels: color.py --correct's `measurements`), and the exact share of
//! luma and chroma samples outside a standard's legal range (measure_signal_range: color.py
//! --legalize's read-back, and check --levels), with the code limits of each standard (legal_limits).

use crate::analysis::{PROBED_VIDEO, run_analysis, seek_args};
use crate::decision::escape_filter_path;
use crate::probe::{Role, probe};
use crate::round_to;
use crate::runner::{make_temp_dir, remove_temp_dir, require_tool};
use crate::state::parse_py_float;
use serde_json::{Map, Value, json};

/// LEGAL_RANGE_CHOICES
pub const LEGAL_RANGE_CHOICES: [&str; 2] = ["bt709", "ebu-r103"];

fn reference(standard: &str) -> &'static str {
    if standard == "bt709" {
        "ITU-R BT.709 nominal range: luma 16-235, chroma 16-240 (8-bit; 10-bit 64-940 / 64-960)"
    } else {
        "EBU R 103 tolerance: luma -1 %..103 % (8-bit 14-241), chroma as far as RGB -5 %..105 % reaches (8-bit 5-251)"
    }
}

/// legal_limits(standard, bit_depth): ((y lo, y hi), (c lo, c hi)), inclusive codes.
pub fn legal_limits(standard: &str, bit_depth: i64) -> ((i64, i64), (i64, i64)) {
    let (p_lo, p_hi, half_swing) = if standard == "bt709" {
        (0.0, 100.0, 0.5)
    } else {
        (-1.0, 103.0, 0.55)
    };
    let scale = 1i64 << (bit_depth.max(8) - 8);
    let (black, white) = (16 * scale, 235 * scale);
    let span = (white - black) as f64;
    let y = (
        (black as f64 + span * p_lo / 100.0 - 1e-9).ceil() as i64,
        (white as f64 + span * (p_hi - 100.0) / 100.0 + 1e-9).floor() as i64,
    );
    let (mid, cspan) = ((128 * scale) as f64, (224 * scale) as f64);
    let half = half_swing * cspan;
    let c = (
        0i64.max((mid - half - 1e-9).ceil() as i64),
        (256 * scale - 1).min((mid + half + 1e-9).floor() as i64),
    );
    (y, c)
}

/// analyze_levels(path): signalstats at 2 fps over the first 20 s, normalised to 8 bits.
pub fn analyze_levels(path: &str) -> Value {
    let ffmpeg = require_tool("ffmpeg");
    let cmd: Vec<String> = [
        ffmpeg.as_str(),
        "-hide_banner",
        "-nostdin",
        "-t",
        "20.0",
        "-i",
        path,
        "-map",
        &format!("0:{PROBED_VIDEO}"),
        "-an",
        "-vf",
        "fps=2,signalstats,metadata=print:file=-",
        "-f",
        "null",
        "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = run_analysis(cmd, false, false);
    let mut keys: Vec<String> = vec![];
    let mut vals: std::collections::HashMap<String, Vec<f64>> = Default::default();
    for line in out.stdout.lines() {
        if let Some((_, rest)) = line.split_once("lavfi.signalstats.")
            && line.contains('=')
            && let Some((key, val)) = rest.split_once('=')
            && let Some(f) = parse_py_float(val)
        {
            if !keys.iter().any(|k| k == key) {
                keys.push(key.to_string());
            }
            vals.entry(key.to_string()).or_default().push(f);
        }
    }
    let get = |k: &str| vals.get(k).filter(|v| !v.is_empty());
    if get("YAVG").is_none() {
        return json!({"error": "no frames analysed"});
    }
    let mean = |k: &str| -> f64 {
        let v = get(k).cloned().unwrap_or(vec![0.0]);
        let mut s = 0.0;
        for x in &v {
            s += x;
        }
        s / v.len() as f64
    };
    let fmin = |v: &[f64]| {
        v.iter()
            .copied()
            .fold(f64::NAN, |a, b| if a.is_nan() || b < a { b } else { a })
    };
    let fmax = |v: &[f64]| {
        v.iter()
            .copied()
            .fold(f64::NAN, |a, b| if a.is_nan() || b > a { b } else { a })
    };
    let (mut ymin, mut ymax) = (
        get("YMIN").map(|v| fmin(v)).unwrap_or(0.0),
        get("YMAX").map(|v| fmax(v)).unwrap_or(255.0),
    );
    let (mut yavg, mut sat) = (mean("YAVG"), mean("SATAVG"));
    // the numbers are in the depth of the planes, which is the pixel format's to say: a dark 10-bit
    // picture stays under code 255 as well
    let picture = probe(path, Role::Inspect);
    let depth = component_depth(picture["video"]["pix_fmt"].as_str().unwrap_or(""));
    let scale = 1.0 / f64::from(1 << (depth.clamp(8, 16) - 8));
    ymin *= scale;
    ymax *= scale;
    yavg *= scale;
    sat *= scale;
    let pick = |a: &str, b: &str, d: f64| -> Vec<f64> {
        let mut v: Vec<f64> = get(a)
            .or(get(b))
            .cloned()
            .unwrap_or(vec![d])
            .iter()
            .map(|x| x * scale)
            .collect();
        v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        v
    };
    let lows = pick("YLOW", "YMIN", 0.0);
    let highs = pick("YHIGH", "YMAX", 255.0);
    let p_low = lows[lows.len() / 20];
    let p_high = highs[highs.len() - 1 - highs.len() / 20];
    let looks_log = p_low >= 64.0 && p_high <= 235.0 && sat < 40.0;
    json!({
        "scale": "8-bit equivalent",
        "y_min": round_to(ymin, 1), "y_max": round_to(ymax, 1), "y_avg": round_to(yavg, 1),
        "y_low_p5": round_to(p_low, 1), "y_high_p95": round_to(p_high, 1),
        "saturation_avg": round_to(sat, 1),
        "looks_like_log": looks_log,
        "note": if looks_log {
            "flat, low-contrast, desaturated picture tagged as SDR: probably a Log profile (S-Log/V-Log/C-Log). Apply the camera's conversion LUT with ffmpeg-skill color --lut"
        } else {
            "contrast and saturation look like normal display-referred SDR"
        },
    })
}

type Frame = (f64, Vec<(String, f64)>);

/// _metadata_frames(text, keys): one (pts_time, {key: value}) per `frame:` block.
fn metadata_frames(text: &str, keys: &[&str]) -> Vec<Frame> {
    let mut frames: Vec<Frame> = vec![];
    for line in text.lines() {
        if line.starts_with("frame:") {
            let mut t = f64::NAN;
            if let Some(i) = line.find("pts_time:") {
                let rest = line[i + 9..].trim_start();
                if rest.starts_with("nan") {
                    t = f64::NAN;
                } else {
                    let n = rest
                        .char_indices()
                        .take_while(|(j, c)| {
                            c.is_ascii_digit() || *c == '.' || (*j == 0 && *c == '-')
                        })
                        .count();
                    let num = &rest[..n];
                    if !num.is_empty() && num != "-" {
                        t = parse_py_float(num).unwrap_or(f64::NAN);
                    }
                }
            }
            frames.push((t, vec![]));
        } else if line.contains("lavfi.signalstats.")
            && line.contains('=')
            && !frames.is_empty()
            && let Some((_, rest)) = line.split_once("lavfi.signalstats.")
            && let Some((key, val)) = rest.split_once('=')
        {
            let key = key.trim();
            if !keys.contains(&key) {
                continue;
            }
            if let Some(f) = parse_py_float(val) {
                let last = frames.last_mut().unwrap();
                match last.1.iter_mut().find(|(k, _)| k == key) {
                    Some(e) => e.1 = f,
                    None => last.1.push((key.to_string(), f)),
                }
            }
        }
    }
    frames
}

fn kv(f: &[(String, f64)], k: &str) -> Option<f64> {
    f.iter().find(|(x, _)| x == k).map(|(_, v)| *v)
}

struct Row {
    t: Option<f64>,
    y: f64,
    u: f64,
    v: f64,
    brng: f64,
    min: [Option<f64>; 3],
    max: [Option<f64>; 3],
}

fn summary(frames: &[&Row]) -> Map<String, Value> {
    let k = frames.len() as f64;
    let share = |g: &dyn Fn(&Row) -> f64| {
        let mut s = 0.0;
        for f in frames {
            s += g(f);
        }
        s / k
    };
    let (sy, su, sv, sb) = (
        share(&|f| f.y),
        share(&|f| f.u),
        share(&|f| f.v),
        share(&|f| f.brng),
    );
    let score = |f: &Row| {
        let c = (f.u + f.v) / 2.0;
        if c > f.y { c } else { f.y }
    };
    let mut worst = frames[0];
    for f in &frames[1..] {
        if score(f) > score(worst) {
            worst = f;
        }
    }
    let ext = |which: bool, is_min: bool| -> Value {
        let mut o = Map::new();
        for (i, p) in ["y", "u", "v"].iter().enumerate() {
            let vals: Vec<f64> = frames
                .iter()
                .filter_map(|f| if which { f.min[i] } else { f.max[i] })
                .collect();
            let v = if vals.is_empty() {
                Value::Null
            } else {
                let mut best = vals[0];
                for x in &vals[1..] {
                    if (is_min && *x < best) || (!is_min && *x > best) {
                        best = *x;
                    }
                }
                json!(best as i64)
            };
            o.insert((*p).into(), v);
        }
        Value::Object(o)
    };
    let mut m = Map::new();
    m.insert("frames".into(), json!(frames.len()));
    m.insert(
        "out_of_range_pct".into(),
        json!({"y": round_to(sy, 4), "u": round_to(su, 4), "v": round_to(sv, 4),
               "chroma": round_to((su + sv) / 2.0, 4)}),
    );
    m.insert("brng_pct".into(), json!(round_to(sb, 4)));
    m.insert(
        "worst_frame".into(),
        json!({"time": worst.t.map(|t| round_to(t, 3)), "y_pct": round_to(worst.y, 4),
               "chroma_pct": round_to((worst.u + worst.v) / 2.0, 4)}),
    );
    m.insert("min".into(), ext(true, true));
    m.insert("max".into(), ext(false, false));
    m
}

/// component_depth(pix_fmt): the bits a plane really holds, from ffmpeg's own table: nv12 is 8 bits,
/// whatever its name says.
pub fn component_depth(pix_fmt: &str) -> i64 {
    let cmd = [&require_tool("ffmpeg"), "-hide_banner", "-pix_fmts"];
    let out = run_analysis(cmd.map(String::from).to_vec(), false, false);
    let depth = |line: &str| {
        let columns: Vec<&str> = line.split_whitespace().collect();
        let [_, name, _, _, depths] = columns[..] else {
            return None;
        };
        (name == pix_fmt).then(|| depths.split('-').next()?.parse::<i64>().ok())?
    };
    let known = out.stdout.lines().find_map(depth).filter(|d| *d != 0);
    known.unwrap_or_else(|| crate::probe::bit_depth(pix_fmt))
}

/// measure_signal_range(path, standard, window, bit_depth): the whole clip, and every `window` seconds of
/// it unless that is 0. None when the measurement is not whole.
pub fn measure_signal_range(
    path: &str,
    standard: &str,
    window: f64,
    bit_depth: i64,
) -> Option<Value> {
    let ffmpeg = require_tool("ffmpeg");
    let ((ylo, yhi), (clo, chi)) = legal_limits(standard, bit_depth);
    let top = (1i64 << bit_depth) - 1;
    let out = |lo: i64, hi: i64| format!("{top}*(lt(val\\,{lo})+gt(val\\,{hi}))");
    let mask = format!(
        "lutyuv=y='{}':u='{}':v='{}'",
        out(ylo, yhi),
        out(clo, chi),
        out(clo, chi)
    );
    let tmp = make_temp_dir("ffskill_levels_");
    let stats_file = crate::os::path_join(&tmp, "stats.txt");
    let (pre, head) = seek_args(path, 0.0, None);
    let vf = format!(
        "{head}signalstats=stat=brng,metadata=print:file={},{mask},signalstats,metadata=print:file=-",
        escape_filter_path(&stats_file)
    );
    let mut cmd = vec![ffmpeg, "-hide_banner".into(), "-nostdin".into()];
    cmd.extend(pre);
    cmd.extend(
        [
            "-i",
            path,
            "-map",
            &format!("0:{PROBED_VIDEO}"),
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &vf,
            "-f",
            "null",
            "-",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    let proc = run_analysis(cmd, false, true);
    let own = std::fs::read(&stats_file)
        .map(|b| {
            metadata_frames(
                &String::from_utf8_lossy(&b),
                &["BRNG", "YMIN", "YMAX", "UMIN", "UMAX", "VMIN", "VMAX"],
            )
        })
        .unwrap_or_default();
    remove_temp_dir(&tmp);
    let masks = metadata_frames(&proc.stdout, &["YAVG", "UAVG", "VAVG"]);
    if proc.code != 0 || own.is_empty() || own.len() != masks.len() {
        return None;
    }
    let rows: Vec<Row> = own
        .iter()
        .zip(&masks)
        .map(|((t, s), (_, m))| {
            let pct = |k: &str| kv(m, k).unwrap_or(0.0) / top as f64 * 100.0;
            Row {
                t: if t.is_nan() { None } else { Some(*t) },
                y: pct("YAVG"),
                u: pct("UAVG"),
                v: pct("VAVG"),
                brng: kv(s, "BRNG").unwrap_or(0.0) * 100.0,
                min: [kv(s, "YMIN"), kv(s, "UMIN"), kv(s, "VMIN")],
                max: [kv(s, "YMAX"), kv(s, "UMAX"), kv(s, "VMAX")],
            }
        })
        .collect();
    let refs: Vec<&Row> = rows.iter().collect();
    let mut doc = Map::new();
    doc.insert("standard".into(), json!(standard));
    doc.insert("reference".into(), json!(reference(standard)));
    doc.insert("bit_depth".into(), json!(bit_depth));
    doc.insert("legal".into(), json!({"y": [ylo, yhi], "c": [clo, chi]}));
    let parted = window > 0.0;
    doc.insert(
        "window_seconds".into(),
        if parted { json!(window) } else { json!(0) },
    );
    doc.extend(summary(&refs));
    let mut parts: std::collections::BTreeMap<i64, Vec<&Row>> = Default::default();
    for (i, row) in rows.iter().enumerate().filter(|_| parted) {
        let at = row.t.unwrap_or(i as f64);
        parts
            .entry((at / window).floor() as i64)
            .or_default()
            .push(row);
    }
    let windows = parts.iter().map(|(i, rows)| {
        let mut w = Map::new();
        w.insert("start".into(), json!(round_to(*i as f64 * window, 3)));
        w.insert("end".into(), json!(round_to((i + 1) as f64 * window, 3)));
        w.extend(summary(rows));
        Value::Object(w)
    });
    doc.insert("windows".into(), windows.collect());
    Some(Value::Object(doc))
}
