//! Text drawn as pixels, in any script this machine has letters for. The same text looks the same
//! wherever it is drawn: the program carries its own bold face for Latin, Cyrillic and Greek, picks
//! the system's own face for the rest (Hiragino, Yu Gothic, Noto ...), and never asks which filters
//! this ffmpeg was built with.

use cosmic_text::fontdb::{self, Family};
use cosmic_text::{
    Attrs, Buffer, CacheKey, CacheKeyFlags, Fallback, FeatureTag, FontFeatures, FontSystem,
    LetterSpacing, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap,
};
use tiny_skia::{
    FillRule, FilterQuality, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke,
    Transform,
};
use unicode_script::Script;

pub use editing::style::{Ink, Measure, OWN, Style};

/// The face the program carries, for whoever draws letters elsewhere.
pub static OWN_FACE: &[u8] = include_bytes!("../assets/fonts/Inter-ExtraBold.ttf");
fn paint(ink: Ink) -> Paint<'static> {
    let mut p = Paint::default();
    let a = (ink.3.clamp(0.0, 1.0) * 255.0).round() as u8;
    p.set_color_rgba8(ink.0, ink.1, ink.2, a);
    p.anti_alias = true;
    p
}

struct Glyph {
    key: CacheKey,
    x: f32,
    y: f32,
    word: usize,
    picture: bool,
    turn: Turn,
}

/// What an outline is multiplied with before it goes to its place: two rows of two.
pub(crate) type Turn = [f32; 4];
/// As it is.
pub(crate) const WHOLE: Turn = [1.0, 0.0, 0.0, 1.0];

/// One line of text ready to be drawn.
pub struct Line {
    glyphs: Vec<Glyph>,
    /// Where each word begins and ends.
    pub words: Vec<(f32, f32)>,
    pub width: f32,
    /// Characters no font of this machine has.
    pub missing: Vec<char>,
}

impl Line {
    /// Which forms of its font a word is drawn with.
    pub(crate) fn forms(&self, word: usize) -> Vec<u16> {
        let own = self.glyphs.iter().filter(|g| g.word == word);
        own.map(|g| g.key.glyph_id).collect()
    }

    /// Each word somewhere else: how it is turned, and where its left end on the baseline goes.
    pub(crate) fn place(&mut self, put: &[(Turn, f32, f32)]) {
        for g in &mut self.glyphs {
            let (t, x, y) = put[g.word];
            let along = g.x - self.words[g.word].0;
            let own = (along * t[0] + g.y * t[1], along * t[2] + g.y * t[3]);
            (g.x, g.y, g.turn) = (x + own.0, y + own.1, t);
        }
    }
}

/// The faces to look for when the asked one lacks a letter, on every system at once.
struct EverySystem;

fn cjk(locale: &str) -> &'static [&'static str] {
    match locale {
        "ja" => &[
            "Hiragino Sans",
            "Hiragino Kaku Gothic ProN",
            "BIZ UDPGothic",
            "Yu Gothic UI",
            "Yu Gothic",
            "Meiryo",
            "Noto Sans CJK JP",
            "Noto Sans JP",
            "Source Han Sans JP",
            "IPAexGothic",
            "TakaoPGothic",
            "VL PGothic",
            "MS PGothic",
        ],
        "ko" => &[
            "Apple SD Gothic Neo",
            "Malgun Gothic",
            "Noto Sans CJK KR",
            "Noto Sans KR",
            "NanumGothic",
        ],
        "zh-hant" | "zh-TW" | "zh-tw" | "yue" => &[
            "PingFang TC",
            "Microsoft JhengHei",
            "Noto Sans CJK TC",
            "Noto Sans TC",
        ],
        _ => &[
            "PingFang SC",
            "Microsoft YaHei",
            "Noto Sans CJK SC",
            "Noto Sans SC",
            "Source Han Sans SC",
            "WenQuanYi Micro Hei",
        ],
    }
}

