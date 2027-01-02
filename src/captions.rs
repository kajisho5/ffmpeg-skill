//! What caption reads and writes besides the picture (ffmpeg-skill's _ass_overlay SRT-markup
//! helpers, _common.asr's SRT reader and writer and its word timings, _common.wrap's
//! wrap_variants/fit_size, and _common.fonts' --fonts-dir face lookup), for cue text in printable
//! ASCII: a cue the port draws is refused before it reaches here when it holds anything else.

use crate::clock::parse_time;
use crate::py::repr;
use crate::state::{DieOpts, die, die_with, info, note, parse_py_float, parse_py_int};
use crate::text::wrap_text;
use serde_json::Value;

/// A cue: (start, end, text).
pub type Cue = (f64, f64, String);

// ---- SRT markup (_ass_overlay) ---------------------------------------------------------------

/// One markup tag _SRT_TAG_RE matches.
#[derive(Clone, Debug)]
pub enum Tag {
    /// <i> <b> <u> <s>, closing or not
    Simple { close: bool, name: char },
    /// <font ...attributes>
    Font(String),
    /// </font>
    FontClose,
    /// {\anN}
    An(u32),
}

/// Python's \s for a str pattern.
fn ws(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn skip_ws(s: &[char], mut i: usize) -> usize {
    while i < s.len() && ws(s[i]) {
        i += 1;
    }
    i
}

fn eat_ci(s: &[char], i: usize, word: &str) -> Option<usize> {
    let mut j = i;
    for w in word.chars() {
        if j >= s.len() || s[j].to_ascii_lowercase() != w {
            return None;
        }
        j += 1;
    }
    Some(j)
}

/// _SRT_TAG_RE.match(text, i): the tag at `i` and where it ends.
fn tag_at(s: &[char], i: usize) -> Option<(usize, Tag)> {
    if s[i] == '<' {
        // <\s*(/?)\s*(i|b|u|s)\s*>
        let mut j = skip_ws(s, i + 1);
        let close = j < s.len() && s[j] == '/';
        if close {
            j += 1;
        }
        j = skip_ws(s, j);
        if j < s.len() && "ibusIBUS".contains(s[j]) {
            let name = s[j].to_ascii_lowercase();
            let k = skip_ws(s, j + 1);
            if k < s.len() && s[k] == '>' {
                return Some((k + 1, Tag::Simple { close, name }));
            }
        }
        // <\s*font\b([^<>]*)>
        let j = skip_ws(s, i + 1);
        if let Some(k) = eat_ci(s, j, "font")
            && (k >= s.len() || !word_char(s[k]))
        {
            let mut m = k;
            while m < s.len() && s[m] != '<' && s[m] != '>' {
                m += 1;
            }
            if m < s.len() && s[m] == '>' {
                return Some((m + 1, Tag::Font(s[k..m].iter().collect())));
            }
        }
        // <\s*/\s*font\s*>
        let j = skip_ws(s, i + 1);
        if j < s.len() && s[j] == '/' {
            let j = skip_ws(s, j + 1);
            if let Some(k) = eat_ci(s, j, "font") {
                let k = skip_ws(s, k);
                if k < s.len() && s[k] == '>' {
                    return Some((k + 1, Tag::FontClose));
                }
            }
        }
        return None;
    }
    // \{\\an([1-9])\}
    if s[i] == '{'
        && i + 5 < s.len()
        && s[i + 1] == '\\'
        && s[i + 2].eq_ignore_ascii_case(&'a')
        && s[i + 3].eq_ignore_ascii_case(&'n')
        && ('1'..='9').contains(&s[i + 4])
        && s[i + 5] == '}'
    {
        return Some((i + 6, Tag::An(s[i + 4].to_digit(10).unwrap())));
    }
    None
}

/// srt_markup_tokens(text): (the tag, or None for text, piece) runs, in order.
pub fn markup_tokens(text: &str) -> Vec<(Option<Tag>, String)> {
    let s: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let (mut pos, mut i) = (0, 0);
    while i < s.len() {
        if let Some((end, tag)) = tag_at(&s, i) {
            if i > pos {
                out.push((None, s[pos..i].iter().collect()));
            }
            out.push((Some(tag), s[i..end].iter().collect()));
            pos = end;
            i = end;
        } else {
            i += 1;
        }
    }
    if pos < s.len() {
        out.push((None, s[pos..].iter().collect()));
    }
    out
}

/// strip_srt_markup(text): the words a viewer reads.
pub fn strip_markup(text: &str) -> String {
    markup_tokens(text)
        .into_iter()
        .filter(|(t, _)| t.is_none())
        .map(|(_, p)| p)
        .collect()
}

/// srt_alignment(text): the {\anN} a cue asks for.
pub fn srt_alignment(text: &str) -> Option<u32> {
    markup_tokens(text).into_iter().find_map(|(t, _)| match t {
        Some(Tag::An(n)) => Some(n),
        _ => None,
    })
}

/// piece.lstrip("< \t").startswith("/")
fn closing(piece: &str) -> bool {
    piece.trim_start_matches(['<', ' ', '\t']).starts_with('/')
}

fn tag_name(t: &Tag) -> char {
    match t {
        Tag::Simple { name, .. } => *name,
        _ => 'f',
    }
}

fn tag_name_str(t: &Tag) -> String {
    match t {
        Tag::Simple { name, .. } => name.to_string(),
        _ => "font".into(),
    }
}

const NAMED_COLORS: [(&str, &str); 20] = [
    ("white", "ffffff"),
    ("black", "000000"),
    ("red", "ff0000"),
    ("lime", "00ff00"),
    ("green", "008000"),
    ("blue", "0000ff"),
    ("yellow", "ffff00"),
    ("cyan", "00ffff"),
    ("aqua", "00ffff"),
    ("magenta", "ff00ff"),
    ("fuchsia", "ff00ff"),
    ("silver", "c0c0c0"),
    ("gray", "808080"),
    ("grey", "808080"),
    ("maroon", "800000"),
    ("olive", "808000"),
    ("navy", "000080"),
    ("purple", "800080"),
    ("teal", "008080"),
    ("orange", "ffa500"),
];

/// _font_colour(attrs): the `color=` of a <font> tag as an ASS colour.
fn font_colour(attrs: &str) -> Option<String> {
    let s: Vec<char> = attrs.chars().collect();
    let mut found = None;
    for i in 0..s.len() {
        if i > 0 && word_char(s[i - 1]) {
            continue;
        }
        let Some(j) = eat_ci(&s, i, "color") else {
            continue;
        };
        let j = skip_ws(&s, j);
        if j >= s.len() || s[j] != '=' {
            continue;
        }
        let mut j = skip_ws(&s, j + 1);
        if j < s.len() && (s[j] == '"' || s[j] == '\'') {
            j += 1;
        }
        let j = skip_ws(&s, j);
        let mut k = j;
        while k < s.len() && (s[k] == '#' || word_char(s[k])) {
            k += 1;
        }
        if k == j {
            continue;
        }
        found = Some(s[j..k].iter().collect::<String>());
        break;
    }
    let mut value = found?.to_lowercase();
    if let Some((_, hex)) = NAMED_COLORS.iter().find(|(n, _)| *n == value) {
        value = hex.to_string();
    }
    if let Some(rest) = value.strip_prefix("0x") {
        value = rest.to_string();
    }
    let value = value.trim_start_matches('#');
    if value.len() == 6
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        let up = value.to_uppercase();
        return Some(format!("&H{}{}{}&", &up[4..6], &up[2..4], &up[0..2]));
    }
    None
}

