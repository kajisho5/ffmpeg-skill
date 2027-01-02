//! What one run of a tool remembers between its steps (ffmpeg-skill's runner.STATE): the shared
//! flags, the commands it ran, what it wrote, and the collector (notes, warnings, fallbacks,
//! skipped) that every result and failure document carries. Plus die()/refuse(), which end a run
//! with the failure document, and info()/note()/warn().

use crate::pretty;
use crate::shared::{Held, Shared};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Clone, Debug, Default)]
pub struct FirstInput {
    pub path: String,
    pub audio_tracks: usize,
    pub hdr10_static: Value,
    pub bit_depth: Option<i64>,
    /// Its picture has an alpha channel.
    pub alpha: bool,
    /// "mono, stereo": each audio track's layout, in file order
    pub layouts: String,
}

#[derive(Debug)]
pub struct State {
    pub json: bool,
    pub json_brief: bool,
    pub dry_run: bool,
    pub progress: bool,
    pub fast: bool,
    pub overwrite: bool,
    /// seconds per ffmpeg run, 0 = none
    pub timeout: f64,
    pub codec: Option<String>,
    /// The line with an alpha plane this run writes (`--keep-alpha`, `--transparent`).
    pub alpha_line: Option<&'static crate::alpha::Line>,
    /// Encoding on the graphics chip: asked for or not, and what came of it.
    pub gpu: crate::gpu::Gpu,
    pub commands: Vec<String>,
    pub notes: Vec<String>,
    pub warnings: Vec<Value>,
    pub fallbacks: Vec<Value>,
    pub skipped: Vec<Value>,
    /// real paths this run wrote itself
    pub written: HashSet<String>,
    /// the output of a pass that is running, where an earlier pass of this run has written it already
    pub earlier_pass: Option<String>,
    /// an output that took the place of a file, and the hidden name that file is kept under until the run ends well
    pub kept_old: Vec<(String, String)>,
    /// real path -> (size, mtime_ns) of a file that was at an output before the run
    pub preexisting: HashMap<String, (u64, i128)>,
    pub first_input: Option<FirstInput>,
    pub video_inputs: HashSet<String>,
    pub audio_inputs: HashSet<String>,
    /// real path -> what probe() read off it besides picture and sound (emit's source_carry)
    pub carry: HashMap<String, Value>,
    /// (real path, what is said of it) for each input marked interlaced, until a command that
    /// encodes its picture says it
    pub interlaced_inputs: Vec<(String, String)>,
    /// (real path, inode, size, mtime_ns) -> ffprobe's JSON for it
    pub probe_reads: HashMap<(String, u64, u64, i128), String>,
    pub duration_hint: Option<f64>,
    /// the start timecode a tool wrote (None: the source's own is expected)
    pub expected_timecode: Option<String>,
    pub ffmpeg_version: Option<((i64, i64), bool)>,
    pub encoders: Option<HashSet<String>>,
    pub filters: Option<HashSet<String>>,
    pub muxer_exts: Option<Option<HashSet<String>>>,
    /// output path -> it was written by a stream copy only
    pub stream_copy_outputs: HashSet<String>,
    pub encoded_media: bool,
    pub locks: Vec<crate::lock::Taken>,
    /// how a tool that changed the output's length moved its chapters (declare_time_map)
    pub time_mapped: Option<String>,
    /// (path, body) of a side file a command reads, written when that command runs
    pub pending_files: Vec<(String, String)>,
    /// the private directory those files go in, removed when the run ends
    pub text_tmpdir: Option<String>,
    /// the same, in render's work directory (a stage planned for its one-pass render): not removed
    pub text_tmpdir_kept: Option<String>,
    /// folders this run made that are removed at exit if they are still empty (verify's new --out)
    pub rmdirs: Vec<String>,
    /// files a run made for itself (a temporary list), removed at its end
    pub temp_files: Vec<String>,
    /// the long spellings of each parser option that has several (typed_spellings)
    pub long_aliases: Vec<Vec<String>>,
    /// temp directories a tool made for itself (tempfile.TemporaryDirectory), removed at the end
    pub temp_dirs: Vec<String>,
    /// (start timecode, duration) of the first input probed that carries one (time_arg's hint)
    pub source_timecode: Option<(String, Option<f64>)>,
    /// what die() says when an hh:mm:ss:ff flag read past the end looks like a source timecode
    pub smpte_hint: Option<String>,
    /// what the stages this run ran as children verified (stage::absorb_stage), added to `verification`
    pub stage_verification: Vec<Value>,
    /// what a stage adds to its recipe for render's one-pass render (stage::stage_command)
    pub recipe_extra: Map<String, Value>,
    /// output path -> (its folder, what was there) at the output check or this run's own write
    /// (bounds::refuse_changed_output)
    pub checked: HashMap<String, (String, crate::bounds::Found)>,
    /// files this run delivered before its last step (the bool: beside the output, not the output),
    /// and what was at a destination before a child wrote it: what a stopped run keeps
    pub delivered: Vec<(String, bool)>,
    pub watched: Option<(String, Option<Value>)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            json: false,
            json_brief: false,
            dry_run: false,
            progress: false,
            fast: false,
            overwrite: false,
            timeout: env_timeout().0,
            codec: None,
            alpha_line: None,
            gpu: Default::default(),
            commands: vec![],
            notes: vec![],
            warnings: vec![],
            fallbacks: vec![],
            skipped: vec![],
            earlier_pass: None,
            kept_old: vec![],
            written: HashSet::new(),
            preexisting: HashMap::new(),
            first_input: None,
            video_inputs: HashSet::new(),
            audio_inputs: HashSet::new(),
            carry: HashMap::new(),
            interlaced_inputs: vec![],
            probe_reads: HashMap::new(),
            duration_hint: None,
            expected_timecode: None,
            ffmpeg_version: None,
            encoders: None,
            filters: None,
            muxer_exts: None,
            stream_copy_outputs: HashSet::new(),
            encoded_media: false,
            locks: vec![],
            time_mapped: None,
            pending_files: vec![],
            text_tmpdir: None,
            text_tmpdir_kept: None,
            rmdirs: vec![],
            temp_files: vec![],
            long_aliases: vec![],
            temp_dirs: vec![],
            source_timecode: None,
            smpte_hint: None,
            stage_verification: vec![],
            recipe_extra: Map::new(),
            checked: HashMap::new(),
            delivered: vec![],
            watched: None,
        }
    }
}

