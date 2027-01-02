//! Who said what, and when: from the caller's own cue file, or heard by the program itself with a
//! speech model that was fetched once (`ffmpeg-skill setup speech`).

use crate::captions::{parse_srt, strip_markup, whisper_word_timings};
use crate::listener;
use crate::state::{die_hint, going_on};
use editing::breaks;
use senses::whisper::{FILES, Listener, Manner, Track, Word};
use std::path::{Path, PathBuf};

pub struct Said {
    pub words: Vec<Word>,
    pub cue_starts: Vec<usize>,
    pub language: String,
    /// `captions.srt`, or `whisper small`.
    pub from: String,
}

fn var(n: &str) -> Option<PathBuf> {
    std::env::var_os(n)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Where the speech models are kept: `FFMPEG_SKILL_MODELS`, or a folder of [`own_folder`].
pub fn models() -> PathBuf {
    var("FFMPEG_SKILL_MODELS").unwrap_or_else(|| own_folder().join("models"))
}

/// What this program keeps on a machine is in this system's place for a program's data.
pub fn own_folder() -> PathBuf {
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    };
    base.unwrap_or_else(|| PathBuf::from("."))
        .join("ffmpeg-skill")
}

fn whole(folder: &Path) -> bool {
    FILES.iter().all(|f| folder.join(f).is_file())
}

/// The installed model of this name takes priority over a same-named directory.
pub fn installed_model(name: &str) -> Option<PathBuf> {
    let folder = models().join(format!("whisper-{name}"));
    whole(&folder).then_some(folder)
}

/// The model folder `--model` names (a size or a folder), or the best one that is here.
pub fn model(asked: Option<&str>) -> Option<(String, PathBuf)> {
    // the caller's own choice of a listener, unless the call names a model
    if let (None, Some(other)) = (asked, listener::asked()) {
        return Some(other);
    }
    if let Some(name) = asked {
        if let Some(folder) = installed_model(name) {
            return Some((format!("whisper {name}"), folder));
        }
        let folder = PathBuf::from(name);
        // its last name is enough to know it by; a page that is sent to somebody says this too
        let last = folder
            .file_name()
            .map_or(name.into(), |n| n.to_string_lossy());
        let label = format!("the model in {last}");
        return whole(&folder).then_some((label, folder));
    }
    let here = models();
    ["large", "medium", "small", "base", "tiny"]
        .into_iter()
        .map(|s| (format!("whisper {s}"), here.join(format!("whisper-{s}"))))
        .find(|(_, f)| whole(f))
}

/// The words of a cue file. A cue has one time for all of its words, so each gets a share of it by
/// its length, unless the word times a speech engine wrote are lying next to the file.
pub fn from_file(path: &str, language: &str) -> Said {
    let timed = whisper_word_timings(Some(path));
    let cues = parse_srt(path);
    let all: String = cues.iter().map(|c| c.2.as_str()).collect();
    let language = if language.is_empty() {
        match breaks::script_of(&all) {
            "" => "en",
            l => l,
        }
        .to_string()
    } else {
        language.to_string()
    };
    let word = |text: String, start: f64, end: f64| Word {
        text,
        start,
        end,
        sure: 1.0,
    };
    let mut cue_starts = vec![];
    // times that belong to another text (it was corrected or translated since) say nothing about what is said here
    let letters = |t: &str| -> String {
        let kept = t.chars().filter(|c| c.is_alphanumeric());
        kept.flat_map(char::to_lowercase).collect()
    };
    let of = |cues: &[(f64, f64, String)]| -> String {
        cues.iter().map(|c| letters(&strip_markup(&c.2))).collect()
    };
    let same = of(&cues) == timed.iter().map(|w| letters(&w.2)).collect::<String>();
    let words = if timed.is_empty() || !same {
        let mut words = vec![];
        for cue in &cues {
            let mut line = shared_out(std::slice::from_ref(cue), &language);
            // where as many words were timed in a cue as it has, each has its own time
            let inside = |w: &&(f64, f64, String)| {
                (cue.0..cue.1).contains(&((w.0 + w.1) / 2.0)) && !letters(&w.2).is_empty()
            };
            let its: Vec<_> = timed.iter().filter(inside).collect();
            if its.len() == line.len() {
                for (w, t) in line.iter_mut().zip(its) {
                    (w.start, w.end) = (t.0, t.1);
                }
            }
            if !line.is_empty() {
                cue_starts.push(words.len());
                words.extend(line);
            }
        }
        words
    } else {
        let words: Vec<_> = timed
            .into_iter()
            .map(|(a, b, t)| word(t.trim().to_string(), a, b))
            .filter(|w| !w.text.is_empty())
            .collect();
        // A separate word timing track does not carry cue IDs.
        for cue in &cues {
            cue_starts.push(words.partition_point(|w| w.start + 0.001 < cue.0));
        }
        cue_starts.sort_unstable();
        words
    };
    let name = Path::new(path)
        .file_name()
        .map_or(path.to_string(), |n| n.to_string_lossy().into());
    Said {
        cue_starts,
        words,
        language,
        from: name,
    }
}

/// Every word of some lines, each with a share of its line's time by its length.
pub fn shared_out(cues: &[(f64, f64, String)], language: &str) -> Vec<Word> {
    let word = |text: String, start: f64, end: f64| Word {
        text,
        start,
        end,
        sure: 1.0,
    };
    cues.iter()
        .flat_map(|(a, b, text)| {
            let text = strip_markup(text).replace('\n', " ");
            let parts: Vec<String> = breaks::words(&text, language)
                .into_iter()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            let long: Vec<f64> = parts
                .iter()
                .map(|p| p.chars().count() as f64 + 1.0)
                .collect();
            let each = (b - a) / long.iter().sum::<f64>().max(1.0);
            let mut at = *a;
            parts
                .into_iter()
                .zip(long)
                .map(|(p, n)| {
                    at += n * each;
                    word(p, at - n * each, at)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Listen to a track with the model that is here, in the manner `how` gives for the language. `told`: the
/// seconds done and the words so far.
pub fn hear(
    track: Track,
    (name, folder): &(String, PathBuf),
    language: Option<&str>,
    how: impl Fn(&str) -> Manner,
    told: impl FnMut(f64, &[Word]),
) -> Said {
    if listener::is(folder) {
        return listener::hear(track, name, language);
    }
    going_on(&format!("listening with {name} ..."));
    let opened = Listener::open(folder).unwrap_or_else(|e| {
        die_hint(
            format!(
                "the speech model in {} cannot be used: {e}",
                folder.display()
            ),
            "fetch it again with ffmpeg-skill setup speech --overwrite",
        )
    });
    let heard = opened.listen_so(track, language, how, told);
    let heard = heard.unwrap_or_else(|e| {
        die_hint(
            format!("listening failed: {e}"),
            "give the words with --captions FILE.srt, or leave them out with --captions off",
        )
    });
    Said {
        words: heard.words,
        cue_starts: vec![],
        language: heard.language,
        from: name.clone(),
    }
}
