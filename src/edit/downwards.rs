//! A title and letters from top to bottom, the first column at the right, as Japanese stands on a sign.

use super::letters::{Filled, Over, inked, laid_over, language_of, missing, told, wrapped};
use super::picture::{Graph, logo_box};
use super::wish::{LetterSize, Wish};
use super::work::Work;
use crate::make::captions as drawn;
use editing::captions::{Frame, plain_title};
use editing::facts::Face;
use editing::places::Safe;
use editing::style::Style;
use senses::column::Down;
use senses::letters::Letters;
use std::collections::HashSet;

/// A part of the frame, in parts of it: left, top, right, bottom.
type Area = (f64, f64, f64, f64);

/// How much of `b` is under `a`.
fn shared(a: Area, b: Area) -> f64 {
    let wide = a.2.min(b.2) - a.0.max(b.0);
    let high = a.3.min(b.3) - a.1.max(b.1);
    wide.max(0.0) * high.max(0.0) / ((b.2 - b.0) * (b.3 - b.1)).max(1e-9)
}

/// Where a block `size` goes inside `within`: at the right and the top, at the left where that is taken, else where
/// least of the faces is under it. Its upper left corner; None where something `taken` is everywhere.
fn free(
    size: (f64, f64),
    within: Area,
    faces: &[(u64, Face)],
    span: (u64, u64),
    taken: &[Area],
) -> Option<(f64, f64)> {
    let near: Vec<(u64, Area)> = faces
        .iter()
        .filter(|(n, _)| span.0 <= *n && *n < span.1)
        .map(|(n, f)| {
            let (x, y, w, h) = (f.x as f64, f.y as f64, f.w as f64, f.h as f64);
            // hair just touched is no harm; a beard is below what is found
            (*n, (x, y + 0.05 * h, x + w, y + 1.1 * h))
        })
        .collect();
    let moments = |of: &mut dyn Iterator<Item = u64>| of.collect::<HashSet<_>>().len();
    let all = moments(&mut near.iter().map(|f| f.0));
    let covers = |x: f64, y: f64| {
        let own = (x, y, x + size.0, y + size.1);
        if taken.iter().any(|t| shared(own, *t) > 0.0) {
            return f64::INFINITY;
        }
        let over: Vec<(u64, f64)> = near
            .iter()
            .map(|f| (f.0, shared(own, f.1)))
            .filter(|s| s.1 > 0.0)
            .collect();
        // a face that passes by for a moment is none, however many others are there
        if 10 * moments(&mut over.iter().map(|s| s.0)) > all {
            over.iter().map(|s| s.1).sum()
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
    best.0.is_finite().then_some((best.2, best.3))
}

/// What letters look like, and how large they are wanted.
struct How<'a> {
    style: &'a dyn Fn(f32) -> Style,
    size: f32,
    plates: bool,
}

/// `text` in columns no longer than `room.1` and together no wider than `room.0`, both in pixels; the size it has then.
fn laid(
    text: &str,
    how: &How,
    size: f32,
    room: (f64, f64),
    letters: &mut Letters,
) -> (drawn::Block, f32) {
    let text = text.replace("\\n", "\n");
    let language = language_of(&text);
    let (wide, long) = (room.0 as f32, room.1 as f32);
    let mut size = size;
    loop {
        let style = (how.style)(size);
        let longest = if how.plates { long - size * 0.7 } else { long };
        let lines = wrapped(&text, language, longest, &style, &mut Down(letters));
        let block = drawn::columns(&lines, &style, how.plates, letters);
        let (over, down) = (block.width / wide, block.height / long);
        if over.max(down) <= 1.0 || size < 6.0 {
            return (block, size);
        }
        // smaller letters need fewer columns too, so the width goes with the square of their size
        size *= (1.0 / over.sqrt().max(down)).clamp(0.5, 0.98);
    }
}

/// `text` where it covers least, smaller where there is no free place for it as large as it is wanted. The block and
/// its upper left corner, in parts of the frame.
fn put(
    text: &str,
    how: &How,
    edges: &Safe,
    work: &Work,
    span: (u64, u64),
    taken: &[Area],
) -> (drawn::Block, (f64, f64)) {
    let frame = (work.frame.width as f64, work.frame.height as f64);
    let within = (edges.left, edges.top, 1.0 - edges.right, 1.0 - edges.bottom);
    // columns end above the captions, or begin below them: the larger part of what is free
    let mut across: Vec<(f64, f64)> = taken
        .iter()
        .filter(|a| a.0 <= 0.0 && a.2 >= 1.0)
        .map(|a| (a.1, a.3))
        .collect();
    across.sort_by(|a, b| a.0.total_cmp(&b.0));
    across.push((within.3, within.3));
    let (mut from, mut room) = (within.1, (within.1, within.1));
    for (top, bottom) in across {
        let to = top.min(within.3);
        if to - from > room.1 - room.0 {
            room = (from, to);
        }
        from = from.max(bottom);
    }
    let within = match room.1 - room.0 > 0.1 {
        true => (within.0, room.0, within.2, room.1),
        false => within,
    };
    let pixels = (
        (within.2 - within.0) * frame.0,
        (within.3 - within.1) * frame.1,
    );
    let mut letters = Letters::new(language_of(text), &[]);
    let mut wanted = how.size;
    loop {
        let (block, drawn) = laid(text, how, wanted, pixels, &mut letters);
        let part = (block.width as f64 / frame.0, block.height as f64 / frame.1);
        if let Some(at) = free(part, within, &work.faces, span, taken) {
            return (block, at);
        }
        if drawn < how.size * 0.4 {
            return (block, (within.2 - part.0, within.1));
        }
        wanted = drawn * 0.92;
    }
}

/// Where the logo goes, at most.
fn logo(w: &Wish, work: &Work) -> Area {
    let (wide, tall, edge) = logo_box(w, work);
    let (fw, fh) = (work.frame.width as f64, work.frame.height as f64);
    let (wide, tall) = (wide / fw, tall / fh);
    let left = match w.logo_at.as_str() {
        "center" => (1.0 - wide) / 2.0,
        at if at.ends_with("left") => edge / fw,
        _ => 1.0 - wide - edge / fw,
    };
    let top = match w.logo_at.as_str() {
        "center" => (1.0 - tall) / 2.0,
        at if at.starts_with("bottom") => 1.0 - tall - edge / fh,
        _ => edge / fh,
    };
    (left, top, left + wide, top + tall)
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
    let mut taken: Vec<(Area, (u64, u64))> = filled
        .iter()
        .map(|x| ((0.0, x.high.0, 1.0, x.high.1), x.span))
        .collect();
    if w.logo.is_some() {
        taken.push((logo(w, work), (0, f.frames)));
    }
    let own = |taken: &[(Area, (u64, u64))], span: (u64, u64)| -> Vec<Area> {
        let meets = |t: &&(Area, (u64, u64))| t.1.0 < span.1 && span.0 < t.1.1;
        taken.iter().filter(meets).map(|t| t.0).collect()
    };
    let area = |b: &drawn::Block, (x, y): (f64, f64)| {
        (x, y, x + b.width as f64 / fw, y + b.height as f64 / fh)
    };
    let short = f.width.min(f.height) as f32;
    if let Some(t) = w.title.as_deref().filter(|t| !t.trim().is_empty())
        && !work.sound_only()
    {
        let span = (0, f.at(3.0).min(f.frames));
        let how = How {
            style: &plain_title,
            size: short * 0.074,
            plates: true,
        };
        let (block, at) = put(t.trim(), &how, edges, work, span, &own(&taken, span));
        missing(&block.missing);
        taken.push((area(&block, at), span));
        let (at, file) = ((at.0 * fw, at.1 * fh), format!("{dir}/title.mov"));
        out.push(laid_over(&block, span, at, &file, f, g));
        g.did
            .push("a title over the first seconds, from top to bottom".into());
    }
    let style = |size: f32| inked(Style::caption(size), w.letters_ink);
    let how = How {
        style: &style,
        size: match w.letters_size {
            Some(LetterSize::Pixels(p)) => p as f32,
            Some(LetterSize::Part(p)) => (p * fh) as f32,
            None => short * 0.075,
        },
        plates: false,
    };
    for (n, l) in w.letters.iter().enumerate() {
        let until = l.to.map_or(f.frames, |t| f.at(t).min(f.frames));
        let span = (f.at(l.from), until);
        if span.1 <= span.0 {
            continue;
        }
        let (block, at) = match w.letters_at {
            None => put(&l.text, &how, edges, work, span, &own(&taken, span)),
            Some(at) => {
                let room = at.room((fw, fh), edges, 1.4 * how.size as f64);
                let mut letters = Letters::new(language_of(&l.text), &[]);
                let (block, _) = laid(&l.text, &how, how.size, room, &mut letters);
                let own = (block.width as f64, block.height as f64);
                let (x, y) = at.corner(own, (fw, fh), edges);
                (block, (x / fw, y / fh))
            }
        };
        missing(&block.missing);
        taken.push((area(&block, at), span));
        let (at, file) = ((at.0 * fw, at.1 * fh), format!("{dir}/letters{n}.mov"));
        out.push(laid_over(&block, span, at, &file, f, g));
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
        let face = |x: f32| Face {
            score: 1.0,
            x,
            y: 0.1,
            w: 0.3,
            h: 0.3,
            marks: [(0.0, 0.0); 5],
        };
        let at = |x: f32| free((0.2, 0.6), ALL, &[(5, face(x))], (0, 10), &[]).unwrap();
        assert!(at(0.1).0 > 0.79 && at(0.6).0 < 0.01);
        // one of many who is there all the time; and one who is there for a moment
        let many = |last: u64| -> Vec<(u64, Face)> {
            let others = (0..40).flat_map(|n| (0..12).map(move |_| (n, 0.35)));
            let one = (0..last).map(|n| (n, 0.65));
            others.chain(one).map(|(n, x)| (n, face(x))).collect()
        };
        let beside = |last| free((0.2, 0.6), ALL, &many(last), (0, 40), &[]).unwrap();
        assert!(beside(40).0 < 0.01 && beside(2).0 > 0.79);
        // one that stands there already
        let next = free((0.2, 0.6), ALL, &[], (0, 10), &[(0.8, 0.0, 1.0, 0.6)]).unwrap();
        assert!(next.0 < 0.01 && next.1 < 0.01, "{next:?}");
        assert_eq!(
            free((0.2, 0.6), ALL, &[], (0, 10), &[(0.1, 0.5, 0.9, 0.6)]),
            None
        );
    }
}
