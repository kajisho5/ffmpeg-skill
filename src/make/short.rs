//! `make short`: someone talking becomes a clip people watch to the end.
//!
//! Facts (what is said, where the faces are) and an edit (what is wanted) give a plan; the plan is
//! carried out in one encode, and the written file is checked.

use super::cache::{Cache, short as few};
use super::checks::{self, Condition};
use super::facts::{self, Ask};
use super::render::{self, How};
use super::source::Source;
use super::terms::Glossary;
use super::{page, picture, record, script};
use editing::edit::{self, Edit};
use editing::facts::{Heard, Word};
use editing::places::{FRAMES, PLACES};
use editing::plan::{OldText, WHOLE};
use editing::{camera, pace, plan, sentences};
use ffskill::args::{Opt, Parsed, Ty, Val, apply_common, choice, common_of, opt, parse, part_of};
use ffskill::emit::emit;
use ffskill::probe::{Role, probe};
use ffskill::state::{die, die_hint, note, st};
use senses::letters::Letters;
use serde_json::{Map, Value, json};

const TOOL: &str = "make short";
/// Nothing was written: the caller has to choose first.
const NEEDS_CHOICE: i32 = 3;

fn options() -> Vec<Opt> {
    let places: Vec<&'static str> = PLACES.iter().map(|p| p.name).collect();
    let frames: Vec<&'static str> = FRAMES.iter().map(|f| f.0).collect();
    let text = |n: &'static str, d: &'static str, help: &'static str| {
        opt(&[n], d, Ty::Str, help, Val::None)
    };
    let flag = |n: &'static str, d: &'static str, help: &'static str| {
        opt(&[n], d, Ty::Flag, help, Val::Bool(false))
    };
    let mut o = vec![
        opt(
            &["-o", "--output"],
            "output",
            Ty::Str,
            "the finished clip (default: NAME_short.mp4 beside the source)",
            Val::None,
        ),
        Opt {
            choices: Some(places),
            ..text("--for", "place", "where it goes")
        },
        Opt {
            choices: Some(frames),
            ..text(
                "--frame",
                "frame",
                "the frame's shape, when it is not the place's own",
            )
        },
        text("--title", "title", "a line shown over the first seconds"),
        opt(
            &["--max-seconds"],
            "max_seconds",
            Ty::Float,
            "the longest it may be (1 to 43200; default: what the place takes)",
            Val::None,
        ),
        text("--keep", "keep", "the sentences to keep, by number: 1-4,7"),
        text("--drop", "drop", "the sentences to leave out, by number"),
        text(
            "--only",
            "only",
            "use only these stretches: 1:00-2:00,2:30-2:45",
        ),
        text("--cut", "cut", "take these stretches out: 12.5-14"),
        text(
            "--protect",
            "protect",
            "leave these stretches whole, silent or not, as a screen that hangs: 0:12-0:20",
        ),
        opt(
            &["--take-out"],
            "take_out",
            Ty::Append,
            "words to take out wherever they are said: \"you know\"; can be given again",
            Val::None,
        ),
        opt(
            &["--fix"],
            "fix",
            Ty::Append,
            "words the captions should write differently: HEARD=RIGHT; can be given again",
            Val::None,
        ),
        flag(
            "--raw-words",
            "raw_words",
            "with --sentences --json: listen anew and include model words before filler removal",
        ),
        flag(
            "--sentences",
            "sentences",
            "only list what is said, numbered, and write nothing",
        ),
        text(
            "--part",
            "part",
            "with --sentences: only a part of the list, 2/4 is the second of four. The numbers stay the same, so several agents can read a long talk at the same time and name the best of their part",
        ),
        Opt {
            choices: Some(vec!["left", "right"]),
            ..text(
                "--who",
                "who",
                "of several people, the one the frame stays on: the one furthest left or right",
            )
        },
        flag("--keep-pauses", "keep_pauses", "leave the pauses in"),
        flag(
            "--no-pauses",
            "no_pauses",
            "take the pauses out, as it does by itself",
        ),
        flag(
            "--no-ums",
            "no_ums",
            "take every um and uh out, as it does by itself",
        ),
        flag(
            "--keep-ums",
            "keep_ums",
            "leave every um and uh in; they are taken out where a speech model listens",
        ),
        text(
            "--glossary",
            "glossary",
            "local terms to check after listening: Chinese phrases or HEARD=RIGHT, one per line; suggestions only",
        ),
        text(
            "--captions",
            "captions",
            "a cue file (.srt, .vtt) to use instead of listening, auto to listen, as it does by itself, or off",
        ),
        text(
            "--script",
            "script",
            "the text that is read out (.txt): the captions are spelled as it is and timed by the voice, and where something is said twice only the last take stays",
        ),
        Opt {
            choices: Some(edit::Old::NAMES.to_vec()),
            ..text(
                "--old-captions",
                "old_captions",
                "subtitles that are in the picture already: cut leaves them out of the frame (done where new ones are written), keep leaves them in",
            )
        },
        choice(&["--style"], "style", edit::STYLES, "bold"),
        text(
            "--accent",
            "accent",
            "the colour of the word being said: #ffd60a",
        ),
        text(
            "--language",
            "language",
            "the language spoken, as a code (en, ja); found out when left out",
        ),
        text(
            "--model",
            "model",
            "the speech model: base, small, or a folder",
        ),
        opt(
            &["--lufs"],
            "lufs",
            Ty::Float,
            "loudness in LUFS (-30 to -5)",
            Val::Float(-14.0),
        ),
        text(
            "--edit",
            "edit",
            "all of this at once, as the review page hands it over: a file, or the JSON itself",
        ),
        flag(
            "--page",
            "page",
            "write review HTML beside the clip. It needs the original if over 300 s or if preview encoding fails",
        ),
        flag(
            "--record",
            "record",
            "write beside the clip how it was made: NAME.record.json has what was cut and why, the captions and every check. It has what is said and where faces are, and no folders",
        ),
        text(
            "--from-record",
            "from_record",
            "take the cuts, the words and the faces from this record and change only what this call says (--fix, --cut, --title, --style, ...); writes a record of its own",
        ),
        flag(
            "--no-picture",
            "no_picture",
            "do not write the before and after picture",
        ),
        flag(
            "--details",
            "details",
            "say everything: each condition, each caption, the commands",
        ),
        flag(
            "--no-cache",
            "no_cache",
            "listen and look again, and keep nothing",
        ),
        choice(
            &["--preset"],
            "preset",
            &ffskill::decision::X264_PRESETS,
            "veryfast",
        ),
    ];
    o.extend(common_of(
        &[
            "overwrite",
            "dry_run",
            "json",
            "json_brief",
            "timeout",
            "progress",
        ],
        18,
    ));
    o
}

