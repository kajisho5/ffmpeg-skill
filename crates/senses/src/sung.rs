//! A known text laid over the voice that sings it, letter by letter. The model (Omnilingual ASR, CTC, Meta,
//! Apache 2.0) says every 20 ms how likely each letter of any script is; the text is put where all of it
//! together is the likeliest, over the whole song at once, so a chorus that comes back finds its own place.

use rten::{Model, RunOptions};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use std::collections::HashMap;
use std::path::Path;
use unicode_segmentation::UnicodeSegmentation;

/// Samples a second of the voice.
pub const RATE: usize = 16000;
pub const FILES: [&str; 2] = ["model.int8.onnx", "tokens.txt"];
/// Samples of one step.
const STEP: usize = 320;
/// The steps the model hears at once, and those two pieces share.
const PIECE: usize = 1500;
const SHARED: usize = 100;
/// The model speaks of a letter this much after it begins, in seconds.
const LATE: f64 = 0.03;
/// Nobody sings where the voice is this far below its loud parts, in dB; a letter there costs [`UNSUNG`].
const SILENT: f32 = -32.0;
/// A track that never gets louder than this, 60 dB below full, has no song in it.
const NOTHING: f32 = 0.001;
const UNSUNG: f32 = 3.0;
/// The least a letter's chance counts, as a logarithm.
const FLOOR: f32 = -12.0;
/// What each step between two letters of one line costs: a line is sung in one go, and waits are between lines.
const WAITING: f32 = 0.02;
/// A letter found this far apart in the voice alone and in the whole song, in seconds, is not found; a line with
/// more than [`MANY`] of them may be in a wrong place.
const APART: f64 = 0.2;
const MANY: f64 = 0.34;
/// The longest a last letter is held, in seconds.
const HELD: f64 = 4.0;

/// One letter of a script whose letters are sung one by one, or a word of another.
#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    pub text: String,
    /// What is sung for it, where that is not what is written.
    sung: Option<String>,
    /// A space stands before it.
    pub space: bool,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Sung {
    pub letter: Letter,
    pub start: f64,
    pub end: f64,
}

pub struct Song {
    pub letters: Vec<Sung>,
    /// For each line: whether it may be in a wrong place.
    pub doubtful: Vec<bool>,
}

fn alone(c: char) -> bool {
    matches!(c as u32, 0x3005..=0x3007 | 0x3041..=0x30ff | 0x31f0..=0x31ff | 0x3400..=0x9fff
        | 0xf900..=0xfaff | 0xff66..=0xff9d | 0x20000..=0x3ffff | 0xac00..=0xd7a3)
}

/// Sung together with the letter before it: きゃ is one sound.
fn with_the_one_before(c: char) -> bool {
    "ぁぃぅぇぉゃゅょゎァィゥェォャュョヮ\u{3099}\u{309a}".contains(c)
}

/// "[Verse 1]" says what comes, and nobody sings it.
fn heading(line: &str) -> bool {
    let of = [('[', ']'), ('［', '］'), ('【', '】')];
    let l = line.trim();
    (of.iter()).any(|(a, b)| l.starts_with(*a) && l.ends_with(*b) && l.matches(*a).count() == 1)
}

/// The lines of a text that are sung: neither the empty ones nor the headings.
pub fn sung_lines(text: &str) -> impl Iterator<Item = &str> {
    let some = |l: &&str| l.chars().any(char::is_alphanumeric) && !heading(l);
    text.trim_start_matches('\u{feff}').lines().filter(some)
}