fn markup_to_ass(tag: &Tag, piece: &str, colours: &mut Vec<String>, colour: bool) -> String {
    let simple_or_an = matches!(tag, Tag::Simple { .. } | Tag::An(_));
    if !colour && !simple_or_an {
        return String::new();
    }
    match tag {
        Tag::Simple { close, name } => format!("{{\\{name}{}}}", if *close { 0 } else { 1 }),
        Tag::An(n) => format!("{{\\an{n}}}"),
        _ => {
            if closing(piece) {
                colours.pop();
                return match colours.last() {
                    Some(c) => format!("{{\\c{c}}}"),
                    None => "{\\c}".into(),
                };
            }
            let attrs = match tag {
                Tag::Font(a) => a.as_str(),
                _ => "",
            };
            let c = font_colour(attrs);
            let pushed = c
                .clone()
                .unwrap_or_else(|| colours.last().cloned().unwrap_or_default());
            colours.push(pushed);
            match c {
                Some(c) => format!("{{\\c{c}}}"),
                None => String::new(),
            }
        }
    }
}

/// ass_escape(text): braces escaped, line breaks as \N, a backslash before N n h { } parted.
pub fn ass_escape(text: &str) -> String {
    let s: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, ch) in s.iter().enumerate() {
        match ch {
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' => out.push_str("\\N"),
            '\\' => {
                if i + 1 < s.len() && "Nnh{}".contains(s[i + 1]) {
                    out.push_str("\\\u{200b}");
                } else {
                    out.push('\\');
                }
            }
            c => out.push(*c),
        }
    }
    out
}

/// ass_escape_markup(text, colour): SRT markup as ffmpeg's SRT reader styles it, the rest escaped.
pub fn ass_escape_markup(text: &str, colour: bool) -> String {
    let mut out = String::new();
    let mut colours: Vec<String> = vec![];
    for (tag, piece) in markup_tokens(text) {
        match tag {
            Some(t) => out.push_str(&markup_to_ass(&t, &piece, &mut colours, colour)),
            None => {
                let mut e = ass_escape(&piece);
                if e.ends_with('\\') {
                    e.push('\u{200b}');
                }
                out.push_str(&e);
            }
        }
    }
    out
}

fn is_space(c: char) -> bool {
    ws(c)
}

/// _empty_pair_splits(tokens)
fn empty_pair_splits(tokens: &[(Option<Tag>, String)]) -> Vec<(usize, usize)> {
    let mut splits: Vec<(usize, usize)> = vec![];
    let mut seen = 0usize;
    let mut open_here: Vec<char> = vec![];
    for (index, (tag, piece)) in tokens.iter().enumerate() {
        let Some(tag) = tag else {
            if !piece.chars().all(is_space) {
                seen += piece.chars().filter(|c| !is_space(*c)).count();
                open_here.clear();
            }
            continue;
        };
        if matches!(tag, Tag::An(_)) {
            continue;
        }
        let name = tag_name(tag);
        if closing(piece) {
            if let Some(k) = open_here.iter().rposition(|n| *n == name) {
                if !splits.iter().any(|(s, _)| *s == seen) {
                    splits.push((seen, index));
                }
                open_here.remove(k);
            }
        } else {
            open_here.push(name);
        }
    }
    splits
}

