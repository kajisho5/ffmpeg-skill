//! Names and terms as they are to be written: a list with one on each line, `heard=right` where it is
//! known what they are taken for. It is compared with a text whatever the capitals, spaces, hyphens and
//! widths of the letters are.

use crate::chars::{casefold, category};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub right: String,
    /// What is heard instead.
    pub heard: Option<String>,
}

/// The names of a list; an empty line and one that begins with `# ` say nothing.
pub fn read(text: &str) -> Vec<Name> {
    let lines = text.lines().map(str::trim);
    let named = lines.filter(|l| !l.is_empty() && !l.starts_with("# ") && *l != "#");
    let name = |l: &str| match l.split_once('=') {
        Some((heard, right)) if !heard.trim().is_empty() && !right.trim().is_empty() => Name {
            right: right.trim().into(),
            heard: Some(heard.trim().into()),
        },
        _ => Name {
            right: l.into(),
            heard: None,
        },
    };
    named.map(name).collect()
}

/// A place where a name is written another way: what stands there, and how it is to be written.
#[derive(Clone, Debug, PartialEq)]
pub struct Odd {
    pub written: String,
    pub right: String,
}

/// So short a name is an ordinary word when it is written another way (IT, US): it is only looked for
/// as `heard=right`.
const SHORT: usize = 3;

/// Every place of `text` that writes a name another way than the list. One whose first letter alone is
/// large or small is left: it may begin a sentence, or be an ordinary word (Apple).
pub fn odd(text: &str, names: &[Name]) -> Vec<Odd> {
    let letters: Vec<char> = text.chars().collect();
    let (bare, at) = bare(&letters);
    // where each name stands, whichever way it is written: from, to, and the name
    let mut found: Vec<(usize, usize, Odd)> = vec![];
    for n in names {
        for (look, heard) in [(Some(&n.right), false), (n.heard.as_ref(), true)] {
            let Some(look) = look else { continue };
            let wanted = self::bare(&look.chars().collect::<Vec<_>>()).0;
            if wanted.is_empty() || !heard && wanted.len() <= SHORT {
                continue;
            }
            for i in 0..(bare.len() + 1).saturating_sub(wanted.len()) {
                if bare[i..i + wanted.len()] != wanted[..] {
                    continue;
                }
                let (from, to) = (at[i], at[i + wanted.len() - 1] + 1);
                if !whole(&letters, from, to) {
                    continue;
                }
                let written: String = letters[from..to].iter().collect();
                let right = n.right.clone();
                found.push((from, to, Odd { written, right }));
            }
        }
    }
    // ffmpeg-skill is no other way to write FFmpeg when it is a name of its own
    let within = |f: &(usize, usize, Odd)| {
        let longer = |o: &(usize, usize, Odd)| {
            o.0 <= f.0 && f.1 <= o.1 && o.1 - o.0 > f.1 - f.0 && o.2.written == o.2.right
        };
        found.iter().any(longer)
    };
    let mut out: Vec<(usize, usize, Odd)> = found
        .iter()
        .filter(|f| f.2.written != f.2.right && !only_first(&f.2.written, &f.2.right) && !within(f))
        .cloned()
        .collect();
    out.sort_by_key(|f| (f.0, f.1));
    out.dedup_by_key(|f| (f.0, f.1));
    out.into_iter().map(|f| f.2).collect()
}

/// The same but for the case of the first letter.
fn only_first(a: &str, b: &str) -> bool {
    let (mut a, mut b) = (a.chars(), b.chars());
    let (x, y) = (a.next(), b.next());
    x.map(|c| casefold(&c.to_string())) == y.map(|c| casefold(&c.to_string()))
        && a.as_str() == b.as_str()
}

/// The letters and digits alone, small and of one width, and where each comes from.
fn bare(letters: &[char]) -> (Vec<char>, Vec<usize>) {
    let mut out = (vec![], vec![]);
    for (i, c) in letters.iter().enumerate() {
        let small = casefold(&c.nfkc().collect::<String>());
        for s in small.chars().filter(|s| !gap(*s)) {
            out.0.push(s);
            out.1.push(i);
        }
    }
    out
}

/// A space or a mark between letters.
fn gap(c: char) -> bool {
    c.is_whitespace() || category(c).starts_with(['P', 'Z', 'C'])
}

/// Whether `from..to` is not the inside of a longer word. Japanese, Chinese and Korean put words side by
/// side, and so does a name in Latin letters among them.
fn whole(letters: &[char], from: usize, to: usize) -> bool {
    let joins = |i: Option<usize>| {
        let c = i.and_then(|i| letters.get(i));
        c.is_some_and(|c| c.is_alphanumeric() && !side_by_side(*c))
    };
    let before = joins(from.checked_sub(1)) && joins(Some(from));
    !before && !(joins(Some(to - 1)) && joins(Some(to)))
}

/// A letter of a script that sets no space between its words, or whose endings follow a name at once.
fn side_by_side(c: char) -> bool {
    matches!(c, '\u{0e00}'..='\u{0eff}' | '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{d7ff}'
        | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ffdc}' | '\u{20000}'..='\u{3ffff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(text: &str, list: &str) -> Vec<String> {
        let odd = odd(text, &read(list)).into_iter();
        odd.map(|o| format!("{} > {}", o.written, o.right))
            .collect()
    }

    #[test]
    fn a_name_is_found_however_it_is_written() {
        let list = "# names\nFFmpeg\nClaude Code\n\nGitHub\n";
        assert_eq!(read(list).len(), 3);
        assert_eq!(
            seen(
                "ffmpeg, Git Hub and claude-code; FFmpeg's ＦＦｍｐｅｇ",
                list
            ),
            [
                "ffmpeg > FFmpeg",
                "Git Hub > GitHub",
                "claude-code > Claude Code",
                "ＦＦｍｐｅｇ > FFmpeg"
            ]
        );
        assert!(seen("FFmpeg by Claude Code on GitHub. unffmpegged", list).is_empty());
        assert_eq!(
            seen(
                "今日はffmpegの話、クロードコードで",
                "FFmpeg\nクロード コード"
            ),
            ["ffmpeg > FFmpeg", "クロードコード > クロード コード"]
        );
    }

    #[test]
    fn what_may_be_an_ordinary_word_is_left() {
        assert!(seen("it tells us of an apple", "IT\nUS\nApple").is_empty());
        assert_eq!(
            seen("f f m peg, i tee", "ffm peg=FFmpeg\ni tee=IT"),
            ["f f m peg > FFmpeg", "i tee > IT"]
        );
        // the longer name is right as it stands
        assert!(seen("run ffmpeg-skill", "FFmpeg\nffmpeg-skill").is_empty());
    }
}
