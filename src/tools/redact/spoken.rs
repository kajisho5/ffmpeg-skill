//! Words nobody is to hear: where they are said, the sound in their place, and the same words in a subtitle
//! file.

use crate::heard::Word;
use editing::breaks::unspaced;

/// Seconds before and behind a word that go with it: where a word begins is heard to about a tenth.
const BEFORE: f64 = 0.08;
const BEHIND: f64 = 0.12;

/// The letters of a text that count, each with the place of its first byte and the place behind it.
fn letters(text: &str) -> Vec<(char, usize, usize)> {
    text.char_indices()
        .filter(|(_, c)| c.is_alphanumeric() || *c == 'ー')
        .flat_map(|(i, c)| {
            let plain = match c {
                '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
                c => c,
            };
            plain.to_lowercase().map(move |l| (l, i, i + c.len_utf8()))
        })
        .collect()
}

/// The words of a list: `Ann, 090`.
pub fn list(given: &[String]) -> Vec<String> {
    let all = given.iter().flat_map(|g| g.split([',', '、', '，']));
    let mut out: Vec<String> = vec![];
    for w in all.map(str::trim).filter(|w| !letters(w).is_empty()) {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
    }
    out
}

/// Where `wanted` stands among `all`, letter by letter: the first and behind the last. `begins`: whether a
/// word begins at a letter; where words have spaces a name is a whole word, its "'s" aside.
fn places(
    all: &[char],
    wanted: &[char],
    begins: impl Fn(usize) -> bool,
    spaced: bool,
) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i + wanted.len() <= all.len() {
        let end = i + wanted.len();
        let whole = |end: usize| end == all.len() || begins(end);
        let fits =
            !spaced || begins(i) && (whole(end) || all.get(end) == Some(&'s') && whole(end + 1));
        if all[i..end] == *wanted && fits {
            let end = if spaced && !whole(end) { end + 1 } else { end };
            out.push((i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Where each of the words is said: seconds, from and to.
pub fn said(words: &[Word], wanted: &[String], language: &str) -> Vec<Vec<(f64, f64)>> {
    let (mut all, mut of) = (vec![], vec![]);
    for (n, w) in words.iter().enumerate() {
        for (c, ..) in letters(&w.text) {
            all.push(c);
            of.push(n);
        }
    }
    let begins = |i: usize| i == 0 || of[i] != of[i - 1];
    let one = |w: &String| {
        let w: Vec<char> = letters(w).into_iter().map(|l| l.0).collect();
        places(&all, &w, begins, !unspaced(language))
            .into_iter()
            .map(|(a, b)| (words[of[a]].start, words[of[b - 1]].end))
            .collect()
    };
    wanted.iter().map(one).collect()
}

/// The stretches of sound that go: a little more than the words, those that touch as one.
pub fn stretches(said: &[Vec<(f64, f64)>]) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = said
        .iter()
        .flatten()
        .map(|(a, b)| ((a - BEFORE).max(0.0), b + BEHIND))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for s in all {
        match out.last_mut() {
            Some(l) if s.0 <= l.1 => l.1 = l.1.max(s.1),
            _ => out.push(s),
        }
    }
    out
}

/// The filters that take these stretches out of a track: nothing is heard there, or a tone.
pub fn filters(gone: &[(f64, f64)], tone: bool) -> String {
    let when: Vec<String> = gone
        .iter()
        .map(|(a, b)| format!("between(t,{a:.4},{b:.4})"))
        .collect();
    let when = when.join("+");
    // a filter is turned on and off between two blocks of samples, so the blocks are short
    let what = match tone {
        true => "aeval=exprs=0.12*sin(2*PI*1000*t):channel_layout=same",
        false => "volume=0",
    };
    format!("asetnsamples=n=64:p=0,{what}:enable='{when}'")
}

/// A text with every one of the words as stars.
pub fn starred(text: &str, wanted: &[String], spaced: bool) -> (String, usize) {
    let all = letters(text);
    let plain: Vec<char> = all.iter().map(|l| l.0).collect();
    // a word begins behind anything that is no letter; an apostrophe is inside one
    let begins = |i: usize| {
        i == 0
            || text[all[i - 1].2..all[i].1]
                .chars()
                .any(|c| !matches!(c, '\'' | '’'))
    };
    let mut hit: Vec<(usize, usize)> = vec![];
    for w in wanted {
        let w: Vec<char> = letters(w).into_iter().map(|l| l.0).collect();
        // `O'Neil` and "New York" are found whatever stands between their letters
        let found = places(&plain, &w, begins, spaced);
        hit.extend(found.iter().map(|(a, b)| (all[*a].1, all[*b - 1].2)));
    }
    hit.sort_unstable();
    let mut joined: Vec<(usize, usize)> = vec![];
    for h in hit {
        match joined.last_mut() {
            Some(l) if h.0 < l.1 => l.1 = l.1.max(h.1),
            _ => joined.push(h),
        }
    }
    let (mut out, mut at) = (String::new(), 0);
    for (a, b) in &joined {
        out += &text[at..*a];
        out += "***";
        at = *b;
    }
    out += &text[at..];
    (out, joined.len())
}

/// A subtitle file (.srt, .vtt) with the words as stars: its times and everything else as they were.
pub fn starred_file(file: &str, wanted: &[String], spaced: bool) -> (String, usize) {
    let lines: Vec<&str> = file.split_inclusive('\n').collect();
    let times = |l: &str| l.contains("-->");
    let (mut out, mut text, mut count) = (String::new(), String::new(), 0);
    let mut close = |text: &mut String, out: &mut String| {
        let (t, n) = starred(text, wanted, spaced);
        *out += &t;
        count += n;
        text.clear();
    };
    for (i, l) in lines.iter().enumerate() {
        let number = l.trim().parse::<u64>().is_ok() && lines.get(i + 1).is_some_and(|n| times(n));
        if times(l) || number || l.trim().is_empty() {
            close(&mut text, &mut out);
            out += l;
        } else {
            text += l;
        }
    }
    close(&mut text, &mut out);
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Word> {
        let word = |(i, w): (usize, &str)| Word {
            text: w.into(),
            start: i as f64,
            end: i as f64 + 0.5,
            sure: 1.0,
        };
        text.split(' ').enumerate().map(word).collect()
    }
    fn wanted(list: &str) -> Vec<String> {
        super::list(&[list.to_string()])
    }

    #[test]
    fn a_name_is_found_as_a_whole_word() {
        let w = words("Ann, I am planning Ann's trip to New York");
        let found = said(&w, &wanted("ann, new york, Bob"), "en");
        assert_eq!(found[0], [(0.0, 0.5), (4.0, 4.5)]);
        assert_eq!(found[1], [(7.0, 8.5)]);
        assert!(found[2].is_empty());
    }

    #[test]
    fn where_words_have_no_spaces_a_part_of_one_is_enough() {
        let found = said(&words("電話は 0901234 です"), &wanted("090、電話"), "ja");
        assert_eq!(found, [vec![(1.0, 1.5)], vec![(0.0, 0.5)]]);
    }

    #[test]
    fn what_touches_goes_as_one() {
        let gone = stretches(&[vec![(1.0, 1.5)], vec![(1.6, 2.0), (0.02, 0.1)]]);
        assert_eq!(gone.len(), 2);
        assert!(gone[0].0 == 0.0 && gone[1].0 < 1.0 && gone[1].1 > 2.0);
    }

    #[test]
    fn a_subtitle_file_keeps_everything_else() {
        let srt = "1\r\n00:00:01,000 --> 00:00:02,000\r\n<i>Ann</i> lives in New\r\nYork, Annette\r\n\r\n90\r\n00:00:03,000 --> 00:00:04,000\r\n90 years\r\n";
        let (out, n) = starred_file(srt, &wanted("Ann,New York,90"), true);
        assert_eq!(
            out,
            "1\r\n00:00:01,000 --> 00:00:02,000\r\n<i>***</i> lives in ***, Annette\r\n\r\n90\r\n00:00:03,000 --> 00:00:04,000\r\n*** years\r\n"
        );
        assert_eq!(n, 3);
        assert_eq!(
            starred("担当の山田です", &wanted("山田"), false).0,
            "担当の***です"
        );
    }
}
