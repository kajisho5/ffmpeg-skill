//! The words on the picture. They are drawn here, letter by letter, as a film of their own: nothing
//! behind them, frame for frame as long as the clip, laid over it in the one encode. The review page
//! shows the very same pictures.

use editing::captions::{Frame, Look, Title, band};
use editing::pages::Page;
use editing::style::Style;
use ffskill::state::die;
use senses::film::{Film, Strip};
use senses::letters::{Ink, Letters, Line, plate};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// A page with its letters in place, ready to be drawn with any of its words lit up.
pub struct Set {
    lines: Vec<(Line, f32)>,
    size: (u32, u32),
    pub missing: Vec<char>,
}

/// Put a page's letters in place.
pub fn set(page: &Page, frame: &Frame, look: &Look, room: f64, letters: &mut Letters) -> Set {
    let widest = frame.width as f32 * room as f32;
    let lines: Vec<(Line, f32)> = page
        .lines
        .iter()
        .map(|l| {
            let texts: Vec<&str> = l.iter().map(|u| u.text.as_str()).collect();
            let line = letters.line(&texts, &look.style);
            // a single word wider than the room is drawn smaller
            let k = (widest / line.width.max(1.0)).min(1.0);
            (line, k)
        })
        .collect();
    let mut missing: Vec<char> = lines
        .iter()
        .flat_map(|l| l.0.missing.iter().copied())
        .collect();
    missing.sort_unstable();
    missing.dedup();
    Set {
        lines,
        size: band(frame, look),
        missing,
    }
}

fn blank((w, h): (u32, u32)) -> Pixmap {
    Pixmap::new(w, h).unwrap_or_else(|| die("a picture for the letters does not fit in memory"))
}

fn paint(solid: f32) -> PixmapPaint {
    PixmapPaint {
        opacity: solid,
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    }
}

/// How wide a canvas is that fills `width` when it is drawn `k` times as big.
fn wider(width: u32, k: f32) -> u32 {
    if k < 1.0 {
        ((width as f32 / k) as u32).next_multiple_of(2)
    } else {
        width
    }
}

/// `p` drawn `size` times as big around its middle, `solid` seen through.
fn scaled(p: &Pixmap, size: f32, solid: f32) -> Pixmap {
    let mut out = blank((p.width(), p.height()));
    let (cx, cy) = (p.width() as f32 / 2.0, p.height() as f32 / 2.0);
    let t = Transform::from_translate(cx, cy)
        .pre_scale(size, size)
        .pre_translate(-cx, -cy);
    out.draw_pixmap(0, 0, p.as_ref(), &paint(solid), t, None);
    out
}

/// The page with the unit `active` lit up.
pub fn picture(set: &Set, look: &Look, active: Option<usize>, letters: &mut Letters) -> Pixmap {
    let style = &look.style;
    let mut p = blank(set.size);
    let (w, h) = (set.size.0 as f32, set.size.1 as f32);
    let block = set.lines.len() as f32 * look.step();
    let first = h / 2.0 - block / 2.0 + look.step() * 0.5 + style.size * 0.36;
    let mut before = 0;
    for (i, (line, k)) in set.lines.iter().enumerate() {
        let y = first + i as f32 * look.step();
        // one that is drawn smaller needs room at its full size first
        let mut on = blank((wider(set.size.0, *k), set.size.1));
        let x = (on.width() as f32 - line.width) / 2.0;
        if let Some(ink) = look.plate {
            let (s, side) = (style.size, style.size * 0.32);
            plate(
                &mut on,
                x - side,
                y - s * 0.95,
                line.width + 2.0 * side,
                s * 1.3,
                s * 0.26,
                ink,
            );
        }
        letters.draw(&mut on, line, x, y, style, |j| {
            if Some(before + j) == active {
                look.accent
            } else {
                style.ink
            }
        });
        let (cx, cy) = (w / 2.0, y - style.size * 0.36);
        let t = Transform::from_translate(cx, cy)
            .pre_scale(*k, *k)
            .pre_translate(-(on.width() as f32) / 2.0, -cy);
        let t = if *k < 1.0 { t } else { Transform::identity() };
        p.draw_pixmap(0, 0, on.as_ref(), &paint(1.0), t, None);
        before += line.words.len();
    }
    p
}

