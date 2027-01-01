//! `--lyrics`: the words of a song, line by line as they are sung, lit up letter by letter.

use super::Cue;
use crate::captions::strip_markup;
use crate::lyrics::{Letter, Song};

/// A line comes so long before it is sung and stays so long after, in seconds, where there is room.
const BEFORE: f64 = 0.5;
const AFTER: f64 = 0.4;

/// What is sung in one cue.
#[derive(Default)]
pub struct Sung {
    /// So many letters that count belong to a word that began in the cue before.
    skip: usize,
    /// How many letters that count each has, and when it is sung.
    letters: Vec<(usize, f64, f64)>,
}

/// Whether a letter has a sound; spaces and marks have none.
fn counts(c: char) -> bool {
    c.is_alphanumeric()
}

/// The lines as cues, as they are written; [`timed`] gives them their times once they are laid out.
pub fn cues(song: &Song) -> Vec<Cue> {
    let lines = song.lines.iter().enumerate();
    let mut out: Vec<Cue> = lines
        .map(|(n, l)| {
            let (start, end) = song.span(n);
            (start, end, l.text.clone())
        })
        .collect();
    roomy(&mut out);
    out
}

/// Each cue a little before and after what is sung, and never over its neighbours.
fn roomy(cues: &mut [Cue]) {
    let mut free = 0.0;
    for k in 0..cues.len() {
        let next = cues.get(k + 1).map_or(f64::INFINITY, |c| c.0);
        let c = &mut cues[k];
        let gap = next - c.1;
        c.0 = f64::max(free, c.0 - BEFORE);
        c.1 = (c.1 + AFTER.min(gap / 2.0)).max(c.0 + 0.05);
        free = c.1;
    }
}

/// The times of the laid out cues from the letters they hold: a long line can have become two. What is sung
/// in each comes back. `offset`: how much later all of it is.
pub fn timed(cues: &mut [Cue], song: &Song, offset: f64) -> Vec<Sung> {
    let many = |l: &Letter| l.text.chars().filter(|c| counts(*c)).count();
    let flat: Vec<(char, usize, bool)> = (song.letters.iter().enumerate())
        .flat_map(|(k, l)| {
            let all = l.text.chars().filter(|c| counts(*c)).enumerate();
            all.map(move |(i, c)| (c, k, i == 0))
        })
        .collect();
    let (mut at, mut out) = (0, vec![]);
    let (mut spans, mut which) = (vec![], vec![]);
    for (n, cue) in cues.iter().enumerate() {
        let here: Vec<char> = strip_markup(&cue.2)
            .chars()
            .filter(|c| counts(*c))
            .collect();
        let same = |from: &usize| {
            let part = &flat[*from..*from + here.len()];
            part.iter().map(|f| f.0).eq(here.iter().copied())
        };
        let found = match here.is_empty() {
            true => None,
            false => (at..(flat.len() + 1).saturating_sub(here.len())).find(same),
        };
        let Some(from) = found else {
            out.push(Sung::default());
            continue;
        };
        at = from + here.len();
        let of = &flat[from..at];
        let begins = of.iter().filter(|f| f.2).map(|f| &song.letters[f.1]);
        out.push(Sung {
            skip: of.iter().take_while(|f| !f.2).count(),
            letters: begins
                .map(|l| (many(l), l.start + offset, l.end + offset))
                .collect(),
        });
        let (a, b) = (&song.letters[of[0].1], &song.letters[of[of.len() - 1].1]);
        let start = if of[0].2 { a.start } else { a.end };
        spans.push((start + offset, b.end.max(start) + offset, String::new()));
        which.push(n);
    }
    roomy(&mut spans);
    for (n, s) in which.into_iter().zip(spans) {
        (cues[n].0, cues[n].1) = (s.0.max(0.0), s.1);
    }
    out
}

/// The text of a cue in an ASS file, taken apart into its letters: each with the marks and spaces after it.
fn apart(body: &str, sung: &Sung) -> (String, Vec<String>) {
    let (mut head, mut each): (String, Vec<String>) = (String::new(), vec![]);
    let (mut left, mut begun) = (sung.skip, sung.skip > 0);
    // what stands before a letter and belongs to it
    let (mut hold, mut waits) = (String::new(), true);
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        let long = match c {
            '{' => rest.find('}').map_or(rest.len(), |n| n + 1),
            '\\' => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            c => c.len_utf8(),
        };
        let (token, after) = rest.split_at(long);
        rest = after;
        if counts(c) {
            let new = left == 0 && each.len() < sung.letters.len();
            if new {
                left = sung.letters[each.len()].0;
                each.push(String::new());
            }
            begun = true;
            left = left.saturating_sub(1);
            let to = each.last_mut().unwrap_or(&mut head);
            to.push_str(&std::mem::take(&mut hold));
            to.push_str(token);
            waits = false;
            continue;
        }
        let space = c.is_whitespace() || token == "\\N";
        waits = waits || space || "([{（「『【〈“‘¿¡".contains(c) && token.len() == c.len_utf8();
        let to = each.last_mut().unwrap_or(&mut head);
        if space {
            to.push_str(&std::mem::take(&mut hold));
            to.push_str(token);
        } else if waits || !begun {
            hold.push_str(token);
        } else {
            to.push_str(token);
        }
    }
    each.last_mut().unwrap_or(&mut head).push_str(&hold);
    (head, each)
}