/// reinsert_srt_markup(marked, lines): `marked`'s markup put back into a wrap of its text.
pub fn reinsert_markup(marked: &str, lines: &[String]) -> Vec<String> {
    let tokens = markup_tokens(marked);
    if !tokens.iter().any(|(t, _)| t.is_some()) {
        return lines.to_vec();
    }
    let chars: Vec<Vec<char>> = lines.iter().map(|l| l.chars().collect()).collect();
    let slots: Vec<(usize, usize)> = chars
        .iter()
        .enumerate()
        .flat_map(|(li, l)| {
            l.iter()
                .enumerate()
                .filter(|(_, c)| !is_space(**c))
                .map(move |(ci, _)| (li, ci))
        })
        .collect();
    if slots.is_empty() {
        return lines.to_vec();
    }
    let split_at = empty_pair_splits(&tokens);
    let mut inserts: Vec<((usize, usize), Vec<String>)> = vec![];
    let mut seen = 0usize;
    for (index, (tag, piece)) in tokens.iter().enumerate() {
        if tag.is_none() {
            for ch in piece.chars() {
                if is_space(ch) {
                    continue;
                }
                if seen >= slots.len() || chars[slots[seen].0][slots[seen].1] != ch {
                    return lines.to_vec();
                }
                seen += 1;
            }
            continue;
        }
        let after_prev = (seen > 0).then(|| (slots[seen - 1].0, slots[seen - 1].1 + 1));
        let before_next = slots.get(seen).copied();
        let split = split_at.iter().find(|(s, _)| *s == seen).map(|x| x.1);
        let key = if let Some(split) = split {
            match (after_prev, before_next) {
                (None, _) | (_, None) => after_prev.or(before_next),
                (Some(a), Some(b)) if a.0 != b.0 => Some(b),
                (Some(a), Some(b)) => Some(if index < split { a } else { b }),
            }
        } else if (closing(piece) && after_prev.is_some()) || before_next.is_none() {
            after_prev
        } else {
            before_next
        };
        let key = key.unwrap();
        match inserts.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(piece.clone()),
            None => inserts.push((key, vec![piece.clone()])),
        }
    }
    if seen != slots.len() {
        return lines.to_vec();
    }
    let mut out = vec![];
    for (li, line) in chars.iter().enumerate() {
        let mut cols: Vec<usize> = inserts
            .iter()
            .filter(|((l, _), _)| *l == li)
            .map(|((_, c), _)| *c)
            .collect();
        cols.sort();
        let mut built = String::new();
        let mut last = 0;
        for ci in cols {
            built.extend(&line[last..ci]);
            for p in &inserts.iter().find(|(k, _)| *k == (li, ci)).unwrap().1 {
                built.push_str(p);
            }
            last = ci;
        }
        built.extend(&line[last..]);
        out.push(built);
    }
    out
}

/// carry_srt_markup(chunks): each piece of a split cue made to stand alone.
pub fn carry_markup(chunks: &[String]) -> Vec<String> {
    let mut out = vec![];
    let mut carried: Vec<(Tag, String)> = vec![];
    let align = chunks.iter().find_map(|c| srt_alignment(c));
    for chunk in chunks {
        let mut lead: String = carried.iter().map(|(_, p)| p.as_str()).collect();
        if let Some(a) = align
            && srt_alignment(chunk).is_none()
        {
            lead = format!("{{\\an{a}}}{lead}");
        }
        let mut opened = carried.clone();
        for (tag, piece) in markup_tokens(chunk) {
            let Some(tag) = tag else { continue };
            if matches!(tag, Tag::An(_)) {
                continue;
            }
            if closing(&piece) {
                let name = tag_name(&tag);
                if let Some(k) = opened.iter().rposition(|(t, _)| tag_name(t) == name) {
                    opened.remove(k);
                }
            } else {
                opened.push((tag, piece));
            }
        }
        let tail: String = opened
            .iter()
            .rev()
            .map(|(t, _)| format!("</{}>", tag_name_str(t)))
            .collect();
        out.push(format!("{lead}{chunk}{tail}"));
        carried = opened;
    }
    out
}

/// SRT_HIDDEN_BRACES_RE.search(text): a `{...}` ffmpeg's SRT reader hands libass as an override.
pub fn hidden_braces(text: &str) -> bool {
    let s: Vec<char> = text.chars().collect();
    for i in 0..s.len() {
        if s[i] != '{' || (i > 0 && s[i - 1] == '\\') {
            continue;
        }
        if i + 1 < s.len() && s[i + 1] == '\\' {
            continue;
        }
        if i + 2 < s.len() && "CcFfoPSsYy".contains(s[i + 1]) && s[i + 2] == ':' {
            continue;
        }
        let mut j = i + 1;
        while j < s.len() && s[j] != '{' && s[j] != '}' {
            j += 1;
        }
        if j < s.len() && s[j] == '}' {
            return true;
        }
    }
    false
}

/// re.sub(r"\{[^}]*\}", "", text)
pub fn strip_override_blocks(text: &str) -> String {
    let s: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == '{'
            && let Some(k) = s[i + 1..].iter().position(|c| *c == '}')
        {
            i += k + 2;
            continue;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// ass_color(hex, alpha): &HAABBGGRR, or the refusal caption.py gives a colour that is not one.
pub fn ass_color(hex_rgb: &str, alpha: u32) -> String {
    let h = hex_rgb.trim_start_matches('#');
    if h.chars().count() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        die(format!(
            "colour must be six hex digits RRGGBB, got '{hex_rgb}'"
        ));
    }
    format!("&H{alpha:02X}{}{}{}", &h[4..6], &h[2..4], &h[0..2]).to_uppercase()
}

/// One character stands in drawn text where an emoji was, until the gap for its picture is written.
pub const EMOJI_SENTINEL: char = '\u{E000}';

/// ass_base_encoding(texts): -1 lets libass find the direction of an event that has right-to-left
/// text.
pub fn ass_base_encoding<'a>(texts: impl IntoIterator<Item = &'a str>) -> i32 {
    let back = |t: &str| t.chars().any(crate::chars::right_to_left);
    if texts.into_iter().any(back) { -1 } else { 1 }
}