/// What a film is written with, and what it said when it could not be.
struct Reel(Film<std::io::BufWriter<std::fs::File>>, String);

impl Reel {
    fn new(out: &str, size: (u32, u32), rate: (u32, u32)) -> Reel {
        let film = ffskill::files::own_file(out)
            .and_then(|f| Film::new(std::io::BufWriter::new(f), size.0, size.1, rate));
        let film = film.unwrap_or_else(|e| die(format!("could not write the letters' film: {e}")));
        Reel(film, out.into())
    }
    fn show(&mut self, p: &Pixmap, frames: u64) {
        if let Err(e) = self.0.show(p, frames as u32) {
            die(format!("could not write the letters' film: {e}"));
        }
    }
    fn finish(self) -> Strip {
        let done = self.0.strip(&self.1);
        done.unwrap_or_else(|e| die(format!("could not write the letters' film: {e}")))
    }
}

/// What the written film holds.
pub struct Written {
    pub film: Strip,
    /// Row-local page index, first frame actually shown (None when omitted), reason.
    pub changed: Vec<(usize, Option<u64>, &'static str)>,
    /// The box the letters fill at their widest, in the band: x, y, width, height.
    pub filled: (u32, u32, u32, u32),
    /// Letters no font of this machine has.
    pub missing: String,
}

/// Write the pages as a film the size of [`band`].
pub fn film(
    pages: &[Page],
    frame: &Frame,
    look: &Look,
    room: f64,
    letters: &mut Letters,
    out: &str,
) -> Written {
    let size = band(frame, look);
    let mut reel = Reel::new(out, size, frame.rate);
    let empty = blank(size);
    let mut missing = String::new();
    let mut seen = (size.0, 0u32, size.1, 0u32);
    let mut now = 0u64;
    let mut changed = vec![];
    for (i, page) in pages.iter().enumerate() {
        let first = frame.at(page.start);
        let (from, to) = (first.max(now), frame.at(page.end));
        if to <= from {
            changed.push((
                i,
                None,
                if to <= first {
                    "frame_rounding"
                } else {
                    "row_overlap"
                },
            ));
            continue;
        }
        if first < from {
            changed.push((i, Some(from), "row_overlap"));
        }
        reel.show(&empty, from - now);
        let set = set(page, frame, look, room, letters);
        for c in &set.missing {
            if !missing.contains(*c) {
                missing.push(*c);
            }
        }
        // the middle of a frame decides which word it shows
        let active = |n: u64| page.active(frame.seconds(n) + 0.5 * frame.seconds(1));
        let mut n = from;
        while n < to {
            let word = active(n);
            let until = (n + 1..to).find(|m| active(*m) != word).unwrap_or(to);
            let p = picture(&set, look, word, letters);
            if n == from {
                widen(&p, &mut seen);
            }
            // a new page arrives in three frames: small and faint, a little too big, right
            for (k, (big, solid)) in [(0.88f32, 0.55f32), (1.03, 1.0)].into_iter().enumerate() {
                if n == from + k as u64 && n < until && to - from > 6 {
                    reel.show(&scaled(&p, big, solid), 1);
                    n += 1;
                }
            }
            reel.show(&p, until - n);
            n = until;
        }
        now = to;
    }
    reel.show(&empty, frame.frames - now);
    let film = reel.finish();
    let (x0, x1, y0, y1) = seen;
    Written {
        film,
        changed,
        filled: (
            x0.min(x1),
            y0.min(y1),
            x1.saturating_sub(x0),
            y1.saturating_sub(y0),
        ),
        missing,
    }
}

/// Widen `seen` (x0, x1, y0, y1) to what is clearly visible in `p`.
fn widen(p: &Pixmap, seen: &mut (u32, u32, u32, u32)) {
    let w = p.width();
    for (i, c) in p.pixels().iter().enumerate() {
        if c.alpha() > 200 {
            let (x, y) = (i as u32 % w, i as u32 / w);
            seen.0 = seen.0.min(x);
            seen.1 = seen.1.max(x + 1);
            seen.2 = seen.2.min(y);
            seen.3 = seen.3.max(y + 1);
        }
    }
}

/// The title's plates and letters.
pub fn title_picture(title: &Title, letters: &mut Letters) -> Pixmap {
    let (s, around) = (title.style.size, title.style.size * 0.8);
    let size = (
        title.width,
        ((title.height() + 2.0 * around) as u32).next_multiple_of(2),
    );
    let mut full = blank(size);
    for (i, l) in title.lines.iter().enumerate() {
        let line = letters.line(&[l], &title.style);
        let k = (title.widest / line.width.max(1.0)).min(1.0);
        let mut on = blank((wider(size.0, k), size.1));
        let x = (on.width() as f32 - line.width) / 2.0;
        let y = around + (i as f32 + 0.5) * title.step() + s * 0.36;
        let white = Ink(255, 255, 255, 1.0);
        plate(
            &mut on,
            x - s * 0.35,
            y - s * 1.02,
            line.width + s * 0.7,
            title.step() + 1.0,
            s * 0.3,
            white,
        );
        letters.draw(&mut on, &line, x, y, &title.style, |_| title.style.ink);
        let (cx, cy) = (size.0 as f32 / 2.0, y - s * 0.36);
        let t = Transform::from_translate(cx, cy)
            .pre_scale(k, k)
            .pre_translate(-(on.width() as f32) / 2.0, -cy);
        full.draw_pixmap(0, 0, on.as_ref(), &paint(1.0), t, None);
    }
    full
}

/// Write the title as a film; returns its size.
pub fn title_film(title: &Title, frame: &Frame, letters: &mut Letters, out: &str) -> (Strip, u32) {
    let full = title_picture(title, letters);
    let size = (full.width(), full.height());
    let mut reel = Reel::new(out, size, frame.rate);
    let arrive = [(0.8, 0.5), (0.96, 0.9), (1.03, 1.0), (1.01, 1.0)];
    let leave = [0.75, 0.5, 0.25];
    let still = title
        .frames
        .saturating_sub((arrive.len() + leave.len()) as u64);
    if still > 0 {
        for (big, solid) in arrive {
            reel.show(&scaled(&full, big, solid), 1);
        }
        reel.show(&full, still);
        for solid in leave {
            reel.show(&scaled(&full, 1.0, solid), 1);
        }
    } else {
        reel.show(&full, title.frames);
    }
    reel.show(&blank(size), frame.frames - title.frames.min(frame.frames));
    (reel.finish(), size.1)
}

/// Letters in a picture no larger than they are.
pub struct Block {
    picture: Pixmap,
    /// The letters' own size, and the room around them for what they throw.
    pub width: f32,
    pub height: f32,
    pub around: f32,
    pub missing: String,
}

/// `lines` one under the other. `align`: 0 begins them all at the left, 1 ends them at the right.
pub fn block(lines: &[String], style: &Style, align: f32, letters: &mut Letters) -> Block {
    let set: Vec<Line> = lines.iter().map(|l| letters.line(&[l], style)).collect();
    let width = set.iter().map(|l| l.width).fold(1.0, f32::max);
    let step = style.size * 1.28;
    let height = set.len().max(1) as f32 * step;
    let around = (style.edge + style.soft * 3.0 + style.drop + style.size * 0.35).ceil();
    let side = |v: f32| ((v + 2.0 * around).ceil() as u32).next_multiple_of(2);
    let mut picture = blank((side(width), side(height)));
    for (i, l) in set.iter().enumerate() {
        let x = around + align * (width - l.width);
        let y = around + (i as f32 + 0.5) * step + style.size * 0.36;
        letters.draw(&mut picture, l, x, y, style, |_| style.ink);
    }
    let mut missing: Vec<char> = set.iter().flat_map(|l| l.missing.iter().copied()).collect();
    missing.sort_unstable();
    missing.dedup();
    Block {
        picture,
        width,
        height,
        around,
        missing: missing.into_iter().collect(),
    }
}

/// `lines` as columns, the first one at the right. `plates`: on light ones, like a title.
pub fn columns(lines: &[String], style: &Style, plates: bool, letters: &mut Letters) -> Block {
    let set: Vec<_> = lines.iter().map(|l| letters.column(l, style)).collect();
    let s = style.size;
    // a plate reaches beyond its letters at both ends
    let (step, beyond) = if plates {
        (s * 1.42, s * 0.35)
    } else {
        (s * 1.28, 0.0)
    };
    let width = set.len().max(1) as f32 * step;
    let height = set.iter().map(|c| c.length).fold(1.0, f32::max) + 2.0 * beyond;
    let around = (style.edge + style.soft * 3.0 + style.drop + s * 0.35).ceil();
    let side = |v: f32| ((v + 2.0 * around).ceil() as u32).next_multiple_of(2);
    let mut picture = blank((side(width), side(height)));
    let left = |i: usize| around + width - (i as f32 + 1.0) * step;
    if plates {
        for (i, c) in set.iter().enumerate() {
            let white = Ink(255, 255, 255, 1.0);
            let long = c.length + 2.0 * beyond;
            plate(
                &mut picture,
                left(i),
                around,
                step + 1.0,
                long,
                s * 0.3,
                white,
            );
        }
    }
    for (i, c) in set.iter().enumerate() {
        let (x, y) = (left(i) + (step - s) / 2.0, around + beyond);
        letters.draw(&mut picture, &c.line, x, y, style, |_| style.ink);
    }
    let mut missing: Vec<char> = set.iter().flat_map(|c| c.line.missing.clone()).collect();
    missing.sort_unstable();
    missing.dedup();
    Block {
        picture,
        width,
        height,
        around,
        missing: missing.into_iter().collect(),
    }
}

/// Write the block as a film of `frames` frames: it comes and goes softly.
pub fn block_film(b: &Block, frames: u64, rate: (u32, u32), out: &str) {
    let size = (b.picture.width(), b.picture.height());
    let mut reel = Reel::new(out, size, rate);
    let (come, go) = ([0.3, 0.65, 0.9], [0.65, 0.3]);
    let still = frames.saturating_sub((come.len() + go.len()) as u64);
    if still < 6 {
        reel.show(&b.picture, frames);
        reel.finish();
        return;
    }
    for solid in come {
        reel.show(&scaled(&b.picture, 1.0, solid), 1);
    }
    reel.show(&b.picture, still);
    for solid in go {
        reel.show(&scaled(&b.picture, 1.0, solid), 1);
    }
    reel.finish();
}

#[cfg(test)]
mod tests {
    use super::*;
    use editing::pages::Unit;

    /// A word wider than the frame is drawn smaller, all of it: its ends used to be cut off first.
    #[test]
    fn a_word_drawn_smaller_keeps_its_ends() {
        let frame = Frame {
            width: 400,
            height: 720,
            rate: (25, 1),
            frames: 25,
        };
        let look = Look::named("plain", 40.0);
        let mut letters = Letters::new("en", &[]);
        let page = Page {
            start: 0.0,
            end: 1.0,
            lines: vec![vec![Unit {
                text: "M".repeat(20),
                start: 0.0,
                end: 1.0,
            }]],
        };
        let set = set(&page, &frame, &look, 0.8, &mut letters);
        assert!(set.lines[0].1 < 0.7, "it has to be drawn smaller");
        let p = picture(&set, &look, None, &mut letters);
        let mut seen = (p.width(), 0, p.height(), 0);
        widen(&p, &mut seen);
        let wide = seen.1 as f32 - seen.0 as f32;
        assert!((300.0..=330.0).contains(&wide), "{wide} of 320");
    }
}
