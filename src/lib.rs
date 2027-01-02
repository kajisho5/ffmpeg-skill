//! What the ported tools share: the error document and its exit, usage errors, running a
//! child process, and JSON written the way Python's json module writes it. The modules hold the
//! shared core of the writing tools: the run's state and failure document (`state`), the command
//! line (`args`), probe (`probe`), running ffmpeg (`runner`), the encoder decisions (`decision`)
//! and the result document (`emit`).

// what the head of a match or an if-let holds is held to the end of its body: read it before
#![warn(clippy::significant_drop_in_scrutinee)]

use serde_json::Value;

pub mod aligning;
pub mod alpha;
pub mod analysis;
pub mod args;
pub mod audition;
pub mod bands;
pub mod batch;
pub mod beats;
pub mod bounds;
pub mod brand;
pub mod cache;
pub mod captions;
pub mod changecheck;
pub mod chars;
pub mod checkrows;
pub mod clock;
pub mod color;
pub mod contentcheck;
pub mod cuetimes;
pub mod cutting;
pub mod dark;
pub mod decision;
pub mod emit;
pub mod emoji;
pub mod eq;
pub mod files;
pub mod fitting;
pub mod fonts;
pub mod gpu;
pub mod heard;
pub mod helps;
pub mod layers;
pub mod levels;
pub mod listen;
pub mod listener;
pub mod lock;
pub mod longfilter;
pub mod lyrics;
pub mod mixing;
pub mod moving;
pub mod names;
pub mod old;
pub mod os;
pub mod pacing;
pub mod pacing_cut;
pub mod planfile;
pub mod planrun;
pub mod platforms;
pub mod probe;
pub mod project;
pub mod projectdiff;
pub mod py;
pub mod pyjson;
pub mod record;
pub mod runner;
pub mod sandbox;
pub mod see;
pub mod sha256;
pub mod shared;
pub mod signals;
pub mod smart;
pub mod stage;
pub mod stagecache;
pub mod state;
pub mod strip;
pub mod teach;
pub mod tempo;
pub mod text;
pub mod text_tables;
pub mod timeline;
pub mod tools;
pub mod usage;
pub mod words;
pub mod xcorr;

/// This program's version. What a run leaves for a later one (a plan, a cached stage) names it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A float as Python's str() writes it: 30.0 not 30, 29.97, 1e-07.
pub fn py_float(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let a = f.abs();
    if a != 0.0 && !(1e-4..1e16).contains(&a) {
        // Python switches to exponent form here: 1e-05, 1e+16
        let s = format!("{f:e}");
        let (m, e) = s.split_once('e').unwrap();
        let e: i32 = e.parse().unwrap();
        return format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    let s = format!("{f}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// Round as Python's round(x, n): correctly rounded from the binary value.
pub fn round_to(x: f64, n: usize) -> f64 {
    format!("{x:.n$}").parse().unwrap_or(x)
}

fn write(v: &Value, out: &mut String, indent: Option<usize>, level: usize) {
    let nl = |out: &mut String, level: usize| {
        if let Some(i) = indent {
            out.push('\n');
            out.push_str(&" ".repeat(i * level));
        }
    };
    let sep = if indent.is_some() { "," } else { ", " };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => out.push_str(&i.to_string()),
            (_, Some(u), _) => out.push_str(&u.to_string()),
            (_, _, Some(f)) => out.push_str(&py_float(f)),
            _ => out.push_str("null"),
        },
        Value::String(s) => out.push_str(&serde_json::to_string(s).unwrap()),
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Object(o) if o.is_empty() => out.push_str("{}"),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                nl(out, level + 1);
                write(x, out, indent, level + 1);
            }
            nl(out, level);
            out.push(']');
        }
        Value::Object(o) => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                nl(out, level + 1);
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push_str(": ");
                write(x, out, indent, level + 1);
            }
            nl(out, level);
            out.push('}');
        }
    }
}

/// json.dumps(v, indent=2, ensure_ascii=False): ffmpeg-skill's print_json().
pub fn pretty(v: &Value) -> String {
    indented(v, 2)
}

/// json.dumps(v, indent=N, ensure_ascii=False)
pub fn indented(v: &Value, indent: usize) -> String {
    let mut s = String::new();
    write(v, &mut s, Some(indent), 0);
    s
}

/// json.dumps(v, ensure_ascii=False): one line, ", " and ": " between items.
pub fn compact(v: &Value) -> String {
    let mut s = String::new();
    write(v, &mut s, None, 0);
    s
}

/// Bytes as text: for a page, a report, an MCP answer.
pub fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            let sign = SIGNS[(n >> (18 - 6 * i)) as usize & 63] as char;
            out.push(if i <= c.len() { sign } else { '=' });
        }
    }
    out
}
