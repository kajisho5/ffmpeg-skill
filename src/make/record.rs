//! How a clip was made, as a file beside it: what stays of the source, what went and why, what was written, and
//! whether every check passed. `make short --record` writes it, `record FILE` reads it aloud, and
//! `make short --from-record FILE` changes one thing and leaves the rest as it was.

use super::cache::short as few;
use super::checks::Condition;
use super::facts::{seen_from_json, seen_to_json};
use super::source::Source;
use editing::edit::Edit;
use editing::facts::{Heard, Look, On, Seen, Word};
use editing::plan::{self, Plan};
use ffskill::args::{Parsed, argv, refused};
use ffskill::runner::{basename, ffmpeg_version};
use ffskill::state::{die, die_hint, note};
use serde_json::{Map, Value, json};

/// What the file calls itself, so that no other JSON is taken for one.
const KIND: &str = "ffmpeg-skill record";
const FORMAT: u64 = 1;

/// Options that find out or choose anew what a record has settled.
const SETTLED: [(&str, &str); 14] = [
    ("edit", "--edit"),
    ("keep", "--keep"),
    ("drop", "--drop"),
    ("only", "--only"),
    ("sentences", "--sentences"),
    ("part", "--part"),
    ("raw_words", "--raw-words"),
    ("glossary", "--glossary"),
    ("language", "--language"),
    ("model", "--model"),
    ("keep_pauses", "--keep-pauses"),
    ("keep_ums", "--keep-ums"),
    ("who", "--who"),
    ("page", "--page"),
];

/// A stretch that is not in the clip, and why.
type Gone = (f64, f64, Vec<String>);

/// A record as `--from-record` takes it up again.
pub struct Former {
    name: String,
    sum: String,
    source: Value,
    ffmpeg: String,
    gone: Vec<Gone>,
    /// All that was asked of the source up to this clip.
    whole: Edit,
    pub edit: Edit,
    heard: Heard,
    pub seen: Seen,
}

fn read(file: &str) -> Value {
    ffskill::bounds::refuse_input_outside(file);
    // a video given by mistake is not read to its end
    const MOST: u64 = 256 << 20;
    let bytes = match std::fs::metadata(file) {
        Ok(m) if m.len() > MOST => Ok(vec![]),
        _ => std::fs::read(file),
    };
    let bytes = bytes.unwrap_or_else(|e| die(format!("could not read {file}: {e}")));
    let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if v["kind"] != KIND {
        die_hint(
            format!("{file} is not a record of a clip"),
            "make short talk.mp4 --record writes one",
        );
    }
    if v["format"] != FORMAT {
        die(format!(
            "{file} was written by ffmpeg-skill {}, in a form this version does not read",
            v["made_by"]["ffmpeg-skill"].as_str().unwrap_or("?")
        ));
    }
    v
}

fn pairs(v: &Value) -> Option<Vec<(f64, f64)>> {
    let pair = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?));
    v.as_array()?.iter().map(pair).collect()
}

impl Former {
    pub fn open(a: &Parsed) -> Option<Former> {
        let file = a.str("from_record").filter(|f| !f.is_empty())?;
        let given = |k: &str| a.given.contains(&k);
        let anew = SETTLED.iter().find(|o| given(o.0)).map(|o| o.1);
        let captions = a
            .str("captions")
            .is_some_and(|c| !c.is_empty() && c != "off");
        if let Some(o) = anew.or(captions.then_some("--captions FILE")) {
            die_hint(
                format!(
                    "{o} does not go with --from-record: what was heard, seen and chosen stays as it was"
                ),
                "--fix, --cut, --title, --style and --lufs change the clip; without --from-record it is made anew",
            );
        }
        let v = read(&file);
        let former = Former::from_json(&v, &file);
        Some(former.unwrap_or_else(|| {
            die(format!(
                "{file} is not whole: a part of the record is missing"
            ))
        }))
    }

