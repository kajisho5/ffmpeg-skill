//! The letters of an edit: the captions, in the picture, in a track or in a file of their own, a
//! title, and what somebody wants written there for a while.

use super::picture::Graph;
use super::wish::{At, LetterSize, Letters as Wanted, Wish};
use super::work::{Timing, Work};
use crate::make::cache::Cache;
use crate::make::captions as drawn;
use crate::make::facts::{self, Ask};
use crate::make::source::Source;
use editing::captions::{self, Frame, Look, Title, band, top};
use editing::pace;
use editing::pages::{Page, Shape, Unit, pages, rows_by};
use editing::places::{Safe, WIDEST};
use editing::plan::free;
use editing::style::{Ink, Measure, Style};
use editing::{
    breaks,
    facts::{Heard, Word},
};
use ffskill::state::{die_hint, note};
use senses::letters::Letters;

/// A film or a picture laid over the video.
pub struct Over {
    /// Which of ffmpeg's inputs it is.
    pub input: usize,
    /// What is done to it first, ending in a comma where there is anything.
    pub before: String,
    /// Where its upper left corner goes: `x:y`.
    pub at: String,
    /// It stays when it is over; a film goes.
    pub stays: bool,
}

/// The captions, on the clock of what is made.
pub struct Said {
    pub pages: Vec<Page>,
    pub report: Option<serde_json::Value>,
    original: Vec<(usize, Option<String>, f64, f64)>,
    pub language: String,
    /// What was done, in a few words.
    pub did: String,
    /// Non-empty when an external caption file looks timed to a pre-cut source instead of the edited input.
    pub clock_mismatch: Option<String>,
    look: Look,
    letters: Letters,
}

/// The frame's space for letters: what the app covers of an upright one, the most any of them does where none is
/// named and it has a phone's shape, five parts in a hundred else.
fn safe(w: &Wish, f: &Frame) -> Safe {
    match w.place {
        Some(p) if f.height > f.width => p.covers,
        None if f.width * 16 <= f.height * 10 => WIDEST,
        _ => Safe::all(0.05),
    }
}

fn room(w: &Wish, f: &Frame) -> f64 {
    let edges = safe(w, f);
    1.0 - 2.0 * edges.left.max(edges.right)
}

pub(super) fn language_of(text: &str) -> &'static str {
    match breaks::script_of(text) {
        "" => "en",
        l => l,
    }
}

/// Lines no wider than `widest`, as few and as even as they can be.
pub(super) fn wrapped(
    text: &str,
    language: &str,
    widest: f32,
    style: &Style,
    letters: &mut impl Measure,
) -> Vec<String> {
    let given: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if given.iter().all(|l| letters.width(l, style) <= widest) {
        return given.iter().map(|l| l.to_string()).collect();
    }
    let all = given.join(if breaks::unspaced(language) { "" } else { " " });
    captions::balanced(&all, language, widest, style, letters)
}

/// What is said in what is made, on its own clock: the words of each input where its stretches went, or
/// those of the sound that takes their place.
fn listened(w: &Wish, work: &Work) -> Vec<Heard> {
    let hear = |src: &Source, stretches: &[(f64, f64)]| {
        let ask = Ask {
            within: facts::around(stretches, src),
            ..Ask::default()
        };
        facts::heard(src, &ask, &Cache::about(&src.path, true), |_, _| {})
    };
    let later = |h: &mut Heard| {
        for x in &mut h.words {
            x.start = (x.start + w.delay).max(0.0);
            x.end = (x.end + w.delay).max(0.0);
        }
        h.words.retain(|x| x.end > x.start);
    };
    if let Some(file) = &w.audio {
        let end = work.seconds();
        let mut h = hear(&Source::any(file), &[(0.0, end)]);
        h.words.retain(|x| x.start < end);
        later(&mut h);
        return vec![h];
    }
    let mut out = vec![];
    for (i, p) in work.parts.iter().enumerate() {
        if !p.src.sound {
            continue;
        }
        let timing = work.timing(i, w.speed);
        let mut h = hear(&p.src, &timing.stretches);
        h.words = h
            .words
            .iter()
            .flat_map(|x| {
                timing.went(x.start, x.end).map(move |(start, end)| Word {
                    start,
                    end,
                    ..x.clone()
                })
            })
            .collect();
        h.words.sort_by(|a, b| a.start.total_cmp(&b.start));
        later(&mut h);
        out.push(h);
    }
    out
}

