//! verify: a port of ffmpeg-skill's verify.py. Every media file named (a folder walked for them)
//! is probed, its steps planned (a copy cut, an accurate cut, fit, caption, overlay, a contact
//! sheet, the HDR checks, probe --analyze, export, loudness, silence, a downmix; each left out
//! with its reason where it does not apply or --quick drops it), every name the run would write
//! checked against every input, the steps run as the tools themselves with --json, and a
//! pass/fail table printed (and written as Markdown with --report); a failed step fails the run as
//! kind verification. --profile, --protect-ranges and --source hold a finished cut against a pacing
//! profile instead. tests/compare.py runs both on the same inputs.

use crate::analysis::guard_sidecar;
use crate::args::{Opt, Ty, Val, apply_common, common_plain, opt, parse_many};
use crate::decision::truthy;
use crate::os::path_child;
use crate::probe::{Role, probe};
use crate::py::{path_str, path_with_suffix, py_str, repr};
use crate::round_to;
use crate::runner::{file_arg, make_temp_dir, realpath, remove_temp_dir, run_sibling, same_file};
use crate::state::{DieOpts, die, die_with, info, refuse, st};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::time::Instant;

const TOOL: &str = "verify";
const PROBE_ENV: &str = "_FFSKILL_VERIFY_PROBE";

/// _common's MEDIA_EXT less the stills, as a folder walk takes them.
const MEDIA_EXT: [&str; 37] = [
    ".3g2", ".3gp", ".aac", ".aif", ".aiff", ".asf", ".avi", ".caf", ".dv", ".f4v", ".flac",
    ".flv", ".gif", ".m2t", ".m2ts", ".m4a", ".m4v", ".mka", ".mkv", ".mov", ".mp3", ".mp4",
    ".mpeg", ".mpg", ".mts", ".mxf", ".nut", ".ogg", ".ogv", ".opus", ".ts", ".vob", ".wav",
    ".webm", ".wma", ".wmv", ".y4m",
];

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["--out"], "out", Ty::Str, "", Val::None),
        opt(&["--keep"], "keep", Ty::Flag, "", Val::Bool(false)),
        opt(&["--quick"], "quick", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--duration", "--seconds"],
            "seconds",
            Ty::Seconds,
            "length of the test cut taken from each file (default 6)",
            Val::Float(6.0),
        ),
        opt(
            &["--timeout"],
            "timeout",
            Ty::Seconds,
            "per-step timeout in seconds (default 600; 0 = no limit, as everywhere else)",
            Val::Float(600.0),
        ),
        opt(&["--report"], "report", Ty::Str, "", Val::None),
        opt(&["--profile"], "profile", Ty::Str, "", Val::None),
        opt(
            &["--protect-ranges"],
            "protect_ranges",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(&["--source"], "source", Ty::Str, "", Val::None),
    ];
    o.extend(common_plain().into_iter().filter(|o| o.dest != "timeout"));
    o
}

fn stem_of(p: &str) -> String {
    crate::py::path_stem(p)
}

fn suffix_of(p: &str) -> String {
    crate::py::path_suffix(p)
}

/// unique_stems(files): each file's output prefix, a colliding stem (case-folded) indexed.
fn unique_stems(files: &[String]) -> Vec<String> {
    let fold = |s: &str| s.to_lowercase();
    let stems: Vec<String> = files.iter().map(|f| stem_of(f)).collect();
    let count = |k: &str| stems.iter().filter(|s| fold(s) == k).count();
    let mut taken: Vec<String> = stems
        .iter()
        .filter(|s| count(&fold(s)) == 1)
        .map(|s| fold(s))
        .collect();
    let mut seen: Vec<(String, usize)> = vec![];
    let mut out = vec![];
    for s in &stems {
        let key = fold(s);
        if count(&key) == 1 {
            out.push(s.clone());
            continue;
        }
        let mut n = seen
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        let name = loop {
            n += 1;
            let name = format!("{s}_{n}");
            if !taken.contains(&fold(&name)) {
                break name;
            }
        };
        match seen.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = n,
            None => seen.push((key, n)),
        }
        taken.push(fold(&name));
        out.push(name);
    }
    out
}

