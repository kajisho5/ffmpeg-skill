//! Text from top to bottom, as Japanese, Chinese and Korean are also written: each letter upright in a square of its
//! own, with the forms a font keeps for it (the long vowel mark stands, a full stop goes to the upper right), one or
//! two digits side by side in one square, and Latin words turned to the right.

use crate::letters::{Letters, Line, Measure, Style, WHOLE};
use unicode_segmentation::UnicodeSegmentation;

/// A line of text that goes down. `line` is drawn with [`Letters::draw`], its upper left corner where a line of
/// letters has the left end of its baseline; it is as wide as a letter is large.
pub struct Column {
    pub line: Line,
    pub length: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    /// A letter in a square of its own.
    Upright(String),
    /// A few narrow ones side by side in one square.
    Together(String),
    /// Turned to the right.
    Turned(String),
    Gap(f32),
}

/// The part of a square that is above the baseline: East Asian fonts are drawn for it.
const ABOVE: f32 = 0.88;
/// The middle of capitals and digits is so far above the baseline.
const MIDDLE: f32 = 0.36;
/// A quarter to the right.
const TURNED: [f32; 4] = [0.0, -1.0, 1.0, 0.0];
/// Between two words that are not turned together.
const SPACE: f32 = 0.3;
/// Stand on their side where a font has no form for them: in the middle of the column, and where they are.
const MIDST: &str = "ー－‐‑‒―—–〜～…‥：；＝｜";
const LYING: &str = "「」『』（）【】［］｛｝〈〉《》〔〕“”‘’";
/// Go to the upper right corner where a font has no form for them and draws them at the lower left.
const CORNER: &str = "、。，．";

/// Whether a letter stands upright in a column.
fn stands(cluster: &str) -> bool {
    let emoji = cluster.contains(['\u{fe0f}', '\u{20e3}']);
    emoji
        || cluster.chars().next().is_some_and(|c| {
            matches!(c as u32,
                0x1100..=0x11ff | 0x2010..=0x2015 | 0x2025..=0x2026 | 0x203b..=0x203c | 0x2047..=0x2049
                | 0x2100..=0x214f | 0x2160..=0x21ff | 0x2460..=0x27bf | 0x2b00..=0x2bff | 0x2e80..=0xa4cf
                | 0xa960..=0xa97f | 0xac00..=0xd7ff | 0xf900..=0xfaff | 0xfe30..=0xfe6f | 0xff01..=0xffee
                | 0x1f000..=0x1faff | 0x20000..=0x3ffff)
        })
}

/// The wide form of an ASCII mark, which stands among letters that are as wide.
fn wide(mark: char) -> String {
    match mark {
        '~' => "〜".into(),
        '!'..='}' => char::from_u32(mark as u32 + 0xfee0).map_or(String::new(), String::from),
        _ => mark.into(),
    }
}

/// What is between letters that stand: words, numbers and marks of a script that is written across.
fn across(run: &str, to: &mut Vec<Piece>) {
    let word = run.trim();
    let digits = |t: &str| t.chars().all(|c| c.is_ascii_digit());
    if word.contains(char::is_whitespace) && word.split_whitespace().all(digits) {
        // numbers with spaces between them: each as it stands alone
        if run.starts_with(char::is_whitespace) {
            to.push(Piece::Gap(SPACE));
        }
        word.split_inclusive(char::is_whitespace)
            .for_each(|number| across(number, to));
        if run.ends_with(char::is_whitespace) {
            to.push(Piece::Gap(SPACE));
        }
        return;
    }
    if word.len() < run.len() && (word.is_empty() || run.starts_with(char::is_whitespace)) {
        to.push(Piece::Gap(SPACE));
    }
    let n = word.graphemes(true).count();
    let all = |f: fn(char) -> bool| word.chars().all(f);
    if n == 0 {
        return;
    } else if n == 1 {
        // with its accents, which may be letters of their own to a computer
        to.push(Piece::Upright(match word.parse::<char>() {
            Ok(c) if c.is_ascii_punctuation() => wide(c),
            _ => word.into(),
        }));
    } else if all(|c| c == '!' || c == '?') || n == 2 && all(|c| c.is_ascii_alphanumeric()) {
        let marks: Vec<char> = word.chars().collect();
        for two in marks.chunks(2) {
            match two {
                [one] => to.push(Piece::Upright(wide(*one))),
                _ => to.push(Piece::Together(two.iter().collect())),
            }
        }
    } else if digits(word) {
        to.extend(word.chars().map(|c| Piece::Upright(c.into())));
    } else {
        to.push(Piece::Turned(word.into()));
    }
    if run.ends_with(char::is_whitespace) {
        to.push(Piece::Gap(SPACE));
    }
}

