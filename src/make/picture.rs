//! One picture that shows what a job did: the source with the frame that was chosen in it, the
//! finished clip, and the source's length with what was taken out of it.

use super::source::{by_clock, open_at};
use ffskill::analysis::run_analysis;
use ffskill::runner::require_tool;
use ffskill::state::joined;
use senses::letters::{Ink, Letters, OWN, Style, plate};
use serde_json::Value;
use tiny_skia::{FilterQuality, Mask, MaskType, Pixmap, PixmapPaint, Transform};

const WIDE: u32 = 1600;
const TALL: u32 = 1000;
const EDGE: f32 = 56.0;
// the look of the review page: ink, and one yellow for what was seen and kept
pub(super) const PAPER: Ink = Ink(16, 16, 19, 1.0);
pub(super) const TEXT: Ink = Ink(244, 244, 245, 1.0);
pub(super) const QUIET: Ink = Ink(168, 168, 179, 1.0);
const TAKEN: Ink = Ink(44, 44, 53, 1.0);
pub(super) const KEPT: Ink = Ink(255, 214, 10, 1.0);

pub struct Shown<'a> {
    pub source: &'a str,
    /// The size the source is shown at, and its length.
    pub size: (i64, i64),
    pub seconds: f64,
    pub result: &'a str,
    pub result_size: (u32, u32),
    pub result_seconds: f64,
    /// The moments of the finished clip to show, as far as there is room.
    pub moments: [f64; 2],
    /// What is known of the source.
    pub meta: &'a Value,
    /// Kept stretches of the source.
    pub kept: &'a [(f64, f64)],
    /// A moment of the source, and the frame there: its left, its top, how wide and how high, in parts
    /// of the picture.
    pub moment: f64,
    pub window: Option<[f64; 4]>,
    pub language: &'a str,
    pub lines: Vec<String>,
}

/// One frame of `path` at `t`, `w` x `h` pixels. `meta`: what is known of the file.
pub(super) fn still(path: &str, meta: &Value, t: f64, w: u32, h: u32) -> Option<Pixmap> {
    let mut cmd: Vec<String> = [
        &require_tool("ffmpeg"),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
    ]
    .map(String::from)
    .to_vec();
    let open = open_at(meta, t, by_clock(meta));
    cmd.extend(open.options);
    // read as a player reads it when it does not say how its colours are written
    let matrix = if meta["video"]["color_space"].is_null() {
        ":in_color_matrix=bt709"
    } else {
        ""
    };
    let shape = format!(
        "trim=start={:.6},scale={w}:{h}:flags=lanczos{matrix},format=rgba",
        open.at
    );
    cmd.extend(
        [
            "-i",
            path,
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            &shape,
            "-f",
            "rawvideo",
            "-",
        ]
        .map(String::from),
    );
    let out = run_analysis(cmd, false, false);
    let mut p = Pixmap::new(w, h)?;
    (out.raw.len() == p.data().len()).then(|| p.data_mut().copy_from_slice(&out.raw))?;
    Some(p)
}

/// The picture with its corners cut round.
pub(super) fn rounded(mut p: Pixmap, r: f32) -> Option<Pixmap> {
    let (w, h) = (p.width() as f32, p.height() as f32);
    let mut shape = Pixmap::new(p.width(), p.height())?;
    plate(&mut shape, 0.0, 0.0, w, h, r, Ink::WHITE);
    let mask = Mask::from_pixmap(shape.as_ref(), MaskType::Alpha);
    p.apply_mask(&mask);
    Some(p)
}

