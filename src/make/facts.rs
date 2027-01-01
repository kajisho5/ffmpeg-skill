//! What is so about a source, whatever is done with it: what is said in it and when, where the faces
//! are, where one shot ends. Found out once and kept.

use super::cache::{Cache, short as few};
use super::listen;
use super::sound;
use super::source::Source;
use editing::edit::Edit;
use editing::facts::{Face, Heard, Look, Seen, Word};
use editing::pace;
use ffskill::heard;
use ffskill::see;
use ffskill::state::{die_hint, joined, warn};
use senses::faces::Finder;
use senses::murmur;
use senses::whisper::Track;
use serde_json::{Value, json};

/// Looks at the picture per second.
pub const LOOKS: f64 = 5.0;
/// Up to this long, all of a source is looked at while it is listened to.
const LOOK_AT_ALL: f64 = 180.0;

/// How the words are to be found out.
#[derive(Default)]
pub struct Ask {
    /// A cue file of the caller's.
    pub file: Option<String>,
    pub language: Option<String>,
    pub model: Option<String>,
    /// The only stretches of the source to listen to, one after the other; all of it when there is none.
    pub within: Vec<(f64, f64)>,
}

/// What an edit uses, a little wider, when that is less than the source: of a talk of an hour only the two
/// minutes asked for are listened to.
pub fn hull(e: &Edit, src: &Source) -> Vec<(f64, f64)> {
    if e.full_transcript && !e.fix.is_empty() {
        return vec![];
    }
    around(&e.only, src)
}

/// The same for stretches of a source.
pub fn around(stretches: &[(f64, f64)], src: &Source) -> Vec<(f64, f64)> {
    let mut wide: Vec<(f64, f64)> = stretches
        .iter()
        .map(|s| ((s.0 - 1.5).max(0.0), (s.1 + 1.5).min(src.seconds)))
        .collect();
    wide.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in wide {
        match out.last_mut() {
            Some(o) if a - o.1 < 5.0 => o.1 = o.1.max(b),
            _ => out.push((a, b)),
        }
    }
    let long: f64 = out.iter().map(|o| o.1 - o.0).sum();
    if long < 0.8 * src.seconds {
        out
    } else {
        vec![]
    }
}

/// `told`: the seconds listened to and the words so far, while it goes on.
pub fn heard(src: &Source, ask: &Ask, cache: &Cache, told: impl FnMut(f64, &[Word])) -> Heard {
    recording(src, ask, cache, told, None)
}

