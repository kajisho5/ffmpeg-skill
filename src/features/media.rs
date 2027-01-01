//! Typed media operations. The translation table contains no caller-defined
//! argv, paths to programs or shell fragments. The owning tool still performs
//! validation, encoding, output protection and its per-format checks.
use super::{LazyLock, Value, json, os, runner};
use ffskill::{args::Ty, bounds, files, sha256};
mod ingest;
mod pcm;
use serde::Deserialize;
use serde_json::Map;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Route {
    tool: String,
    mode: String,
    required: Vec<String>,
    options: BTreeMap<String, String>,
    #[serde(default)]
    fixed: BTreeMap<String, Value>,
}
static ROUTES: LazyLock<BTreeMap<String, Route>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../extensions/media.json")).expect("media registry")
});
pub(super) fn catalog() -> Value {
    serde_json::from_str(include_str!("../../extensions/media.json")).unwrap()
}

pub(super) fn contains(name: &str) -> bool {
    ROUTES.contains_key(name)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    input: Option<String>,
    inputs: Option<Vec<String>>,
    output: Option<String>,
    #[serde(default)]
    params: Map<String, Value>,
    #[serde(default)]
    dry_run: bool,
}

type Answer = Result<Value, String>;
pub(super) fn tool(name: &str, argv: &[String]) -> Answer {
    tool_with_kind(name, argv).map_err(|(_, msg)| msg)
}

pub(super) fn tool_with_kind(name: &str, argv: &[String]) -> Result<Value, (String, String)> {
    let mut argv = argv.to_vec();
    argv.push("--json".into());
    let (status, out, err) = runner::run_tool(name, &argv);
    let doc: Value = ffskill::pyjson::parse_json(&out).map_err(|_| {
        (
            "execution".to_string(),
            format!(
                "{name} returned {status} without JSON: {}",
                err.chars().take(500).collect::<String>()
            ),
        )
    })?;
    if status != 0 || doc["status"] == "failed" {
        let kind = doc["error"]["kind"].as_str().unwrap_or("execution");
        // a request has no --overwrite and no -o
        if doc["error"]["reason"] == "output_exists" {
            let what = doc["error"]["message"].as_str().unwrap_or_default();
            let what = what.split(": pass --overwrite").next().unwrap_or(what);
            return Err((
                kind.to_owned(),
                format!("{name}: {what}: give another output"),
            ));
        }
        return Err((
            kind.to_owned(),
            format!(
                "{name}: {}",
                doc["error"]["message"]
                    .as_str()
                    .or_else(|| doc["error"].as_str())
                    .unwrap_or(&err)
                    .chars()
                    .take(800)
                    .collect::<String>()
            ),
        ));
    }
    Ok(doc)
}

fn option(args: &mut Vec<String>, tool: &str, flag: &str, value: &Value) -> Result<(), String> {
    let cli = if flag == "I" {
        "-I".to_string()
    } else {
        format!("--{flag}")
    };
    let options = ffskill::tools::options(tool);
    let opt = options
        .iter()
        .find(|o| o.names.contains(&cli.as_str()))
        .ok_or_else(|| format!("{tool} does not support {cli}"))?;
    if matches!(opt.ty, Ty::Flag) {
        if value
            .as_bool()
            .ok_or_else(|| format!("{cli} expects a boolean"))?
        {
            args.push(cli)
        }
        return Ok(());
    }
    if let Value::Array(items) = value {
        if !matches!(opt.ty, Ty::Append | Ty::Several)
            || items.is_empty()
            || items.len() > 500
            || items.iter().any(Value::is_array)
        {
            return Err(format!("invalid list for {cli}"));
        }
        for item in items {
            option(args, tool, flag, item)?
        }
        return Ok(());
    }
    let s = match value {
        Value::String(v) if !v.is_empty() && !v.contains(['\0', '\n', '\r']) => v.clone(),
        Value::Number(n) => n.to_string(),
        _ => return Err(format!("{cli} expects a non-empty string or number")),
    };
    if let Some(choices) = &opt.choices
        && !choices.contains(&s.as_str())
    {
        return Err(format!("{cli}: unsupported {s}"));
    }
    args.push(format!("{cli}={s}"));
    Ok(())
}