/// Draw it and write it as a PNG. None when a frame could not be read: the picture is an extra.
pub fn draw(s: &Shown, out: &str) -> Option<()> {
    let mut letters = Letters::new(s.language, &[]);
    let mut on = Pixmap::new(WIDE, TALL)?;
    on.fill(tiny_skia::Color::from_rgba8(PAPER.0, PAPER.1, PAPER.2, 255));
    let plain = |size: f32, ink: Ink| Style {
        family: OWN.into(),
        weight: 800,
        size,
        spacing: -0.01,
        ink,
        edge: 0.0,
        edge_ink: Ink::NONE,
        drop: 0.0,
        soft: 0.0,
        drop_ink: Ink::NONE,
    };
    let mut write = |on: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, ink: Ink| -> f32 {
        let st = plain(size, ink);
        let line = letters.line(&[text], &st);
        letters.draw(on, &line, x, y, &st, |_| ink);
        line.width
    };
    let put = |on: &mut Pixmap, p: &Pixmap, x: f32, y: f32| {
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        on.draw_pixmap(
            0,
            0,
            p.as_ref(),
            &paint,
            Transform::from_translate(x, y),
            None,
        );
    };
    let top = 118.0;
    let high = 620.0f32;
    // the finished clip: two moments of it, or one where it is wide
    let shape = s.result_size.0 as f32 / s.result_size.1 as f32;
    let gap = 18.0;
    let shown = if shape > 1.2 { 1 } else { 2 };
    let cw = (high * shape).min((720.0 - gap * (shown - 1) as f32) / shown as f32);
    let (cw, ch) = ((cw / 2.0) as u32 * 2, (cw / shape / 2.0) as u32 * 2);
    let right = WIDE as f32 - EDGE - shown as f32 * cw as f32 - gap * (shown - 1) as f32;
    let (before, first, second) = std::thread::scope(|t| {
        let a = t.spawn(|| {
            still(s.result, &Value::Null, s.moments[0], cw, ch).and_then(|p| rounded(p, 16.0))
        });
        let b = (shown == 2).then(|| {
            t.spawn(|| {
                still(s.result, &Value::Null, s.moments[1], cw, ch).and_then(|p| rounded(p, 16.0))
            })
        });
        let room = right - EDGE - 70.0;
        let k = (room / s.size.0 as f32).min(high / s.size.1 as f32);
        let (w, h) = ((s.size.0 as f32 * k) as u32, (s.size.1 as f32 * k) as u32);
        let c = still(s.source, s.meta, s.moment, w, h);
        (c, joined(a), b.and_then(joined))
    });
    let after = top + (high - ch as f32) / 2.0;
    put(&mut on, &first?, right, after);
    if let Some(p) = second {
        put(&mut on, &p, right + cw as f32 + gap, after);
    }
    // the source, as large as the rest of the width allows
    let mut p = before?;
    let (w, h) = (p.width(), p.height());
    if let Some([x, y, fw, fh]) = s.window.map(|w| w.map(|v| v as f32)) {
        let (w, h) = (w as f32, h as f32);
        // the frame's box, and what of the picture is outside it
        let (x, y, fw, fh) = (x * w, y * h, fw * w, fh * h);
        let outside = [
            (0.0, 0.0, w, y),
            (0.0, y + fh, w, h - y - fh),
            (0.0, y, x, fh),
            (x + fw, y, w - x - fw, fh),
        ];
        for (a, b, c, d) in outside.into_iter().filter(|o| o.2 > 0.5 && o.3 > 0.5) {
            plate(&mut p, a, b, c, d, 0.0, Ink(11, 11, 13, 0.6));
        }
        for (a, b, c, d) in [
            (x, y, 4.0, fh),
            (x + fw - 4.0, y, 4.0, fh),
            (x, y, fw, 4.0),
            (x, y + fh - 4.0, fw, 4.0),
        ] {
            plate(&mut p, a, b, c, d, 0.0, Ink(255, 214, 10, 1.0));
        }
    }
    let p = rounded(p, 16.0)?;
    let sy = top + (high - h as f32) / 2.0;
    put(&mut on, &p, EDGE, sy);
    write(&mut on, "Before", EDGE, 84.0, 34.0, TEXT);
    write(&mut on, "After", right, 84.0, 34.0, TEXT);
    let about = |w: i64, h: i64, t: f64| format!("{w}\u{00d7}{h} · {t:.1} s");
    let note = about(s.size.0, s.size.1, s.seconds);
    write(&mut on, &note, EDGE + 142.0, 84.0, 24.0, QUIET);
    write(
        &mut on,
        &about(
            s.result_size.0 as i64,
            s.result_size.1 as i64,
            s.result_seconds,
        ),
        right + 112.0,
        84.0,
        24.0,
        QUIET,
    );
    // an arrow between them
    let (ax, ay) = (
        EDGE + w as f32 + (right - EDGE - w as f32) / 2.0,
        top + high / 2.0,
    );
    write(&mut on, "\u{2192}", ax - 18.0, ay + 14.0, 42.0, QUIET);
    // the source's length, what stayed in colour
    let (bx, by, bw, bh) = (EDGE, 792.0, WIDE as f32 - 2.0 * EDGE, 34.0);
    plate(&mut on, bx, by, bw, bh, 8.0, TAKEN);
    for (a, b) in s.kept {
        let x = |t: f64| bx + bw * (t / s.seconds.max(0.001)).clamp(0.0, 1.0) as f32;
        plate(&mut on, x(*a), by, (x(*b) - x(*a)).max(2.0), bh, 5.0, KEPT);
    }
    let mut x = bx;
    for (ink, text) in [(KEPT, "kept"), (TAKEN, "taken out")] {
        plate(&mut on, x, by + bh + 20.0, 18.0, 18.0, 4.0, ink);
        x += 28.0 + write(&mut on, text, x + 28.0, by + bh + 36.0, 20.0, QUIET) + 28.0;
    }
    // what was done, two in a row
    for (i, l) in s.lines.iter().take(6).enumerate() {
        let (row, side) = ((i / 3) as f32, (i % 3) as f32);
        let x = EDGE + side * (WIDE as f32 - 2.0 * EDGE) / 3.0;
        // a long one is written smaller, so that it ends before the next begins
        let size = 21.0 * (44.0 / l.chars().count() as f32).min(1.0);
        write(&mut on, l, x, 916.0 + row * 40.0, size, TEXT);
    }
    let png = on.encode_png().ok()?;
    ffskill::files::whole_bytes(out, &png).ok()
}
