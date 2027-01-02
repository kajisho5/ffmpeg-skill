//! Where an emoji's picture goes. The text keeps a gap for it, and libass, which sets the text, is asked
//! where that gap came to be: the same lines are drawn once with each gap filled by a colour of its own
//! and everything else unseen. So the picture stands in its place in any font and either direction.

use crate::captions::EMOJI_SENTINEL;
use crate::decision::escape_filter_path;
use crate::runner::{make_temp_dir, remove_temp_dir};
use crate::state::st;
use std::io::{Read, Seek, SeekFrom};
use std::process::{Command, Stdio};

/// A colour for each gap of one picture: every part full or nothing, so that the soft edge of one is
/// not taken for another.
const COLOURS: [(bool, bool, bool); 7] = [
    (true, false, false),
    (false, true, false),
    (false, false, true),
    (true, true, false),
    (true, false, true),
    (false, true, true),
    (true, true, true),
];
/// More than this many pixels across is measured on a smaller picture.
const WIDEST: i64 = 1920;
/// How far the middle of an emoji is above the line the letters stand on, in parts of their em.
const MIDDLE: f64 = 0.37;

/// How much of libass's font size a face's own em is. libass sets a face by the height of its box
/// (the ascent and descent Windows gives it), and that differs: 0.86 for DejaVu Sans, 0.69 for
/// Noto Sans CJK.
pub fn em_share(file: Option<&str>) -> f64 {
    const USUAL: f64 = 0.86;
    let share = file.and_then(box_of).map_or(USUAL, |(em, high)| em / high);
    if (0.3..=1.5).contains(&share) {
        share
    } else {
        USUAL
    }
}

/// A font file's em and the height of its box, in its own units.
fn box_of(file: &str) -> Option<(f64, f64)> {
    let mut f = std::fs::File::open(file).ok()?;
    let mut read = |at: u64, n: usize| -> Option<Vec<u8>> {
        let mut out = vec![0; n];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut out).ok()?;
        Some(out)
    };
    let u16_at = |b: &[u8], i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    let u32_at = |b: &[u8], i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let head = read(0, 16)?;
    let start = if &head[..4] == b"ttcf" {
        u64::from(u32_at(&head, 12))
    } else {
        0
    };
    let tables = u16_at(&read(start, 12)?, 4) as usize;
    let list = read(start + 12, tables.min(256) * 16)?;
    let table = |name: &[u8; 4]| {
        let mut rows = list.as_chunks::<16>().0.iter();
        rows.find(|r| &r[..4] == name)
            .map(|r| u64::from(u32_at(r, 8)))
    };
    let em = u16_at(&read(table(b"head")? + 18, 2)?, 0);
    let high = |up: i16, down: i16| f64::from(up) + f64::from(down);
    let windows = table(b"OS/2")
        .and_then(|at| read(at + 74, 4))
        .map(|b| high(u16_at(&b, 0) as i16, u16_at(&b, 2) as i16));
    let mut sideways = || {
        let b = read(table(b"hhea")? + 4, 4)?;
        Some(high(u16_at(&b, 0) as i16, -(u16_at(&b, 2) as i16)))
    };
    let high = match windows.filter(|h| *h != 0.0) {
        Some(h) => h,
        None => sideways()?,
    };
    (em > 0 && high > 0.0).then_some((f64::from(em), high))
}

/// One line of drawn text, or a few, with gaps for pictures.
pub struct Held {
    /// What libass sets the text by: its place, its size and its words, a sentinel at each gap.
    pub text: String,
    /// The style it is in.
    pub style: String,
    /// The pictures of the gaps, in the order of the text.
    pub pictures: Vec<String>,
    /// Where they were reckoned to go, for a run that does not ask: the left edge and the top.
    pub reckoned: Vec<(f64, f64)>,
    /// How large a picture is, and the em of the letters beside it, in pixels.
    pub side: i64,
    pub em: f64,
    pub start: f64,
    pub end: f64,
    pub fades: (f64, f64),
    /// A line that slides sideways: the expression of its left edge, and that edge at rest.
    pub slides: Option<(String, f64)>,
    /// A line that comes up from below: from how far, and in how many seconds.
    pub rises: Option<(f64, f64)>,
}

/// The subtitle script the text is in, and how libass is called for it.
pub struct Script<'a> {
    /// Its lines up to the first event.
    pub head: &'a [String],
    pub frame: (i64, i64),
    pub fonts_dir: Option<&'a str>,
    pub shaping: bool,
}

/// A gap as libass left it: its edges, and the line its letters stand on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gap {
    left: f64,
    right: f64,
    foot: f64,
}

