//! Another program that listens in place of the model this one brings: whisper.cpp, faster-whisper,
//! Parakeet or whatever comes next. `FFMPEG_SKILL_LISTENER` holds its command line; it is given the sound as a
//! file and its transcript is read in any of the forms such programs write. Everything after the words
//! (where an "um" is cut, how captions are broken) is the same whoever listened.

use crate::captions::{parse_srt, pystrip};
use crate::listen::{Said, shared_out};
use crate::py::{g, py_str};
use crate::pyjson::parse_written;
use crate::runner::{basename, capture_plain, make_temp_dir, remove_temp_dir};
use crate::state::{DieOpts, die_hint, die_with, going_on, st};
use crate::words::transcript;
use crate::{files, heard, os};
use editing::breaks;
use editing::pace;
use senses::whisper::{Track, Word};
use serde_json::Value;
use std::path::PathBuf;

pub const LISTENER: &str = "FFMPEG_SKILL_LISTENER";
const RATE: f64 = 16000.0;

/// The command line of the setting, and the name of the program in it.
pub fn asked() -> Option<(String, PathBuf)> {
    let line = std::env::var(LISTENER).ok()?;
    let words = split(&line);
    let plain = |w: &String| {
        let name = basename(w);
        let ending = [".exe", ".py", ".js", ".sh", ".cmd", ".bat"];
        let short = ending.iter().find_map(|e| name.strip_suffix(e));
        short.unwrap_or(&name).to_string()
    };
    let first = plain(words.first()?);
    // `python listen.py`: the script has the better name
    let runs = ["python", "node", "bash", "sh", "ruby", "uv", "npx"];
    let script = words.iter().skip(1).find(|w| plain(w) != basename(w));
    let name = match script {
        Some(s) if runs.iter().any(|r| first.starts_with(r)) => plain(s),
        _ => first,
    };
    Some((name, PathBuf::from(line)))
}

/// Whether the setting, where there is one, can be followed. Said before anything is made, and in a dry run
/// too.
pub fn ready() -> Option<String> {
    let line = std::env::var(LISTENER).ok()?;
    let program = split(&line).into_iter().next()?;
    if !line.contains("{wav}") {
        die_hint(
            format!("{LISTENER} does not say where the sound goes: {line}"),
            "write {wav} where the program takes the sound file",
        );
    }
    os::which(&program).or_else(|| {
        die_with(
            "missing_tool",
            format!("{LISTENER} names {program}, which is not on this machine"),
            DieOpts {
                hint: Some("install it or give its whole path; without the setting ffmpeg-skill listens by itself".into()),
                reason: Some("asr_engine_missing".into()),
                ..Default::default()
            },
        )
    })
}

/// What a listener is known by where its answers are kept: the folder of a model of our own. Another program by its
/// command line and every file that names, for a script that was changed in its place hears something else.
pub fn known(folder: &std::path::Path) -> String {
    let line = folder.to_string_lossy().into_owned();
    if !is(folder) {
        return line;
    }
    let one = |(i, w): (usize, String)| {
        let path = if i == 0 { os::which(&w) } else { None };
        crate::cache::identity(&path.unwrap_or(w))
    };
    let files: Vec<_> = split(&line)
        .into_iter()
        .enumerate()
        .filter_map(one)
        .collect();
    format!("{line}\n{}", files.join("\n"))
}

/// Whether `folder`, which stands beside a listener's name, is that command line.
pub fn is(folder: &std::path::Path) -> bool {
    asked().is_some_and(|a| a.1 == folder)
}

/// A command line in its words: a space ends one but inside `"..."` or `'...'`. A backslash is one of a
/// Windows path, and no shell reads the line.
fn split(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quote, mut open) = (vec![], String::new(), None, false);
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => (quote, open) = (Some(c), true),
            (None, c) if c.is_whitespace() => {
                if open || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                open = false;
            }
            (_, c) => word.push(c),
        }
    }
    if open || !word.is_empty() {
        out.push(word);
    }
    out
}

/// The words of the command with the places filled in. Where the language is to be found out,
/// `{language}` goes with the option before it, and `{language:auto}` says `auto`.
fn filled(line: &str, wav: &str, folder: &str, language: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for word in split(line) {
        if word == "{language}" && language.is_none() {
            if out.len() > 1 && out.last().is_some_and(|w| w.starts_with('-')) {
                out.pop();
            }
            continue;
        }
        let said = word
            .replace("{language:auto}", language.unwrap_or("auto"))
            .replace("{language}", language.unwrap_or(""))
            .replace(
                "{out}",
                &format!("{folder}{}sound", std::path::MAIN_SEPARATOR),
            )
            .replace("{folder}", folder)
            .replace("{wav}", wav);
        out.push(said);
    }
    out
}