/// In hundredths of a second from a cue's start.
fn hundredths(from: f64, t: f64) -> i64 {
    ((t - from) * 100.0).round().max(0.0) as i64
}

/// The text with each letter filling while it is sung.
pub fn filling(body: &str, start: f64, sung: &Sung) -> String {
    let (mut out, each) = apart(body, sung);
    let mut at = 0;
    for (text, (_, from, to)) in each.iter().zip(&sung.letters) {
        let from = hundredths(start, *from).max(at);
        let to = hundredths(start, *to).max(from + 1);
        if from > at {
            out += &format!("{{\\k{}}}", from - at);
        }
        out += &format!("{{\\kf{}}}{text}", to - from);
        at = to;
    }
    out
}

/// What is shown from one letter to the next: from, to, and the text of it. `as_is(letter, how)` gives a
/// letter's text its look: -1 sung, 0 being sung, 1 still to come.
pub fn steps(
    body: &str,
    (start, end): (f64, f64),
    sung: &Sung,
    as_is: impl Fn(&str, i8) -> String,
) -> Vec<(i64, i64, String)> {
    let (head, each) = apart(body, sung);
    let whole = hundredths(start, end).max(1);
    let begins: Vec<i64> = (sung.letters.iter().take(each.len()))
        .map(|l| hundredths(start, l.1).min(whole))
        .collect();
    let mut out = vec![];
    for now in -1..each.len() as i64 {
        let from = usize::try_from(now).map_or(0, |n| begins[n]);
        let to = begins.get((now + 1) as usize).copied().unwrap_or(whole);
        if to <= from {
            continue;
        }
        let letters = each.iter().enumerate().map(|(k, text)| {
            let how = (k as i64 - now).signum() as i8;
            // the space behind a letter does not grow with it
            let end = text.trim_end().trim_end_matches("\\N").trim_end().len();
            as_is(&text[..end], how) + &text[end..]
        });
        out.push((from, to, head.clone() + &letters.collect::<String>()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Line;

    fn song(lines: &[&str]) -> Song {
        let text = lines.join("\n");
        let letters = senses::sung::letters(&text).into_iter().enumerate();
        Song {
            letters: letters
                .map(|(k, l)| Letter {
                    text: l.text,
                    start: 1.0 + k as f64,
                    end: 1.5 + k as f64,
                    line: l.line,
                })
                .collect(),
            lines: (lines.iter())
                .map(|t| Line {
                    text: t.to_string(),
                    doubtful: false,
                })
                .collect(),
        }
    }

    #[test]
    fn every_letter_fills_at_its_time() {
        let s = song(&["夜、「空」だ", "(oh) I'm here!"]);
        let mut c = cues(&s);
        let sung = timed(&mut c, &s, 0.0);
        assert_eq!((c[0].0, c[0].1, c[1].0), (0.5, 3.75, 3.75));
        assert_eq!(
            filling(&c[0].2, c[0].0, &sung[0]),
            "{\\k50}{\\kf50}夜、{\\k50}{\\kf50}「空」{\\k50}{\\kf50}だ"
        );
        assert_eq!(
            filling("(oh)\\NI'm here!", c[1].0, &sung[1]),
            "{\\k25}{\\kf50}(oh)\\N{\\k50}{\\kf50}I'm {\\k50}{\\kf50}here!"
        );
    }

    #[test]
    fn a_line_that_became_two_is_shown_when_each_is_sung() {
        let s = song(&["one two three four"]);
        let mut c = vec![
            (0.0, 9.0, "one two".into()),
            (0.0, 9.0, "three four".into()),
        ];
        let sung = timed(&mut c, &s, 10.0);
        assert_eq!((c[0].0, c[0].1), (10.5, 12.75));
        assert_eq!(c[1].0, 12.75);
        let look = |t: &str, how: i8| format!("<{how}{t}>");
        let all = steps(&c[1].2, (c[1].0, c[1].1), &sung[1], look);
        assert_eq!(all[0], (0, 25, "<1three> <1four>".into()));
        assert_eq!(all[2].2, "<-1three> <0four>");
    }
}
