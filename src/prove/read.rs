//! What came out, read off the colours and the tones: which second of which file is seen and heard when.

use super::stand::Stands;
use ffskill::runner::{ffmpeg_base, ffprobe_quiet, limit_for, run_quiet, stream_child};
use senses::double::{Ear, HEARD, HEARD_RATE, VOICES, on_map};
use std::collections::BTreeMap;

/// A picture is looked at in so many places.
pub const WIDE: usize = 32;
pub const HIGH: usize = 18;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// One of the sources, by its place in the list.
    Source(usize),
    Black,
    /// No colour of a double: a fade, a mix, letters over all of it.
    Mixed,
}

/// Something that is seen or heard without a break, at one speed.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub what: What,
    /// Seconds of what comes out.
    pub from: f64,
    pub to: f64,
    /// ... and of the source.
    pub start: f64,
    pub end: f64,
    /// How many pictures say so.
    pub count: usize,
}

impl Run {
    pub fn long(&self) -> f64 {
        self.to - self.from
    }

    pub fn speed(&self) -> f64 {
        (self.end - self.start) / self.long().max(1e-6)
    }
}

/// Something small on the picture: where it is, from 0 to 1, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Small {
    pub source: usize,
    pub from: f64,
    pub to: f64,
    pub start: f64,
    pub place: (f64, f64, f64, f64),
}

/// How far the sound is behind the picture it belongs to, in seconds, in one stretch of the picture.
#[derive(Clone, Debug)]
pub struct Slip {
    pub from: f64,
    pub to: f64,
    pub by: f64,
    /// So much may be off by itself.
    pub loose: f64,
}

#[derive(Default)]
pub struct Read {
    /// When the first picture is shown and the last one ends.
    pub from: f64,
    pub to: f64,
    pub pictures: usize,
    pub seen: Vec<Run>,
    pub small: Vec<Small>,
    /// None where there is no sound at all.
    pub heard: Option<Vec<Run>>,
    /// Times as loud as it was, for every source that is heard.
    pub loud: BTreeMap<usize, f64>,
    /// Where picture and sound of one source run side by side.
    pub slips: Vec<Slip>,
    /// Seconds in front of the first picture that are in the file and hidden.
    pub hidden: f64,
}

/// One moment: when, which source, which second of it.
#[derive(Clone, Copy, Debug)]
struct Point {
    at: f64,
    what: What,
    of: f64,
}

/// For every source its places on the picture, each with the number of the picture it shows there.
type Places = BTreeMap<usize, Vec<(usize, usize)>>;

/// A source that is seen beside the main one: which, when, which second of it, and in which places: left, top,
/// right, bottom.
type Beside = (usize, f64, f64, (usize, usize, usize, usize));

/// What a picture shows in the middle of each of its places.
fn see(piece: &[u8], s: &Stands) -> (What, usize, Places) {
    let n = WIDE * HIGH;
    let (mut black, mut by) = (0, Places::new());
    for i in 0..n {
        let c = [piece[i], piece[n + i], piece[2 * n + i]];
        if c[0] <= 18 && c[1].abs_diff(128) <= 2 && c[2].abs_diff(128) <= 2 {
            black += 1;
        } else if let Some((who, which)) = s.colours.read(c).and_then(|k| s.whose(k)) {
            by.entry(who).or_default().push((i, which));
        }
    }
    // of two that are as large the first one counts
    let most = by.iter().rev().max_by_key(|b| b.1.len());
    match most {
        Some((who, places)) if places.len() * 20 >= n && places.len() * 4 > black => {
            let mut count = BTreeMap::<usize, usize>::new();
            for p in places {
                *count.entry(p.1).or_default() += 1;
            }
            let which = count.iter().max_by_key(|c| c.1).map_or(0, |c| *c.0);
            (What::Source(*who), which, by)
        }
        _ if black * 2 > n => (What::Black, 0, by),
        _ => (What::Mixed, 0, by),
    }
}

/// The straight lines that follow the points to within `near`: Douglas and Peucker's way.
fn lines(p: &[Point], near: f64, out: &mut Vec<usize>, from: usize, to: usize) {
    if to <= from + 1 {
        return;
    }
    let (a, b) = (p[from], p[to]);
    let along = (b.of - a.of) / (b.at - a.at).max(1e-9);
    let off = |i: usize| (p[i].of - a.of - along * (p[i].at - a.at)).abs();
    let far = (from + 1..to).max_by(|x, y| off(*x).total_cmp(&off(*y)));
    if let Some(i) = far.filter(|i| off(*i) > near) {
        lines(p, near, out, from, i);
        out.push(i);
        lines(p, near, out, i, to);
    }
}

