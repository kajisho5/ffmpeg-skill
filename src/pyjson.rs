//! JSON the way Python's json module reads and writes it, for the files render reads itself: the
//! decoder's own messages with their line, column and character, runner.parse_json()'s limits (a
//! nesting of 64), json.dumps(sort_keys=True), and an OSError's text. An error is the text to show.

use crate::py::repr;
use serde_json::{Map, Number, Value};

const MAX_DEPTH: usize = 64;

struct Scan<'a> {
    c: &'a [char],
    /// Whether NaN and Infinity are read, as no value.
    gaps: bool,
}

/// StopIteration(at) ("Expecting value"), or an error already made.
enum Stop {
    At(usize),
    Err(String),
}

impl Scan<'_> {
    fn err(&self, msg: &str, pos: usize) -> String {
        let before = &self.c[..pos.min(self.c.len())];
        let line = before.iter().filter(|c| **c == '\n').count() + 1;
        let col = match before.iter().rposition(|c| *c == '\n') {
            Some(i) => pos - i,
            None => pos + 1,
        };
        format!("{msg}: line {line} column {col} (char {pos})")
    }

    fn fail<T>(&self, msg: &str, pos: usize) -> Result<T, Stop> {
        Err(Stop::Err(self.err(msg, pos)))
    }

    fn ws(&self, mut i: usize) -> usize {
        while self
            .c
            .get(i)
            .is_some_and(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
        {
            i += 1;
        }
        i
    }

    fn hex4(&self, at: usize) -> Option<u32> {
        let mut v = 0;
        for k in 0..4 {
            v = v * 16 + self.c.get(at + k)?.to_digit(16)?;
        }
        Some(v)
    }

    /// scanstring: `at` is just past the opening quote.
    fn string(&self, at: usize) -> Result<(String, usize), Stop> {
        let begin = at - 1;
        let len = self.c.len();
        let mut out = String::new();
        // half of a surrogate pair is no character: what is said of the string shows it as it is written
        let mut half: Option<u32> = None;
        let mut shown = String::new();
        let mut i = at;
        loop {
            let Some(&c) = self.c.get(i) else {
                return self.fail("Unterminated string starting at", begin);
            };
            i += 1;
            match c {
                '"' => {
                    let Some(u) = half else {
                        return Ok((out, i));
                    };
                    return Err(Stop::Err(format!(
                        "the string \"{shown}\" holds \\u{u:04x}, half of a UTF-16 surrogate pair with no other half: it is no character, so no file can hold it -- write the character itself, or both halves of its \\u escape"
                    )));
                }
                c if (c as u32) < 0x20 => {
                    return self.fail("Invalid control character at", i - 1);
                }
                '\\' => {
                    let Some(&e) = self.c.get(i) else {
                        return self.fail("Unterminated string starting at", begin);
                    };
                    if e != 'u' {
                        out.push(match e {
                            '"' | '\\' | '/' => e,
                            'b' => '\u{8}',
                            'f' => '\u{c}',
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            _ => return self.fail("Invalid \\escape", i - 1),
                        });
                        i += 1;
                        continue;
                    }
                    let digits = i + 1;
                    if digits + 4 >= len {
                        return self.fail("Invalid \\uXXXX escape", digits - 1);
                    }
                    let Some(mut u) = self.hex4(digits) else {
                        return self.fail("Invalid \\uXXXX escape", digits - 1);
                    };
                    i = digits + 4;
                    if (0xd800..0xdc00).contains(&u)
                        && i + 6 < len
                        && self.c[i] == '\\'
                        && self.c[i + 1] == 'u'
                    {
                        let Some(low) = self.hex4(i + 2) else {
                            return self.fail("Invalid \\uXXXX escape", i + 1);
                        };
                        if (0xdc00..0xe000).contains(&low) {
                            u = 0x10000 + ((u - 0xd800) << 10) + (low - 0xdc00);
                            i += 6;
                        }
                    }
                    match char::from_u32(u) {
                        Some(ch) => out.push(ch),
                        None => {
                            half = half.or(Some(u));
                            shown = format!("{}\\u{u:04x}", ascii(&out));
                        }
                    }
                }
                c => out.push(c),
            }
        }
    }

    fn number(&self, start: usize) -> Result<(Value, usize), Stop> {
        let digit = |i: usize| self.c.get(i).is_some_and(char::is_ascii_digit);
        let mut i = start;
        if self.c.get(i) == Some(&'-') {
            i += 1;
        }
        match self.c.get(i) {
            Some('0') => i += 1,
            Some(c) if c.is_ascii_digit() => {
                while digit(i) {
                    i += 1;
                }
            }
            _ => return Err(Stop::At(start)),
        }
        let mut float = false;
        if self.c.get(i) == Some(&'.') && digit(i + 1) {
            float = true;
            i += 2;
            while digit(i) {
                i += 1;
            }
        }
        if matches!(self.c.get(i), Some('e' | 'E')) {
            let mut j = i + 1;
            if matches!(self.c.get(j), Some('+' | '-')) {
                j += 1;
            }
            if digit(j) {
                float = true;
                while digit(j) {
                    j += 1;
                }
                i = j;
            }
        }
        let text: String = self.c[start..i].iter().collect();
        if float {
            return match text.parse::<f64>().ok().and_then(Number::from_f64) {
                Some(n) => Ok((Value::Number(n), i)),
                None => self.fail(
                    &format!("the number {text} is past what a computer counts"),
                    start,
                ),
            };
        }
        if let Ok(n) = text.parse::<i64>() {
            return Ok((n.into(), i));
        }
        // past 64 bits, about as much as it says: no option takes one, and the tool says so
        let about = || Number::from_f64(text.parse::<f64>().ok()?);
        let whole = text.parse::<u64>().ok().map(Number::from);
        match whole.or_else(about) {
            Some(n) => Ok((Value::Number(n), i)),
            None => self.fail("a number past what a computer counts", start),
        }
    }

    /// Past the comma at `at`, which something has to follow.
    fn after_comma(&self, at: usize, end: char, what: &str) -> Result<usize, Stop> {
        let next = self.ws(at + 1);
        match self.c.get(next) {
            Some(c) if *c == end => {
                self.fail(&format!("Illegal trailing comma before end of {what}"), at)
            }
            _ => Ok(next),
        }
    }

    fn value(&self, at: usize, depth: usize) -> Result<(Value, usize), Stop> {
        if depth > 900 {
            // json's own recursion limit, reported with the depth rule's words
            return Err(Stop::Err(format!(
                "nested more than {MAX_DEPTH} levels deep"
            )));
        }
        let word = |w: &str| {
            w.chars()
                .enumerate()
                .all(|(k, ch)| self.c.get(at + k) == Some(&ch))
        };
        match self.c.get(at) {
            None => Err(Stop::At(at)),
            Some('"') => self.string(at + 1).map(|(s, i)| (Value::String(s), i)),
            Some('{') => {
                let mut map = Map::new();
                let mut i = self.ws(at + 1);
                if self.c.get(i) == Some(&'}') {
                    return Ok((Value::Object(map), i + 1));
                }
                loop {
                    if self.c.get(i) != Some(&'"') {
                        return self.fail("Expecting property name enclosed in double quotes", i);
                    }
                    let (key, next) = self.string(i + 1)?;
                    i = self.ws(next);
                    if self.c.get(i) != Some(&':') {
                        return self.fail("Expecting ':' delimiter", i);
                    }
                    let (v, next) = self.value(self.ws(i + 1), depth + 1)?;
                    map.insert(key, v);
                    i = self.ws(next);
                    match self.c.get(i) {
                        Some('}') => return Ok((Value::Object(map), i + 1)),
                        Some(',') => i = self.after_comma(i, '}', "object")?,
                        _ => return self.fail("Expecting ',' delimiter", i),
                    }
                }
            }
            Some('[') => {
                let mut list = vec![];
                let mut i = self.ws(at + 1);
                if self.c.get(i) == Some(&']') {
                    return Ok((Value::Array(list), i + 1));
                }
                loop {
                    let (v, next) = self.value(i, depth + 1)?;
                    list.push(v);
                    i = self.ws(next);
                    match self.c.get(i) {
                        Some(']') => return Ok((Value::Array(list), i + 1)),
                        Some(',') => i = self.after_comma(i, ']', "array")?,
                        _ => return self.fail("Expecting ',' delimiter", i),
                    }
                }
            }
            Some('n') if word("null") => Ok((Value::Null, at + 4)),
            Some('t') if word("true") => Ok((Value::Bool(true), at + 4)),
            Some('f') if word("false") => Ok((Value::Bool(false), at + 5)),
            Some('N') if self.gaps && word("NaN") => Ok((Value::Null, at + 3)),
            Some('I') if self.gaps && word("Infinity") => Ok((Value::Null, at + 8)),
            Some('-') if self.gaps && word("-Infinity") => Ok((Value::Null, at + 9)),
            Some('N') if word("NaN") => self.fail("NaN is no JSON value", at),
            Some('I') if word("Infinity") => self.fail("Infinity is no JSON value", at),
            Some('-') if word("-Infinity") => self.fail("-Infinity is no JSON value", at),
            Some(_) => self.number(at),
        }
    }
}