/// Path.rglob("*") of a folder: every entry below it (links to folders followed), as paths
/// joined onto `root`.
fn walk(root: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for n in names {
        let p = path_child(root, &n);
        out.push(p.clone());
        if Path::new(&p).is_dir() {
            walk(&p, out);
        }
    }
}

fn collect(paths: &[String]) -> Vec<String> {
    let mut files = vec![];
    for p in paths {
        let pp = Path::new(p);
        if pp.is_dir() {
            let mut found = vec![];
            walk(&path_str(p), &mut found);
            let mut media: Vec<String> = found
                .into_iter()
                .filter(|x| {
                    MEDIA_EXT.contains(&suffix_of(x).to_lowercase().as_str())
                        && Path::new(x).is_file()
                })
                .collect();
            media.sort_by_key(|a| crate::os::path_key(a));
            files.extend(media);
        } else if pp.is_file() {
            files.push(path_str(p));
        } else {
            die(format!("not found: {p}"));
        }
    }
    if files.is_empty() {
        die("no media files found");
    }
    files
}

/// _cell(message): one line, no pipes, at most 200 characters.
fn cell(message: &str) -> String {
    let lines: Vec<&str> = crate::analysis::py_splitlines(message)
        .into_iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    lines
        .join(" / ")
        .replace('|', "/")
        .chars()
        .take(200)
        .collect()
}

/// _probe_capturing(path): (the probe, or None and its failure's kind/reason/message), probe()
/// run in a child of this binary so its failure document is read back as the reference reads it.
fn probe_capturing(path: &str) -> (Option<Value>, Vec<(String, Value)>) {
    let me = crate::runner::sibling_tool(TOOL);
    let out = std::process::Command::new(&me[0])
        .args(&me[1..])
        .env(PROBE_ENV, path)
        .stdin(std::process::Stdio::null())
        .output();
    let Ok(out) = out else {
        return (None, vec![("message".into(), json!("probe exited 1"))]);
    };
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let doc: Value = serde_json::from_str(&stdout).unwrap_or(Value::Null);
    if out.status.success() {
        return (Some(doc), vec![]);
    }
    let e = if doc["error"].is_object() {
        doc["error"].clone()
    } else {
        json!({})
    };
    let mut failure: Vec<(String, Value)> = vec![];
    for k in ["kind", "reason", "message"] {
        if truthy(&e[k]) {
            failure.push((k.into(), e[k].clone()));
        }
    }
    if !failure.iter().any(|(k, _)| k == "message") {
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let last = crate::analysis::py_splitlines(crate::analysis::py_strip(&stderr))
            .last()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("probe exited {}", out.status.code().unwrap_or(1)));
        failure.push(("message".into(), json!(last)));
    }
    (None, failure)
}

fn fget<'a>(f: &'a [(String, Value)], k: &str) -> Option<&'a Value> {
    f.iter().find(|(x, _)| x == k).map(|(_, v)| v)
}

struct Job {
    file: String,
    entry: Map<String, Value>,
    plan: Vec<(String, Vec<String>)>,
    /// The cue file the caption step reads.
    cues: Option<String>,
}

const CHECK_HDR: &str = "__check_hdr__";
const CUES: &str = "0:00-0:02 Verification caption\n0:02-0:04 Second | line\n";

/// Whether the re-encoded cut is still HDR.
fn hdr_kept(name: &str, path: &str) -> Value {
    let t0 = Instant::now();
    let (meta, failure) = probe_capturing(path);
    let seconds = round_to(t0.elapsed().as_secs_f64(), 1);
    let Some(meta) = meta else {
        let said = fget(&failure, "message").map(py_str).unwrap_or_default();
        let mut r = json!({"step": name, "ok": false, "seconds": seconds, "error": cell(&said)});
        failure.into_iter().for_each(|(k, v)| r[k] = v);
        return r;
    };
    let v = &meta["video"];
    let ok = truthy(&v["bt2020_or_hdr"]) && v["bit_depth"].as_i64().unwrap_or(8) >= 10;
    if ok {
        return json!({"step": name, "ok": true, "seconds": seconds, "error": ""});
    }
    let lost = format!(
        "re-encode lost HDR: {}/{}",
        py_str(&v["color_transfer"]),
        py_str(&v["pix_fmt"])
    );
    json!({"step": name, "ok": false, "seconds": seconds, "error": lost,
           "kind": "verification", "reason": "hdr_lost", "message": lost})
}

