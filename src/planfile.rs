//! `--plan FILE`: a dry run written down, so that `ffmpeg-skill render FILE` does exactly that later on
//! exactly these inputs. The plan holds the call, the commands it would run, a fingerprint of every file
//! it reads, and what to check afterwards; `planrun.rs` runs it.

use crate::args::Parsed;
use crate::os::same_file;
use crate::runner::abspath;
use crate::shared::{Held, Shared};
use crate::stage::shell_words;
use crate::stagecache::{fingerprint, utc_now};
use crate::state::{die, info, refuse, st};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

/// The form of a plan. 4.x wrote 1, and its commands were made by other rules.
pub const VERSION: i64 = 2;

#[derive(Default)]
struct Plan {
    path: Option<String>,
    written: bool,
    /// Files read beside those a command names: a cue file, a brand, a font.
    reads: Vec<String>,
    /// Files the run makes for itself and reads again.
    makes: HashSet<String>,
    /// Inputs that were measured, as they were then.
    measured: Vec<Value>,
    frames: Option<String>,
}

static PLAN: LazyLock<Shared<Plan>> = LazyLock::new(|| Shared::new(Plan::default()));

#[track_caller]
fn plan() -> Held<'static, Plan> {
    PLAN.hold()
}

/// Whether this run writes a plan.
pub fn asked() -> bool {
    plan().path.is_some()
}

/// A file this run reads that no command names.
pub fn reads(path: &str) {
    let mut p = plan();
    let known = p.makes.contains(path) || p.reads.iter().any(|r| r == path);
    if p.path.is_some() && Path::new(path).is_file() && !known {
        p.reads.push(path.into());
    }
}

/// A file this run makes for itself, which its commands read.
pub fn makes(path: &str) {
    plan().makes.insert(path.into());
}

/// An input the plan rests on the contents of: read whole, and the same when the plan is written.
pub fn measures(record: Value) {
    plan().measured.push(record);
}

/// The frames of an image sequence, bound in their order.
pub fn binds_frames(digest: String) {
    plan().frames = Some(digest);
}

/// apply_common(): `--plan` makes a dry run of the call, and its file may be none of the call's own.
pub fn begin(a: &Parsed) {
    let Some(path) = a.str("plan").filter(|p| !p.is_empty()) else {
        return;
    };
    if std::env::var("FFMPEG_SKILL_READ_ONLY").is_ok_and(|v| !v.is_empty() && v != "0") {
        refuse(
            "input",
            "read_only_plan_refused",
            format!(
                "--plan {}: this tool runs read-only here (FFMPEG_SKILL_READ_ONLY) and writes no file; run it from the command line to write a plan",
                crate::py::repr(&path)
            ),
            None,
            json!({"plan": path}),
        );
    }
    st().dry_run = true;
    let named = [a.str("reference"), a.str("compare")];
    let mut inputs: Vec<String> = named.into_iter().flatten().collect();
    inputs.extend(a.inputs.iter().cloned());
    if !a.input.is_empty() && !inputs.contains(&a.input) {
        inputs.insert(0, a.input.clone());
    }
    let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
    let output = a.str("output");
    let beside: Vec<&str> = output.as_deref().into_iter().collect();
    crate::analysis::guard_sidecar(&path, &inputs, &beside);
    plan().path = Some(path);
}

/// The words of every command, a dry run's mark in front of it taken off.
fn split(commands: &[String]) -> Vec<Vec<String>> {
    let line = |c: &String| shell_words(c.strip_prefix("[dry-run] ").unwrap_or(c));
    commands.iter().filter_map(line).collect()
}

/// The files in it that are there: what the call names, what was read, and what a command reads.
fn files(commands: &[Vec<String>], argv: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = vec![];
    let mut take = |f: &str| {
        if !f.is_empty() && !seen.iter().any(|s| s == f) && Path::new(f).is_file() {
            seen.push(f.into());
        }
    };
    argv.iter()
        .filter(|a| !a.starts_with('-'))
        .for_each(|a| take(a));
    let read = plan().reads.clone();
    read.iter().for_each(|r| take(r));
    for words in commands {
        let pairs = words.windows(2).filter(|p| p[0] == "-i");
        pairs.for_each(|p| take(&p[1]));
    }
    seen
}

/// Inputs that are not there yet and that no command of the plan makes.
fn unbound(commands: &[Vec<String>]) -> Vec<String> {
    let mut made: Vec<String> = vec![];
    let mut out: Vec<String> = vec![];
    let (reads, makes) = {
        let p = plan();
        (p.reads.clone(), p.makes.clone())
    };
    let mut consider = |f: &str, made: &[String]| {
        let there = f.is_empty() || f == "-" || f.starts_with("pipe:") || Path::new(f).exists();
        let full = abspath(f);
        if !there && !makes.contains(f) && !made.contains(&full) && !out.contains(&full) {
            out.push(full);
        }
    };
    reads.iter().for_each(|r| consider(r, &made));
    for words in commands {
        let mut format = None;
        for p in words.windows(2) {
            match p[0].as_str() {
                "-f" => format = Some(p[1].as_str()),
                "-i" => {
                    if format != Some("lavfi") {
                        consider(&p[1], &made);
                    }
                    format = None;
                }
                _ => {}
            }
        }
        made.extend(words.last().map(|w| abspath(w)));
    }
    out
}

