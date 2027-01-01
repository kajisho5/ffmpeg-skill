//! What is said in a file, for the single tools that need words: heard by this program itself, with the
//! speech model of this machine (`ffmpeg-skill setup speech`), and kept, so that the next tool does not
//! have to listen again.

use crate::analysis::run_analysis;
use crate::cache::{Cache, short};
use crate::listen;
use crate::listener;
use crate::runner::ffmpeg_base;
use crate::state::{DieOpts, die_with, info, note};
use crate::text_tables::{FILLER_AMBIGUOUS, FILLER_WORDS};
use crate::words::{Timed, Trim, fillers, plain};
pub use editing::facts::Word;
use editing::pages::{Shape, pages};
use senses::whisper::{Manner, Track};
use serde_json::{Value, json};
use std::path::PathBuf;

/// What a tool was asked about the words.
#[derive(Default)]
pub struct Ask<'a> {
    /// Which sound track, counted from 0.
    pub stream: i128,
    pub language: Option<&'a str>,
    pub model: Option<&'a str>,
    pub engine: Option<&'a str>,
    /// Whether the "um" and the "えー" are wanted too, which whisper leaves out of what it writes.
    pub fillers: bool,
    /// The only part of the track to listen to, from and to.
    pub within: Option<(f64, f64)>,
    /// Names as they are to be written.
    pub names: &'a [String],
    /// Nobody has to say anything: no words are an answer too.
    pub may_be_silent: bool,
    /// What else can be done where nothing can listen: `write the cues by hand with --text`.
    pub otherwise: &'a str,
}

pub struct Heard {
    pub words: Vec<Word>,
    pub language: String,
    /// `whisper small`.
    pub from: String,
}

impl Heard {
    /// A result's `transcription`.
    pub fn facts(&self) -> Value {
        json!({"engine": "ffmpeg-skill", "model": self.from, "language": self.language})
    }

    /// The words as a transcript has them.
    pub fn timed(&self) -> Vec<Timed> {
        self.words.iter().map(timed).collect()
    }

    /// The words as cues: `(start, end, text)`, a phrase or a sentence each, of at most `lines` lines
    /// that are `widest` wide in the measure of `width`.
    pub fn cues(
        &self,
        widest: f64,
        lines: usize,
        width: impl Fn(&str) -> f64,
    ) -> Vec<(f64, f64, String)> {
        let shape = Shape::subtitles(widest as f32, lines.max(1));
        let gap = if editing::breaks::unspaced(&self.language) {
            ""
        } else {
            " "
        };
        pages(&self.words, &self.language, &shape, |t| width(t) as f32)
            .into_iter()
            .map(|p| {
                let text = if gap.is_empty() {
                    // a space that was written at the end of a line is still one
                    let all: String = p.units().map(|u| u.text.as_str()).collect();
                    all.trim().to_string()
                } else {
                    p.text().replace('\n', gap)
                };
                (p.start, p.end, text)
            })
            .collect()
    }
}

/// A language as the listener names it: `en` for `en-US` and `English`, none for `auto`.
pub fn code(language: Option<&str>) -> Option<String> {
    let named = language?.trim().to_lowercase().replace('_', "-");
    match named.as_str() {
        "" | "auto" => None,
        "english" | "eng" => Some("en".into()),
        _ => Some(named.split('-').next().unwrap_or(&named).to_string()),
    }
}

fn of(table: &[(&str, &'static [&'static str])], language: &str) -> &'static [&'static str] {
    let row = table.iter().find(|t| t.0 == language);
    row.map_or(&[], |t| t.1)
}

/// What somebody says who only hesitates: the words [`FILLER_WORDS`] has for the language, but for those
/// that are ordinary words as well and those that may be an answer.
pub fn ums(language: &str) -> Vec<&'static str> {
    const ANSWERS: &[(&str, &[&str])] = &[
        ("en", &["ah", "mhm", "mm"]),
        ("fr", &["hein"]),
        ("ko", &["어", "에", "음"]),
        ("zh", &["嗯", "嗯嗯"]),
    ];
    let mut words = of(FILLER_WORDS, language).to_vec();
    words.retain(|w| {
        !of(FILLER_AMBIGUOUS, language).contains(w) && !of(ANSWERS, language).contains(w)
    });
    words
}

