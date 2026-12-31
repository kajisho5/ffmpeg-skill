//! batch: a port of ffmpeg-skill's batch.py. One recipe (a list of tool steps, or a render project)
//! run on every media file of a folder, each step the ported tool beside this one run as a child:
//! {in} and {out} filled in, each item in a work directory of its own, a content-keyed cache the
//! reference reads and writes too, --jobs, --watch, a time limit for the whole run, and a table of
//! every item whatever happened to it, a stop by SIGINT or SIGTERM included. Every step is given
//! the batch's directories (bounds.rs): what it writes stays inside them, a nested batch's inside
//! both. batch.rs has what is read before an item runs.

use crate::analysis::py_splitlines;
use crate::args::{Opt, Ty, Val, apply_common, common, opt, parse_named};
use crate::batch::{
    TOOL, clip_index, final_path, has_project, intermediate_ext, item_side_inputs_key,
    names_output, read, recipe_key, row_output, scan, side_inputs_key, step_writes, steps,
    writes_nothing,
};
use crate::bounds::{
    OWNED_ENV, WRITE_ROOTS_ENV, as_file, batch_groups, outside_refusal, refuse_output_outside,
};
use crate::decision::truthy;
use crate::emit::emit_none_with;
use crate::gpu;
use crate::planrun::TOOLS;
use crate::project::rebase;
use crate::py::{g, path_join, path_name, path_stem, path_str, repr};
use crate::pyjson::{os_error, parse_json, read_json, utf8};
use crate::runner::{
    Lock, abspath, basename, child_args, child_limit, dirname, make_dir_in, realpath,
    run_tool_within,
};
use crate::signals;
use crate::stage::{py_text, shortened};
use crate::stagecache::{audit, file_key, owned_identity};
use crate::state::{
    DieOpts, die, die_with, info, note, record_skip, remove_temp_dirs, shown, st, warn,
};
use crate::{pretty, round_to};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant, SystemTime};

const JOBS_CAP: i128 = 8;
const WITHOUT_OUT: &str = "step_writes_without_out";

/// Why an item has no result of its own.
enum Fail {
    /// its row's `error`
    Item(Value),
    /// a file of the batch's own that could not be written
    Storage(String),
    /// the running step was stopped by a signal
    Interrupted,
}

/// Whose an item is when several agents run the same batch at the same time.
enum Turn {
    /// This run's, for as long as the lock is held.
    Mine(Option<Lock>),
    /// Another run is at it.
    Theirs,
    /// Another run made it.
    Made(Row),
}

struct Watched {
    path: String,
    before: Option<Value>,
}

struct Batch {
    recipe: Value,
    outdir: String,
    work: String,
    /// --total-timeout, and the moment it is over
    total_limit: Option<f64>,
    deadline: Option<Instant>,
    /// $_FFMPEG_SKILL_WRITE_ROOTS of every step: the outer batches' lists, then this one's
    write_roots: String,
    jobs: usize,
    force: bool,
    watch: Option<f64>,
    cache_path: String,
    cache: Mutex<Map<String, Value>>,
    /// source -> {real path: identity} of every file this process delivered for that item
    own: Mutex<HashMap<String, Map<String, Value>>>,
    /// source -> its final path, as it was before the step that writes it started
    watched: Mutex<HashMap<String, Watched>>,
    /// each source's (size, mtime) at the previous poll
    last_seen: Mutex<HashMap<String, (u64, SystemTime)>>,
    timed_out: bool,
    interrupted: bool,
    refused: bool,
    said_empty: bool,
    said_left: bool,
}

type Row = Value;
type Done = (Result<Row, Fail>, Vec<String>);