/// Points into runs. `step` is what one source moves on from one to the next as a rule, `end` when the last
/// one is over.
fn runs(p: &[Point], step: &dyn Fn(What) -> f64, end: f64) -> Vec<Run> {
    let mut cuts = vec![0];
    for i in 1..p.len() {
        let moved = |i: usize| match (i, p.get(i)) {
            (1.., Some(b)) if b.what == p[i - 1].what => Some(b.of - p[i - 1].of),
            _ => None,
        };
        let one = step(p[i].what);
        let on = match (p[i].what, moved(i)) {
            (_, None) => false,
            (What::Source(_), Some(v)) => {
                let like = |o: Option<f64>| o.is_some_and(|o| (o - v).abs() <= 2.0 * one);
                v.abs() <= 3.5 * one || like(moved(i - 1)) || like(moved(i + 1))
            }
            _ => true,
        };
        if !on {
            cuts.push(i);
        }
    }
    cuts.push(p.len());
    let mut all: Vec<Run> = vec![];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a == b {
            continue;
        }
        let one = step(p[a].what);
        let mut bends = vec![a];
        if matches!(p[a].what, What::Source(_)) {
            lines(p, (5.0 * one).max(0.06), &mut bends, a, b - 1);
        }
        bends.push(b);
        // a bend after bend is a speed that changes, not many speeds
        if bends.len() > 6 {
            bends = vec![a, b];
        }
        for w in bends.windows(2) {
            let (a, b) = (w[0], w[1]);
            let to = p.get(b).map_or(end, |n| n.at);
            let last = p[b - 1];
            // it goes on for the time the last one is shown
            let speed = match b - a {
                1 => 0.0,
                _ => (last.of - p[a].of) / (last.at - p[a].at).max(1e-9),
            };
            all.push(Run {
                what: p[a].what,
                from: p[a].at,
                to,
                start: p[a].of,
                end: last.of + speed * (to - last.at),
                count: b - a,
            });
        }
    }
    all
}

/// Single pictures in a row that belong to nothing are a mix. One alone is one: somebody cut beside it.
fn settled(all: Vec<Run>, total: usize) -> Vec<Run> {
    let lone = |r: &Run| r.count <= 2 && !matches!(r.what, What::Black);
    let odd: Vec<bool> = (0..all.len())
        .map(|i| {
            let beside = i > 0 && lone(&all[i - 1]) || all.get(i + 1).is_some_and(lone);
            lone(&all[i]) && beside && total > 4
        })
        .collect();
    let mut out: Vec<Run> = vec![];
    for (mut r, odd) in all.into_iter().zip(odd) {
        if odd {
            r.what = What::Mixed;
        }
        match out.last_mut() {
            Some(l) if l.what == r.what && !matches!(r.what, What::Source(_)) => {
                (l.to, l.count) = (r.to, l.count + r.count)
            }
            _ => out.push(r),
        }
    }
    out
}

/// When each picture is shown, and how many seconds are hidden in front of the first.
///
/// Time is counted from the 0 of the file, for the pictures and for the sound: what starts later than that starts late.
fn times(file: &str) -> (Vec<f64>, f64) {
    let ask = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,flags",
        "-of",
        "csv=p=0",
        file,
    ];
    let said = ffprobe_quiet(&ask).map_or(String::new(), |o| o.stdout);
    let all = said.lines().filter_map(|l| {
        let (t, how) = l.split_once(',')?;
        Some((t.parse::<f64>().ok()?, how.contains('D')))
    });
    let (hidden, shown): (Vec<_>, Vec<_>) = all.partition(|p| p.1);
    let mut at: Vec<f64> = shown.iter().map(|p| p.0).collect();
    at.sort_by(f64::total_cmp);
    let first = at.first().copied().unwrap_or(0.0);
    let before = hidden.iter().map(|p| p.0).fold(first, f64::min);
    (at, first - before)
}