/// Every place takes an upright picture as it is.
pub fn upright(e: &mut Edit, src: &Source) {
    let wide =
        editing::places::place(&e.place).is_some_and(|p| !["9:16", "4:5"].contains(&p.frame));
    if e.frame.is_none() && wide && src.shown.0 < src.shown.1 {
        e.frame = Some("9:16".into());
    }
}

/// The edit file, with what is on the command line laid over it.
fn wanted(a: &Parsed, former: Option<Edit>) -> Edit {
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let mut e = match text("edit") {
        Some(f) => super::edit_in(&f),
        None => former.unwrap_or_default(),
    };
    let given = |k: &str| a.given.contains(&k);
    if let Some(v) = text("place") {
        // a short for YouTube is a Short
        e.place = if v == "youtube" && text("frame").is_none() {
            "shorts".into()
        } else {
            v
        };
    }
    if let Some(v) = text("frame") {
        e.frame = Some(v);
    }
    if let Some(v) = text("title") {
        e.title = Some(v);
    }
    if let Some(v) = a.float("max_seconds") {
        e.most = Some(v);
    }
    if a.flag("keep_ums") {
        e.ums = true;
    }
    if a.flag("keep_pauses") {
        e.pauses = true;
    }
    // what it does by itself, also where a file says otherwise
    if a.flag("no_ums") {
        e.ums = false;
    }
    if a.flag("no_pauses") {
        e.pauses = false;
    }
    if given("captions_auto") {
        e.captions = true;
    }
    if given("style")
        && let Some(v) = text("style")
    {
        e.style = v;
    }
    if let Some(v) = text("accent") {
        e.accent = Some(v);
    }
    if given("lufs")
        && let Some(v) = a.float("lufs")
    {
        e.lufs = v;
    }
    if let Some(o) = text("old_captions").and_then(|o| edit::Old::named(&o)) {
        e.old_captions = o;
    }
    if text("captions").as_deref() == Some("off") {
        e.captions = false;
    }
    let time = |flag: &str, t: String| {
        edit::ranges(&t)
            .unwrap_or_else(|x| die_hint(format!("{flag} {t}: {x}"), "--only 1:00-2:00,2:30-2:45"))
    };
    if let Some(t) = text("only") {
        e.only = time("--only", t);
    }
    if let Some(t) = text("cut") {
        e.cut.extend(time("--cut", t));
    }
    if let Some(t) = text("protect") {
        e.protect.extend(time("--protect", t));
    }
    e
}

fn list(a: &Parsed, k: &str) -> Vec<String> {
    match a.get(k) {
        Val::List(l) => l.clone(),
        _ => vec![],
    }
}

/// Where something is said, as the first and the last word of each place.
fn said(flag: &str, words: &[Word], text: &str) -> Vec<(usize, usize)> {
    let hits = sentences::said(words, text);
    if hits.is_empty() {
        die_hint(
            format!("{flag}: nobody says {text:?}"),
            "--sentences shows what was heard",
        );
    }
    hits
}

