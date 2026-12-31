//! One long video, several agents: `--split` divides it where nobody talks and writes a file of captions
//! for each part, `--part` makes one of them, and `--merge` puts them together once every part is as it
//! has to be. Each agent writes into the file of its own part, so none has to wait for another.

use super::Caption;
use crate::analysis::read_text_or_die;
use crate::args::{Opt, Parsed, Ty, Val, opt};
use crate::bounds::{refuse_changed_output, refuse_output_outside, remember};
use crate::cache::Cache;
use crate::captions::{Cue, parse_srt, splitext_root, srt_text, strict_cues};
use crate::emit::emit_none_with;
use crate::files;
use crate::heard::{self, Word};
use crate::lock::Lock;
use crate::names::{self, Name};
use crate::os::text_mode;
use crate::py::shell_quote;
use crate::runner::{refuse_existing_outputs, sibling_temp};
use crate::state::{die, die_hint, die_with, note, refuse, st};
use crate::text::width_em;
use editing::parts::{Cut, Part, clock, divide, unwritten, wrong};
use serde_json::{Value, json};
use std::path::Path;

/// Who has what.
const TABLE: &str = "parts.json";
const NAMES: &str = "glossary.txt";
const MOST: usize = 200;
/// Seconds of talk without a caption that nobody leaves out by accident.
const LEFT_OUT: f64 = 8.0;
/// A word whisper was so little sure of is worth a second look.
const UNSURE: f32 = editing::captions::UNSURE;

pub(super) fn options() -> Vec<Opt> {
    vec![
        opt(
            &["--split", "--parts", "--pieces"],
            "split",
            Ty::Int,
            "divide the video into this many parts for several agents, at silences and with about as much talk in each: every part gets a file of captions of its own, as they are heard or as --srt has them",
            Val::None,
        ),
        opt(
            &["--part", "--piece"],
            "part",
            Ty::Str,
            "make the file of this part only: 3, or 3/4 for the third of four",
            Val::None,
        ),
        opt(
            &["--merge", "--join"],
            "merge",
            Ty::Flag,
            "check the parts and put them together: with -o talk.srt into one subtitle file, otherwise into the video as --mode says. While a part is missing or odd nothing is written, and the answer names it",
            Val::Bool(false),
        ),
        opt(
            &["--dir", "--out-dir", "--parts-dir"],
            "dir",
            Ty::Str,
            "the folder of the parts (default: talk.parts for talk.mp4)",
            Val::None,
        ),
        opt(
            &["--glossary"],
            "glossary",
            Ty::Str,
            "a list of names as they are to be written, one on each line, or heard=right: they are listened for, and --merge names every place that writes one another way",
            Val::None,
        ),
        opt(
            &["--allow-gaps"],
            "allow_gaps",
            Ty::Flag,
            "with --merge: talk without a caption is meant",
            Val::Bool(false),
        ),
    ]
}

/// What was asked of the parts.
pub(super) struct Asked {
    split: Option<usize>,
    part: Option<usize>,
    pub merge: bool,
    gaps: bool,
    folder: String,
    glossary: Option<String>,
}

