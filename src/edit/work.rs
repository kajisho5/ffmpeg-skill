//! From wishes to frames: which frames of each input, the frame they are shown in, and what of the
//! file can be taken over as it is.

use super::out::{self, Kind};
use super::wish::{Fit, Focus, Input, See, Size, Wish, usual};
use crate::make::cache::Cache;
use crate::make::facts;
use crate::make::listen;
use crate::make::sound;
use crate::make::source::Source;
use editing::captions::Frame;
use editing::edit::{Edit, Old};
use editing::facts::{Face, Seen};
use editing::pace::{self, Pace};
use editing::placement::placed;
use editing::places::Place;
use editing::plan::{WHOLE, Window, framed, whole};
use ffskill::moving::moving;
use ffskill::state::{die, die_hint, note, st};

/// How a part's picture fills the frame.
#[derive(Clone)]
pub enum Shown {
    /// The window of it that is shown; None while it is not looked for yet ([`look`]).
    Window(Option<Window>),
    /// All of it: scaled to the frame, whose shape it has or is given.
    All,
    Bars,
    Blur,
}

/// What is seen of a part from one frame of it to another.
#[derive(Clone)]
pub struct Sight {
    pub from: u64,
    pub to: u64,
    pub shown: Shown,
    /// What a `--focus` with a time says of it; None: what is said for all of it.
    see: Option<See>,
}

#[derive(Clone)]
pub struct Part {
    pub src: Source,
    pub(super) source_offset: f64,
    /// First and last-plus-one frame of each stretch used, on the source's own grid.
    pub pieces: Vec<(u64, u64)>,
    /// How many frames of the output it fills.
    pub frames: u64,
    /// What is seen of it, from its first frame to its last without a gap: one, unless `--focus` says when.
    pub views: Vec<Sight>,
}

impl Part {
    /// The frames of the source that the output's frames `from` to `to` of this part are made of.
    fn pieces_of(&self, from: u64, to: u64) -> Vec<(u64, u64)> {
        let all: u64 = self.pieces.iter().map(|x| x.1 - x.0).sum();
        let at = |n: u64| (n as f64 * all as f64 / self.frames.max(1) as f64).round() as u64;
        let (from, to) = (at(from), at(to));
        placed(self.pieces.iter().copied())
            .filter_map(|p| p.source_between(from, to))
            .collect()
    }
    /// The stretches in seconds of the source.
    pub fn stretches(&self) -> Vec<(f64, f64)> {
        self.pieces
            .iter()
            .map(|p| (self.src.time(p.0), self.src.time(p.1)))
            .collect()
    }
}

pub struct Work {
    pub source_seconds: f64,
    pub kind: Kind,
    pub output: String,
    pub parts: Vec<Part>,
    pub frame: Frame,
    /// In how many frames one part and the next are seen at once.
    pub overlap: u64,
    /// The picture, or the sound, needs no encoding.
    pub keep_picture: bool,
    pub keep_sound: bool,
    /// Everything that is heard has one channel, and so has what is made.
    pub mono: bool,
    /// The language the input says its sound is in, for a track that is written anew.
    pub language: Option<String>,
    pub did: Vec<String>,
    pub switches: super::speakers::Switches,
    pub caption_reports: Vec<serde_json::Value>,
    /// The faces as they stand in the output's frame, by its frame number: letters keep off them.
    pub faces: Vec<(u64, Face)>,
    /// What the file says about itself: a file for FFmpeg to read and options. None leaves it to FFmpeg.
    pub about: Option<(Option<String>, Vec<String>)>,
    /// How many captions there are.
    pub cues: Option<usize>,
    /// Set when an external caption file looks timed to a pre-cut source instead of the edited input.
    pub caption_clock_mismatch: Option<String>,
    /// Captions that go into the file as tracks, and their languages.
    pub tracks: Vec<(String, String)>,
    /// The input's own subtitles that stay: which of them, how each is written, and its language.
    pub own_tracks: Vec<(i64, &'static str, String)>,
}

/// What was looked for in the pictures: the window of each cropped input, and the faces in the output.
#[derive(Default)]
pub struct Looked {
    windows: Vec<Vec<Option<Window>>>,
    faces: Vec<(u64, Face)>,
}

impl Work {
    pub fn seconds(&self) -> f64 {
        self.frame.seconds(self.frame.frames)
    }
    /// The frame of the output that part `i` begins at.
    pub fn begins(&self, i: usize) -> u64 {
        let before: u64 = self.parts[..i].iter().map(|p| p.frames).sum();
        before - i as u64 * self.overlap
    }
    /// Map the chosen pieces of one input to their part of the output. A crossfade
    /// changes where the part starts, not how the words inside it are placed.
    pub fn timing(&self, i: usize, speed: f64) -> Timing {
        Timing {
            stretches: self.parts[i].stretches(),
            begins: self.frame.seconds(self.begins(i)),
            speed,
        }
    }
    /// The clock of every part.
    pub fn timings(&self, speed: f64) -> Vec<Timing> {
        (0..self.parts.len())
            .map(|i| self.timing(i, speed))
            .collect()
    }
    /// Absolute seconds of the untrimmed input list, including repeated files.
    /// A split for a crossfade keeps its original input's offset.
    pub fn source_clock(&self, speed: f64) -> Vec<Timing> {
        self.parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut timing = self.timing(i, speed);
                for (a, b) in &mut timing.stretches {
                    *a += p.source_offset;
                    *b += p.source_offset;
                }
                timing
            })
            .collect()
    }
    pub fn sound_only(&self) -> bool {
        self.kind == Kind::Sound
    }
    /// It is one input from its beginning to its end, at its own speed.
    pub fn whole(&self, w: &Wish) -> bool {
        let p = &self.parts[0];
        self.parts.len() == 1
            && w.speed == 1.0
            && p.pieces.len() == 1
            && p.pieces[0].0 == 0
            && p.pieces[0].1 >= p.src.frame(p.src.seconds)
    }
}

/// Reuse one clock per part for words, external cues and chapters.
#[derive(Clone, Debug, PartialEq)]
pub struct Timing {
    pub stretches: Vec<(f64, f64)>,
    pub begins: f64,
    pub speed: f64,
}

impl Timing {
    pub fn went(&self, a: f64, b: f64) -> impl Iterator<Item = (f64, f64)> {
        pace::went(a, b, &self.stretches)
            .into_iter()
            .map(|(x, y)| (self.begins + x / self.speed, self.begins + y / self.speed))
    }

    /// In order, and what is less than `gap` seconds apart as one.
    fn joined(mut ranges: Vec<(f64, f64)>, gap: f64) -> Vec<(f64, f64)> {
        ranges.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut out: Vec<(f64, f64)> = vec![];
        for one in ranges {
            match out.last_mut() {
                Some(l) if one.0 - l.1 < gap && one.1 > l.0 => l.1 = l.1.max(one.1),
                _ => out.push(one),
            }
        }
        out
    }

