//! A title and letters from top to bottom, the first column at the right, as Japanese stands on a sign.

use super::letters::{Filled, Over, inked, laid_over, language_of, missing, told, wrapped};
use super::picture::Graph;
use super::wish::{LetterSize, Wish};
use super::work::Work;
use crate::make::captions as drawn;
use editing::captions::{Frame, plain_title};
use editing::facts::Face;
use editing::places::Safe;
use editing::style::Style;
use senses::column::Down;
use senses::letters::Letters;

/// A part of the frame, in parts of it: left, top, right, bottom.
type Area = (f64, f64, f64, f64);

/// How much of `b` is under `a`.
fn shared(a: Area, b: Area) -> f64 {
    let wide = a.2.min(b.2) - a.0.max(b.0);
    let high = a.3.min(b.3) - a.1.max(b.1);
    wide.max(0.0) * high.max(0.0) / ((b.2 - b.0) * (b.3 - b.1)).max(1e-9)
}

/// Where a block `size` goes inside `within`: at the right and the top, at the left where that is taken, else where
/// least of the faces and nothing `taken` is under it. Its upper left corner.
fn free(
    size: (f64, f64),
    within: Area,
    faces: &[(u64, Face)],
    span: (u64, u64),
    taken: &[Area],
) -> (f64, f64) {
    let near: Vec<Area> = faces
        .iter()
        .filter(|(n, _)| span.0 <= *n && *n < span.1)
        .map(|(_, f)| {
            let (x, y, w, h) = (f.x as f64, f.y as f64, f.w as f64, f.h as f64);
            // hair just touched is no harm; a beard is below what is found
            (x, y + 0.05 * h, x + w, y + 1.1 * h)
        })
        .collect();
    let covers = |x: f64, y: f64| {
        let own = (x, y, x + size.0, y + size.1);
        if taken.iter().any(|t| shared(own, *t) > 0.0) {
            return f64::INFINITY;
        }
        let over: Vec<f64> = near
            .iter()
            .map(|f| shared(own, *f))
            .filter(|s| *s > 0.0)
            .collect();
        // a face that passes by for a moment is none
        if 10 * over.len() > near.len() {
            over.iter().sum()
        } else {
            0.0
        }
    };
    let (wide, high) = (
        (within.2 - within.0 - size.0).max(0.0),
        (within.3 - within.1 - size.1).max(0.0),
    );
    const STEPS: usize = 20;
    let part = |i: usize| i as f64 / STEPS as f64;
    let mut best = (f64::INFINITY, f64::INFINITY, within.0 + wide, within.1);
    for i in 0..=STEPS {
        for j in 0..=STEPS {
            // from the right; the left side is nearer than the middle
            let (a, b) = (part(i), part(j));
            let far = a.min(1.0 - a + 0.01) + 0.5 * b;
            let (x, y) = (within.0 + wide * (1.0 - a), within.1 + high * b);
            let c = covers(x, y);
            if (c, far) < (best.0, best.1) {
                best = (c, far, x, y);
            }
        }
    }
    (best.2, best.3)
}

/// `text` in columns no longer than `room.1` and together no wider than `room.0`, both in pixels.
fn laid(
    text: &str,
    style: impl Fn(f32) -> Style,
    size: f32,
    plates: bool,
    room: (f64, f64),
) -> drawn::Block {
    let text = text.replace("\\n", "\n");
    let language = language_of(&text);
    let mut letters = Letters::new(language, &[]);
    let (wide, long) = (room.0 as f32, room.1 as f32);
    let mut size = size;
    loop {
        let style = style(size);
        let longest = if plates { long - size * 0.7 } else { long };
        let lines = wrapped(&text, language, longest, &style, &mut Down(&mut letters));
        let block = drawn::columns(&lines, &style, plates, &mut letters);
        let k = (wide / block.width).min(long / block.height);
        // smaller letters need fewer columns: a little at a time finds the largest that fit
        if k >= 1.0 || size < 6.0 {
            return block;
        }
        size *= k.clamp(0.5, 0.96);
    }
}