/// The letters of a text, line by line as [`sung_lines`] gives them. A reading can stand behind a word that is
/// written in signs: 頭《あたま》.
pub fn letters(text: &str) -> Vec<Letter> {
    let mut out: Vec<Letter> = vec![];
    for (line, of) in sung_lines(text).enumerate() {
        let first = out.len();
        let (mut space, mut word, mut mark) = (false, false, String::new());
        let all: Vec<char> = of.chars().collect();
        // for each character whether it is drawn on the one before it: an accent, a tone, a joined Hindi letter
        let drawn = of
            .graphemes(true)
            .flat_map(|g| (0..g.chars().count()).map(|n| n > 0));
        let drawn: Vec<bool> = drawn.collect();
        let mut i = 0;
        while i < all.len() {
            let c = all[i];
            i += 1;
            if drawn[i - 1] && !space && mark.is_empty() && out.len() > first {
                out.last_mut().unwrap().text.push(c);
                continue;
            }
            if c == '《'
                && let Some(n) = all[i..].iter().position(|c| *c == '》')
            {
                let reading: Vec<char> = all[i..i + n].to_vec();
                i += n + 1;
                let many = read(&out[first..]);
                let from = out.len() - many;
                // each sign has its part of the reading
                for (k, l) in out[from..].iter_mut().enumerate() {
                    let at = |k: usize| k * reading.len() / many;
                    l.sung = Some(reading[at(k)..at(k + 1)].iter().collect());
                }
                continue;
            }
            if c.is_whitespace() {
                (space, word) = (true, false);
                continue;
            }
            let here = out.len() > first;
            if !c.is_alphanumeric() && !(word && c == '\'' || c == '’') && !alone(c) {
                // a mark has no sound: it goes with what stands before it, an opening one with what follows
                let opens = "([{（「『【〈“‘¿¡\"".contains(c) && !word;
                if here && !opens && !space {
                    out.last_mut().unwrap().text.push(c);
                } else {
                    mark.push(c);
                }
                word = false;
                continue;
            }
            if here && !space && (with_the_one_before(c) || word && !alone(c)) {
                out.last_mut().unwrap().text.push(c);
                continue;
            }
            out.push(Letter {
                text: std::mem::take(&mut mark) + &c.to_string(),
                sung: None,
                space: space && here,
                line,
            });
            (space, word) = (false, !alone(c));
        }
        if let (false, Some(l)) = (mark.is_empty(), out[first..].last_mut()) {
            l.text.push_str(&mark);
        }
    }
    out
}

/// How many letters at the end a reading behind them is for: the signs of one word. Another word begins after a
/// space, a mark or a word with a reading of its own.
fn read(line: &[Letter]) -> usize {
    let mut many = 0;
    for l in line.iter().rev() {
        let sign = l
            .text
            .chars()
            .find(|c| c.is_alphanumeric())
            .is_some_and(is_sign);
        let closed = many > 0 && l.text.ends_with(|c: char| !c.is_alphanumeric());
        if !sign || closed || l.sung.is_some() {
            break;
        }
        many += 1;
        if l.space || l.text.starts_with(|c: char| !c.is_alphanumeric()) {
            break;
        }
    }
    many
}

fn is_sign(c: char) -> bool {
    matches!(c as u32, 0x3005..=0x3007 | 0x3400..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x3ffff)
}

/// Where the words of a song are sung, from both sides of it ([`crate::apart::RATE`] samples a second).
/// `folder` holds the files of this module and of [`crate::apart`]. `told`: what is being done now.
pub fn sung(
    folder: &Path,
    (left, right): (&[f32], &[f32]),
    text: &[Letter],
    mut told: impl FnMut(&str),
) -> Result<Song, String> {
    // laid over nothing, both ways of hearing would agree on anything
    if left.iter().chain(right).all(|x| x.abs() < NOTHING) {
        return Err("nothing can be heard in this sound track".into());
    }
    let on = RunOptions::default();
    told("taking the voice out of the song");
    let voice = crate::apart::Apart::open(folder)?.voice(left, right, |_| {}, &on)?;
    let voice = crate::apart::slower(&voice);
    told("following it letter by letter");
    let whole: Vec<f32> = left.iter().zip(right).map(|(l, r)| (l + r) / 2.0).collect();
    let whole = crate::apart::slower(&whole);
    Ear::open(folder)?.song(&whole, &voice, text, |_| {}, &on)
}

pub struct Ear {
    model: Model,
    tokens: HashMap<String, usize>,
}

impl Ear {
    pub fn open(folder: &Path) -> Result<Ear, String> {
        let list = std::fs::read_to_string(folder.join(FILES[1]))
            .map_err(|e| format!("{}: {e}", FILES[1]))?;
        let tokens = list.lines().filter_map(|l| {
            let (t, n) = l.rsplit_once(' ')?;
            Some((t.to_string(), n.parse().ok()?))
        });
        Ok(Ear {
            tokens: tokens.collect(),
            model: Model::load_file(folder.join(FILES[0]))
                .map_err(|e| format!("{}: {e}", FILES[0]))?,
        })
    }

