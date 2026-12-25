//! What is said, for `silence`: the words with their times, from a transcript or heard here, the
//! filler words among them, and which pauses come after the end of a sentence.

use super::{INF, Span, arg_str, r3};
use crate::analysis::{py_splitlines, read_text_or_die};
use crate::args::Parsed;
use crate::captions::pystrip;
use crate::decision::truthy;
use crate::heard;
use crate::py::{g, py_str};
use crate::state::{die, warn};
use crate::text_tables::{FILLER_AMBIGUOUS, FILLER_DISCOURSE_MARKERS, FILLER_WORDS};
use crate::words::{self, Timed, Trim};
use serde_json::{Map, Value, json};

/// The words of a run and where they come from.
pub(super) struct Said {
    pub words: Vec<Timed>,
    pub source: String,
}

/// What `--filler` takes out.
pub(super) struct Fillers {
    /// The result's `filler`.
    pub block: Map<String, Value>,
    pub spans: Vec<Span>,
    /// Whether this program heard them itself, so that the spans end right beside the next word.
    pub heard: bool,
}

const SENTENCE_END: [char; 9] = ['.', '!', '?', '。', '！', '？', '…', '।', '؟'];
const CLOSERS: [char; 11] = ['"', '\'', '”', '’', '」', '』', '）', ')', ']', '】', ' '];

/// Whether a word carries the mark that ends a sentence, a closing quote or bracket after it or not.
pub(super) fn ends_sentence(word: &str) -> bool {
    word.trim_end_matches(CLOSERS).ends_with(SENTENCE_END)
}

/// `sentence_end` for a silence after a word that ends a sentence, `inside` for any other.
pub(super) fn positions(silences: &[Span], said: &[Timed], duration: f64) -> Vec<&'static str> {
    let mut timed: Vec<&Timed> = said.iter().collect();
    timed.sort_by(|a, b| (a.start + a.end).total_cmp(&(b.start + b.end)));
    let place = |&(s, e): &Span| {
        let e = if e == INF { s.max(duration) } else { e };
        let before = timed.partition_point(|w| (w.start + w.end) / 2.0 < (s + e) / 2.0);
        let after = before > 0 && ends_sentence(&timed[before - 1].word);
        if after { "sentence_end" } else { "inside" }
    };
    silences.iter().map(place).collect()
}

fn heard_here(a: &Parsed, input: &str, language: Option<&str>, fillers: bool) -> heard::Heard {
    heard::words(
        input,
        &heard::Ask {
            language,
            model: arg_str(a, "model").as_deref(),
            engine: arg_str(a, "engine").as_deref(),
            fillers,
            within: None,
            names: &[],
            otherwise: "pass a transcript with word timings as --words",
            ..Default::default()
        },
    )
}

fn timed(h: &heard::Heard) -> Said {
    Said {
        words: h.timed(),
        source: "whisper:ffmpeg-skill".into(),
    }
}

/// The words the sentence flags read: those `--filler` has found already, or the transcript's.
pub(super) fn for_sentences(a: &Parsed, input: &str, found: Option<Said>) -> Said {
    let said = found.unwrap_or_else(|| match arg_str(a, "words") {
        Some(path) => {
            let t = words::transcript(&words::read(&path, "--words"));
            if t.words.is_empty() {
                die(format!(
                    "no word timings in {path}: the sentence flags need {{\"words\": [{{\"word\": ..., \"start\": ..., \"end\": ...}}]}} (or the same inside \"segments\")."
                ));
            }
            Said {
                words: t.words,
                source: format!("whisper-json:{path}"),
            }
        }
        None => timed(&heard_here(a, input, None, false)),
    });
    let usable = |w: &Timed| w.start.is_finite() && w.end.is_finite() && w.end > w.start;
    let kept: Vec<Timed> = said.words.into_iter().filter(usable).collect();
    if kept.is_empty() {
        die(format!(
            "no usable word timings in the transcript ({}): every word's start and end must be numbers with the end after the start, or there is nothing to place a sentence end against a pause",
            said.source
        ));
    }
    Said {
        words: kept,
        source: said.source,
    }
}

/// Words between commas or on lines of their own.
fn listed(text: &str) -> Vec<String> {
    let text = text.replace(',', "\n");
    let words = py_splitlines(&text);
    let words = words.iter().map(|w| pystrip(w).to_string());
    words.filter(|w| !w.is_empty()).collect()
}

fn of(
    table: &'static [(&'static str, &'static [&'static str])],
    language: &str,
) -> &'static [&'static str] {
    let row = table.iter().find(|r| r.0 == language);
    row.map_or(&[], |r| r.1)
}