/// The words of somebody who hesitates apart from the hesitating: what is said, and the stretches where
/// nothing is ([`ums`]). A comma an "um" stood behind goes with it, a full stop behind one closes the
/// sentence before it, and a sentence that began with one begins with its next word.
pub fn apart(words: Vec<Word>, language: &str) -> (Vec<Word>, Vec<(f64, f64)>) {
    let list: Vec<String> = ums(language).into_iter().map(String::from).collect();
    if list.is_empty() {
        return (words, vec![]);
    }
    let timed: Vec<Timed> = words.iter().map(timed).collect();
    let found = fillers(&timed, &[], &list, Trim::HEARD).spans;
    let gone: Vec<(f64, f64)> = found.iter().map(|f| (f.start, f.end)).collect();
    let unspaced = editing::breaks::unspaced(language);
    let last = |t: &str| t.trim_end().chars().next_back();
    let closes = |c: char| matches!(c, '.' | '?' | '!' | '…' | '。' | '？' | '！');
    let mut said: Vec<Word> = vec![];
    let mut begins = true;
    for mut w in words {
        let middle = (w.start + w.end) / 2.0;
        let taken = gone.iter().any(|g| g.0 <= middle && middle <= g.1);
        // one that is too short to be sure of is not cut, but it is no word either
        if taken || !unspaced && list.contains(&plain(&w.text)) {
            let mark = last(&w.text).filter(|c| !c.is_alphanumeric());
            if let Some(before) = said.last_mut().filter(|_| !unspaced) {
                if last(&before.text) == Some(',') {
                    before.text.truncate(before.text.trim_end().len() - 1);
                }
                if let Some(c) = mark.filter(|c| closes(*c)) {
                    if last(&before.text).is_some_and(char::is_alphanumeric) {
                        before.text.push(c);
                    }
                    begins = true;
                }
            }
            continue;
        }
        if begins && !unspaced {
            let first = w.text.find(|c: char| !c.is_whitespace()).unwrap_or(0);
            let (lead, rest) = w.text.split_at(first);
            let mut letters = rest.chars();
            if let Some(c) = letters.next().filter(|c| c.is_lowercase()) {
                w.text = format!("{lead}{}{}", c.to_uppercase(), letters.as_str());
            }
        }
        begins = last(&w.text).is_some_and(closes);
        said.push(w);
    }
    (said, gone)
}

fn timed(w: &Word) -> Timed {
    Timed {
        word: w.text.clone(),
        start: w.start,
        end: w.end,
        confidence: Some(w.sure as f64),
    }
}

/// Somebody who hesitates with these words, in that language: told that this came before, whisper writes
/// such words down, and where it is in doubt it is to write them.
pub fn hesitating(language: &str, words: &[&str]) -> Manner {
    if words.is_empty() {
        return Manner::default();
    }
    let unspaced = editing::breaks::unspaced(language);
    let comma = if unspaced { "、" } else { ", " };
    let forms = |w: &&str| match unspaced {
        true => vec![w.to_string()],
        false => {
            let (first, rest) = w.split_at(w.chars().next().map_or(0, char::len_utf8));
            vec![format!(" {w}"), format!(" {}{rest}", first.to_uppercase())]
        }
    };
    Manner {
        before: format!(" {}...", words.join(comma)),
        rather: words.iter().flat_map(forms).collect(),
        by: 2.0,
    }
}

/// [`hesitating`] over [`ums`] alone, for words that will be read. Told of somebody who hesitates in the
/// middle of whole sentences, whisper writes whole sentences and what is said between their words.
pub fn thinking_aloud(language: &str) -> Manner {
    let mut words = ums(language);
    words.reverse();
    let mut manner = hesitating(language, &words);
    let aloud = match language {
        "en" => " So, um, uh, this is, er, how it works. Um, and, erm, that's it. Hmm.",
        "ja" => {
            "えーと、これは、あのー、こういうものです。えー、それで、そのー、以上です。うーん。"
        }
        _ => return manner,
    };
    manner.before = aloud.into();
    manner
}