/// emoji_placeholder(box_px, back_alpha): the override that keeps `box_px` free and draws nothing:
/// a hidden character of no width with that much space after it. Text on a box keeps its box there.
pub fn emoji_placeholder(box_px: f64, back_alpha: u32, boxed: bool) -> String {
    if boxed {
        return format!("{{\\1a&HFF&\\fsp{box_px:.1}}}\u{200b}{{\\1a&H00&\\fsp0}}");
    }
    format!(
        "{{\\alpha&HFF&\\fsp{box_px:.1}}}\u{200b}{{\\alpha&H00&\\4a&H{:02X}&\\fsp0}}",
        back_alpha & 0xFF
    )
}

/// ass_font_name(name): no `, : \ '` and no control characters.
pub fn ass_font_name(name: &str) -> String {
    name.chars()
        .filter(|c| !((*c as u32) < 0x20 || *c == '\x7f' || ",:\\'".contains(*c)))
        .collect()
}

// ---- times -----------------------------------------------------------------------------------

/// A cue's time in the units of its file, to the nearest.
pub fn py_round(x: f64) -> i128 {
    if !x.is_finite() {
        crate::state::die("a cue's time is past what can be counted");
    }
    x.round_ties_even() as i128
}

/// fmt_srt_time(seconds): hh:mm:ss,mmm
pub fn fmt_srt_time(seconds: f64) -> String {
    let s = if seconds < 0.0 { 0.0 } else { seconds };
    let ms = py_round(s * 1000.0);
    let (h, rem) = (ms.div_euclid(3_600_000), ms.rem_euclid(3_600_000));
    let (m, rem) = (rem.div_euclid(60_000), rem.rem_euclid(60_000));
    let (sec, ms) = (rem.div_euclid(1000), rem.rem_euclid(1000));
    format!("{h:02}:{m:02}:{sec:02},{ms:03}")
}

/// os.path.splitext(p)[0]
pub fn splitext_root(p: &str) -> String {
    p[..p.len() - crate::os::ext_of(p).len()].to_string()
}

// ---- SRT files (_common.asr) -----------------------------------------------------------------

/// _SRT_CUE_SHAPE: ^\s*\d+:\d+[\d:.,]*\s*-->\s*\d+:\d+[\d:.,]*(\s|$) -- no backtracking
/// changes where any part of it ends: the class holds no space and no '-'.
pub(crate) fn cue_shape(line: &str, digit: fn(char) -> bool) -> bool {
    let s: Vec<char> = line.chars().collect();
    let n = s.len();
    let clock = |i: usize| -> Option<usize> {
        let mut j = i;
        while j < n && digit(s[j]) {
            j += 1;
        }
        if j == i || j >= n || s[j] != ':' {
            return None;
        }
        let k0 = j + 1;
        let mut k = k0;
        while k < n && digit(s[k]) {
            k += 1;
        }
        if k == k0 {
            return None;
        }
        while k < n && (digit(s[k]) || ":.,".contains(s[k])) {
            k += 1;
        }
        Some(k)
    };
    let Some(e) = clock(skip_ws(&s, 0)) else {
        return false;
    };
    let j = skip_ws(&s, e);
    if !s[j..].starts_with(&['-', '-', '>']) {
        return false;
    }
    match clock(skip_ws(&s, j + 3)) {
        Some(f) => f == n || ws(s[f]),
        None => false,
    }
}

/// srt_blocks(text): (timing line, text lines) of every cue.
pub fn srt_blocks(text: &str) -> Vec<(String, Vec<String>)> {
    blocks_with_ids(text, &mut vec![])
}
fn blocks_with_ids(text: &str, ids: &mut Vec<Option<String>>) -> Vec<(String, Vec<String>)> {
    let mut out = vec![];
    for run in split_blank_runs(text) {
        let lines: Vec<&str> = run.split('\n').filter(|l| !l.chars().all(ws)).collect();
        let Some(first) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        ids.push(
            first
                .checked_sub(1)
                .map(|i| lines[i].trim().to_owned())
                .filter(|s| s != "WEBVTT"),
        );
        let mut timing = lines[first].to_string();
        let mut body: Vec<String> = vec![];
        for ln in &lines[first + 1..] {
            if cue_shape(ln, |c| c.is_ascii_digit()) {
                if let Some(last) = body.last()
                    && {
                        let t = last.trim_matches(ws);
                        !t.is_empty() && t.chars().all(|c| c.is_ascii_digit())
                    }
                {
                    ids.push(body.pop());
                } else {
                    ids.push(None);
                }
                out.push((std::mem::take(&mut timing), std::mem::take(&mut body)));
                timing = ln.to_string();
            } else {
                body.push(ln.to_string());
            }
        }
        out.push((timing, body));
    }
    out
}

/// re.split(r"\n\s*\n", text)
fn split_blank_runs(text: &str) -> Vec<String> {
    let s: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut start = 0;
    let mut i = 0;
    while i < s.len() {
        if s[i] == '\n' {
            let mut j = i + 1;
            while j < s.len() && ws(s[j]) {
                j += 1;
            }
            if let Some(k) = (i + 1..j).rev().find(|&k| s[k] == '\n') {
                out.push(s[start..i].iter().collect());
                start = k + 1;
                i = k + 1;
                continue;
            }
        }
        i += 1;
    }
    out.push(s[start..].iter().collect());
    out
}