/// Which streams the file has, and how long each is.
fn has(file: &str) -> (bool, bool) {
    let ask = [
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type",
        "-of",
        "csv=p=0",
        file,
    ];
    let said = ffprobe_quiet(&ask).map_or(String::new(), |o| o.stdout);
    (said.contains("video"), said.contains("audio"))
}

/// How long one picture of a source is told apart from the next: as long as it is shown, times those that share a number.
fn stands_for(s: &Stands, w: What) -> Option<f64> {
    let What::Source(i) = w else {
        return None;
    };
    let p = s.all[i].pictures.as_ref()?;
    Some((p.end - p.at.first()?) / p.at.len() as f64 * s.per as f64)
}

/// A file that holds nothing but sound, one packet after the other, does not say when it starts: it starts at once.
fn bare(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or("").to_lowercase();
    ["mp3", "wav", "aac", "flac"].contains(&end.as_str())
}

/// `name`: what the command calls it.
pub fn read(file: &str, name: &str, s: &Stands) -> Read {
    let mut out = Read::default();
    let (video, audio) = has(file);
    let mut points: Vec<Point> = vec![];
    if video {
        let (at, hidden) = times(file);
        out.hidden = hidden;
        let look = format!("scale={WIDE}:{HIGH}:flags=neighbor,format=yuv444p");
        let mut cmd = ffmpeg_base();
        cmd.extend(["-i", file, "-map", "0:v:0", "-vf", &look].map(String::from));
        cmd.extend(["-fps_mode", "passthrough", "-f", "rawvideo", "-"].map(String::from));
        let mut small: Vec<Beside> = vec![];
        let mut i = 0;
        stream_child(&cmd, 3 * WIDE * HIGH, limit_for(&cmd), |piece| {
            let Some(at) = at.get(i).copied() else {
                return false;
            };
            i += 1;
            let (what, which, by) = see(&piece, s);
            let second = |who: usize, which: usize| {
                let p = s.all[who].pictures.as_ref();
                p.and_then(|p| p.at.get(which)).copied().unwrap_or(0.0)
            };
            let of = match what {
                What::Source(who) => second(who, which),
                _ => 0.0,
            };
            points.push(Point { at, what, of });
            for (who, places) in by {
                if What::Source(who) == what || places.len() < 2 {
                    continue;
                }
                let xs = || places.iter().map(|p| p.0 % WIDE);
                let ys = || places.iter().map(|p| p.0 / WIDE);
                let place = (
                    xs().min().unwrap_or(0),
                    ys().min().unwrap_or(0),
                    xs().max().unwrap_or(0) + 1,
                    ys().max().unwrap_or(0) + 1,
                );
                small.push((who, at, second(who, places[places.len() / 2].1), place));
            }
            true
        });
        let usual = match points.len() {
            0 | 1 => 0.04,
            n => (points[n - 1].at - points[0].at) / (n - 1) as f64,
        };
        out.pictures = points.len();
        out.from = points.first().map_or(0.0, |p| p.at);
        out.to = points.last().map_or(0.0, |p| p.at + usual);
        let step = |w: What| match w {
            What::Source(_) => stands_for(s, w).unwrap_or(usual),
            _ => 0.0,
        };
        out.seen = settled(runs(&points, &step, out.to), points.len());
        out.small = gathered(small, usual);
    }
    if audio {
        let heard = hear(file, bare(name), s, &mut out);
        // Where picture and sound come from the same file, they should come from the same second.
        // A picture of the source stands for as long as it is shown. Where each is shown once and forwards that is
        // the same in what comes out; where some are left out, doubled or run backwards it is one more or less.
        let each = (out.to - out.from) / out.pictures.max(1) as f64;
        let loose = |r: &Run| {
            let own = stands_for(s, r.what).unwrap_or(each);
            let as_it_was = (r.speed() - 1.0).abs() < 0.01 && (own - each).abs() < 0.05 * own;
            match as_it_was {
                true => (0.9 * each).max(0.03),
                false => (each + own).max(0.03),
            }
        };
        let mut slips = vec![];
        for r in out.seen.iter().filter(|r| r.count > 4) {
            let mut here: Vec<(f64, f64)> = vec![];
            for h in heard.iter().filter(|h| h.what == r.what) {
                if h.at >= r.from + 0.1 && h.at <= r.to - 0.1 {
                    let seen = r.start + (h.at - r.from) * r.speed();
                    // what runs backwards is behind where it shows an earlier second
                    here.push((
                        h.at,
                        (seen - h.of) / r.speed().abs().max(0.05) * r.speed().signum(),
                    ));
                }
            }
            // only where both run on side by side
            let ends = here.first().zip(here.last());
            if here.len() >= 4 && ends.is_some_and(|(a, b)| (a.1 - b.1).abs() < 0.1) {
                let mut by: Vec<f64> = here.iter().map(|h| h.1).collect();
                by.sort_by(f64::total_cmp);
                slips.push(Slip {
                    from: r.from,
                    to: r.to,
                    by: by[by.len() / 2],
                    loose: loose(r),
                });
            }
        }
        out.slips = slips;
    }
    out
}