    /// How likely each of `wanted` is in each step, as logarithms: a row for each step.
    fn chances(
        &self,
        voice: &[f32],
        wanted: &[usize],
        mut told: impl FnMut(f64),
        on: &RunOptions,
    ) -> Result<Vec<Vec<f32>>, String> {
        let steps = voice.len() / STEP;
        let mut out = vec![vec![FLOOR; wanted.len()]; steps];
        let mut from = 0;
        while from < steps {
            let piece = &voice[from * STEP..((from + PIECE) * STEP).min(voice.len())];
            if piece.len() < 2 * STEP {
                break;
            }
            let n = piece.len() as f32;
            let mean = piece.iter().sum::<f32>() / n;
            let spread = (piece.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt();
            let even = piece.iter().map(|x| (x - mean) / (spread + 1e-5));
            let x = NdTensor::from_data([1, piece.len()], even.collect::<Vec<_>>());
            let y = self.model.run_one(x.view().into(), Some(on.clone()));
            let y: NdTensor<f32, 3> = y
                .map_err(|e| format!("following the song: {e}"))?
                .try_into()
                .map_err(|e| format!("following the song: {e}"))?;
            let [_, rows, width] = y.shape();
            let y = y.to_vec();
            let skip = if from > 0 { SHARED / 2 } else { 0 };
            for r in skip..rows.min(steps - from) {
                let row = &y[r * width..][..width];
                let top = row.iter().copied().fold(f32::MIN, f32::max);
                let all = row.iter().map(|v| (v - top).exp()).sum::<f32>().ln() + top;
                for (o, w) in out[from + r].iter_mut().zip(wanted) {
                    *o = (row[*w] - all).max(FLOOR);
                }
            }
            told(((from + PIECE).min(steps) * STEP) as f64 / RATE as f64);
            if from + PIECE >= steps {
                break;
            }
            from += PIECE - SHARED;
        }
        Ok(out)
    }

    /// Where each of `text`'s letters is sung. The model hears both the `voice` alone and the `whole` song
    /// ([`RATE`] samples a second): the one has no band in it, the other nothing missing. Where the two do not
    /// agree, neither can be believed.
    pub fn song(
        &self,
        whole: &[f32],
        voice: &[f32],
        text: &[Letter],
        mut told: impl FnMut(f64),
        on: &RunOptions,
    ) -> Result<Song, String> {
        let signs = self.signs(text);
        if signs.signs.is_empty() {
            return Err("none of its letters is known to the model".into());
        }
        let mut alone = self.chances(voice, &signs.wanted, &mut told, on)?;
        let with_band = self.chances(whole, &signs.wanted, &mut told, on)?;
        let steps = alone.len().min(with_band.len());
        alone.truncate(steps);
        if steps < 2 * signs.signs.len() {
            return Err(format!(
                "{} letters do not fit into {:.0} seconds",
                signs.signs.len(),
                voice.len() as f64 / RATE as f64
            ));
        }
        Ok(together(&alone, &with_band, &signs, voice, text))
    }

    /// What the model knows of each letter.
    fn signs(&self, text: &[Letter]) -> Signs {
        let mut s = Signs {
            wanted: vec![0],
            signs: vec![],
            whose: vec![],
        };
        for (k, l) in text.iter().enumerate() {
            let sung = l.sung.as_ref().unwrap_or(&l.text);
            for c in sung.chars().flat_map(plain).flat_map(char::to_lowercase) {
                if let Some(t) = self.tokens.get(c.encode_utf8(&mut [0; 4]) as &str) {
                    let at = s.wanted.iter().position(|w| w == t);
                    s.signs.push(at.unwrap_or_else(|| {
                        s.wanted.push(*t);
                        s.wanted.len() - 1
                    }));
                    s.whose.push(k);
                }
            }
        }
        s
    }
}

/// The letters of a text as the model knows them.
struct Signs {
    /// Its numbers for them, each once; 0 is "no new letter".
    wanted: Vec<usize>,
    /// Each sign of the text: which of `wanted`, and which letter it belongs to.
    signs: Vec<usize>,
    whose: Vec<usize>,
}

fn together(
    alone: &[Vec<f32>],
    with_band: &[Vec<f32>],
    signs: &Signs,
    voice: &[f32],
    text: &[Letter],
) -> Song {
    let loud = loudness(voice, alone.len());
    let a = timed(alone, signs, &loud, text);
    let b = timed(with_band, signs, &loud, text);
    // for each letter at each moment the hearing that is surer of it: a voice that was taken for the band is still in
    // the whole song, and one under a loud band is clear alone
    let both: Vec<Vec<f32>> = (alone.iter().zip(with_band))
        .map(|(x, y)| x.iter().zip(y).map(|(x, y)| x.max(*y)).collect())
        .collect();
    let letters = timed(&both, signs, &loud, text);
    let lines = text.last().map_or(0, |l| l.line + 1);
    let doubtful = (0..lines).map(|n| {
        let same = a.iter().zip(&b).zip(&letters);
        let (mut all, mut off) = (0.0, 0.0);
        for ((a, b), c) in same.filter(|s| s.1.letter.line == n) {
            let apart = |x: &Sung, y: &Sung| (x.start - y.start).abs() > APART;
            all += 1.0;
            // what the two make together can also be where neither of them heard it
            off += f64::from(apart(a, b) || (apart(a, c) && apart(b, c)));
        }
        let known = signs.whose.iter().any(|k| text[*k].line == n);
        off > MANY * all || !known
    });
    Song {
        doubtful: doubtful.collect(),
        letters,
    }
}

/// The likeliest time of each letter, and how long it is held.
fn timed(chances: &[Vec<f32>], signs: &Signs, loud: &[f32], text: &[Letter]) -> Vec<Sung> {
    let steps = chances.len();
    let line = |k: usize| text[signs.whose[k]].line;
    let goes_on: Vec<bool> = (1..signs.whose.len())
        .map(|k| line(k - 1) == line(k))
        .collect();
    let places = lay(chances, &signs.signs, &goes_on, loud);
    let (mut from, mut last) = (vec![None; text.len()], vec![0usize; text.len()]);
    for ((a, b), k) in places.iter().zip(&signs.whose) {
        from[*k] = from[*k].or(Some(*a));
        last[*k] = *b;
    }
    let second = |t: usize| t as f64 * STEP as f64 / RATE as f64;
    let mut out: Vec<Sung> = vec![];
    for (k, l) in text.iter().enumerate() {
        let begins = |k: usize| from[k].map(|t| (second(t) - LATE).max(0.0));
        let start = begins(k).unwrap_or_else(|| {
            // not known to the model: between the ones of its line that are, and close to them at the line's end
            let before = (0..k).rev().find_map(|i| Some((i, begins(i)?)));
            let after = (k + 1..text.len()).find_map(|i| Some((i, begins(i)?)));
            let here = |x: &(usize, f64)| text[x.0].line == l.line;
            let between = |(i, a): (usize, f64), (j, b): (usize, f64)| {
                a + (b - a) * (k - i) as f64 / (j - i) as f64
            };
            match (before, after) {
                (Some(a), Some(b)) if here(&a) == here(&b) => between(a, b),
                (Some(a), b) if here(&a) || b.is_none() => {
                    let next = b.map_or(f64::INFINITY, |b| between(a, b));
                    (a.1 + 0.2 * (k - a.0) as f64).min(next)
                }
                (a, Some(b)) => {
                    let last = a.map_or(0.0, |a| between(a, b));
                    (b.1 - 0.2 * (b.0 - k) as f64).max(last)
                }
                _ => 0.0,
            }
        });
        if let Some(b) = out.last_mut() {
            b.end = b.end.min(start).max(b.start);
        }
        // held until the voice is gone; the next letter ends it before
        let a = from[k].map_or((start / second(1)) as usize, |_| last[k] + 1);
        let most = a + (HELD / second(1)) as usize;
        let quiet = |t: &usize| loud[*t] < SILENT && loud.get(t + 4).is_none_or(|l| *l < SILENT);
        let end = (a..steps.min(most)).find(quiet).unwrap_or(steps.min(most));
        out.push(Sung {
            letter: l.clone(),
            start,
            end: second(end).max(start),
        });
    }
    out
}

/// Wide Latin letters and digits as the usual ones.
fn plain(c: char) -> Option<char> {
    match c as u32 {
        n @ 0xff01..=0xff5e => char::from_u32(n - 0xfee0),
        0x2019 => Some('\''),
        _ => Some(c),
    }
}

/// The voice in each step, in dB below its loud parts.
fn loudness(voice: &[f32], steps: usize) -> Vec<f32> {
    let power = |t: usize| {
        let part = &voice[t * STEP..((t + 1) * STEP).min(voice.len())];
        part.iter().map(|x| x * x).sum::<f32>() / part.len().max(1) as f32
    };
    let power: Vec<f32> = (0..steps).map(power).collect();
    let near = |t: usize| {
        let part = &power[t.saturating_sub(1)..(t + 2).min(steps)];
        part.iter().sum::<f32>() / part.len() as f32
    };
    let even: Vec<f32> = (0..steps).map(near).collect();
    let mut by = even.clone();
    by.sort_by(f32::total_cmp);
    let top = by.get(steps * 95 / 100).copied().unwrap_or(0.0).max(1e-12);
    even.iter()
        .map(|p| 10.0 * (p / top + 1e-6).log10())
        .collect()
}

/// The first and the last step of each sign, in the order of the text, where all together are the likeliest.
/// `goes_on`: for each sign but the last, whether the next one is in the same line.
fn lay(
    chances: &[Vec<f32>],
    signs: &[usize],
    goes_on: &[bool],
    loud: &[f32],
) -> Vec<(usize, usize)> {
    let n = signs.len();
    // before, between and after the signs stands "no new letter": 0, sign 0, 1, sign 1, ...
    let wide = 2 * n + 1;
    let mut came = vec![0u8; chances.len() * wide];
    let mut worth = vec![f32::MIN / 2.0; wide];
    let said = |t: usize, j: usize| match j % 2 {
        0 if j > 0 && j < wide - 1 && goes_on[j / 2 - 1] => chances[t][0] - WAITING,
        0 => chances[t][0],
        _ => chances[t][signs[j / 2]] - if loud[t] < SILENT { UNSUNG } else { 0.0 },
    };
    (worth[0], worth[1]) = (said(0, 0), said(0, 1));
    for t in 1..chances.len() {
        for j in (0..wide).rev() {
            let (mut best, mut by) = (worth[j], 0);
            if j > 0 && worth[j - 1] > best {
                (best, by) = (worth[j - 1], 1);
            }
            // from sign to sign without a gap, unless it is the same one twice
            if j > 2 && j % 2 == 1 && signs[j / 2] != signs[j / 2 - 1] && worth[j - 2] > best {
                (best, by) = (worth[j - 2], 2);
            }
            worth[j] = best + said(t, j);
            came[t * wide + j] = by;
        }
    }
    let mut j = if worth[wide - 1] > worth[wide - 2] {
        wide - 1
    } else {
        wide - 2
    };
    let mut out = vec![(usize::MAX, 0); n];
    for t in (0..chances.len()).rev() {
        if j % 2 == 1 {
            let o = &mut out[j / 2];
            *o = (t, o.1.max(t));
        }
        j -= came[t * wide + j] as usize;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> Vec<String> {
        let show = |l: &Letter| match &l.sung {
            Some(s) => format!("{}={s}", l.text),
            None => (if l.space { "_" } else { "" }).to_string() + &l.text,
        };
        letters(text).iter().map(show).collect()
    }

    #[test]
    fn letters_of_each_script() {
        assert_eq!(shown("きゃっ、夜だ"), ["きゃ", "っ、", "夜", "だ"]);
        assert_eq!(
            shown("I'm here, (oh) well-known"),
            ["I'm", "_here,", "_(oh)", "_well-", "known"]
        );
        assert_eq!(shown("「恋」は Love"), ["「恋」", "は", "_Love"]);
        assert_eq!(
            shown("大丈夫《だいじょうぶ》さ"),
            ["大=だい", "丈=じょ", "夫=うぶ", "さ"]
        );
        assert_eq!(shown("사랑 해"), ["사", "랑", "_해"]);
        assert_eq!(shown("नमस्ते जी"), ["नमस्ते", "_जी"]);
        assert_eq!(shown("e\u{301}lan ก้าว"), ["e\u{301}lan", "_ก้าว"]);
        assert_eq!(letters("a\n\n...\nb")[1].line, 1);
        assert_eq!(
            shown("［Verse 1］\n夜\n[Chorus]\n【サビ】\n[a] b"),
            ["夜", "[a]", "_b"]
        );
    }

    #[test]
    fn a_reading_is_for_the_word_before_it() {
        assert_eq!(shown("夜 空《そら》"), ["夜", "空=そら"]);
        assert_eq!(
            shown("今日《きょう》空《そら》"),
            ["今=き", "日=ょう", "空=そら"]
        );
        assert_eq!(shown("夜、空《そら》"), ["夜、", "空=そら"]);
        assert_eq!(shown("「恋《こい》」と"), ["「恋」=こい", "と"]);
        assert_eq!(
            shown("「大丈夫《だいじょうぶ》」"),
            ["「大=だい", "丈=じょ", "夫」=うぶ"]
        );
    }

    #[test]
    fn nobody_sings_in_silence() {
        let still = vec![0.0005; 20 * crate::apart::RATE];
        let found = sung(
            Path::new("no folder"),
            (&still, &still),
            &letters("la la"),
            |_| {},
        );
        assert!(found.is_err_and(|e| e.contains("nothing can be heard")));
    }

    #[test]
    fn a_place_that_neither_heard_alone_is_doubtful() {
        let text = letters("あい");
        let signs = Signs {
            wanted: vec![0, 1, 2],
            signs: vec![1, 2],
            whose: vec![0, 1],
        };
        // both hear it at 20 and 40; late in it the one hears only the first letter, the other only the second
        let heard = |late: (usize, usize)| {
            let mut c = vec![vec![-0.1, -9.0, -9.0]; 400];
            for (t, s, p) in [(20, 1, -4.0), (40, 2, -4.0), (late.0, late.1, -0.1)] {
                c[t] = vec![-2.5, -9.0, -9.0];
                c[t][s] = p;
            }
            c
        };
        let voice = vec![0.5; 400 * STEP];
        let (a, b) = (heard((300, 1)), heard((320, 2)));
        let same = together(&a, &a, &signs, &voice, &text);
        let other = together(&b, &b, &signs, &voice, &text);
        for one in [&same, &other] {
            assert!(one.letters[1].start < 1.0 && !one.doubtful[0]);
        }
        let both = together(&a, &b, &signs, &voice, &text);
        assert!(both.letters[0].start > 5.0 && both.doubtful[0]);
    }

    #[test]
    fn a_letter_the_model_does_not_know_stays_with_its_line() {
        let text = letters("あ龘\n龘い龘う\n龘");
        // the model knows あ in step 50, い in 1000 and う in 1020
        let signs = Signs {
            wanted: vec![0, 1, 2, 3],
            signs: vec![1, 2, 3],
            whose: vec![0, 3, 5],
        };
        let mut c = vec![vec![-0.1, -9.0, -9.0, -9.0]; 1100];
        for (t, s) in [(50, 1), (1000, 2), (1020, 3)] {
            c[t] = vec![-9.0; 4];
            c[t][s] = -0.1;
        }
        let song = timed(&c, &signs, &[0.0; 1100], &text);
        let begins: Vec<f64> = song
            .iter()
            .map(|l| (l.start * 100.0).round() / 100.0)
            .collect();
        assert_eq!(begins, [0.97, 1.17, 19.77, 19.97, 20.17, 20.37, 20.57]);
        let heard = together(&c, &c, &signs, &[0.1; 1100 * STEP], &text);
        assert_eq!(heard.doubtful, [false, false, true]);
    }

    #[test]
    fn a_word_that_comes_twice_is_found_twice() {
        // sign 1 in steps 2 and 7, sign 2 in step 4, and silence else
        let mut c = vec![vec![-0.1, -9.0, -9.0]; 10];
        for (t, s) in [(2, 1), (4, 2), (7, 1)] {
            c[t] = vec![-9.0; 3];
            c[t][s] = -0.1;
        }
        assert_eq!(
            lay(&c, &[1, 2, 1], &[true; 2], &[0.0; 10]),
            [(2, 2), (4, 4), (7, 7)]
        );
    }
}