    fn from_json(v: &Value, file: &str) -> Option<Former> {
        let kept = pairs(&v["kept"]).filter(|k| !k.is_empty())?;
        let again = &v["again"];
        let word = |w: &Value| {
            let on = || {
                Some(On {
                    page: w[4].as_u64()? as usize,
                    begins: w[5].as_bool()?,
                    first: w[6].as_u64()? as usize,
                    whole: w[7].as_bool()?,
                })
            };
            let on = on();
            let word = Word {
                text: w[0].as_str()?.into(),
                start: w[1].as_f64()?,
                end: w[2].as_f64()?,
                sure: w[3].as_f64()? as f32,
            };
            Some((word, on))
        };
        let words = again["words"]
            .as_array()?
            .iter()
            .map(word)
            .collect::<Option<Vec<_>>>()?;
        let voice = again["voice"].as_bool()?;
        // without captions no word was on one
        let (words, on): (Vec<Word>, Vec<Option<On>>) = words.into_iter().unzip();
        let mut heard = Heard::new(
            words,
            if voice { kept.clone() } else { vec![] },
            again["language"].as_str()?.into(),
            again["from"].as_str()?.into(),
            again["known"].as_bool()?,
        );
        heard.on = on.into_iter().collect::<Option<_>>().unwrap_or_default();
        let gone = |g: &Value| {
            let why = g["why"]
                .as_array()?
                .iter()
                .map(|w| Some(w.as_str()?.to_string()));
            Some((
                g["from"].as_f64()?,
                g["to"].as_f64()?,
                why.collect::<Option<_>>()?,
            ))
        };
        let edit = Edit {
            exact: kept,
            // all of this is in what was kept and written
            keep: None,
            only: vec![],
            cut: vec![],
            fix: vec![],
            full_transcript: false,
            ..Edit::from_json(&v["asked"]).ok()?
        };
        Some(Former {
            name: basename(file),
            sum: ffskill::sha256::of_file(file).ok()?,
            source: v["source"].clone(),
            ffmpeg: v["made_by"]["ffmpeg"].as_str()?.into(),
            whole: Edit::from_json(&again["edit"]).ok()?,
            gone: v["cut"]
                .as_array()?
                .iter()
                .map(gone)
                .collect::<Option<_>>()?,
            edit,
            heard,
            seen: seen_from_json(&again["seen"])?,
        })
    }

    /// What makes this clip out of the source without the record: the former wishes and the ones of now.
    pub fn whole(&self, now: &Edit) -> Edit {
        let was = self.whole.clone();
        Edit {
            keep: was.keep,
            only: was.only,
            restore_pauses: was.restore_pauses,
            full_transcript: was.full_transcript,
            cut: [was.cut, now.cut.clone()].concat(),
            fix: [was.fix, now.fix.clone()].concat(),
            exact: vec![],
            ..now.clone()
        }
    }

    /// What was heard, for this clip to be planned from.
    pub fn heard(&self) -> Heard {
        let h = &self.heard;
        let mut out = Heard::new(
            h.words.clone(),
            h.speech.clone(),
            h.language.clone(),
            h.from.clone(),
            h.known,
        );
        out.on = h.on.clone();
        out
    }

    /// Stop unless this is the very file the clip was made from.
    pub fn same(&self, src: &Source) {
        let size = std::fs::metadata(&src.path).map(|m| m.len()).ok();
        if size != self.source["bytes"].as_u64() || sum(&src.path) != self.source["sha256"] {
            die_hint(
                format!(
                    "{} is not the file this record is about: that was {}, and what is in it is different",
                    src.path,
                    self.source["file"].as_str().unwrap_or("another one")
                ),
                "give the file the clip was made from, or make the clip anew without --from-record",
            );
        }
        let now = version();
        if now != self.ffmpeg {
            note(format!(
                "the clip was made with FFmpeg {} and this is {now}: picture and sound can differ a little",
                self.ffmpeg
            ));
        }
    }
}

fn version() -> String {
    let (major, minor) = ffmpeg_version();
    format!("{major}.{minor}")
}

fn sum(path: &str) -> String {
    ffskill::sha256::of_file(path).unwrap_or_else(|e| die(format!("could not read {path}: {e}")))
}

/// The source as the record names it. All of the file is read for it, so this runs beside the work.
pub fn source(path: &str) -> Value {
    let bytes = std::fs::metadata(path).map(|m| m.len()).ok();
    json!({"file": basename(path), "bytes": bytes, "sha256": sum(path)})
}

fn overlap(all: &[(f64, f64)], (a, b): (f64, f64)) -> f64 {
    all.iter().map(|k| (k.1.min(b) - k.0.max(a)).max(0.0)).sum()
}