/// Which part of a source is seen, and where on the picture. All of it goes from 0 to 1, the source as it is
/// shown when nobody touches it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Left, top, right, bottom.
    pub part: [f64; 4],
    pub on: [f64; 4],
    /// Quarter turns clockwise it was given, and whether left is right.
    pub turns: u8,
    pub mirrored: bool,
    /// How large all of the source would be on the picture: along its width, along its height.
    pub all: (f64, f64),
}

/// The plane through these points: v = a + b x + c y.
fn plane(p: &[[f64; 4]], k: usize) -> Option<(f64, f64, f64)> {
    let n = p.len() as f64;
    let mean = |i: usize| p.iter().map(|q| q[i]).sum::<f64>() / n;
    let (mx, my, mv) = (mean(0), mean(1), mean(k));
    let (mut xx, mut yy, mut xy, mut xv, mut yv) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for q in p {
        let (x, y, v) = (q[0] - mx, q[1] - my, q[k] - mv);
        xx += x * x;
        yy += y * y;
        xy += x * y;
        xv += x * v;
        yv += y * v;
    }
    let d = xx * yy - xy * xy;
    if d < 1e-9 {
        return None;
    }
    let (b, c) = ((xv * yy - yv * xy) / d, (yv * xx - xv * xy) / d);
    Some((mv - b * mx - c * my, b, c))
}

/// Points of the picture, each with the place of the source it shows, into a shape.
fn shape(points: &[[f64; 4]]) -> Option<Shape> {
    if points.len() < 6 {
        return None;
    }
    let ((a, b, c), (d, e, f)) = (plane(points, 2)?, plane(points, 3)?);
    let lying = c.abs() > b.abs();
    // along the width of the picture, and along its height
    let (x, y) = if lying {
        ((d, e), (a, c))
    } else {
        ((a, b), (d, f))
    };
    if x.1.abs() < 0.02 || y.1.abs() < 0.02 {
        return None;
    }
    // what of the source is seen between the edges, and where on the picture its own edges are
    let of = |(at, by): (f64, f64)| {
        let (p, q) = (at.clamp(0.0, 1.0), (at + by).clamp(0.0, 1.0));
        let (s, t) = (-at / by, (1.0 - at) / by);
        let (s, t) = (s.min(t).max(0.0), s.max(t).min(1.0));
        ((p.min(q), p.max(q)), (s, t))
    };
    let ((px, ox), (py, oy)) = (of(x), of(y));
    let (pw, ph) = if lying { (py, px) } else { (px, py) };
    let (turns, mirrored) = match (lying, x.1 > 0.0, y.1 > 0.0) {
        (false, true, true) => (0, false),
        (false, false, false) => (2, false),
        (false, false, true) => (0, true),
        (false, true, false) => (2, true),
        (true, false, true) => (1, false),
        (true, true, false) => (3, false),
        (true, true, true) => (1, true),
        (true, false, false) => (3, true),
    };
    let (w, h) = (1.0 / x.1.abs(), 1.0 / y.1.abs());
    Some(Shape {
        part: [pw.0, ph.0, pw.1, ph.1],
        on: [ox.0, oy.0, ox.1, oy.1],
        turns,
        mirrored,
        all: if lying { (h, w) } else { (w, h) },
    })
}

