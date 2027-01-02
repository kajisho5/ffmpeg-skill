//! The command line as ffmpeg-skill's tools read it: argparse (abbreviated long options, `=`
//! values, negative numbers as values, usage errors with exit 2) plus the flags add_common()
//! gives every tool and the checks apply_common() makes before anything runs (shared options
//! spelled in full, --timeout's range, every number inside the range its help states, --quality's
//! range, --codec prores's container).

use crate::decision::{Rate, X264_PRESETS, fps_value};
use crate::py::{g, repr};
use crate::shared::{Held, Shared};
use crate::state::{DieOpts, die, die_with, env_timeout, parse_py_float, parse_py_int, st, warn};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex;

/// The tool this process runs, and the words after its name on the command line.
static CALL: Shared<(String, Vec<String>)> = Shared::new((String::new(), Vec::new()));

#[track_caller]
fn call() -> Held<'static, (String, Vec<String>)> {
    CALL.hold()
}

/// Set once, before the tool starts.
pub fn set_call(tool: &str, words: Vec<String>) {
    *call() = (tool.to_string(), words);
}

/// This tool's own name.
pub fn tool() -> String {
    call().0.clone()
}

/// The words after the tool's name on the command line.
pub fn argv() -> Vec<String> {
    call().1.clone()
}