/// The track as the ear hears it: 16 kHz, one channel, from the file's own zero.
fn track(path: &str, stream: i128) -> Vec<f32> {
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), path.into()]);
    cmd.extend(["-map".into(), format!("0:a:{stream}")]);
    cmd.extend(
        [
            "-af",
            "aresample=16000:async=1:first_pts=0",
            "-ac",
            "1",
            "-f",
            "f32le",
            "-",
        ]
        .map(String::from),
    );
    let out = run_analysis(cmd, true, false);
    let parts = out.raw.as_chunks::<4>().0.iter();
    parts.map(|b| f32::from_le_bytes(*b)).collect()
}

/// Told that names were said just before, whisper writes them the same way.
fn naming(language: &str, names: &[String]) -> Manner {
    let (between, stop) = match editing::breaks::unspaced(language) {
        true => ("、", "。"),
        false => (", ", "."),
    };
    Manner {
        before: match names.is_empty() {
            true => String::new(),
            false => format!(" {}{stop}", names.join(between)),
        },
        ..Default::default()
    }
}

/// Where somebody speaks in a track, 31 times a second. It is found out once for a file, so that every
/// run divides it at the same places.
fn chances_in(
    (cache, path): (&Cache, &str),
    stream: i128,
    pcm: impl FnOnce() -> Vec<f32>,
) -> Vec<f32> {
    let track = format!("a:{stream}");
    let find = || {
        let found = senses::voice::chances(&pcm());
        found.iter().map(|c| (c * 1e4).round() as i64).collect()
    };
    let kept = cache.once_heard(
        (path, &track),
        "voice",
        &json!({"stream": stream.to_string()}),
        || {},
        || Some(find()),
    );
    let kept = kept.unwrap_or_default();
    let each = kept.as_array().into_iter().flatten();
    each.map(|c| c.as_f64().unwrap_or(0.0) as f32 / 1e4)
        .collect()
}

/// [`chances_in`] for a file.
pub fn chances(path: &str, stream: i128) -> Vec<f32> {
    chances_in((&Cache::about(path, true), path), stream, || {
        track(path, stream)
    })
}

/// Seconds each of the [`chances`] stands for.
const STEP: f64 = senses::voice::STEP as f64 / 16000.0;

/// The stretches of talk the listener takes one after the other, of up to half a minute each.
pub fn stretches(path: &str, stream: i128) -> Vec<(f64, f64)> {
    senses::whisper::stretches(&chances(path, stream))
}

/// Where somebody certainly talks; a rest of under half a second belongs to it.
pub fn talk(path: &str, stream: i128) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    let sure = senses::voice::sure(&chances(path, stream));
    for (i, _) in sure.iter().enumerate().filter(|s| *s.1) {
        let at = i as f64 * STEP;
        match out.last_mut() {
            Some(o) if at - o.1 < 0.5 => o.1 = at + STEP,
            _ => out.push((at, at + STEP)),
        }
    }
    out
}

fn from_kept(v: &Value) -> Option<Heard> {
    let word = |w: &Value| {
        Some(Word {
            text: w[0].as_str()?.into(),
            start: w[1].as_f64()?,
            end: w[2].as_f64()?,
            sure: w[3].as_f64()? as f32,
        })
    };
    Some(Heard {
        words: v["words"]
            .as_array()?
            .iter()
            .map(word)
            .collect::<Option<_>>()?,
        language: v["language"].as_str()?.into(),
        from: v["from"].as_str()?.into(),
    })
}

/// Which model will listen: its name and its folder. Refused where there is none, so a dry run asks too.
pub fn listener(ask: &Ask) -> (String, PathBuf) {
    if ask.model.is_none() {
        listener::ready();
    }
    let model = listen::model(ask.model).or_else(|| {
        let other = listen::model(None)?;
        if let Some(asked) = ask.model {
            note(format!(
                "--model {asked}: that speech model is not on this machine, so {} listens",
                other.0
            ));
        }
        Some(other)
    });
    let Some(model) = model else {
        die_with(
            "missing_tool",
            "there is no speech model on this machine yet, so nothing can be written down",
            DieOpts {
                hint: Some(format!(
                    "ffmpeg-skill setup speech fetches one once (250 MB); or {}",
                    ask.otherwise
                )),
                reason: Some("asr_engine_missing".into()),
                details: Some(json!({})),
                ..Default::default()
            },
        )
    };
    if let Some(engine) = ask.engine.filter(|e| *e != "auto") {
        note(format!(
            "--engine {engine}: not used, {} listens; for another program see FFMPEG_SKILL_LISTENER",
            model.0
        ));
    }
    model
}