/// The parts of the edit that name sentences and words, once those are known. True where it is said which sentences
/// to keep.
fn named(e: &mut Edit, a: &Parsed, h: &Heard) -> bool {
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let (keep, drop) = (text("keep"), text("drop"));
    let (fixes, gone) = (list(a, "fix"), list(a, "take_out"));
    let picked = keep.is_some() || e.keep.is_some();
    let by_number = picked || drop.is_some() || a.flag("sentences") || text("script").is_some();
    if (by_number || !fixes.is_empty() || !gone.is_empty()) && h.words.is_empty() {
        die_hint(
            "there is nothing to choose from: the words of this video are not known",
            if h.known {
                "nothing was heard in it"
            } else {
                "ffmpeg-skill setup speech, or --captions FILE.srt"
            },
        );
    }
    let most = h.sentences.len();
    let read = |flag: &str, list: &str| {
        sentences::numbers(list, most).unwrap_or_else(|x| {
            die_hint(
                format!("{flag} {list}: {x}"),
                "--sentences lists them, numbered",
            )
        })
    };
    if let Some(k) = &keep {
        e.keep = Some(read("--keep", k));
    }
    if let Some(d) = &drop {
        let out = read("--drop", d);
        let mut stay = e.keep.take().unwrap_or_else(|| (1..=most).collect());
        stay.retain(|n| !out.contains(n));
        e.keep = Some(stay);
    }
    if let Some(k) = &mut e.keep {
        k.sort_unstable();
        k.dedup();
    }
    let hesitating = ffskill::heard::ums(&h.language);
    for text in &gone {
        // every one of them goes anyway
        if !e.ums && hesitating.contains(&ffskill::words::plain(text).as_str()) {
            continue;
        }
        for (first, last) in said("--take-out", &h.words, text) {
            e.cut.push((h.words[first].start, h.words[last].end));
        }
    }
    // a sentence that was left out and is to stay whole: only the caller knows which
    let stays = plan::chosen(
        h,
        &Edit {
            only: vec![],
            cut: vec![],
            ..e.clone()
        },
    );
    let middle = |w: &Word| (w.start + w.end) / 2.0;
    let lost = h.sentences.iter().position(|s| {
        (s.from..s.to).any(|i| {
            !stays[i]
                && e.protect
                    .iter()
                    .any(|p| p.0 <= middle(&h.words[i]) && middle(&h.words[i]) < p.1)
        })
    });
    let given = ["protect", "keep", "drop"]
        .iter()
        .any(|k| a.given.contains(k));
    if let Some(n) = lost.filter(|_| given) {
        die_hint(
            format!(
                "sentence {} is left out, and --protect (or \"protect\" of the edit) says that it stays",
                n + 1
            ),
            "keep that sentence as well, or protect a shorter stretch",
        );
    }
    picked
}

/// The corrections of the captions, and whether the edit as a whole can be done. `read`: the script beside the words.
fn corrected(e: &mut Edit, a: &Parsed, h: &Heard, read: Option<&script::Read>) {
    // what the captions have now is what somebody sees and corrects; only where it is not in them what was heard
    let shown = read.map_or(&h.words, |r| &r.words);
    let places: Vec<usize> = (0..shown.len())
        .filter(|i| !shown[*i].text.trim().is_empty())
        .collect();
    let seen: Vec<Word> = places.iter().map(|i| shown[*i].clone()).collect();
    for f in &list(a, "fix") {
        let Some((heard, right)) = f.split_once('=') else {
            die_hint(format!("--fix {f} has no ="), "--fix fmpeg=FFmpeg");
        };
        let mut hits = sentences::said(&seen, heard);
        for hit in &mut hits {
            *hit = (places[hit.0], places[hit.1]);
        }
        let (words, hits) = match hits.is_empty() {
            true => (&h.words, said("--fix", &h.words, heard)),
            false => (shown, hits),
        };
        for (first, last) in hits {
            let middle = |i: usize| (h.words[i].start + h.words[i].end) / 2.0;
            // the marks around the words stay
            let mark = |c: char| !c.is_alphanumeric();
            let (one, end) = (&words[first].text, &words[last].text);
            let before = &one[..one.len() - one.trim_start_matches(mark).len()];
            let after = &end[end.trim_end_matches(mark).len()..];
            e.fix
                .push((middle(first), format!("{before}{right}{after}")));
            // what it takes the place of is not written
            e.fix
                .extend((first + 1..=last).map(|i| (middle(i), String::new())));
        }
    }
    let thousandth = |t: f64| (t * 1e3).round() / 1e3;
    for c in &mut e.cut {
        *c = (thousandth(c.0), thousandth(c.1));
    }
    for f in &mut e.fix {
        f.0 = thousandth(f.0);
    }
    if let Err(x) = e.check(h.sentences.len()) {
        die(x);
    }
}

struct Report<'a> {
    suggestions: Option<&'a [Value]>,
    script: Option<&'a script::Read>,
    raw: Option<Vec<Value>>,
}

/// `needs_choice`: the clip would be too long, and which words matter is not for a program to say.
fn ask(
    h: &Heard,
    kept: &[(f64, f64)],
    most: f64,
    report: Report,
    only_list: bool,
    part: Option<(usize, usize)>,
) -> ! {
    // more to read than one agent has to read alone
    const LONG: usize = 200;
    let all = h.sentences.len();
    let listed = part.map_or(0..all, |(k, n)| share(&h.sentences, k, n));
    let long: f64 = kept.iter().map(|k| k.1 - k.0).sum();
    // a take that is said again: how long it is, not how little of it is left
    let twice = report.script.map_or(vec![], |r| r.said_again(h));
    let own = |i: usize, s: &sentences::Sentence| match twice.contains(&(i + 1)) {
        true => s.end - s.start,
        false => pace::moved_near(s.end, kept) - pace::moved_near(s.start, kept),
    };
    let next = format!("{} --keep NUMBERS", same_call(&["--keep", "--part"]));
    let why = format!(
        "without its pauses this is {long:.1} s and may be {most:.0} s: name the sentences to keep"
    );
    if st().json {
        let mut doc = Map::new();
        doc.insert(
            "status".into(),
            json!(if only_list {
                "completed"
            } else {
                "needs_choice"
            }),
        );
        if !only_list {
            doc.insert("why".into(), json!(why));
            doc.insert("next".into(), json!(next));
        }
        doc.insert("seconds".into(), few(long));
        let list = h
            .sentences
            .iter()
            .enumerate()
            .filter(|(i, _)| listed.contains(i))
            .map(|(i, s)| json!([i + 1, few(own(i, s)), s.text]));
        doc.insert("sentences".into(), list.collect());
        if !twice.is_empty() {
            doc.insert("said_again_later".into(), json!(twice));
        }
        if report.script.is_some() && !st().notes.is_empty() {
            doc.insert("notes".into(), json!(st().notes));
        }
        if let Some(raw) = report.raw {
            doc.insert("raw_words".into(), Value::Array(raw));
            doc.insert("language".into(), json!(h.language));
            doc.insert("from".into(), json!(h.from));
        }
        if let Some(items) = report.suggestions {
            let inside = |v: &&Value| {
                v["sentence"]
                    .as_u64()
                    .is_some_and(|i| listed.contains(&(i as usize - 1)))
            };
            doc.insert(
                "suggestions".into(),
                items.iter().filter(inside).cloned().collect(),
            );
        }
        if part.is_some() {
            doc.insert("of".into(), json!(all));
        } else if all > LONG {
            doc.insert("share".into(), json!(shared()));
        }
        println!("{}", Value::Object(doc));
    } else {
        for (i, s) in h.sentences.iter().enumerate() {
            if listed.contains(&i) {
                let again = match twice.contains(&(i + 1)) {
                    true => " [said again later]",
                    false => "",
                };
                println!("{} ({:.1} s) {}{again}", i + 1, own(i, s), s.text);
            }
        }
        if !only_list {
            eprintln!("{why}\n{next}");
        }
        if part.is_none() && all > LONG {
            eprintln!("{}", shared());
        }
    }
    std::process::exit(if only_list { 0 } else { NEEDS_CHOICE });
}