/// At each of these moments: which part of every source is seen, and where.
pub fn shapes(file: &str, s: &Stands, moments: &[f64]) -> Vec<BTreeMap<usize, Shape>> {
    let mut out = vec![BTreeMap::new(); moments.len()];
    let (at, _) = times(file);
    let wanted: BTreeMap<usize, Vec<usize>> = {
        let mut w = BTreeMap::<usize, Vec<usize>>::new();
        for (k, m) in moments.iter().enumerate() {
            let i = at.partition_point(|t| *t <= m + 1e-4).saturating_sub(1);
            w.entry(i).or_default().push(k);
        }
        w
    };
    let look = format!("scale={WIDE}:{HIGH}:flags=neighbor,format=yuv444p");
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i", file, "-map", "0:v:0", "-vf", &look].map(String::from));
    cmd.extend(["-fps_mode", "passthrough", "-f", "rawvideo", "-"].map(String::from));
    let (mut i, n) = (0, WIDE * HIGH);
    let last = wanted.keys().next_back().copied().unwrap_or(0);
    stream_child(&cmd, 3 * n, limit_for(&cmd), |piece| {
        if let Some(who) = wanted.get(&i) {
            let mut by = BTreeMap::<usize, Vec<[f64; 4]>>::new();
            for k in 0..n {
                let Some((map, x, y)) = on_map([piece[k], piece[n + k], piece[2 * n + k]]) else {
                    continue;
                };
                let own = |s: &super::stand::Stand| s.places.as_ref().is_some_and(|p| p.1 == map);
                let Some(who) = s.all.iter().position(own) else {
                    continue;
                };
                let (x, y) = match s.all[who].turns {
                    1 => (1.0 - y, x),
                    2 => (1.0 - x, 1.0 - y),
                    3 => (y, 1.0 - x),
                    _ => (x, y),
                };
                let place = |k: usize, of: usize| (k as f64 + 0.5) / of as f64;
                by.entry(who).or_default().push([
                    place(k % WIDE, WIDE),
                    place(k / WIDE, HIGH),
                    x,
                    y,
                ]);
            }
            let found: BTreeMap<usize, Shape> = by
                .into_iter()
                .filter_map(|(w, p)| Some((w, shape(&p)?)))
                .collect();
            for k in who {
                out[*k] = found.clone();
            }
        }
        i += 1;
        i <= last
    });
    out
}

/// Small things on the picture, from one picture to the next.
fn gathered(all: Vec<Beside>, usual: f64) -> Vec<Small> {
    let mut out: Vec<(Small, usize)> = vec![];
    let (w, h) = (WIDE as f64, HIGH as f64);
    for (source, at, of, p) in all {
        let place = (
            p.0 as f64 / w,
            p.1 as f64 / h,
            p.2 as f64 / w,
            p.3 as f64 / h,
        );
        let open = out
            .iter_mut()
            .rev()
            .find(|(s, _)| s.source == source && at - s.to < 3.0 * usual);
        match open {
            Some((s, n)) => (s.to, *n) = (at + usual, *n + 1),
            None => out.push((
                Small {
                    source,
                    from: at,
                    to: at + usual,
                    start: of,
                    place,
                },
                1,
            )),
        }
    }
    // one or two pictures are a colour that was taken for a number
    out.into_iter()
        .filter(|(_, n)| *n > 2)
        .map(|(s, _)| s)
        .collect()
}

/// Listen every twentieth of a second.
const HOP: usize = HEARD_RATE as usize / 20;