thread_local! {
    /// A --jobs worker's log lines, printed in file order when the pass ends.
    static LINES: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

fn log(msg: String) {
    LINES.with(|l| match l.borrow_mut().as_mut() {
        Some(lines) => lines.push(msg),
        None => info(&msg),
    });
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn dry() -> bool {
    st().dry_run
}

fn stopping() -> bool {
    signals::pending() != 0
}

/// step_error(index, tool, doc): a failed step's own failure, for its item's row.
fn step_error(index: usize, tool: &str, doc: &Value) -> Value {
    let mut out = json!({"step": index, "tool": tool});
    for k in ["kind", "message", "code", "reason", "details", "hint"] {
        let v = &doc["error"][k];
        if !v.is_null() {
            out[k] = v.clone();
        }
    }
    if !doc["exit_code"].is_null() {
        out["exit_code"] = doc["exit_code"].clone();
    }
    out
}

/// An item failure that no step reported.
fn item_error(kind: &str, reason: Option<&str>, message: String) -> Value {
    let mut e = json!({"step": null, "tool": null, "kind": kind});
    if let Some(r) = reason {
        e["reason"] = json!(r);
    }
    e["message"] = json!(message);
    e
}

/// The names of the files directly in an item's work directory, batch's own left out.
fn work_files(work: &str) -> HashSet<String> {
    std::fs::read_dir(work)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && !(n.starts_with("owned") && n.ends_with(".json")))
        .collect()
}

/// {size, mtime_ns} of the output a cache entry names.
fn output_identity(path: &str) -> Value {
    match std::fs::metadata(path) {
        Ok(m) => json!({"size": m.len(), "mtime_ns": crate::os::mtime_ns(&m) as i64}),
        Err(_) => Value::Null,
    }
}

/// cached_output_changed(hit, recipe): None when the entry's output is still the file this batch
/// wrote, else why it is not served.
fn cached_output_changed(hit: &Value, recipe: &Value) -> Option<Value> {
    if !has_project(recipe)
        && steps(recipe).iter().any(|s| !step_writes(s))
        && !truthy(&hit["output_checked"])
    {
        return Some(
            json!({"reason": "entry_predates_output_check", "output": hit["output"],
            "message": "the entry was stored before batch checked what a step naming no {out} writes"}),
        );
    }
    if hit["written"] == false || hit.get("output").is_some_and(Value::is_null) {
        return None;
    }
    let out = if truthy(&hit["output"]) {
        py_text(&hit["output"])
    } else {
        String::new()
    };
    let now = if out.is_empty() {
        Value::Null
    } else {
        output_identity(&out)
    };
    if now.is_null() {
        return Some(
            json!({"reason": "output_missing", "output": out, "message": "the output is gone"}),
        );
    }
    let expected = &hit["output_identity"];
    if !expected.is_object() {
        return Some(json!({"reason": "entry_unverifiable", "output": out,
            "message": "the cache entry predates output identities, so the file cannot be checked"}));
    }
    (*expected != now).then(|| {
        json!({"reason": "output_changed", "output": out, "expected": expected, "actual": now,
            "message": "the output changed since the batch wrote it"})
    })
}

/// steps_encoder_report(steps): the last encoder a step ran, a later stream copy left out, and what the
/// steps said of the graphics chip.
fn encoder_report(row: &mut Value, docs: &[(String, Value)]) {
    let (mut enc, mut encode) = (Value::Null, Value::Null);
    for (_, doc) in docs {
        let e = &doc["encoder"];
        if truthy(e) && (*e != "copy" || enc.is_null()) {
            enc = e.clone();
            encode = doc["encode"].clone();
        }
    }
    let chip = gpu::of_steps(docs, enc.as_str(), dry());
    if !enc.is_null() {
        row["encoder"] = enc;
        if truthy(&encode) {
            row["encode"] = encode;
        }
    }
    if let Some((hw, quality)) = chip {
        row["hw"] = hw;
        if !quality.is_empty() {
            row["notes"] = json!(quality);
        }
    }
}

impl Batch {
    fn row(&self, src: &str) -> Row {
        row_output(src, &self.recipe, &self.outdir)
    }

    fn final_of(&self, src: &str) -> String {
        final_path(src, &self.recipe, &self.outdir)
    }

    /// Whether --total-timeout is over.
    fn out_of_time(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }

    /// How long one step may go on: as long as any tool started from here, and no longer than what is
    /// left of --total-timeout.
    fn step_limit(&self) -> Option<f64> {
        let left = self.deadline.map(|d| {
            let left = d.saturating_duration_since(Instant::now());
            left.as_secs_f64().max(0.1)
        });
        match (child_limit(), left) {
            (Some(own), Some(left)) => Some(own.min(left)),
            (own, left) => own.or(left),
        }
    }

    // ---- one step

    /// run_step(argv): (it succeeded, its --json document, or one in the failure shape).
    fn run_step(&self, argv: &[String], owned: Option<&str>) -> Result<(bool, Value), Fail> {
        let script = &argv[0];
        if stopping() {
            return Ok((
                false,
                json!({"status": "failed", "exit_code": 130, "error": {"kind": "interrupted",
                    "message": format!("interrupted before {script} started")}}),
            ));
        }
        let mut args = argv[1..].to_vec();
        let mut flags = child_args();
        if !args.iter().any(|a| a == "--json") {
            flags.push("--json".into());
        }
        let at = args.iter().position(|a| a == "--").unwrap_or(args.len());
        args.splice(at..at, flags);
        log(format!("  → {script} {}", args.join(" ")));
        let mut env = vec![(WRITE_ROOTS_ENV, self.write_roots.clone())];
        if let Some(o) = owned {
            env.push((OWNED_ENV, o.to_string()));
        }
        let name = script.as_str();
        let (code, stdout, stderr) = run_tool_within(name, &args, &env, self.step_limit());
        if self.jobs == 1 && stopping() {
            return Err(Fail::Interrupted);
        }
        if code == 124 && self.out_of_time() {
            let msg = format!("{script} was stopped: the time of --total-timeout was over");
            log(format!("    {msg}"));
            let error = json!({"kind": "timeout", "message": msg});
            return Ok((
                false,
                json!({"status": "failed", "exit_code": 124, "error": error}),
            ));
        }
        let doc: Value = serde_json::from_str(&stdout).unwrap_or(Value::Null);
        let lines = py_splitlines(stderr.trim());
        if code != 0 {
            log(format!(
                "    {}",
                lines[lines.len().saturating_sub(4)..].join("\n    ")
            ));
            if doc.is_object() {
                return Ok((false, doc));
            }
            let said = lines.last().map_or_else(
                || format!("{script} exited {code} and printed nothing"),
                |l| l.to_string(),
            );
            return Ok((
                false,
                json!({"status": "failed", "exit_code": code, "error":
                    {"reason": "step_output_unparsed", "message": shortened(&said, 300)}}),
            ));
        }
        for l in py_splitlines(&stderr) {
            if l.starts_with("warning:") {
                // a step's deprecation notice is not swallowed by a success
                log(format!("    {l}"));
            }
        }
        Ok((true, doc))
    }

    // ---- the files this process delivered

    fn own_expected(&self, src: &str, path: &str) -> Option<Value> {
        lock(&self.own).get(src)?.get(&realpath(path)).cloned()
    }

    /// owned_config(): the file a step reads under $_FFMPEG_SKILL_OWNED.
    fn owned_config(&self, src: &str, work: &str, i: usize) -> String {
        let report = path_join(work, "owned-report");
        let _ = std::fs::create_dir_all(&report);
        let mine = lock(&self.own).get(src).cloned().unwrap_or_default();
        let cfg = path_join(work, &format!("owned{i}.json"));
        let doc = json!({"replaceable": mine, "report": abspath(&report)});
        crate::runner::write_own(&cfg, &crate::compact(&doc));
        cfg
    }

    /// owned_reports() and record_own(): what the item's steps reported writing, and the file
    /// delivered at its end, are what a later pass of the same item may replace.
    fn record_own(&self, src: &str, work: &str, delivered: Option<(String, Value)>) {
        let dir = path_join(work, "owned-report");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().to_string_lossy().into_owned())
            .filter(|p| p.ends_with(".json"))
            .collect();
        names.sort();
        let mut found: Vec<(String, Value)> = vec![];
        for f in names {
            let doc: Value = std::fs::read(&f)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or(Value::Null);
            for (p, id) in doc["committed"].as_object().into_iter().flatten() {
                found.push((p.clone(), id.clone()));
            }
        }
        found.extend(delivered);
        let base = format!("{}{}", realpath(work), crate::os::SEP);
        let mine: Map<String, Value> = found
            .into_iter()
            .map(|(p, id)| (realpath(&p), id))
            .filter(|(p, id)| !p.starts_with(&base) && id.is_object())
            .collect();
        lock(&self.own).insert(src.into(), mine);
    }

    /// deliver(): an item's last written intermediate moved to its final path under the output's
    /// lock, over an existing file only with --overwrite or when it is this process's own.
    fn deliver(&self, made: &str, src: &str, out: &str) -> Result<Option<Value>, Value> {
        let exists = || {
            item_error(
                "input",
                Some("output_exists"),
                format!(
                    "refusing to overwrite existing output {}: pass --overwrite to replace it",
                    repr(out)
                ),
            )
        };
        let overwrite = st().overwrite;
        if dry() {
            if Path::new(out).exists() && !overwrite {
                return Err(exists());
            }
            log(format!(
                "  [dry-run] would deliver the last written file to {out}"
            ));
            return Ok(None);
        }
        let expected = self.own_expected(src, out);
        let _held = Lock::acquire(out).map_err(|(msg, hint, details)| {
            let mut e = item_error("input", Some("output_locked"), msg);
            e["hint"] = json!(hint);
            e["details"] = details;
            e
        })?;
        if Path::new(out).exists()
            && !overwrite
            && !(expected.is_some() && owned_identity(out) == expected)
        {
            return Err(exists());
        }
        if let Err(e) = crate::files::put(made, out) {
            return Err(item_error(
                "output",
                None,
                format!("could not deliver {made} to {out}: {}", os_error(&e, made)),
            ));
        }
        let id = owned_identity(out);
        log(format!("  delivered the last written file to {out}"));
        Ok(id)
    }

    fn watch_final(&self, src: &str, out: &str) {
        if !dry() {
            let before = owned_identity(out);
            lock(&self.watched).insert(
                src.into(),
                Watched {
                    path: out.into(),
                    before,
                },
            );
        }
    }

    // ---- one item

    /// The project recipe's project with this item's clip and output, written in its work directory.
    fn item_project(&self, src: &str, out: &str, work: &str) -> Result<String, Fail> {
        let path = py_text(&self.recipe["project"]);
        let unreadable = |msg: String| {
            Fail::Item(
                json!({"step": null, "tool": "render", "kind": "input", "reason": "recipe_project_unreadable", "message": msg}),
            )
        };
        if let Some((reason, msg, details)) = outside_refusal(&path, false) {
            return Err(Fail::Item(
                json!({"step": null, "tool": "render", "kind": "input", "reason": reason, "message": msg, "details": details}),
            ));
        }
        let mut proj = match read_json(&path) {
            Ok(p) => p,
            Err(e) => {
                return Err(unreadable(format!(
                    "recipe.project: {path} could not be read as JSON: {e}"
                )));
            }
        };
        let Some(obj) = proj.as_object_mut() else {
            return Err(unreadable(format!(
                "recipe.project: {path} is not a JSON object"
            )));
        };
        let idx = clip_index(&self.recipe).unwrap_or(0);
        match obj.entry("clips").or_insert_with(|| json!([{}])) {
            Value::Array(clips) => {
                while clips.len() <= idx {
                    clips.push(json!({}));
                }
            }
            _ => {
                return Err(unreadable(format!(
                    "recipe.project: \"clips\" of {path} is no list"
                )));
            }
        }
        let mut proj = rebase(&proj, &dirname(&realpath(&path)));
        match &mut proj["clips"][idx] {
            Value::Object(clip) => {
                clip.insert("src".into(), json!(realpath(src)));
            }
            _ => {
                return Err(unreadable(format!(
                    "recipe.project: clips[{idx}] of {path} is no object"
                )));
            }
        }
        proj["output"] = json!(realpath(out));
        let pj = path_join(work, "project.json");
        if let Err(e) = crate::files::whole_bytes(&pj, pretty(&proj).as_bytes()) {
            return Err(Fail::Storage(os_error(&e, &pj)));
        }
        Ok(pj)
    }

    /// process(src): the item's steps in turn, and its row.
    fn process(&self, src: &str, work: &str) -> Result<Row, Fail> {
        let out = self.final_of(src);
        let t0 = Instant::now();
        let track = !dry() && !st().overwrite;
        let owned = |i: usize| track.then(|| self.owned_config(src, work, i));
        let mut failure = None;
        let mut docs: Vec<(String, Value)> = vec![];
        let mut delivered = None;
        let mut cuts: Vec<&Value> = vec![];
        if has_project(&self.recipe) {
            let pj = self.item_project(src, &out, work)?;
            let cfg = owned(0);
            self.watch_final(src, &out);
            let (ok, doc) = self.run_step(&["render".into(), pj], cfg.as_deref())?;
            if ok {
                lock(&self.watched).remove(src);
            } else {
                failure = Some(step_error(0, "render", &doc));
            }
            docs.push(("render".into(), doc));
        } else {
            let steps = steps(&self.recipe);
            let mut cur = src.to_string();
            for (i, step) in steps.iter().enumerate() {
                let last = i + 1 == steps.len();
                let to = if last {
                    out.clone()
                } else {
                    path_join(work, &format!("step{i}.{}", intermediate_ext(src)))
                };
                // a step that names no {out} writes nothing: the next one reads what it read
                let writes = step_writes(step);
                let argv: Vec<String> = step
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| py_text(a).replace("{in}", &cur).replace("{out}", &to))
                    .collect();
                if last
                    && writes
                    && track
                    && self
                        .own_expected(src, &out)
                        .is_some_and(|e| owned_identity(&out) == Some(e))
                {
                    log(format!(
                        "  {} is this run's own earlier output, unchanged since: it may be replaced",
                        path_name(&out)
                    ));
                }
                let cfg = owned(i);
                let before = if last {
                    HashSet::new()
                } else {
                    work_files(work)
                };
                if last && writes {
                    self.watch_final(src, &out);
                }
                let (ok, doc) = self.run_step(&argv, cfg.as_deref())?;
                if ok {
                    lock(&self.watched).remove(src);
                }
                docs.push((path_stem(&argv[0]), doc.clone()));
                if !ok {
                    failure = Some(step_error(i, &argv[0], &doc));
                    break;
                }
                if !writes
                    && !names_output(step)
                    && let Some(own) = doc["output"].as_str().filter(|o| !o.is_empty())
                {
                    return Err(Fail::Item(wrote_without_out(
                        i,
                        &argv[0],
                        &abspath(own),
                        src,
                    )));
                }
                if writes && !last {
                    let mut lost: Vec<String> = work_files(work)
                        .difference(&before)
                        .filter(|n| **n != basename(&to))
                        .cloned()
                        .collect();
                    lost.sort();
                    if !lost.is_empty() {
                        record_skip(
                            &format!(
                                "{}: step {i} ({}) also wrote {} beside its intermediate; it is removed with the item's work directory, not delivered (only the last step's side files land beside the output)",
                                path_name(src),
                                argv[0],
                                lost.join(", ")
                            ),
                            "batch_side_file_not_delivered",
                            vec![
                                ("file", json!(src)),
                                ("step", json!(i)),
                                ("tool", json!(argv[0])),
                                ("files", json!(lost)),
                            ],
                        );
                    }
                }
                if writes {
                    cur = to;
                }
            }
            if failure.is_none() && cur != out && !writes_nothing(&self.recipe) {
                // the last step wrote nothing: what the item delivers is the last file one wrote
                match self.deliver(&cur, src, &out) {
                    Ok(id) => delivered = id.map(|id| (out.clone(), id)),
                    Err(e) => failure = Some(e),
                }
            }
            cuts = docs
                .iter()
                .zip(steps)
                .filter(|((_, d), s)| s[0] == "cut" && d.get("reencoded").is_some())
                .map(|((_, d), _)| d)
                .collect();
            // a cut that failed says nothing about how it was made
            cuts.retain(|d| d["status"] != "failed");
        }
        let ok = failure.is_none();
        if ok && track {
            self.record_own(src, work, delivered);
        }
        let mut row = self.row(src);
        row["ok"] = json!(ok);
        row["seconds"] = json!(round_to(t0.elapsed().as_secs_f64(), 1));
        if let Some(f) = failure {
            row["error"] = f;
        }
        let mut unverified = vec![];
        if ok {
            for (idx, (name, doc)) in docs.iter().enumerate() {
                if !doc.is_object() || doc["verified"] == true {
                    continue;
                }
                let failed: Vec<String> = doc["verification"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|v| v.is_object() && !truthy(&v["ok"]))
                    .map(|v| {
                        let step = py_text(&v["step"]);
                        if truthy(&v["stage"]) {
                            format!("{step} ({})", py_text(&v["stage"]))
                        } else {
                            step
                        }
                    })
                    .collect();
                unverified.push(json!({"step": idx, "tool": name, "failed": failed}));
            }
        }
        row["verified"] = json!(ok && !dry() && !docs.is_empty() && unverified.is_empty());
        if docs.iter().any(|(_, d)| d["preview"] == true) {
            row["preview"] = json!(true);
        }
        if !unverified.is_empty() && !dry() {
            row["unverified"] = json!(unverified);
        }
        let mut diag = Map::new();
        for (name, doc) in &docs {
            for (bucket, entries) in doc["diagnostics"].as_object().into_iter().flatten() {
                let list = diag.entry(bucket.clone()).or_insert_with(|| json!([]));
                for e in entries.as_array().into_iter().flatten() {
                    if e.is_object() {
                        let mut e = e.clone();
                        e["step"] = json!(name);
                        list.as_array_mut().unwrap().push(e);
                    }
                }
            }
        }
        if !diag.is_empty() {
            row["diagnostics"] = Value::Object(diag);
        }
        if !cuts.is_empty() {
            let reasons = |d: &Value, key: &str| -> Vec<Value> {
                d[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r.is_string())
                    .cloned()
                    .collect()
            };
            row["cut_reencoded"] = cuts
                .iter()
                .map(|d| json!(truthy(&d["reencoded"])))
                .collect();
            row["cut_reencode_reasons"] = cuts
                .iter()
                .flat_map(|d| reasons(d, "reencode_reason"))
                .collect();
            if dry() {
                row["cut_possible_reencode_reason"] = cuts
                    .iter()
                    .map(|d| Value::Array(reasons(d, "possible_reencode_reason")))
                    .collect();
            }
        }
        encoder_report(&mut row, &docs);
        Ok(row)
    }

    /// run_item(): process() in a work directory of the item's own, removed however it ends.
    fn run_item(&self, i: usize, src: &str) -> Result<Row, Fail> {
        if !dry() {
            // a real run that started an item keeps the folders it made
            st().rmdirs.clear();
        }
        let work = make_dir_in(&abspath(&self.work), &format!("{i}-"))
            .map_err(|e| Fail::Storage(os_error(&e, &self.work)))?;
        let done = self.process(src, &work);
        let _ = std::fs::remove_dir_all(&work);
        done
    }

    // ---- the cache

    fn item_key(&self, src: &str) -> Option<String> {
        let per = item_side_inputs_key(&self.recipe, src).ok()?;
        let key = file_key(src).ok()?;
        Some(self.key_of(&key, &per, &self.pass_key()))
    }

    fn pass_key(&self) -> String {
        format!(
            "{}{}{}{}",
            recipe_key(&self.recipe),
            gpu::cache_word(),
            side_inputs_key(&self.recipe),
            // a rough preview is not the finished file
            if st().fast { ":fast" } else { "" }
        )
    }

    fn key_of(&self, file: &str, per: &str, pass: &str) -> String {
        if per.is_empty() {
            format!("{file}:{pass}")
        } else {
            format!("{file}:{pass}:{per}")
        }
    }

    // ---- the same batch, run by several at the same time

    /// Whether this run makes the item: every item is made once, by whichever run comes to it first.
    fn turn(&self, key: Option<&str>) -> Turn {
        let Some(key) = key.filter(|_| !dry()) else {
            return Turn::Mine(None);
        };
        let work = &crate::py::sha256_hex(key.as_bytes())[..24];
        let Some(mine) = Lock::if_free(&path_join(&self.outdir, work)) else {
            return Turn::Theirs;
        };
        if !self.force {
            self.read_again(&mut lock(&self.cache));
            let made = lock(&self.cache).get(key).cloned();
            if let Some(row) = made.filter(Value::is_object)
                && cached_output_changed(&row, &self.recipe).is_none()
            {
                return Turn::Made(served(row));
            }
        }
        Turn::Mine(Some(mine))
    }

    /// The record as it is now: other runs write into it too.
    fn read_again(&self, cache: &mut Map<String, Value>) {
        let read = std::fs::read(&self.cache_path).ok();
        let read = read.and_then(|t| serde_json::from_slice::<Value>(&t).ok());
        if let Some(Value::Object(now)) = read {
            *cache = now;
        }
    }

    fn store(&self, key: Option<&str>, row: &Row) {
        let Some(key) = key else { return };
        if row["ok"] != true || dry() {
            return;
        }
        let src = py_text(&row["file"]);
        if self.item_key(&src).as_deref() != Some(key) {
            record_skip(
                &format!(
                    "{}: its source or a side input changed while it was processed, so its output is not cached (the next run makes it again)",
                    path_name(&src)
                ),
                "batch_cache_inputs_changed",
                vec![("file", json!(src))],
            );
            return;
        }
        let writes = truthy(&row["output"]) && row["written"] != false;
        let _turn = Lock::wait(&self.cache_path, || false, || ());
        let mut cache = lock(&self.cache);
        self.read_again(&mut cache);
        if writes {
            // an entry under another key that names this file describes bytes that are gone
            let stale: Vec<String> = cache
                .iter()
                .filter(|(k, v)| *k != key && v.is_object() && v["output"] == row["output"])
                .map(|(k, _)| k.clone())
                .collect();
            for k in stale {
                cache.shift_remove(&k);
            }
        }
        let mut entry = row.clone();
        entry["output_identity"] = if writes {
            output_identity(&py_text(&row["output"]))
        } else {
            Value::Null
        };
        entry["output_checked"] = json!(true);
        cache.insert(key.into(), entry);
        let text = pretty(&Value::Object(cache.clone()));
        if let Err(e) = crate::files::whole_bytes(&self.cache_path, text.as_bytes()) {
            let why = os_error(&e, &self.cache_path);
            die_with(
                "output",
                format!("the record of what is done cannot be kept: {why}"),
                DieOpts::default(),
            );
        }
    }

    // ---- the rows of items that did not finish

    fn failed_row(&self, src: &str, f: &Fail) -> Row {
        let error = match f {
            Fail::Item(e) => e.clone(),
            Fail::Storage(why) => {
                let said = format!("the item's own files cannot be kept: {why}");
                json!({"step": null, "tool": null, "kind": "output", "message": shortened(&said, 300)})
            }
            Fail::Interrupted => json!({"step": null, "tool": null, "kind": "interrupted"}),
        };
        log(format!("    failed: {}", py_text(&error["message"])));
        self.row_with(
            src,
            json!({"ok": false, "verified": false, "seconds": 0.0, "error": error}),
        )
    }

    fn row_with(&self, src: &str, more: Value) -> Row {
        let mut row = self.row(src);
        for (k, v) in more.as_object().into_iter().flatten() {
            row[k] = v.clone();
        }
        row
    }

    fn skipped_row(&self, src: &str, why: &str) -> Row {
        self.row_with(
            src,
            json!({"ok": false, "verified": false, "seconds": 0.0, "skipped": why}),
        )
    }

    fn timed_out_row(&mut self, src: &str) -> Row {
        self.timed_out = true;
        self.row_with(
            src,
            json!({"ok": false, "seconds": 0.0, "skipped": "timeout"}),
        )
    }

    fn interrupted_row(&self, src: &str, started: bool, r: Option<Row>) -> Row {
        let mut row = r.unwrap_or_else(|| self.row_with(src, json!({"seconds": 0.0})));
        row["ok"] = json!(false);
        row["verified"] = json!(false);
        if !started {
            row["skipped"] = json!("interrupted");
            return row;
        }
        row["interrupted"] = json!(true);
        let watched = lock(&self.watched).remove(src);
        if let Some(w) = watched {
            let now = owned_identity(&w.path);
            if now.is_some() && now != w.before {
                row["kept"] = json!(w.path);
            }
        }
        if row.get("error").is_none() {
            row["error"] = json!({"step": null, "tool": null, "kind": "interrupted",
                "message": "interrupted while this item was running; its running step was stopped"});
        }
        row
    }

    // ---- one pass over the folder

    /// The sources that changed since the last poll of a --watch: still being written.
    fn settle_poll(&self, files: &[String]) -> HashSet<String> {
        let mut unsettled = HashSet::new();
        let Some(every) = self.watch else {
            return unsettled;
        };
        let mut seen = lock(&self.last_seen);
        let mut current = HashMap::new();
        for src in files {
            let Ok(m) = std::fs::metadata(src) else {
                continue;
            };
            let at = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let sig = (m.len(), at);
            current.insert(src.clone(), sig);
            let age = match SystemTime::now().duration_since(at) {
                Ok(d) => d.as_secs_f64(),
                Err(e) => -e.duration().as_secs_f64(),
            };
            let moving = match seen.get(src) {
                Some(before) => *before != sig,
                None => age < every,
            };
            if moving {
                unsettled.insert(src.clone());
            }
        }
        *seen = current;
        unsettled
    }

    fn refuse_collisions(&self, files: &[String]) {
        if writes_nothing(&self.recipe) {
            return;
        }
        let fold = |p: String| p.to_lowercase().replace('ß', "ss");
        let mut by_final: Vec<(String, Vec<&String>)> = vec![];
        for src in files {
            let key = fold(self.final_of(src));
            match by_final.iter_mut().find(|(k, _)| *k == key) {
                Some((_, l)) => l.push(src),
                None => by_final.push((key, vec![src])),
            }
        }
        by_final.retain(|(_, l)| l.len() > 1);
        if !by_final.is_empty() {
            let detail: Vec<String> = by_final
                .iter()
                .map(|(_, srcs)| {
                    let mut finals: Vec<String> =
                        srcs.iter().map(|s| path_name(&self.final_of(s))).collect();
                    finals.sort();
                    finals.dedup();
                    let names: Vec<String> = srcs.iter().map(|s| path_name(s)).collect();
                    format!("{} <- {}", finals.join(" / "), names.join(", "))
                })
                .collect();
            die(format!(
                "{} output filename collision(s) in this batch (names that differ only in case are one file on macOS and Windows) -- rename the sources, or add a distinguishing \"suffix\"/\"ext\" per run, or split into separate globs: {}",
                by_final.len(),
                detail.join("; ")
            ));
        }
        let inputs: HashSet<String> = files.iter().map(|p| fold(realpath(p))).collect();
        let hits: Vec<String> = files
            .iter()
            .filter(|s| inputs.contains(&fold(realpath(&self.final_of(s)))))
            .map(|s| path_name(s))
            .collect();
        if !hits.is_empty() {
            die(format!(
                "{} final output path(s) would replace a batch input ({}); the output_dir is the input folder -- set a different \"output_dir\" or a non-empty \"suffix\"",
                hits.len(),
                hits.join(", ")
            ));
        }
    }

    fn one_pass(&mut self, folder: &str) -> Vec<Row> {
        let glob = self.recipe["glob"]
            .as_str()
            .filter(|g| !g.is_empty())
            .unwrap_or("*")
            .to_string();
        let (files, left) = scan(folder, &glob, &self.outdir);
        let named = self.recipe["glob"].as_str().is_some_and(|g| !g.is_empty());
        if named && !files.is_empty() && !left.is_empty() && !self.said_left {
            self.said_left = true;
            note(format!(
                "{} file(s) that the recipe's glob {} matches were left out, not named as video or sound: {}{}",
                left.len(),
                repr(&glob),
                left[..left.len().min(5)].join(", "),
                if left.len() > 5 { ", ..." } else { "" }
            ));
        }
        if files.is_empty() && !self.said_empty {
            self.said_empty = true;
            note(format!(
                "no media file in {folder} matches the recipe's glob {} (matched without regard to case); nothing was processed",
                repr(&glob)
            ));
        }
        self.refuse_collisions(&files);
        let mut slots: Vec<Option<Row>> = vec![None; files.len()];
        let mut pending: VecDeque<(usize, String, Option<String>)> = VecDeque::new();
        let mut missed: HashMap<usize, Value> = HashMap::new();
        let pass = self.pass_key();
        let polled = self.settle_poll(&files);
        for (i, src) in files.iter().enumerate() {
            let name = path_name(src);
            if polled.contains(src) {
                info(&format!(
                    "skip (still being written) {name}: it changed since the last poll"
                ));
                slots[i] = Some(self.skipped_row(src, "settling"));
                continue;
            }
            let Ok(file) = file_key(src) else {
                // gone since the folder was read: its own steps say so
                pending.push_back((i, src.clone(), None));
                continue;
            };
            let per = match item_side_inputs_key(&self.recipe, src) {
                Ok(p) => p,
                Err(why) => {
                    // nothing can say the cached output still matches its side input
                    info(&format!("{name}: {}", py_text(&why["message"])));
                    missed.insert(i, why);
                    pending.push_back((i, src.clone(), None));
                    continue;
                }
            };
            let key = self.key_of(&file, &per, &pass);
            let hit = lock(&self.cache).get(&key).cloned();
            if let Some(hit) = hit.filter(Value::is_object)
                && !self.force
            {
                let Some(why) = cached_output_changed(&hit, &self.recipe) else {
                    info(&format!("skip (cached) {name}"));
                    slots[i] = Some(served(hit));
                    continue;
                };
                let msg = format!(
                    "{name}: the cached output {} is not served ({}); the item runs again",
                    py_text(&hit["output"]),
                    py_text(&why["message"])
                );
                let code = match why["reason"].as_str() {
                    Some("output_changed") => Some("batch_cache_output_changed"),
                    Some("entry_unverifiable") => Some("batch_cache_entry_unverifiable"),
                    _ => None,
                };
                if let Some(code) = code {
                    let mut data = vec![("file", json!(src))];
                    for k in ["output", "expected", "actual"] {
                        if let Some(v) = why.get(k) {
                            data.push((k, v.clone()));
                        }
                    }
                    warn(&msg, code, data);
                }
                missed.insert(i, why);
            }
            pending.push_back((i, src.clone(), Some(key)));
        }
        let with_miss = |i: usize, mut r: Row| {
            if let Some(why) = missed.get(&i) {
                let mut w = why.clone();
                w.as_object_mut().unwrap().shift_remove("message");
                r["cache_miss"] = w;
            }
            r
        };
        let refusal = |r: &Row| r["error"]["reason"] == WITHOUT_OUT;
        // how many of those that are left another run is at, one after the other
        let mut theirs = 0;
        if self.jobs == 1 || pending.len() < 2 {
            let alone = std::mem::replace(&mut self.jobs, 1);
            while let Some((i, src, key)) = pending.pop_front() {
                if stopping() {
                    self.interrupted = true;
                    slots[i] = Some(self.interrupted_row(&src, false, None));
                    continue;
                }
                if self.out_of_time() {
                    slots[i] = Some(self.timed_out_row(&src));
                    continue;
                }
                let _mine = match self.turn(key.as_deref()) {
                    Turn::Mine(turn) => turn,
                    Turn::Made(row) => {
                        info(&made_elsewhere(&src));
                        slots[i] = Some(row);
                        theirs = 0;
                        continue;
                    }
                    Turn::Theirs => {
                        pending.push_back((i, src, key));
                        theirs += 1;
                        if theirs >= pending.len() {
                            std::thread::sleep(MOMENT);
                            theirs = 0;
                        }
                        continue;
                    }
                };
                theirs = 0;
                info(&format!("=== {}", path_name(&src)));
                match self.run_item(i, &src) {
                    Err(Fail::Interrupted) => {
                        self.interrupted = true;
                        slots[i] = Some(self.interrupted_row(&src, true, None));
                        for (j, later, _) in &pending {
                            slots[*j] = Some(self.interrupted_row(later, false, None));
                        }
                        break;
                    }
                    Err(f) => {
                        let row = with_miss(i, self.failed_row(&src, &f));
                        let ends = refusal(&row);
                        slots[i] = Some(row);
                        if ends {
                            self.refused = true;
                            for (j, later, _) in &pending {
                                slots[*j] = Some(self.skipped_row(later, "recipe_refused"));
                            }
                            break;
                        }
                    }
                    Ok(r) => {
                        let r = with_miss(i, r);
                        self.store(key.as_deref(), &r);
                        slots[i] = Some(r);
                    }
                }
            }
            self.jobs = alone;
            return slots.into_iter().flatten().collect();
        }
        let mut lines: HashMap<usize, Vec<String>> = HashMap::new();
        let mut flying: HashMap<usize, String> = HashMap::new();
        let mut unfinished: Vec<(usize, Option<Row>)> = vec![];
        let (mut refused, mut interrupted) = (false, false);
        {
            let this = &*self;
            let (tx, rx) = mpsc::channel::<(usize, Done)>();
            std::thread::scope(|pool| {
                // never more than `jobs` in flight, so the shared time limit can stop the rest
                while !pending.is_empty() || !flying.is_empty() {
                    theirs = 0;
                    while flying.len() < this.jobs
                        && !refused
                        && !interrupted
                        && !this.out_of_time()
                        && theirs < pending.len()
                        && let Some((i, src, key)) = pending.pop_front()
                    {
                        let mine = match this.turn(key.as_deref()) {
                            Turn::Mine(turn) => turn,
                            Turn::Made(row) => {
                                lines.insert(i, vec![made_elsewhere(&src)]);
                                slots[i] = Some(row);
                                continue;
                            }
                            Turn::Theirs => {
                                pending.push_back((i, src, key));
                                theirs += 1;
                                continue;
                            }
                        };
                        flying.insert(i, src.clone());
                        let tx = tx.clone();
                        pool.spawn(move || {
                            LINES.with(|l| {
                                *l.borrow_mut() = Some(vec![format!("=== {}", path_name(&src))])
                            });
                            let r = this.run_item(i, &src);
                            if let Ok(r) = &r
                                && !stopping()
                            {
                                this.store(key.as_deref(), r);
                            }
                            drop(mine);
                            let said = LINES.with(|l| l.borrow_mut().take()).unwrap_or_default();
                            let _ = tx.send((i, (r, said)));
                        });
                    }
                    if flying.is_empty() && (theirs == 0 || pending.is_empty()) {
                        break;
                    }
                    let got = rx.recv_timeout(Duration::from_millis(50));
                    if !interrupted && stopping() {
                        interrupted = true;
                        info("interrupted: reporting what had already finished");
                    }
                    let Ok((i, (r, said))) = got else { continue };
                    let src = flying.remove(&i).unwrap_or_default();
                    if interrupted {
                        if r.is_ok() {
                            lines.insert(i, said);
                        }
                        unfinished.push((i, r.ok().map(|r| with_miss(i, r))));
                        continue;
                    }
                    let row = match r {
                        Ok(r) => {
                            lines.insert(i, said);
                            with_miss(i, r)
                        }
                        Err(f) => {
                            let row = this.failed_row(&src, &f);
                            lines.insert(
                                i,
                                vec![
                                    format!("=== {}", path_name(&src)),
                                    format!("    failed: {}", raised_text(&f)),
                                ],
                            );
                            row
                        }
                    };
                    refused |= refusal(&row);
                    slots[i] = Some(row);
                }
            });
        }
        self.refused |= refused;
        self.interrupted |= interrupted;
        for (i, r) in unfinished {
            slots[i] = Some(match r {
                Some(r) if r["ok"] == true => r,
                r => self.interrupted_row(&files[i], true, r),
            });
        }
        for (i, src, _) in pending {
            slots[i] = Some(if interrupted {
                self.interrupted_row(&src, false, None)
            } else if refused {
                self.skipped_row(&src, "recipe_refused")
            } else {
                self.timed_out_row(&src)
            });
        }
        for i in 0..files.len() {
            for l in lines.remove(&i).unwrap_or_default() {
                info(&l);
            }
        }
        slots.into_iter().flatten().collect()
    }
}