/// The cues of a file, or what is heard, as pages on the output's clock. None: no captions are wanted.
pub fn said(w: &Wish, work: &Work) -> Option<Said> {
    Some(of(w, work, w.captions.as_deref()?))
}

/// The language that a file of captions says in its name: `talk.fr.srt`, `ja.srt`, `talk_pt-BR.vtt`.
fn named(path: &str) -> Option<String> {
    let stem = std::path::Path::new(path).file_stem()?.to_str()?;
    let last = stem.rsplit(['.', '_', ' ']).next()?.to_lowercase();
    let code = last
        .split('-')
        .next_back()
        .filter(|c| c.len() == 2 && last.len() != 5);
    let code = code.unwrap_or(last.split('-').next()?).to_string();
    ffskill::tools::caption::is_language(&code).then_some(code)
}

/// The same for one file of captions, or `auto`.
pub fn of(w: &Wish, work: &Work, wanted: &str) -> Said {
    let mut f = work.frame;
    // in a file of their own a line is as long as it is read best, about 42 letters
    let mut widest = 0.0;
    if !w.burned() {
        (f.width, f.height) = (1920, 1080);
        widest = 1134.0;
    }
    let size = f.width.min(f.height) as f32 * if f.height > f.width { 0.058 } else { 0.05 };
    if widest == 0.0 {
        widest = f.width as f32 * room(w, &f) as f32;
    }
    let mut look = Look::named("plain", size);
    if w.letters_ink != Ink::WHITE {
        (look.style, look.accent) = (inked(look.style, w.letters_ink), w.letters_ink);
    }
    let mut letters = Letters::new("en", &[]);
    if wanted == "auto" {
        let shape = Shape::subtitles(widest, 2);
        let (mut out, mut from, mut language) = (vec![], String::new(), String::from("en"));
        let mut odd = vec![];
        {
            let mut width = captions::spaced(&mut letters, &look.style);
            for h in listened(w, work) {
                out.extend(pages(&h.words, &h.language, &shape, |t| width(t)));
                odd.extend(h.words.iter().cloned());
                (from, language) = (h.from, h.language);
            }
        }
        // two that melt into each other may both speak for a moment
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        // the last one stays to be read, but not longer than there is a picture
        let end = work.seconds();
        for p in &mut out {
            p.end = p.end.min(end);
        }
        if out.is_empty() {
            note("nobody says anything: there are no captions");
        }
        return Said {
            report: None,
            original: vec![],
            did: format!("captions from {from}{}", captions::doubtful(&odd)),
            clock_mismatch: None,
            pages: out,
            language,
            look,
            letters,
        };
    }
    let (cues, ids) = ffskill::captions::parse_srt_with_ids(wanted);
    if cues.is_empty() {
        die_hint(
            format!("--captions {wanted}: no cue can be read in it"),
            "it has to be .srt or .vtt",
        );
    }
    let end = work.seconds();
    let single = w.inputs.len() == 1;
    let current_cuts = single && !work.whole(w);
    let prior = single
        .then(|| super::chain::prior_edit(&w.inputs[0].path))
        .flatten();
    let mut clock_mismatch = None;
    let mut steps: Vec<Vec<Timing>> = vec![];
    let mut src_seconds = work.source_seconds;
    if w.caption_clock_explicit && w.caption_source {
        if let Some(p) = prior {
            src_seconds = p.source_seconds;
            steps.extend(p.steps);
        } else if single && !current_cuts {
            note(format!(
                "--caption-clock source: no saved cut map for {}, so the times in {wanted} stay as they are",
                w.inputs[0].path,
            ));
        }
    } else if !w.caption_clock_explicit
        && let Some(p) = &prior
    {
        // Check against the edited input's duration (not the newly shortened output) before applying
        // any current-call timing changes.
        let input_end = work.parts[0].src.seconds;
        let same_stem =
            super::chain::looks_like_source_sidecar(wanted, &w.inputs[0].path, &p.source);
        // the last cue of a file timed to the edited clip may linger past its end, not begin there
        let past_end = cues
            .iter()
            .any(|c| c.0 >= input_end && c.1 <= p.source_seconds + 0.05);
        let shifted = if same_stem || past_end {
            shifted_cues(&cues, &p.steps)
        } else {
            vec![]
        };
        if !shifted.is_empty() {
            note(format!(
                "{wanted} looks timed to pre-cut source {} ({} of {} cues shift across removed cuts in {}); run in one edit call or pass --caption-clock source to remap",
                p.source,
                shifted.len(),
                cues.len(),
                w.inputs[0].path,
            ));
            clock_mismatch = Some(format!(
                "{} of {} cues in {wanted} still use pre-cut source timing from {} (first shifted cue #{})",
                shifted.len(),
                cues.len(),
                p.source,
                shifted[0],
            ));
        }
    }
    let used_prior = !steps.is_empty();
    if w.caption_source {
        steps.push(work.source_clock(w.speed));
    }
    let mut losses = vec![];
    let mut mapped = vec![];
    for (index, cue) in cues.iter().enumerate() {
        let (a, b) = (cue.0, cue.1);
        let mut reason = None;
        let windows = if !steps.is_empty() {
            if a < 0. || b > src_seconds + 1e-6 {
                reason = Some("outside_source");
            }
            let mut cur = vec![(a.max(0.), b.min(src_seconds))];
            for parts in &steps {
                if reason.is_none() && cur.iter().any(|&(ca, cb)| !covered_by(parts, ca, cb)) {
                    reason = Some("source_removed");
                }
                cur = Timing::step(parts, &cur);
            }
            cur
        } else {
            vec![(a, b)]
        };
        let before = mapped.len();
        for (start, until) in windows {
            if start >= end || until > end + 1e-6 {
                reason.get_or_insert("outside_output");
            }
            if until.min(end) - start <= 0.02 {
                reason.get_or_insert("too_short");
            } else if cue.2.trim().is_empty()
                || (w.burned() && ffskill::captions::strip_markup(&cue.2).trim().is_empty())
            {
                reason = Some("empty_text");
            } else {
                mapped.push(((start, until), index));
            }
        }
        if mapped.len() == before {
            reason.get_or_insert("too_short");
        }
        if let Some(reason) = reason {
            let action = if mapped.len() == before {
                "dropped"
            } else {
                "truncated"
            };
            losses.push(
                serde_json::json!({"cue":index+1,"id":ids[index],"start":a,"end":b,
                "action":action,"reason":reason}),
            );
        }
    }
    let clock = if w.caption_source { "source" } else { "output" };
    if !losses.is_empty() {
        note(format!(
            "{} cues dropped or shortened on the {clock} clock in {wanted} (see caption_reports in --json)",
            losses.len()
        ));
    }
    let all: String = cues.iter().map(|c| c.2.as_str()).collect();
    let language = language_of(&all);
    letters = Letters::new(language, &[]);
    let mut entries: Vec<_> = mapped
        .into_iter()
        .map(|((start, until), index)| {
            let c = &cues[index];
            let end = until.min(end);
            let lines = if w.burned() {
                let text = ffskill::captions::strip_markup(&c.2);
                wrapped(&text, language, widest, &look.style, &mut letters)
            } else {
                // a file of captions stays as somebody wrote it
                c.2.lines().map(|l| l.trim().to_string()).collect()
            };
            let lines = lines
                .into_iter()
                .filter(|l| !l.is_empty())
                .map(|text| vec![Unit { text, start, end }])
                .collect();
            (
                Page { start, end, lines },
                (index + 1, ids[index].clone(), c.0, c.1),
            )
        })
        .filter(|(p, _)| p.end - p.start > 0.02 && !p.lines.is_empty())
        .collect();
    entries.sort_by(|a, b| a.0.start.total_cmp(&b.0.start));
    let (out, original): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
    look.lines = out.iter().map(|p| p.lines.len()).max().unwrap_or(1).max(2);
    if out.is_empty() {
        note("no cue falls into what is kept: there are no captions");
    }
    let remapped = used_prior || (w.caption_source && !work.whole(w));
    Said {
        original,
        report: Some(
            serde_json::json!({"file":wanted,"clock":clock,"input_cues":cues.len(),"output_cues":out.len(),"losses":losses}),
        ),
        did: if remapped {
            format!("{} captions (remapped to the edited timeline)", out.len())
        } else {
            format!("{} captions", out.len())
        },
        clock_mismatch,
        pages: out,
        language: named(wanted).unwrap_or_else(|| language.into()),
        look,
        letters,
    }
}

