//! From what is so and what is wanted to what will be done, down to the frame. Nothing is read or
//! written here, so a plan costs a moment: the review page asks for one after every press.

use crate::breaks;
use crate::camera::{self, Path, Shot};
use crate::captions::{self, Frame};
use crate::edit::{Edit, Old};
use crate::facts::{Clip, Face, Heard, Look, On, Seen, Word};
use crate::pace::{self, Pace, Part};
use crate::pages::Page;
use crate::places::Safe;
use crate::style::Measure;

pub struct Plan {
    pub frame: Frame,
    /// First and last-plus-one frame of each kept piece of the source.
    pub pieces: Vec<(u64, u64)>,
    /// The same in seconds.
    pub kept: Vec<(f64, f64)>,
    /// Gaps eligible for individual restoration, including restored ones.
    pub pause_gaps: Vec<(f64, f64)>,
    /// Restored portions on the finished clock, for independent pause measurement.
    pub restored: Vec<(f64, f64)>,
    pub window: Window,
    /// The faces as they stand in the finished frame, by its frame number.
    pub faces: Vec<(u64, Face)>,
    pub pages: Vec<Page>,
    /// How each written word is on them, before those that are up together were put together.
    pub on: Vec<On>,
    pub look: captions::Look,
    /// Heights of the captions' and the title's middle, in parts of the frame.
    pub captions_at: f64,
    pub title: Option<captions::Title>,
    pub old: OldText,
}

/// What became of subtitles the picture had already.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OldText {
    /// It has none.
    None,
    /// They are outside the frame.
    LeftOut,
    /// They are still there, and nothing is written over them.
    Stays,
    /// They are still there, so the new ones that were wanted are not written.
    Instead,
    /// Old and new ones are there, as was asked for.
    Both,
}

/// All of the picture's height.
pub const WHOLE: (f64, f64) = (0.0, 1.0);
/// More of the picture than the letters themselves: their edge, their shadow, the box behind them.
const AROUND: f64 = 0.028;
/// What has to be left of the picture's height without them.
const LEAST: f64 = 0.7;

/// What of the picture's height is free of subtitles from `top` to `bottom`: above them, or below.
fn without((top, bottom): (f64, f64)) -> Option<(f64, f64)> {
    let (above, below) = ((0.0, top - AROUND), (bottom + AROUND, 1.0));
    let one = if above.1 >= 1.0 - below.0 {
        above
    } else {
        below
    };
    (one.1 - one.0 >= LEAST).then_some(one)
}

/// The part of the source's picture that is shown.
#[derive(Clone, Debug)]
pub struct Window {
    /// From where to where of the picture's height anything is used at all.
    pub view: (f64, f64),
    /// It moves from side to side; else up and down.
    pub across: bool,
    /// How much of the picture's width (or height) it covers.
    pub part: f64,
    pub path: Path,
}

impl Plan {
    pub fn seconds(&self) -> f64 {
        self.frame.seconds(self.frame.frames)
    }
}

/// The stretches of the source an edit keeps, before they are put on whole frames. None at all when
/// everything was taken out.
pub fn kept(src: &Clip, h: &Heard, e: &Edit) -> Vec<(f64, f64)> {
    if !e.exact.is_empty() {
        return settled(h, e);
    }
    if e.restore_pauses.is_empty() || e.pauses {
        return timed(src, h, e, e.pauses);
    }
    with_pauses(src, h, e).0
}

type Spans = Vec<(f64, f64)>;

/// What an edit says is to stay as it was, without what is taken out of it now.
fn settled(h: &Heard, e: &Edit) -> Spans {
    let chosen = chosen(h, e);
    let staying: Vec<&Word> = h
        .words
        .iter()
        .zip(&chosen)
        .filter_map(|(w, c)| c.then_some(w))
        .collect();
    let mut exact = e.exact.clone();
    exact.sort_by(|a, b| a.0.total_cmp(&b.0));
    in_time(exact, &staying, e)
}

/// Share the exact millisecond endpoints used for the browser controls.
fn gap_times(src: &Clip, (a, b): (f64, f64)) -> (f64, f64) {
    let t = |v| (src.time(src.frame(v)) * 1000.).round() / 1000.;
    (t(a), t(b))
}

fn restored(e: &Edit, (a, b): (f64, f64)) -> bool {
    let middle = (a + b) * 0.5;
    e.restore_pauses
        .iter()
        .any(|&(x, y)| x <= middle && middle < y)
}