fn time_ranges(ranges: Value) -> Result<String, String> {
    editing::cut::segments(&json!({"keep":ranges,"precision":"frame"}).to_string())
}

fn prepare(
    name: &str,
    req: &mut Request,
    source: &str,
    args: &mut Vec<String>,
) -> Result<(), String> {
    let p = &mut req.params;
    match name {
        "video-editing/trim" | "video-editing/cut" => {
            if let Some(keep) = p.remove("keep") {
                args.push(format!("--segments={}", time_ranges(keep)?));
            }
            let precision = p.remove("precision").unwrap_or(json!("frame"));
            match precision.as_str() {
                Some("frame") => args.push("--accurate".into()),
                Some("keyframe") => (),
                Some("auto") => args.push("--tolerance=0.2".into()),
                Some("smart") => args.push("--smart".into()),
                _ => return Err("unknown cut precision".into()),
            }
        }
        "video-editing/speed" => {
            let factor = p
                .remove("factor")
                .and_then(|f| f.as_f64())
                .filter(|n| (0.25..=4.).contains(n))
                .ok_or("factor must be between 0.25 and 4")?;
            let info = tool("probe", &[source.into()])?;
            let duration = info["duration"]
                .as_f64()
                .filter(|n| *n > 0.)
                .ok_or("speed needs a measured duration")?;
            args.push(format!("--duration={:.9}", duration / factor));
        }
        "video-editing/rotate" if p.is_empty() => return Err("provide degrees or flip".into()),
        "audio-production/cut" => {
            let value = p.remove("remove").ok_or("missing remove")?;
            args.push(format!("--remove={}", time_ranges(value)?));
        }
        "audio-production/noise_reduction" => {
            let strength = p
                .remove("strength_db")
                .and_then(|f| f.as_f64())
                .filter(|n| (20.0..=60.0).contains(n))
                .ok_or("strength_db must be 20..60")?;
            args.push(format!("--denoise-floor={}", -strength));
        }
        "audio-production/dynamics"
            if !["gate", "compress", "limit"]
                .iter()
                .any(|s| p.get(*s) == Some(&Value::Bool(true))) =>
        {
            return Err("enable gate, compress or limit".into());
        }
        _ => (),
    }
    Ok(())
}

