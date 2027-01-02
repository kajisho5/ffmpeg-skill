//! One call instead of several. Whoever works in small steps makes a video vertical, then gives what came out a
//! title, then a fade: each step encodes the picture once more, which takes time and costs sharpness. When the
//! input is what an earlier edit made and one call does the same, that call is said. Of anything that depends on the
//! order nothing is said. `tests/chains.py` makes both ways of every pair of wishes and holds them against each other.

use super::out::{Kind, ext};
use super::wish::{Takes, WISHES, Wish};
use super::work::{Timing, Work};
use ffskill::cache::{Cache, identity};
use ffskill::py::{sha256_hex, shell_quote};
use serde_json::{Value, json};

const WHAT: &str = "made by edit";
/// Where the seconds of a source went. Kept beside the call: a call that cannot be continued still moved them.
const MOVED: &str = "moved by edit";

/// A call in its parts: the files it reads, and each wish with its value.
#[derive(Clone, Debug, PartialEq)]
struct Call {
    inputs: Vec<String>,
    wishes: Vec<(&'static str, Option<String>)>,
}

const TIME: &[&str] = &[
    "from",
    "to",
    "long",
    "first",
    "last",
    "only",
    "cut",
    "no_pauses",
    "no_ums",
    "trim",
    "crossfade",
    "speed",
];
const SHAPE: &[&str] = &[
    "frame", "fit", "bars", "centre", "focus", "size", "width", "height", "turn", "flip",
];
/// In the order in which one call does them.
const COLOUR: &[&str] = &["behind", "brightness", "contrast", "saturation", "gray"];
const DRAWN: &[&str] = &[
    "captions",
    "captions_to",
    "old_captions",
    "title",
    "letters",
    "letters_at",
    "letters_ink",
    "letters_size",
    "downwards",
    "logo",
    "logo_at",
    "logo_size",
];
const FADE: &[&str] = &["fade", "fade_in", "fade_out"];
const SOUND: &[&str] = &[
    "mute",
    "gain",
    "volume",
    "lufs",
    "normalize",
    "audio",
    "music",
    "clean",
    "delay",
];
/// How strong it is encoded, and what is made at all: of the last call only.
const LAST: &[&str] = &[
    "crf", "preset", "smaller", "most_mb", "ext", "at", "no_tags",
];

impl Call {
    /// The words as `edit` takes them; None where one of them is not known here.
    fn of(words: &[String], output: &str) -> Option<Call> {
        let mut call = Call {
            inputs: vec![],
            wishes: vec![],
        };
        let mut words = words.iter();
        let mut named = false;
        while let Some(w) = words.next() {
            if !w.starts_with('-') || w == "-" {
                call.inputs.push(w.clone());
                continue;
            }
            let (name, joined) = match w.split_once('=') {
                Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
                _ => (w.as_str(), None),
            };
            if [
                "--overwrite",
                "--json",
                "--json-brief",
                "--no-cache",
                "--dry-run",
            ]
            .contains(&name)
            {
                continue;
            }
            let (_, dest, takes, _) = WISHES.iter().find(|k| k.0.contains(&name))?;
            let value = match takes {
                Takes::No if joined.is_some() => return None,
                Takes::No => None,
                _ => Some(match joined {
                    Some(v) => v,
                    None => words.next()?.clone(),
                }),
            };
            if *dest == "output" {
                named = true;
            } else {
                call.wishes.push((dest, value));
            }
        }
        if !named {
            // `edit in.mp4 out.mp4`; a name nobody said is not the caller's
            if call.inputs.pop()? != output {
                return None;
            }
        }
        (!call.inputs.is_empty()).then_some(call)
    }

    fn has(&self, some: &[&str]) -> bool {
        self.wishes.iter().any(|w| some.contains(&w.0))
    }

    fn value(&self, dest: &str) -> Option<&str> {
        self.wishes.iter().find(|w| w.0 == dest)?.1.as_deref()
    }