fn depth(v: &Value) -> usize {
    match v {
        Value::Array(a) => 1 + a.iter().map(depth).max().unwrap_or(0),
        Value::Object(o) => 1 + o.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

/// runner.parse_json(text)
pub fn parse_json(text: &str) -> Result<Value, String> {
    parse(text, false)
}

/// What a program wrote, a speech engine for one: Python puts NaN and Infinity where it has no number,
/// and they are read as null.
pub fn parse_written(text: &str) -> Result<Value, String> {
    parse(text, true)
}

fn parse(text: &str, gaps: bool) -> Result<Value, String> {
    let c: Vec<char> = text.trim_start_matches('\u{feff}').chars().collect();
    let s = Scan { c: &c, gaps };
    let start = s.ws(0);
    let (v, end) = match s.value(start, 0) {
        Ok(x) => x,
        Err(Stop::At(i)) => return Err(s.err("Expecting value", i)),
        Err(Stop::Err(e)) => return Err(e),
    };
    let end = s.ws(end);
    if end != c.len() {
        return Err(s.err("Extra data", end));
    }
    if depth(&v) > MAX_DEPTH {
        return Err(format!("nested more than {MAX_DEPTH} levels deep"));
    }
    Ok(v)
}

/// str() of the OSError a failed open or write of `path` raises.
pub fn os_error(e: &std::io::Error, path: &str) -> String {
    match crate::os::open_error(e) {
        Some((n, words)) => format!("[Errno {n}] {words}: {}", repr(path)),
        None => e.to_string(),
    }
}

/// str() of the OSError a failed os.stat(), os.mkdir(), ... of `path` raises.
pub fn os_call_error(e: &std::io::Error, path: &str) -> String {
    match crate::os::call_error(e) {
        Some(words) => format!("{words}: {}", repr(path)),
        None => e.to_string(),
    }
}

/// runner.read_json(path): Err with the OSError's or ValueError's text.
pub fn read_json(path: &str) -> Result<Value, String> {
    crate::bounds::refuse_input_outside(path);
    let bytes = std::fs::read(path).map_err(|e| os_error(&e, path))?;
    let text = utf8(bytes)?;
    // open(..., "r"): universal newlines
    let doc = parse_json(&text.replace("\r\n", "\n").replace('\r', "\n"))?;
    crate::planfile::reads(path);
    Ok(doc)
}

/// A file's bytes as text, or the UnicodeDecodeError's words.
pub fn utf8(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|e| {
        let err = e.utf8_error();
        let at = err.valid_up_to();
        let first = e.as_bytes()[at];
        let left = e.as_bytes().len() - at;
        let why = match err.error_len() {
            None => "unexpected end of data",
            Some(_) if !(0xc2..=0xf4).contains(&first) => "invalid start byte",
            Some(_) => "invalid continuation byte",
        };
        match err.error_len().unwrap_or(left) {
            0 | 1 => {
                format!("'utf-8' codec can't decode byte 0x{first:02x} in position {at}: {why}")
            }
            n => format!(
                "'utf-8' codec can't decode bytes in position {at}-{}: {why}",
                at + n - 1
            ),
        }
    })
}

/// A text as Python's `backslashreplace` writes it in ASCII, its first 60 characters.
fn ascii(text: &str) -> String {
    let one = |c: char| match c as u32 {
        0..=0x7f => c.to_string(),
        u @ ..=0xff => format!("\\x{u:02x}"),
        u @ ..=0xffff => format!("\\u{u:04x}"),
        u => format!("\\U{u:08x}"),
    };
    text.chars().take(60).map(one).collect()
}

/// read_json() for a file the caller names: why it cannot be used is a sentence that goes on from its name.
pub fn read_json_said(path: &str) -> Result<Value, String> {
    if let Err(e) = std::fs::File::open(path) {
        return Err(format!("cannot be read: {}", crate::os::strerror(&e)));
    }
    read_json(path).map_err(|e| match e.starts_with("nested") {
        true => e,
        false => format!("is not valid JSON: {e}"),
    })
}

/// read_json() where the caller takes any failure as "no document" (OSError, ValueError).
pub fn read_json_soft(path: &str) -> Option<Value> {
    read_json(path).ok()
}

fn sorted(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|k| (k.clone(), sorted(&o[k])))
                    .collect(),
            )
        }
        v => v.clone(),
    }
}