pub(super) fn run(name: &str, doc: &Value) -> Answer {
    let route = &ROUTES[name];
    let mut req = Request::deserialize(doc).map_err(|e| e.to_string())?;
    let inputs = match (req.input.take(), req.inputs.take()) {
        (Some(path), None) if route.tool != "join" => vec![path],
        (None, Some(paths)) if route.tool == "join" && (2..=500).contains(&paths.len()) => paths,
        _ => return Err("provide input or, for concat, a list of two or more inputs".into()),
    };
    let path = |p: String| {
        if p.trim().is_empty() || p.contains(['\0', '\n', '\r']) {
            Err("invalid path")
        } else {
            Ok(os::abspath(&p))
        }
    };
    let mut args = inputs
        .into_iter()
        .map(path)
        .collect::<Result<Vec<_>, _>>()?;
    let source = args[0].clone();
    let output = req.output.take().map(path).transpose()?;
    if (route.mode == "write") != output.is_some() {
        return Err(format!(
            "{} {} an output",
            name,
            if route.mode == "write" {
                "needs"
            } else {
                "cannot take"
            }
        ));
    }
    if let Some(out) = &output {
        args.push(format!("--output={out}"));
    }
    if let Some(k) = req.params.keys().find(|k| !route.options.contains_key(*k)) {
        return Err(format!("{name}: unsupported parameter {k}"));
    }
    if let Some(k) = route.required.iter().find(|k| !req.params.contains_key(*k)) {
        return Err(format!("{name}: missing parameter {k}"));
    }
    if matches!(route.tool.as_str(), "pcm" | "copy") {
        if req.dry_run {
            return Err(format!("{name} does not support dry_run"));
        }
        for (file, writing) in
            std::iter::once((&source, false)).chain(output.as_ref().map(|o| (o, true)))
        {
            if let Some((_, msg, _)) = bounds::outside_refusal(file, writing) {
                return Err(msg);
            }
        }
        if name == "ingest/copy"
            && let Some(recursive) = req.params.remove("recursive")
            && recursive.as_bool().ok_or("recursive expects a boolean")?
        {
            return ingest::tree(&source, &output.unwrap(), &req.params);
        }
        if !std::path::Path::new(&source).is_file() {
            return Err(format!("not a regular file: {source}"));
        }
        return match name {
            "ingest/copy" => copy(&source, &output.unwrap(), &req.params),
            "sound-design/loop-bed" => pcm::render(&source, &output.unwrap(), req.params),
            _ => pcm::inspect(&source, req.params),
        };
    }
    let mut extra = json!({});
    // Keep local data alive until color has consumed the cube. The input
    // and output guards also apply to this staging directory.
    let _lut = match name {
        "color-grading/legalize" => {
            let out = output.as_deref().unwrap();
            if let Some((_, msg, _)) = bounds::outside_refusal(out, true) {
                return Err(msg);
            }
            let p = &mut req.params;
            let knee = p
                .remove("knee")
                .unwrap_or(json!(0.95))
                .as_f64()
                .ok_or("expected numeric knee")?;
            let size = p
                .remove("lut_size")
                .unwrap_or(json!(65))
                .as_u64()
                .filter(|n| matches!(n, 33 | 65))
                .ok_or("expected lut_size 33 or 65")?;
            let (text, sha) = super::native::bake(
                p["profile"].as_str().ok_or("expected profile")?,
                knee,
                size as usize,
            )?;
            let dir = Stage::new(out)?;
            let cube = dir.file("legal.cube");
            files::own(&cube, text).map_err(|e| format!("cannot write legal LUT: {e}"))?;
            args.push(format!("--lut={cube}"));
            extra["lut"] = json!({"sha256":sha,"knee":knee,"lut_size":size});
            Some(dir)
        }
        "audio-production/filler_remove" => {
            let info = tool("probe", std::slice::from_ref(&source))?;
            if info["stream_counts"]["video"] != 0 || info["stream_counts"]["audio"] != 1 {
                return Err("expected one audio-only input".into());
            }
            let mut job = std::mem::take(&mut req.params);
            if let Some(v) = job.remove("declick_ms") {
                req.params.insert("declick_ms".into(), v);
            }
            job.insert("duration".into(), info["duration"].clone());
            job.entry("pad").or_insert(json!(0.));
            job.entry("merge_gap").or_insert(json!(0.));
            let plan =
                super::native::lookup("audio-production/fillers").unwrap().1(&Value::Object(job))?;
            if plan["spans"] == json!([]) {
                return Err("no matching fillers, no output written".into());
            }
            args.push(format!("--remove={}", time_ranges(plan["spans"].clone())?));
            extra["selection"] = plan;
            None
        }
        _ => None,
    };
    for (flag, v) in &route.fixed {
        option(&mut args, &route.tool, flag, v)?
    }
    prepare(name, &mut req, &source, &mut args)?;
    let mut given: Vec<(&String, &String)> = vec![];
    for (key, v) in &req.params {
        let flag = &route.options[key];
        if let Some((other, _)) = given.iter().find(|g| g.1 == flag) {
            return Err(format!(
                "{other} and {key} are the same here: give one of them"
            ));
        }
        given.push((key, flag));
        option(&mut args, &route.tool, flag, v)?
    }
    if req.dry_run {
        if output.is_none() {
            return Err("dry_run applies only to file outputs".into());
        }
        args.push("--dry-run".into());
    }
    let before = if route.tool == "color" {
        Some(tool("probe", &[source])?)
    } else {
        None
    };
    let result = tool(&route.tool, &args)?;
    let mut reply = json!({"tool":route.tool,"dry_run":req.dry_run,"result":result});
    if extra != json!({}) {
        reply["plan"] = extra;
    }
    if !req.dry_run
        && let Some(out) = output
    {
        let written = tool("probe", std::slice::from_ref(&out))?;
        if let Some(input) = before {
            let compare = super::native::lookup("qc/streams").unwrap().1;
            let report = compare(&json!({"input":input,"output":written}))?;
            if report["verdict"] != "PASS" {
                return Err(format!("{out}: stream retention not verified: {report}"));
            }
            reply["retention"] = report;
        }
        reply["output"] = json!(out);
        reply["probe"] = written;
    }
    Ok(reply)
}

