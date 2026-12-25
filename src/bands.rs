//! How loud the sound is in each band of frequencies, and how wide in stereo (loudness --measure-only
//! --bands/--stereo-width). One decode: the sound is cut into blocks, every block goes through one
//! 8th-order Butterworth band-pass a band, whose numbers are worked out here, ffmpeg reads each block's
//! level, and the average is taken over the blocks a gate keeps.

use crate::analysis::run_analysis;
use crate::beats::sum;
use crate::mixing::fmt_g;
use crate::py::g;
use crate::round_to;
use crate::runner::require_tool;
use crate::state::{DieOpts, die, die_with};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::f64::consts::PI;

/// ISO 266 nominal centres; the exact centre and edges are base 2 around 1 kHz (IEC 61260).
const OCTAVES: [f64; 10] = [
    31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const THIRDS: [f64; 30] = [
    25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0,
    630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0,
    10000.0, 12500.0, 16000.0, 20000.0,
];
const ABSOLUTE_GATE_DBFS: f64 = -70.0;
const RELATIVE_GATE_DB: f64 = -20.0;
const MIN_BLOCK_S: f64 = 0.05;
/// The blocks grow with the window, so what ffmpeg prints stays bounded.
const MAX_BLOCKS: f64 = 6000.0;
const RATIO_FLOOR_DB: f64 = 120.0;
const ORDER: usize = 4;

/// A complex number, as much of it as a filter needs, worked out the way C does.
#[derive(Clone, Copy)]
struct C(f64, f64);

impl C {
    fn turn(angle: f64) -> C {
        C(angle.cos(), angle.sin())
    }
    fn size(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn sqrt(self) -> C {
        let (x, y) = (self.0.abs() / 8.0, self.1.abs());
        let s = 2.0 * (x + x.hypot(y / 8.0)).sqrt();
        let d = y / (2.0 * s);
        match self.0 >= 0.0 {
            true => C(s, d.copysign(self.1)),
            false => C(d, s.copysign(self.1)),
        }
    }
}
impl std::ops::Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
}
impl std::ops::Div for C {
    type Output = C;
    fn div(self, o: C) -> C {
        if o.0.abs() >= o.1.abs() {
            let ratio = o.1 / o.0;
            let by = o.0 + o.1 * ratio;
            C(
                (self.0 + self.1 * ratio) / by,
                (self.1 - self.0 * ratio) / by,
            )
        } else {
            let ratio = o.0 / o.1;
            let by = o.0 * ratio + o.1;
            C(
                (self.0 * ratio + self.1) / by,
                (self.1 * ratio - self.0) / by,
            )
        }
    }
}

/// bandpass_biquads(): the sections (b0, b1, b2, a0, a1, a2) of a Butterworth band-pass, -3 dB at both
/// edges and 0 dB at their geometric mean.
fn biquads(low: f64, high: f64, rate: f64) -> Vec<[f64; 6]> {
    let k = 2.0 * rate;
    let [wl, wh] = [low, high].map(|f| k * (PI * f / rate).tan());
    let (w0, wide) = ((wl * wh).sqrt(), wh - wl);
    let e = C::turn(-2.0 * (w0 / k).atan());
    let mut out = vec![];
    for i in 0..ORDER / 2 {
        let p = C::turn(PI * (2 * i + ORDER + 1) as f64 / (2 * ORDER) as f64);
        let p = C(p.0 * wide, p.1 * wide);
        let square = p * p;
        let d = C(square.0 - 4.0 * (w0 * w0), square.1).sqrt();
        for q in [
            C((p.0 + d.0) / 2.0, (p.1 + d.1) / 2.0),
            C((p.0 - d.0) / 2.0, (p.1 - d.1) / 2.0),
        ] {
            let z = C(k + q.0, q.1) / C(k - q.0, -q.1);
            let (a1, a2) = (-2.0 * z.0, z.size() * z.size());
            let ee = C(a2 * e.0, a2 * e.1) * e;
            let below = e * e;
            // unity at the centre
            let gain = C(1.0 + a1 * e.0 + ee.0, a1 * e.1 + ee.1).size()
                / C(1.0 - below.0, -below.1).size();
            out.push([gain, 0.0, -gain, 1.0, a1, a2]);
        }
    }
    out
}

struct Band {
    centre: f64,
    low: f64,
    high: f64,
}

/// grid_bands(): the bands whose upper edge the sample rate can hold, and the centres of the others.
fn bands_of(grid: &str, rate: f64) -> (Vec<Band>, Vec<f64>) {
    let (nominal, each, first): (&[f64], f64, f64) = match grid {
        "octave" => (&OCTAVES, 1.0, 5.0),
        _ => (&THIRDS, 3.0, 16.0),
    };
    let half = 2f64.powf(1.0 / (2.0 * each));
    let (mut bands, mut left) = (vec![], vec![]);
    for (i, &c) in nominal.iter().enumerate() {
        let centre = 1000.0 * 2f64.powf((i as f64 - first) / each);
        if centre * half < rate / 2.0 {
            bands.push(Band {
                centre: c,
                low: centre / half,
                high: centre * half,
            });
        } else {
            left.push(c);
        }
    }
    (bands, left)
}

fn db(power: f64) -> f64 {
    if power > 0.0 {
        10.0 * power.log10()
    } else {
        f64::NEG_INFINITY
    }
}

type Block = HashMap<String, String>;

fn power(block: &Block, key: &str) -> f64 {
    let level = block.get(key).and_then(|v| v.parse::<f64>().ok());
    match level.unwrap_or(f64::NAN) {
        f64::NEG_INFINITY => 0.0,
        v => 10f64.powf(v / 10.0),
    }
}

/// Branch 0 is the whole sound (what the gate looks at, and each channel), then the middle and the side,
/// then the bands.
fn graph(bands: &[Band], rate: f64, n: usize, window: &str, each: bool, stereo: bool) -> String {
    let mut branches: Vec<(String, &str)> = vec![(String::new(), "RMS_level")];
    if stereo {
        branches.push(("pan=mono|c0=0.5*c0+0.5*c1,".into(), "none"));
        branches.push(("pan=mono|c0=0.5*c0-0.5*c1,".into(), "none"));
    }
    for b in bands {
        let section = |s: &[f64; 6]| {
            let [b0, b1, b2, a0, a1, a2] = s.map(|v| fmt_g(v, 17));
            format!("biquad=b0={b0}:b1={b1}:b2={b2}:a0={a0}:a1={a1}:a2={a2}")
        };
        let chain: Vec<String> = biquads(b.low, b.high, rate).iter().map(section).collect();
        branches.push((
            chain.join(",") + ",",
            if each { "RMS_level" } else { "none" },
        ));
    }
    let count = branches.len();
    let ends: String = (0..count).map(|i| format!("[s{i}]")).collect();
    let mut parts = vec![format!(
        "[0:a:0]{window}aformat=sample_fmts=dblp,asetnsamples=n={n}:p=0,asplit={count}{ends}"
    )];
    for (i, (chain, channels)) in branches.iter().enumerate() {
        // branch 0 also counts its samples: ffmpeg gives out a short last block
        let (more, end) = match i {
            0 => ("+Number_of_samples", "aformat=sample_fmts=s16[o]"),
            _ => ("", "anullsink"),
        };
        parts.push(format!(
            "[s{i}]{chain}astats=metadata=1:reset=1:measure_perchannel={channels}:measure_overall=RMS_level{more},ametadata=mode=add:key=lavfi.b:value={i},ametadata=mode=print:file=-:direct=1,{end}"
        ));
    }
    parts.join(";")
}

const OVERALL: &str = "lavfi.astats.Overall.RMS_level";
const METHOD: &str = "ffmpeg astats on the blocks of one decode: an 8th-order Butterworth band-pass per band (-3 dB at the band's edges, unity at its centre), mean power of the blocks the gate keeps";

/// What to measure.
pub struct Ask<'a> {
    pub grid: Option<&'a str>,
    pub stereo: bool,
    pub per_channel: bool,
    pub start: f64,
    pub end: Option<f64>,
}

