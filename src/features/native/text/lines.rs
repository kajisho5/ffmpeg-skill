//! Locale-specific greedy line breaking, measured in full-width cells.
//! width.json holds the pinned Unicode width ranges and JLREQ/CLREQ/KLREQ
//! prohibited characters. Keep grapheme clusters intact even on hard wraps.
use super::*;
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Deserialize)]
struct Tables {
    ranges: Vec<[u32; 3]>,
    ja: [String; 2],
    zh: [String; 2],
    ko: [String; 2],
}
static DATA: LazyLock<Tables> =
    LazyLock::new(|| serde_json::from_str(include_str!("width.json")).unwrap());
pub(super) fn width(c: char) -> u32 {
    let n = c as u32;
    let a = &DATA.ranges;
    a.get(a.partition_point(|p| p[1] < n))
        .filter(|p| p[0] <= n)
        .map_or(1, |p| p[2])
}
fn narrow(c: char) -> bool {
    width(c) == 1 && (c.is_alphanumeric() || "'-_".contains(c))
}
fn space(s: &str) -> bool {
    matches!(s, " " | "　")
}
fn scalars(s: &str) -> impl Iterator<Item = &str> {
    s.char_indices().map(|(i, c)| &s[i..i + c.len_utf8()])
}
pub(super) fn wrap(
    text: &str,
    lang: &str,
    max: f64,
    legacy: bool,
    bases: &[&str],
) -> Result<Vec<String>, String> {
    let rules = match lang {
        "ja" => &DATA.ja,
        "zh" => &DATA.zh,
        "ko" => &DATA.ko,
        _ => return Err("reflow needs ja, zh or ko".into()),
    };
    check(
        (1.0..=256.).contains(&max) && text.len() <= 65536,
        "invalid line width or oversized cue",
    )?;
    let measure = |s: &str| {
        s.chars()
            .map(|c| match width(c) {
                0 => 0.,
                1 if lang != "zh" => 0.5,
                _ => 1.,
            })
            .sum::<f64>()
    };
    let mut joined = String::new();
    for l in text.split('\n') {
        if !joined.is_empty() && !l.is_empty() {
            if lang == "ko" {
                joined.truncate(joined.trim_end_matches(' ').len());
                joined.push(' ');
                joined.push_str(l.trim_start_matches(' '));
                continue;
            }
            if joined.ends_with(narrow) && l.starts_with(narrow) {
                joined.push(' ')
            }
        }
        joined.push_str(l)
    }
    let mut tokens: Vec<String> = vec![];
    if legacy {
        // The former writer tokenized a run before splitting it by code
        // point. Combining marks can start a line in that format.
        let mut chars = scalars(&joined).peekable();
        while let Some(part) = chars.next() {
            let mut token = part.to_owned();
            if !space(part) {
                while let Some(&next) = chars.peek() {
                    let append = if lang == "ko" {
                        !space(next)
                    } else if part.starts_with(narrow) {
                        next.starts_with(narrow)
                    } else if "—‥…―⸺⸻".contains(part) {
                        next == part
                    } else {
                        next.starts_with(|c| width(c) == 0)
                    };
                    if !append {
                        break;
                    }
                    token.push_str(next);
                    chars.next();
                }
            }
            tokens.push(token);
        }
    } else {
        for part in joined.graphemes(true) {
            if let Some(last) = tokens.last_mut()
                && !space(part)
                && !space(last)
                && (lang == "ko"
                    || last.ends_with(narrow) && part.starts_with(narrow)
                    || "—‥…―⸺⸻".contains(part) && last.ends_with(part))
            {
                last.push_str(part)
            } else {
                tokens.push(part.into())
            }
        }
    }
    let mut units = vec![];
    for t in &tokens {
        if measure(t) > max {
            if legacy {
                units.extend(scalars(t))
            } else {
                units.extend(t.graphemes(true))
            }
        } else {
            units.push(t.as_str())
        }
    }
    // Bind each base in source order before line breaking. Preserve
    // grapheme boundaries and reject annotations that cannot fit.
    let mut protected = vec![];
    let mut offset = 0;
    for base in bases {
        let start = offset
            + joined[offset..]
                .find(base)
                .ok_or("ruby base lost during reflow")?;
        offset = start + base.len();
        check(measure(base) <= max, "ruby base exceeds line width")?;
        protected.push((start, offset));
    }
    if !protected.is_empty() {
        let mut grouped = vec![];
        let mut start = 0;
        let mut end = 0;
        let mut spans = protected.into_iter().peekable();
        for unit in units {
            end += unit.len();
            while spans.peek().is_some_and(|s| s.1 <= end) {
                spans.next();
            }
            if spans.peek().is_some_and(|s| s.0 < end) {
                continue;
            }
            check(
                measure(&joined[start..end]) <= max,
                "ruby base and adjacent word exceed line width",
            )?;
            grouped.push(&joined[start..end]);
            start = end;
        }
        units = grouped;
    }
    let render = |v: &[&str]| v.concat().trim_matches([' ', '　']).to_string();
    let mut line: Vec<&str> = vec![];
    let mut out = vec![];
    let mut used = 0.;
    for unit in units {
        if line.is_empty() && space(unit) {
            continue;
        }
        let cost = measure(unit);
        if used + cost <= max || space(unit) {
            line.push(unit);
            used += cost;
            continue;
        }
        let mut split = line.len();
        let mut next = unit;
        for i in (1..=line.len()).rev() {
            if !space(line[i - 1]) {
                if !line[i - 1].ends_with(|c: char| rules[1].contains(c))
                    && !next.starts_with(|c: char| rules[0].contains(c))
                {
                    split = i;
                    break;
                }
                next = line[i - 1]
            }
        }
        if split > 0 {
            out.push(render(&line[..split]))
        }
        line.drain(..split);
        line.push(unit);
        while let Some(i) = line.iter().position(|s| !space(s)) {
            line.drain(..i);
            used = 0.;
            let mut k = 0;
            for s in &line {
                let w = measure(s);
                if k > 0 && used + w > max {
                    break;
                }
                used += w;
                k += 1
            }
            if k == line.len() {
                break;
            }
            out.push(render(&line[..k]));
            line.drain(..k);
        }
    }
    if !line.is_empty() {
        out.push(render(&line))
    }
    Ok(out)
}