/// Whether the stretches of `parts` cover `[a, b]` without a removed gap.
fn covered_by(parts: &[Timing], a: f64, b: f64) -> bool {
    let mut covered = parts
        .iter()
        .flat_map(|p| &p.stretches)
        .filter(|(x, y)| *x < b && *y > a)
        .copied()
        .collect::<Vec<_>>();
    covered.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut through = a;
    for (x, y) in covered {
        if x > through + 1e-6 {
            break;
        }
        through = through.max(y);
    }
    through + 1e-6 >= b
}

/// 1-based indices of cues whose timestamps change when mapped through a prior edit's timing steps.
fn shifted_cues(cues: &[(f64, f64, String)], steps: &[Vec<Timing>]) -> Vec<usize> {
    cues.iter()
        .enumerate()
        .filter_map(|(idx, &(a, b, _))| {
            let mapped = Timing::through(steps, a, b);
            let unchanged = mapped.len() == 1
                && (mapped[0].0 - a).abs() <= 0.05
                && (mapped[0].1 - b).abs() <= 0.05;
            (!unchanged).then_some(idx + 1)
        })
        .collect()
}

/// The captions as the text of a `.srt`, a `.vtt` or, without times, a `.txt`.
pub fn file(said: &Said, ext: &str) -> String {
    if ext == "txt" {
        let gap = if breaks::unspaced(&said.language) {
            ""
        } else {
            " "
        };
        let mut text = String::new();
        for p in &said.pages {
            let t = p.text().replace('\n', gap);
            text.push_str(ffskill::captions::strip_markup(&t).trim());
            // a sentence is a line
            text.push_str(if pace::ends_sentence(&t) { "\n" } else { gap });
        }
        return format!("{}\n", text.trim_end());
    }
    let clock = |t: f64| {
        let ms = (t * 1000.0).round() as u64;
        let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
        let point = if ext == "vtt" { '.' } else { ',' };
        format!("{h:02}:{m:02}:{s:02}{point}{:03}", ms % 1000)
    };
    let mut text = String::from(if ext == "vtt" { "WEBVTT\n\n" } else { "" });
    for (i, p) in said.pages.iter().enumerate() {
        if ext != "vtt" {
            text.push_str(&format!("{}\n", i + 1));
        }
        let (a, b) = (clock(p.start), clock(p.end));
        text.push_str(&format!("{a} --> {b}\n{}\n\n", p.text()));
    }
    text
}

