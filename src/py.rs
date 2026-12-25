//! Text the way Python writes it: format(x, "g"), repr() of a string and of a float, and the
//! shell quoting ffmpeg-skill prints its commands with.

pub use crate::os::{
    path_join, path_name, path_parent, path_stem, path_str, path_suffix, path_with_name,
};
pub use crate::py_float;

/// format(x, "g"): six significant digits, trailing zeros dropped, exponent form below 1e-4 and
/// from 1e6 up (1e+06, 2.5e-05).
pub fn g(x: f64) -> String {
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
    let s = format!("{x:.5e}");
    let (m, e) = s.split_once('e').unwrap();
    let exp: i32 = e.parse().unwrap();
    if (-4..6).contains(&exp) {
        let decimals = (5 - exp).max(0) as usize;
        let f = format!("{x:.decimals$}");
        strip_zeros(&f)
    } else {
        let m = strip_zeros(m);
        format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

fn strip_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// repr() of a str: single quotes unless the text holds one and no double quote.
pub fn repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(q);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..0xa0).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// One argument as a POSIX shell word (runner.shell_quote).
pub fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    if safe {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// " ".join(shell_quote(c) for c in cmd)
pub fn cmdline(cmd: &[String]) -> String {
    cmd.iter()
        .map(|c| shell_quote(c))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Python's round(x) to an integer: halves to even.
pub fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// str() of a JSON value as Python prints it in an f-string: None, True, 30.0.
pub fn py_str(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null => "None".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n
            .as_i64()
            .map(|i| i.to_string())
            .unwrap_or_else(|| py_float(n.as_f64().unwrap_or(0.0))),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => other.to_string(),
    }
}

/// A value in a sentence for somebody to read.
pub fn in_words(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null => "unknown".into(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
        other => py_str(other),
    }
}

/// int(text) with Python's syntax (sign, underscores between digits, surrounding whitespace),
/// a value past i128 held at +-10^30; None where int() raises ValueError.
pub fn py_int_clamped(text: &str) -> Option<i128> {
    if let Some(v) = crate::state::parse_py_int(text) {
        return Some(v);
    }
    let plain = crate::chars::plain_digits(text);
    let t = plain.trim();
    let (neg, body) = match t.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let b = body.as_bytes();
    let valid = !b.is_empty()
        && b[0].is_ascii_digit()
        && b[b.len() - 1].is_ascii_digit()
        && b.iter().all(|c| c.is_ascii_digit() || *c == b'_')
        && !body.contains("__");
    valid.then(|| {
        if neg {
            -(10i128.pow(30))
        } else {
            10i128.pow(30)
        }
    })
}

/// escape_drawtext(): a value for a single-quoted drawtext option, the graph's specials escaped,
/// quotes and percent signs dropped.
pub fn escape_drawtext(text: &str) -> String {
    text.chars()
        .filter(|c| !((*c as u32) < 0x20 || *c as u32 == 0x7f))
        .filter(|c| *c != '\'' && *c != '%')
        .map(|c| match c {
            '\\' => "\\\\".to_string(),
            ':' | ',' | '[' | ']' | ';' => format!("\\{c}"),
            c => c.to_string(),
        })
        .collect()
}

/// hashlib.sha256(data).hexdigest()
pub fn sha256_hex(data: &[u8]) -> String {
    let mut sum = crate::sha256::Sha256::default();
    sum.update(data);
    sum.hex()
}

/// drawtext_clean(text): the text a drawtext textfile holds.
pub fn drawtext_clean(text: &str) -> String {
    let t = text.replace("\r\n", "\n").replace('\r', "\n");
    let t: String = t
        .chars()
        .map(|c| {
            if matches!(c, '\t' | '\x0b' | '\x0c') {
                ' '
            } else {
                c
            }
        })
        .filter(|c| {
            let u = *c as u32;
            !(u <= 0x08 || (0x0e..=0x1f).contains(&u) || u == 0x7f)
        })
        .collect();
    let stripped = t.trim_end_matches('\n');
    if stripped.is_empty() {
        t.clone()
    } else {
        stripped.to_string()
    }
}

/// divmod(x, y) of two floats as Python computes it: the remainder takes the divisor's sign.
pub fn py_divmod(x: f64, y: f64) -> (f64, f64) {
    let mut m = x % y;
    let mut div = (x - m) / y;
    if m != 0.0 && ((y < 0.0) != (m < 0.0)) {
        m += y;
        div -= 1.0;
    }
    let mut floordiv = div.floor();
    if div - floordiv > 0.5 {
        floordiv += 1.0;
    }
    (floordiv, m)
}

/// html.escape(s): & < > " ' as entities.
pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

/// str(Path(p).with_suffix(suffix))
pub fn path_with_suffix(p: &str, suffix: &str) -> String {
    let new = format!("{}{suffix}", path_stem(p));
    path_with_name(p, &new)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn g_matches_python() {
        assert_eq!(g(30.0), "30");
        assert_eq!(g(59.94), "59.94");
        assert_eq!(g(1e7), "1e+07");
        assert_eq!(g(-1.0), "-1");
        assert_eq!(g(0.5), "0.5");
        assert_eq!(g(123456.0), "123456");
        assert_eq!(g(1234567.0), "1.23457e+06");
        assert_eq!(g(0.0001), "0.0001");
        assert_eq!(g(0.00001), "1e-05");
        assert_eq!(g(29.97002997002997), "29.97");
    }
    #[test]
    fn repr_matches_python() {
        assert_eq!(repr("a.mp4"), "'a.mp4'");
        assert_eq!(repr("it's"), "\"it's\"");
        assert_eq!(repr("a\nb"), "'a\\nb'");
    }
}
