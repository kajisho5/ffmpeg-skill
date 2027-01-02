//! Pieces of ffmpeg's filter graph that more than one job is built from.

use super::source::{Source, open_at};
use editing::camera::Move;
use editing::plan::{WHOLE, Window};
use ffskill::analysis::square_pixels;
use ffskill::color::hdr_to_sdr_chain;
use ffskill::runner::ffmpeg_filters;
use ffskill::state::note;

/// `between(n,a,b)*value` for each stretch, added up: one flat sum, so its length never makes it too
/// deep for ffmpeg to read.
pub fn sum(parts: impl Iterator<Item = String>) -> String {
    let all: Vec<String> = parts.collect();
    if all.is_empty() {
        "0".into()
    } else {
        all.join("+")
    }
}

pub fn number(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".into()
    } else {
        t.into()
    }
}

/// Where the crop's edge is, in pixels of a picture `long` along the way it moves, as an expression
/// of the frame's number.
pub fn edge(moves: &[Move], long: f64) -> String {
    if moves.iter().all(|m| m.x0 == moves[0].x0 && m.x1 == m.x0) {
        return number((moves[0].x0 * long).round());
    }
    sum(moves.iter().map(|m| {
        let (a, b, last) = (m.x0 * long, m.x1 * long, m.to - 1);
        let on = format!("between(n,{},{last})", m.from);
        if m.x0 == m.x1 || m.to <= m.from + 1 {
            format!("{on}*{}", number(a))
        } else {
            let each = (b - a) / (m.to - m.from) as f64;
            format!("{on}*({}+(n-{})*{each:.6})", number(a), m.from)
        }
    }))
}

/// A picture of square pixels, with the comma that goes before the next filter; empty when it is one.
pub fn squared(src: &Source) -> String {
    match square_pixels(&src.meta["video"]) {
        s if s.is_empty() => s,
        s => format!("{s},"),
    }
}

/// Whether the picture is HDR (PQ or HLG): brighter than a common screen shows.
pub fn is_hdr(src: &Source) -> bool {
    let t = src.meta["video"]["color_transfer"].as_str().unwrap_or("");
    t == "smpte2084" || t == "arib-std-b67"
}

/// HDR made ready for a common screen, with a comma before it; empty for a picture that is.
pub fn dimmed(src: &Source) -> String {
    if !is_hdr(src) {
        return String::new();
    }
    if !ffmpeg_filters().contains("zscale") {
        note(
            "this ffmpeg cannot turn HDR into common colours (it has no zscale filter): they will look pale",
        );
        return ",scale=out_color_matrix=bt709:out_range=tv".into();
    }
    format!(
        ",{}",
        hdr_to_sdr_chain(&src.meta["video"], "hable", 1000.0, 0.0)
    )
}

/// How a scale reads and writes colours: its `flags` and the options after them. A picture that does not
/// say how its colours are written is read as BT.709, as players read it: FFmpeg by itself would read it
/// as BT.601 and shift every colour. HDR keeps its own here; [`dimmed`] comes after it.
pub fn colours(src: &Source) -> (&'static str, &'static str) {
    if is_hdr(src) {
        return ("lanczos", "");
    }
    let v = &src.meta["video"];
    let (space, pix) = (
        v["color_space"].as_str().unwrap_or("unknown"),
        v["pix_fmt"].as_str().unwrap_or(""),
    );
    let full = v["color_range"] == "pc" || pix.starts_with("yuvj");
    let yuv = pix.starts_with("yuv") || pix.starts_with("nv") || pix.starts_with("p0");
    match space {
        "bt709" | "unknown" | "unspecified" | "" if yuv && !full => (
            "lanczos",
            ":in_color_matrix=bt709:out_color_matrix=bt709:out_range=tv",
        ),
        "unknown" | "unspecified" | "" => (
            EXACT,
            ":in_color_matrix=bt709:out_color_matrix=bt709:out_range=tv",
        ),
        _ => (EXACT, ":out_color_matrix=bt709:out_range=tv"),
    }
}

/// Where colours are worked out again: without these every one comes out a step darker.
const EXACT: &str = "lanczos+accurate_rnd+full_chroma_int+full_chroma_inp";

/// To `w` x `h`.
pub fn scaled(w: impl std::fmt::Display, h: impl std::fmt::Display, src: &Source) -> String {
    let (flags, options) = colours(src);
    format!("scale={w}:{h}:flags={flags}{options}")
}

/// To the nearest even number: 4:2:0 pictures have no odd sides.
pub fn even(v: f64) -> f64 {
    ((v / 2.0).round() * 2.0).max(2.0)
}

/// The window of a picture `shown` big as a frame of `w` x `h`.
pub fn framed(shown: (i64, i64), window: &Window, size: (u32, u32), src: &Source) -> String {
    let glides = window.path.moves.iter().any(|m| m.x0 != m.x1);
    framed_as(shown, window, size, src, glides)
}