    /// It takes something of the running time away, or changes its speed.
    fn times(&self) -> bool {
        // a place has a longest time; stretches are written behind a file's name
        self.has(TIME) || self.has(&["place"]) || self.inputs.len() > 1 || self.stretched()
    }

    fn stretched(&self) -> bool {
        self.inputs
            .iter()
            .any(|i| !std::path::Path::new(i).is_file())
    }

    /// This call and then `next` on what it made, as one call; None where that is something else, or may be. `kind`: what
    /// the next one makes. One call always does things in one order: the stretches, the shape, the colours, what is drawn
    /// on it, the fade; and of the sound another sound, its noise, its place, music, the fade, its loudness. So what
    /// comes later there may come later here, and hardly anything else.
    fn then(&self, next: &Call, kind: Kind) -> Option<Call> {
        const PLACE: &[&str] = &["place"];
        let both = |g: &[&str]| self.has(g) && next.has(g);
        if self.has(LAST) || next.inputs.len() != 1 || next.stretched() {
            return None;
        }
        // a picture is of a moment, and nothing that has a time is left of it in one call; a gif takes other frames out of
        // a file than out of what is made of it
        let still = |w: &(&str, Option<String>)| {
            (SHAPE.contains(&w.0) || COLOUR.contains(&w.0) || w.0 == "fps") && !timed(w)
        };
        match kind {
            Kind::Video => {}
            Kind::Still if !self.times() && self.wishes.iter().all(still) => {}
            _ => return None,
        }
        // it would write that file again
        if self.has(&["captions_to"]) {
            return None;
        }
        // the frames and the seconds of a stretch are counted in what the first call made
        if next.has(TIME)
            && (self.times()
                || self.has(DRAWN)
                || self.has(FADE)
                || self.has(&["fps", "chapters"])
                || self.has(SOUND) && !self.only_sounds(&["mute"])
                || self.wishes.iter().any(timed))
        {
            return None;
        }
        let shaped = |c: &Call| c.has(SHAPE) || c.has(PLACE);
        let picture = shaped(next) || next.has(COLOUR) || next.has(&["fps"]);
        if picture && (self.has(DRAWN) || self.has(FADE)) || next.has(DRAWN) && self.has(FADE) {
            return None;
        }
        // whether the picture changes in a pause is asked of what the first call made
        if next.has(&["keep_moving"]) && (shaped(self) || self.has(COLOUR)) {
            return None;
        }
        // two sizes one after the other are rounded twice, and any other two depend on which came first
        if both(SHAPE) || shaped(self) && shaped(next) {
            return None;
        }
        // a face is looked for in the picture as it was, not in other colours
        let follows =
            next.has(&["frame", "place"]) && !next.has(&["bars", "centre", "fit", "focus"]);
        if self.has(COLOUR) && follows {
            return None;
        }
        // each colour before the next, as one call does them
        let of = |c: &Call| -> Vec<usize> {
            let at = |w: &(&str, _)| COLOUR.iter().position(|x| *x == w.0);
            c.wishes.iter().filter_map(at).collect()
        };
        if let (Some(last), Some(first)) = (of(self).into_iter().max(), of(next).into_iter().min())
            && last >= first
        {
            return None;
        }
        // letters keep clear of the buttons of a place, which a second call knows nothing about
        if self.has(PLACE) && next.has(DRAWN) {
            return None;
        }
        let heard = |c: &Call| c.has(SOUND) || c.has(PLACE);
        if heard(self) && heard(next) {
            return None;
        }
        // a fade comes after another sound, its noise, its place and music, and before its loudness; two of them at one
        // end make it quieter twice
        if self.has(FADE) && heard(next) && !next.only_sounds(&["mute"])
            || next.has(FADE)
                && heard(self)
                && !self.only_sounds(&["mute", "audio", "clean", "delay", "music"])
        {
            return None;
        }
        // over a picture that changes its framing a fade is not counted in whole frames
        if next.has(FADE) && self.wishes.iter().any(timed) {
            return None;
        }
        let ends = |c: &Call| {
            let all = c.has(&["fade"]);
            [all || c.has(&["fade_in"]), all || c.has(&["fade_out"])]
        };
        let (a, b) = (ends(self), ends(next));
        if a[0] && b[0] || a[1] && b[1] {
            return None;
        }
        // the ears of one call hear what the file sounded like at first
        let listens = |c: &Call| c.value("captions") == Some("auto");
        if listens(next) && self.has(SOUND) || listens(self) && next.has(SOUND) {
            return None;
        }
        if next.has(&["no_tags"]) && self.has(&["tags", "chapters"]) {
            return None;
        }
        if self.has(&["speaker_plan", "caption_clock"])
            || next.has(&["speaker_plan", "caption_clock"])
        {
            return None;
        }
        // a file of captions has the times of the input, and noise is learned from what is around a stretch
        if self.times() && next.has(&["captions", "clean"]) {
            return None;
        }
        // letters make room for each other, and where they stand is said for all of a call's letters
        let written: &[&str] = &["captions", "title", "letters"];
        let looks: &[&str] = &[
            "letters_at",
            "letters_ink",
            "letters_size",
            "downwards",
            "old_captions",
            "captions_to",
        ];
        if both(written) || both(looks) {
            return None;
        }
        // columns make room for a logo of the same call only
        let beside = |a: &Call, b: &Call| a.has(&["downwards"]) && b.has(&["logo"]);
        if beside(self, next) || beside(next, self) {
            return None;
        }
        let same = |w: &(&str, _)| next.has(&[w.0]) && w.0 != "tags";
        if self.wishes.iter().any(same) {
            return None;
        }
        let mut all = self.clone();
        all.wishes.extend(next.wishes.iter().cloned());
        // subtitles that are in the picture already go when it is cropped and new ones are written, in one call
        if shaped(self) && next.has(&["captions"]) && !all.has(&["old_captions"]) {
            all.wishes.push(("old_captions", Some("keep".into())));
        }
        Some(all)
    }