/// How several agents read a long list.
fn shared() -> String {
    format!(
        "four agents can read a quarter each: {} --sentences --part 1/4 (to 4/4); the numbers are the same",
        same_call(&["--keep", "--part"])
    )
}

/// This call again, without what the next one says `anew`: the sentences are counted in what these captions and
/// stretches leave, and the clip is made as it was asked for.
fn same_call(anew: &[&str]) -> String {
    let mut out = String::from("ffmpeg-skill make short");
    let mut words = ffskill::args::argv().into_iter();
    let known = options();
    while let Some(w) = words.next() {
        let name = w.split_once('=').map_or(w.as_str(), |p| p.0);
        match ffskill::args::full_name(&known, name).as_str() {
            "--sentences" | "--json" | "--json-brief" | "--dry-run" | "--raw-words" => {}
            // what follows are files, and options are going to be put after them
            "--" => {
                for file in words.by_ref() {
                    let named = if file.starts_with('-') {
                        format!("./{file}")
                    } else {
                        file
                    };
                    out.push_str(&format!(" {}", ffskill::py::shell_quote(&named)));
                }
            }
            name if anew.contains(&name) => {
                if !w.contains('=') {
                    words.next();
                }
            }
            // -oCLIP.mp4
            _ if anew
                .iter()
                .any(|n| n.len() == 2 && !w.starts_with("--") && w.starts_with(n)) => {}
            _ => out.push_str(&format!(" {}", ffskill::py::shell_quote(&w))),
        }
    }
    out
}