/// srt_timing_times(line): the start and end tokens of a timing line.
pub fn srt_timing_times(line: &str) -> (String, String) {
    let (a, b) = match line.split_once("-->") {
        Some((a, b)) => (a, b),
        None => (line, ""),
    };
    (
        a.trim_matches(ws).to_string(),
        b.split(ws)
            .find(|w| !w.is_empty())
            .unwrap_or("")
            .to_string(),
    )
}

/// srt_file_blocks(path): the text and srt_blocks() of the SRT at `path`, a timing line in
/// digits other than 0-9 refused.
pub fn srt_file_blocks(path: &str) -> (String, Vec<(String, Vec<String>)>) {
    checked_blocks(path, &mut vec![])
}
fn checked_blocks(
    path: &str,
    ids: &mut Vec<Option<String>>,
) -> (String, Vec<(String, Vec<String>)>) {
    let source = crate::analysis::read_text_or_die(path, "--srt");
    let blocks = blocks_with_ids(&source, ids);
    for (times, body) in &blocks {
        let (a, b) = srt_timing_times(times);
        let odd = |c: char| c.is_numeric() && !c.is_ascii();
        let bad = if format!("{a}{b}").chars().any(odd) {
            Some(times.clone())
        } else {
            body.iter()
                .find(|ln| cue_shape(ln, |c| c.is_numeric()))
                .cloned()
        };
        if let Some(bad) = bad {
            die_with(
                "input",
                format!(
                    "{path}: the timing line {} is not written in the digits 0-9, the only ones ffmpeg's SRT reader takes",
                    repr(bad.trim_matches(ws))
                ),
                DieOpts {
                    hint: Some(
                        "write the times in ASCII digits: 00:00:01,000 --> 00:00:02,000".into(),
                    ),
                    ..Default::default()
                },
            );
        }
    }
    (source, blocks)
}