pub(super) fn asked(a: &Parsed, input: Option<&str>) -> Option<Asked> {
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let number = |n: i128| usize::try_from(n).ok().filter(|n| (1..=MOST).contains(n));
    let mut split = a.int("split").map(|n| {
        number(n).unwrap_or_else(|| {
            die_hint(
                format!("--split {n}: the number of parts is 1 to {MOST}"),
                "--split 4",
            )
        })
    });
    let mut part = None;
    if let Some(p) = text("part") {
        let read = |t: &str| t.trim().parse().ok().and_then(number);
        let two = p.split_once('/').or_else(|| p.split_once(" of "));
        let (one, of) = two.map_or((p.as_str(), None), |(k, n)| (k, Some(n)));
        let of = of.map(read);
        part = read(one).filter(|_| of != Some(None));
        if part.is_none() {
            die_hint(
                format!("--part {p} is no part"),
                "--part 3, or --part 3/4 for the third of four",
            );
        }
        if let Some(Some(of)) = of {
            if split.is_some_and(|s| s != of) {
                die(format!(
                    "--part {p} is one of {of}, and --split asks for another number"
                ));
            }
            split = Some(of);
        }
    }
    let merge = a.flag("merge");
    let making = split.is_some() || part.is_some();
    if !merge && !making {
        if let Some(g) = text("glossary") {
            note(format!(
                "--glossary {g} was not read: the list belongs to --split, --part and --merge"
            ));
        }
        return None;
    }
    let flag = if merge {
        "--merge"
    } else if split.is_some() {
        "--split"
    } else {
        "--part"
    };
    if merge && making {
        die_hint(
            "--merge puts the parts together, --split and --part make them: one after the other",
            "--merge finds how many there are by itself",
        );
    }
    let Some(input) = input else {
        die(format!("{flag} needs the input video"));
    };
    let given = |k: &str| a.flag(k) || text(k).is_some() || !a.list(k).is_empty();
    let other = if merge {
        ["srt", "ass", "text", "transcribe"]
            .into_iter()
            .find(|k| given(k))
    } else {
        ["ass", "text"].into_iter().find(|k| given(k))
    };
    if let Some(other) = other {
        die(if merge {
            format!("--merge takes the captions from the parts: leave --{other} out")
        } else {
            format!("{flag} divides what is said, or the cues of --srt: leave --{other} out")
        });
    }
    let mut folder = text("dir");
    if making && folder.is_none() {
        folder = text("output");
        if let Some(o) = folder
            .as_ref()
            .filter(|o| Path::new(o).extension().is_some())
        {
            let ends = o.to_ascii_lowercase();
            let file = [".srt", ".vtt", ".mp4", ".mov", ".mkv", ".json"];
            if file.iter().any(|e| ends.ends_with(e)) {
                die_hint(
                    format!("{flag} writes a file for each part, and -o {o} is one file"),
                    "-o FOLDER; every part's file gets its name by itself",
                );
            }
        }
    }
    let folder = folder.unwrap_or_else(|| format!("{}.parts", splitext_root(input)));
    let folder = match folder.trim_end_matches(['/', '\\']) {
        "" => folder.clone(),
        f => f.to_string(),
    };
    Some(Asked {
        split,
        part,
        merge,
        gaps: a.flag("allow_gaps"),
        folder,
        glossary: text("glossary"),
    })
}

/// The table of the parts, the same for every agent that asks for the same division.
struct Table {
    source: String,
    seconds: f64,
    language: String,
    names: bool,
    parts: Vec<Part>,
}

fn file_name(id: usize) -> String {
    format!("part-{id:03}.srt")
}

impl Asked {
    fn at(&self, name: &str) -> String {
        crate::os::path_join(&self.folder, name)
    }

    fn file(&self, id: usize) -> String {
        self.at(&file_name(id))
    }

    /// How to ask for something else about the same parts.
    fn call(&self, video: &str, more: &str) -> String {
        let usual = format!("{}.parts", splitext_root(video));
        let dir = match self.folder == usual {
            true => String::new(),
            false => format!(" --dir {}", shell_quote(&self.folder)),
        };
        format!("ffmpeg-skill caption {}{dir} {more}", shell_quote(video))
    }

    /// The names of `--glossary`, or of the list that lies with the parts, and that text.
    fn names(&self) -> (Vec<Name>, Option<String>) {
        let own = self.at(NAMES);
        let from = self.glossary.clone();
        let from = from.or_else(|| Path::new(&own).is_file().then_some(own));
        let text = from.map(|f| read_text_or_die(&f, "--glossary"));
        (text.as_deref().map(names::read).unwrap_or_default(), text)
    }
}