pub const DEFAULT_TIMEOUT: f64 = 1800.0;
pub const MAX_TIMEOUT: f64 = 500000.0;
pub const PROBE_TIMEOUT: f64 = 120.0;

/// (the limit FFMPEG_SKILL_TIMEOUT sets, why its value was not taken as written)
pub fn env_timeout() -> (f64, Option<String>) {
    let Ok(raw) = std::env::var("FFMPEG_SKILL_TIMEOUT") else {
        return (DEFAULT_TIMEOUT, None);
    };
    if raw.trim().is_empty() {
        return (DEFAULT_TIMEOUT, None);
    }
    let r = crate::py::repr(&raw);
    match parse_py_float(&raw) {
        Some(v) if !v.is_nan() => {
            if v < 0.0 {
                (
                    0.0,
                    Some(format!(
                        "FFMPEG_SKILL_TIMEOUT={r} is negative; read as 0, which means no time limit"
                    )),
                )
            } else if v > MAX_TIMEOUT {
                (
                    0.0,
                    Some(format!(
                        "FFMPEG_SKILL_TIMEOUT={r} is longer than a run can wait for here ({MAX_TIMEOUT:.0} s); read as 0, which means no time limit"
                    )),
                )
            } else {
                (v, None)
            }
        }
        _ => (
            DEFAULT_TIMEOUT,
            Some(format!(
                "FFMPEG_SKILL_TIMEOUT={r} is not a number of seconds; using the default {} s",
                crate::py::g(DEFAULT_TIMEOUT)
            )),
        ),
    }
}