/// _VTT_INLINE.sub("", text)
/// The characters WebVTT writes by name; `&` last, so that `&amp;lt;` stays `&lt;`.
fn vtt_characters(text: &str) -> String {
    [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&nbsp;", "\u{a0}"),
        ("&lrm;", "\u{200e}"),
        ("&rlm;", "\u{200f}"),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(text.to_string(), |t, (name, c)| t.replace(name, c))
}

fn strip_vtt_inline(text: &str) -> String {
    let s: Vec<char> = text.chars().collect();
    let n = s.len();
    let d = |i: usize| i < n && s[i].is_ascii_digit();
    let stamp = |i: usize| -> Option<usize> {
        // <\d{1,2}:\d{2}(?::\d{2})?\.\d{3}>
        let mut j = i + 1;
        let k = j;
        while d(j) && j - k < 2 {
            j += 1;
        }
        if j == k || j >= n || s[j] != ':' {
            return None;
        }
        j += 1;
        if !(d(j) && d(j + 1)) {
            return None;
        }
        j += 2;
        if j < n && s[j] == ':' && d(j + 1) && d(j + 2) {
            let save = j;
            let t = j + 3;
            if t < n && s[t] == '.' {
                j = t;
            } else {
                j = save;
            }
        }
        if j >= n || s[j] != '.' {
            return None;
        }
        j += 1;
        if !(d(j) && d(j + 1) && d(j + 2)) {
            return None;
        }
        j += 3;
        (j < n && s[j] == '>').then_some(j + 1)
    };
    let span = |i: usize| -> Option<usize> {
        // </?(?:c|v|lang)(?:[.\s][^>]*)?>
        let mut j = i + 1;
        if j < n && s[j] == '/' {
            j += 1;
        }
        let names: [&[char]; 3] = [&['c'], &['v'], &['l', 'a', 'n', 'g']];
        for name in names {
            if j + name.len() <= n && &s[j..j + name.len()] == name {
                let k = j + name.len();
                if k < n && s[k] == '>' {
                    return Some(k + 1);
                }
                if k < n && (s[k] == '.' || ws(s[k])) {
                    let mut m = k + 1;
                    while m < n && s[m] != '>' {
                        m += 1;
                    }
                    if m < n {
                        return Some(m + 1);
                    }
                }
            }
        }
        None
    };
    let mut out = String::new();
    let mut i = 0;
    while i < n {
        if s[i] == '<'
            && let Some(e) = stamp(i).or_else(|| span(i))
        {
            i = e;
            continue;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// str.strip()
pub fn pystrip(s: &str) -> &str {
    s.trim_matches(ws)
}

/// parse_srt(path): every cue of an SRT or WebVTT file.
pub fn parse_srt(path: &str) -> Vec<Cue> {
    parse_srt_with_ids(path).0
}

/// Parsed cues and their optional SRT numbers or WebVTT identifiers in file order.
pub fn parse_srt_with_ids(path: &str) -> (Vec<Cue>, Vec<Option<String>>) {
    let mut ids = vec![];
    let (source, blocks) = checked_blocks(path, &mut ids);
    let vtt = source
        .trim_start_matches(ws)
        .to_uppercase()
        .starts_with("WEBVTT");
    let mut cues = vec![];
    for (times, body) in &blocks {
        let (a, b) = srt_timing_times(times);
        let mut text = pystrip(&body.join("\n")).to_string();
        if vtt {
            text = pystrip(&vtt_characters(&strip_vtt_inline(&text))).to_string();
        }
        let s = parse_time(&a, None, false);
        let e = s.and_then(|s| parse_time(&b, None, false).map(|e| (s, e)));
        match e {
            Ok((s, e)) => cues.push((s, e, text)),
            Err(err) => die_with(
                "input",
                format!(
                    "{path}: cannot read the timing line {}: {}",
                    repr(pystrip(times)),
                    err.text()
                ),
                DieOpts::default(),
            ),
        }
    }
    if cues.is_empty() {
        die_with(
            "input",
            format!("no cues found in {path}"),
            DieOpts::default(),
        );
    }
    (cues, ids)
}

/// write_srt(cues, path)
pub fn write_srt(cues: &[Cue], path: &str) {
    crate::analysis::write_sidecar(path, &srt_text(cues));
}

/// Cues as an SRT file has them.
pub fn srt_text(cues: &[Cue]) -> String {
    let mut text = String::new();
    for (i, (s, e, t)) in cues.iter().enumerate() {
        let t: Vec<&str> = t.split('\n').filter(|l| !l.chars().all(ws)).collect();
        text.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            fmt_srt_time(*s),
            fmt_srt_time(*e),
            t.join("\n")
        ));
    }
    text
}

/// The cues of a text somebody wrote or changed, and everything in it that is no cue: where
/// [`srt_blocks`] passes over what it cannot read, this says what and in which line.
pub fn strict_cues(text: &str) -> (Vec<Cue>, Vec<String>) {
    let (mut cues, mut odd) = (vec![], vec![]);
    let mut block: Vec<(usize, &str)> = vec![];
    for (i, line) in text.lines().chain([""]).enumerate() {
        if !line.trim().is_empty() {
            block.push((i + 1, line.trim()));
        } else if !block.is_empty() {
            read_block(&std::mem::take(&mut block), &mut cues, &mut odd);
        }
    }
    (cues, odd)
}

fn read_block(block: &[(usize, &str)], cues: &mut Vec<Cue>, odd: &mut Vec<String>) {
    let number = |l: &str| l.chars().all(|c| c.is_ascii_digit());
    let quoted = |l: &str| {
        let short: String = l.chars().take(40).collect();
        repr(&short)
    };
    let times: Vec<usize> = (0..block.len())
        .filter(|i| block[*i].1.contains("-->"))
        .collect();
    let Some(first) = times.first() else {
        // what a WebVTT file has besides its cues
        let word = block[0].1.split([' ', ':']).next().unwrap_or("");
        if !["WEBVTT", "NOTE", "STYLE", "REGION"].contains(&word) {
            odd.push(format!(
                "line {}, {}, has no time",
                block[0].0,
                quoted(block[0].1)
            ));
        }
        return;
    };
    if *first > 1 || *first == 1 && !number(block[0].1) {
        odd.push(format!(
            "line {}, {}, stands before its time",
            block[0].0,
            quoted(block[0].1)
        ));
    }
    for (k, at) in times.iter().enumerate() {
        let next = times.get(k + 1).copied();
        let mut body: Vec<&str> = block[at + 1..next.unwrap_or(block.len())]
            .iter()
            .map(|l| l.1)
            .collect();
        if next.is_some() && body.last().is_some_and(|l| number(l)) {
            body.pop();
        }
        let (a, b) = srt_timing_times(block[*at].1);
        match (parse_time(&a, None, false), parse_time(&b, None, false)) {
            (Ok(a), Ok(b)) => cues.push((a, b, body.join("\n"))),
            _ => odd.push(format!(
                "the time in line {}, {}, cannot be read",
                block[*at].0,
                quoted(block[*at].1)
            )),
        }
    }
}

/// float(v), or None where Python raises
pub fn py_float(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => parse_py_float(s),
        _ => None,
    }
}

/// whisper_word_timings(srt_path): word timings from a whisper JSON next to the SRT.
pub fn whisper_word_timings(srt_path: Option<&str>) -> Vec<Cue> {
    let Some(srt) = srt_path.filter(|p| !p.is_empty()) else {
        return vec![];
    };
    let stem = splitext_root(srt);
    for cand in [format!("{stem}.words.json"), format!("{stem}.json")] {
        if !std::path::Path::new(&cand).exists() {
            // once it is there the captions are others
            crate::cache::noticed(&cand);
            continue;
        }
        crate::bounds::refuse_input_outside(&cand);
        let text = std::fs::read(&cand)
            .ok()
            .and_then(|b| String::from_utf8(b).ok());
        let data = text.and_then(|t| crate::pyjson::parse_written(&t).ok());
        let data = data.unwrap_or(Value::Null);
        let said = data
            .is_object()
            .then(|| crate::words::transcript(&data).words);
        let mut words: Vec<Cue> = said
            .unwrap_or_default()
            .into_iter()
            .map(|w| (w.start, w.end, pystrip(&w.word).to_string()))
            .filter(|w| !w.2.is_empty() && w.0.is_finite() && w.1.is_finite())
            .collect();
        if !words.is_empty() {
            info(&format!(
                "karaoke: word timings from {} ({} words)",
                crate::runner::basename(&cand),
                words.len()
            ));
            words.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap()
                    .then(a.1.partial_cmp(&b.1).unwrap())
                    .then(a.2.cmp(&b.2))
            });
            return words;
        }
        note(format!(
            "karaoke: {}, beside the SRT, holds no word timings",
            crate::runner::basename(&cand)
        ));
    }
    vec![]
}

// ---- wrap and fit (_common.wrap) -------------------------------------------------------------

/// wrap_variants(text, max_em, mode=, lang=, slice_overlong=True, sliced=): (wrapped, greedy,
/// measured) for one cue.
pub fn wrap_variants(
    text: &str,
    max_em: f64,
    mode: &str,
    lang: Option<&str>,
    sliced: &mut Vec<usize>,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let [wrapped, greedy, measured] =
        crate::text::wrap_variants(text, max_em, mode, lang, true, sliced);
    (wrapped, greedy, measured)
}

