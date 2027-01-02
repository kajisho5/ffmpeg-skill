//! The answer: what comes out, second by second, and what somebody would want to know before he runs it.

use super::command::Command;
use super::read::{Read, Run, Shape, Slip, Small, What};
use super::run::Made;
use super::stand::Stands;
use super::tried::Tried;
use editing::parts::clock;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// `0:10.00`: hundredths are enough to tell one picture from the next.
fn at(t: f64) -> String {
    let long = clock((t.max(0.0) * 100.0).round() / 100.0);
    long[..long.len() - 1].to_string()
}

fn span(a: f64, b: f64) -> String {
    format!("{}-{}", at(a), at(b))
}

fn times(speed: f64) -> String {
    let v = speed.abs();
    // the last picture is shown a little longer or shorter: 1.97 is 2
    let even = (v * 10.0).round() / 10.0;
    let near = (v - even).abs() < 0.02 * v;
    format!(
        "{}",
        if near {
            even
        } else {
            (v * 100.0).round() / 100.0
        }
    )
}

/// Louder or quieter by so many decibels, where it is worth a word.
fn level(loud: f64) -> Option<String> {
    let db = 20.0 * loud.max(1e-6).log10();
    match db {
        d if d <= -1.0 => Some(format!("{:.0} dB quieter than it is", -d)),
        d if d >= 1.0 => Some(format!("{d:.0} dB louder than it is")),
        _ => None,
    }
}

impl Run {
    fn still(&self) -> bool {
        (self.end - self.start).abs() < 0.02 && self.long() >= 0.2
    }

    fn told(&self, s: &Stands) -> String {
        let What::Source(i) = self.what else {
            return match self.what {
                What::Black => "black".into(),
                _ => "a fade or a mix".into(),
            };
        };
        let one = &s.all[i];
        if one.still.is_some() {
            return one.name.clone();
        }
        if self.still() || self.count == 1 {
            return match self.count {
                1 => format!("one picture of {} at {}", one.name, at(self.start)),
                _ => format!("{} stands still at {}", one.name, at(self.start)),
            };
        }
        let speed = self.speed();
        let how = match speed {
            v if v < 0.0 && (v + 1.0).abs() < 0.03 => ", backwards".into(),
            v if v < 0.0 => format!(", backwards, {}x", times(v)),
            v if (v - 1.0).abs() < 0.03 => String::new(),
            v => format!(", {}x", times(v)),
        };
        format!("{} {}{how}", one.name, span(self.start, self.end))
    }
}

/// Where something small is, as somebody would say it.
fn place(p: (f64, f64, f64, f64)) -> String {
    let third = |v: f64| match v {
        v if v < 0.38 => 0,
        v if v > 0.62 => 2,
        _ => 1,
    };
    let across = ["left", "", "right"][third((p.0 + p.2) / 2.0)];
    let down = ["upper", "", "lower"][third((p.1 + p.3) / 2.0)];
    match (down, across) {
        ("", "") => "in the middle".into(),
        ("", a) => format!("at the {a}"),
        ("upper", "") => "at the top".into(),
        (_, "") => "at the bottom".into(),
        (d, a) => format!("{d} {a}"),
    }
}

impl Small {
    fn told(&self, s: &Stands) -> String {
        let one = &s.all[self.source];
        let share = (self.place.2 - self.place.0) * (self.place.3 - self.place.1) * 100.0;
        format!(
            "{} {}, on {:.0} % of the picture",
            one.name,
            place(self.place),
            share.max(1.0)
        )
    }
}

