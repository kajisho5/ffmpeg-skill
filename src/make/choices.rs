//! The candidates of a question as one picture, for a machine that has no browser to open: each as its
//! first words are said, with its number, so that the answer can be a number in the chat.

use super::captions;
use super::picture::{KEPT, PAPER, QUIET, TEXT, rounded, still};
use super::source::Source;
use editing::camera;
use editing::captions::{balanced, band, top};
use editing::plan::Plan;
use senses::letters::{Ink, Letters, OWN, Style, plate};
use tiny_skia::{Color, FilterQuality, Pixmap, PixmapPaint, Transform};

pub struct Candidate<'a> {
    pub plan: &'a Plan,
    /// The width captions may have.
    pub room: f64,
    pub why: String,
}

const EDGE: f32 = 40.0;
const GAP: f32 = 28.0;
/// The widest and the highest one candidate is drawn.
const CARD: (f32, f32) = (420.0, 760.0);

fn put(on: &mut Pixmap, p: &Pixmap, x: f32, y: f32, k: f32) {
    let paint = PixmapPaint {
        quality: FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    let t = Transform::from_translate(x, y).pre_scale(k, k);
    on.draw_pixmap(0, 0, p.as_ref(), &paint, t, None);
}

/// The first of its captions as it stands there, or its first half second.
fn frame(src: &Source, c: &Candidate, w: u32, h: u32, letters: &mut Letters) -> Option<Pixmap> {
    let p = c.plan;
    let page = p.pages.first();
    let t = page.map_or(0.5_f64.min(p.seconds() / 2.0), |g| {
        g.start + 0.7 * (g.end - g.start)
    });
    let n = (t * p.frame.rate.0 as f64 / p.frame.rate.1 as f64) as u64;
    // that frame of the clip in the source
    let mut left = n;
    let (from, _) = *p
        .pieces
        .iter()
        .find(|(a, b)| {
            let here = left < b - a;
            if !here {
                left -= b - a;
            }
            here
        })
        .or(p.pieces.last())?;
    let (edge, part) = (camera::at(&p.window.path.moves, n), p.window.part);
    let (up, high) = (p.window.view.0, p.window.view.1 - p.window.view.0);
    let [x, y, fw, fh] = if p.window.across {
        [edge, up, part, high]
    } else {
        [0.0, up + edge * high, 1.0, part * high]
    };
    let (sw, sh) = ((w as f64 / fw).round(), (h as f64 / fh).round());
    let all = still(
        &src.path,
        &src.meta,
        src.time(from + left),
        sw as u32,
        sh as u32,
    )?;
    let mut on = Pixmap::new(w, h)?;
    put(&mut on, &all, -(x * sw) as f32, -(y * sh) as f32, 1.0);
    let k = w as f32 / p.frame.width as f32;
    if let Some(g) = page {
        let set = captions::set(g, &p.frame, &p.look, c.room, letters);
        let unit = g.lines.iter().flatten().filter(|u| u.start <= t).count();
        let words = captions::picture(&set, &p.look, unit.checked_sub(1), letters);
        let (_, bh) = band(&p.frame, &p.look);
        put(
            &mut on,
            &words,
            0.0,
            top(&p.frame, bh, p.captions_at) as f32 * k,
            k,
        );
    }
    if let Some(title) = p.title.as_ref().filter(|x| t < p.frame.seconds(x.frames)) {
        let words = captions::title_picture(title, letters);
        let y = title.at as f32 * h as f32 - words.height() as f32 * k / 2.0;
        put(&mut on, &words, 0.0, y, k);
    }
    rounded(on, 16.0)
}

/// Draw them and write a PNG. None when a frame could not be read.
pub fn draw(
    src: &Source,
    all: &[Candidate],
    language: &str,
    letters: &mut Letters,
    out: &str,
) -> Option<()> {
    let size = &all.first()?.plan.frame;
    let k = (CARD.0 / size.width as f32).min(CARD.1 / size.height as f32);
    let (w, h) = (
        (size.width as f32 * k / 2.0) as u32 * 2,
        (size.height as f32 * k / 2.0) as u32 * 2,
    );
    let style = |size: f32, ink: Ink| Style {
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
    // The reasons first: they decide how high the picture is.
    let mut plain = Letters::new(language, &[]);
    let quiet = style(24.0, QUIET);
    let whys: Vec<Vec<String>> = all
        .iter()
        .map(|c| match c.why.as_str() {
            "" => vec![],
            t => balanced(t, language, w as f32 - 8.0, &quiet, &mut plain),
        })
        .collect();
    let rows = whys.iter().map(Vec::len).max().unwrap_or(0) as f32;
    let step = 34.0;
    let wide = 2.0 * EDGE + all.len() as f32 * (w as f32 + GAP) - GAP;
    let tall = 2.0 * EDGE + h as f32 + 74.0 + rows * step;
    let mut on = Pixmap::new(wide as u32, tall as u32)?;
    on.fill(Color::from_rgba8(PAPER.0, PAPER.1, PAPER.2, 255));
    for (i, (c, why)) in all.iter().zip(&whys).enumerate() {
        let x = EDGE + i as f32 * (w as f32 + GAP);
        put(&mut on, &frame(src, c, w, h, letters)?, x, EDGE, 1.0);
        let y = EDGE + h as f32 + 18.0;
        plate(&mut on, x, y, 44.0, 44.0, 12.0, KEPT);
        let mut write = |text: &str, x: f32, y: f32, st: &Style| {
            let line = plain.line(&[text], st);
            plain.draw(&mut on, &line, x, y, st, |_| st.ink);
            line.width
        };
        let dark = style(30.0, Ink(22, 22, 26, 1.0));
        write(&(i + 1).to_string(), x + 13.0, y + 33.0, &dark);
        let long = format!("{:.1} s", c.plan.seconds());
        write(&long, x + 58.0, y + 32.0, &style(26.0, TEXT));
        for (n, l) in why.iter().enumerate() {
            write(l, x, y + 80.0 + n as f32 * step, &quiet);
        }
    }
    let png = on.encode_png().ok()?;
    ffskill::files::whole_bytes(out, &png).ok()
}