    /// A file of captions for a single input can cross several overlapping parts.
    pub fn across(parts: &[Self], a: f64, b: f64) -> Vec<(f64, f64)> {
        // A later input may begin before a cue near the end of the prior
        // input. Merge on the output clock, including reversed touching spans.
        Self::joined(parts.iter().flat_map(|p| p.went(a, b)).collect(), 0.02)
    }

    /// Several ranges through the parts of one call: two that were apart can touch after it. A gap
    /// that is left, however short, stays: the next call may keep nothing but that.
    pub fn step(parts: &[Self], ranges: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let all = ranges
            .iter()
            .flat_map(|&(a, b)| Self::across(parts, a, b))
            .collect();
        Self::joined(all, 1e-6)
    }

    /// The same through several calls, one after the other.
    pub fn through(steps: &[Vec<Self>], a: f64, b: f64) -> Vec<(f64, f64)> {
        steps
            .iter()
            .fold(vec![(a, b)], |now, parts| Self::step(parts, &now))
    }
}

fn clock(t: f64) -> String {
    if t < 60.0 {
        return format!("{t:.1} s");
    }
    format!("{}:{:04.1}", (t / 60.0) as u64, t % 60.0)
}

/// The stretches that are asked for by their times, as they were said; none is all of it. The first and the last
/// seconds are those of the stretches that were named, where some were.
fn asked(w: &Wish, i: &Input, end: f64) -> Vec<(f64, f64)> {
    // `a.mp4@3-`: to its end
    let close = |k: &(f64, f64)| (k.0, if k.1.is_finite() { k.1 } else { end.max(k.0) });
    let named = &i.only.iter().map(close).collect::<Vec<_>>();
    if named.is_empty() {
        if let Some(n) = w.last {
            return vec![((end - n).max(0.0), end)];
        }
        if w.from.is_some() || w.to.is_some() || w.long.is_some() {
            let from = w.from.unwrap_or(0.0);
            let to = w.to.or(w.long.map(|l| from + l)).unwrap_or(end);
            return vec![(from, to)];
        }
        return vec![];
    }
    // one that begins after the end is told by whoever asked
    if w.last.is_none() && w.long.is_none() || named.iter().any(|k| k.0 >= end) {
        return named.clone();
    }
    let named: Vec<_> = named.iter().map(|k| (k.0, k.1.min(end))).collect();
    let all: f64 = named.iter().map(|k| k.1 - k.0).sum();
    let (from, to) = match (w.last, w.long) {
        (Some(n), _) => ((all - n).max(0.0), all),
        (_, long) => (0.0, long.unwrap_or(all)),
    };
    let mut before = 0.0;
    let mut kept = vec![];
    for (a, b) in named {
        let part = (
            a + (from - before).clamp(0.0, b - a),
            a + (to - before).clamp(0.0, b - a),
        );
        before += b - a;
        if part.1 - part.0 > 0.001 {
            kept.push(part);
        }
    }
    kept
}

/// Without what is to be cut out.
fn uncut(mut kept: Vec<(f64, f64)>, w: &Wish) -> Vec<(f64, f64)> {
    for (a, b) in &w.cut {
        kept = kept
            .into_iter()
            .flat_map(|k| [(k.0, k.1.min(*a)), (k.0.max(*b), k.1)])
            .filter(|k| k.1 - k.0 > 0.01)
            .collect();
    }
    kept
}

/// The moment of a video that a single picture shows: the one that is said, where the stretch begins, or the middle of
/// what is used.
fn moment(w: &Wish, i: &Input, src: &Source) -> f64 {
    let end = src.seconds;
    if let Some(at) = w.at {
        return at;
    }
    let mut kept = asked(w, i, end);
    if let Some(k) = kept.first().filter(|k| k.0 >= end) {
        return k.0;
    }
    if kept.is_empty() {
        kept.push((0.0, end));
    }
    let kept: Vec<_> = uncut(kept, w).iter().map(|k| (k.0, k.1.min(end))).collect();
    let Some(first) = kept.first() else {
        die("nothing is left of the video");
    };
    if w.from.is_some() {
        return first.0;
    }
    let mut left = kept.iter().map(|k| k.1 - k.0).sum::<f64>() / 2.0;
    for k in &kept {
        if left < k.1 - k.0 {
            return k.0 + left;
        }
        left -= k.1 - k.0;
    }
    first.0
}

