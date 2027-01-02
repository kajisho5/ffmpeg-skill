//! Taking the pauses out of speech without anybody noticing. A cut lands where nothing is said,
//! leaves the breath a listener expects (longer between sentences than inside one), and never takes
//! the first or last sound of a word.

use crate::facts::Word;
use crate::placement::placed;
use crate::speaking;

#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// A silence up to this long stays as it is.
    pub longest: f64,
    /// What is left of a longer one inside a sentence, and between two.
    pub inside: f64,
    pub between: f64,
    /// Before the first word and after the last.
    pub head: f64,
    pub tail: f64,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            longest: 0.5,
            inside: 0.22,
            between: 0.34,
            head: 0.12,
            tail: 0.4,
        }
    }
}

/// How loud each 10 ms is, in dB.
fn loudness(pcm: &[f32]) -> Vec<f32> {
    pcm.chunks(160)
        .map(|c| {
            let p = c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32;
            10.0 * p.max(1e-12).log10()
        })
        .collect()
}

/// The stretches where something is said, to 10 ms: the voice detector's answer with its edges
/// moved out to where the sound rises from and falls back to the room's own noise.
pub fn speech(pcm: &[f32], chances: &[f32], words: &[Word]) -> Vec<(f64, f64)> {
    let level = loudness(pcm);
    if level.is_empty() {
        return vec![];
    }
    let mut spans = speaking::spans(chances, 0.15, 0.06);
    // a word the detector missed (a whisper, a laugh) is still a word
    for w in words
        .iter()
        .filter(|w| w.end - w.start > 0.02 && w.sure > 0.5)
    {
        if !spans.iter().any(|s| s.0 < w.end && w.start < s.1) {
            spans.push((w.start, w.end));
        }
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sorted = level.clone();
    sorted.sort_by(f32::total_cmp);
    // the room: what the quietest tenth does not pass, unless there is no quiet at all
    let room = sorted[sorted.len() / 10];
    let speaking: Vec<f32> = spans
        .iter()
        .flat_map(|(a, b)| level[idx(*a, &level)..idx(*b, &level)].iter().copied())
        .collect();
    let typical = middle(speaking).unwrap_or(room + 30.0);
    let heard = room + 0.25 * (typical - room).max(0.0);
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in spans {
        let (mut i, mut j) = (idx(a, &level), idx(b, &level).max(1));
        // the detector answers up to one step late at a start and holds on a little at an end
        let (first, last) = (
            i.saturating_sub((0.12 / 0.01) as usize),
            (j + (0.25 / 0.01) as usize).min(level.len()),
        );
        while i > first && level[i - 1] > heard {
            i -= 1;
        }
        while j < last && level[j] > heard {
            j += 1;
        }
        // and back in where it held on to nothing
        let floor = j.saturating_sub(15).max(i + 1);
        while j > floor && level[j - 1] < heard {
            j -= 1;
        }
        let (a, b) = (i as f64 * 0.01, j as f64 * 0.01);
        match out.last_mut() {
            Some(o) if a - o.1 < 0.05 => o.1 = o.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// The longest rest between two stretches of speech in a finished sound; None when nobody speaks. `words`: those that
/// were heard in the source, on this sound's clock. One the detector misses, said under the breath, is no rest,
/// as long as something is to be heard where it stands.
pub fn longest_rest(pcm: &[f32], chances: &[f32], words: &[Word]) -> Option<f64> {
    longest_unrequested_rest(pcm, chances, words, &[])
}

/// Subtract only the overlap with restored intervals on the output clock.
/// A longer-than-planned rest elsewhere is still a delivery failure.
pub fn longest_unrequested_rest(
    pcm: &[f32],
    chances: &[f32],
    words: &[Word],
    restored: &[(f64, f64)],
) -> Option<f64> {
    let level = loudness(pcm);
    let mut sorted = level.clone();
    sorted.sort_by(f32::total_cmp);
    let room = *sorted.get(sorted.len() / 10)?;
    let sounds = |w: &&Word| {
        let at = &level[idx(w.start, &level)..idx(w.end, &level)];
        at.iter().filter(|l| **l > room + 6.0).count() >= 5
    };
    // how sure the model was of its letters says nothing of whether somebody spoke: that was just heard
    let there = words.iter().filter(sounds).map(|w| Word {
        sure: 1.0,
        ..w.clone()
    });
    let there: Vec<Word> = there.collect();
    let said = speech(pcm, chances, &there);
    let rests = said.windows(2).map(|p| {
        // what was asked for twice is there once
        let left = without(&[(p[0].1, p[1].0)], restored);
        left.iter().map(|l| l.1 - l.0).sum()
    });
    (!said.is_empty()).then(|| rests.fold(0.0, f64::max))
}

/// [`speech`], and with it whatever is about as loud as speech: a clap, a guitar, a machine. For
/// somebody who wants the quiet out and nothing else.
pub fn sounding(pcm: &[f32], chances: &[f32]) -> Vec<(f64, f64)> {
    let level = loudness(pcm);
    let mut sorted = level.clone();
    sorted.sort_by(f32::total_cmp);
    let mut spans = speech(pcm, chances, &[]);
    let (Some(room), Some(loud)) = (
        sorted.get(sorted.len() / 10),
        sorted.get(sorted.len() * 9 / 10),
    ) else {
        return spans;
    };
    let heard = (loud - 15.0).max(room + 6.0).min(loud - 3.0).max(-60.0);
    let mut from: Option<usize> = None;
    let mut last = 0;
    for (i, l) in level.iter().chain([&f32::MIN; 21]).enumerate() {
        match from {
            _ if *l > heard => {
                from.get_or_insert(i);
                last = i + 1;
            }
            // a gap this short belongs to it
            Some(f) if i - last >= 20 => {
                if last - f >= 15 {
                    spans.push((f as f64 * 0.01, last as f64 * 0.01));
                }
                from = None;
            }
            _ => {}
        }
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for s in spans {
        match out.last_mut() {
            Some(o) if s.0 <= o.1 + 0.05 => o.1 = o.1.max(s.1),
            _ => out.push(s),
        }
    }
    out
}

/// Words beside a rest, put where their sound begins and ends: a listener knows the place of a word to a
/// tenth of a second, its sound tells it to a hundredth. `said`: [`speech`].
pub fn settle(words: &mut [Word], said: &[(f64, f64)]) {
    const FAR: f64 = 0.4;
    const ALONE: f64 = 1.2;
    let place = |w: &Word| {
        let middle = (w.start + w.end) / 2.0;
        let away = |i: &usize| (said[*i].0 - middle).max(middle - said[*i].1).max(0.0);
        let near = (0..said.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
        near.filter(|i| away(i) < 0.3)
    };
    let places: Vec<Option<usize>> = words.iter().map(place).collect();
    for (i, w) in words.iter_mut().enumerate() {
        let Some(k) = places[i] else {
            continue;
        };
        let (from, to) = said[k];
        let first = i == 0 || places[i - 1] != Some(k);
        let last = places.get(i + 1) != Some(&Some(k));
        let alone = first && last && to - from < ALONE;
        if first && (alone || (w.start - from).abs() < FAR) {
            w.start = from;
        }
        if last && (alone || (w.end - to).abs() < FAR) {
            w.end = to;
        }
    }
}

/// Every stretch of sound between two rests, however short a rest is: 30 ms of quiet are one. `said`:
/// [`speech`], which holds several of these.
pub fn sounds(pcm: &[f32], said: &[(f64, f64)]) -> Vec<(f64, f64)> {
    /// Under the loud of the voice by this many dB is quiet.
    const QUIET: f32 = 26.0;
    const REST: usize = 3;
    const LEAST: usize = 4;
    let level = loudness(pcm);
    let mut speaking: Vec<f32> = said
        .iter()
        .flat_map(|(a, b)| level[idx(*a, &level)..idx(*b, &level)].iter().copied())
        .collect();
    if speaking.is_empty() {
        return vec![];
    }
    speaking.sort_by(f32::total_cmp);
    let loud = speaking[speaking.len() * 9 / 10];
    let mut out: Vec<(usize, usize)> = vec![];
    for (i, l) in level.iter().enumerate() {
        if *l <= loud - QUIET {
            continue;
        }
        match out.last_mut() {
            Some(o) if i - o.1 < REST => o.1 = i + 1,
            _ => out.push((i, i + 1)),
        }
    }
    out.iter()
        .filter(|(a, b)| b - a >= LEAST)
        .map(|(a, b)| (*a as f64 / 100.0, *b as f64 / 100.0))
        .collect()
}

/// How much the sound changes at every 10 ms: the 40 ms after it against the 40 ms before. `of`: the
/// loudness of a band there, on a log scale.
pub fn changes(steps: usize, bands: usize, of: impl Fn(usize, usize) -> f32) -> Vec<f32> {
    const HALF: usize = 4;
    let mut out = vec![0f32; steps];
    for band in 0..bands {
        let mean = |from: usize| (from..from + HALF).map(|t| of(band, t)).sum::<f32>();
        for (t, o) in out.iter_mut().enumerate() {
            if t >= HALF && t + HALF <= steps {
                *o += ((mean(t) - mean(t - HALF)) / HALF as f32).powi(2);
            }
        }
    }
    out.iter().map(|v| (v / bands as f32).sqrt()).collect()
}

/// Where one sound turns into the next, near `t` and between `from` and `to`.
fn turn(changes: &[f32], t: f64, from: f64, to: f64) -> f64 {
    let (a, b) = (
        (from * 100.0).max(0.0) as usize,
        (to * 100.0).max(0.0) as usize,
    );
    let worth = |i: &usize| {
        let off = (*i as f64 / 100.0 - t) / 0.08;
        changes[*i] as f64 * (-0.5 * off * off).exp()
    };
    let steps = a..(b + 1).min(changes.len());
    let best = steps.max_by(|x, y| worth(x).total_cmp(&worth(y)));
    best.filter(|i| b > a && worth(i) > 0.0)
        .map_or(t, |i| i as f64 / 100.0)
}

/// Where the sound of the words `i..j` begins and ends when somebody hesitates in them. An "um" with a
/// rest on either side is all of what sounds between the two; any other is over where the next word
/// begins, or where the rest after it does, and it begins and ends where the sound turns. `sounds`:
/// [`sounds`].
pub fn hesitation(
    words: &[Word],
    (i, j): (usize, usize),
    said: &[(f64, f64)],
    sounds: &[(f64, f64)],
    changes: &[f32],
) -> (f64, f64) {
    const SHORTEST: f64 = 0.15;
    const LONGEST: f64 = 1.2;
    let (start, end) = (words[i].start, words[j - 1].end);
    let middle = (start + end) / 2.0;
    let home = |t: f64| {
        let after = sounds.partition_point(|s| s.0 <= t);
        let away = |k: &usize| (sounds[*k].0 - t).max(t - sounds[*k].1).max(0.0);
        let near = after.saturating_sub(1)..(after + 1).min(sounds.len());
        near.min_by(|a, b| away(a).total_cmp(&away(b)))
            .map(|k| (k, away(&k)))
    };
    if let Some((k, away)) = home(middle) {
        let theirs = |w: Option<&Word>| {
            w.is_some_and(|w| home((w.start + w.end) / 2.0).is_some_and(|h| h.0 == k))
        };
        let alone = !theirs(i.checked_sub(1).and_then(|p| words.get(p))) && !theirs(words.get(j));
        let long = sounds[k].1 - sounds[k].0;
        if alone && away < 0.1 && (SHORTEST..=LONGEST).contains(&long) {
            return sounds[k];
        }
    }
    let holds = |s: &&(f64, f64)| s.0 - 0.05 <= middle && middle <= s.1 + 0.05;
    let (from, to) = said.iter().find(holds).copied().unwrap_or((start, end));
    let before = i.checked_sub(1).map_or(from, |k| words[k].end);
    let after = words.get(j).map_or(to, |w| w.start);
    let (mut a, mut b) = (start, end.max(after.min(to)));
    if a > from + 0.03 {
        let least = from.max(before - 0.05).max(a - 0.15);
        a = turn(changes, a, least, (a + 0.1).min(middle + 0.05));
    }
    if b < to - 0.03 {
        b = turn(changes, b, (a + 0.06).max(b - 0.15), (b + 0.1).min(to));
    }
    (a, b.max(a).min(a + LONGEST))
}

/// The stretches that hold words. Where the words are known, a sound between them that is none (a
/// breath, an "um" the listener left out, a chair) is part of the pause. A long one stays: it may be
/// something the listener did not understand.
pub fn worded(said: Vec<(f64, f64)>, words: &[Word]) -> Vec<(f64, f64)> {
    if words.is_empty() {
        return said;
    }
    let holds = |s: &(f64, f64)| {
        words.iter().any(|w| {
            let shared = w.end.min(s.1) - w.start.max(s.0);
            shared > 0.03 || shared > 0.4 * (w.end - w.start)
        })
    };
    said.into_iter()
        .filter(|s| s.1 - s.0 > 1.5 || holds(s))
        .collect()
}

fn idx(t: f64, level: &[f32]) -> usize {
    ((t * 100.0).round().max(0.0) as usize).min(level.len())
}

fn middle(mut v: Vec<f32>) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

/// A word that ends a sentence.
pub fn ends_sentence(word: &str) -> bool {
    let w = word.trim_end_matches(['"', '\'', '”', '’', ')', '）', '」', '』']);
    w.ends_with(['.', '?', '!', '…', '。', '？', '！', '｡'])
        && !matches!(
            w.to_ascii_lowercase().as_str(),
            "mr." | "mrs." | "ms." | "dr." | "st." | "vs." | "e.g." | "i.e." | "no."
        )
}

/// `spans` without what lies in `gone`; both in order.
pub fn without(spans: &[(f64, f64)], gone: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = spans.to_vec();
    for (a, b) in gone {
        out = out
            .into_iter()
            .flat_map(|k| [(k.0, k.1.min(*a)), (k.0.max(*b), k.1)])
            .filter(|k| k.1 - k.0 > 0.02)
            .collect();
    }
    out
}

/// `kept` with the stretches of `protect` whole. A rest too short to be taken for a pause between the two stays as
/// well, unless something of `gone` lies in it: an "um", or a word that is not wanted.
pub fn guarded(
    kept: Vec<(f64, f64)>,
    protect: &[(f64, f64)],
    gone: &[(f64, f64)],
) -> Vec<(f64, f64)> {
    /// A jump over less than that is seen and saves nothing.
    const SHORT: f64 = 0.25;
    if protect.is_empty() {
        return kept;
    }
    let mut all: Vec<_> = kept
        .iter()
        .map(|k| (*k, false))
        .chain(protect.iter().map(|p| (*p, true)))
        .collect();
    all.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
    let mut out: Vec<((f64, f64), bool)> = vec![];
    for (k, asked) in all {
        let Some((last, its)) = out.last_mut() else {
            out.push((k, asked));
            continue;
        };
        let between = (last.1, k.0);
        let clear = || !gone.iter().any(|g| g.0 < between.1 && between.0 < g.1);
        if k.0 <= last.1 || (asked || *its) && k.0 - last.1 < SHORT && clear() {
            // the end that is further on says what the next one stands beside
            *its = match k.1.total_cmp(&last.1) {
                std::cmp::Ordering::Greater => asked,
                std::cmp::Ordering::Equal => asked || *its,
                std::cmp::Ordering::Less => *its,
            };
            last.1 = last.1.max(k.1);
        } else {
            out.push((k, asked));
        }
    }
    out.into_iter().map(|o| o.0).collect()
}

/// Whether `a` and `b` have a moment in common.
pub fn meets(a: &(f64, f64), b: &(f64, f64)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// What to keep of `seconds` of sound where `said` are the stretches of speech. `ums`: where somebody
/// only hesitates, which `said` does not hold. One goes whole, however short the pause it lies in, and
/// the breath that is left there is taken from the silence around it.
pub fn keep(
    said: &[(f64, f64)],
    ums: &[(f64, f64)],
    words: &[Word],
    seconds: f64,
    pace: &Pace,
) -> Vec<(f64, f64)> {
    let (Some(first), Some(last)) = (said.first(), said.last()) else {
        return without(&[(0.0, seconds)], ums);
    };
    let mut out = vec![];
    let ended = |t: f64| ums.iter().rfind(|u| u.1 <= t + 0.02).map_or(0.0, |u| u.1);
    let mut from = (first.0 - pace.head).max(ended(first.0));
    for pair in said.windows(2) {
        let (end, next) = (pair[0].1, pair[1].0);
        let mut between = ums
            .iter()
            .filter(|u| u.0 >= end - 0.02 && u.1 <= next + 0.02);
        let hesitated = between
            .next()
            .map(|u| (u.0, between.next_back().unwrap_or(u).1));
        if hesitated.is_none() && next - end <= pace.longest {
            continue;
        }
        let closing = words
            .iter()
            .rfind(|w| w.start < end)
            .is_some_and(|w| ends_sentence(&w.text));
        let rest = if closing { pace.between } else { pace.inside };
        // a voice dies away more slowly than it starts
        let (mut after, mut before) = (rest * 0.6, rest * 0.4);
        if let Some((a, b)) = hesitated {
            let (quiet, still) = ((a - end).max(0.0), (next - b).max(0.0));
            if pace.longest.is_infinite() || quiet + still <= rest {
                (after, before) = (quiet, still);
            } else {
                after = after.min(quiet);
                before = (rest - after).min(still);
                after = rest - before;
            }
        }
        out.push((from, end + after));
        from = next - before;
    }
    let begins = ums.iter().find(|u| u.0 >= last.1 - 0.02);
    let tail = (last.1 + pace.tail).min(begins.map_or(seconds, |u| u.0.max(last.1)));
    out.push((from, tail.min(seconds)));
    out
}

/// A part of the sound somebody chose, and how far its first and last breath may reach without
/// touching a word that was not chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub start: f64,
    pub end: f64,
    pub before: f64,
    pub after: f64,
}

/// [`keep`] for chosen parts only, in order.
pub fn keep_parts(
    said: &[(f64, f64)],
    ums: &[(f64, f64)],
    words: &[Word],
    seconds: f64,
    pace: &Pace,
    parts: &[Part],
) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let inside: Vec<(f64, f64)> = said
            .iter()
            .map(|s| (s.0.max(p.start), s.1.min(p.end)))
            .filter(|s| s.1 - s.0 > 0.02)
            .collect();
        if inside.is_empty() {
            continue;
        }
        // where one part follows another it is a cut like any other
        let own = Pace {
            head: if i == 0 {
                pace.head
            } else {
                pace.between * 0.4
            },
            tail: if i + 1 == parts.len() {
                pace.tail
            } else {
                pace.between * 0.6
            },
            ..*pace
        };
        let mut kept = keep(&inside, ums, words, seconds, &own);
        if let Some(f) = kept.first_mut() {
            f.0 = f.0.max(p.before).min(inside[0].0);
        }
        if let Some(l) = kept.last_mut() {
            l.1 = l.1.min(p.after).max(inside[inside.len() - 1].1);
        }
        for k in kept {
            match out.last_mut() {
                Some(o) if k.0 <= o.1 => o.1 = o.1.max(k.1),
                _ => out.push(k),
            }
        }
    }
    if out.is_empty() {
        vec![(0.0, seconds)]
    } else {
        out
    }
}

/// A moment of the source on the clock of what was kept; None when it was taken out.
pub fn moved(t: f64, kept: &[(f64, f64)]) -> Option<f64> {
    for p in placed(kept.iter().copied()) {
        if t < p.start {
            return None;
        }
        if t <= p.end {
            return Some(p.record + t - p.start);
        }
    }
    None
}

/// `moved`, with a moment that was taken out put at the join: where that begins which follows it in the source.
pub fn moved_near(t: f64, kept: &[(f64, f64)]) -> f64 {
    // a moment of the source, and where it is now
    type Known = Option<(f64, f64)>;
    let (mut next, mut last): (Known, Known) = (None, None);
    for p in placed(kept.iter().copied()) {
        if (p.start..=p.end).contains(&t) {
            return p.record + t - p.start;
        }
        if t < p.start && next.is_none_or(|n| p.start < n.0) {
            next = Some((p.start, p.record));
        }
        if p.end < t && last.is_none_or(|l| l.0 < p.end) {
            last = Some((p.end, p.record_end));
        }
    }
    next.or(last).map_or(0.0, |n| n.1)
}

/// Where a stretch of the source went: what of it was kept, on the clock of what was kept and in its order.
/// Parts that follow each other there are one.
pub fn went(from: f64, to: f64, kept: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::<(f64, f64)>::new();
    for p in placed(kept.iter().copied()) {
        let (x, y) = (from.max(p.start), to.min(p.end));
        if y > x {
            let one = (p.record + x - p.start, p.record + y - p.start);
            match out.last_mut() {
                Some(l) if one.0 - l.1 < 0.02 => l.1 = one.1,
                _ => out.push(one),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaking::STEP;

    #[test]
    fn what_is_protected_stays_whole() {
        let kept = vec![(0.0, 4.2), (11.8, 15.0)];
        assert_eq!(
            guarded(kept.clone(), &[(6.0, 9.0)], &[]),
            [(0.0, 4.2), (6.0, 9.0), (11.8, 15.0)]
        );
        // a jump over a fifth of a second is none, but for an "um" in it
        assert_eq!(guarded(kept.clone(), &[(4.4, 11.9)], &[]), [(0.0, 15.0)]);
        assert_eq!(
            guarded(kept.clone(), &[(4.4, 11.9)], &[(4.25, 4.35)]),
            [(0.0, 4.2), (4.4, 15.0)]
        );
        // what another rule left apart stays apart, and one inside another changes nothing
        let near = vec![(0.0, 2.0), (2.1, 3.0), (5.0, 6.0)];
        assert_eq!(guarded(near.clone(), &[(5.2, 5.5)], &[]), near);
        assert_eq!(guarded(near.clone(), &[], &[]), near);
        // and one that ends where something ended anyway has no jump behind it either
        assert_eq!(
            guarded(near.clone(), &[(1.0, 2.0)], &[]),
            [(0.0, 3.0), (5.0, 6.0)]
        );
    }

    #[test]
    fn what_comes_later_in_the_source_may_come_first() {
        // the best moment first, then the beginning
        let kept = [(20.0, 25.0), (3.0, 9.0)];
        assert_eq!(moved_near(22.0, &kept), 2.0);
        assert_eq!(moved_near(4.0, &kept), 6.0);
        // taken out: where the next one of the source begins, or the last one ends
        assert_eq!(moved_near(1.0, &kept), 5.0);
        assert_eq!(moved_near(12.0, &kept), 0.0);
        assert_eq!(moved_near(30.0, &kept), 5.0);
        assert_eq!(went(8.0, 21.0, &kept), [(0.0, 1.0), (10.0, 11.0)]);
        assert_eq!(went(10.0, 12.0, &kept), []);
        // in the source's order a cut goes unnoticed
        assert_eq!(went(1.0, 6.0, &[(0.0, 2.0), (5.0, 8.0)]), [(1.0, 3.0)]);
    }

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
            sure: 1.0,
        }
    }

    #[test]
    fn a_word_beside_a_rest_begins_and_ends_with_its_sound() {
        let word = |start: f64, end: f64| Word {
            text: "x".into(),
            start,
            end,
            sure: 1.0,
        };
        // "Hey, um, hello there": the listener puts the "um" somewhere inside its sound
        let mut w = vec![
            word(0.6, 0.78),
            word(1.3, 1.42),
            word(1.63, 1.98),
            word(2.04, 2.34),
        ];
        settle(&mut w, &[(0.53, 0.95), (1.1, 1.52), (1.76, 2.44)]);
        let at: Vec<(f64, f64)> = w.iter().map(|w| (w.start, w.end)).collect();
        assert_eq!(at, [(0.53, 0.95), (1.1, 1.52), (1.76, 1.98), (2.04, 2.44)]);
    }

    #[test]
    fn a_hesitation_ends_where_the_sound_turns() {
        // one stretch of speech whose sound changes at 1.0 s and at 1.5 s
        let of = |_: usize, t: usize| if (100..150).contains(&t) { 5.0 } else { 0.0 };
        let c = changes(300, 4, of);
        assert!(c[100] > 4.0 && c[60] == 0.0);
        let word = |start: f64, end: f64| Word {
            text: "x".into(),
            start,
            end,
            sure: 1.0,
        };
        let w = [word(0.5, 0.9), word(1.05, 1.2), word(1.56, 1.9)];
        let (a, b) = hesitation(&w, (1, 2), &[(0.4, 2.2)], &[(0.4, 2.2)], &c);
        assert!(
            (a - 1.0).abs() < 0.011 && (b - 1.5).abs() < 0.011,
            "{a} {b}"
        );
    }

    #[test]
    fn a_hesitation_between_two_rests_is_all_of_that_sound() {
        // "Hey, er, hello": quiet from 1.0 to 1.1 s and from 1.6 to 1.75 s, and the listener takes the
        // rest before the "er" for a part of "Hey"
        let loud =
            |t: usize| (50..100).contains(&t) || (110..160).contains(&t) || (175..260).contains(&t);
        let pcm: Vec<f32> = (0..300 * 160)
            .map(|i| if loud(i / 160) { 0.3 } else { 0.001 } * if i % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        let said = [(0.5, 1.6), (1.75, 2.6)];
        let sounds = sounds(&pcm, &said);
        assert_eq!(sounds, [(0.5, 1.0), (1.1, 1.6), (1.75, 2.6)]);
        let word = |start: f64, end: f64| Word {
            text: "x".into(),
            start,
            end,
            sure: 1.0,
        };
        let w = [word(0.5, 1.28), word(1.28, 1.6), word(1.75, 2.2)];
        assert_eq!(hesitation(&w, (1, 2), &said, &sounds, &[]), (1.1, 1.6));
    }

    #[test]
    fn a_long_pause_is_shortened_and_a_short_one_left() {
        let said = [(1.0, 2.0), (2.4, 3.0), (6.0, 7.0)];
        let words = [
            word("One", 1.0, 2.0),
            word("two.", 2.4, 3.0),
            word("Three", 6.0, 7.0),
        ];
        let k = keep(&said, &[], &words, 9.0, &Pace::default());
        assert_eq!(k.len(), 2);
        assert!((k[0].0 - 0.88).abs() < 1e-9 && k[0].1 > 3.0 && k[1].0 < 6.0);
        // 0.34 s is left between two sentences
        let left = (k[0].1 - 3.0) + (6.0 - k[1].0);
        assert!((left - 0.34).abs() < 1e-9, "{left}");
        assert!((k[1].1 - 7.4).abs() < 1e-9);
    }

    #[test]
    fn a_breath_between_words_goes_with_the_pause() {
        let words = [word("is", 1.7, 1.8), word("looking", 4.9, 5.3)];
        let said = vec![(0.0, 1.8), (2.4, 2.9), (4.9, 7.0), (8.0, 11.0)];
        assert_eq!(
            worded(said.clone(), &words),
            [(0.0, 1.8), (4.9, 7.0), (8.0, 11.0)]
        );
        assert_eq!(worded(said.clone(), &[]), said);
    }

    #[test]
    fn without_speech_everything_stays() {
        assert_eq!(keep(&[], &[], &[], 5.0, &Pace::default()), [(0.0, 5.0)]);
    }

    #[test]
    fn an_um_goes_whole_and_takes_no_word_with_it() {
        let words = [word("what", 1.0, 2.0), word("should", 2.7, 3.0)];
        let near = |k: &[(f64, f64)], is: &[(f64, f64)]| {
            let same = |(a, b): (&(f64, f64), &(f64, f64))| {
                (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
            };
            assert!(k.len() == is.len() && k.iter().zip(is).all(same), "{k:?}");
        };
        let of = |um: (f64, f64), pace: &Pace| {
            let said = without(&[(1.0, 2.0), (2.05, 3.0)], &[um]);
            keep(&said, &[um], &words, 4.0, pace)
        };
        // between two words without a rest: both stay whole, and the pause is no longer than it was
        near(
            &of((2.05, 2.5), &Pace::default()),
            &[(0.88, 2.05), (2.5, 3.4)],
        );
        // with silence on both sides a breath is left, and nothing of the um
        let um = (2.4, 2.9);
        let said = [(1.0, 2.0), (3.3, 4.0)];
        let k = keep(&said, &[um], &words, 5.0, &Pace::default());
        assert!((k[0].1 - 2.0 + 3.3 - k[1].0 - 0.22).abs() < 1e-9, "{k:?}");
        assert!(k[0].1 <= um.0 && um.1 <= k[1].0, "{k:?}");
        // who keeps the pauses keeps them, and only the um is gone
        let all = Pace {
            longest: f64::INFINITY,
            ..Pace::default()
        };
        near(
            &keep(&said, &[um], &words, 5.0, &all),
            &[(0.88, 2.4), (2.9, 4.4)],
        );
        // one before the first word and one after the last
        near(
            &keep(
                &[(1.0, 2.0)],
                &[(0.5, 0.95), (2.1, 2.6)],
                &words,
                3.0,
                &Pace::default(),
            ),
            &[(0.95, 2.1)],
        );
    }

    #[test]
    fn chosen_parts_are_kept_without_a_word_of_the_others() {
        let said = [(1.0, 5.0), (5.6, 9.0)];
        let words = [
            word("a.", 1.0, 2.9),
            word("b.", 3.0, 5.0),
            word("c.", 5.6, 9.0),
        ];
        let part = |start, end, before, after| Part {
            start,
            end,
            before,
            after,
        };
        let k = keep_parts(
            &said,
            &[],
            &words,
            10.0,
            &Pace::default(),
            &[part(1.0, 2.9, 0.0, 3.0), part(5.6, 9.0, 5.0, 10.0)],
        );
        assert_eq!(k.len(), 2);
        assert!(
            (k[0].0 - 0.88).abs() < 1e-9
                && k[0].1 <= 3.0
                && k[1].0 >= 5.0
                && (k[1].1 - 9.4).abs() < 1e-9,
            "{k:?}"
        );
    }

    #[test]
    fn times_move_with_the_cuts() {
        let k = [(1.0, 3.0), (6.0, 8.0)];
        assert_eq!(moved(2.0, &k), Some(1.0));
        assert_eq!(moved(7.0, &k), Some(3.0));
        assert_eq!((moved(4.0, &k), moved_near(4.0, &k)), (None, 2.0));
    }

    #[test]
    fn the_edges_follow_the_sound() {
        // a room at -60 dB, a voice from 1.00 to 2.00 s that the detector reports late
        let mut pcm: Vec<f32> = (0..48000)
            .map(|i| ((i * 7919) % 97) as f32 / 97e3)
            .collect();
        for (i, s) in pcm.iter_mut().enumerate().take(32000).skip(16000) {
            *s += (i as f32 * 0.2).sin() * 0.3;
        }
        let mut c = vec![0f32; 48000usize.div_ceil(STEP)];
        c[33..66].fill(0.95);
        let s = speech(&pcm, &c, &[]);
        assert_eq!(s.len(), 1);
        assert!(
            (s[0].0 - 1.0).abs() < 0.021 && (s[0].1 - 2.0).abs() < 0.021,
            "{s:?}"
        );
    }

    #[test]
    fn a_title_does_not_end_a_sentence() {
        assert!(ends_sentence("video.") && ends_sentence("ね。") && ends_sentence("what?\""));
        assert!(!ends_sentence("Dr.") && !ends_sentence("well,"));
    }

    #[test]
    fn a_word_under_the_breath_is_no_rest_and_a_word_in_silence_is_one() {
        // loud for two seconds, a murmur from 2.8 to 3.1, loud again from 4 on
        let pcm: Vec<f32> = (0..6 * 16000usize)
            .map(|i| {
                let t = i as f64 / 16000.0;
                let loud = match t {
                    t if !(2.0..4.0).contains(&t) => 0.3,
                    t if (2.8..3.1).contains(&t) => 0.02,
                    _ => 0.0005,
                };
                (i as f32 * 0.17).sin() * loud
            })
            .collect();
        let steps = 0..pcm.len() / STEP;
        let chances: Vec<f32> = steps
            .map(|i| {
                let t = (i * STEP) as f64 / 16000.0;
                f32::from(u8::from(!(2.0..4.0).contains(&t)))
            })
            .collect();
        let word = |start, end| Word {
            text: "of".into(),
            start,
            end,
            sure: 0.3,
        };
        let rest = |w: &[Word]| longest_rest(&pcm, &chances, w).unwrap();
        assert!(rest(&[]) > 1.8);
        let check =
            |spans: &[(f64, f64)]| longest_unrequested_rest(&pcm, &chances, &[], spans).unwrap();
        assert!(check(&[(2.1, 3.9)]) < 0.7);
        assert!(check(&[(0., 1.9)]) > 1.8);
        assert!(check(&[(1.9, 2.4)]) > 0.7);
        // the same stretch asked for twice is not there twice
        assert_eq!(check(&[(1.9, 2.9), (1.9, 2.9)]), check(&[(1.9, 2.9)]));
        assert!((0.7..1.0).contains(&rest(&[word(2.8, 3.1)])));
        // written down where nothing sounds: still a rest
        assert!(rest(&[word(3.4, 3.8)]) > 1.8);
        assert_eq!(longest_rest(&[], &[], &[]), None);
    }

    #[test]
    fn what_is_as_loud_as_speech_is_no_pause() {
        // a tone for three seconds in every five, and nobody speaks
        let pcm: Vec<f32> = (0..20 * 16000usize)
            .map(|i| {
                let on = i % (5 * 16000) < 3 * 16000;
                let hiss = ((i as u64 * 7919) % 101) as f32 / 101.0 - 0.5;
                hiss * 0.0005
                    + if on {
                        (i as f32 * 0.17).sin() * 0.3
                    } else {
                        0.0
                    }
            })
            .collect();
        let quiet = vec![0.0; pcm.len() / STEP];
        assert!(speech(&pcm, &quiet, &[]).is_empty());
        let s = sounding(&pcm, &quiet);
        assert_eq!(s.len(), 4, "{s:?}");
        for (i, (a, b)) in s.iter().enumerate() {
            let at = 5.0 * i as f64;
            assert!(
                (a - at).abs() < 0.03 && (b - at - 3.0).abs() < 0.03,
                "{s:?}"
            );
        }
        assert!(sounding(&vec![0.0; 32000], &[0.0; 62]).is_empty());
    }
}