// Stage beside the destination. The final link must never replace a file,
// including one that appeared after verification.
pub(super) struct Stage(String);
impl Stage {
    pub(super) fn new(out: &str) -> Result<Self, String> {
        os::mkdtemp(&os::dirname(out), ".ffskill-")
            .map(Self)
            .map_err(|e| format!("{out}: {e}"))
    }
    pub(super) fn file(&self, name: &str) -> String {
        os::path_join(&self.0, name)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        runner::remove_temp_dir(&self.0)
    }
}
fn digest(path: &str) -> Result<String, String> {
    sha256::of_file(path).map_err(|e| format!("{path}: {e}"))
}
fn copy(src: &str, out: &str, p: &Map<String, Value>) -> Answer {
    let resume = match p.get("resume") {
        None => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err("resume expects boolean".into()),
    };
    if os::same_file(src, out) {
        return Err("destination is the source".into());
    }
    let hash = digest(src)?;
    let skipped = resume && std::path::Path::new(out).is_file();
    if !skipped {
        let stage = Stage::new(out)?;
        let tmp = stage.file("copy");
        files::copy(src, &tmp).map_err(|e| format!("{src} -> {out}: {e}"))?;
        if digest(&tmp)? != hash {
            return Err("copy readback did not match source".into());
        }
        files::put_new(&tmp, out).map_err(|e| format!("{out}: {e}"))?;
    }
    if digest(out)? != hash {
        return Err(format!("{out}: readback mismatch"));
    }
    if let Ok(shot) = std::fs::metadata(src).and_then(|m| m.modified()) {
        files::dated(std::path::Path::new(out), shot);
    }
    Ok(json!({"tool":"copy","output":out,"resumed":skipped,"sha256":hash,"verified":true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_option_has_a_destination() {
        for (name, r) in ROUTES.iter() {
            assert!(super::super::native::lookup(name).is_none());
            if matches!(r.tool.as_str(), "pcm" | "copy") {
                continue;
            }
            let options = ffskill::tools::options(&r.tool);
            for (key, flag) in &r.options {
                if flag.starts_with('@') {
                    assert!(matches!(
                        key.as_str(),
                        "precision"
                            | "keep"
                            | "remove"
                            | "factor"
                            | "strength_db"
                            | "knee"
                            | "lut_size"
                            | "words"
                            | "lexicon"
                            | "pad"
                            | "merge_gap"
                    ));
                    continue;
                }
                assert!(
                    options
                        .iter()
                        .any(|o| o.names.iter().any(|n| n.trim_start_matches('-') == flag)),
                    "{name} {key}"
                );
            }
            for (f, v) in &r.fixed {
                option(&mut vec![], &r.tool, f, v).unwrap()
            }
        }
    }
}