/// Only restore intervals that survive the identical edit with global pause
/// shortening disabled. This excludes manual cuts, fillers and unselected speech.
fn with_pauses(src: &Clip, h: &Heard, e: &Edit) -> (Spans, Spans) {
    if !e.exact.is_empty() {
        return (settled(h, e), e.restore_pauses.clone());
    }
    let mut kept = timed(src, h, e, e.pauses);
    if e.pauses || h.speech.is_empty() {
        return (kept, vec![]);
    }
    let mut gaps = vec![];
    let mut at = 0;
    for (mut start, end) in timed(src, h, e, true) {
        while at < kept.len() && kept[at].1 <= start {
            at += 1;
        }
        for &(a, b) in &kept[at..] {
            if a >= end {
                break;
            }
            if a > start {
                gaps.push((start, a));
            }
            start = start.max(b);
            if start >= end {
                break;
            }
        }
        if start < end {
            gaps.push((start, end));
        }
    }
    gaps.retain(|&(a, b)| src.frame(b) > src.frame(a));
    if !e.restore_pauses.is_empty() {
        kept.extend(
            gaps.iter()
                .copied()
                .filter(|&gap| restored(e, gap_times(src, gap))),
        );
        kept.sort_by(|x, y| x.0.total_cmp(&y.0));
        kept = merge_kept(kept);
    }
    (kept, gaps)
}

fn timed(src: &Clip, h: &Heard, e: &Edit, pauses: bool) -> Spans {
    let plain = Pace::default();
    let pace = if pauses {
        Pace {
            longest: f64::INFINITY,
            ..plain
        }
    } else {
        plain
    };
    let mut chosen = chosen(h, e);
    if !h.words.is_empty() && !chosen.contains(&true) {
        if e.keep.is_some() {
            return vec![];
        }
        // no caption lies in the stretch that is asked for: what is said there stays all the same
        chosen.fill(true);
    }
    let held = |u: &&(f64, f64)| e.protect.iter().any(|p| pace::meets(p, u));
    let ums: Spans = match e.ums {
        true => vec![],
        false => h.ums.iter().filter(|u| !held(u)).copied().collect(),
    };
    let ums = &ums[..];
    let speech = pace::without(&h.speech, ums);
    let said = if h.speech.is_empty() {
        // no voice says where a sentence begins and ends: its written times do. What `cut` and `only` name is
        // taken out below, at the seconds they name.
        let by_number = Edit {
            only: vec![],
            cut: vec![],
            ..e.clone()
        };
        let spans: Spans = match e.keep.is_some() && !h.words.is_empty() {
            true => {
                let mut found = parts(&self::chosen(h, &by_number), &h.words, src.seconds);
                // the words of captions that overlap are not in the order of their times
                found.sort_by(|a, b| a.start.total_cmp(&b.start));
                found.iter().fold(vec![], |mut all: Spans, p| {
                    match all.last_mut() {
                        Some(o) if p.start <= o.1 => o.1 = o.1.max(p.end),
                        _ => all.push((p.start, p.end)),
                    }
                    all
                })
            }
            false => vec![(0.0, src.seconds)],
        };
        pace::without(&spans, ums)
    } else if !chosen.contains(&false) {
        if speech.is_empty() || pauses {
            pace::without(&[(0.0, src.seconds)], ums)
        } else {
            pace::keep(&speech, ums, &h.words, src.seconds, &pace)
        }
    } else {
        pace::keep_parts(
            &speech,
            ums,
            &h.words,
            src.seconds,
            &pace,
            &parts(&chosen, &h.words, src.seconds),
        )
    };
    let unwanted = h.words.iter().zip(&chosen).filter(|(_, c)| !**c);
    let unwanted = unwanted.map(|(w, _)| (w.start, w.end));
    let gone: Spans = ums.iter().copied().chain(unwanted).collect();
    let protect = e.protect.iter().map(|p| (p.0, p.1.min(src.seconds)));
    let protect: Spans = protect.filter(|p| p.0 < p.1).collect();
    let said = pace::guarded(said, &protect, &gone);
    // a word that `cut` takes out does not hold back the edges of that cut
    let staying: Vec<&Word> = h
        .words
        .iter()
        .zip(&chosen)
        .filter(|(w, c)| **c && !middle_in(&e.cut, w))
        .map(|(w, _)| w)
        .collect();
    in_time(said, &staying, e)
}

