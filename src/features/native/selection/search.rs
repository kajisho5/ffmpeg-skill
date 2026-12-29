//! Phrase search over inline transcripts. A normalized character can represent
//! several source characters, or multiple characters can share a source span.
use super::*;
use caseless::Caseless;
use unicode_general_category::get_general_category;
use unicode_normalization::UnicodeNormalization;

const NORMALIZATION: &str = "NFKC per character cluster, casefold, a dash after kana -> ー, whitespace / punctuation (Unicode Z*, P*) and control characters removed; matched on the joined unit texts of the whole transcript";

fn fold(
    text: &str,
    out: &mut Vec<char>,
    mut record: impl FnMut(usize, usize),
) -> Result<(), String> {
    let mut chars = text.char_indices().peekable();
    while let Some((start, _)) = chars.next() {
        while let Some(&(_, c)) = chars.peek() {
            if !get_general_category(c).abbreviation().starts_with('M') && !matches!(c, 'ﾞ' | 'ﾟ')
            {
                break;
            }
            chars.next();
        }
        let end = chars.peek().map_or(text.len(), |x| x.0);
        for c in text[start..end].nfkc().default_case_fold() {
            let c = if "-‐‑‒–—―−─━ーｰ".contains(c) {
                if c != 'ー' && !matches!(out.last(), Some('ぁ'..='ヿ' | 'ㇰ'..='ㇿ')) {
                    continue;
                }
                'ー'
            } else if get_general_category(c)
                .abbreviation()
                .starts_with(['Z', 'P', 'C'])
                || c.is_whitespace()
            {
                continue;
            } else {
                c
            };
            check(
                out.len() < 4_000_000,
                "split the transcript into smaller parts",
            )?;
            out.push(c);
            record(start, end);
        }
    }
    Ok(())
}

// Match the longest common contiguous block, then its left and right
// remainders. Ties prefer the earliest window position, then phrase position.
fn matching(a: &[char], b: &[char]) -> usize {
    let mut row = [0usize; 65];
    let (mut x, mut y, mut size) = (0, 0, 0);
    for (i, c) in a.iter().enumerate() {
        for j in (0..b.len()).rev() {
            let n = if *c == b[j] { row[j] + 1 } else { 0 };
            row[j + 1] = n;
            if n > size || (n == size && n > 0 && i + 1 == x && j + 1 < y) {
                (x, y, size) = (i + 1, j + 1, n);
            }
        }
    }
    if size == 0 {
        return 0;
    }
    size + matching(&a[..x - size], &b[..y - size]) + matching(&a[x..], &b[y..])
}

#[derive(Clone, Copy)]
struct Hit {
    start: usize,
    end: usize,
    score: f64,
}

fn locate(chars: &[char], phrase: &[char], fuzzy: Option<f64>) -> Result<Vec<Hit>, String> {
    let m = phrase.len();
    let mut hits = Vec::new();
    let mut i = 0;
    while i + m <= chars.len() {
        if chars[i..].starts_with(phrase) {
            check(hits.len() < 10000, "too many hits, narrow the search")?;
            hits.push(Hit {
                start: i,
                end: i + m,
                score: 1.,
            });
            i += m;
        } else {
            i += 1
        }
    }
    let Some(threshold) = fuzzy else {
        return Ok(hits);
    };
    let (lo, hi) = ((4 * m + 2) / 5, (6 * m + 2) / 5);
    check(
        chars.len() as u64 * ((hi - lo + 1) * m * m) as u64 <= 300_000_000,
        "approximate search exceeds work bound",
    )?;
    let mut used = vec![false; chars.len()];
    for h in &hits {
        used[h.start..h.end].fill(true)
    }
    let mut candidates = vec![];
    for start in 0..chars.len() {
        let mut best = None;
        for len in lo..=hi.min(chars.len() - start) {
            let end = start + len;
            if used[start..end].contains(&true) {
                break;
            }
            let score = (2 * matching(&chars[start..end], phrase)) as f64 / (len + m) as f64;
            if score >= threshold && score < 1. && best.is_none_or(|h: Hit| score > h.score) {
                best = Some(Hit { start, end, score });
            }
        }
        candidates.extend(best);
    }
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    for h in candidates {
        if !used[h.start..h.end].contains(&true) {
            check(hits.len() < 10000, "too many hits, narrow the search")?;
            hits.push(h);
            used[h.start..h.end].fill(true)
        }
    }
    Ok(hits)
}