impl Table {
    /// One line for each part, for people to read too.
    fn text(&self) -> String {
        let of = |v: Value| v.to_string();
        let parts: Vec<String> = self
            .parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (id, file) = (i + 1, of(json!(file_name(i + 1))));
                let (start, end, cut) = (of(json!(p.start)), of(json!(p.end)), p.cut.name());
                format!("    {{\"id\": {id}, \"start\": {start}, \"end\": {end}, \"cut\": \"{cut}\", \"file\": {file}}}")
            })
            .collect();
        format!(
            "{{\n  \"source\": {},\n  \"duration\": {},\n  \"language\": {},\n  \"glossary\": {},\n  \"parts\": [\n{}\n  ]\n}}\n",
            of(json!(self.source)),
            of(json!(self.seconds)),
            of(json!(self.language)),
            of(json!(self.names.then_some(NAMES))),
            parts.join(",\n")
        )
    }

    fn read(path: &str) -> Option<Table> {
        if !Path::new(path).is_file() {
            return None;
        }
        let text = read_text_or_die(path, "--dir");
        let part = |p: &Value| {
            Some(Part {
                start: p["start"].as_f64()?,
                end: p["end"].as_f64()?,
                cut: Cut::named(p["cut"].as_str()?)?,
            })
        };
        let table = |v: Value| {
            Some(Table {
                source: v["source"].as_str()?.into(),
                seconds: v["duration"].as_f64()?,
                language: v["language"].as_str()?.into(),
                names: v["glossary"].is_string(),
                parts: v["parts"]
                    .as_array()?
                    .iter()
                    .map(part)
                    .collect::<Option<_>>()?,
            })
        };
        let read = serde_json::from_str(&text).ok().and_then(table);
        let whole = read.filter(|t: &Table| {
            let first = t.parts.first().is_some_and(|p| p.start == 0.0);
            first && t.parts.windows(2).all(|w| w[0].end == w[1].start)
        });
        whole.or_else(|| {
            die_hint(
                format!("{path} is no table of parts as --split writes it"),
                "make the parts again with --split N --overwrite, or name another folder with --dir",
            )
        })
    }
}

/// Written in full beside its place and then named: nobody ever reads half of it.
fn put(path: &str, text: &str) {
    {
        let _lock = Lock::take(path);
        refuse_changed_output(path, None);
        let new = sibling_temp(path, "part");
        let wrote = files::own(&new, text_mode(text)).and_then(|_| files::put(&new, path));
        let _ = std::fs::remove_file(&new);
        if let Err(e) = wrote {
            let msg = format!("could not write {path}: {e}");
            die_with("output", msg, Default::default());
        }
    }
    remember(path);
}

/// What is so about the video.
pub(super) struct Video<'a> {
    pub path: &'a str,
    pub seconds: f64,
    pub sound: bool,
    pub stream: i128,
}

/// As a part's file was first written, to see afterwards what somebody changed: its text, and the talk
/// for which nothing was heard.
fn first_written(video: &str, part: &Part) -> (Cache, Value) {
    let cache = Cache::about(video, true);
    (cache, json!({"start": part.start, "end": part.end}))
}