/// json.dumps(v, sort_keys=True, ensure_ascii=False)
pub fn dumps_sorted(v: &Value) -> String {
    crate::compact(&sorted(v))
}

/// json.dumps(v, sort_keys=True): the same, every character outside printable ASCII escaped.
pub fn dumps_sorted_ascii(v: &Value) -> String {
    let mut out = String::new();
    for c in dumps_sorted(v).chars() {
        if c.is_ascii() && c != '\u{7f}' {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(t: &str) -> String {
        match parse_json(t) {
            Err(m) => m,
            Ok(v) => format!("OK {v}"),
        }
    }
    #[test]
    fn messages_match_python() {
        assert_eq!(msg(""), "Expecting value: line 1 column 1 (char 0)");
        assert_eq!(
            msg("{\"a\": }"),
            "Expecting value: line 1 column 7 (char 6)"
        );
        assert_eq!(
            msg("{\"a\": 1,}"),
            "Illegal trailing comma before end of object: line 1 column 8 (char 7)"
        );
        assert_eq!(
            msg("[1, ]"),
            "Illegal trailing comma before end of array: line 1 column 3 (char 2)"
        );
        assert_eq!(
            msg("{\"a\":1,,}"),
            "Expecting property name enclosed in double quotes: line 1 column 8 (char 7)"
        );
        assert_eq!(
            msg("[1 2]"),
            "Expecting ',' delimiter: line 1 column 4 (char 3)"
        );
        assert_eq!(msg("{}\n x"), "Extra data: line 2 column 2 (char 4)");
        assert_eq!(
            msg("[\"a"),
            "Unterminated string starting at: line 1 column 2 (char 1)"
        );
        assert_eq!(
            msg("[\"\\x\"]"),
            "Invalid \\escape: line 1 column 3 (char 2)"
        );
        assert_eq!(msg("[-]"), "Expecting value: line 1 column 2 (char 1)");
        assert_eq!(
            msg("\u{feff}[01]"),
            "Expecting ',' delimiter: line 1 column 3 (char 2)"
        );
    }
}