struct Piece<'a> {
    segment: usize,
    index: Option<usize>,
    text: &'a str,
    space: bool,
    speaker: Option<&'a str>,
    start: f64,
    end: f64,
}

#[derive(Clone, Copy)]
struct Position {
    piece: usize,
    start: usize,
    end: usize,
}

struct Stream<'a> {
    pieces: Vec<Piece<'a>>,
    chars: Vec<char>,
    positions: Vec<Position>,
    words: usize,
}
impl<'a> Stream<'a> {
    fn build(doc: &'a Transcript) -> Result<Self, String> {
        doc.validate_words()?;
        check(
            doc.duration.is_none_or(|d| d >= 0.),
            "invalid transcript duration",
        )?;
        let mut pieces = Vec::new();
        let mut chars = Vec::new();
        let mut positions = Vec::new();
        let mut words = 0;
        let mut ids = BTreeSet::new();
        let mut last_end = 0.;
        let mut last_start = 0.;
        for (segment, s) in doc.segments.iter().enumerate() {
            check(
                !s.id.trim().is_empty() && ids.insert(&s.id),
                "invalid or duplicate segment id",
            )?;
            check(
                s.start >= last_start
                    && s.start >= last_end - 0.01
                    && doc.duration.is_none_or(|d| s.end <= d + 0.5),
                "invalid segment times",
            )?;
            last_end = s.end;
            last_start = s.start;
            let tokens = s.words.as_deref().unwrap_or_default();
            let mut cursor = 0;
            let mut prev = s.start;
            for i in 0..tokens.len().max(1) {
                let mut space = !pieces.is_empty() && i == 0;
                let mut speaker = s.speaker_id.as_deref();
                let (text, start, end, index) = if let Some(w) = tokens.get(i) {
                    check(w.start >= prev - WORD_TOLERANCE, "unordered word times")?;
                    prev = w.end;
                    speaker = w.speaker(s);
                    if let Some(offset) = s.text[cursor..].find(&w.text) {
                        if i > 0 {
                            space = offset > 0 && s.text[cursor..cursor + offset].trim().is_empty()
                        }
                        cursor += offset + w.text.len();
                    }
                    words += 1;
                    (w.text.as_str(), w.start, w.end, Some(words - 1))
                } else {
                    (s.text.as_str(), s.start, s.end, None)
                };
                let piece = pieces.len();
                fold(text, &mut chars, |start, end| {
                    positions.push(Position { piece, start, end })
                })?;
                pieces.push(Piece {
                    segment,
                    index,
                    text,
                    space,
                    speaker,
                    start,
                    end,
                });
            }
        }
        Ok(Self {
            pieces,
            chars,
            positions,
            words,
        })
    }

