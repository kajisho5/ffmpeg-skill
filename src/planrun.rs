//! render PLAN.json: a plan another tool wrote with --plan (the Python version writes them), run
//! again: every fingerprinted input is checked against the file as it is now, the planned argv is
//! given to the ported tool, then the plan's check steps. Every refusal carries error.reason and
//! error.details and leaves one audit record beside the plan. Ported from render.execute_plan().

use crate::brand::type_name;
use crate::decision::truthy;
use crate::emit::{emit, emit_none};
use crate::fitting::json_repr;
use crate::py::{repr, sha256_hex};
use crate::runner::{abspath, child_args, run_tool_env};
use crate::stage::{
    absorb_stage, check_not_run, failed_rows, guidance_warns, py_text, run_check, stderr_records,
};
use crate::stagecache::{audit, fingerprint, utc_now};
use crate::state::{DieOpts, die_with, info, record_skip, st, warn};
use crate::tools::sequence;
use serde_json::{Map, Value, json};
use std::path::Path;

/// The tools ffmpeg-skill has (scripts/*.py) that a plan can name.
pub const TOOLS: [&str; 41] = [
    "audio",
    "background",
    "batch",
    "broll",
    "caption",
    "check",
    "color",
    "crop",
    "cropdetect",
    "cut",
    "deinterlace",
    "denoise",
    "export",
    "fit",
    "freeze",
    "graphics",
    "grid",
    "insert",
    "join",
    "look",
    "loop",
    "loudness",
    "metadata",
    "multicam",
    "overlay",
    "pad",
    "probe",
    "proxy",
    "redact",
    "report",
    "reverse",
    "scenes",
    "sequence",
    "silence",
    "speedramp",
    "sphere",
    "stabilize",
    "straighten",
    "sync",
    "verify",
    "waveform",
];

struct Plan<'a> {
    path: &'a str,
    digest: Option<String>,
}

impl Plan<'_> {
    fn reject(&self, reason: &str, msg: String, hint: Option<&str>, more: Value) -> ! {
        self.reject_as(self.path, reason, msg, hint, more)
    }

    fn reject_as(
        &self,
        path: &str,
        reason: &str,
        msg: String,
        hint: Option<&str>,
        more: Value,
    ) -> ! {
        let mut details = Map::new();
        details.insert("plan".into(), json!(path));
        details.insert("plan_sha256".into(), json!(self.digest));
        details.insert("checked_at".into(), json!(utc_now()));
        for (k, v) in more.as_object().cloned().unwrap_or_default() {
            details.insert(k, v);
        }
        let mut logged = details.clone();
        logged.insert("reason".into(), json!(reason));
        let log = audit(
            "plan_rejected",
            Value::Object(logged),
            Some(&format!("{path}.audit.jsonl")),
            self.digest.as_deref(),
        );
        details.insert("audit_log".into(), log);
        die_with(
            "input",
            msg,
            DieOpts {
                hint: hint.map(str::to_string),
                reason: Some(reason.into()),
                details: Some(Value::Object(details)),
                extra: vec![("plan".into(), json!(path))],
                ..Default::default()
            },
        )
    }
}

/// plan_input_status(): each fingerprinted input against the file as it is now.
fn input_status(inputs: &[Value]) -> Vec<Value> {
    inputs
        .iter()
        .map(|inp| {
            let inp = if inp.is_object() {
                inp.clone()
            } else {
                json!({"path": inp})
            };
            let p = &inp["path"];
            let mut expected =
                json!({"size": inp["size"], "sha256_head_tail": inp["sha256_head_tail"]});
            let full = inp.get("sha256_full").is_some();
            if full {
                expected["sha256_full"] = inp["sha256_full"].clone();
            }
            let now = if truthy(p) && Path::new(&py_text(p)).is_file() {
                fingerprint(&py_text(p), full).ok()
            } else {
                None
            };
            let Some(now) = now else {
                return json!({"path": p, "status": "missing", "expected": expected, "actual": "missing"});
            };
            let mut actual = json!({"size": now["size"], "sha256_head_tail": now["sha256_head_tail"]});
            if full {
                actual["sha256_full"] = now["sha256_full"].clone();
            }
            let same = actual == expected;
            json!({"path": p, "status": if same { "unchanged" } else { "changed" },
                "expected": expected, "actual": actual})
        })
        .collect()
}

