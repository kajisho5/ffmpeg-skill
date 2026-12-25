//! Where a recording lies against a reference that heard the same things: when it starts, and how much
//! faster or slower its clock runs. What sync and multicam measure and how both report it.

use crate::analysis::input_length;
use crate::probe::{Role, probe};
use crate::round_to;
use crate::state::record_skip;
use crate::xcorr::{
    SR, cross_correlate, decode_mono, envelope, measure_offset, py_max, py_min, py_trunc, refine,
};
use serde_json::{Value, json};

pub struct How {
    pub analyze_seconds: f64,
    pub step_ms: f64,
    pub fine_ms: f64,
    pub max_offset: f64,
    /// how much is read at each end for the clock, or None where it is not asked for
    pub drift_window: Option<f64>,
}

/// A clock against the reference's.
pub struct Drift {
    /// 1.0001: it runs 100 ppm long
    pub ratio: f64,
    /// how far off it is at the end, and over how long that was measured
    pub residual: f64,
    pub over: f64,
    pub confidence: f64,
}

pub struct Aligned {
    pub offset: f64,
    pub score: f64,
    pub drift: Option<Drift>,
    /// why the clock was not measured where it was asked for
    pub skipped: Option<&'static str>,
}

impl Aligned {
    pub fn ratio(&self) -> f64 {
        self.drift.as_ref().map_or(1.0, |d| d.ratio)
    }

    pub fn confidence(&self) -> f64 {
        round_to(py_max(0.0, py_min(1.0, self.score)), 3)
    }

    /// In words: `starts 1.500s later than the reference`.
    pub fn meaning(&self) -> String {
        if self.offset.abs() < 5e-4 {
            return "starts together with the reference".into();
        }
        format!(
            "starts {:.3}s {} than the reference",
            self.offset.abs(),
            if self.offset > 0.0 {
                "later"
            } else {
                "earlier"
            }
        )
    }

    /// One source of a result. `drift`: whether the clock was asked for.
    pub fn to_json(&self, path: &str, drift: bool) -> Value {
        let mut doc = json!({"path": path, "offset_seconds": round_to(self.offset, 4),
            "confidence": self.confidence(), "meaning": self.meaning()});
        if drift {
            doc["drift"] = json!(self.drift.as_ref().map(|d| json!({
                "ppm": round_to((d.ratio - 1.0) * 1e6, 1),
                "residual_seconds": round_to(d.residual, 4),
                "measured_over_seconds": round_to(d.over, 2),
                "confidence": round_to(d.confidence, 3),
            })));
            if let Some(why) = self.skipped {
                doc["unmeasured"] = json!({"drift": why});
            }
        }
        doc
    }
}

/// `path` against `reference`, by what both heard.
pub fn align(reference: &str, path: &str, how: &How) -> Aligned {
    let (offset, score) = measure_offset(
        reference,
        path,
        0.0,
        how.analyze_seconds,
        how.step_ms,
        how.max_offset,
        how.fine_ms,
    );
    let mut found = Aligned {
        offset,
        score,
        drift: None,
        skipped: None,
    };
    let Some(window) = how.drift_window else {
        return found;
    };
    let length = |p: &str| {
        let meta = probe(p, Role::Input);
        input_length(&meta, meta["file"].as_str().unwrap_or("the input"))
    };
    let skip = |why: &'static str, said: &str, data: Vec<(&str, Value)>| {
        let mut all = vec![("path", json!(path)), ("reason", json!(why))];
        all.extend(data);
        record_skip(said, "drift_correction_skipped", all);
        Some(why)
    };
    let end = py_min(length(reference), length(path) + offset);
    let head = py_min(how.analyze_seconds, end);
    let tail = end - window;
    if tail <= head / 2.0 + 5.0 {
        found.skipped = skip(
            "too_short",
            &format!("{path} too short to measure drift reliably; skipping drift correction"),
            vec![
                ("overlap_seconds", json!(round_to(end, 3))),
                ("drift_window", json!(window)),
            ],
        );
        return found;
    }
    // the same moment in both, not before either begins
    let before = py_max(0.0, offset - tail);
    let ours = decode_mono(reference, window, tail + before);
    let theirs = decode_mono(path, window, tail - offset + before);
    let step = 1i64.max(py_trunc(SR as f64 * how.step_ms / 1000.0));
    let (lag, confidence) = cross_correlate(
        &envelope(&ours, step),
        &envelope(&theirs, step),
        py_trunc(2.0 * SR as f64 / step as f64),
    );
    let mut residual = (lag * step) as f64 / SR as f64;
    if how.fine_ms != 0.0 {
        let fine = 1i64.max(py_trunc(SR as f64 * how.fine_ms / 1000.0));
        residual = refine(&ours, &theirs, residual, fine, how.step_ms / 1000.0 * 2.0);
    }
    let over = (tail + before + window / 2.0) - head / 2.0;
    if over <= 0.0 || confidence <= 0.1 {
        found.skipped = skip(
            "low_confidence",
            &format!(
                "could not measure drift with confidence for {path}; skipping drift correction"
            ),
            vec![
                ("confidence", json!(round_to(py_max(0.0, confidence), 3))),
                ("measured_over_seconds", json!(round_to(over, 2))),
            ],
        );
        return found;
    }
    let ratio = 1.0 - residual / over;
    // the offset was measured in the middle of the head
    found.offset += (ratio - 1.0) * (head / 2.0);
    found.drift = Some(Drift {
        ratio,
        residual,
        over,
        confidence,
    });
    found
}