/// The text of `held` with the gaps `first..first + 7` filled, each in its colour.
fn filled(held: &Held, first: usize) -> String {
    let w = held.side;
    let mut out = String::from("{\\alpha&HFF&}");
    let mut n = 0usize;
    for c in held.text.chars() {
        if c != EMOJI_SENTINEL {
            out.push(c);
            continue;
        }
        let seen = n.checked_sub(first).and_then(|i| COLOURS.get(i));
        let bar = format!("\\p1}}m 0 0 l {w} 0 {w} 4 0 4");
        match seen {
            Some((r, g, b)) => {
                let part = |on: &bool| if *on { "FF" } else { "00" };
                let colour = format!("{}{}{}", part(b), part(g), part(r));
                // karaoke draws what is not sung yet in the second colour
                out += &format!(
                    "{{\\1a&H00&\\2a&H00&\\1c&H{colour}&\\2c&H{colour}&{bar}{{\\p0\\1a&HFF&\\2a&HFF&}}\u{200b}"
                );
            }
            None => out += &format!("{{{bar}{{\\p0}}\u{200b}"),
        }
        n += 1;
    }
    out
}

/// Where the filled gaps of one drawn picture are.
fn read(picture: &[u8], wide: usize) -> [Option<Gap>; 7] {
    let mut boxes = [(usize::MAX, 0usize, 0usize); 7];
    for (y, row) in picture.chunks_exact(wide * 3).enumerate() {
        if row.iter().all(|v| *v < 128) {
            continue;
        }
        for (x, p) in row.as_chunks::<3>().0.iter().enumerate() {
            let on = (p[0] >= 128, p[1] >= 128, p[2] >= 128);
            if let Some(i) = COLOURS.iter().position(|c| *c == on) {
                let b = &mut boxes[i];
                *b = (b.0.min(x), b.1.max(x + 1), b.2.max(y + 1));
            }
        }
    }
    boxes.map(|(left, right, foot)| {
        (right > 0).then_some(Gap {
            left: left as f64,
            right: right as f64,
            foot: foot as f64,
        })
    })
}

/// The gaps of each text, as libass sets it; None where it could not be asked.
fn find(all: &[Held], script: &Script) -> Option<Vec<Vec<Option<Gap>>>> {
    let shots: Vec<(usize, usize)> = all
        .iter()
        .enumerate()
        .flat_map(|(i, h)| {
            (0..h.pictures.len())
                .step_by(COLOURS.len())
                .map(move |g| (i, g))
        })
        .collect();
    let mut found: Vec<Vec<Option<Gap>>> =
        all.iter().map(|h| vec![None; h.pictures.len()]).collect();
    let (w, h) = script.frame;
    let k = (WIDEST as f64 / w.max(h) as f64).min(1.0);
    let (sw, sh) = (
        ((w as f64 * k).round() as usize).max(2),
        ((h as f64 * k).round() as usize).max(2),
    );
    let mut lines = script.head.to_vec();
    let stamp = |s: usize| format!("{}:{:02}:{:02}.00", s / 3600, s / 60 % 60, s % 60);
    for (n, (i, first)) in shots.iter().enumerate() {
        lines.push(format!(
            "Dialogue: 0,{},{},{},,0,0,0,,{}",
            stamp(n),
            stamp(n + 1),
            all[*i].style,
            filled(&all[*i], *first)
        ));
    }
    let exe = crate::runner::which("ffmpeg")?;
    let dir = make_temp_dir("ffmpeg-skill-emoji-");
    let ass = crate::os::path_join(&dir, "gaps.ass");
    let draw = || -> Option<()> {
        crate::files::own(&ass, format!("\u{feff}{}\n", lines.join("\n"))).ok()?;
        let mut filter = format!("ass=filename={}", escape_filter_path(&ass));
        if script.shaping {
            filter += ":shaping=complex";
        }
        if let Some(d) = script.fonts_dir {
            filter += &format!(":fontsdir={}", escape_filter_path(d));
        }
        let mut cmd = Command::new(exe);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"])
            .args(["-f", "lavfi", "-i"])
            .arg(format!(
                "color=c=black:s={sw}x{sh}:r=1:d={},format=rgb24",
                shots.len()
            ))
            .args(["-vf", &filter, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]);
        let mut child = crate::sandbox::confined(cmd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut pipe = child.stdout.take()?;
        let mut picture = vec![0u8; sw * sh * 3];
        for (i, first) in &shots {
            if pipe.read_exact(&mut picture).is_err() {
                break;
            }
            for (slot, gap) in found[*i][*first..].iter_mut().zip(read(&picture, sw)) {
                *slot = gap.map(|g| Gap {
                    left: g.left / k,
                    right: g.right / k,
                    foot: g.foot / k,
                });
            }
        }
        drop(pipe);
        child.wait().ok()?.success().then_some(())
    };
    let drawn = draw();
    remove_temp_dir(&dir);
    drawn.map(|()| found)
}

/// The pictures of `all` in their places. A dry run asks nobody and gives the reckoned ones.
pub fn laid(all: &[Held], script: &Script) -> Vec<Layer> {
    let asks = !st().dry_run && all.iter().any(|h| !h.pictures.is_empty());
    let found = if asks { find(all, script) } else { None };
    let mut layers: Vec<Layer> = Vec::new();
    for (i, h) in all.iter().enumerate() {
        let side = h.side as f64;
        for (j, asset) in h.pictures.iter().enumerate() {
            let gap = found.as_ref().and_then(|f| f[i][j]);
            let (x, y) = gap.map_or(h.reckoned[j], |g| {
                (
                    (g.left + g.right - side) / 2.0,
                    g.foot - MIDDLE * h.em - side / 2.0,
                )
            });
            let on =
                |v: f64, room: i64| v.min((room - h.side) as f64).max(0.0).round_ties_even() as i64;
            let y = on(y, script.frame.1);
            let layer = Layer {
                asset: asset.clone(),
                size: h.side,
                x: match &h.slides {
                    Some((path, rest)) => At::Moves(format!("({path})+{:.0}", x - rest)),
                    None => At::Rest(on(x, script.frame.0)),
                },
                y: match h.rises {
                    Some((from, within)) => At::Moves(format!(
                        "{y}+{from:.0}*max(0,1-(t-{:.3})/{within})",
                        h.start
                    )),
                    None => At::Rest(y),
                },
                start: crate::round_to(h.start, 3),
                end: crate::round_to(h.end, 3),
                fade_in: h.fades.0,
                fade_out: h.fades.1,
            };
            layers.push(layer);
        }
    }
    layers
}

/// One picture on the frame: which, how large, where, from when to when, and its fades.
#[derive(Clone)]
pub struct Layer {
    asset: String,
    size: i64,
    x: At,
    y: At,
    start: f64,
    end: f64,
    fade_in: f64,
    fade_out: f64,
}

/// A place in pixels, or an expression of the time.
#[derive(Clone)]
enum At {
    Rest(i64),
    Moves(String),
}

impl std::fmt::Display for At {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            At::Rest(v) => write!(f, "{v}"),
            At::Moves(v) => write!(f, "'{v}'"),
        }
    }
}

