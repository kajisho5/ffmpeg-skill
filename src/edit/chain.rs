//! One call instead of several. Whoever works in small steps makes a video vertical, then gives what came out a
//! title, then a fade: each step encodes the picture once more, which takes time and costs sharpness. When the
//! input is what an earlier edit made and one call does the same, that call is said. Of anything that depends on the
//! order nothing is said. Two things come out nearer to what was meant: letters after `--for` keep clear of the
//! app's buttons, and a size after a frame is not rounded twice.

use super::out::ext;
use super::wish::{Size, Takes, WISHES, Wish};
use super::work::Work;
use ffskill::cache::{Cache, identity};
use ffskill::py::{sha256_hex, shell_quote};
use serde_json::{Value, json};

const WHAT: &str = "made by edit";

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
const SHAPE: &[&str] = &["frame", "fit", "bars", "centre", "focus"];
const SIZE: &[&str] = &["size", "width", "height"];
const TURN: &[&str] = &["turn", "flip"];
const COLOUR: &[&str] = &[
    "gray",
    "brightness",
    "contrast",
    "saturation",
    "behind",
    "fps",
];
const DRAWN: &[&str] = &[
    "captions",
    "captions_to",
    "old_captions",
    "title",
    "letters",
    "letters_at",
    "letters_ink",
    "letters_size",
    "logo",
    "logo_at",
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
            if ["--overwrite", "--json", "--json-brief", "--no-cache"].contains(&name) {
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

    /// This call and then `next` on what it made, as one call; None where that is something else.
    fn then(&self, next: &Call) -> Option<Call> {
        // what `edit` does in one call, in its order: time, picture, what is drawn on it, fades
        let twice = |g: &[&str]| self.has(g) && next.has(g);
        if self.has(LAST) || next.inputs.len() != 1 || next.stretched() {
            return None;
        }
        if next.has(TIME)
            && (self.times()
                || self.has(DRAWN)
                || self.has(FADE)
                || self.has(&[
                    "gain",
                    "volume",
                    "lufs",
                    "normalize",
                    "audio",
                    "music",
                    "delay",
                    "chapters",
                ])
                || self.value("focus").is_some_and(|f| f.contains('@')))
        {
            return None;
        }
        let place = &["place"];
        let shaped = |c: &Call| c.has(SHAPE) || c.has(SIZE) || c.has(TURN) || c.has(place);
        let picture = shaped(next) || next.has(COLOUR);
        if picture && (self.has(DRAWN) || self.has(FADE)) || next.has(DRAWN) && self.has(FADE) {
            return None;
        }
        // another size after another shape is one thing; any two others depend on which came first
        let sized = (self.has(SHAPE) || self.has(place))
            && !(self.has(SIZE) || self.has(TURN))
            && next.has(SIZE)
            && !(next.has(SHAPE) || next.has(TURN) || next.has(place));
        if shaped(self) && shaped(next) && !sized {
            return None;
        }
        let heard = |c: &Call| c.has(SOUND) || c.has(place);
        if heard(self) && heard(next) {
            return None;
        }
        // a fade makes a sound quieter, so its loudness depends on which came first
        let levels = |c: &Call| c.has(&["lufs", "normalize", "place"]);
        if levels(self) && next.has(FADE) || self.has(FADE) && levels(next) {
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
        if twice(&["captions"]) || twice(&["chapters"]) || twice(&["title"]) || twice(&["logo"]) {
            return None;
        }
        // where letters stand and how they look is said for all of a call's letters
        let written: &[&str] = &["captions", "title", "letters"];
        let looks: &[&str] = &[
            "letters_at",
            "letters_ink",
            "letters_size",
            "old_captions",
            "captions_to",
        ];
        if twice(written) && (self.has(looks) || next.has(looks)) {
            return None;
        }
        let same = |w: &(&str, _)| next.has(&[w.0]) && !["letters", "tags"].contains(&w.0);
        if self.wishes.iter().any(same) {
            return None;
        }
        let mut all = self.clone();
        all.wishes.extend(next.wishes.iter().cloned());
        Some(all)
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
        // half of a frame is not half of the film
        if alone.call.has(SIZE) && matches!(w.size, Some(Size::Exact(..) | Size::Part(_))) {
            return None;
        }
        Some(Way {
            call: Call::read(&kept["call"])?.then(&alone.call)?,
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
    if mine > 0 && all.encodes > 1 {
        ffskill::state::note(format!(
            "{} was made by edit: one call does all of it, and encodes the picture once instead of {} times: {}",
            w.inputs[0].path,
            all.encodes,
            all.call.said(&work.output)
        ));
    }
    Some(all)
}

/// Remember how this file was made, for a call that goes on from it.
pub fn keep(way: Option<Way>, work: &Work) {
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
            .then(&call(&format!("in.mp4 -o b.mp4 {other}")))?;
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
            ("--text A", "--text B", "--text A --text B"),
            ("--cut 1-2", "--frame 1:1", "--cut 1-2 --frame 1:1"),
            ("--frame 1:1", "--cut 1-2", "--frame 1:1 --cut 1-2"),
            ("--cut 1-2", "--for reels", "--cut 1-2 --for reels"),
            ("--frame 9:16", "--size 720p", "--frame 9:16 --size 720p"),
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
            ("--fade 1", "--title Hi"),
            ("--fade 1", "--cut 1-2"),
            ("--cut 1-2", "--from 3"),
            ("--speed 2", "--cut 1-2"),
            ("--for reels", "--cut 1-2"),
            ("--frame 9:16", "--frame 1:1"),
            ("--frame 9:16", "--for reels"),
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
            ("--tag a=b", "--no-tags"),
            ("--title A", "--title B"),
        ] {
            assert_eq!(both(one, other), None, "{one} | {other}");
        }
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