/// `--split` and `--part`: the table and the files of the parts, as they are heard or as `given` has them.
pub(super) fn split(
    ask: &Asked,
    c: &Caption,
    video: &Video,
    given: Option<&str>,
    how: &heard::Ask,
) -> ! {
    let dry = st().dry_run;
    let given = given.map(parse_srt);
    let (table_at, known) = (ask.at(TABLE), Table::read(&ask.at(TABLE)));
    let (names, list) = ask.names();
    if given.is_none() {
        heard::listener(how); // refused now rather than after the video was divided
    }
    let parts = match (ask.split, &known) {
        (Some(n), _) => {
            let work: Vec<(f64, f64, f64)> = match &given {
                Some(cues) => {
                    let mut c: Vec<_> = cues
                        .iter()
                        .map(|c| (c.0, c.1, c.2.chars().count() as f64))
                        .collect();
                    c.sort_by(|a, b| a.0.total_cmp(&b.0));
                    c
                }
                None => {
                    let talk = heard::stretches(video.path, video.stream);
                    talk.iter().map(|s| (s.0, s.1, s.1 - s.0)).collect()
                }
            };
            divide(&work, video.seconds, n)
        }
        (None, Some(t)) => t.parts.clone(),
        (None, None) => die_hint(
            format!("the video is not divided yet: there is no {table_at}"),
            "--split 4 --part 3 makes the third of four parts",
        ),
    };
    let all = parts.len();
    if let Some(n) = ask.split.filter(|n| *n > all) {
        note(format!(
            "there are not enough silences for {n} parts: {all} it is"
        ));
    }
    if let Some(k) = ask.part.filter(|k| *k > all) {
        refuse(
            "input",
            "no_such_part",
            format!("there is no part {k}: the video is in {all}"),
            Some("the others have all of it, so there is nothing to do for this one".into()),
            json!({"parts": all}),
        );
    }
    let overwrite = st().overwrite;
    let anew = overwrite && ask.part.is_none();
    if let Some(t) = known.as_ref().filter(|t| t.parts != parts && !anew) {
        refuse(
            "input",
            "other_parts",
            format!("{} has the video in {} other parts", ask.folder, t.parts.len()),
            Some("--merge puts those together; --split N --overwrite divides it anew, and what was corrected in them is lost; --dir FOLDER keeps both".into()),
            json!({"parts": t.parts.len()}),
        );
    }
    let mut todo: Vec<usize> = match ask.part {
        Some(k) => vec![k],
        None => (1..=all).collect(),
    };
    refuse_output_outside(&ask.at(TABLE));
    if ask.part.is_some() {
        refuse_existing_outputs(&todo.iter().map(|k| ask.file(*k)).collect::<Vec<_>>());
    } else if !overwrite {
        // somebody may have corrected those that are there
        todo.retain(|k| !Path::new(&ask.file(*k)).exists());
    }

    let mut language = how.language.unwrap_or_default().to_string();
    let mut from = given.as_ref().map(|_| "--srt".to_string());
    let mut words: Vec<Word> = vec![];
    if given.is_none() && !todo.is_empty() && !dry {
        let one = |k: &usize| (parts[k - 1].start, parts[k - 1].end);
        let right: Vec<String> = names.iter().map(|n| n.right.clone()).collect();
        let heard = heard::words(
            video.path,
            &heard::Ask {
                within: (todo.len() == 1 && all > 1).then(|| one(&todo[0])),
                names: &right,
                ..*how
            },
        );
        (language, from, words) = (heard.language, Some(heard.from), heard.words);
    }
    if language.is_empty() {
        let text: String = given.iter().flatten().map(|c| c.2.as_str()).collect();
        language = editing::breaks::script_of(&text).into();
    }
    if let Some(t) = &known {
        language = t.language.clone();
    }

    if !dry && let Err(e) = std::fs::create_dir_all(&ask.folder) {
        let msg = format!("could not make the folder {}: {e}", ask.folder);
        die_with("output", msg, Default::default());
    }
    let talk = match video.sound && !todo.is_empty() && !dry {
        true => heard::talk(video.path, video.stream),
        false => vec![],
    };
    let widest = c.max_line_em().filter(|_| c.mode != "mux");
    let mut rows = vec![];
    let mut made = vec![];
    for (i, p) in parts.iter().enumerate() {
        let (id, path) = (i + 1, ask.file(i + 1));
        if ask.part.is_some_and(|k| k != id) {
            continue;
        }
        let mut row =
            json!({"id": id, "start": p.start, "end": p.end, "cut": p.cut.name(), "file": path});
        if todo.contains(&id) && !dry {
            let inside = |a: f64, b: f64| (p.start..p.end).contains(&((a + b) / 2.0));
            let mut unsure = vec![];
            let cues: Vec<Cue> = match &given {
                Some(all) => all.iter().filter(|c| inside(c.0, c.1)).cloned().collect(),
                None => {
                    let own = heard::Heard {
                        words: words
                            .iter()
                            .filter(|w| inside(w.start, w.end))
                            .cloned()
                            .collect(),
                        language: language.clone(),
                        from: String::new(),
                    };
                    let made = own.cues(widest.unwrap_or(26.0), c.max_lines as usize, width_em);
                    let mut cues = c.layout_cues(&made, widest).0;
                    for q in &mut cues {
                        (q.0, q.1) = (q.0.max(p.start), q.1.min(p.end));
                    }
                    let odd = own.words.iter().filter(|w| w.sure < UNSURE);
                    let of = |w: &Word| {
                        cues.iter()
                            .position(|q| w.start < q.1)
                            .map_or(cues.len(), |n| n + 1)
                    };
                    unsure = odd.map(|w| json!([of(w), w.text.trim()])).collect();
                    cues
                }
            };
            let text = srt_text(&cues);
            put(&path, &text);
            let (cache, on) = first_written(video.path, p);
            let quiet = unwritten(&within(&talk, p), &cues, LEFT_OUT);
            cache.put("part", &on, &json!({"text": text, "quiet": quiet}));
            row["captions"] = json!(cues.len());
            if !unsure.is_empty() {
                row["unsure"] = json!(unsure);
            }
            made.push(path);
        } else if !dry {
            row["kept"] = json!(true);
        }
        rows.push(row);
    }
    let table = Table {
        source: crate::os::basename(video.path),
        seconds: video.seconds,
        language: language.clone(),
        names: list.is_some() || known.as_ref().is_some_and(|t| t.names),
        parts,
    };
    if !dry {
        if let Some(l) = list.filter(|_| anew || !Path::new(&ask.at(NAMES)).exists()) {
            put(&ask.at(NAMES), &l);
        }
        // every agent has the same table: one of them writes it
        let there = || Path::new(&table_at).exists();
        if anew || !there() {
            let _turn = Lock::wait(&format!("{table_at}.new"), || !anew && there(), || ());
            if anew || !there() {
                put(&table_at, &table.text());
            }
        }
        made.push(table_at.clone());
    }

    let next = match ask.part {
        Some(k) => ask.call(
            video.path,
            &format!("--merge, once the other parts are there too (this is {k} of {all})"),
        ),
        None => ask.call(video.path, "--merge -o talk.srt, or -o talk_captioned.mp4"),
    };
    if !st().json {
        for r in &rows {
            let n = |k: &str| clock(r[k].as_f64().unwrap_or(0.0));
            let what = match r["captions"].as_u64() {
                Some(1) => "1 caption".into(),
                Some(n) => format!("{n} captions"),
                None if dry => String::new(),
                None => "kept as it is".into(),
            };
            let (id, file) = (&r["id"], r["file"].as_str().unwrap_or(""));
            println!("{id}/{all}  {} - {}  {what}  {file}", n("start"), n("end"));
        }
        if !dry {
            eprintln!("correct each file by itself; then {next}");
        }
    }
    emit_none_with(
        vec![
            ("folder".into(), json!(ask.folder)),
            ("table".into(), json!(table_at)),
            ("language".into(), json!(language)),
            ("from".into(), json!(from)),
            ("parts".into(), json!(rows)),
            ("next".into(), json!(next)),
            ("unverified".into(), json!([])),
        ],
        &made,
    );
    crate::state::leave();
}