fn recording(
    src: &Source,
    ask: &Ask,
    cache: &Cache,
    told: impl FnMut(f64, &[Word]),
    raw: Option<&mut Vec<Value>>,
) -> Heard {
    let nothing = || Heard::new(vec![], vec![], String::new(), String::new(), false);
    let mut out = nothing();
    let model = if ask.file.is_some() {
        None
    } else {
        listen::model(ask.model.as_deref())
    };
    if let (None, None, Some(m)) = (&ask.file, &model, &ask.model) {
        die_hint(
            format!("the speech model {m:?} is not here"),
            format!("ffmpeg-skill setup speech --model {m}"),
        );
    }
    if src.sound {
        let within: Vec<Value> = ask
            .within
            .iter()
            .map(|w| json!([few(w.0), few(w.1)]))
            .collect();
        // read from the first to the last of them
        let hull = ask
            .within
            .first()
            .zip(ask.within.last())
            .map(|(a, b)| (a.0, b.1));
        let on = json!({"model": model.as_ref().map(|m| ffskill::listener::known(&m.1)), "language": ask.language, "within": within, "ums": 2});
        let waiting = || {
            super::going_on("another run is listening to this file: waiting for what it hears ...")
        };
        let kept = cache.once_heard((&src.path, "a:0"), "heard", &on, waiting, || {
            let mut out = nothing();
            let sound::Ear { pcm, chances } = sound::ear(src, hull);
            let mut all = vec![];
            let zero = hull.map_or(0.0, |h| h.0);
            let parts = ask.within.iter().map(|w| (w.0 - zero, w.1 - zero));
            let parts: Vec<_> = parts.filter(|_| ask.within.len() > 1).collect();
            if let Some(m) = &model {
                let lang = ask.language.as_deref();
                let track = Track {
                    pcm: &pcm,
                    chances: &chances,
                    within: &parts,
                };
                let said = listen::hear(track, m, lang, heard::thinking_aloud, told);
                (out.language, out.from, out.known) = (said.language, said.from, true);
                all = said.words;
            }
            // Capture model output before fillers are removed or punctuation moves.
            if let Some(raw) = raw {
                raw.extend(all.iter().map(|w| {
                    json!([
                        w.text,
                        few(w.start + zero),
                        few(w.end + zero),
                        few(w.sure as f64)
                    ])
                }));
            }
            out.speech = pace::speech(&pcm, &chances, &all);
            (out.words, out.ums) = heard::apart(all, &out.language);
            // what still sounds between a word and the "um" it runs into is the beginning of the "um", or
            // the word drawn out while somebody thinks
            for u in &mut out.ums {
                let word = out.words.iter().rfind(|w| w.end <= u.0 + 0.02);
                if let Some(end) = word.map(|w| w.end) {
                    let on = out.speech.iter().any(|s| s.0 <= end && u.0 <= s.1);
                    if on && u.0 - end < 0.6 {
                        u.0 = u.0.min(end + 0.04);
                    }
                }
            }
            // Where an "um" ends whisper only guesses: the sound itself says it. The ear for that was taught
            // with English talk; for any other language what whisper heard stays, but for what belongs to a
            // word.
            let words: Vec<_> = out.words.iter().map(|w| (w.start, w.end)).collect();
            if out.language != "en" {
                out.ums = murmur::sparing(std::mem::take(&mut out.ums), &words);
            } else {
                out.ums = murmur::hesitating(&pcm, &out.ums, &words);
                let listened = |u: &(f64, f64)| parts.iter().any(|p| p.0 <= u.0 && u.1 <= p.1);
                out.ums.retain(|u| parts.is_empty() || listened(u));
            }
            if let Some((from, _)) = hull {
                for w in &mut out.words {
                    (w.start, w.end) = (w.start + from, w.end + from);
                }
                for s in out.speech.iter_mut().chain(&mut out.ums) {
                    *s = (s.0 + from, s.1 + from);
                }
            }
            Some(to_json(&out))
        });
        out = kept
            .and_then(|kept| from_json(&kept))
            .unwrap_or_else(nothing);
    }
    if let Some(f) = &ask.file {
        let said = listen::from_file(f, ask.language.as_deref().unwrap_or(""));
        out.cue_starts = said.cue_starts;
        (out.words, out.language, out.from, out.known) =
            (said.words, said.language, said.from, true);
    }
    // a listener that heard nothing knows better than a detector that a tune woke up
    let speech = match (out.known, out.words.is_empty()) {
        (true, true) => vec![],
        (true, false) => {
            let um = |u: &(f64, f64)| Word {
                text: String::new(),
                start: u.0,
                end: u.1,
                sure: 1.0,
            };
            let all: Vec<Word> = out
                .words
                .iter()
                .cloned()
                .chain(out.ums.iter().map(um))
                .collect();
            pace::worded(out.speech, &all)
        }
        _ => out.speech,
    };
    let ums = out.ums;
    let mut h = Heard::new(out.words, speech, out.language, out.from, out.known);
    h.cue_starts = out.cue_starts;
    h.ums = ums;
    h
}

fn to_json(h: &Heard) -> Value {
    json!({
        "language": h.language,
        "from": h.from,
        "known": h.known,
        "words": h.words.iter().map(|w| json!([w.text, few(w.start), few(w.end), few(w.sure as f64)])).collect::<Vec<_>>(),
        "speech": h.speech.iter().map(|s| json!([few(s.0), few(s.1)])).collect::<Vec<_>>(),
        "ums": h.ums.iter().map(|s| json!([few(s.0), few(s.1)])).collect::<Vec<_>>(),
    })
}

fn from_json(v: &Value) -> Option<Heard> {
    let pair = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?));
    let word = |w: &Value| {
        Some(Word {
            text: w[0].as_str()?.into(),
            start: w[1].as_f64()?,
            end: w[2].as_f64()?,
            sure: w[3].as_f64()? as f32,
        })
    };
    let mut h = Heard::new(
        v["words"]
            .as_array()?
            .iter()
            .map(word)
            .collect::<Option<_>>()?,
        v["speech"]
            .as_array()?
            .iter()
            .map(pair)
            .collect::<Option<_>>()?,
        v["language"].as_str()?.into(),
        v["from"].as_str()?.into(),
        v["known"].as_bool()?,
    );
    h.ums = v["ums"]
        .as_array()?
        .iter()
        .map(pair)
        .collect::<Option<_>>()?;
    Some(h)
}