/// What letters already fill: a stretch of the frame's height, for a while.
pub(super) struct Filled {
    pub high: (f64, f64),
    pub span: (u64, u64),
}

/// Everything written on the picture, drawn as films of their own.
pub fn over(w: &Wish, work: &Work, dir: &str, said: Option<&mut Said>, g: &mut Graph) -> Vec<Over> {
    let f = &work.frame;
    let (edges, room) = (safe(w, f), room(w, f));
    let mut out = vec![];
    let mut filled: Vec<Filled> = vec![];
    // the heights something else fills in this time
    let taken = |filled: &[Filled], span: (u64, u64)| -> Vec<(f64, f64)> {
        let meets = |x: &&Filled| x.span.0 < span.1 && span.0 < x.span.1;
        filled.iter().filter(meets).map(|x| x.high).collect()
    };
    if let Some(s) = said
        && w.burned()
    {
        let mut omitted = 0;
        let mut picture_loss = |i: usize, shown: Option<u64>, reason: &str| {
            if shown.is_none() {
                omitted += 1;
            }
            if let Some(report) = &mut s.report {
                let (cue, id, start, end) = &s.original[i];
                let page = &s.pages[i];
                let action = if shown.is_some() {
                    "truncated"
                } else {
                    "dropped"
                };
                let mut loss = serde_json::json!({
                    "cue":cue,"id":id,"start":start,"end":end,"action":action,
                    "target":"picture","reason":reason,
                    "output_start":page.start,"output_end":page.end
                });
                if let Some(from) = shown {
                    loss["visible_start"] = serde_json::json!(f.seconds(from));
                }
                report["losses"].as_array_mut().unwrap().push(loss);
            }
        };
        if !s.pages.is_empty() {
            let (_, bh) = band(f, &s.look);
            let tall = s.look.lines as f64 * s.look.step() as f64 / f.height as f64;
            // two speak at once: the one who came later stands above
            let grouped = rows_by(s.pages.iter().cloned().enumerate().collect(), |(_, p)| p);
            for (row, group) in grouped.into_iter().enumerate() {
                let middle = 1.0 - edges.bottom - tall * (row as f64 * 1.1 + 0.5);
                if middle - tall / 2.0 < 0.0 {
                    for (i, _) in group {
                        picture_loss(i, None, "row_capacity");
                    }
                    continue;
                }
                let (indices, own): (Vec<_>, Vec<_>) = group.into_iter().unzip();
                let file = format!("{dir}/captions{row}.mov");
                let film = drawn::film(&own, f, &s.look, room, &mut s.letters, &file);
                for (i, shown, reason) in film.changed {
                    picture_loss(indices[i], shown, reason);
                }
                missing(&film.missing);
                filled.push(Filled {
                    high: (middle - tall / 2.0, middle + tall / 2.0),
                    span: match row {
                        0 => (0, f.frames),
                        _ => (
                            own.first().map_or(0, |p| f.at(p.start)),
                            own.last().map_or(f.frames, |p| f.at(p.end)),
                        ),
                    },
                });
                out.push(Over {
                    input: g.input(&["-i".into(), file]),
                    before: String::new(),
                    at: format!("0:{}", top(f, bh, middle)),
                    stays: false,
                });
            }
        }
        let burned = s.pages.len() - omitted;
        if let Some(report) = &mut s.report {
            report["burned_cues"] = serde_json::json!(burned);
            if !w.tracked() && super::beside(w).next().is_none() {
                report["output_cues"] = serde_json::json!(burned);
            }
        }
        if omitted > 0 {
            note(format!(
                "{omitted} captions are left out: no available frames or rows on the picture"
            ));
            g.did.push(format!("{burned} captions on the picture"));
        } else {
            g.did.push(s.did.clone());
        }
    }
    if w.downwards {
        super::downwards::over(w, work, dir, &edges, &filled, g, &mut out);
        return out;
    }
    if let Some(t) = w.title.as_deref().filter(|t| !t.trim().is_empty())
        && !work.sound_only()
    {
        let language = language_of(t);
        let mut letters = Letters::new(language, &[]);
        let mut title = Title::laid_out(t.trim(), language, f, room, &mut letters);
        title.frames = f.at(3.0).min(f.frames);
        let tall = title.height() as f64 / f.height as f64;
        let (high, low) = (
            edges.top + tall / 2.0 + 0.01,
            1.0 - edges.bottom - tall / 2.0 - 0.01,
        );
        let span = (0, title.frames);
        let taken = taken(&filled, span);
        title.at = free(&[high, low], (high, low), tall, &work.faces, span, &taken);
        filled.push(Filled {
            high: (title.at - tall / 2.0, title.at + tall / 2.0),
            span,
        });
        let file = format!("{dir}/title.mov");
        let (_, h) = drawn::title_film(&title, f, &mut letters, &file);
        out.push(Over {
            input: g.input(&["-i".into(), file]),
            before: String::new(),
            at: format!("0:{}", top(f, h, title.at)),
            stays: false,
        });
        g.did.push("a title over the first seconds".into());
    }
    for (n, l) in w.letters.iter().enumerate() {
        let span = (
            f.at(l.from),
            l.to.map_or(f.frames, |t| f.at(t).min(f.frames)),
        );
        if span.1 <= span.0 {
            continue;
        }
        let block = laid(w, f, l, room);
        missing(&block.missing);
        let (wide, tall) = (block.width as f64, block.height as f64);
        let part = tall / f.height as f64;
        let (fw, fh) = (f.width as f64, f.height as f64);
        let (x, y) = match w.letters_at {
            Some(at) => at.corner((wide, tall), (fw, fh), &edges),
            None => {
                let (high, low) = (edges.top + part / 2.0, 1.0 - edges.bottom - part / 2.0);
                let taken = taken(&filled, span);
                let y = free(&[low, high], (high, low), part, &work.faces, span, &taken);
                let middle = At::Side(0.5, 0.0).corner((wide, tall), (fw, fh), &edges);
                (middle.0, y * fh - tall / 2.0)
            }
        };
        // without a named place they stand in the middle as the captions do, clear of the buttons of any app
        let middle = matches!(w.letters_at, None | Some(At::Side(0.5, _)));
        let x = if w.place.is_none() && middle {
            (fw - wide) / 2.0
        } else {
            x
        };
        filled.push(Filled {
            high: (y / fh, (y + tall) / fh),
            span,
        });
        let file = format!("{dir}/letters{n}.mov");
        out.push(laid_over(&block, span, (x, y), &file, f, g));
        g.did.push(told(l, span, f));
    }
    out
}

