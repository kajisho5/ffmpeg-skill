//! A cue file line's own times (caption.py's TIME_RE and _cue_time): `START-END text`, a
//! drop-frame timecode among them. caption reads its --text file with them, and render's
//! --compare-project the captions of the two projects.

use crate::clock::{TimeErr, ntsc_rate, parse_time};
use crate::py::{g, repr, round_int};

pub fn ws(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

pub fn skip_ws(s: &[char], mut i: usize) -> usize {
    while i < s.len() && ws(s[i]) {
        i += 1;
    }
    i
}

pub fn digit(c: char) -> bool {
    c.is_ascii_digit() || (c.is_numeric() && !c.is_ascii())
}

fn time_class(c: char) -> bool {
    digit(c) || ":;.,@".contains(c)
}

/// TIME_RE's match: (a, sep, b, text).
fn time_re(line: &str) -> Option<(String, String, String, String)> {
    let s: Vec<char> = line.chars().collect();
    let n = s.len();
    let i = skip_ws(&s, 0);
    let mut j = i;
    while j < n && time_class(s[j]) {
        j += 1;
    }
    if j == i {
        return None;
    }
    let a: String = s[i..j].iter().collect();
    let k = skip_ws(&s, j);
    let rest: String = s[k..].iter().collect();
    for sep in ["-->", "-", "\u{2013}", "to"] {
        if !rest.starts_with(sep) {
            continue;
        }
        let m = skip_ws(&s, k + sep.chars().count());
        let mut e = m;
        while e < n && time_class(s[e]) {
            e += 1;
        }
        if e == m {
            continue;
        }
        let b: String = s[m..e].iter().collect();
        let mut w = e;
        while w < n && ws(s[w]) && s[w] != '\n' {
            w += 1;
        }
        let run = w - e;
        if run == 0 {
            continue;
        }
        let text: String = if w < n {
            s[w..].iter().collect()
        } else if run >= 2 {
            s[w - 1..w].iter().collect()
        } else {
            continue;
        };
        return Some((a, sep.to_string(), b, text));
    }
    None
}

/// DROP_FRAME_CLOCK at the start of `token`: \d+:\d+:\d+;
pub fn drop_frame_clock_at(s: &[char], i: usize) -> bool {
    let mut j = i;
    for k in 0..3 {
        let st = j;
        while j < s.len() && digit(s[j]) {
            j += 1;
        }
        if j == st {
            return false;
        }
        let want = if k < 2 { ':' } else { ';' };
        if j >= s.len() || s[j] != want {
            return false;
        }
        j += 1;
    }
    true
}

/// cue_times_match(line)
pub fn cue_times_match(line: &str) -> Option<(String, String, String, String)> {
    let m = time_re(line)?;
    if m.1 == "to" && !(m.0.contains(':') && m.2.contains(':')) {
        return None;
    }
    for token in [&m.0, &m.2] {
        let t: Vec<char> = token.chars().collect();
        if token.contains(';') && !drop_frame_clock_at(&t, 0) {
            return None;
        }
    }
    Some(m)
}

pub enum CueTimeErr {
    MissingFps(String),
    Field(String),
    Bad(String),
}

/// _cue_time(token, fps)
pub fn cue_time(token: &str, fps: Option<f64>) -> Result<f64, CueTimeErr> {
    if !token.contains(';') {
        return parse_time(token, fps, true).map_err(|e| match e {
            TimeErr::MissingFps(m) => CueTimeErr::MissingFps(m),
            TimeErr::Field(m) => CueTimeErr::Field(m),
            TimeErr::Bad(m) => CueTimeErr::Bad(m),
        });
    }
    let t = token.replace(',', ".");
    let (label, suffix, rate) = match t.split_once('@') {
        Some((l, r)) => (l.to_string(), true, r.to_string()),
        None => (t.clone(), false, String::new()),
    };
    let c: Vec<char> = label.chars().collect();
    let groups = {
        let mut out: Vec<i128> = vec![];
        let mut j = 0;
        let mut ok = true;
        for (k, (sep, two)) in [(':', false), (':', true), (';', true), ('\0', true)]
            .iter()
            .enumerate()
        {
            let st = j;
            while j < c.len() && digit(c[j]) {
                j += 1;
            }
            let len = j - st;
            if len == 0 || (*two && len != 2) {
                ok = false;
                break;
            }
            out.push(
                c[st..j]
                    .iter()
                    .map(|d| d.to_digit(10).unwrap_or(0) as i128)
                    .fold(0, |a, d| a * 10 + d),
            );
            if k < 3 {
                if j >= c.len() || c[j] != *sep {
                    ok = false;
                    break;
                }
                j += 1;
            }
        }
        (ok && j == c.len()).then_some(out)
    };
    let Some(gr) = groups else {
        return Err(CueTimeErr::Bad(format!(
            "bad drop-frame timecode '{token}' (use hh:mm:ss;ff)"
        )));
    };
    let mut fps = fps;
    if suffix {
        match crate::state::parse_py_float(&rate) {
            Some(f) => fps = Some(f),
            None => {
                return Err(CueTimeErr::Bad(format!(
                    "could not convert string to float: {}",
                    repr(&rate)
                )));
            }
        }
    }
    let Some(f) = fps.filter(|f| *f != 0.0 && f.is_finite() && *f > 0.0) else {
        return Err(CueTimeErr::MissingFps(format!(
            "drop-frame timecode '{token}' needs 29.97 or 59.94 fps"
        )));
    };
    let exact = ntsc_rate(f);
    if exact != 30000.0 / 1001.0 && exact != 60000.0 / 1001.0 {
        return Err(CueTimeErr::Bad(format!(
            "drop-frame timecode '{token}' needs 29.97 or 59.94 fps, got {}",
            g(f)
        )));
    }
    let (h, m, s, frame) = (gr[0], gr[1], gr[2], gr[3]);
    let nominal = round_int(exact) as i128;
    let dropped = nominal.div_euclid(15);
    if m > 59 || s > 59 || frame >= nominal || (s == 0 && m % 10 != 0 && frame < dropped) {
        return Err(CueTimeErr::Bad(format!(
            "drop-frame timecode '{token}' is not a valid label at {} fps",
            g(f)
        )));
    }
    let minutes = h * 60 + m;
    let frames =
        (minutes * 60 + s) * nominal + frame - dropped * (minutes - minutes.div_euclid(10));
    Ok(frames as f64 / exact)
}