/// How long to wait before asking again whether another run is done.
const MOMENT: Duration = Duration::from_millis(200);

fn made_elsewhere(src: &str) -> String {
    format!("{}: made by another run of this batch", path_name(src))
}

/// The row of an item that was made before.
fn served(mut row: Row) -> Row {
    if let Some(o) = row.as_object_mut() {
        o.shift_remove("output_identity");
        o.shift_remove("output_checked");
        o.insert("cached".into(), json!(true));
    }
    row
}

/// str(exc) of what a worker raised.
fn raised_text(f: &Fail) -> String {
    match f {
        Fail::Item(e) => py_text(&e["message"]),
        Fail::Storage(why) => why.clone(),
        Fail::Interrupted => String::new(),
    }
}

/// wrote_without_out(): the error of a step that reports an output file while naming no {out}.
fn wrote_without_out(i: usize, tool: &str, path: &str, src: &str) -> Value {
    let written = !dry() && Path::new(path).is_file();
    let after = if written {
        format!(
            "this run wrote {path} for {} before stopping and left it there; no later item ran",
            path_name(src)
        )
    } else if dry() {
        "nothing was written (dry run)".into()
    } else {
        "nothing was written".into()
    };
    json!({"step": i, "tool": tool, "kind": "input", "reason": WITHOUT_OUT,
        "message": format!("step {i} ({tool}) names no {{out}} but writes {path}, its own default output: the next step does not read it and the batch does not deliver it; {after}"),
        "hint": format!("give step {i} \"-o\", \"{{out}}\" so its file is the one the next step reads and the batch delivers"),
        "details": {"step": i, "tool": tool, "file": path, "written": written}})
}