/// The sentences of part `k` of `n`, each with about as much to read.
fn share(all: &[sentences::Sentence], k: usize, n: usize) -> std::ops::Range<usize> {
    let long = |s: &sentences::Sentence| s.text.chars().count() as f64;
    let work: Vec<_> = all.iter().map(|s| (s.start, s.end, long(s))).collect();
    let end = all.last().map_or(0.0, |s| s.end + 1.0);
    let parts = editing::parts::divide(&work, end, n);
    let Some(p) = parts.get(k - 1) else {
        return 0..0; // fewer sentences than parts: the others have them all
    };
    let first = |t: f64| all.partition_point(|s| (s.start + s.end) / 2.0 < t);
    first(p.start)..first(p.end)
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    // said twice: numbers and stretches add up, and of anything else only the caller knows which one is meant
    for (k, all) in std::mem::take(&mut a.again) {
        if !["keep", "drop", "only", "cut", "protect"].contains(&k) {
            let name = opts.iter().find(|o| o.dest == k).map_or(k, |o| o.names[0]);
            die_hint(
                format!("{name} is said {} times: {}", all.len(), all.join(" | ")),
                "say it once",
            );
        }
        a.vals.insert(k, Val::Str(all.join(",")));
    }
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    for (no, keep, named) in [
        ("no_pauses", "keep_pauses", "--no-pauses and --keep-pauses"),
        ("no_ums", "keep_ums", "--no-ums and --keep-ums"),
    ] {
        if a.flag(no) && a.flag(keep) {
            die_hint(
                format!("{named} ask for opposite things"),
                "say one of them",
            );
        }
    }
    // auto is what it does by itself, as in edit
    if a.str("captions").as_deref() == Some("auto") && !std::path::Path::new("auto").exists() {
        a.vals.remove("captions");
        a.given.retain(|k| *k != "captions");
        a.given.push("captions_auto");
    }
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    if text("script").is_some()
        && let Some(c) = text("captions")
    {
        die_hint(
            format!(
                "--script spells the captions that are heard, and --captions {c} says otherwise"
            ),
            "leave one of them out",
        );
    }
    let mut clock = Clock::start();
    let former = record::Former::open(&a);
    let mut e = wanted(&a, former.as_ref().map(|f| f.edit.clone()));
    let src = Source::open(&a.input);
    if let Some(f) = &former {
        f.same(&src);
    }
    src.first_track_only();
    let used = |p: &&(f64, f64)| {
        p.0 < src.seconds && (e.only.is_empty() || e.only.iter().any(|o| pace::meets(o, p)))
    };
    if let Some(p) = e.protect.iter().find(|p| !used(p)) {
        die_hint(
            format!("--protect {}-{}: nothing of it is used", p.0, p.1),
            format!(
                "it is counted in the seconds of {} ({:.1} s long), within what --only names",
                src.path, src.seconds
            ),
        );
    }
    upright(&mut e, &src);
    let output = text("output").unwrap_or_else(|| super::output_for(&a.input, &e));
    let part = text("part").map(|p| part_of(&p));
    if part.is_some() && !a.flag("sentences") {
        die_hint(
            "--part is a part of the list --sentences gives",
            "add --sentences",
        );
    }
    let mut raw = a.flag("raw_words").then(Vec::new);
    if raw.is_some()
        && (!a.flag("sentences") || !st().json || part.is_some() || text("captions").is_some())
    {
        die("--raw-words requires --sentences --json without --part or --captions");
    }
    // The ordinary speech cache only stores the transcript after filler removal.
    let cache = Cache::about(&src.path, raw.is_none() && !a.flag("no_cache"));

    // what is so
    let glossary = Glossary::read(text("glossary"));
    let hearing = Ask {
        file: text("captions").filter(|c| c != "off"),
        language: text("language"),
        model: text("model"),
        within: facts::hull(&e, &src),
    };
    let (mut h, seen) = match &former {
        Some(f) => (f.heard(), Some(f.seen.clone())),
        None => facts::both(&src, &hearing, &cache, raw.as_mut()),
    };
    let suggestions = glossary.as_ref().map(|list| list.check(&h));
    clock.lap("listen and look");
    let picked = named(&mut e, &a, &h);
    let script = text("script").map(|f| script::read(&f, &mut h, &mut e, picked));
    corrected(&mut e, &a, &h, script.as_ref());

    // what will be done
    let kept = plan::kept(&src, &h, &e);
    if a.flag("sentences") {
        ask(
            &h,
            &kept,
            e.most(),
            Report {
                suggestions: suggestions.as_deref(),
                script: script.as_ref(),
                raw,
            },
            true,
            part,
        );
    }
    let long: f64 = kept.iter().map(|k| k.1 - k.0).sum();
    if long > e.most() + 0.05 && former.is_some() {
        die_hint(
            format!(
                "the clip of this record is {long:.1} s and may be {} s",
                few(e.most())
            ),
            "take something out with --cut FROM-TO (seconds of the source), or allow more with --max-seconds",
        );
    }
    if long > e.most() + 0.05 {
        if h.sentences.len() > 1 {
            ask(
                &h,
                &kept,
                e.most(),
                Report {
                    suggestions: suggestions.as_deref(),
                    script: script.as_ref(),
                    raw: None,
                },
                false,
                None,
            );
        }
        die_hint(
            format!(
                "this is {long:.1} s without its pauses and may be {:.0} s, and there are no sentences to choose from",
                e.most()
            ),
            "cut it first with ffmpeg-skill cut, or raise --max-seconds",
        );
    }
    let seen = seen.unwrap_or_else(|| facts::seen(&src, &kept, &cache));
    if let Some(side) = text("who") {
        // whoever is furthest to that side, in every shot
        let x = if side == "left" { 0.0 } else { 1.0 };
        e.follow = std::iter::once(0.0)
            .chain(seen.cuts.iter().copied())
            .map(|t| (t, x))
            .collect();
    }
    let mut letters = Letters::new(&h.language, &[]);
    let plan = plan::plan(&src, &h, &seen, &e, &mut letters).unwrap_or_else(|x| die(x));
    clock.lap("plan");

    // doing it
    let how = How {
        crf: a.int("crf").unwrap_or(18).to_string(),
        preset: text("preset").unwrap_or_else(|| "veryfast".into()),
    };
    // the words that are left, where they are in the clip
    let left = h.words.iter().filter_map(|w| {
        let start = pace::moved((w.start + w.end) / 2.0, &plan.kept)
            .map(|_| pace::moved_near(w.start, &plan.kept))?;
        let end = pace::moved_near(w.end, &plan.kept);
        Some(Word {
            start,
            end,
            ..w.clone()
        })
    });
    let left: Vec<Word> = left.collect();
    if !st().dry_run {
        // asked before the work, not after it
        let stem = ffskill::captions::splitext_root(&output);
        let beside = [("png", !a.flag("no_picture")), ("html", a.flag("page"))];
        let beside = beside.iter().filter(|b| b.1);
        let all: Vec<String> = beside.map(|b| format!("{stem}.{}", b.0)).collect();
        ffskill::runner::refuse_existing_outputs(&all);
    }
    // all of the source is read for it: beside the encode nobody waits for that
    let wants_record = (a.flag("record") || former.is_some()) && !st().dry_run;
    let about = wants_record.then(|| {
        let path = src.path.clone();
        std::thread::spawn(move || record::source(&path))
    });
    let made = render::render(
        &src,
        &plan,
        &left,
        plan::room(&e.safe()),
        e.lufs,
        &how,
        !a.flag("no_cache"),
        &mut letters,
        &output,
    );
    clock.lap("sound, letters, encode");
    if let Some((w, _)) = &made.captions
        && !w.missing.is_empty()
    {
        note(format!(
            "no font on this machine has {}: those letters are missing in the captions",
            w.missing
        ));
    }

    // whether it is right
    let conditions = if st().dry_run {
        vec![]
    } else {
        let got = probe(&output, Role::Output);
        let mut all = checks::conditions(&got, &plan, &made, &e, src.sound);
        let under = || ffskill::dark::black_in(&src.path, &src.meta, &plan.kept);
        let nothing = ffskill::dark::all_black(&output, &got);
        if nothing || under() {
            all.push(checks::Condition {
                name: "picture",
                want: json!("something to see"),
                got: json!(if nothing {
                    "black all the way"
                } else {
                    "black all the way under the words"
                }),
                ok: false,
            });
        }
        all
    };
    let did = did(&src, &h, &e, &plan, &made, script.as_ref());
    let not_done = not_done(&src, &h, &e, &plan, &made);
    let beside = |ext: &str| format!("{}.{ext}", ffskill::captions::splitext_root(&output));
    let mut sheet = None;
    if !st().dry_run && !a.flag("no_picture") {
        let name = beside("png");
        ffskill::runner::refuse_existing_outputs(std::slice::from_ref(&name));
        let (from, to) = plan.pieces[0];
        let moves = &plan.window.path.moves;
        let shown = picture::Shown {
            source: &src.path,
            meta: &src.meta,
            size: src.shown,
            seconds: src.seconds,
            result: &output,
            result_size: e.size(),
            result_seconds: plan.seconds(),
            // where something is written, so the letters are seen as well
            moments: [0.18, 0.68].map(|part| {
                let t = part * plan.seconds();
                let far = |p: &&editing::pages::Page| ((p.start + p.end) / 2.0 - t).abs();
                let near = plan.pages.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
                near.map_or(t, |p| p.start + 0.7 * (p.end - p.start))
            }),
            kept: &plan.kept,
            moment: src.time((from + to) / 2),
            window: (plan.window.part < 0.9999 || plan.window.view != WHOLE).then(|| {
                let (edge, part) = (camera::at(moves, (to - from) / 2), plan.window.part);
                let (top, high) = (plan.window.view.0, plan.window.view.1 - plan.window.view.0);
                if plan.window.across {
                    [edge, top, part, high]
                } else {
                    [0.0, top + edge * high, 1.0, part * high]
                }
            }),
            language: &h.language,
            lines: did.clone(),
        };
        sheet = picture::draw(&shown, &name).map(|()| name);
    }
    let mut html = None;
    let mut page_media = None;
    if !st().dry_run && a.flag("page") {
        let name = beside("html");
        ffskill::runner::refuse_existing_outputs(std::slice::from_ref(&name));
        page_media = Some(page::write(
            &page::Facts {
                ask: &hearing,
                suggestions: suggestions.as_deref(),
                src: &src,
                h: &h,
                seen: &seen,
                e: &e,
                plan: &plan,
            },
            &output,
            &conditions,
            &name,
        ));
        html = Some(name);
    }
    let whole = former.as_ref().map_or(e.clone(), |f| f.whole(&e));
    if !st().dry_run {
        let full = std::fs::canonicalize(&src.path)
            .map_or(src.path.clone(), |p| p.to_string_lossy().into());
        Cache::about(&output, !a.flag("no_cache")).put(
            "made",
            &Value::Null,
            &json!({"source": full, "edit": whole.to_json()}),
        );
    }
    let record = about.map(|about| {
        let passed = |c: &Condition| c.result() == "pass";
        record::write(record::Work {
            src: &src,
            source: about
                .join()
                .unwrap_or_else(|why| std::panic::resume_unwind(why)),
            former: former.as_ref(),
            twice: script.as_ref().map_or(&[], |r| &r.out[..]),
            h: &h,
            seen: &seen,
            e: &e,
            whole: &whole,
            plan: &plan,
            output: &output,
            did: &did,
            not_done: not_done
                .iter()
                .map(|n| (n.0.as_str(), n.1.as_str()))
                .collect(),
            passed: !conditions.is_empty() && conditions.iter().all(passed),
            conditions: &conditions,
        })
    });
    clock.lap("check and picture");
    let told = Told {
        input: &a.input,
        record,
        output: &output,
        plan: &plan,
        did,
        not_done,
        conditions,
        sheet,
        page: html,
        page_media,
    };
    if a.flag("details") {
        told.all(&src, &h, &e, suggestions.as_deref());
    } else {
        told.short();
    }
}

