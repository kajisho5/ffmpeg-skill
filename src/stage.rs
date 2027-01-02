//! Running the other tools as stages (ffmpeg-skill's render.py, and what its children do for it).
//! In the child: $FFMPEG_SKILL_STAGE, the one-pass render's word to its own children (#357):
//! {input, output, meta, recipe, vf, af, graph, graph_out, inputs}: probe(input) reads as `meta`
//! says, and the command that writes `output` is printed instead of run (`recipe`) or reads `input`
//! through the earlier stages' filters. In the parent: a stage's document folded into this run's
//! (absorb_stage), its stderr read back as commands and lines (stderr_records), and an option
//! written so argparse reads its value (option_args).

use crate::decision::truthy;
use crate::probe::Role;
use crate::runner::{abspath, dirname, run_tool};
use crate::state::{DieOpts, die_with, info, st};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// Fields of a result, in their order.
pub type Extra = Vec<(String, Value)>;

pub const STAGE_ENV: &str = "FFMPEG_SKILL_STAGE";

fn spec() -> Option<Map<String, Value>> {
    let raw = std::env::var(STAGE_ENV).ok()?;
    match serde_json::from_str(&raw) {
        Ok(Value::Object(o)) if !o.is_empty() => Some(o),
        _ => None,
    }
}

fn text<'a>(spec: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    spec.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// runner.planned_input(path, meta): the frame an earlier stage plans in place of the file's own.
pub fn planned_input(path: &str, role: Role, mut meta: Value) -> Value {
    if role != Role::Input {
        return meta;
    }
    let Some(spec) = spec() else { return meta };
    if let Some(Value::Object(m)) = spec.get("meta")
        && !m.is_empty()
        && abspath(path) == abspath(text(&spec, "input").unwrap_or(""))
        && truthy(&meta["video"])
    {
        for (k, v) in m {
            meta["video"][k.as_str()] = v.clone();
        }
    }
    meta
}

/// `named` of a planned stage: what its graph calls a file, and the file (sandbox::named).
pub fn pairs(v: &Value) -> BTreeMap<String, String> {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

pub fn named() -> BTreeMap<String, String> {
    spec()
        .and_then(|s| s.get("named").map(pairs))
        .unwrap_or_default()
}

/// The folder a planned stage's drawn-text files go in: render's work directory.
pub fn recipe_text_dir() -> Option<String> {
    let spec = spec()?;
    if !spec.get("recipe").is_some_and(truthy) {
        return None;
    }
    let work = dirname(&abspath(text(&spec, "output")?));
    Some(crate::os::path_join(&work, "drawtext"))
}

fn at(cmd: &[String], flag: &str) -> Option<usize> {
    cmd[..cmd.len().saturating_sub(1)]
        .iter()
        .position(|a| a == flag)
}

/// `head,tail` of a chain at its last comma, as str.rpartition(",").
fn rpart(chain: &str) -> (&str, &str) {
    chain.rsplit_once(',').unwrap_or(("", chain))
}

fn joined(pre: &str, own: &str) -> String {
    let (head, last) = rpart(own);
    let parts: Vec<&str> = if pre.contains(';') && last.starts_with("fps=") {
        vec![last, pre, head]
    } else {
        vec![pre, own]
    };
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

fn picture_map(cmd: &[String]) -> Option<usize> {
    (0..cmd.len().saturating_sub(1)).find(|&i| {
        cmd[i] == "-map" && (cmd[i + 1].starts_with("0:v") || cmd[i + 1].starts_with("0:V"))
    })
}

fn graph_command(cmd: Vec<String>, spec: &Map<String, Value>) -> Vec<String> {
    let vmap = picture_map(&cmd).filter(|_| !cmd.iter().any(|a| a == "-filter_complex"));
    let Some(vmap) = vmap else {
        crate::state::defect(
            "the one-pass render: the export's command has a graph of its own, or no picture",
        )
    };
    let own = at(&cmd, "-vf").map(|i| cmd[i + 1].clone());
    let (head, last) = rpart(own.as_deref().unwrap_or(""));
    let (rate, own) = if last.starts_with("fps=") {
        (format!("{last},"), head.to_string())
    } else {
        (String::new(), own.clone().unwrap_or_default())
    };
    let mut graph = text(spec, "graph").unwrap_or("").replacen(
        "[IN]",
        &format!("[{}]{rate}", cmd[vmap + 1]),
        1,
    );
    graph.push_str(&format!(
        ";[{}]{}[_vx]",
        text(spec, "graph_out").unwrap_or(""),
        if own.is_empty() { "null" } else { &own }
    ));
    let mut out: Vec<String> = vec![];
    for (i, a) in cmd.iter().enumerate() {
        if !(a == "-vf" || i > 0 && cmd[i - 1] == "-vf") {
            out.push(a.clone());
        }
    }
    let vmap = picture_map(&out).unwrap();
    out[vmap + 1] = "[_vx]".into();
    out.splice(vmap..vmap, ["-filter_complex".to_string(), graph]);
    let after = out.iter().position(|a| a == "-i").unwrap() + 2;
    let extra: Vec<String> = spec
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|args| args.as_array().cloned().unwrap_or_default())
        .filter_map(|a| a.as_str().map(str::to_string))
        .collect();
    out.splice(after..after, extra);
    out
}

/// runner._stage_command(cmd): the command as the one-pass render reads or runs it.
pub fn stage_command(mut cmd: Vec<String>) -> Vec<String> {
    let Some(spec) = spec() else { return cmd };
    if cmd.len() < 2
        || abspath(cmd.last().unwrap()) != abspath(text(&spec, "output").unwrap_or("-"))
    {
        return cmd;
    }
    if spec.get("recipe").is_some_and(truthy) {
        if !st().dry_run {
            crate::runner::flush_pending_files(&cmd);
        }
        let mut doc = {
            let s = st();
            json!({"status": "recipe", "command": cmd, "named": crate::sandbox::names(), "notes": s.notes, "diagnostics": {
                "warnings": s.warnings, "fallbacks": s.fallbacks, "skipped": s.skipped}})
        };
        let extra = st().recipe_extra.clone();
        for (k, v) in extra {
            doc[k] = v;
        }
        println!("{}", crate::compact(&doc));
        crate::state::leave();
    }
    if text(&spec, "graph").is_some() {
        cmd = graph_command(cmd, &spec);
    }
    for flag in ["-vf", "-af"] {
        let Some(pre) = text(&spec, &flag[1..]) else {
            continue;
        };
        match cmd.iter().position(|a| a == flag) {
            Some(i) => cmd[i + 1] = joined(pre, &cmd[i + 1]),
            None => {
                let end = cmd.len() - 1;
                cmd.splice(end..end, [flag.to_string(), pre.to_string()]);
            }
        }
    }
    cmd
}

/// option_args(flag, value): [flag, value], or `flag=value` when the value starts with "-".
pub fn option_args(flag: &str, value: &Value) -> Vec<String> {
    let text = py_text(value);
    if text.starts_with('-') {
        vec![format!("{flag}={text}")]
    } else {
        vec![flag.to_string(), text]
    }
}

/// str(value) of a JSON value, a list or an object as Python prints it.
pub fn py_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        v => crate::fitting::json_repr(v),
    }
}