/// The cue file the caption step reads, written, or why its name is not taken over.
fn write_cues(path: &str, overwrite: bool) -> Result<(), String> {
    let there = std::fs::symlink_metadata(path).ok();
    if there.as_ref().is_some_and(|m| !m.is_file()) {
        return Err(format!(
            "refusing to write the cue file the caption step reads through {}: it is a link or not a regular file",
            repr(path)
        ));
    }
    if there.is_some() && !overwrite {
        return Err(format!(
            "refusing to overwrite the existing cue file {} the caption step reads: pass --overwrite to replace it",
            repr(path)
        ));
    }
    crate::runner::write_own(path, CUES);
    Ok(())
}

/// The steps that write no file: `verified: false` says of them that there was none to look at.
const READS: [&str; 2] = ["loudness measure", "silence list"];

/// step(name, argv, timeout): one step run as its tool and what it said.
fn step(name: &str, argv: &[String], timeout: f64, overwrite: bool, fast: bool) -> Value {
    if argv[0] == CHECK_HDR {
        return hdr_kept(name, &argv[1]);
    }
    let t0 = Instant::now();
    let mut args = vec![file_arg(&argv[1])];
    args.extend(argv[2..].iter().cloned());
    if overwrite {
        args.push("--overwrite".into());
    }
    if fast && !argv.iter().any(|a| a == "--fast") {
        args.push("--fast".into());
    }
    args.push("--json".into());
    let limit = (timeout != 0.0).then_some(timeout);
    let secs = |t0: Instant| round_to(t0.elapsed().as_secs_f64(), 1);
    let Some((code, stdout, stderr)) = run_sibling(&argv[0], &args, limit) else {
        let msg = format!("timeout after {timeout:.0}s");
        return json!({"step": name, "ok": false, "seconds": secs(t0), "error": msg,
                      "kind": "timeout", "reason": "step_timeout", "message": msg});
    };
    let doc: Value = serde_json::from_str(&stdout).unwrap_or(Value::Null);
    let doc = if doc.is_object() { doc } else { json!({}) };
    let ok = code == 0;
    let mut r = Map::new();
    r.insert("step".into(), json!(name));
    r.insert("ok".into(), json!(ok));
    r.insert("seconds".into(), json!(secs(t0)));
    r.insert("error".into(), json!(""));
    if ok {
        if let Some(v) = doc.get("verified") {
            r.insert("verified".into(), v.clone());
        }
        return Value::Object(r);
    }
    let e = if doc["error"].is_object() {
        doc["error"].clone()
    } else {
        json!({})
    };
    let message = if truthy(&e["message"]) {
        py_str(&e["message"])
    } else {
        crate::analysis::py_splitlines(crate::analysis::py_strip(&stderr))
            .last()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("exit {code}"))
    };
    r.insert("message".into(), json!(message));
    r.insert("error".into(), json!(cell(&message)));
    for k in ["kind", "reason", "details"] {
        if !e[k].is_null() {
            r.insert(k.into(), e[k].clone());
        }
    }
    if e.as_object().is_none_or(|m| m.is_empty()) {
        r.insert("reason".into(), json!("step_output_unparsed"));
    }
    r.insert("exit_code".into(), json!(code));
    Value::Object(r)
}