/// The code of a language as a transcript names it: `en` for `en-US`, `eng` and `English`.
fn code(named: &Value) -> String {
    let named = match truthy(named) {
        true => pystrip(&py_str(named)).to_lowercase().replace('_', "-"),
        false => String::new(),
    };
    let main = named.split('-').next().unwrap_or("");
    let known = match main {
        "auto" => "",
        "eng" => "en",
        "spa" | "spanish" => "es",
        "deu" | "ger" | "german" => "de",
        "fra" | "fre" => "fr",
        "ita" => "it",
        "jpn" => "ja",
        "por" | "portuguese" => "pt",
        "kor" => "ko",
        "zho" | "chi" | "chinese" | "mandarin" => "zh",
        "rus" => "ru",
        "nld" | "dut" | "dutch" => "nl",
        "pol" | "polish" => "pl",
        "tur" | "turkish" => "tr",
        m if m.chars().count() > 3 => return m.chars().take(2).collect(),
        m => m,
    };
    known.to_string()
}

/// The words beside a filler this program heard keep all of their sound.
fn spare(found: &mut words::Fillers, said: &[Timed]) {
    let spans = found.spans.iter();
    let gone: Vec<(f64, f64)> = spans.map(|f| (f.start, f.end)).collect();
    let whole: Vec<(f64, f64)> = said
        .iter()
        .map(|w| (w.start, w.end))
        .filter(|w| !gone.iter().any(|g| g.0 < w.1 && w.0 < g.1))
        .collect();
    found.spans.retain_mut(|f| {
        let left = senses::murmur::sparing(vec![(f.start, f.end)], &whole);
        let first = left.first().copied();
        (f.start, f.end) = first.unwrap_or((f.start, f.end));
        first.is_some()
    });
}