/// The words read in another form than they were typed in (caption's negative --offset).
pub fn set_argv(words: Vec<String>) {
    call().1 = words;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    Flag,
    Str,
    Int,
    Float,
    /// a number of seconds, in any form a time is written in
    Seconds,
    Fps,
    /// action="append": a string kept each time the option is given
    Append,
    /// action="extend", nargs="+": every string up to the next option, each time it is given
    Several,
    /// nargs="?" with const: the value when one follows, else the const
    Optional(&'static str),
}

#[derive(Clone, Debug)]
pub enum Val {
    None,
    Bool(bool),
    Str(String),
    Int(i128),
    Float(f64),
    Rate(Rate),
    List(Vec<String>),
}

impl Val {
    pub fn json(&self) -> serde_json::Value {
        match self {
            Val::None => serde_json::Value::Null,
            Val::Bool(b) => (*b).into(),
            Val::Str(s) => s.as_str().into(),
            Val::Int(i) => i64::try_from(*i).unwrap_or(i64::MAX).into(),
            Val::Float(f) => (*f).into(),
            Val::Rate(r) => r.value.into(),
            Val::List(l) => l.clone().into(),
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Val::Int(i) => Some(*i as f64),
            Val::Float(f) => Some(*f),
            Val::Rate(r) => Some(r.value),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Opt {
    pub names: Vec<&'static str>,
    pub dest: &'static str,
    pub ty: Ty,
    pub choices: Option<Vec<&'static str>>,
    pub help: &'static str,
    pub default: Val,
}

pub fn opt(
    names: &[&'static str],
    dest: &'static str,
    ty: Ty,
    help: &'static str,
    default: Val,
) -> Opt {
    Opt {
        names: names.to_vec(),
        dest,
        ty,
        choices: None,
        help,
        default,
    }
}

pub fn choice(
    names: &[&'static str],
    dest: &'static str,
    choices: &[&'static str],
    default: &str,
) -> Opt {
    Opt {
        names: names.to_vec(),
        dest,
        ty: Ty::Str,
        choices: Some(choices.to_vec()),
        help: "",
        default: Val::Str(default.into()),
    }
}

const SHARED: [&str; 9] = [
    "--dry-run",
    "--json",
    "--json-brief",
    "--progress",
    "--fast",
    "--timeout",
    "--overwrite",
    "--plan",
    "--output",
];

pub const CODECS: [&str; 4] = ["h264", "hevc", "av1", "prores"];

pub const QUALITY_HELP: &str = "encoder quality on the CRF scale (default %(default)s; lower = better; 18 visually lossless for x264/x265, up to 63 for av1); ignored by prores";

/// The options add_common() adds, after the tool's own.
pub fn common(crf_default: i128) -> Vec<Opt> {
    vec![
        opt(&["--dry-run"], "dry_run", Ty::Flag, "", Val::Bool(false)),
        opt(&["--json"], "json", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--json-brief"],
            "json_brief",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--progress"], "progress", Ty::Flag, "", Val::Bool(false)),
        opt(&["--fast"], "fast", Ty::Flag, "", Val::Bool(false)),
        opt(&["--timeout"], "timeout", Ty::Seconds, "", Val::None),
        opt(
            &["--overwrite"],
            "overwrite",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(&["--plan"], "plan", Ty::Str, "", Val::None),
        Opt {
            choices: Some(CODECS.to_vec()),
            ..opt(&["--codec"], "codec", Ty::Str, "", Val::None)
        },
        opt(
            &["--quality"],
            "quality",
            Ty::Int,
            QUALITY_HELP,
            Val::Int(crf_default),
        ),
        opt(&["--hw"], "hw", Ty::Flag, "", Val::Bool(false)),
        opt(&["--no-hw"], "no_hw", Ty::Flag, "", Val::Bool(false)),
    ]
}

/// Those of the shared options a command does something with, so it has no others.
pub fn common_of(dests: &[&str], crf_default: i128) -> Vec<Opt> {
    let mut all = common(crf_default);
    all.retain(|o| dests.contains(&o.dest));
    all
}

/// The options add_common() gives a tool that does not encode (no --codec, --quality, --hw).
pub fn common_plain() -> Vec<Opt> {
    common(0)
        .into_iter()
        .filter(|o| !["codec", "quality", "hw", "no_hw"].contains(&o.dest))
        .collect()
}

pub struct Parsed {
    pub input: String,
    /// every positional of a parser whose positional takes one or more (nargs="+")
    pub inputs: Vec<String>,
    pub vals: HashMap<&'static str, Val>,
    /// the dests given on the command line
    pub given: Vec<&'static str>,
    /// every value, in order, of what takes one and was given several
    pub again: HashMap<&'static str, Vec<String>>,
}

impl Parsed {
    pub fn get(&self, dest: &str) -> &Val {
        self.vals.get(dest).unwrap_or(&Val::None)
    }
    pub fn flag(&self, dest: &str) -> bool {
        matches!(self.get(dest), Val::Bool(true))
    }
    pub fn str(&self, dest: &str) -> Option<String> {
        match self.get(dest) {
            Val::Str(s) => Some(s.clone()),
            _ => None,
        }
    }
    pub fn int(&self, dest: &str) -> Option<i128> {
        match self.get(dest) {
            Val::Int(i) => Some(*i),
            _ => None,
        }
    }
    pub fn float(&self, dest: &str) -> Option<f64> {
        match self.get(dest) {
            Val::Float(f) => Some(*f),
            _ => None,
        }
    }
    /// An append option's values in the order given (empty when it was not given).
    pub fn list(&self, dest: &str) -> Vec<String> {
        match self.get(dest) {
            Val::List(l) => l.clone(),
            _ => vec![],
        }
    }
    pub fn rate(&self, dest: &str) -> Option<Rate> {
        match self.get(dest) {
            Val::Rate(r) => Some(r.clone()),
            _ => None,
        }
    }
}

/// A value below zero, whatever its unit: `-3`, `-.5`, `-3dB`, `-10%`, `-500ms`. No option begins
/// with a digit.
fn negative_number(s: &str) -> bool {
    let Some(r) = s.strip_prefix('-') else {
        return false;
    };
    let digits = r.strip_prefix('.').unwrap_or(r);
    digits.starts_with(|c: char| c.is_ascii_digit())
}

fn looks_optional(s: &str) -> bool {
    s.starts_with('-') && s != "-" && !negative_number(s)
}

/// The parser of this run, for reading a corrected command line again (teach's `try:`).
#[derive(Clone)]
struct Parser {
    opts: Vec<Opt>,
    positional: u8,
    pos_name: String,
    required: Vec<String>,
}

static PARSER: Mutex<Option<Parser>> = Mutex::new(None);

thread_local! {
    /// Set while a corrected line is only tried: a refusal unwinds instead of ending the run.
    static TRYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this run's parser takes these words.
fn parses(tool: &str, words: &[String]) -> bool {
    let Some(p) = PARSER.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return false;
    };
    let typed = argv();
    set_argv(words.to_vec());
    TRYING.set(true);
    let took = std::panic::catch_unwind(|| {
        let required: Vec<&str> = p.required.iter().map(String::as_str).collect();
        parse_inner(tool, &p.opts, p.positional, &p.pos_name, &required);
    })
    .is_ok();
    TRYING.set(false);
    set_argv(typed);
    took
}

/// What a call of a tool without positionals would be read as, None where it would be refused.
pub fn read_as(tool: &str, opts: &[Opt], required: &[&str], words: &[String]) -> Option<Parsed> {
    let typed = argv();
    set_argv(words.to_vec());
    TRYING.set(true);
    let read = std::panic::catch_unwind(|| parse_inner(tool, opts, 0, "input", required));
    TRYING.set(false);
    set_argv(typed);
    read.ok()
}

/// The options typed on this command line, each by its whole name.
pub fn given_flags() -> std::collections::BTreeSet<String> {
    let parser = PARSER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let own = parser
        .iter()
        .flat_map(|p| p.opts.iter().flat_map(|o| &o.names));
    let names: Vec<&str> = own.copied().chain(["-h", "--help"]).collect();
    let mut given = std::collections::BTreeSet::new();
    for word in argv().iter().take_while(|w| *w != "--") {
        let flag = word.split('=').next().unwrap_or("");
        let long = flag.starts_with("--") && flag.len() > 2;
        let meant = |n: &&&str| **n == flag || (long && n.starts_with(flag));
        let hits: Vec<&&str> = names.iter().filter(meant).collect();
        if names.contains(&flag) {
            given.insert(flag.to_string());
        } else if let [one] = hits[..] {
            given.insert(one.to_string());
        }
    }
    given
}

fn stop_trying() {
    if TRYING.get() {
        // unwinds without the panic hook's message
        std::panic::resume_unwind(Box::new(()));
    }
}

/// A command line that cannot be read, exit 2: what is wrong with it, what may have been meant, and the
/// call put right where that can be known.
pub fn usage_error(tool: &str, msg: &str) -> ! {
    stop_trying();
    let parser = PARSER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let own: Vec<&str> = parser
        .iter()
        .flat_map(|p| p.opts.iter().flat_map(|o| o.names.clone()))
        .collect();
    let taught = crate::teach::teach(tool, &own, &argv(), msg, &|words| parses(tool, words));
    let mut said = plainly(tool, msg);
    for (flag, near) in &taught.meant {
        said += &match taught.meant.len() {
            1 => format!("; did you mean {near}?"),
            _ => format!("; {flag}: did you mean {near}?"),
        };
    }
    let mut tips = taught.tips;
    let call = parser.as_ref().map(|p| {
        let required: Vec<&str> = p.required.iter().map(String::as_str).collect();
        let help = crate::usage::help(tool, &p.opts, &files(p.positional, &p.pos_name), &required);
        help.lines().next().unwrap_or("").to_string()
    });
    if msg.starts_with(MISSING) {
        tips.extend(call);
    } else if tips.is_empty() {
        tips.push(format!("ffmpeg-skill {tool} --help lists what it takes"));
    }
    refused(&said, &tips, None)
}

/// For a command whose words are few and read by itself: the first that is none of them is refused.
pub fn only(tool: &str, known: &[&str]) {
    if let Some(w) = argv().iter().find(|w| !known.contains(&w.as_str())) {
        let takes = format!("it takes {}", known.join(", "));
        refused(&plainly(tool, &format!("{UNKNOWN}{w}")), &[takes], None);
    }
}

const UNKNOWN: &str = "unrecognized arguments: ";
const MISSING: &str = "the following arguments are required: ";

/// argparse's sentence in plain words. The others say it plainly already.
fn plainly(tool: &str, msg: &str) -> String {
    let list = |all: &[&str]| match all {
        [most @ .., last] if !most.is_empty() => format!("{} and {last}", most.join(", ")),
        _ => all.concat(),
    };
    if let Some(missing) = msg.strip_prefix(MISSING) {
        let named: Vec<&str> = missing
            .split(", ")
            .map(|n| match n {
                "input" => "a file",
                "inputs" | "paths" => "one file or more",
                "reference" => "a reference file",
                "second" => "a second file",
                "folder" => "a folder",
                n => n,
            })
            .collect();
        return format!("{tool} needs {}", list(&named));
    }
    if let Some(unknown) = msg.strip_prefix(UNKNOWN) {
        let words: Vec<&str> = unknown.split(' ').collect();
        let own = |i: usize| i > 0 && words[i - 1].starts_with('-');
        let (options, files): (Vec<_>, Vec<_>) = (0..words.len())
            .filter(|&i| words[i].starts_with('-') || !own(i)) // not the value of an option nobody knows
            .map(|i| words[i])
            .partition(|w| w.starts_with('-'));
        let mut said = vec![];
        if !options.is_empty() {
            said.push(format!("has no {}", options.join(", ")));
        }
        if !files.is_empty() {
            said.push(format!("does not take {}", files.join(" ")));
        }
        return format!("{tool} {}", said.join(" and "));
    }
    msg.replacen("argument ", "", 1)
}

/// The end of a command line that is refused: the document, the lines on stderr, exit 2.
pub fn refused(msg: &str, tips: &[String], reason: Option<&str>) -> ! {
    crate::runner::release_locks();
    let hint = Some(tips.join("\n")).filter(|h| !h.is_empty());
    crate::state::usage_document(msg, hint.clone(), reason);
    eprintln!("error: {msg}");
    if let Some(hint) = hint {
        eprintln!("hint: {hint}");
    }
    crate::record::end(Some("usage"), None);
    std::process::exit(2)
}

/// What a command is called with besides options, as its help writes it.
fn files(positional: u8, name: &str) -> String {
    match positional {
        0 => String::new(),
        2 => "INPUT...".into(),
        3 => "REFERENCE SECOND [MORE...]".into(),
        4 => format!("[{}]", name.to_uppercase()),
        5 => "[INPUT...]".into(),
        _ => name.to_uppercase(),
    }
}

/// An option 4.x took whose value does not say what is meant (old.rs): the refusal says why and, where
/// `words` say the same, writes the whole call with them in the option's place.
pub fn replaced(tool: &str, opts: &[Opt], flag: &str, why: &str, words: Option<&[String]>) -> ! {
    stop_trying();
    let own: Vec<&str> = opts.iter().flat_map(|o| o.names.clone()).collect();
    let meant = |name: &str| {
        name == flag
            || (name.len() > 2
                && name.starts_with("--")
                && flag.starts_with(name)
                && !own.contains(&name))
    };
    let mut line = vec!["ffmpeg-skill".to_string(), tool.to_string()];
    let mut typed = argv().into_iter();
    let mut put = false;
    while let Some(a) = typed.next() {
        let (name, alone) = match a.split_once('=') {
            Some((n, _)) => (n.to_string(), true),
            None => (a.clone(), false),
        };
        if !meant(&name) {
            line.push(a);
            continue;
        }
        if !alone {
            typed.next();
        }
        if !put {
            line.extend(words.unwrap_or_default().iter().cloned());
            put = true;
        }
    }
    let right = words.map(|_| format!("try: {}", crate::py::cmdline(&line)));
    let right: Vec<String> = right.into_iter().collect();
    refused(&format!("{flag}: {why}"), &right, Some("option_replaced"))
}

/// argparse's exclusive group: no two of these options together, and one of them where one is needed.
pub fn one_of(tool: &str, opts: &[Opt], a: &Parsed, group: &[&str], needed: bool) {
    let name = |d: &str| {
        let named = opts.iter().find(|o| o.dest == d);
        named.map_or_else(String::new, display)
    };
    let mut given = a.given.iter().filter(|d| group.contains(d));
    let first = given.next();
    if let Some(first) = first
        && let Some(second) = given.find(|d| *d != first)
    {
        let (second, first) = (name(second), name(first));
        usage_error(
            tool,
            &format!("argument {second}: not allowed with argument {first}"),
        );
    }
    if needed && first.is_none() {
        let all: Vec<String> = group.iter().map(|d| name(d)).collect();
        usage_error(
            tool,
            &format!("one of the arguments {} is required", all.join(" ")),
        );
    }
}

fn display(o: &Opt) -> String {
    o.names.join("/")
}

/// How a time can be written, wherever an option takes one.
pub const TIMES: &str = "90, 1:30, 0:01:30.5, 1m30s and 500ms";

/// A time that is no plain number, in seconds, its sign before it.
fn seconds(raw: &str) -> Option<f64> {
    let t = raw.trim();
    let (sign, rest) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    let read = crate::clock::read_time(rest, None).ok();
    read.filter(|s| *s >= 0.0).map(|s| sign * s)
}

/// The number of `-3dB`, `1080px`, `80%`, where the option is in that unit: by its name, or by what its
/// help says.
fn number<'a>(tool: &str, o: &Opt, raw: &'a str) -> Option<&'a str> {
    let raw = raw.trim();
    let end = raw.rfind(|c: char| c.is_ascii_digit())? + 1;
    let known = o.names.iter().find_map(|n| crate::helps::help(tool, n));
    let said = known.unwrap_or(o.help);
    let name = o.names.last()?;
    let size = ["--width", "--height", "--x", "--y"].contains(name);
    let fits = match raw[end..].trim_start().to_lowercase().as_str() {
        "db" | "dbfs" | "dbtp" => said.contains("dB"),
        "lufs" => said.contains("LUFS"),
        "px" => size || said.contains("px") || said.contains("pixel"),
        "%" => said.contains('%') || said.contains("percent"),
        "mb" | "mib" => name.ends_with("-mb"),
        "ms" => name.ends_with("-ms"),
        "hz" => said.contains("Hz"),
        "fps" => o.ty == Ty::Fps,
        "x" => said.contains("speed") || said.contains("times"),
        "\u{b0}" | "deg" => said.contains("degree"),
        _ => false,
    };
    fits.then(|| raw[..end].trim_end())
}

fn convert(tool: &str, o: &Opt, raw: &str, json_mode: bool) -> Val {
    let finite_fail = |text: String| -> ! {
        let msg = format!("argument {}: {text}", display(o));
        if json_mode {
            st().json = true;
            die(msg.replacen("argument ", "", 1));
        }
        usage_error(tool, &msg)
    };
    let v = match o.ty {
        Ty::Flag => unreachable!(),
        Ty::Str | Ty::Append | Ty::Several | Ty::Optional(_) => Val::Str(raw.to_string()),
        Ty::Int => match parse_py_int(raw).or_else(|| parse_py_int(number(tool, o, raw)?)) {
            Some(i) => Val::Int(i),
            None => usage_error(
                tool,
                &format!("argument {}: invalid int value: {}", display(o), repr(raw)),
            ),
        },
        Ty::Float => match parse_py_float(raw).or_else(|| parse_py_float(number(tool, o, raw)?)) {
            Some(f) if f.is_finite() => Val::Float(f),
            Some(_) => finite_fail(format!("{} is not a finite number", repr(raw))),
            None => usage_error(
                tool,
                &format!(
                    "argument {}: invalid float value: {}",
                    display(o),
                    repr(raw)
                ),
            ),
        },
        Ty::Seconds => match parse_py_float(raw).or_else(|| seconds(raw)) {
            Some(f) if f.is_finite() => Val::Float(f),
            Some(_) => finite_fail(format!("{} is not a finite number", repr(raw))),
            None => usage_error(
                tool,
                &format!(
                    "argument {}: {} is not a time; {TIMES} are",
                    display(o),
                    repr(raw)
                ),
            ),
        },
        Ty::Fps => match fps_value(number(tool, o, raw).unwrap_or(raw)) {
            Ok(r) => Val::Rate(r),
            Err(m) if m.ends_with("is not a finite number") => finite_fail(m),
            Err(m) => usage_error(tool, &format!("argument {}: {m}", display(o))),
        },
    };
    if let (Some(ch), Val::Str(s)) = (&o.choices, &v)
        && !ch.contains(&s.as_str())
    {
        let small = s.trim().to_lowercase();
        let same = ALSO.iter().find(|(name, _)| *name == small);
        let same = same.map_or(small.as_str(), |(_, choice)| choice);
        if ch.contains(&same) {
            return Val::Str(same.into());
        }
        let list: Vec<String> = ch.iter().map(|c| repr(c)).collect();
        usage_error(
            tool,
            &format!(
                "argument {}: invalid choice: {} (choose from {})",
                display(o),
                repr(s),
                list.join(", ")
            ),
        );
    }
    v
}

/// Names of the same thing that people and models write for a choice.
const ALSO: [(&str, &str); 8] = [
    ("h265", "hevc"),
    ("h.265", "hevc"),
    ("x265", "hevc"),
    ("libx265", "hevc"),
    ("h.264", "h264"),
    ("avc", "h264"),
    ("x264", "h264"),
    ("libx264", "h264"),
];

/// Parse argv as the tool's argparse would; `opts` is every option in the parser's order.
/// The option a word of the command line names: `--senten` is `--sentences`, as parse() reads it.
pub fn full_name(opts: &[Opt], word: &str) -> String {
    let all = || opts.iter().flat_map(|o| o.names.iter().copied());
    let mut begins =
        all().filter(|n| word.len() > 2 && word.starts_with("--") && n.starts_with(word));
    match (all().any(|n| n == word), begins.next(), begins.next()) {
        (false, Some(only), None) => only.to_string(),
        _ => word.to_string(),
    }
}

pub fn parse(tool: &str, opts: &[Opt]) -> Parsed {
    parse_opts(tool, opts, true, &[])
}

/// parse() for a parser with or without the positional `input`, and with options it requires
/// (their dests): argparse's "the following arguments are required" when one is not given.
pub fn parse_opts(tool: &str, opts: &[Opt], positional: bool, required: &[&str]) -> Parsed {
    parse_inner(
        tool,
        opts,
        if positional { 1 } else { 0 },
        "input",
        required,
    )
}

/// parse() for a parser whose one positional has another name.
pub fn parse_named(tool: &str, opts: &[Opt], name: &str, required: &[&str]) -> Parsed {
    parse_inner(tool, opts, 1, name, required)
}

/// parse() for a parser whose positional `input` may be left out (nargs="?"): "" when it was.
pub fn parse_optional_input(tool: &str, opts: &[Opt]) -> Parsed {
    parse_inner(tool, opts, 4, "input", &[])
}

/// parse_many() for a positional that takes zero or more (nargs="*"): none given is no error.
pub fn parse_star(tool: &str, opts: &[Opt], name: &str, required: &[&str]) -> Parsed {
    parse_inner(tool, opts, 5, name, required)
}

/// parse() for a parser whose one positional, `name`, takes one or more (nargs="+"): argparse
/// takes the first run of positionals for it, and a positional after an option is an
/// unrecognized argument.
pub fn parse_many(tool: &str, opts: &[Opt], name: &str, required: &[&str]) -> Parsed {
    parse_inner(tool, opts, 2, name, required)
}

/// `2/4`, the second of four, as every `--part` is written.
pub fn part_of(text: &str) -> (usize, usize) {
    let two = text.split_once('/').or_else(|| text.split_once(" of "));
    let two = two.and_then(|(k, n)| {
        let of = |t: &str| {
            t.trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=200).contains(n))
        };
        Some((of(k)?, of(n)?)).filter(|(k, n)| k <= n)
    });
    two.unwrap_or_else(|| {
        crate::state::die_hint(
            format!("--part {text} is no part"),
            "--part 2/4 is the second of four",
        )
    })
}

/// parse() for a parser with two positionals and a third that takes any number (sync.py's
/// `reference second [SOURCE3 ...]`), each run of positionals between options taken as argparse
/// takes it: a lone first one is `reference` and the next run starts at `second`; a run that
/// fills `second` also takes every later positional of that run, and a run after that is an
/// unrecognized argument. `inputs` holds them in order.
pub fn parse_two_and_more(tool: &str, opts: &[Opt], required: &[&str]) -> Parsed {
    parse_inner(tool, opts, 3, "reference, second", required)
}

/// They say themselves what a value given twice means.
const WORDED: [&str; 2] = ["edit", "make short"];

fn parse_inner(
    tool: &str,
    opts: &[Opt],
    positional: u8,
    pos_name: &str,
    required: &[&str],
) -> Parsed {
    *PARSER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Parser {
        opts: opts.to_vec(),
        positional,
        pos_name: pos_name.to_string(),
        required: required.iter().map(|r| r.to_string()).collect(),
    });
    if !TRYING.get() {
        crate::record::begin();
    }
    // every spelling of an option with more than one long one (typed_spellings() reads them)
    st().long_aliases = opts
        .iter()
        .filter(|o| o.names.iter().filter(|n| n.starts_with("--")).count() > 1)
        .map(|o| o.names.iter().map(|n| n.to_string()).collect::<Vec<_>>())
        .collect();
    let argv = argv();
    let json_mode = !TRYING.get() && argv.iter().any(|a| a == "--json" || a == "--json-brief");
    let mut vals: HashMap<&'static str, Val> =
        opts.iter().map(|o| (o.dest, o.default.clone())).collect();
    let mut given: Vec<&'static str> = vec![];
    let mut each: HashMap<&'static str, Vec<String>> = HashMap::new();
    let mut input: Option<String> = None;
    let mut inputs: Vec<String> = vec![];
    // nargs="+": the run of positionals argparse takes, closed by the first option after it
    let mut run_closed = false;
    let mut unknown: Vec<String> = vec![];
    let longs: Vec<(&str, &Opt)> = opts
        .iter()
        .flat_map(|o| {
            o.names
                .iter()
                .filter(|n| n.starts_with("--"))
                .map(move |n| (*n, o))
        })
        .collect();
    // runner.add_common(): a parser with a */+ positional parses intermixed, so a list of files
    // with an option between them is one list (`sync a b --json c`), but not after `--`
    let intermixed = matches!(positional, 2 | 3 | 5) && !argv.iter().any(|a| a == "--");
    let mut i = 0;
    let mut only_positional = false;
    // positional == 3: the runs of positionals, each closed by the option after it; 4: an
    // optional `input` (nargs="?"); 5: zero or more (nargs="*")
    let mut chunks: Vec<Vec<String>> = vec![];
    let mut chunk_open = false;
    while i < argv.len() {
        let a = argv[i].clone();
        if only_positional || !looks_optional(&a) || a == "--" {
            if a == "--" && !only_positional {
                // argparse: everything after `--` is a positional
                only_positional = true;
            } else if positional == 3 {
                if !chunk_open {
                    chunks.push(vec![]);
                    chunk_open = true;
                }
                chunks.last_mut().unwrap().push(a);
            } else if (positional == 2 || positional == 5) && !run_closed {
                inputs.push(a);
            } else if input.is_none() && (positional == 1 || positional == 4) {
                input = Some(a);
            } else {
                unknown.push(a);
            }
            i += 1;
            continue;
        }
        if !intermixed {
            chunk_open = false;
            if !inputs.is_empty() {
                run_closed = true;
            }
        }
        if a == "-h" || a == "--help" {
            stop_trying();
            let files = files(positional, pos_name);
            print!("{}", crate::usage::help(tool, opts, &files, required));
            crate::state::leave();
        }
        let (name, explicit) = match a.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (a.clone(), None),
        };
        let found: Option<&Opt> = if name.starts_with("--") {
            match longs.iter().find(|(n, _)| *n == name) {
                Some((_, o)) => Some(*o),
                None => {
                    let hits: Vec<&(&str, &Opt)> = longs
                        .iter()
                        .filter(|(n, _)| n.starts_with(name.as_str()))
                        .collect();
                    if hits.len() > 1 {
                        let names: Vec<&str> = hits.iter().map(|(n, _)| *n).collect();
                        usage_error(
                            tool,
                            &format!("ambiguous option: {name} could match {}", names.join(", ")),
                        );
                    }
                    hits.first().map(|(_, o)| *o)
                }
            }
        } else {
            opts.iter()
                .find(|o| o.names.contains(&name.as_str()))
                .or_else(|| {
                    // -oVALUE
                    opts.iter().find(|o| {
                        o.names
                            .iter()
                            .any(|n| !n.starts_with("--") && a.starts_with(n) && a.len() > n.len())
                    })
                })
        };
        let Some(o) = found else {
            unknown.push(a);
            i += 1;
            continue;
        };
        let explicit =
            if explicit.is_none() && !name.starts_with("--") && !o.names.contains(&name.as_str()) {
                let short = o
                    .names
                    .iter()
                    .find(|n| !n.starts_with("--") && a.starts_with(**n))
                    .unwrap();
                Some(a[short.len()..].to_string())
            } else {
                explicit
            };
        if o.ty == Ty::Flag {
            if let Some(e) = explicit {
                usage_error(
                    tool,
                    &format!(
                        "argument {}: ignored explicit argument {}",
                        display(o),
                        repr(&e)
                    ),
                );
            }
            if (o.dest == "hw" && given.contains(&"no_hw"))
                || (o.dest == "no_hw" && given.contains(&"hw"))
            {
                let other = if o.dest == "hw" { "--no-hw" } else { "--hw" };
                usage_error(
                    tool,
                    &format!("argument {}: not allowed with argument {other}", display(o)),
                );
            }
            vals.insert(o.dest, Val::Bool(true));
            given.push(o.dest);
            i += 1;
            continue;
        }
        let raw = match explicit {
            Some(e) => e,
            None if matches!(o.ty, Ty::Optional(_)) => match argv.get(i + 1) {
                Some(v) if !looks_optional(v) => {
                    i += 1;
                    v.clone()
                }
                _ => {
                    let Ty::Optional(c) = o.ty else {
                        unreachable!()
                    };
                    c.to_string()
                }
            },
            None => {
                i += 1;
                match argv.get(i) {
                    Some(v) if !looks_optional(v) => v.clone(),
                    _ => {
                        let least = match o.ty {
                            Ty::Several => "at least one",
                            _ => "one",
                        };
                        let what = display(o);
                        usage_error(tool, &format!("argument {what}: expected {least} argument"))
                    }
                }
            }
        };
        let alone = a.contains('=');
        let v = convert(tool, o, &raw, json_mode);
        if !matches!(o.ty, Ty::Several | Ty::Append) {
            let all = each.entry(o.dest).or_default();
            if !all.contains(&raw) {
                all.push(raw.clone());
            }
        }
        let v = match (o.ty, v, vals.remove(o.dest)) {
            (Ty::Several, Val::Str(s), had) => {
                let mut l = match had {
                    Some(Val::List(l)) => l,
                    _ => vec![],
                };
                l.push(s);
                while let Some(v) = argv.get(i + 1).filter(|v| !alone && !looks_optional(v)) {
                    l.push(v.clone());
                    i += 1;
                }
                Val::List(l)
            }
            (Ty::Append, Val::Str(s), Some(Val::List(mut l))) => {
                l.push(s);
                Val::List(l)
            }
            (Ty::Append, Val::Str(s), _) => Val::List(vec![s]),
            (_, v, _) => v,
        };
        vals.insert(o.dest, v);
        given.push(o.dest);
        i += 1;
    }
    let mut missing: Vec<String> = vec![];
    if positional == 3 {
        let mut filled = 0;
        for chunk in chunks {
            match filled {
                0 if chunk.len() >= 2 => {
                    inputs.extend(chunk);
                    filled = 2;
                }
                0 => {
                    inputs.extend(chunk);
                    filled = 1;
                }
                1 => {
                    inputs.extend(chunk);
                    filled = 2;
                }
                _ => unknown.extend(chunk),
            }
        }
        match filled {
            0 => missing.push(pos_name.into()),
            1 => missing.push("second".into()),
            _ => {}
        }
    }
    if (positional == 1 && input.is_none()) || (positional == 2 && inputs.is_empty()) {
        missing.push(pos_name.into());
    }
    for r in required {
        if !given.contains(r) {
            let o = opts.iter().find(|o| o.dest == *r).unwrap();
            missing.push(display(o));
        }
    }
    if !missing.is_empty() {
        usage_error(
            tool,
            &format!(
                "the following arguments are required: {}",
                missing.join(", ")
            ),
        );
    }
    if !unknown.is_empty() {
        usage_error(tool, &format!("{UNKNOWN}{}", unknown.join(" ")));
    }
    if positional == 2 || positional == 3 || positional == 5 {
        input = inputs.first().cloned();
    }
    let input = input.unwrap_or_default();
    each.retain(|_, all| all.len() > 1);
    if !TRYING.get() && !WORDED.contains(&tool) {
        for o in opts {
            if let Some(all) = each.get(o.dest) {
                crate::state::note(format!(
                    "{} was given {} times: only the last counts, {}",
                    display(o),
                    all.len(),
                    all.last().map_or("", |v| v)
                ));
            }
        }
    }
    Parsed {
        input,
        inputs,
        vals,
        given,
        again: each,
    }
}

/// The range a help text states: (the text of it, low, high), or "> 0".
fn help_span(text: &str) -> Option<(String, Option<(f64, f64)>)> {
    let b = text.as_bytes();
    let num_at = |mut j: usize| -> Option<usize> {
        // -?\d+(?:\.\d+)?  starting at j: returns the end
        if b.get(j) == Some(&b'-') {
            j += 1;
        }
        let s = j;
        while b.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if j == s {
            return None;
        }
        if b.get(j) == Some(&b'.') && b.get(j + 1).is_some_and(u8::is_ascii_digit) {
            j += 1;
            while b.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
        }
        Some(j)
    };
    for start in 0..b.len() {
        if let Some(e1) = num_at(start)
            && text[e1..].starts_with("..")
            && let Some(e2) = num_at(e1 + 2)
        {
            let lo: f64 = text[start..e1].parse().ok()?;
            let hi: f64 = text[e1 + 2..e2].parse().ok()?;
            return Some((text[start..e2].to_string(), Some((lo, hi))));
        }
        if text[start..].starts_with("> 0")
            && !b
                .get(start + 3)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        {
            return Some(("> 0".into(), None));
        }
    }
    None
}

/// The shared checks every tool makes after parsing (apply_common), in its order.
pub fn apply_common(tool: &str, opts: &[Opt], p: &mut Parsed) {
    let argv = argv();
    let names: Vec<&str> = opts.iter().flat_map(|o| o.names.iter().copied()).collect();
    for a in &argv {
        let flag = a.split('=').next().unwrap();
        let lower_start =
            a.len() > 2 && a.starts_with("--") && a.as_bytes()[2].is_ascii_lowercase();
        if lower_start
            && !names.contains(&flag)
            && let Some(hit) = SHARED.iter().find(|o| o.starts_with(flag))
        {
            usage_error(
                tool,
                &format!(
                    "{flag} is not an option of this tool, and {hit}, the shared option it is the start of, is spelled in full"
                ),
            );
        }
    }
    {
        let mut s = st();
        s.dry_run = p.flag("dry_run");
        s.json_brief = p.flag("json_brief");
        s.json = p.flag("json") || s.json_brief;
        s.progress = p.flag("progress");
        s.fast = p.flag("fast");
        s.overwrite = p.flag("overwrite");
    }
    crate::planfile::begin(p);
    if let Some(t) = p.float("timeout") {
        if !(0.0..=crate::state::MAX_TIMEOUT).contains(&t) {
            die_with(
                "input",
                format!(
                    "--timeout must be 0 (no limit) or a number of seconds up to 500000, got {}",
                    g(t)
                ),
                DieOpts {
                    hint: Some("--timeout 0 runs without a time limit".into()),
                    ..Default::default()
                },
            );
        }
        st().timeout = t;
    } else {
        let (limit, problem) = env_timeout();
        if let Some(problem) = problem {
            warn(
                &problem,
                "timeout_env_invalid",
                vec![
                    ("value", json!(std::env::var("FFMPEG_SKILL_TIMEOUT").ok())),
                    ("timeout", json!(limit)),
                ],
            );
        }
    }
    // every number inside the range its help states
    let typed: Vec<&str> = argv.iter().map(|x| x.split('=').next().unwrap()).collect();
    for o in opts {
        // the help ffmpeg-skill's parser has (src/helps.rs, generated), else the port's own
        let text = match o.names.iter().find_map(|n| crate::helps::help(tool, n)) {
            Some(h) => h.to_string(),
            None if o.ty == Ty::Fps => format!("{} (0.0005..1000000)", o.help),
            None => o.help.to_string(),
        };
        // an option typed with nothing in it (`--end ""`, an unset shell variable) is refused, not
        // read as not given, unless its help says what empty means
        let blank = match p.get(o.dest) {
            Val::Str(s) => s.trim().is_empty(),
            Val::List(l) => l.iter().any(|s| s.trim().is_empty()),
            _ => false,
        };
        let is_default =
            matches!((&o.default, p.get(o.dest)), (Val::Str(a), Val::Str(b)) if a == b);
        if blank && !is_default && !text.contains("empty") && p.given.contains(&o.dest) {
            let flag = o
                .names
                .iter()
                .find(|n| typed.contains(n))
                .unwrap_or(&o.names[0]);
            let hint = text.replace("%%", "%");
            die_with(
                "input",
                format!("{flag} is empty; give it a value, or leave the option out"),
                DieOpts {
                    hint: if hint.is_empty() { None } else { Some(hint) },
                    ..Default::default()
                },
            );
        }
        if !matches!(o.ty, Ty::Int | Ty::Float | Ty::Seconds | Ty::Fps)
            || o.dest == "timeout"
            || o.dest == "length_samples"
        {
            continue;
        }
        let v = p.get(o.dest);
        let Some(x) = v.num() else { continue };
        let same_as_default = match (&o.default, v) {
            (Val::Int(a), Val::Int(b)) => a == b,
            (Val::Float(a), Val::Float(b)) => a == b,
            _ => false,
        };
        if same_as_default {
            continue;
        }
        let span = help_span(&text);
        let outside = match &span {
            Some((_, None)) => !(x > 0.0 && x <= 1e6),
            Some((_, Some((lo, hi)))) => !(*lo <= x && x <= *hi),
            None => {
                // runner.taken_range(): up to a million either side when the help names a
                // negative, else from 0 (a NaN is outside both)
                let negative = text.contains("dB")
                    || text.contains("degree")
                    || text.contains("stops")
                    || text
                        .as_bytes()
                        .windows(2)
                        .any(|w| w[0] == b'-' && w[1].is_ascii_digit());
                let low = if negative { -1e6 } else { 0.0 };
                x.is_nan() || x < low || x > 1e6
            }
        };
        if outside {
            let flag = o
                .names
                .iter()
                .find(|n| typed.contains(n))
                .unwrap_or(&o.names[0]);
            let hint = text.replace("%%", "%");
            die_with(
                "input",
                format!(
                    "{flag} {} is outside what this option takes{}",
                    g(x),
                    span.map(|s| format!(", {}", s.0)).unwrap_or_default()
                ),
                DieOpts {
                    hint: if hint.is_empty() { None } else { Some(hint) },
                    ..Default::default()
                },
            );
        }
    }
    crate::gpu::begin(p, opts);
    if st().fast
        && let Some(pr) = p.str("preset")
        && X264_PRESETS.contains(&pr.as_str())
    {
        p.vals.insert("preset", Val::Str("veryfast".into()));
    }
    let codec = p.str("codec");
    st().codec = codec.clone();
    if let Some(q) = p.int("quality") {
        let top = if codec.as_deref() == Some("av1") {
            63
        } else {
            51
        };
        if !(0..=top).contains(&q) {
            die(format!(
                "--quality must be between 0 and {top} for {} (CRF scale; 18 is visually lossless), got {q}",
                codec.as_deref().unwrap_or("h264")
            ));
        }
        p.vals.insert("crf", Val::Int(q));
    }
    if codec.as_deref() == Some("prores") {
        match p.str("output") {
            None => crate::state::die_hint(
                "--codec prores needs an explicit -o NAME.mov (or .mkv): the default output name keeps the source's container, which cannot hold ProRes",
                "give -o NAME.mov",
            ),
            Some(out) => {
                let e = crate::runner::ext_of(&out).to_lowercase();
                if e != ".mov" && e != ".mkv" {
                    crate::state::die_hint(
                        format!(
                            "--codec prores needs a .mov (or .mkv) output; {} cannot hold ProRes",
                            crate::runner::basename(&out)
                        ),
                        "give -o NAME.mov",
                    );
                }
            }
        }
    }
    crate::signals::install();
}

/// runner.refuse_unread(): an option given away from its default that this call does not read.
pub fn refuse_unread(a: &Parsed, opts: &[Opt], reads: &[(&str, bool, &str)]) {
    for (dest, read, need) in reads {
        let o = opts.iter().find(|o| o.dest == *dest).unwrap();
        let differs = match (a.get(dest), &o.default) {
            (Val::None, Val::None) => false,
            (Val::Float(x), Val::Float(y)) => x != y,
            (Val::Int(x), Val::Int(y)) => x != y,
            (Val::Str(x), Val::Str(y)) => x != y,
            (Val::Bool(x), Val::Bool(y)) => x != y,
            (Val::Rate(x), Val::Rate(y)) => x.value != y.value,
            _ => true,
        };
        if !read && differs {
            let flag = o.names.iter().find(|n| n.starts_with("--")).unwrap_or(dest);
            let fix = match need.strip_prefix("with ") {
                Some(rest) => format!("add {rest}, or leave {flag} out"),
                None => format!("leave {flag} out"),
            };
            die_with(
                "input",
                format!("{flag} was given, and it is only read {need}: {fix}"),
                DieOpts {
                    hint: Some(fix.clone()),
                    ..Default::default()
                },
            );
        }
    }
}
