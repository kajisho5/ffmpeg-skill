//! Words nobody is to hear: where they are said, the sound in their place, and the same words in a subtitle
//! file. One rule says what a word is, for the sound and for the file; in doubt more is hidden, not less.

use crate::heard::Word;

/// Seconds before and behind a word that go with it: where a word begins is heard to about a tenth.
const BEFORE: f64 = 0.08;
const BEHIND: f64 = 0.12;
/// A number of so many digits is found inside of a longer one too.
const DIGITS: usize = 3;
const STARS: &str = "***";

/// A letter that counts, and where it stands.
struct Letter {
    c: char,
    from: usize,
    to: usize,
    /// A word may begin here, and another one have ended.
    begins: bool,
}

/// Letters of writing that has no spaces between words, or that hangs more on a name without one.
fn joined_up(c: char) -> bool {
    matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1100}'..='\u{11ff}' | '\u{1780}'..='\u{17ff}'
        | '\u{3005}'..='\u{3007}' | '\u{3041}'..='\u{318f}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'
        | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ff9f}' | '\u{20000}'..='\u{3ffff}')
}

/// Where the markup that begins here ends. A name inside of it (`<v Ann>`) is text like any other.
fn markup(text: &str) -> Option<usize> {
    let inside = &text[1..text
        .find(['>', '\n'])
        .filter(|i| text[*i..].starts_with('>'))?];
    let voice = inside.starts_with("v ") || inside.starts_with("v.");
    match inside.find(' ').filter(|_| voice) {
        Some(space) => Some(space + 2),
        None => Some(inside.len() + 2),
    }
}

/// The character written by name or number that begins here (`&nbsp;`, `&#233;`, `&eacute;`), and how long its
/// name is. An accent may be left out.
fn by_name(text: &str) -> Option<(char, usize)> {
    let end = text.char_indices().take(12).find(|(_, c)| *c == ';')?.0;
    let name = &text[1..end];
    let number = |n: &str| match n.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => n.parse().ok(),
    };
    const ACCENTS: [&str; 9] = [
        "acute", "grave", "circ", "tilde", "uml", "ring", "cedil", "caron", "slash",
    ];
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "shy" => '\u{ad}',
        "lrm" => '\u{200e}',
        "rlm" => '\u{200f}',
        "szlig" => 'ß',
        "ntilde" => 'ñ',
        _ => match name.strip_prefix('#') {
            Some(n) => char::from_u32(number(n)?)?,
            None => {
                let (first, rest) = (name.chars().next()?, name.get(1..)?);
                (first.is_ascii_alphabetic() && ACCENTS.contains(&rest)).then_some(first)?
            }
        },
    };
    Some((c, end + 1))
}

/// A letter as it is compared: a wide or a half-wide one as the usual one, and without the accent that may be a
/// sign of its own (`é` and `e` with one behind it are the same). The marks of kana are no accents.
fn plain(c: char) -> char {
    use unicode_normalization::char::{decompose_canonical, decompose_compatible};
    let mut first = None;
    let mut take = |d: char| {
        first.get_or_insert(d);
    };
    match c {
        '\u{ff01}'..='\u{ff5e}' => return char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{ff61}'..='\u{ffdc}' => decompose_compatible(c, &mut take),
        '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}' => return c,
        c => decompose_canonical(c, &mut take),
    }
    first.unwrap_or(c)
}

/// The letters of a text, `at` bytes into another one.
fn letters(text: &str, at: usize) -> Vec<Letter> {
    let mut out: Vec<Letter> = vec![];
    let mut gap = true;
    let mut skip = 0;
    for (i, c) in text.char_indices() {
        if i < skip {
            continue;
        }
        if let Some(end) = (c == '<').then(|| markup(&text[i..])).flatten() {
            skip = i + end;
            continue;
        }
        let named = (c == '&').then(|| by_name(&text[i..])).flatten();
        let (c, long) = named.unwrap_or((c, c.len_utf8()));
        skip = i + long;
        // a sign that belongs to the letter before it: が and a Korean syllable in parts are the letters they make
        let own = out.last_mut().filter(|l| l.to == at + i);
        let sign = plain(c);
        if let Some(l) = own.filter(|l| joined_up(l.c))
            && let Some(both) = unicode_normalization::char::compose(l.c, sign)
        {
            (l.c, l.to) = (both, at + skip);
            continue;
        }
        let plain = sign;
        if crate::chars::combining(plain)
            || matches!(plain, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}')
        {
            // an accent on its own, and what nobody sees, stand in the middle of a word
            if let Some(l) = out.last_mut().filter(|l| l.to == at + i) {
                l.to = at + skip;
            }
            continue;
        }
        if !(plain.is_alphanumeric() || plain == 'ー') {
            gap = true;
            continue;
        }
        let before = out.last().is_some_and(|l| joined_up(l.c));
        for c in plain
            .to_lowercase()
            .filter(|c| c.is_alphanumeric() || *c == 'ー')
        {
            out.push(Letter {
                c,
                from: at + i,
                to: at + skip,
                begins: gap || before || joined_up(c),
            });
            gap = false;
        }
    }
    // a second letter out of one sign is no beginning
    for i in 1..out.len() {
        out[i].begins &= out[i].from != out[i - 1].from;
    }
    out
}