/// What lies between the kept stretches.
fn between(kept: &[(f64, f64)], seconds: f64) -> Vec<(f64, f64)> {
    let mut kept = kept.to_vec();
    kept.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = vec![];
    let mut at = 0.0;
    for (a, b) in kept.into_iter().chain([(seconds, seconds)]) {
        // less than that is how whole frames come out
        if a - at > 0.05 {
            out.push((at, a));
        }
        at = b.max(at);
    }
    out
}

/// What is not in the clip, and why each of it went.
fn gone(
    h: &Heard,
    e: &Edit,
    kept: &[(f64, f64)],
    seconds: f64,
    former: Option<&Former>,
) -> Vec<Gone> {
    const TOUCH: f64 = 0.02;
    let stays = plan::chosen(h, e);
    let unchosen = |g: (f64, f64)| {
        let outside = !e.only.is_empty() && g.1 - g.0 - overlap(&e.only, g) > TOUCH;
        outside
            || e.keep.is_some()
                && h.words.iter().zip(&stays).any(|(w, stay)| {
                    let middle = (w.start + w.end) / 2.0;
                    !stay
                        && g.0 <= middle
                        && middle < g.1
                        && !e.cut.iter().any(|c| c.0 <= middle && middle < c.1)
                })
    };
    between(kept, seconds)
        .into_iter()
        .map(|g| {
            let mut why: Vec<String> = vec![];
            let mut say = |w: &str| {
                if !why.iter().any(|o| o == w) {
                    why.push(w.into());
                }
            };
            if let Some(f) = former {
                for (_, _, old) in f.gone.iter().filter(|o| overlap(&[(o.0, o.1)], g) > 0.001) {
                    old.iter().for_each(|w| say(w));
                }
            }
            if overlap(&e.cut, g) > TOUCH {
                say("asked");
            }
            if former.is_none() {
                if unchosen(g) {
                    say("not chosen");
                }
                if !e.ums && overlap(&h.ums, g) > TOUCH {
                    say("um");
                }
            }
            if why.is_empty() {
                why.push("pause".into());
            }
            (
                few(g.0).as_f64().unwrap_or(g.0),
                few(g.1).as_f64().unwrap_or(g.1),
                why,
            )
        })
        .collect()
}

/// The words of the captions with the times that put them where they are now, whatever is known of the rest.
fn words(h: &Heard, e: &Edit, p: &Plan) -> Vec<Value> {
    let inside = |w: &Word| {
        p.kept
            .iter()
            .any(|k| w.start < k.1 && k.0 < w.end.max(w.start + 0.01))
    };
    // one that was corrected away goes with the word before it
    let mut next = p.on.iter();
    let mut on = p.on.first();
    let all = plan::written(h, e, &p.kept, &p.pause_gaps);
    // in a pause that went: it is written where the next stretch begins, and nobody says it there
    let moved = |w: &Word| {
        let next = p.kept.iter().map(|k| k.0).filter(|k| *k >= w.start);
        let end = p.kept.iter().map(|k| k.1).fold(0.0, f64::max) - 0.001;
        (!inside(w)).then(|| next.min_by(f64::total_cmp).unwrap_or(end))
    };
    let moved: Vec<Option<f64>> = all.iter().map(|x| moved(&x.1)).collect();
    all.into_iter()
        .enumerate()
        .map(|(n, (_, mut w))| {
            if !w.text.trim().is_empty() {
                on = next.next();
            }
            if let Some(at) = moved[n] {
                // each at a time of its own, or a correction of one would go to another
                let behind = moved[n + 1..].iter().filter(|m| **m == Some(at)).count();
                (w.start, w.end) = (at - 0.01 - 0.004 * behind as f64, at + 0.001);
            }
            json!([
                w.text,
                w.start,
                w.end,
                few(w.sure as f64),
                on.map(|o| o.page),
                on.map(|o| o.begins),
                on.map(|o| o.first),
                on.map(|o| o.whole)
            ])
        })
        .collect()
}