/// float(text) as Python reads it: surrounding whitespace, underscores between digits, the digits of
/// any script, inf/nan.
pub fn parse_py_float(text: &str) -> Option<f64> {
    let plain = crate::chars::plain_digits(text);
    let t = plain.trim();
    if t.is_empty() {
        return None;
    }
    let lower = t.to_lowercase();
    let unsigned = lower.trim_start_matches(['+', '-']);
    if matches!(unsigned, "inf" | "infinity" | "nan") {
        let neg = lower.starts_with('-');
        return Some(match unsigned {
            "nan" => f64::NAN,
            _ if neg => f64::NEG_INFINITY,
            _ => f64::INFINITY,
        });
    }
    // underscores only between digits
    let b = t.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if *c == b'_'
            && !(i > 0 && b[i - 1].is_ascii_digit() && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            return None;
        }
    }
    let clean = t.replace('_', "");
    if clean
        .chars()
        .any(|c| !(c.is_ascii_digit() || "+-.eE".contains(c)))
    {
        return None;
    }
    clean.parse::<f64>().ok()
}

/// int(text) as Python reads it (whitespace, a sign, underscores between digits, the digits of any
/// script).
pub fn parse_py_int(text: &str) -> Option<i128> {
    let plain = crate::chars::plain_digits(text);
    let t = plain.trim();
    let b = t.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if *c == b'_'
            && !(i > 0 && b[i - 1].is_ascii_digit() && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            return None;
        }
    }
    let clean = t.replace('_', "");
    let digits = clean.trim_start_matches(['+', '-']);
    if digits.is_empty()
        || !digits.chars().all(|c| c.is_ascii_digit())
        || clean.len() - digits.len() > 1
    {
        return None;
    }
    clean.parse::<i128>().ok()
}

static STATE: LazyLock<Shared<State>> = LazyLock::new(|| Shared::new(State::default()));

/// The run's state. Never hold it across a call that may end the run (die() takes it too): a value read
/// in the head of an `if let`, a `match` or a `for` is held to the end of its body.
#[track_caller]
pub fn st() -> Held<'static, State> {
    STATE.hold()
}

/// error.code for each kind (runner.ERROR_CODE).
pub fn error_code(kind: &str) -> &'static str {
    match kind {
        "input" => "INPUT_INVALID",
        "missing_tool" => "DEPENDENCY_MISSING",
        "ffmpeg" => "FFMPEG_EXECUTION_FAILED",
        "output" => "OUTPUT_INVALID",
        "timeout" => "TIMEOUT",
        "verification" => "VERIFICATION_FAILED",
        "interrupted" => "INTERRUPTED",
        _ => "INTERNAL_ERROR",
    }
}

/// What a die() adds besides its message: the hint, error.reason and error.details, keys at the
/// top of the document (`extra`), and the exit code.
#[derive(Default)]
pub struct DieOpts {
    pub hint: Option<String>,
    pub reason: Option<String>,
    pub details: Option<Value>,
    pub extra: Vec<(String, Value)>,
    pub code: Option<i32>,
}

/// The collector into a document: notes (once each), then diagnostics when one list has entries.
pub fn merge_collector(doc: &mut Map<String, Value>) {
    let s = st();
    let mut notes: Vec<Value> = doc
        .get("notes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for n in &s.notes {
        if !notes.iter().any(|x| x == n) {
            notes.push(json!(n));
        }
    }
    if !notes.is_empty() {
        doc.insert("notes".into(), Value::Array(notes));
    }
    let mut diag = Map::new();
    for (k, v) in [
        ("warnings", &s.warnings),
        ("fallbacks", &s.fallbacks),
        ("skipped", &s.skipped),
    ] {
        if !v.is_empty() {
            diag.insert(k.into(), Value::Array(v.clone()));
        }
    }
    if !diag.is_empty() {
        doc.insert("diagnostics".into(), Value::Object(diag));
    }
}

/// End the run (emit.die): "error: ..." and "hint: ..." on stderr, under --json the failure
/// document on stdout, exit code 1 unless `opts.code` says otherwise.
pub fn die_with(kind: &str, msg: impl Into<String>, opts: DieOpts) -> ! {
    let (reason, msg) = (opts.reason.clone(), msg.into());
    crate::runner::drop_earlier_pass();
    if kind != "interrupted" {
        for file in left_behind().iter().filter(|f| !msg.contains(f.as_str())) {
            note(format!("{file} was written before this went wrong"));
        }
    }
    let code = say_failure(kind, msg, opts);
    remove_temp_dirs();
    crate::runner::release_locks();
    crate::record::end(Some(kind), reason.as_deref());
    std::process::exit(code)
}