/// Seconds as whole milliseconds, as `{:.3f}` writes them.
fn ms(v: f64) -> i64 {
    (crate::round_to(v, 3) * 1000.0).round() as i64
}

type Group = (String, i64, i64, i64, Option<(i64, i64)>);

impl Layer {
    /// Layers that share one input and its fades.
    fn group(&self) -> Group {
        let fades = (ms(self.fade_in), ms(self.fade_out));
        let window = (fades != (0, 0)).then(|| (ms(self.start), ms(self.end)));
        (self.asset.clone(), self.size, fades.0, fades.1, window)
    }
}

/// How the layers are put on the picture.
pub struct Onto<'a> {
    pub base: &'a str,
    pub out: &'a str,
    pub first_input: usize,
    pub to_yuv: &'a str,
    pub base_chain: &'a str,
    pub overlay_opts: &'a str,
}

/// emoji_filter_chain(plan, ...): the chains, and the inputs they read.
pub fn filter_chain(layers: &[Layer], onto: &Onto) -> (Vec<String>, Vec<Vec<String>>) {
    if layers.is_empty() {
        return (vec![], vec![]);
    }
    let mut groups: Vec<Group> = Vec::new();
    for l in layers {
        if !groups.contains(&l.group()) {
            groups.push(l.group());
        }
    }
    let mut chains = Vec::new();
    let mut inputs = Vec::new();
    for (k, group) in groups.iter().enumerate() {
        let (asset, size, fade_in, fade_out, window) = group;
        crate::planfile::reads(asset);
        let uses = layers.iter().filter(|l| l.group() == *group).count();
        let mut chain = format!(
            "[{}:v]format=rgba,scale={size}:{size}",
            onto.first_input + k
        );
        if let Some((start, end)) = window {
            let s = |ms: i64| format!("{:.3}", ms as f64 / 1000.0);
            let words = ["-loop", "1", "-t", &s(*end), "-i", asset];
            inputs.push(words.iter().map(|w| w.to_string()).collect());
            if *fade_in != 0 {
                chain += &format!(",fade=t=in:st={}:d={}:alpha=1", s(*start), s(*fade_in));
            }
            if *fade_out != 0 {
                let from = (*start).max(end - fade_out);
                chain += &format!(",fade=t=out:st={}:d={}:alpha=1", s(from), s(*fade_out));
            }
        } else {
            inputs.push(vec!["-i".into(), asset.clone()]);
        }
        chain += onto.to_yuv;
        if uses > 1 {
            chain += &format!(",split={uses}");
        }
        for j in 0..uses {
            chain += &format!("[e{k}_{j}]");
        }
        chains.push(chain);
    }
    let mut current = onto.base.to_string();
    if !onto.base_chain.is_empty() {
        chains.push(format!("[{current}]{}null[ebase]", onto.base_chain));
        current = "ebase".into();
    }
    let mut used = vec![0usize; groups.len()];
    for (j, l) in layers.iter().enumerate() {
        let k = groups.iter().position(|g| *g == l.group()).unwrap();
        let next = if j + 1 == layers.len() {
            onto.out.to_string()
        } else {
            format!("eov{j}")
        };
        chains.push(format!(
            "[{current}][e{k}_{}]overlay=x={}:y={}:enable='between(t,{:.3},{:.3})'{}[{next}]",
            used[k], l.x, l.y, l.start, l.end, onto.overlay_opts
        ));
        used[k] += 1;
        current = next;
    }
    (chains, inputs)
}