/// What there is to write down.
pub struct Work<'a> {
    pub src: &'a Source,
    pub source: Value,
    pub former: Option<&'a Former>,
    pub h: &'a Heard,
    pub seen: &'a Seen,
    pub e: &'a Edit,
    pub whole: &'a Edit,
    pub plan: &'a Plan,
    pub output: &'a str,
    pub did: &'a [String],
    pub not_done: Vec<(&'a str, &'a str)>,
    pub conditions: &'a [Condition],
    pub passed: bool,
}

/// Write it beside the clip, and say where. One that is there stays.
pub fn write(w: Work) -> String {
    let Work {
        src,
        former,
        h,
        e,
        plan: p,
        ..
    } = w;
    let mut source = w.source;
    source["seconds"] = few(src.seconds);
    let mut asked = e.to_json();
    if let Some(m) = asked.as_object_mut() {
        m.remove("exact");
    }
    // faces that are not in the clip do not go along
    let near = |t: f64| p.kept.iter().any(|k| k.0 - 1.0 <= t && t <= k.1 + 1.0);
    let seen = Seen {
        // how many there were says whether a text in the picture is a subtitle
        looks: w
            .seen
            .looks
            .iter()
            .map(|l| Look {
                t: l.t,
                faces: if near(l.t) { l.faces.clone() } else { vec![] },
            })
            .collect(),
        cuts: w.seen.cuts.clone(),
        written: w.seen.written.clone(),
    };
    let gone = gone(h, e, &p.kept, src.seconds, former);
    let mut doc: Vec<(&str, Value)> = vec![
        ("kind", json!(KIND)),
        ("format", json!(FORMAT)),
        (
            "made_by",
            json!({"ffmpeg-skill": env!("CARGO_PKG_VERSION"), "ffmpeg": version(), "words": h.known.then_some(&h.from)}),
        ),
        ("source", source),
        (
            "result",
            json!({"file": basename(w.output), "seconds": few(p.seconds()), "sha256": sum(w.output)}),
        ),
        ("passed", json!(w.passed)),
        ("did", json!(w.did)),
        (
            "not_done",
            w.not_done
                .iter()
                .map(|(what, why)| json!({"what": what, "why": why}))
                .collect(),
        ),
        ("asked", asked),
        ("kept", json!(p.kept)),
        (
            "cut",
            gone.iter()
                .map(|(a, b, why)| json!({"from": a, "to": b, "why": why}))
                .collect(),
        ),
        (
            "captions",
            p.pages
                .iter()
                .map(|c| json!([few(c.start), few(c.end), c.text()]))
                .collect(),
        ),
        (
            "conditions",
            w.conditions.iter().map(Condition::to_json).collect(),
        ),
        (
            "again",
            json!({"edit": w.whole.to_json(), "language": h.language, "from": h.from, "known": h.known, "voice": !h.speech.is_empty(),
                "words": words(h, e, p), "seen": seen_to_json(&seen)}),
        ),
    ];
    if let Some(f) = former {
        doc.insert(3, ("corrects", json!({"record": f.name, "sha256": f.sum})));
    }
    // one line for each, so that it can be read and compared without a program
    let lines: Vec<String> = doc
        .iter()
        .map(|(k, v)| format!("  {}: {v}", json!(k)))
        .collect();
    let text = format!("{{\n{}\n}}\n", lines.join(",\n"));
    let stem = ffskill::captions::splitext_root(w.output);
    // the name is taken before it is written to: another run that ends now gets the next one
    let free = |n: &String| {
        let new = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(n);
        match new {
            Ok(_) => true,
            Err(x) if x.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(x) => die(format!("could not write {n}: {x}")),
        }
    };
    let name = (1..)
        .map(|n| {
            if n == 1 {
                format!("{stem}.record.json")
            } else {
                format!("{stem}.record-{n}.json")
            }
        })
        .find(free)
        .unwrap_or_default();
    if let Err(x) = ffskill::files::whole_bytes(&name, text.as_bytes()) {
        let _ = std::fs::remove_file(&name);
        die(format!("could not write {name}: {x}"));
    }
    name
}

const HELP: &str = "\
ffmpeg-skill record [--json] FILE

How a clip was made, from the record `make short --record` wrote beside it: what was taken out and why, what the
captions say, what could not be done, and whether every check passed.

  ffmpeg-skill make short talk.mp4 --record
  ffmpeg-skill record talk_short.record.json
  ffmpeg-skill make short talk.mp4 --from-record talk_short.record.json --fix \"HEARD=RIGHT\" -o fixed.mp4

  --json   the same as a document