pub fn main() {
    if let Ok(path) = std::env::var(PROBE_ENV) {
        // the child probe_capturing() runs: probe() and its document, or its failure document
        st().json = true;
        let meta = probe(&path, Role::Input);
        println!("{}", crate::compact(&meta));
        return;
    }
    let opts = options();
    let mut a = parse_many(TOOL, &opts, "paths", &[]);
    apply_common(TOOL, &opts, &mut a);
    let s = |k: &str| a.str(k).filter(|v| !v.is_empty());
    if s("profile").is_some() || s("protect_ranges").is_some() || s("source").is_some() {
        return crate::pacing_cut::check(&a);
    }
    if crate::planfile::asked() {
        die(
            "ffmpeg-skill verify does not support --plan: its steps run for real (it ignores --dry-run too)",
        );
    }
    let ignored_dry_run = st().dry_run;
    if ignored_dry_run {
        st().dry_run = false;
        info("--dry-run is ignored by verify: its steps run and write their outputs");
    }
    let seconds = a.float("seconds").unwrap_or(6.0);
    let timeout = a.float("timeout").unwrap_or(600.0);
    if seconds <= 0.0 {
        die(format!(
            "--seconds must be more than 0 (the length of the test cut), got {}",
            crate::py::g(seconds)
        ));
    }
    let paths = a.inputs.clone();
    let files = collect(&paths);
    let (overwrite, fast) = {
        let s = st();
        (s.overwrite, s.fast)
    };
    let report = s("report");
    let mut outdir = String::new();
    let mut tmp: Option<String> = None;
    if let Some(out) = s("out") {
        outdir = path_str(&out);
        let mut made = vec![];
        let mut d = outdir.clone();
        loop {
            if !Path::new(&d).exists() {
                made.push(d.clone());
            }
            let parent = crate::py::path_parent(&d);
            if parent == d {
                break;
            }
            d = parent;
        }
        crate::runner::make_folder(&outdir);
        st().rmdirs = made;
    }
    if let Some(r) = &report {
        let mut inputs: Vec<&str> = paths.iter().map(String::as_str).collect();
        inputs.extend(files.iter().map(String::as_str));
        guard_sidecar(r, &inputs, &[]);
    }
    if s("out").is_none() {
        outdir = make_temp_dir("ffskill_verify_");
        if a.flag("keep") {
            // a folder of its own that outlives the run
            st().temp_dirs.retain(|d| *d != outdir);
        } else {
            tmp = Some(outdir.clone());
        }
    }
    let kept_dir = if tmp.is_some() {
        None
    } else {
        Some(outdir.clone())
    };

    let stems = unique_stems(&files);
    let quick = a.flag("quick");
    let mut jobs: Vec<Job> = vec![];
    for (f, stem_name) in files.iter().zip(&stems) {
        let mut entry = Map::new();
        entry.insert("file".into(), json!(f));
        entry.insert("steps".into(), json!([]));
        entry.insert("skipped".into(), json!([]));
        let (meta, failure) = probe_capturing(f);
        let Some(meta) = meta else {
            let mut st_ = Map::new();
            st_.insert("step".into(), json!("probe"));
            st_.insert("ok".into(), json!(false));
            st_.insert("seconds".into(), json!(0));
            st_.insert(
                "error".into(),
                json!(cell(
                    &fget(&failure, "message").map(py_str).unwrap_or_default()
                )),
            );
            for (k, v) in &failure {
                st_.insert(k.clone(), v.clone());
            }
            entry["steps"] = json!([st_]);
            entry["skipped"] = json!([{"step": "*", "reason": "input_unreadable",
                                        "message": "no other step runs on a file probe cannot read"}]);
            jobs.push(Job {
                file: f.clone(),
                entry,
                plan: vec![],
                cues: None,
            });
            continue;
        };
        let pick = |src: &Value, keys: &[&str]| -> Value {
            Value::Object(
                keys.iter()
                    .map(|k| (k.to_string(), src[*k].clone()))
                    .collect(),
            )
        };
        let mut probe_doc = Map::new();
        probe_doc.insert("duration".into(), meta["duration"].clone());
        probe_doc.insert("format".into(), meta["format"].clone());
        probe_doc.insert(
            "video".into(),
            pick(
                &meta["video"],
                &[
                    "codec",
                    "width",
                    "height",
                    "fps",
                    "pix_fmt",
                    "hdr_format",
                    "rotation",
                    "variable_frame_rate_suspected",
                ],
            ),
        );
        probe_doc.insert(
            "audio".into(),
            pick(&meta["audio"], &["codec", "channels", "sample_rate"]),
        );
        entry.insert("probe".into(), Value::Object(probe_doc));
        entry["steps"] = json!([{"step": "probe", "ok": true, "seconds": 0, "error": ""}]);
        let dur = meta["duration"].as_f64().filter(|d| *d != 0.0);
        let (has_v, has_a) = (truthy(&meta["video"]), truthy(&meta["audio"]));
        let hdr = truthy(&meta["video"]["bt2020_or_hdr"]);
        let stem = path_child(&outdir, stem_name);
        let cut = format!("{stem}_cut.mp4");
        let seg_end = dur.map(|d| d.min(seconds)).unwrap_or(seconds);
        let mut plan: Vec<(String, Vec<String>)> = vec![];
        let mut cues: Option<String> = None;
        let mut skipped: Vec<Value> = vec![];
        let skip = |sk: &mut Vec<Value>, n: &str, reason: &str, msg: &str| {
            sk.push(json!({"step": n, "reason": reason, "message": msg}));
        };
        let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        let end = format!("{seg_end:.2}");
        let fast_arg = "--fast";
        plan.push((
            "cut copy".into(),
            v(&["cut", f, "--start", "0", "--end", &end, "-o", &cut]),
        ));
        const QUICK: &str = "--quick runs probe, copy cut, fit, caption and export only";
        if has_v {
            plan.push((
                "cut accurate".into(),
                v(&[
                    "cut",
                    f,
                    "--start",
                    "0",
                    "--end",
                    &end,
                    "--accurate",
                    "-o",
                    &format!("{stem}_acc.mp4"),
                    fast_arg,
                ]),
            ));
            plan.push((
                "fit 9:16".into(),
                v(&[
                    "fit",
                    &cut,
                    "--aspect",
                    "9:16",
                    "--width",
                    "720",
                    "-o",
                    &format!("{stem}_fit.mp4"),
                    fast_arg,
                ]),
            ));
            let c = path_child(&outdir, &format!("{stem_name}_cues.txt"));
            plan.push((
                "caption".into(),
                v(&[
                    "caption",
                    &cut,
                    "--text",
                    &c,
                    "--animate",
                    "pop",
                    "--karaoke",
                    "-o",
                    &format!("{stem}_cap.mp4"),
                    fast_arg,
                ]),
            ));
            cues = Some(c);
            if !quick {
                plan.push((
                    "overlay text".into(),
                    v(&[
                        "overlay",
                        &cut,
                        "--text",
                        "verify",
                        "--position",
                        "top-left",
                        "-o",
                        &format!("{stem}_ovl.mp4"),
                        fast_arg,
                    ]),
                ));
                plan.push((
                    "look sheet".into(),
                    v(&["look", &cut, "-o", &format!("{stem}_sheet.png")]),
                ));
                if hdr {
                    plan.push((
                        "color to-sdr".into(),
                        v(&[
                            "color",
                            &format!("{stem}_acc.mp4"),
                            "--to-sdr",
                            "-o",
                            &format!("{stem}_sdr.mp4"),
                            fast_arg,
                        ]),
                    ));
                    plan.push((
                        "hdr preserved".into(),
                        v(&[CHECK_HDR, &format!("{stem}_acc.mp4")]),
                    ));
                }
                plan.push(("probe analyze".into(), v(&["probe", &cut, "--analyze"])));
            } else {
                for n in [
                    "overlay text",
                    "look sheet",
                    "color to-sdr",
                    "hdr preserved",
                    "probe analyze",
                ] {
                    skip(&mut skipped, n, "quick", QUICK);
                }
            }
            if !quick && !hdr {
                for n in ["color to-sdr", "hdr preserved"] {
                    skip(&mut skipped, n, "not_hdr", "the file is not HDR");
                }
            }
            plan.push((
                "export x".into(),
                v(&[
                    "export",
                    &cut,
                    "--preset",
                    "x",
                    "-o",
                    &format!("{stem}_x.mp4"),
                ]),
            ));
        } else {
            for n in [
                "cut accurate",
                "fit 9:16",
                "caption",
                "overlay text",
                "look sheet",
                "color to-sdr",
                "hdr preserved",
                "probe analyze",
                "export x",
            ] {
                skip(&mut skipped, n, "no_video", "the file has no video stream");
            }
        }
        if has_a && !quick {
            plan.push((
                "loudness measure".into(),
                v(&["loudness", f, "--measure-only"]),
            ));
            plan.push(("silence list".into(), v(&["silence", &cut, "--list"])));
            if meta["audio"]["channels"].as_i64().unwrap_or(0) > 2 {
                plan.push((
                    "audio downmix".into(),
                    v(&["audio", &cut, "--downmix", "-o", &format!("{stem}_st.mp4")]),
                ));
            } else {
                skip(
                    &mut skipped,
                    "audio downmix",
                    "not_multichannel",
                    "the audio has 2 channels or fewer",
                );
            }
        } else if !has_a {
            for n in ["loudness measure", "silence list", "audio downmix"] {
                skip(&mut skipped, n, "no_audio", "the file has no audio stream");
            }
        } else {
            for n in ["loudness measure", "silence list", "audio downmix"] {
                skip(&mut skipped, n, "quick", QUICK);
            }
        }
        entry["skipped"] = Value::Array(skipped);
        jobs.push(Job {
            file: f.clone(),
            entry,
            plan,
            cues,
        });
    }

    // every name the run writes against every input, before the first is written
    let mut every_written: Vec<String> = vec![];
    for job in &jobs {
        let mut written: Vec<(String, String)> = job
            .cues
            .iter()
            .map(|c| ("cue file".to_string(), c.clone()))
            .collect();
        for (name, argv) in &job.plan {
            if let Some(i) = argv.iter().position(|x| x == "-o") {
                let out = argv[i + 1].clone();
                written.push((name.clone(), out.clone()));
                if argv[0] == "caption" {
                    for ext in [".srt", ".ass"] {
                        written.push((name.clone(), path_with_suffix(&out, ext)));
                    }
                }
            }
        }
        for (name, out) in &written {
            for inp in &files {
                if same_file(inp, out) {
                    let why = format!(
                        "it is where verify writes the {} step's output for {}",
                        repr(name),
                        repr(&job.file)
                    );
                    refuse(
                        "input",
                        "output_is_input",
                        format!(
                            "refusing to run: output {} is the same file as input {} ({why}) -- choose a different --output/-o path",
                            repr(out),
                            repr(inp)
                        ),
                        None,
                        json!({"output": out, "input": inp, "resolved": realpath(out)}),
                    );
                }
            }
        }
        every_written.extend(written.into_iter().map(|w| w.1));
    }
    if let Some(r) = &report {
        let sib: Vec<&str> = every_written.iter().map(String::as_str).collect();
        guard_sidecar(r, &[], &sib);
    }
    st().rmdirs.clear();
    let mut results: Vec<Map<String, Value>> = vec![];
    for job in jobs {
        info(&format!("=== {}", job.file));
        let mut entry = job.entry;
        let cues = job.cues.as_deref().map(|c| write_cues(c, overwrite));
        for (name, argv) in &job.plan {
            let r = match &cues {
                Some(Err(taken)) if argv[0] == "caption" => {
                    json!({"step": name, "ok": false, "seconds": 0.0, "error": cell(taken),
                           "kind": "input", "reason": "output_exists", "message": taken})
                }
                _ => step(name, argv, timeout, overwrite, fast),
            };
            info(&format!(
                "  {}  {name:<16} {:6.1}s  {}",
                if r["ok"] == true { "PASS" } else { "FAIL" },
                r["seconds"].as_f64().unwrap_or(0.0),
                py_str(&r["error"])
            ));
            entry["steps"].as_array_mut().unwrap().push(r);
        }
        results.push(entry);
    }

    let total: usize = results
        .iter()
        .map(|e| e["steps"].as_array().map(Vec::len).unwrap_or(0))
        .sum();
    let failed: usize = results
        .iter()
        .flat_map(|e| e["steps"].as_array().cloned().unwrap_or_default())
        .filter(|s| s["ok"] != true)
        .count();
    let mut lines: Vec<String> = vec![
        "# ffmpeg-skill verification".into(),
        String::new(),
        format!("{} files, {total} steps, {failed} failed", files.len()),
        String::new(),
    ];
    for e in &results {
        let empty = json!({});
        let p = e.get("probe").unwrap_or(&empty);
        let (v, au) = (
            p.get("video").unwrap_or(&empty),
            p.get("audio").unwrap_or(&empty),
        );
        let g = |x: &Value, k: &str| py_str(x.get(k).unwrap_or(&Value::Null));
        lines.push(format!("## {}", py_str(&e["file"])));
        let mut l = match p.get("duration").filter(|d| !d.is_null()) {
            Some(d) => format!("{}s, ", py_str(d)),
            None => "length unknown, ".into(),
        };
        l += &if v.get("codec").is_some_and(truthy) {
            format!(
                "{} {}x{} @ {} {}",
                g(v, "codec"),
                g(v, "width"),
                g(v, "height"),
                g(v, "fps"),
                g(v, "pix_fmt")
            )
        } else {
            "no picture".into()
        };
        if v.get("hdr_format").is_some_and(truthy) {
            l += &format!(" [{}]", g(v, "hdr_format"));
        }
        if v.get("variable_frame_rate_suspected").is_some_and(truthy) {
            l += " [VFR?]";
        }
        if v.get("rotation").is_some_and(truthy) {
            l += &format!(" rot {}", g(v, "rotation"));
        }
        l += &if au.get("codec").is_some_and(truthy) {
            format!(", audio {} {}ch", g(au, "codec"), g(au, "channels"))
        } else {
            ", no sound".into()
        };
        lines.push(l);
        lines.push(String::new());
        lines.push("| step | result | time | error |".into());
        lines.push("|---|---|---|---|".into());
        for s_ in e["steps"].as_array().unwrap() {
            lines.push(format!(
                "| {} | {} | {}s | {} |",
                py_str(&s_["step"]),
                if s_["ok"] == true { "PASS" } else { "FAIL" },
                py_str(&s_["seconds"]),
                py_str(&s_["error"])
            ));
        }
        for s_ in e["skipped"].as_array().unwrap() {
            lines.push(format!(
                "| {} | SKIP | - | {} |",
                py_str(&s_["step"]),
                py_str(&s_["message"])
            ));
        }
        lines.push(String::new());
    }
    let text = lines.join("\n");
    if let Some(r) = &report {
        crate::analysis::write_sidecar(r, &text);
        info(&format!("wrote {r}"));
    }
    let as_json = st().json;
    if !as_json {
        println!("{text}");
    }
    if let Some(t) = &tmp {
        remove_temp_dir(t);
    }
    if let Some(k) = &kept_dir {
        info(&format!("step outputs kept in {k}"));
    }
    let files_v: Vec<Value> = results.into_iter().map(Value::Object).collect();
    let mut extra: Vec<(String, Value)> = vec![
        ("report".into(), json!(report)),
        ("files".into(), json!(&files_v)),
        ("failed".into(), json!(failed)),
        ("total".into(), json!(total)),
        ("out_dir".into(), json!(kept_dir)),
    ];
    if ignored_dry_run {
        extra.push((
            "notes".into(),
            json!(["--dry-run is ignored by verify: its steps ran and wrote their outputs"]),
        ));
    }
    if failed > 0 {
        let mut die_extra: Vec<(String, Value)> = vec![
            ("output".into(), Value::Null),
            ("dry_run".into(), json!(st().dry_run)),
        ];
        die_extra.extend(extra);
        die_with(
            "verification",
            format!("{failed} of {total} verification steps failed"),
            DieOpts {
                extra: die_extra,
                ..Default::default()
            },
        );
    }
    if as_json {
        let steps: Vec<Value> = files_v
            .iter()
            .flat_map(|f| f["steps"].as_array().cloned().unwrap_or_default())
            .map(|mut s| {
                // a step that ran to its end, and then did not find its own file to be what was asked for
                let writes = !s["step"].as_str().is_some_and(|n| READS.contains(&n));
                if writes && s["verified"] == false {
                    s["ok"] = json!(false);
                }
                s
            })
            .collect();
        extra.push(("verification".into(), json!(steps)));
        let read: Vec<String> = files_v
            .iter()
            .filter_map(|f| f["file"].as_str().map(String::from))
            .collect();
        crate::emit::emit_none_with(extra, &read);
    }
}