/// The talk of a part.
fn within(talk: &[(f64, f64)], p: &Part) -> Vec<(f64, f64)> {
    let cut = talk.iter().map(|t| (t.0.max(p.start), t.1.min(p.end)));
    cut.filter(|t| t.1 > t.0).collect()
}

/// The parts put together.
pub(super) struct Merged {
    pub cues: Vec<Cue>,
    pub language: String,
    /// The result's `parts`.
    pub facts: Value,
}

/// `--merge`: every part read and checked. Refused as long as one of them is not as it has to be, with
/// what is wrong in which part.
pub(super) fn merge(ask: &Asked, video: &Video) -> Merged {
    let table_at = ask.at(TABLE);
    let Some(table) = Table::read(&table_at) else {
        die_hint(
            format!("there are no parts to put together: {table_at} is not there"),
            ask.call(video.path, "--split 4"),
        );
    };
    if (table.seconds - video.seconds).abs() > 0.1 {
        die_hint(
            format!(
                "{} are the parts of a video of {}, and {} is {} long",
                ask.folder,
                clock(table.seconds),
                video.path,
                clock(video.seconds)
            ),
            "--dir names the folder of this video's parts",
        );
    }
    let (names, _) = ask.names();
    let talk = if video.sound {
        heard::talk(video.path, video.stream)
    } else {
        vec![]
    };
    let mut odd: Vec<(usize, String, Vec<String>)> = vec![];
    let (mut cues, mut facts) = (vec![], vec![]);
    let mut missing = None;
    for (i, p) in table.parts.iter().enumerate() {
        let (id, path) = (i + 1, ask.file(i + 1));
        if !Path::new(&path).is_file() {
            missing.get_or_insert(id);
            odd.push((id, path, vec!["the file is not there".into()]));
            continue;
        }
        let text = read_text_or_die(&path, "--merge");
        let (own, unread) = strict_cues(&text);
        let mut what = unread;
        what.extend(wrong(&own, p));
        for (n, q) in own.iter().enumerate() {
            let found = names::odd(&q.2, &names).into_iter();
            what.extend(found.map(|o| {
                let at = clock(q.0);
                format!(
                    "caption {} at {at} says {:?}, and the glossary {:?}",
                    n + 1,
                    o.written,
                    o.right
                )
            }));
        }
        let (cache, on) = first_written(video.path, p);
        let first = cache.get("part", &on);
        let mut quiet = vec![];
        for (a, b) in unwritten(&within(&talk, p), &own, LEFT_OUT) {
            // nothing was heard there either
            let known = first.as_ref().and_then(|f| f["quiet"].as_array());
            let known = known.into_iter().flatten().any(|q| {
                let (x, y) = (q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0));
                a < y && x < b && b.min(y) - a.max(x) > 0.8 * (b - a)
            });
            let said = format!(
                "nothing is written from {} to {}, where somebody talks",
                clock(a),
                clock(b)
            );
            match known || ask.gaps {
                true => quiet.push(json!([a, b])),
                false => what.push(said),
            }
        }
        if !what.is_empty() {
            odd.push((id, path, what));
            continue;
        }
        let mut row = json!({"id": id, "captions": own.len(), "file": path});
        if let Some(before) = first.as_ref().and_then(|f| f["text"].as_str()) {
            let before = strict_cues(before).0;
            let same = |q: &&Cue| {
                !before
                    .iter()
                    .any(|b| b.2 == q.2 && (b.0 - q.0).abs() < 0.002)
            };
            row["changed"] = json!(
                own.iter()
                    .filter(same)
                    .count()
                    .max(before.len().saturating_sub(own.len()))
            );
        }
        if !quiet.is_empty() {
            row["without_captions"] = json!(quiet);
        }
        facts.push(row);
        cues.extend(own);
    }
    if !odd.is_empty() {
        not_ready(ask, video.path, &odd, table.parts.len(), missing);
    }
    if cues.is_empty() {
        die(format!("no part in {} has a caption", ask.folder));
    }
    let untouched: Vec<String> = facts
        .iter()
        .filter(|f| f["changed"] == 0 && f["captions"] != 0)
        .map(|f| f["id"].to_string())
        .collect();
    if !untouched.is_empty() {
        let (which, is) = match untouched.len() {
            1 => ("part", "is"),
            _ => ("parts", "are"),
        };
        note(format!(
            "{which} {} {is} as first written: nobody changed anything",
            untouched.join(", ")
        ));
    }
    Merged {
        cues,
        language: table.language,
        facts: json!(facts),
    }
}