/// Files of this run that are where they were asked for: a run that fails while it checks one has written it.
fn left_behind() -> Vec<String> {
    let s = st();
    let mut all: Vec<String> = s
        .written
        .iter()
        .filter(|p| std::path::Path::new(p).is_file())
        .filter(|p| !s.temp_dirs.iter().any(|d| p.starts_with(d.as_str())))
        .filter(|p| !s.temp_files.iter().any(|t| crate::os::realpath(t) == **p))
        .cloned()
        .collect();
    all.sort();
    all
}

/// The end of a run that did what it was asked, from wherever it is.
pub fn leave() -> ! {
    remove_temp_dirs();
    crate::runner::release_locks();
    crate::record::end(None, None);
    std::process::exit(0)
}

/// What die() prints; the exit code.
fn say_failure(kind: &str, msg: impl Into<String>, opts: DieOpts) -> i32 {
    failure(kind, msg.into(), opts, true)
}

/// The document a --json caller gets for what argparse refuses (exit 2); its usage text and
/// message stay the only lines on stderr.
pub fn usage_document(msg: &str, hint: Option<String>, reason: Option<&str>) {
    if !crate::args::argv()
        .iter()
        .any(|a| a == "--json" || a == "--json-brief")
    {
        return;
    }
    st().json = true;
    let opts = DieOpts {
        hint,
        reason: reason.map(Into::into),
        code: Some(2),
        ..Default::default()
    };
    failure("input", msg.to_string(), opts, false);
}

/// What never belongs in a message somebody reads: a control character, a mark that turns the direction
/// of what is shown.
fn unsafe_char(c: char) -> bool {
    match c as u32 {
        0x09 | 0x0a => false,
        0..=0x1f | 0x7f..=0x9f | 0x200e | 0x200f => true,
        0x2028..=0x202e | 0x2066..=0x2069 => true,
        _ => false,
    }
}

fn to_escape(c: char) -> bool {
    c == '\n' || unsafe_char(c)
}

/// A name or another value with every such character, and any line break, written as an escape.
pub fn shown(text: &str) -> String {
    escaped(text, to_escape)
}

/// Such characters as Python writes them in a string: `\n`, `\x1b`, `\u202e`.
fn escaped(text: &str, which: fn(char) -> bool) -> String {
    let one = |c: char| match c as u32 {
        _ if !which(c) => c.to_string(),
        0x0a => "\\n".into(),
        0x0d => "\\r".into(),
        u @ ..=0xff => format!("\\x{u:02x}"),
        u => format!("\\u{u:04x}"),
    };
    text.chars().map(one).collect()
}

/// neutralize(): a message in which an argument of the call is quoted, as given, resolved or by its
/// file's name, shows the line breaks in it as escapes, or the rest would read as a line of its own.
pub fn neutralize(msg: &str) -> String {
    let mut out = msg.to_string();
    for arg in crate::args::argv() {
        if !arg.contains(to_escape) {
            continue;
        }
        let name = crate::runner::basename(&arg);
        let value = arg.split_once('=').filter(|_| arg.starts_with('-'));
        let mut forms = vec![arg.clone()];
        forms.extend(value.map(|(_, v)| v.to_string()));
        for f in forms.clone() {
            forms.push(crate::runner::abspath(&f));
            forms.push(crate::runner::realpath(&f));
            forms.push(crate::runner::basename(&f));
        }
        forms.retain(|f| !f.is_empty() && (*f != name || f.contains(to_escape)));
        forms.sort_by_key(|f| std::cmp::Reverse(f.chars().count()));
        for f in forms {
            out = out.replace(&f, &escaped(&f, to_escape));
        }
    }
    match out.contains(unsafe_char) {
        true => escaped(&out, unsafe_char),
        false => out,
    }
}

/// An encoder or a filter this FFmpeg was built without is one kind of failure and names what is missing
/// one way, whether it was looked for before the run or FFmpeg said it.
fn missing_part<'a>(kind: &'a str, opts: &mut DieOpts) -> &'a str {
    let part = match opts.reason.as_deref() {
        Some("encoder_missing") => "encoder",
        Some("filter_missing") => "filter",
        _ => return kind,
    };
    let told = opts.details.take().unwrap_or_default();
    let names = match (&told["encoders"], &told["name"]) {
        (Value::Array(all), _) => all.clone(),
        (_, Value::String(one)) => vec![json!(one)],
        _ => vec![],
    };
    opts.details = Some(json!({"component": part, "names": names}));
    "missing_tool"
}