pub const ASS_SCRIPT_HEIGHT: f64 = 288.0;
pub const MIN_CAPTION_FRACTION: f64 = 0.045;

/// ass_units(fraction): a fraction of the frame height in caption --size/--margin units.
pub fn ass_units(fraction: f64) -> i64 {
    crate::py::round_int(fraction * ASS_SCRIPT_HEIGHT)
}

/// line_em_for_size(size, play_w, play_h, safe_fraction=)
pub fn line_em_for_size(size: f64, play_w: i64, play_h: i64, safe: f64) -> Option<f64> {
    if play_w == 0 || play_h == 0 || size == 0.0 {
        return None;
    }
    let px = size * play_h as f64 / ASS_SCRIPT_HEIGHT;
    if px <= 0.0 {
        return None;
    }
    Some((play_w as f64 * safe) / px)
}

/// fit_size()'s answer.
pub struct Fit {
    pub size: i64,
    pub shrunk: usize,
    pub fits: bool,
    pub per_cue: Vec<i64>,
}

/// fit_size(texts, size=, min_size=, max_lines=, play_w=, play_h=, safe_fraction=, mode=, lang=,
/// scope=): the largest size in [floor, size] at which every cue wraps to max_lines.
#[allow(clippy::too_many_arguments)]
pub fn fit_size(
    texts: &[String],
    size: i64,
    min_size: i64,
    max_lines: i64,
    play_w: i64,
    play_h: i64,
    safe: f64,
    mode: &str,
    lang: Option<&str>,
    scope: &str,
) -> Fit {
    let texts: Vec<Option<&String>> = texts
        .iter()
        .map(|t| (!t.is_empty() && !t.chars().all(ws)).then_some(t))
        .collect();
    let measurable: Vec<&String> = texts.iter().flatten().copied().collect();
    let requested = size;
    let floor = min_size.min(requested).max(1);
    let mut result = Fit {
        size: requested,
        shrunk: 0,
        fits: true,
        per_cue: vec![],
    };
    let em_at = |sz: i64| line_em_for_size(sz as f64, play_w, play_h, safe);
    if measurable.is_empty() || em_at(requested).is_none() || max_lines < 1 {
        return result;
    }
    let lines_at = |t: &str, sz: i64| -> i64 {
        match em_at(sz) {
            None => 1,
            Some(em) => wrap_text(t, em, mode, lang, false, &mut vec![]).len() as i64,
        }
    };
    result.shrunk = measurable
        .iter()
        .filter(|t| lines_at(t, requested) > max_lines)
        .count();
    let best_for = |subset: &[&String]| -> (i64, bool) {
        let mut sz = requested;
        while sz >= floor {
            if subset.iter().all(|t| lines_at(t, sz) <= max_lines) {
                return (sz, true);
            }
            sz -= 1;
        }
        (
            floor,
            subset.iter().all(|t| lines_at(t, floor) <= max_lines),
        )
    };
    if scope == "cue" {
        let mut fits_all = true;
        let mut sized = vec![];
        for t in &texts {
            match t {
                None => result.per_cue.push(requested),
                Some(t) => {
                    let (sz, ok) = best_for(&[*t]);
                    result.per_cue.push(sz);
                    sized.push(sz);
                    fits_all = fits_all && ok;
                }
            }
        }
        result.size = sized.into_iter().min().unwrap_or(requested);
        result.fits = fits_all;
    } else {
        let (sz, ok) = best_for(&measurable);
        result.size = sz;
        result.fits = ok;
    }
    result
}

// ---- a --fonts-dir face (_common.fonts.fonts_dir_face) ---------------------------------------

fn be16(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(*d.get(at)?) << 8 | u32::from(*d.get(at + 1)?))
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    Some(be16(d, at)? << 16 | be16(d, at + 2)?)
}

/// _sfnt_names(path, index): (families, full names, usWeightClass) of a face, as libass reads
/// them.
type SfntNames = (Vec<String>, Vec<String>, Option<i64>);

fn sfnt_names(path: &str, index: u32) -> Option<SfntNames> {
    let data = std::fs::read(path).ok()?;
    let mut base = 0usize;
    if data.get(..4)? == b"ttcf" {
        base = be32(&data, 12 + 4 * index as usize)? as usize;
    } else if index != 0 {
        return None;
    }
    let magic = data.get(base..base + 4)?;
    if !(magic == b"\x00\x01\x00\x00" || magic == b"OTTO" || magic == b"true") {
        return None;
    }
    let num = be16(&data, base + 4)? as usize;
    let mut tables: Vec<([u8; 4], usize)> = vec![];
    for i in 0..num {
        let at = base + 12 + 16 * i;
        let tag: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        let off = be32(&data, at + 8)? as usize;
        be32(&data, at + 12)?;
        match tables.iter_mut().find(|(t, _)| *t == tag) {
            Some(e) => e.1 = off,
            None => tables.push((tag, off)),
        }
    }
    let off = tables.iter().find(|(t, _)| t == b"name")?.1;
    let count = be16(&data, off + 2)? as usize;
    let str_off = be16(&data, off + 4)? as usize;
    let (mut families, mut fullnames) = (vec![], vec![]);
    for i in 0..count {
        let at = off + 6 + 12 * i;
        let pid = be16(&data, at)?;
        let nid = be16(&data, at + 6)?;
        let length = be16(&data, at + 8)? as usize;
        let noff = be16(&data, at + 10)? as usize;
        if pid != 3 || !(nid == 1 || nid == 4) {
            continue;
        }
        let start = off + str_off + noff;
        let raw = data
            .get(start..(start + length).min(data.len()))
            .unwrap_or(&[]);
        let units: Vec<u16> = raw
            .chunks(2)
            .map(|c| {
                if c.len() == 2 {
                    u16::from_be_bytes([c[0], c[1]])
                } else {
                    0xfffd
                }
            })
            .collect();
        let name = String::from_utf16_lossy(&units);
        let name = pystrip(&name).to_string();
        if !name.is_empty() {
            if nid == 1 {
                families.push(name);
            } else {
                fullnames.push(name);
            }
        }
    }
    let mut weight = None;
    if let Some((_, os2)) = tables.iter().find(|(t, _)| t == b"OS/2") {
        let w = i64::from(be16(&data, os2 + 4)?);
        weight = if (1..=9).contains(&w) {
            Some(w * 100)
        } else if w == 0 {
            None
        } else {
            Some(w)
        };
    }
    Some((families, fullnames, weight))
}