/// The stretches of an input that are used. `ends`: it is the first one, and the last.
fn stretches(
    w: &Wish,
    i: &Input,
    src: &Source,
    ends: (bool, bool),
    did: &mut Vec<String>,
) -> Vec<(f64, f64)> {
    let end = src.seconds;
    // with several files it is said which one is meant
    let whose = match w.inputs.len() {
        1 => String::new(),
        _ => format!("{}: ", i.path),
    };
    let mut kept = asked(w, i, end);
    if let Some(k) = kept.iter().find(|k| k.0 >= end) {
        die_hint(
            format!(
                "{} begins at {}, and {} is over at {}",
                "the stretch",
                clock(k.0),
                i.path,
                clock(end)
            ),
            "ffmpeg-skill probe FILE shows its length",
        );
    }
    // a hundredth over the end is a rounding, more is worth a word
    if let Some(k) = kept.iter().find(|k| k.1 > end + 0.05) {
        note(format!(
            "{} ends at {}, before the {} asked for",
            i.path,
            clock(end),
            clock(k.1)
        ));
    }
    if kept.is_empty() {
        kept.push((0.0, end));
    } else if kept.len() == 1 {
        let (from, to) = (kept[0].0, kept[0].1.min(end));
        let left = match (from > 0.05, to < end - 0.05) {
            (true, true) => format!(
                " (left out: its first {} and its last {})",
                clock(from),
                clock(end - to)
            ),
            (true, false) => format!(" (left out: its first {})", clock(from)),
            (false, true) => format!(" (left out: its last {})", clock(end - to)),
            _ => String::new(),
        };
        did.push(format!(
            "{whose}{} to {} of {}{left}",
            clock(from),
            clock(to),
            clock(end)
        ));
    } else {
        did.push(format!("{whose}{} stretches of {}", kept.len(), clock(end)));
    }
    if !w.cut.is_empty() {
        let long =
            |all: &[(f64, f64)]| all.iter().map(|k| k.1.min(end) - k.0.min(end)).sum::<f64>();
        let before = long(&kept);
        kept = uncut(kept, w);
        let out = before - long(&kept);
        did.push(format!("{whose}took out {out:.1} s"));
    }
    let held: Vec<(f64, f64)> = w
        .protect
        .iter()
        .flat_map(|p| kept.iter().map(|k| (p.0.max(k.0), p.1.min(k.1).min(end))))
        .filter(|p| p.1 - p.0 > 0.01)
        .collect();
    if let Some(p) = w
        .protect
        .iter()
        .find(|p| !held.iter().any(|h| pace::meets(p, h)))
    {
        die_hint(
            format!(
                "--protect {} to {}: nothing of it is used of {}",
                clock(p.0),
                clock(p.1),
                i.path
            ),
            if p.0 >= end {
                "ffmpeg-skill probe FILE shows its length"
            } else {
                "it is counted in the seconds of the input, within what --from, --to, --only and --cut leave"
            },
        );
    }
    if src.sound && !held.is_empty() {
        let all = held
            .iter()
            .map(|h| format!("{} to {}", clock(h.0), clock(h.1)));
        did.push(format!(
            "left as it is, silent or not: {}",
            all.collect::<Vec<_>>().join(", ")
        ));
    }
    let trims = w.trim && (ends.0 || ends.1);
    let said = if (w.no_pauses || trims) && src.sound {
        // whoever listens for ums or captions next takes the same sound
        let listened = w.audio.is_none() && w.captions.as_deref() == Some("auto");
        if (w.no_ums || listened) && src.seconds <= sound::SHARE {
            sound::share(src);
        }
        let ear = sound::ear(src, None);
        let said = pace::sounding(&ear.pcm, &ear.chances);
        sound::known(ear.chances);
        said
    } else {
        vec![]
    };
    if trims {
        match (said.first(), said.last()) {
            (Some(first), Some(last)) => {
                // the first sound keeps its beginning and the last one its end
                let from = if ends.0 { first.0 - 0.1 } else { 0.0 }.max(0.0);
                let to = if ends.1 { last.1 + 0.25 } else { end }.min(end);
                let from = held.iter().fold(from, |t, h| t.min(h.0));
                let to = held.iter().fold(to, |t, h| t.max(h.1));
                kept = kept
                    .into_iter()
                    .map(|k| (k.0.max(from), k.1.min(to)))
                    .filter(|k| k.1 - k.0 > 0.01)
                    .collect();
                let off =
                    |t: f64, what: &str| (t > 0.05).then(|| format!("{t:.1} s off the {what}"));
                let both = [off(from, "beginning"), off(end - to, "end")];
                let both: Vec<String> = both.into_iter().flatten().collect();
                did.push(if both.is_empty() {
                    "there was no silence at the ends to take off".into()
                } else {
                    format!("took {}", both.join(" and "))
                });
            }
            _ => note(format!(
                "there is nothing to hear in {}: nothing was trimmed",
                i.path
            )),
        }
    }
    let ums = if w.no_ums && src.sound {
        let free = |u: &(f64, f64)| !held.iter().any(|h| pace::meets(h, u));
        ums(src, &kept).into_iter().filter(free).collect()
    } else {
        vec![]
    };
    if !ums.is_empty() {
        did.push(match ums.len() {
            1 => "took an um out".into(),
            n => format!("took {n} ums out"),
        });
        if !w.no_pauses {
            kept = pace::without(&kept, &ums);
        }
    } else if w.no_ums {
        note("nobody says um in it: none was taken out");
    }
    if w.keep_moving && !src.meta["video"].is_object() {
        die(format!(
            "--keep-moving looks at the picture, and {} has none",
            src.path
        ));
    }
    if w.no_pauses && src.sound {
        if said.is_empty() {
            note("there is nothing to hear in this sound: no pause was taken out");
        } else {
            let before: f64 = kept.iter().map(|k| k.1.min(end) - k.0).sum();
            let talk = pace::without(&said, &ums);
            let mut paced = pace::keep(&talk, &ums, &[], end, &Pace::default());
            if w.keep_moving {
                paced = with_moving(src, paced, &talk, &kept, &ums, &held, did);
            }
            paced = pace::guarded(paced, &held, &ums);
            kept = kept
                .iter()
                .flat_map(|k| {
                    paced
                        .iter()
                        .map(|t| (t.0.max(k.0), t.1.min(k.1)))
                        .collect::<Vec<_>>()
                })
                .filter(|k| k.1 - k.0 > 0.01)
                .collect();
            let after: f64 = kept.iter().map(|k| k.1 - k.0).sum();
            did.push(format!("took {:.1} s of pauses out", before - after));
        }
    }
    kept
}

/// `talk` and the pauses around it in which the picture changes. Only those in `kept` are looked at, and where
/// somebody hesitates (`ums`) is no pause. `talk` reaches into the silence beside what is `said`: whether the picture
/// changes is asked of the whole silence.
fn with_moving(
    src: &Source,
    talk: Vec<(f64, f64)>,
    said: &[(f64, f64)],
    kept: &[(f64, f64)],
    ums: &[(f64, f64)],
    held: &[(f64, f64)],
    did: &mut Vec<String>,
) -> Vec<(f64, f64)> {
    let ends = talk.iter().map(|t| t.0).chain([src.seconds]);
    let starts = [0.0].into_iter().chain(talk.iter().map(|t| t.1));
    let pauses: Vec<_> = starts
        .zip(ends)
        .flat_map(|p| kept.iter().map(move |k| (p.0.max(k.0), p.1.min(k.1))))
        .filter(|p| p.1 - p.0 > 0.01)
        .collect();
    let pauses = pace::without(&pauses, ums);
    let whole = |p: &(f64, f64)| {
        let within = kept.iter().find(|k| k.0 <= p.0 && p.1 <= k.1).unwrap_or(p);
        let heard = || said.iter().chain(ums);
        let from = heard().map(|s| s.1).filter(|t| *t <= p.0);
        let to = heard().map(|s| s.0).filter(|t| *t >= p.1);
        (from.fold(within.0, f64::max), to.fold(within.1, f64::min))
    };
    let silences: Vec<_> = pauses.iter().map(whole).collect();
    let Some(found) = moving(&src.path, &silences) else {
        die(format!(
            "--keep-moving: the picture of {} could not be read",
            src.path
        ));
    };
    // a screen that hangs while nobody speaks may be what the video is about: only somebody who knows it can say so
    const LONG: f64 = 2.0;
    let still = pauses.iter().zip(&found).filter(|(_, m)| m.is_none());
    let still: Vec<_> = still.map(|(p, _)| *p).collect();
    let mut still = pace::without(&still, held);
    still.retain(|p| p.1 - p.0 >= LONG);
    let stay: Vec<_> = pauses
        .iter()
        .zip(found)
        .filter_map(|(p, m)| m.map(|_| *p))
        .collect();
    still.sort_by(|a, b| (b.1 - b.0).total_cmp(&(a.1 - a.0)));
    if !still.is_empty() {
        let more = if still.len() > 3 { ", ..." } else { "" };
        still.truncate(3);
        still.sort_by(|a, b| a.0.total_cmp(&b.0));
        let all = still.iter().map(|p| format!("{:.1}-{:.1}", p.0, p.1));
        did.push(format!(
            "silent and nothing moves, so taken out: {}{more} s. If the screen hangs there and that is to be seen: --protect FROM-TO",
            all.collect::<Vec<_>>().join(", ")
        ));
    }
    if stay.is_empty() {
        did.push("the picture changes in none of the pauses".into());
        return talk;
    }
    let said = stay
        .iter()
        .take(5)
        .map(|m| format!("{} to {}", clock(m.0), clock(m.1)));
    did.push(format!(
        "left {} in which the picture changes: {}{}",
        match stay.len() {
            1 => "a pause".into(),
            n => format!("{n} pauses"),
        },
        said.collect::<Vec<_>>().join(", "),
        if stay.len() > 5 { ", ..." } else { "" }
    ));
    let mut all: Vec<_> = talk.into_iter().chain(stay).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for t in all {
        match out.last_mut() {
            Some(last) if t.0 <= last.1 + 1e-6 => last.1 = last.1.max(t.1),
            _ => out.push(t),
        }
    }
    out
}