pub(super) fn seen_to_json(s: &Seen) -> Value {
    let face = |f: &Face| -> Value {
        let mut n = vec![f.score, f.x, f.y, f.w, f.h];
        n.extend(f.marks.iter().flat_map(|m| [m.0, m.1]));
        n.into_iter()
            .map(|v| json!((v as f64 * 1e4).round() / 1e4))
            .collect()
    };
    json!({
        "looks": s.looks.iter().map(|l| json!([few(l.t), l.faces.iter().map(face).collect::<Vec<_>>()])).collect::<Vec<_>>(),
        "cuts": s.cuts.iter().map(|c| few(*c)).collect::<Vec<_>>(),
        "written": editing::page::written(s),
    })
}

pub(super) fn seen_from_json(v: &Value) -> Option<Seen> {
    let face = |f: &Value| -> Option<Face> {
        let n: Vec<f32> = f
            .as_array()?
            .iter()
            .map(|x| x.as_f64().map(|x| x as f32))
            .collect::<Option<_>>()?;
        (n.len() == 15).then(|| Face {
            score: n[0],
            x: n[1],
            y: n[2],
            w: n[3],
            h: n[4],
            marks: std::array::from_fn(|i| (n[5 + 2 * i], n[6 + 2 * i])),
        })
    };
    let look = |l: &Value| {
        Some(Look {
            t: l[0].as_f64()?,
            faces: l[1].as_array()?.iter().map(face).collect::<Option<_>>()?,
        })
    };
    Some(Seen {
        looks: v["looks"]
            .as_array()?
            .iter()
            .map(look)
            .collect::<Option<_>>()?,
        cuts: v["cuts"]
            .as_array()?
            .iter()
            .map(Value::as_f64)
            .collect::<Option<_>>()?,
        written: editing::page::read_written(&v["written"])?,
    })
}

/// The faces and the cuts around one moment, for a picture of it. A line that stands there now and then is not told from the scene
/// in so little: that takes [`seen`].
pub fn seen_at(src: &Source, at: f64, cache: &Cache) -> Seen {
    // at the same moments as when all of it is looked at, for the same frame
    let from = ((at - 1.0).max(0.0) * LOOKS).floor() / LOOKS;
    let around = (from, (at + 1.0).min(src.seconds));
    in_runs(src, vec![around], cache)
}

/// The faces, the cuts and the subtitles in some stretches of the source.
pub fn seen(src: &Source, spans: &[(f64, f64)], cache: &Cache) -> Seen {
    // stretches a few seconds apart are read in one go
    let mut runs: Vec<(f64, f64)> = vec![];
    if src.seconds <= LOOK_AT_ALL {
        runs.push((0.0, src.seconds));
    } else {
        let mut spans = spans.to_vec();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        for k in spans {
            match runs.last_mut() {
                Some(r) if k.0 - r.1 < 5.0 => r.1 = r.1.max(k.1),
                _ => runs.push(k),
            }
        }
    }
    in_runs(src, runs, cache)
}

fn in_runs(src: &Source, runs: Vec<(f64, f64)>, cache: &Cache) -> Seen {
    let mut finder: Option<Finder> = None;
    let mut all = Seen::default();
    // a look that failed is not a look that found nobody
    let mut blind: Option<String> = None;
    for (from, to) in runs {
        let on =
            json!({"from": few(from), "to": few(to), "rate": LOOKS, "sampling":"scene-pts-v2"});
        let kept = cache.once(
            "seen",
            &on,
            || {},
            || {
                if finder.is_none() {
                    super::going_on("looking for faces ...");
                }
                let finder = finder.get_or_insert_with(Finder::new);
                match see::look(finder, &src.path, src.shown, from, to, LOOKS) {
                    Ok(seen) => Some(seen_to_json(&seen)),
                    Err(why) => {
                        blind = Some(why);
                        None
                    }
                }
            },
        );
        all.add(kept.and_then(|k| seen_from_json(&k)).unwrap_or_default());
    }
    if let Some(why) = blind {
        warn(
            &format!("nobody could look for faces in {}: {why}", src.path),
            "faces_not_looked_for",
            vec![],
        );
    }
    all
}

/// Listen, and look at the same time where the source is short enough to look at all of it.
pub fn both(
    src: &Source,
    ask: &Ask,
    cache: &Cache,
    raw: Option<&mut Vec<Value>>,
) -> (Heard, Option<Seen>) {
    std::thread::scope(|s| {
        let eyes = (src.seconds <= LOOK_AT_ALL).then(|| s.spawn(|| seen(src, &[], cache)));
        let h = recording(src, ask, cache, |_, _| {}, raw);
        (h, eyes.map(joined))
    })
}