/// resolve_filler(): the words, the list for their language, and what is taken out of them.
pub(super) fn fillers(a: &Parsed, input: &str, meta: &Value) -> (Fillers, Said) {
    let asked = a.str("filler_lang").unwrap_or_else(|| "auto".into());
    let named = Some(asked.as_str()).filter(|l| *l != "auto");
    let own_list = arg_str(a, "filler_words");
    let (said, untimed, spoken, transcription) = match arg_str(a, "words") {
        Some(path) => {
            let raw = words::read(&path, "--words");
            let t = words::transcript(&raw);
            let length = meta["duration"].as_f64().unwrap_or(0.0);
            let late: Vec<f64> = t.words.iter().map(|w| w.start).collect();
            let late: Vec<f64> = late.into_iter().filter(|s| *s >= length).collect();
            if length > 0.0 && !late.is_empty() {
                warn(
                    &format!(
                        "--words {path}: {} of {} word timings start at or after the end of the input ({length:.3}s; the last at {}s) -- a transcript of another file, or times in milliseconds (a whisper JSON's start/end are seconds); no word is cut there",
                        late.len(),
                        t.words.len(),
                        g(late.iter().copied().fold(f64::MIN, f64::max))
                    ),
                    "words_outside_input",
                    vec![
                        ("count", json!(late.len())),
                        ("words", json!(t.words.len())),
                        ("duration", json!(r3(length))),
                    ],
                );
            }
            if t.words.is_empty() {
                die(if t.segments {
                    format!(
                        "the transcript in {path} has segment timings but no word timings; --filler removes words, and cutting on segment boundaries would remove whole sentences. Re-run whisper with word timestamps (whisper.cpp --output-json-full / faster-whisper word_timestamps=True), or use --list to see the pauses instead."
                    )
                } else {
                    format!(
                        "no word timings in {path}: --filler needs {{\"words\": [{{\"word\": ..., \"start\": ..., \"end\": ...}}]}} (or the same inside \"segments\")."
                    )
                });
            }
            let language = [&raw["language"], &raw["result"]["language"]];
            let spoken = language.into_iter().map(code).find(|c| !c.is_empty());
            let said = Said {
                words: t.words,
                source: format!("whisper-json:{path}"),
            };
            (said, t.untimed, spoken.unwrap_or_default(), None)
        }
        None if a.flag("transcribe") => {
            let h = heard_here(a, input, named, true);
            (timed(&h), vec![], h.language.clone(), Some(h.facts()))
        }
        None => die(
            "--filler needs word timings: pass --words transcript.json (a whisper JSON with word timestamps) or --transcribe. There is no way to find a filler word without them -- cutting the short quiet blips instead would remove real speech.",
        ),
    };
    let have = || {
        let names: Vec<&str> = FILLER_WORDS.iter().map(|r| r.0).collect();
        names.join(", ")
    };
    let known = |l: &str| FILLER_WORDS.iter().any(|r| r.0 == l);
    let (mut lang, mut shown) = (asked.clone(), asked.clone());
    if named.is_none() {
        if !spoken.is_empty() && !known(&spoken) && own_list.is_none() {
            die(format!(
                "the transcript is in {spoken}, which has no built-in filler list. The languages with one are {}; pass --filler-words FILE with your own list for {spoken}, or --filler-lang for a language that has one.",
                have()
            ));
        }
        lang = if known(&spoken) { &spoken } else { "en" }.to_string();
        shown = if spoken.is_empty() { &lang } else { &spoken }.to_string();
    }
    let extra = listed(&a.str("filler_extra").unwrap_or_default());
    let mut list: Vec<String> = match &own_list {
        Some(path) => listed(&read_text_or_die(path, "--filler-words")),
        None => of(FILLER_WORDS, &lang)
            .iter()
            .map(|w| w.to_string())
            .collect(),
    };
    list.extend(extra.iter().cloned());
    let keep = listed(&a.str("filler_keep").unwrap_or_default());
    list.retain(|w| !keep.contains(w));
    list.sort();
    list.dedup();
    let heard = transcription.is_some();
    let trim = if heard { Trim::HEARD } else { Trim::WRITTEN };
    let trim = Trim {
        pad: a.float("filler_pad").unwrap_or(trim.pad),
        ..trim
    };
    let mut found = words::fillers(&said.words, &untimed, &list, trim);
    if heard && a.float("filler_pad").is_none() {
        spare(&mut found, &said.words);
    }
    let mut gone: Vec<String> = found.spans.iter().map(|s| s.word.clone()).collect();
    gone.sort();
    gone.dedup();
    let mut warnings: Vec<String> = vec![];
    let taken = |w: &&&str| gone.iter().any(|s| s.split_whitespace().any(|t| t == **w));
    let mut doubtful: Vec<&str> = of(FILLER_AMBIGUOUS, &lang)
        .iter()
        .filter(taken)
        .copied()
        .collect();
    doubtful.sort_unstable();
    if let Some(first) = doubtful.first() {
        warnings.push(format!(
            "removed {} -- in {lang} these are as often ordinary words as fillers. Keep one with --filler-keep {first} and re-run if a sentence lost its meaning.",
            doubtful.join(", ")
        ));
    }
    let mut markers: Vec<&str> = extra.iter().map(String::as_str).collect();
    markers.retain(|w| of(FILLER_DISCOURSE_MARKERS, &lang).contains(w));
    markers.sort_unstable();
    markers.dedup();
    if !markers.is_empty() {
        warnings.push(format!(
            "--filler-extra {}: a discourse marker, not a disfluency -- this will cut real sentences.",
            markers.join(", ")
        ));
    }
    let seconds: f64 = found.spans.iter().fold(0.0, |s, f| s + (f.end - f.start));
    let removed: Vec<Value> = found
        .spans
        .iter()
        .map(|s| json!({"start": s.start, "end": s.end, "word": s.word}))
        .collect();
    let mut block = Map::new();
    let mut put = |k: &str, v: Value| {
        block.insert(k.into(), v);
    };
    put("lang", json!(shown));
    put("source", json!(said.source));
    put(
        "engine",
        json!(transcription.as_ref().map(|_| "ffmpeg-skill")),
    );
    if let Some(facts) = transcription {
        put("transcription", facts);
    }
    put("words", json!(list));
    put("removed", json!(removed));
    put("removed_count", json!(removed.len()));
    put("removed_seconds", json!(r3(seconds)));
    put("word_timings", json!(said.words.len()));
    put("list", json!(own_list.unwrap_or_else(|| "builtin".into())));
    put("removed_words", json!(gone));
    put("warnings", json!(warnings));
    put("matched_untimed", json!(found.untimed));
    put("matched_too_long", json!(found.too_long));
    if heard {
        put("matched_too_short", json!(found.too_short));
    }
    if found.untimed > 0 {
        warn(
            &format!(
                "--filler: {} listed word(s) in the transcript carry no usable timing and were not removed (nothing measured to cut on)",
                found.untimed
            ),
            "filler_words_untimed",
            vec![("count", json!(found.untimed))],
        );
    }
    let spans = found.spans.iter().map(|s| (s.start, s.end)).collect();
    let fillers = Fillers {
        block,
        spans,
        heard,
    };
    (fillers, said)
}