    fn hit(&self, h: Hit, doc: &Transcript, phrase: &str, context: usize) -> Answer {
        let first = self.positions[h.start];
        let last = self.positions[h.end - 1];
        let left = &self.pieces[first.piece];
        let right = &self.pieces[last.piece];
        let mut speakers = vec![];
        let mut words = vec![];
        let mut segments = vec![];
        let mut same = true;
        let mut timed = true;
        let mut previous = None;
        for p in &self.positions[h.start..h.end] {
            if previous == Some(p.piece) {
                continue;
            }
            previous = Some(p.piece);
            let u = &self.pieces[p.piece];
            if segments.last() != Some(&u.segment) {
                segments.push(u.segment)
            }
            if let Some(k) = u.index {
                words.push(k)
            } else {
                timed = false
            }
            if let Some(s) = u.speaker
                && !speakers.contains(&s)
            {
                speakers.push(s)
            }
            same &= left.speaker == u.speaker;
        }
        let mut text = String::new();
        let pieces = &self.pieces[first.piece..=last.piece];
        for (i, u) in pieces.iter().enumerate() {
            if i > 0 && u.space {
                text.push(' ')
            }
            let a = if i == 0 { first.start } else { 0 };
            let b = if i + 1 == pieces.len() {
                last.end
            } else {
                u.text.len()
            };
            text.push_str(&u.text[a..b]);
        }
        // The folded span excludes leading and trailing punctuation. A query
        // like "design!" is still literal if the ! immediately follows this
        // hit. A literal elsewhere in the same word or segment cannot count.
        let exact = || {
            let span = text.replace(char::is_whitespace, "");
            phrase.split_once(&span).is_some_and(|(before, after)| {
                (before.is_empty()
                    || left.text[..first.start]
                        .replace(char::is_whitespace, "")
                        .ends_with(before))
                    && (after.is_empty()
                        || right.text[last.end..]
                            .replace(char::is_whitespace, "")
                            .starts_with(after))
            })
        };
        let kind = if h.score < 1. {
            "approximate"
        } else if exact() {
            "exact"
        } else {
            "normalized"
        };
        let join = |slice: &[Segment]| {
            slice
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let before = join(&doc.segments[left.segment.saturating_sub(context)..left.segment]);
        let after = join(
            &doc.segments[right.segment + 1..(right.segment + 1 + context).min(doc.segments.len())],
        );
        let segment_text = segments
            .iter()
            .map(|&k| doc.segments[k].text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let ids = segments
            .iter()
            .map(|&k| &doc.segments[k].id)
            .collect::<Vec<_>>();
        Ok(json!({"match":kind,"ratio":round_to(h.score,4),
            "timing":if timed{"word"}else{"segment"},"segment_ids":ids,"word_indices":timed.then_some(words),
            "speaker_id":left.speaker.filter(|_|same),"speaker_ids":speakers,"text":text,"segment_text":segment_text,
            "context":{"before":before,"after":after}}))
    }
}

pub(in crate::features::native) fn find(request: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        phrase: String,
        transcript: Option<Value>,
        transcripts: Option<Vec<Value>>,
        fuzzy: Option<f64>,
        #[serde(default = "one")]
        context: usize,
    }
    fn one() -> usize {
        1
    }
    let Request {
        phrase,
        transcript,
        transcripts,
        fuzzy,
        context,
    } = parse(request)?;
    check(
        request.get("transcript").is_some() != request.get("transcripts").is_some(),
        "provide one transcript or a list of transcripts",
    )?;
    let docs = transcripts.unwrap_or_else(|| transcript.into_iter().collect());
    check(
        (1..=100).contains(&docs.len()) && context <= 10,
        "expected 1..100 transcripts and context 0..10",
    )?;
    check(
        phrase.chars().count() <= 500,
        "phrase exceeds 500 characters",
    )?;
    let mut needle = vec![];
    fold(&phrase, &mut needle, |_, _| {})?;
    check(!needle.is_empty(), "empty normalized phrase")?;
    if let Some(t) = fuzzy {
        check(
            (0.5..=1.).contains(&t) && needle.len() <= 64,
            "expected fuzzy 0.5..1 and at most 64 normalized characters",
        )?
    }
    let literal = phrase.replace(char::is_whitespace, "");
    let mut hits = vec![];
    let mut summaries = vec![];
    let mut budget = 16usize * 1024 * 1024;
    for raw in &docs {
        check(
            raw.is_object(),
            "inline transcript documents required, no file paths",
        )?;
        let doc: Transcript = parse(raw)?;
        let stream = Stream::build(&doc)?;
        let found = locate(&stream.chars, &needle, fuzzy)?;
        let count = found.len();
        check(
            hits.len() + count <= 10000,
            "too many hits, narrow the search",
        )?;
        let source = raw["source"]["filename"].as_str();
        let id = raw["id"].as_str();
        let mut timed_hits: Vec<_> = found
            .into_iter()
            .map(|h| {
                // ASR timestamps may overlap by up to 10 ms. The first token
                // need not start earliest and the last need not finish latest.
                let mut start = f64::INFINITY;
                let mut end = 0f64;
                for pos in &stream.positions[h.start..h.end] {
                    let piece = &stream.pieces[pos.piece];
                    start = start.min(piece.start);
                    end = end.max(piece.end);
                }
                (start, end, h)
            })
            .collect();
        timed_hits.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.start.cmp(&b.2.start))
        });
        for (start, end, h) in timed_hits {
            let mut row = stream.hit(h, &doc, &literal, context)?;
            row["start"] = json!(start);
            row["end"] = json!(end);
            row["source"] = json!(source);
            row["transcript_id"] = json!(id);
            // Context and identifiers repeat in each hit. Bound all returned text.
            budget = budget
                .checked_sub(row.to_string().len())
                .ok_or("search result too large, narrow the search")?;
            hits.push(row);
        }
        let timed = !doc.segments.is_empty()
            && doc
                .segments
                .iter()
                .all(|s| s.words.as_ref().is_some_and(|w| !w.is_empty()));
        summaries.push(json!({"source":source,"transcript_id":id,"language":doc.language,"segments":doc.segments.len(),"words":stream.words,"word_timed":timed,"hits":count}));
    }
    Ok(
        json!({"phrase":phrase,"normalized_phrase":needle.iter().collect::<String>(),"normalization":NORMALIZATION,
        "fuzzy":fuzzy,"context":context,"count":hits.len(),"hits":hits,"transcripts":summaries}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript(text: &str) -> Value {
        json!({"segments":[{"id":"s","start":1,"end":3,"text":text}]})
    }

    #[test]
    fn exact_matches_are_local_to_the_hit() {
        let r = find(&json!({"phrase":"ガード","transcript":transcript("ｶﾞｰﾄﾞ ガード")})).unwrap();
        assert_eq!(r["hits"][0]["match"], "normalized");
        assert_eq!(r["hits"][1]["match"], "exact");
        let r =
            find(&json!({"phrase":"design!","transcript":transcript("design design!")})).unwrap();
        assert_eq!(r["hits"][0]["match"], "normalized");
        assert_eq!(r["hits"][1]["match"], "exact");
        let r = find(&json!({"phrase":"音響設計","transcript":{"segments":[
            {"id":"s","start":1,"end":3,"text":"音響、設計","words":[
                {"text":"音響","start":1,"end":2},{"text":"、","start":2,"end":2.1},
                {"text":"設計","start":2.1,"end":3}
            ]}
        ]}}))
        .unwrap();
        assert_eq!(r["hits"][0]["text"], "音響、設計");
        assert_eq!(r["hits"][0]["match"], "normalized");
    }

    #[test]
    fn width_case_and_voiced_kana_keep_the_original_text() {
        let r =
            find(&json!({"phrase":"ガード strasse","transcript":transcript("「ｶﾞ－ﾄﾞ Straße！」")}))
                .unwrap();
        assert_eq!(r["count"], 1);
        let h = &r["hits"][0];
        assert_eq!(h["text"], "ｶﾞ－ﾄﾞ Straße");
        assert_eq!(h["match"], "normalized");
        assert_eq!(h["timing"], "segment");
        assert!(h["word_indices"].is_null());
    }

    #[test]
    fn a_word_and_a_segment_without_words_never_give_an_editable_word_range() {
        let doc = json!({"segments":[
           {"id":"a","start":0,"end":1,"text":"Sound", "speaker_id":"A",
            "words":[{"start":0.2,"end":1,"text":"Sound","speaker_id":null}]},
           {"id":"b","start":1,"end":2,"text":"design","speaker_id":"A"}
        ]});
        let r = find(&json!({"transcript":doc,"phrase":"sound design"})).unwrap();
        let h = &r["hits"][0];
        assert_eq!(h["text"], "Sound design");
        assert_eq!(h["timing"], "segment");
        assert!(h["word_indices"].is_null() && h["speaker_id"].is_null());
        assert_eq!(h["speaker_ids"], json!(["A"]));
        assert_eq!(h["start"], 0.2);
    }

    #[test]
    fn approximate_matches_never_displace_exact_ones() {
        let r=find(&json!({"transcripts":[transcript("colour color"),transcript("COL-OR")],"phrase":"color","fuzzy":0.8})).unwrap();
        assert_eq!(r["count"], 3);
        assert_eq!(r["hits"][0]["match"], "approximate");
        assert_eq!(r["hits"][0]["ratio"], 0.9091);
        assert_eq!(r["hits"][1]["match"], "exact");
        assert_eq!(r["hits"][2]["match"], "normalized");
    }

    #[test]
    fn invalid_timing_indices_and_expensive_searches_are_rejected() {
        for word in [
            json!({"index":4,"start":1,"end":2,"text":"x"}),
            json!({"start":1,"end":4,"text":"x"}),
        ] {
            let mut t = transcript("x");
            t["segments"][0]["words"] = json!([word]);
            assert!(find(&json!({"transcript":t,"phrase":"x"})).is_err());
        }
        assert!(
            find(&json!({"transcript":transcript("x"),"phrase":"x".repeat(65),"fuzzy":0.8}))
                .is_err()
        );
        assert!(find(&json!({"transcript":transcript(&"a".repeat(40000)),"phrase":"a".repeat(64),"fuzzy":0.5})).is_err());
    }
}