fn did(
    src: &Source,
    h: &Heard,
    e: &Edit,
    plan: &plan::Plan,
    made: &render::Made,
    script: Option<&script::Read>,
) -> Vec<String> {
    let mut did = vec![];
    let times = |all: &[(f64, f64)]| {
        let one = |t: &(f64, f64)| format!("{:.1}-{:.1}", t.0, t.1);
        all.iter().map(one).collect::<Vec<_>>().join(", ")
    };
    if let Some(r) = script.filter(|r| !r.out.is_empty()) {
        did.push(format!(
            "said twice, so only the last take stays; taken out: {} s (--sentences lists them, --keep NUMBERS chooses)",
            times(&r.out)
        ));
    }
    if let Some(r) = script.filter(|r| !r.both.is_empty()) {
        did.push(format!(
            "said twice and both kept: {} s is said again later",
            times(&r.both)
        ));
    }
    if !e.protect.is_empty() {
        did.push(format!(
            "left whole, silent or not: {} s",
            times(&e.protect)
        ));
    }
    if let Some(k) = &e.keep {
        did.push(format!(
            "kept {} of {} sentences",
            k.len(),
            h.sentences.len()
        ));
    }
    let taken = src.seconds - plan.seconds();
    if taken > 0.25 {
        let near = |u: &&(f64, f64)| {
            let by = |k: &(f64, f64)| (u.0 - k.1).abs() < 1.5 || (k.0 - u.1).abs() < 1.5;
            let held = e.protect.iter().any(|p| pace::meets(p, u));
            !e.ums && !held && plan.kept.iter().any(by)
        };
        let which = match h.ums.iter().filter(near).count() {
            0 => String::new(),
            1 => ": an um and the pauses".into(),
            n => format!(": {n} ums and the pauses"),
        };
        let which = which.replace(
            " and the pauses",
            if e.pauses { "" } else { " and the pauses" },
        );
        did.push(format!(
            "took out {taken:.1} of {:.1} s{which}",
            src.seconds
        ));
    }
    let path = &plan.window.path;
    if path.with_face > 0 && plan.window.part < 0.9999 {
        did.push(format!(
            "face in the frame in {} of {} looks",
            path.in_frame, path.with_face
        ));
    }
    if plan.old == OldText::LeftOut {
        did.push(super::left_out(plan.window.view));
    }
    if !plan.pages.is_empty() {
        // what is doubtful is told on the clock of the clip, where somebody can listen to it
        let said = |w: &Word| {
            let to = pace::went(w.start, w.end, &plan.kept).into_iter().next();
            to.map(|(start, end)| Word {
                start,
                end,
                ..w.clone()
            })
        };
        let odd: Vec<Word> = h.words.iter().filter_map(said).collect();
        did.push(format!(
            "{} captions from {}{}",
            plan.pages.len(),
            h.from,
            // a name the script spells is no guess
            match script {
                Some(_) => String::new(),
                None => editing::captions::doubtful(&odd),
            }
        ));
    }
    if plan.title.is_some() {
        did.push("title over the first seconds".into());
    }
    if let Some(l) = made.level {
        did.push(format!("loudness {:.1} LUFS", l.lufs));
    }
    did
}