/// 16-bit samples, as every one of these programs reads them.
fn wav(pcm: &[f32], path: &str) {
    let bytes = (pcm.len() * 2).min(u32::MAX as usize - 44) as u32;
    let mut out = b"RIFF".to_vec();
    out.extend((bytes + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(16000u32.to_le_bytes());
    out.extend(32000u32.to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    let sample = |v: &f32| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes();
    out.extend(pcm.iter().flat_map(sample));
    files::own(path, out).unwrap_or_else(|e| crate::runner::no_room(&e));
}

/// The transcript in what a program wrote: its words, or its lines where it times no words.
fn read(data: &Value, language: Option<&str>) -> Option<(Vec<Word>, String)> {
    let named = data
        .get("language")
        .or_else(|| data.get("result").and_then(|r| r.get("language")));
    let text = |v: &Value| pystrip(&v.get("text").map_or(String::new(), py_str)).to_string();
    let at = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64);
    let told = transcript(data).words;
    let mut lines: Vec<(f64, f64, String)> = vec![];
    for list in ["segments", "sentences"] {
        for s in data
            .get(list)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let (Some(a), Some(b)) = (at(s, "start"), at(s, "end")) {
                lines.push((a, b, text(s)));
            }
        }
    }
    let all: String = lines.iter().map(|l| l.2.as_str()).collect();
    let all = all + &told.iter().map(|w| w.word.as_str()).collect::<String>();
    let language = heard::code(named.and_then(Value::as_str))
        .or(language.map(String::from))
        .unwrap_or_else(|| match breaks::script_of(&all) {
            "" => "en".into(),
            l => l.into(),
        });
    let words = if told.is_empty() {
        shared_out(&lines, &language)
    } else {
        told.into_iter()
            .map(|w| Word {
                text: pystrip(&w.word).to_string(),
                start: w.start,
                end: w.end.max(w.start),
                sure: w.confidence.unwrap_or(1.0) as f32,
            })
            .filter(|w| !w.text.is_empty() && w.start.is_finite() && w.end.is_finite())
            .collect()
    };
    // an object that names none of these is a line of a log, and not a transcript in which nobody speaks
    let tells = ["words", "segments", "sentences", "transcription"]
        .iter()
        .any(|k| data[k].is_array())
        || data["text"] == "";
    (data.is_object() && tells).then_some((words, language))
}

/// What a program left in its folder, or else what it printed.
fn answer(folder: &str, printed: &str, language: Option<&str>) -> Option<(Vec<Word>, String)> {
    let mut left: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .collect();
    left.sort();
    let of = |ending: &str| {
        let is = |p: &&PathBuf| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ending))
        };
        left.iter().find(is)
    };
    let json = of("json").and_then(|p| std::fs::read(p).ok());
    let json = json.map(|b| String::from_utf8_lossy(&b).into_owned());
    // a program may talk before it answers
    let from = printed.find('{').map(|i| printed[i..].to_string());
    // what says that nothing was said is the answer only where nothing else says more
    let mut silent = None;
    for text in [json, from].into_iter().flatten() {
        match parse_written(&text).ok().and_then(|v| read(&v, language)) {
            Some(found) if !found.0.is_empty() => return Some(found),
            found => silent = silent.or(found),
        }
    }
    // and after it, with braces of its own
    for (i, _) in printed.match_indices('{') {
        let mut all = serde_json::Deserializer::from_str(&printed[i..]).into_iter::<Value>();
        let Some(Ok(v)) = all.next() else {
            continue;
        };
        match read(&v, language) {
            Some(found) if !found.0.is_empty() => return Some(found),
            found => silent = silent.or(found),
        }
    }
    let Some(subtitles) = of("srt").or_else(|| of("vtt")) else {
        return silent;
    };
    let cues = parse_srt(&subtitles.to_string_lossy());
    let all: String = cues.iter().map(|c| c.2.as_str()).collect();
    let spoken = language.unwrap_or(match breaks::script_of(&all) {
        "" => "en",
        l => l,
    });
    Some((shared_out(&cues, spoken), spoken.to_string()))
}