/// Where somebody only hesitates in the stretches that are used.
fn ums(src: &Source, kept: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let ask = facts::Ask {
        within: facts::around(kept, src),
        ..Default::default()
    };
    let h = facts::heard(src, &ask, &Cache::about(&src.path, true), |_, _| {});
    if !h.known {
        die_hint(
            "--no-ums: there is no speech model on this machine yet, so nobody hears them",
            "ffmpeg-skill setup speech fetches one once (250 MB)",
        );
    }
    let used = |u: &(f64, f64)| {
        let middle = (u.0 + u.1) / 2.0;
        kept.iter().any(|k| k.0 <= middle && middle <= k.1)
    };
    h.ums.into_iter().filter(used).collect()
}

fn even(v: f64) -> u32 {
    ((v / 2.0).round() * 2.0).max(2.0) as u32
}

/// The output's frame for a picture shown `sw` x `sh`, and how the picture goes into it.
fn frame_for(w: &Wish, (sw, sh): (f64, f64)) -> ((u32, u32), Fit) {
    let own = sw / sh;
    // a size that is asked for in full is a shape already
    let full = matches!(w.size, Some(Size::Exact(..)));
    // every place takes an upright picture as it is: it is not cut down to a square there
    let upright = |p: &Place| sw < sh && shape_of(p.frame).is_some_and(|f| f.0 >= f.1);
    let asked = w.shape.or_else(|| {
        w.place
            .filter(|p| !full && !upright(p))
            .and_then(|p| shape_of(p.frame))
    });
    let ratio = asked.map_or(own, |s| s.0 as f64 / s.1 as f64);
    let size = match w.size {
        Some(Size::Exact(a, b)) => (even(a as f64), even(b as f64)),
        Some(Size::Short(n)) if ratio >= 1.0 => (even(n as f64 * ratio), even(n as f64)),
        Some(Size::Short(n)) => (even(n as f64), even(n as f64 / ratio)),
        Some(Size::Width(n)) => (even(n as f64), even(n as f64 / ratio)),
        Some(Size::Height(n)) => (even(n as f64 * ratio), even(n as f64)),
        Some(Size::Part(p)) => {
            let (a, b) = inside(sw, sh, ratio);
            (even(a * p), even(b * p))
        }
        None => {
            let (a, b) = inside(sw, sh, ratio);
            match asked.and_then(usual) {
                // the size such a frame is delivered in (1080x1920 from 720p on), unless that only blows a
                // small picture up
                Some(u) if w.place.is_some() || sw.min(sh) >= 720.0 || u.0 as f64 <= 2.0 * a => u,
                _ => (even(a), even(b)),
            }
        }
    };
    let fit = w.fit.unwrap_or(if full && w.shape.is_none() {
        Fit::Bars
    } else {
        Fit::Crop
    });
    (size, fit)
}