The last call changes that word and leaves the cuts, the sound and every other caption as they were. A record has no
folder in it, only names of files; it does have what is said in the clip, and where faces are.";

/// `ffmpeg-skill record FILE`
pub fn main() {
    let (flags, files): (Vec<String>, Vec<String>) =
        argv().into_iter().partition(|w| w.starts_with('-'));
    if flags.iter().any(|f| f == "-h" || f == "--help") {
        return println!("{HELP}");
    }
    if let Some(f) = flags.iter().find(|f| *f != "--json") {
        refused(
            &format!("record has no {f}"),
            &["record FILE --json".into()],
            None,
        );
    }
    let [file] = files.as_slice() else {
        refused(
            "record reads one file",
            &["record talk_short.record.json".into()],
            None,
        );
    };
    let json = flags.len() == 1;
    ffskill::state::st().json = json;
    let mut v = read(file);
    if json {
        // what only a program needs to do it again
        if let Some(m) = v.as_object_mut() {
            m.remove("again");
        }
        return println!("{v}");
    }
    println!("{}", said(&v, file).join("\n"));
}

fn said(v: &Value, file: &str) -> Vec<String> {
    /// As many as one reads; `--json` has all of them.
    const MOST: usize = 40;
    let text = |v: &Value| v.as_str().unwrap_or("?").to_string();
    let number = |v: &Value| v.as_f64().unwrap_or(0.0);
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let mut out = vec![format!(
        "{}, {:.1} s, from {} ({:.1} s)",
        text(&v["result"]["file"]),
        number(&v["result"]["seconds"]),
        text(&v["source"]["file"]),
        number(&v["source"]["seconds"])
    )];
    if let Some(r) = v["corrects"]["record"].as_str() {
        out.push(format!("corrects {r}"));
    }
    let mut part = |head: &str, all: Vec<String>| {
        if all.is_empty() {
            return;
        }
        out.push(format!("{head}:"));
        let more = all.len().saturating_sub(MOST);
        out.extend(all.into_iter().take(MOST).map(|l| format!("  {l}")));
        if more > 0 {
            let file = ffskill::py::shell_quote(file);
            out.push(format!(
                "  and {more} more: ffmpeg-skill record {file} --json"
            ));
        }
    };
    let cut = |c: &Value| {
        let why: Vec<String> = c["why"]
            .as_array()
            .into_iter()
            .flatten()
            .map(text)
            .collect();
        format!(
            "{:.2}-{:.2}  {}",
            number(&c["from"]),
            number(&c["to"]),
            why.join(", ")
        )
    };
    part(
        "taken out of the source",
        list("cut").iter().map(cut).collect(),
    );
    let asked: Map<String, Value> = v["asked"].as_object().cloned().unwrap_or_default();
    part(
        "asked for",
        asked.iter().map(|(k, v)| format!("{k}: {v}")).collect(),
    );
    let page = |c: &Value| {
        format!(
            "{:.2}-{:.2}  {}",
            number(&c[0]),
            number(&c[1]),
            text(&c[2]).replace('\n', " / ")
        )
    };
    part("captions", list("captions").iter().map(page).collect());
    let undone = |n: &Value| format!("{}: {}", text(&n["what"]), text(&n["why"]));
    part("not done", list("not_done").iter().map(undone).collect());
    let conditions = list("conditions");
    let odd: Vec<&Value> = conditions
        .iter()
        .filter(|c| c["result"] != "pass")
        .collect();
    let check = |c: &&Value| {
        format!(
            "{}: {} (wanted {}), {}",
            text(&c["name"]),
            c["got"],
            c["want"],
            text(&c["result"])
        )
    };
    part("checks that did not pass", odd.iter().map(check).collect());
    out.push(super::verdict(conditions.len(), odd.len()));
    let by = &v["made_by"];
    let words = by["words"]
        .as_str()
        .map_or(String::new(), |w| format!(", words from {w}"));
    out.push(format!(
        "made with ffmpeg-skill {}, FFmpeg {}{words}",
        text(&by["ffmpeg-skill"]),
        text(&by["ffmpeg"])
    ));
    out
}
