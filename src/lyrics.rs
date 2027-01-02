//! When each letter of a song's words is sung: the voice is taken out of the music, and the words, which are
//! known, are laid over it. `ffmpeg-skill setup lyrics` fetches what it takes, once.

use crate::analysis::run_analysis;
use crate::cache::{Cache, short};
use crate::listen;
use crate::runner::ffmpeg_base;
use crate::state::{DieOpts, die, die_with, info};
use senses::apart;
use senses::sung::{self, letters, sung_lines};
use serde_json::{Value, json};
use std::path::PathBuf;

/// What is said of the models in a result.
pub const MODEL: &str = "spleeter 2stems + omnilingual asr ctc 300m";
/// With more of its lines than this in doubt, a text is not what is sung.
const ANOTHER: f64 = 0.6;

pub struct Letter {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub line: usize,
}

pub struct Line {
    pub text: String,
    /// The two ways it was looked for do not agree where it is.
    pub doubtful: bool,
}

pub struct Song {
    pub lines: Vec<Line>,
    pub letters: Vec<Letter>,
}

/// Where the models are.
pub fn folder() -> PathBuf {
    listen::models().join("lyrics")
}

/// Whether the models are here.
pub fn ready() -> bool {
    let files = apart::FILES.iter().chain(&sung::FILES);
    files.into_iter().all(|f| folder().join(f).is_file())
}

/// Refused where they are not, so a dry run asks too.
pub fn needed() {
    if !ready() {
        die_with(
            "missing_tool",
            "the models that follow a song are not on this machine yet",
            DieOpts {
                hint: Some("ffmpeg-skill setup lyrics fetches them once (445 MB)".into()),
                reason: Some("lyrics_model_missing".into()),
                ..Default::default()
            },
        );
    }
}

/// Both sides of the track from the file's own zero.
fn track(path: &str, stream: i128) -> (Vec<f32>, Vec<f32>) {
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), path.into()]);
    cmd.extend(["-map".into(), format!("0:a:{stream}")]);
    cmd.extend([
        "-af".into(),
        format!("aresample={}:async=1:first_pts=0", apart::RATE),
        "-ac".into(),
        "2".into(),
    ]);
    cmd.extend(["-f", "f32le", "-"].map(String::from));
    let out = run_analysis(cmd, true, false);
    let of = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let both = out.raw.as_chunks::<8>().0.iter();
    both.map(|b| (of(&b[..4]), of(&b[4..]))).unzip()
}

/// The words of a song as they are sung in a sound track, letter by letter.
pub fn follow(path: &str, stream: i128, text: &str, named: &str) -> Song {
    needed();
    let words = letters(text);
    if words.is_empty() {
        die(format!(
            "--lyrics: there is nothing to sing in {named}: a line in [brackets] is a heading"
        ));
    }
    let lines: Vec<String> = sung_lines(text).map(shown).collect();
    let on = json!({"text": text, "stream": stream.to_string(), "by": MODEL});
    let waiting = || info("another run follows this song: waiting for what it finds");
    let find = || {
        let (left, right) = track(path, stream);
        let told = |what: &str| info(&format!("{what} ..."));
        let song = sung::sung(&folder(), (&left, &right), &words, told);
        let song = song.unwrap_or_else(|e| die(format!("--lyrics {named}: {e}")));
        let each = song.letters.iter();
        let each = each.map(|l| json!([short(l.start), short(l.end)]));
        Some(json!({"times": each.collect::<Vec<_>>(), "doubtful": song.doubtful}))
    };
    let one = format!("a:{stream}");
    let cache = Cache::about(path, true);
    let found = cache.once_heard((path, &one), "lyrics", &on, waiting, find);
    let found = found.unwrap_or_default();
    let doubtful = |n: usize| found["doubtful"][n].as_bool().unwrap_or(true);
    let time = |k: usize, e: usize| found["times"][k][e].as_f64().unwrap_or(0.0);
    let song = Song {
        letters: (words.iter().enumerate())
            .map(|(k, l)| Letter {
                text: l.text.clone(),
                start: time(k, 0),
                end: time(k, 1),
                line: l.line,
            })
            .collect(),
        lines: (lines.into_iter().enumerate())
            .map(|(n, text)| Line {
                text,
                doubtful: doubtful(n),
            })
            .collect(),
    };
    let bad = song.lines.iter().filter(|l| l.doubtful).count();
    if bad as f64 > ANOTHER * song.lines.len() as f64 {
        die_with(
            "input",
            format!("--lyrics: {named} does not seem to be what is sung here"),
            DieOpts {
                hint: Some("give the words of this song in the order in which they are sung, each chorus written out every time".into()),
                reason: Some("lyrics_not_sung".into()),
                details: Some(json!({"lines": song.lines.len(), "doubtful": bad})),
                ..Default::default()
            },
        );
    }
    song
}

/// A line as it is shown: without the readings in 《 》.
fn shown(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line.trim();
    while let Some((before, after)) = rest.split_once('《') {
        out.push_str(before);
        match after.split_once('》') {
            Some((_, a)) => rest = a,
            None => {
                out.push('《');
                rest = after;
            }
        }
    }
    out + rest
}

impl Song {
    /// From the first letter of a line to the last one's end.
    pub fn span(&self, line: usize) -> (f64, f64) {
        let mut of = self.letters.iter().filter(|l| l.line == line);
        let first = of.next();
        let last = of.next_back().or(first);
        (first.map_or(0.0, |l| l.start), last.map_or(0.0, |l| l.end))
    }

    /// What a result says about it.
    pub fn facts(&self) -> Value {
        let doubtful = self.lines.iter().enumerate().filter(|l| l.1.doubtful);
        let each = doubtful
            .map(|(n, l)| json!({"line": n + 1, "text": l.text, "start": short(self.span(n).0)}));
        json!({"lines": self.lines.len(), "letters": self.letters.len(), "doubtful": each.collect::<Vec<_>>()})
    }

    /// Every line and every letter with its time, for another program.
    pub fn all(&self) -> Value {
        let lines = self.lines.iter().enumerate().map(|(n, l)| {
            let (start, end) = self.span(n);
            json!({"text": l.text, "start": short(start), "end": short(end), "doubtful": l.doubtful})
        });
        let letters = self.letters.iter().map(
            |l| json!({"text": l.text, "start": short(l.start), "end": short(l.end), "line": l.line + 1}),
        );
        json!({"lines": lines.collect::<Vec<_>>(), "letters": letters.collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::shown;

    #[test]
    fn a_reading_is_not_shown() {
        assert_eq!(shown(" 大丈夫《だいじょうぶ》さ "), "大丈夫さ");
        assert_eq!(shown("a《b"), "a《b");
    }
}