fn failure(kind: &str, msg: String, mut opts: DieOpts, say: bool) -> i32 {
    if opts.hint.is_none() && kind == "input" {
        // an hh:mm:ss:ff flag read past a timecoded source's end (#411)
        opts.hint = st().smpte_hint.clone();
    }
    let kind = missing_part(kind, &mut opts);
    let msg = typed_spellings(&neutralize(&msg));
    opts.hint = opts.hint.map(|h| typed_spellings(&neutralize(&h)));
    let code = opts.code.unwrap_or(1);
    if say {
        eprintln!("error: {msg}");
        if let Some(h) = &opts.hint {
            eprintln!("hint: {h}");
        }
    }
    let (as_json, commands) = {
        let s = st();
        (s.json, s.commands.clone())
    };
    if as_json {
        let mut error = Map::new();
        error.insert("kind".into(), json!(kind));
        error.insert("message".into(), json!(msg));
        error.insert("code".into(), json!(error_code(kind)));
        error.insert("retryable".into(), json!(false));
        if let Some(h) = opts.hint {
            error.insert("hint".into(), json!(h));
        }
        if let Some(r) = opts.reason {
            error.insert("reason".into(), json!(r));
        }
        if let Some(d) = opts.details {
            error.insert("details".into(), d);
        }
        let mut doc = Map::new();
        doc.insert("status".into(), json!("failed"));
        doc.insert("exit_code".into(), json!(code));
        doc.insert("error".into(), Value::Object(error));
        doc.insert("commands".into(), json!(commands));
        for (k, v) in opts.extra {
            doc.insert(k, v);
        }
        if kind == "ffmpeg" {
            crate::gpu::on_failure(&mut doc, &commands);
        }
        for key in ["verified", "lossless"] {
            if doc.contains_key(key) {
                doc.insert(key.into(), json!(false));
            }
        }
        merge_collector(&mut doc);
        println!("{}", pretty(&Value::Object(doc)));
    }
    code
}

pub fn die(msg: impl Into<String>) -> ! {
    die_with("input", msg, DieOpts::default())
}

pub fn die_hint(msg: impl Into<String>, hint: impl Into<String>) -> ! {
    die_with(
        "input",
        msg,
        DieOpts {
            hint: Some(hint.into()),
            ..Default::default()
        },
    )
}

/// emit.refuse: die() with error.reason and error.details.
pub fn refuse(
    kind: &str,
    reason: &str,
    msg: impl Into<String>,
    hint: Option<String>,
    details: Value,
) -> ! {
    die_with(
        kind,
        msg,
        DieOpts {
            hint,
            reason: Some(reason.into()),
            details: Some(details),
            ..Default::default()
        },
    )
}

/// A plain notes line, also on stderr.
pub fn note(msg: impl Into<String>) {
    let msg = neutralize(&msg.into());
    let mut s = st();
    if !s.notes.contains(&msg) {
        s.notes.push(msg.clone());
    }
    eprintln!("{msg}");
}

fn record(bucket: &str, msg: &str, code: &str, data: Vec<(&str, Value)>, prefix: &str) -> Value {
    let msg = &neutralize(msg);
    let mut entry = Map::new();
    entry.insert("code".into(), json!(code));
    entry.insert("message".into(), json!(msg));
    for (k, v) in data {
        entry.insert(k.into(), v);
    }
    let entry = Value::Object(entry);
    {
        let mut s = st();
        let list = match bucket {
            "warnings" => &mut s.warnings,
            "fallbacks" => &mut s.fallbacks,
            _ => &mut s.skipped,
        };
        if !list.contains(&entry) {
            list.push(entry.clone());
        }
    }
    if prefix != QUIET {
        eprintln!("{prefix}{msg}");
    }
    entry
}

/// A prefix that stands for: not on stderr.
const QUIET: &str = "\0";

/// A warning for the result document alone.
pub fn record_quietly(msg: &str, code: &str, data: Vec<(&str, Value)>) -> Value {
    record("warnings", msg, code, data, QUIET)
}

pub fn warn(msg: &str, code: &str, data: Vec<(&str, Value)>) -> Value {
    record("warnings", msg, code, data, "warning: ")
}