impl Fallback for EverySystem {
    fn common_fallback(&self) -> &[&'static str] {
        &[
            OWN,
            "Noto Sans",
            "Helvetica Neue",
            "Segoe UI",
            "Arial",
            "DejaVu Sans",
            "Apple Color Emoji",
            "Segoe UI Emoji",
            "Noto Color Emoji",
            "Apple Symbols",
            "Segoe UI Symbol",
            "Noto Sans Symbols",
            "Noto Sans Symbols2",
            "Noto Sans Math",
            "Arial Unicode MS",
        ]
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[".LastResort", "Last Resort", "Adobe Blank"]
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        match script {
            Script::Han | Script::Bopomofo => cjk(locale),
            Script::Hiragana | Script::Katakana => cjk("ja"),
            Script::Hangul => cjk("ko"),
            Script::Thai => &[
                "Thonburi",
                "Leelawadee UI",
                "Noto Sans Thai",
                "Loma",
                "Garuda",
            ],
            Script::Lao => &["Lao Sangam MN", "Leelawadee UI", "Noto Sans Lao"],
            Script::Khmer => &["Khmer Sangam MN", "Leelawadee UI", "Noto Sans Khmer"],
            Script::Myanmar => &["Myanmar Sangam MN", "Myanmar Text", "Noto Sans Myanmar"],
            Script::Arabic => &["Geeza Pro", "Segoe UI", "Noto Sans Arabic", "DejaVu Sans"],
            Script::Hebrew => &[
                "Arial Hebrew",
                "Segoe UI",
                "Noto Sans Hebrew",
                "DejaVu Sans",
            ],
            Script::Devanagari => &[
                "Kohinoor Devanagari",
                "Devanagari Sangam MN",
                "Nirmala UI",
                "Noto Sans Devanagari",
                "Lohit Devanagari",
            ],
            Script::Bengali => &["Bangla Sangam MN", "Nirmala UI", "Noto Sans Bengali"],
            Script::Tamil => &["Tamil Sangam MN", "Nirmala UI", "Noto Sans Tamil"],
            Script::Telugu => &["Telugu Sangam MN", "Nirmala UI", "Noto Sans Telugu"],
            Script::Gujarati => &["Gujarati Sangam MN", "Nirmala UI", "Noto Sans Gujarati"],
            Script::Gurmukhi => &["Gurmukhi Sangam MN", "Nirmala UI", "Noto Sans Gurmukhi"],
            Script::Kannada => &["Kannada Sangam MN", "Nirmala UI", "Noto Sans Kannada"],
            Script::Malayalam => &["Malayalam Sangam MN", "Nirmala UI", "Noto Sans Malayalam"],
            Script::Sinhala => &["Sinhala Sangam MN", "Nirmala UI", "Noto Sans Sinhala"],
            Script::Armenian => &["Mshtakan", "Segoe UI", "Noto Sans Armenian", "DejaVu Sans"],
            Script::Georgian => &["Helvetica", "Segoe UI", "Noto Sans Georgian", "DejaVu Sans"],
            Script::Ethiopic => &["Kefa", "Ebrima", "Noto Sans Ethiopic"],
            _ => &[],
        }
    }
}

pub struct Letters {
    fonts: FontSystem,
    shapes: SwashCache,
}

/// What makes a sign of the text before it an emoji.
const IN_COLOUR: char = '\u{fe0f}';

/// A text in stretches, and which of them are signs that are asked for in colour.
fn runs(text: &str) -> Vec<(&str, bool)> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut out: Vec<(usize, usize, bool)> = vec![];
    for (at, g) in text.grapheme_indices(true) {
        let sign = g.contains(IN_COLOUR);
        match out.last_mut() {
            Some(o) if o.2 == sign => o.1 = at + g.len(),
            _ => out.push((at, at + g.len(), sign)),
        }
    }
    out.into_iter().map(|(a, b, s)| (&text[a..b], s)).collect()
}

impl Letters {
    /// `language`: a code like `ja`; it decides which country's form a Chinese character takes.
    /// `more`: folders with fonts of the caller's own.
    pub fn new(language: &str, more: &[&str]) -> Letters {
        let mut db = fontdb::Database::new();
        db.load_font_data(OWN_FACE.to_vec());
        db.load_system_fonts();
        for folder in more {
            db.load_fonts_dir(folder);
        }
        db.set_sans_serif_family(OWN);
        Letters {
            fonts: FontSystem::new_with_locale_and_db_and_fallback(
                language.to_string(),
                db,
                EverySystem,
            ),
            shapes: SwashCache::new(),
        }
    }

    /// Whether a family of this name is installed.
    pub fn has(&self, family: &str) -> bool {
        self.fonts
            .db()
            .faces()
            .any(|f| f.families.iter().any(|n| n.0.eq_ignore_ascii_case(family)))
    }