/// A block of letters as a film of its own, its upper left corner at a pixel of the picture.
pub(super) fn laid_over(
    block: &drawn::Block,
    span: (u64, u64),
    (x, y): (f64, f64),
    file: &str,
    f: &Frame,
    g: &mut Graph,
) -> Over {
    drawn::block_film(block, span.1 - span.0, f.rate, file);
    let around = block.around as f64;
    let begin = if span.0 == 0 {
        String::new()
    } else {
        format!("setpts=round(PTS+{:.6}/TB),", f.seconds(span.0))
    };
    let even = |v: f64| (v / 2.0).round() as i64 * 2;
    Over {
        input: g.input(&["-i".into(), file.into()]),
        before: begin,
        at: format!("{}:{}", even(x - around), even(y - around)),
        stays: false,
    }
}

/// What was written and when, in a few words.
pub(super) fn told(l: &Wanted, span: (u64, u64), f: &Frame) -> String {
    match l.to {
        _ if span == (0, f.frames) => format!("{:?} on the picture", l.text),
        Some(t) => format!("{:?} from {} to {} s", l.text, short(l.from), short(t)),
        None => format!("{:?} from {} s on", l.text, short(l.from)),
    }
}

fn short(t: f64) -> String {
    ffskill::py::g((t * 100.0).round() / 100.0)
}