/// shlex.split(): the words of a command line, None when a quote or an escape is still open at its end.
pub fn shell_words(line: &str) -> Option<Vec<String>> {
    let mut words = vec![];
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '\\') => word.get_or_insert_default().push(it.next()?),
            (Some('"'), '\\') => {
                // within double quotes it stands for itself unless it is in front of one of the two
                let after = *it.peek()?;
                let escapes = matches!(after, '"' | '\\');
                word.get_or_insert_default()
                    .push(if escapes { after } else { c });
                if escapes {
                    it.next();
                }
            }
            (None, c) if c.is_ascii_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

fn command_complete(line: &str) -> bool {
    let body = line
        .strip_prefix("$ ")
        .or_else(|| line.strip_prefix("[dry-run] $ "))
        .unwrap_or(line);
    shell_words(body).is_some()
}

/// str.splitlines(keepends=True)
fn lines_kept(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        cur.push(c);
        let ends = matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'
                ..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        );
        if ends {
            if c == '\r' && it.peek() == Some(&'\n') {
                cur.push(it.next().unwrap());
            }
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// emit.stderr_records(stderr): (is_command, text) in order, a command split over several lines
/// one record again.
pub fn stderr_records(stderr: &str) -> Vec<(bool, String)> {
    let lines = lines_kept(stderr);
    let strip = |s: &str| s.trim_end_matches(['\r', '\n']).to_string();
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        let mut line = strip(&lines[i]);
        i += 1;
        if !(line.starts_with("$ ") || line.starts_with("[dry-run]")) {
            out.push((false, line));
            continue;
        }
        if line.starts_with("$ ") || line.starts_with("[dry-run] $ ") {
            let (mut text, mut j) = (line.clone(), i);
            while !command_complete(&text) && j < lines.len() {
                let end = &lines[j - 1][strip(&lines[j - 1]).len()..];
                text = format!("{text}{end}{}", strip(&lines[j]));
                j += 1;
            }
            if command_complete(&text) {
                (line, i) = (text, j);
            }
        }
        let shown = line.strip_prefix("$ ").unwrap_or(&line).to_string();
        out.push((true, shown));
    }
    out
}

