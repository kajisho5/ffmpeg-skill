//! Where the words go on the picture: which are read together, how big they are and where they stand.
//! Whoever draws them, the program or the review page's browser, draws them from this.

use crate::breaks;
use crate::facts::{On, Word};
use crate::pages::{self, Page, Shape};
use crate::style::{Ink, Measure, Style};

/// The finished clip: its size, its rate as a fraction and how many frames it has.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rate: (u32, u32),
    pub frames: u64,
}

impl Frame {
    pub fn seconds(&self, frame: u64) -> f64 {
        frame as f64 * self.rate.1 as f64 / self.rate.0 as f64
    }
    pub fn at(&self, seconds: f64) -> u64 {
        ((seconds * self.rate.0 as f64 / self.rate.1 as f64)
            .round()
            .max(0.0) as u64)
            .min(self.frames)
    }
}

#[derive(Clone, Debug)]
pub struct Look {
    pub style: Style,
    pub accent: Ink,
    pub plate: Option<Ink>,
    /// The most lines a page has.
    pub lines: usize,
}

impl Look {
    /// `box` is letters on a dark plate, `bold` white letters with a dark edge; in both the word being
    /// said is lit up. `plain` is `bold` with nothing lit.
    pub fn named(name: &str, size: f32) -> Look {
        let accent = Ink(255, 214, 10, 1.0);
        let style = Style::caption(size);
        if name == "box" {
            return Look {
                style: Style {
                    edge: 0.0,
                    drop_ink: Ink::NONE,
                    ..style
                },
                accent,
                plate: Some(Ink(10, 10, 12, 0.8)),
                lines: 2,
            };
        }
        Look {
            style,
            // subtitles: read, not watched
            accent: if name == "plain" { Ink::WHITE } else { accent },
            plate: None,
            lines: 2,
        }
    }

    /// From one line to the next.
    pub fn step(&self) -> f32 {
        self.style.size * 1.28
    }

    /// Room for what the letters throw around them.
    fn around(&self) -> f32 {
        let s = &self.style;
        (s.edge + s.soft * 3.0 + s.drop + s.size * 0.35).ceil()
    }
}

/// How big the letters are in this frame.
pub fn size_for(frame: &Frame, unspaced: bool) -> f32 {
    frame.width.min(frame.height) as f32 * if unspaced { 0.068 } else { 0.072 }
}

/// The words as pages, and how each word is on them. `room`: the part of the frame's width the letters may take.
/// `held`: how they are on them already, but for those that are `fresh`.
pub fn pages(
    words: &[Word],
    language: &str,
    frame: &Frame,
    look: &Look,
    room: f64,
    (held, fresh): (&[On], &[bool]),
    letters: &mut impl Measure,
) -> (Vec<Page>, Vec<On>) {
    let shape = Shape {
        // a line across a wide frame is read more slowly than a short one
        widest: (frame.width as f64 * room).min(frame.height as f64 * 0.9) as f32,
        lines: 2,
        liked: 1.5,
        longest: 3.2,
        rest: 0.6,
        marks: false,
    };
    let mut wide = spaced(letters, &look.style);
    pages::pages_held(words, language, &shape, held, fresh, |t| wide(t))
}

/// How wide a text is with the space it ends with, which whoever draws it may leave out.
pub fn spaced<'a>(letters: &'a mut impl Measure, style: &'a Style) -> impl FnMut(&str) -> f32 + 'a {
    let space = letters.space(style);
    move |t| {
        let bare = t.trim_end();
        letters.width(bare, style) + if bare.len() < t.len() { space } else { 0.0 }
    }
}

/// The size of the band the captions are drawn in.
pub fn band(frame: &Frame, look: &Look) -> (u32, u32) {
    (
        frame.width,
        ((look.lines as f32 * look.step() + 2.0 * look.around()) as u32).next_multiple_of(2),
    )
}

/// Where the top of a band `h` high goes, for its middle to be at `middle`.
pub fn top(frame: &Frame, h: u32, middle: f64) -> u32 {
    ((frame.height as f64 * middle - h as f64 / 2.0).max(0.0) as u32)
        .min(frame.height.saturating_sub(h))
        & !1
}