fn cpu_count() -> i128 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as i128)
}

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["--recipe"], "recipe", Ty::Str, "", Val::None),
        opt(&["--force"], "force", Ty::Flag, "", Val::Bool(false)),
        opt(&["--watch"], "watch", Ty::Seconds, "", Val::None),
        opt(&["--jobs"], "jobs", Ty::Str, "", Val::Str("1".into())),
        opt(&["--work"], "work", Ty::Str, "", Val::None),
        opt(
            &["--total-timeout"],
            "total_timeout",
            Ty::Seconds,
            "end the whole batch after this time: a step that runs is stopped, and what has not begun is left (default: no limit; --timeout is for one FFmpeg run, as in every tool)",
            Val::None,
        ),
    ];
    o.extend(
        common(0)
            .into_iter()
            .filter(|x| x.dest != "codec" && x.dest != "quality"),
    );
    o
}

fn make_dirs(outdir: &str, work: &str) {
    let mut created: Vec<String> = [outdir, work]
        .iter()
        .filter(|d| !Path::new(d).exists())
        .map(|d| d.to_string())
        .collect();
    created.sort_by_key(|d| std::cmp::Reverse(d.len()));
    for d in [outdir, work] {
        crate::runner::make_folder(d);
    }
    // removed again, if they are still empty, by a run that starts no item
    st().rmdirs = created;
}