/// emit.absorb_stage(stage, doc): a child tool's document into this result; the `reason` and
/// `details` a re-raise of its failure carries.
pub fn absorb_stage(stage: &str, doc: &Value) -> (Option<String>, Option<Value>) {
    if !doc.is_object() {
        return (None, None);
    }
    let named = |e: &Value| {
        let mut e = e.clone();
        if !truthy(&e["stage"]) {
            e["stage"] = json!(stage);
        }
        e
    };
    let mut s = st();
    s.gpu.absorb(stage, doc);
    for bucket in ["warnings", "fallbacks", "skipped"] {
        for entry in doc["diagnostics"][bucket].as_array().into_iter().flatten() {
            if !entry.is_object() {
                continue;
            }
            let tagged = named(entry);
            let list = match bucket {
                "warnings" => &mut s.warnings,
                "fallbacks" => &mut s.fallbacks,
                _ => &mut s.skipped,
            };
            if !list.contains(&tagged) {
                list.push(tagged);
            }
        }
    }
    for n in doc["notes"].as_array().into_iter().flatten() {
        let own = |n: &&str| !crate::gpu::is_of_chip(doc, n);
        let Some(n) = n.as_str().filter(own) else {
            continue;
        };
        let tagged = if n.starts_with(&format!("{stage}: ")) {
            n.to_string()
        } else {
            format!("{stage}: {n}")
        };
        if !s.notes.contains(&tagged) {
            s.notes.push(tagged);
        }
    }
    if doc["status"] == "completed" && !truthy(&doc["dry_run"]) && !s.dry_run {
        let mut carried: Vec<Value> = doc["verification"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| {
                x.is_object()
                    && (!(x["step"] == "probe" || x["step"] == "exists") || !truthy(&x["ok"]))
            })
            .map(named)
            .collect();
        if doc["verified"] == false && carried.iter().all(|x| truthy(&x["ok"])) {
            carried.push(json!({"step": "verified", "stage": stage, "ok": false}));
        }
        for x in carried {
            if !s.stage_verification.contains(&x) {
                s.stage_verification.push(x);
            }
        }
    }
    let err = &doc["error"];
    (
        err["reason"].as_str().map(str::to_string),
        Some(err["details"].clone()).filter(|d| !d.is_null()),
    )
}

// ---- check as a stage --------------------------------------------------------------------------

/// render.run_check(): the check tool on `output`, its own document, or a failure document in its
/// shape when it printed none.
pub fn run_check(output: &str, platform: &Value, content: bool, more: &[String]) -> Value {
    let mut args = vec![output.to_string()];
    if truthy(platform) {
        args.extend(["--platform".into(), py_text(platform)]);
    }
    if content {
        args.push("--content".into());
    }
    args.extend(more.iter().cloned());
    args.push("--json".into());
    args.extend(crate::runner::child_args());
    let (code, stdout, stderr) = crate::runner::run_tool("check", &args);
    if let Ok(doc @ Value::Object(_)) = serde_json::from_str::<Value>(&stdout) {
        return doc;
    }
    let tail: Vec<char> = stderr.trim().chars().collect();
    let tail: String = tail[tail.len().saturating_sub(300)..].iter().collect();
    let msg = format!(
        "ffmpeg-skill check printed no JSON document{}",
        tail.lines()
            .last()
            .map(|l| format!(": {l}"))
            .unwrap_or_default()
    );
    crate::state::warn(
        &format!("check: {msg}"),
        "check_output_unparsed",
        vec![("exit_code", json!(code))],
    );
    json!({"status": "failed", "platform": platform, "ok": false,
        "error": {"kind": if code == 124 { "timeout" } else { "verification" },
            "reason": "check_output_unparsed", "message": msg, "exit_code": code, "stderr_tail": tail}})
}

/// check_not_run(): why check graded nothing, or None when it did.
pub fn check_not_run(check: &Value) -> Option<String> {
    if !truthy(check) || truthy(&check["failed"]) {
        return None;
    }
    let err = &check["error"];
    if !truthy(err) && check["status"] != "failed" {
        return None;
    }
    let said = if err.is_object() {
        &err["message"]
    } else {
        err
    };
    Some(if truthy(said) {
        py_text(said)
    } else {
        "ffmpeg-skill check reported status failed with no rows".into()
    })
}