fn not_ready(
    ask: &Asked,
    video: &str,
    odd: &[(usize, String, Vec<String>)],
    all: usize,
    missing: Option<usize>,
) -> ! {
    const SAID: usize = 5;
    let mut said = vec![];
    for (id, path, what) in odd {
        let more = match what.len().saturating_sub(SAID) {
            0 => String::new(),
            n => format!("; and {n} more"),
        };
        let what = what[..what.len().min(SAID)].join("; ");
        said.push(format!("part {id} ({path}): {what}{more}"));
    }
    let are = if odd.len() == 1 { "is" } else { "are" };
    let hint = match missing {
        Some(k) if odd.iter().all(|o| o.2 == ["the file is not there"]) => {
            format!("{} makes it", ask.call(video, &format!("--part {k}")))
        }
        _ => {
            let k = odd[0].0;
            let again = ask.call(video, &format!("--part {k} --overwrite"));
            format!(
                "correct them in their files, the others stay as they are; {again} writes part {k} anew as it was heard"
            )
        }
    };
    refuse(
        "input",
        "parts_not_ready",
        format!(
            "{} of {all} parts {are} not ready. {}",
            odd.len(),
            said.join(". ")
        ),
        Some(hint),
        json!({"parts": odd.iter().map(|o| o.0).collect::<Vec<_>>(),
            "problems": odd.iter().map(|o| json!({"part": o.0, "file": o.1, "what": o.2})).collect::<Vec<_>>()}),
    );
}