/// Which part of a source is seen, in its own pixels, and what lies beside it.
fn part(h: &Shape, whole: (u32, u32), alone: bool) -> String {
    let mut said = vec![];
    let px = |v: f64, of: u32| (v * of as f64).round() as u32;
    let [l, t, r, b] = h.part;
    if r - l < 0.985 || b - t < 0.985 {
        said.push(format!(
            "about {}x{} of it from {},{}",
            px(r - l, whole.0),
            px(b - t, whole.1),
            px(l, whole.0),
            px(t, whole.1)
        ));
    }
    let [l, t, r, b] = h.on;
    match (r - l < 0.97, b - t < 0.97, alone) {
        (false, false, _) => {}
        (true, false, true) => said.push("bars on the left and right".into()),
        (false, true, true) => said.push("bars above and below".into()),
        _ => {
            let share = (r - l) * (b - t) * 100.0;
            let on = place((l, t, r, b));
            said.push(format!("{on}, on {share:.0} % of the picture"));
        }
    }
    let turn = [
        "",
        "turned clockwise",
        "upside down",
        "turned anticlockwise",
    ];
    if h.turns > 0 {
        said.push(turn[h.turns as usize % 4].into());
    }
    if h.mirrored {
        said.push("mirrored".into());
    }
    said.iter().map(|s| format!("; {s}")).collect()
}

/// How much wider it is shown than it is: 1 where nothing is squeezed.
fn wider(h: &Shape, whole: (u32, u32), sar: f64, size: (u32, u32), pixel: f64) -> f64 {
    let (w, high) = (size.0 as f64, size.1 as f64);
    let (own_w, own_h) = (whole.0 as f64, whole.1 as f64);
    // so many pixels of the picture for one of the source, along its width and along its height
    match h.turns % 2 {
        1 => (h.all.0 * high / own_w) / (h.all.1 * w * pixel / own_h) / sar,
        _ => (h.all.0 * w * pixel / own_w) / (h.all.1 * high / own_h) / sar,
    }
}

/// What one file of the command turns out to be.
pub struct Told {
    pub head: String,
    pub lines: Vec<(String, String)>,
    /// What is likely not meant.
    pub mind: Vec<String>,
    /// The smallest shifts that were noticed when it was spoilt on purpose, and what was not.
    pub noticed: Option<String>,
    pub missed: Option<String>,
    pub json: Value,
}

impl Told {
    /// With how fine the proof sees here.
    pub fn with(mut self, tried: Option<Tried>) -> Told {
        if let Some(t) = &tried {
            (self.noticed, self.missed) = t.told();
        }
        self.json["would_notice"] = json!(tried.map(|t| {
            let sound = json!(t.sound.map(round));
            json!({"picture_shift": t.picture.map(round), "sound_shift": sound, "sound_belongs_to_picture": t.pair})
        }));
        self
    }
}

/// The stretch in which the sound is furthest from the picture it belongs to.
fn worst(r: &Read) -> Option<&Slip> {
    r.slips
        .iter()
        .max_by(|a, b| a.by.abs().total_cmp(&b.by.abs()))
}

/// The least that is worth a word: a picture, and never less than what a codec puts in front of a sound.
pub fn least(r: &Read) -> f64 {
    let step = (r.to - r.from) / r.pictures.max(1) as f64;
    (0.9 * step).max(0.03)
}

/// The sound beside the picture it belongs to, stretch by stretch: one stretch may be wrong and the others right.
fn apart(r: &Read) -> Vec<String> {
    let how = |by: f64| match by {
        by if by > 0.0 => format!("{by:.2} s behind"),
        by => format!("{:.2} s ahead of", -by),
    };
    let wrong: Vec<&Slip> = r.slips.iter().filter(|s| s.by.abs() > s.loose).collect();
    let Some(first) = wrong.first() else {
        return vec![];
    };
    if wrong.len() == r.slips.len()
        && wrong
            .iter()
            .all(|s| (s.by - first.by).abs() <= s.loose.max(first.loose))
    {
        let how = how(first.by);
        return vec![format!("the sound is {how} the picture it belongs to")];
    }
    let mut said: Vec<String> = wrong
        .iter()
        .take(4)
        .map(|s| {
            let (when, how) = (span(s.from, s.to), how(s.by));
            format!("{when}: the sound is {how} the picture it belongs to")
        })
        .collect();
    if wrong.len() > 4 {
        said.push(format!("... and so in {} more stretches", wrong.len() - 4));
    }
    said
}