/// guidance_warns(): the rows of a check over the table's upload limit, which it passes with.
pub fn guidance_warns(check: &Value) -> Vec<String> {
    check["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["basis"] == "guidance" && r["status"] == "WARN")
        .map(|r| {
            format!(
                "{}={} (expected {})",
                py_text(&r["check"]),
                py_text(&r["value"]),
                py_text(&r["expected"])
            )
        })
        .collect()
}

/// The names of a check's rows that FAIL.
pub fn failed_rows(check: &Value) -> Vec<String> {
    check["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["status"] == "FAIL")
        .map(|r| py_text(&r["check"]))
        .collect()
}

/// What a child printed, as a document; an empty one where it printed none.
pub fn doc_of(stdout: &str) -> Value {
    let t = stdout.trim();
    serde_json::from_str(if t.is_empty() { "{}" } else { t }).unwrap_or(json!({}))
}

/// A text in no more than about `n` characters: a longer one ends after a word, and shows that it does.
pub fn shortened(s: &str, n: usize) -> String {
    let Some((at, _)) = s.char_indices().nth(n) else {
        return s.into();
    };
    let word = s[..at].rfind(char::is_whitespace);
    let end = word.filter(|w| *w > at / 2).unwrap_or(at);
    let kept = s[..end].trim_end_matches([' ', ',', ';', ':', '(', '-']);
    format!("{kept} ...")
}

/// refuse_missing_components_first(): this same command as a dry run, so a filter or an encoder
/// the build lacks is met before anything is encoded.
pub fn dry_run_first(tool: &str, what: &str) {
    if st().dry_run {
        return;
    }
    info(&format!(
        "checking every {what} against this ffmpeg build first (a dry run of this command)"
    ));
    let mut argv: Vec<String> = crate::args::argv();
    let at = argv.iter().position(|a| a == "--").unwrap_or(argv.len());
    argv.splice(at..at, ["--dry-run".to_string(), "--json".into()]);
    let (code, stdout, _) = run_tool(tool, &argv);
    if code == 0 {
        return;
    }
    let doc = doc_of(&stdout);
    let err = &doc["error"];
    if err["reason"] != "filter_missing" && err["reason"] != "encoder_missing" {
        info(&format!(
            "the dry run did not complete ({}); its stages are checked as they run",
            if err.is_object() {
                shortened(&py_text(&err["message"]), 200)
            } else {
                format!("exit {code}, no document")
            }
        ));
        return;
    }
    let mut extra: Extra = vec![];
    for k in ["stage", "encoder"] {
        if truthy(&doc[k]) {
            extra.push((k.into(), doc[k].clone()));
        }
    }
    die_with(
        err["kind"].as_str().unwrap_or("ffmpeg"),
        py_text(&err["message"]),
        DieOpts {
            hint: err["hint"].as_str().map(str::to_string),
            reason: err["reason"].as_str().map(str::to_string),
            details: Some(err["details"].clone()).filter(|d| !d.is_null()),
            code: Some(doc["exit_code"].as_i64().unwrap_or(1) as i32),
            extra,
        },
    );
}

/// waveform._child(): one of the other tools run on this run's own files. What it ran joins this
/// result, and its failure is this run's, with its own kind, exit code, reason and hint.
pub fn finish_with(name: &str, mut argv: Vec<String>) {
    let asked = {
        let s = st();
        (s.gpu.source == Some("flag")).then_some(s.gpu.on)
    };
    if let Some(on) = asked {
        argv.push(if on { "--hw" } else { "--no-hw" }.into());
    }
    argv.extend(crate::runner::child_args());
    info(&format!("→ {name} {}", argv.join(" ")));
    argv.push("--json".into());
    let (code, stdout, stderr) = run_tool(name, &argv);
    let doc = doc_of(&stdout);
    let ran = doc["commands"].as_array().into_iter().flatten();
    let ran: Vec<String> = ran.map(py_text).collect();
    {
        let mut s = st();
        s.commands.extend(ran);
        s.gpu.absorb(name, &doc);
    }
    if code == 0 {
        return;
    }
    let err = &doc["error"];
    let last = stderr.trim().lines().last().unwrap_or("?");
    let said = err["message"].as_str().filter(|m| !m.is_empty());
    let mut extra: Extra = vec![("stage".into(), json!(name))];
    if truthy(&doc["encoder"]) {
        extra.push(("encoder".into(), doc["encoder"].clone()));
    }
    die_with(
        err["kind"].as_str().unwrap_or("input"),
        format!(
            "{name} failed: {}",
            said.map_or_else(|| shortened(last, 300), String::from)
        ),
        DieOpts {
            hint: err["hint"].as_str().map(String::from),
            reason: err["reason"].as_str().map(String::from),
            details: Some(err["details"].clone()).filter(|d| !d.is_null()),
            code: Some(doc["exit_code"].as_i64().unwrap_or(1) as i32),
            extra,
        },
    );
}