/// What was asked for, or belongs to the job, and could not be done: (what, why, what to run).
fn not_done(
    src: &Source,
    h: &Heard,
    e: &Edit,
    plan: &plan::Plan,
    made: &render::Made,
) -> Vec<(String, String, Option<String>)> {
    let mut out = vec![];
    let mut say = |what: &str, why: &str, run: Option<&str>| {
        out.push((what.into(), why.into(), run.map(String::from)))
    };
    if src.sound && !h.known && e.captions {
        say(
            "captions",
            "no speech model is here yet, so the words are not known",
            Some("ffmpeg-skill setup speech"),
        );
    }
    if plan.old == OldText::Instead {
        say(
            "new captions",
            "the picture has subtitles already, and a frame without them would lose too much of it",
            Some("--old-captions keep writes new ones as well"),
        );
    }
    if plan.old == OldText::Stays && plan.window.part < 0.9999 {
        say(
            "room for the subtitles in the picture",
            "the frame may cut them off at its sides",
            Some("without --captions off they are left out and written anew"),
        );
    }
    if src.sound && h.speech.is_empty() {
        say("cuts", "nobody speaks in this sound", None);
    }
    if src.sound && made.level.is_none() {
        say("loudness", "the sound is too quiet to measure", None);
    }
    // where somebody was chosen by hand, that is known
    if let Some(side) = plan.window.path.left_out().filter(|_| e.follow.is_empty()) {
        say(
            "second person",
            &format!("whoever is on the {side} is not in the frame"),
            Some(&format!(
                "--who {side}, or ffmpeg-skill edit with --bars for both"
            )),
        );
    }
    if plan.window.path.with_face == 0 && plan.window.part < 0.9999 {
        say(
            "following a face",
            "none was found, so the frame shows the middle",
            None,
        );
    }
    out
}

/// What the caller is told.
struct Told<'a> {
    input: &'a str,
    output: &'a str,
    plan: &'a plan::Plan,
    did: Vec<String>,
    not_done: Vec<(String, String, Option<String>)>,
    conditions: Vec<Condition>,
    sheet: Option<String>,
    record: Option<String>,
    page: Option<String>,
    page_media: Option<Value>,
}