fn pieces(text: &str) -> Vec<Piece> {
    let (mut out, mut run) = (vec![], String::new());
    for g in text.graphemes(true) {
        let gap = g == "\u{3000}";
        if !gap && !stands(g) {
            run.push_str(g);
            continue;
        }
        across(&std::mem::take(&mut run), &mut out);
        out.push(match gap {
            true => Piece::Gap(1.0),
            false => Piece::Upright(g.into()),
        });
    }
    across(&run, &mut out);
    out
}

impl Letters {
    /// `text` as one column.
    pub fn column(&mut self, text: &str, style: &Style) -> Column {
        let pieces = pieces(text);
        let said: Vec<&str> = pieces
            .iter()
            .map(|p| match p {
                Piece::Upright(t) | Piece::Together(t) | Piece::Turned(t) => t.as_str(),
                Piece::Gap(_) => "\u{3000}",
            })
            .collect();
        let style = Style {
            spacing: 0.0,
            ..style.clone()
        };
        // a Latin face has some of these marks too, but no form of them for a column
        let face = self.square_face();
        let faces: Vec<Option<&str>> = said
            .iter()
            .map(|t| face.filter(|_| [MIDST, LYING, CORNER].iter().any(|m| m.contains(*t))))
            .collect();
        let mut line = self.shaped(&said, &style, &faces, true);
        let usual = self.shaped(&said, &style, &faces, false);
        let em = style.size;
        let mut down = 0.0;
        // where each piece begins in the column, how it is turned, and what is added to its place
        let mut put = vec![];
        for (i, p) in pieces.iter().enumerate() {
            let (from, to) = line.words[i];
            let long = to - from;
            match p {
                Piece::Gap(n) => {
                    put.push((WHOLE, 0.0, 0.0));
                    down += n * em;
                }
                Piece::Upright(t) => {
                    let plain = line.forms(i) == usual.forms(i);
                    let ink = self.ink(&line, i).unwrap_or([0.0; 4]);
                    let (over, up) = ((ink[0] + ink[2]) / 2.0, -(ink[1] + ink[3]) / 2.0);
                    let pad = (em - long) / 2.0;
                    if plain && MIDST.contains(t.as_str()) {
                        put.push((TURNED, em / 2.0 - up, down + em / 2.0 - over));
                    } else if plain && LYING.contains(t.as_str()) {
                        put.push((TURNED, (1.0 - ABOVE) * em, down + pad));
                    } else if plain
                        && CORNER.contains(t.as_str())
                        && over < 0.4 * em
                        && up < 0.3 * em
                    {
                        put.push((WHOLE, pad + 0.6 * em, down + (ABOVE - 0.6) * em));
                    } else {
                        put.push((WHOLE, pad, down + ABOVE * em));
                    }
                    down += em;
                }
                Piece::Together(_) => {
                    let k = (em / long.max(1.0)).min(1.0);
                    let mut narrow = WHOLE;
                    narrow[0] = k;
                    put.push((narrow, (em - long * k) / 2.0, down + (0.5 + MIDDLE) * em));
                    down += em;
                }
                Piece::Turned(_) => {
                    put.push((TURNED, (0.5 - MIDDLE) * em, down));
                    down += long;
                }
            }
        }
        line.place(&put);
        line.width = em;
        Column { line, length: down }
    }

    fn long(&mut self, text: &str, style: &Style) -> f32 {
        let style = Style {
            spacing: 0.0,
            ..style.clone()
        };
        let one = |p: &Piece| match p {
            Piece::Upright(_) => style.size,
            Piece::Gap(n) => n * style.size,
            // two letters may stand in a longer word yet, which is turned
            Piece::Together(t) => self.line(&[t], &style).width.max(style.size),
            Piece::Turned(t) => self.line(&[t], &style).width,
        };
        pieces(text).iter().map(one).sum()
    }
}

/// Measures text as long as it is in a column.
pub struct Down<'a>(pub &'a mut Letters);