pub fn record_fallback(msg: &str, code: &str, data: Vec<(&str, Value)>) -> Value {
    record("fallbacks", msg, code, data, "")
}

/// A step that was asked for, or would normally run, did not (`diagnostics.skipped`).
pub fn record_skip(msg: &str, code: &str, data: Vec<(&str, Value)>) -> Value {
    record("skipped", msg, code, data, "")
}

/// A line a child begins with this says what it is doing: it goes to whoever waits, not into the answer.
pub const STEP: char = '\u{1e}';
pub const STEPS_ENV: &str = "FFMPEG_SKILL_STEPS";

/// What is going on, for somebody who waits at a terminal. An agent only pays for reading it.
pub fn going_on(what: &str) {
    use std::io::IsTerminal;
    if std::env::var_os(STEPS_ENV).is_some() {
        eprintln!("{STEP}{what}");
    } else if std::io::stderr().is_terminal() {
        info(what);
    }
}

/// What a helper of this run found out. One that died of a mistake of ours takes the run with it: what it was
/// to find out would be missing, and nobody would know.
pub fn joined<T>(helper: std::thread::ScopedJoinHandle<T>) -> T {
    helper
        .join()
        .unwrap_or_else(|why| std::panic::resume_unwind(why))
}

/// A line on stderr; under --dry-run a "wrote ..." line says what would be written.
pub fn info(msg: &str) {
    let dry = st().dry_run;
    if let Some(rest) = msg.strip_prefix("wrote ")
        && dry
    {
        eprintln!("[dry-run] would write {}", drop_stub_readings(rest));
    } else {
        eprintln!("{msg}");
    }
}