fn hear(file: &str, bare: bool, s: &Stands, out: &mut Read) -> Vec<Point> {
    let mut cmd = ffmpeg_base();
    let even = "aresample=async=1:first_pts=0";
    if !bare {
        cmd.push("-copyts".into());
    }
    cmd.extend(["-i", file, "-map", "0:a:0", "-af", even].map(String::from));
    cmd.extend(["-ac", "1", "-ar"].map(String::from));
    cmd.push(HEARD_RATE.to_string());
    // as whole numbers the channels are not added up past the loudest one
    cmd.extend(["-f", "s16le", "-"].map(String::from));
    // half of what is listened to at once in front, so that the first moment is heard too
    let mut sound = vec![0f32; HEARD / 2];
    stream_child(&cmd, 2 * HOP, limit_for(&cmd), |piece| {
        let one = |b: &[u8; 2]| i16::from_le_bytes(*b) as f32 / 32768.0;
        sound.extend(piece.as_chunks::<2>().0.iter().map(one));
        true
    });
    let long = (sound.len() - HEARD / 2) as f64 / HEARD_RATE as f64;
    sound.extend([0.0; HEARD]);
    let mut tapes = [0.0; VOICES];
    let sung = || {
        let each = s.all.iter().enumerate();
        each.flat_map(|(i, s)| s.sounds.iter().map(move |o| (i, o)))
    };
    for (_, o) in sung() {
        tapes[o.voice.voice] = o.voice.tape;
    }
    let ear = Ear::new(tapes);
    let (mut points, mut loud) = (vec![], BTreeMap::<usize, Vec<f64>>::new());
    let mut lanes: BTreeMap<usize, Vec<Point>> = BTreeMap::new();
    for k in 0..(long * 20.0).ceil() as usize {
        let at = k as f64 / 20.0;
        let mut here: BTreeMap<usize, (Point, f64)> = BTreeMap::new();
        for h in ear.read(&sound[k * HOP..k * HOP + HEARD]) {
            let from = sung().find(|(_, o)| {
                o.voice.voice == h.voice
                    && (o.from - 0.05..o.from + o.long + 0.05).contains(&h.tape)
            });
            let Some((i, o)) = from else {
                continue;
            };
            let p = Point {
                at,
                what: What::Source(i),
                of: h.tape - o.from + o.at,
            };
            // where one part ends and the next begins both are heard: the louder one counts
            if here.get(&i).is_none_or(|o| o.1 < h.loud) {
                here.insert(i, (p, h.loud));
            }
        }
        for (i, (p, l)) in here {
            points.push(p);
            loud.entry(i).or_default().push(l);
            lanes.entry(i).or_default().push(p);
        }
    }
    for (i, mut l) in loud {
        l.sort_by(f64::total_cmp);
        out.loud.insert(i, l[l.len() / 2]);
    }
    let mut heard = vec![];
    for lane in lanes.into_values() {
        heard.extend(parted(&lane, long));
    }
    heard.sort_by(|a: &Run, b| a.from.total_cmp(&b.from).then(a.to.total_cmp(&b.to)));
    out.heard = Some(heard);
    if out.pictures == 0 {
        out.to = long;
    }
    points
}

/// One source in the sound: where it is heard and where it is not.
fn parted(lane: &[Point], long: f64) -> Vec<Run> {
    let mut all = vec![];
    let mut from = 0;
    for i in 1..=lane.len() {
        if i < lane.len() && lane[i].at - lane[i - 1].at < 0.25 {
            continue;
        }
        let end = (lane[i - 1].at + 0.05).min(long);
        all.extend(runs(&lane[from..i], &|_| 0.05, end));
        from = i;
    }
    all.retain(|r| r.count > 2);
    for r in &mut all {
        // at an end only half of what is listened to is there: how it runs is told by what lies between
        let own = |p: &&Point| p.what == r.what && p.at >= r.from + 0.09 && p.at <= r.to - 0.14;
        let mut inside = lane.iter().filter(own);
        if let Some(a) = inside.next()
            && let Some(b) = inside.next_back()
        {
            let speed = (b.of - a.of) / (b.at - a.at).max(1e-9);
            if r.from <= 0.1 {
                r.from = 0.0;
            }
            if long - r.to <= 0.1 {
                r.to = long;
            }
            r.start = a.of - (a.at - r.from) * speed;
            r.end = b.of + (r.to - b.at) * speed;
        }
    }
    all
}

