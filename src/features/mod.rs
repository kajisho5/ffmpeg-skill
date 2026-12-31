//! Native operations share the executable and MCP. Optional compatibility
//! providers run only from a directory explicitly trusted by the CLI user.
use ffskill::{args, bounds, os, runner};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Read,
    process::{Command, exit},
    sync::LazyLock,
};

mod integrations;
pub(crate) use integrations::diarization_turns;
mod media;
mod native;
mod projects;

const DIRECTORY: &str = "FFMPEG_SKILL_EXTENSIONS";
static CATALOG: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../extensions/catalog.json")).expect("catalog")
});

pub fn built_in(name: &str) -> bool {
    name == "contract"
        || projects::contains(name)
        || media::contains(name)
        || native::lookup(name).is_some()
}

pub fn find(name: &str) -> Option<fn()> {
    if built_in(name) || integrations::contains(name) {
        Some(internal)
    } else if name
        .strip_prefix("provider/")
        .is_some_and(|n| CATALOG.get(n).is_some())
    {
        Some(provider)
    } else {
        None
    }
}

fn failure(kind: &str, why: impl std::fmt::Display) -> ! {
    let msg = why.to_string();
    if args::argv().iter().any(|a| a == "--json") {
        println!(
            "{}",
            json!({"status":"failed","exit_code":2,"error":{"kind":kind,"message":msg,"operation":args::tool()}})
        );
    } else {
        eprintln!("{}: {msg}", args::tool())
    }
    exit(2)
}

fn resolve(name: &str) -> Result<(String, String), String> {
    if [
        bounds::ROOTS_ENV,
        bounds::WRITE_ROOTS_ENV,
        bounds::OWNED_ENV,
    ]
    .iter()
    .any(|key| env::var_os(key).is_some())
    {
        return Err("external providers cannot enforce the current root restrictions".into());
    }
    let root = env::var(DIRECTORY)
        .ok()
        .filter(|s| os::isabs(s))
        .ok_or_else(|| {
            format!("set {DIRECTORY} to an absolute trusted extension directory for {name}")
        })?;
    let dir = os::path_join(&root, name);
    let marker = os::path_join(&dir, ".source-commit");
    let sha = fs::read_to_string(&marker).map_err(|e| format!("{marker}: {e}"))?;
    if CATALOG[name]["commit"] != sha.trim() {
        return Err(format!("incompatible provider at {dir}"));
    }
    let (exe, entry) = if name == "hyperframes" {
        (
            "node",
            os::path_join(&os::path_join(&dir, "bin"), "hyperframes-skill.mjs"),
        )
    } else {
        ("python3", os::path_join(&root, "entry.py"))
    };
    if !std::path::Path::new(&entry).is_file() {
        return Err(format!("missing {entry}"));
    }
    if let Some(module) = CATALOG[name]["module"].as_str() {
        let base = module
            .split('.')
            .fold(os::path_join(&dir, "src"), |p, part| {
                os::path_join(&p, part)
            });
        if !std::path::Path::new(&format!("{base}.py")).is_file() {
            return Err(format!("missing {base}.py"));
        }
    }
    if exe == "node" {
        let deps = os::path_join(&dir, "node_modules");
        for name in [
            "commander",
            "hyperframes",
            "puppeteer-core",
            "fontkit",
            "budoux",
            "three",
        ] {
            let manifest = os::path_join(&os::path_join(&deps, name), "package.json");
            if !std::path::Path::new(&manifest).is_file() {
                return Err(format!(
                    "missing {manifest}, install the locked dependencies in {dir} with npm ci"
                ));
            }
        }
    }
    let runtime = os::which(exe)
        .or_else(|| {
            if exe == "python3" {
                os::which("python")
            } else {
                None
            }
        })
        .ok_or_else(|| format!("{name} requires {exe} on PATH"))?;
    Ok((runtime, entry))
}

fn provider() {
    let operation = args::tool();
    let name = operation.strip_prefix("provider/").unwrap();
    let (runtime, entry) = resolve(name).unwrap_or_else(|e| failure("dependency", e));
    let me = env::current_exe().unwrap_or_else(|e| failure("dependency", e));
    let mut child = Command::new(runtime);
    if name == "hyperframes" {
        child.arg(entry);
    } else {
        child.args(["-I", "-B", "-X", "utf8", &entry, name]);
    }
    child
        .args(args::argv())
        .env("FFMPEG_SKILL_ENGINE", &me)
        .env("VIDEO_AGENT_FFMPEG_SKILL_DIR", me.parent().unwrap());
    let status = child.status().unwrap_or_else(|e| failure("dependency", e));
    exit(os::exit_code(status) as i32)
}

