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
    /// How many letters that count each has here, and when it is sung.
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

/// How many lines at the start of a song are over before its picture begins, and not shown.
pub fn gone(cues: &[Cue], offset: f64) -> usize {
    cues.iter().take_while(|c| c.1 + offset <= 0.0).count()
}

/// Where the cues of a song may be.
#[derive(Clone, Copy)]
pub struct Room {
    /// How much later all of it is.
    pub offset: f64,
    /// So many lines at its start are not shown.
    pub gone: usize,
    /// How long a cue stays at least, where there is room, and when the picture ends.
    pub least: f64,
    pub until: f64,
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
/// in each comes back. What is over before the picture begins is taken out, and its size of its own, if it has one.
pub fn timed(
    cues: &mut Vec<Cue>,
    mut sizes: Option<&mut Vec<Option<i64>>>,
    song: &Song,
    room: Room,
) -> Vec<Sung> {
    let offset = room.offset;
    let many = |l: &Letter| l.text.chars().filter(|c| counts(*c)).count();
    // each with its letter or word, and where in that it stands
    let flat: Vec<(char, usize, usize)> = (song.letters.iter().enumerate())
        .flat_map(|(k, l)| {
            let all = l.text.chars().filter(|c| counts(*c)).enumerate();
            all.map(move |(i, c)| (c, k, i))
        })
        .collect();
    let shown = |f: &(char, usize, usize)| song.letters[f.1].line >= room.gone;
    let mut at = flat.iter().position(shown).unwrap_or(flat.len());
    let mut out = vec![];
    let (mut spans, mut which, mut over) = (vec![], vec![], vec![]);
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
        // a word that did not fit into a line goes on in the next cue, each with its part of the time
        let parts = flat[from..at].chunk_by(|a, b| a.1 == b.1).map(|part| {
            let l = &song.letters[part[0].1];
            let of = |n: usize| {
                let done = n as f64 / many(l) as f64;
                l.start + (l.end - l.start) * done + offset
            };
            (part.len(), of(part[0].2), of(part[0].2 + part.len()))
        });
        let letters: Vec<_> = parts.collect();
        let (start, end) = (letters[0].1, letters[letters.len() - 1].2);
        out.push(Sung { letters });
        if end <= 0.0 {
            over.push(n);
            continue;
        }
        spans.push((start, end, String::new()));
        which.push(n);
    }
    roomy(&mut spans);
    for (k, n) in which.into_iter().enumerate() {
        let next = spans.get(k + 1).map_or(f64::INFINITY, |s| s.0);
        let start = spans[k].0.max(0.0);
        let end = spans[k].1.max(next.min(start + room.least));
        // what begins after the picture's end stays as it is
        let until = if start < room.until { room.until } else { end };
        (cues[n].0, cues[n].1) = (start, end.min(until));
    }
    for n in over.into_iter().rev() {
        cues.remove(n);
        out.remove(n);
        if let Some(s) = sizes.as_deref_mut().filter(|s| n < s.len()) {
            s.remove(n);
        }
    }
    out
}

/// The text of a cue in an ASS file, taken apart into its letters: each with the marks and spaces after it.
fn apart(body: &str, sung: &Sung) -> (String, Vec<String>) {
    let (mut head, mut each): (String, Vec<String>) = (String::new(), vec![]);
    let (mut left, mut begun) = (0, false);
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

    const ALL: Room = Room {
        offset: 0.0,
        gone: 0,
        least: 0.0,
        until: f64::INFINITY,
    };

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
        let sung = timed(&mut c, None, &s, ALL);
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
    fn a_line_over_before_the_picture_is_not_taken_for_the_next() {
        let s = song(&["la la la", "la la la"]);
        let mut c = cues(&s);
        let gone = gone(&c, -4.0);
        c.remove(0);
        let sung = timed(
            &mut c,
            None,
            &s,
            Room {
                offset: -4.0,
                gone,
                ..ALL
            },
        );
        assert_eq!((gone, c[0].0, c[0].1), (1, 0.0, 2.9));
        assert_eq!(sung[0].letters[1], (2, 1.0, 1.5));
    }

    #[test]
    fn a_short_line_stays_as_long_as_it_is_asked_to() {
        let s = song(&["one", "two"]);
        let mut c = cues(&s);
        timed(
            &mut c,
            None,
            &s,
            Room {
                least: 3.0,
                until: 4.0,
                ..ALL
            },
        );
        assert_eq!((c[0].0, c[0].1, c[1].0, c[1].1), (0.5, 1.75, 1.75, 4.0));
    }

    #[test]
    fn a_line_that_became_two_is_shown_when_each_is_sung() {
        let s = song(&["one two three four"]);
        let mut c = vec![
            (0.0, 9.0, "one two".into()),
            (0.0, 9.0, "three four".into()),
        ];
        let sung = timed(
            &mut c,
            None,
            &s,
            Room {
                offset: 10.0,
                ..ALL
            },
        );
        assert_eq!((c[0].0, c[0].1), (10.5, 12.75));
        assert_eq!(c[1].0, 12.75);
        let look = |t: &str, how: i8| format!("<{how}{t}>");
        let all = steps(&c[1].2, (c[1].0, c[1].1), &sung[1], look);
        assert_eq!(all[0], (0, 25, "<1three> <1four>".into()));
        assert_eq!(all[2].2, "<-1three> <0four>");
    }

    #[test]
    fn a_word_that_became_two_is_sung_through_both() {
        let mut s = song(&["abcd"]);
        (s.letters[0].start, s.letters[0].end) = (1.0, 3.0);
        let mut c = vec![(0.0, 9.0, "ab".into()), (0.0, 9.0, "cd".into())];
        let sung = timed(&mut c, None, &s, ALL);
        assert_eq!((c[0].0, c[0].1, c[1].0, c[1].1), (0.5, 2.0, 2.0, 3.4));
        assert_eq!(filling("ab", c[0].0, &sung[0]), "{\\k50}{\\kf100}ab");
        assert_eq!(filling("cd", c[1].0, &sung[1]), "{\\kf100}cd");
    }

    #[test]
    fn a_part_that_is_over_before_the_picture_is_not_shown() {
        let s = song(&["one two three four"]);
        let part = |t: &str| (0.0, 9.0, t.to_string());
        let cut = |offset: f64| {
            let mut c = vec![part("one two"), part("three four")];
            let room = Room { offset, ..ALL };
            // each keeps the size that was found for it
            let mut sizes = vec![Some(13), Some(24)];
            let sung = timed(&mut c, Some(&mut sizes), &s, room);
            assert_eq!(c.len(), sung.len());
            (c.into_iter()
                .map(|c| c.2)
                .zip(sizes)
                .map(|(t, s)| (t, s.unwrap())))
            .collect::<Vec<_>>()
        };
        let (one, two) = (("one two".to_string(), 13), ("three four".to_string(), 24));
        assert_eq!(cut(-2.0), [one, two.clone()]);
        assert_eq!(cut(-2.5), [two]);
        assert!(cut(-60.0).is_empty());
    }
}