/// The call without what asked for the plan and for the shape of its answer.
fn call() -> Vec<String> {
    let mut out = vec![];
    let mut words = crate::args::argv().into_iter();
    while let Some(w) = words.next() {
        let shape = w.starts_with("--json-") && "--json-brief".starts_with(w.as_str());
        match w.as_str() {
            "--plan" => {
                words.next();
            }
            "--dry-run" | "--json" | "--json-brief" => {}
            _ if shape || w.starts_with("--plan=") => {}
            _ => out.push(w),
        }
    }
    out
}

/// The destination the result is to be checked for.
fn platform(tool: &str, argv: &[String]) -> Option<String> {
    let after = |flag: &str| {
        let at = argv.iter().position(|a| a == flag)?;
        argv.get(at + 1).cloned()
    };
    after("--platform").or_else(|| {
        let preset = after("--preset").filter(|_| tool == "export")?;
        match preset.as_str() {
            "youtube" | "youtube4k" => Some("youtube".into()),
            "reels" | "x" => Some(preset),
            _ => None,
        }
    })
}

/// write_plan(): the plan of this run, where one was asked for; its path.
pub fn write(output: Option<&str>, extra: &[(String, Value)]) -> Option<String> {
    let path = plan().path.clone()?;
    let argv = call();
    let tool = crate::args::tool();
    let lines = st().commands.clone();
    let commands = split(&lines);
    let mut verify = vec![];
    if output.is_some() {
        verify.push(json!({"tool": "probe"}));
        if tool != "check"
            && let Some(p) = platform(&tool, &argv)
        {
            verify.push(json!({"tool": "check", "platform": p}));
        }
    }
    let inputs = files(&commands, &argv);
    let own = |reason: &str, what: &str, other: &str| {
        refuse(
            "input",
            reason,
            format!(
                "--plan {} is also {what} ({}); give the plan its own path",
                crate::py::repr(&path),
                crate::py::repr(other)
            ),
            None,
            json!({"output": path, "other": other}),
        )
    };
    for named in inputs.iter().map(String::as_str).chain(output) {
        if same_file(named, &path) {
            match Some(named) == output {
                true => own("output_path_taken", "the output of this run", named),
                false => own("output_is_input", "an input of this run", named),
            }
        }
    }
    for words in &commands {
        let last = words
            .last()
            .filter(|w| words.len() > 1 && !w.starts_with("pipe:"));
        if let Some(w) = last.filter(|w| !w.starts_with('-') && same_file(w, &path)) {
            own("output_path_taken", "a file this run writes", w);
        }
    }
    let (measured, frames) = {
        let p = plan();
        (p.measured.clone(), p.frames.clone())
    };
    let of = |p: &str| measured.iter().find(|m| m["path"] == abspath(p));
    let mut prints = vec![];
    for i in &inputs {
        let whole = of(i).is_some_and(|m| !m["sha256_full"].is_null());
        prints.push(fingerprint(i, whole).unwrap_or_else(|e| {
            let why = crate::pyjson::os_error(&e, i);
            die(format!("cannot fingerprint a plan input: {why}"))
        }));
    }
    for m in &measured {
        if !prints.contains(m) {
            let source = crate::py::repr(m["path"].as_str().unwrap_or(""));
            die(format!(
                "plan input {source} changed since measurement; make a new plan"
            ));
        }
    }
    let of_result = |key: &str| extra.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut doc = json!({
        "plan_version": VERSION, "made_by": crate::VERSION, "created": utc_now(), "tool": tool, "argv": argv,
        "cwd": cwd.to_string_lossy(), "inputs": prints, "unbound_inputs": unbound(&commands),
        "commands": lines, "output": output.map(abspath), "verify": verify,
        "notes": of_result("notes").filter(|n| n.is_array()).unwrap_or_else(|| json!([])),
    });
    if let Some(digest) = frames {
        doc["sequence_frames_sha256"] = json!(digest);
    }
    let own_key = match tool.as_str() {
        "silence" => Some("cut_plan"),
        "fit" => Some("timing"),
        _ => None,
    };
    if let Some((k, v)) = own_key.and_then(|k| Some((k, of_result(k)?))) {
        doc[k] = v;
    }
    crate::analysis::write_sidecar(&path, &(crate::pretty(&doc) + "\n"));
    plan().written = true;
    info(&format!(
        "plan written: {path} ({} command(s), {} input(s)); run it with ffmpeg-skill render {}",
        lines.len(),
        inputs.len(),
        crate::py::shell_quote(&path)
    ));
    Some(path)
}

/// A run that ended without a result document (`silence --list`) leaves its plan all the same.
pub fn at_end() {
    if asked() && !plan().written {
        write(None, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_command_reads_that_nothing_makes_is_unbound() {
        let lines = [
            "ffmpeg -i /none/a.mp4 -f lavfi -i color=c=black '/none/b c.mp4'",
            "ffmpeg -i '/none/b c.mp4' -i /none/a.mp4 /none/d.mp4",
        ];
        let commands = split(&lines.map(String::from));
        assert_eq!(commands[0].last().unwrap(), "/none/b c.mp4");
        assert_eq!(unbound(&commands), [abspath("/none/a.mp4")]);
    }
}