/// The same where only a part of the way is known: `glides` says whether the window ever does.
pub fn framed_as(
    shown: (i64, i64),
    window: &Window,
    (w, h): (u32, u32),
    src: &Source,
    glides: bool,
) -> String {
    if window.view != WHOLE {
        // what is above or below is not there for all that follows
        let (top, bottom) = window.view;
        let high = shown.1 as f64;
        let y = if top == 0.0 { 0.0 } else { even(top * high) };
        let high = even((bottom - top) * high - 2.0);
        let left = Window {
            view: WHOLE,
            ..window.clone()
        };
        let rest = framed_as((shown.0, high as i64), &left, (w, h), src, glides);
        return format!("crop={}:{high}:0:{y},{rest}", shown.0 / 2 * 2);
    }
    let (sw, sh) = (shown.0 as f64, shown.1 as f64);
    let (moves, part) = (&window.path.moves, window.part);
    if part > 0.9999 {
        return scaled(w, h, src);
    }
    if glides {
        // scaled before it is cropped, so a slow move goes by single pixels
        return if window.across {
            let full = even(sw * h as f64 / sh);
            let x = edge(moves, full);
            format!("{},crop={w}:{h}:x='{x}':y=0", scaled(full, h, src))
        } else {
            let full = even(sh * w as f64 / sw);
            let y = edge(moves, full);
            format!("{},crop={w}:{h}:x=0:y='{y}'", scaled(w, full, src))
        };
    }
    let cut = if window.across {
        let (cw, x) = (even(sw * part), edge(moves, sw));
        format!("crop={cw}:{}:x='{x}':y=0", shown.1 / 2 * 2)
    } else {
        let (ch, y) = (even(sh * part), edge(moves, sh));
        format!("crop={}:{ch}:x=0:y='{y}'", shown.0 / 2 * 2)
    };
    format!("{cut},{}", scaled(w, h, src))
}

/// The pieces of a source in groups that are read one after the other: what lies between two groups is not
/// read at all, so two moments an hour apart cost no more than two that are close. An opening takes about
/// 60 MB at 1920x1080, so there are only so many.
fn groups<'a>(pieces: &'a [(u64, u64)], src: &Source) -> Vec<&'a [(u64, u64)]> {
    /// Seconds that are read quicker than the file is opened again.
    const NEAR: f64 = 10.0;
    let large = (src.shown.0 * src.shown.1) as f64 / (1920.0 * 1080.0);
    let most = (12.0 / large.max(1.0)).max(2.0) as usize;
    // a file is read forwards: what goes back in it is opened again, however many there are
    let back = |i: usize| pieces[i].0 < pieces[i - 1].1;
    let mut far: Vec<(usize, u64)> = (1..pieces.len())
        .map(|i| (i, pieces[i].0.saturating_sub(pieces[i - 1].1)))
        .filter(|(_, gap)| src.time(*gap) > NEAR)
        .collect();
    far.sort_by_key(|f| std::cmp::Reverse(f.1));
    far.truncate(most - 1);
    let mut starts: Vec<usize> = far.iter().map(|f| f.0).collect();
    starts.extend((1..pieces.len()).filter(|i| back(*i)));
    starts.sort_unstable();
    starts.dedup();
    let ends = starts.into_iter().chain([pieces.len()]);
    let mut from = 0;
    ends.map(|to| &pieces[std::mem::replace(&mut from, to)..to])
        .collect()
}

/// The chosen pieces of a source, one after the other on a clock of their own: the beginning of a chain.
/// `open` adds an input to the command and says which one it is; `turn` is done before the choosing;
/// `name` keeps the graph's names apart.
pub fn chosen(
    src: &Source,
    pieces: &[(u64, u64)],
    clock: bool,
    turn: &str,
    name: &str,
    mut open: impl FnMut(Vec<String>) -> usize,
) -> String {
    // rounded: at 30000/1001 the division falls just short of a whole tick, and every picture would come one early
    let own = format!("setpts=round(N*{}/({}*TB))", src.rate.1, src.rate.0);
    let mut heads = vec![];
    for g in groups(pieces, src) {
        let (first, last) = (g[0].0, g[g.len() - 1].1);
        let opened = open_at(&src.meta, src.time(first), clock);
        let long = src.time(last - first) + 0.5 + opened.early;
        let mut args = opened.options;
        args.extend([
            "-t".into(),
            format!("{long:.6}"),
            "-i".into(),
            src.path.clone(),
        ]);
        let input = open(args);
        // the last picture stays for as long as the sound goes on after it
        let shown = ffskill::analysis::own_length(&src.meta["video"])
            .map(|d| ffskill::decision::stream_starts(&src.meta).0.max(0.) + d);
        let after = shown.map_or(0., |end| src.time(last) - end);
        let held = if after > 0.5 * src.time(1) {
            format!("tpad=stop_mode=clone:stop_duration={:.3},", after + 1.)
        } else {
            String::new()
        };
        let choose = sum(g
            .iter()
            .map(|(x, y)| format!("between(n,{},{})", x - first, y - 1 - first)));
        heads.push(format!(
            "[{input}:V:0]{}{}{turn}fps={}/{}:start_time=0,{held}select='{choose}',{own}",
            begin_at(opened.at + off_the_edge(src)),
            squared(src),
            src.rate.0,
            src.rate.1,
        ));
    }
    if heads.len() == 1 {
        return heads.remove(0);
    }
    let (mut graph, mut names) = (String::new(), String::new());
    for (k, h) in heads.iter().enumerate() {
        graph += &format!("{h}[{name}_{k}];");
        names += &format!("[{name}_{k}]");
    }
    format!("{graph}{names}concat=n={}:v=1:a=0,{own}", heads.len())
}

/// How far a picture that starts half a frame into its file is put forward, in seconds. AAC's 21 ms before
/// the picture are that at 24 fps, where Matroska's whole milliseconds fall on either side of the edge
/// between two pictures in turn, and a third of the pictures was lost.
fn off_the_edge(src: &Source) -> f64 {
    let rate = src.rate.0 as f64 / src.rate.1 as f64;
    let late = ffskill::decision::stream_starts(&src.meta).0.max(0.) * rate;
    if (0.4..=0.6).contains(&late.fract()) {
        late.fract() / rate
    } else {
        0.
    }
}

/// The head of a picture's chain that makes the moment `at` its beginning.
pub(crate) fn begin_at(at: f64) -> String {
    if at == 0.0 {
        String::new()
    } else {
        format!("setpts=round(PTS{:+.6}/TB),", -at)
    }
}