fn shape_of(name: &str) -> Option<(u32, u32)> {
    let (a, b) = name.split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// The largest frame of a shape inside a picture.
fn inside(sw: f64, sh: f64, ratio: f64) -> (f64, f64) {
    if sw / sh > ratio {
        (sh * ratio, sh)
    } else {
        (sw, sw / ratio)
    }
}

/// The picture as it is shown after it is turned.
fn turned(w: &Wish, src: &Source) -> (i64, i64) {
    let (a, b) = src.shown;
    if w.turn % 180 == 90 { (b, a) } else { (a, b) }
}

pub fn plan(w: &Wish) -> Work {
    let output = w.output.clone().unwrap_or_else(|| {
        let first = &w.inputs[0].path;
        let stem = ffskill::captions::splitext_root(first);
        let own = out::ext(first);
        let ext = match &w.ext {
            Some(e) => e.clone(),
            None if w.at.is_some() => "jpg".into(),
            None if out::kind(first) == Some(Kind::Video) => own,
            None => "mp4".into(),
        };
        format!("{stem}_edit.{ext}")
    });
    let kind = out::kind(&output).unwrap_or_else(|| {
        die_hint(
            format!("{output} does not say what to make"),
            "its extension does: mp4, mov, mkv, webm, gif, jpg, png, webp, mp3, m4a, wav, flac, ogg, opus, srt, vtt, txt",
        )
    });
    let mut did = vec![];
    let sources: Vec<Source> = w.inputs.iter().map(|i| Source::any(&i.path)).collect();
    let pictured = !matches!(kind, Kind::Sound | Kind::Words);
    if pictured && let Some(s) = sources.iter().find(|s| s.shown.0 == 0) {
        let under = match &sources[..] {
            // a picture and a song: what was meant is a picture as long as the song
            [still, song] if still.still && song.shown.0 == 0 && song.seconds > 0.0 => format!(
                "a picture that stands as long as the sound: ffmpeg-skill edit {}@0-{} --audio {} -o {}",
                ffskill::py::shell_quote(&still.path),
                ffskill::py::g(song.seconds.ceil()),
                ffskill::py::shell_quote(&song.path),
                ffskill::py::shell_quote(&output)
            ),
            _ => "a sound goes into .mp3, .m4a or .wav, or under a video with --audio".into(),
        };
        die_hint(format!("{} has no picture", s.path), under);
    }
    // the first input's frame and rate are the output's
    let lead = &sources[0];
    let shown = turned(w, lead);
    let (size, fit) = if pictured {
        frame_for(w, (shown.0 as f64, shown.1 as f64))
    } else {
        ((2, 2), Fit::Stretch)
    };
    let mut rate = w.fps.as_ref().map_or(lead.rate, |f| {
        let (n, d) = f
            .exact
            .unwrap_or_else(|| ffskill::decision::exact_rate(f.value));
        (n as u32, d as u32)
    });
    if kind == Kind::Gif && w.fps.is_none() {
        rate = (12, 1);
    }
    let size = if kind == Kind::Gif && w.size.is_none() && size.0 > 480 {
        (480, even(480.0 * size.1 as f64 / size.0 as f64))
    } else {
        size
    };
    // how many frames of the output so many of a source's fill
    let fills = |src: &Source, n: u64| {
        let seconds = src.time(n) / w.speed;
        (seconds * rate.0 as f64 / rate.1 as f64).round().max(1.0) as u64
    };
    let mut parts = vec![];
    let count = sources.len();
    let mut offset = 0.;
    for (k, (i, src)) in w.inputs.iter().zip(sources).enumerate() {
        let ends = (k == 0, k + 1 == count);
        let mut pieces = if kind == Kind::Still || src.still {
            let at = if src.still {
                w.at.or(w.from).unwrap_or(0.0)
            } else {
                moment(w, i, &src)
            };
            if at > src.seconds + 0.05 && !src.still {
                die(format!(
                    "{} is over at {}: there is no picture at {}",
                    i.path,
                    clock(src.seconds),
                    clock(at)
                ));
            }
            let n = src.frame(at).min(src.frame(src.seconds).saturating_sub(1));
            vec![(n, n + 1)]
        } else {
            whole(&src, &stretches(w, i, &src, ends, &mut did))
        };
        if pieces.is_empty() {
            die("nothing is left of the video");
        }
        let mut n: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
        if src.still && kind != Kind::Still {
            // a picture stands for three seconds, or as long as it is asked to
            let long = i
                .only
                .first()
                .map(|o| o.1 - o.0)
                .filter(|l| l.is_finite())
                .unwrap_or(3.0);
            // alone with a sound, as long as the sound is more likely what was meant
            if count == 1
                && i.only.is_empty()
                && let Some(f) = w.audio.as_ref().or(w.music.as_ref())
            {
                // a sound in the place of the picture's own begins later when asked; music does not. Of one that
                // begins earlier only as much is read as the picture is long, and then its first part left out
                let late = if w.audio.is_some() {
                    w.delay.max(0.0)
                } else {
                    0.0
                };
                let sound = Source::any(f).seconds + late;
                let stands = long / w.speed;
                if sound > stands + 0.5 {
                    let ends = [("--from", w.from.is_some()), ("--to", w.to.is_some())];
                    let ends: Vec<&str> = ends.iter().filter(|e| e.1).map(|e| e.0).collect();
                    let without = match ends.is_empty() {
                        true => String::new(),
                        false => format!(" and leave out {}", ends.join(" and ")),
                    };
                    note(format!(
                        "{} stands for {} s and the sound goes on to {}: for all of it write {}@0-{}{without}",
                        i.path,
                        ffskill::py::g((stands * 10.0).round() / 10.0),
                        clock(sound),
                        ffskill::py::shell_quote(&i.path),
                        ffskill::py::g((sound * w.speed).ceil())
                    ));
                }
            }
            n = src.frame(long).max(1);
            pieces = vec![(0, n)];
        }
        let frames = if kind == Kind::Still {
            1
        } else {
            fills(&src, n)
        };
        let source_offset = offset;
        offset += if src.still { src.time(n) } else { src.seconds };
        parts.push(Part {
            source_offset,
            src,
            pieces,
            frames,
            views: vec![],
        });
    }
    let mut overlap = 0;
    if w.crossfade > 0.0 && kind != Kind::Still {
        // the stretches of one input melt into each other like files do
        parts = parts
            .into_iter()
            .flat_map(|p| {
                let one = |piece: &(u64, u64)| Part {
                    pieces: vec![*piece],
                    frames: fills(&p.src, piece.1 - piece.0),
                    ..p.clone()
                };
                p.pieces.iter().map(one).collect::<Vec<_>>()
            })
            .collect();
        overlap = melted(w.crossfade, &parts, rate, &mut did);
    }
    let all: u64 = parts.iter().map(|p| p.frames).sum();
    let frame = Frame {
        width: size.0,
        height: size.1,
        rate,
        frames: all - overlap * (parts.len() as u64 - 1),
    };
    let mut work = Work {
        source_seconds: offset,
        kind,
        output,
        parts,
        frame,
        overlap,
        faces: vec![],
        about: None,
        cues: None,
        caption_clock_mismatch: None,
        tracks: vec![],
        own_tracks: vec![],
        language: None,
        switches: Default::default(),
        caption_reports: vec![],
        keep_picture: false,
        keep_sound: false,
        mono: false,
        did,
    };
    if let Some(path) = &w.speaker_plan {
        if !matches!(work.kind, Kind::Video | Kind::Gif)
            || !pictured
            || w.centre
            || w.focus.is_some()
        {
            die("--speaker-plan needs video and a crop. Use timed --focus positions for overrides");
        }
        if work
            .parts
            .iter()
            .any(|p| matches!(shown_as(w, &p.src, size, Fit::Crop), Shown::All))
        {
            die("--speaker-plan needs a different frame shape, e.g. --frame 9:16");
        }
        work.switches = super::speakers::read(path, w, &work);
        work.did.push(format!(
            "{} views from --speaker-plan {path}",
            work.switches.views.len()
        ));
    }
    for i in 0..work.parts.len() {
        work.parts[i].views = sights(w, &work, i, pictured, fit);
    }
    keep(w, &mut work);
    channels(w, &mut work);
    if w.captions.as_deref() == Some("auto") {
        can_listen(w, &work);
    }
    in_time(w, &work);
    work
}

/// One channel stays one, more than two become two, and that is said.
fn channels(w: &Wish, work: &mut Work) {
    if w.mute || work.keep_sound || !matches!(work.kind, Kind::Video | Kind::Sound) {
        return;
    }
    let laid: Vec<Source> = [&w.audio, &w.music]
        .into_iter()
        .flatten()
        .map(|f| Source::any(f))
        .collect();
    let own = work
        .parts
        .iter()
        .map(|p| &p.src)
        .filter(|_| w.audio.is_none());
    let all: Vec<(&str, i64)> = own
        .chain(&laid)
        .filter(|s| s.sound)
        .map(|s| (s.path.as_str(), s.channels()))
        .collect();
    work.mono = !all.is_empty() && all.iter().all(|s| s.1 == 1);
    let spoken = work.parts.iter().filter(|p| p.src.sound);
    let mut languages: Vec<&str> = spoken
        .map(|p| {
            let said = p.src.meta["audio_streams"][0]["language"].as_str();
            said.filter(|l| !l.is_empty()).unwrap_or("und")
        })
        .collect();
    languages.sort_unstable();
    languages.dedup();
    match languages[..] {
        ["und"] | [] => {}
        [one] if w.audio.is_none() => work.language = Some(one.into()),
        [_] => note("the sound is another file's now: the file no longer says its language"),
        _ => note(format!(
            "the inputs' sound is in several languages ({}): the file does not say one",
            languages.join(", ")
        )),
    }
    if let Some((path, n)) = all.iter().find(|s| s.1 > 2) {
        note(format!(
            "the sound of {path} has {n} channels; what is made has two"
        ));
    }
}

/// How many frames the pieces share, no more than the shortest of them allows.
fn melted(seconds: f64, parts: &[Part], rate: (u32, u32), did: &mut Vec<String>) -> u64 {
    if parts.len() < 2 {
        note("--crossfade: there is only one piece, and nothing for it to melt into");
        return 0;
    }
    let second = rate.0 as f64 / rate.1 as f64;
    let shortest = parts.iter().map(|p| p.frames).min().unwrap_or(1);
    let most = if parts.len() == 2 {
        shortest.saturating_sub(1)
    } else {
        shortest / 2
    };
    let wanted = ((seconds * second).round() as u64).max(1);
    let got = wanted.min(most);
    let long = got as f64 / second;
    if got < wanted {
        note(format!(
            "the shortest piece has no room for a crossfade of {} s: they take {long:.2} s",
            ffskill::py::g(seconds)
        ));
    }
    if got > 0 {
        did.push(format!(
            "{} s crossfades",
            ffskill::py::g((long * 100.0).round() / 100.0)
        ));
    }
    got
}

/// What is wanted at a moment needs that moment to be there.
fn in_time(w: &Wish, work: &Work) {
    let end = work.seconds();
    let late = |what: &str, name: &str, at: f64| {
        die_hint(
            format!(
                "{what} {name:?} begins at {}, and what is made is over at {}",
                clock(at),
                clock(end)
            ),
            "times are those of the finished file, after what is cut out",
        )
    };
    if work.kind != Kind::Still
        && let Some(l) = w.letters.iter().find(|l| l.from >= end)
    {
        late("--text", &l.text, l.from);
    }
    if work.kind != Kind::Still
        && let Some(v) = w.views.iter().find(|v| v.from >= end)
    {
        late("--focus", &v.said, v.from);
    }
    if let Some(g) = w.gains.iter().find(|g| g.1 >= end) {
        late("--gain", &format!("{:+} dB", ffskill::py::g(g.0)), g.1);
    }
    if let Some(c) = w.chapters.iter().find(|c| c.0 >= end) {
        late("--chapters", &c.1, c.0);
    }
}

/// Words that have to be heard need something to hear and something that hears. Said before anything
/// is made, and in a dry run too.
fn can_listen(w: &Wish, work: &Work) {
    if w.audio.is_none() && !work.parts.iter().any(|p| p.src.sound) {
        die_hint(
            "--captions auto writes what is said, and there is no sound here",
            "--captions FILE.srt",
        );
    }
    ffskill::listener::ready();
    if listen::model(None).is_none() {
        die_hint(
            "there is no speech model on this machine yet, so nothing can be written down",
            "ffmpeg-skill setup speech, or --captions FILE.srt",
        );
    }
}

/// Look at the pictures, where a wish needs that: a frame that follows a face, or letters that keep
/// off one.
pub fn look(w: &Wish, work: &Work) -> Looked {
    let frame = (work.frame.width, work.frame.height);
    let mut out = Looked::default();
    for (i, p) in work.parts.iter().enumerate() {
        let begins = work.begins(i);
        let is_cropped = |v: &Sight| matches!(v.shown, Shown::Window(None));
        // where somebody has said what to see there is no face to look for
        let chosen = |v: &Sight| match v.see {
            Some(See::At(f)) => Some(f),
            Some(_) => None,
            None => w.focus,
        };
        let centre = |v: &Sight| w.centre && v.see.is_none();
        let written =
            w.title.is_some() || w.burned() || !w.letters.is_empty() && w.letters_at.is_none();
        let follows = |v: &Sight| is_cropped(v) && !centre(v) && chosen(v).is_none();
        let seen = if (p.views.iter().any(follows) || written || w.old_captions == Old::Cut)
            && w.turn == 0
            && !p.src.still
            && p.src.seconds >= 0.5
            && !st().dry_run
        {
            let cache = Cache::about(&p.src.path, true);
            let stretches = p.stretches();
            match stretches[..] {
                [(at, _)]
                    if work.kind == Kind::Still && !w.burned() && w.old_captions != Old::Cut =>
                {
                    facts::seen_at(&p.src, at, &cache)
                }
                _ => facts::seen(&p.src, &stretches, &cache),
            }
        } else {
            Seen::default()
        };
        let mut clip = p.src.clip.clone();
        clip.shown = turned(w, &p.src);
        // from the source's frames to the output's
        let all: u64 = p.pieces.iter().map(|x| x.1 - x.0).sum();
        let k = p.frames as f64 / all.max(1) as f64;
        let mut windows = vec![];
        for v in &p.views {
            let cropped = is_cropped(v);
            let pieces = p.pieces_of(v.from, v.to);
            let old_captions = match w.old_captions {
                Old::Auto if cropped && w.burned() => Old::Cut,
                Old::Auto => Old::Keep,
                o => o,
            };
            let edit = Edit {
                old_captions,
                look_at: chosen(v).filter(|_| cropped).map_or(vec![], |f| {
                    vec![(0.0, clip.seconds + 1.0, middle(f, clip.shown, frame))]
                }),
                ..Edit::default()
            };
            let nobody = seen.empty();
            let (window, mut faces) = framed(
                &clip,
                &pieces,
                if centre(v) { &nobody } else { &seen },
                &edit,
                frame,
            );
            if !cropped {
                // the whole picture is shown: where it lies in the frame, in parts of that
                let (own, wanted) = (
                    clip.shown.0 as f64 / clip.shown.1 as f64,
                    frame.0 as f64 / frame.1 as f64,
                );
                let (kx, ky) = match v.shown {
                    Shown::All => (1.0, 1.0),
                    _ if own > wanted => (1.0, wanted / own),
                    _ => (own / wanted, 1.0),
                };
                let (dx, dy) = ((1.0 - kx) / 2.0, (1.0 - ky) / 2.0);
                let place = |v: f32, k: f64, d: f64| (v as f64 * k + d) as f32;
                let mut frames = 0;
                faces.clear();
                for (a, b) in &pieces {
                    for l in &seen.looks {
                        let n = p.src.frame(l.t);
                        if *a <= n && n < *b {
                            faces.extend(l.faces.iter().map(|f| {
                                let f = Face {
                                    x: place(f.x, kx, dx),
                                    y: place(f.y, ky, dy),
                                    w: f.w * kx as f32,
                                    h: f.h * ky as f32,
                                    ..f.clone()
                                };
                                (frames + n - a, f)
                            }));
                        }
                    }
                    frames += b - a;
                }
            }
            out.faces.extend(
                faces
                    .into_iter()
                    .map(|(n, f)| (begins + v.from + (n as f64 * k) as u64, f)),
            );
            let old = seen.subtitles().is_some();
            if window.view == WHOLE && (old || w.old_captions == Old::Cut) {
                old_ones(w, old, cropped && window.across && window.part < 0.9999);
            }
            windows.push(cropped.then_some(window));
        }
        out.windows.push(windows);
    }
    let looks = |v: &Sight| matches!(v.shown, Shown::Window(_));
    if (w.focus.is_some() || !w.views.is_empty())
        && !work.parts.iter().any(|p| p.views.iter().any(looks))
    {
        note("--focus: nothing is cropped off here, so there is nothing to choose");
    }
    out
}

/// Subtitles the picture has already are still in the frame: what that means, and what to do.
fn old_ones(w: &Wish, old: bool, cropped: bool) {
    match w.old_captions {
        Old::Keep => {}
        Old::Cut if old => note(
            "--old-captions cut: a frame without the old subtitles would lose too much of the picture, so they are still there",
        ),
        Old::Cut => note("--old-captions cut: no subtitles were found in the picture"),
        Old::Auto if w.burned() => note(
            "the picture has subtitles already, and now it has both: --old-captions cut zooms in until the old ones are outside",
        ),
        Old::Auto if cropped => note(
            "the picture has subtitles already, and this frame may cut them off at its sides: --bars shows all of it, --old-captions cut leaves them out",
        ),
        Old::Auto => {}
    }
}

/// Where the middle of the frame goes, in parts of the way it can move.
fn middle(f: Focus, (sw, sh): (i64, i64), (fw, fh): (u32, u32)) -> f64 {
    let across = fw as f64 / fh as f64 <= sw as f64 / sh as f64;
    match f {
        Focus::Part(x, y) => {
            let (this, other) = if across { (x, y) } else { (y, x) };
            this.unwrap_or_else(|| {
                if other.is_some() {
                    let way = if across {
                        "from left to right"
                    } else {
                        "up and down"
                    };
                    note(format!(
                        "--focus: this frame can only move {way}, so it stands in the middle"
                    ));
                }
                0.5
            })
        }
        Focus::Point(x, y) => {
            let (at, long) = if across { (x, sw) } else { (y, sh) };
            if at > long as f64 {
                die_hint(
                    format!("--focus {x},{y} is outside the picture, which is {sw}x{sh}"),
                    "left, right, 30%, or a point inside it",
                );
            }
            at / long as f64
        }
    }
}

impl Work {
    pub fn settle(&mut self, w: &Wish, looked: Looked) {
        for (p, win) in self.parts.iter_mut().zip(looked.windows) {
            for (v, win) in p.views.iter_mut().zip(win) {
                if win.is_some() {
                    v.shown = Shown::Window(win);
                }
            }
        }
        self.faces = looked.faces;
        say(w, self);
    }
}

/// What is seen of part `i`: the frames of it at which that changes, by the times of `--focus`.
fn sights(w: &Wish, work: &Work, i: usize, pictured: bool, fit: Fit) -> Vec<Sight> {
    let (p, begins) = (&work.parts[i], work.begins(i));
    let shown = |see: Option<See>| match see {
        _ if !pictured => Shown::All,
        None => shown_as(w, &p.src, (work.frame.width, work.frame.height), fit),
        Some(see) => {
            let fit = match (see, fit) {
                (See::All, Fit::Blur) => Fit::Blur,
                (See::All, _) => Fit::Bars,
                _ => Fit::Crop,
            };
            shown_as(w, &p.src, (work.frame.width, work.frame.height), fit)
        }
    };
    // as frames of this part
    let second = work.frame.rate.0 as f64 / work.frame.rate.1 as f64;
    let at = |t: f64| ((t * second).round() as u64).clamp(begins, begins + p.frames) - begins;
    let views = if w.speaker_plan.is_some() {
        &work.switches.views
    } else {
        &w.views
    };
    let views = views
        .iter()
        .filter(|_| pictured && work.kind != Kind::Still);
    let views: Vec<(u64, u64, See)> = views
        .map(|v| (at(v.from), v.to.map_or(p.frames, at), v.see))
        .collect();
    let mut edges: Vec<u64> = views.iter().flat_map(|v| [v.0, v.1]).collect();
    edges.extend([0, p.frames]);
    edges.sort_unstable();
    edges.dedup();
    let mut out: Vec<Sight> = vec![];
    for (from, to) in edges.iter().copied().zip(edges.iter().skip(1).copied()) {
        // where two speak of the same moment the later one is meant
        let on = views.iter().rev().find(|v| v.0 <= from && to <= v.1);
        let see = on.map(|v| v.2);
        match out.last_mut() {
            Some(last) if last.see == see => last.to = to,
            _ => out.push(Sight {
                from,
                to,
                shown: shown(see),
                see,
            }),
        }
    }
    out
}

fn shown_as(w: &Wish, src: &Source, (fw, fh): (u32, u32), fit: Fit) -> Shown {
    let (sw, sh) = turned(w, src);
    let (own, wanted) = (sw as f64 / sh as f64, fw as f64 / fh as f64);
    // 854x480 is 16:9 to everybody
    let same = (own / wanted - 1.0).abs() < 0.01;
    match fit {
        Fit::Crop if w.old_captions == Old::Cut && !src.still => Shown::Window(None),
        _ if same => Shown::All,
        Fit::Stretch => Shown::All,
        Fit::Bars => Shown::Bars,
        Fit::Blur => Shown::Blur,
        Fit::Crop => Shown::Window(None),
    }
}

/// What can be taken over without encoding it again.
fn keep(w: &Wish, work: &mut Work) {
    let whole = work.kind != Kind::Still && work.whole(w);
    let p = &work.parts[0];
    let same_frame = (work.frame.width as i64, work.frame.height as i64) == p.src.shown
        && matches!(
            p.views[..],
            [Sight {
                shown: Shown::All,
                ..
            }]
        );
    work.keep_picture = whole
        && work.kind == Kind::Video
        && same_frame
        && w.turn == 0
        && w.mirror == (false, false)
        && w.fps.is_none()
        && !w.gray
        && !w.lit()
        && !w.burned()
        && w.letters.is_empty()
        && w.title.is_none()
        && w.logo.is_none()
        && w.behind.is_none()
        && w.fade == (0.0, 0.0)
        && w.most_bytes.is_none()
        && w.crf.is_none()
        && w.preset.is_none()
        && !w.smaller
        && !p.src.still
        && out::holds_picture(&work.output, &p.src);
    work.keep_sound = whole
        && matches!(work.kind, Kind::Video | Kind::Sound)
        && p.src.sound
        && !w.mute
        && !w.clean
        && w.delay == 0.0
        && w.gain == 0.0
        && w.gains.is_empty()
        && w.lufs.is_none()
        && w.place.is_none()
        && w.audio.is_none()
        && w.music.is_none()
        && w.fade == (0.0, 0.0)
        && w.most_bytes.is_none()
        && out::holds_sound(&work.output, &p.src);
}

/// That the whole picture is smaller than it was, or bigger, where its shape is the same.
fn smaller((w, h): (f64, f64), (fw, fh): (f64, f64)) -> String {
    let part = w / fw;
    if (part - h / fh).abs() > 0.01 {
        return String::new();
    }
    format!(
        " (the whole picture {} {:.0}% as wide)",
        if part < 1.0 {
            "made smaller,"
        } else {
            "made bigger,"
        },
        part * 100.0
    )
}

/// What was done, in the fewest words that tell it.
fn say(w: &Wish, work: &mut Work) {
    let shown = turned(w, &work.parts[0].src);
    let mut did = std::mem::take(&mut work.did);
    if w.inputs.len() > 1 {
        did.insert(0, format!("joined {} files", w.inputs.len()));
    }
    let f = &work.frame;
    if !matches!(work.kind, Kind::Sound | Kind::Words) && (f.width as i64, f.height as i64) != shown
    {
        let how = match &work.parts[0].views[0].shown {
            Shown::Window(Some(_)) if w.focus.is_some() || work.parts[0].views[0].see.is_some() => {
                ", cropped where --focus says".into()
            }
            Shown::Window(Some(win)) if win.path.with_face > 0 => {
                format!(
                    ", planned face coverage {} of {} samples ({} on the selected track, output faces unchecked){}",
                    win.path.in_frame,
                    win.path.looked,
                    win.path.with_face,
                    win.path.left_out().map_or(String::new(), |side| format!(
                        "; somebody on the {side} is not in it: --focus {side}, or --bars for both"
                    ))
                )
            }
            Shown::Window(Some(win)) if win.part > 0.9999 => String::new(),
            Shown::Window(_) => ", cropped to the middle".to_string(),
            Shown::Bars => ", with bars".into(),
            Shown::Blur => ", with its own picture blurred at the sides".into(),
            Shown::All => String::new(),
        };
        did.push(format!(
            "{}x{} from {}x{}{how}{}",
            f.width,
            f.height,
            shown.0,
            shown.1,
            smaller(
                (f.width as f64, f.height as f64),
                (shown.0 as f64, shown.1 as f64)
            )
        ));
    }
    let one = |p: &Part| p.views.iter().all(|v| matches!(v.shown, Shown::All));
    if !matches!(work.kind, Kind::Sound | Kind::Words | Kind::Still) && !work.parts.iter().all(one)
    {
        for v in &w.views {
            let to = v.to.map_or(String::new(), |t| format!(" to {}", clock(t)));
            did.push(format!("--focus {} from {}{to}", v.said, clock(v.from)));
        }
    }
    let views = work.parts.iter().flat_map(|p| &p.views);
    let views = views.filter_map(|v| match &v.shown {
        Shown::Window(Some(win)) if win.view != WHOLE => Some(win.view),
        _ => None,
    });
    if let Some(v) = views.reduce(|a, b| (a.0.max(b.0), a.1.min(b.1))) {
        did.push(crate::make::left_out(v));
    }
    if w.turn > 0 {
        did.push(format!("turned by {} degrees", w.turn));
    }
    let seen = !matches!(work.kind, Kind::Sound | Kind::Words);
    for (asked, what) in [
        (w.mirror.0, "left and right changed places"),
        (w.mirror.1, "upside down"),
        (w.gray, "black and white"),
    ] {
        if asked && seen {
            did.push(what.into());
        }
    }
    if let Some(src) = work.parts.first().map(|p| &p.src)
        && w.fps.is_some()
        && !src.still
        && src.rate != work.frame.rate
        && matches!(work.kind, Kind::Video | Kind::Gif)
    {
        let (to, from) = (work.frame.rate, src.rate);
        let said =
            |r: (u32, u32)| ffskill::py::g((r.0 as f64 / r.1 as f64 * 1000.0).round() / 1000.0);
        did.push(format!(
            "{} pictures a second from {}",
            said(to),
            said(from)
        ));
    }
    if w.mute && work.kind == Kind::Video && work.parts.iter().any(|p| p.src.sound) {
        did.push("without sound".into());
    }
    if w.speed != 1.0 {
        did.push(format!("{}x speed", ffskill::py::g(w.speed)));
    }
    if w.lit() && !matches!(work.kind, Kind::Sound | Kind::Words) {
        let by = |v: f64, more: &str, less: &str| {
            let part = (v * 100.0).round();
            (part != 0.0).then(|| {
                format!(
                    "{:.0}% {}",
                    part.abs(),
                    if part > 0.0 { more } else { less }
                )
            })
        };
        let all = [
            by(w.brightness, "brighter", "darker"),
            by(w.contrast - 1.0, "more contrast", "less contrast"),
            by(w.saturation - 1.0, "more colour", "less colour"),
        ];
        did.push(all.into_iter().flatten().collect::<Vec<_>>().join(", "));
    }
    work.did = did;
}

#[cfg(test)]
mod tests {
    use super::Timing;

    #[test]
    fn repeated_source_words_have_separate_positions_after_a_speed_change() {
        let timing = Timing {
            stretches: vec![(2.0, 3.0), (0.0, 1.0), (2.0, 3.0)],
            begins: 0.5,
            speed: 2.0,
        };
        assert_eq!(
            timing.went(2.25, 2.5).collect::<Vec<_>>(),
            [(0.625, 0.75), (1.625, 1.75)]
        );
        assert_eq!(timing.went(1.0, 2.0).count(), 0);
    }

    #[test]
    fn a_cue_crossing_a_crossfade_is_one_interval() {
        let part = |start, begins| Timing {
            stretches: vec![(start, start + 2.0)],
            begins,
            speed: 1.0,
        };
        let parts = [part(0.0, 0.0), part(3.0, 1.5)];
        assert_eq!(Timing::across(&parts, 1.25, 4.0), [(1.25, 2.5)]);
        assert!(Timing::across(&parts, 2.0, 3.0).is_empty());
        let parts = [part(0., 0.), part(2., 1.)];
        for end in [2.5, 2.8] {
            assert_eq!(Timing::across(&parts, 1.5, end), [(1., 2.)]);
        }
    }
}