impl Told<'_> {
    fn passed(&self) -> bool {
        !self.conditions.is_empty() && self.conditions.iter().all(|c| c.result() == "pass")
    }

    fn undone(&self) -> Value {
        let one = |(what, why, run): &(String, String, Option<String>)| {
            let mut m = Map::from_iter([
                ("what".to_string(), json!(what)),
                ("why".to_string(), json!(why)),
            ]);
            if let Some(r) = run {
                m.insert("run".into(), json!(r));
            }
            Value::Object(m)
        };
        self.not_done.iter().map(one).collect()
    }

    /// In as few words as tell it: what was made, whether every check passed, what was done, and only
    /// what needs a look. `--details` has the rest.
    fn short(&self) {
        let dry = st().dry_run;
        let odd: Vec<&Condition> = self
            .conditions
            .iter()
            .filter(|c| c.result() != "pass")
            .collect();
        let notes = st().notes.clone();
        let f = &self.plan.frame;
        if st().json {
            let mut doc = Map::new();
            doc.insert("status".into(), json!("completed"));
            doc.insert("output".into(), json!(self.output));
            doc.insert("seconds".into(), few(self.plan.seconds()));
            let (k, v) = if dry {
                ("dry_run", true)
            } else {
                ("passed", self.passed())
            };
            doc.insert(k.into(), json!(v));
            doc.insert("did".into(), json!(self.did));
            let odd: Vec<Value> = odd.iter().map(|c| c.to_json()).collect();
            for (k, v) in [
                ("not_done", self.undone()),
                ("not_passed", json!(odd)),
                ("notes", json!(notes)),
            ] {
                if v.as_array().is_some_and(|a| !a.is_empty()) {
                    doc.insert(k.into(), v);
                }
            }
            if let Some(media) = &self.page_media {
                doc.insert("page_media".into(), media.clone());
            }
            for (k, v) in [
                ("picture", &self.sheet),
                ("page", &self.page),
                ("record", &self.record),
            ] {
                if let Some(v) = v {
                    doc.insert(k.into(), json!(v));
                }
            }
            if let Some(call) = self.another_word() {
                doc.insert("to_fix_a_word".into(), json!(call));
            }
            return crate::again::told(&Value::Object(doc).to_string(), "", &self.files());
        }
        let checks = match (dry, odd.len()) {
            (true, _) => "nothing written (dry run)".into(),
            (_, n) => super::verdict(self.conditions.len(), n),
        };
        let mut said = vec![format!(
            "{}x{}, {:.1} s, {checks}",
            f.width,
            f.height,
            self.plan.seconds()
        )];
        said.extend(self.did.iter().cloned());
        for c in odd {
            said.push(format!("! {}: {} (wanted {})", c.name, c.got, c.want));
        }
        for (what, why, run) in &self.not_done {
            let run = run.as_ref().map_or(String::new(), |r| format!(" -> {r}"));
            said.push(format!("! no {what}: {why}{run}"));
        }
        if let Some(p) = &self.sheet {
            said.push(format!("before and after: {p}"));
        }
        if let Some(p) = &self.record {
            said.push(format!("how it was made: {p}"));
        }
        if let Some(call) = self.another_word() {
            said.push(format!("a word of the captions is wrong: {call}"));
        }
        if let Some(p) = &self.page {
            let how = if self
                .page_media
                .as_ref()
                .is_some_and(|v| v["embedded"] == true)
            {
                "full source preview embedded"
            } else {
                "original file required"
            };
            said.push(format!("review page: {p} ({how}, finished clip separate)"));
        }
        crate::again::told(self.output, &said.join("\n"), &self.files());
    }

    /// The call that writes one word of the captions differently and leaves the rest: nobody has to look for it.
    fn another_word(&self) -> Option<String> {
        if st().dry_run || self.plan.pages.is_empty() {
            return None;
        }
        let call = match &self.record {
            Some(r) => format!(
                "ffmpeg-skill make short {} --from-record {}",
                ffskill::py::shell_quote(self.input),
                ffskill::py::shell_quote(r)
            ),
            None => same_call(&["-o", "--output"]),
        };
        let (stem, ext) = self.output.rsplit_once('.')?;
        let to = ffskill::py::shell_quote(&format!("{stem}-fixed.{ext}"));
        Some(format!("{call} --fix \"HEARD=RIGHT\" -o {to}"))
    }

    /// The files the call writes.
    fn files(&self) -> Vec<String> {
        let more = [&self.sheet, &self.page, &self.record]
            .into_iter()
            .flatten();
        let more = more.map(|p| p.to_string());
        std::iter::once(self.output.to_string())
            .chain(more)
            .collect()
    }

    fn all(&self, src: &Source, h: &Heard, e: &Edit, suggestions: Option<&[Value]>) {
        let pair = |k: &(f64, f64)| json!([few(k.0), few(k.1)]);
        let mut extra = vec![
            ("job".to_string(), json!("short")),
            ("passed".into(), json!(self.passed())),
            ("did".into(), json!(self.did)),
            ("not_done".into(), self.undone()),
            (
                "conditions".into(),
                self.conditions.iter().map(Condition::to_json).collect(),
            ),
            ("picture".into(), json!(self.sheet)),
            ("page".into(), json!(self.page)),
            ("edit".into(), e.to_json()),
            ("source_seconds".into(), few(src.seconds)),
            ("cut_times".into(), editing::page::cut_times(self.plan)),
            (
                "pause_gaps".into(),
                self.plan.pause_gaps.iter().map(pair).collect(),
            ),
            ("kept".into(), self.plan.kept.iter().map(pair).collect()),
        ];
        if let Some(r) = &self.record {
            extra.push(("record".into(), json!(r)));
        }
        if let Some(items) = suggestions {
            extra.push(("suggestions".into(), json!(items)));
        }
        if let Some(media) = &self.page_media {
            extra.push(("page_media".into(), media.clone()));
        }
        if h.known {
            extra.push(("language".into(), json!(h.language)));
            extra.push(("sentences".into(), json!(h.sentences.len())));
        }
        let page = |p: &editing::pages::Page| json!([few(p.start), few(p.end), p.text()]);
        extra.push((
            "captions".into(),
            self.plan.pages.iter().map(page).collect(),
        ));
        st().json = true;
        emit(self.output, extra);
    }
}

/// How long each step took, on stderr, when `FFMPEG_SKILL_TIMES` is set: for whoever makes it faster.
struct Clock(Option<std::time::Instant>);

impl Clock {
    fn start() -> Clock {
        Clock(std::env::var_os("FFMPEG_SKILL_TIMES").map(|_| std::time::Instant::now()))
    }
    fn lap(&mut self, step: &str) {
        if let Some(t) = &mut self.0 {
            eprintln!("  {:6.2} s  {step}", t.elapsed().as_secs_f64());
            *t = std::time::Instant::now();
        }
    }
}
