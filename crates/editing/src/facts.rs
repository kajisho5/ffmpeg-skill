//! What is so about a source, whatever is done with it.

use crate::sentences::{Sentence, sentences};

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// As it is read: `there,` with its mark, without a space.
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// How sure the model was, 0 to 1.
    pub sure: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub score: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Right eye, left eye, nose, right and left corner of the mouth.
    pub marks: [(f32, f32); 5],
}

impl Face {
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn overlap(&self, o: &Face) -> f32 {
        let w = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let h = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        let both = w.max(0.0) * h.max(0.0);
        both / (self.w * self.h + o.w * o.h - both).max(1e-9)
    }
}

/// The faces at one moment, the surest first.
#[derive(Clone, Debug)]
pub struct Look {
    pub t: f64,
    pub faces: Vec<Face>,
}

/// Rows of the picture in which something is written, now this and now that: from the top, in parts of
/// its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Written {
    pub top: f32,
    pub bottom: f32,
    /// In how many of the looks.
    pub looks: u32,
    /// How many different texts.
    pub pages: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub looks: Vec<Look>,
    /// The first moment of each new shot.
    pub cuts: Vec<f64>,
    pub written: Vec<Written>,
}

/// Higher than two lines of a subtitle.
const NO_LINE: f32 = 0.22;

impl Seen {
    /// Where the picture has subtitles already, from its top in parts of its height: a line or two that
    /// come back in the same rows with other words.
    pub fn subtitles(&self) -> Option<(f64, f64)> {
        let looks = self.looks.len() as f32;
        let part = |w: &Written| w.looks as f32 / looks.max(1.0);
        let high = |w: &Written| w.bottom - w.top;
        // a screen or a slide full of words is no subtitle, and neither is a line at its foot
        if self
            .written
            .iter()
            .any(|w| high(w) > NO_LINE && part(w) > 0.25)
        {
            return None;
        }
        let pages = if looks < 60.0 { 2 } else { 3 };
        self.written
            .iter()
            .filter(|w| w.pages >= pages && part(w) >= 0.15 && high(w) <= NO_LINE)
            .max_by_key(|w| w.looks)
            .map(|w| (w.top as f64, w.bottom as f64))
    }

    /// The faces as they stand in a part of the picture's height, whose own top is 0 and bottom 1.
    pub fn within(&self, (top, bottom): (f64, f64)) -> Seen {
        let (top, k) = (top as f32, 1.0 / (bottom - top) as f32);
        let face = |f: &Face| Face {
            y: (f.y - top) * k,
            h: f.h * k,
            marks: f.marks.map(|(x, y)| (x, (y - top) * k)),
            ..f.clone()
        };
        let look = |l: &Look| Look {
            t: l.t,
            faces: l.faces.iter().map(face).collect(),
        };
        Seen {
            looks: self.looks.iter().map(look).collect(),
            ..self.clone()
        }
    }

    /// The same without anybody in it.
    pub fn empty(&self) -> Seen {
        let look = |l: &Look| Look {
            t: l.t,
            faces: vec![],
        };
        Seen {
            looks: self.looks.iter().map(look).collect(),
            ..self.clone()
        }
    }

    /// Another part of the same source, looked at on its own.
    pub fn add(&mut self, more: Seen) {
        self.looks.extend(more.looks);
        self.cuts.extend(more.cuts);
        for w in more.written {
            let same = |o: &&mut Written| w.top < o.bottom && o.top < w.bottom;
            match self.written.iter_mut().find(same) {
                Some(o) => {
                    *o = Written {
                        top: o.top.min(w.top),
                        bottom: o.bottom.max(w.bottom),
                        looks: o.looks + w.looks,
                        pages: o.pages + w.pages,
                    }
                }
                None => self.written.push(w),
            }
        }
    }
}

/// A word on the captions: which of them it is on, whether a part that is kept in one line begins with it, and
/// whether one did before those that are wider than a line came apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct On {
    /// The page its first letters are on; another one where a word too wide for one goes over several.
    pub first: usize,
    pub page: usize,
    pub begins: bool,
    pub whole: bool,
}

pub struct Heard {
    pub words: Vec<Word>,
    pub speech: Vec<(f64, f64)>,
    pub language: String,
    /// Who wrote the words down: `whisper small`, or a file's name.
    pub from: String,
    /// The words are known (heard or given), even if there are none.
    pub known: bool,
    /// Where somebody only hesitates ("um", "えー"). None of them is among the words; `speech` holds them.
    pub ums: Vec<(f64, f64)>,
    pub sentences: Vec<Sentence>,
    /// First word index of each imported cue for transcript display only.
    pub cue_starts: Vec<usize>,
    /// How each word is on the captions, where that is settled already.
    pub on: Vec<On>,
}

/// One that goes on for longer is divided, so there is something to choose from.
const LONGEST_SENTENCE: f64 = 20.0;

impl Heard {
    pub fn new(
        words: Vec<Word>,
        speech: Vec<(f64, f64)>,
        language: String,
        from: String,
        known: bool,
    ) -> Heard {
        let sentences = sentences(&words, &language, LONGEST_SENTENCE);
        Heard {
            words,
            speech,
            language,
            from,
            known,
            ums: vec![],
            sentences,
            cue_starts: vec![],
            on: vec![],
        }
    }
}

/// The source's picture and time.
#[derive(Clone, Debug)]
pub struct Clip {
    /// The size it is shown at, in square pixels.
    pub shown: (i64, i64),
    /// The frame rate to deliver, as a fraction.
    pub rate: (u32, u32),
    pub seconds: f64,
}

impl Clip {
    pub fn frame(&self, t: f64) -> u64 {
        (t * self.rate.0 as f64 / self.rate.1 as f64)
            .round()
            .max(0.0) as u64
    }

    pub fn time(&self, frame: u64) -> f64 {
        frame as f64 * self.rate.1 as f64 / self.rate.0 as f64
    }
}