fn read_cache(path: &str, outdir: &str) -> Map<String, Value> {
    if !Path::new(path).exists() {
        return Map::new();
    }
    let read = std::fs::read(path)
        .map_err(|e| os_error(&e, path))
        .and_then(|b| {
            let text = utf8(b)?;
            if text.starts_with('\u{feff}') {
                return Err(
                    "Unexpected UTF-8 BOM (decode using utf-8-sig): line 1 column 1 (char 0)"
                        .into(),
                );
            }
            match parse_json(&text) {
                Ok(Value::Object(o)) => Ok(o),
                Ok(_) => Err("not a JSON object".into()),
                Err(e) => Err(e),
            }
        });
    match read {
        Ok(o) => o,
        Err(e) => {
            let size = std::fs::metadata(path).ok().map(|m| m.len());
            warn(
                &format!(
                    "the batch cache {path} could not be read ({e}); starting with an empty cache, so every item runs again"
                ),
                "batch_cache_reset",
                vec![
                    ("path", json!(path)),
                    ("size", json!(size)),
                    ("error", json!(e)),
                ],
            );
            audit(
                "batch_cache_reset",
                json!({"path": path, "size": size, "error": e}),
                Some(&path_join(outdir, ".ffskill-audit.jsonl")),
                None,
            );
            Map::new()
        }
    }
}

