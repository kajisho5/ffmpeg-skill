//! Words with their times, as a transcript carries them: read from the JSON a whisper program writes,
//! the filler words among them, the words `--word-segments` and `--find` name, and where the sound of a
//! word begins (_common.words, _common.decision).

use crate::analysis::{decode_pcm_mono_at, read_text_or_die};
use crate::captions::{py_float, pystrip};
use crate::chars::{casefold, category};
use crate::py::{py_str, repr};
use crate::pyjson::parse_written;
use crate::round_to;
use crate::state::{die, parse_py_int};
use serde_json::{Map, Value, json};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq)]
pub struct Timed {
    pub word: String,
    pub start: f64,
    pub end: f64,
    pub confidence: Option<f64>,
}

/// What a transcript holds.
#[derive(Debug, Default)]
pub struct Transcript {
    pub words: Vec<Timed>,
    /// Whether it has segments, with or without words in them.
    pub segments: bool,
    /// The words that carry no time.
    pub untimed: Vec<String>,
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The objects of a list; anything else is none.
fn dicts(v: Option<&Value>) -> impl Iterator<Item = &Map<String, Value>> {
    let list = v.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    list.iter().filter_map(Value::as_object)
}

/// `str(w.get("word") or w.get("text") or "")`
fn said_by(w: &Map<String, Value>) -> String {
    let named = ["word", "text"].into_iter().filter_map(|k| w.get(k));
    named
        .into_iter()
        .find(|v| truthy(v))
        .map_or(String::new(), py_str)
}

/// Every word of a whisper JSON, `{"words": []}`, `{"segments": [{"words": []}]}`, a bare list, or what
/// whisper.cpp writes with --output-json-full.
pub fn transcript(data: &Value) -> Transcript {
    let mut out = Transcript::default();
    let mut raw: Vec<&Map<String, Value>> = vec![];
    match data {
        Value::Object(o) => {
            raw.extend(dicts(o.get("words")));
            for seg in dicts(o.get("segments")) {
                out.segments = true;
                raw.extend(dicts(seg.get("words")));
            }
        }
        Value::Array(_) => raw.extend(dicts(Some(data))),
        _ => {}
    }
    for w in raw {
        let at = |k: &str| w.get(k).and_then(py_float);
        match (at("start"), at("end")) {
            (Some(start), Some(end)) => out.words.push(Timed {
                word: said_by(w),
                start,
                end,
                confidence: w
                    .get("probability")
                    .filter(|v| v.is_number() || v.is_boolean())
                    .and_then(py_float),
            }),
            _ => out.untimed.push(said_by(w)),
        }
    }
    if out.words.is_empty() {
        out.words = parakeet(data);
    }
    if out.words.is_empty()
        && let Some(list) = data.get("transcription").and_then(Value::as_array)
    {
        out.words = whisper_cpp(data);
        out.segments |= !list.is_empty();
    }
    out
}

/// What parakeet-mlx writes with --output-format json: pieces of words, times in seconds. One with a space
/// before it begins a word, and so does the one after a piece that is only a space.
fn parakeet(data: &Value) -> Vec<Timed> {
    let mut out: Vec<Timed> = vec![];
    for sentence in dicts(data.get("sentences")) {
        let mut begins = true;
        for piece in dicts(sentence.get("tokens")) {
            let text = piece.get("text").map_or(String::new(), py_str);
            let at = |k: &str| piece.get(k).and_then(py_float);
            let (Some(start), Some(end)) = (at("start"), at("end")) else {
                continue;
            };
            let word = pystrip(&text);
            if word.is_empty() {
                begins = true;
                continue;
            }
            match out.last_mut() {
                Some(w) if !begins && !text.starts_with(' ') => {
                    w.word.push_str(&text);
                    w.end = end;
                }
                _ => out.push(Timed {
                    word: word.to_string(),
                    start,
                    end,
                    confidence: None,
                }),
            }
            begins = false;
        }
    }
    out
}

/// What whisper.cpp writes with --output-json-full: its tokens, with offsets in milliseconds. One
/// without a space before it goes on with the word before; between two whole characters of a script
/// written without spaces the tokens stay apart.
pub fn whisper_cpp(data: &Value) -> Vec<Timed> {
    let mut out: Vec<Timed> = vec![];
    for seg in dicts(data.get("transcription")) {
        for tok in dicts(seg.get("tokens")) {
            let text = tok.get("text").filter(|v| truthy(v));
            let text = text.map_or(String::new(), py_str);
            if pystrip(&text).is_empty() || pystrip(&text).starts_with("[_") {
                continue;
            }
            let at = |k: &str| tok.get("offsets").and_then(|o| o.get(k).and_then(py_float));
            let (Some(from), Some(to)) = (at("from"), at("to")) else {
                continue;
            };
            let glued = out.last().is_some_and(|w| {
                let prev = &w.word;
                let core = prev.trim_end_matches(punctuation).chars().next_back();
                let next = pystrip(&text).chars().next();
                let whole = !prev.ends_with('\u{fffd}') && !text.contains('\u{fffd}');
                let apart = core.is_some_and(unspaced) && next.is_some_and(unspaced) && whole;
                !text.starts_with(' ') && !apart
            });
            match out.last_mut().filter(|_| glued) {
                Some(w) => {
                    w.word.push_str(&text);
                    w.end = to / 1000.0;
                }
                None => out.push(Timed {
                    word: pystrip(&text).to_string(),
                    start: from / 1000.0,
                    end: to / 1000.0,
                    confidence: None,
                }),
            }
        }
    }
    out.retain(|w| !pystrip(&w.word).is_empty());
    out
}

/// decision._unspaced_script(): a character of a script written without spaces between words.
fn unspaced(c: char) -> bool {
    matches!(u32::from(c),
        0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF | 0x3040..=0x30FF | 0x31F0..=0x31FF
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x323AF)
}

fn punctuation(c: char) -> bool {
    category(c).starts_with('P')
}

/// The JSON of a transcript the caller names with `flag`.
pub fn read(path: &str, flag: &str) -> Value {
    parse_written(&read_text_or_die(path, flag))
        .unwrap_or_else(|e| die(format!("{flag} {path}: not readable JSON ({e})")))
}

// ---- filler words -----------------------------------------------------------------------------

/// A longer "uhhh" is a held vowel someone meant.
const LONGEST_FILLER: f64 = 1.2;
/// Spans closer than this become one.
const NEAR: f64 = 0.05;
/// A listed word may be written in this many pieces: "えー" + "と", "you" + "know".
const MOST_PIECES: usize = 4;
/// A pause this long between two pieces is the boundary of a word.
const BOUNDARY: f64 = 0.1;

#[derive(Clone, Debug, PartialEq)]
pub struct Filler {
    pub start: f64,
    pub end: f64,
    pub word: String,
}

/// The fillers of a transcript, and how many listed words were kept all the same.
#[derive(Debug, Default)]
pub struct Fillers {
    pub spans: Vec<Filler>,
    /// They carry no usable time.
    pub untimed: usize,
    /// They last longer than anybody says a filler.
    pub too_long: usize,
    /// They are shorter than what is sure to be one.
    pub too_short: usize,
}

/// How much of a filler goes.
#[derive(Clone, Copy, Debug)]
pub struct Trim {
    /// Seconds taken on either side of the word.
    pub pad: f64,
    /// A shorter word stays.
    pub least: f64,
}

impl Trim {
    /// For a transcript, whose times are a little too narrow.
    pub const WRITTEN: Trim = Trim {
        pad: 0.02,
        least: 0.0,
    };
    /// For words this program heard: their edges are those of the sound. On meetings of six speakers
    /// a filler of under 0.15 s was as often a part of a word as not.
    pub const HEARD: Trim = Trim {
        pad: 0.0,
        least: 0.15,
    };
}

/// decision.normalise_filler_token(): what a word is compared by.
pub fn plain(word: &str) -> String {
    let dash = |c: char| matches!(c, '-' | '\'' | '’');
    let kept = |c: &char| !punctuation(*c) || dash(*c);
    let text: String = pystrip(word).chars().filter(kept).collect();
    casefold(text.trim_matches(dash))
}

/// decision.filler_spans(): the stretches to take out, from measured words only. A run of up to
/// [`MOST_PIECES`] words goes when it is in the list, every one of them has a time, and it is no longer
/// than [`LONGEST_FILLER`]; the longest run wins. In a script without spaces it also needs a boundary
/// on each side, or it is a part of a longer word.
pub fn fillers(words: &[Timed], untimed: &[String], list: &[String], trim: Trim) -> Fillers {
    struct Piece {
        plain: String,
        start: f64,
        end: f64,
        timed: bool,
        mark_before: bool,
        mark_after: bool,
        unspaced: bool,
    }
    let piece = |text: &str, start: f64, end: f64, timed: bool| {
        let raw = pystrip(text);
        let plain = plain(raw);
        Piece {
            start,
            end,
            timed,
            mark_before: raw.chars().next().is_some_and(punctuation),
            mark_after: raw.chars().next_back().is_some_and(punctuation),
            unspaced: plain.chars().any(unspaced),
            plain,
        }
    };
    let mut listed: Vec<String> = list.iter().map(|w| plain(w)).collect();
    listed.retain(|w| !w.is_empty());
    let all: Vec<Piece> = words
        .iter()
        .map(|w| piece(&w.word, w.start, w.end, w.end > w.start))
        .chain(untimed.iter().map(|w| piece(w, 0.0, 0.0, false)))
        .collect();
    // whether a word ends between two pieces in a row; `beyond` is the one outside of the run
    let pause = |a: &Piece, b: &Piece| b.start - a.end >= BOUNDARY - 1e-6;
    let boundary = |a: &Piece, b: &Piece, beyond: &Piece| {
        a.mark_after
            || b.mark_before
            || beyond.plain.is_empty()
            || !beyond.unspaced
            || beyond.timed && pause(a, b)
    };
    let bounded = |i: usize, j: usize| {
        (i == 0 || boundary(&all[i - 1], &all[i], &all[i - 1]))
            && (j == all.len() || boundary(&all[j - 1], &all[j], &all[j]))
    };
    let mut out = Fillers::default();
    let mut hits: Vec<Filler> = vec![];
    let mut i = 0;
    while i < all.len() {
        let mut found = 0;
        // which count a listed word goes to that stays
        let mut kept: Option<fn(&mut Fillers) -> &mut usize> = None;
        for k in (1..=MOST_PIECES.min(all.len() - i)).rev() {
            let run = &all[i..i + k];
            if run.iter().any(|p| p.plain.is_empty()) {
                continue;
            }
            let solid = run.iter().any(|p| p.unspaced);
            let parts: Vec<&str> = run.iter().map(|p| p.plain.as_str()).collect();
            let joined = parts.join(if solid { "" } else { " " });
            if !listed.contains(&joined) || solid && !bounded(i, i + k) {
                continue;
            }
            // a mark inside the run ends the word, and so does a pause in a script without spaces
            let pairs = || run.iter().zip(&run[1..]);
            if pairs().any(|(a, b)| a.mark_after || b.mark_before) {
                continue;
            }
            if solid && pairs().any(|(a, b)| a.timed && b.timed && pause(a, b)) {
                continue;
            }
            let (from, to) = (run[0].start, run[k - 1].end);
            if run.iter().any(|p| !p.timed) || to <= from {
                kept = kept.or(Some(|f| &mut f.untimed));
                continue;
            }
            if to - from > LONGEST_FILLER {
                kept = kept.or(Some(|f| &mut f.too_long));
                continue;
            }
            if to - from < trim.least {
                kept = kept.or(Some(|f| &mut f.too_short));
                continue;
            }
            hits.push(Filler {
                start: if from - trim.pad > 0.0 {
                    from - trim.pad
                } else {
                    0.0
                },
                end: to + trim.pad,
                word: joined,
            });
            found = k;
            break;
        }
        if let Some(count) = kept.filter(|_| found == 0) {
            *count(&mut out) += 1;
        }
        i += found.max(1);
    }
    hits.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    for h in hits {
        match out.spans.last_mut() {
            Some(last) if h.start - last.end <= NEAR => {
                last.end = last.end.max(h.end);
                last.word = format!("{} {}", last.word, h.word);
            }
            _ => out.spans.push(h),
        }
    }
    for s in &mut out.spans {
        (s.start, s.end) = (round_to(s.start, 4), round_to(s.end, 4));
    }
    out
}

// ---- words named by the caller ----------------------------------------------------------------

/// A transcript every word of which has a time, or the refusal that says which has none.
pub fn read_timed(path: &str, flag: &str) -> Vec<Timed> {
    let t = transcript(&read(path, flag));
    if let Some(first) = t.untimed.first() {
        die(format!(
            "{flag} {path}: {} word(s) carry no timing (the first is {}); word indices count every word of the file, so every one needs a start and an end",
            t.untimed.len(),
            repr(first)
        ));
    }
    let placed = |w: &Timed| 0.0 <= w.start && w.start <= w.end && w.end.is_finite();
    if t.words.is_empty() || !t.words.iter().all(placed) {
        die(format!(
            "{flag} {path}: needs word timings with 0 <= start <= end, in seconds"
        ));
    }
    t.words
}

/// `0-4,7-12` as pairs of word numbers, in order and each inside `count` words.
pub fn ranges(spec: &str, count: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for part in spec.split(',') {
        let part = pystrip(part);
        let number = |t: &str| {
            let t = pystrip(t);
            let digits = !t.is_empty() && t.chars().all(|c| category(c) == "Nd");
            digits.then(|| parse_py_int(t)).flatten()
        };
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (Some(a), Some(b)) = (number(a), number(b)) else {
            die(format!(
                "--word-segments {}: write FIRST-LAST word indices, e.g. 0-4,7-12 (0 is the first word)",
                repr(part)
            ));
        };
        let after = out.last().map_or(-1, |l| l.1 as i128);
        if b < a || b >= count as i128 || a <= after {
            die(format!(
                "--word-segments {}: needs FIRST <= LAST < {count} (the transcript's word count), after the range before it",
                repr(part)
            ));
        }
        out.push((a as usize, b as usize));
    }
    out
}

const ONSET_RATE: i64 = 8000;
/// 5 ms at [`ONSET_RATE`].
const ONSET_BLOCK: usize = 40;
const ONSET_RISE_DB: f64 = 15.0;
/// So many of so many blocks stay up after a rise that is the start of a word.
const ONSET_HELD: (usize, usize) = (4, 6);

/// words.measure_onset(): where the sound rises next to `t`, or why no such place was found.
fn onset(path: &str, t: f64, search: f64, floor: f64) -> Result<f64, String> {
    let (lo, hi) = (floor.max(0.0).max(t - search), t + search);
    let samples = decode_pcm_mono_at(path, ONSET_RATE, Some(hi - lo), lo);
    let level = |b: &[f64]| {
        let power = b.iter().map(|x| x * x).sum::<f64>() / ONSET_BLOCK as f64;
        10.0 * power.max(1e-9).log10()
    };
    let blocks = samples.as_chunks::<ONSET_BLOCK>().0.iter();
    let levels: Vec<f64> = blocks.map(|b| level(b)).collect();
    if levels.len() < 8 {
        return Err("the window holds less than 40 ms of sound".into());
    }
    let mut sorted = levels.clone();
    sorted.sort_by(f64::total_cmp);
    let (quiet, peak) = (sorted[levels.len() / 10], sorted[levels.len() - 1]);
    let none = format!("no rise of {ONSET_RISE_DB} dB in {lo:.3}-{hi:.3}s");
    if peak - quiet < ONSET_RISE_DB {
        return Err(none);
    }
    let line = quiet + (peak - quiet) / 3.0;
    let (need, of) = ONSET_HELD;
    let holds = |i: &usize| {
        let after = &levels[*i..levels.len().min(i + of)];
        levels[*i] >= line
            && line > levels[i - 1]
            && after.iter().filter(|v| **v >= line).count() >= need.min(levels.len() - i)
    };
    let block = ONSET_BLOCK as f64 / ONSET_RATE as f64;
    let away = |i: &usize| (lo + *i as f64 * block - t).abs();
    (1..levels.len())
        .filter(holds)
        .min_by(|a, b| away(a).total_cmp(&away(b)))
        .map(|i| round_to(lo + i as f64 * block, 6))
        .ok_or_else(|| format!("{none} that holds for 30 ms"))
}

/// What is kept around the words of a range, and the clock its ends are put on.
pub struct Room {
    pub lead: f64,
    pub tail: f64,
    /// How far from its written start the sound of the first word is looked for.
    pub search: Option<f64>,
    /// The first picture's time, and the pictures a second (0: any time will do).
    pub first: f64,
    pub rate: f64,
    pub total: f64,
}

/// words.plan_word_ranges(): each range's words, their text, and the stretch that is cut out for them.
/// Two that would overlap meet in the middle.
pub fn plan_ranges(
    path: &str,
    words: &[Timed],
    ranges: &[(usize, usize)],
    room: &Room,
) -> Vec<(Map<String, Value>, (f64, f64))> {
    let (v0, rate) = (room.first, room.rate);
    let on = |t: f64, way: fn(f64) -> f64, slack: f64| match rate != 0.0 {
        true => v0 + way((t - v0) * rate + slack) / rate,
        false => t,
    };
    let mut out: Vec<(Map<String, Value>, (f64, f64))> = vec![];
    for &(i, j) in ranges {
        let text: Vec<&str> = words[i..=j].iter().map(|w| pystrip(&w.word)).collect();
        let mut doc = Map::new();
        doc.insert("words".into(), json!([i, j]));
        doc.insert("text".into(), json!(pystrip(&text.join(" "))));
        doc.insert("transcript".into(), json!([words[i].start, words[j].end]));
        let mut start = words[i].start;
        let mut found = Value::Null;
        if let Some(search) = room.search {
            let before = i.checked_sub(1).map(|k| &words[k]);
            let floor = before.map_or(0.0, |w| (w.start + w.end) / 2.0);
            found = match onset(path, start, search, floor) {
                Ok(at) => json!({"transcript": start, "measured": at}),
                Err(why) => json!({"transcript": start, "measured": null, "reason": why}),
            };
            start = found["measured"].as_f64().unwrap_or(start);
        }
        doc.insert("onset".into(), found);
        let end = on(words[j].end + room.tail, f64::ceil, -1e-6);
        let from = on((start - room.lead).max(0.0), f64::floor, 1e-6);
        let end = if room.total != 0.0 {
            end.min(room.total)
        } else {
            end
        };
        out.push((doc, (from, end)));
    }
    for k in 1..out.len() {
        let (a, b) = (out[k - 1].1.1, out[k].1.0);
        if b < a {
            let mid = (b + a) / 2.0;
            let mid = match rate != 0.0 {
                true => ((mid - v0) * rate).round_ties_even() / rate + v0,
                false => mid,
            };
            (out[k - 1].1.1, out[k].1.0) = (mid, mid);
        }
    }
    out
}

/// words.find_said(): every place where `text` is said, whatever its capitals, marks and spaces.
pub fn find(words: &[Timed], text: &str) -> Vec<Value> {
    let same = |t: &str| plain(&t.nfkc().collect::<String>());
    let wanted: String = text.split_whitespace().map(same).collect();
    if wanted.is_empty() {
        die(format!(
            "--find {}: nothing to look for once case and punctuation are set aside",
            repr(text)
        ));
    }
    let said: Vec<String> = words.iter().map(|w| same(&w.word)).collect();
    let mut out = vec![];
    let mut i = 0;
    while i < words.len() {
        let mut rest = wanted.as_str();
        let mut j = i;
        while !said[i].is_empty() && j < words.len() && !rest.is_empty() {
            let Some(after) = rest.strip_prefix(said[j].as_str()) else {
                break;
            };
            (rest, j) = (after, j + 1);
        }
        if said[i].is_empty() || !rest.is_empty() {
            i += 1;
            continue;
        }
        let run = &words[i..j];
        let text: Vec<&str> = run.iter().map(|w| pystrip(&w.word)).collect();
        let sure: Option<Vec<f64>> = run.iter().map(|w| w.confidence).collect();
        out.push(json!({
            "text": pystrip(&text.join(" ")), "start": run[0].start, "end": run[run.len() - 1].end,
            "confidence": sure.map(|s| s.into_iter().fold(f64::INFINITY, f64::min)),
            "words": [i, j - 1],
        }));
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timed(words: &[(&str, f64, f64)]) -> Vec<Timed> {
        let word = |(word, start, end): &(&str, f64, f64)| Timed {
            word: word.to_string(),
            start: *start,
            end: *end,
            confidence: None,
        };
        words.iter().map(word).collect()
    }
    fn gone(words: &[(&str, f64, f64)], list: &[&str]) -> Vec<String> {
        let list: Vec<String> = list.iter().map(|w| w.to_string()).collect();
        let found = fillers(&timed(words), &[], &list, Trim::WRITTEN);
        found.spans.into_iter().map(|s| s.word).collect()
    }

    #[test]
    fn a_filler_is_a_whole_word_and_never_a_part_of_one() {
        let said = [("Um,", 0.0, 0.2), ("umbrella", 0.3, 0.9), ("UH", 1.5, 1.7)];
        assert_eq!(gone(&said, &["um", "uh"]), ["um", "uh"]);
        let phrase = [
            ("you", 0.0, 0.1),
            ("know.", 0.12, 0.3),
            ("you", 1.0, 1.1),
            ("see", 1.2, 1.3),
        ];
        assert_eq!(gone(&phrase, &["you know"]), ["you know"]);
    }

    #[test]
    fn without_spaces_a_filler_needs_a_rest_or_a_mark_beside_it() {
        // "金额" holds "额" and "あの人" holds "あの"
        assert!(gone(&[("金", 0.0, 0.1), ("额", 0.1, 0.2)], &["额"]).is_empty());
        assert!(gone(&[("あの", 0.0, 0.2), ("人", 0.2, 0.4)], &["あの"]).is_empty());
        assert_eq!(
            gone(&[("あの、", 0.0, 0.2), ("人", 0.2, 0.4)], &["あの"]),
            ["あの"]
        );
        assert_eq!(
            gone(&[("えー", 0.0, 0.2), ("と", 0.2, 0.3)], &["えーと"]),
            ["えーと"]
        );
    }

    #[test]
    fn what_cannot_be_cut_is_counted() {
        let list = ["um".to_string()];
        let said = timed(&[("um", 0.0, 1.5), ("um", 3.0, 3.1)]);
        let written = fillers(&said, &["um".into()], &list, Trim::WRITTEN);
        assert_eq!((written.too_long, written.untimed), (1, 1));
        assert_eq!((written.spans[0].start, written.spans[0].end), (2.98, 3.12));
        let heard = fillers(&said, &[], &list, Trim::HEARD);
        assert_eq!((heard.too_long, heard.too_short), (1, 1));
        assert!(heard.spans.is_empty());
    }

    #[test]
    fn a_text_is_found_across_words_and_forms() {
        let said = timed(&[("Ｈello,", 0.0, 0.4), ("wor", 0.5, 0.7), ("ld!", 0.7, 0.9)]);
        let found = find(&said, "hello WORLD");
        assert_eq!(found[0]["words"], json!([0, 2]));
        assert!(find(&said, "word").is_empty());
    }

    #[test]
    fn a_broken_number_leaves_a_word_without_a_time() {
        let t = r#"{"words": [{"word": "um", "start": NaN, "end": 1}, {"word": "er", "start": 2, "end": 2.3}]}"#;
        let Ok(doc) = parse_written(t) else { panic!() };
        let t = transcript(&doc);
        assert_eq!((t.words.len(), t.untimed), (1, vec!["um".to_string()]));
    }
}