    fn is_emoji_face(&self, id: fontdb::ID) -> bool {
        self.fonts.db().face(id).is_some_and(|f| {
            f.post_script_name.contains("Emoji") || f.families.iter().any(|n| n.0.contains("Emoji"))
        })
    }

    /// Whether a face has pictures in colour, as its table of contents says. One without draws an emoji as an
    /// outline, like any letter.
    fn in_colour(&self, id: fontdb::ID) -> bool {
        let tables = |data: &[u8], index: u32| {
            let int = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
            let from = match data.get(..4)? {
                b"ttcf" => int(12 + 4 * index as usize)? as usize,
                _ => 0,
            };
            let count = int(from + 4)? >> 16;
            (0..count as usize)
                .filter_map(|i| data.get(from + 12 + 16 * i..from + 16 + 16 * i))
                .any(|t| [b"COLR", b"CBDT", b"sbix", b"SVG "].iter().any(|c| t == *c))
                .then_some(())
        };
        let found = self.fonts.db().with_face_data(id, tables);
        found.flatten().is_some()
    }

    /// The installed face that has the emoji in colour, and its weight: it is found by that alone.
    fn emoji_face(&self) -> Option<(String, Weight)> {
        let named = |f: &fontdb::FaceInfo| Some((f.families.first()?.0.clone(), f.weight));
        let all = self
            .fonts
            .db()
            .faces()
            .filter(|f| self.is_emoji_face(f.id) && self.in_colour(f.id));
        let mut names: Vec<_> = all.filter_map(named).collect();
        names.sort_by_key(|n| !n.0.contains("Color"));
        names.into_iter().next()
    }

    /// `words` in a row, each with the space it carries, shaped as one line.
    pub fn line(&mut self, words: &[&str], style: &Style) -> Line {
        self.shaped(words, style, &[], false)
    }