/// The counts of cut.py's calls over every item, said and returned: (cut_stream_copy,
/// cut_reencode_reasons), both null when no cut ran.
fn cut_summary(results: &[Row]) -> (Value, Value) {
    let calls = |rows: &mut dyn Iterator<Item = &Row>| -> Vec<bool> {
        rows.flat_map(|r| r["cut_reencoded"].as_array().cloned().unwrap_or_default())
            .map(|x| truthy(&x))
            .collect()
    };
    let all = calls(&mut results.iter());
    if all.is_empty() {
        return (Value::Null, Value::Null);
    }
    let copied = all.iter().filter(|r| !**r).count();
    let summary = json!({"calls": all.len(), "stream_copy": copied, "reencoded": all.len() - copied,
        "stream_copy_rate": round_to(copied as f64 / all.len() as f64, 3)});
    let mut reasons = Map::new();
    let mut add = |k: &str, n: i64| {
        let had = reasons.get(k).and_then(Value::as_i64).unwrap_or(0);
        reasons.insert(k.into(), json!(had + n));
    };
    for r in results {
        if r.get("cut_reencode_reasons").is_none() {
            // a row an earlier version stored: which calls re-encoded, not why
            let n = calls(&mut std::iter::once(r))
                .iter()
                .filter(|x| **x)
                .count();
            if n > 0 {
                add("unknown", n as i64);
            }
        }
        for why in r["cut_reencode_reasons"].as_array().into_iter().flatten() {
            add(&py_text(why), 1);
        }
    }
    let why = if reasons.is_empty() {
        String::new()
    } else {
        let said: Vec<String> = reasons.iter().map(|(k, v)| format!("{k} x{v}")).collect();
        format!(" (reencode_reason: {})", said.join(", "))
    };
    let percent = |a: usize, b: usize| format!("{:.0}%", a as f64 / b as f64 * 100.0);
    if dry() {
        let is_cached = |r: &&Row| truthy(&r["cached"]);
        let planned = calls(&mut results.iter().filter(|r| !is_cached(r)));
        let stored = calls(&mut results.iter().filter(is_cached));
        let mut parts = vec![];
        if !planned.is_empty() {
            let c = planned.iter().filter(|r| !**r).count();
            parts.push(format!(
                "{c}/{} call(s) planned as a lossless stream copy ({}), which a real run may still re-encode (each planned row's cut_possible_reencode_reason); {} planned to re-encode a range or its --segments join",
                planned.len(),
                percent(c, planned.len()),
                planned.len() - c
            ));
        }
        if !stored.is_empty() {
            let c = stored.iter().filter(|r| !**r).count();
            parts.push(format!(
                "{} call(s) in rows a real run serves from the cache (cached: true), as the run that stored them measured: {c} stayed lossless stream-copy, {} re-encoded",
                stored.len(),
                stored.len() - c
            ));
        }
        info(&format!("cut: {}{why}", parts.join("; ")));
    } else {
        info(&format!(
            "cut: {copied}/{} call(s) stayed fully lossless stream-copy ({}), {} re-encoded a range or its --segments join{why}",
            all.len(),
            percent(copied, all.len()),
            all.len() - copied
        ));
    }
    (summary, Value::Object(reasons))
}

