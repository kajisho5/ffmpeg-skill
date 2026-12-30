//! Times as they are written: `90`, `1:30`, `0:01:30.5`, `1m30s`, `500ms`, and `00:01:30:12` where a rate
//! says how long a frame is.

use crate::cuetimes::ws;
use crate::py::{g, round_int};
use crate::state::{parse_py_float, parse_py_int};
use editing::clock::with_units;

/// Why a time could not be read.
pub enum TimeErr {
    /// frames are counted, and nothing says at which rate
    MissingFps(String),
    /// a minute or a second of 60 or more
    Field(String),
    /// anything else
    Bad(String),
}

impl TimeErr {
    pub fn text(&self) -> &str {
        match self {
            TimeErr::MissingFps(s) | TimeErr::Field(s) | TimeErr::Bad(s) => s,
        }
    }
}

/// 29.97 as the 30000/1001 it stands for.
pub fn ntsc_rate(fps: f64) -> f64 {
    let whole = round_int(fps * 1.001);
    if [24, 30, 48, 60, 120].contains(&whole)
        && (fps - whole as f64 / 1.001).abs() < 0.01
        && (fps - whole as f64).abs() > 0.01
    {
        return whole as f64 * 1000.0 / 1001.0;
    }
    fps
}

/// Digits, with a fraction or without: what stands between two colons.
fn plain_field(p: &str) -> bool {
    let t = p.trim_matches(ws);
    let (a, b) = match t.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (t, None),
    };
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    match b {
        None => !a.is_empty() && digits(a),
        Some(b) => digits(a) && digits(b) && (!a.is_empty() || !b.is_empty()),
    }
}

/// A time as an option takes it: with units too.
pub fn read_time(value: &str, fps: Option<f64>) -> Result<f64, TimeErr> {
    match with_units(value) {
        Some(t) => Ok(t),
        None => parse_time(value, fps, true),
    }
}

/// A time in seconds or with colons. `bounded`: a minute or a second of 60 or more is refused.
pub fn parse_time(value: &str, fps: Option<f64>, bounded: bool) -> Result<f64, TimeErr> {
    let bad = |m: String| Err(TimeErr::Bad(m));
    let mut v = value.trim_matches(ws).replace(',', ".");
    let mut fps = fps;
    if v.is_empty() {
        return bad("empty time".into());
    }
    if v.contains('@') {
        let (head, rate) = v.rsplit_once('@').unwrap();
        let (head, rate) = (head.to_string(), rate.to_string());
        if head.contains('@') {
            return bad(format!("'{value}': only one @fps suffix is allowed"));
        }
        let Some(f) = parse_py_float(&rate) else {
            return bad(format!(
                "bad @fps suffix in '{value}' (expected a number such as @29.97)"
            ));
        };
        if !f.is_finite() || f <= 0.0 {
            return bad(format!(
                "bad @fps suffix in '{value}': the rate must be a positive, finite number"
            ));
        }
        if head.split(':').count() != 4 {
            return bad(format!(
                "'{value}': the @fps suffix belongs to an hh:mm:ss:ff timecode, not to seconds or mm:ss"
            ));
        }
        v = head;
        fps = Some(f);
    }
    let parts: Vec<&str> = v.split(':').collect();
    if parts.len() > 1 && parts.iter().any(|p| !plain_field(p)) {
        return bad(format!(
            "'{value}': not a time (each field is a plain number)"
        ));
    }
    if (bounded || parts.len() == 4)
        && parts.len() > 1
        && parts.len() < 5
        && parts.iter().enumerate().any(|(i, p)| {
            (1..3).contains(&i) && parse_py_float(p).map(|x| x >= 60.0).unwrap_or(false)
        })
    {
        return Err(TimeErr::Field(format!(
            "'{value}': not a time (minutes and seconds are 0-59)"
        )));
    }
    if parts.len() == 4 {
        let Some(fps) = fps.filter(|f| f.is_finite() && *f > 0.0) else {
            return Err(TimeErr::MissingFps(format!(
                "'{value}' looks like an hh:mm:ss:ff SMPTE timecode, but no fps was given to convert its frame count to seconds (append @fps, e.g. {value}@29.97, or use seconds / mm:ss / hh:mm:ss.ms)"
            )));
        };
        let invalid = || TimeErr::Bad(format!("bad SMPTE timecode: {value}"));
        let field = |n: usize| parse_py_int(parts[n]).ok_or_else(invalid);
        let (hours, minutes, seconds, frame) = (field(0)?, field(1)?, field(2)?, field(3)?);
        if fps >= i64::MAX as f64 || round_int(fps) == 0 {
            return Err(invalid());
        }
        let whole = i128::from(round_int(fps));
        if !(0 <= frame && frame < whole) {
            return bad(format!(
                "bad SMPTE timecode '{value}': frame {frame} is out of range for {} fps (0-{})",
                g(fps),
                whole - 1
            ));
        }
        let total = hours
            .checked_mul(3600)
            .and_then(|v| v.checked_add(minutes * 60 + seconds))
            .and_then(|v| v.checked_mul(whole))
            .and_then(|v| v.checked_add(frame))
            .filter(|&v| v <= i128::from(i64::MAX))
            .ok_or_else(invalid)?;
        return Ok(total as f64 / ntsc_rate(fps));
    }
    if parts.len() > 3 {
        return bad(format!("bad time: {value}"));
    }
    let mut total = 0.0;
    for part in &parts {
        match parse_py_float(part) {
            Some(x) => total = total * 60.0 + x,
            None => return bad(format!("'{value}': not a time")),
        }
    }
    if !total.is_finite() {
        return bad(format!("'{value}': not a time (it is not finite)"));
    }
    Ok(total)
}

/// The other way round: hh:mm:ss:ff, no frame number dropped.
pub fn fmt_smpte_time(seconds: f64, fps: f64) -> String {
    let seconds = seconds.max(0.0);
    let whole = (round_int(fps) as i128).max(1); // --fps 0.4 was a modulo by zero
    let total = round_int(seconds * ntsc_rate(fps)) as i128;
    let frame = total.rem_euclid(whole);
    let secs = total.div_euclid(whole);
    let (h, rem) = (secs.div_euclid(3600), secs.rem_euclid(3600));
    let (m, sec) = (rem.div_euclid(60), rem.rem_euclid(60));
    format!("{h:02}:{m:02}:{sec:02}:{frame:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smpte_is_integer_only_and_checked_before_arithmetic() {
        for time in [
            "0.0:00:01:00",
            "00:0.1:02:00",
            "00:00:01.5:00",
            "00:00:01:1.5",
            "00:60:00:00",
            "00:00:60:00",
            "00:00:00:25",
            "170141183460469231731687303715884105727:00:00:00",
            "170141183460469231731687303715884105728:00:00:00",
            "00:00:00:00@1e80",
        ] {
            assert!(parse_time(time, Some(25.), false).is_err(), "{time}");
        }
        assert_eq!(parse_time("00:00:01:10@25", None, true).ok(), Some(1.4));
        assert_eq!(parse_time("00:00:01.5", None, true).ok(), Some(1.5));
        assert!(
            parse_time("00:00:01:00@29.97", None, true)
                .is_ok_and(|seconds| (seconds - 1.001).abs() < 1e-12)
        );
    }
}