fn contract() -> Value {
    let mut doc = ffskill::usage::contract(|name| format!("ffmpeg-skill {name} --help"));
    doc["contract_version"] = json!("5.0");
    doc["skill"] = json!({"id":"ffmpeg-skill","version":ffskill::VERSION});
    for tool in doc["tools"].as_array_mut().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let mut props = json!({});
        match name {
            "verify" => props["paths"] = json!({"type":"array","items":{"type":"string"}}),
            "probe" | "join" | "grid" | "multicam" => {
                props["inputs"] = json!({"type":"array","items":{"type":"string"}})
            }
            "background" | "batch" | "render" | "sequence" => (),
            _ => props["input"] = json!({"type":"string"}),
        }
        for opt in ffskill::tools::options(name) {
            if opt.names.iter().any(|f| ffskill::old::hidden(name, f)) {
                continue;
            }
            use args::Ty;
            let kind = match opt.ty {
                Ty::Flag => "boolean",
                Ty::Int => "integer",
                Ty::Float => "number",
                Ty::Append | Ty::Several => "array",
                _ => "string",
            };
            let mut field = json!({"cli":opt.names,"type":kind});
            if let Some(choices) = opt.choices {
                field["enum"] = json!(choices);
            }
            props[opt.dest] = field;
        }
        // The tools that take a file with nothing but sound: tests/changed.py runs each on one.
        let audio_only = matches!(
            name,
            "audio"
                | "check"
                | "cut"
                | "join"
                | "loudness"
                | "metadata"
                | "probe"
                | "scenes"
                | "silence"
                | "sync"
                | "waveform"
        );
        tool["audio_only"] = json!(audio_only);
        tool["input_schema"] = json!({"type":"object","properties":props});
    }
    doc["native"] = native::catalog();
    doc["integrations"] = integrations::catalog();
    doc["media"] = media::catalog();
    doc["single_operation_importers"] = projects::catalog();
    doc["project_graphs"] = projects::graphs();
    doc["media_request"] = json!(
        "input (inputs for concat), output for writers, params, optional dry_run. Each route describes supported parameters only."
    );
    let mut providers = CATALOG.clone();
    for (name, item) in providers.as_object_mut().unwrap() {
        let error = resolve(name).err();
        item["command"] = json!(format!("provider/{name}"));
        item["located"] = json!(error.is_none());
        if let Some(e) = error {
            item["reason"] = json!(e)
        }
    }
    doc["providers"] = providers;
    doc["provider_scope"] = json!(
        "Optional CLI only. Entries describe upstream contracts. Location does not verify models, renderers or operations."
    );
    doc
}

const TABLES: [&str; 7] = [
    "tools",
    "native",
    "media",
    "project_graphs",
    "single_operation_importers",
    "integrations",
    "providers",
];

/// The names in the contract, table by table: all of it is some 290 KB, too much for an agent to read.
fn names() -> Value {
    let doc = contract();
    let of = |table: &Value| -> Vec<Value> {
        match table {
            Value::Array(rows) => rows.iter().map(|r| r["name"].clone()).collect(),
            Value::Object(rows) => rows.keys().map(|k| json!(k)).collect(),
            _ => vec![],
        }
    };
    let mut out = json!({"next":"contract NAME --json: what one of them takes"});
    for t in TABLES {
        out[t] = json!(of(&doc[t]));
    }
    out
}

/// What the contract says of one name, in each table that has it.
fn entry(name: &str) -> Value {
    let doc = contract();
    let mut out = json!({"name":name});
    for t in TABLES {
        let found = match &doc[t] {
            Value::Array(rows) => rows.iter().find(|r| r["name"] == name),
            rows => rows.get(name),
        };
        if let Some(v) = found {
            out[t] = v.clone();
        }
    }
    if out.as_object().is_some_and(|o| o.len() == 1) {
        failure(
            "input",
            format!("the contract has no {name}; contract --names --json lists what it has"),
        )
    }
    out
}

