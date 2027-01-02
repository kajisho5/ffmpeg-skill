//! Suggestions for the reviewer. The transcript, the speech cache and the clock
//! are read-only. Only an accepted suggestion becomes an ordinary edit.fix.
use editing::facts::{Heard, Word};
use ffskill::cache::short;
use ffskill::names;
use pinyin::ToPinyin;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const MAX: usize = 32;

#[derive(Default)]
pub struct Glossary {
    // Group by pronunciation, ignoring tone. Compare spellings before offering a change.
    terms: HashMap<Vec<&'static str>, Vec<String>>,
    aliases: HashMap<String, Vec<String>>,
    longest: usize,
}

fn syllable(c: char) -> Option<&'static str> {
    c.to_pinyin().map(|p| p.plain())
}

struct Letter {
    word: usize,
    offset: usize,
    original: char,
    sound: &'static str,
}

// Keep every other character in a touched word, including punctuation.
// A multi-word fix must resolve every affected timestamp or none at all.
fn replacements(
    part: &[Letter],
    right: &str,
    explicit: bool,
    words: &[Word],
    times: &[Option<f64>],
) -> Option<Vec<Value>> {
    if right.chars().count() != part.len() {
        return None;
    }
    let mut edits = std::collections::BTreeMap::new();
    for (letter, new) in part.iter().zip(right.chars()) {
        if letter.original == new {
            continue;
        }
        if !explicit && !edits.is_empty() {
            return None;
        }
        let text = edits
            .entry(letter.word)
            .or_insert_with(|| words[letter.word].text.chars().collect::<Vec<_>>());
        text[letter.offset] = new;
    }
    if edits.is_empty() {
        return None;
    }
    edits
        .into_iter()
        .map(|(k, text)| Some(json!([times[k]?, text.into_iter().collect::<String>()])))
        .collect()
}

impl Glossary {
    pub fn read(file: Option<String>) -> Option<Self> {
        file.map(|f| {
            let text = ffskill::analysis::read_text_or_die(&f, "--glossary");
            let list = Self::parse(&text);
            if list.longest == 0 && list.aliases.is_empty() {
                ffskill::state::die(
                    "--glossary: supply Chinese phrases of 3–32 characters or HEARD=RIGHT pairs",
                );
            }
            list
        })
    }

    fn parse(text: &str) -> Self {
        let mut list = Self::default();
        for n in names::read(text) {
            let key = n.heard.as_ref().unwrap_or(&n.right);
            let len = key.chars().count();
            if len > MAX || n.right.chars().count() > MAX {
                continue;
            }
            let sounds = key.chars().map(syllable).collect::<Option<Vec<_>>>();
            if let Some(alias) = n.heard {
                if sounds.is_some() {
                    list.longest = list.longest.max(len);
                }
                list.aliases.entry(alias).or_default().push(n.right);
            } else if let Some(sounds) = sounds
                && len >= 3
            {
                list.longest = list.longest.max(len);
                list.terms.entry(sounds).or_default().push(n.right);
            }
        }
        list
    }