pub fn main() {
    let opts = options();
    let mut a = parse_named(TOOL, &opts, "folder", &["recipe"]);
    apply_common(TOOL, &opts, &mut a);
    signals::report_instead();
    let started = Instant::now();
    let folder = realpath(&a.input);
    if !Path::new(&folder).is_dir() {
        die(format!("not a folder: {folder}"));
    }
    let mut recipe = read(&a.str("recipe").unwrap_or_default());
    if !has_project(&recipe) {
        if steps(&recipe).is_empty() {
            die("recipe needs steps or project");
        }
        for i in 0..steps(&recipe).len() {
            let step = &recipe["steps"][i];
            // a recipe written for 4.x says cut.py
            let name = step[0].as_str().map(|n| n.trim_end_matches(".py"));
            let known = name.filter(|n| *n == "render" || TOOLS.contains(n));
            if let Some(n) = known.map(String::from) {
                recipe["steps"][i][0] = json!(n);
            } else {
                die(format!(
                    "recipe step names no tool of ffmpeg-skill: {} (a tool's name, like 'silence')",
                    crate::fitting::json_said(&step[0])
                ));
            }
        }
        if writes_nothing(&recipe) {
            note(
                "no recipe step names {out}: the steps only read each file, so no output is written (each row says written: false; its output path is not created)",
            );
        }
    }
    let named = recipe["output_dir"].as_str().filter(|d| !d.is_empty());
    let outdir = realpath(&path_join(&folder, named.unwrap_or("out")));
    if outdir == folder {
        die(format!(
            "output_dir {} is the input folder {folder}: its outputs would mix with or replace the batch inputs -- set an \"output_dir\" outside it (the default is out/)",
            crate::fitting::json_repr(&recipe["output_dir"])
        ));
    }
    let work = match a.str("work").filter(|w| !w.is_empty()) {
        Some(w) => path_str(&w),
        None => path_join(&outdir, ".work"),
    };
    for d in [&outdir, &work] {
        refuse_output_outside(&as_file(d));
    }
    let mut groups = batch_groups();
    groups.push(vec![folder.clone(), outdir.clone(), realpath(&work)]);
    make_dirs(&outdir, &work);
    let force = a.flag("force");
    let cache_path = path_join(&outdir, ".ffskill_cache.json");
    let cache = if force {
        Map::new()
    } else {
        read_cache(&cache_path, &outdir)
    };
    let cpus = cpu_count();
    let asked = a.str("jobs").unwrap_or_default();
    let requested = if asked.to_lowercase() == "auto" {
        cpus.min(4)
    } else {
        let Some(n) = crate::state::parse_py_int(&asked) else {
            die(format!(
                "--jobs {}: a whole number, or 'auto'",
                repr(&asked)
            ))
        };
        if n < 1 {
            die("--jobs must be at least 1");
        }
        n
    };
    let jobs = requested.min(cpus).clamp(1, JOBS_CAP);
    if jobs != requested {
        info(&format!(
            "--jobs {requested} capped to {jobs} (min of the request, {cpus} CPU(s) and the {JOBS_CAP}-job ceiling): each item is already a multi-threaded encode"
        ));
    }
    let total_limit = a.float("total_timeout").filter(|t| *t > 0.0);
    let watch = a.get("watch").num().filter(|w| *w != 0.0);
    if watch.is_some_and(|w| w < 0.0) {
        die(format!(
            "--watch must be 0 or more seconds, got {}",
            g(watch.unwrap_or(0.0))
        ));
    }
    let mut b = Batch {
        recipe,
        outdir,
        work,
        total_limit,
        deadline: total_limit.map(|t| Instant::now() + Duration::from_secs_f64(t)),
        write_roots: crate::compact(&json!(groups)),
        jobs: jobs as usize,
        force,
        watch,
        cache_path,
        cache: Mutex::new(cache),
        own: Mutex::default(),
        watched: Mutex::default(),
        last_seen: Mutex::default(),
        timed_out: false,
        interrupted: false,
        refused: false,
        said_empty: false,
        said_left: false,
    };
    let mut results = b.one_pass(&folder);
    if let Some(every) = watch
        && !b.refused
        && !b.interrupted
    {
        info(&format!(
            "watching {folder} every {}s (Ctrl-C to stop)",
            g(every)
        ));
        loop {
            let until = Instant::now() + Duration::from_secs_f64(every);
            while !stopping() && Instant::now() < until {
                std::thread::sleep(
                    Duration::from_millis(20).min(until.saturating_duration_since(Instant::now())),
                );
            }
            if stopping() {
                signals::clear();
                info("watch stopped");
                break;
            }
            results = b.one_pass(&folder);
            if b.interrupted || b.refused {
                break;
            }
        }
    }
    report(b, results, jobs, requested, started);
    remove_temp_dirs();
}