fn diagnose() -> Value {
    let cmd = runner::sibling_tool("doctor");
    let output = Command::new(&cmd[0])
        .args(&cmd[1..])
        .arg("--json")
        .output()
        .unwrap_or_else(|e| failure("dependency", e));
    let mut doc: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| failure("dependency", String::from_utf8_lossy(&output.stderr)));
    if !output.status.success() || doc["ready"] != true {
        println!("{doc}");
        exit(1)
    }
    let mut caps: Vec<_> = runner::ffmpeg_encoders()
        .into_iter()
        .map(|n| format!("encoder:{n}"))
        .chain(
            runner::ffmpeg_filters()
                .into_iter()
                .map(|n| format!("filter:{n}")),
        )
        .collect();
    caps.sort();
    for lang in ["ja", "zh", "zh-hant", "ko"] {
        doc["fonts"]["scripts"][lang] = json!({"status":ffskill::fonts::script_font_status(lang),"file":ffskill::fonts::script_font_file(lang)});
    }
    doc["ffprobe"] = json!(os::which("ffprobe"));
    doc["ok"] = json!(doc["ffprobe"].is_string());
    // The legacy frame and slide adapters ask for these specific filter chains.
    for (name, requirements) in [
        ("probe", &[][..]),
        ("metadata", &[]),
        ("scenes", &["filter:select", "filter:showinfo"]),
        ("look", &["filter:scale", "encoder:png"]),
        ("cut", &["filter:trim", "encoder:libx264"]),
        ("insert", &["filter:scale", "encoder:libx264"]),
        ("join", &["filter:concat", "encoder:libx264"]),
    ] {
        let usable = doc["ok"] == true
            && ffskill::tools::TOOLS.iter().any(|t| t.0 == name)
            && requirements.iter().all(|r| caps.iter().any(|c| c == r));
        doc["tools"][name] = json!({"usable":if usable {"yes"} else {"no"}});
    }
    doc["available"] = json!(caps);
    doc
}

fn internal() {
    let name = args::tool();
    let mut argv = args::argv();
    argv.retain(|a| a != "--json");
    if name == "contract" {
        let answer = match argv.as_slice() {
            [] => contract(),
            [a] if a == "--diagnose" => diagnose(),
            [a] if a == "--names" => names(),
            [a] if a == "--help" => {
                return println!(
                    "ffmpeg-skill contract --names --json    every name in it\n\
                     ffmpeg-skill contract NAME --json       what one of them takes\n\
                     ffmpeg-skill contract --json            all of it, for a program (290 KB)\n\
                     ffmpeg-skill contract --diagnose --json"
                );
            }
            [a] if !a.starts_with('-') => entry(a),
            _ => failure(
                "input",
                "expected contract with --names, NAME, --diagnose or nothing, and --json",
            ),
        };
        return println!("{answer}");
    }
    let op = native::lookup(&name);
    if argv == ["--help"] && integrations::contains(&name) {
        return println!(
            "ffmpeg-skill {name} - --json (trusted CLI only)\n{}",
            integrations::catalog()[&name]
        );
    }
    if argv == ["--help"] && projects::contains(&name) {
        return println!(
            "ffmpeg-skill {name} 'JSON' --json (or - for stdin)\nProject import, relative paths only. Supported operations: {}",
            projects::graphs()
                .get(&name)
                .unwrap_or(&projects::catalog()[&name])
        );
    }
    let usage = op
        .map(|(usage, _)| usage)
        .unwrap_or("input (inputs for concat), output for writers, params, optional dry_run");
    if argv == ["--help"] && media::contains(&name) {
        return println!(
            "ffmpeg-skill {name} 'JSON' --json (or - for stdin)\n{usage}\n{}",
            media::catalog()[&name]
        );
    }
    if argv == ["--help"] {
        return println!("ffmpeg-skill {name} 'JSON' --json (or - for stdin)\n{usage}");
    }
    if argv.len() != 1 {
        failure("input", usage)
    }
    let mut raw = argv.remove(0);
    const LIMIT: usize = 16 * 1024 * 1024;
    if raw == "-" {
        raw.clear();
        std::io::stdin()
            .take((LIMIT + 1) as u64)
            .read_to_string(&mut raw)
            .unwrap_or_else(|e| failure("input", e));
    }
    if raw.len() > LIMIT {
        failure("input", "request exceeds 16 MiB")
    }
    let doc: Value = ffskill::pyjson::parse_json(&raw).unwrap_or_else(|e| failure("input", e));
    let result = match op {
        Some((_, run)) => run(&doc),
        None if integrations::contains(&name) => {
            Ok(integrations::run(&name, &doc).unwrap_or_else(|e| failure(e.kind, e.message)))
        }
        None if projects::contains(&name) => projects::run(&name, &doc),
        None => media::run(&name, &doc),
    }
    .unwrap_or_else(|e| failure("input", e));
    println!(
        "{}",
        json!({"status":"completed","operation":name,"result":result})
    )
}