/// The words of a file, each with its time.
pub fn words(path: &str, ask: &Ask) -> Heard {
    let model = listener(ask);
    let language = code(ask.language);
    let cache = Cache::about(path, true);
    let folder = listener::known(&model.1);
    // `edit` and `make short` ask the same of the first track
    let theirs = json!({"model": folder, "language": language, "within": [], "ums": true});
    let ours = |within: Option<(f64, f64)>| {
        json!({"model": folder, "language": language, "stream": ask.stream.to_string(),
            "fillers": ask.fillers, "within": within.map(|w| [short(w.0), short(w.1)]),
            "names": ask.names})
    };
    let mut kept = (ask.stream == 0 && !ask.fillers && ask.names.is_empty())
        .then(|| cache.get("heard", &theirs))
        .flatten();
    if ask.within.is_some() && kept.is_none() {
        // what was heard in all of it was heard in the part too
        kept = cache.get("words", &ours(None));
    }
    let listen = || {
        let pcm = track(path, ask.stream);
        let chances = chances_in((&cache, path), ask.stream, || pcm.clone());
        let how = |l: &str| match ask.fillers {
            true => hesitating(l, of(FILLER_WORDS, l)),
            false => naming(l, ask.names),
        };
        let track = Track {
            pcm: &pcm,
            chances: &chances,
            within: ask.within.as_slice(),
        };
        let said = listen::hear(track, &model, language.as_deref(), how, |_, _| {});
        let list: Vec<Value> = said
            .words
            .iter()
            .map(|w| json!([w.text, short(w.start), short(w.end), short(w.sure as f64)]))
            .collect();
        json!({"language": said.language, "from": said.from, "words": list})
    };
    let waiting = || info("another run is listening to this file: waiting for what it hears");
    let one = format!("a:{}", ask.stream);
    let on = ours(ask.within);
    let kept =
        kept.or_else(|| cache.once_heard((path, &one), "words", &on, waiting, || Some(listen())));
    let kept = kept.unwrap_or_default();
    let mut heard = from_kept(&kept).unwrap_or(Heard {
        words: vec![],
        language: String::new(),
        from: model.0.clone(),
    });
    if let Some((from, to)) = ask.within {
        let inside = |w: &Word| (from..to).contains(&((w.start + w.end) / 2.0));
        heard.words.retain(inside);
    } else if heard.words.is_empty() && !ask.may_be_silent {
        die_with(
            "input",
            format!("{} found no speech in {path}", heard.from),
            DieOpts {
                hint: Some(format!(
                    "check that the input (and --audio-stream) carries the speech, or {}",
                    ask.otherwise
                )),
                reason: Some("no_speech".into()),
                details: Some(json!({"engine": heard.from})),
                ..Default::default()
            },
        );
    }
    info(&format!(
        "heard {} words with {} (language {})",
        heard.words.len(),
        heard.from,
        heard.language
    ));
    heard
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Word> {
        let word = |(i, w): (usize, &str)| Word {
            text: w.into(),
            start: i as f64,
            end: i as f64 + 0.4,
            sure: 1.0,
        };
        text.split(' ').enumerate().map(word).collect()
    }

    #[test]
    fn hesitating_is_no_word() {
        let of = |text: &str| {
            let (said, gone) = apart(words(text), "en");
            let said: Vec<String> = said.into_iter().map(|w| w.text).collect();
            (said.join(" "), gone.len())
        };
        assert_eq!(
            of("um, uh, you just say what, um, should change. Uh, it's edited and, um, checked."),
            (
                "You just say what should change. It's edited and checked.".into(),
                5
            )
        );
        assert_eq!(of("I think so, um."), ("I think so.".into(), 1));
        // an answer, and a word that only begins like one
        assert_eq!(of("Mhm. Umbrellas."), ("Mhm. Umbrellas.".into(), 0));
    }

    #[test]
    fn ordinary_words_are_no_ums() {
        let ja = ums("ja");
        assert!(ja.contains(&"えー") && ja.contains(&"えーと"));
        assert!(!ja.contains(&"その") && !ja.contains(&"まあ"));
        assert!(ums("en").contains(&"um") && !ums("en").contains(&"mhm"));
        assert!(ums("xx").is_empty() && hesitating("xx", &[]).rather.is_empty());
    }
}