/// The files of a folder of fonts, by name; None where it cannot be read.
pub fn font_files(dir: &str) -> Option<Vec<String>> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let p = crate::py::path_join(dir, &name);
            (!name.starts_with('.') && std::path::Path::new(&p).is_file()).then_some(p)
        })
        .collect();
    files.sort();
    Some(files)
}

/// fonts_dir_face(fonts_dir, family, bold): (file, found) for `family` in `fonts_dir`.
pub fn fonts_dir_face(fonts_dir: &str, family: &str, bold: bool) -> (Option<String>, Option<bool>) {
    let (face, found) = fonts_dir_face_index(fonts_dir, family, bold);
    (face.map(|f| f.0), found)
}

/// A face as fontconfig names it: its file and its number there.
type FaceAt = (String, u32);

/// _fonts_dir_face(): the face, and whether the folder has the family.
pub fn fonts_dir_face_index(
    fonts_dir: &str,
    family: &str,
    bold: bool,
) -> (Option<FaceAt>, Option<bool>) {
    let Some(exe) = crate::runner::which("fc-scan") else {
        return (None, None);
    };
    if fonts_dir.is_empty() || !std::path::Path::new(fonts_dir).is_dir() {
        return (None, None);
    }
    let Some(files) = font_files(fonts_dir) else {
        return (None, None);
    };
    let fmt = "%{file}\t%{index}\t%{family}\t%{postscriptname}\t%{fontformat}\t%{weight}\t%{slant}\t%{fullname}\t%{outline}\n";
    let mut lines: Vec<String> = vec![];
    for chunk in files.chunks(200) {
        let Ok(out) = std::process::Command::new(&exe)
            .arg("--format")
            .arg(fmt)
            .args(chunk)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        else {
            return (None, None);
        };
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() && !pystrip(&text).is_empty() {
            return (None, None);
        }
        lines.extend(
            crate::analysis::py_splitlines(&text)
                .iter()
                .map(|s| s.to_string()),
        );
    }
    let wanted = pystrip(family).to_lowercase();
    let want_weight = if bold { 700 } else { 400 };
    let (mut exact, mut named, mut other_styles) = (vec![], vec![], false);
    for line in &lines {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() < 9
            || !["true", "false"].contains(&pystrip(cells[8]).to_lowercase().as_str())
        {
            return (None, None);
        }
        if cells[0].is_empty() || pystrip(cells[8]).to_lowercase() != "true" {
            continue;
        }
        let (path, index, fc_family, psname, fontformat, fc_weight, slant, fc_full) = (
            cells[0], cells[1], cells[2], cells[3], cells[4], cells[5], cells[6], cells[7],
        );
        let index = if index.is_empty() {
            0
        } else {
            match parse_py_int(index) {
                Some(i) => i,
                None => continue,
            }
        };
        if index >> 16 != 0 {
            continue;
        }
        let read = sfnt_names(path, index as u32);
        let (mut families, fullnames, mut weight) = match read {
            Some((f, n, w)) => (f, Some(n), w),
            None => (vec![], None, None),
        };
        if families.is_empty() {
            families = fc_family.split(',').take(1).map(str::to_string).collect();
        }
        let fullnames: Vec<String> = match fullnames {
            Some(n) => n,
            None => fc_full.split(',').map(str::to_string).collect(),
        };
        if weight.is_none() {
            let w = if fc_weight.is_empty() {
                Some(80.0)
            } else {
                parse_py_float(fc_weight)
            };
            weight = match w {
                Some(w) if w.is_finite() => match w.trunc() as i64 {
                    80 => Some(400),
                    200 => Some(700),
                    _ => None,
                },
                _ => None,
            };
        }
        if !wanted.is_empty() && families.iter().any(|n| pystrip(n).to_lowercase() == wanted) {
            let s = pystrip(if slant.is_empty() { "0" } else { slant });
            let upright = s.is_empty() || s == "0";
            if upright && weight == Some(want_weight) {
                exact.push((path.to_string(), index as u32));
            } else {
                other_styles = true;
            }
            continue;
        }
        let names: Vec<String> = if ["CFF", "Type 1", "CID Type 1"].contains(&fontformat) {
            vec![pystrip(psname).to_lowercase()]
        } else {
            fullnames
                .iter()
                .map(|n| pystrip(n).to_lowercase())
                .collect()
        };
        if !wanted.is_empty() && names.contains(&wanted) {
            named.push((path.to_string(), index as u32));
        }
    }
    if let Some(f) = named.first().or(exact.first()) {
        return (Some(f.clone()), Some(true));
    }
    (None, Some(other_styles))
}