/// One file's line for a reader: what it became, or why it became nothing.
fn line_of(r: &Row) -> String {
    let file = py_text(&r["file"]);
    if truthy(&r["ok"]) {
        let cached = if truthy(&r["cached"]) {
            " (cached)"
        } else {
            ""
        };
        return match r["written"] == false || !truthy(&r["output"]) {
            true => format!("OK   {file} (no output: the steps only read it){cached}"),
            false => format!("OK   {file} -> {}{cached}", py_text(&r["output"])),
        };
    }
    if truthy(&r["skipped"]) {
        return format!("LEFT {file} ({})", py_text(&r["skipped"]));
    }
    let said = py_text(&r["error"]["message"]);
    let said = said.lines().next().unwrap_or("");
    format!("FAIL {file}: {}", shortened(said, 200))
}

fn report(b: Batch, results: Vec<Row>, jobs: i128, requested: i128, started: Instant) {
    for r in &results {
        st().gpu.absorb(&path_name(&py_text(&r["file"])), r);
    }
    let done = results.iter().filter(|r| r["ok"] == true).count();
    let total = results.len();
    info(&format!(
        "{done}/{total} processed, {} from cache",
        results.iter().filter(|r| truthy(&r["cached"])).count()
    ));
    if !st().json {
        for r in &results {
            println!("{}", line_of(r));
        }
    }
    // a row names the file it wrote, and no file that is not there
    let told: Vec<Row> = results
        .iter()
        .map(|r| {
            let mut row = r.clone();
            if r["ok"] != true || r["written"] == false {
                row["output"] = Value::Null;
            }
            row
        })
        .collect();
    let counts = |more: bool| {
        let mut e: Vec<(String, Value)> = vec![
            ("output".into(), Value::Null),
            ("dry_run".into(), json!(dry())),
            ("results".into(), json!(told)),
            ("processed".into(), json!(done)),
            ("total".into(), json!(total)),
        ];
        if more {
            e.push(("jobs".into(), json!(jobs as i64)));
            // the largest a document can hold says enough of a number past it
            let requested = i64::try_from(requested).unwrap_or(i64::MAX);
            e.push(("jobs_requested".into(), json!(requested)));
        }
        e
    };
    let first = |names: &[String]| {
        format!(
            "{}{}",
            names[..names.len().min(5)].join(", "),
            if names.len() > 5 { " ..." } else { "" }
        )
    };
    if b.interrupted {
        let stopped = results.iter().filter(|r| truthy(&r["interrupted"])).count();
        let waiting = results
            .iter()
            .filter(|r| r["skipped"] == "interrupted")
            .count();
        let kept: Vec<String> = results
            .iter()
            .filter(|r| truthy(&r["kept"]))
            .map(|r| py_text(&r["kept"]))
            .collect();
        let left = match kept.len() {
            0 => String::new(),
            n => format!(
                ", and {} {} kept, unverified",
                kept.join(", "),
                if n == 1 {
                    "was written by a step that was stopped and is"
                } else {
                    "were written by steps that were stopped and are"
                }
            ),
        };
        let mut extra = counts(true);
        extra.push(("timed_out".into(), json!(b.timed_out)));
        die_with(
            "interrupted",
            format!(
                "interrupted after {done} of {total} item(s): {stopped} stopped while running and {waiting} not started; the finished outputs are kept{left}"
            ),
            DieOpts {
                code: Some(128 + signals::pending()),
                extra,
                ..Default::default()
            },
        );
    }
    if b.refused {
        let rows: Vec<&Row> = results
            .iter()
            .filter(|r| r["error"]["reason"] == WITHOUT_OUT)
            .collect();
        let error = &rows[0]["error"];
        let files: Vec<&Value> = rows
            .iter()
            .map(|r| &r["error"]["details"]["file"])
            .collect();
        let written: Vec<&Value> = rows
            .iter()
            .filter(|r| truthy(&r["error"]["details"]["written"]))
            .map(|r| &r["error"]["details"]["file"])
            .collect();
        let waiting = results
            .iter()
            .filter(|r| r["skipped"] == "recipe_refused")
            .count();
        let mut msg = py_text(&error["message"]);
        if written.len() > 1 {
            let names: Vec<String> = written.iter().map(|f| py_text(f)).collect();
            msg.push_str(&format!(
                " ({} items in flight wrote one each: {})",
                rows.len(),
                names.join(", ")
            ));
        }
        if waiting > 0 {
            msg.push_str(&format!("; {waiting} item(s) not started"));
        }
        let mut details = error["details"].clone();
        details["files"] = json!(files);
        details["written_files"] = json!(written);
        details["not_started"] = json!(waiting);
        die_with(
            "input",
            msg,
            DieOpts {
                hint: error["hint"].as_str().map(str::to_string),
                reason: Some(WITHOUT_OUT.into()),
                details: Some(details),
                extra: counts(false),
                ..Default::default()
            },
        );
    }
    if b.timed_out {
        let late: Vec<String> = results
            .iter()
            .filter(|r| r["skipped"] == "timeout")
            .map(|r| basename(&py_text(&r["file"])))
            .collect();
        let mut extra = counts(true);
        extra.push(("timed_out".into(), json!(true)));
        die_with(
            "timeout",
            format!(
                "the {} s of --total-timeout were over with {} item(s) not started: {}; raise it, or split the folder",
                g(b.total_limit.unwrap_or(0.0)),
                late.len(),
                first(&late)
            ),
            DieOpts {
                code: Some(124),
                extra,
                ..Default::default()
            },
        );
    }
    if done != total {
        let failed: Vec<String> = results
            .iter()
            .filter(|r| !truthy(&r["ok"]))
            .map(|r| py_text(&r["file"]))
            .collect();
        let settling = results
            .iter()
            .filter(|r| r["skipped"] == "settling")
            .count();
        let more = if settling > 0 {
            format!(
                " ({settling} of them still being written when the watch stopped, skipped: settling, not processed)"
            )
        } else {
            String::new()
        };
        die_with(
            "verification",
            format!(
                "{} of {total} items failed: {}{more}",
                total - done,
                first(&failed)
            ),
            DieOpts {
                extra: counts(false),
                ..Default::default()
            },
        );
    }
    let (summary, reasons) = cut_summary(&results);
    let unverified: Vec<String> = results
        .iter()
        .filter(|r| truthy(&r["ok"]) && !truthy(&r["verified"]))
        .map(|r| shown(&basename(&py_text(&r["file"]))))
        .collect();
    if !unverified.is_empty() && !dry() {
        note(format!(
            "{} item(s) completed but did not verify everything they wrote (see each row's unverified): {}",
            unverified.len(),
            first(&unverified)
        ));
    }
    let checks: Vec<Value> = if dry() {
        vec![]
    } else {
        results
            .iter()
            .map(|r| json!({"step": "item", "file": r["file"], "ok": truthy(&r["verified"])}))
            .collect()
    };
    let paths: Vec<String> = if b.watch.is_some() {
        vec![]
    } else {
        results
            .iter()
            .map(|r| {
                py_text(if r["written"] == false {
                    &r["file"]
                } else {
                    &r["output"]
                })
            })
            .collect()
    };
    let seconds: f64 = results
        .iter()
        .map(|r| r["seconds"].as_f64().unwrap_or(0.0))
        .fold(0.0, |a, x| a + x);
    let mut extra = vec![("verification".to_string(), json!(checks))];
    extra.extend(counts(true).into_iter().skip(2));
    extra.extend([
        (
            "wall_seconds".into(),
            json!(round_to(started.elapsed().as_secs_f64(), 1)),
        ),
        ("item_seconds_total".into(), json!(round_to(seconds, 1))),
        ("timed_out".into(), json!(false)),
        ("cut_stream_copy".into(), summary),
        ("cut_reencode_reasons".into(), reasons),
    ]);
    emit_none_with(extra, &paths);
}