fn from_cwd(output: &Value) -> Value {
    match output {
        Value::String(s) if !s.is_empty() => json!(abspath(s)),
        v => v.clone(),
    }
}

fn finish(output: &Value, extra: Vec<(String, Value)>) -> ! {
    match output {
        Value::String(s) if !s.is_empty() => emit(s, extra),
        _ => emit_none(extra),
    }
    crate::state::leave()
}

pub fn execute(plan: &Value, path: &str) -> ! {
    let ctx = Plan {
        path,
        digest: std::fs::read(path).ok().map(|b| sha256_hex(&b)),
    };
    let version = &plan["plan_version"];
    let now = crate::planfile::VERSION;
    if version.as_f64() != Some(now as f64) {
        let old = version.as_f64() == Some(1.0) || version == &json!(true);
        let mut again = vec!["ffmpeg-skill".to_string(), py_text(&plan["tool"])];
        let words = plan["argv"].as_array().into_iter().flatten();
        again.extend(words.map(py_text));
        again.extend(["--plan".into(), path.to_string()]);
        let again = format!("make it again: {}", crate::py::cmdline(&again));
        ctx.reject(
            "plan_version_unsupported",
            match old {
                true => format!(
                    "{path} was made by ffmpeg-skill 4.x, which did some things another way; make a new plan"
                ),
                false => format!("{path}: plan_version {} is not {now}", json_repr(version)),
            },
            (old && plan["tool"].is_string()).then_some(again.as_str()),
            json!({"plan_version": version, "supported": [now]}),
        );
    }
    for (field, shape) in [
        ("inputs", "a list"),
        ("unbound_inputs", "a list"),
        ("verify", "a list of objects"),
        ("commands", "a list of strings"),
        ("cwd", "a string"),
    ] {
        let v = &plan[field];
        let ok = match (field, v) {
            (_, Value::Null) => true,
            ("cwd", v) => v.is_string(),
            ("verify", Value::Array(a)) => a.iter().all(Value::is_object),
            ("commands", Value::Array(a)) => a.iter().all(Value::is_string),
            (_, v) => v.is_array(),
        };
        if !ok {
            ctx.reject(
                "plan_field_invalid",
                format!("{path}: {field} must be {shape}, got {}", type_name(v)),
                None,
                json!({"field": field, "field_type": type_name(v)}),
            );
        }
    }
    let tool = if truthy(&plan["tool"]) {
        py_text(&plan["tool"])
    } else {
        String::new()
    };
    if !TOOLS.contains(&tool.as_str()) {
        ctx.reject(
            "plan_unknown_tool",
            format!("{path}: unknown tool {}", repr(&tool)),
            None,
            json!({"tool": tool}),
        );
    }
    let unbound: Vec<String> = plan["unbound_inputs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(py_text)
        .collect();
    let rows = input_status(plan["inputs"].as_array().unwrap_or(&vec![]));
    let lines: Vec<String> = rows
        .iter()
        .filter(|r| r["status"] != "unchanged")
        .map(|r| {
            let p = py_text(&r["path"]);
            if r["status"] == "missing" {
                format!("{p}: missing")
            } else {
                format!("{p}: content changed since the plan was made")
            }
        })
        .collect();
    if !lines.is_empty() {
        ctx.reject(
            "plan_inputs_changed",
            format!(
                "plan inputs differ from what was planned; re-run the tool with --plan to make a new plan:\n  {}",
                lines.join("\n  ")
            ),
            Some("plans are bound to the exact input files they were made from"),
            json!({"inputs": rows, "unbound_inputs": unbound}),
        );
    }
    if !unbound.is_empty() {
        warn(
            &format!(
                "{} plan input(s) did not exist when the plan was made, so nothing checks that they are the files it was made for: {}",
                unbound.len(),
                unbound.join(", ")
            ),
            "plan_unbound_inputs",
            vec![("paths", json!(unbound))],
        );
    }
    if let Some(cwd) = plan["cwd"].as_str().filter(|c| !c.is_empty())
        && (!Path::new(cwd).is_dir() || std::env::set_current_dir(cwd).is_err())
    {
        ctx.reject(
            "plan_cwd_missing",
            format!("plan cwd {cwd} no longer exists; relative paths in the plan would resolve elsewhere -- re-plan"),
            None,
            json!({"cwd": cwd}),
        );
    }
    let Value::Array(argv) = &plan["argv"] else {
        ctx.reject(
            "plan_argv_invalid",
            format!("{path}: argv must be a list"),
            None,
            json!({"argv_type": type_name(&plan["argv"])}),
        )
    };
    let argv: Vec<String> = argv
        .iter()
        .map(py_text)
        .filter(|a| !(a.starts_with("--json-") && "--json-brief".starts_with(a.as_str())))
        .collect();
    // what the tool is told about the plan it carries out
    let mut bound: Option<(&str, String)> = None;
    if tool == "silence"
        && let Some(cuts) = plan.get("cut_plan")
    {
        let digest = crate::pacing_cut::plan_digest(cuts);
        bound = Some((crate::pacing_cut::PLAN_ENV, digest));
    }
    if tool == "sequence" {
        let frames = &plan["sequence_frames_sha256"];
        if frames.is_null() {
            warn(
                "this older sequence plan does not bind the ordered frame list; make a new plan to check it",
                "plan_sequence_unbound",
                vec![],
            );
        } else {
            let hex = frames.as_str().is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            });
            if !hex {
                ctx.reject_as(
                    &abspath(path),
                    "plan_field_invalid",
                    "sequence_frames_sha256 must be a SHA-256 digest".into(),
                    None,
                    json!({"field": "sequence_frames_sha256"}),
                );
            }
            if st().dry_run {
                let now = sequence::digest_of_call(&argv);
                if now.as_deref() != frames.as_str() {
                    ctx.reject_as(
                        &abspath(path),
                        "plan_inputs_changed",
                        "the ordered sequence frames differ from what was planned; make a new plan"
                            .into(),
                        None,
                        json!({"expected_frame_digest": frames, "actual_frame_digest": now}),
                    );
                }
            } else {
                bound = Some((sequence::PLANNED_FRAMES, py_text(frames)));
            }
        }
    }
    let verify = plan["verify"].as_array().cloned().unwrap_or_default();
    let is_check = |s: &Value| s["tool"] == "check";
    let content = |s: &Value| s["content"] == json!(true);
    if st().dry_run {
        for c in plan["commands"].as_array().into_iter().flatten() {
            let c = py_text(c);
            st().commands.push(c.clone());
            info(&format!("[dry-run] {c}"));
        }
        for s in &verify {
            if is_check(s) && (truthy(&s["platform"]) || content(s)) {
                record_skip(
                    "[dry-run] the plan's check step is not run: there is no output to check yet",
                    "check_dry_run",
                    vec![
                        ("platform", s["platform"].clone()),
                        ("content", json!(content(s))),
                    ],
                );
            }
        }
        finish(
            &from_cwd(&plan["output"]),
            vec![
                ("plan".into(), json!(path)),
                ("plan_sha256".into(), json!(ctx.digest)),
                ("tool".into(), json!(tool)),
                ("stages".into(), json!([tool])),
                ("check".into(), Value::Null),
                ("unbound_inputs".into(), json!(unbound)),
            ],
        );
    }
    info(&format!("executing plan {path}: {tool} {}", argv.join(" ")));
    let mut flags = child_args();
    flags.push("--json".into());
    let mut full = argv.clone();
    let at = full.iter().position(|a| a == "--").unwrap_or(full.len());
    full.splice(at..at, flags);
    let env: Vec<(&str, String)> = bound.into_iter().collect();
    let (code, stdout, stderr) = run_tool_env(&tool, &full, &env);
    for (is_command, line) in stderr_records(&stderr) {
        if is_command && !line.starts_with("[dry-run]") {
            st().commands.push(line);
        } else if !line.trim().is_empty() {
            info(&format!("    {line}"));
        }
    }
    let doc: Value = serde_json::from_str(stdout.trim()).unwrap_or(json!({}));
    if code != 0 || doc["status"] != "completed" {
        let err = &doc["error"];
        if !env.is_empty() && err["reason"] == "plan_inputs_changed" {
            ctx.reject_as(
                &abspath(path),
                "plan_inputs_changed",
                py_text(&err["message"]),
                None,
                err["details"].clone(),
            );
        }
        let (reason, details) = absorb_stage(&tool, &doc);
        let said = if truthy(&err["message"]) {
            py_text(&err["message"])
        } else {
            let t: Vec<char> = stderr.trim().chars().collect();
            t[t.len().saturating_sub(300)..].iter().collect()
        };
        let mut extra = vec![
            ("plan".to_string(), json!(path)),
            ("tool".into(), json!(tool)),
        ];
        if truthy(&doc["encoder"]) {
            extra.push(("encoder".into(), doc["encoder"].clone()));
        }
        // child_exit_code(): the document's own, else the process's, a signal as 128 + it
        let exit = doc["exit_code"]
            .as_i64()
            .filter(|c| *c != 0)
            .unwrap_or(if code != 0 { i64::from(code) } else { 1 });
        die_with(
            err["kind"].as_str().unwrap_or("ffmpeg"),
            format!("{tool} failed while executing the plan: {said}"),
            DieOpts {
                code: Some(if exit < 0 { 128 - exit } else { exit } as i32),
                reason,
                details,
                extra,
                ..Default::default()
            },
        );
    }
    absorb_stage(&tool, &doc);
    let output = from_cwd(if truthy(&doc["output"]) {
        &doc["output"]
    } else {
        &plan["output"]
    });
    let mut check = Value::Null;
    let mut failed = false;
    for s in &verify {
        if !is_check(s) {
            continue;
        }
        if (truthy(&s["platform"]) || content(s)) && truthy(&output) {
            check = run_check(&py_text(&output), &s["platform"], content(s), &[]);
            failed |=
                truthy(&check["failed"]) || check["status"] == "failed" || truthy(&check["error"]);
        } else if !truthy(&output) {
            record_skip(
                "the plan's check step is not run: the tool reported no output",
                "check_no_output",
                vec![("platform", s["platform"].clone())],
            );
        }
    }
    let shown = if output.is_null() {
        String::new()
    } else {
        format!(": {}", py_text(&output))
    };
    let unrun = check_not_run(&check);
    if failed {
        let rows = failed_rows(&check);
        let label = if truthy(&check["platform"]) {
            py_text(&check["platform"])
        } else {
            "content".into()
        };
        let how = match &unrun {
            Some(u) => format!("could not run, so nothing was checked: {u}"),
            None if rows.is_empty() => "failed".into(),
            None => format!("failed: {}", rows.join(", ")),
        };
        die_with(
            "verification",
            format!("plan done{shown}, but the {label} check {how}"),
            DieOpts {
                extra: vec![
                    ("output".into(), output),
                    ("plan".into(), json!(path)),
                    ("plan_sha256".into(), json!(ctx.digest)),
                    ("unbound_inputs".into(), json!(unbound)),
                    ("tool".into(), json!(tool)),
                    ("stages".into(), json!([tool, "check"])),
                    ("check".into(), check),
                    ("tool_result".into(), doc),
                ],
                ..Default::default()
            },
        );
    } else {
        let advised = guidance_warns(&check);
        info(&format!(
            "plan done{shown}{}",
            if advised.is_empty() {
                String::new()
            } else {
                format!(
                    " — upload-limit guidance, the uploader checks the current limit: {}",
                    advised.join("; ")
                )
            }
        ));
    }
    let checked = truthy(&check);
    let mut steps = json!([]);
    if checked {
        let mut step = json!({"step": "check", "ok": !failed, "platform": check["platform"]});
        if let Some(u) = unrun {
            step["reason"] = json!(format!("not_measured: {u}"));
        }
        steps = json!([step]);
    }
    let stages = if checked {
        json!([tool, "check"])
    } else {
        json!([tool])
    };
    finish(
        &output,
        vec![
            ("plan".into(), json!(path)),
            ("plan_sha256".into(), json!(ctx.digest)),
            ("unbound_inputs".into(), json!(unbound)),
            ("tool".into(), json!(tool)),
            ("stages".into(), stages),
            ("check".into(), check),
            ("tool_result".into(), doc),
            ("verification".into(), steps),
        ],
    )
}