    /// The installed face that East Asian text is drawn with.
    pub(crate) fn square_face(&self) -> Option<&'static str> {
        let all = cjk(self.fonts.locale()).iter().chain(cjk("ja"));
        all.copied().find(|f| self.has(f))
    }

    /// What `outline` covers of a word: left, top, right and bottom, from its left end on the baseline.
    pub(crate) fn ink(&mut self, line: &Line, word: usize) -> Option<[f32; 4]> {
        let b = self.outlines(line, 0.0, 0.0, |w| w == word)?.bounds();
        let from = line.words[word].0;
        Some([b.left() - from, b.top(), b.right() - from, b.bottom()])
    }

    /// `faces`: a face of its own for some words. `down`: with the forms a font has for text from top to bottom.
    pub(crate) fn shaped(
        &mut self,
        words: &[&str],
        style: &Style,
        faces: &[Option<&str>],
        down: bool,
    ) -> Line {
        let colours = words
            .iter()
            .any(|w| w.contains(IN_COLOUR))
            .then(|| self.emoji_face())
            .flatten();
        let family = Family::Name(&style.family);
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(style.weight))
            .cache_key_flags(CacheKeyFlags::DISABLE_HINTING);
        let mut attrs = attrs;
        if style.spacing != 0.0 {
            attrs.letter_spacing_opt = Some(LetterSpacing(style.spacing));
        }
        if down {
            let mut forms = FontFeatures::new();
            forms.enable(FeatureTag::new(b"vert"));
            attrs = attrs.font_features(forms);
        }
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(style.size, style.size * 1.25));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        buffer.set_rich_text(
            words.iter().enumerate().flat_map(|(i, w)| {
                let mut own = attrs.clone().metadata(i);
                if let Some(Some(face)) = faces.get(i) {
                    own = own.family(Family::Name(face));
                }
                // U+FE0F asks for the colours, which a face for text that has the sign does not give
                match &colours {
                    Some((face, weight)) if w.contains(IN_COLOUR) => {
                        let own = own.clone().family(Family::Name(face)).weight(*weight);
                        runs(w)
                            .into_iter()
                            .map(|(s, sign)| {
                                (
                                    s,
                                    if sign {
                                        own.clone()
                                    } else {
                                        attrs.clone().metadata(i)
                                    },
                                )
                            })
                            .collect()
                    }
                    _ => vec![(*w, own)],
                }
            }),
            &attrs,
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let text: String = words.concat();
        let mut line = Line {
            glyphs: vec![],
            words: vec![(f32::INFINITY, f32::NEG_INFINITY); words.len()],
            width: 0.0,
            missing: vec![],
        };
        for run in buffer.layout_runs() {
            line.width = line.width.max(run.line_w);
            for g in run.glyphs {
                let said = text.get(g.start..g.end).unwrap_or("");
                if g.glyph_id == 0 {
                    line.missing
                        .extend(said.chars().filter(|c| !c.is_whitespace()));
                }
                if !said.trim().is_empty() {
                    let w = &mut line.words[g.metadata];
                    *w = (w.0.min(g.x), w.1.max(g.x + g.w));
                }
                let (key, _, _) = CacheKey::new(
                    g.font_id,
                    g.glyph_id,
                    g.font_size,
                    (0.0, 0.0),
                    g.font_weight,
                    g.cache_key_flags,
                );
                line.glyphs.push(Glyph {
                    key,
                    x: g.x + g.font_size * g.x_offset,
                    y: g.y - g.font_size * g.y_offset,
                    word: g.metadata,
                    picture: false,
                    turn: WHOLE,
                });
            }
        }
        for i in 0..line.glyphs.len() {
            line.glyphs[i].picture = self.is_emoji_face(line.glyphs[i].key.font_id);
        }
        for w in &mut line.words {
            if w.0 > w.1 {
                *w = (0.0, 0.0);
            }
        }
        line.width = line.words.iter().fold(0.0, |m: f32, w| m.max(w.1));
        line
    }

    /// An emoji in its own colours, `side` pixels square, as an installed colour face draws it; None
    /// where no face does.
    pub fn emoji(&mut self, cluster: &str, side: u32) -> Option<Pixmap> {
        // a face for text may have the sign, too, but not its colours
        let face = self.emoji_face();
        let style = Style {
            weight: face.as_ref().map_or(400, |f| f.1.0),
            edge: 0.0,
            soft: 0.0,
            drop: 0.0,
            ..Style::caption(side as f32)
        };
        let named = face.as_ref().map(|f| f.0.as_str());
        let line = self.shaped(&[cluster], &style, &[named], false);
        let drawn = !line.glyphs.is_empty() && line.glyphs.iter().all(|g| g.picture);
        if !drawn || !line.missing.is_empty() {
            return None;
        }
        let far = side as f32;
        let wide = (line.width.ceil() as u32).max(side) + 2 * side;
        let mut on = Pixmap::new(wide, 4 * side)?;
        self.draw(&mut on, &line, far, 2.5 * far, &style, |_| Ink::WHITE);
        // what it covers, as large as the square takes it
        let (mut x0, mut y0, mut x1, mut y1) = (wide, 4 * side, 0, 0);
        for (i, p) in on.pixels().iter().enumerate() {
            if p.alpha() > 8 {
                let (x, y) = (i as u32 % wide, i as u32 / wide);
                (x0, x1) = (x0.min(x), x1.max(x + 1));
                (y0, y1) = (y0.min(y), y1.max(y + 1));
            }
        }
        if x0 >= x1 {
            return None;
        }
        let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
        let k = far / w.max(h);
        let mut square = Pixmap::new(side, side)?;
        square.draw_pixmap(
            0,
            0,
            on.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bicubic,
                ..PixmapPaint::default()
            },
            Transform::from_translate(-(x0 as f32), -(y0 as f32))
                .post_scale(k, k)
                .post_translate((far - w * k) / 2.0, (far - h * k) / 2.0),
            None,
        );
        Some(square)
    }

    /// The outlines of the glyphs `keep` picks, moved to where the line is drawn.
    fn outlines(
        &mut self,
        line: &Line,
        x: f32,
        y: f32,
        keep: impl Fn(usize) -> bool,
    ) -> Option<Path> {
        use cosmic_text::Command as C;
        let mut path = PathBuilder::new();
        for g in line.glyphs.iter().filter(|g| !g.picture && keep(g.word)) {
            let (dx, dy) = (x + g.x, y + g.y);
            let Some(commands) = self.shapes.get_outline_commands(&mut self.fonts, g.key) else {
                continue;
            };
            let t = g.turn;
            // an outline goes up where the picture goes down
            let to = |x: f32, up: f32| {
                let y = -up;
                (dx + (x * t[0] + y * t[1]), dy + (x * t[2] + y * t[3]))
            };
            for c in commands {
                match *c {
                    C::MoveTo(p) => {
                        let p = to(p.x, p.y);
                        path.move_to(p.0, p.1)
                    }
                    C::LineTo(p) => {
                        let p = to(p.x, p.y);
                        path.line_to(p.0, p.1)
                    }
                    C::QuadTo(a, p) => {
                        let (a, p) = (to(a.x, a.y), to(p.x, p.y));
                        path.quad_to(a.0, a.1, p.0, p.1)
                    }
                    C::CurveTo(a, b, p) => {
                        let (a, b, p) = (to(a.x, a.y), to(b.x, b.y), to(p.x, p.y));
                        path.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1)
                    }
                    C::Close => path.close(),
                }
            }
        }
        path.finish()
    }

    /// Draw a line with its baseline at `y`. `ink` colours each word.
    pub fn draw(
        &mut self,
        on: &mut Pixmap,
        line: &Line,
        x: f32,
        y: f32,
        style: &Style,
        ink: impl Fn(usize) -> Ink,
    ) {
        let edge = Stroke {
            width: 2.0 * style.edge,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(all) = self.outlines(line, x, y, |_| true) {
            if style.drop_ink.3 > 0.0 && (style.soft > 0.0 || style.drop != 0.0) {
                let mut shade = |c: &mut Pixmap, t: Transform| {
                    let p = paint(Ink::BLACK);
                    c.fill_path(&all, &p, FillRule::Winding, t, None);
                    if style.edge > 0.0 {
                        c.stroke_path(&all, &p, &edge, t, None);
                    }
                };
                let reach = 2.0 * style.edge + 3.0 * style.soft + style.drop.abs() + 2.0;
                shadow(on, all.bounds(), reach, style, &mut shade);
            }
            if style.edge > 0.0 && style.edge_ink.3 > 0.0 {
                on.stroke_path(
                    &all,
                    &paint(style.edge_ink),
                    &edge,
                    Transform::identity(),
                    None,
                );
            }
        }
        // words of one colour in one go
        let mut done: Vec<Ink> = vec![];
        for i in 0..line.words.len() {
            let colour = ink(i);
            if done.contains(&colour) {
                continue;
            }
            done.push(colour);
            if let Some(p) = self.outlines(line, x, y, |w| ink(w) == colour) {
                on.fill_path(
                    &p,
                    &paint(colour),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        for g in line.glyphs.iter().filter(|g| g.picture) {
            let solid = ink(g.word).3;
            let Some(image) = self.shapes.get_image(&mut self.fonts, g.key) else {
                continue;
            };
            if image.content != SwashContent::Color {
                continue;
            }
            let (w, h) = (image.placement.width, image.placement.height);
            let Some(mut picture) = Pixmap::new(w, h) else {
                continue;
            };
            for (to, from) in picture
                .pixels_mut()
                .iter_mut()
                .zip(image.data.as_chunks::<4>().0)
            {
                let [r, g, b, a] = *from;
                *to = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
            }
            on.draw_pixmap(
                0,
                0,
                picture.as_ref(),
                &PixmapPaint {
                    opacity: solid,
                    quality: FilterQuality::Bilinear,
                    ..PixmapPaint::default()
                },
                Transform::from_translate(
                    x + g.x + image.placement.left as f32,
                    y + g.y - image.placement.top as f32,
                ),
                None,
            );
        }
    }
}

/// `draw` (all in black) turned into a soft shadow under what comes next.
fn shadow(
    on: &mut Pixmap,
    bounds: Rect,
    reach: f32,
    style: &Style,
    draw: &mut dyn FnMut(&mut Pixmap, Transform),
) {
    let (x0, y0) = (
        (bounds.left() - reach).floor(),
        (bounds.top() - reach).floor(),
    );
    let (w, h) = (
        (bounds.width() + 2.0 * reach).ceil() as u32 + 1,
        (bounds.height() + 2.0 * reach).ceil() as u32 + 1,
    );
    let Some(mut layer) = Pixmap::new(w, h) else {
        return;
    };
    draw(&mut layer, Transform::from_translate(-x0, -y0));
    let mut alpha: Vec<f32> = layer
        .pixels()
        .iter()
        .map(|p| p.alpha() as f32 / 255.0)
        .collect();
    blur(&mut alpha, w as usize, h as usize, style.soft);
    let c = style.drop_ink;
    for (p, a) in layer.pixels_mut().iter_mut().zip(&alpha) {
        let a = (a * c.3 * 255.0).round().clamp(0.0, 255.0) as u8;
        *p = tiny_skia::ColorU8::from_rgba(c.0, c.1, c.2, a).premultiply();
    }
    on.draw_pixmap(
        0,
        0,
        layer.as_ref(),
        &PixmapPaint::default(),
        Transform::from_translate(x0, y0 + style.drop),
        None,
    );
}

/// Three box blurs, close to a Gaussian of `sigma`.
fn blur(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    let r = (sigma * 0.94).round() as usize;
    if r == 0 {
        return;
    }
    let mut line = vec![0f32; w.max(h)];
    let mut pass = |a: &mut [f32], start: usize, step: usize, n: usize| {
        let k = 1.0 / (2 * r + 1) as f32;
        let at = |a: &[f32], i: isize| {
            if i < 0 || i >= n as isize {
                0.0
            } else {
                a[start + i as usize * step]
            }
        };
        let mut sum: f32 = (0..=r as isize).map(|i| at(a, i)).sum();
        for (i, out) in line[..n].iter_mut().enumerate() {
            *out = sum * k;
            sum += at(a, (i + r + 1) as isize) - at(a, i as isize - r as isize);
        }
        for (i, v) in line[..n].iter().enumerate() {
            a[start + i * step] = *v;
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            pass(a, y * w, 1, w);
        }
        for x in 0..w {
            pass(a, x, w, h);
        }
    }
}

/// A filled rectangle with round corners.
pub fn plate(on: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, ink: Ink) {
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    // a quarter circle as one cubic
    let k = r * 0.552_284_8;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    if let Some(p) = p.finish() {
        on.fill_path(
            &p,
            &paint(ink),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

impl Measure for Letters {
    fn width(&mut self, text: &str, style: &Style) -> f32 {
        self.line(&[text], style).width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_of_outlines_is_not_one_in_colour() {
        let l = Letters::new("en", &[]);
        let of = |name: &str| {
            let mut all = l.fonts.db().faces();
            all.find(|f| f.families.iter().any(|n| n.0 == name))
                .map(|f| l.in_colour(f.id))
        };
        assert_eq!(of(OWN), Some(false));
        assert!(of("Noto Color Emoji") != Some(false) && of("Segoe UI Emoji") != Some(false));
    }

    #[test]
    fn a_word_has_its_own_place_on_the_line() {
        let mut l = Letters::new("en", &[]);
        let s = Style::caption(60.0);
        let line = l.line(&["Hello ", "there"], &s);
        assert!(line.words[0].0 >= 0.0 && line.words[0].1 < line.words[1].0);
        assert!((line.width - line.words[1].1).abs() < 0.01 && line.missing.is_empty());
        assert!(l.width("Hello there", &s) > l.width("Hello", &s));
    }

    #[test]
    fn letters_are_drawn_where_they_are_asked_for() {
        let mut l = Letters::new("en", &[]);
        let s = Style {
            drop_ink: Ink::NONE,
            edge: 0.0,
            ..Style::caption(40.0)
        };
        let line = l.line(&["H"], &s);
        let mut p = Pixmap::new(100, 60).unwrap();
        l.draw(&mut p, &line, 30.0, 50.0, &s, |_| Ink(255, 0, 0, 1.0));
        let inside = p
            .pixels()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.alpha() > 200);
        let xs: Vec<usize> = inside.map(|(i, _)| i % 100).collect();
        assert!(
            !xs.is_empty() && *xs.iter().min().unwrap() >= 30 && *xs.iter().max().unwrap() < 70
        );
    }

    #[test]
    fn a_blur_keeps_the_amount_of_ink() {
        let mut a = vec![0f32; 41 * 41];
        a[20 * 41 + 20] = 1.0;
        blur(&mut a, 41, 41, 3.0);
        assert!((a.iter().sum::<f32>() - 1.0).abs() < 0.01 && a[20 * 41 + 20] < 0.05);
    }

    #[test]
    fn colours_are_read_from_hex() {
        assert_eq!(Ink::read("#ffD400"), Some(Ink(255, 212, 0, 1.0)));
        assert_eq!(Ink::read("ｆｆ"), None);
    }
}