/// What takes a part out by what is seen or heard: its name, and whether it takes from the picture and from the
/// sound. On a double it takes nothing, so what it would take is not known.
const TAKES_OUT: [(&str, bool, bool); 8] = [
    ("silenceremove", false, true),
    ("select by scene", true, false),
    ("mpdecimate", true, false),
    ("thumbnail", true, false),
    ("--no-pauses", true, true),
    ("--no-ums", true, true),
    ("--trim", true, true),
    ("--sentences", true, true),
];

/// The names of those that are in the command: from the picture, from the sound.
fn takers(left_out: &[String]) -> (Vec<&'static str>, Vec<&'static str>) {
    let named = |n: &str| {
        left_out
            .iter()
            .any(|l| l.split(" goes by").next() == Some(n))
    };
    let here = || TAKES_OUT.iter().filter(|t| named(t.0));
    (
        here().filter(|t| t.1).map(|t| t.0).collect(),
        here().filter(|t| t.2).map(|t| t.0).collect(),
    )
}

/// What came out: its size with the shape of a pixel, what is seen and heard in it, and where on the picture.
type Came<'a> = (
    Option<((u32, u32), f64)>,
    &'a Read,
    &'a [BTreeMap<usize, Shape>],
);

pub fn one(
    c: &Command,
    nth: usize,
    m: &Made,
    (size, r, shapes): Came<'_>,
    s: &Stands,
    left_out: &[String],
) -> Told {
    let (cut_seen, cut_heard) = takers(left_out);
    let less = |by: &[&str]| match by.is_empty() {
        true => String::new(),
        false => format!(", less what {} takes out", by.join(" and ")),
    };
    let out = &c.outputs[nth];
    let (size, pixel) = (size.map(|s| s.0), size.map_or(1.0, |s| s.1));
    // the source a stretch is of, with its shape
    let of = |k: usize| -> Option<(usize, &Shape)> {
        let What::Source(i) = r.seen.get(k)?.what else {
            return None;
        };
        Some((i, shapes.get(k)?.get(&i)?))
    };
    let mut mind: Vec<String> = vec![];
    let sound_to = r
        .heard
        .as_ref()
        .and_then(|h| h.iter().map(|h| h.to).max_by(f64::total_cmp))
        .unwrap_or(0.0);
    let long = r.to.max(sound_to);
    let endless = m.cap.is_some_and(|c| long >= c - 1.0);
    let mut head = vec![match (r.pictures, endless) {
        (1, _) => "one picture".to_string(),
        (_, true) => "it has no end".into(),
        // the longer of the two says how long it is: known only where nothing is taken out of it
        _ if (r.to >= long - 0.04 && r.pictures > 0 && cut_seen.is_empty())
            || (sound_to >= long - 0.04 && cut_heard.is_empty()) =>
        {
            format!("{long:.2} s")
        }
        _ => format!("at most {long:.2} s"),
    }];
    head.extend(size.map(|(w, h)| format!("{w}x{h}")));
    if r.pictures > 1 {
        head.push(format!("{} pictures", r.pictures));
    }
    if r.heard.is_none() && r.pictures > 1 {
        head.push("no sound".into());
    }
    let mut lines = vec![];
    if r.pictures > 0 && r.from > 0.04 {
        lines.push((span(0.0, r.from), "nothing is shown yet".to_string()));
    }
    let list = |what: &str, told: Vec<(String, String)>, lines: &mut Vec<(String, String)>| {
        const MOST: usize = 12;
        let more = told.len().saturating_sub(MOST);
        for (when, t) in told.into_iter().take(MOST) {
            lines.push((when, format!("{what}{t}")));
        }
        if more > 0 {
            lines.push((String::new(), format!("... and {more} more like these")));
        }
    };
    let when = |a: f64, b: f64| match r.pictures {
        1 => String::new(),
        _ => span(a, b),
    };
    let seen = r.seen.iter().enumerate().map(|(k, x)| {
        let alone = r.small.iter().all(|o| o.to <= x.from || o.from >= x.to);
        let more = of(k).map_or(String::new(), |(i, h)| part(h, s.all[i].size, alone));
        (when(x.from, x.to), x.told(s) + &more + &less(&cut_seen))
    });
    list("", seen.collect(), &mut lines);
    let small = r.small.iter().map(|x| (when(x.from, x.to), x.told(s)));
    list("on it: ", small.collect(), &mut lines);
    let heard = r.heard.iter().flatten().map(|x| {
        let loud = match x.what {
            What::Source(i) => r.loud.get(&i).copied().and_then(level),
            _ => None,
        };
        let loud = loud.map_or(String::new(), |l| format!(", {l}"));
        let less = less(&cut_heard);
        (span(x.from, x.to), format!("{}{loud}{less}", x.told(s)))
    });
    list("sound: ", heard.collect(), &mut lines);
    if r.heard.as_ref().is_some_and(Vec::is_empty) {
        lines.push((String::new(), "sound: silent".into()));
    }

    // ---- what is likely not meant ----
    if r.pictures == 0 && r.heard.is_none() {
        mind.push(
            "nothing comes out: what is asked for lies behind the end, or nothing is chosen".into(),
        );
    }
    if endless {
        mind.push("an input goes on for ever: -shortest or -t has to end it".into());
    }
    let mut squeezed: Vec<usize> = vec![];
    for k in 0..r.seen.len() {
        let (Some((i, h)), Some(size)) = (of(k), size) else {
            continue;
        };
        let one = &s.all[i];
        let as_stored = wider(h, one.size, one.sar, size, 1.0);
        let shown = wider(h, one.size, one.sar, size, pixel);
        let off = |v: f64| !(0.97..1.03).contains(&v);
        if squeezed.contains(&i) || !off(as_stored) {
            continue;
        }
        squeezed.push(i);
        let how = match as_stored {
            v if v < 1.0 => format!("only {:.0} % as wide as it should be", 100.0 * v),
            v => format!("{:.0} % as wide as it should be", 100.0 * v),
        };
        mind.push(match off(shown) {
            true => format!("{} is squeezed: {how}; crop or pad it to the shape, then scale", one.name),
            // its pixels are not square, and a player that knows it shows it right
            false => format!(
                "{} is {how}, and the file says that its pixels are not square: players that do not read that \
                 show it squeezed; crop or pad it to the shape, then scale",
                one.name
            ),
        });
    }
    let words = |name: &str| {
        let mut all = c.all.iter().chain(&out.opts);
        all.any(|o| o.value().contains(name))
    };
    // atrim is not trim
    let alone = |name: &str| {
        let mut all = c.all.iter().chain(&out.opts);
        all.any(|o| {
            let text = o.value();
            let mut found = text.match_indices(name);
            found.any(|(i, _)| !text[..i].ends_with(|c: char| c.is_ascii_alphabetic()))
        })
    };
    let waits = r.from > 0.1
        || r.seen
            .first()
            .is_some_and(|x| x.still() && r.seen.len() > 1);
    let waits_on_trim = waits && alone("trim=") && !alone("setpts");
    if waits_on_trim {
        mind.push(
            "trim keeps the times of the source: with setpts=PTS-STARTPTS behind it the picture starts at once \
             (asetpts=PTS-STARTPTS behind atrim)"
                .into(),
        );
    }
    // moved on purpose, or late in the source already
    let meant = c.inputs.iter().any(|i| i.has("itsoffset")) || words("PTS+") || {
        let at = r.seen.first().map(|x| x.what);
        matches!(at, Some(What::Source(i))
            if s.all[i].pictures.as_ref().and_then(|p| p.at.first()).is_some_and(|at| *at > 0.1))
    };
    let heard_from = r.heard.as_ref().and_then(|h| h.first()).map(|h| h.from);
    if r.from > 0.1 && !waits_on_trim && !meant && heard_from.is_some_and(|h| h < r.from - 0.1) {
        let why = match m.copied {
            true => {
                "copied pictures can only start at a key picture, its sound anywhere; without -c copy they start together"
            }
            false => "many players stay black or start late",
        };
        mind.push(format!(
            "nothing is shown for the first {:.2} s, while its sound runs: {why}",
            r.from
        ));
    }
    let to_sound = ["mp3", "m4a", "aac", "flac", "ogg", "opus", "wav"].contains(
        &out.path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_lowercase()
            .as_str(),
    );
    if r.pictures == 1 && sound_to > 1.0 && !to_sound && !words("attached_pic") {
        mind.push(format!(
            "there is one single picture for {sound_to:.2} s of sound, and many players show nothing: -loop 1 in front of \
             a still and -shortest at the end make it stay"
        ));
    }
    // a file that holds a sound alone does not say when it starts
    if r.pictures == 0
        && heard_from.is_some_and(|h| h < 0.05)
        && let [i] = c.inputs.as_slice()
        && let Some(by) = i.get("itsoffset")
        && editing::edit::time(by).is_some_and(|t| t > 0.05)
    {
        mind.push(format!(
            "-itsoffset {by} is lost: a file with a sound alone starts at once; -af adelay={by}s:all=1 puts silence in front"
        ));
    }
    for f in c.inputs.iter().filter(|f| f.get("f") == Some("concat")) {
        let Ok(all) = super::run::listed(f) else {
            continue;
        };
        let stands = || {
            all.iter()
                .filter_map(|(p, _)| Some(&s.all[*s.by_path.get(p)?]))
        };
        let two = |v: Vec<u32>| v.iter().find(|x| **x != v[0]).map(|x| (v[0], *x));
        if let Some((one, two)) = two(stands().filter_map(|s| s.rate).collect()) {
            mind.push(format!(
                "the files of the list have {one} and {two} samples a second, and all are played as the first: too \
                 quick, too slow or not at all; write them with the same -ar first"
            ));
        }
        if m.copied
            && let Some((one, two)) = two(stands().filter_map(|s| s.clock).collect())
        {
            mind.push(format!(
                "the pictures of the list are counted in 1/{one} s and in 1/{two} s, and all are copied as the first: \
                 too quick or too slow; write them with the same -r and -video_track_timescale first"
            ));
        }
    }
    let held = r.seen.iter().find(|x| {
        let film = matches!(x.what, What::Source(i) if s.all[i].still.is_none());
        film && x.still() && x.long() > 0.5
    });
    if let Some(x) = held.filter(|_| c.inputs.iter().any(|i| i.has("itsoffset"))) {
        mind.push(format!(
            "the picture stands still from {} to {}: side by side or on top of each other, all wait for the one that \
             -itsoffset makes late; tpad=start_duration=3 in its chain puts black in front of it instead",
            at(x.from),
            at(x.to)
        ));
    }
    let rate = out.get("r").and_then(|r| r.parse::<f64>().ok());
    for f in c.inputs.iter().filter(|f| f.path.contains('%')) {
        if !f.has("framerate")
            && !f.has("r")
            && let Some(r) = rate.filter(|r| *r < 25.0)
        {
            mind.push(format!(
                "numbered pictures go in as 25 a second, and -r {r} behind -i leaves most of them out: -framerate {r} in \
                 front of -i shows every one"
            ));
        }
    }
    if let Some(x) = held.filter(|_| alone("zoompan=")) {
        mind.push(format!(
            "the picture stands still from {} to {}: zoompan makes d pictures out of every single one, and a video \
             wants d=1",
            at(x.from),
            at(x.to)
        ));
    }
    // a small picture and its sound
    for x in r.small.iter().filter(|x| x.to - x.from > 0.5) {
        let own = |h: &&Run| h.what == What::Source(x.source) && (h.speed() - 1.0).abs() < 0.03;
        let seen_too = r.seen.iter().any(|y| y.what == What::Source(x.source));
        let sounds: Vec<f64> = r
            .heard
            .iter()
            .flatten()
            .filter(own)
            .map(|h| h.from - h.start)
            .collect();
        let picture = x.from - x.start;
        let by = sounds
            .iter()
            .map(|h| h - picture)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()));
        if let Some(by) = by.filter(|by| by.abs() > 0.1 && !seen_too) {
            let how = if by > 0.0 { "after" } else { "before" };
            mind.push(format!(
                "the sound of {} comes {:.2} s {how} its picture",
                s.all[x.source].name,
                by.abs()
            ));
        }
    }
    if m.copied
        && let Some(asked) = c.inputs.first().and_then(|i| i.get("ss"))
        && let Some(asked) = editing::edit::time(asked)
        && let Some(first) = r.seen.first()
        && asked - first.start > 0.05
        && matches!(first.what, What::Source(_))
    {
        mind.push(format!(
            "copied pictures can only start at a key picture: it starts at {}, not at {}; without -c copy it \
             starts where it should",
            at(first.start),
            at(asked)
        ));
    }
    if m.copied && r.hidden > 0.05 {
        mind.push(format!(
            "copying starts at a key picture: {:.2} s in front of it are in the file and hidden, and some players \
             show them; without -c copy they are not there",
            r.hidden
        ));
    }
    if !endless {
        mind.extend(apart(r));
    }
    // taken out of one and not of the other. A picture that goes leaves its time empty, unless they are counted anew
    let anew = ["setpts=N", "setpts='N", "setpts=\"N"]
        .iter()
        .any(|n| words(n));
    let one_sided = |by: &[&str], other: &[&str]| -> Vec<String> {
        let alone = by.iter().filter(|n| !other.contains(n));
        alone.map(|n| n.to_string()).collect()
    };
    for (from, stays, by) in [
        ("sound", "picture", one_sided(&cut_heard, &cut_seen)),
        (
            "picture",
            "sound",
            one_sided(if anew { &cut_seen } else { &[] }, &cut_heard),
        ),
    ] {
        if !by.is_empty() && !r.slips.is_empty() {
            mind.push(format!(
                "what {} takes out of the {from} stays in the {stays}: behind the first such place they are apart",
                by.join(" and ")
            ));
        }
    }
    // the same second is seen and heard at another speed
    let parts = r
        .seen
        .iter()
        .filter(|x| !x.still() && x.long() > 0.5)
        .find_map(|x| {
            let own = |h: &&Run| h.what == x.what && h.from < x.to - 0.3 && h.to > x.from + 0.3;
            let h = r.heard.iter().flatten().find(own)?;
            // a picture more at the end of a short stretch is no drift
            let apart = x.long() * (1.0 - x.speed() / h.speed()).abs();
            ((h.speed() - x.speed()).abs() > 0.03 && apart > 0.1).then(|| (x.speed(), h.speed()))
        });
    if let Some((a, b)) = parts {
        mind.push(format!(
            "the picture runs at {}x and its sound at {}x: they drift apart",
            times(a),
            times(b)
        ));
    }
    if r.pictures > 1 && r.heard.is_some() && !endless {
        let d = sound_to - r.to;
        // a source whose own sound is longer or shorter than its picture may keep it so
        let last = r
            .heard
            .iter()
            .flatten()
            .max_by(|a, b| a.to.total_cmp(&b.to));
        let own = r.seen.last().zip(last);
        let own = own.and_then(|(a, b)| {
            let What::Source(i) = a.what else {
                return None;
            };
            let (p, t) = (s.all[i].pictures.as_ref()?, s.all[i].sounds.first()?);
            (a.what == b.what).then(|| (t.at + t.long - p.end) / b.speed().abs().max(0.05))
        });
        if own.is_some_and(|own| own.abs() > 0.15 && (own - d).abs() < 0.1) {
            // as it was
        } else if d > 0.15 {
            mind.push(format!(
                "the sound goes on for {d:.2} s after the last picture"
            ));
        } else if d < -0.15 && sound_to > 0.0 {
            mind.push(format!("the last {:.2} s have no sound", -d));
        }
    }
    let quiet = r.loud.values().any(|l| *l < 0.8);
    if quiet && words("amix") && !words("normalize=0") {
        mind.push(
            "amix makes every sound quieter: normalize=0 leaves them as loud as they are".into(),
        );
    }
    // what goes in and does not come out
    if c.outputs.len() == 1 {
        for f in &c.inputs {
            let Some(i) = s
                .by_path
                .get(&f.path)
                .copied()
                .filter(|i| !s.all[*i].itself)
            else {
                continue;
            };
            let me = What::Source(i);
            let shown =
                r.seen.iter().any(|x| x.what == me) || r.small.iter().any(|x| x.source == i);
            let sings = r.loud.contains_key(&i);
            // the cover of a sound is no part of what runs
            let cover = s.all[i].still.is_some() && words("attached_pic");
            if !shown && !sings && !cover {
                mind.push(format!("{} is not in it", s.all[i].name));
            } else if shown
                && !sings
                && !s.all[i].sounds.is_empty()
                && !out.has("an")
                && r.heard.is_some()
            {
                mind.push(format!("the sound of {} is not in it", s.all[i].name));
            }
        }
    }
    let run = |x: &Run| {
        let mut v = json!({"from": round(x.from), "to": round(x.to)});
        match x.what {
            What::Source(i) => {
                v["file"] = json!(s.all[i].name);
                if s.all[i].still.is_none() {
                    v["file_from"] = json!(round(x.start));
                    v["file_to"] = json!(round(x.end));
                    v["speed"] = json!((x.speed() * 100.0).round() / 100.0);
                }
            }
            What::Black => v["shows"] = json!("black"),
            What::Mixed => v["shows"] = json!("a fade or a mix"),
        }
        v
    };
    let json = json!({
        "output": m.path,
        "seconds": round(long),
        "ends": !endless,
        "width": size.map(|s| s.0),
        "height": size.map(|s| s.1),
        "pictures": r.pictures,
        "seen": r.seen.iter().enumerate().map(|(k, x)| {
            let mut v = run(x);
            if let Some((_, h)) = of(k) {
                v["part"] = json!(h.part.map(round));
                v["on"] = json!(h.on.map(round));
                v["turned"] = json!(h.turns as u32 * 90);
                v["mirrored"] = json!(h.mirrored);
            }
            v
        }).collect::<Vec<_>>(),
        "on_it": r.small.iter().map(|x| json!({
            "file": s.all[x.source].name, "from": round(x.from), "to": round(x.to), "place": place(x.place),
            "box": [round(x.place.0), round(x.place.1), round(x.place.2), round(x.place.3)],
        })).collect::<Vec<_>>(),
        "heard": r.heard.as_ref().map(|h| h.iter().map(run).collect::<Vec<_>>()),
        "gain_db": r.loud.iter().map(|(i, l)| {
            (s.all[*i].name.clone(), json!((200.0 * l.max(1e-6).log10()).round() / 10.0))
        }).collect::<serde_json::Map<_, _>>(),
        "at_most": head[0].starts_with("at most"),
        "seen_less": cut_seen,
        "heard_less": cut_heard,
        "sound_behind_picture": worst(r).map(|s| round(s.by)),
        "sound_behind_picture_by_stretch": r.slips.iter().map(|s| {
            json!({"from": round(s.from), "to": round(s.to), "seconds": round(s.by)})
        }).collect::<Vec<_>>(),
        "mind": mind.clone(),
    });
    Told {
        head: format!("{}: {}", m.path, head.join(", ")),
        lines,
        mind,
        noticed: None,
        missed: None,
        json,
    }
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