/// measure(): `bands` and `stereo_width`, as many as were asked for. A level that could not be measured is
/// null with the reason in `notes`, never a number.
pub fn measure(path: &str, ask: &Ask, meta: &Value) -> Vec<(String, Value)> {
    let audio = &meta["audio"];
    let rate = audio["sample_rate"].as_f64().unwrap_or(0.0);
    let channels = audio["channels"].as_i64().unwrap_or(0);
    if rate <= 0.0 {
        die(format!(
            "{path}: the sample rate could not be read, so no band can be placed"
        ));
    }
    let (bands, left) = ask.grid.map_or((vec![], vec![]), |g| bands_of(g, rate));
    let mut notes: Vec<String> = left
        .iter()
        .map(|c| {
            format!(
                "{} Hz band left out: its upper edge is not below Nyquist ({} Hz)",
                g(*c),
                g(rate / 2.0)
            )
        })
        .collect();
    let some = |v: &Value| v.as_f64().filter(|d| *d != 0.0);
    let duration = some(&audio["duration"]).or(some(&meta["duration"]));
    let duration = duration.unwrap_or(0.0);
    let start = ask.start;
    // the blocks are sized from the sound, not from a request that reaches past it
    let stop = match ask.end {
        Some(e) if duration > 0.0 => e.min(duration),
        Some(e) => e,
        None => duration,
    };
    let length = stop - start;
    let block = MIN_BLOCK_S.max(length / MAX_BLOCKS);
    let n = ((block * rate).round_ties_even() as usize).max(1);
    // whole blocks only: a short last one stalls the graph on FFmpeg 7.1
    let whole = (length * rate).round_ties_even().max(0.0) as usize / n;
    let mut window = format!("asetpts=PTS-STARTPTS,atrim=start={start:.6}");
    if let Some(e) = ask.end {
        window.push_str(&format!(":end={e:.6}"));
    }
    window.push(',');
    let two = ask.stereo && channels == 2;
    let mut rows: HashMap<usize, Vec<Block>> = HashMap::new();
    if whole > 0 {
        window.push_str(&format!("atrim=end_sample={},", whole * n));
        let graph = graph(&bands, rate, n, &window, ask.per_channel, two);
        let cmd = [
            &require_tool("ffmpeg"),
            "-hide_banner",
            "-nostdin",
            "-i",
            path,
            "-filter_complex",
            &graph,
            "-map",
            "[o]",
            "-f",
            "null",
            "-",
        ];
        let out = run_analysis(cmd.map(String::from).to_vec(), false, true);
        if out.code != 0 {
            let said = out.stderr.trim();
            let from = said.char_indices().rev().nth(1499).map_or(0, |c| c.0);
            die_with(
                "ffmpeg",
                format!("band measurement failed:\n{}", &said[from..]),
                DieOpts::default(),
            );
        }
        for chunk in out.stdout.split("frame:").skip(1) {
            let pairs = chunk.lines().skip(1).filter_map(|l| l.split_once('='));
            let block: Block = pairs.map(|(k, v)| (k.into(), v.into())).collect();
            let branch = block.get("lavfi.b").and_then(|b| b.parse().ok());
            rows.entry(branch.unwrap_or(0)).or_default().push(block);
        }
    }
    let first = if two { 3 } else { 1 };
    let none = vec![];
    let sound = rows.get(&0).unwrap_or(&none);
    if !rows.is_empty()
        && (rows.values().any(|r| r.len() != sound.len()) || rows.len() != first + bands.len())
    {
        die_with(
            "ffmpeg",
            "band measurement returned blocks that do not line up",
            DieOpts::default(),
        );
    }
    // the gate: first an absolute one, then one relative to the mean of what passed it
    let samples = |b: &Block| {
        let n = b.get("lavfi.astats.Overall.Number_of_samples");
        n.and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0)
    };
    let full: Vec<usize> = (0..sound.len())
        .filter(|i| samples(&sound[*i]) == n as f64)
        .collect();
    let powers: Vec<f64> = full.iter().map(|i| power(&sound[*i], OVERALL)).collect();
    let loud: Vec<f64> = powers
        .iter()
        .copied()
        .filter(|p| db(*p) > ABSOLUTE_GATE_DBFS)
        .collect();
    let mut threshold = ABSOLUTE_GATE_DBFS;
    if !loud.is_empty() {
        let mean = sum(loud.iter().copied()) / loud.len() as f64;
        threshold = threshold.max(db(mean) + RELATIVE_GATE_DB);
    }
    let kept: Vec<usize> = full
        .iter()
        .zip(&powers)
        .filter(|(_, p)| db(**p) > threshold)
        .map(|(i, _)| *i)
        .collect();
    let gate = json!({"kind": "relative", "absolute_dbfs": ABSOLUTE_GATE_DBFS, "relative_db": RELATIVE_GATE_DB,
        "threshold_dbfs": round_to(threshold, 2), "block_seconds": round_to(n as f64 / rate, 4),
        "blocks_used": kept.len(), "blocks_total": full.len()});
    let why = match (kept.is_empty(), full.is_empty()) {
        (false, _) => None,
        _ if length <= 0.0 => Some("the window starts at or after the end of the sound"),
        (_, true) => Some("the window is shorter than one block"),
        _ => Some("every block is below the gate (silent)"),
    };
    if let Some(w) = why {
        notes.push(format!("not measured: {w}"));
    }
    let end = round_to(start + (full.len() * n) as f64 / rate, 4);
    let window = json!({"start": start, "end": end});
    let mean = |branch: usize, key: &str| {
        sum(kept.iter().map(|i| power(&rows[&branch][*i], key))) / kept.len() as f64
    };
    let level = |branch: usize, key: &str| match why {
        Some(_) => Value::Null,
        None => json!(round_to(db(mean(branch, key)), 2)),
    };
    let mut out = vec![];
    if let Some(grid) = ask.grid {
        let levels: Vec<Value> = bands
            .iter()
            .enumerate()
            .map(|(j, b)| {
                json!({"centre_hz": b.centre, "low_hz": round_to(b.low, 2), "high_hz": round_to(b.high, 2),
                       "level_db": level(first + j, OVERALL)})
            })
            .collect();
        let each = |channel: i64| {
            let key = format!("lavfi.astats.{channel}.RMS_level");
            let of = (0..bands.len()).map(|j| level(first + j, &key));
            json!({"channel": channel, "levels": of.collect::<Vec<_>>()})
        };
        let per: Option<Vec<Value>> = ask.per_channel.then(|| (1..=channels).map(each).collect());
        out.push((
            "bands".into(),
            json!({"grid": grid, "weighting": "none", "unit": "dBFS (RMS of the band; a full-scale sine is -3.01)",
                "window": window, "gate": gate, "levels": levels, "per_channel": per, "method": METHOD,
                "decode_passes": 1, "notes": notes}),
        ));
    }
    if ask.stereo {
        let mut wide = Map::new();
        for (k, v) in [
            ("correlation", Value::Null),
            ("side_to_mid_db", Value::Null),
            ("gate_threshold_dbfs", gate["threshold_dbfs"].clone()),
            ("window", window),
            ("method", json!(METHOD)),
            ("decode_passes", json!(1)),
        ] {
            wide.insert(k.into(), v);
        }
        let mut note = None;
        if channels != 2 {
            note = Some(format!(
                "stereo width needs two channels; this sound has {channels}"
            ));
        } else if let Some(w) = why {
            note = Some(format!("not measured: {w}"));
        } else {
            let left = mean(0, "lavfi.astats.1.RMS_level");
            let right = mean(0, "lavfi.astats.2.RMS_level");
            let (mid, side) = (mean(1, OVERALL), mean(2, OVERALL));
            if left > 0.0 && right > 0.0 {
                let alike = (mid - side) / (left * right).sqrt();
                wide["correlation"] = json!(round_to(alike, 3));
            } else {
                note = Some(
                    "a channel is silent over the window, so the correlation is undefined".into(),
                );
            }
            if mid + side > 0.0 {
                // a ratio of 0 or infinity is held at the floor
                let tiny = 10f64.powf(-RATIO_FLOOR_DB / 10.0) * (mid + side);
                let ratio = round_to(db((side + tiny) / (mid + tiny)), 2);
                wide["side_to_mid_db"] = json!(ratio);
                if ratio.abs() >= RATIO_FLOOR_DB - 0.01 {
                    note = Some(format!(
                        "one of mid and side is at or below {} dB of the other: reported as that floor",
                        g(-RATIO_FLOOR_DB)
                    ));
                }
            }
        }
        if let Some(n) = note {
            wide.insert("note".into(), json!(n));
        }
        out.push(("stereo_width".into(), Value::Object(wide)));
    }
    out
}