/// emit.info()'s dry-run rewrite: a summary's group, `(...)` that ends the line or a clause, drops
/// what probe()'s unmeasured stub reads (0 s, 0x0, 0 fps, no codec), and a group left empty goes.
fn drop_stub_readings(text: &str) -> String {
    fn group(text: &str, keep: &dyn Fn(&str) -> String) -> String {
        // re.sub(r"\(([^()]*)\)(?=,|$)", ...)
        let c: Vec<char> = text.chars().collect();
        let (mut out, mut i) = (String::new(), 0);
        while i < c.len() {
            if c[i] == '(' {
                let mut j = i + 1;
                while j < c.len() && c[j] != '(' && c[j] != ')' {
                    j += 1;
                }
                if j < c.len() && c[j] == ')' && (j + 1 == c.len() || c[j + 1] == ',') {
                    out.push_str(&keep(&c[i + 1..j].iter().collect::<String>()));
                    i = j + 1;
                    continue;
                }
            }
            out.push(c[i]);
            i += 1;
        }
        out
    }
    let stub = |p: &str| {
        // (?:\w+=)?(?:0\.000s|0x0|0(?:\.0+)?fps|None(?:/None)*|audio None 0ch 0Hz|0 chapters)
        let body = match p.split_once('=') {
            Some((k, v)) if !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_') => {
                v
            }
            _ => p,
        };
        let reading = |b: &str| {
            matches!(b, "0.000s" | "0x0" | "audio None 0ch 0Hz" | "0 chapters")
                || b.strip_suffix("fps").is_some_and(|n| {
                    n == "0"
                        || n.strip_prefix("0.")
                            .is_some_and(|z| !z.is_empty() && z.chars().all(|c| c == '0'))
                })
                || b.split('/').all(|x| matches!(x, "None" | "unknown"))
        };
        reading(body) || reading(p)
    };
    let kept = group(text, &|inner: &str| {
        let parts: Vec<&str> = inner.split(", ").filter(|p| !stub(p)).collect();
        format!("({})", parts.join(", "))
    });
    // re.sub(r" \(\)(?=,|$)", "", ...)
    let mut out = String::new();
    let mut rest = kept.as_str();
    while let Some(at) = rest.find(" ()") {
        let after = &rest[at + 3..];
        out.push_str(&rest[..at]);
        if after.is_empty() || after.starts_with(',') {
            rest = after;
        } else {
            out.push_str(" ()");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Remove the run's private temp directory (Python removes it at exit).
pub fn remove_temp_dirs() {
    let old = std::mem::take(&mut st().kept_old);
    for (_, hidden) in old {
        let _ = std::fs::remove_file(hidden);
    }
    let dir = st().text_tmpdir.take();
    if let Some(d) = dir {
        let _ = std::fs::remove_dir_all(d);
    }
    let dirs = std::mem::take(&mut st().temp_dirs);
    for d in dirs {
        let _ = std::fs::remove_dir_all(d);
    }
    let files = std::mem::take(&mut st().temp_files);
    for f in files {
        let _ = std::fs::remove_file(f);
    }
    let made = std::mem::take(&mut st().rmdirs);
    for d in made {
        let _ = std::fs::remove_dir(d);
    }
}

fn is_word_or_dash(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// re.sub(rf"(?<![\w-])(?:{every})(?:/(?:{every}))+(?![\w-])", typed, text), the spellings
/// tried longest first, with the regex's backtracking.
fn collapse_spelling_lists(text: &str, every: &[String], typed: &str) -> String {
    let mut alts: Vec<&str> = every.iter().map(String::as_str).collect();
    alts.sort_by_key(|a| std::cmp::Reverse(a.len()));
    fn list_end(text: &str, at: usize, alts: &[&str], parts: usize) -> Option<usize> {
        for a in alts {
            if !text[at..].starts_with(a) {
                continue;
            }
            let end = at + a.len();
            if text[end..].starts_with('/')
                && let Some(e) = list_end(text, end + 1, alts, parts + 1)
            {
                return Some(e);
            }
            if parts >= 1 && !is_word_or_dash(text[end..].chars().next()) {
                return Some(end);
            }
        }
        None
    }
    let mut out = String::new();
    let (mut i, mut prev) = (0, None);
    while i < text.len() {
        if !is_word_or_dash(prev)
            && let Some(end) = list_end(text, i, &alts, 0)
        {
            out.push_str(typed);
            prev = text[..end].chars().last();
            i = end;
            continue;
        }
        let c = text[i..].chars().next().unwrap();
        out.push(c);
        prev = Some(c);
        i += c.len_utf8();
    }
    out
}

/// emit.typed_spellings(): an option with several long spellings is named, in a message, the way
/// the caller typed it (every other spelling of it, as a whole word, replaced by the typed one).
pub fn typed_spellings(text: &str) -> String {
    let aliases = st().long_aliases.clone();
    let argv: Vec<String> = crate::args::argv()
        .iter()
        .map(|x| x.split('=').next().unwrap_or("").to_string())
        .collect();
    let mut text = text.to_string();
    for every in aliases {
        let longs: Vec<String> = every
            .iter()
            .filter(|o| o.starts_with("--"))
            .cloned()
            .collect();
        let Some(typed) = longs.iter().find(|o| argv.contains(o)) else {
            continue;
        };
        // argparse names an argument by all its spellings (`--angle/--degrees`): that list is
        // the one typed
        text = collapse_spelling_lists(&text, &every, typed);
        let others: Vec<&String> = longs.iter().filter(|o| *o != typed).collect();
        let mut out = String::new();
        let mut i = 0;
        let mut prev: Option<char> = None;
        while i < text.len() {
            let rest = &text[i..];
            let hit = if is_word_or_dash(prev) {
                None
            } else {
                others.iter().find(|o| {
                    rest.starts_with(o.as_str()) && !is_word_or_dash(rest[o.len()..].chars().next())
                })
            };
            match hit {
                Some(o) => {
                    out.push_str(typed);
                    i += o.len();
                    prev = o.chars().last();
                }
                None => {
                    let c = rest.chars().next().unwrap();
                    out.push(c);
                    i += c.len_utf8();
                    prev = Some(c);
                }
            }
        }
        text = out;
    }
    text
}

/// The end of a run that met a defect of this program itself: what is known of it, and the files it
/// left on disk.
pub fn defect(what: &str) -> ! {
    let mut left: Vec<String> = st().written.iter().cloned().collect();
    left.retain(|p| std::path::Path::new(p).is_file());
    left.sort();
    let left = match left.is_empty() {
        true => "nothing was written".to_string(),
        false => format!("written by this run and left on disk: {}", left.join(", ")),
    };
    die_with(
        "internal",
        format!(
            "internal error (a defect in ffmpeg-skill; where it happened is on stderr): {what}; {left}"
        ),
        DieOpts::default(),
    )
}