/// As few lines as hold `text`, about equally long.
pub fn balanced(
    text: &str,
    language: &str,
    widest: f32,
    style: &Style,
    letters: &mut impl Measure,
) -> Vec<String> {
    let (mut parts, mut wide) = (vec![], vec![]);
    {
        let mut width = spaced(letters, style);
        for p in breaks::pieces(text, language) {
            let w = width(&p);
            let small = match breaks::has_to_break(&p, w, widest) {
                true => breaks::apart(&p),
                false => vec![],
            };
            if small.len() < 2 {
                wide.push(w);
                parts.push(p);
                continue;
            }
            for s in small {
                wide.push(width(&s));
                parts.push(s);
            }
        }
    }
    let total: f32 = wide.iter().sum();
    let wanted = (total / widest).ceil().max(1.0);
    let goal = (total / wanted * 1.12).min(widest);
    let mut lines = vec![String::new()];
    let mut now = 0.0;
    for (p, w) in parts.iter().zip(&wide) {
        let most = if lines.len() as f32 >= wanted {
            widest
        } else {
            goal
        };
        if now > 0.0 && now + w > most {
            lines.push(String::new());
            now = 0.0;
        }
        now += w;
        if let Some(l) = lines.last_mut() {
            l.push_str(p);
        }
    }
    for l in &mut lines {
        *l = l.trim().to_string();
    }
    lines
}

/// The dark letters of a title.
pub fn plain_title(size: f32) -> Style {
    Style {
        edge: 0.0,
        drop_ink: Ink::NONE,
        ink: Ink(20, 20, 24, 1.0),
        ..Style::caption(size)
    }
}

/// A title over the first seconds: dark letters on light plates, one for each line.
#[derive(Clone, Debug)]
pub struct Title {
    pub lines: Vec<String>,
    pub style: Style,
    /// The widest a line may be, and the width of the picture they are drawn in.
    pub widest: f32,
    pub width: u32,
    /// How long it stays.
    pub frames: u64,
    /// The height of its middle, in parts of the frame.
    pub at: f64,
}

impl Title {
    /// As few lines as hold it, about equally long.
    pub fn laid_out(
        text: &str,
        language: &str,
        frame: &Frame,
        room: f64,
        letters: &mut impl Measure,
    ) -> Title {
        let size = frame.width.min(frame.height) as f32 * 0.074;
        let style = plain_title(size);
        let widest =
            (frame.width as f32 * room as f32).min(frame.height as f32 * 0.95) - size * 0.7;
        let lines = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .flat_map(|l| balanced(l.trim(), language, widest, &style, letters))
            .collect();
        Title {
            lines,
            style,
            widest,
            width: frame.width,
            frames: 0,
            at: 0.2,
        }
    }

    /// From one line to the next.
    pub fn step(&self) -> f32 {
        self.style.size * 1.42
    }

    /// How tall the plates are together, in pixels.
    pub fn height(&self) -> f32 {
        self.lines.len() as f32 * self.step()
    }
}
/// Below this the listener itself was not sure what somebody said.
pub const UNSURE: f32 = 0.5;

/// Words that may be wrong, each with its time, so that somebody who knows the names looks at five words and
/// not at all of them. Empty where nothing is in doubt.
pub fn doubtful(words: &[Word]) -> String {
    const MOST: usize = 5;
    let mark = |c: char| !c.is_alphanumeric();
    // a short word of every day is seldom the one that matters; a name is
    let matters = |w: &&Word| {
        let t = w.text.trim().trim_matches(mark);
        let least = if t.is_ascii() { 4 } else { 2 };
        w.sure < UNSURE && t.chars().count() >= least
    };
    let mut odd: Vec<&Word> = words.iter().filter(matters).collect();
    odd.sort_by(|a, b| a.sure.total_cmp(&b.sure));
    let more = odd.len().saturating_sub(MOST);
    odd.truncate(MOST);
    odd.sort_by(|a, b| a.start.total_cmp(&b.start));
    let one = |w: &&Word| {
        let (m, s) = ((w.start / 60.0) as u64, w.start % 60.0);
        format!("{} ({m}:{s:04.1})", w.text.trim().trim_matches(mark))
    };
    let mut said: Vec<String> = odd.iter().map(one).collect();
    if more > 0 {
        said.push(format!("{more} more"));
    }
    match said.is_empty() {
        true => String::new(),
        false => format!("; not sure of: {}", said.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_in_doubt_are_the_ones_that_matter() {
        let word = |text: &str, start: f64, sure: f32| Word {
            text: text.into(),
            start,
            end: start + 0.3,
            sure,
        };
        assert_eq!(doubtful(&[word("Hello", 0.0, 0.9)]), "");
        let all = [
            word(" the", 1.0, 0.1),
            word(" Kettering,", 62.4, 0.3),
            word(" harbour", 5.0, 0.49),
            word("山田", 7.0, 0.2),
        ];
        assert_eq!(
            doubtful(&all),
            "; not sure of: harbour (0:05.0), 山田 (0:07.0), Kettering (1:02.4)"
        );
        let many: Vec<Word> = (0..9).map(|i| word("something", i as f64, 0.4)).collect();
        assert!(doubtful(&many).ends_with("(0:04.0), 4 more"));
    }
}