pub(super) fn missing(letters: &str) {
    if !letters.is_empty() {
        note(format!(
            "no font on this machine has {letters}: those letters are missing"
        ));
    }
}

/// Letters of another colour; dark ones are read against a light edge.
pub(super) fn inked(style: Style, ink: Ink) -> Style {
    let dark = ink.0 as u32 * 3 + ink.1 as u32 * 6 + (ink.2 as u32) < 900;
    let style = Style { ink, ..style };
    if !dark {
        return style;
    }
    Style {
        edge_ink: Ink::WHITE,
        drop_ink: Ink::NONE,
        ..style
    }
}

/// The letters somebody wants, in lines, as large as they are wanted or as they fit.
fn laid(w: &Wish, f: &Frame, l: &Wanted, room: f64) -> drawn::Block {
    let text = l.text.replace("\\n", "\n");
    let language = language_of(&text);
    let mut letters = Letters::new(language, &[]);
    let widest = (f.width as f64 * room) as f32;
    let align = match w.letters_at {
        Some(At::Side(a, _)) => a as f32,
        Some(At::Corner(..)) => 0.0,
        _ => 0.5,
    };
    let mut draw = |size: f32| {
        let style = inked(Style::caption(size), w.letters_ink);
        let lines = wrapped(&text, language, widest, &style, &mut letters);
        drawn::block(&lines, &style, align, &mut letters)
    };
    let size = match w.letters_size {
        Some(LetterSize::Pixels(p)) => p,
        Some(LetterSize::Part(p)) => p * f.height as f64,
        None => f.width.min(f.height) as f64 * 0.075,
    } as f32;
    let block = draw(size);
    let edges = safe(w, f);
    let highest = f.height as f32 * (1.0 - edges.top - edges.bottom) as f32;
    let k = (widest / block.width.max(1.0)).min(highest / block.height.max(1.0));
    if k < 1.0 { draw(size * k) } else { block }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::chain::looks_like_source_sidecar;

    #[test]
    fn shifted_cues_flags_cues_crossing_or_following_a_cut() {
        let steps = vec![vec![Timing {
            stretches: vec![(0.0, 4.0), (6.0, 10.0)],
            begins: 0.0,
            speed: 1.0,
        }]];
        let cues = vec![
            (1.0, 1.8, "before".into()),
            (3.4, 6.6, "across".into()),
            (7.0, 7.8, "after".into()),
        ];
        assert_eq!(shifted_cues(&cues, &steps), vec![2, 3]);
    }

    #[test]
    fn shifted_cues_composes_prior_cut_with_later_speed() {
        let steps = vec![
            vec![Timing {
                stretches: vec![(0.0, 4.0), (6.0, 10.0)],
                begins: 0.0,
                speed: 1.0,
            }],
            vec![Timing {
                stretches: vec![(0.0, 8.0)],
                begins: 0.0,
                speed: 2.0,
            }],
        ];
        let mapped = Timing::through(&steps, 7.0, 7.8);
        assert_eq!(mapped.len(), 1);
        assert!((mapped[0].0 - 2.5).abs() < 1e-6);
        assert!((mapped[0].1 - 2.9).abs() < 1e-6);
    }

    #[test]
    fn a_cue_put_back_together_by_a_later_call_is_not_shifted() {
        let one = |stretches, begins| Timing {
            stretches,
            begins,
            speed: 1.0,
        };
        // seconds 0-2, 4-6 and 2-4, then the middle two seconds out: 0-4 in their order again
        let steps = vec![
            vec![
                one(vec![(0.0, 2.0)], 0.0),
                one(vec![(4.0, 6.0)], 2.0),
                one(vec![(2.0, 4.0)], 4.0),
            ],
            vec![one(vec![(0.0, 2.0), (4.0, 6.0)], 0.0)],
        ];
        assert_eq!(Timing::through(&steps, 1.5, 2.5), vec![(1.5, 2.5)]);
        assert!(shifted_cues(&[(1.5, 2.5, "One".into())], &steps).is_empty());
        // what stays apart stays two
        assert_eq!(Timing::through(&steps[..1], 1.5, 2.5).len(), 2);
        // and so does a gap of 10 ms: a third call that keeps only that has nothing of the cue
        let mut short = steps;
        short[1] = vec![one(vec![(0.0, 2.0), (3.99, 6.0)], 0.0)];
        assert_eq!(Timing::through(&short, 1.5, 2.5).len(), 2);
        short.push(vec![one(vec![(2.0, 2.01)], 0.0)]);
        assert!(
            Timing::through(&short, 1.5, 2.5)
                .iter()
                .all(|r| r.1 - r.0 < 1e-6)
        );
    }

    #[test]
    fn looks_like_source_sidecar_distinguishes_source_from_output_srt() {
        assert!(looks_like_source_sidecar("talk.srt", "cut.mp4", "talk.mp4"));
        assert!(looks_like_source_sidecar(
            "talk.en.srt",
            "cut.mp4",
            "talk.mkv"
        ));
        assert!(!looks_like_source_sidecar("cut.srt", "cut.mp4", "talk.mp4"));
        assert!(!looks_like_source_sidecar(
            "other.srt",
            "cut.mp4",
            "talk.mp4"
        ));
    }
}