    fn alternatives<'a>(
        &'a self,
        part: &[Letter],
        heard: &str,
    ) -> Option<(&'static str, &'a [String])> {
        if let Some(pairs) = self.aliases.get(heard) {
            return Some(("alias", pairs));
        }
        if part.len() < 3 {
            return None;
        }
        let sounds: Vec<_> = part.iter().map(|x| x.sound).collect();
        let terms = self.terms.get(&sounds)?;
        if terms.iter().any(|t| t == heard) {
            return None;
        }
        Some(("pinyin", terms))
    }

    pub fn check(&self, h: &Heard) -> Vec<Value> {
        let zh = h
            .language
            .split(['-', '_'])
            .next()
            .is_some_and(|l| l.eq_ignore_ascii_case("zh"));
        let mut out = vec![];
        let mut latest = 0.0_f64;
        // A timestamp must pick the same word in the portable page (ms) and on
        // the original clock. Earlier overlapping words win ties in plan::at.
        let times: Vec<_> = h
            .words
            .iter()
            .map(|w| {
                let millis = ((w.start + w.end) * 500.0).round();
                let t = millis / 1000.0;
                let unique = (latest * 1000.0).round() < millis && w.start < t && t < w.end;
                latest = latest.max(w.end);
                unique.then_some(t)
            })
            .collect();
        for (number, s) in h.sentences.iter().enumerate() {
            let mut run = vec![];
            for i in s.from..s.to {
                let word = &h.words[i];
                if h.cue_starts.binary_search(&i).is_ok()
                    || (i > s.from && word.start - h.words[i - 1].end > 0.6)
                {
                    run.clear();
                }
                let mut add =
                    |from: usize, heard: &str, right: &str, basis: &str, fix: Vec<Value>| {
                        out.push(json!({"sentence":number+1, "from":from,"to":i+1,
                        "source":[short(h.words[from].start),short(word.end)],
                        "heard":heard,"suggested":right,"basis":basis,"fix":fix}));
                    };
                if let Some(alternatives) = self.aliases.get(&word.text)
                    && let Some(t) = times[i]
                {
                    for right in alternatives {
                        if right != &word.text {
                            add(i, &word.text, right, "alias", vec![json!([t, right])]);
                        }
                    }
                }
                if !zh || self.longest == 0 {
                    continue;
                }
                for (offset, c) in word.text.chars().enumerate() {
                    let Some(sound) = syllable(c) else {
                        run.clear();
                        continue;
                    };
                    run.push(Letter {
                        word: i,
                        offset,
                        original: c,
                        sound,
                    });
                    if run.len() > self.longest {
                        run.remove(0);
                    }
                    // Longest context first. Never join across punctuation or cues.
                    for start in 0..run.len() {
                        let part = &run[start..];
                        let heard: String = part.iter().map(|x| x.original).collect();
                        let Some((basis, terms)) = self.alternatives(part, &heard) else {
                            continue;
                        };
                        if basis == "alias" && heard == word.text && part[0].word == i {
                            continue;
                        }
                        for right in terms {
                            if let Some(fix) =
                                replacements(part, right, basis == "alias", &h.words, &times)
                            {
                                add(part[0].word, &heard, right, basis, fix);
                            }
                        }
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        out.retain(|v| seen.insert((v["from"].as_u64(), v["to"].as_u64(), v["fix"].to_string())));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spoken(parts: &[&str]) -> Heard {
        let words = parts
            .iter()
            .enumerate()
            .map(|(i, w)| Word {
                start: i as f64,
                end: i as f64 + 1.0,
                text: w.to_string(),
                sure: 0.8,
            })
            .collect();
        Heard::new(words, vec![], "zh-TW".into(), "test".into(), true)
    }

    #[test]
    fn tone_differences_and_substrings_keep_word_boundaries() {
        let glossary = Glossary::parse("口播素材\n改到滿意\n改到滿意");
        let h = spoken(&["先看口播", "素菜，", "改刀", "滿意了"]);
        let hits = glossary.check(&h);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!(hits[0]["fix"], json!([[1.5, "素材，"]]));
        assert_eq!(hits[1]["fix"], json!([[2.5, "改到"]]));
        assert_eq!(hits[0]["source"], json!([0.0, 2.0]));
        assert_eq!(h.words[1].text, "素菜，");
    }

    #[test]
    fn no_guess_across_a_boundary_or_at_an_ambiguous_time() {
        let glossary = Glossary::parse("口播素材\n素材\n改到滿意");
        for words in [
            &["口播素材", "素菜"],
            &["口播，", "素菜"],
            &["口播", "素人"],
            &["改刀", "满艺"],
        ] {
            assert!(glossary.check(&spoken(words)).is_empty());
        }
        let mut h = spoken(&["口播", "素菜"]);
        h.cue_starts = vec![0, 1];
        assert!(glossary.check(&h).is_empty());
        h.cue_starts.clear();
        h.language = "ja".into();
        assert!(glossary.check(&h).is_empty());
        h.language = "zh".into();
        h.words[0].end = 1.7;
        assert!(glossary.check(&h).is_empty());
    }

    #[test]
    fn alias_never_targets_an_earlier_word_in_a_millisecond_tie() {
        let mut h = spoken(&["earlier", "ffm"]);
        h.words[0].end = 2.007;
        h.words[1].start = 1.987;
        h.words[1].end = 2.027;
        let glossary = Glossary::parse("ffm=FFmpeg");
        assert!(glossary.check(&h).is_empty());
        h.words[0].end = 2.006;
        assert_eq!(glossary.check(&h)[0]["fix"], json!([[2.007, "FFmpeg"]]));
    }

    #[test]
    fn explicit_aliases_and_competing_spellings_are_choices() {
        let glossary = Glossary::parse("素菜=素材\n素菜=素才\nffm=FFmpeg");
        let hits = glossary.check(&spoken(&["素", "菜", "ffm"]));
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().all(|v| v["basis"] == "alias"));
        assert_eq!(hits[2]["fix"], json!([[2.5, "FFmpeg"]]));
    }
}