/// Have the program of the setting listen to a track.
pub fn hear(track: Track, name: &str, language: Option<&str>) -> Said {
    going_on(&format!("listening with {name} ..."));
    let line = std::env::var(LISTENER).unwrap_or_default();
    // of a long track only the part that is asked for
    let long = track.pcm.len() as f64 / RATE;
    let ends = track.within.first().zip(track.within.last());
    let (from, to) = ends.map_or((0.0, long), |(a, b)| {
        ((a.0 - 1.0).max(0.0), (b.1 + 1.0).min(long))
    });
    let sample = |t: f64| ((t * RATE) as usize).min(track.pcm.len());
    let folder = make_temp_dir("ffskill_listener_");
    let sound = format!("{folder}{}sound.wav", std::path::MAIN_SEPARATOR);
    wav(&track.pcm[sample(from)..sample(to)], &sound);
    let mut cmd = filled(&line, &sound, &folder, language);
    let Some(program) = ready() else {
        die_hint(format!("{LISTENER} is empty"), "give it a command line");
    };
    cmd[0] = program;
    let limit = Some(st().timeout).filter(|t| *t > 0.0);
    let Some(ran) = capture_plain(&cmd, limit, false) else {
        die_hint(
            format!(
                "{name} did not finish listening within {} s",
                g(limit.unwrap_or(0.0))
            ),
            "a longer limit: FFMPEG_SKILL_TIMEOUT, in seconds",
        );
    };
    let found = answer(&folder, &ran.stdout, language).filter(|_| ran.ok());
    remove_temp_dir(&folder);
    let Some((mut words, language)) = found else {
        let last = ran.stderr.lines().rfind(|l| !l.trim().is_empty());
        let why = match last {
            Some(l) if !ran.ok() => format!("it ended with {} and said: {}", ran.code, l.trim()),
            _ if !ran.ok() => format!("it ended with {}", ran.code),
            _ => {
                "it wrote no transcript: JSON, .srt or .vtt, in {folder}, at {out} or as its output"
                    .into()
            }
        };
        die_hint(
            format!("{name} did not listen: {why}"),
            format!("see {LISTENER}; without it ffmpeg-skill listens by itself"),
        );
    };
    for w in &mut words {
        (w.start, w.end) = ((w.start + from).min(long), (w.end + from).min(long));
    }
    words.sort_by(|a, b| a.start.total_cmp(&b.start));
    if !track.within.is_empty() {
        let inside = |w: &Word| track.within.iter().any(|s| s.0 < w.end && w.start < s.1);
        words.retain(inside);
    }
    let said = pace::speech(track.pcm, track.chances, &words);
    pace::settle(&mut words, &said);
    Said {
        cue_starts: vec![],
        words,
        language,
        from: name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_command_line_is_filled_in() {
        let of = |line: &str, l| filled(line, "/t/sound.wav", "/t", l);
        let cpp =
            "whisper-cli -m '/my models/small.bin' -ojf -of {out} -l {language:auto} -f {wav}";
        assert_eq!(
            of(cpp, None)[1..5],
            ["-m", "/my models/small.bin", "-ojf", "-of"]
        );
        assert_eq!(of(cpp, None)[6..8], ["-l", "auto"]);
        assert_eq!(of(cpp, Some("ja"))[7], "ja");
        let whisper = "whisper {wav} --language {language} --output_dir {folder}";
        assert_eq!(
            of(whisper, None),
            ["whisper", "/t/sound.wav", "--output_dir", "/t"]
        );
        assert_eq!(of(whisper, Some("de"))[2..4], ["--language", "de"]);
        assert_eq!(
            split(r#""C:\Program Files\w.exe" a "" 'b c'"#),
            [r"C:\Program Files\w.exe", "a", "", "b c"]
        );
    }

    #[test]
    fn every_form_of_a_transcript_is_read() {
        let words = |v: Value| {
            let (w, l) = read(&v, None).unwrap();
            let w: Vec<String> = w
                .iter()
                .map(|w| format!("{}@{:.1}", w.text, w.start))
                .collect();
            (w.join(" "), l)
        };
        let whisper = json!({"language": "english", "segments": [{"start": 0.0, "end": 1.0, "text": " Hi you",
            "words": [{"word": " Hi", "start": 0.1, "end": 0.4}, {"word": " you", "start": 0.5, "end": 0.9}]}]});
        assert_eq!(words(whisper), ("Hi@0.1 you@0.5".into(), "en".into()));
        let cpp = json!({"result": {"language": "de"}, "transcription": [{"text": " Ja klar", "tokens": [
            {"text": " Ja", "offsets": {"from": 100, "to": 300}}, {"text": " kl", "offsets": {"from": 400, "to": 500}},
            {"text": "ar", "offsets": {"from": 500, "to": 700}}]}]});
        assert_eq!(words(cpp), ("Ja@0.1 klar@0.4".into(), "de".into()));
        let parakeet = json!({"text": "Mister Q.", "sentences": [{"text": "Mister Q.", "start": 0.0, "end": 1.2, "tokens": [
            {"text": " M", "start": 0.0, "end": 0.1}, {"text": "is", "start": 0.1, "end": 0.2}, {"text": "ter", "start": 0.2, "end": 0.4},
            {"text": " ", "start": 0.4, "end": 0.5}, {"text": "Q.", "start": 0.6, "end": 1.2}]}]});
        assert_eq!(words(parakeet), ("Mister@0.0 Q.@0.6".into(), "en".into()));
        // lines without times for their words: each word gets its share
        let lines = json!({"segments": [{"start": 1.0, "end": 3.0, "text": "one two"}]});
        assert_eq!(words(lines), ("one@1.0 two@2.0".into(), "en".into()));
        assert!(read(&json!([1, 2]), None).is_none());
        // nobody speaks, and what is no transcript
        for silent in [
            json!({"words": []}),
            json!({"text": ""}),
            json!({"transcription": []}),
        ] {
            assert!(read(&silent, None).unwrap().0.is_empty());
        }
        for log in [json!({"event": "done"}), json!({"text": "loading"})] {
            assert!(read(&log, None).is_none());
        }
    }
}