pub fn over(
    w: &Wish,
    work: &Work,
    dir: &str,
    edges: &Safe,
    filled: &[Filled],
    g: &mut Graph,
    out: &mut Vec<Over>,
) {
    let f: &Frame = &work.frame;
    let (fw, fh) = (f.width as f64, f.height as f64);
    let within = (edges.left, edges.top, 1.0 - edges.right, 1.0 - edges.bottom);
    let mut taken: Vec<(Area, (u64, u64))> = filled
        .iter()
        .map(|x| ((0.0, x.high.0, 1.0, x.high.1), x.span))
        .collect();
    let meets = |a: (u64, u64), b: (u64, u64)| a.0 < b.1 && b.0 < a.1;
    let own = |taken: &[(Area, (u64, u64))], span| -> Vec<Area> {
        taken
            .iter()
            .filter(|t| meets(t.1, span))
            .map(|t| t.0)
            .collect()
    };
    // columns end above the captions
    let above = |areas: &[Area]| {
        let low = areas
            .iter()
            .filter(|a| a.0 == 0.0 && a.2 == 1.0 && a.1 > 0.4)
            .map(|a| a.1);
        (within.0, within.1, within.2, low.fold(within.3, f64::min))
    };
    let pixels = |a: Area| ((a.2 - a.0) * fw, (a.3 - a.1) * fh);
    let short = f.width.min(f.height) as f32;
    if let Some(t) = w.title.as_deref().filter(|t| !t.trim().is_empty())
        && !work.sound_only()
    {
        let span = (0, f.at(3.0).min(f.frames));
        let areas = own(&taken, span);
        let room = above(&areas);
        let block = laid(t.trim(), plain_title, short * 0.074, true, pixels(room));
        missing(&block.missing);
        let size = (block.width as f64 / fw, block.height as f64 / fh);
        let (x, y) = free(size, room, &work.faces, span, &areas);
        taken.push(((x, y, x + size.0, y + size.1), span));
        out.push(laid_over(
            &block,
            span,
            (x * fw, y * fh),
            &format!("{dir}/title.mov"),
            f,
            g,
        ));
        g.did
            .push("a title over the first seconds, from top to bottom".into());
    }
    for (n, l) in w.letters.iter().enumerate() {
        let span = (
            f.at(l.from),
            l.to.map_or(f.frames, |t| f.at(t).min(f.frames)),
        );
        if span.1 <= span.0 {
            continue;
        }
        let areas = own(&taken, span);
        let room = if w.letters_at.is_none() {
            above(&areas)
        } else {
            within
        };
        let size = match w.letters_size {
            Some(LetterSize::Pixels(p)) => p as f32,
            Some(LetterSize::Part(p)) => (p * fh) as f32,
            None => short * 0.075,
        };
        let style = |size| inked(Style::caption(size), w.letters_ink);
        let block = laid(&l.text, style, size, false, pixels(room));
        missing(&block.missing);
        let (wide, tall) = (block.width as f64, block.height as f64);
        let size = (wide / fw, tall / fh);
        let (x, y) = match w.letters_at {
            Some(at) => at.corner((wide, tall), (fw, fh), edges),
            None => {
                let (x, y) = free(size, room, &work.faces, span, &areas);
                (x * fw, y * fh)
            }
        };
        let (left, top) = (x / fw, y / fh);
        taken.push(((left, top, left + size.0, top + size.1), span));
        out.push(laid_over(
            &block,
            span,
            (x, y),
            &format!("{dir}/letters{n}.mov"),
            f,
            g,
        ));
        g.did
            .push(format!("{}, from top to bottom", told(l, span, f)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Area = (0.0, 0.0, 1.0, 1.0);

    #[test]
    fn columns_stand_at_the_right_unless_somebody_does() {
        let at = |x: f32| {
            let face = Face {
                score: 1.0,
                x,
                y: 0.1,
                w: 0.3,
                h: 0.3,
                marks: [(0.0, 0.0); 5],
            };
            free((0.2, 0.6), ALL, &[(5, face)], (0, 10), &[])
        };
        assert!(at(0.1).0 > 0.79 && at(0.6).0 < 0.01);
        // one that stands there already
        let next = free((0.2, 0.6), ALL, &[], (0, 10), &[(0.8, 0.0, 1.0, 0.6)]);
        assert!(next.0 < 0.01 && next.1 < 0.01, "{next:?}");
    }
}