/// How large the picture is before it is looked at, and how wide a pixel is against its height, from what
/// ffmpeg says about its scaler.
pub fn size(log: &str, scaler: &str) -> Option<((u32, u32), f64)> {
    let to = format!("-> w:{WIDE} h:{HIGH} ");
    let mut lines = log.lines().rev().filter(|l| l.contains(&to));
    let line = lines.find(|l| l.contains(scaler))?;
    let of = |k: &str| {
        let at = line.find(k)? + k.len();
        let n: String = line[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        n.parse().ok()
    };
    let sar = line.split(" sar:").nth(1).and_then(|s| {
        let (a, b) = s.split_whitespace().next()?.split_once('/')?;
        let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
        (a > 0.0 && b > 0.0).then_some(a / b)
    });
    Some(((of(" w:")?, of(" h:")?), sar.unwrap_or(1.0)))
}

/// Pictures as large as they are, for a file that was written whole.
pub fn whole_size(file: &str) -> Option<((u32, u32), f64)> {
    let mut cmd = vec![ffskill::runner::require_tool("ffprobe")];
    let ask = "-v error -select_streams v:0 -show_entries stream=width,height,sample_aspect_ratio -of csv=p=0";
    cmd.extend(ask.split(' ').map(String::from));
    cmd.push(file.into());
    let said = run_quiet(cmd).stdout;
    let mut all = said.trim().split(',');
    let (w, h) = (all.next()?.parse().ok()?, all.next()?.parse().ok()?);
    let sar = all.next().and_then(|s| {
        let (a, b) = s.split_once(':')?;
        let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
        (a > 0.0 && b > 0.0).then_some(a / b)
    });
    Some(((w, h), sar.unwrap_or(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(all: &[(f64, f64, f64)]) -> Vec<Point> {
        // from, seconds long, speed: 30 pictures a second, one after the other
        let (mut out, mut at) = (vec![], 0.0);
        for (from, long, speed) in all {
            for k in 0..(long * 30.0).round() as usize {
                let t = k as f64 / 30.0;
                // the picture that is shown then, not the moment itself
                let of = ((from + t * speed) * 30.0 + 0.01).floor() / 30.0;
                out.push(Point {
                    at,
                    what: What::Source(0),
                    of,
                });
                at += 1.0 / 30.0;
            }
        }
        out
    }

    fn told(all: &[(f64, f64, f64)]) -> Vec<(i64, i64, i64, i64)> {
        let p = points(all);
        let end = p.len() as f64 / 30.0;
        let r = settled(runs(&p, &|_| 1.0 / 30.0, end), p.len());
        let t = |v: f64| (v * 10.0).round() as i64;
        r.iter()
            .map(|r| (t(r.from), t(r.to), t(r.start), t(r.end)))
            .collect()
    }

    #[test]
    fn a_shape_says_what_is_seen_and_where() {
        let look = |of: &dyn Fn(f64, f64) -> (f64, f64)| {
            let mut p = vec![];
            for k in 0..WIDE * HIGH {
                let (x, y) = (
                    (k % WIDE) as f64 / WIDE as f64 + 0.5 / WIDE as f64,
                    (k / WIDE) as f64 / HIGH as f64 + 0.5 / HIGH as f64,
                );
                let (a, b) = of(x, y);
                if (0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b) {
                    let step = |v: f64| (v * 80.0).round() / 80.0;
                    p.push([x, y, step(a), step(b)]);
                }
            }
            let s = shape(&p).unwrap();
            let r = |v: f64| (v * 100.0).round() as i64;
            (s.part.map(r), s.on.map(r), s.turns, s.mirrored)
        };
        // all of it; the middle third; bars above and below; turned; mirrored
        let whole = [0, 0, 100, 100];
        assert_eq!(look(&|x, y| (x, y)), (whole, whole, 0, false));
        let third = look(&|x, y| (0.34 + 0.32 * x, y));
        assert_eq!((third.0, third.1), ([34, 0, 66, 100], whole));
        let bars = look(&|x, y| (x, (y - 0.25) * 2.0));
        assert_eq!((bars.0, bars.1), (whole, [0, 25, 100, 75]));
        assert_eq!(look(&|x, y| (y, 1.0 - x)), (whole, whole, 1, false));
        assert_eq!(look(&|x, y| (1.0 - x, y)), (whole, whole, 0, true));
    }

    #[test]
    fn cuts_speeds_and_stills_are_told_apart() {
        assert_eq!(told(&[(1.0, 2.0, 1.0)]), [(0, 20, 10, 30)]);
        assert_eq!(
            told(&[(1.0, 2.0, 1.0), (7.0, 1.0, 1.0)]),
            [(0, 20, 10, 30), (20, 30, 70, 80)]
        );
        // it stands still first, then it runs
        assert_eq!(
            told(&[(4.0, 3.0, 0.0), (4.0, 2.0, 1.0)]),
            [(0, 30, 40, 40), (30, 50, 40, 60)]
        );
        // twice as fast after two seconds, then a tenth as fast, then back
        assert_eq!(told(&[(0.0, 4.0, 2.0)]), [(0, 40, 0, 80)]);
        assert_eq!(told(&[(0.0, 8.0, 0.1)]), [(0, 80, 0, 8)]);
        assert_eq!(told(&[(9.0, 3.0, -1.0)]), [(0, 30, 90, 60)]);
        assert_eq!(
            told(&[(0.0, 2.0, 1.0), (2.0, 2.0, 3.0)]),
            [(0, 20, 0, 20), (20, 40, 20, 80)]
        );
    }
}