    /// Every wish about the sound is one of these.
    fn only_sounds(&self, some: &[&str]) -> bool {
        let about = |w: &&(&str, _)| SOUND.contains(&w.0) || w.0 == "place";
        self.wishes
            .iter()
            .filter(about)
            .all(|w| some.contains(&w.0))
    }

    fn said(&self, output: &str) -> String {
        let mut t = String::from("ffmpeg-skill edit");
        for i in &self.inputs {
            t.push_str(&format!(" {}", shell_quote(i)));
        }
        t.push_str(&format!(" -o {}", shell_quote(output)));
        for (dest, value) in &self.wishes {
            let name = WISHES.iter().find(|w| w.1 == *dest).map_or("", |w| w.0[0]);
            match value {
                None => t.push_str(&format!(" {name}")),
                Some(v) if v.starts_with('-') => t.push_str(&format!(" {name}={}", shell_quote(v))),
                Some(v) => t.push_str(&format!(" {name} {}", shell_quote(v))),
            }
        }
        t
    }

    fn kept(&self) -> Value {
        json!([self.inputs, self.wishes])
    }

    fn read(v: &Value) -> Option<Call> {
        let inputs: Vec<String> = serde_json::from_value(v[0].clone()).ok()?;
        let said: Vec<(String, Option<String>)> = serde_json::from_value(v[1].clone()).ok()?;
        let known = said.into_iter().map(|(d, v)| {
            let w = WISHES.iter().find(|w| w.1 == d)?;
            Some((w.1, v))
        });
        Some(Call {
            inputs,
            wishes: known.collect::<Option<_>>()?,
        })
    }
}

/// What it does it does for a while: `right@4`, `-6@1-2`.
fn timed(w: &(&str, Option<String>)) -> bool {
    ["focus", "gain", "volume"].contains(&w.0) && w.1.as_ref().is_some_and(|v| v.contains('@'))
}

fn place(path: &str) -> Option<Cache> {
    let real = std::fs::canonicalize(path).ok()?;
    let about = format!("made by edit {}", real.to_string_lossy());
    Some(Cache::of(&sha256_hex(about.as_bytes())))
}

fn here() -> Option<String> {
    Some(std::env::current_dir().ok()?.to_string_lossy().into_owned())
}

/// Every file with what tells whether it is still the same one.
fn known(paths: &[String]) -> Value {
    paths.iter().map(|p| json!([p, identity(p)])).collect()
}

/// This call, and how often the picture was encoded on the way to what it makes.
pub struct Way {
    call: Call,
    encodes: u64,
    files: Vec<String>,
}

/// The way to what this call makes. Says the one call that does it all where there were several.
pub fn begin(words: &[String], w: &Wish, work: &Work) -> Option<Way> {
    let call = Call::of(words, &work.output)?;
    let files: Vec<String> = w.inputs.iter().map(|i| i.path.clone()).collect();
    let mine = u64::from(!work.keep_picture);
    let alone = Way {
        call,
        encodes: mine,
        files,
    };
    let before = || -> Option<Way> {
        let [input] = &w.inputs[..] else { return None };
        let kept = place(&input.path)?.get(WHAT, &Value::Null)?;
        let same = |f: &Value| identity(f[0].as_str().unwrap_or("")).as_deref() == f[1].as_str();
        let was: Vec<Value> = kept["files"].as_array()?.clone();
        if !same(&kept["made"])
            || !was.iter().all(same)
            || kept["cwd"].as_str() != here().as_deref()
        {
            return None;
        }
        Some(Way {
            call: Call::read(&kept["call"])?.then(&alone.call, work.kind)?,
            encodes: kept["encodes"].as_u64()? + mine,
            files: was
                .iter()
                .filter_map(|f| f[0].as_str().map(String::from))
                .collect(),
        })
    };
    let Some(all) = before() else {
        return Some(alone);
    };
    let out = ffskill::runner::realpath(&work.output);
    // over one of its own inputs that call could not be made
    let over = all
        .call
        .inputs
        .iter()
        .any(|i| ffskill::runner::realpath(i) == out);
    if mine > 0 && all.encodes > 1 && !over {
        ffskill::state::note(format!(
            "{} was made by edit: one call does all of it, and encodes the picture once instead of {} times: {} --overwrite",
            w.inputs[0].path,
            all.encodes,
            // the file is there now
            all.call.said(&work.output)
        ));
    }
    Some(all)
}

/// Saved source-to-output timing map of the earlier `edit` calls that cut, trimmed, or retimed a clip.
#[derive(Clone, Debug, PartialEq)]
pub struct PriorEdit {
    pub source: String,
    pub source_seconds: f64,
    /// The parts of each call that changed times, the first call first.
    pub steps: Vec<Vec<Timing>>,
}

/// Strip trailing language suffixes (`talk.en.srt`, `talk_pt-BR.vtt`) to compare media/sidecar stems.
fn base_stem(path: &str) -> Option<String> {
    let stem = std::path::Path::new(path).file_stem()?.to_str()?;
    let lower = stem.to_lowercase();
    if let Some((head, tail)) = lower.rsplit_once(['.', '_', ' ']) {
        let code = tail
            .split('-')
            .next_back()
            .filter(|c| c.len() == 2 && tail.len() != 5)
            .unwrap_or_else(|| tail.split('-').next().unwrap_or(tail));
        if !head.is_empty() && ffskill::tools::caption::is_language(code) {
            return Some(head.to_string());
        }
    }
    Some(lower)
}

/// Whether `captions_path` shares the stem of the pre-cut `source_path` rather than the edited `input_path`.
pub fn looks_like_source_sidecar(captions_path: &str, input_path: &str, source_path: &str) -> bool {
    let (Some(cap), Some(src), Some(inp)) = (
        base_stem(captions_path),
        base_stem(source_path),
        base_stem(input_path),
    ) else {
        return false;
    };
    cap == src && src != inp
}

/// Load the saved source-to-output timing map for a file produced by an earlier time-modifying `edit`.
pub fn prior_edit(input_path: &str) -> Option<PriorEdit> {
    let kept = place(input_path)?.get(MOVED, &Value::Null)?;
    // the file is found by its real path, so it is held against that file, however it is named here
    if identity(input_path).as_deref() != Some(kept["made"].as_str()?) {
        return None;
    }
    let part = |p: &Value| {
        Some(Timing {
            stretches: serde_json::from_value(p["stretches"].clone()).ok()?,
            begins: p["begins"].as_f64()?,
            speed: p["speed"].as_f64()?,
        })
    };
    let step = |s: &Value| s.as_array()?.iter().map(part).collect::<Option<Vec<_>>>();
    let steps: Vec<_> = kept["steps"]
        .as_array()?
        .iter()
        .map(step)
        .collect::<Option<_>>()?;
    (!steps.is_empty()).then_some(PriorEdit {
        source: kept["source"].as_str()?.to_string(),
        source_seconds: kept["source_seconds"].as_f64()?,
        steps,
    })
}

/// Remember where the seconds went, through this call and those before it.
fn keep_times(w: &Wish, work: &Work) {
    if w.inputs.len() != 1 || !matches!(work.kind, Kind::Video | Kind::Gif | Kind::Sound) {
        return;
    }
    let before = prior_edit(&w.inputs[0].path);
    let src = &work.parts[0].src;
    let (source, seconds, mut steps) = match before {
        Some(p) => (p.source, p.source_seconds, p.steps),
        None => (src.path.clone(), src.seconds, vec![]),
    };
    if !work.whole(w) {
        steps.push(work.timings(w.speed));
    }
    let (false, Some(cache)) = (steps.is_empty(), place(&work.output)) else {
        return;
    };
    let part = |t: &Timing| json!({"stretches": t.stretches, "begins": t.begins, "speed": t.speed});
    let steps: Vec<Vec<Value>> = steps.iter().map(|s| s.iter().map(part).collect()).collect();
    cache.put(
        MOVED,
        &Value::Null,
        &json!({
            "made": identity(&work.output),
            "source": source,
            "source_seconds": seconds,
            "steps": steps,
        }),
    );
}

/// Remember how this file was made, for a call that goes on from it.
pub fn keep(way: Option<Way>, w: &Wish, work: &Work) {
    keep_times(w, work);
    let video = ["mp4", "mov", "mkv", "m4v"].contains(&ext(&work.output).as_str());
    let (Some(way), Some(cache)) = (way.filter(|_| video), place(&work.output)) else {
        return;
    };
    let made = json!([work.output, identity(&work.output)]);
    let all = json!({"call": way.call.kept(), "encodes": way.encodes, "files": known(&way.files), "made": made, "cwd": here()});
    cache.put(WHAT, &Value::Null, &all);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(text: &str) -> Call {
        let words: Vec<String> = text.split(' ').map(String::from).collect();
        // a file that is there, so that no stretch is read into it
        let me = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let mut c = Call::of(&words, "out.mp4").unwrap();
        for i in c.inputs.iter_mut().filter(|i| *i == "in.mp4") {
            *i = me.clone();
        }
        c
    }

    fn both(one: &str, other: &str) -> Option<String> {
        let all = call(&format!("in.mp4 -o a.mp4 {one}"))
            .then(&call(&format!("in.mp4 -o b.mp4 {other}")), Kind::Video)?;
        let said = all.said("b.mp4");
        Some(said.split_once(" -o b.mp4 ")?.1.to_string())
    }

    #[test]
    fn two_calls_that_are_one_are_said_as_one() {
        for (one, other, all) in [
            ("--frame 9:16", "--title Hi", "--frame 9:16 --title Hi"),
            (
                "--aspect 9:16",
                "--text A@1-2 --fade 1",
                "--frame 9:16 --text A@1-2 --fade 1",
            ),
            ("--cut 1-2", "--frame 1:1", "--cut 1-2 --frame 1:1"),
            ("--frame 1:1", "--cut 1-2", "--frame 1:1 --cut 1-2"),
            ("--cut 1-2", "--for reels", "--cut 1-2 --for reels"),
            ("--fade-in 1", "--fade-out 1", "--fade-in 1 --fade-out 1"),
            (
                "--brightness 10%",
                "--contrast 10%",
                "--brightness 10% --contrast 10%",
            ),
            (
                "--frame 9:16",
                "--captions a.srt",
                "--frame 9:16 --captions a.srt --old-captions keep",
            ),
            ("--gray", "--lufs=-14", "--grayscale --lufs=-14"),
            (
                "--frame 9:16 --bars",
                "--mute --crf 20",
                "--frame 9:16 --bars --mute --crf 20",
            ),
        ] {
            assert_eq!(both(one, other).as_deref(), Some(all), "{one} | {other}");
        }
    }

    #[test]
    fn where_the_order_matters_nothing_is_said() {
        for (one, other) in [
            ("--title Hi", "--frame 9:16"),
            ("--title Hi", "--gray"),
            ("--text 12 --text-vertical", "--logo in.mp4"),
            ("--logo in.mp4", "--text 12 --text-vertical"),
            ("--fade 1", "--title Hi"),
            ("--fade 1", "--cut 1-2"),
            ("--cut 1-2", "--from 3"),
            ("--speed 2", "--cut 1-2"),
            ("--for reels", "--cut 1-2"),
            ("--frame 9:16", "--frame 1:1"),
            ("--frame 9:16", "--for reels"),
            ("--frame 9:16", "--size 720p"),
            ("--for reels", "--title Hi"),
            ("--contrast 40%", "--brightness 30%"),
            ("--grayscale", "--frame 9:16"),
            ("--fade 1", "--audio b.wav"),
            ("--fade 1", "--fade-in 0.5"),
            ("--fade 1", "--music b.wav"),
            ("--gain 6", "--fade 1"),
            ("--frame 9:16 --focus right@4", "--fade 1"),
            ("--audio b.wav", "--cut 1-2"),
            ("--fps 15", "--speed 2"),
            ("--text A", "--text B"),
            ("--cut 1-2", "--captions a.srt"),
            ("--cut 1-2", "--clean"),
            ("--clean", "--cut 1-2"),
            ("--captions a.srt --captions-to b.srt", "--gray"),
            ("--size 720p", "--frame 9:16"),
            ("--rotate 90", "--frame 9:16"),
            ("--frame 9:16 --focus right@4", "--cut 1-2"),
            ("--music a.mp3", "--lufs -14"),
            ("--mute", "--captions auto"),
            ("--crf 30", "--title Hi"),
            ("--smaller", "--gray"),
            ("--for reels", "--fade 1"),
            ("--fade 1", "--lufs -14"),
            ("--text A --text-at top", "--text B"),
            ("--text A --text-vertical", "--title B"),
            ("--tag a=b", "--no-tags"),
            ("--title A", "--title B"),
        ] {
            assert_eq!(both(one, other), None, "{one} | {other}");
        }
    }

    #[test]
    fn a_picture_or_a_gif_of_what_was_made_is_another_moment() {
        let to = |one: &str, kind| {
            call(&format!("in.mp4 -o a.mp4 {one}"))
                .then(&call("in.mp4 -o b.png"), kind)
                .is_some()
        };
        assert!(to("--frame 9:16 --grayscale", Kind::Still));
        for one in [
            "--from 1",
            "--title Hi",
            "--fade 1",
            "--focus right@4 --frame 9:16",
            "--tag a=b",
        ] {
            assert!(!to(one, Kind::Still), "{one}");
        }
        assert!(!to("--grayscale", Kind::Gif));
    }

    #[test]
    fn a_call_is_read_as_edit_reads_it() {
        let c = call("in.mp4 out.mp4 --gain -6 --overwrite");
        assert_eq!(c.wishes, [("gain", Some("-6".into()))]);
        assert_eq!(Call::read(&c.kept()), Some(c.clone()));
        // an abbreviation or an option of its own: not known, so nothing is said
        let words = |t: &str| t.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(
            Call::of(&words("in.mp4 -o out.mp4 --tit Hi"), "out.mp4"),
            None
        );
        assert_eq!(Call::of(&words("in.mp4 --mute"), "in-edit.mp4"), None);
    }
}