impl Measure for Down<'_> {
    fn width(&mut self, text: &str, style: &Style) -> f32 {
        self.0.long(text, style)
    }

    fn space(&mut self, style: &Style) -> f32 {
        SPACE * style.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::Ink;

    #[test]
    fn digits_stand_and_words_are_turned() {
        let of = |t: &str| pieces(t);
        let up = |t: &str| Piece::Upright(t.into());
        assert_eq!(of("1分"), [up("1"), up("分")]);
        assert_eq!(of("12月"), [Piece::Together("12".into()), up("月")]);
        assert_eq!(of("365日"), [up("3"), up("6"), up("5"), up("日")]);
        assert_eq!(of("e\u{301}日"), [up("e\u{301}"), up("日")]);
        let two = |t: &str| Piece::Together(t.into());
        assert_eq!(of("12 34"), [two("12"), Piece::Gap(SPACE), two("34")]);
        let gap = || Piece::Gap(SPACE);
        assert_eq!(
            of("東 12 34 西"),
            [
                up("東"),
                gap(),
                two("12"),
                gap(),
                two("34"),
                gap(),
                up("西")
            ]
        );
        assert_eq!(of("12  7月")[..2], [two("12"), Piece::Gap(SPACE)]);
        assert_eq!(of("(笑)"), [up("（"), up("笑"), up("）")]);
        assert_eq!(of("何!?"), [up("何"), Piece::Together("!?".into())]);
        assert_eq!(of("Tシャ"), [up("T"), up("シ"), up("ャ")]);
        let coffee = Piece::Turned("Good coffee".into());
        assert_eq!(of("Good coffee"), [coffee]);
        assert_eq!(of("👨‍👩‍👧だ"), [up("👨‍👩‍👧"), up("だ")]);
    }

    /// Left, top, right and bottom of what a column of one letter covers, in parts of its square.
    fn covered(l: &mut Letters, text: &str) -> Option<[f32; 4]> {
        let s = Style {
            edge: 0.0,
            drop_ink: Ink::NONE,
            ..Style::caption(100.0)
        };
        let c = l.column(text, &s);
        if !c.line.missing.is_empty() {
            return None;
        }
        let mut p = tiny_skia::Pixmap::new(200, 200)?;
        l.draw(&mut p, &c.line, 50.0, 50.0, &s, |_| Ink::WHITE);
        let on = p
            .pixels()
            .iter()
            .enumerate()
            .filter(|(_, p)| p.alpha() > 100);
        let (mut a, mut z) = ([9f32; 2], [-9f32; 2]);
        for (i, _) in on {
            let at = [i % 200, i / 200].map(|v| (v as f32 - 50.0) / 100.0);
            for k in 0..2 {
                (a[k], z[k]) = (a[k].min(at[k]), z[k].max(at[k]));
            }
        }
        Some([a[0], a[1], z[0], z[1]])
    }

    #[test]
    fn marks_take_their_upright_forms() {
        let mut l = Letters::new("ja", &[]);
        // both digits in one square
        let two = covered(&mut l, "12").unwrap();
        assert!(two[0] > -0.05 && two[2] < 1.05 && two[3] < 1.0, "{two:?}");
        // a machine without a Japanese font has none of these
        if let Some([a, b, c, d]) = covered(&mut l, "ー") {
            assert!(d - b > 3.0 * (c - a), "the long mark stands");
        }
        if let Some([a, _, _, d]) = covered(&mut l, "。") {
            assert!(a > 0.5 && d < 0.5, "a full stop is at the upper right");
        }
        for mark in ["…", "—", "："] {
            if let Some([a, _, c, _]) = covered(&mut l, mark) {
                let middle = (a + c) / 2.0;
                assert!((middle - 0.5).abs() < 0.08, "{mark} is at {middle}");
            }
        }
        if let Some([a, _, c, d]) = covered(&mut l, "“") {
            assert!(c < 1.1 && a > -0.1 && d < 1.1, "{a} {c} {d}");
        }
    }

    #[test]
    fn a_column_is_as_long_as_it_is_measured() {
        let mut l = Letters::new("ja", &[]);
        let s = Style::caption(50.0);
        for t in ["1分", "Good coffee", "12月 365日", "a b"] {
            let long = Down(&mut l).width(t, &s);
            let real = l.column(t, &s).length;
            assert!(
                real < long + 0.5 && long < real + 20.0,
                "{t}: {real} {long}"
            );
        }
        // word by word it is about as long as all of it
        let text = "Good coffee needs fresh water and a little time";
        let real = l.column(text, &s).length;
        let mut down = Down(&mut l);
        let space = down.space(&s);
        let sum: f32 = text.split(' ').map(|w| down.width(w, &s) + space).sum();
        assert!(real < sum && sum < 1.12 * real, "{real} {sum}");
    }
}
