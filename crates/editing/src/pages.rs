//! Words into captions: which of them are on the screen together, where the line breaks, and when
//! each one comes and goes. A page ends where the speaker would take a breath, never on a word that
//! belongs to the next one, and its two lines are about as long as each other.

use crate::breaks;
use crate::facts::{On, Word};
use crate::pace::ends_sentence;

/// What is lit up together: a word, or in a language without spaces a phrase.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    /// With the space that follows it, as it is drawn.
    pub text: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub start: f64,
    pub end: f64,
    pub lines: Vec<Vec<Unit>>,
}

impl Page {
    pub fn units(&self) -> impl Iterator<Item = &Unit> {
        self.lines.iter().flatten()
    }

    /// The text of the page, a line break between its lines.
    pub fn text(&self) -> String {
        let line = |l: &Vec<Unit>| {
            l.iter()
                .map(|u| u.text.as_str())
                .collect::<String>()
                .trim()
                .to_string()
        };
        self.lines.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    /// The unit being said at `t`: the one that has begun last. Its place says little: two captions that are up
    /// at the same time are one page, the second below the first.
    pub fn active(&self, t: f64) -> Option<usize> {
        self.units()
            .enumerate()
            .filter(|(_, u)| u.start <= t + 1e-6)
            .max_by(|a, b| a.1.start.total_cmp(&b.1.start))
            .map(|(i, _)| i)
    }
}

/// Pages that are up at the same time get a row each: the first one the lowest, whoever comes while it is
/// still there the next one up. As few rows as there are pages at once. Two that only touch take turns.
pub fn rows(pages: Vec<Page>) -> Vec<Vec<Page>> {
    rows_by(pages, |p| p)
}

/// Keep each page's provenance attached when assigning simultaneous cues to rows.
pub fn rows_by<T>(mut pages: Vec<T>, page: impl Fn(&T) -> &Page) -> Vec<Vec<T>> {
    const TOUCH: f64 = 0.15;
    pages.sort_by(|a, b| page(a).start.total_cmp(&page(b).start));
    let mut all: Vec<Vec<T>> = vec![];
    for p in pages {
        let free = |row: &Vec<T>| {
            row.last()
                .is_none_or(|l| page(l).end <= page(&p).start + TOUCH)
        };
        match all.iter().position(free) {
            Some(i) => all[i].push(p),
            None => all.push(vec![p]),
        }
    }
    all
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// The widest a line may be, in the unit `width` answers in.
    pub widest: f32,
    pub lines: usize,
    /// How long a page likes to stay, and at most.
    pub liked: f64,
    pub longest: f64,
    /// A rest longer than this ends the page.
    pub rest: f64,
    /// Whether a page keeps the comma or the full stop it ends with. Japanese and Chinese captions
    /// carry neither, wherever they stand.
    pub marks: bool,
}

impl Shape {
    /// Subtitles in the usual sense: a sentence where there is room for one, with its marks.
    pub fn subtitles(widest: f32, lines: usize) -> Shape {
        Shape {
            widest,
            lines,
            liked: 3.2,
            longest: 6.0,
            rest: 1.0,
            marks: true,
        }
    }
}

/// The words of `words` as units. In a language without spaces they are put together to the
/// phrases a line may break between.
pub fn units(words: &[Word], language: &str) -> Vec<Unit> {
    parted(words, language, &[], &[])
        .into_iter()
        .map(|u| u.0)
        .collect()
}

/// The same with the first word of each unit. `held`: how each word was on the captions. No unit reaches over two
/// of them, and one in which no word is `fresh` keeps its units: what is written beside it has no say in them.
fn parted(words: &[Word], language: &str, held: &[On], fresh: &[bool]) -> Vec<(Unit, usize)> {
    let unspaced = breaks::unspaced(language);
    let mut out: Vec<(Unit, usize)> = vec![];
    if !unspaced {
        for (i, w) in words.iter().enumerate() {
            let unit = Unit {
                text: format!("{} ", w.text),
                start: w.start,
                end: w.end,
            };
            out.push((unit, i));
        }
        return out;
    }
    let new = held.iter().zip(fresh).filter(|x| *x.1);
    let new: Vec<usize> = new.flat_map(|x| [x.0.first, x.0.page]).collect();
    let changed = |h: &On| new.contains(&h.page) || new.contains(&h.first);
    // the words of a unit none of which is on a page that changes
    let mut settled = vec![];
    for unit in held.chunk_by(|_, next| !next.whole) {
        settled.extend(vec![!unit.iter().any(changed); unit.len()]);
    }
    let text: String = words.iter().map(|w| w.text.as_str()).collect();
    let mut starts = vec![];
    let mut at = 0;
    for p in breaks::pieces(&text, language) {
        starts.push(at);
        at += p.chars().count();
    }
    let mut at = 0;
    for (i, w) in words.iter().enumerate() {
        // a word model and a phrase model can disagree: a unit begins only where both cut
        let turns = |i: usize| held.get(i).map(|h| h.first) != held.get(i - 1).map(|h| h.page);
        let cut = match held.get(i) {
            // what was too wide for a line came apart, and does so again at the same places
            Some(h) if settled[i] => h.whole,
            Some(h) if !changed(h) => h.begins || turns(i),
            _ => starts.binary_search(&at).is_ok() || turns(i),
        };
        let begins = cut || out.is_empty();
        at += w.text.chars().count();
        match out.last_mut() {
            Some((u, _)) if !begins => {
                // two Latin words next to each other keep their space
                let (a, b) = (u.text.chars().last(), w.text.chars().next());
                if a.is_some_and(|c| c.is_ascii_alphanumeric())
                    && b.is_some_and(|c| c.is_ascii_alphanumeric())
                {
                    u.text.push(' ');
                }
                u.text.push_str(&w.text);
                u.end = w.end;
            }
            _ => {
                let unit = Unit {
                    text: w.text.clone(),
                    start: w.start,
                    end: w.end,
                };
                out.push((unit, i));
            }
        }
    }
    out
}

/// A unit no line has room for, in parts half a line long, each with its share of the time.
fn apart(u: Unit, widest: f32, width: &mut impl FnMut(&str) -> f32) -> Vec<Unit> {
    if !breaks::has_to_break(&u.text, width(&u.text), widest) {
        return vec![u];
    }
    let mut texts: Vec<String> = vec![];
    for s in breaks::apart(&u.text) {
        match texts.last_mut() {
            Some(t) if width(&format!("{t}{s}")) <= widest / 2.0 => t.push_str(&s),
            _ => texts.push(s),
        }
    }
    let all = u.text.chars().count().max(1) as f64;
    let mut from = 0;
    let at = |n: usize| u.start + (u.end - u.start) * n as f64 / all;
    texts
        .into_iter()
        .map(|text| {
            let start = at(from);
            from += text.chars().count();
            Unit {
                text,
                start,
                end: at(from),
            }
        })
        .collect()
}

/// Words nobody ends a line on: they lean on the next one.
fn leans(word: &str) -> bool {
    matches!(
        word.trim().to_lowercase().as_str(),
        "a" | "an"
            | "the"
            | "of"
            | "to"
            | "in"
            | "on"
            | "at"
            | "for"
            | "with"
            | "from"
            | "by"
            | "as"
            | "and"
            | "or"
            | "but"
            | "so"
            | "if"
            | "that"
            | "than"
            | "my"
            | "your"
            | "his"
            | "her"
            | "its"
            | "our"
            | "their"
            | "this"
            | "these"
            | "those"
            | "is"
            | "are"
            | "was"
            | "were"
            | "be"
            | "i"
            | "we"
            | "you"
            | "he"
            | "she"
            | "they"
            | "it"
            | "not"
            | "very"
            | "i'm"
            | "it's"
            | "el"
            | "la"
            | "los"
            | "las"
            | "un"
            | "una"
            | "de"
            | "en"
            | "y"
            | "que"
            | "por"
            | "para"
            | "con"
            | "le"
            | "les"
            | "des"
            | "du"
            | "et"
            | "à"
            | "der"
            | "die"
            | "das"
            | "ein"
            | "eine"
            | "und"
            | "zu"
            | "im"
            | "o"
            | "os"
            | "as "
            | "um"
            | "uma"
            | "e"
            | "do"
            | "da"
            | "no"
            | "na"
    )
}

fn clause(word: &str) -> bool {
    word.trim_end()
        .ends_with([',', ';', ':', '、', '，', '；', '：', '—'])
}

/// The words as pages. `width`: how wide a text is drawn.
pub fn pages(
    words: &[Word],
    language: &str,
    shape: &Shape,
    width: impl FnMut(&str) -> f32,
) -> Vec<Page> {
    pages_held(words, language, shape, &[], &[], width).0
}

/// The same where the captions are settled already, but for the words that are `fresh`, and how each word is on them
/// now. One that no longer fits comes apart; the others stay as they are. Of two that are up at once, each counts
/// as its own.
pub fn pages_held(
    words: &[Word],
    language: &str,
    shape: &Shape,
    held: &[On],
    fresh: &[bool],
    mut width: impl FnMut(&str) -> f32,
) -> (Vec<Page>, Vec<On>) {
    let (mut units, mut first): (Vec<Unit>, Vec<usize>) =
        parted(words, language, held, fresh).into_iter().unzip();
    let whole = first.clone();
    // the units that go on with a word the one before them began
    let mut within = vec![false; units.len()];
    if units
        .iter()
        .any(|u| breaks::has_to_break(&u.text, width(&u.text), shape.widest))
    {
        let all: Vec<(Unit, usize, bool)> = units
            .into_iter()
            .zip(first)
            .flat_map(|(u, i)| {
                // each part with the word it begins with
                let signs = |t: &str| t.chars().filter(|c| !c.is_whitespace()).count();
                let (mut word, mut left) = (i, signs(&words[i].text));
                let parts = apart(u, shape.widest, &mut width).into_iter();
                let parts = parts.map(|u| {
                    let (begins, mut n) = (word, signs(&u.text));
                    let within = left < signs(&words[word].text);
                    while n >= left && word + 1 < words.len() {
                        n -= left;
                        word += 1;
                        left = signs(&words[word].text);
                    }
                    left -= n.min(left);
                    (u, begins, within)
                });
                parts.collect::<Vec<_>>()
            })
            .collect();
        (units, first, within) = (vec![], vec![], vec![]);
        for (u, i, w) in all {
            units.push(u);
            first.push(i);
            within.push(w);
        }
    }
    let n = units.len();
    if n == 0 {
        return (vec![], vec![]);
    }
    let starts = first.clone();
    let on = |w: usize| held.get(w);
    // another page began there; within a word it is not known where, only that one did
    let turns = |k: usize| {
        !within[k]
            && first[k] > 0
            && on(first[k]).map(|h| h.first) != on(first[k] - 1).map(|h| h.page)
    };
    let may_turn =
        |k: usize| turns(k) || within[k] && on(first[k]).is_some_and(|h| h.first != h.page);
    let wide: Vec<f32> = units.iter().map(|u| width(&u.text)).collect();
    let space = width("a b") - width("ab");
    // the best line break of units[a..b], as the index the second line starts at, and what it costs
    let lay = |a: usize, b: usize| -> Option<(usize, f64)> {
        let of = |a: usize, b: usize| {
            let tail = if units[b - 1].text.ends_with(' ') {
                space
            } else {
                0.0
            };
            wide[a..b].iter().sum::<f32>() - tail
        };
        let one = of(a, b);
        if one <= shape.widest {
            return Some((b, 0.0));
        }
        if shape.lines < 2 {
            return (b == a + 1).then_some((b, 5.0));
        }
        (a + 1..b)
            .filter(|&k| of(a, k) <= shape.widest && of(k, b) <= shape.widest)
            .map(|k| {
                let (x, y) = (of(a, k), of(k, b));
                let mut cost = ((x - y).abs() / shape.widest) as f64;
                if leans(&units[k - 1].text) {
                    cost += 1.0;
                } else if clause(&units[k - 1].text) {
                    cost -= 0.4;
                }
                (k, cost)
            })
            .min_by(|p, q| p.1.total_cmp(&q.1))
            // one word wider than the frame is drawn smaller later on
            .or((b == a + 1).then_some((b, 5.0)))
    };
    let mut best = vec![(f64::INFINITY, 0usize, 0usize); n + 1];
    best[0].0 = 0.0;
    for b in 1..=n {
        for a in (b.saturating_sub(16)..b).rev() {
            let last = &units[b - 1];
            // a page never runs over the end of a sentence or a rest
            let runs_over = (a + 1..b).any(|k| {
                ends_sentence(units[k - 1].text.trim_end())
                    || turns(k)
                    || units[k].start - units[k - 1].end > shape.rest
            });
            if runs_over {
                break;
            }
            let long = last.end - units[a].start;
            if long > shape.longest && b > a + 1 {
                break;
            }
            let Some((k, lines)) = lay(a, b) else {
                break;
            };
            let mut cost = lines + 0.55 * ((long - shape.liked) / shape.liked).powi(2);
            cost += 1.5 * (0.8 - long).max(0.0);
            // where the page ends
            cost += if b == n || ends_sentence(last.text.trim_end()) {
                0.0
            } else if units[b].start - last.end > 0.25 {
                0.1
            } else if clause(&last.text) {
                0.15
            } else if leans(&last.text) {
                1.6
            } else {
                0.6
            };
            if !held.is_empty() && b < n && !may_turn(b) {
                // only where it does not fit
                cost += 100.0;
            }
            let total = best[a].0 + cost + 0.25;
            if total < best[b].0 {
                best[b] = (total, a, k);
            }
        }
        if best[b].0.is_infinite() {
            best[b] = (best[b - 1].0 + 9.0, b - 1, b);
        }
    }
    let mut begins = vec![];
    let mut out = vec![];
    let mut b = n;
    while b > 0 {
        let (_, a, k) = best[b];
        let mut lines = vec![units[a..k].to_vec()];
        if k < b {
            lines.push(units[k..b].to_vec());
        }
        out.push(Page {
            start: units[a].start,
            end: units[b - 1].end,
            lines,
        });
        begins.push((first[a], within[a]));
        b = a;
    }
    out.reverse();
    begins.reverse();
    let on = (0..words.len())
        .map(|w| On {
            first: begins
                .partition_point(|b| *b <= (w, false))
                .saturating_sub(1),
            page: begins.partition_point(|b| b.0 <= w).saturating_sub(1),
            begins: starts.binary_search(&w).is_ok(),
            whole: whole.binary_search(&w).is_ok(),
        })
        .collect();
    // two who speak at the same time are read together, one above the other
    let mut i = 1;
    while i < out.len() {
        let (a, b) = (&out[i - 1], &out[i]);
        let both = a.end.min(b.end) - a.start.max(b.start);
        let least = (a.end - a.start).min(b.end - b.start);
        if both > 0.3 && both > least * 0.5 && a.lines.len() + b.lines.len() <= shape.lines {
            let b = out.remove(i);
            let a = &mut out[i - 1];
            (a.start, a.end) = (a.start.min(b.start), a.end.max(b.end));
            a.lines.extend(b.lines);
        } else {
            i += 1;
        }
    }
    // a page stays until the next one when that is near, and is never gone in a blink
    for i in 0..out.len() {
        let next = out.get(i + 1).map_or(f64::INFINITY, |p| p.start);
        let end = out[i].end;
        out[i].end = if next - end < 0.5 {
            next
        } else {
            (end + 0.3).max(out[i].start + 0.7).min(next)
        };
    }
    for p in &mut out {
        tidy(p, breaks::unspaced(language), shape.marks);
    }
    (out, on)
}

/// Marks as captions carry them: none at the end of a page but `?`, `!` and `…`, unless they are
/// kept; in Japanese and Chinese the comma and the full stop inside a line give way to a space.
fn tidy(page: &mut Page, unspaced: bool, kept: bool) {
    let lines = page.lines.len();
    for (i, line) in page.lines.iter_mut().enumerate() {
        let units = line.len();
        for (j, u) in line.iter_mut().enumerate() {
            let end = j + 1 == units;
            let mut t = u.text.trim_end().to_string();
            if unspaced {
                while t.ends_with(['、', '。', '，', '｡', '､']) {
                    t.pop();
                    if !end {
                        t.push('\u{2002}');
                        break;
                    }
                }
                t = t.replace(['、', '，'], "\u{2002}");
                // the writer's own space, where words have none between them
                let space = u
                    .text
                    .chars()
                    .next_back()
                    .filter(|c| matches!(c, ' ' | '\u{3000}'));
                if let Some(space) = space.filter(|_| !end || i + 1 < lines)
                    && !t.ends_with('\u{2002}')
                {
                    t.push(space);
                }
            } else {
                if !kept && end && i + 1 == lines && !t.ends_with("...") && !t.ends_with("..") {
                    t = t.trim_end_matches(['.', ',', ';', ':']).to_string();
                }
                // a word that came apart goes on without one
                if !end && u.text.ends_with(char::is_whitespace) {
                    t.push(' ');
                }
            }
            u.text = t;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settled_caption_breaks_where_it_did_whatever_is_beside_it() {
        // signs one by one, as a speech model hears them
        let say = |text: &str| -> Vec<Word> {
            let one = |(i, t): (usize, char)| Word {
                text: t.into(),
                start: i as f64 * 0.15,
                end: i as f64 * 0.15 + 0.14,
                sure: 1.0,
            };
            text.chars().enumerate().map(one).collect()
        };
        let shape = Shape {
            widest: 8.0,
            lines: 2,
            liked: 1.5,
            longest: 3.2,
            rest: 0.6,
            marks: false,
        };
        let wide = |t: &str| t.chars().count() as f32;
        let was = say(
            "今日は新しいカメラの話をします大事な所だけを直せるようになりましたほかの字幕はそのまま残ります",
        );
        let (first, on) = pages_held(&was, "ja", &shape, &[], &[], wide);
        assert!(first.len() > 3);
        for changed in 0..was.len() {
            for text in ["の", "東京都", "ん", "x"] {
                let mut now = was.clone();
                now[changed].text = text.into();
                let fresh: Vec<bool> = (0..was.len()).map(|i| i == changed).collect();
                let (after, _) = pages_held(&now, "ja", &shape, &on, &fresh, wide);
                let drawn = |p: &Page| -> Vec<Vec<String>> {
                    let line = |l: &Vec<Unit>| l.iter().map(|u| u.text.clone()).collect();
                    p.lines.iter().map(line).collect()
                };
                // of a part longer than a line, a word ends when it was heard to, and no longer at its share
                let near = |a: f64, b: f64| (a - b).abs() < 0.05;
                for (i, page) in first.iter().enumerate() {
                    let same = |p: &Page| {
                        drawn(p) == drawn(page)
                            && near(p.start, page.start)
                            && near(p.end, page.end)
                    };
                    assert!(i == on[changed].page || after.iter().any(same));
                }
            }
        }
    }

    #[test]
    fn a_settled_caption_stays_when_another_one_changes() {
        let say = |text: &str| -> Vec<Word> {
            let one = |(i, t): (usize, &str)| Word {
                text: t.into(),
                start: i as f64 * 0.4,
                end: i as f64 * 0.4 + 0.35,
                sure: 1.0,
            };
            text.split(' ').enumerate().map(one).collect()
        };
        let shape = Shape {
            widest: 16.0,
            lines: 2,
            liked: 1.5,
            longest: 3.2,
            rest: 0.6,
            marks: false,
        };
        let wide = |t: &str| t.chars().count() as f32;
        let texts = |p: &[Page]| p.iter().map(Page::text).collect::<Vec<_>>();
        let was = say("one two three four five six seven eight nine ten eleven twelve");
        let (first, on) = pages_held(&was, "en", &shape, &[], &[], wide);
        assert_eq!(first, pages(&was, "en", &shape, wide));
        // the same again, whatever it would have chosen
        assert_eq!(
            pages_held(&was, "en", &shape, &on, &[false; 12], wide),
            (first.clone(), on.clone())
        );
        for changed in 0..was.len() {
            let mut now = was.clone();
            now[changed].text = "incomprehensible".into();
            let fresh: Vec<bool> = (0..was.len()).map(|i| i == changed).collect();
            let (after, _) = pages_held(&now, "en", &shape, &on, &fresh, wide);
            for (i, text) in texts(&first).into_iter().enumerate() {
                assert!(
                    i == on[changed].page || texts(&after).contains(&text),
                    "{text:?} {after:?}"
                );
            }
        }
    }

    #[test]
    fn a_word_over_several_pages_is_on_the_same_ones_again() {
        let mut seed = 5u64;
        let mut chance = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let shape = Shape {
            widest: 8.0,
            lines: 2,
            ..REEL
        };
        let mut split = 0;
        for round in 0..3000 {
            let japanese = round % 2 == 1;
            let words: Vec<Word> = (0..3 + chance(8))
                .map(|i| {
                    let long = [1, 2, 4, 7, 9, 20, 34, 50][chance(8)];
                    let sign = if japanese { "あ" } else { "a" };
                    Word {
                        text: sign.repeat(long),
                        start: i as f64 * 0.5,
                        end: i as f64 * 0.5 + 0.45,
                        sure: 1.0,
                    }
                })
                .collect();
            let language = if japanese { "ja" } else { "en" };
            let (first, on) = pages_held(&words, language, &shape, &[], &[], letters);
            split += on.iter().filter(|o| o.first != o.page).count();
            let none = vec![false; words.len()];
            let again = pages_held(&words, language, &shape, &on, &none, letters);
            assert_eq!(again, (first, on), "{words:?}");
        }
        assert!(split > 1000, "{split}");
    }

    fn words(text: &str, each: f64) -> Vec<Word> {
        text.split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: w.into(),
                start: i as f64 * each,
                end: (i + 1) as f64 * each - 0.02,
                sure: 1.0,
            })
            .collect()
    }
    const REEL: Shape = Shape {
        widest: 17.0,
        lines: 2,
        liked: 1.5,
        longest: 3.5,
        rest: 0.6,
        marks: false,
    };
    fn letters(t: &str) -> f32 {
        t.chars().count() as f32
    }

    #[test]
    fn what_began_last_is_being_said_wherever_it_stands() {
        let unit = |start: f64| Unit {
            text: "a ".into(),
            start,
            end: start + 0.3,
        };
        let page = Page {
            start: 0.0,
            end: 3.0,
            lines: vec![vec![unit(0.0), unit(1.3)], vec![unit(0.5), unit(0.8)]],
        };
        let said = [0.1, 0.6, 1.0, 1.5].map(|t| page.active(t));
        assert_eq!(said, [Some(0), Some(2), Some(3), Some(1)]);
    }

    #[test]
    fn pages_that_are_up_together_get_a_row_each() {
        let page = |start: f64, end: f64| Page {
            start,
            end,
            lines: vec![],
        };
        let told = |all: &[(f64, f64)]| -> Vec<Vec<f64>> {
            rows(all.iter().map(|p| page(p.0, p.1)).collect())
                .iter()
                .map(|r| r.iter().map(|p| p.start).collect())
                .collect()
        };
        assert_eq!(
            told(&[(0.0, 1.0), (1.0, 2.0), (1.9, 3.0)]),
            [[0.0, 1.0, 1.9]]
        );
        assert_eq!(
            told(&[(0.5, 3.5), (1.5, 4.5), (4.0, 5.0), (4.6, 6.0)]),
            [vec![0.5, 4.0], vec![1.5, 4.6]]
        );
        assert_eq!(told(&[(1.0, 9.0), (0.0, 9.0), (2.0, 9.0)]).len(), 3);
    }

    #[test]
    fn what_has_no_place_to_break_comes_apart_and_nothing_is_lost() {
        let said = "이영상에서인물이어떻게걷는지함께살펴보고결과를확인합니다";
        let shape = Shape {
            widest: 9.0,
            ..Shape::subtitles(9.0, 2)
        };
        let one = [Word {
            text: said.into(),
            start: 0.0,
            end: 4.0,
            sure: 1.0,
        }];
        let of = |t: &str| t.trim_end().chars().count() as f32;
        let pages = pages(&one, "ko", &shape, of);
        let lines: Vec<String> = pages
            .iter()
            .flat_map(|p| &p.lines)
            .map(|l| l.iter().map(|u| u.text.as_str()).collect())
            .collect();
        assert_eq!(lines.concat(), said);
        assert!(lines.iter().all(|l| of(l) <= 9.0), "{lines:?}");
        assert!(pages.windows(2).all(|p| p[0].end <= p[1].start + 1e-9));
    }

    #[test]
    fn a_page_ends_with_the_sentence_and_no_line_ends_on_an_article() {
        let w = words(
            "Artificial intelligence is changing how we work with video. Today, we'll look at three practical examples.",
            0.4,
        );
        let p = pages(&w, "en", &REEL, letters);
        let shown: Vec<String> = p.iter().map(Page::text).collect();
        assert!(shown.iter().any(|t| t.ends_with("video")), "{shown:?}");
        for t in &shown {
            assert!(t.lines().all(|l| l.chars().count() <= 17), "{shown:?}");
            assert!(
                !t.lines().any(|l| leans(l.split(' ').next_back().unwrap())),
                "{shown:?}"
            );
        }
        for (a, b) in p.iter().zip(&p[1..]) {
            assert!(a.end <= b.start + 1e-9 && a.start < a.end);
        }
        let all: Vec<&str> = p
            .iter()
            .flat_map(|p| p.units().map(|u| u.text.trim()))
            .collect();
        assert_eq!(all.len(), 16);
    }

    #[test]
    fn subtitles_keep_their_marks_and_go_over_a_short_rest() {
        let said = [
            ("Hey,", 0.59, 0.78),
            ("hello", 1.63, 1.98),
            ("there.", 2.04, 2.34),
            ("Well,", 4.03, 4.22),
            ("good", 5.01, 5.28),
            ("morning.", 5.33, 5.64),
        ];
        let w = said.map(|(t, start, end)| Word {
            text: t.into(),
            start,
            end,
            sure: 1.0,
        });
        let shown = |shape: &Shape| -> Vec<String> {
            pages(&w, "en", shape, letters)
                .iter()
                .map(Page::text)
                .collect()
        };
        let own = Shape::subtitles(40.0, 2);
        assert_eq!(shown(&own), ["Hey, hello there.", "Well, good morning."]);
        assert_eq!(shown(&REEL), ["Hey", "hello there", "Well", "good morning"]);
    }

    #[test]
    fn japanese_pages_break_between_phrases_and_lose_the_full_stop() {
        let parts = [
            "今日", "は", "三つ", "の", "例", "を", "紹介", "し", "ます", "ね。",
        ];
        let w: Vec<Word> = parts
            .iter()
            .enumerate()
            .map(|(i, t)| Word {
                text: t.to_string(),
                start: i as f64 * 0.25,
                end: (i + 1) as f64 * 0.25,
                sure: 1.0,
            })
            .collect();
        let p = pages(
            &w,
            "ja",
            &Shape {
                widest: 9.0,
                ..REEL
            },
            letters,
        );
        let shown: Vec<String> = p.iter().map(Page::text).collect();
        assert_eq!(
            shown.concat().replace('\n', ""),
            "今日は三つの例を紹介しますね"
        );
        for l in shown.iter().flat_map(|t| t.lines()) {
            assert!(
                ["今日は", "三つの", "例を", "紹介しますね"]
                    .iter()
                    .any(|s| l.ends_with(s)),
                "{shown:?}"
            );
        }
    }

    #[test]
    fn a_rest_ends_a_page_and_a_short_page_can_be_read() {
        let mut w = words("Yes", 0.2);
        w.push(Word {
            text: "Then".into(),
            start: 3.0,
            end: 3.4,
            sure: 1.0,
        });
        let p = pages(&w, "en", &REEL, letters);
        assert_eq!(p.len(), 2);
        assert!((p[0].end - 0.7).abs() < 1e-9 && p[0].active(0.1) == Some(0));
    }
}