/// What the edit says about time, where no word tells it already. An edge never cuts into a word that
/// stays.
fn in_time(said: Vec<(f64, f64)>, staying: &[&Word], e: &Edit) -> Vec<(f64, f64)> {
    /// The breath a word has before and after it.
    const BEFORE: f64 = 0.15;
    const AFTER: f64 = 0.25;
    let mut out = said;
    if !e.only.is_empty() {
        let mut only: Vec<(f64, f64)> = e
            .only
            .iter()
            .map(|(a, b)| {
                let first = staying.iter().find(|w| w.end > *a);
                let last = staying.iter().rfind(|w| w.start < *b);
                (
                    first
                        .filter(|w| w.start < a + BEFORE)
                        .map_or(*a, |w| w.start - BEFORE),
                    last.filter(|w| w.end > b - AFTER)
                        .map_or(*b, |w| w.end + AFTER),
                )
            })
            .collect();
        only.sort_by(|x, y| x.0.total_cmp(&y.0));
        out = only
            .iter()
            .flat_map(|o| {
                out.iter()
                    .map(|k| (k.0.max(o.0), k.1.min(o.1)))
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    for (a, b) in &e.cut {
        let within = |t: f64| staying.iter().find(|w| w.start < t && t < w.end);
        let (a, b) = (
            within(*a).map_or(*a, |w| w.end),
            within(*b).map_or(*b, |w| w.start),
        );
        out = out
            .into_iter()
            .flat_map(|k| [(k.0, k.1.min(a)), (k.0.max(b), k.1)])
            // now and not at the end: with what is empty kept, every cut makes twice as many of them
            .filter(|k| k.1 - k.0 > 0.01)
            .collect();
    }
    // where two stretches of `only` lie over each other a moment is still shown once
    merge_kept(out)
}

fn merge_kept(out: Spans) -> Spans {
    let mut once: Vec<(f64, f64)> = vec![];
    for k in out.into_iter().filter(|k| k.1 - k.0 > 0.01) {
        match once.last_mut() {
            Some(l) if k.0 <= l.1 => l.1 = l.1.max(k.1),
            _ => once.push(k),
        }
    }
    once
}

fn middle_in(all: &[(f64, f64)], w: &Word) -> bool {
    let middle = (w.start + w.end) / 2.0;
    all.iter().any(|r| r.0 <= middle && middle < r.1)
}

/// Which words stay.
pub fn chosen(h: &Heard, e: &Edit) -> Vec<bool> {
    let mut stays = vec![e.keep.is_none(); h.words.len()];
    for n in e.keep.iter().flatten() {
        if let Some(s) = h.sentences.get(n - 1) {
            stays[s.from..s.to].fill(true);
        }
    }
    for (stay, w) in stays.iter_mut().zip(&h.words) {
        *stay &= (e.only.is_empty() || middle_in(&e.only, w)) && !middle_in(&e.cut, w);
    }
    stays
}

/// The word an edit's correction is for: the one said at that moment, or right beside it.
pub fn at(words: &[Word], t: f64) -> Option<usize> {
    let far = |w: &Word| (w.start - t).max(t - w.end).max(0.0);
    // of two that are said at the same time, the one it was the middle of
    let middle = |w: &Word| ((w.start + w.end) / 2.0 - t).abs();
    let near = (0..words.len()).min_by(|a, b| {
        let (a, b) = (&words[*a], &words[*b]);
        far(a)
            .total_cmp(&far(b))
            .then(middle(a).total_cmp(&middle(b)))
    })?;
    (far(&words[near]) < 0.3).then_some(near)
}

/// Every run of words that stay as a part of the sound.
fn parts(stays: &[bool], words: &[Word], seconds: f64) -> Vec<Part> {
    let mut out = vec![];
    let mut i = 0;
    while i < words.len() {
        if !stays[i] {
            i += 1;
            continue;
        }
        let from = i;
        while i < words.len() && stays[i] {
            i += 1;
        }
        let run = &words[from..i];
        let first = run.iter().map(|w| w.start).fold(f64::MAX, f64::min);
        let last = run.iter().map(|w| w.end).fold(0.0, f64::max);
        let before = if from > 0 { words[from - 1].end } else { 0.0 };
        let after = words.get(i).map_or(seconds, |w| w.start);
        // a word's own edges are known to a few hundredths: the middle of the gap is safe. Captions may
        // overlap: a word that stays is whole all the same
        out.push(Part {
            start: if from > 0 {
                ((before + first) / 2.0).clamp(first - 0.1, first)
            } else {
                0.0
            },
            end: if i < words.len() {
                ((last + after) / 2.0).clamp(last, last + 0.25)
            } else {
                seconds
            },
            before,
            after,
        });
    }
    out
}

/// To whole frames; two that touch become one. They stay in the order they are given in: what comes later in
/// the source may come first here.
pub fn whole(src: &Clip, kept: &[(f64, f64)]) -> Vec<(u64, u64)> {
    let last = src.frame(src.seconds).max(1);
    let mut out: Vec<(u64, u64)> = vec![];
    for (from, to) in kept {
        let (x, y) = (src.frame(*from), src.frame(*to).min(last));
        match out.last_mut() {
            Some(p) if p.0 <= x && x <= p.1 => p.1 = p.1.max(y),
            _ if y > x => out.push((x, y)),
            _ => {}
        }
    }
    out
}

/// Each face with its place and size along the way the window moves.
fn along(f: &Face, across: bool) -> Face {
    if across {
        return f.clone();
    }
    Face {
        x: f.y,
        y: f.x,
        w: f.h,
        h: f.w,
        ..f.clone()
    }
}

fn shots(src: &Clip, pieces: &[(u64, u64)], seen: &Seen, e: &Edit, across: bool) -> Vec<Shot> {
    let mut out = vec![];
    let mut before = 0;
    let cuts: Vec<u64> = seen.cuts.iter().map(|t| src.frame(*t)).collect();
    let hands: Vec<(u64, u64, f64)> = e
        .look_at
        .iter()
        .map(|l| (src.frame(l.0), src.frame(l.1), l.2))
        .collect();
    for (from, to) in pieces {
        let mut edges = vec![*from, *to];
        let inner = cuts
            .iter()
            .copied()
            .chain(hands.iter().flat_map(|h| [h.0, h.1]));
        edges.extend(inner.filter(|n| from < n && n < to));
        edges.sort_unstable();
        edges.dedup();
        for w in edges.windows(2) {
            let (a, b) = (w[0], w[1]);
            let faces = |l: &Look| l.faces.iter().map(|f| along(f, across)).collect::<Vec<_>>();
            let mut looks: Vec<(u64, Vec<Face>)> = seen
                .looks
                .iter()
                .map(|l| (src.frame(l.t), l))
                .filter(|(n, _)| a <= *n && *n < b)
                .map(|(n, l)| (before + n - from, faces(l)))
                .collect();
            let shot = |n: u64| cuts.partition_point(|c| *c <= n);
            let borrowed = looks.is_empty();
            if borrowed {
                // A trim may leave a tiny piece. Never borrow from across a cut.
                let middle = (a + b) / 2;
                let near = seen
                    .looks
                    .iter()
                    .filter(|l| shot(src.frame(l.t)) == shot(a))
                    .min_by_key(|l| src.frame(l.t).abs_diff(middle));
                looks.extend(near.map(|l| (before + middle - from, faces(l))));
            }
            // a choice holds for the shot of the source it was made in
            let who = e
                .follow
                .iter()
                .rfind(|f| shot(src.frame(f.0)) == shot(a))
                .map(|f| f.1);
            let held = hands.iter().rfind(|h| h.0 <= a && b <= h.1).map(|h| h.2);
            out.push(Shot {
                from: before + a - from,
                to: before + b - from,
                borrowed: borrowed && !looks.is_empty(),
                seen: looks,
                held,
                who,
            });
        }
        before += to - from;
    }
    out
}

/// The first of `places` where a band `tall` high meets no face and nothing `taken`; where all of them
/// do, the height between the first and last of `within` that covers least, as near to the first
/// place as it can be. Everything is in parts of the frame, `span` in its frames.
pub fn free(
    places: &[f64],
    within: (f64, f64),
    tall: f64,
    faces: &[(u64, Face)],
    span: (u64, u64),
    taken: &[(f64, f64)],
) -> f64 {
    let near: Vec<&Face> = faces
        .iter()
        .filter(|(n, _)| span.0 <= *n && *n < span.1)
        .map(|(_, f)| f)
        .collect();
    // how much of a face it lies on. A face is found down to its lip or its chin: a beard is below
    // that; hair or a forehead just touched is no harm
    let covers = |y: f64| {
        let (a, b) = (y - tall / 2.0, y + tall / 2.0);
        let over: Vec<f64> = near
            .iter()
            .map(|f| {
                let (top, high) = (f.y as f64, f.h as f64);
                b.min(top + 1.1 * high) - a.max(top + 0.05 * high)
            })
            .filter(|o| *o > 0.0)
            .collect();
        if taken.iter().any(|(p, q)| b > *p && a < *q) {
            f64::INFINITY
        } else if 10 * over.len() > near.len() {
            over.iter().sum()
        } else {
            0.0
        }
    };
    if let Some(y) = places.iter().find(|y| covers(**y) == 0.0) {
        return *y;
    }
    let steps = ((within.1 - within.0) / 0.01).max(0.0) as usize;
    let mut best = (places[0], covers(places[0]));
    let all = (0..=steps).map(|i| within.0 + i as f64 * 0.01);
    for y in all {
        let c = covers(y);
        let nearer = (y - places[0]).abs() < (best.0 - places[0]).abs();
        if c < best.1 || (c == best.1 && nearer) {
            best = (y, c);
        }
    }
    best.0
}

/// What of the picture's width the letters may take.
pub fn room(safe: &Safe) -> f64 {
    1.0 - 2.0 * safe.left.max(safe.right)
}

/// The largest window of a frame's shape inside the picture and how it moves to keep the faces in it,
/// with those faces as they stand in the finished frame.
pub fn framed(
    src: &Clip,
    pieces: &[(u64, u64)],
    seen: &Seen,
    e: &Edit,
    (w, h): (u32, u32),
) -> (Window, Vec<(u64, Face)>) {
    let fps = src.rate.0 as f64 / src.rate.1 as f64;
    let leave = match e.old_captions {
        Old::Auto => e.captions,
        o => o == Old::Cut,
    };
    let old = seen.subtitles().filter(|_| leave);
    let view = old.and_then(without).unwrap_or(WHOLE);
    let within = seen.within(view);
    let seen = if view == WHOLE { seen } else { &within };
    let high = src.shown.1 as f64 * (view.1 - view.0);
    let shape = (w as f64 / h as f64) / (src.shown.0 as f64 / high);
    let (across, part) = if shape <= 1.0 {
        (true, shape)
    } else {
        (false, 1.0 / shape)
    };
    let shots = shots(src, pieces, seen, e, across);
    let path = camera::plan(&shots, part, fps);
    let faces: Vec<(u64, Face)> = shots
        .iter()
        .flat_map(|s| s.seen.iter())
        .flat_map(|(n, faces)| {
            let edge = camera::at(&path.moves, *n) as f32;
            faces.iter().map(move |f| {
                let mut f = f.clone();
                (f.x, f.w) = ((f.x - edge) / part as f32, f.w / part as f32);
                (*n, along(&f, across))
            })
        })
        .filter(|(_, f)| f.x < 1.0 && f.x + f.w > 0.0 && f.y < 1.0 && f.y + f.h > 0.0)
        .collect();
    (
        Window {
            view,
            across,
            part,
            path,
        },
        faces,
    )
}

/// The words the captions are made of, as they should be written, at their times in the source.
/// With the place of each among all words. One that was corrected away is among them, without a text.
pub fn written(
    h: &Heard,
    e: &Edit,
    kept: &[(f64, f64)],
    pause_gaps: &[(f64, f64)],
) -> Vec<(usize, Word)> {
    let stays = chosen(h, e);
    let right: Vec<(usize, &String)> = e
        .fix
        .iter()
        .filter_map(|(t, text)| Some((at(&h.words, *t)?, text)))
        .collect();
    let in_one = |all: &[(f64, f64)], x: &Word| {
        all.iter()
            .any(|k| x.start < k.1 && k.0 < x.end.max(x.start + 0.01))
    };
    h.words
        .iter()
        .enumerate()
        .filter(|(i, x)| {
            // a cue has one time for all of its words: one that is guessed to lie in a pause is said beside it
            stays[*i] && (in_one(kept, x) || !h.cue_starts.is_empty() && in_one(pause_gaps, x))
        })
        .map(|(i, x)| {
            let fixed = right.iter().rfind(|f| f.0 == i).map(|f| f.1.clone());
            let text = fixed.unwrap_or_else(|| x.text.clone());
            (i, Word { text, ..x.clone() })
        })
        .collect()
}

/// The words that are written. One that is written for several ("$99" for "ninety nine dollars") is said as long as all
/// of them.
fn shown(words: Vec<(usize, Word)>) -> Vec<(usize, Word)> {
    /// What comes later than that after a word is not written with it.
    const SOON: f64 = 0.6;
    let mut out: Vec<(usize, Word)> = vec![];
    for (i, w) in words {
        if !w.text.trim().is_empty() {
            out.push((i, w));
        } else if let Some((_, last)) = out.last_mut()
            && w.start - last.end < SOON
        {
            last.end = last.end.max(w.end);
        }
    }
    out
}

/// The plan, or why there is none.
pub fn plan(
    src: &Clip,
    h: &Heard,
    seen: &Seen,
    e: &Edit,
    letters: &mut impl Measure,
) -> Result<Plan, String> {
    let (ranges, gaps) = with_pauses(src, h, e);
    // Display and save the same frame boundaries as the delivered cuts.
    let pause_gaps: Spans = gaps.into_iter().map(|gap| gap_times(src, gap)).collect();
    let pieces = whole(src, &ranges);
    if pieces.is_empty() {
        return Err("nothing is left of the video".into());
    }
    let kept: Vec<(f64, f64)> = pieces
        .iter()
        .map(|p| (src.time(p.0), src.time(p.1)))
        .collect();
    let frames: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
    let (w, hh) = e.size();
    let frame = Frame {
        width: w,
        height: hh,
        rate: src.rate,
        frames,
    };
    let (window, faces) = framed(src, &pieces, seen, e, (w, hh));

    // the words on the finished clip's clock, as they should be written
    let (places, words): (Vec<usize>, Vec<Word>) = shown(written(h, e, &kept, &pause_gaps))
        .into_iter()
        .map(|(i, w)| {
            let word = Word {
                start: pace::moved_near(w.start, &kept),
                end: pace::moved_near(w.end, &kept),
                ..w
            };
            (i, word)
        })
        .unzip();
    let safe = e.safe();
    let unspaced = breaks::unspaced(&h.language);
    let size = captions::size_for(&frame, unspaced);
    let mut look = captions::Look::named(&e.style, size);
    if let Some(a) = e.accent() {
        look.accent = a;
    }
    let old = match (seen.subtitles(), e.old_captions) {
        (None, _) => OldText::None,
        (Some(_), _) if window.view != WHOLE => OldText::LeftOut,
        (Some(_), Old::Keep) if e.captions => OldText::Both,
        (Some(_), _) if e.captions => OldText::Instead,
        _ => OldText::Stays,
    };
    let held: Vec<On> = places
        .iter()
        .filter_map(|i| h.on.get(*i).copied())
        .collect();
    let fresh: Vec<bool> = places
        .iter()
        .zip(&words)
        .map(|(i, w)| h.words[*i].text != w.text)
        .collect();
    let (mut pages, on) = if e.captions && !words.is_empty() && old != OldText::Instead {
        let room = room(&safe);
        captions::pages(
            &words,
            &h.language,
            &frame,
            &look,
            room,
            (&held, &fresh),
            letters,
        )
    } else {
        (vec![], vec![])
    };
    // A caption normally lingers after the word. The last frame is the
    // latest it can remain visible, including on a cut through the final cue.
    let duration = frame.seconds(frame.frames);
    pages.retain_mut(|page| {
        page.end = page.end.min(duration);
        // what was said behind the end comes to stand on it, give or take a rounding
        page.end - page.start >= 0.001
    });
    let upright = hh > w;
    let tall = 2.6 * size as f64 / hh as f64;
    let low = 1.0 - safe.bottom - tall / 2.0 - 0.005;
    let captions_at = e.captions_at.unwrap_or_else(|| {
        let places = if upright && safe.bottom > 0.1 {
            [0.68, low, 0.62]
        } else {
            [low, low - 0.03, low - 0.06]
        };
        let from = if upright { 0.55 } else { low - 0.06 };
        free(&places, (from, low), tall, &faces, (0, frames), &[])
    });
    let title = e
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(|t| {
            let mut title =
                captions::Title::laid_out(t.trim(), &h.language, &frame, room(&safe), letters);
            title.frames = frame.at(3.0).min(frames);
            let captions = [(captions_at - tall / 2.0, captions_at + tall / 2.0)];
            let taken = &captions[..usize::from(!pages.is_empty())];
            let tall = title.height() as f64 / hh as f64;
            let top = safe.top + tall / 2.0 + 0.01;
            title.at = e.title_at.unwrap_or_else(|| {
                let places = if upright {
                    [top, 0.46, 0.54, 0.24]
                } else {
                    [top, low, 0.5, 0.3]
                };
                let span = (0, title.frames);
                free(&places, (top, low), tall, &faces, span, taken)
            });
            title
        });
    let restored = pause_gaps
        .iter()
        .copied()
        .filter(|&gap| restored(e, gap))
        .chain(e.protect.iter().copied())
        .flat_map(|(a, b)| pace::went(a, b, &kept))
        .collect();
    Ok(Plan {
        frame,
        pieces,
        kept,
        pause_gaps,
        restored,
        window,
        faces,
        pages,
        on,
        look,
        captions_at,
        title,
        old,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letters half as wide as they are high.
    struct Even;
    impl Measure for Even {
        fn width(&mut self, text: &str, style: &crate::style::Style) -> f32 {
            text.chars().count() as f32 * style.size * 0.5
        }
    }

    /// A word every half second, 0.4 s long, over `seconds`.
    fn talk(seconds: f64) -> (Clip, Heard) {
        let words: Vec<Word> = (0..(seconds * 2.0) as usize)
            .map(|i| Word {
                text: format!("w{i}"),
                start: i as f64 * 0.5,
                end: i as f64 * 0.5 + 0.4,
                sure: 1.0,
            })
            .collect();
        let clip = Clip {
            shown: (1920, 1080),
            rate: (25, 1),
            seconds,
        };
        let speech = vec![(0.0, seconds)];
        (
            clip,
            Heard::new(words, speech, "en".into(), String::new(), true),
        )
    }

    fn near(a: &[(f64, f64)], b: &[(f64, f64)]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(x, y)| (x.0 - y.0).abs() < 0.3 && (x.1 - y.1).abs() < 0.3)
    }

    #[test]
    fn restored_gaps_respect_manual_exclusions_and_fillers() {
        let (c, mut h) = talk(10.0);
        h.words.clear();
        h.speech = vec![(0., 2.), (4., 6.), (8., 10.)];
        let mut e = Edit::default();
        let (short, gaps) = with_pauses(&c, &h, &e);
        assert_eq!(gaps.len(), 2);
        e.restore_pauses = vec![gaps[0]];
        assert_eq!(kept(&c, &h, &e), [(0., short[1].1), short[2]]);
        e.pauses = true;
        assert_eq!(kept(&c, &h, &e), [(0., 10.)]);
        e.pauses = false;
        e.cut = vec![(2.5, 3.)];
        e.only = vec![(1., 9.)];
        h.ums = vec![(3.2, 3.6)];
        let k = kept(&c, &h, &e);
        for t in [0.5, 2.75, 3.4, 7., 9.5] {
            assert!(pace::moved(t, &k).is_none(), "{t}: {k:?}");
        }
        for t in [1.1, 2.3, 3.1, 3.8, 8.5] {
            assert!(pace::moved(t, &k).is_some(), "{t}: {k:?}");
        }
    }

    #[test]
    fn a_protected_stretch_stays_silent_or_not() {
        let (c, mut h) = talk(20.0);
        h.words.clear();
        h.speech = vec![(0., 2.), (6., 8.), (9., 10.), (18., 20.)];
        h.ums = vec![(6.5, 6.9), (9.2, 9.6)];
        let mut e = Edit {
            protect: vec![(3., 7.), (12., 15.)],
            ..Edit::default()
        };
        let stays = |e: &Edit, t: f64| pace::moved(t, &kept(&c, &h, e)).is_some();
        for (t, want) in [
            (3.5, true),
            (6.7, true), // an "um" in it stays too
            (9.4, false),
            (11., false),
            (12.1, true),
            (14.9, true),
            (16.5, false),
        ] {
            assert_eq!(stays(&e, t), want, "{t}: {:?}", kept(&c, &h, &e));
        }
        // the finished clip is not blamed for a rest that was asked for
        let p = plan(&c, &h, &Seen::default(), &e, &mut Even).unwrap();
        let long: f64 = p.restored.iter().map(|r| r.1 - r.0).sum();
        assert!((long - 7.).abs() < 0.1, "{:?}", p.restored);
        // what is named to go goes, and nothing comes back from outside of what is used
        e.cut = vec![(13., 14.)];
        e.only = vec![(0., 14.5)];
        assert!(stays(&e, 12.5) && stays(&e, 14.2));
        assert!(!stays(&e, 13.5) && !stays(&e, 14.8));
    }

    #[test]
    fn a_changed_gap_matches_the_displayed_frame_midpoint() {
        let (mut c, mut h) = talk(10.);
        c.rate = (25, 1);
        h.words.clear();
        h.speech = vec![(0., 1.868), (3.908, 6.), (8., 10.)];
        let e = Edit {
            restore_pauses: vec![(2., 2.92)],
            ..Edit::default()
        };
        let (k, g) = with_pauses(&c, &h, &e);
        assert_eq!(gap_times(&c, g[0]), (2., 3.84));
        assert_eq!(k.len(), 3);
    }

    #[test]
    fn sentences_are_taken_out_where_no_voice_was_found() {
        let (c, mut h) = talk(10.0);
        for i in [4, 9] {
            h.words[i].text = "end.".into();
        }
        h = Heard::new(h.words, vec![], "en".into(), String::new(), true);
        let of = |keep: Option<Vec<usize>>, cut: &[(f64, f64)]| {
            let cut = cut.to_vec();
            kept(
                &c,
                &h,
                &Edit {
                    keep,
                    cut,
                    ..Edit::default()
                },
            )
        };
        assert_eq!(of(None, &[]), [(0.0, 10.0)]);
        assert_eq!(of(None, &[(2.0, 3.0)]), [(0.0, 2.0), (3.0, 10.0)]);
        let first = of(Some(vec![1]), &[]);
        assert!(near(&first, &[(0.0, 2.45)]), "{first:?}");
        let two = of(Some(vec![1, 3]), &[(0.0, 1.0)]);
        assert!(near(&two, &[(1.0, 2.45), (4.95, 10.0)]), "{two:?}");

        // captions that overlap: what stays is not cut short by what goes
        let one = |text: &str, start, end| Word {
            text: text.into(),
            start,
            end,
            sure: 1.0,
        };
        let of = |words: &[(f64, f64)], keep: &[usize]| {
            let words = words.iter().map(|(a, b)| one("Word.", *a, *b)).collect();
            let keep = Some(keep.to_vec());
            kept(
                &c,
                &Heard::new(words, vec![], "en".into(), String::new(), true),
                &Edit {
                    keep,
                    ..Edit::default()
                },
            )
        };
        let two = [(0.0, 2.0), (1.0, 3.0)];
        assert_eq!(of(&two, &[1]), [(0.0, 2.0)]);
        assert_eq!(of(&two, &[2]), [(1.0, 10.0)]);
        // the first of them ends last
        assert_eq!(
            of(&[(0.0, 5.0), (1.0, 2.0), (3.0, 4.0)], &[1, 2]),
            [(0.0, 5.0)]
        );
        // the later sentence is said earlier
        let mixed = [(0.0, 5.0), (5.0, 10.0), (1.0, 2.0), (3.0, 4.0)];
        assert_eq!(of(&mixed, &[2, 4]), [(2.9, 10.0)]);
    }

    #[test]
    fn a_hundred_cuts_leave_a_hundred_stretches() {
        let cut = (0..300).map(|i| (10.0 * i as f64 + 4.0, 10.0 * i as f64 + 6.0));
        let e = Edit {
            cut: cut.collect(),
            ..Edit::default()
        };
        let left = in_time(vec![(0.0, 3000.0)], &[], &e);
        assert_eq!(left.len(), 301);
        assert_eq!((left[1].0.round(), left[1].1.round()), (6.0, 14.0));
    }

    #[test]
    fn time_that_is_named_is_kept_or_taken_out_without_cutting_a_word() {
        let (clip, h) = talk(60.0);
        let edit = |only: &[(f64, f64)], cut: &[(f64, f64)]| Edit {
            only: only.to_vec(),
            cut: cut.to_vec(),
            ..Edit::default()
        };
        for (e, want) in [
            (edit(&[(10.2, 20.3)], &[]), vec![(10.0, 20.4)]),
            (edit(&[], &[(10.0, 20.0)]), vec![(0.0, 10.0), (20.0, 60.0)]),
            (
                edit(&[(5.0, 30.0)], &[(10.0, 20.0)]),
                vec![(5.0, 10.0), (20.0, 30.0)],
            ),
            // the same moment asked for twice is shown once
            (edit(&[(5.0, 9.0), (7.0, 12.0)], &[]), vec![(5.0, 12.0)]),
            (edit(&[], &[(0.0, 60.0)]), vec![]),
        ] {
            let k = kept(&clip, &h, &e);
            assert!(near(&k, &want), "{:?} {:?} gave {k:?}", e.only, e.cut);
            for (w, stays) in h.words.iter().zip(chosen(&h, &e)) {
                let all = k.iter().any(|k| k.0 <= w.start && w.end <= k.1);
                let none = k
                    .iter()
                    .all(|k| w.end <= k.0 + 0.16 || k.1 - 0.26 <= w.start);
                assert!(
                    if stays { all } else { none },
                    "{} is cut in two: {k:?}",
                    w.text
                );
            }
        }
    }

    #[test]
    fn a_video_without_words_is_cut_by_time_alone() {
        let (clip, _) = talk(60.0);
        let h = Heard::new(vec![], vec![], String::new(), String::new(), false);
        let e = Edit {
            only: vec![(12.0, 30.0)],
            cut: vec![(14.0, 15.5)],
            ..Edit::default()
        };
        assert_eq!(kept(&clip, &h, &e), [(12.0, 14.0), (15.5, 30.0)]);
    }

    #[test]
    fn a_correction_finds_its_word_by_the_moment() {
        let (_, h) = talk(5.0);
        assert_eq!(at(&h.words, 1.2), Some(2));
        assert_eq!(at(&h.words, 1.45), Some(2));
        assert_eq!(at(&h.words, 9.0), None);
    }

    #[test]
    fn a_frame_leaves_old_subtitles_out_where_enough_is_left() {
        assert_eq!(
            without((0.92, 0.96)).map(|v| (v.0, (v.1 * 1e3).round())),
            Some((0.0, 892.0))
        );
        assert_eq!(
            without((0.03, 0.08)).map(|v| ((v.0 * 1e3).round(), v.1)),
            Some((108.0, 1.0))
        );
        assert_eq!(without((0.66, 0.74)), None);
        let (clip, h) = talk(12.0);
        let seen = |top: f32, bottom: f32| Seen {
            looks: (0..60)
                .map(|i| Look {
                    t: i as f64 / 5.0,
                    faces: vec![],
                })
                .collect(),
            written: vec![crate::facts::Written {
                top,
                bottom,
                looks: 40,
                pages: 6,
            }],
            ..Seen::default()
        };
        let made = |s: &Seen, e: Edit| plan(&clip, &h, s, &e, &mut Even).unwrap();
        let p = made(&seen(0.92, 0.96), Edit::default());
        assert_eq!(p.old, OldText::LeftOut);
        assert!(p.window.view.1 < 0.9 && !p.pages.is_empty());
        // too much would go: they stay, and nothing is written over them
        let p = made(&seen(0.66, 0.74), Edit::default());
        assert_eq!(
            (p.old, p.window.view, p.pages.len()),
            (OldText::Instead, WHOLE, 0)
        );
        let keep = Edit {
            old_captions: Old::Keep,
            ..Edit::default()
        };
        let p = made(&seen(0.92, 0.96), keep);
        assert_eq!((p.old, p.window.view), (OldText::Both, WHOLE));
        assert!(!p.pages.is_empty());
    }
}