/// The words of a list: `Ann, 090`.
pub fn list(given: &[String]) -> Vec<String> {
    let all = given.iter().flat_map(|g| g.split([',', '、', '，']));
    let mut out: Vec<String> = vec![];
    for w in all.map(str::trim).filter(|w| !letters(w, 0).is_empty()) {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
    }
    out
}

/// Where a word stands among these letters: the first and behind the last.
fn places(all: &[Letter], wanted: &str) -> Vec<(usize, usize)> {
    let wanted: Vec<char> = letters(wanted, 0).into_iter().map(|l| l.c).collect();
    let number = wanted.len() >= DIGITS && wanted.iter().all(char::is_ascii_digit);
    let bound = |i: usize| number || all.get(i).is_none_or(|l| l.begins);
    let mut out = vec![];
    let mut i = 0;
    while i + wanted.len() <= all.len() {
        let end = i + wanted.len();
        if bound(i) && bound(end) && all[i..end].iter().zip(&wanted).all(|(l, w)| l.c == *w) {
            out.push((i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// What was found in the sound.
pub struct Said {
    /// For each of the words when it is said: seconds, from and to.
    pub times: Vec<Vec<(f64, f64)>>,
    /// All that was heard, with stars for what is hidden.
    pub heard: String,
}

/// Where each of the words is said. What was heard as one word is hidden as one: `Ann-Marie` for `Ann`.
pub fn said(words: &[Word], wanted: &[String], gap: &str) -> Said {
    let mut all = vec![];
    let mut of = vec![];
    for (n, w) in words.iter().enumerate() {
        let own = letters(&w.text, 0);
        of.extend(own.iter().map(|_| n));
        all.extend(own);
    }
    // whose first letter and last letter belong to which word
    let found: Vec<Vec<(usize, usize)>> = wanted
        .iter()
        .map(|w| {
            places(&all, w)
                .iter()
                .map(|(a, b)| (of[*a], of[*b - 1]))
                .collect()
        })
        .collect();
    let mut with = vec![None; words.len()];
    for (k, (a, b)) in found.iter().flatten().enumerate() {
        with[*a..=*b].fill(Some(k));
    }
    let mut heard: Vec<&str> = vec![];
    for (n, w) in words.iter().enumerate() {
        match with[n] {
            None => heard.push(w.text.trim()),
            Some(_) if n > 0 && with[n] == with[n - 1] => {}
            Some(_) => heard.push(STARS),
        }
    }
    // a word can last until after the one behind it
    let time = |(a, b): &(usize, usize)| {
        let all = &words[*a..=*b];
        let start = all.iter().map(|w| w.start).fold(f64::INFINITY, f64::min);
        (start, all.iter().map(|w| w.end).fold(start, f64::max))
    };
    Said {
        times: found.iter().map(|f| f.iter().map(time).collect()).collect(),
        heard: heard.join(gap),
    }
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

/// A subtitle file (.srt, .vtt) with the words as stars, and how many there were: its times and everything else
/// as they were. A name that goes on in the next cue is found too.
pub fn starred_file(file: &str, wanted: &[String]) -> (String, usize) {
    let lines: Vec<&str> = file.split_inclusive('\n').collect();
    let times = |l: &str| crate::captions::cue_shape(l, |c| c.is_ascii_digit());
    let mut all = vec![];
    // the piece of text each letter is in: a cue
    let mut of = vec![];
    let (mut at, mut piece) = (0, 0);
    for (i, l) in lines.iter().enumerate() {
        let number = l.trim().parse::<u64>().is_ok() && lines.get(i + 1).is_some_and(|n| times(n));
        if times(l) || number || l.trim().is_empty() {
            piece += 1;
        } else {
            let own = letters(l, at);
            of.extend(own.iter().map(|_| piece));
            all.extend(own);
        }
        at += l.len();
    }
    let mut hits: Vec<(usize, usize)> = wanted.iter().flat_map(|w| places(&all, w)).collect();
    hits.sort_unstable();
    let mut joined: Vec<(usize, usize)> = vec![];
    for h in hits {
        match joined.last_mut() {
            Some(l) if h.0 < l.1 => l.1 = l.1.max(h.1),
            _ => joined.push(h),
        }
    }
    let (mut out, mut done) = (String::new(), 0);
    for (a, b) in &joined {
        let mut i = *a;
        while i < *b {
            let n = (i..*b).take_while(|n| of[*n] == of[i]).count();
            let (from, to) = (all[i].from, all[i + n - 1].to);
            out += &file[done..from];
            out += STARS;
            // markup that begins or ends in the middle of it still does
            let mut rest = &file[from..to];
            while let Some(open) = rest.find('<') {
                let Some(end) = markup(&rest[open..]) else {
                    break;
                };
                out += &rest[open..open + end];
                rest = &rest[open + end..];
            }
            done = to;
            i += n;
        }
    }
    out += &file[done..];
    (out, joined.len())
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
    fn stars(text: &str, list: &str) -> String {
        starred_file(text, &wanted(list)).0
    }

    #[test]
    fn a_name_is_found_as_a_whole_word() {
        let w = words("Ann, I am planning Ann's trip to New York");
        let found = said(&w, &wanted("ann, new york, Bob"), " ");
        assert_eq!(found.times[0], [(0.0, 0.5), (4.0, 4.5)]);
        assert_eq!(found.times[1], [(7.0, 8.5)]);
        assert!(found.times[2].is_empty());
        assert_eq!(found.heard, "*** I am planning *** trip to ***");
    }

    #[test]
    fn a_part_of_what_was_heard_as_one_word_hides_all_of_it() {
        let w = words("Ann-Marie 090-1234-5678 d'Anna İstanbul 09012345678");
        let found = said(&w, &wanted("ann, 090, Anna, istanbul"), " ");
        assert_eq!(
            found.times.iter().map(Vec::len).collect::<Vec<_>>(),
            [1, 2, 1, 1]
        );
        assert_eq!(found.heard, "*** *** *** *** ***");
    }

    #[test]
    fn where_words_have_no_spaces_a_part_of_one_is_enough() {
        let found = said(
            &words("電話は 0901234 です 김민수는"),
            &wanted("090、電話, 민수"),
            "",
        );
        assert_eq!(
            found.times,
            [vec![(1.0, 1.5)], vec![(0.0, 0.5)], vec![(3.0, 3.5)]]
        );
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
        let (out, n) = starred_file(srt, &wanted("Ann,New York,90"));
        assert_eq!(
            out,
            "1\r\n00:00:01,000 --> 00:00:02,000\r\n<i>***</i> lives in ***, Annette\r\n\r\n90\r\n00:00:03,000 --> 00:00:04,000\r\n*** years\r\n"
        );
        assert_eq!(n, 3);
    }

    #[test]
    fn an_arrow_in_what_is_said_is_no_time() {
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nAnn --> office\n\n2\n00:00:03,000 --> 00:00:04,000\nBob\n";
        assert_eq!(
            stars(srt, "Ann,Bob"),
            srt.replace("Ann", "***").replace("Bob", "***")
        );
    }

    #[test]
    fn a_name_is_found_through_markup_cues_and_languages() {
        assert_eq!(
            stars("<i>New</i> <i>York</i>", "New York"),
            "<i>***</i><i></i>"
        );
        assert_eq!(
            stars("<v Ann Lee>Hi <00:01.000><c>An</c>n", "Ann"),
            "<v *** Lee>Hi <00:01.000><c>***</c>"
        );
        assert_eq!(
            stars(
                "00:01 --> 00:02\nIn New\n\n00:02 --> 00:03\nYork now\n",
                "New York"
            ),
            "00:01 --> 00:02\nIn ***\n\n00:02 --> 00:03\n*** now\n"
        );
        assert_eq!(stars("担当の山田です", "Yamada,山田"), "担当の***です");
        assert_eq!(
            stars("planning a < b with Ann", "Ann,b"),
            "planning a < *** with ***"
        );
        // two ways to write one letter, and a name without its accent
        for name in ["Jose", "Jos\u{e9}", "Jose\u{301}"] {
            let text = "Jose\u{301}, Jose, Jos\u{e9}, Jos&eacute;, Jos&#xe9; and Josef";
            assert_eq!(stars(text, name), "***, ***, ***, ***, *** and Josef");
        }
        assert_eq!(
            stars("Ann&nbsp;Lee, A&shy;nn &amp; Bob", "Ann Lee,Ann,Bob"),
            "***, *** &amp; ***"
        );
        assert_eq!(stars("AT&T; Ann", "Ann"), "AT&T; ***");
        // the marks of kana make another letter, in one sign or in two, wide or not
        assert_eq!(
            stars("かき か\u{3099}き がき ｶﾞｷ", "がき"),
            "かき *** *** ｶﾞｷ"
        );
        assert_eq!(stars("ヤマダ ﾔﾏﾀﾞ ヤマタ", "ヤマダ"), "*** *** ヤマタ");
        assert_eq!(stars("\u{1100}\u{1175}\u{11b7} 김", "김"), "*** ***");
    }
}
